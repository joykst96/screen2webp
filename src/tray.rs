//! 백그라운드 상주: 트레이 아이콘과 전역 단축키. 단축키나 아이콘을 누르면 이 실행 파일을 한 번 더 띄워
//! 여느 때처럼 고르고 찍게 한다 — 찍는 흐름은 건드리지 않는다. 띄운 것이 끝나면 그 출력(저장한 파일 · 오류)을
//! 알림으로 보여 주고, 알림을 누르면 탐색기에서 파일을 보여 준다. 끝난 뒤 폴더를 바로 열지는 띄운 쪽이 환경설정을 보고 정한다
//! (이미지 · 동영상 따로 — 상주 쪽에서 --no-open으로 막지 않는다).
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::lang;
use crate::settings::Settings;
use crate::ui;
use crate::win::{self, wide};

const CLASS: &str = "screen2webp.tray";
/// 트레이 아이콘에서 온 알림(lParam = 마우스 메시지 · 알림을 눌렀다)
const WM_TRAY: u32 = WM_APP + 1;
/// 설정이 바뀌었다 — 다시 읽는다(상주를 껐으면 끝낸다)
const WM_RELOAD: u32 = WM_APP + 2;
/// 띄운 녹화 · 캡처가 끝났다(lParam = Box<Done>)
const WM_DONE: u32 = WM_APP + 3;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
/// 언어가 바뀌어 다시 뜨기로 했는데 띄운 것이 돌고 있었다 — 그것이 끝난 뒤 알림이 보일 시간을 주고 다시 뜬다
const TIMER_RESTART: usize = 1;
const KEY_VIDEO: i32 = 1;
const KEY_IMAGE: i32 = 2;
const MENU_VIDEO: usize = 1;
const MENU_IMAGE: usize = 2;
const MENU_PREFS: usize = 3;
const MENU_QUIT: usize = 4;

/// 띄운 것의 결과
struct Done {
    ok: bool,
    out: String,
    err: String,
}

struct State {
    hwnd: HWND,
    icon: HICON,
    /// 알림에 넣는 큰 아이콘
    big: HICON,
    set: Settings,
    /// 띄운 것이 아직 돌고 있다(그동안은 단축키를 눌러도 또 띄우지 않는다)
    busy: bool,
    /// 마지막으로 저장한 파일 — 알림을 누르면 탐색기에서 보여 준다
    last: Option<PathBuf>,
    /// 탐색기가 다시 떴을 때 오는 메시지(아이콘을 다시 넣어야 한다)
    taskbar_created: u32,
    /// 설정의 언어가 시작할 때와 달라졌다 — 띄운 것이 끝나면 다시 뜬다
    restart: bool,
}

fn find() -> HWND {
    unsafe { FindWindowW(wide(CLASS).as_ptr(), null()) }
}

/// 이 실행 파일을 --tray로 띄운다
fn spawn() {
    win::spawn_detached("--tray");
}

/// 상주하기로 해 두었는데 돌고 있지 않으면 띄운다(고르는 화면을 띄울 때마다 본다)
pub fn ensure(set: &Settings) {
    if set.tray && find().is_null() {
        spawn();
    }
}

/// 설정을 저장한 뒤: 상주를 켰으면 띄우고, 이미 돌고 있으면 다시 읽게 한다(껐으면 스스로 끝난다)
pub fn sync(set: &Settings) {
    let h = find();
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_RELOAD, 0, 0) };
    } else if set.tray {
        spawn();
    }
}

