//! 화면 글자 · 터미널 출력 · 오류 문구 · 명령줄 안내의 두 언어(한국어 · 영어).
//!
//! 한 문구의 두 언어를 한자리에 나란히 적는다(`fixed!` · `formed!` · `ARGS`) — 한쪽을 빠뜨리면 컴파일되지 않고,
//! 영어 쪽에 한글이 남았거나 끼워 넣는 값의 자리가 서로 다르면 시험이 잡는다.
//! 한국어 쪽은 2026-12-03에 다듬었다: 메시지 · 오류 · 도움말은 합니다체, 화면의 짧은 라벨은 명사형.
//! 찍다 · 묶다 · 일꾼이 아니라 캡처 · 인코딩 · 워커라고 쓴다. 한국어 문구를 고치면 영어 쪽도 같이 본다.
//!
//! 언어는 프로그램이 시작할 때 한 번 정한다: 환경 변수 `SCREEN2WEBP_LANG`(ko · en) → 설정 파일의 `"lang"`(auto · ko · en)
//! → Windows의 표시 언어(한국어면 한국어, 아니면 영어). 상주 프로그램이 띄우는 것도 같은 환경 변수 · 같은 설정 파일을 본다.
use std::fmt::{Debug, Display};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    /// "ko" · "en"(대소문자 무관, "ko-KR" · "en_US" 꼴도). 그 밖의 값("auto" · 빈 값 · 모르는 언어)은 None
    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim().to_ascii_lowercase().split(['-', '_']).next() {
            Some("ko") => Some(Lang::Ko),
            Some("en") => Some(Lang::En),
            _ => None,
        }
    }
}

/// 언어를 고른다: 환경 변수 > 설정 파일 > Windows의 표시 언어. 앞의 것이 없거나 모르는 값이면 다음 것을 본다
pub fn choose(env: Option<&str>, setting: Option<&str>, ui_korean: bool) -> Lang {
    env.and_then(Lang::parse).or_else(|| setting.and_then(Lang::parse)).unwrap_or(if ui_korean { Lang::Ko } else { Lang::En })
}

/// Windows의 언어 번호(LANGID)가 한국어인가. 아래 10비트가 주 언어이고 한국어는 0x12다(LANG_KOREAN)
pub fn is_korean(langid: u16) -> bool {
    langid & 0x3ff == 0x12
}

/// 지금 정한다면 고를 언어(환경 변수 · 설정 파일 · Windows를 다시 읽는다). 상주 프로그램이 설정을 다시 읽을 때
/// 시작할 때의 언어(get)와 견준다 — 달라졌으면 다시 떠야 메뉴 · 알림의 언어가 바뀐다
#[cfg(not(test))]
pub fn detect() -> Lang {
    let env = std::env::var("SCREEN2WEBP_LANG").ok();
    let setting = std::fs::read_to_string(crate::settings::path()).ok().and_then(|t| crate::settings::lang_value(&t));
    // 사용자가 Windows에서 고른 표시 언어(메뉴 · 창의 글자가 나오는 언어)
    let ui = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    choose(env.as_deref(), setting.as_deref(), is_korean(ui))
}

/// 지금의 언어. 처음 부를 때 한 번 정하고 프로그램이 끝날 때까지 그대로다
#[cfg(not(test))]
pub fn get() -> Lang {
    static LANG: std::sync::OnceLock<Lang> = std::sync::OnceLock::new();
    *LANG.get_or_init(detect)
}

// 시험에서는 PC의 언어를 따르지 않는다: 늘 한국어이고(문구를 견주는 시험이 어느 PC에서나 같게),
// 영어를 볼 때만 그 스레드에서 with로 바꾼다
#[cfg(test)]
thread_local! {
    static FORCED: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::Ko) };
}

#[cfg(test)]
pub fn get() -> Lang {
    FORCED.with(std::cell::Cell::get)
}

#[cfg(test)]
pub fn detect() -> Lang {
    get()
}

/// (시험용) 이 스레드의 언어를 l로 바꿔 놓고 f를 부른다
#[cfg(test)]
pub fn with<T>(l: Lang, f: impl FnOnce() -> T) -> T {
    let old = FORCED.with(|c| c.replace(l));
    let out = f();
    FORCED.with(|c| c.set(old));
    out
}

