//! 영역 고르기. Windows 캡처 도구(Win+Shift+S)처럼 화면을 어둡게 덮고, 위쪽 가운데의 띠에서 먼저 무엇을 찍을지
//! (동영상 · 이미지), 그리고 방식을 고른다: 사각형(끌어서) · 창(눌러서) · 전체 화면(모니터를 눌러서). 고른 부분만 밝게 뚫려 보인다.
//!
//! 동영상은 고른다고 바로 녹화하지 않는다. 고른 영역에 손잡이가 생기고 옆에 녹화 띠가 뜬다 — 안쪽을 끌어 옮기고
//! 가장자리 · 모서리를 끌어 크기를 고친 뒤, 녹화 단추(나 Enter)를 눌러야 영역이 정해진다.
//! 이미지는 고치는 단계가 없다. 고르는 대로 덮개가 닫히고 그 영역을 한 장 찍는다.
//!
//! 덮개는 픽셀마다 투명도가 있는 창이다. 어두운 곳은 검정 40%, 고른 곳은 거의 투명(알파 1 — 0이면 그 자리의
//! 마우스 입력이 아래 창으로 빠져나간다). 화면을 멈춰 세우지 않으므로 고르는 동안에도 아래 화면은 움직인다.
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::geom::{self, Monitor, Rect};
use crate::lang;
use crate::ui::{BG, GRAY};
use crate::win::{self, rgb, wide};

const DIM: u32 = 0x6600_0000; // 검정 40%
const CLEAR: u32 = 0x0100_0000; // 거의 투명
const EDGE: u32 = 0xFFFF_FFFF; // 고른 곳의 흰 테두리
const BOX: u32 = 0xFF20_2020;
const WM_MOUSELEAVE: u32 = 0x02A3;
const MIN: i32 = 16; // 이보다 작게 끌면 고르지 않은 것으로 본다

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Rect,
    Window,
    Screen,
}

/// 무엇을 찍을지. 위쪽 띠의 맨 왼쪽에서 영역보다 먼저 고른다
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Video,
    Image,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Kind(Kind),
    Mode(Mode),
    Last,
    Settings,
    Close,
}

struct Button {
    r: Rect,
    act: Act,
    text: &'static str,
}

/// 고른 영역을 잡아끄는 중
struct Drag {
    /// 잡은 곳(geom::adjust의 grip)
    grip: (i32, i32),
    /// 잡은 점(화면 좌표)
    from: (i32, i32),
    /// 잡을 때의 영역
    orig: Rect,
}

/// 위쪽 띠의 안내 글자. picked는 동영상의 고치는 단계
fn hint(kind: Kind, mode: Mode, picked: bool) -> &'static str {
    match (kind, mode) {
        _ if picked => lang::hint_adjust(),
        (Kind::Video, Mode::Rect) => lang::hint_video_rect(),
        (Kind::Video, Mode::Window) => lang::hint_video_window(),
        (Kind::Video, Mode::Screen) => lang::hint_video_screen(),
        (Kind::Image, Mode::Rect) => lang::hint_image_rect(),
        (Kind::Image, Mode::Window) => lang::hint_image_window(),
        (Kind::Image, Mode::Screen) => lang::hint_image_screen(),
    }
}
/// 녹화 띠의 − · +로 고르는 프레임 수(1초에 화면을 최대 몇 번 볼지)
const FPS_STEPS: [f64; 10] = [2.0, 4.0, 5.0, 8.0, 10.0, 12.0, 15.0, 20.0, 24.0, 30.0];

/// 지금 값에서 한 칸 낮은(dir < 0) · 높은(dir > 0) 프레임 수. 끝이면 그대로.
/// 지금 값이 칸에 없어도(--fps 7.5) 바로 옆 칸으로 간다
fn step_fps(cur: f64, dir: i32) -> f64 {
    let next = if dir > 0 { FPS_STEPS.iter().copied().find(|&v| v > cur + 1e-6) } else { FPS_STEPS.iter().rev().copied().find(|&v| v < cur - 1e-6) };
    next.unwrap_or(cur)
}

fn fps_text(fps: f64) -> String {
    if fps.fract() == 0.0 {
        lang::fps_whole(fps)
    } else {
        lang::fps_part(fps)
    }
}

struct State {
    mons: Vec<Monitor>,
    vs: Rect,
    scale: f64,
    kind: Kind,
    mode: Mode,
    overlay: HWND,
    tool: HWND,
    /// 고른 영역 옆의 녹화 띠
    go: HWND,
    mem: HDC,
    bits: *mut u32,
    /// 끌기 시작한 점(화면 좌표)
    anchor: Option<(i32, i32)>,
    /// 지금 밝게 보이는 곳(화면 좌표)
    sel: Option<Rect>,
    /// 고르기가 끝나 고치는 단계인가(sel이 고른 영역이고, 마우스를 따라 바뀌지 않는다)
    picked: bool,
    drag: Option<Drag>,
    /// 새로 끌기 시작하기 전에 골라 두었던 영역(너무 작게 끌면 이리로 되돌린다)
    prev: Option<Rect>,
    /// 이미지: 눌러서 고른 창 · 모니터. 마우스를 뗄 때 정해진다(누를 때 덮개를 닫으면 떼는 입력이 아래 창으로 간다)
    press: Option<Rect>,
    last: Option<Rect>,
    result: Option<Rect>,
    /// 위쪽 띠의 설정 단추를 눌렀다(영역을 고르지 않고 닫는다)
    settings: bool,
    buttons: Vec<Button>,
    hover: Option<usize>,
    hint: Rect,
    /// 위쪽 띠에서 종류(동영상 · 이미지)와 방식 사이의 금
    sep: Rect,
    // 녹화 띠의 크기와 그 안의 자리
    go_size: (i32, i32),
    go_rec: Rect,
    go_minus: Rect,
    go_fps: Rect,
    go_plus: Rect,
    go_cancel: Rect,
    /// 녹화 띠에서 고른 프레임 수
    fps: f64,
    font: HFONT,
    small: HFONT,
    /// Windows의 아이콘 글꼴(설정 단추의 톱니바퀴). 없으면 직접 그린다
    glyphs: Option<HFONT>,
    bold: HFONT,
}

