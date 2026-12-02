# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=10"]
# ///
"""screen2webp — 화면의 한 영역을 작은 움직이는 webp로 녹화한다 (Windows).

    uv run screen2webp.py                      # 영역을 끌어서 고르고 녹화, F9로 정지
    uv run screen2webp.py --last               # 지난번에 고른 영역 그대로
    uv run screen2webp.py --region 100,100,920,600 --seconds 8   # 화면 조작 없이 8초
    uv run screen2webp.py --image              # 영역을 끌어서 고르고 이미지 한 장(무손실, 클립보드에도 복사)

용량이 작게 나오는 까닭
  1. 화면이 바뀐 순간에만 프레임을 남긴다. 그대로인 동안은 앞 프레임의 길이만 늘어난다.
  2. 프레임마다 찍은 시각을 적어 두고 그 간격을 프레임 길이로 쓴다(프레임 속도가 고정이 아니다).
  3. 같은 자리를 픽셀 그대로 찍기 때문에 배경이 완전히 같아서, webp가 바뀐 부분만 저장한다.
  4. 묶을 때 용량 최소화(minimize_size)로 프레임 사이의 차이만 남긴다.
그래서 가만히 있는 화면을 길게 찍어도 용량이 거의 늘지 않고, 화면 전체가 바뀌는 장면(스크롤, 큰 그림 교체)에서만 용량이 는다.
"""
from __future__ import annotations

import argparse
import ctypes
import io
import json
import subprocess
import sys
import threading
import time
import zlib
from ctypes import wintypes
from datetime import datetime
from pathlib import Path

from PIL import Image, ImageDraw, ImageGrab

if sys.platform != "win32":
    raise SystemExit("Windows 전용입니다.")

user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)  # 화면 좌표 = 실제 픽셀
except Exception:
    user32.SetProcessDPIAware()

STATE = Path.home() / ".screen2webp.json"
RED = "#e25041"
ARROW = [(0, 0), (0, 17), (5, 12.5), (8.2, 19.5), (11, 18.2), (7.8, 11.3), (14.5, 11.3)]  # 화살표 커서(왼쪽 위 끝이 가리키는 점)


def virtual_screen():
    g = user32.GetSystemMetrics
    return g(76), g(77), g(78), g(79)  # x, y, w, h (모니터 전부를 감싼 사각형)


def cursor_pos():
    pt = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(pt))
    return pt.x, pt.y


def dpi_scale():
    try:
        return user32.GetDpiForSystem() / 96
    except Exception:
        return 1.0


def monitors():
    """모니터마다 (x, y, w, h, 배율). 배율 1.0 = 100%"""
    out = []

    def cb(hmon, hdc, rect, data):
        r = rect.contents
        dx, dy = ctypes.c_uint(96), ctypes.c_uint(96)
        try:
            ctypes.windll.shcore.GetDpiForMonitor(ctypes.c_void_p(hmon), 0, ctypes.byref(dx), ctypes.byref(dy))
        except Exception:
            dx.value = round(dpi_scale() * 96)
        out.append((r.left, r.top, r.right - r.left, r.bottom - r.top, (dx.value or 96) / 96))
        return 1

    proc = ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(wintypes.RECT), ctypes.c_void_p)(cb)
    user32.EnumDisplayMonitors(None, None, proc, 0)
    return out or [(*virtual_screen(), dpi_scale())]


def _overlap(a, b):
    """두 사각형 (x, y, w, h)이 겹치는 넓이"""
    w = min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0])
    h = min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1])
    return w * h if w > 0 and h > 0 else 0


def home_monitor(region, mons):
    """영역이 가장 넓게 걸친 모니터. 어느 모니터에도 안 걸치면 None"""
    best = max(mons, key=lambda m: _overlap(region, m[:4]))
    return best if _overlap(region, best[:4]) else None


