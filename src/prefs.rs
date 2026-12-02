//! 환경설정 창: 저장할 폴더(이미지 · 동영상) · 끝난 뒤 폴더 열기(이미지 · 동영상) · 백그라운드 상주 · 상주 중의 단축키 ·
//! 이 창의 테마 · 언어. 직접 그린다(공용 컨트롤을 쓰지 않는다): 창 바탕 위에 둥근 카드 하나, 카드 안에 줄마다
//! 왼쪽에 제목과 작은 설명 · 오른쪽에 조작 부품(토글 스위치 · 칸 나눔 단추 · 둥근 칸), 카드 아래에 저장 · 취소.
//! 카드에는 옅은 그림자가 지고, 토글은 누르면 손잡이가 미끄러진다.
//! 둥근 모양은 GDI+로(win::Smooth), 글자는 GDI로 그린다. 색은 밝은 것 · 어두운 것 두 벌이다(LIGHT · DARK) —
//! 테마가 자동이면 Windows의 앱 모드를 따른다. 테마는 이 창에만 쓴다(고르는 화면 · 띠는 늘 어둡다).
//! 폴더는 탐색기 모양의 창에서 고르고, 단축키는 칸을 누른 뒤 쓸 키를 눌러서 정한다 — 글자를 치는 칸이 없어서
//! 한글 입력 상태와 상관없다.
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::geom::Rect;
use crate::lang::{self, Lang};
use crate::settings::{self, Settings, Theme};
use crate::ui;
use crate::win::{self, rgb, wide, Smooth};

const WM_MOUSELEAVE: u32 = 0x02A3;
/// 입력기가 먼저 가져간 글쇠(한글 입력 상태의 글자 글쇠)
const VK_PROCESSKEY: u32 = 0xE5;
/// 제목 표시줄을 어둡게(DWMWA_USE_IMMERSIVE_DARK_MODE)
const DARK_TITLE: u32 = 20;

/// 토글의 손잡이가 미끄러지는 시간(밀리초)
const SLIDE_MS: f64 = 150.0;
/// 미끄러지는 동안 다시 그리게 하는 타이머
const TIMER_SLIDE: usize = 1;

/// 0xRRGGBB
const fn hex(v: u32) -> COLORREF {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// 두 색의 사이(k = 0이면 a, 1이면 b)
fn mix(a: COLORREF, b: COLORREF, k: f64) -> COLORREF {
    let part = |shift: u32| {
        let (x, y) = ((a >> shift & 0xff) as f64, (b >> shift & 0xff) as f64);
        ((x + (y - x) * k).round() as u32) << shift
    };
    part(0) | part(8) | part(16)
}

/// 토글 손잡이의 자리(0 = 꺼짐 · 1 = 켜짐): 누른 때의 자리(from)에서 갈 곳(to)으로, 누른 뒤 ms가 지났을 때.
/// 처음에 빠르고 끝에서 느려진다. SLIDE_MS가 지나면 to
fn slid(from: f64, to: f64, ms: f64) -> f64 {
    let t = (ms / SLIDE_MS).clamp(0.0, 1.0);
    from + (to - from) * (1.0 - (1.0 - t).powi(3))
}

/// 창의 색 한 벌
struct Palette {
    /// 창 바탕
    window: COLORREF,
    card: COLORREF,
    /// 카드의 그림자가 카드 가장자리에서 얼마나 진한가(검은색의 0~255)
    shadow: u8,
    /// 카드 · 칸의 테두리
    border: COLORREF,
    /// 줄 사이의 금
    rule: COLORREF,
    text: COLORREF,
    /// 제목 아래의 설명
    sub: COLORREF,
    /// 정하지 않은 값(기본 폴더 · 단축키 없음)
    dim: COLORREF,
    /// 폴더 길 · 단축키 칸
    field: COLORREF,
    field_hot: COLORREF,
    /// 바꾸기 · 기본값 · 지우기
    button: COLORREF,
    button_hot: COLORREF,
    toggle_off: COLORREF,
    toggle_on: COLORREF,
    knob: COLORREF,
    /// 칸 나눔 단추의 바탕 · 고른 칸 · 고르지 않은 칸의 글자
    seg: COLORREF,
    seg_on: COLORREF,
    seg_text: COLORREF,
    /// 저장 단추
    primary: COLORREF,
    primary_hot: COLORREF,
    primary_text: COLORREF,
    /// 단축키를 받는 중인 칸
    accent: COLORREF,
    /// 오류 문구
    warn: COLORREF,
}

const LIGHT: Palette = Palette {
    window: hex(0xeceef2),
    card: hex(0xffffff),
    shadow: 28,
    border: hex(0xdfe2e8),
    rule: hex(0xeef0f3),
    text: hex(0x1f2329),
    sub: hex(0x6b7482),
    dim: hex(0x8a93a0),
    field: hex(0xf6f7f9),
    field_hot: hex(0xeef0f3),
    button: hex(0xeef0f3),
    button_hot: hex(0xe1e4ea),
    toggle_off: hex(0xcfd4dc),
    toggle_on: hex(0x4f7cff),
    knob: hex(0xffffff),
    seg: hex(0xeef0f3),
    seg_on: hex(0xffffff),
    seg_text: hex(0x5b6472),
    primary: hex(0x1f2329),
    primary_hot: hex(0x3a4150),
    primary_text: hex(0xffffff),
    accent: hex(0x4f7cff),
    warn: hex(0xd23b30),
};

/// 아이콘 · 띠의 색(#1f2329 · #f4f5f7)에서 밝은 것과 같은 관계로 잡았다: 창 바탕이 카드보다 한 단계 가라앉고,
/// 저장 단추는 뒤집혀 밝은 바탕에 어두운 글자다. 그림자는 어두운 바탕에서도 보이게 더 진하다
const DARK: Palette = Palette {
    window: hex(0x16191e),
    card: hex(0x1f2329),
    shadow: 90,
    border: hex(0x3a414c),
    rule: hex(0x2b3038),
    text: hex(0xf4f5f7),
    sub: hex(0x9aa3af),
    dim: hex(0x7c8694),
    field: hex(0x181b20),
    field_hot: hex(0x23272e),
    button: hex(0x2e343e),
    button_hot: hex(0x3a414c),
    toggle_off: hex(0x4b5360),
    toggle_on: hex(0x4f7cff),
    knob: hex(0xffffff),
    seg: hex(0x16191e),
    seg_on: hex(0x3a414c),
    seg_text: hex(0x9aa3af),
    primary: hex(0xf4f5f7),
    primary_hot: hex(0xdfe2e8),
    primary_text: hex(0x1f2329),
    accent: hex(0x7d9dff),
    warn: hex(0xff8a80),
};

/// 어둡게 그리는가. 자동이면 Windows의 앱 모드(apps_light)를 따르고, 그것을 못 읽으면 어둡게(예전 창의 모습)
fn is_dark(theme: Theme, apps_light: Option<bool>) -> bool {
    match theme {
        Theme::Light => false,
        Theme::Dark => true,
        Theme::Auto => apps_light != Some(true),
    }
}

/// 누를 수 있는 것. bool은 이미지 쪽인가(false = 동영상)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Folder(bool),
    Reset(bool),
    /// 끝난 뒤 저장한 폴더를 여는가(토글 — 누르는 자리는 왼쪽의 글자까지)
    Open(bool),
    Tray,
    Key(bool),
    Clear(bool),
    /// 테마의 칸
    Theme(Theme),
    /// 언어의 칸(None = 자동)
    Lang(Option<Lang>),
    Save,
    Cancel,
}

