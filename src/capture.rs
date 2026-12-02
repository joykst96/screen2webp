//! 찍기. 정해진 간격으로 영역을 보고, 앞 프레임과 픽셀이 전부 같으면 남기지 않는다.
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};

use crate::geom::Rect;
use crate::lang;
use crate::win;

/// 화살표 커서(왼쪽 위 끝이 가리키는 점). 배율 1.0일 때의 좌표
const ARROW: [(f64, f64); 7] = [(0.0, 0.0), (0.0, 17.0), (5.0, 12.5), (8.2, 19.5), (11.0, 18.2), (7.8, 11.3), (14.5, 11.3)];

pub struct Options {
    pub region: Rect,
    pub fps: f64,
    pub cursor: bool,
    pub clicks: bool,
    /// 그려 넣는 커서의 크기 — 영역이 있는 모니터의 배율
    pub scale: f64,
}

/// 찍는 스레드와 화면(띠)이 함께 보는 상태
#[derive(Default)]
pub struct Shared {
    pub stop: AtomicBool,
    pub frames: AtomicUsize,
    pub missed: AtomicUsize,
    pub started: Mutex<Option<Instant>>,
}

/// 남긴 프레임 하나: 앞 프레임과의 차이(XOR)를 lz4로 누른 것과 찍은 시각(초)
pub struct Frame {
    pub delta: Vec<u8>,
    pub t: f64,
}

/// 찍은 결과. 프레임은 RGB 24비트.
///
/// 프레임을 그대로 두면 920x900이 장당 2.5MB라 긴 녹화에서 메모리가 넘친다. 앞 프레임과 달라진 픽셀만 값이 남도록
/// XOR한 뒤 누르면(화면은 대부분 그대로라 거의 0이다) 장당 몇 KB가 된다. 꺼낼 때는 처음부터 차례로 되돌린다.
pub struct Recording {
    pub w: u32,
    pub h: u32,
    pub frames: Vec<Frame>,
    /// 멈춘 시각(초)
    pub t_end: f64,
    /// 화면을 못 찍은 횟수(화면 잠금 등)
    pub missed: usize,
}

impl Recording {
    /// 프레임을 처음부터 차례로 풀어 f(번호, RGB)에 넘긴다. 한 번에 한 장만 메모리에 풀려 있다.
    pub fn each(&self, f: impl FnMut(usize, &[u8]) -> Result<(), String>) -> Result<(), String> {
        let mut cur = vec![0u8; self.w as usize * self.h as usize * 3];
        self.each_from(&mut cur, 0..self.frames.len(), f)
    }

    /// cur(프레임 range.start의 바로 앞 화면, 처음이면 0)에서 이어서 range의 프레임을 푼다. 끝나면 cur는 마지막으로 푼 화면이다.
    pub fn each_from(&self, cur: &mut [u8], range: std::ops::Range<usize>, mut f: impl FnMut(usize, &[u8]) -> Result<(), String>) -> Result<(), String> {
        for i in range {
            let delta = lz4_flex::decompress_size_prepended(&self.frames[i].delta).map_err(|e| lang::err_unpack(i, e))?;
            if delta.len() != cur.len() {
                return Err(lang::err_unpacked_size(i));
            }
            xor_into(cur, &delta);
            f(i, cur)?;
        }
        Ok(())
    }

    /// 찍은 것처럼 프레임을 더한다(시험 · 프레임 폴더에서 다시 묶기)
    pub fn push(&mut self, rgb: &[u8], last: &mut Vec<u8>, t: f64) {
        let mut delta = rgb.to_vec();
        xor_into(&mut delta, last);
        self.frames.push(Frame { delta: lz4_flex::compress_prepend_size(&delta), t });
        last.copy_from_slice(rgb);
    }
}

fn xor_into(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= *s;
    }
}

/// 영역을 화면에서 읽어 오는 GDI 묶음
struct Grabber {
    r: Rect,
    screen: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    ring: HPEN,
    scale: f64,
}

impl Grabber {
    fn new(r: Rect, scale: f64) -> Result<Self, String> {
        unsafe {
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = r.w;
            bi.bmiHeader.biHeight = -r.h; // 위에서 아래로
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if screen.is_null() || mem.is_null() || bmp.is_null() || bits.is_null() {
                return Err(lang::err_grab_setup().into());
            }
            let old = SelectObject(mem, bmp);
            let ring = CreatePen(PS_SOLID, ((2.5 * scale).round() as i32).max(2), win::RED);
            Ok(Self { r, screen, mem, bmp, old, bits: bits as *const u8, ring, scale })
        }
    }