def clip_region(region, mons):
    """모니터 밖으로 나간 부분을 잘라 낸 영역(밖은 검게 찍힌다). 화면에 걸친 데가 없으면 None"""
    if region[2] <= 0 or region[3] <= 0 or not home_monitor(region, mons):
        return None
    x0, y0 = min(m[0] for m in mons), min(m[1] for m in mons)
    x1, y1 = max(m[0] + m[2] for m in mons), max(m[1] + m[3] for m in mons)
    x, y, w, h = region
    cx, cy = max(x, x0), max(y, y0)
    return cx, cy, min(x + w, x1) - cx, min(y + h, y1) - cy


def place_bar(region, bw, bh, mons, T=3, gap=6):
    """정지 띠(bw x bh)의 왼쪽 위 자리. 영역과 테두리(T)를 건드리지 않고 한 모니터 안에 다 들어가는 곳을 찾는다.

    영역이 가장 넓게 걸친 모니터부터, 모니터마다 영역의 아래 → 위 → 오른쪽 → 왼쪽을 본다. 없으면 None
    (영역 안에 두면 찍히므로 자리가 없을 때는 띄우지 않는다)."""
    x, y, w, h = region
    keep = (x - T, y - T, w + 2 * T, h + 2 * T)
    for m in sorted(mons, key=lambda m: -_overlap(region, m[:4])):
        mx, my, mw, mh = m[:4]
        if bw > mw or bh > mh:
            continue
        fx = lambda v: max(mx, min(v, mx + mw - bw))  # 모니터 안으로 당긴다
        fy = lambda v: max(my, min(v, my + mh - bh))
        bx, by = fx(x + w - bw), fy(y + h - bh)  # 영역의 오른쪽 아래 모서리에 맞춘다
        for spot in ((bx, fy(y + h + T + gap)), (bx, fy(y - T - gap - bh)), (fx(x + w + T + gap), by), (fx(x - T - gap - bw), by)):
            if not _overlap(keep, (*spot, bw, bh)):  # 당겨서 영역에 닿았으면 그쪽에는 자리가 없는 것
                return spot
    return None


# ───────── 단축키 ─────────
_VK = {"esc": 0x1B, "space": 0x20, "enter": 0x0D, "pause": 0x13, "scrolllock": 0x91, "printscreen": 0x2C}
_MOD = {"alt": 1, "ctrl": 2, "shift": 4, "win": 8}


def parse_key(text):
    mods, vk = 0, None
    for part in text.lower().replace(" ", "").split("+"):
        if part in _MOD:
            mods |= _MOD[part]
        elif part in _VK:
            vk = _VK[part]
        elif part.startswith("f") and part[1:].isdigit() and 1 <= int(part[1:]) <= 24:
            vk = 0x70 + int(part[1:]) - 1
        elif len(part) == 1 and part.isalnum():
            vk = ord(part.upper())
        else:
            raise SystemExit(f"모르는 키: {part} (예: F9, ctrl+alt+r)")
    if vk is None:
        raise SystemExit(f"키가 없습니다: {text}")
    return mods, vk


class Hotkey:
    """전역 단축키. 누르면 on()을 부른다. 누른 키는 다른 프로그램으로 넘어가지 않는다."""

    def __init__(self, text, on):
        self.mods, self.vk = parse_key(text)
        self.on, self.ok, self.tid = on, None, None
        self.ready = threading.Event()
        threading.Thread(target=self._run, daemon=True).start()
        self.ready.wait(2)

    def _run(self):
        self.tid = kernel32.GetCurrentThreadId()
        self.ok = bool(user32.RegisterHotKey(None, 1, self.mods | 0x4000, self.vk))  # MOD_NOREPEAT
        self.ready.set()
        if not self.ok:
            return
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            if msg.message == 0x0312:  # WM_HOTKEY
                self.on()
        user32.UnregisterHotKey(None, 1)

    def close(self):
        if self.tid:
            user32.PostThreadMessageW(self.tid, 0x0012, 0, 0)  # WM_QUIT


