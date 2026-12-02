//! 녹화하는 동안의 화면: 영역 둘레의 빨간 테두리와, 정지 버튼이 든 작은 띠.
//! 둘 다 영역 밖에 둔다(안에 들어가면 찍힌다). 포커스를 가져가지 않는다 — 찍히는 프로그램이 앞 창으로 남는다.
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::capture::{self, Recording, Shared};
use crate::encode::{self, Info};
use crate::geom::{self, Monitor, Rect};
use crate::lang;
use crate::win::{self, rgb, wide};

const T: i32 = 3; // 테두리 두께
pub(crate) const BG: COLORREF = rgb(0x20, 0x21, 0x24);
pub(crate) const GRAY: COLORREF = rgb(0x3c, 0x40, 0x43);
const WHITE: COLORREF = rgb(255, 255, 255);

/// "F9", "ctrl+alt+r" → (조합 키, 가상 키 코드)
pub fn parse_key(text: &str) -> Result<(u32, u32), String> {
    let (mut mods, mut vk) = (0u32, None);
    for part in text.to_lowercase().replace(' ', "").split('+') {
        match part {
            "alt" => mods |= MOD_ALT,
            "ctrl" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            "esc" => vk = Some(0x1B),
            "space" => vk = Some(0x20),
            "enter" => vk = Some(0x0D),
            "pause" => vk = Some(0x13),
            "scrolllock" => vk = Some(0x91),
            "printscreen" => vk = Some(0x2C),
            p => {
                let n = p.strip_prefix('f').and_then(|d| d.parse::<u32>().ok()).filter(|n| (1..=24).contains(n));
                let c = p.chars().next().filter(|c| p.chars().count() == 1 && c.is_ascii_alphanumeric());
                match (n, c) {
                    (Some(n), _) => vk = Some(0x70 + n - 1),
                    (None, Some(c)) => vk = Some(c.to_ascii_uppercase() as u32),
                    _ => return Err(lang::err_unknown_key(p)),
                }
            }
        }
    }
    vk.map(|v| (mods, v)).ok_or_else(|| lang::err_missing_key(text))
}

/// parse_key의 반대: (조합 키, 가상 키 코드) → "ctrl+shift+f9". parse_key가 모르는 키면 None
pub fn key_text(mods: u32, vk: u32) -> Option<String> {
    let name = match vk {
        0x1B => "esc".to_string(),
        0x20 => "space".into(),
        0x0D => "enter".into(),
        0x13 => "pause".into(),
        0x91 => "scrolllock".into(),
        0x2C => "printscreen".into(),
        0x70..=0x87 => format!("f{}", vk - 0x70 + 1),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_ascii_lowercase().to_string(),
        _ => return None,
    };
    let mods: String = [(MOD_CONTROL, "ctrl+"), (MOD_ALT, "alt+"), (MOD_SHIFT, "shift+"), (MOD_WIN, "win+")].iter().filter(|(m, _)| mods & m != 0).map(|(_, n)| *n).collect();
    Some(mods + &name)
}

/// 화면에 보여 줄 때의 모양: "ctrl+shift+f9" → "Ctrl+Shift+F9"
pub fn key_label(text: &str) -> String {
    let part = |p: &str| {
        let fkey = p.len() > 1 && p.starts_with('f') && p[1..].chars().all(|c| c.is_ascii_digit());
        if fkey || p.chars().count() == 1 {
            p.to_uppercase()
        } else {
            p[..1].to_uppercase() + &p[1..]
        }
    };
    text.to_lowercase().replace(' ', "").split('+').filter(|p| !p.is_empty()).map(part).collect::<Vec<_>>().join("+")
}

enum Phase {
    /// 테두리가 그려지기를 기다린다
    Wait,
    Rec(JoinHandle<Result<Recording, String>>),
    Save(JoinHandle<Result<Info, String>>, usize),
    Done,
}

