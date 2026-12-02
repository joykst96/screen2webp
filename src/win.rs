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
    unsafe { CreateFontW(-(pt * scale * 96.0 / 72.0).round() as i32, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Malgun Gothic").as_ptr()) }
}

/// 글자의 크기(픽셀)
pub fn text_size(hdc: HDC, font: HFONT, s: &str) -> (i32, i32) {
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

/// 사각형 안에 글자를 그린다(세로 가운데). center면 가로도 가운데
pub fn draw_text(hdc: HDC, font: HFONT, s: &str, r: &Rect, color: COLORREF, center: bool) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let w = wide(s);
        let mut rc = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rc, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | if center { DT_CENTER } else { DT_LEFT });
        SelectObject(hdc, old);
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
}