/// 끼워 넣는 값이 없는 문구: `이름 = "한국어", "영어";`
macro_rules! fixed {
    ($($(#[$doc:meta])* $name:ident = $ko:literal, $en:literal;)*) => {
        $($(#[$doc])* pub fn $name() -> &'static str {
            match get() {
                Lang::Ko => $ko,
                Lang::En => $en,
            }
        })*
        /// (시험용) 문구 전부: (이름, 한국어, 영어)
        #[cfg(test)]
        const FIXED: &[(&str, &str, &str)] = &[$((stringify!($name), $ko, $en)),*];
    };
}

/// 값을 끼워 넣는 문구: `이름(값: 형, …) = "한국어 {값}", "영어 {값}";`
/// 두 언어가 모든 값을 써야 컴파일된다(안 쓴 값이 있으면 format!이 막는다)
macro_rules! formed {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) = $ko:literal, $en:literal;)*) => {
        $($(#[$doc])* pub fn $name($($arg: $ty),*) -> String {
            match get() {
                Lang::Ko => format!($ko, $($arg = $arg),*),
                Lang::En => format!($en, $($arg = $arg),*),
            }
        })*
        /// (시험용) 문구 전부: (이름, 한국어, 영어)
        #[cfg(test)]
        const FORMED: &[(&str, &str, &str)] = &[$((stringify!($name), $ko, $en)),*];
    };
}