# ───────── 녹화 ─────────
class Recorder:
    def __init__(self, region, fps=8.0, cursor=True, clicks=True, scale=None):
        self.x, self.y, self.w, self.h = region
        self.gap = 1.0 / fps
        self.cursor, self.clicks = cursor, clicks
        if scale is None:  # 그려 넣는 커서의 크기는 영역이 있는 모니터의 배율을 따른다(모니터마다 배율이 다를 수 있다)
            home = home_monitor(region, monitors())
            scale = home[4] if home else dpi_scale()
        self.scale = scale
        self.frames = []  # [zlib으로 누른 RGB 바이트, 찍은 시각]
        self.stop = threading.Event()
        self.t0 = self.t_end = None
        self.error, self.missed = None, 0  # 마지막으로 난 오류, 화면을 못 찍은 횟수

    def _grab(self):
        im = ImageGrab.grab(bbox=(self.x, self.y, self.x + self.w, self.y + self.h), all_screens=True, include_layered_windows=True).convert("RGB")
        if self.cursor:
            cx, cy = cursor_pos()
            px, py = cx - self.x, cy - self.y
            if -20 <= px < self.w + 4 and -20 <= py < self.h + 4:
                d = ImageDraw.Draw(im)
                s = self.scale
                if self.clicks and user32.GetAsyncKeyState(0x01) & 0x8000:  # 왼쪽 버튼을 누르고 있는 동안 고리
                    r = 13 * s
                    d.ellipse((px - r, py - r, px + r, py + r), outline=RED, width=max(2, round(2.5 * s)))
                d.polygon([(px + ax * s, py + ay * s) for ax, ay in ARROW], fill="white", outline="black")
        return im

    def run(self):
        """stop이 켜질 때까지 찍는다. 앞 프레임과 픽셀이 전부 같으면 남기지 않는다.

        화면을 못 찍는 순간(화면 잠금, 관리자 권한을 묻는 창 등)은 건너뛰고 풀리면 이어서 찍는다.
        그동안은 앞 프레임이 길어질 뿐이다 — 한 번 실패했다고 그때까지 찍은 것을 버리지 않는다."""
        last = None
        self.t0 = time.perf_counter()
        try:
            while not self.stop.is_set():
                t = time.perf_counter()
                try:
                    raw = self._grab().tobytes()
                except Exception as e:
                    self.error, self.missed, raw = e, self.missed + 1, last
                if raw != last:
                    self.frames.append((zlib.compress(raw, 1), t - self.t0))
                    last = raw
                self.stop.wait(max(0.0, self.gap - (time.perf_counter() - t)))
        except Exception as e:  # 메모리 부족 등 — 더 찍지 못한다
            self.error = e
        self.t_end = time.perf_counter() - self.t0

    def save(self, out, quality=78, max_width=920, lead=0.8, tail=2.5, max_still=0.0, dump=None, lazy=True):
        if not self.frames:
            raise RuntimeError("찍힌 프레임이 없습니다." + (f" ({self.error})" if self.error else ""))
        ts = [t for _, t in self.frames]
        durs = [b - a for a, b in zip(ts, ts[1:])] + [max(0.0, self.t_end - ts[-1])]
        if max_still > 0:
            durs = [min(d, max_still) for d in durs]
        if len(durs) > 1:
            durs[0] = min(durs[0], lead)  # 시작하기 전에 가만히 있던 시간은 줄인다
        durs[-1] = tail  # 마지막 화면은 잠깐 멈춰 보여 준다
        ms = [max(20, round(d * 1000)) for d in durs]
        n = len(self.frames)
        size = (max_width, round(self.h * max_width / self.w)) if max_width and self.w > max_width else (self.w, self.h)

        def raw(i):
            return Image.frombytes("RGB", (self.w, self.h), zlib.decompress(self.frames[i][0]))

        def frame(i):
            im = raw(i)
            return im if im.size == size else im.resize(size, Image.LANCZOS)

        if dump:
            dump.mkdir(parents=True, exist_ok=True)
            for old in dump.glob("[0-9][0-9][0-9][0-9]-*.png"):  # 같은 이름으로 다시 찍었을 때 지난번 프레임이 섞이지 않게
                old.unlink()
            for i, t in enumerate(ts):
                raw(i).save(dump / f"{i:04d}-{t:07.2f}.png")
        out.parent.mkdir(parents=True, exist_ok=True)
        # method는 6이 아니라 4다: 6에 투명도 화질 100(기본)이면 libwebp가 투명도 판을 모든 조합을 다 해 보는 식으로 눌러서
        # 13~21배 느리다(안 바뀐 픽셀이 투명으로 들어가므로 프레임마다 그 길을 탄다). 4로 낮춰도 용량은 0.1~1% 늘 뿐이다.
        opts = dict(save_all=True, duration=ms, loop=0, quality=quality, method=4, minimize_size=True)
        done = False
        if lazy:
            # 프레임을 한 장씩 풀어서 넘긴다. 전부 풀어 두면 장당 w*h*3바이트(920x900이면 2.5MB)라 긴 녹화에서 메모리가 넘친다.
            # Pillow의 webp 저장기는 여러 장짜리 그림을 n_frames · seek()으로 한 장씩 읽는다 — 그 약속에 맞춘 그림 하나를 넘긴다.
            seq = frame(0)
            seq.n_frames = n
            seq.seek = lambda i: seq.paste(frame(i))
            seq.save(out, **opts)
            with Image.open(out) as chk:  # 약속이 바뀌어 첫 장만 들어갔으면 아래의 예전 방식으로 다시 묶는다
                done = n == 1 or getattr(chk, "n_frames", 1) > 1
        if not done:
            ims = [frame(i) for i in range(n)]
            ims[0].save(out, append_images=ims[1:], **opts)
        return {"path": str(out), "seconds": round(sum(ms) / 1000, 1), "frames": n, "size": list(size), "kb": round(out.stat().st_size / 1024)}


