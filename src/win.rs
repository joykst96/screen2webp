//! Win32를 부르는 얇은 도우미들.
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::geom::{Monitor, Rect};

pub const RED: COLORREF = rgb(0xe2, 0x50, 0x41);

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// UTF-16, 끝에 0
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 화면 좌표 = 실제 픽셀(모니터마다 배율이 달라도)
pub fn dpi_aware() {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);
        }
    }
}

fn from_rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data as *mut Vec<Monitor>);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let (mut dx, mut dy) = (96u32, 96u32);
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) != 0 || dx == 0 {
                dx = 96;
            }
            out.push(Monitor { rect: from_rect(&mi.rcMonitor), work: from_rect(&mi.rcWork), scale: dx as f64 / 96.0 });
        }
        1
    }
    let mut out: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(cb), &mut out as *mut _ as LPARAM);
        if out.is_empty() {
            let r = Rect::new(GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            out.push(Monitor { rect: r, work: r, scale: 1.0 });
        }
    }
    out
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// 지금 시각 "YYYYMMDD-HHMMSS"
pub fn stamp() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// 글자를 찍을 곳이 있는가. 창 없는 프로그램(windows 서브시스템)이라 터미널에서 띄웠으면 그 터미널에 붙는다.
/// 출력이 파이프 · 파일로 이어져 있으면 그대로 쓴다. 탐색기에서 더블클릭했으면 false — 오류는 메시지 창으로 알린다.
pub fn attach_console() -> bool {
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if !h.is_null() && h != INVALID_HANDLE_VALUE && GetFileType(h) != FILE_TYPE_UNKNOWN {
            return true;
        }
        AttachConsole(ATTACH_PARENT_PROCESS) != 0
    }
}

/// 이 실행 파일을 args를 주어 따로 띄운다. 핸들을 물려주지 않는다 — 물려주면 이 프로그램의 출력을 파이프로 받는 쪽이
/// 띄운 것(상주 프로그램)이 끝날 때까지 기다리게 된다(std의 Command는 표준 입출력을 막아도 다른 핸들은 물려준다)
pub fn spawn_detached(args: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    spawn_line(&format!("\"{}\" {args}", exe.display()))
}

/// 탐색기로 저장한 폴더를 열고 그 파일을 골라 보여 준다. 이것도 핸들을 물려주지 않고 띄운다 —
/// 상주 프로그램이 이 프로그램의 출력을 파이프로 받고 있을 때, 탐색기가 그 파이프를 쥐고 있으면 알림이 늦는다
pub fn reveal(path: &std::path::Path) -> bool {
    spawn_line(&format!("explorer.exe /select,\"{}\"", path.display()))
}

/// 명령줄 한 줄을 핸들을 물려주지 않고 띄운다
fn spawn_line(line: &str) -> bool {
    use windows_sys::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    let mut cmd = wide(line);
    unsafe {
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let ok = CreateProcessW(null(), cmd.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) != 0;
        if ok {
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        ok
    }
}

pub fn message_box(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("screen2webp").as_ptr(), MB_ICONERROR) };
}

/// 클립보드에 넣을 그림(CF_DIB): 머리말 40바이트 뒤에 아래 줄부터, BGR, 줄마다 4바이트 단위로 맞춘다.
/// 24비트로 넣는다 — 32비트로 넣으면 비어 있는 알파를 투명으로 읽는 프로그램이 있다
pub fn dib(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let row = w as usize * 3;
    let stride = (row + 3) & !3;
    let mut out = Vec::with_capacity(40 + stride * h as usize);
    out.extend([40u32, w, h].iter().flat_map(|v| v.to_le_bytes())); // 머리말 크기 · 가로 · 세로(양수 = 아래 줄부터)
    out.extend([1u16, 24].iter().flat_map(|v| v.to_le_bytes())); // 판 수 · 픽셀당 비트
    out.extend([0u32, (stride * h as usize) as u32, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes())); // 누르지 않음 · 그림 크기 · 나머지는 0
    for line in rgb.chunks_exact(row).rev() {
        out.extend(line.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0]]));
        out.resize(out.len() + stride - row, 0);
    }
    out
}