struct State {
    cap: Option<capture::Options>,
    shared: Arc<Shared>,
    seconds: f64,
    out: PathBuf,
    opts: Option<encode::Options>,
    phase: Phase,
    opened: Instant,
    borders: Vec<HWND>,
    label: String,
    stop_text: String,
    // 띠 안의 자리
    r_label: Rect,
    r_stop: Option<Rect>,
    r_cancel: Rect,
    bold: HFONT,
    plain: HFONT,
    cancel: bool,
    progress: Arc<AtomicUsize>,
    stop_save: Arc<AtomicBool>,
    missed: usize,
    result: Option<Result<Info, String>>,
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            // 깜빡이지 않게 메모리에 그린 뒤 한 번에 옮긴다
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
            let old = SelectObject(mem, bmp);
            win::fill(mem, &Rect::new(0, 0, rc.right, rc.bottom), BG);
            win::draw_text(mem, st.bold, &st.label, &st.r_label, WHITE, false);
            if let Some(r) = &st.r_stop {
                win::fill(mem, r, win::RED);
                win::draw_text(mem, st.bold, &st.stop_text, r, WHITE, true);
            }
            win::fill(mem, &st.r_cancel, GRAY);
            win::draw_text(mem, st.plain, lang::cancel(), &st.r_cancel, WHITE, true);
            BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = win::lparam_xy(l);
            if st.r_stop.is_some_and(|r| r.contains(x, y)) {
                st.shared.stop.store(true, Relaxed);
            } else if st.r_cancel.contains(x, y) {
                st.cancel = true;
                st.shared.stop.store(true, Relaxed);
                st.stop_save.store(true, Relaxed);
            }
            0
        }
        WM_HOTKEY => {
            st.shared.stop.store(true, Relaxed);
            0
        }
        WM_TIMER => {
            tick(hwnd, st);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe fn set_label(hwnd: HWND, st: &mut State, s: String) {
    if st.label != s {
        st.label = s;
        InvalidateRect(hwnd, null(), 0);
    }
}

unsafe fn tick(hwnd: HWND, st: &mut State) {
    match std::mem::replace(&mut st.phase, Phase::Done) {
        Phase::Wait => {
            // 테두리가 그려진 뒤에 시작
            st.phase = if st.opened.elapsed().as_millis() >= 250 {
                let (cap, shared) = (st.cap.take().unwrap(), st.shared.clone());
                Phase::Rec(std::thread::spawn(move || capture::run(&cap, &shared)))
            } else {
                Phase::Wait
            };
        }
        Phase::Rec(h) => {
            let el = st.shared.started.lock().unwrap().map_or(0.0, |t| t.elapsed().as_secs_f64());
            set_label(hwnd, st, lang::rec_label(el, st.shared.frames.load(Relaxed)));
            if st.seconds > 0.0 && el >= st.seconds {
                st.shared.stop.store(true, Relaxed);
            }
            if !(st.shared.stop.load(Relaxed) && h.is_finished()) {
                st.phase = Phase::Rec(h);
                return;
            }
            for &b in &st.borders {
                ShowWindow(b, SW_HIDE); // 테두리가 사라지면 녹화가 끝난 것
            }
            let rec = match h.join() {
                Ok(Ok(rec)) if !st.cancel => rec,
                Ok(Ok(_)) => return PostQuitMessage(0),
                Ok(Err(e)) => {
                    st.result = Some(Err(e));
                    return PostQuitMessage(0);
                }
                Err(_) => {
                    st.result = Some(Err(lang::err_capture_died().into()));
                    return PostQuitMessage(0);
                }
            };
            st.missed = rec.missed;
            let n = rec.frames.len();
            st.r_stop = None;
            set_label(hwnd, st, lang::encoding(0, n));
            InvalidateRect(hwnd, null(), 0);
            let (out, opts, progress, stop) = (st.out.clone(), st.opts.take().unwrap(), st.progress.clone(), st.stop_save.clone());
            st.phase = Phase::Save(std::thread::spawn(move || encode::save(&rec, &out, &opts, &progress, &stop)), n);
        }
        Phase::Save(h, n) => {
            set_label(hwnd, st, lang::encoding(st.progress.load(Relaxed), n));
            if !h.is_finished() {
                st.phase = Phase::Save(h, n);
                return;
            }
            if !st.cancel {
                st.result = Some(h.join().unwrap_or_else(|_| Err(lang::err_encode_died().into())));
            }
            PostQuitMessage(0);
        }
        Phase::Done => {}
    }
}

/// 정지 띠의 크기와 그 안의 자리
struct BarLayout {
    size: (i32, i32),
    label: Rect,
    stop: Rect,
    cancel: Rect,
}

/// 정지 띠 안의 자리: 녹화 중 글자 · 정지 · 취소. 띠의 크기는 글자가 가장 길 때(lang::rec_widest — 지금 언어의 것)로
/// 재서 못 박는다. 짧은 글자로 재면 시간 · 프레임 수가 붙으면서 넓어져 영역 안으로 들어간다(찍힌다)
fn bar_layout(hdc: HDC, bold: HFONT, plain: HFONT, scale: f64, stop_text: &str) -> BarLayout {
    let px = |v: f64| (v * scale).round() as i32;
    let (lw, lh) = win::text_size(hdc, bold, &lang::rec_widest());
    let bh = lh + px(14.0);
    let (sw, _) = win::text_size(hdc, bold, stop_text);
    let (cw, _) = win::text_size(hdc, plain, lang::cancel());
    let label = Rect::new(px(10.0), 0, lw, bh);
    let stop = Rect::new(label.right() + px(10.0), px(5.0), sw + px(22.0), bh - px(10.0));
    let cancel = Rect::new(stop.right() + px(6.0), px(5.0), cw + px(18.0), bh - px(10.0));
    BarLayout { size: (cancel.right() + px(8.0), bh), label, stop, cancel }
}

fn popup(class: &str, r: Rect) -> HWND {
    unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide(class).as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, r.x, r.y, r.w, r.h, null_mut(), null_mut(), win::hinstance(), null()) }
}

