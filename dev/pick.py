"""영역 고르기 화면(Rust판)의 시험. 실제 마우스는 건드리지 않고, 덮개 창에 마우스 · 글쇠 메시지를 직접 보낸다.

    uv run --no-project --with pillow dev/pick.py rect 2120 200 2520 500   # (2120,200)에서 (2520,500)까지 끌고 Enter
    uv run --no-project --with pillow dev/pick.py adjust 2120 200 2520 500 # 끌어 고른 뒤 옮기고 크기를 고치고 녹화 단추
    uv run --no-project --with pillow dev/pick.py window 2500 500          # 그 점에 있는 창
    uv run --no-project --with pillow dev/pick.py screen 2500 500          # 그 점이 있는 모니터
    uv run --no-project --with pillow dev/pick.py last                     # 띠의 "지난 영역" 단추(~/.screen2webp.json의 영역)
    uv run --no-project --with pillow dev/pick.py esc                      # 취소

**화면이 3~5초 어두워지고 그동안 덮개가 포커스를 가져간다.** 돌리기 전에 사용자에게 알린다.
고른 뒤에는 녹화 띠가 뜨고 기다리는지(테두리가 아직 없는지) 보고, Enter나 녹화 단추로 시작해 1.5초 녹화한다.
결과는 임시 폴더에 남는다: pick.webp, pick-frames\\, during.png(고르는 도중의 화면 전체), picked.png(고른 뒤 기다리는 화면).
보낸 메시지는 창의 처리 함수로 바로 가므로 "실제 마우스가 그 자리를 눌렀을 때 덮개가 받는가"는 이 시험으로 알 수 없다
(그건 dev/drive.py나 손으로 본다). Shift · Ctrl과 함께 누르는 화살표 글쇠도 볼 수 없다(글쇠 상태는 실제 자판을 따른다).
"""
import ctypes
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

from PIL import ImageGrab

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

p = subprocess.Popen([str(EXE), str(OUT / "pick.webp"), "--seconds", "1.5", "--no-open", "--frames"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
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
    tool = u.FindWindowW("screen2webp.tool", None)
    rc = wintypes.RECT()
    u.GetWindowRect(ctypes.c_void_p(tool), ctypes.byref(rc))
    u.PostMessageW(tool, WM_LBUTTONUP, 0, 20 << 16 | (rc.right - rc.left - 104))
    waiting()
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
print("종료 코드:", p.returncode, "· 결과 폴더:", OUT)
