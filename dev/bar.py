"""빨간 테두리 · 정지 띠가 뜨는 녹화를 3초 돌리고 도중의 둘레를 찍는다. 마우스는 건드리지 않고 포커스도 가져가지 않는다.

    uv run --no-project --with pillow dev/bar.py 2120,200,400,300              # 영역 X,Y,W,H
    uv run --no-project --with pillow dev/bar.py 2120,200,400,300 hold         # F9를 먼저 잡아 둔다(단축키 등록 실패 흐름)
    uv run --no-project --with pillow dev/bar.py 0,0,3840,1080 hold noseconds  # 멈출 길이 없는 경우: 시작하지 않고 끝나야 한다
    uv run --no-project --with pillow dev/bar.py 2120,200,400,300 py           # 파이썬판

결과는 임시 폴더에 남는다: bar.webp, bar-frames\\, during.png(영역 둘레 200픽셀까지).
볼 것: during.png에서 테두리와 띠가 영역 밖에 있고 띠가 화면 안에 다 들어오는가, 프레임에 띠가 찍히지 않았는가,
끝에 "포커스 그대로: True"가 나오는가(False면 그사이 사용자가 창을 바꿨을 수도 있다 — 창 클래스 이름을 본다).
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
u.GetForegroundWindow.restype = ctypes.c_void_p
HERE = Path(__file__).resolve().parent
OUT = Path(tempfile.mkdtemp(prefix="screen2webp-bar-"))
region, flags = sys.argv[1], sys.argv[2:]
x, y, w, h = (int(v) for v in region.split(","))
tool = ["uv", "run", str(HERE.parent / "screen2webp.py")] if "py" in flags else [str(HERE.parent / "target" / "release" / "screen2webp.exe")]


def fg():
    hwnd = u.GetForegroundWindow() or 0
    b = ctypes.create_unicode_buffer(80)
    u.GetClassNameW(ctypes.c_void_p(hwnd), b, 80)
    return f"{hwnd:#x}:{b.value}"


if "hold" in flags:
    print("F9 잡음:", bool(u.RegisterHotKey(None, 7, 0x4000, 0x78)))
before = fg()
p = subprocess.Popen(tool + [str(OUT / "bar.webp"), "--region", region, "--no-open", "--frames"] + ([] if "noseconds" in flags else ["--seconds", "3"]), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
time.sleep(2.2)
if p.poll() is None:
    ImageGrab.grab(bbox=(x - 200, y - 200, x + w + 200, y + h + 200), all_screens=True, include_layered_windows=True).save(OUT / "during.png")
during = fg()
try:
    out, _ = p.communicate(timeout=90)
except subprocess.TimeoutExpired:
    p.kill()
    out = "시간 초과"
print(out)
after = fg()
print("종료 코드:", p.returncode, "· 포커스 그대로:", before == during == after, "·", before, "→", during, "→", after)
print("결과 폴더:", OUT)
if "hold" in flags:
    u.UnregisterHotKey(None, 7)