/// SCREEN2WEBP_LAYOUT이 찍는 이름: "Folder(true)" · "Tray" · "Theme(light)" · "Lang(auto)" — 테마 · 언어는 설정 파일에 적는 값으로
fn name(hit: Hit) -> String {
    match hit {
        Hit::Theme(t) => format!("Theme({})", t.name()),
        Hit::Lang(l) => format!("Lang({})", settings::lang_name(l)),
        other => format!("{other:?}"),
    }
}

/// 단추 · 칸에 적는 글자(토글은 옆의 글자). 글자가 없는 것은 빈 글자
fn caption(hit: Hit) -> &'static str {
    match hit {
        Hit::Folder(_) => lang::change(),
        Hit::Reset(_) => lang::default_folder(),
        Hit::Clear(_) => lang::clear(),
        Hit::Open(true) => lang::image(),
        Hit::Open(false) => lang::video(),
        Hit::Theme(Theme::Auto) | Hit::Lang(None) => lang::auto(),
        Hit::Theme(Theme::Light) => lang::theme_light(),
        Hit::Theme(Theme::Dark) => lang::theme_dark(),
        Hit::Lang(Some(Lang::Ko)) => lang::KOREAN,
        Hit::Lang(Some(Lang::En)) => lang::ENGLISH,
        Hit::Save => lang::save(),
        Hit::Cancel => lang::cancel(),
        Hit::Tray | Hit::Key(_) => "",
    }
}

const THEMES: [Hit; 3] = [Hit::Theme(Theme::Auto), Hit::Theme(Theme::Light), Hit::Theme(Theme::Dark)];
const LANGS: [Hit; 3] = [Hit::Lang(None), Hit::Lang(Some(Lang::Ko)), Hit::Lang(Some(Lang::En))];
/// 토글들(State.knobs의 차례)
const TOGGLES: [Hit; 3] = [Hit::Open(true), Hit::Open(false), Hit::Tray];
const NOWHERE: Rect = Rect::new(0, 0, 0, 0);

/// 토글의 손잡이 하나
#[derive(Clone, Copy)]
struct Knob {
    /// 지금 자리(0 = 꺼짐 · 1 = 켜짐)
    at: f64,
    /// 미끄러지는 중이면 (떠난 자리, 떠난 때)
    moving: Option<(f64, Instant)>,
}