fixed! {
    // ── 명령줄 안내(main.rs)
    about = "화면의 원하는 영역을 작은 애니메이션 WebP로 녹화합니다. 무손실 이미지 한 장도 캡처할 수 있습니다.", "Record a region of the screen as a small animated webp. Also captures a single lossless image.";
    /// clap의 안내 틀. {about} · {usage} · {all-args}는 clap이 채운다
    help_template = "\
{about}

사용법: {usage}

{all-args}

예:
  screen2webp                                   동영상이나 이미지를 고른 뒤 영역 선택(녹화는 F9로 정지)
  screen2webp --last                            지난번에 선택한 영역으로 바로 녹화
  screen2webp --region 100,100,920,600 --seconds 8   영역 선택 없이 8초 녹화
  screen2webp --image --last                    지난 영역을 이미지로 캡처(무손실, 클립보드에도 복사)
  screen2webp --settings                        환경설정 창(저장 폴더 · 백그라운드 상주 · 단축키)", "\
{about}

Usage: {usage}

{all-args}

Examples:
  screen2webp                                   pick video or image, then a region (F9 stops a recording)
  screen2webp --last                            the last region again
  screen2webp --region 100,100,920,600 --seconds 8   8 seconds, nothing to click
  screen2webp --image --last                    the last region as one image (lossless, also copied to the clipboard)
  screen2webp --settings                        settings (save folders · background tray · shortcuts)";
    heading_out = "저장 경로", "Output";
    heading_options = "옵션", "Options";

    // ── 흐름(main.rs)
    err_fps = "--fps는 0보다 커야 합니다.", "--fps must be greater than 0.";
    err_region_arg = "--region은 X,Y,W,H 네 숫자입니다(예: 100,100,920,600).", "--region takes four numbers, X,Y,W,H (e.g. 100,100,920,600).";
    err_no_last = "저장된 영역이 없습니다. --last 없이 실행해 영역을 한 번 선택하세요.", "No saved region yet. Run once without --last to pick one.";
    cancelled = "취소되었습니다.", "Cancelled.";
    /// "영역이 화면 밖입니다" 뒤에 붙는 말(--last일 때)
    off_screen_last = " 모니터 구성이 바뀌었다면 --last 없이 다시 선택하세요.", " If the monitor layout changed, pick again without --last.";
    cropped = "화면 밖으로 벗어난 부분은 잘라 냈습니다.", "The part outside the screen was cropped.";
    /// 이미지 요약 줄의 끝에 붙는 말
    copied = " · 클립보드에 복사", " · copied to clipboard";
    clipboard_failed = "클립보드에 복사하지 못했습니다(다른 프로그램이 클립보드를 쓰고 있을 수 있습니다).", "Could not copy to the clipboard (another program may be using it).";
    err_no_ui = "--no-ui에는 --seconds가 있어야 합니다.", "--no-ui requires --seconds.";
    err_panic = "예기치 않은 오류로 중단되었습니다.", "Stopped by an unexpected error.";

    // ── 여러 곳에서 쓰는 낱말
    video = "동영상", "Video";
    image = "이미지", "Image";
    cancel = "취소", "Cancel";

    // ── 녹화 중의 정지 띠(ui.rs)
    recording = "● 녹화 중", "● Recording";
    stop = "■ 정지", "■ Stop";
    err_capture_died = "캡처 중에 중단되었습니다.", "Capture stopped unexpectedly.";
    err_encode_died = "인코딩 중에 중단되었습니다.", "Encoding stopped unexpectedly.";

    // ── 고르는 화면(pick.rs): 위쪽 띠의 단추와 안내 글자, 녹화 띠
    mode_rect = "사각형", "Rectangle";
    mode_window = "창", "Window";
    mode_screen = "전체 화면", "Full screen";
    last_region = "지난 영역", "Last region";
    go = "● 녹화 (Enter)", "● Record (Enter)";
    hint_adjust = "끌어서 이동 · 가장자리로 크기 조절 · Enter 녹화", "Drag to move · edges to resize · Enter to record";
    hint_video_rect = "끌어서 영역 선택 · Esc 취소", "Drag to select a region · Esc to cancel";
    hint_video_window = "창을 눌러 선택 · Esc 취소", "Click a window to select · Esc to cancel";
    hint_video_screen = "모니터를 눌러 선택 · Esc 취소", "Click a monitor to select · Esc to cancel";
    hint_image_rect = "끌면 바로 캡처 · Esc 취소", "Drag to capture · Esc to cancel";
    hint_image_window = "창을 누르면 바로 캡처 · Esc 취소", "Click a window to capture · Esc to cancel";
    hint_image_screen = "모니터를 누르면 바로 캡처 · Esc 취소", "Click a monitor to capture · Esc to cancel";

    // ── 환경설정 창(prefs.rs)
    prefs_title = "screen2webp 환경설정", "screen2webp Settings";
    image_folder = "이미지 저장 폴더", "Image folder";
    video_folder = "동영상 저장 폴더", "Video folder";
    image_key = "이미지 단축키", "Image shortcut";
    video_key = "동영상 단축키", "Video shortcut";
    open_after = "끝나면 폴더 열기", "Open folder when done";
    stay_in_tray = "백그라운드에 상주 (트레이 아이콘 · 단축키)", "Stay in the background (tray icon · shortcuts)";
    theme = "테마", "Theme";
    language = "언어", "Language";
    // 줄마다 제목 아래에 작게 적는 설명
    image_folder_note = "무손실 WebP · img-날짜-시각.webp", "One lossless webp · img-DATE-TIME.webp";
    video_folder_note = "애니메이션 WebP · rec-날짜-시각.webp", "Animated webp · rec-DATE-TIME.webp";
    open_after_note = "저장한 파일을 탐색기에서 표시", "Show the saved file in Explorer";
    tray_note = "단축키는 상주 중에만 동작", "Shortcuts work only while in the background";
    image_key_note = "이미지 영역 선택 화면 열기", "Opens the picker for an image";
    video_key_note = "동영상 영역 선택 화면 열기 · 녹화 정지는 F9", "Opens the picker for a video · F9 stops a recording";
    theme_note = "이 창의 색 · 자동은 Windows 앱 모드를 따름", "Colors of this window · Auto follows Windows";
    language_note = "저장 후 새로 여는 창부터 적용", "Applies to what you open after saving";
    // 테마 · 언어의 칸
    auto = "자동", "Auto";
    theme_light = "밝게", "Light";
    theme_dark = "어둡게", "Dark";
    change = "바꾸기", "Change";
    default_folder = "기본값", "Default";
    clear = "지우기", "Clear";
    save = "저장", "Save";
    press_key = "키를 누르세요…", "Press a key…";
    no_key = "없음", "None";
    err_key_unusable = "사용할 수 없는 키입니다. 글자, 숫자, F1~F24 중에서 고르세요.", "That key cannot be used. Pick a letter, a digit or F1–F24.";
    err_key_alone = "글자와 숫자는 Ctrl이나 Alt와 함께 눌러야 합니다.", "Press letters and digits together with Ctrl or Alt.";
    err_key_f9 = "F9는 녹화 정지 키라서 쓸 수 없습니다. 다른 키를 고르세요.", "F9 is the shortcut that stops a recording. Choose another key.";
    err_keys_same = "두 단축키가 같습니다.", "The two shortcuts are the same.";
    err_no_monitor = "모니터를 찾지 못했습니다.", "No monitor found.";
    err_prefs_window = "환경설정 창을 열지 못했습니다.", "Could not open the settings window.";
    settings_saved = "설정을 저장했습니다.", "Settings saved.";

    // ── 백그라운드 상주(tray.rs): 메뉴와 알림
    menu_video = "동영상 녹화", "Record video";
    menu_image = "이미지 캡처", "Capture image";
    menu_prefs = "환경설정", "Settings";
    menu_quit = "종료", "Quit";
    key_taken_title = "단축키를 쓸 수 없음", "Shortcut unavailable";
    tray_started = "screen2webp 실행 중", "screen2webp is running";
    tray_click = "트레이 아이콘을 클릭해 시작", "Click the tray icon to start";
    capture_failed = "캡처하지 못했습니다.", "Capture failed.";
    tray_already = "이미 백그라운드에서 실행 중입니다.", "Already running in the background.";
    err_tray_window = "백그라운드 창을 만들지 못했습니다.", "Could not create the background window.";

    // ── 찍기(capture.rs)
    err_grab_setup = "화면 캡처를 준비하지 못했습니다.", "Could not get ready to read the screen.";
    err_grab = "화면을 캡처하지 못했습니다.", "Could not read the screen.";

    // ── 묶기(encode.rs)
    err_webp_encoder = "WebP 인코더를 준비하지 못했습니다.", "Could not set up the webp encoder.";
    err_webp_config = "WebP 설정을 준비하지 못했습니다.", "Could not set up the webp settings.";
    err_webp_quality = "WebP 설정 값이 올바르지 않습니다(화질은 0~100).", "Invalid webp settings (quality must be 0–100).";
    err_webp_invalid = "WebP 설정 값이 올바르지 않습니다.", "Invalid webp settings.";
    err_webp_picture = "WebP 이미지 버퍼를 준비하지 못했습니다.", "Could not set up the webp picture.";
    err_frame_size = "프레임 크기가 맞지 않습니다.", "The frame has the wrong size.";
    err_no_frames_unread = "캡처된 프레임이 없습니다(화면을 캡처하지 못했습니다).", "No frames were captured (the screen could not be read).";
    err_no_frames = "캡처된 프레임이 없습니다.", "No frames were captured.";
    err_worker_gone = "인코딩 워커가 중단되었습니다.", "An encoding worker stopped.";
    err_frames_left = "인코딩되지 않은 프레임이 있습니다.", "Some frames were not encoded.";
    err_mux = "WebP 파일을 합칠 준비를 하지 못했습니다.", "Could not get ready to join the webp parts.";
    err_join = "따로 인코딩한 청크를 합치지 못했습니다.", "Could not join the encoded parts.";
    err_image_size = "이미지 크기가 맞지 않습니다.", "The image has the wrong size.";
}

