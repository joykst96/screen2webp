"""이미지 한 장 찍기(--image)의 시험. 영역을 숫자로 주므로 화면을 건드리지 않는다(마우스 · 포커스 그대로).

    uv run --no-project --with pillow dev/image.py 2120,200,400,300       # Rust판
    uv run --no-project --with pillow dev/image.py 2120,200,400,300 py    # 파이썬판

클립보드를 쓴다. 들어 있던 것이 글자나 그림이면 끝난 뒤 되돌리고, 그 밖의 것(파일 등)이면 되돌리지 못한다고 알린다.
~/.screen2webp.json(지난 영역)은 시험 앞에 베껴 두었다가 되돌린다.

보는 것(webp 파일 · png 파일 · 폴더, 세 번 찍는다):
  - 출력 글자("이미지 · WxH · NKB · 클립보드에 복사"), 종료 코드
  - 파일이 한 장짜리 무손실이고(webp면 VP8L) 크기가 영역과 같다
  - 클립보드의 그림이 파일을 푼 것과 픽셀까지 같다(프로그램이 끝난 뒤에 읽는다 — 끝나도 남아 있어야 한다)
  - 폴더를 주면 img-날짜-시각.webp가 생긴다
참고로 찍는 것(틀려도 실패로 치지 않는다):
  - 바로 뒤에 Pillow로 같은 영역을 찍은 것과 픽셀이 같은가(그사이 화면이 바뀌면 다르다 — 가만히 있는 영역으로 본다)
  - webp 파일이 Pillow의 `save(lossless=True, quality=75, method=4)`와 바이트까지 같은가
"""
import ctypes
import io
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageGrab

import clip

ctypes.windll.shcore.SetProcessDpiAwareness(2)

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "release" / "screen2webp.exe"
STATE = Path.home() / ".screen2webp.json"
OUT = Path(tempfile.mkdtemp(prefix="screen2webp-image-"))
region = sys.argv[1]
x, y, w, h = (int(v) for v in region.split(","))
py = "py" in sys.argv[2:]
cmd = ["uv", "run", str(ROOT / "screen2webp.py")] if py else [str(EXE)]
bad = []


def check(ok, what):
    print(("  ok   " if ok else "  실패 ") + what)
    if not ok:
        bad.append(what)


def shoot(name, given):
    """한 번 찍고 본다. given은 명령줄에 줄 저장할 곳, 돌려주는 것은 생긴 파일"""
    print(f"[{name}]")
    clip.put_text("screen2webp 시험")  # 앞에서 넣은 그림이 남아 통과하지 않게
    t = time.perf_counter()
    p = subprocess.run([*cmd, str(given), "--image", "--region", region, "--no-open"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace", timeout=120)
    took = time.perf_counter() - t
    ref = ImageGrab.grab(bbox=(x, y, x + w, y + h), all_screens=True, include_layered_windows=True).convert("RGB")
    copied = clip.image()
    lines = p.stdout.strip().splitlines()
    print("  " + "\n  ".join(lines))
    print(f"  참고 끝날 때까지 {took:.2f}초")
    check(p.returncode == 0, f"종료 코드 0 (나온 값 {p.returncode})")
    check(len(lines) >= 3 and lines[0] == f"영역 {w}x{h} (왼쪽 위 {x},{y})" and lines[2].startswith(f"이미지 · {w}x{h} · ") and lines[2].endswith("KB · 클립보드에 복사"), "출력 글자")
    path = Path(lines[1]) if len(lines) >= 2 else given
    if not path.is_file():
        check(False, f"파일이 생겼다: {path}")
        return path
    with Image.open(path) as im:
        frames, fmt, pixels = getattr(im, "n_frames", 1), im.format, im.convert("RGB")
    check(pixels.size == (w, h) and frames == 1, f"한 장 · {w}x{h} (나온 것 {frames}장 · {pixels.size[0]}x{pixels.size[1]})")
    data = path.read_bytes()
    if path.suffix.lower() == ".png":
        check(fmt == "PNG", "PNG 파일")
    else:
        check(fmt == "WEBP" and data[12:16] == b"VP8L", "무손실 webp(VP8L)")
        b = io.BytesIO()
        pixels.save(b, "WEBP", lossless=True, quality=75, method=4)
        print(f"  참고 Pillow로 같은 픽셀을 누른 것과 바이트가 {'같다' if b.getvalue() == data else '다르다'} ({len(data)} · {len(b.getvalue())}바이트)")
    check(copied is not None and copied.size == (w, h) and copied.tobytes() == pixels.tobytes(), "클립보드의 그림이 파일과 픽셀까지 같다" + ("" if copied else " (클립보드에 그림이 없다)"))
    print(f"  참고 바로 뒤에 Pillow로 찍은 화면과 픽셀이 {'같다' if ref.tobytes() == pixels.tobytes() else '다르다(그사이 화면이 바뀌었을 수 있다)'}")
    return path


# 들어 있던 것을 챙겨 둔다
restore = clip.keep()
had_state = STATE.read_bytes() if STATE.exists() else None
try:
    shoot("webp 파일", OUT / "shot.webp")
    shoot("png 파일", OUT / "shot.png")
    made = shoot("폴더", OUT / "folder")
    check(made.parent == OUT / "folder" and made.name.startswith("img-") and made.suffix == ".webp", f"폴더를 주면 img-날짜-시각.webp ({made.name})")
    state = STATE.read_text(encoding="utf-8") if STATE.exists() else ""
    check(f"[{x}, {y}, {w}, {h}]" in state, f"지난 영역이 적혔다 ({state})")
finally:
    if had_state is None:
        STATE.unlink(missing_ok=True)
    else:
        STATE.write_bytes(had_state)
    restore()
print("결과 폴더:", OUT)
if bad:
    raise SystemExit(f"실패 {len(bad)}개")
print("모두 통과")
shutil.rmtree(OUT, ignore_errors=True)
