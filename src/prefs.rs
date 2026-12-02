//! 환경설정 창: 저장할 폴더(이미지 · 동영상) · 끝난 뒤 폴더 열기(이미지 · 동영상) · 백그라운드 상주 · 상주 중의 단축키.
//! 녹화 띠와 같은 모양으로 직접 그린다(공용 컨트롤을 쓰지 않는다). 폴더는 탐색기 모양의 창에서 고르고,
//! 단축키는 칸을 누른 뒤 쓸 키를 눌러서 정한다 — 글자를 치는 칸이 없어서 한글 입력 상태와 상관없다.
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::geom::Rect;
use crate::lang;
use crate::settings::Settings;
use crate::ui::{self, BG, GRAY};
use crate::win::{self, rgb, wide};

const WHITE: COLORREF = rgb(255, 255, 255);
const DIM: COLORREF = rgb(0xb4, 0xb4, 0xb4);
const FIELD: COLORREF = rgb(0x2d, 0x2f, 0x33);
const HOVER: COLORREF = rgb(0x52, 0x56, 0x5a);
const ACCENT: COLORREF = rgb(0x60, 0xcd, 0xff);
const BLUE: COLORREF = rgb(0x2f, 0x6f, 0xd0);
const WARN: COLORREF = rgb(0xff, 0x8a, 0x80);
const WM_MOUSELEAVE: u32 = 0x02A3;
/// 입력기가 먼저 가져간 글쇠(한글 입력 상태의 글자 글쇠)
const VK_PROCESSKEY: u32 = 0xE5;

/// 누를 수 있는 것. bool은 이미지 쪽인가(false = 동영상)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Folder(bool),
    Reset(bool),
    /// 끝난 뒤 저장한 폴더를 여는가(체크박스)
    Open(bool),
    Tray,
    Key(bool),
    Clear(bool),
    Save,
    Cancel,
}

struct State {
    set: Settings,
    scale: f64,
    hits: Vec<(Rect, Hit)>,
    labels: Vec<(Rect, &'static str)>,
    /// 폴더 칸 [이미지, 동영상]
    dirs: [Rect; 2],
    note: Rect,
    msg_r: Rect,
    hover: Option<Hit>,
    /// 단축키를 받는 중인 칸(true = 이미지)
    capture: Option<bool>,
    /// 지금 눌려 있는 조합 키(이 창이 받은 글쇠로 센다)
    mods: u32,
    msg: String,
    saved: bool,
    font: HFONT,
    bold: HFONT,
    small: HFONT,
}

/// 단축키로 받을 수 있는가. 글자 · 숫자 등은 Ctrl이나 Alt와 함께여야 한다(혼자면 글자를 칠 수 없게 된다). F1~F24는 혼자도 된다
fn accept(mods: u32, vk: u32) -> Result<String, &'static str> {
    let text = ui::key_text(mods & !MOD_WIN, vk).ok_or(lang::err_key_unusable())?;
    if mods & (MOD_CONTROL | MOD_ALT) == 0 && !(0x70..=0x87).contains(&vk) {
        return Err(lang::err_key_alone());
    }
    Ok(text)
}

/// 저장하면 안 되는 까닭(없으면 None)
fn problem(set: &Settings) -> Option<String> {
    for k in [&set.key_video, &set.key_image] {
        if k.is_empty() {
            continue;
        }
        match ui::parse_key(k) {
            Err(e) => return Some(e),
            // 상주 프로그램이 F9를 쥐고 있으면 녹화를 F9로 멈출 수 없다
            Ok((0, 0x78)) => return Some(lang::err_key_f9().into()),
            Ok(_) => {}
        }
    }
    (!set.key_video.is_empty() && set.key_video == set.key_image).then(|| lang::err_keys_same().to_string())
}

/// 조합 키면 그 값(Win 키는 조합에 넣지 않으므로 0)
fn mod_of(vk: u32) -> Option<u32> {
    match vk {
        0x10 | 0xA0 | 0xA1 => Some(MOD_SHIFT),
        0x11 | 0xA2 | 0xA3 => Some(MOD_CONTROL),
        0x12 | 0xA4 | 0xA5 => Some(MOD_ALT),
        0x5B | 0x5C => Some(0),
        _ => None,
    }
}