formed! {
    // ── 흐름(main.rs): 터미널 출력. 상주 프로그램은 "파일 길 한 줄, 그 다음 줄이 요약"을 찾는다(tray::saved)
    region(w: i32, h: i32, x: i32, y: i32) = "영역 {w}x{h} (왼쪽 위 {x},{y})", "Region {w}x{h} (top-left {x},{y})";
    region_stop(w: i32, h: i32, x: i32, y: i32, key: &str) = "영역 {w}x{h} (왼쪽 위 {x},{y}) · 정지 {key}", "Region {w}x{h} (top-left {x},{y}) · {key} to stop";
    /// tail은 덧붙이는 말(off_screen_last, 없으면 빈 글자)
    err_off_screen(w: i32, h: i32, x: i32, y: i32, tail: &str) = "영역 {w}x{h} (왼쪽 위 {x},{y})이 화면 밖입니다.{tail}", "Region {w}x{h} (top-left {x},{y}) is off the screen.{tail}";
    /// tail은 덧붙이는 말(copied, 못 넣었으면 빈 글자)
    image_summary(w: u32, h: u32, kb: u64, tail: &str) = "이미지 · {w}x{h} · {kb}KB{tail}", "Image · {w}x{h} · {kb}KB{tail}";
    missed(n: usize) = "화면을 캡처하지 못한 순간이 {n}번 있었습니다. 그 앞뒤로 캡처한 화면만 담았습니다.", "The screen could not be captured at some moments ({n}×). Only what was captured around them is included.";
    encoded_in(secs: f64) = "인코딩 시간 {secs:.2}초", "Encoded in {secs:.2}s";

    // ── 단축키 글자 읽기(ui.rs)
    err_unknown_key(key: &str) = "알 수 없는 키: {key} (예: F9, ctrl+alt+r)", "Unknown key: {key} (e.g. F9, ctrl+alt+r)";
    err_missing_key(text: &str) = "키가 지정되지 않았습니다: {text}", "No key in: {text}";

    // ── 녹화 중의 정지 띠(ui.rs)
    stop_with(key: &str) = "■ 정지 ({key})", "■ Stop ({key})";
    encoding(done: usize, n: usize) = "인코딩 중…  {done}/{n}", "Encoding…  {done}/{n}";
    err_cannot_stop(key: &str) = "다른 프로그램이 단축키 {key}를 쓰고 있고, 영역이 화면 전체를 덮어 정지 버튼을 표시할 공간도 없습니다. --key로 다른 단축키를 지정하거나 영역을 줄이세요.", "The shortcut {key} is in use by another program, and the region covers the whole screen, so there is no room for the Stop button either. Give another shortcut with --key or make the region smaller.";
    no_room_key(key: &str) = "정지 버튼을 표시할 공간이 없습니다. {key}로 멈추세요.", "No room for the Stop button. Press {key} to stop.";
    no_room_timed(key: &str, seconds: f64) = "정지 버튼을 표시할 공간이 없고 단축키 {key}도 쓸 수 없습니다. {seconds}초 뒤에 멈춥니다.", "No room for the Stop button, and the shortcut {key} cannot be used. Stopping after {seconds}s.";
    key_taken(key: &str) = "다른 프로그램이 단축키 {key}를 쓰고 있습니다. 정지 버튼으로 멈추세요.", "The shortcut {key} is in use by another program. Use the Stop button.";

    // ── 고르는 화면의 녹화 띠(pick.rs): 프레임 수
    fps_whole(fps: f64) = "초당 {fps:.0}프레임", "{fps:.0} fps";
    fps_part(fps: f64) = "초당 {fps}프레임", "{fps} fps";

    // ── 환경설정(settings.rs)
    err_save_settings(path: impl Display, e: impl Display) = "설정을 저장하지 못했습니다. {path}: {e}", "Could not save the settings. {path}: {e}";

    // ── 백그라운드 상주(tray.rs): 알림
    keys_taken(keys: &str) = "{keys}: 다른 프로그램이 이미 쓰고 있습니다. 환경설정에서 다른 키로 바꾸세요.", "{keys}: in use by another program. Choose another key in Settings.";
    err_launch(e: impl Display) = "실행하지 못했습니다: {e}", "Could not start: {e}";

    // ── 찍기(capture.rs)
    err_unpack(i: usize, e: impl Display) = "프레임 {i}의 압축을 풀지 못했습니다: {e}", "Could not unpack frame {i}: {e}";
    err_unpacked_size(i: usize) = "프레임 {i}의 크기가 맞지 않습니다.", "Frame {i} has the wrong size.";

    // ── 묶기(encode.rs)
    err_webp_new(w: u32, h: u32) = "WebP 인코더를 만들지 못했습니다({w}x{h}).", "Could not create the webp encoder ({w}x{h}).";
    err_add_frame(e: impl Display) = "프레임을 추가하지 못했습니다: {e}", "Could not add a frame: {e}";
    err_assemble(e: impl Display) = "WebP 파일을 만들지 못했습니다: {e}", "Could not put the webp together: {e}";
    err_part_read(k: usize) = "{k}번째 청크를 읽지 못했습니다.", "Could not read encoded part {k}.";
    err_part_frame(k: usize) = "{k}번째 청크에서 프레임을 꺼내지 못했습니다.", "Could not take a frame out of encoded part {k}.";
    err_part_move(k: usize) = "{k}번째 청크의 프레임을 옮기지 못했습니다.", "Could not move a frame of encoded part {k}.";
    err_image_encode(code: impl Debug) = "이미지를 WebP로 인코딩하지 못했습니다({code:?}).", "Could not encode the image as webp ({code:?}).";
    err_no_pngs(dir: impl Display) = "{dir}: 프레임 PNG가 없습니다.", "{dir}: no frame PNGs found.";
    err_png_size(path: impl Display) = "{path}: 다른 프레임과 크기가 다릅니다.", "{path}: the size differs.";
}