# ───────── 이미지 한 장 ─────────
def out_path(given, image):
    """저장할 파일. 받은 것이 파일 이름(.webp, 이미지는 .png도)이면 그대로, 아니면 폴더로 보고 그 안에 날짜 · 시각으로 이름을 짓는다"""
    out = Path(given) if given else Path.home() / "Pictures" / "screen2webp"
    if out.suffix.lower() not in ((".webp", ".png") if image else (".webp",)):
        out = out / f"{'img' if image else 'rec'}-{datetime.now():%Y%m%d-%H%M%S}.webp"
    return out


def copy_image(im):
    """그림을 클립보드에 넣는다(CF_DIB). 못 넣으면 False. 넣은 그림은 이 프로그램이 끝난 뒤에도 남는다"""
    b = io.BytesIO()
    im.save(b, "BMP")  # RGB는 24비트, 아래 줄부터 — 파일 머리말 14바이트를 뺀 것이 CF_DIB다
    data = b.getvalue()[14:]
    kernel32.GlobalAlloc.restype = kernel32.GlobalLock.restype = user32.SetClipboardData.restype = ctypes.c_void_p
    kernel32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]
    kernel32.GlobalLock.argtypes = kernel32.GlobalUnlock.argtypes = kernel32.GlobalFree.argtypes = user32.OpenClipboard.argtypes = [ctypes.c_void_p]
    user32.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]
    for _ in range(20):  # 다른 프로그램이 클립보드를 잡고 있으면 잠깐 기다렸다 다시 해 본다
        if user32.OpenClipboard(None):
            break
        time.sleep(0.025)
    else:
        return False
    ok = False
    try:
        mem = kernel32.GlobalAlloc(2, len(data))  # GMEM_MOVEABLE
        if mem:
            p = kernel32.GlobalLock(mem)
            if p:
                ctypes.memmove(p, data, len(data))
                kernel32.GlobalUnlock(mem)
                ok = bool(user32.EmptyClipboard() and user32.SetClipboardData(8, mem))  # CF_DIB
            if not ok:
                kernel32.GlobalFree(mem)  # 넣었으면 메모리는 클립보드의 것이다 — 못 넣었을 때만 돌려준다
    finally:
        user32.CloseClipboard()
    return ok


