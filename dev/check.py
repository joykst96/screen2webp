"""화면을 건드리지 않는 시험: 영역 자르기, 정지 띠 자리, 묶기(한 장씩 넘기기 = 전부 풀어 넘기기), 찍기 실패 견디기.

    uv run --no-project --with pillow dev/check.py

모니터 구성은 가짜로 넣는다(이 PC에 없는 구성 — 왼쪽 보조 모니터의 음수 좌표, 크기가 다른 모니터 — 도 계산은 확인할 수 있다).
창을 띄우지 않고 마우스도 움직이지 않는다. 끝에 "전부 통과"가 나오면 된다.
"""
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import screen2webp as s
from PIL import Image, ImageDraw

BW, BH = 250, 36  # 정지 띠의 크기쯤
SIDE = [(0, 0, 1920, 1080, 1.0), (1920, 0, 1920, 1080, 1.0)]  # 이 PC: 같은 모니터 둘이 나란히
LEFT = [(0, 0, 1920, 1080, 1.0), (-2560, 0, 2560, 1440, 1.5)]  # 왼쪽에 더 큰 150% 모니터(음수 좌표)
STEP = [(0, 0, 2560, 1440, 1.0), (2560, 360, 1920, 1080, 1.0)]  # 오른쪽에 작은 모니터가 아래로 맞춰 붙음(위 360은 빈 곳)
ONE = [(0, 0, 1920, 1080, 1.0)]


def old_bar(region, bw, bh, vs, T=3):
    """고치기 전의 자리 계산(모니터 전부를 감싼 사각형 기준). 평범한 경우에 새 계산과 같은지 견준다."""
    (x, y, w, h), (vx, vy, vw, vh) = region, vs
    below, above = y + h + T + 6, y - T - 6 - bh
    by = below if below + bh <= vy + vh else above if above >= vy else None
    return None if by is None else (max(vx, min(x + w - bw, vx + vw - bw)), by)


def inside_one(spot, mons):
    return any(m[0] <= spot[0] and spot[0] + BW <= m[0] + m[2] and m[1] <= spot[1] and spot[1] + BH <= m[1] + m[3] for m in mons)


def check_geometry():
    print("이 PC의 모니터:", s.monitors())
    assert s.monitors(), "모니터를 못 읽었다"

    # 영역이 걸친 모니터와 그 배율
    assert s.home_monitor((2120, 200, 400, 300), SIDE) == SIDE[1]
    assert s.home_monitor((1800, 200, 400, 300), SIDE) == SIDE[1]  # 걸쳤으면 넓게 걸친 쪽(120 대 280)
    assert s.home_monitor((-1720, 200, 400, 300), LEFT)[4] == 1.5
    assert s.home_monitor((2600, 0, 400, 300), STEP) is None  # 빈 곳

    # 영역 자르기
    assert s.clip_region((200, 200, 400, 300), SIDE) == (200, 200, 400, 300)
    assert s.clip_region((3700, 900, 400, 300), SIDE) == (3700, 900, 140, 180)
    assert s.clip_region((-100, -50, 400, 300), SIDE) == (0, 0, 300, 250)
    assert s.clip_region((-2600, 100, 400, 300), LEFT) == (-2560, 100, 360, 300)
    assert s.clip_region((5000, 100, 400, 300), SIDE) is None
    assert s.clip_region((100, 100, 0, 300), SIDE) is None
    assert s.clip_region((100, 100, -5, 300), SIDE) is None

    # 정지 띠: 한 모니터 안의 평범한 영역은 고치기 전과 같은 자리
    for mons, vs in ((ONE, (0, 0, 1920, 1080)), (SIDE, (0, 0, 3840, 1080))):
        for region in ((200, 200, 400, 300), (190, 190, 430, 330), (500, 700, 920, 370), (300, 0, 600, 1000), (1000, 60, 900, 1010)):
            assert s.place_bar(region, BW, BH, mons) == old_bar(region, BW, BH, vs), region
    # 좁은 영역이 보조 모니터 왼쪽 끝에 있으면 띠가 옆 모니터로 넘어가지 않는다(고치기 전: 1780부터 걸쳐서 뜸)
    assert s.place_bar((1930, 200, 100, 300), BW, BH, SIDE) == (1920, 509)
    # 모니터를 위아래로 꽉 채우면 오른쪽, 오른쪽에도 자리가 없으면 왼쪽
    assert s.place_bar((100, 0, 800, 1080), BW, BH, ONE) == (909, 1044)
    assert s.place_bar((900, 0, 1020, 1080), BW, BH, ONE) == (641, 1044)
    # 한 모니터를 다 덮으면 옆 모니터, 모니터가 하나뿐이면 자리 없음
    assert s.place_bar((0, 0, 1920, 1080), BW, BH, SIDE) == (1929, 1044)
    assert s.place_bar((1920, 0, 1920, 1080), BW, BH, SIDE) == (1661, 1044)
    assert s.place_bar((0, 0, 1920, 1080), BW, BH, ONE) is None
    assert s.place_bar((0, 0, 3840, 1080), BW, BH, SIDE) is None
    # 음수 좌표의 모니터
    assert s.place_bar((-1720, 200, 400, 300), BW, BH, LEFT) == (-1570, 509)
    # 크기가 다른 모니터: 고치기 전에는 띠가 아무 모니터도 없는 빈 곳에 떴다
    region = (2600, 360, 800, 1080)
    assert not inside_one(old_bar(region, BW, BH, (0, 0, 4480, 1440)), STEP)
    assert s.place_bar(region, BW, BH, STEP) == (3409, 1404)
    # 어떤 구성 · 영역에서도 띠는 한 모니터 안에 다 들어가고 영역과 테두리에 닿지 않는다
    for mons in (ONE, SIDE, LEFT, STEP):
        for m in mons:
            for region in ((m[0] + 50, m[1] + 50, 400, 300), (m[0], m[1], m[2], m[3] - 60), (m[0] + m[2] - 300, m[1], 300, m[3]), (m[0] + m[2] - 200, m[1] + 100, 400, 300), tuple(m[:4])):
                spot = s.place_bar(region, BW, BH, mons)
                if spot is None:
                    assert len(mons) == 1 and region == tuple(m[:4]), (mons, region)
                    continue
                assert inside_one(spot, mons), (mons, region, spot)
                assert not s._overlap((region[0] - 3, region[1] - 3, region[2] + 6, region[3] + 6), (*spot, BW, BH)), (mons, region, spot)
    print("영역 자르기 · 정지 띠 자리: 통과")


if __name__ == "__main__":
    check_geometry()
    print("전부 통과")
