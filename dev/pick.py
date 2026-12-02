"""영역 고르기 화면(Rust판)의 시험. 실제 마우스는 건드리지 않고, 덮개 창에 마우스 · 글쇠 메시지를 직접 보낸다.

    uv run --no-project --with pillow dev/pick.py rect 2120 200 2520 500   # (2120,200)에서 (2520,500)까지 끌고 Enter
    uv run --no-project --with pillow dev/pick.py adjust 2120 200 2520 500 # 끌어 고른 뒤 옮기고 크기를 고치고 녹화 단추
    uv run --no-project --with pillow dev/pick.py window 2500 500          # 그 점에 있는 창
    uv run --no-project --with pillow dev/pick.py screen 2500 500          # 그 점이 있는 모니터
    uv run --no-project --with pillow dev/pick.py last                     # 띠의 "지난 영역" 단추(~/.screen2webp.json의 영역)
    uv run --no-project --with pillow dev/pick.py fps 2120 200 2520 500    # 고른 뒤 프레임 수를 15로 올리고, 움직이는 시험 창을 4초 녹화
    uv run --no-project --with pillow dev/pick.py image 2120 200 2520 500  # 위쪽 띠의 이미지 단추를 누르고 끌기 — 놓으면 바로 이미지 한 장
    uv run --no-project --with pillow dev/pick.py imagekey 2120 200 2520 500   # Tab으로 이미지를 고르고 끌기
    uv run --no-project --with pillow dev/pick.py imageonly 2120 200 2520 500  # --image로 띄워(이미지를 고른 채로 뜬다) 끌기
    uv run --no-project --with pillow dev/pick.py imagewin 2500 500        # Tab · 글쇠 2, 그 점에 있는 창을 눌러 바로 이미지
    uv run --no-project --with pillow dev/pick.py imagelast                # Tab, 띠의 "지난 영역" 단추 — 바로 이미지
    uv run --no-project --with pillow dev/pick.py back 2120 200 2520 500   # 이미지로 갔다가 동영상으로 돌아와 끌기 — 기다렸다가 Enter로 녹화
    uv run --no-project --with pillow dev/pick.py esc                      # 취소

**화면이 3~5초 어두워지고 그동안 덮개가 포커스를 가져간다.** 돌리기 전에 사용자에게 알린다.
고른 뒤에는 녹화 띠가 뜨고 기다리는지(테두리가 아직 없는지) 보고, Enter나 녹화 단추로 시작해 1.5초 녹화한다.
결과는 임시 폴더에 남는다: pick.webp, pick-frames\\, during.png(고르는 도중의 화면 전체), picked.png(고른 뒤 기다리는 화면).
보낸 메시지는 창의 처리 함수로 바로 가므로 "실제 마우스가 그 자리를 눌렀을 때 덮개가 받는가"는 이 시험으로 알 수 없다
(그건 dev/drive.py나 손으로 본다). Shift · Ctrl과 함께 누르는 화살표 글쇠도 볼 수 없다(글쇠 상태는 실제 자판을 따른다).
fps는 `--fps 8`로 띄워 + 넷 · − 하나(8 → 10 → 12 → 15 → 20 → 15)를 누른다. 기대: 프레임 간격이 약 0.067초(8이면 0.125초),
~/.screen2webp.json에 "fps": 15가 적힌다. 영역 안에 시험 창(dev/anim.py)이 6초쯤 뜬다.
image로 시작하는 것들은 고르는 대로(Enter 없이, 녹화 띠도 뜨지 않고) 끝나 pick.webp에 이미지 한 장이 남아야 한다: 한 장짜리
무손실이고, 클립보드의 그림과 픽셀까지 같고, 끝난 뒤 다시 찍은 화면과 같다(덮개 · 위쪽 띠가 찍히지 않았다 — 가만히 있는 영역으로 본다).
찍힌 영역은 출력의 "영역 WxH (왼쪽 위 X,Y)"에서 읽는다. 클립보드에 들어 있던 글자 · 그림은 끝난 뒤 되돌린다.
위쪽 띠의 이미지 단추는 배율 100%에서 띠의 왼쪽에서 140픽셀쯤이다(동영상 6~96, 이미지 98~188).
"""
import ctypes
import re
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