/// 그림(RGB)을 클립보드에 넣는다. 못 넣으면 false. 넣은 그림은 이 프로그램이 끝난 뒤에도 남는다
pub fn copy_image(rgb: &[u8], w: u32, h: u32) -> bool {
    const CF_DIB: u32 = 8;
    let data = dib(rgb, w, h);
    unsafe {
        // 다른 프로그램이 클립보드를 잡고 있으면 잠깐 기다렸다 다시 해 본다
        if !(0..20).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            OpenClipboard(null_mut()) != 0
        }) {
            return false;
        }
        let mut ok = false;
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if !mem.is_null() {
            let p = GlobalLock(mem) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                GlobalUnlock(mem);
                ok = EmptyClipboard() != 0 && !SetClipboardData(CF_DIB, mem).is_null();
            }
            if !ok {
                GlobalFree(mem); // 넣었으면 메모리는 클립보드의 것이다 — 못 넣었을 때만 돌려준다
            }
        }
        CloseClipboard();
        ok
    }
}

/// 글꼴(맑은 고딕). pt는 포인트, scale은 모니터 배율
pub fn font(pt: f64, bold: bool, scale: f64) -> HFONT {
    font_of("Malgun Gothic", pt, bold, scale)
}

/// 이름을 준 글꼴
pub fn font_of(face: &str, pt: f64, bold: bool, scale: f64) -> HFONT {
    unsafe { CreateFontW(-(pt * scale * 96.0 / 72.0).round() as i32, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(face).as_ptr()) }
}

/// Windows의 아이콘 글꼴(Windows 11은 Segoe Fluent Icons, 10은 Segoe MDL2 Assets). px는 글자 높이(픽셀).
/// 둘 다 없으면 None — 없는 글꼴 이름을 주면 Windows가 다른 글꼴로 바꿔 주므로, 실제로 잡힌 글꼴 이름을 본다
pub fn icon_font(px: i32) -> Option<HFONT> {
    unsafe {
        let hdc = GetDC(null_mut());
        let mut found = None;
        for face in ["Segoe Fluent Icons", "Segoe MDL2 Assets"] {
            let f = CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide(face).as_ptr());
            let old = SelectObject(hdc, f);
            let mut got = [0u16; 64];
            let n = GetTextFaceW(hdc, 64, got.as_mut_ptr()).clamp(0, 63) as usize;
            SelectObject(hdc, old);
            // 돌려주는 길이에 끝의 0이 들어 있다
            if String::from_utf16_lossy(&got[..n]).trim_end_matches('\0').eq_ignore_ascii_case(face) {
                found = Some(f);
                break;
            }
            DeleteObject(f);
        }
        ReleaseDC(null_mut(), hdc);
        found
    }
}

#[cfg(test)]
static MEASURING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 글자의 크기(픽셀)
pub fn text_size(hdc: HDC, font: HFONT, s: &str) -> (i32, i32) {
    // 시험은 여러 스레드에서 한꺼번에 돈다. 그렇게 동시에 재면 드물게 틀린 너비가 나왔다(띠의 크기를 못 박은 시험이
    // 2~3%로 394 대신 381을 받았다 — 한 스레드로 돌리면 나오지 않는다). 프로그램은 창을 그리는 스레드 하나에서만 잰다
    #[cfg(test)]
    let _one_at_a_time = MEASURING.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let old = SelectObject(hdc, font);
        let w = wide(s);
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut sz);
        SelectObject(hdc, old);
        (sz.cx, sz.cy)
    }
}

pub fn fill(hdc: HDC, r: &Rect, color: COLORREF) {
    unsafe {
        let b = CreateSolidBrush(color);
        FillRect(hdc, &RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }, b);
        DeleteObject(b);
    }
}

/// GDI+를 쓸 준비를 한다(환경설정 창의 둥근 모양). 돌려준 값은 다 쓴 뒤 smooth_stop에 넘긴다. 준비하지 못하면 0 —
/// 그때는 Smooth가 GDI의 반듯한 네모로 그린다
pub fn smooth_start() -> usize {
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
    let input = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
    let mut token = 0usize;
    unsafe {
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            token = 0;
        }
    }
    token
}

pub fn smooth_stop(token: usize) {
    if token != 0 {
        unsafe { windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token) };
    }
}

