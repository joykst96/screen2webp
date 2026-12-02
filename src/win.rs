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
    unsafe { CreateFontW(-(pt * scale * 96.0 / 72.0).round() as i32, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Malgun Gothic").as_ptr()) }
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
}