struct State {
    set: Settings,
    scale: f64,
    /// 지금 어둡게 그리는가(테마 줄을 누르면 저장하기 전에도 바로 바뀐다)
    dark: bool,
    card: Rect,
    /// 줄 사이의 금
    rules: Vec<Rect>,
    /// 줄의 제목
    labels: Vec<(Rect, &'static str)>,
    /// 제목 아래의 설명
    descs: Vec<(Rect, &'static str)>,
    hits: Vec<(Rect, Hit)>,
    /// 폴더 칸 [이미지, 동영상]
    dirs: [Rect; 2],
    /// 칸 나눔 단추의 바탕 [테마, 언어]
    segs: [Rect; 2],
    msg_r: Rect,
    hover: Option<Hit>,
    /// 미리 그려 둔 바탕(창 바탕 · 카드의 그림자 · 카드)과 그것을 그린 때의 (어두운가, 창 안쪽의 크기, 카드의 자리).
    /// 넓은 것을 GDI+로 채우는 데 12ms쯤 걸린다 — 토글이 미끄러지는 동안 한 장마다 다시 채우면 끊기므로,
    /// 테마나 크기가 바뀔 때만 다시 그리고 평소에는 옮기기만 한다
    back: Option<(HBITMAP, (bool, (i32, i32), Rect))>,
    /// 토글의 손잡이들(TOGGLES의 차례)
    knobs: [Knob; 3],
    /// 단축키를 받는 중인 칸(true = 이미지)
    capture: Option<bool>,
    /// 지금 눌려 있는 조합 키(이 창이 받은 글쇠로 센다)
    mods: u32,
    msg: String,
    saved: bool,
    /// 글꼴: 제목 · 설명(오류 문구도) · 부품 · 부품의 굵은 것 · 폴더 길
    title: HFONT,
    desc: HFONT,
    font: HFONT,
    bold: HFONT,
    path: HFONT,
}

/// 글꼴 다섯(배율 100%에서 제목 16 · 설명 13 · 부품 14픽셀): [제목, 설명, 부품, 부품의 굵은 것, 폴더 길].
/// 맑은 고딕은 역빗금(\)을 원화 기호(₩)로 그린다. 한국어 Windows에서는 탐색기도 그렇게 보이지만, 영어로 볼 때는
/// 폴더 길만 Segoe UI로 그려 역빗금으로 보이게 한다(한글 폴더 이름은 Windows가 한글 글꼴로 바꿔 그린다)
fn fonts(scale: f64) -> [HFONT; 5] {
    let path = if lang::get() == Lang::En { "Segoe UI" } else { "Malgun Gothic" };
    [win::font(12.0, false, scale), win::font(9.75, false, scale), win::font(10.5, false, scale), win::font(10.5, true, scale), win::font_of(path, 10.5, false, scale)]
}

/// 창이 작업 영역(work)에 들어가지 않으면 들어가게 할 배율. 들어가면 None.
/// content는 지금 배율로 잡은 창 안쪽의 크기, frame은 창틀(줄지 않는다)
fn fit(scale: f64, content: (i32, i32), frame: (i32, i32), work: (i32, i32)) -> Option<f64> {
    let k = ((work.0 - frame.0) as f64 / content.0 as f64).min((work.1 - frame.1) as f64 / content.1 as f64);
    // 자리를 잡을 때의 반올림만큼 여유를 둔다
    (k < 1.0).then(|| scale * k * 0.99)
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
    fn new(set: Settings, scale: f64) -> State {
        let dark = is_dark(set.theme, win::apps_light());
        let [title, desc, font, bold, path] = fonts(scale);
        let knobs = [set.open(true), set.open(false), set.tray].map(|on| Knob { at: on as u8 as f64, moving: None });
        State { set, scale, dark, card: NOWHERE, rules: Vec::new(), labels: Vec::new(), descs: Vec::new(), hits: Vec::new(), dirs: [NOWHERE; 2], segs: [NOWHERE; 2], msg_r: NOWHERE, hover: None, back: None, knobs, capture: None, mods: 0, msg: String::new(), saved: false, title, desc, font, bold, path }
    }

    /// 배율을 바꾼다(글꼴을 다시 만든다). 자리는 layout을 다시 불러 잡는다
    unsafe fn rescale(&mut self, scale: f64) {
        self.free();
        self.back = None;
        self.scale = scale;
        [self.title, self.desc, self.font, self.bold, self.path] = fonts(scale);
    }

    unsafe fn free(&self) {
        for f in [self.title, self.desc, self.font, self.bold, self.path] {
            DeleteObject(f);
        }
        if let Some((bmp, _)) = self.back {
            DeleteObject(bmp);
        }
    }

    fn px(&self, v: i32) -> i32 {
        (v as f64 * self.scale).round() as i32
    }

    fn colors(&self) -> &'static Palette {
        if self.dark {
            &DARK
        } else {
            &LIGHT
        }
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

    /// 토글이 켜져 있는가 · 칸 나눔 단추의 이 칸이 골라져 있는가
    fn is_on(&self, hit: Hit) -> bool {
        match hit {
            Hit::Open(image) => self.set.open(image),
            Hit::Tray => self.set.tray,
            Hit::Theme(t) => self.set.theme == t,
            Hit::Lang(l) => self.set.lang == l,
            _ => false,
        }
    }

    /// 토글(hit)의 손잡이가 새 자리로 미끄러지기 시작한다(값을 바꾼 직후에 부른다). 미끄러지는 중에 다시 누르면
    /// 지금 자리에서 돌아간다. animate가 아니면 미끄러지지 않고 바로 그 자리에 둔다 — Windows의 "애니메이션 효과"가
    /// 꺼져 있을 때다(win::animations. 사용자가 그 설정을 따르기로 정했다 — 꺼 둔 PC에서는 움직임이 보이지 않는 것이 맞다)
    fn slide(&mut self, hit: Hit, now: Instant, animate: bool) {
        let Some(i) = TOGGLES.iter().position(|&t| t == hit) else { return };
        let at = self.knobs[i].at;
        self.knobs[i] = if animate { Knob { at, moving: Some((at, now)) } } else { Knob { at: self.is_on(hit) as u8 as f64, moving: None } };
    }

    /// 미끄러지는 손잡이들을 now의 자리로 옮긴다. 아직 미끄러지는 것이 있으면 true
    fn step(&mut self, now: Instant) -> bool {
        for (i, hit) in TOGGLES.into_iter().enumerate() {
            let Some((from, since)) = self.knobs[i].moving else { continue };
            let (to, ms) = (self.is_on(hit) as u8 as f64, now.saturating_duration_since(since).as_secs_f64() * 1000.0);
            // 다 왔으면 정확히 그 자리에 둔다(색 · 자리가 멈춘 토글과 한 픽셀도 다르지 않게)
            self.knobs[i] = if ms >= SLIDE_MS { Knob { at: to, moving: None } } else { Knob { at: slid(from, to, ms), moving: Some((from, since)) } };
        }
        self.knobs.iter().any(|k| k.moving.is_some())
    }

    /// 토글 스위치의 자리: 누르는 자리(r)의 오른쪽 끝
    fn toggle(&self, r: &Rect) -> Rect {
        let w = self.px(52);
        Rect::new(r.right() - w, r.y, w, r.h)
    }

    /// 칸 · 단추 안의 글자 자리(양옆을 띄운다)
    fn inset(&self, r: &Rect) -> Rect {
        let pad = self.px(12);
        Rect::new(r.x + pad, r.y, r.w - 2 * pad, r.h)
    }

    /// 카드 · 줄 · 부품의 자리를 잡고, 창 안쪽의 크기를 돌려준다. 너비는 지금 언어의 글자로 잰다:
    /// 줄마다 "왼쪽 글자 + 사이 + 오른쪽 부품"이 들어가는 가장 넓은 것이 카드의 너비다
    unsafe fn layout(&mut self, hdc: HDC) -> (i32, i32) {
        self.rules.clear();
        self.labels.clear();
        self.descs.clear();
        self.hits.clear();
        let scale = self.scale;
        let p = move |v: i32| (v as f64 * scale).round() as i32;
        let (title, desc, font, bold) = (self.title, self.desc, self.font, self.bold);
        let tw = |f: HFONT, t: &str| win::text_size(hdc, f, t).0;
        // 창 가장자리 · 카드 안쪽 여백 · 줄 높이 · 왼쪽 글자와 부품 사이
        let (m, pad, rh, gap) = (p(20), p(24), p(64), p(28));
        // 칸 · 단추의 높이, 토글, 칸 나눔 단추의 높이
        let (box_h, tog_w, tog_h, seg_h) = (p(34), p(52), p(30), p(36));
        let button = |hit: Hit| tw(font, caption(hit)) + p(26);
        let (change, reset, clear) = (button(Hit::Folder(true)), button(Hit::Reset(true)), button(Hit::Clear(true)));
        let (dir_w, key_w) = (p(300), p(180));
        // 토글이 누르는 자리: 글자 + 토글
        let tag = |image: bool| tw(font, caption(Hit::Open(image))) + p(8) + tog_w;
        // 칸 나눔 단추의 한 칸: 고르면 굵어지므로 굵은 글자로도 잰다(고를 때 너비가 흔들리지 않게)
        let cell = |hit: Hit| tw(bold, caption(hit)).max(tw(font, caption(hit))) + p(32);
        let seg_w = |cells: &[Hit; 3]| p(4) + cells.iter().map(|&h| cell(h) + p(4)).sum::<i32>();
        let folder_w = dir_w + p(8) + change + p(6) + reset;
        let shortcut_w = key_w + p(8) + clear;
        // 줄: (제목, 설명, 오른쪽 부품의 너비)
        let rows = [
            (lang::image_folder(), lang::image_folder_note(), folder_w),
            (lang::video_folder(), lang::video_folder_note(), folder_w),
            (lang::open_after(), lang::open_after_note(), tag(true) + p(20) + tag(false)),
            (lang::stay_in_tray(), lang::tray_note(), tog_w),
            (lang::image_key(), lang::image_key_note(), shortcut_w),
            (lang::video_key(), lang::video_key_note(), shortcut_w),
            (lang::theme(), lang::theme_note(), seg_w(&THEMES)),
            (lang::language(), lang::language_note(), seg_w(&LANGS)),
        ];
        let inner = rows.iter().map(|&(t, d, c)| tw(title, t).max(tw(desc, d)) + gap + c).max().unwrap_or(0);
        let card = Rect::new(m, m, inner + 2 * pad, rows.len() as i32 * rh + 2 * p(4));
        let (left, right) = (card.x + pad, card.right() - pad);
        let (title_h, desc_h) = (win::text_size(hdc, title, rows[0].0).1, win::text_size(hdc, desc, rows[0].1).1);
        for (i, &(t, d, c)) in rows.iter().enumerate() {
            let y = card.y + p(4) + i as i32 * rh;
            if i > 0 {
                self.rules.push(Rect::new(left, y, right - left, p(1).max(1)));
            }
            // 제목과 설명을 한 덩이로 줄의 가운데에
            let top = y + (rh - title_h - desc_h) / 2;
            let lw = right - c - gap - left;
            self.labels.push((Rect::new(left, top, lw, title_h), t));
            self.descs.push((Rect::new(left, top + title_h, lw, desc_h), d));
            // 부품은 오른쪽 끝에 맞춘다
            let x = right - c;
            let mid = |h: i32| y + (rh - h) / 2;
            match i {
                0 | 1 => {
                    let image = i == 0;
                    self.dirs[i] = Rect::new(x, mid(box_h), dir_w, box_h);
                    self.hits.push((Rect::new(x + dir_w + p(8), mid(box_h), change, box_h), Hit::Folder(image)));
                    self.hits.push((Rect::new(x + dir_w + p(8) + change + p(6), mid(box_h), reset, box_h), Hit::Reset(image)));
                }
                2 => {
                    self.hits.push((Rect::new(x, mid(tog_h), tag(true), tog_h), Hit::Open(true)));
                    self.hits.push((Rect::new(x + tag(true) + p(20), mid(tog_h), tag(false), tog_h), Hit::Open(false)));
                }
                3 => self.hits.push((Rect::new(x, mid(tog_h), tog_w, tog_h), Hit::Tray)),
                4 | 5 => {
                    let image = i == 4;
                    self.hits.push((Rect::new(x, mid(box_h), key_w, box_h), Hit::Key(image)));
                    self.hits.push((Rect::new(x + key_w + p(8), mid(box_h), clear, box_h), Hit::Clear(image)));
                }
                _ => {
                    // 칸 나눔 단추: 바탕 안쪽으로 4만큼 들여 칸들을 놓는다
                    self.segs[i - 6] = Rect::new(x, mid(seg_h), c, seg_h);
                    let mut cx = x + p(4);
                    for hit in if i == 6 { THEMES } else { LANGS } {
                        let w = cell(hit);
                        self.hits.push((Rect::new(cx, mid(seg_h) + p(4), w, seg_h - 2 * p(4)), hit));
                        cx += w + p(4);
                    }
                }
            }
        }
        // 카드 아래: 왼쪽에 오류 문구, 오른쪽에 저장 · 취소
        let (fy, fh) = (card.bottom() + p(16), p(38));
        let (save, cancel) = (tw(bold, lang::save()) + p(52), tw(font, lang::cancel()) + p(40));
        let save_x = card.right() - cancel - p(8) - save;
        self.hits.push((Rect::new(save_x, fy, save, fh), Hit::Save));
        self.hits.push((Rect::new(card.right() - cancel, fy, cancel, fh), Hit::Cancel));
        self.msg_r = Rect::new(card.x + p(4), fy, save_x - p(16) - card.x - p(4), fh);
        self.card = card;
        (card.w + 2 * m, fy + fh + m)
    }

    /// 바탕: 창 바탕 · 카드의 그림자 · 카드
    unsafe fn backdrop(&self, hdc: HDC, size: (i32, i32)) {
        let c = self.colors();
        let p = |v: i32| self.px(v);
        win::fill(hdc, &Rect::new(0, 0, size.0, size.1), c.window);
        let g = Smooth::new(hdc);
        // 카드의 그림자: 아래로 4 내린 자리에서 둘레로 12까지 번진다(창 가장자리 20 · 카드와 저장 단추 사이 16 안에 든다)
        g.shadow(&self.card, p(16), p(12), p(4), c.shadow);
        g.framed(&self.card, p(16), p(1).max(1), c.border, c.card);
    }

    unsafe fn paint(&mut self, hdc: HDC, size: (i32, i32)) {
        // 바탕은 미리 그려 둔 것을 옮긴다. 없거나 테마 · 크기가 달라졌으면 다시 그려 둔다
        let key = (self.dark, size, self.card);
        if self.back.map(|(_, k)| k) != Some(key) {
            if let Some((old, _)) = self.back.take() {
                DeleteObject(old);
            }
            let bmp = CreateCompatibleBitmap(hdc, size.0, size.1);
            if !bmp.is_null() {
                let mem = CreateCompatibleDC(hdc);
                let old = SelectObject(mem, bmp);
                self.backdrop(mem, size);
                SelectObject(mem, old);
                DeleteDC(mem);
                self.back = Some((bmp, key));
            }
        }
        match self.back {
            Some((bmp, _)) => {
                let mem = CreateCompatibleDC(hdc);
                let old = SelectObject(mem, bmp);
                BitBlt(hdc, 0, 0, size.0, size.1, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteDC(mem);
            }
            // 그려 둘 비트맵을 만들지 못했으면 바로 그린다(안전망)
            None => self.backdrop(hdc, size),
        }
        let c = self.colors();
        let p = |v: i32| self.px(v);
        let one = p(1).max(1);
        // ① 모양(GDI+). 글자(GDI)는 이 붓을 놓은 뒤에 그린다 — 같은 DC에 두 가지를 섞어 그리지 않는다
        {
            let g = Smooth::new(hdc);
            for r in &self.dirs {
                g.framed(r, p(8), one, c.border, c.field);
            }
            for r in &self.segs {
                g.round(r, p(10), c.seg);
            }
            for &(r, hit) in &self.hits {
                let hot = self.hover == Some(hit);
                match hit {
                    Hit::Open(_) | Hit::Tray => {
                        // 토글 스위치: 알약 모양 바탕에 동그란 손잡이(켜면 오른쪽). 미끄러지는 중이면 그 사이의 자리 · 색
                        let t = self.toggle(&r);
                        let k = TOGGLES.iter().position(|&h| h == hit).map_or(0.0, |i| self.knobs[i].at);
                        g.round(&t, t.h, mix(c.toggle_off, c.toggle_on, k));
                        let d = t.h - 2 * p(3);
                        let (off, on) = (t.x + p(3), t.right() - p(3) - d);
                        g.disc(&Rect::new(off + ((on - off) as f64 * k).round() as i32, t.y + p(3), d, d), c.knob);
                    }
                    Hit::Key(image) if self.capture == Some(image) => g.framed(&r, p(8), p(2).max(2), c.accent, c.field),
                    Hit::Key(_) => g.framed(&r, p(8), one, c.border, if hot { c.field_hot } else { c.field }),
                    Hit::Theme(_) | Hit::Lang(_) => {
                        if self.is_on(hit) {
                            g.round(&r, p(7), c.seg_on);
                        }
                    }
                    Hit::Save => g.round(&r, p(10), if hot { c.primary_hot } else { c.primary }),
                    // 취소는 카드 밖(창 바탕 위)에 있다 — 카드와 같은 색에 테두리
                    Hit::Cancel => g.framed(&r, p(10), one, c.border, if hot { c.button_hot } else { c.card }),
                    Hit::Folder(_) | Hit::Reset(_) | Hit::Clear(_) => g.round(&r, p(8), if hot { c.button_hot } else { c.button }),
                }
            }
        }
        for r in &self.rules {
            win::fill(hdc, r, c.rule);
        }
        // ② 글자(GDI)
        for (r, t) in &self.labels {
            win::draw_text(hdc, self.title, t, r, c.text, false);
        }
        for (r, t) in &self.descs {
            win::draw_text(hdc, self.desc, t, r, c.sub, false);
        }
        for (r, image) in self.dirs.iter().zip([true, false]) {
            let chosen = !(if image { &self.set.image_dir } else { &self.set.video_dir }).trim().is_empty();
            // 정하지 않은 폴더는 기본 폴더를 흐리게 보여 준다
            win::draw_path(hdc, self.path, &self.set.dir(image).to_string_lossy(), &self.inset(r), if chosen { c.text } else { c.dim });
        }
        for &(r, hit) in &self.hits {
            let hot = self.hover == Some(hit);
            match hit {
                Hit::Tray => {}
                // 토글 왼쪽의 글자
                Hit::Open(_) => win::draw_text(hdc, self.font, caption(hit), &r, c.text, false),
                Hit::Key(image) => {
                    let on = self.capture == Some(image);
                    let key = if image { &self.set.key_image } else { &self.set.key_video };
                    let (text, color) = match (on, key.is_empty()) {
                        (true, _) => (lang::press_key().to_string(), c.accent),
                        (false, true) => (lang::no_key().to_string(), c.dim),
                        (false, false) => (ui::key_label(key), c.text),
                    };
                    win::draw_text(hdc, self.font, &text, &self.inset(&r), color, false);
                }
                Hit::Theme(_) | Hit::Lang(_) => {
                    // 고른 칸은 굵은 글자
                    let on = self.is_on(hit);
                    win::draw_text(hdc, if on { self.bold } else { self.font }, caption(hit), &r, if on || hot { c.text } else { c.seg_text }, true);
                }
                Hit::Save => win::draw_text(hdc, self.bold, caption(hit), &r, c.primary_text, true),
                _ => win::draw_text(hdc, self.font, caption(hit), &r, c.text, true),
            }
        }
        win::draw_text(hdc, self.desc, &self.msg, &self.msg_r, c.warn, false);
    }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

/// 고른 테마대로 창의 색과 제목 표시줄을 맞춘다. 테마 줄을 누를 때마다 부른다 — 저장하기 전에도 창이 바로 그 색으로 보인다
/// (파일에는 저장할 때 적는다). 테마가 자동이면 Windows의 앱 모드를 다시 읽는다
unsafe fn apply_theme(hwnd: HWND, st: &mut State) {
    st.dark = is_dark(st.set.theme, win::apps_light());
    let dark = st.dark as i32;
    DwmSetWindowAttribute(hwnd, DARK_TITLE, &dark as *const i32 as *const _, 4);
    InvalidateRect(hwnd, null(), 0);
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
        Hit::Theme(theme) => {
            st.set.theme = theme;
            apply_theme(hwnd, st);
        }
        // 언어는 프로그램이 시작할 때 한 번 정한다 — 이 창의 글자는 그대로이고, 저장한 뒤 새로 띄우는 것부터 바뀐다
        Hit::Lang(l) => st.set.lang = l,
        Hit::Save => return save(hwnd, st),
        Hit::Cancel => {
            DestroyWindow(hwnd);
            return;
        }
    }
    if TOGGLES.contains(&hit) {
        // 손잡이가 새 자리로 미끄러진다 — 타이머가 다 올 때까지 다시 그리게 한다.
        // Windows의 "애니메이션 효과"가 꺼져 있으면 바로 옮긴다(누를 때마다 읽는다 — 창을 띄운 채 설정을 바꿔도 따른다)
        let animate = win::animations();
        st.slide(hit, Instant::now(), animate);
        if animate {
            SetTimer(hwnd, TIMER_SLIDE, 10, None);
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
            // 메모리에 다 그린 뒤 한 번에 옮긴다(모양과 글자를 따로 그려도 깜빡이지 않는다)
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
        WM_TIMER if w == TIMER_SLIDE => {
            if !st.step(Instant::now()) {
                KillTimer(hwnd, TIMER_SLIDE);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        // Windows의 앱 모드가 바뀌었을 수 있다 — 테마가 자동이면 따라간다
        WM_SETTINGCHANGE => apply_theme(hwnd, st),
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
        let smooth = win::smooth_start();
        let mut st = Box::new(State::new(Settings::load(), scale));
        let hdc = GetDC(hwnd);
        let mut size = st.layout(hdc);
        // 창틀을 뺀 안쪽이 size가 되게 창의 크기를 잡는다
        let (mut wr, mut cr): (RECT, RECT) = (zeroed(), zeroed());
        GetWindowRect(hwnd, &mut wr);
        GetClientRect(hwnd, &mut cr);
        let frame = ((wr.right - wr.left) - cr.right, (wr.bottom - wr.top) - cr.bottom);
        // 작업 영역보다 크면(작은 화면에 큰 배율) 들어가게 줄여 다시 잡는다 — 저장 단추가 화면 밖으로 나가면 안 된다
        if let Some(smaller) = fit(scale, size, frame, (home.work.w, home.work.h)) {
            st.rescale(smaller);
            size = st.layout(hdc);
        }
        ReleaseDC(hwnd, hdc);
        let (w, h) = (size.0 + frame.0, size.1 + frame.1);
        SetWindowPos(hwnd, null_mut(), home.work.x + (home.work.w - w) / 2, home.work.y + (home.work.h - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        // 제목 표시줄도 테마를 따른다
        apply_theme(hwnd, &mut st);
        let (small, big) = (win::app_icon(GetSystemMetrics(SM_CXSMICON)), win::app_icon(GetSystemMetrics(SM_CXICON)));
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, small as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
        if std::env::var_os("SCREEN2WEBP_LAYOUT").is_some() {
            // (시험용) 누르는 것의 자리(창 안쪽 좌표의 가운데)를 찍는다 — 창에 누르는 메시지를 보내 시험할 때 쓴다
            for &(r, hit) in &st.hits {
                crate::say(&format!("prefs {} {} {}", name(hit), r.x + r.w / 2, r.y + r.h / 2));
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
        st.free();
        win::smooth_stop(smooth);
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

    /// 자리를 잡은 창 상태(배율 100%, 설정은 기본값)와 창 안쪽의 크기. 창은 띄우지 않는다. 다 쓰면 free
    fn laid_out() -> (State, (i32, i32)) {
        unsafe {
            let hdc = GetDC(null_mut());
            let mut st = State::new(Settings::default(), 1.0);
            let size = st.layout(hdc);
            ReleaseDC(null_mut(), hdc);
            (st, size)
        }
    }

    /// 누르는 것의 가운데(SCREEN2WEBP_LAYOUT이 찍는 자리)
    fn center(st: &State, hit: Hit) -> Option<(i32, i32)> {
        st.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| (r.x + r.w / 2, r.y + r.h / 2))
    }

    /// 창 안쪽의 크기와 누르는 것의 자리(배율 100%) — 창에 메시지를 보내 시험할 때 기대는 값이다.
    /// 배치를 일부러 바꿀 때만 고쳐 쓴다(2026-12-02에 카드 디자인으로 바꾸며 다시 못 박았다 — 그 전은 619x342)
    #[test]
    fn window_layout() {
        let (st, size) = laid_out();
        // 창틀(16x39)까지 828x653
        assert_eq!(size, (812, 614));
        let at = |hit: Hit| center(&st, hit).unwrap();
        assert_eq!((at(Hit::Folder(true)), at(Hit::Reset(true)), at(Hit::Folder(false)), at(Hit::Reset(false))), ((660, 56), (734, 56), (660, 120), (734, 120)));
        assert_eq!((at(Hit::Open(true)), at(Hit::Open(false)), at(Hit::Tray)), ((595, 184), (717, 184), (742, 248)));
        assert_eq!((at(Hit::Key(true)), at(Hit::Clear(true)), at(Hit::Key(false)), at(Hit::Clear(false))), ((602, 312), (734, 312), (602, 376), (734, 376)));
        assert_eq!(THEMES.map(at), [(592, 440), (656, 440), (727, 440)]);
        assert_eq!(LANGS.map(at), [(572, 504), (643, 504), (724, 504)]);
        assert_eq!((at(Hit::Save), at(Hit::Cancel)), ((676, 575), (758, 575)));
        // 토글 스위치는 52x30, 누르는 자리의 오른쪽 끝이다
        let tray = st.hits.iter().find(|(_, h)| *h == Hit::Tray).unwrap().0;
        assert_eq!((st.toggle(&tray), tray.w, tray.h), (tray, 52, 30));
        let open = st.hits.iter().find(|(_, h)| *h == Hit::Open(true)).unwrap().0;
        assert_eq!((st.toggle(&open).right(), st.toggle(&open).w), (open.right(), 52));
        // 창의 글자가 그 글자 그대로다
        let labels: Vec<&str> = st.labels.iter().map(|(_, t)| *t).collect();
        assert_eq!(labels, ["이미지 저장 폴더", "동영상 저장 폴더", "끝나면 폴더 열기", "백그라운드에 상주 (트레이 아이콘 · 단축키)", "이미지 단축키", "동영상 단축키", "테마", "언어"]);
        let descs: Vec<&str> = st.descs.iter().map(|(_, t)| *t).collect();
        assert_eq!(descs, ["무손실 webp 한 장 · img-날짜-시각.webp", "움직이는 webp · rec-날짜-시각.webp", "저장한 파일을 탐색기에서 표시", "단축키는 상주 중에만 동작", "이미지 고르는 화면 표시", "동영상 고르는 화면 표시 · 녹화 정지는 F9", "이 창의 색 · 자동은 Windows의 앱 모드", "저장한 뒤 새로 띄우는 것부터 적용"]);
        assert_eq!(THEMES.map(caption), ["자동", "밝게", "어둡게"]);
        assert_eq!(LANGS.map(caption), ["자동", "한국어", "English"]);
        assert_eq!(accept(0, 0x52), Err("글자 · 숫자는 Ctrl이나 Alt와 함께 누르세요."));
        assert_eq!(problem(&Settings { key_video: "f9".into(), ..Settings::default() }).as_deref(), Some("F9는 녹화를 멈추는 단축키입니다. 다른 키로 정하세요."));
        // 영어일 때의 크기(가장 긴 줄이 달라 너비가 다르다) — 창틀까지 845x653
        let en = lang::with(Lang::En, || {
            let (en, size) = laid_out();
            unsafe { en.free() };
            size
        });
        assert_eq!(en, (829, 614));
        unsafe { st.free() };
    }

    /// SCREEN2WEBP_LAYOUT이 찍는 이름
    #[test]
    fn layout_names() {
        let (st, _) = laid_out();
        let names: Vec<String> = st.hits.iter().map(|&(_, h)| name(h)).collect();
        assert_eq!(names, ["Folder(true)", "Reset(true)", "Folder(false)", "Reset(false)", "Open(true)", "Open(false)", "Tray", "Key(true)", "Clear(true)", "Key(false)", "Clear(false)", "Theme(auto)", "Theme(light)", "Theme(dark)", "Lang(auto)", "Lang(ko)", "Lang(en)", "Save", "Cancel"]);
        unsafe { st.free() };
    }

    /// 어느 언어에서나 창의 글자가 제자리에 다 들어가고 서로 겹치지 않는다(직접 그리는 창이라 넘치면 잘린다)
    #[test]
    fn window_fits_its_text_in_both_languages() {
        for l in [Lang::Ko, Lang::En] {
            lang::with(l, || unsafe {
                let hdc = GetDC(null_mut());
                let mut st = State::new(Settings::default(), 1.0);
                let (w, h) = st.layout(hdc);
                let tw = |f: HFONT, t: &str| win::text_size(hdc, f, t).0;
                let (m, pad) = (st.px(20), st.px(24));
                // 카드는 창 안에, 줄의 제목 · 설명은 카드 안의 제 칸 안에(칸 뒤가 곧 오른쪽 부품이다)
                assert_eq!((st.card.x, st.card.y, st.card.right()), (m, m, w - m), "{l:?}");
                assert_eq!((st.labels.len(), st.descs.len(), st.rules.len()), (8, 8, 7), "{l:?}");
                for ((r, t), font) in st.labels.iter().zip([st.title; 8]).chain(st.descs.iter().zip([st.desc; 8])) {
                    assert!(tw(font, t) <= r.w, "{l:?} {t}: {} > {}", tw(font, t), r.w);
                    assert!(r.x >= st.card.x + pad && r.y >= st.card.y && r.bottom() <= st.card.bottom(), "{l:?} {t}");
                    for (r2, hit) in &st.hits {
                        assert!(r.intersect(r2).is_none(), "{l:?} {t} · {hit:?}");
                    }
                    for r2 in st.dirs.iter().chain(&st.segs) {
                        assert!(r.intersect(r2).is_none(), "{l:?} {t} · {r2:?}");
                    }
                }
                // 제목과 설명은 겹치지 않는다
                for ((r, t), (r2, _)) in st.labels.iter().zip(&st.descs) {
                    assert!(r.intersect(r2).is_none() && r.bottom() <= r2.y, "{l:?} {t}");
                }
                // 누르는 것들: 저장 · 취소는 카드 아래에, 나머지는 카드 안에. 서로 겹치지 않는다
                for (i, (r, hit)) in st.hits.iter().enumerate() {
                    if matches!(hit, Hit::Save | Hit::Cancel) {
                        assert!(r.y >= st.card.bottom() && r.x >= m && r.right() <= w - m && r.bottom() <= h - m, "{l:?} {hit:?} {r:?} 창 {w}x{h}");
                    } else {
                        assert!(r.x >= st.card.x + pad && r.right() <= st.card.right() - pad && r.y > st.card.y && r.bottom() < st.card.bottom(), "{l:?} {hit:?} {r:?} 카드 {:?}", st.card);
                    }
                    for (r2, hit2) in &st.hits[i + 1..] {
                        assert!(r.intersect(r2).is_none(), "{l:?} {hit:?} · {hit2:?}");
                    }
                    for r2 in &st.dirs {
                        assert!(r.intersect(r2).is_none(), "{l:?} {hit:?} · 폴더 칸");
                    }
                }
                // 칸 나눔 단추의 칸들은 제 바탕 안에 있다
                for (seg, cells) in st.segs.iter().zip([THEMES, LANGS]) {
                    for hit in cells {
                        let r = st.hits.iter().find(|(_, h)| *h == hit).unwrap().0;
                        assert_eq!(seg.intersect(&r), Some(r), "{l:?} {hit:?}");
                    }
                }
                // 단추 · 칸의 글자(고른 칸은 굵게 그린다), 토글은 글자 뒤에 스위치가 온다
                for (r, hit) in &st.hits {
                    let room = if matches!(hit, Hit::Open(_)) { st.toggle(r).x - r.x } else { r.w };
                    assert!(tw(st.bold, caption(*hit)) < room, "{l:?} {hit:?}");
                }
                // 단축키 칸: 받는 중 · 없음 · 가장 긴 단축키
                let key = st.hits.iter().find(|(_, h)| *h == Hit::Key(true)).unwrap().0;
                for text in [lang::press_key(), lang::no_key(), "Ctrl+Alt+Shift+F12"] {
                    assert!(tw(st.font, text) <= st.inset(&key).w, "{l:?} {text}");
                }
                // 저장 단추 왼쪽에 뜨는 오류 문구
                let save = st.hits.iter().find(|(_, h)| *h == Hit::Save).unwrap().0;
                assert!(st.msg_r.x >= m && st.msg_r.right() < save.x, "{l:?}");
                let errors = [lang::err_key_unusable().to_string(), lang::err_key_alone().into(), lang::err_key_f9().into(), lang::err_keys_same().into(), lang::err_unknown_key("printscreen"), lang::err_missing_key("ctrl+shift")];
                for text in errors {
                    assert!(tw(st.desc, &text) <= st.msg_r.w, "{l:?} {text}: {} > {}", tw(st.desc, &text), st.msg_r.w);
                }
                st.free();
                ReleaseDC(null_mut(), hdc);
            });
        }
    }

    #[test]
    fn theme_to_draw() {
        // 고른 테마가 먼저, 자동이면 Windows의 앱 모드. 앱 모드를 못 읽으면 어둡게(예전 창의 모습)
        assert!(!is_dark(Theme::Light, Some(false)) && !is_dark(Theme::Light, None));
        assert!(is_dark(Theme::Dark, Some(true)) && is_dark(Theme::Dark, None));
        assert!(!is_dark(Theme::Auto, Some(true)));
        assert!(is_dark(Theme::Auto, Some(false)) && is_dark(Theme::Auto, None));
        // 두 벌의 색: 글자가 바탕과 뚜렷이 갈린다(밝은 쪽은 어두운 글자, 어두운 쪽은 밝은 글자)
        let luma = |c: COLORREF| (c & 0xff) * 299 + (c >> 8 & 0xff) * 587 + (c >> 16 & 0xff) * 114;
        for (p, dark) in [(&LIGHT, false), (&DARK, true)] {
            for (text, back) in [(p.text, p.card), (p.sub, p.card), (p.dim, p.field), (p.text, p.button), (p.text, p.seg_on), (p.seg_text, p.seg), (p.primary_text, p.primary), (p.warn, p.window)] {
                assert!(luma(text).abs_diff(luma(back)) > 60_000, "dark={dark} {text:06x} on {back:06x}");
            }
            // 토글의 손잡이는 켠 바탕 · 끈 바탕 어디서나 보인다(끈 바탕은 본의 색 그대로라 차이가 작다)
            assert!(luma(p.knob) > luma(p.toggle_on) + 60_000 && luma(p.knob) > luma(p.toggle_off) + 30_000, "dark={dark}");
            assert_eq!(luma(p.text) > luma(p.card), dark);
            assert_eq!(luma(p.primary) > luma(p.primary_text), dark);
        }
    }

    /// 창 안쪽을 메모리에 그려 픽셀(RGB)을 돌려준다. 화면에는 아무것도 띄우지 않는다
    unsafe fn render(st: &mut State, size: (i32, i32)) -> Vec<u8> {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size.0;
        bi.bmiHeader.biHeight = -size.1;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let screen = GetDC(null_mut());
        let (mem, bmp) = (CreateCompatibleDC(screen), CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0));
        ReleaseDC(null_mut(), screen);
        assert!(!bmp.is_null() && !bits.is_null());
        let old = SelectObject(mem, bmp);
        st.paint(mem, size);
        GdiFlush();
        let bgra = std::slice::from_raw_parts(bits as *const u8, (size.0 * size.1 * 4) as usize);
        let rgb = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        rgb
    }

    /// 두 테마 × 두 언어로 창을 그려 본다: 카드의 모서리가 깎여 있고, 카드 · 토글 · 칸 나눔 단추 · 저장 단추가 그 테마의 색이다.
    /// SCREEN2WEBP_SHOTS에 폴더를 주면 그린 것을 PNG로도 남긴다(prefs-light-ko.png 등 — 눈으로 볼 때)
    #[test]
    fn paints_in_both_themes() {
        let smooth = win::smooth_start();
        assert!(smooth != 0);
        for (theme, p, tname) in [(Theme::Light, &LIGHT, "light"), (Theme::Dark, &DARK, "dark")] {
            for l in [Lang::Ko, Lang::En] {
                lang::with(l, || unsafe {
                    let hdc = GetDC(null_mut());
                    // 토글은 켠 것 · 끈 것이 다 보이게, 단축키 하나는 비워서(폴더는 둘 다 정한다 — 기본 폴더 길에는 사용자 이름이 들어 있다)
                    let set = Settings { theme, lang: Some(l), image_dir: r"D:\Captures\Images".into(), video_dir: r"D:\Captures\Clips".into(), open_video: false, tray: true, key_image: String::new(), ..Settings::default() };
                    let mut st = State::new(set, 1.0);
                    let size = st.layout(hdc);
                    ReleaseDC(null_mut(), hdc);
                    assert_eq!(st.dark, theme == Theme::Dark);
                    let px = render(&mut st, size);
                    let at = |x: i32, y: i32| {
                        let i = ((y * size.0 + x) * 3) as usize;
                        rgb(px[i], px[i + 1], px[i + 2])
                    };
                    let rect = |hit: Hit| st.hits.iter().find(|(_, h)| *h == hit).unwrap().0;
                    let c = st.card;
                    // 창 바탕, 카드의 깎인 모서리(네 곳 모두 카드가 아니라 창 바탕이 보인다 — 그림자가 져서 창 바탕보다
                    // 밝지는 않다), 테두리, 카드 안
                    assert_eq!(at(2, 2), p.window, "{tname} {l:?}");
                    let sum = |v: COLORREF| (v & 0xff) + (v >> 8 & 0xff) + (v >> 16 & 0xff);
                    let no_brighter = |v: COLORREF| [0, 8, 16].iter().all(|&s| (v >> s & 0xff) <= (p.window >> s & 0xff));
                    for (x, y) in [(c.x, c.y), (c.right() - 1, c.y), (c.x, c.bottom() - 1), (c.right() - 1, c.bottom() - 1)] {
                        assert!(at(x, y) != p.card && at(x, y) != p.border && no_brighter(at(x, y)), "{tname} {l:?} 모서리 {x},{y} {:06x}", at(x, y));
                    }
                    // 카드의 그림자: 카드 바로 아래가 가장 진하고, 멀어질수록 옅어져 저장 단추의 줄에 닿기 전에 사라진다.
                    // 아래로 내린 그림자라 카드 위쪽은 아래쪽보다 옅다. 옆으로도 번진다
                    let mx = c.x + c.w / 2;
                    let fall: Vec<u32> = (0..=16).map(|d| sum(at(mx, c.bottom() + d))).collect();
                    assert!(fall.windows(2).all(|w| w[0] <= w[1]) && fall[0] + 12 < fall[16], "{tname} {l:?} {fall:?}");
                    assert_eq!(at(mx, c.bottom() + 16), p.window, "{tname} {l:?}");
                    assert!(no_brighter(at(mx, c.bottom())), "{tname} {l:?}");
                    assert!(sum(at(mx, c.bottom())) < sum(at(mx, c.y - 1)) && sum(at(mx, c.y - 1)) < sum(p.window), "{tname} {l:?}");
                    assert!(sum(at(c.x - 1, c.y + c.h / 2)) < sum(at(c.x - 8, c.y + c.h / 2)) && sum(at(c.right(), c.y + c.h / 2)) < sum(p.window), "{tname} {l:?}");
                    assert_eq!((at(c.x + c.w / 2, c.y), at(c.x, c.y + c.h / 2)), (p.border, p.border), "{tname} {l:?}");
                    assert_eq!(at(c.x + 8, c.y + 30), p.card, "{tname} {l:?}");
                    // 줄 사이의 금
                    assert_eq!(at(st.rules[0].x + 5, st.rules[0].y), p.rule, "{tname} {l:?}");
                    // 토글: 켠 것은 손잡이가 오른쪽(왼쪽에 켠 색이 보인다), 끈 것은 손잡이가 왼쪽
                    let (on, off) = (st.toggle(&rect(Hit::Open(true))), st.toggle(&rect(Hit::Open(false))));
                    assert_eq!((at(on.x + 10, on.y + 15), at(on.right() - 15, on.y + 15)), (p.toggle_on, p.knob), "{tname} {l:?}");
                    assert_eq!((at(off.x + 15, off.y + 15), at(off.right() - 10, off.y + 15)), (p.knob, p.toggle_off), "{tname} {l:?}");
                    assert_eq!(at(on.x, on.y), p.card, "{tname} {l:?} 토글의 모서리");
                    // 칸 나눔 단추: 고른 칸만 밝다(칸의 왼쪽 위 안쪽 — 글자가 닿지 않는 자리)
                    for hit in THEMES.into_iter().chain(LANGS) {
                        let r = rect(hit);
                        assert_eq!(at(r.x + 4, r.y + 4), if st.is_on(hit) { p.seg_on } else { p.seg }, "{tname} {l:?} {hit:?}");
                    }
                    // 폴더 칸 · 단추 · 저장 · 취소
                    assert_eq!(at(st.dirs[0].x + 4, st.dirs[0].y + 17), p.field, "{tname} {l:?}");
                    assert_eq!(at(st.dirs[0].x + 20, st.dirs[0].y), p.border, "{tname} {l:?}");
                    let (b, save, cancel) = (rect(Hit::Folder(true)), rect(Hit::Save), rect(Hit::Cancel));
                    assert_eq!((at(b.x + 3, b.y + 17), at(save.x + 4, save.y + 19), at(cancel.x + 4, cancel.y + 19)), (p.button, p.primary, p.card), "{tname} {l:?}");
                    // 글자가 그려졌다: 제목 자리에 글자색에 가까운 픽셀이 있다
                    let (t, _) = st.labels[0];
                    let inked = (t.y..t.bottom()).flat_map(|y| (t.x..t.x + 60).map(move |x| (x, y))).filter(|&(x, y)| at(x, y) != p.card).count();
                    assert!(inked > 100, "{tname} {l:?} 제목의 글자가 없다({inked})");
                    if let Some(dir) = std::env::var_os("SCREEN2WEBP_SHOTS") {
                        let name = format!("prefs-{tname}-{}.png", settings::lang_name(Some(l)));
                        image::save_buffer(std::path::Path::new(&dir).join(name), &px, size.0 as u32, size.1 as u32, image::ExtendedColorType::Rgb8).unwrap();
                    }
                    // 미끄러지는 중인 토글: 손잡이가 가운데, 바탕은 끈 색과 켠 색의 사이. 다른 토글은 그대로다
                    st.knobs[0].at = 0.5;
                    let px = render(&mut st, size);
                    let at = |x: i32, y: i32| {
                        let i = ((y * size.0 + x) * 3) as usize;
                        rgb(px[i], px[i + 1], px[i + 2])
                    };
                    let between = mix(p.toggle_off, p.toggle_on, 0.5);
                    assert!(between != p.toggle_off && between != p.toggle_on);
                    assert_eq!((at(on.x + 6, on.y + 15), at(on.x + 26, on.y + 15), at(on.right() - 6, on.y + 15)), (between, p.knob, between), "{tname} {l:?}");
                    assert_eq!((at(off.x + 15, off.y + 15), at(off.right() - 10, off.y + 15)), (p.knob, p.toggle_off), "{tname} {l:?}");
                    // 테마를 바꾸면 미리 그려 둔 바탕도 다시 그린다(창 바탕 · 카드가 다른 벌의 색이 된다)
                    st.dark = !st.dark;
                    let other = st.colors();
                    let px = render(&mut st, size);
                    let at = |x: i32, y: i32| {
                        let i = ((y * size.0 + x) * 3) as usize;
                        rgb(px[i], px[i + 1], px[i + 2])
                    };
                    assert!(other.window != p.window);
                    assert_eq!((at(2, 2), at(c.x + 8, c.y + 30), at(c.x + c.w / 2, c.y)), (other.window, other.card, other.border), "{tname} {l:?}");
                    st.free();
                });
            }
        }
        win::smooth_stop(smooth);
    }

    /// 토글을 누르면 손잡이가 SLIDE_MS 동안 미끄러진다: 처음에 빠르고 끝에서 느려지며, 끝나면 정확히 그 자리다
    #[test]
    fn toggles_slide() {
        use std::time::Duration;
        assert_eq!((slid(0.0, 1.0, 0.0), slid(0.0, 1.0, SLIDE_MS), slid(0.0, 1.0, 9999.0), slid(1.0, 0.0, SLIDE_MS), slid(1.0, 0.0, -5.0)), (0.0, 1.0, 1.0, 0.0, 1.0));
        // 시간의 반이면 길의 반을 넘는다(처음에 빠르다). 한 방향으로만 간다. 돌아갈 때는 거울처럼
        let half = slid(0.0, 1.0, SLIDE_MS / 2.0);
        assert!(half > 0.8 && half < 0.95, "{half}");
        let steps: Vec<f64> = (0..=15).map(|i| slid(0.0, 1.0, i as f64 * 10.0)).collect();
        assert!(steps.windows(2).all(|w| w[0] < w[1]), "{steps:?}");
        assert!((slid(1.0, 0.0, 50.0) - (1.0 - slid(0.0, 1.0, 50.0))).abs() < 1e-12);
        // 색의 사이: 끝에서는 그 색 그대로다
        let (a, b) = (hex(0xcfd4dc), hex(0x4f7cff));
        assert_eq!((mix(a, b, 0.0), mix(a, b, 1.0), mix(a, b, 0.5)), (a, b, hex(0x8fa8ee)));

        let (mut st, _) = laid_out();
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let value = |on: bool| on as u8 as f64;
        // 처음에는 손잡이들이 설정의 값대로 서 있다
        assert_eq!(st.knobs.map(|k| k.at), TOGGLES.map(|h| value(st.is_on(h))));
        assert!(!st.step(t0));
        let was = st.set.tray;
        let (from, to) = (value(was), value(!was));
        let gone = |st: &State| (st.knobs[2].at - from).abs();
        // 누른다: 미끄러지는 중에는 사이의 자리다. 다른 토글은 그대로
        st.set.tray = !was;
        st.slide(Hit::Tray, t0, true);
        assert_eq!(st.knobs[2].at, from);
        assert!(st.step(ms(50)));
        let mid = gone(&st);
        assert!(mid > 0.5 && mid < 1.0, "{mid}");
        assert_eq!([st.knobs[0].at, st.knobs[1].at], [value(st.set.open(true)), value(st.set.open(false))]);
        // 미끄러지는 중에 다시 누르면 그 자리에서 돌아간다(튀지 않는다)
        st.set.tray = was;
        st.slide(Hit::Tray, ms(50), true);
        assert_eq!(gone(&st), mid);
        assert!(st.step(ms(70)));
        assert!(gone(&st) < mid && gone(&st) > 0.0);
        // 다 오면 정확히 그 자리에서 멈춘다
        assert!(!st.step(ms(50 + SLIDE_MS as u64)));
        assert_eq!((st.knobs[2].at, st.knobs[2].moving.is_none()), (from, true));
        // 끝까지 가는 것도 본다: 시간이 넉넉히 지난 뒤에 한 번만 불러도 그 자리다
        st.set.tray = !was;
        st.slide(Hit::Tray, ms(300), true);
        assert!(!st.step(ms(900)));
        assert_eq!(st.knobs[2].at, to);
        // Windows의 애니메이션 효과가 꺼져 있으면 미끄러지지 않고 바로 그 자리다. 미끄러지던 중이었어도 그렇다
        st.set.tray = was;
        st.slide(Hit::Tray, ms(1000), false);
        assert_eq!((st.knobs[2].at, st.knobs[2].moving.is_none()), (from, true));
        assert!(!st.step(ms(1000)));
        st.set.tray = !was;
        st.slide(Hit::Tray, ms(1100), true);
        assert!(st.step(ms(1130)));
        st.set.tray = was;
        st.slide(Hit::Tray, ms(1130), false);
        assert_eq!((st.knobs[2].at, st.step(ms(1131))), (from, false));
        // 토글이 아닌 것은 아무 일도 없다
        st.slide(Hit::Save, ms(1200), true);
        assert!(!st.step(ms(1201)));
        unsafe { st.free() };
    }

    #[test]
    fn shrinks_to_fit_the_screen() {
        // 들어가면 그대로
        assert_eq!(fit(1.0, (800, 614), (16, 39), (1920, 1040)), None);
        assert_eq!(fit(1.5, (1200, 921), (24, 58), (1920, 1008)), None);
        // 세로가 모자라면 줄인다: 줄인 배율로 잡은 창이 창틀까지 작업 영역에 들어간다
        let s = fit(1.25, (1000, 768), (20, 48), (1366, 708)).unwrap();
        assert!(s < 1.25 && s > 1.0, "{s}");
        assert!(768.0 * s / 1.25 + 48.0 <= 708.0);
        // 가로가 모자랄 때도
        let s = fit(2.0, (1600, 1228), (32, 78), (1500, 2000)).unwrap();
        assert!(1600.0 * s / 2.0 + 32.0 <= 1500.0);
    }
}