/// 가장자리가 매끈한 둥근 모양을 그리는 붓(GDI+). 글자는 GDI로 그리므로, 같은 DC에 섞어 그리지 않게
/// **이것을 놓은(drop) 뒤에** 글자를 그린다. GDI+를 쓸 수 없으면(smooth_start를 부르지 않았거나 실패) 반듯한 네모로 그린다
pub struct Smooth {
    hdc: HDC,
    g: *mut windows_sys::Win32::Graphics::GdiPlus::GpGraphics,
}

impl Smooth {
    pub fn new(hdc: HDC) -> Smooth {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        let mut g = null_mut();
        unsafe {
            if GdipCreateFromHDC(hdc, &mut g) == 0 && !g.is_null() {
                // 8x8 표본: 기본(8x4)보다 모서리가 고르다
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8);
                // 픽셀의 가운데가 아니라 모서리를 좌표로 본다 — 정수 좌표의 네모가 픽셀에 딱 맞아 가장자리가 번지지 않는다
                GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            } else {
                g = null_mut();
            }
        }
        Smooth { hdc, g }
    }

    /// (시험용) GDI+ 없이 그리는 붓 — 안전망(반듯한 네모)을 볼 때
    #[cfg(test)]
    fn plain(hdc: HDC) -> Smooth {
        Smooth { hdc, g: null_mut() }
    }

    /// 모서리가 둥근 네모를 채운다. radius가 네모의 반보다 크면 알약 · 동그라미가 된다
    pub fn round(&self, r: &Rect, radius: i32, color: COLORREF) {
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        // COLORREF는 0x00BBGGRR, GDI+는 0xAARRGGBB
        let argb = 0xff00_0000 | (color & 0xff) << 16 | (color & 0xff00) | (color >> 16) & 0xff;
        if !self.path_fill(r, radius, None, argb) {
            fill(self.hdc, r, color);
        }
    }

    /// 둥근 네모를 GDI+의 색(0xAARRGGBB — 반투명도 된다)으로 채운다. hole(네모, 모서리)을 주면 그 자리는 비운다.
    /// GDI+를 쓸 수 없으면 아무것도 그리지 않고 false
    fn path_fill(&self, r: &Rect, radius: i32, hole: Option<(Rect, i32)>, argb: u32) -> bool {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        if self.g.is_null() {
            return false;
        }
        unsafe {
            let (mut path, mut brush) = (null_mut(), null_mut());
            // 겹친 자리는 비운다(FillModeAlternate) — 바깥 네모 안의 hole이 구멍이 된다
            if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
                return false;
            }
            for (r, radius) in [Some((*r, radius)), hole].into_iter().flatten() {
                let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
                // 모서리 동그라미의 지름
                let d = (2 * radius).min(r.w).min(r.h) as f32;
                if d < 1.0 {
                    GdipAddPathRectangle(path, x, y, w, h);
                } else {
                    // 네 모서리의 호를 차례로 넣으면 사이는 곧은 선으로 이어진다
                    GdipStartPathFigure(path);
                    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
                    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
                    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
                    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
                    GdipClosePathFigure(path);
                }
            }
            if GdipCreateSolidFill(argb, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
        true
    }

    /// 둥근 네모(r)의 둘레에 번지는 그림자. r을 아래로 drop만큼 내린 자리에서 바깥으로 spread까지, 한 픽셀씩 넓혀 가며
    /// 검은색을 옅게 겹쳐 칠한다 — 안쪽일수록 여러 겹이 쌓여 진하고(r의 가장자리에서 strength/255), 바깥으로 갈수록
    /// 천천히 사라진다(거리의 제곱으로). **이 위에 r을 그려 덮는다** — 그래서 r에 가려질 안쪽(r에서 2픽셀 들어간 곳)은
    /// 비우고 고리 모양으로만 칠한다(넓은 카드를 겹마다 통째로 채우면 한 번 그리는 데 24ms가 걸렸다 — 고리로는 6ms).
    /// GDI+를 쓸 수 없으면 그리지 않는다(그림자 없는 카드)
    pub fn shadow(&self, r: &Rect, radius: i32, spread: i32, drop: i32, strength: u8) {
        let hole = (r.w > 4 && r.h > 4).then(|| (r.grow(-2), (radius - 2).max(0)));
        for (i, alpha) in shadow_layers(spread, strength) {
            self.path_fill(&Rect::new(r.x - i, r.y - i + drop, r.w + 2 * i, r.h + 2 * i), radius + i, hole, (alpha as u32) << 24);
        }
    }

    /// 테두리(두께 width)가 있는 둥근 네모: 테두리 색으로 채우고 그 안쪽을 다시 채운다
    pub fn framed(&self, r: &Rect, radius: i32, width: i32, edge: COLORREF, inside: COLORREF) {
        self.round(r, radius, edge);
        self.round(&r.grow(-width), radius - width, inside);
    }

    /// r에 꽉 차는 동그라미
    pub fn disc(&self, r: &Rect, color: COLORREF) {
        self.round(r, r.w.max(r.h), color);
    }
}