/// 언어의 이름: 환경설정 창의 언어 줄에 그 언어의 글자로 적는다(어느 언어로 보고 있든 같다)
pub const KOREAN: &str = "한국어";
pub const ENGLISH: &str = "English";

/// 영어의 단수 · 복수
fn frames_en(n: usize) -> &'static str {
    if n == 1 {
        "frame"
    } else {
        "frames"
    }
}

/// 녹화의 요약 줄(터미널 출력 · 상주 알림)
pub fn video_summary(seconds: f64, frames: usize, w: u32, h: u32, kb: u64) -> String {
    match get() {
        Lang::Ko => format!("{seconds:.1}초 · {frames}프레임 · {w}x{h} · {kb}KB"),
        Lang::En => format!("{seconds:.1}s · {frames} {} · {w}x{h} · {kb}KB", frames_en(frames)),
    }
}

/// 정지 띠의 글자: 녹화한 시간과 남긴 프레임 수
pub fn rec_label(seconds: f64, frames: usize) -> String {
    match get() {
        Lang::Ko => format!("● 녹화 중  {seconds:4.1}초 · {frames}프레임"),
        Lang::En => format!("● Recording  {seconds:4.1}s · {frames} {}", frames_en(frames)),
    }
}

/// 정지 띠의 글자가 가장 길 때. 띠의 크기는 이 글자로 재서 못 박는다 — 짧은 글자로 재면 시간 · 프레임 수가 붙으면서
/// 넓어져 영역 안으로 들어간다(찍힌다)
pub fn rec_widest() -> String {
    rec_label(9999.9, 99999)
}

