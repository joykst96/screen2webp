"""영역 고르기 화면(Rust판)의 시험. 실제 마우스는 건드리지 않고, 덮개 창에 마우스 · 글쇠 메시지를 직접 보낸다.

    uv run --no-project --with pillow dev/pick.py rect 2120 200 2520 500   # (2120,200)에서 (2520,500)까지 끌기
    uv run --no-project --with pillow dev/pick.py window 2500 500          # 그 점에 있는 창
    uv run --no-project --with pillow dev/pick.py screen 2500 500          # 그 점이 있는 모니터
    uv run --no-project --with pillow dev/pick.py esc                      # 취소

**화면이 2~3초 어두워지고 그동안 덮개가 포커스를 가져간다.** 돌리기 전에 사용자에게 알린다.
고른 뒤 1.5초 녹화한다. 결과는 임시 폴더에 남는다: pick.webp, pick-frames\\, during.png(고르는 도중의 화면 전체).
보낸 메시지는 창의 처리 함수로 바로 가므로 "실제 마우스가 그 자리를 눌렀을 때 덮개가 받는가"는 이 시험으로 알 수 없다
(그건 dev/drive.py나 손으로 본다).
"""
import ctypes
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import ImageGrab

ctypes.windll.shcore.SetProcessDpiAwareness(2)
u = ctypes.windll.user32
u.FindWindowW.restype = ctypes.c_void_p
u.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
u.IsWindowVisible.argtypes = [ctypes.c_void_p]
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


def shot():
    ImageGrab.grab(all_screens=True, include_layered_windows=True).save(OUT / "during.png")


if how == "rect":
    x0, y0, x1, y1 = pts
    post(WM_LBUTTONDOWN, 1, x0, y0)
    post(WM_MOUSEMOVE, 1, (x0 + x1) // 2, (y0 + y1) // 2)
    post(WM_MOUSEMOVE, 1, x1, y1)
    shot()
    post(WM_LBUTTONUP, 0, x1, y1)
elif how in ("window", "screen"):
    post(WM_KEYDOWN, 0x32 if how == "window" else 0x33)  # 글쇠 2 · 3
    post(WM_MOUSEMOVE, 0, pts[0], pts[1])
    shot()
    post(WM_LBUTTONDOWN, 1, pts[0], pts[1])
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