def save_image(im, out):
    """이미지 한 장을 무손실로 저장한다. 줄이지 않는다. 확장자가 .png면 PNG, 아니면 webp"""
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.suffix.lower() == ".png":
        im.save(out)
    else:
        # 무손실에서 quality는 화질이 아니라 누르는 데 들이는 품이다. method=6 · 100은 1~2% 작아질 뿐인데 열 배쯤 걸렸다
        im.save(out, lossless=True, quality=75, method=4)
    return {"path": str(out), "size": list(im.size), "kb": round(out.stat().st_size / 1024)}


# ───────── 화면 ─────────
def pick_region(tk, what="녹화할"):
    """화면을 어둡게 덮고 끌어서 영역을 고른다. Esc = 취소. (x, y, w, h) 또는 None"""
    vx, vy, vw, vh = virtual_screen()
    root = tk.Tk()
    root.overrideredirect(True)
    root.geometry(f"{vw}x{vh}+{vx}+{vy}")
    root.attributes("-topmost", True)
    root.attributes("-alpha", 0.32)
    root.configure(bg="black")
    cv = tk.Canvas(root, bg="black", highlightthickness=0, cursor="crosshair")
    cv.pack(fill="both", expand=True)
    cx, cy = cursor_pos()
    tip = cv.create_text(min(max(cx - vx, 260), vw - 260), min(max(cy - vy - 40, 30), vh - 30), fill="white", font=("Malgun Gothic", 16, "bold"), text=f"{what} 영역을 끌어서 고르세요 · Esc 취소")
    st = {"a": None, "rect": None, "out": None}

    def down(e):
        st["a"] = (e.x, e.y)
        cv.delete(tip)
        st["rect"] = cv.create_rectangle(e.x, e.y, e.x, e.y, outline=RED, width=3, fill="#666666")
        st["label"] = cv.create_text(e.x, e.y, fill="white", anchor="sw", font=("Malgun Gothic", 12, "bold"), text="")

    def move(e):
        if st["a"]:
            ax, ay = st["a"]
            cv.coords(st["rect"], ax, ay, e.x, e.y)
            cv.coords(st["label"], min(ax, e.x) + 4, min(ay, e.y) - 4)
            cv.itemconfigure(st["label"], text=f"{abs(e.x - ax)} x {abs(e.y - ay)}")

    def up(e):
        if st["a"]:
            ax, ay = st["a"]
            x0, y0, x1, y1 = min(ax, e.x), min(ay, e.y), max(ax, e.x), max(ay, e.y)
            if x1 - x0 >= 16 and y1 - y0 >= 16:
                st["out"] = (x0 + vx, y0 + vy, x1 - x0, y1 - y0)
            root.destroy()

    cv.bind("<ButtonPress-1>", down)
    cv.bind("<B1-Motion>", move)
    cv.bind("<ButtonRelease-1>", up)
    root.bind("<Escape>", lambda e: root.destroy())
    root.focus_force()
    root.mainloop()
    return st["out"]