    /// 영역을 찍어 RGB로 out에 채운다. 화면을 못 읽으면 false(화면 잠금 · 관리자 권한을 묻는 창 등)
    fn grab(&mut self, cursor: bool, clicks: bool, out: &mut [u8]) -> bool {
        unsafe {
            // CAPTUREBLT: 반투명 창(레이어드 윈도)도 찍는다
            if BitBlt(self.mem, 0, 0, self.r.w, self.r.h, self.screen, self.r.x, self.r.y, SRCCOPY | CAPTUREBLT) == 0 {
                // 화면 DC가 못 쓰게 됐을 수 있다(해상도 변경 등) — 다음에는 새로 얻어서 쓴다
                ReleaseDC(null_mut(), self.screen);
                self.screen = GetDC(null_mut());
                return false;
            }
            if cursor {
                // 커서는 화면에서 찍히지 않아서 화살표를 그려 넣는다
                let (cx, cy) = win::cursor_pos();
                let (px, py) = (cx - self.r.x, cy - self.r.y);
                if -20 <= px && px < self.r.w + 4 && -20 <= py && py < self.r.h + 4 {
                    let s = self.scale;
                    if clicks && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
                        // 왼쪽 버튼을 누르고 있는 동안 고리
                        let rad = (13.0 * s).round() as i32;
                        let (op, ob) = (SelectObject(self.mem, self.ring), SelectObject(self.mem, GetStockObject(NULL_BRUSH)));
                        Ellipse(self.mem, px - rad, py - rad, px + rad + 1, py + rad + 1);
                        SelectObject(self.mem, op);
                        SelectObject(self.mem, ob);
                    }
                    let pts: Vec<POINT> = ARROW.iter().map(|&(ax, ay)| POINT { x: px + (ax * s).round() as i32, y: py + (ay * s).round() as i32 }).collect();
                    let (op, ob) = (SelectObject(self.mem, GetStockObject(BLACK_PEN)), SelectObject(self.mem, GetStockObject(WHITE_BRUSH)));
                    Polygon(self.mem, pts.as_ptr(), pts.len() as i32);
                    SelectObject(self.mem, op);
                    SelectObject(self.mem, ob);
                }
            }
            GdiFlush();
            let src = std::slice::from_raw_parts(self.bits, self.r.w as usize * self.r.h as usize * 4);
            for (d, s) in out.chunks_exact_mut(3).zip(src.chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
            }
            true
        }
    }
}

impl Drop for Grabber {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            DeleteObject(self.bmp);
            DeleteObject(self.ring);
            DeleteDC(self.mem);
            ReleaseDC(null_mut(), self.screen);
        }
    }
}

/// 영역을 한 번 찍는다(RGB). 시험용
pub fn grab_once(region: Rect) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; region.w as usize * region.h as usize * 3];
    let mut g = Grabber::new(region, 1.0)?;
    if g.grab(false, false, &mut out) {
        Ok(out)
    } else {
        Err(lang::err_grab().into())
    }
}

/// shared.stop이 켜질 때까지 찍는다.
///
/// 화면을 못 찍는 순간은 건너뛰고 풀리면 이어서 찍는다. 그동안은 앞 프레임이 길어질 뿐이다 —
/// 한 번 실패했다고 그때까지 찍은 것을 버리지 않는다.
pub fn run(o: &Options, shared: &Shared) -> Result<Recording, String> {
    let n = o.region.w as usize * o.region.h as usize * 3;
    let mut rec = Recording { w: o.region.w as u32, h: o.region.h as u32, frames: Vec::new(), t_end: 0.0, missed: 0 };
    let mut g = Grabber::new(o.region, o.scale)?;
    let (mut cur, mut last) = (vec![0u8; n], vec![0u8; n]);
    let gap = Duration::from_secs_f64(1.0 / o.fps);
    let t0 = Instant::now();
    *shared.started.lock().unwrap() = Some(t0);
    while !shared.stop.load(Relaxed) {
        let t = Instant::now();
        if !g.grab(o.cursor, o.clicks, &mut cur) {
            rec.missed += 1;
            shared.missed.store(rec.missed, Relaxed);
        } else if rec.frames.is_empty() || cur != last {
            rec.push(&cur, &mut last, (t - t0).as_secs_f64());
            shared.frames.store(rec.frames.len(), Relaxed);
        }
        // 멈춤 신호를 늦지 않게 보도록 짧게 끊어 쉰다
        let next = t + gap;
        while !shared.stop.load(Relaxed) {
            let now = Instant::now();
            if now >= next {
                break;
            }
            std::thread::sleep((next - now).min(Duration::from_millis(20)));
        }
    }
    rec.t_end = t0.elapsed().as_secs_f64();
    Ok(rec)
}