fn copy_to(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn keys_text(set: &Settings) -> String {
    let part = |name: &str, key: &str| (!key.is_empty()).then(|| format!("{name} {}", ui::key_label(key)));
    [part(lang::video(), &set.key_video), part(lang::image(), &set.key_image)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

unsafe fn icon_data(st: &State, flags: u32) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = zeroed();
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = st.hwnd;
    d.uID = 1;
    d.uFlags = flags;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = st.icon;
    let keys = keys_text(&st.set);
    copy_to(&mut d.szTip, &if keys.is_empty() { "screen2webp".to_string() } else { format!("screen2webp — {keys}") });
    d
}

unsafe fn add_icon(st: &State) {
    Shell_NotifyIconW(NIM_ADD, &icon_data(st, NIF_MESSAGE | NIF_ICON | NIF_TIP));
}

/// 알림을 띄운다(Windows 10 · 11에서는 화면 구석의 알림으로 보인다)
unsafe fn balloon(st: &State, title: &str, text: &str, error: bool) {
    let mut d = icon_data(st, NIF_INFO);
    // 떠 있는 알림을 먼저 지운다 — 안 지우면 새 알림이 앞의 것이 사라질 때까지(5초쯤) 기다린다
    Shell_NotifyIconW(NIM_MODIFY, &d);
    copy_to(&mut d.szInfoTitle, title);
    copy_to(&mut d.szInfo, text);
    d.dwInfoFlags = if error { NIIF_ERROR } else { NIIF_USER | NIIF_LARGE_ICON };
    d.hBalloonIcon = st.big;
    Shell_NotifyIconW(NIM_MODIFY, &d);
}

/// 단축키를 잡는다. 못 잡은 것(다른 프로그램이 쓰고 있다)의 이름을 돌려준다
unsafe fn register(st: &State) -> Vec<String> {
    let mut failed = Vec::new();
    for (id, key) in [(KEY_VIDEO, &st.set.key_video), (KEY_IMAGE, &st.set.key_image)] {
        if key.is_empty() {
            continue;
        }
        let ok = ui::parse_key(key).is_ok_and(|(mods, vk)| RegisterHotKey(st.hwnd, id, mods | MOD_NOREPEAT, vk) != 0);
        if !ok {
            failed.push(ui::key_label(key));
        }
    }
    failed
}

unsafe fn unregister(st: &State) {
    UnregisterHotKey(st.hwnd, KEY_VIDEO);
    UnregisterHotKey(st.hwnd, KEY_IMAGE);
}

/// 단축키를 잡고, 어떻게 되었는지 알림으로 알린다
unsafe fn announce(st: &State) {
    let failed = register(st);
    Shell_NotifyIconW(NIM_MODIFY, &icon_data(st, NIF_TIP));
    if !failed.is_empty() {
        balloon(st, lang::key_taken_title(), &lang::keys_taken(&failed.join(" · ")), true);
    } else {
        let keys = keys_text(&st.set);
        balloon(st, lang::tray_started(), &if keys.is_empty() { lang::tray_click().to_string() } else { keys }, false);
    }
}

/// 이 실행 파일을 한 번 더 띄워 고르고 찍게 한다. args는 덧붙일 옵션(--image · --settings)
unsafe fn launch(st: &mut State, args: &[&str], wait: bool) {
    if st.busy {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null());
    if !wait {
        // 환경설정 창: 끝나기를 기다리지 않는다(저장하면 그쪽에서 WM_RELOAD를 보낸다)
        if let Ok(child) = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            AllowSetForegroundWindow(child.id());
        }
        return;
    }
    match cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => {
            // 단축키 · 아이콘 입력을 받은 것은 이 프로그램이다 — 띄운 쪽이 앞 창이 될 수 있게 넘겨준다
            AllowSetForegroundWindow(child.id());
            st.busy = true;
            let hwnd = st.hwnd as isize;
            std::thread::spawn(move || {
                let done = match child.wait_with_output() {
                    Ok(o) => Done { ok: o.status.success(), out: String::from_utf8_lossy(&o.stdout).into_owned(), err: String::from_utf8_lossy(&o.stderr).into_owned() },
                    Err(e) => Done { ok: false, out: String::new(), err: e.to_string() },
                };
                PostMessageW(hwnd as HWND, WM_DONE, 0, Box::into_raw(Box::new(done)) as LPARAM);
            });
        }
        Err(e) => balloon(st, "screen2webp", &lang::err_launch(e), true),
    }
}