def record_with_ui(tk, rec, key, seconds, save):
    """녹화하는 동안 영역 둘레에 빨간 테두리와, 영역 밖에 정지 버튼이 든 작은 띠를 띄운다(둘 다 영역 밖이라 찍히지 않는다)."""
    x, y, w, h = rec.x, rec.y, rec.w, rec.h
    root = tk.Tk()
    root.withdraw()
    T = 3
    for gx, gy, gw, gh in ((x - T, y - T, w + 2 * T, T), (x - T, y + h, w + 2 * T, T), (x - T, y, T, h), (x + w, y, T, h)):
        b = tk.Toplevel(root)
        b.overrideredirect(True)
        b.attributes("-topmost", True)
        b.configure(bg=RED)
        b.geometry(f"{gw}x{gh}+{gx}+{gy}")
    bar = tk.Toplevel(root)
    bar.overrideredirect(True)
    bar.attributes("-topmost", True)
    bar.configure(bg="#202124")
    WIDEST = "● 녹화 중  9999.9초 · 99999프레임"
    info = tk.Label(bar, text=WIDEST, fg="white", bg="#202124", font=("Malgun Gothic", 10, "bold"), padx=10, pady=6, anchor="w")
    info.pack(side="left")
    result = {"cancel": False, "info": None, "error": None}
    hk = Hotkey(key, rec.stop.set)

    def cancel():
        result["cancel"] = True
        rec.stop.set()

    b_stop = tk.Button(bar, text=f"■ 정지 ({key.upper()})" if hk.ok else "■ 정지", command=rec.stop.set, bg=RED, fg="white", relief="flat", font=("Malgun Gothic", 10, "bold"), padx=10)
    b_cancel = tk.Button(bar, text="취소", command=cancel, bg="#3c4043", fg="white", relief="flat", font=("Malgun Gothic", 10), padx=8)
    b_cancel.pack(side="right", padx=(0, 8), pady=5)
    b_stop.pack(side="right", padx=(0, 6), pady=5)
    bar.update_idletasks()
    # 띠의 크기는 글자가 가장 길 때로 재서 못 박는다. 처음의 짧은 글자로 재면 시간 · 프레임 수가 붙으면서 띠가 넓어져 영역 안으로 들어간다(찍힌다)
    bw, bh = bar.winfo_reqwidth(), bar.winfo_reqheight()
    info.configure(text="● 녹화 중")
    spot = place_bar((x, y, w, h), bw, bh, monitors(), T)
    if spot is None:  # 영역이 모니터를 전부 덮었다 — 띠를 띄울 자리가 없다(찍히면 안 된다)
        bar.withdraw()
        if not hk.ok and not seconds:  # 멈출 길이 하나도 없다
            hk.close()
            root.destroy()
            raise SystemExit(f"단축키 {key.upper()}를 다른 프로그램이 쓰고 있고, 영역이 화면을 다 덮어 정지 버튼을 띄울 자리도 없습니다. --key로 다른 단축키를 주거나 영역을 줄이세요.")
        print(f"정지 버튼을 띄울 자리가 없습니다. {key.upper()}로 멈추세요." if hk.ok else f"정지 버튼을 띄울 자리가 없고 단축키 {key.upper()}도 쓸 수 없습니다. {seconds:g}초 뒤에 멈춥니다.", flush=True)
    else:
        bar.geometry(f"{bw}x{bh}+{spot[0]}+{spot[1]}")
        if not hk.ok:
            print(f"단축키 {key.upper()}를 다른 프로그램이 쓰고 있습니다. 정지 버튼으로 멈추세요.", flush=True)

    th = threading.Thread(target=rec.run, daemon=True)
    root.after(250, th.start)  # 테두리가 그려진 뒤에 시작
    phase = {"v": "rec"}

    def tick():
        if phase["v"] == "rec":
            el = time.perf_counter() - rec.t0 if rec.t0 else 0
            info.configure(text=f"● 녹화 중  {el:4.1f}초 · {len(rec.frames)}프레임")
            if seconds and el >= seconds:
                rec.stop.set()
            if rec.stop.is_set() and rec.t_end is not None:
                if result["cancel"]:
                    root.destroy()
                    return
                phase["v"] = "save"
                info.configure(text=f"묶는 중…  {len(rec.frames)}프레임")
                for c in bar.winfo_children()[1:]:
                    c.destroy()

                def work():
                    try:
                        result["info"] = save()
                    except Exception as e:
                        result["error"] = e
                    phase["v"] = "done"

                threading.Thread(target=work, daemon=True).start()
        elif phase["v"] == "done":
            root.destroy()
            return
        root.after(100, tick)

    root.after(300, tick)
    root.mainloop()
    hk.close()
    return result