impl Drop for Smooth {
    fn drop(&mut self) {
        if !self.g.is_null() {
            unsafe { windows_sys::Win32::Graphics::GdiPlus::GdipDeleteGraphics(self.g) };
        }
    }
}

/// 그림자의 겹들: (가장자리에서 바깥으로 넓힌 픽셀 수, 그 겹의 검은색 진하기 0~255). 넓힌 만큼 i인 겹까지 쌓인 진하기가
/// strength × ((spread − i + 1) / spread)²이 되게 나눈다 — 한 겹의 진하기는 정수라, 쌓인 값을 반올림한 것의 차이로 잡아
/// 옅은 바깥 겹들이 0으로 사라지지 않게 한다. 진하기가 0인 겹은 뺀다
fn shadow_layers(spread: i32, strength: u8) -> Vec<(i32, u8)> {
    let piled = |i: i32| (strength as f64 * ((spread - i + 1) as f64 / spread as f64).powi(2)).round() as i32;
    (1..=spread).rev().map(|i| (i, (piled(i) - if i < spread { piled(i + 1) } else { 0 }) as u8)).filter(|&(_, a)| a > 0).collect()
}

/// 창 안의 움직임을 보여도 되는가: Windows의 "애니메이션 효과"(설정 → 접근성 → 시각 효과)가 켜져 있는가. 못 읽으면 보인다
pub fn animations() -> bool {
    let mut on: BOOL = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut BOOL as *mut _, 0) };
    on != 0
}

/// Windows의 앱 모드가 밝은 쪽인가(설정 → 개인 설정 → 색 → 앱 모드). 못 읽으면 None
pub fn apps_light() -> Option<bool> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (mut value, mut size) = (0u32, 4u32);
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut value as *mut u32 as *mut _, &mut size) };
    (got == 0).then_some(value != 0)
}

/// 사각형 안에 글자를 그린다(세로 가운데). center면 가로도 가운데
pub fn draw_text(hdc: HDC, font: HFONT, s: &str, r: &Rect, color: COLORREF, center: bool) {
    draw_text_with(hdc, font, s, r, color, if center { DT_CENTER } else { DT_LEFT });
}

/// 폴더 길처럼 긴 글자: 사각형에 다 안 들어가면 가운데를 …으로 줄인다
pub fn draw_path(hdc: HDC, font: HFONT, s: &str, r: &Rect, color: COLORREF) {
    draw_text_with(hdc, font, s, r, color, DT_LEFT | DT_PATH_ELLIPSIS);
}

fn draw_text_with(hdc: HDC, font: HFONT, s: &str, r: &Rect, color: COLORREF, flags: u32) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let w = wide(s);
        let mut rc = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rc, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | flags);
        SelectObject(hdc, old);
    }
}

