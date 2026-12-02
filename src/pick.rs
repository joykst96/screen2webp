//! 영역 고르기. Windows 캡처 도구(Win+Shift+S)처럼 화면을 어둡게 덮고, 위쪽 가운데의 띠에서 방식을 고른다:
//! 사각형(끌어서) · 창(눌러서) · 전체 화면(모니터를 눌러서). 고른 부분만 밝게 뚫려 보인다.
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

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Mode(Mode),
    Last,
    Close,
}

struct Button {
    r: Rect,
    act: Act,
    text: &'static str,
}

struct State {
    mons: Vec<Monitor>,
    vs: Rect,
    scale: f64,
    mode: Mode,
    overlay: HWND,
    tool: HWND,
    mem: HDC,
    bits: *mut u32,
    /// 끌기 시작한 점(화면 좌표)
    anchor: Option<(i32, i32)>,
    /// 지금 밝게 보이는 곳(화면 좌표)
    sel: Option<Rect>,
    last: Option<Rect>,
    result: Option<Rect>,
    buttons: Vec<Button>,
    hover: Option<usize>,
    hint: Rect,
    font: HFONT,
    small: HFONT,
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
            Mode::Window => window_at(x, y, [self.overlay, self.tool]).map(|(r, whole)| match self.monitor_at(x, y) {
                // 바탕 화면과 최대화한 창은 그 모니터 안으로(최대화한 창은 테두리가 모니터 밖으로 조금 나가 있다)
                Some(m) if whole => r.intersect(&m).unwrap_or(m),
                _ => r,
            }),
            Mode::Screen => self.monitor_at(x, y),
        }
    }

    fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.anchor = None;
        unsafe {
            ReleaseCapture();
            InvalidateRect(self.tool, null(), 0);
        }
        self.select(None);
    }

    fn hint_text(&self) -> &'static str {
        match self.mode {
            Mode::Rect => "끌어서 영역 선택 · Esc 취소",
            Mode::Window => "창을 눌러 선택 · Esc 취소",
            Mode::Screen => "모니터를 눌러 선택 · Esc 취소",
        }
    }
}