def main():
    ap = argparse.ArgumentParser(description="화면의 한 영역을 작은 움직이는 webp로 녹화한다. 이미지 한 장(무손실)도 찍는다.")
    ap.add_argument("out", nargs="?", help="저장할 파일(.webp, 이미지는 .png도)이나 폴더. 기본: 사진\\screen2webp\\rec-날짜-시각.webp(이미지는 img-)")
    ap.add_argument("--image", action="store_true", help="녹화하지 않고 이미지 한 장을 찍는다(무손실, 줄이지 않는다). 저장하면서 클립보드에도 복사한다")
    ap.add_argument("--region", help="X,Y,W,H (화면 픽셀). 주면 영역을 고르는 화면을 건너뛴다")
    ap.add_argument("--last", action="store_true", help="지난번에 고른 영역을 그대로 쓴다")
    ap.add_argument("--seconds", type=float, default=0, help="이 시간이 지나면 저절로 멈춘다(0 = 직접 멈출 때까지)")
    ap.add_argument("--key", default="F9", help="정지 단축키 (기본 F9. 예: ctrl+alt+r)")
    ap.add_argument("--fps", type=float, default=8, help="1초에 최대 몇 번 화면을 볼지 (기본 8). 바뀐 순간만 남으므로 올려도 가만히 있는 화면의 용량은 늘지 않는다")
    ap.add_argument("--max-width", type=int, default=920, help="가로가 이보다 넓으면 줄여서 저장 (기본 920, 0 = 줄이지 않음)")
    ap.add_argument("--quality", type=int, default=78, help="화질 0~100 (기본 78)")
    ap.add_argument("--lead", type=float, default=0.8, help="첫 화면을 보여 주는 시간의 상한, 초 (기본 0.8)")
    ap.add_argument("--tail", type=float, default=2.5, help="마지막 화면에서 멈춰 있는 시간, 초 (기본 2.5)")
    ap.add_argument("--max-still", type=float, default=0, help="가만히 있는 구간을 이 시간으로 줄인다, 초 (기본 0 = 실제 시간 그대로)")
    ap.add_argument("--no-cursor", action="store_true", help="마우스 커서를 그리지 않는다")
    ap.add_argument("--no-clicks", action="store_true", help="누르는 동안의 빨간 고리를 그리지 않는다")
    ap.add_argument("--frames", action="store_true", help="프레임을 PNG로도 남긴다(확인용, <파일 이름>-frames 폴더)")
    ap.add_argument("--no-ui", action="store_true", help="테두리와 정지 버튼을 띄우지 않는다(--region과 --seconds가 있어야 한다)")
    ap.add_argument("--no-open", action="store_true", help="끝난 뒤 탐색기로 파일을 보여 주지 않는다")
    a = ap.parse_args()

    import tkinter as tk

    if a.fps <= 0:
        raise SystemExit("--fps는 0보다 커야 합니다.")
    if a.region:
        try:
            region = tuple(int(v) for v in a.region.split(","))
        except ValueError:
            region = ()
        if len(region) != 4:
            raise SystemExit("--region은 X,Y,W,H 네 숫자입니다(예: 100,100,920,600).")
    elif a.last:
        try:
            region = tuple(json.loads(STATE.read_text(encoding="utf-8"))["region"])
        except Exception:
            raise SystemExit("지난번에 고른 영역이 없습니다. --last 없이 한 번 고르세요.")
    else:
        region = pick_region(tk, "찍을" if a.image else "녹화할")
        if not region:
            print("취소했습니다.")
            return
        time.sleep(0.2)  # 덮개가 화면에서 사라질 때까지
    asked, region = region, clip_region(region, monitors())
    if not region:
        raise SystemExit(f"영역 {asked[2]}x{asked[3]} (왼쪽 위 {asked[0]},{asked[1]})이 화면 밖입니다." + (" 모니터 구성이 바뀌었으면 --last 없이 다시 고르세요." if a.last else ""))
    if region != asked:
        print("화면 밖으로 나간 부분은 잘라 냈습니다.", flush=True)
    STATE.write_text(json.dumps({"region": region}), encoding="utf-8")

    out = out_path(a.out, a.image)
    if a.image:
        print(f"영역 {region[2]}x{region[3]} (왼쪽 위 {region[0]},{region[1]})", flush=True)
        try:
            im = ImageGrab.grab(bbox=(region[0], region[1], region[0] + region[2], region[1] + region[3]), all_screens=True, include_layered_windows=True).convert("RGB")
        except Exception:
            raise SystemExit("화면을 읽지 못했습니다.")
        copied = copy_image(im)  # 누르는 데 1초쯤 걸릴 수 있다(전체 화면) — 바로 붙여 넣을 수 있게 클립보드부터 채운다
        try:
            info = save_image(im, out)
        except Exception as e:
            raise SystemExit(f"실패: {e}")
        print(f"{info['path']}\n이미지 · {info['size'][0]}x{info['size'][1]} · {info['kb']}KB" + (" · 클립보드에 복사" if copied else ""), flush=True)
        if not copied:
            print("클립보드에 복사하지 못했습니다(다른 프로그램이 클립보드를 쓰고 있을 수 있습니다).", flush=True)
        if not a.no_open:
            subprocess.Popen(["explorer", "/select,", info["path"]])
        return
    rec = Recorder(region, fps=a.fps, cursor=not a.no_cursor, clicks=not a.no_clicks)
    save = lambda: rec.save(out, quality=a.quality, max_width=a.max_width, lead=a.lead, tail=a.tail, max_still=a.max_still, dump=out.with_name(out.stem + "-frames") if a.frames else None)
    print(f"영역 {region[2]}x{region[3]} (왼쪽 위 {region[0]},{region[1]}) · 정지 {a.key.upper()}", flush=True)

    if a.no_ui:
        if not a.seconds:
            raise SystemExit("--no-ui에는 --seconds가 있어야 합니다.")
        threading.Timer(a.seconds, rec.stop.set).start()
        rec.run()
        try:
            info = save()
        except Exception as e:
            raise SystemExit(f"실패: {e}")
    else:
        r = record_with_ui(tk, rec, a.key, a.seconds, save)
        if r["error"]:
            raise SystemExit(f"실패: {r['error']}")
        if r["cancel"]:
            print("취소했습니다.")
            return
        info = r["info"]
    if rec.error:
        print(f"화면을 못 찍은 순간이 있었습니다({rec.missed}번, {rec.error}). 그때까지와 그 뒤에 찍힌 것만 담았습니다.", flush=True)
    print(f"{info['path']}\n{info['seconds']}초 · {info['frames']}프레임 · {info['size'][0]}x{info['size'][1]} · {info['kb']}KB", flush=True)
    if not a.no_open:
        subprocess.Popen(["explorer", "/select,", info["path"]])


if __name__ == "__main__":
    try:
        main()
    except SystemExit as e:
        # 창 없이 띄웠으면(바로가기 · screen2webp.cmd) 터미널이 없어 오류가 안 보인다 — 창으로 알린다.
        # 그때는 sys.stderr가 None이다(pythonw). 출력을 파이프로 받는 스크립트에서 불렀을 때는 창을 띄우지 않는다(창이 닫힐 때까지 멈춘다).
        if isinstance(e.code, str) and sys.stderr is None:
            user32.MessageBoxW(None, e.code, "screen2webp", 0x10)
        raise
    except Exception as e:
        if sys.stderr is None:
            user32.MessageBoxW(None, f"예기치 못한 오류: {type(e).__name__}: {e}", "screen2webp", 0x10)
        raise