/// 이 프로그램의 아이콘 — 트레이 · 환경설정 창이 쓴다. 실행 파일에 넣은 것(assets/icon.ico, 리소스 1번)을 읽고,
/// 없으면(리소스 컴파일러 없이 빌드했거나 시험 실행 파일이면) 그려서 만든다. 다 쓰면 DestroyIcon
pub fn app_icon(size: i32) -> HICON {
    unsafe {
        // 번호로 읽을 때는 이름 자리에 번호를 넣는다(MAKEINTRESOURCE). 크기가 딱 맞는 것이 없으면 가까운 것을 늘이거나 줄여 준다
        let icon = LoadImageW(hinstance(), 1 as PCWSTR, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
        if !icon.is_null() {
            return icon as HICON;
        }
    }
    drawn_icon(size)
}

/// 그려서 만드는 아이콘(빨간 동그라미): 실행 파일에 아이콘이 없을 때의 안전망
fn drawn_icon(size: i32) -> HICON {
    unsafe {
        let n = size.clamp(8, 256) as usize;
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = n as i32;
        bi.bmiHeader.biHeight = -(n as i32);
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let screen = GetDC(null_mut());
        let color = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen);
        if color.is_null() || bits.is_null() {
            return LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, n * n);
        let (c, r) = (n as f64 / 2.0, n as f64 * 0.42);
        for (i, p) in px.iter_mut().enumerate() {
            // 가장자리가 매끄럽게: 픽셀을 4x4로 나눠 동그라미 안에 든 만큼을 투명도로
            let inside = (0..16).filter(|k| ((i % n) as f64 + (0.5 + (k % 4) as f64) / 4.0 - c).hypot((i / n) as f64 + (0.5 + (k / 4) as f64) / 4.0 - c) <= r).count() as u32;
            *p = (inside * 255 / 16) << 24 | 0xe2_50_41;
        }
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// 폴더를 고르는 창(탐색기 모양). start에서 시작한다. 취소하면 None.
/// windows-sys에는 COM 인터페이스가 없어서 IFileOpenDialog · IShellItem의 함수 표를 자리 번호로 부른다
pub fn pick_folder(owner: HWND, start: &std::path::Path) -> Option<String> {
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::SHCreateItemFromParsingName;
    type Obj = *mut core::ffi::c_void;
    const FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    const IFILE_OPEN_DIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    const ISHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    const FOS_PICKFOLDERS: u32 = 0x20;
    const FOS_FORCEFILESYSTEM: u32 = 0x40;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
    /// 함수 표의 index번째 함수
    unsafe fn slot<F: Copy>(obj: Obj, index: usize) -> F {
        let table = *(obj as *const *const usize);
        std::mem::transmute_copy::<usize, F>(&*table.add(index))
    }
    unsafe fn release(obj: Obj) {
        let f: unsafe extern "system" fn(Obj) -> u32 = slot(obj, 2);
        f(obj);
    }
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut out = None;
        let mut dlg: Obj = null_mut();
        if CoCreateInstance(&FILE_OPEN_DIALOG, null_mut(), CLSCTX_INPROC_SERVER, &IFILE_OPEN_DIALOG, &mut dlg) >= 0 && !dlg.is_null() {
            // IUnknown 0~2 · IModalWindow::Show 3 · IFileDialog: SetOptions 9 · GetOptions 10 · SetFolder 12 · GetResult 20
            let show: unsafe extern "system" fn(Obj, HWND) -> i32 = slot(dlg, 3);
            let set_options: unsafe extern "system" fn(Obj, u32) -> i32 = slot(dlg, 9);
            let get_options: unsafe extern "system" fn(Obj, *mut u32) -> i32 = slot(dlg, 10);
            let set_folder: unsafe extern "system" fn(Obj, Obj) -> i32 = slot(dlg, 12);
            let get_result: unsafe extern "system" fn(Obj, *mut Obj) -> i32 = slot(dlg, 20);
            let mut opt = 0u32;
            get_options(dlg, &mut opt);
            set_options(dlg, opt | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
            let mut item: Obj = null_mut();
            if SHCreateItemFromParsingName(wide(&start.to_string_lossy()).as_ptr(), null_mut(), &ISHELL_ITEM, &mut item) >= 0 && !item.is_null() {
                set_folder(dlg, item);
                release(item);
            }
            let mut res: Obj = null_mut();
            if show(dlg, owner) >= 0 && get_result(dlg, &mut res) >= 0 && !res.is_null() {
                // IShellItem::GetDisplayName 5
                let name: unsafe extern "system" fn(Obj, u32, *mut *mut u16) -> i32 = slot(res, 5);
                let mut p: *mut u16 = null_mut();
                if name(res, SIGDN_FILESYSPATH, &mut p) >= 0 && !p.is_null() {
                    let len = (0..).take_while(|&i| *p.add(i) != 0).count();
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
                    CoTaskMemFree(p as *const _);
                }
                release(res);
            }
            release(dlg);
        }
        if init >= 0 {
            CoUninitialize();
        }
        out
    }
}

/// lParam에서 마우스 좌표(창 기준, 음수일 수 있다)
pub fn lparam_xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xffff) as i16 as i32, ((l >> 16) & 0xffff) as i16 as i32)
}