/// 명령줄 옵션 하나의 안내: (옵션 이름, 값의 이름 [한국어, 영어], 안내 [한국어, 영어]). 값의 이름이 비었으면 clap이 정한 대로 둔다
pub type ArgText = (&'static str, [&'static str; 2], [&'static str; 2]);

/// 명령줄 옵션의 안내. main.rs의 Args에 있는 옵션과 하나씩 맞아야 한다(시험이 본다)
pub const ARGS: &[ArgText] = &[
    ("out", ["", ""], ["저장할 파일(.webp, 이미지는 .png도 가능)이나 폴더. 기본값: 사진\\screen2webp\\rec-날짜-시각.webp(이미지는 img-)", "File (.webp, or .png for an image) or folder to save to. Default: Pictures\\screen2webp\\rec-DATE-TIME.webp (img- for an image)"]),
    ("image", ["", ""], ["녹화 대신 이미지 한 장을 캡처합니다(무손실, 크기를 줄이지 않음). 저장과 함께 클립보드에도 복사합니다", "Capture one image instead of recording (lossless, never scaled down). It is saved and also copied to the clipboard"]),
    ("region", ["X,Y,W,H", "X,Y,W,H"], ["X,Y,W,H (화면 픽셀). 지정하면 영역 선택 화면을 건너뜁니다", "X,Y,W,H (screen pixels). Skips the screen for picking a region"]),
    ("last", ["", ""], ["지난번에 선택한 영역을 그대로 씁니다", "Use the last region again"]),
    ("seconds", ["초", "SEC"], ["이 시간이 지나면 자동으로 멈춥니다(0 = 직접 멈출 때까지)", "Stop by itself after this long (0 = until you stop it)"]),
    ("key", ["키", "KEY"], ["녹화 정지 단축키 (예: ctrl+alt+r)", "Shortcut that stops the recording (e.g. ctrl+alt+r)"]),
    ("fps", ["N", "N"], ["1초에 화면을 확인하는 최대 횟수. 바뀐 순간만 저장하므로 높여도 멈춰 있는 화면의 용량은 늘지 않습니다", "How many times a second to look at the screen, at most. Only changes are kept, so raising it does not make a still screen any bigger"]),
    ("max_width", ["N", "N"], ["가로가 이보다 넓으면 줄여서 저장합니다(0 = 줄이지 않음)", "Scale down when wider than this (0 = never)"]),
    ("quality", ["N", "N"], ["화질 0~100", "Quality, 0–100"]),
    ("lead", ["초", "SEC"], ["첫 화면을 보여 주는 최대 시간(초)", "Longest time to show the first frame, in seconds"]),
    ("tail", ["초", "SEC"], ["마지막 화면을 유지하는 시간(초)", "Time to hold the last frame, in seconds"]),
    ("max_still", ["초", "SEC"], ["멈춰 있는 구간을 최대 이 시간(초)으로 줄입니다(0 = 실제 시간 그대로)", "Shorten still stretches to this long, in seconds (0 = keep the real time)"]),
    ("no_cursor", ["", ""], ["마우스 커서를 그리지 않습니다", "Do not draw the mouse cursor"]),
    ("no_clicks", ["", ""], ["마우스 버튼을 누르는 동안의 빨간 원을 그리지 않습니다", "Do not draw the red ring while the button is held"]),
    ("frames", ["", ""], ["프레임을 PNG로도 저장합니다(확인용, <파일 이름>-frames 폴더)", "Also keep the frames as PNG (for checking, in a <file name>-frames folder)"]),
    ("no_ui", ["", ""], ["테두리와 정지 버튼을 표시하지 않습니다(--region과 --seconds가 필요합니다)", "Do not show the border and the Stop button (needs --region and --seconds)"]),
    ("no_open", ["", ""], ["끝난 뒤 탐색기에서 파일을 보여 주지 않습니다(환경설정에서 켜 두었더라도)", "Do not show the file in Explorer afterwards (even if Settings says to open the folder)"]),
    ("settings", ["", ""], ["환경설정 창을 엽니다(저장 폴더 · 백그라운드 상주 · 단축키)", "Open the settings window (save folders · background tray · shortcuts)"]),
    ("tray", ["", ""], ["백그라운드에 상주합니다(트레이 아이콘 · 환경설정에서 정한 단축키)", "Stay in the background (tray icon · the shortcuts chosen in Settings)"]),
    ("help", ["", ""], ["이 도움말을 표시합니다", "Show this help"]),
    ("encode_frames", ["폴더", "DIR"], ["(시험용) 프레임 PNG 폴더를 다시 인코딩합니다 — Pillow 결과와 비교할 때", "(for testing) Encode a folder of frame PNGs again — to compare with what Pillow makes"]),
    ("jobs", ["N", "N"], ["(시험용) 인코딩 워커 수(0 = 코어 수만큼, 1 = 단일 스레드 — Pillow와 같은 파일)", "(for testing) Number of encoding workers (0 = one per core, 1 = one pass — the same file as Pillow)"]),
    ("grab_png", ["파일", "FILE"], ["(시험용) --region 영역을 한 번 캡처해 PNG로 저장합니다", "(for testing) Capture --region once and keep it as PNG"]),
];

/// 두 언어 가운데 지금 언어의 것
pub fn of(pair: [&'static str; 2]) -> &'static str {
    pair[get() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_hangul(s: &str) -> bool {
        s.chars().any(|c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7A3}'))
    }

    /// 끼워 넣는 값의 자리들("{w}" · "{secs:.2}")을 차례와 상관없이
    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(a, _)| a)).collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn chooses_language() {
        assert_eq!(Lang::parse("ko"), Some(Lang::Ko));
        assert_eq!(Lang::parse(" EN "), Some(Lang::En));
        assert_eq!(Lang::parse("ko-KR"), Some(Lang::Ko));
        assert_eq!(Lang::parse("en_US"), Some(Lang::En));
        for other in ["", "auto", "ja", "korean", "e"] {
            assert_eq!(Lang::parse(other), None, "{other}");
        }
        // 환경 변수 > 설정 파일 > Windows의 표시 언어
        assert_eq!(choose(Some("en"), Some("ko"), true), Lang::En);
        assert_eq!(choose(Some("ko"), Some("en"), false), Lang::Ko);
        assert_eq!(choose(None, Some("en"), true), Lang::En);
        assert_eq!(choose(None, Some("ko"), false), Lang::Ko);
        assert_eq!(choose(None, None, true), Lang::Ko);
        assert_eq!(choose(None, None, false), Lang::En);
        // 모르는 값은 없는 것으로 보고 다음 것을 본다
        assert_eq!(choose(Some("fr"), Some("en"), true), Lang::En);
        assert_eq!(choose(Some(""), Some("auto"), true), Lang::Ko);
        assert_eq!(choose(Some("auto"), None, false), Lang::En);
        // 한국어(0x0412)만 한국어다. 영어(미국 0x0409) · 일본어(0x0411) · 중국어(0x0804)는 영어로 본다
        assert!(is_korean(0x0412));
        assert!(!is_korean(0x0409) && !is_korean(0x0411) && !is_korean(0x0804) && !is_korean(0));
    }

    #[test]
    fn follows_forced_language() {
        // 시험은 늘 한국어에서 시작하고, with 안에서만 바뀐다
        assert_eq!(get(), Lang::Ko);
        assert_eq!(cancelled(), "취소되었습니다.");
        assert_eq!(with(Lang::En, cancelled), "Cancelled.");
        assert_eq!(with(Lang::En, || of(["가", "a"])), "a");
        assert_eq!(of(["가", "a"]), "가");
        assert_eq!(get(), Lang::Ko);
    }

    #[test]
    fn both_languages_are_complete() {
        assert!(FIXED.len() > 70 && FORMED.len() > 25, "문구가 통째로 빠졌다");
        for (name, ko, en) in FIXED.iter().chain(FORMED) {
            assert!(!ko.is_empty() && !en.is_empty(), "{name}: 빈 문구");
            assert!(!has_hangul(en), "{name}: 영어 쪽에 한글이 있다 — {en}");
            // 앞뒤의 빈칸(이어 붙이는 문구)과 줄 수가 같아야 한다
            assert_eq!(ko.starts_with(' '), en.starts_with(' '), "{name}");
            assert_eq!(ko.lines().count(), en.lines().count(), "{name}");
        }
        for (name, ko, en) in FORMED {
            assert_eq!(holes(ko), holes(en), "{name}: 끼워 넣는 값이 다르다");
            assert!(!holes(ko).is_empty(), "{name}: 끼워 넣는 값이 없으면 fixed!에 둔다");
        }
        // 안내 틀은 clap이 채우는 자리가 같아야 한다
        let (_, ko, en) = FIXED.iter().find(|(n, ..)| *n == "help_template").unwrap();
        assert_eq!(holes(ko), holes(en));
        assert_eq!(holes(ko), ["about", "all-args", "usage"]);
        for (id, value, help) in ARGS {
            assert!(!help[0].is_empty() && !help[1].is_empty(), "{id}");
            assert!(!has_hangul(help[1]) && !has_hangul(value[1]), "{id}: 영어 쪽에 한글이 있다");
            assert_eq!(value[0].is_empty(), value[1].is_empty(), "{id}: 값의 이름은 두 언어에 다 있거나 다 없다");
        }
    }

    #[test]
    fn output_lines() {
        // 터미널 출력의 모양
        assert_eq!(region(400, 300, 2120, 200), "영역 400x300 (왼쪽 위 2120,200)");
        assert_eq!(region_stop(400, 300, 0, 0, "F9"), "영역 400x300 (왼쪽 위 0,0) · 정지 F9");
        assert_eq!(image_summary(400, 300, 16, copied()), "이미지 · 400x300 · 16KB · 클립보드에 복사");
        assert_eq!(image_summary(400, 300, 16, ""), "이미지 · 400x300 · 16KB");
        assert_eq!(video_summary(5.46, 24, 400, 300, 5), "5.5초 · 24프레임 · 400x300 · 5KB");
        assert_eq!(err_off_screen(10, 10, 99999, 99999, off_screen_last()), "영역 10x10 (왼쪽 위 99999,99999)이 화면 밖입니다. 모니터 구성이 바뀌었다면 --last 없이 다시 선택하세요.");
        assert_eq!(rec_label(3.3, 7), "● 녹화 중   3.3초 · 7프레임");
        assert_eq!(rec_widest(), "● 녹화 중  9999.9초 · 99999프레임");
        assert_eq!(encoding(0, 85), "인코딩 중…  0/85");
        assert_eq!(no_room_timed("F9", 5.5), "정지 버튼을 표시할 공간이 없고 단축키 F9도 쓸 수 없습니다. 5.5초 뒤에 멈춥니다.");
        with(Lang::En, || {
            assert_eq!(region(400, 300, 2120, 200), "Region 400x300 (top-left 2120,200)");
            assert_eq!(region_stop(400, 300, 0, 0, "F9"), "Region 400x300 (top-left 0,0) · F9 to stop");
            assert_eq!(image_summary(400, 300, 16, copied()), "Image · 400x300 · 16KB · copied to clipboard");
            assert_eq!(video_summary(5.46, 24, 400, 300, 5), "5.5s · 24 frames · 400x300 · 5KB");
            assert_eq!(video_summary(2.5, 1, 400, 300, 3), "2.5s · 1 frame · 400x300 · 3KB");
            assert_eq!(rec_label(3.3, 1), "● Recording   3.3s · 1 frame");
            assert_eq!(rec_widest(), "● Recording  9999.9s · 99999 frames");
            assert_eq!(encoding(12, 85), "Encoding…  12/85");
            assert_eq!(stop_with("F9"), "■ Stop (F9)");
        });
    }
}