/// 띄운 것이 찍은 글자에서 (저장한 파일, 요약 줄)을 찾는다: 파일 길이 한 줄, 그 다음 줄이 요약이다.
/// 어느 언어의 출력이든 같은 모양이다 — 글자의 뜻은 읽지 않고, .webp · .png로 끝나는 줄만 찾는다
fn saved(out: &str) -> Option<(PathBuf, String)> {
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let i = lines.iter().position(|l| {
        let low = l.to_lowercase();
        low.ends_with(".webp") || low.ends_with(".png")
    })?;
    Some((PathBuf::from(lines[i]), lines.get(i + 1).copied().unwrap_or("").to_string()))
}

/// 설정을 다시 읽었을 때: 언어가 시작할 때와 달라졌는가. 언어는 프로그램이 시작할 때 한 번 정하므로(lang::get)
/// 메뉴 · 알림의 언어를 바꾸려면 다시 떠야 한다. SCREEN2WEBP_LANG이 주어져 있으면 설정을 고쳐도 달라지지 않는다
fn language_changed() -> bool {
    lang::detect() != lang::get()
}

/// 스스로 끝내고 새로 띄운다(새 언어로 뜬다). 창을 먼저 없앤다 — 상주는 하나만 돌고, 새로 뜨는 쪽이
/// 이 창이 있는지로 그것을 본다. 창을 없애면 단축키 · 아이콘도 놓는다(WM_DESTROY)
unsafe fn restart(st: &mut State) {
    st.restart = false;
    DestroyWindow(st.hwnd);
    spawn();
}

unsafe fn finished(st: &mut State, done: Done) {
    st.busy = false;
    if st.restart {
        // 방금 띄운 알림(저장한 파일)이 보일 시간을 준 뒤에 다시 뜬다 — 아이콘을 지우면 알림도 사라진다
        SetTimer(st.hwnd, TIMER_RESTART, 6000, None);
    }
    if !done.ok {
        let why = done.err.trim();
        balloon(st, "screen2webp", if why.is_empty() { lang::capture_failed() } else { why }, true);
    } else if let Some((path, summary)) = saved(&done.out) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // 알림을 누르면 탐색기에서 보여 준다
        balloon(st, &name, &format!("{summary}\n{}", path.parent().map_or(String::new(), |p| p.display().to_string())), false);
        st.last = Some(path);
    }
    // 취소했으면 아무것도 알리지 않는다
}