pub fn hinstance() -> HINSTANCE {
    unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()) }
}

/// 창 클래스를 한 번 등록한다(이미 있으면 그대로)
pub fn register_class(name: &str, proc: WNDPROC, cursor: PCWSTR, background: HBRUSH) {
    unsafe {
        let n = wide(name);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance(),
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), cursor),
            hbrBackground: background,
            lpszMenuName: null(),
            lpszClassName: n.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}

pub type PCWSTR = *const u16;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dib_is_bottom_up_bgr_padded() {
        // 3x2: 줄 길이 9바이트 → 12바이트로 맞춘다
        let rgb: Vec<u8> = (1..=18).collect();
        let d = dib(&rgb, 3, 2);
        assert_eq!(d.len(), 40 + 12 * 2);
        assert_eq!(&d[..16], &[40, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0]);
        assert_eq!(&d[16..24], &[0, 0, 0, 0, 24, 0, 0, 0]); // 누르지 않음 · 그림 크기
        assert_eq!(&d[40..52], &[12, 11, 10, 15, 14, 13, 18, 17, 16, 0, 0, 0]); // 아래 줄이 먼저, BGR
        assert_eq!(&d[52..64], &[3, 2, 1, 6, 5, 4, 9, 8, 7, 0, 0, 0]);
        // 줄 길이가 4의 배수면 채우지 않는다
        assert_eq!(dib(&[0u8; 4 * 3], 4, 1).len(), 40 + 12);
    }

    /// 흰 바탕(40x40)에 붓(smooth면 GDI+, 아니면 안전망)으로 그린 픽셀을 돌려준다(화면에는 아무것도 그리지 않는다)
    fn drawn(smooth: bool, draw: impl Fn(&Smooth)) -> Vec<u32> {
        unsafe {
            let token = smooth_start();
            assert!(token != 0, "GDI+를 준비하지 못했다");
            let screen = GetDC(null_mut());
            let (mem, bmp) = (CreateCompatibleDC(screen), CreateCompatibleBitmap(screen, 40, 40));
            ReleaseDC(null_mut(), screen);
            let old = SelectObject(mem, bmp);
            fill(mem, &Rect::new(0, 0, 40, 40), rgb(255, 255, 255));
            let brush = if smooth { Smooth::new(mem) } else { Smooth::plain(mem) };
            assert_eq!(brush.g.is_null(), !smooth);
            draw(&brush);
            drop(brush);
            let px = (0..1600).map(|i| GetPixel(mem, i % 40, i / 40)).collect();
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            smooth_stop(token);
            px
        }
    }

    /// 검은 둥근 네모(4,4 32x32 · 모서리 10)
    fn rounded(smooth: bool) -> Vec<u32> {
        drawn(smooth, |brush| brush.round(&Rect::new(4, 4, 32, 32), 10, rgb(0, 0, 0)))
    }

    #[test]
    fn smooth_round_rect() {
        const WHITE: u32 = 0x00ff_ffff;
        let at = |px: &[u32], x: usize, y: usize| px[y * 40 + x];
        let px = rounded(true);
        // 곧은 가장자리는 픽셀에 딱 맞는다(번지지 않는다): 네모는 4~35
        assert_eq!((at(&px, 20, 3), at(&px, 20, 4), at(&px, 20, 35), at(&px, 20, 36)), (WHITE, 0, 0, WHITE));
        assert_eq!((at(&px, 3, 20), at(&px, 4, 20), at(&px, 35, 20), at(&px, 36, 20)), (WHITE, 0, 0, WHITE));
        // 모서리는 깎여 있고(네 곳 모두), 깎인 자리의 가장자리는 회색으로 매끈하다
        for (x, y) in [(4, 4), (35, 4), (4, 35), (35, 35)] {
            assert_eq!(at(&px, x, y), WHITE, "{x},{y}");
        }
        assert_eq!(at(&px, 8, 8), 0);
        assert!(px.iter().any(|&p| p != 0 && p != WHITE), "가장자리가 매끈하지 않다");
        // 네 모서리의 깎인 모양이 반 픽셀쯤 서로 다르다(GDI+가 가장자리를 재는 방식 — 호를 베지어 곡선으로 바꿔 넣어도 같았다).
        // 눈에 띄지 않는 차이라 그대로 둔다: 깎인 가장자리의 회색 픽셀 수만 네 모서리가 비슷한지 본다
        let grays = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| ys.flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|&(x, y)| !matches!(at(&px, x, y), 0 | WHITE)).count();
        let corners = [grays(0..20, 0..20), grays(20..40, 0..20), grays(0..20, 20..40), grays(20..40, 20..40)];
        assert!(corners.iter().all(|&n| (12..=20).contains(&n)), "{corners:?}");
        // GDI+를 쓸 수 없을 때의 안전망: 반듯한 네모(모서리까지 찬다)
        let px = rounded(false);
        assert_eq!((at(&px, 4, 4), at(&px, 35, 35), at(&px, 3, 3), at(&px, 36, 36)), (0, 0, WHITE, WHITE));
        assert!(px.iter().all(|&p| p == 0 || p == WHITE));
    }

    #[test]
    fn shadow_layers_pile_up() {
        // 겹들을 다 쌓으면 strength, 바깥 겹부터 차례로(넓힌 만큼이 큰 것부터), 0인 겹은 없다
        for (spread, strength) in [(12, 28u8), (12, 90), (18, 28), (24, 90), (6, 3), (1, 40)] {
            let layers = shadow_layers(spread, strength);
            assert_eq!(layers.iter().map(|&(_, a)| a as i32).sum::<i32>(), strength as i32, "{spread} {strength}");
            assert!(layers.windows(2).all(|w| w[0].0 > w[1].0) && layers.iter().all(|&(i, a)| (1..=spread).contains(&i) && a > 0), "{layers:?}");
            // 바깥으로 갈수록 천천히 사라진다: 가운데까지 쌓인 것이 전체의 반보다 적다
            let outer: i32 = layers.iter().filter(|&&(i, _)| i > spread / 2 + 1).map(|&(_, a)| a as i32).sum();
            assert!(spread < 4 || outer * 2 < strength as i32, "{spread} {strength} {layers:?}");
        }
        assert!(shadow_layers(12, 0).is_empty());
    }

    #[test]
    fn smooth_shadow() {
        const WHITE: u32 = 0x00ff_ffff;
        let at = |px: &[u32], x: usize, y: usize| px[y * 40 + x] & 0xff;
        // 네모(14,12 12x12)의 그림자: 바깥으로 8, 아래로 2. 네모 자체는 그리지 않는다
        let px = drawn(true, |brush| brush.shadow(&Rect::new(14, 12, 12, 12), 2, 8, 2, 120));
        // 회색뿐이다(검은색을 겹친 것), 먼 곳은 흰색 그대로
        assert!(px.iter().all(|&p| p & 0xff == p >> 8 & 0xff && p & 0xff == p >> 16 & 0xff));
        assert_eq!((px[0], px[39], px[39 * 40]), (WHITE, WHITE, WHITE));
        // 네모에서 멀어질수록 옅다(오른쪽으로 · 아래로)
        let right: Vec<u32> = (26..36).map(|x| at(&px, x, 20)).collect();
        assert!(right.windows(2).all(|w| w[0] <= w[1]) && right[0] < 200 && right[9] == 255, "{right:?}");
        let down: Vec<u32> = (24..38).map(|y| at(&px, 20, y)).collect();
        assert!(down.windows(2).all(|w| w[0] <= w[1]) && down[0] < 200 && down[13] == 255, "{down:?}");
        // 아래로 내렸으므로 아래쪽이 위쪽보다 진하다(가장자리에서 같은 거리 5)
        assert!(at(&px, 20, 28) < at(&px, 20, 7), "{} {}", at(&px, 20, 28), at(&px, 20, 7));
        // GDI+를 쓸 수 없으면 그리지 않는다
        let px = drawn(false, |brush| brush.shadow(&Rect::new(14, 12, 12, 12), 2, 8, 2, 120));
        assert!(px.iter().all(|&p| p == WHITE));
    }

    #[test]
    fn reads_app_mode() {
        // Windows 10 1809부터 있는 값이다. 값이 무엇이든 읽히기만 하면 된다(없는 PC에서는 None — 그때는 어둡게 그린다)
        let _ = apps_light();
        let _ = animations();
    }
}