/// 영역을 녹화한다. 정지(단축키 · 버튼 · seconds)하면 묶어서 (결과, 화면을 못 찍은 횟수), 취소하면 None
pub fn record(cap: capture::Options, key: &str, seconds: f64, mons: &[Monitor], out: PathBuf, opts: encode::Options) -> Result<Option<(Info, usize)>, String> {
    let (mods, vk) = parse_key(key)?;
    let region = cap.region;
    let scale = geom::home_monitor(&region, mons).map_or(1.0, |m| m.scale);
    unsafe {
        win::register_class("screen2webp.border", Some(DefWindowProcW), IDC_ARROW, CreateSolidBrush(win::RED));
        win::register_class("screen2webp.bar", Some(bar_proc), IDC_ARROW, null_mut());

        let (bold, plain) = (win::font(10.0, true, scale), win::font(10.0, false, scale));
        let bar = popup("screen2webp.bar", Rect::new(0, 0, 10, 10));
        let hot = RegisterHotKey(bar, 1, mods | MOD_NOREPEAT, vk) != 0;
        let stop_text = if hot { lang::stop_with(&key.to_uppercase()) } else { lang::stop().to_string() };
        // 띠의 크기를 잰다
        let hdc = GetDC(null_mut());
        let BarLayout { size: (bw, bh), label: r_label, stop: r_stop, cancel: r_cancel } = bar_layout(hdc, bold, plain, scale, &stop_text);
        ReleaseDC(null_mut(), hdc);

        let spot = geom::place_bar(&region, bw, bh, mons, T, 6);
        let fail = |msg: String| {
            UnregisterHotKey(bar, 1);
            DestroyWindow(bar);
            Err(msg)
        };
        match spot {
            // 영역이 모니터를 전부 덮었다 — 띠를 띄울 자리가 없다(찍히면 안 된다)
            None if !hot && !(seconds > 0.0) => return fail(lang::err_cannot_stop(&key.to_uppercase())),
            None if hot => crate::say(&lang::no_room_key(&key.to_uppercase())),
            None => crate::say(&lang::no_room_timed(&key.to_uppercase(), seconds)),
            Some(_) if !hot => crate::say(&lang::key_taken(&key.to_uppercase())),
            Some(_) => {}
        }

        let (x, y, w, h) = (region.x, region.y, region.w, region.h);
        let borders: Vec<HWND> = [Rect::new(x - T, y - T, w + 2 * T, T), Rect::new(x - T, y + h, w + 2 * T, T), Rect::new(x - T, y, T, h), Rect::new(x + w, y, T, h)].into_iter().map(|r| popup("screen2webp.border", r)).collect();
        let st = Box::into_raw(Box::new(State {
            cap: Some(cap),
            shared: Arc::new(Shared::default()),
            seconds,
            out,
            opts: Some(opts),
            phase: Phase::Wait,
            opened: Instant::now(),
            borders: borders.clone(),
            label: lang::recording().into(),
            stop_text,
            r_label,
            r_stop: Some(r_stop),
            r_cancel,
            bold,
            plain,
            cancel: false,
            progress: Arc::new(AtomicUsize::new(0)),
            stop_save: Arc::new(AtomicBool::new(false)),
            missed: 0,
            result: None,
        }));
        SetWindowLongPtrW(bar, GWLP_USERDATA, st as isize);
        for &b in &borders {
            ShowWindow(b, SW_SHOWNOACTIVATE);
        }
        if let Some((bx, by)) = spot {
            SetWindowPos(bar, HWND_TOPMOST, bx, by, bw, bh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        SetTimer(bar, 1, 50, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(bar, 1);
        UnregisterHotKey(bar, 1);
        SetWindowLongPtrW(bar, GWLP_USERDATA, 0);
        DestroyWindow(bar);
        for &b in &borders {
            DestroyWindow(b);
        }
        let st = Box::from_raw(st);
        DeleteObject(st.bold);
        DeleteObject(st.plain);
        match st.result {
            Some(Ok(info)) => Ok(Some((info, st.missed))),
            Some(Err(e)) => Err(e),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for text in ["f9", "ctrl+shift+f9", "ctrl+alt+r", "alt+shift+1", "ctrl+f24", "shift+space", "pause"] {
            let (mods, vk) = parse_key(text).unwrap();
            assert_eq!(key_text(mods, vk).as_deref(), Some(text));
        }
        // 조합 키의 차례는 늘 ctrl · alt · shift · win
        let (mods, vk) = parse_key("Shift+Ctrl+A").unwrap();
        assert_eq!(key_text(mods, vk).as_deref(), Some("ctrl+shift+a"));
        assert_eq!(key_text(0, 0xBA), None); // ; — parse_key가 모르는 키
        assert_eq!(key_label("ctrl+shift+f9"), "Ctrl+Shift+F9");
        assert_eq!(key_label("alt+r"), "Alt+R");
        assert_eq!(key_label("pause"), "Pause");
    }

    /// 화면 DC와 띠의 글꼴 둘(굵은 · 보통, 배율 100%)을 주고 f를 부른다. 창은 띄우지 않는다
    fn with_fonts<T>(f: impl FnOnce(HDC, HFONT, HFONT) -> T) -> T {
        unsafe {
            let hdc = GetDC(null_mut());
            let (bold, plain) = (win::font(10.0, true, 1.0), win::font(10.0, false, 1.0));
            let out = f(hdc, bold, plain);
            DeleteObject(bold);
            DeleteObject(plain);
            ReleaseDC(null_mut(), hdc);
            out
        }
    }

    /// 정지 띠의 크기(배율 100%). 글자가 가장 길 때로 잰 값이라 녹화 중에 바뀌지 않는다
    #[test]
    fn bar_size() {
        with_fonts(|hdc, bold, plain| {
            assert_eq!(bar_layout(hdc, bold, plain, 1.0, "■ 정지 (F9)").size, (394, 31));
            // 단축키를 못 잡았을 때
            assert_eq!(bar_layout(hdc, bold, plain, 1.0, "■ 정지").size, (364, 31));
            // 띠에 뜨는 글자가 그 글자 그대로다
            assert_eq!((lang::stop_with("F9"), lang::stop(), lang::cancel()), ("■ 정지 (F9)".to_string(), "■ 정지", "취소"));
        });
    }

    /// 어느 언어에서나 띠에 뜨는 글자가 제자리에 다 들어간다 — 띠는 그 언어의 가장 긴 글자로 잰다
    #[test]
    fn bar_fits_its_text_in_both_languages() {
        with_fonts(|hdc, bold, plain| {
            for l in [lang::Lang::Ko, lang::Lang::En] {
                lang::with(l, || {
                    for stop in [lang::stop_with("F9"), lang::stop_with("CTRL+ALT+SHIFT+F12"), lang::stop().to_string()] {
                        let b = bar_layout(hdc, bold, plain, 1.0, &stop);
                        // 시간 · 프레임 수가 붙어도, 묶는 중으로 바뀌어도 글자 자리를 넘지 않는다
                        for label in [lang::recording().to_string(), lang::rec_label(0.0, 0), lang::rec_label(123.4, 1), lang::rec_label(9999.9, 99999), lang::encoding(0, 99999), lang::encoding(99999, 99999)] {
                            assert!(win::text_size(hdc, bold, &label).0 <= b.label.w, "{l:?} {label}");
                        }
                        assert!(win::text_size(hdc, bold, &stop).0 < b.stop.w, "{l:?} {stop}");
                        assert!(win::text_size(hdc, plain, lang::cancel()).0 < b.cancel.w, "{l:?}");
                        // 자리가 겹치지 않고 띠 안에 있다
                        assert!(b.label.right() <= b.stop.x && b.stop.right() <= b.cancel.x && b.cancel.right() < b.size.0, "{l:?} {stop}");
                    }
                });
            }
        });
    }
}