impl State {
    fn px(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    fn buf(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.vs.w as usize * self.vs.h as usize) }
    }

    /// 덮개 좌표의 사각형을 한 색으로 채운다(덮개 밖은 잘라 낸다)
    fn paint(&mut self, r: Rect, color: u32) {
        let (vw, vh) = (self.vs.w, self.vs.h);
        let Some(r) = r.intersect(&Rect::new(0, 0, vw, vh)) else { return };
        let buf = self.buf();
        for y in r.y..r.bottom() {
            let row = (y * vw) as usize;
            buf[row + r.x as usize..row + r.right() as usize].fill(color);
        }
    }

    /// 덮개를 다시 그려 화면에 올린다
    fn redraw(&mut self) {
        self.buf().fill(DIM);
        if let Some(s) = self.sel {
            let o = Rect::new(s.x - self.vs.x, s.y - self.vs.y, s.w, s.h); // 덮개 좌표
            let t = self.px(1.0).max(1) + 1;
            self.paint(o.grow(t), EDGE);
            self.paint(o, CLEAR);
            if self.picked {
                // 손잡이: 모서리 넷과 가장자리 가운데 넷
                let k = self.px(3.0).max(2);
                for (gx, gy) in [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)] {
                    let h = Rect::new(o.x + gx * o.w / 2 - k, o.y + gy * o.h / 2 - k, 2 * k + 1, 2 * k + 1);
                    self.paint(h.grow(1), BOX);
                    self.paint(h, EDGE);
                }
            }
            // 크기 표시: 고른 곳의 왼쪽 위 바깥, 자리가 없으면 안쪽
            let text = format!("{} x {}", s.w, s.h);
            let (tw, th) = win::text_size(self.mem, self.small, &text);
            let (bw, bh) = (tw + self.px(14.0), th + self.px(8.0));
            let home = geom::home_monitor(&s, &self.mons).map_or(self.vs, |m| m.rect);
            let above = s.y - t - self.px(6.0) - bh;
            let by = if above >= home.y { above } else { s.y + self.px(6.0) };
            let bx = if above >= home.y { s.x } else { s.x + self.px(6.0) };
            let b = Rect::new(bx.min(home.right() - bw).max(home.x) - self.vs.x, by - self.vs.y, bw, bh);
            self.paint(b, BOX);
            win::draw_text(self.mem, self.small, &text, &b, rgb(255, 255, 255), true);
            unsafe { GdiFlush() };
            // GDI가 그린 글자는 알파가 0이 된다 — 상자 전체를 불투명으로 되돌린다
            let (vw, vh) = (self.vs.w, self.vs.h);
            if let Some(b) = b.intersect(&Rect::new(0, 0, vw, vh)) {
                let buf = self.buf();
                for y in b.y..b.bottom() {
                    let row = (y * vw) as usize;
                    buf[row + b.x as usize..row + b.right() as usize].iter_mut().for_each(|p| *p |= 0xFF00_0000);
                }
            }
        }
        unsafe {
            let screen = GetDC(null_mut());
            let (pos, size, src) = (POINT { x: self.vs.x, y: self.vs.y }, SIZE { cx: self.vs.w, cy: self.vs.h }, POINT { x: 0, y: 0 });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(self.overlay, screen, &pos, &size, self.mem, &src, 0, &blend, ULW_ALPHA);
            ReleaseDC(null_mut(), screen);
        }
    }

    fn select(&mut self, sel: Option<Rect>) {
        if self.sel != sel {
            self.sel = sel;
            self.redraw();
        }
    }

    fn monitor_at(&self, x: i32, y: i32) -> Option<Rect> {
        self.mons.iter().find(|m| m.rect.contains(x, y)).map(|m| m.rect)
    }

    /// 마우스가 가리키는 곳에 따라 밝게 보일 곳
    fn target(&self, x: i32, y: i32) -> Option<Rect> {
        match self.mode {
            Mode::Rect => self.anchor.map(|(ax, ay)| Rect::new(ax.min(x), ay.min(y), (x - ax).abs(), (y - ay).abs())).filter(|r| r.w > 0 && r.h > 0),
            Mode::Window => window_at(x, y, [self.overlay, self.tool, self.go]).map(|(r, whole)| match self.monitor_at(x, y) {
                // 바탕 화면과 최대화한 창은 그 모니터 안으로(최대화한 창은 테두리가 모니터 밖으로 조금 나가 있다)
                Some(m) if whole => r.intersect(&m).unwrap_or(m),
                _ => r,
            }),
            Mode::Screen => self.monitor_at(x, y),
        }
    }

    fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.reset();
    }

    /// 동영상 · 이미지를 바꾼다. 골라 둔 영역은 버리고 처음부터 고른다(이미지는 고르는 대로 찍히므로, 골라 둔 것을 말없이 찍지 않는다)
    fn set_kind(&mut self, k: Kind) {
        if self.kind != k {
            self.kind = k;
            self.reset();
        }
    }

    /// 고르던 것을 버리고 고르기 전으로 돌아간다
    fn reset(&mut self) {
        self.anchor = None;
        self.drag = None;
        self.prev = None;
        self.press = None;
        self.picked = false;
        self.sel = None;
        unsafe {
            ReleaseCapture();
            InvalidateRect(self.tool, null(), 0);
        }
        self.redraw();
        self.place_go();
    }

    /// 고르기를 끝낸다. 동영상은 고치는 단계로 가고(녹화 단추나 Enter로 시작한다), 이미지는 묻지 않고 바로 끝낸다
    fn settle(&mut self, r: Rect) {
        // 화면 밖으로 나간 부분(화면에 걸친 창)은 여기서 잘라, 보이는 것이 곧 찍힐 영역이 되게 한다
        let r = geom::clip_region(&r, &self.mons).filter(|r| r.w >= MIN && r.h >= MIN);
        if let (Kind::Image, Some(r)) = (self.kind, r) {
            self.result = Some(r);
            unsafe { PostQuitMessage(0) };
            return;
        }
        self.picked = r.is_some();
        self.sel = r;
        self.redraw();
        self.place_go();
        unsafe { InvalidateRect(self.tool, null(), 0) };
    }

    /// 고친 영역을 보여 준다. 어느 모니터에도 안 걸치는 곳(모니터 사이의 빈 곳)으로는 가지 않는다
    fn reshape(&mut self, r: Rect) {
        if geom::home_monitor(&r, &self.mons).is_some() {
            self.select(Some(r));
        }
    }

    /// 고른 영역의 어디를 가리키는지(geom::adjust의 grip). 고른 영역 밖이거나 아직 고르는 중이면 None
    fn grip_at(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let s = self.sel.filter(|_| self.picked)?;
        let g = self.px(6.0).max(4);
        if !s.grow(g).contains(x, y) {
            return None;
        }
        // 가장자리에서 g 안쪽까지가 손잡이. 영역이 작으면 안쪽(옮기기)이 남도록 줄인다
        let side = |v: i32, lo: i32, hi: i32| {
            let inner = g.min((hi - lo) / 4);
            if v < lo + inner {
                -1
            } else if v >= hi - inner {
                1
            } else {
                0
            }
        };
        Some((side(x, s.x, s.right()), side(y, s.y, s.bottom())))
    }

    /// 녹화 띠를 고른 영역 옆에 둔다(정지 띠와 같은 차례로 자리를 찾는다). 고치는 단계가 아니면 숨긴다
    fn place_go(&mut self) {
        let Some(s) = self.sel.filter(|_| self.picked) else {
            unsafe { ShowWindow(self.go, SW_HIDE) };
            return;
        };
        let (bw, bh) = self.go_size;
        let t = self.px(1.0).max(1) + 1 + self.px(4.0); // 흰 테두리와 손잡이
        // 바깥에 자리가 없으면 안쪽 아래에 둔다 — 녹화 전에 덮개와 함께 사라지므로 찍히지 않는다
        let (x, y) = geom::place_bar(&s, bw, bh, &self.mons, t, self.px(6.0)).unwrap_or((s.x + (s.w - bw) / 2, s.bottom() - bh - self.px(16.0)));
        unsafe { SetWindowPos(self.go, HWND_TOPMOST, x, y, bw, bh, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    /// 프레임 수를 한 칸 내리거나 올린다
    fn nudge_fps(&mut self, dir: i32) {
        let v = step_fps(self.fps, dir);
        if v != self.fps {
            self.fps = v;
            unsafe { InvalidateRect(self.go, null(), 0) };
        }
    }

    /// 녹화 단추 · Enter: 고른 영역을 돌려주고 끝낸다
    fn start(&mut self) {
        if self.picked && self.drag.is_none() && self.sel.is_some() {
            self.result = self.sel;
            unsafe { PostQuitMessage(0) };
        }
    }
}

/// (x, y)에 있는 맨 위의 창과 그 자리. 둘째 값은 모니터 안으로 잘라야 하는 창(바탕 화면 · 최대화한 창)인지
fn window_at(x: i32, y: i32, own: [HWND; 3]) -> Option<(Rect, bool)> {
    struct Find {
        x: i32,
        y: i32,
        own: [HWND; 3],
        found: Option<(Rect, bool)>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, l: LPARAM) -> BOOL {
        let d = &mut *(l as *mut Find);
        if d.own.contains(&hwnd) || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        // 숨겨진 채 남아 있는 창(다른 가상 데스크톱, 멈춘 앱)과 마우스가 통과하는 덧씌움 창은 건너뛴다
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
            return 1;
        }
        // 보이는 테두리까지의 자리(GetWindowRect는 보이지 않는 크기 조절 테두리를 포함한다)
        let mut rc: RECT = zeroed();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut rc as *mut _ as *mut _, size_of::<RECT>() as u32) != 0 {
            GetWindowRect(hwnd, &mut rc);
        }
        let r = Rect::new(rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top);
        if r.w < MIN || r.h < MIN || !r.contains(d.x, d.y) {
            return 1;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), 32) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        d.found = Some((r, IsZoomed(hwnd) != 0 || class == "Progman" || class == "WorkerW"));
        0
    }
    let mut d = Find { x, y, own, found: None };
    unsafe { EnumWindows(Some(cb), &mut d as *mut _ as LPARAM) }; // 위에 있는 창부터 온다
    d.found
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    let at = || {
        let (x, y) = win::lparam_xy(l);
        (x + st.vs.x, y + st.vs.y)
    };
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = at();
            if let Some(r) = st.drag.as_ref().map(|d| geom::adjust(&d.orig, d.grip, x - d.from.0, y - d.from.1, &st.vs, MIN)) {
                st.reshape(r);
            } else if !st.picked {
                let t = st.target(x, y);
                st.select(t);
            }
        }
        WM_LBUTTONDOWN => {
            let (x, y) = at();
            if let (Some(grip), Some(orig)) = (st.grip_at(x, y), st.sel) {
                // 고른 영역을 잡았다 — 옮기거나 크기를 고친다. 끄는 동안 녹화 띠는 숨긴다
                st.drag = Some(Drag { grip, from: (x, y), orig });
                SetCapture(hwnd);
                ShowWindow(st.go, SW_HIDE);
            } else if st.mode == Mode::Rect {
                // 바깥에서 끌면 새로 고른다
                st.prev = st.sel.filter(|_| st.picked);
                st.picked = false;
                st.anchor = Some((x, y));
                SetCapture(hwnd);
                st.redraw();
                st.place_go();
                InvalidateRect(st.tool, null(), 0);
            } else if let Some(r) = st.target(x, y) {
                if st.kind == Kind::Image {
                    st.press = Some(r);
                    SetCapture(hwnd);
                } else {
                    st.settle(r);
                }
            }
        }
        WM_LBUTTONUP if st.press.is_some() => {
            ReleaseCapture();
            if let Some(r) = st.press.take() {
                st.settle(r);
            }
        }
        WM_LBUTTONUP if st.drag.is_some() => {
            st.drag = None;
            ReleaseCapture();
            st.place_go();
        }
        WM_LBUTTONUP if st.anchor.is_some() => {
            let (x, y) = at();
            let r = st.target(x, y);
            st.anchor = None;
            ReleaseCapture();
            match (r, st.prev.take()) {
                (Some(r), _) if r.w >= MIN && r.h >= MIN => st.settle(r),
                (_, Some(p)) => st.settle(p), // 너무 작다 — 골라 두었던 영역으로 되돌린다
                _ => st.select(None),         // 너무 작다 — 다시 고른다
            }
        }
        // 고친 뒤의 마우스 모양: 안쪽은 옮기기, 가장자리 · 모서리는 그 방향의 화살표
        WM_SETCURSOR if st.picked => {
            let (x, y) = win::cursor_pos();
            let id = match st.grip_at(x, y) {
                Some((0, 0)) => IDC_SIZEALL,
                Some((_, 0)) => IDC_SIZEWE,
                Some((0, _)) => IDC_SIZENS,
                Some((a, b)) if a == b => IDC_SIZENWSE,
                Some(_) => IDC_SIZENESW,
                None => IDC_CROSS,
            };
            SetCursor(LoadCursorW(null_mut(), id));
            return 1;
        }
        WM_RBUTTONUP => PostQuitMessage(0),
        WM_KEYDOWN if w as u16 == VK_ESCAPE => PostQuitMessage(0),
        WM_KEYDOWN if w as u16 == VK_RETURN => st.start(),
        // Tab: 동영상 ↔ 이미지(글자 글쇠는 한글 입력 상태에서 오지 않으므로 쓰지 않는다)
        WM_KEYDOWN if w as u16 == VK_TAB => {
            st.set_kind(if st.kind == Kind::Video { Kind::Image } else { Kind::Video });
            let (x, y) = win::cursor_pos();
            let t = st.target(x, y);
            st.select(t);
        }
        // + · − 글쇠: 프레임 수
        WM_KEYDOWN if st.picked && [VK_OEM_PLUS, VK_ADD].contains(&(w as u16)) => st.nudge_fps(1),
        WM_KEYDOWN if st.picked && [VK_OEM_MINUS, VK_SUBTRACT].contains(&(w as u16)) => st.nudge_fps(-1),
        // 화살표 글쇠: 한 픽셀씩 옮긴다(Shift = 10픽셀). Ctrl과 함께면 오른쪽 · 아래 가장자리를 움직여 크기를 고친다
        WM_KEYDOWN if (VK_LEFT..=VK_DOWN).contains(&(w as u16)) && st.picked && st.drag.is_none() => {
            let step: i32 = if GetKeyState(VK_SHIFT as i32) < 0 { 10 } else { 1 };
            let (dx, dy) = match w as u16 {
                VK_LEFT => (-step, 0),
                VK_RIGHT => (step, 0),
                VK_UP => (0, -step),
                _ => (0, step),
            };
            let grip = if GetKeyState(VK_CONTROL as i32) < 0 { (dx.abs().min(1), dy.abs().min(1)) } else { (0, 0) };
            if let Some(s) = st.sel {
                st.reshape(geom::adjust(&s, grip, dx, dy, &st.vs, MIN));
                st.place_go();
            }
        }
        // 숫자 글쇠로도 방식을 바꾼다: 1 사각형 · 2 창 · 3 전체 화면
        WM_KEYDOWN if (0x31..=0x33).contains(&w) => {
            st.set_mode([Mode::Rect, Mode::Window, Mode::Screen][w - 0x31]);
            let (x, y) = win::cursor_pos();
            let t = st.target(x, y);
            st.select(t);
        }
        WM_CLOSE => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