impl State {
    fn px(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    fn dir_mut(&mut self, image: bool) -> &mut String {
        if image {
            &mut self.set.image_dir
        } else {
            &mut self.set.video_dir
        }
    }

    fn key_mut(&mut self, image: bool) -> &mut String {
        if image {
            &mut self.set.key_image
        } else {
            &mut self.set.key_video
        }
    }

    /// 체크박스의 네모(누르는 자리의 왼쪽 끝)
    fn tick(&self, r: &Rect) -> Rect {
        let side = self.px(16.0);
        Rect::new(r.x, r.y + (r.h - side) / 2, side, side)
    }

    /// 칸과 단추의 자리를 잡고, 창 안쪽의 크기를 돌려준다
    unsafe fn layout(&mut self, hdc: HDC) -> (i32, i32) {
        let tw = |f: HFONT, t: &str| win::text_size(hdc, f, t).0;
        let (m, rh, gap) = (self.px(18.0), self.px(30.0), self.px(10.0));
        let names = [lang::image_folder(), lang::video_folder(), lang::image_key(), lang::video_key(), lang::open_after()];
        let lw = names.iter().map(|t| tw(self.font, t)).max().unwrap_or(0) + self.px(16.0);
        let fw = self.px(330.0);
        let bw = |s: &State, t: &str| tw(s.font, t) + s.px(22.0);
        let (change, reset, clear) = (bw(self, lang::change()), bw(self, lang::default_folder()), bw(self, lang::clear()));
        let fx = m + lw;
        let mut y = m;
        for (i, image) in [true, false].into_iter().enumerate() {
            self.labels.push((Rect::new(m, y, lw, rh), names[i]));
            self.dirs[i] = Rect::new(fx, y, fw, rh);
            self.hits.push((Rect::new(fx + fw + self.px(8.0), y, change, rh), Hit::Folder(image)));
            self.hits.push((Rect::new(fx + fw + self.px(8.0) + change + self.px(6.0), y, reset, rh), Hit::Reset(image)));
            y += rh + gap;
        }
        let width = fx + fw + self.px(8.0) + change + self.px(6.0) + reset + m;
        // 체크박스가 누르는 자리: 네모 + 글자
        let cw = |s: &State, t: &str| s.px(16.0) + s.px(10.0) + tw(s.font, t);
        // 끝난 뒤 폴더 열기: 이미지 · 동영상 따로
        self.labels.push((Rect::new(m, y, lw, rh), lang::open_after()));
        let mut x = fx;
        for image in [true, false] {
            let w = cw(self, kind(image));
            self.hits.push((Rect::new(x, y, w, rh), Hit::Open(image)));
            x += w + self.px(24.0);
        }
        y += rh + gap + self.px(6.0);
        self.hits.push((Rect::new(m, y, cw(self, lang::stay_in_tray()), rh), Hit::Tray));
        y += rh + gap;
        for (i, image) in [true, false].into_iter().enumerate() {
            self.labels.push((Rect::new(m, y, lw, rh), names[2 + i]));
            let kw = self.px(170.0);
            self.hits.push((Rect::new(fx, y, kw, rh), Hit::Key(image)));
            self.hits.push((Rect::new(fx + kw + self.px(8.0), y, clear, rh), Hit::Clear(image)));
            y += rh + gap;
        }
        self.note = Rect::new(fx, y - self.px(4.0), width - fx - m, self.px(20.0));
        y += self.px(20.0) + gap;
        let (save, cancel) = (bw(self, lang::save()) + self.px(14.0), bw(self, lang::cancel()) + self.px(6.0));
        self.hits.push((Rect::new(width - m - cancel - self.px(8.0) - save, y, save, rh), Hit::Save));
        self.hits.push((Rect::new(width - m - cancel, y, cancel, rh), Hit::Cancel));
        self.msg_r = Rect::new(m, y, width - 2 * m - cancel - save - self.px(20.0), rh);
        (width, y + rh + m)
    }

    unsafe fn paint(&self, hdc: HDC, size: (i32, i32)) {
        win::fill(hdc, &Rect::new(0, 0, size.0, size.1), BG);
        let pad = self.px(9.0);
        let inset = |r: &Rect| Rect::new(r.x + pad, r.y, r.w - 2 * pad, r.h);
        for (r, t) in &self.labels {
            win::draw_text(hdc, self.font, t, r, WHITE, false);
        }
        for (r, image) in self.dirs.iter().zip([true, false]) {
            win::fill(hdc, r, FIELD);
            let chosen = !(if image { &self.set.image_dir } else { &self.set.video_dir }).trim().is_empty();
            // 정하지 않은 폴더는 기본 폴더를 흐리게 보여 준다
            win::draw_path(hdc, self.font, &self.set.dir(image).to_string_lossy(), &inset(r), if chosen { WHITE } else { DIM });
        }
        for &(r, hit) in &self.hits {
            let hot = self.hover == Some(hit);
            match hit {
                Hit::Tray | Hit::Open(_) => {
                    let (on, text) = match hit {
                        Hit::Open(image) => (self.set.open(image), kind(image)),
                        _ => (self.set.tray, lang::stay_in_tray()),
                    };
                    let tick = self.tick(&r);
                    win::fill(hdc, &tick, if hot { HOVER } else { GRAY });
                    if on {
                        win::fill(hdc, &tick.grow(-self.px(4.0)), ACCENT);
                    }
                    let x = tick.right() + self.px(10.0);
                    win::draw_text(hdc, self.font, text, &Rect::new(x, r.y, r.right() - x, r.h), WHITE, false);
                }
                Hit::Key(image) => {
                    let on = self.capture == Some(image);
                    win::fill(hdc, &r, if on { ACCENT } else { FIELD });
                    win::fill(hdc, &r.grow(-self.px(1.0).max(1)), if hot && !on { rgb(0x36, 0x39, 0x3d) } else { FIELD });
                    let key = if image { &self.set.key_image } else { &self.set.key_video };
                    let (text, color) = match (on, key.is_empty()) {
                        (true, _) => (lang::press_key().to_string(), ACCENT),
                        (false, true) => (lang::no_key().to_string(), DIM),
                        (false, false) => (ui::key_label(key), WHITE),
                    };
                    win::draw_text(hdc, self.font, &text, &inset(&r), color, false);
                }
                _ => {
                    let (text, base) = match hit {
                        Hit::Folder(_) => (lang::change(), GRAY),
                        Hit::Reset(_) => (lang::default_folder(), GRAY),
                        Hit::Clear(_) => (lang::clear(), GRAY),
                        Hit::Save => (lang::save(), BLUE),
                        _ => (lang::cancel(), GRAY),
                    };
                    win::fill(hdc, &r, if hot && hit != Hit::Save { HOVER } else { base });
                    win::draw_text(hdc, if hit == Hit::Save { self.bold } else { self.font }, text, &r, WHITE, true);
                }
            }
        }
        win::draw_text(hdc, self.small, lang::prefs_note(), &self.note, DIM, false);
        win::draw_text(hdc, self.small, &self.msg, &self.msg_r, WARN, false);
    }
}

/// 체크박스 옆의 글자
fn kind(image: bool) -> &'static str {
    if image {
        lang::image()
    } else {
        lang::video()
    }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

unsafe fn save(hwnd: HWND, st: &mut State) {
    st.capture = None;
    let failed = problem(&st.set).or_else(|| st.set.save().err());
    match failed {
        Some(why) => {
            st.msg = why;
            InvalidateRect(hwnd, null(), 0);
        }
        None => {
            st.saved = true;
            DestroyWindow(hwnd);
        }
    }
}

unsafe fn click(hwnd: HWND, hit: Hit) {
    let Some(st) = state(hwnd) else { return };
    let was = st.capture.take();
    st.msg.clear();
    match hit {
        Hit::Folder(image) => {
            // 고르는 창이 떠 있는 동안에도 이 창은 그려진다 — 상태를 쥔 채로 부르지 않는다
            let start = st.set.dir(image);
            let got = win::pick_folder(hwnd, &start);
            if let (Some(p), Some(st)) = (got, state(hwnd)) {
                *st.dir_mut(image) = p;
            }
        }
        Hit::Reset(image) => st.dir_mut(image).clear(),
        Hit::Open(true) => st.set.open_image = !st.set.open_image,
        Hit::Open(false) => st.set.open_video = !st.set.open_video,
        Hit::Tray => st.set.tray = !st.set.tray,
        Hit::Key(image) => {
            // 한 번 더 누르면 그만 받는다
            st.capture = (was != Some(image)).then_some(image);
            SetFocus(hwnd);
        }
        Hit::Clear(image) => st.key_mut(image).clear(),
        Hit::Save => return save(hwnd, st),
        Hit::Cancel => {
            DestroyWindow(hwnd);
            return;
        }
    }
    InvalidateRect(hwnd, null(), 0);
}

/// 글쇠를 눌렀다. 이 창이 썼으면 true(아니면 Windows의 기본 처리로 넘긴다 — Alt+F4 등)
unsafe fn key_down(hwnd: HWND, st: &mut State, w: WPARAM, l: LPARAM) -> bool {
    let mut vk = w as u32;
    if vk == VK_PROCESSKEY {
        vk = MapVirtualKeyW(((l >> 16) & 0xff) as u32, MAPVK_VSC_TO_VK);
    }
    if let Some(m) = mod_of(vk) {
        st.mods |= m;
        return st.capture.is_some();
    }
    let Some(image) = st.capture else {
        match vk {
            0x1B => {
                DestroyWindow(hwnd);
            }
            0x0D => save(hwnd, st),
            _ => return false,
        }
        return true;
    };
    let held = |key: VIRTUAL_KEY, m: u32| if GetKeyState(key as i32) < 0 { m } else { 0 };
    let mods = st.mods | held(VK_CONTROL, MOD_CONTROL) | held(VK_MENU, MOD_ALT) | held(VK_SHIFT, MOD_SHIFT);
    st.msg.clear();
    match vk {
        0x1B if mods == 0 => st.capture = None,
        0x08 | 0x2E if mods == 0 => {
            st.key_mut(image).clear();
            st.capture = None;
        }
        _ => match accept(mods, vk) {
            Ok(text) => {
                *st.key_mut(image) = text;
                st.capture = None;
            }
            Err(why) => st.msg = why.into(),
        },
    }
    InvalidateRect(hwnd, null(), 0);
    true
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
            let old = SelectObject(mem, bmp);
            st.paint(mem, (rc.right, rc.bottom));
            BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
        }
        WM_MOUSEMOVE => {
            let (x, y) = win::lparam_xy(l);
            let h = st.hits.iter().find(|(r, _)| r.contains(x, y)).map(|&(_, h)| h);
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
            if let Some(&(_, hit)) = st.hits.iter().find(|(r, _)| r.contains(x, y)) {
                click(hwnd, hit);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if !key_down(hwnd, st, w, l) {
                return DefWindowProcW(hwnd, msg, w, l);
            }
        }
        WM_KEYUP | WM_SYSKEYUP => {
            if let Some(m) = mod_of(w as u32) {
                st.mods &= !m;
            }
            if st.capture.is_none() {
                return DefWindowProcW(hwnd, msg, w, l);
            }
        }
        // 단축키를 받는 동안 Alt+글자가 띵 소리를 내지 않게
        WM_SYSCHAR if st.capture.is_some() => {}
        WM_KILLFOCUS => {
            st.mods = 0;
            if st.capture.take().is_some() {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

/// 환경설정 창을 띄운다. 저장했으면 true(상주 프로그램에도 알린다), 닫았으면 false
pub fn show() -> Result<bool, String> {
    let mons = win::monitors();
    let (cx, cy) = win::cursor_pos();
    // 마우스가 있는 모니터의 가운데에 띄운다
    let home = *mons.iter().find(|m| m.rect.contains(cx, cy)).or(mons.first()).ok_or(lang::err_no_monitor())?;
    let scale = home.scale;
    unsafe {
        win::register_class("screen2webp.prefs", Some(proc), IDC_ARROW, null_mut());
        let hwnd = CreateWindowExW(0, wide("screen2webp.prefs").as_ptr(), wide(lang::prefs_title()).as_ptr(), WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 200, 200, null_mut(), null_mut(), win::hinstance(), null());
        if hwnd.is_null() {
            return Err(lang::err_prefs_window().into());
        }
        let mut st = Box::new(State {
            set: Settings::load(),
            scale,
            hits: Vec::new(),
            labels: Vec::new(),
            dirs: [Rect::new(0, 0, 0, 0); 2],
            note: Rect::new(0, 0, 0, 0),
            msg_r: Rect::new(0, 0, 0, 0),
            hover: None,
            capture: None,
            mods: 0,
            msg: String::new(),
            saved: false,
            font: win::font(10.0, false, scale),
            bold: win::font(10.0, true, scale),
            small: win::font(9.0, false, scale),
        });
        let hdc = GetDC(hwnd);
        let (cw, ch) = st.layout(hdc);
        ReleaseDC(hwnd, hdc);
        // 창틀을 뺀 안쪽이 (cw, ch)가 되게 창의 크기를 잡는다
        let (mut wr, mut cr): (RECT, RECT) = (zeroed(), zeroed());
        GetWindowRect(hwnd, &mut wr);
        GetClientRect(hwnd, &mut cr);
        let (w, h) = (cw + (wr.right - wr.left) - cr.right, ch + (wr.bottom - wr.top) - cr.bottom);
        SetWindowPos(hwnd, null_mut(), home.work.x + (home.work.w - w) / 2, home.work.y + (home.work.h - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, &dark as *const _ as *const _, 4); // 제목 표시줄도 어둡게(DWMWA_USE_IMMERSIVE_DARK_MODE)
        let (small, big) = (win::app_icon(GetSystemMetrics(SM_CXSMICON)), win::app_icon(GetSystemMetrics(SM_CXICON)));
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, small as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
        if std::env::var_os("SCREEN2WEBP_LAYOUT").is_some() {
            // (시험용) 단추의 자리(창 안쪽 좌표의 가운데)를 찍는다 — 창에 누르는 메시지를 보내 시험할 때 쓴다
            for (r, hit) in &st.hits {
                crate::say(&format!("prefs {hit:?} {} {}", r.x + r.w / 2, r.y + r.h / 2));
            }
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *st as *mut State as isize);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if IsWindow(hwnd) != 0 {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DestroyWindow(hwnd);
        }
        for f in [st.font, st.bold, st.small] {
            DeleteObject(f);
        }
        DestroyIcon(small);
        DestroyIcon(big);
        if st.saved {
            crate::say(lang::settings_saved());
            crate::tray::sync(&st.set);
        }
        Ok(st.saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_to_accept() {
        assert_eq!(accept(MOD_CONTROL | MOD_SHIFT, 0x78).as_deref(), Ok("ctrl+shift+f9"));
        assert_eq!(accept(0, 0x77).as_deref(), Ok("f8")); // F 글쇠는 혼자도 된다
        assert_eq!(accept(MOD_ALT, 0x52).as_deref(), Ok("alt+r"));
        assert!(accept(0, 0x52).is_err()); // 글자 혼자
        assert!(accept(MOD_SHIFT, 0x52).is_err()); // Shift+글자는 대문자를 치는 것이다
        assert!(accept(MOD_CONTROL, 0x09).is_err()); // Tab — parse_key가 모르는 키
    }

    #[test]
    fn problems() {
        let ok = Settings::default();
        assert_eq!(problem(&ok), None);
        assert!(problem(&Settings { key_video: "f9".into(), ..ok.clone() }).is_some()); // 정지 단축키와 겹친다
        assert_eq!(problem(&Settings { key_video: "ctrl+f9".into(), ..ok.clone() }), None);
        assert!(problem(&Settings { key_video: "alt+r".into(), key_image: "alt+r".into(), ..ok.clone() }).is_some());
        // 둘 다 비워 두는 것은 된다(단축키 없이 트레이 아이콘만 쓴다)
        assert_eq!(problem(&Settings { key_video: String::new(), key_image: String::new(), ..ok }), None);
    }

    /// 시험용 창 상태(배율 100%, 설정은 기본값)
    fn fresh() -> State {
        State { set: Settings::default(), scale: 1.0, hits: Vec::new(), labels: Vec::new(), dirs: [Rect::new(0, 0, 0, 0); 2], note: Rect::new(0, 0, 0, 0), msg_r: Rect::new(0, 0, 0, 0), hover: None, capture: None, mods: 0, msg: String::new(), saved: false, font: win::font(10.0, false, 1.0), bold: win::font(10.0, true, 1.0), small: win::font(9.0, false, 1.0) }
    }

    /// 자리를 잡은 창 상태와 창 안쪽의 크기. 창은 띄우지 않는다
    fn laid_out() -> (State, (i32, i32)) {
        unsafe {
            let hdc = GetDC(null_mut());
            let mut st = fresh();
            let size = st.layout(hdc);
            ReleaseDC(null_mut(), hdc);
            for f in [st.font, st.bold, st.small] {
                DeleteObject(f);
            }
            (st, size)
        }
    }

    /// 단추의 가운데(SCREEN2WEBP_LAYOUT이 찍는 자리)
    fn center(st: &State, hit: Hit) -> Option<(i32, i32)> {
        st.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| (r.x + r.w / 2, r.y + r.h / 2))
    }

    /// 창 안쪽의 크기와 단추 자리(배율 100%) — 창에 메시지를 보내 시험할 때 기대는 값이다
    #[test]
    fn window_layout() {
        let (st, size) = laid_out();
        // 창틀(16x39)까지 635x381
        assert_eq!(size, (619, 342));
        assert_eq!(center(&st, Hit::Open(true)), Some((167, 113)));
        assert_eq!(center(&st, Hit::Open(false)), Some((256, 113)));
        assert_eq!(center(&st, Hit::Tray), Some((159, 159)));
        assert_eq!(center(&st, Hit::Key(true)), Some((220, 199)));
        assert_eq!(center(&st, Hit::Save), Some((508, 309)));
        assert_eq!(center(&st, Hit::Cancel), Some((574, 309)));
        // 창의 글자가 그 글자 그대로다
        let labels: Vec<&str> = st.labels.iter().map(|(_, t)| *t).collect();
        assert_eq!(labels, ["이미지 저장 폴더", "동영상 저장 폴더", "끝나면 폴더 열기", "이미지 단축키", "동영상 단축키"]);
        assert_eq!((lang::stay_in_tray(), lang::prefs_note()), ("백그라운드에 상주 (트레이 아이콘 · 단축키)", "단축키는 상주 중에만 동작 · 녹화 정지는 F9"));
        assert_eq!(accept(0, 0x52), Err("글자 · 숫자는 Ctrl이나 Alt와 함께 누르세요."));
        assert_eq!(problem(&Settings { key_video: "f9".into(), ..Settings::default() }).as_deref(), Some("F9는 녹화를 멈추는 단축키입니다. 다른 키로 정하세요."));
    }

    /// 어느 언어에서나 창의 글자가 제자리에 다 들어가고 서로 겹치지 않는다(직접 그리는 창이라 넘치면 잘린다)
    #[test]
    fn window_fits_its_text_in_both_languages() {
        for l in [lang::Lang::Ko, lang::Lang::En] {
            lang::with(l, || unsafe {
                let hdc = GetDC(null_mut());
                let mut st = fresh();
                let (w, h) = st.layout(hdc);
                let tw = |f: HFONT, t: &str| win::text_size(hdc, f, t).0;
                let (m, pad) = (st.px(18.0), st.px(9.0));
                // 왼쪽 라벨은 제 칸 안에(칸 뒤가 곧 폴더 칸 · 단축키 칸이다)
                for (r, t) in &st.labels {
                    assert!(tw(st.font, t) < r.w, "{l:?} {t}");
                }
                // 누르는 것들은 창 안에 있고 서로 겹치지 않는다
                for (i, (r, hit)) in st.hits.iter().enumerate() {
                    assert!(r.x >= m && r.right() <= w - m && r.bottom() <= h - m, "{l:?} {hit:?} {r:?} 창 {w}x{h}");
                    for (r2, hit2) in &st.hits[i + 1..] {
                        assert!(r.intersect(r2).is_none(), "{l:?} {hit:?} · {hit2:?}");
                    }
                }
                // 단추의 글자
                for (r, hit) in &st.hits {
                    let text = match hit {
                        Hit::Folder(_) => lang::change(),
                        Hit::Reset(_) => lang::default_folder(),
                        Hit::Clear(_) => lang::clear(),
                        Hit::Save => lang::save(),
                        Hit::Cancel => lang::cancel(),
                        _ => continue,
                    };
                    assert!(tw(st.bold, text) < r.w, "{l:?} {text}");
                }
                // 단축키 칸: 받는 중 · 없음 · 가장 긴 단축키
                let key = st.hits.iter().find(|(_, h)| *h == Hit::Key(true)).unwrap().0;
                for text in [lang::press_key(), lang::no_key(), "Ctrl+Alt+Shift+F12"] {
                    assert!(tw(st.font, text) <= key.w - 2 * pad, "{l:?} {text}");
                }
                // 단축키 아래의 안내와, 저장 단추 왼쪽에 뜨는 오류 문구
                assert!(tw(st.small, lang::prefs_note()) <= st.note.w, "{l:?} {} > {}", tw(st.small, lang::prefs_note()), st.note.w);
                let errors = [lang::err_key_unusable().to_string(), lang::err_key_alone().into(), lang::err_key_f9().into(), lang::err_keys_same().into(), lang::err_unknown_key("printscreen"), lang::err_missing_key("ctrl+shift")];
                for text in errors {
                    assert!(tw(st.small, &text) <= st.msg_r.w, "{l:?} {text}: {} > {}", tw(st.small, &text), st.msg_r.w);
                }
                for f in [st.font, st.bold, st.small] {
                    DeleteObject(f);
                }
                ReleaseDC(null_mut(), hdc);
            });
        }
    }
}
