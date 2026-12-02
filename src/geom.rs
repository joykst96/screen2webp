//! 자리 계산. 화면을 건드리지 않는 순수한 함수들이라 가짜 모니터 구성으로 시험한다(`cargo test`).

/// 화면 픽셀의 사각형(왼쪽 위와 크기)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        self.x <= px && px < self.right() && self.y <= py && py < self.bottom()
    }
    /// 둘레를 n만큼 넓힌 사각형
    pub fn grow(&self, n: i32) -> Rect {
        Rect::new(self.x - n, self.y - n, self.w + 2 * n, self.h + 2 * n)
    }
    /// 겹치는 부분. 겹치지 않으면 None
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let w = self.right().min(o.right()) - x;
        let h = self.bottom().min(o.bottom()) - y;
        (w > 0 && h > 0).then(|| Rect::new(x, y, w, h))
    }
    /// 겹치는 넓이
    pub fn overlap(&self, o: &Rect) -> i64 {
        self.intersect(o).map_or(0, |r| r.w as i64 * r.h as i64)
    }
}

/// 모니터 하나: 자리와 배율(1.0 = 100%)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub rect: Rect,
    pub work: Rect,
    pub scale: f64,
}

impl Monitor {
    #[cfg(test)]
    fn fake(x: i32, y: i32, w: i32, h: i32, scale: f64) -> Self {
        let rect = Rect::new(x, y, w, h);
        Self { rect, work: rect, scale }
    }
}

/// 영역이 가장 넓게 걸친 모니터. 어느 모니터에도 안 걸치면 None
pub fn home_monitor<'a>(region: &Rect, mons: &'a [Monitor]) -> Option<&'a Monitor> {
    // 넓이가 같으면 앞의 것(파이썬판의 max와 같다)
    let mut best: Option<(&Monitor, i64)> = None;
    for m in mons {
        let a = region.overlap(&m.rect);
        if a > 0 && best.map_or(true, |(_, b)| a > b) {
            best = Some((m, a));
        }
    }
    best.map(|(m, _)| m)
}