/// (x, y)에 있는 맨 위의 창과 그 자리. 둘째 값은 모니터 안으로 잘라야 하는 창(바탕 화면 · 최대화한 창)인지
fn window_at(x: i32, y: i32, own: [HWND; 2]) -> Option<(Rect, bool)> {
    struct Find {
        x: i32,
        y: i32,
        own: [HWND; 2],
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
            let t = st.target(x, y);
            st.select(t);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = at();
            if st.mode == Mode::Rect {
                st.anchor = Some((x, y));
                SetCapture(hwnd);
            } else if let Some(r) = st.target(x, y) {
                st.result = Some(r);
                PostQuitMessage(0);
            }
        }
        WM_LBUTTONUP if st.anchor.is_some() => {
            let (x, y) = at();
            let r = st.target(x, y);
            st.anchor = None;
            ReleaseCapture();
            match r {
                Some(r) if r.w >= MIN && r.h >= MIN => {
                    st.result = Some(r);
                    PostQuitMessage(0);
                }
                _ => st.select(None), // 너무 작다 — 다시 고른다
            }
        }
        WM_RBUTTONUP => PostQuitMessage(0),
        WM_KEYDOWN if w as u16 == VK_ESCAPE => PostQuitMessage(0),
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
                let on = b.act == Act::Mode(st.mode);
                if on || st.hover == Some(i) {
                    win::fill(mem, &b.r, if on { rgb(0x3a, 0x3a, 0x3a) } else { rgb(0x2d, 0x2d, 0x2d) });
                }
                if on {
                    // 고른 방식 아래의 밑줄
                    win::fill(mem, &Rect::new(b.r.x + st.px(10.0), b.r.bottom() - st.px(3.0), b.r.w - st.px(20.0), st.px(3.0)), rgb(0x60, 0xcd, 0xff));
                }
                let iw = st.px(16.0);
                let ix = if b.text.is_empty() { b.r.x + b.r.w / 2 } else { b.r.x + st.px(12.0) + iw / 2 };
                icon(mem, b.act, (ix, b.r.y + b.r.h / 2), st.scale, rgb(255, 255, 255));
                if !b.text.is_empty() {
                    let t = Rect::new(b.r.x + st.px(12.0) + iw + st.px(8.0), b.r.y, b.r.w, b.r.h);
                    win::draw_text(mem, st.font, b.text, &t, rgb(255, 255, 255), false);
                }
            }
            win::draw_text(mem, st.small, st.hint_text(), &st.hint, rgb(0xb4, 0xb4, 0xb4), true);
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
                Some(Act::Mode(m)) => st.set_mode(m),
                Some(Act::Last) => {
                    st.result = st.last;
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

/// 영역을 고른다. last는 지난번에 고른 영역(있으면 "지난 영역" 단추가 생긴다). 취소하면 None
pub fn pick(mons: &[Monitor], last: Option<Rect>) -> Option<Rect> {
    let vs = geom::bounds(mons);
    let (cx, cy) = win::cursor_pos();
    // 띠는 마우스가 있는 모니터의 위쪽 가운데에 띄운다
    let home = mons.iter().find(|m| m.rect.contains(cx, cy)).or(mons.first())?;
    unsafe {
        win::register_class("screen2webp.pick", Some(overlay_proc), IDC_CROSS, null_mut());
        win::register_class("screen2webp.tool", Some(tool_proc), IDC_ARROW, null_mut());
        let overlay = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wide("screen2webp.pick").as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, vs.x, vs.y, vs.w, vs.h, null_mut(), null_mut(), win::hinstance(), null());
        // 띠는 덮개가 임자인 창이라 늘 덮개 위에 있다
        let tool = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("screen2webp.tool").as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, 0, 0, 10, 10, overlay, null_mut(), win::hinstance(), null());
        if overlay.is_null() || tool.is_null() {
            return None;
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
            return None;
        }
        let old = SelectObject(mem, bmp);

        let scale = home.scale;
        let mut st = Box::new(State {
            mons: mons.to_vec(),
            vs,
            scale,
            mode: Mode::Rect,
            overlay,
            tool,
            mem,
            bits: bits as *mut u32,
            anchor: None,
            sel: None,
            last,
            result: None,
            buttons: Vec::new(),
            hover: None,
            hint: Rect::new(0, 0, 0, 0),
            font: win::font(10.0, false, scale),
            small: win::font(9.0, false, scale),
        });

        // 띠의 단추를 늘어놓는다
        let (m, bh) = (st.px(6.0), st.px(36.0));
        let mut x = m;
        let mut items: Vec<(Act, &'static str)> = vec![(Act::Mode(Mode::Rect), "사각형"), (Act::Mode(Mode::Window), "창"), (Act::Mode(Mode::Screen), "전체 화면")];
        if last.is_some() {
            items.push((Act::Last, "지난 영역"));
        }
        items.push((Act::Close, ""));
        for (act, text) in items {
            let w = if text.is_empty() { st.px(40.0) } else { st.px(12.0 + 16.0 + 8.0 + 14.0) + win::text_size(screen, st.font, text).0 };
            if act == Act::Close {
                x += st.px(6.0);
            }
            st.buttons.push(Button { r: Rect::new(x, m, w, bh), act, text });
            x += w + st.px(2.0);
        }
        ReleaseDC(null_mut(), screen);
        let (tw, th) = (x - st.px(2.0) + m, m + bh + st.px(24.0));
        st.hint = Rect::new(0, m + bh, tw, st.px(22.0));

        let stp = &mut *st as *mut State;
        SetWindowLongPtrW(overlay, GWLP_USERDATA, stp as isize);
        SetWindowLongPtrW(tool, GWLP_USERDATA, stp as isize);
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
        DestroyWindow(tool);
        DestroyWindow(overlay);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        DeleteObject(st.font);
        DeleteObject(st.small);
        // 덮개가 화면에서 사라질 때까지(찍히지 않게)
        let mut m: MSG = zeroed();
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {}
        std::thread::sleep(std::time::Duration::from_millis(200));
        st.result
    }
}