unsafe fn menu(st: &mut State) {
    let m = CreatePopupMenu();
    let item = |id: usize, name: &str, key: &str| {
        let text = if key.is_empty() { name.to_string() } else { format!("{name}\t{}", ui::key_label(key)) };
        AppendMenuW(m, MF_STRING | if st.busy && id != MENU_QUIT { MF_GRAYED } else { 0 }, id, wide(&text).as_ptr());
    };
    item(MENU_VIDEO, lang::menu_video(), &st.set.key_video);
    item(MENU_IMAGE, lang::menu_image(), &st.set.key_image);
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    item(MENU_PREFS, lang::menu_prefs(), "");
    item(MENU_QUIT, lang::menu_quit(), "");
    let (x, y) = win::cursor_pos();
    // 메뉴 밖을 누르면 닫히게 하려면 이 창이 앞 창이어야 한다
    SetForegroundWindow(st.hwnd);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, 0, st.hwnd, null()) as usize;
    PostMessageW(st.hwnd, WM_NULL, 0, 0);
    DestroyMenu(m);
    match cmd {
        MENU_VIDEO => launch(st, &[], true),
        MENU_IMAGE => launch(st, &["--image"], true),
        MENU_PREFS => launch(st, &["--settings"], false),
        MENU_QUIT => {
            DestroyWindow(st.hwnd);
        }
        _ => {}
    }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return DefWindowProcW(hwnd, msg, w, l) };
    match msg {
        WM_HOTKEY => match w as i32 {
            KEY_VIDEO => launch(st, &[], true),
            KEY_IMAGE => launch(st, &["--image"], true),
            _ => {}
        },
        WM_TRAY => match l as u32 {
            // 아이콘을 누르면 고르는 화면(동영상 · 이미지는 그 화면의 위쪽 띠에서 고른다)
            WM_LBUTTONUP => launch(st, &[], true),
            WM_RBUTTONUP => menu(st),
            NIN_BALLOONUSERCLICK => {
                if let Some(p) = &st.last {
                    win::reveal(p);
                }
            }
            _ => {}
        },
        WM_RELOAD => {
            unregister(st);
            st.set = Settings::load();
            if !st.set.tray {
                DestroyWindow(hwnd);
            } else if !language_changed() {
                st.restart = false;
                announce(st);
            } else if st.busy {
                // 띄운 것(고르는 화면 · 녹화)이 돌고 있다: 그 결과를 알림으로 보여 준 뒤에 다시 뜬다(finished)
                st.restart = true;
                announce(st);
            } else {
                restart(st);
            }
        }
        WM_TIMER if w == TIMER_RESTART => {
            KillTimer(hwnd, TIMER_RESTART);
            // 기다리는 사이에 또 띄웠으면 그것이 끝난 뒤로 미룬다. 그사이 언어를 되돌렸으면 그만둔다
            if st.restart && !st.busy {
                if st.set.tray && language_changed() {
                    restart(st);
                } else {
                    st.restart = false;
                }
            }
        }
        WM_DONE => finished(st, *Box::from_raw(l as *mut Done)),
        WM_DESTROY => {
            unregister(st);
            Shell_NotifyIconW(NIM_DELETE, &icon_data(st, 0));
            PostQuitMessage(0);
        }
        m if m == st.taskbar_created && m != 0 => add_icon(st),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

/// 상주한다: 트레이 아이콘을 넣고 단축키를 듣는다. 메뉴의 종료를 누르거나 환경설정에서 상주를 끌 때까지 돌아오지 않는다
pub fn run() -> Result<(), String> {
    if !find().is_null() {
        crate::say(lang::tray_already());
        return Ok(());
    }
    unsafe {
        // 터미널에서 띄웠어도 그 터미널을 놓는다 — 붙어 있으면 터미널을 닫을 때 같이 끝난다
        windows_sys::Win32::System::Console::FreeConsole();
        win::register_class(CLASS, Some(proc), IDC_ARROW, null_mut());
        // 보이지 않는 창: 단축키 · 트레이 알림을 받는다
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, wide(CLASS).as_ptr(), wide("screen2webp").as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), win::hinstance(), null());
        if hwnd.is_null() {
            return Err(lang::err_tray_window().into());
        }
        let mut st = Box::new(State { hwnd, icon: win::app_icon(GetSystemMetrics(SM_CXSMICON)), big: win::app_icon(GetSystemMetrics(SM_CXICON)), set: Settings::load(), busy: false, last: None, taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), restart: false });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *st as *mut State as isize);
        add_icon(&st);
        announce(&st);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyIcon(st.icon);
        DestroyIcon(st.big);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_saved_file() {
        let img = "영역 400x300 (왼쪽 위 2120,200)\nC:\\Users\\a\\Pictures\\screen2webp\\img-20261202-101500.webp\n이미지 · 400x300 · 16KB · 클립보드에 복사\n";
        let (p, s) = saved(img).unwrap();
        assert_eq!(p, PathBuf::from(r"C:\Users\a\Pictures\screen2webp\img-20261202-101500.webp"));
        assert_eq!(s, "이미지 · 400x300 · 16KB · 클립보드에 복사");
        let rec = "영역 400x300 (왼쪽 위 0,0) · 정지 F9\r\nD:\\out\\rec-1.webp\r\n5.5초 · 24프레임 · 400x300 · 5KB\r\n";
        assert_eq!(saved(rec).unwrap().1, "5.5초 · 24프레임 · 400x300 · 5KB");
        assert!(saved("취소했습니다.\n").is_none());
    }

    #[test]
    fn tooltip_keys() {
        let s = Settings::default();
        assert_eq!(keys_text(&s), "동영상 Ctrl+Shift+F9 · 이미지 Ctrl+Shift+F10");
        assert_eq!(keys_text(&Settings { key_video: String::new(), ..s }), "이미지 Ctrl+Shift+F10");
    }

    /// 영어 출력에서도 "파일 길 한 줄, 그 다음 줄이 요약"을 찾는다. 출력은 main이 찍는 것과 같은 문구로 짠다
    #[test]
    fn finds_saved_file_in_english_output() {
        lang::with(lang::Lang::En, || {
            let img = format!("{}\n{}\n{}\n", lang::region(400, 300, 2120, 200), r"C:\Users\a\Pictures\screen2webp\img-20261202-101500.webp", lang::image_summary(400, 300, 16, lang::copied()));
            assert!(img.starts_with("Region 400x300 (top-left 2120,200)\n"));
            let (p, s) = saved(&img).unwrap();
            assert_eq!(p, PathBuf::from(r"C:\Users\a\Pictures\screen2webp\img-20261202-101500.webp"));
            assert_eq!(s, "Image · 400x300 · 16KB · copied to clipboard");
            // 녹화: 앞에 안내 줄(화면 밖을 잘랐다 · 못 찍은 순간)이 끼어도 찾는다
            let rec = format!("{}\r\n{}\r\n{}\r\nD:\\out\\rec-1.webp\r\n{}\r\n", lang::region_stop(400, 300, 0, 0, "F9"), lang::cropped(), lang::missed(2), lang::video_summary(5.5, 24, 400, 300, 5));
            let (p, s) = saved(&rec).unwrap();
            assert_eq!(p, PathBuf::from(r"D:\out\rec-1.webp"));
            assert_eq!(s, "5.5s · 24 frames · 400x300 · 5KB");
            // 클립보드에 못 넣었을 때: 요약 줄 다음에 안내가 붙는다
            let img = format!("{}\nD:\\a.png\n{}\n{}\n", lang::region(10, 10, 0, 0), lang::image_summary(10, 10, 1, ""), lang::clipboard_failed());
            assert_eq!(saved(&img).unwrap().1, "Image · 10x10 · 1KB");
            assert!(saved(&format!("{}\n", lang::cancelled())).is_none());
            assert_eq!(keys_text(&Settings::default()), "Video Ctrl+Shift+F9 · Image Ctrl+Shift+F10");
        });
    }

    /// 파일 길이 아닌 줄을 파일로 잘못 읽지 않는다: 어느 언어에서든 출력의 다른 줄은 .webp · .png로 끝나지 않는다
    #[test]
    fn other_lines_are_not_taken_for_a_file() {
        for l in [lang::Lang::Ko, lang::Lang::En] {
            lang::with(l, || {
                let lines = [
                    lang::region(400, 300, 0, 0),
                    lang::region_stop(400, 300, 0, 0, "F9"),
                    lang::cropped().into(),
                    lang::missed(3),
                    lang::encoded_in(0.25),
                    lang::cancelled().into(),
                    lang::clipboard_failed().into(),
                    lang::settings_saved().into(),
                    lang::tray_already().into(),
                    lang::no_room_key("F9"),
                    lang::no_room_timed("F9", 5.0),
                    lang::key_taken("F9"),
                    lang::image_summary(400, 300, 16, lang::copied()),
                    lang::video_summary(5.5, 24, 400, 300, 5),
                ];
                for line in lines {
                    assert!(saved(&line).is_none(), "{l:?} {line}");
                }
            });
        }
    }
}