unsafe fn icon(hdc: HDC, act: Act, c: (i32, i32), u: f64, color: COLORREF) {
    let p = |v: f64| (v * u).round() as i32;
    let pen = CreatePen(PS_SOLID, p(1.4).max(1), color);
    let (op, ob) = (SelectObject(hdc, pen), SelectObject(hdc, GetStockObject(NULL_BRUSH)));
    let line = |x0: f64, y0: f64, x1: f64, y1: f64| {
        MoveToEx(hdc, c.0 + p(x0), c.1 + p(y0), null_mut());
        LineTo(hdc, c.0 + p(x1), c.1 + p(y1));
    };
    match act {
        Act::Kind(Kind::Video) => {
            // 캠코더: 몸통과 렌즈
            Rectangle(hdc, c.0 + p(-7.5), c.1 + p(-4.5), c.0 + p(2.5) + 1, c.1 + p(4.5) + 1);
            line(2.5, -1.5, 7.5, -4.5);
            line(7.5, -4.5, 7.5, 4.5);
            line(7.5, 4.5, 2.5, 1.5);
        }
        Act::Kind(Kind::Image) => {
            // 사진: 테두리 안의 산
            Rectangle(hdc, c.0 + p(-7.0), c.1 + p(-5.5), c.0 + p(7.0) + 1, c.1 + p(5.5) + 1);
            line(-7.0, 3.5, -2.5, -1.0);
            line(-2.5, -1.0, 1.0, 2.5);
            line(1.0, 2.5, 3.0, 0.5);
            line(3.0, 0.5, 7.0, 4.5);
        }
        Act::Mode(Mode::Rect) => {
            // 모서리만 있는 네모(끌어서 고르는 영역)
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                line(sx * 7.0, sy * 5.5, sx * 3.0, sy * 5.5);
                line(sx * 7.0, sy * 5.5, sx * 7.0, sy * 1.5);
            }
        }
        Act::Mode(Mode::Window) => {
            Rectangle(hdc, c.0 + p(-7.0), c.1 + p(-5.5), c.0 + p(7.0) + 1, c.1 + p(5.5) + 1);
            line(-7.0, -2.0, 7.0, -2.0); // 제목 표시줄
        }
        Act::Mode(Mode::Screen) => {
            Rectangle(hdc, c.0 + p(-7.5), c.1 + p(-6.0), c.0 + p(7.5) + 1, c.1 + p(3.5) + 1);
            line(0.0, 3.5, 0.0, 6.5); // 받침대
            line(-4.0, 6.5, 4.5, 6.5);
        }
        Act::Last => {
            Rectangle(hdc, c.0 + p(-7.0), c.1 + p(-5.5), c.0 + p(7.0) + 1, c.1 + p(5.5) + 1);
            line(-3.0, 0.0, 3.5, 0.0); // 그대로(=)
            line(-3.0, 2.5, 3.5, 2.5);
            line(-3.0, -2.5, 3.5, -2.5);
        }
        Act::Settings => {
            // 톱니바퀴(아이콘 글꼴이 없을 때만 쓴다): 동그라미와 여덟 개의 이
            Ellipse(hdc, c.0 + p(-3.5), c.1 + p(-3.5), c.0 + p(3.5) + 1, c.1 + p(3.5) + 1);
            for k in 0..8 {
                let (s, co) = (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                line(co * 5.0, s * 5.0, co * 7.5, s * 7.5);
            }
        }
        Act::Close => {
            line(-5.0, -5.0, 5.5, 5.5);
            line(5.0, -5.0, -5.5, 5.5);
        }
    }
    SelectObject(hdc, op);
    SelectObject(hdc, ob);
    DeleteObject(pen);
}