from PIL import Image, ImageGrab

import clip

ctypes.windll.shcore.SetProcessDpiAwareness(2)
u = ctypes.windll.user32
u.FindWindowW.restype = ctypes.c_void_p
u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
u.IsWindowVisible.argtypes = [ctypes.c_void_p]
u.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p]
EXE = Path(__file__).resolve().parent.parent / "target" / "release" / "screen2webp.exe"
OUT = Path(tempfile.mkdtemp(prefix="screen2webp-pick-"))
how, pts = sys.argv[1], [int(v) for v in sys.argv[2:6]]
vx, vy = u.GetSystemMetrics(76), u.GetSystemMetrics(77)
WM_KEYDOWN, WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP = 0x100, 0x200, 0x201, 0x202

extra = ["--seconds", "4", "--fps", "8"] if how == "fps" else ["--seconds", "1.5", "--image"] if how == "imageonly" else ["--seconds", "1.5"]
IMAGE = how.startswith("image")
restore = clip.keep() if IMAGE else None
if IMAGE:
    clip.put_text("screen2webp 시험")  # 앞서 들어 있던 그림으로 통과하지 않게
p = subprocess.Popen([str(EXE), str(OUT / "pick.webp"), *extra, "--no-open", "--frames"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
ov = None
for _ in range(40):
    time.sleep(0.1)
    ov = u.FindWindowW("screen2webp.pick", None)
    if ov and u.IsWindowVisible(ov):
        break
else:
    p.kill()
    raise SystemExit("덮개 창이 뜨지 않았다")
time.sleep(0.4)


def post(msg, w, x=None, y=None):
    """덮개 창에 메시지를 보낸다. (x, y)는 화면 좌표"""
    u.PostMessageW(ov, msg, w, 0 if x is None else ((y - vy) & 0xFFFF) << 16 | ((x - vx) & 0xFFFF))
    time.sleep(0.25)


def shot(name="during.png"):
    ImageGrab.grab(all_screens=True, include_layered_windows=True).save(OUT / name)


def drag(x0, y0, x1, y1):
    post(WM_LBUTTONDOWN, 1, x0, y0)
    post(WM_MOUSEMOVE, 1, (x0 + x1) // 2, (y0 + y1) // 2)
    post(WM_MOUSEMOVE, 1, x1, y1)
    post(WM_LBUTTONUP, 0, x1, y1)


def tool_click(x, from_right=False):
    """위쪽 띠의 단추를 누른다. x는 띠의 왼쪽(from_right면 오른쪽)에서 잰 자리"""
    tool = u.FindWindowW("screen2webp.tool", None)
    rc = wintypes.RECT()
    u.GetWindowRect(ctypes.c_void_p(tool), ctypes.byref(rc))
    u.PostMessageW(tool, WM_LBUTTONUP, 0, 20 << 16 | (rc.right - rc.left - x if from_right else x))
    time.sleep(0.25)


def gone():
    """이미지: 고르자마자 덮개가 닫혔어야 한다(녹화 띠가 뜨고 기다리면 안 된다)"""
    time.sleep(0.8)
    print("고르자마자 끝남:", "예" if not u.IsWindowVisible(ov) and not u.FindWindowW("screen2webp.border", None) else "아니오 — 덮개가 아직 떠 있거나 녹화를 시작했다")


def waiting():
    """고른 뒤: 녹화 띠가 떠 있고 녹화(빨간 테두리)는 아직 시작하지 않았어야 한다"""
    time.sleep(0.8)
    go = u.FindWindowW("screen2webp.go", None)
    rc = wintypes.RECT()
    u.GetWindowRect(ctypes.c_void_p(go), ctypes.byref(rc))
    print("녹화 띠:", "보임" if go and u.IsWindowVisible(go) else "안 보임", (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
    print("기다리는 중:", "예" if p.poll() is None and not u.FindWindowW("screen2webp.border", None) else "아니오 — 벌써 녹화를 시작했거나 끝났다")
    shot("picked.png")
    return go


if how == "rect":
    x0, y0, x1, y1 = pts
    post(WM_LBUTTONDOWN, 1, x0, y0)
    post(WM_MOUSEMOVE, 1, (x0 + x1) // 2, (y0 + y1) // 2)
    post(WM_MOUSEMOVE, 1, x1, y1)
    shot()
    post(WM_LBUTTONUP, 0, x1, y1)
    waiting()
    post(WM_KEYDOWN, 0x0D)  # Enter
elif how == "adjust":
    x0, y0, x1, y1 = pts
    w, h = x1 - x0, y1 - y0
    drag(x0, y0, x1, y1)
    drag(x0 + w // 2, y0 + h // 2, x0 + w // 2 + 50, y0 + h // 2 + 40)  # 안쪽을 잡아 (+50,+40) 옮기기
    x0, y0 = x0 + 50, y0 + 40
    post(WM_LBUTTONDOWN, 1, x0 + w - 1, y0 + h - 1)  # 오른쪽 아래 모서리를 (+30,+20)
    post(WM_MOUSEMOVE, 1, x0 + w + 29, y0 + h + 19)
    shot()
    post(WM_LBUTTONUP, 0, x0 + w + 29, y0 + h + 19)
    w, h = w + 30, h + 20
    drag(x0, y0 + h // 2, x0 - 20, y0 + h // 2 + 77)  # 왼쪽 가장자리를 -20(세로로 움직인 것은 무시된다)
    x0, w = x0 - 20, w + 20
    drag(x0 - 300, y0 - 150, x0 - 297, y0 - 148)  # 바깥에서 너무 작게 끌기 — 고른 영역이 그대로 남아야 한다
    post(WM_KEYDOWN, 0x27)  # 화살표 → 한 픽셀
    post(WM_KEYDOWN, 0x28)  # 화살표 ↓ 한 픽셀
    print(f"기대: 영역 {w}x{h} (왼쪽 위 {x0 + 1},{y0 + 1})")
    go = waiting()
    u.PostMessageW(go, WM_LBUTTONUP, 0, 15 << 16 | 15)  # 녹화 단추
elif how in ("window", "screen"):
    post(WM_KEYDOWN, 0x32 if how == "window" else 0x33)  # 글쇠 2 · 3
    post(WM_MOUSEMOVE, 0, pts[0], pts[1])
    shot()
    post(WM_LBUTTONDOWN, 1, pts[0], pts[1])
    waiting()
    post(WM_KEYDOWN, 0x0D)  # Enter
elif how == "last":
    # 띠의 "지난 영역" 단추(닫기 단추의 바로 왼쪽). 지난 영역이 적혀 있어야 단추가 있다
    tool_click(104, from_right=True)
    waiting()
    post(WM_KEYDOWN, 0x0D)  # Enter
elif how == "back":
    x0, y0, x1, y1 = pts
    tool_click(140)  # 이미지
    tool_click(50)  # 다시 동영상
    drag(x0, y0, x1, y1)
    waiting()
    post(WM_KEYDOWN, 0x0D)  # Enter
elif IMAGE:
    # 이미지를 고른다: 위쪽 띠의 단추 · Tab · (--image로 띄웠으면 이미 골라져 있다)
    if how == "image":
        tool_click(140)
    elif how != "imageonly":
        post(WM_KEYDOWN, 0x09)  # Tab
    if how == "imagewin":
        post(WM_KEYDOWN, 0x32)  # 글쇠 2: 창
        post(WM_MOUSEMOVE, 0, pts[0], pts[1])
        post(WM_LBUTTONDOWN, 1, pts[0], pts[1])
        shot()
        print("누르고 있는 동안:", "아직 떠 있다" if u.IsWindowVisible(ov) else "벌써 닫혔다 — 떼는 입력이 아래 창으로 간다")
        post(WM_LBUTTONUP, 0, pts[0], pts[1])
    elif how == "imagelast":
        shot()
        tool_click(104, from_right=True)
    else:
        x0, y0, x1, y1 = pts
        post(WM_LBUTTONDOWN, 1, x0, y0)
        post(WM_MOUSEMOVE, 1, (x0 + x1) // 2, (y0 + y1) // 2)
        post(WM_MOUSEMOVE, 1, x1, y1)
        shot()
        post(WM_LBUTTONUP, 0, x1, y1)
    gone()
elif how == "fps":
    x0, y0, x1, y1 = pts
    drag(x0, y0, x1, y1)
    for key in (0x6B, 0x6B, 0x6B, 0x6B, 0x6D):  # + 넷, − 하나
        post(WM_KEYDOWN, key)
    waiting()
    # 영역 안에 움직이는 시험 창(띄운 지 1~4초에 네모가 움직인다). 덮개보다 위에 뜬다
    anim = subprocess.Popen(["uv", "run", "--no-project", str(Path(__file__).resolve().parent / "anim.py"), "6", str(x0), str(y0)])
    time.sleep(1.2)
    post(WM_KEYDOWN, 0x0D)  # Enter
else:
    shot()
    post(WM_KEYDOWN, 0x1B)  # Esc
try:
    out, _ = p.communicate(timeout=60)
except subprocess.TimeoutExpired:
    u.PostMessageW(ov, 0x10, 0, 0)  # WM_CLOSE
    p.kill()
    out = "시간 초과"
print(out)
if how == "fps":
    anim.kill()
    ts = sorted(float(f.stem.split("-")[1]) for f in (OUT / "pick-frames").glob("*.png"))
    gaps = sorted(round(b - a, 2) for a, b in zip(ts, ts[1:]))
    print(f"프레임 {len(ts)}장 · 가장 짧은 간격 {gaps[0] if gaps else None}초 · 가운데 간격 {gaps[len(gaps) // 2] if gaps else None}초")
    print("지난 영역 파일:", (Path.home() / ".screen2webp.json").read_text(encoding="utf-8"))
if IMAGE:
    time.sleep(0.3)
    m = re.search(r"영역 (\d+)x(\d+) \(왼쪽 위 (-?\d+),(-?\d+)\)", out)
    w, h, x0, y0 = (int(v) for v in m.groups()) if m else (0, 0, 0, 0)
    x1, y1 = x0 + w, y0 + h
    if len(pts) == 4:
        print("끌어서 고른 영역:", "출력과 같다" if (x0, y0, x1, y1) == tuple(pts) else f"출력과 다르다 — 기대 {pts}")
    after = ImageGrab.grab(bbox=(x0, y0, x1, y1), all_screens=True, include_layered_windows=True).convert("RGB") if m else Image.new("RGB", (1, 1))
    copied = clip.image()
    restore()
    f = OUT / "pick.webp"
    if f.is_file():
        with Image.open(f) as im:
            frames, got = getattr(im, "n_frames", 1), im.convert("RGB")
        print(f"파일: {frames}장 · {got.size[0]}x{got.size[1]} · {'무손실' if f.read_bytes()[12:16] == b'VP8L' else '무손실이 아니다'} · 기대 {x1 - x0}x{y1 - y0}")
        print("클립보드의 그림:", "파일과 픽셀까지 같다" if copied is not None and copied.size == got.size and copied.tobytes() == got.tobytes() else "파일과 다르거나 없다")
        print("끝난 뒤 다시 찍은 화면:", "파일과 픽셀까지 같다(덮개가 찍히지 않았다)" if after.size == got.size and after.tobytes() == got.tobytes() else "파일과 다르다 — 덮개가 찍혔거나 그사이 화면이 바뀌었다")
    else:
        print("파일이 생기지 않았다:", f)
    print("녹화하지 않았다:", "예" if not (OUT / "pick-frames").exists() else "아니오 — 프레임 폴더가 있다")
print("종료 코드:", p.returncode, "· 결과 폴더:", OUT)