/// 모니터 전부를 감싼 사각형
pub fn bounds(mons: &[Monitor]) -> Rect {
    let x0 = mons.iter().map(|m| m.rect.x).min().unwrap_or(0);
    let y0 = mons.iter().map(|m| m.rect.y).min().unwrap_or(0);
    let x1 = mons.iter().map(|m| m.rect.right()).max().unwrap_or(0);
    let y1 = mons.iter().map(|m| m.rect.bottom()).max().unwrap_or(0);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// 모니터 밖으로 나간 부분을 잘라 낸 영역(밖은 검게 찍힌다). 화면에 걸친 데가 없으면 None
pub fn clip_region(region: &Rect, mons: &[Monitor]) -> Option<Rect> {
    if region.w <= 0 || region.h <= 0 || home_monitor(region, mons).is_none() {
        return None;
    }
    region.intersect(&bounds(mons))
}

/// 고른 영역을 잡아끌어 고친 결과. grip은 잡은 곳 — (가로, 세로)가 각각 -1(왼쪽 · 위 가장자리), 0, 1(오른쪽 · 아래 가장자리)이고
/// (0, 0)은 안쪽을 잡아 통째로 옮기는 것이다. (dx, dy)는 잡은 뒤에 움직인 거리.
///
/// bounds 밖으로 나가지 않는다. 가장자리는 맞은편을 넘어가지 않고 크기가 min에서 멈춘다(뒤집히지 않는다).
pub fn adjust(orig: &Rect, grip: (i32, i32), dx: i32, dy: i32, bounds: &Rect, min: i32) -> Rect {
    if grip == (0, 0) {
        let x = (orig.x + dx).min(bounds.right() - orig.w).max(bounds.x);
        let y = (orig.y + dy).min(bounds.bottom() - orig.h).max(bounds.y);
        return Rect::new(x, y, orig.w, orig.h);
    }
    let (mut l, mut t, mut r, mut b) = (orig.x, orig.y, orig.right(), orig.bottom());
    match grip.0 {
        -1 => l = (l + dx).max(bounds.x).min(r - min),
        1 => r = (r + dx).min(bounds.right()).max(l + min),
        _ => {}
    }
    match grip.1 {
        -1 => t = (t + dy).max(bounds.y).min(b - min),
        1 => b = (b + dy).min(bounds.bottom()).max(t + min),
        _ => {}
    }
    Rect::new(l, t, r - l, b - t)
}

/// 정지 띠(bw x bh)의 왼쪽 위 자리. 영역과 테두리(t)를 건드리지 않고 한 모니터 안에 다 들어가는 곳을 찾는다.
///
/// 영역이 가장 넓게 걸친 모니터부터, 모니터마다 영역의 아래 → 위 → 오른쪽 → 왼쪽을 본다.
/// 없으면 None(영역 안에 두면 찍히므로 자리가 없을 때는 띄우지 않는다).
pub fn place_bar(region: &Rect, bw: i32, bh: i32, mons: &[Monitor], t: i32, gap: i32) -> Option<(i32, i32)> {
    let keep = region.grow(t);
    let mut order: Vec<&Monitor> = mons.iter().collect();
    order.sort_by_key(|m| -region.overlap(&m.rect)); // 안정 정렬 — 넓이가 같으면 원래 순서
    for m in order {
        let r = m.rect;
        if bw > r.w || bh > r.h {
            continue;
        }
        let fx = |v: i32| v.min(r.right() - bw).max(r.x); // 모니터 안으로 당긴다
        let fy = |v: i32| v.min(r.bottom() - bh).max(r.y);
        let (bx, by) = (fx(region.right() - bw), fy(region.bottom() - bh)); // 영역의 오른쪽 아래 모서리에 맞춘다
        let spots = [
            (bx, fy(region.bottom() + t + gap)),
            (bx, fy(region.y - t - gap - bh)),
            (fx(region.right() + t + gap), by),
            (fx(region.x - t - gap - bw), by),
        ];
        for (sx, sy) in spots {
            // 당겨서 영역에 닿았으면 그쪽에는 자리가 없는 것
            if keep.overlap(&Rect::new(sx, sy, bw, bh)) == 0 {
                return Some((sx, sy));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const BW: i32 = 250;
    const BH: i32 = 36;

    fn side() -> Vec<Monitor> {
        vec![Monitor::fake(0, 0, 1920, 1080, 1.0), Monitor::fake(1920, 0, 1920, 1080, 1.0)] // 같은 모니터 둘이 나란히
    }
    fn left() -> Vec<Monitor> {
        vec![Monitor::fake(0, 0, 1920, 1080, 1.0), Monitor::fake(-2560, 0, 2560, 1440, 1.5)] // 왼쪽에 더 큰 150% 모니터(음수 좌표)
    }
    fn step() -> Vec<Monitor> {
        vec![Monitor::fake(0, 0, 2560, 1440, 1.0), Monitor::fake(2560, 360, 1920, 1080, 1.0)] // 오른쪽에 작은 모니터(위 360은 빈 곳)
    }
    fn one() -> Vec<Monitor> {
        vec![Monitor::fake(0, 0, 1920, 1080, 1.0)]
    }
    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(x, y, w, h)
    }
    fn bar(region: Rect, mons: &[Monitor]) -> Option<(i32, i32)> {
        place_bar(&region, BW, BH, mons, 3, 6)
    }

    #[test]
    fn home() {
        assert_eq!(home_monitor(&r(2120, 200, 400, 300), &side()), Some(&side()[1]));
        assert_eq!(home_monitor(&r(1800, 200, 400, 300), &side()), Some(&side()[1])); // 걸쳤으면 넓게 걸친 쪽
        assert_eq!(home_monitor(&r(-1720, 200, 400, 300), &left()).unwrap().scale, 1.5);
        assert_eq!(home_monitor(&r(2600, 0, 400, 300), &step()), None); // 빈 곳
    }

    #[test]
    fn clip() {
        assert_eq!(clip_region(&r(200, 200, 400, 300), &side()), Some(r(200, 200, 400, 300)));
        assert_eq!(clip_region(&r(3700, 900, 400, 300), &side()), Some(r(3700, 900, 140, 180)));
        assert_eq!(clip_region(&r(-100, -50, 400, 300), &side()), Some(r(0, 0, 300, 250)));
        assert_eq!(clip_region(&r(-2600, 100, 400, 300), &left()), Some(r(-2560, 100, 360, 300)));
        assert_eq!(clip_region(&r(5000, 100, 400, 300), &side()), None);
        assert_eq!(clip_region(&r(100, 100, 0, 300), &side()), None);
        assert_eq!(clip_region(&r(100, 100, -5, 300), &side()), None);
    }

    #[test]
    fn adjust_moves_and_resizes() {
        let vs = bounds(&side());
        let o = r(2120, 200, 400, 300);
        let adj = |grip, dx, dy| adjust(&o, grip, dx, dy, &vs, 16);
        // 옮기기: 크기는 그대로, 화면 밖으로 나가지 않는다
        assert_eq!(adj((0, 0), 50, 40), r(2170, 240, 400, 300));
        assert_eq!(adj((0, 0), -5000, -5000), r(0, 0, 400, 300));
        assert_eq!(adj((0, 0), 5000, 5000), r(3440, 780, 400, 300));
        // 모서리 · 가장자리: 잡은 쪽만 움직인다
        assert_eq!(adj((1, 1), 30, 20), r(2120, 200, 430, 320));
        assert_eq!(adj((-1, -1), 30, 20), r(2150, 220, 370, 280));
        assert_eq!(adj((-1, 0), -20, 999), r(2100, 200, 420, 300));
        assert_eq!(adj((0, 1), 999, -100), r(2120, 200, 400, 200));
        assert_eq!(adj((1, -1), 10, -10), r(2120, 190, 410, 310));
        // 맞은편을 넘어가지 않는다(가장 작은 크기에서 멈춘다)
        assert_eq!(adj((1, 0), -1000, 0), r(2120, 200, 16, 300));
        assert_eq!(adj((-1, -1), 1000, 1000), r(2504, 484, 16, 16));
        // 화면 끝에서 멈춘다
        assert_eq!(adj((1, 1), 5000, 5000), r(2120, 200, 1720, 880));
        assert_eq!(adj((-1, -1), -5000, -5000), r(0, 0, 2520, 500));
        // 음수 좌표
        let vs = bounds(&left());
        assert_eq!(adjust(&r(-1720, 200, 400, 300), (0, 0), -5000, 0, &vs, 16), r(-2560, 200, 400, 300));
        assert_eq!(adjust(&r(-1720, 200, 400, 300), (-1, 0), -5000, 0, &vs, 16), r(-2560, 200, 1240, 300));
    }

    /// 파이썬판 dev/check.py와 같은 값
    #[test]
    fn bar_spots() {
        assert_eq!(bar(r(200, 200, 400, 300), &one()), Some((350, 509)));
        assert_eq!(bar(r(500, 700, 920, 370), &one()), Some((1170, 655))); // 아래에 자리가 없으면 위
        assert_eq!(bar(r(1930, 200, 100, 300), &side()), Some((1920, 509))); // 옆 모니터로 넘어가지 않는다
        assert_eq!(bar(r(100, 0, 800, 1080), &one()), Some((909, 1044))); // 위아래로 꽉 차면 오른쪽
        assert_eq!(bar(r(900, 0, 1020, 1080), &one()), Some((641, 1044))); // 오른쪽에도 없으면 왼쪽
        assert_eq!(bar(r(0, 0, 1920, 1080), &side()), Some((1929, 1044))); // 한 모니터를 다 덮으면 옆 모니터
        assert_eq!(bar(r(1920, 0, 1920, 1080), &side()), Some((1661, 1044)));
        assert_eq!(bar(r(0, 0, 1920, 1080), &one()), None);
        assert_eq!(bar(r(0, 0, 3840, 1080), &side()), None);
        assert_eq!(bar(r(-1720, 200, 400, 300), &left()), Some((-1570, 509))); // 음수 좌표
        assert_eq!(bar(r(2600, 360, 800, 1080), &step()), Some((3409, 1404))); // 빈 곳에 뜨지 않는다
    }

    /// 어떤 구성 · 영역에서도 띠는 한 모니터 안에 다 들어가고 영역과 테두리에 닿지 않는다
    #[test]
    fn bar_always_visible() {
        for mons in [one(), side(), left(), step()] {
            for m in &mons {
                let m = m.rect;
                for region in [r(m.x + 50, m.y + 50, 400, 300), r(m.x, m.y, m.w, m.h - 60), r(m.right() - 300, m.y, 300, m.h), r(m.right() - 200, m.y + 100, 400, 300), m] {
                    match bar(region, &mons) {
                        None => assert!(mons.len() == 1 && region == m, "{mons:?} {region:?}"),
                        Some((x, y)) => {
                            let b = r(x, y, BW, BH);
                            assert!(mons.iter().any(|m| m.rect.intersect(&b) == Some(b)), "{mons:?} {region:?} {b:?}");
                            assert_eq!(region.grow(3).overlap(&b), 0, "{mons:?} {region:?} {b:?}");
                        }
                    }
                }
            }
        }
    }
}
