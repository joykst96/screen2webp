"""손으로 하는 흐름의 시험: screen2webp를 띄우고 마우스 끌기 · 누르기 · F9를 흉내 낸다.

    uv run --no-project --with pillow dev/drive.py        # Rust판(target\release\screen2webp.exe)
    uv run --no-project --with pillow dev/drive.py py     # 파이썬판(screen2webp.py)

**약 10초 동안 화면 왼쪽 위에 시험 창(dev/anim.py)이 뜨고 실제 마우스가 저절로 움직인다.** 돌리기 전에 사용자에게 알린다.
Rust판은 고른 뒤 기다리므로, 고른 영역의 안쪽을 잡아 (+20,+10) 옮기고 녹화 띠의 녹화 단추를 실제 마우스로 누른다.
결과는 임시 폴더에 남는다: drive.webp, drive-frames\\(프레임), overlay.png · drag.png · recording.png(도중의 화면), Rust판은 picked.png · moved.png도.
기대: Rust판은 "영역 430x330 (왼쪽 위 210,200)", 파이썬판은 "영역 430x330 (왼쪽 위 190,190)"이 찍히고,
recording.png에 빨간 테두리와 정지 띠가 보이고, 프레임에 커서와 누를 때의 빨간 고리가 있다.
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
HERE = Path(__file__).resolve().parent
OUT = Path(tempfile.mkdtemp(prefix="screen2webp-drive-"))

anim = subprocess.Popen(["uv", "run", "--no-project", str(HERE / "anim.py"), "12"])
time.sleep(1.5)
EXE = HERE.parent / "target" / "release" / "screen2webp.exe"
RUST = "py" not in sys.argv[1:]
u.FindWindowW.restype = ctypes.c_void_p
u.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p]
tool = [str(EXE)] if RUST else ["uv", "run", str(HERE.parent / "screen2webp.py")]
p = subprocess.Popen(tool + [str(OUT / "drive.webp"), "--no-open", "--frames"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
time.sleep(2.5)  # 덮개가 뜰 때까지
grab = lambda name: ImageGrab.grab(bbox=(0, 0, 900, 700), all_screens=True).save(OUT / name)
grab("overlay.png")
old = wintypes.POINT()
u.GetCursorPos(ctypes.byref(old))


def move(x, y):
    u.SetCursorPos(x, y)
    time.sleep(0.03)


move(190, 190)
u.mouse_event(2, 0, 0, 0, 0)  # 왼쪽 버튼 누름
time.sleep(0.1)
for i in range(1, 11):
    move(190 + 43 * i, 190 + 33 * i)
grab("drag.png")
u.mouse_event(4, 0, 0, 0, 0)  # 뗌 — 영역 (190,190) 430x330
if RUST:
    # Rust판은 고른 뒤 기다린다: 안쪽(밝게 뚫린 곳)을 잡아 (+20,+10) 옮기고, 녹화 띠의 녹화 단추를 누른다
    time.sleep(0.6)
    grab("picked.png")
    move(400, 350)
    u.mouse_event(2, 0, 0, 0, 0)
    time.sleep(0.1)
    for i in range(1, 6):
        move(400 + 4 * i, 350 + 2 * i)
    u.mouse_event(4, 0, 0, 0, 0)  # 영역 (210,200) 430x330
    time.sleep(0.5)
    grab("moved.png")
    go = u.FindWindowW("screen2webp.go", None)
    rc = wintypes.RECT()
    u.GetWindowRect(ctypes.c_void_p(go), ctypes.byref(rc))
    move(rc.left + 20, (rc.top + rc.bottom) // 2)
    time.sleep(0.2)
    u.mouse_event(2, 0, 0, 0, 0)
    time.sleep(0.1)
    u.mouse_event(4, 0, 0, 0, 0)
time.sleep(1.2)  # 녹화 시작
for i in range(10):
    move(250 + 20 * i, 420)
u.mouse_event(2, 0, 0, 0, 0)  # 영역 안에서 한 번 누르기(빨간 고리)
time.sleep(0.4)
u.mouse_event(4, 0, 0, 0, 0)
time.sleep(0.6)
grab("recording.png")
time.sleep(1.0)
u.keybd_event(0x78, 0, 0, 0)  # F9
u.keybd_event(0x78, 0, 2, 0)
u.SetCursorPos(old.x, old.y)
try:
    out, _ = p.communicate(timeout=60)
except subprocess.TimeoutExpired:
    p.kill()
    out = "시간 초과 — 정지 단축키가 먹지 않았다"
print(out)
print("결과 폴더:", OUT)
anim.kill()