unsafe extern "system" fn tool_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT, // 글쇠 입력(Esc)은 덮개가 계속 받는다
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
            let old = SelectObject(mem, bmp);
            let all = Rect::new(0, 0, rc.right, rc.bottom);
            win::fill(mem, &all, rgb(0x3d, 0x3d, 0x3d));
            win::fill(mem, &all.grow(-1), rgb(0x20, 0x20, 0x20));
            for (i, b) in st.buttons.iter().enumerate() {
                let on = b.act == Act::Mode(st.mode) || b.act == Act::Kind(st.kind);
                if on || st.hover == Some(i) {
                    win::fill(mem, &b.r, if on { rgb(0x3a, 0x3a, 0x3a) } else { rgb(0x2d, 0x2d, 0x2d) });
                }
                if on {
                    // 고른 방식 아래의 밑줄
                    win::fill(mem, &Rect::new(b.r.x + st.px(10.0), b.r.bottom() - st.px(3.0), b.r.w - st.px(20.0), st.px(3.0)), rgb(0x60, 0xcd, 0xff));
                }
                let iw = st.px(16.0);
                let ix = if b.text.is_empty() { b.r.x + b.r.w / 2 } else { b.r.x + st.px(12.0) + iw / 2 };
                match (b.act, st.glyphs) {
                    // 톱니바퀴는 Windows의 설정 아이콘(U+E713)을 쓴다 — 선으로 그리면 이 크기에서 톱니바퀴로 보이지 않는다
                    (Act::Settings, Some(f)) => win::draw_text(mem, f, "\u{E713}", &b.r, rgb(255, 255, 255), true),
                    _ => icon(mem, b.act, (ix, b.r.y + b.r.h / 2), st.scale, rgb(255, 255, 255)),
                }
                if !b.text.is_empty() {
                    let t = Rect::new(b.r.x + st.px(12.0) + iw + st.px(8.0), b.r.y, b.r.w, b.r.h);
                    win::draw_text(mem, st.font, b.text, &t, rgb(255, 255, 255), false);
                }
            }
            win::fill(mem, &st.sep, rgb(0x4a, 0x4a, 0x4a));
            win::draw_text(mem, st.small, hint(st.kind, st.mode, st.picked), &st.hint, rgb(0xb4, 0xb4, 0xb4), true);
            BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
        }
        WM_MOUSEMOVE => {
            let (x, y) = win::lparam_xy(l);
            let h = st.buttons.iter().position(|b| b.r.contains(x, y));
            if h != st.hover {
                st.hover = h;
                InvalidateRect(hwnd, null(), 0);
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
        }
        WM_MOUSELEAVE => {
            st.hover = None;
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            let (x, y) = win::lparam_xy(l);
            match st.buttons.iter().find(|b| b.r.contains(x, y)).map(|b| b.act) {
                Some(Act::Kind(k)) => st.set_kind(k),
                Some(Act::Mode(m)) => st.set_mode(m),
                Some(Act::Last) => {
                    // 지난 영역도 바로 녹화하지 않고 고치는 단계로 간다(이미지는 바로 찍는다)
                    if let Some(r) = st.last {
                        st.settle(r);
                    }
                }
                Some(Act::Settings) => {
                    st.settings = true;
                    PostQuitMessage(0);
                }
                Some(Act::Close) => PostQuitMessage(0),
                None => {}
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

/// 녹화 띠: 녹화 단추 · 프레임 수 · 취소. 녹화 중의 정지 띠와 같은 모양이다
unsafe extern "system" fn go_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT, // 글쇠 입력(Enter · Esc)은 덮개가 계속 받는다
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            win::fill(hdc, &Rect::new(0, 0, st.go_size.0, st.go_size.1), BG);
            win::fill(hdc, &st.go_rec, win::RED);
            win::draw_text(hdc, st.bold, lang::go(), &st.go_rec, rgb(255, 255, 255), true);
            // 프레임 수: 끝에 닿은 쪽 단추는 흐리게
            for (r, text, dir) in [(st.go_minus, "−", -1), (st.go_plus, "+", 1)] {
                win::fill(hdc, &r, GRAY);
                let live = step_fps(st.fps, dir) != st.fps;
                win::draw_text(hdc, st.bold, text, &r, if live { rgb(255, 255, 255) } else { rgb(0x80, 0x80, 0x80) }, true);
            }
            win::draw_text(hdc, st.font, &fps_text(st.fps), &st.go_fps, rgb(255, 255, 255), true);
            win::fill(hdc, &st.go_cancel, GRAY);
            win::draw_text(hdc, st.font, lang::cancel(), &st.go_cancel, rgb(255, 255, 255), true);
            EndPaint(hwnd, &ps);
        }
        WM_LBUTTONUP => {
            let (x, y) = win::lparam_xy(l);
            if st.go_rec.contains(x, y) {
                st.start();
            } else if st.go_minus.contains(x, y) {
                st.nudge_fps(-1);
            } else if st.go_plus.contains(x, y) {
                st.nudge_fps(1);
            } else if st.go_cancel.contains(x, y) {
                PostQuitMessage(0);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

/// 녹화 띠의 크기와 그 안의 자리
struct GoLayout {
    size: (i32, i32),
    rec: Rect,
    minus: Rect,
    fps: Rect,
    plus: Rect,
    cancel: Rect,
}

/// 녹화 띠 안의 자리(정지 띠와 같은 치수): 녹화 · − 초당 N프레임 + · 취소. fps는 처음 보여 줄 프레임 수
fn go_layout(hdc: HDC, bold: HFONT, font: HFONT, scale: f64, fps: f64) -> GoLayout {
    let px = |v: f64| (v * scale).round() as i32;
    let (rw, rh) = win::text_size(hdc, bold, lang::go());
    let (cw, _) = win::text_size(hdc, font, lang::cancel());
    // 프레임 수의 자리는 글자가 가장 길 때로 잡는다(바꿔도 단추가 움직이지 않게) — 지금 언어의 글자로 잰다
    let fw = win::text_size(hdc, font, &fps_text(30.0)).0.max(win::text_size(hdc, font, &fps_text(fps)).0);
    let gh = rh + px(14.0);
    let (top, ih) = (px(5.0), gh - px(10.0));
    let rec = Rect::new(px(5.0), top, rw + px(22.0), ih);
    let minus = Rect::new(rec.right() + px(10.0), top, ih, ih);
    let fps = Rect::new(minus.right(), top, fw + px(12.0), ih);
    let plus = Rect::new(fps.right(), top, ih, ih);
    let cancel = Rect::new(plus.right() + px(10.0), top, cw + px(18.0), ih);
    GoLayout { size: (cancel.right() + px(5.0), gh), rec, minus, fps, plus, cancel }
}

/// 위쪽 띠의 크기와 그 안의 자리
struct ToolLayout {
    size: (i32, i32),
    buttons: Vec<Button>,
    /// 종류(동영상 · 이미지)와 방식 사이의 금
    sep: Rect,
    /// 안내 글자의 자리
    hint: Rect,
}

/// 위쪽 띠의 단추를 늘어놓는다: 동영상 · 이미지 | 사각형 · 창 · 전체 화면 · (지난 영역) · 설정 · 닫기
fn tool_layout(hdc: HDC, font: HFONT, small: HFONT, scale: f64, last: bool) -> ToolLayout {
    let px = |v: f64| (v * scale).round() as i32;
    let (m, bh) = (px(6.0), px(36.0));
    let mut x = m;
    let mut items: Vec<(Act, &'static str)> = vec![(Act::Kind(Kind::Video), lang::video()), (Act::Kind(Kind::Image), lang::image()), (Act::Mode(Mode::Rect), lang::mode_rect()), (Act::Mode(Mode::Window), lang::mode_window()), (Act::Mode(Mode::Screen), lang::mode_screen())];
    if last {
        items.push((Act::Last, lang::last_region()));
    }
    items.push((Act::Settings, ""));
    items.push((Act::Close, ""));
    let mut buttons = Vec::new();
    let mut sep = Rect::new(0, 0, 0, 0);
    for (act, text) in items {
        let w = if text.is_empty() { px(40.0) } else { px(12.0 + 16.0 + 8.0 + 14.0) + win::text_size(hdc, font, text).0 };
        if act == Act::Settings {
            x += px(6.0);
        }
        buttons.push(Button { r: Rect::new(x, m, w, bh), act, text });
        x += w + px(2.0);
        if act == Act::Kind(Kind::Image) {
            // 종류와 방식 사이의 금
            sep = Rect::new(x + px(4.0), m + px(8.0), px(1.0).max(1), bh - px(16.0));
            x += px(11.0);
        }
    }
    // 띠의 너비는 단추들과 가장 긴 안내 글자 가운데 넓은 쪽. 단추들은 가운데로 민다
    let hints = [Kind::Video, Kind::Image].into_iter().flat_map(|k| [Mode::Rect, Mode::Window, Mode::Screen].into_iter().flat_map(move |m| [hint(k, m, false), hint(k, m, true)]));
    let need = hints.map(|t| win::text_size(hdc, small, t).0).max().unwrap_or(0) + px(24.0);
    let used = x - px(2.0) + m;
    let (tw, th) = (used.max(need), m + bh + px(24.0));
    for b in &mut buttons {
        b.r.x += (tw - used) / 2;
    }
    sep.x += (tw - used) / 2;
    ToolLayout { size: (tw, th), buttons, sep, hint: Rect::new(0, m + bh, tw, px(22.0)) }
}

/// 고르는 화면에서 고른 것
pub struct Picked {
    pub region: Rect,
    pub fps: f64,
    /// 녹화가 아니라 이미지 한 장인가
    pub image: bool,
}

/// 고르는 화면이 어떻게 끝났는가
pub enum Pick {
    Region(Picked),
    /// 위쪽 띠의 설정 단추를 눌렀다. 그때 이미지를 골라 두었으면 true(환경설정 창을 닫고 돌아올 때 그대로 띄운다)
    Settings(bool),
    Cancel,
}

/// 녹화인지 이미지인지, 영역과 프레임 수를 고른다. last는 지난번에 고른 영역(있으면 "지난 영역" 단추가 생긴다),
/// fps는 처음 보여 줄 프레임 수. image면 위쪽 띠가 이미지를 고른 채로 뜬다(--image)
pub fn pick(mons: &[Monitor], last: Option<Rect>, fps: f64, image: bool) -> Pick {
    let vs = geom::bounds(mons);
    let (cx, cy) = win::cursor_pos();
    // 띠는 마우스가 있는 모니터의 위쪽 가운데에 띄운다
    let Some(home) = mons.iter().find(|m| m.rect.contains(cx, cy)).or(mons.first()) else { return Pick::Cancel };
    unsafe {
        win::register_class("screen2webp.pick", Some(overlay_proc), IDC_CROSS, null_mut());
        win::register_class("screen2webp.tool", Some(tool_proc), IDC_ARROW, null_mut());
        let overlay = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wide("screen2webp.pick").as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, vs.x, vs.y, vs.w, vs.h, null_mut(), null_mut(), win::hinstance(), null());
        // 띠는 덮개가 임자인 창이라 늘 덮개 위에 있다
        let tool = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("screen2webp.tool").as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, 0, 0, 10, 10, overlay, null_mut(), win::hinstance(), null());
        win::register_class("screen2webp.go", Some(go_proc), IDC_ARROW, null_mut());
        let go = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("screen2webp.go").as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, 0, 0, 10, 10, overlay, null_mut(), win::hinstance(), null());
        if overlay.is_null() || tool.is_null() || go.is_null() {
            return Pick::Cancel;
        }

        // 덮개에 올릴 그림(32비트, 알파를 미리 곱한 색)
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = vs.w;
        bi.bmiHeader.biHeight = -vs.h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            ReleaseDC(null_mut(), screen);
            DestroyWindow(overlay);
            return Pick::Cancel;
        }
        let old = SelectObject(mem, bmp);

        let scale = home.scale;
        let mut st = Box::new(State {
            mons: mons.to_vec(),
            vs,
            scale,
            kind: if image { Kind::Image } else { Kind::Video },
            mode: Mode::Rect,
            overlay,
            tool,
            go,
            mem,
            bits: bits as *mut u32,
            anchor: None,
            sel: None,
            picked: false,
            drag: None,
            prev: None,
            press: None,
            last,
            result: None,
            settings: false,
            buttons: Vec::new(),
            hover: None,
            hint: Rect::new(0, 0, 0, 0),
            sep: Rect::new(0, 0, 0, 0),
            go_size: (0, 0),
            go_rec: Rect::new(0, 0, 0, 0),
            go_minus: Rect::new(0, 0, 0, 0),
            go_fps: Rect::new(0, 0, 0, 0),
            go_plus: Rect::new(0, 0, 0, 0),
            go_cancel: Rect::new(0, 0, 0, 0),
            fps,
            font: win::font(10.0, false, scale),
            small: win::font(9.0, false, scale),
            glyphs: win::icon_font((16.0 * scale).round() as i32),
            bold: win::font(10.0, true, scale),
        });

        let g = go_layout(screen, st.bold, st.font, scale, fps);
        (st.go_size, st.go_rec, st.go_minus, st.go_fps, st.go_plus, st.go_cancel) = (g.size, g.rec, g.minus, g.fps, g.plus, g.cancel);
        let t = tool_layout(screen, st.font, st.small, scale, last.is_some());
        ReleaseDC(null_mut(), screen);
        let (tw, th) = t.size;
        (st.buttons, st.sep, st.hint) = (t.buttons, t.sep, t.hint);

        let stp = &mut *st as *mut State;
        SetWindowLongPtrW(overlay, GWLP_USERDATA, stp as isize);
        SetWindowLongPtrW(tool, GWLP_USERDATA, stp as isize);
        SetWindowLongPtrW(go, GWLP_USERDATA, stp as isize);
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(tool, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as *const _, 4);

        st.redraw();
        ShowWindow(overlay, SW_SHOW);
        SetForegroundWindow(overlay);
        SetFocus(overlay);
        SetWindowPos(tool, HWND_TOPMOST, home.rect.x + (home.rect.w - tw) / 2, home.rect.y + st.px(28.0), tw, th, SWP_NOACTIVATE | SWP_SHOWWINDOW);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        ReleaseCapture();
        SetWindowLongPtrW(overlay, GWLP_USERDATA, 0);
        SetWindowLongPtrW(tool, GWLP_USERDATA, 0);
        SetWindowLongPtrW(go, GWLP_USERDATA, 0);
        DestroyWindow(go);
        DestroyWindow(tool);
        DestroyWindow(overlay);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        DeleteObject(st.font);
        DeleteObject(st.small);
        if let Some(f) = st.glyphs {
            DeleteObject(f);
        }
        DeleteObject(st.bold);
        // 덮개가 화면에서 사라질 때까지(찍히지 않게)
        let mut m: MSG = zeroed();
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {}
        std::thread::sleep(std::time::Duration::from_millis(200));
        let image = st.kind == Kind::Image;
        match st.result {
            _ if st.settings => Pick::Settings(image),
            Some(region) => Pick::Region(Picked { region, fps: st.fps, image }),
            None => Pick::Cancel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_steps() {
        assert_eq!(step_fps(8.0, 1), 10.0);
        assert_eq!(step_fps(8.0, -1), 5.0);
        assert_eq!(step_fps(30.0, 1), 30.0); // 끝에서는 그대로
        assert_eq!(step_fps(2.0, -1), 2.0);
        assert_eq!(step_fps(7.5, 1), 8.0); // 칸에 없는 값은 바로 옆 칸으로
        assert_eq!(step_fps(7.5, -1), 5.0);
        assert_eq!(step_fps(60.0, 1), 60.0);
        assert_eq!(step_fps(60.0, -1), 30.0);
        assert_eq!(step_fps(0.5, -1), 0.5);
        assert_eq!(fps_text(8.0), "초당 8프레임");
        assert_eq!(fps_text(7.5), "초당 7.5프레임");
    }

    /// 화면 DC와 띠의 글꼴 셋(보통 · 작은 · 굵은, 배율 100%)을 주고 f를 부른다. 창은 띄우지 않는다
    fn with_fonts<T>(f: impl FnOnce(HDC, HFONT, HFONT, HFONT) -> T) -> T {
        unsafe {
            let hdc = GetDC(null_mut());
            let fonts = [win::font(10.0, false, 1.0), win::font(9.0, false, 1.0), win::font(10.0, true, 1.0)];
            let out = f(hdc, fonts[0], fonts[1], fonts[2]);
            for font in fonts {
                DeleteObject(font);
            }
            ReleaseDC(null_mut(), hdc);
            out
        }
    }

    /// 위쪽 띠에서 단추의 자리를 오른쪽 끝부터 잰 것: (가까운 쪽, 먼 쪽)
    fn from_right(t: &ToolLayout, act: Act) -> Option<(i32, i32)> {
        t.buttons.iter().find(|b| b.act == act).map(|b| (t.size.0 - b.r.right(), t.size.0 - b.r.x))
    }

    /// 위쪽 띠 · 녹화 띠의 크기와 단추 자리(배율 100%) — 창에 메시지를 보내 시험할 때 기대는 값이다
    #[test]
    fn bar_sizes() {
        with_fonts(|hdc, font, small, bold| {
            // 위쪽 띠: 지난 영역이 있으면 667x66. 오른쪽부터 닫기 6~46 · 설정 48~88 · 지난 영역 96~
            let t = tool_layout(hdc, font, small, 1.0, true);
            assert_eq!(t.size, (667, 66));
            assert_eq!(from_right(&t, Act::Close), Some((6, 46)));
            assert_eq!(from_right(&t, Act::Settings), Some((48, 88)));
            assert_eq!(from_right(&t, Act::Last).map(|v| v.0), Some(96));
            let t = tool_layout(hdc, font, small, 1.0, false);
            assert_eq!(t.size, (558, 66));
            assert_eq!(from_right(&t, Act::Close), Some((6, 46)));
            assert_eq!(from_right(&t, Act::Settings), Some((48, 88)));
            // 녹화 띠: 325x31, 녹화 단추가 맨 왼쪽(띠의 (15,15)를 눌러 녹화한다)
            let g = go_layout(hdc, bold, font, 1.0, 8.0);
            assert_eq!(g.size, (325, 31));
            assert!(g.rec.contains(15, 15));
            // 프레임 수를 끝까지 올려도 띠가 넓어지지 않는다
            assert_eq!(go_layout(hdc, bold, font, 1.0, 30.0).size, g.size);
            // 띠의 글자가 그 글자 그대로다
            let texts: Vec<&str> = tool_layout(hdc, font, small, 1.0, true).buttons.iter().map(|b| b.text).collect();
            assert_eq!(texts, ["동영상", "이미지", "사각형", "창", "전체 화면", "지난 영역", "", ""]);
            assert_eq!((lang::go(), lang::cancel()), ("● 녹화 (Enter)", "취소"));
            assert_eq!(hint(Kind::Video, Mode::Rect, false), "끌어서 영역 선택 · Esc 취소");
        });
    }

    /// 어느 언어에서나 위쪽 띠 · 녹화 띠의 글자가 제자리에 다 들어가고, 닫기 · 설정 단추는 오른쪽 끝 그 자리에 있다
    #[test]
    fn bars_fit_their_text_in_both_languages() {
        with_fonts(|hdc, font, small, bold| {
            for l in [lang::Lang::Ko, lang::Lang::En] {
                lang::with(l, || {
                    for last in [true, false] {
                        let t = tool_layout(hdc, font, small, 1.0, last);
                        // 안내 글자가 단추들보다 길면 단추들이 가운데로 밀려 이 자리가 어긋난다
                        assert_eq!(from_right(&t, Act::Close), Some((6, 46)), "{l:?} last={last}");
                        assert_eq!(from_right(&t, Act::Settings), Some((48, 88)), "{l:?} last={last}");
                        assert_eq!(t.buttons[0].r.x, 6, "{l:?} last={last}");
                        for k in [Kind::Video, Kind::Image] {
                            for m in [Mode::Rect, Mode::Window, Mode::Screen] {
                                for picked in [false, true] {
                                    let text = hint(k, m, picked);
                                    assert!(win::text_size(hdc, small, text).0 < t.hint.w, "{l:?} {text}");
                                }
                            }
                        }
                        // 단추는 왼쪽부터 겹치지 않고 띠 안에 놓인다
                        for pair in t.buttons.windows(2) {
                            assert!(pair[0].r.right() < pair[1].r.x, "{l:?}");
                        }
                        assert!(t.buttons.iter().all(|b| b.r.right() < t.size.0 && b.r.bottom() < t.size.1));
                    }
                    // 녹화 띠: 프레임 수를 어느 칸으로 바꿔도 그 자리에 들어가고 띠의 크기가 그대로다
                    let g = go_layout(hdc, bold, font, 1.0, 8.0);
                    assert!(g.rec.contains(15, 15), "{l:?}");
                    assert!(win::text_size(hdc, bold, lang::go()).0 < g.rec.w && win::text_size(hdc, font, lang::cancel()).0 < g.cancel.w, "{l:?}");
                    for fps in FPS_STEPS {
                        assert!(win::text_size(hdc, font, &fps_text(fps)).0 < g.fps.w, "{l:?} {fps}");
                        assert_eq!(go_layout(hdc, bold, font, 1.0, fps).size, g.size, "{l:?} {fps}");
                    }
                    assert!(g.rec.right() < g.minus.x && g.minus.right() <= g.fps.x && g.fps.right() <= g.plus.x && g.plus.right() < g.cancel.x && g.cancel.right() < g.size.0, "{l:?}");
                });
            }
            lang::with(lang::Lang::En, || {
                let texts: Vec<&str> = tool_layout(hdc, font, small, 1.0, true).buttons.iter().map(|b| b.text).collect();
                assert_eq!(texts, ["Video", "Image", "Rectangle", "Window", "Full screen", "Last region", "", ""]);
                assert_eq!((lang::go(), fps_text(8.0), fps_text(7.5)), ("● Record (Enter)", "8 fps".to_string(), "7.5 fps".to_string()));
            });
        });
    }
}
