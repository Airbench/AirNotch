use crate::clipboard;
use crate::logger;
use std::cell::RefCell;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC, InvalidateRect,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, ShowWindow, TranslateMessage, IDC_CROSS, MSG, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

pub const WM_APP_SNIP_DONE: u32 = WM_APP + 31;

static SNIP_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_SNIP_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn take_last_snip_path() -> Option<PathBuf> {
    LAST_SNIP_PATH.lock().ok().and_then(|mut g| g.take())
}

struct SnipState {
    w: i32,
    h: i32,
    orig_dc: HDC,
    orig_bmp: HBITMAP,
    orig_old: HGDIOBJ,
    orig_pixels: *mut u8,
    dim_dc: HDC,
    dim_bmp: HBITMAP,
    dim_old: HGDIOBJ,
    buf_dc: HDC,
    buf_bmp: HBITMAP,
    buf_old: HGDIOBJ,
    dragging: bool,
    start_x: i32,
    start_y: i32,
    cur_x: i32,
    cur_y: i32,
    captured_path: Option<PathBuf>,
}

thread_local! {
    static SNIP_STATE: RefCell<Option<SnipState>> = const { RefCell::new(None) };
}

/// Starts a native fullscreen region screenshot overlay on a background thread.
/// Automatically hides `owner_hwnd` during capture, copies the cropped region to the
/// Windows clipboard (`CF_DIB`), saves a lossless PNG to `%TEMP%\AirNotch`, and notifies
/// `owner_hwnd` via `WM_APP_SNIP_DONE`.
pub fn start_region_snip(owner_hwnd: HWND) {
    if SNIP_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let owner_raw = owner_hwnd.0 as usize;
    std::thread::spawn(move || {
        let owner = HWND(owner_raw as *mut _);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = ShowWindow(owner, SW_HIDE);
        }
        // Let DWM finish hiding the notch before grabbing the desktop
        std::thread::sleep(std::time::Duration::from_millis(110));

        let saved = run_snip_overlay();
        let captured = saved.is_some();
        if let Some(p) = saved {
            if let Ok(mut g) = LAST_SNIP_PATH.lock() {
                *g = Some(p);
            }
        }

        unsafe {
            let _ = ShowWindow(owner, SW_SHOWNOACTIVATE);
            let _ = PostMessageW(
                owner,
                WM_APP_SNIP_DONE,
                WPARAM(if captured { 1 } else { 0 }),
                LPARAM(0),
            );
            CoUninitialize();
        }
        SNIP_ACTIVE.store(false, Ordering::SeqCst);
    });
}

fn run_snip_overlay() -> Option<PathBuf> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return None;
        }

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }

        // Capture full virtual desktop into a top-down 32-bit DIB section
        let orig_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut orig_bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(orig_bmp) = CreateDIBSection(orig_dc, &bmi, DIB_RGB_COLORS, &mut orig_bits, None, 0)
        else {
            let _ = DeleteDC(orig_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };
        let orig_old = SelectObject(orig_dc, orig_bmp);
        let _ = BitBlt(orig_dc, 0, 0, vw, vh, screen_dc, vx, vy, SRCCOPY);

        // Create a pre-dimmed (~52% brightness) copy for zero-flicker dimmed backdrop
        let dim_dc = CreateCompatibleDC(screen_dc);
        let mut dim_bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(dim_bmp) = CreateDIBSection(dim_dc, &bmi, DIB_RGB_COLORS, &mut dim_bits, None, 0)
        else {
            SelectObject(orig_dc, orig_old);
            let _ = DeleteObject(orig_bmp);
            let _ = DeleteDC(orig_dc);
            let _ = DeleteDC(dim_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };
        let dim_old = SelectObject(dim_dc, dim_bmp);
        let total_bytes = (vw as usize) * (vh as usize) * 4;
        if !orig_bits.is_null() && !dim_bits.is_null() {
            let src = std::slice::from_raw_parts(orig_bits as *const u8, total_bytes);
            let dst = std::slice::from_raw_parts_mut(dim_bits as *mut u8, total_bytes);
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d[0] = ((s[0] as u16 * 132) >> 8) as u8;
                d[1] = ((s[1] as u16 * 132) >> 8) as u8;
                d[2] = ((s[2] as u16 * 132) >> 8) as u8;
                d[3] = 255;
            }
        }

        // Offscreen double-buffer for tear-free WM_PAINT
        let buf_dc = CreateCompatibleDC(screen_dc);
        let buf_bmp = CreateCompatibleBitmap(screen_dc, vw, vh);
        if buf_bmp.is_invalid() {
            SelectObject(dim_dc, dim_old);
            let _ = DeleteObject(dim_bmp);
            let _ = DeleteDC(dim_dc);
            SelectObject(orig_dc, orig_old);
            let _ = DeleteObject(orig_bmp);
            let _ = DeleteDC(orig_dc);
            let _ = DeleteDC(buf_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let buf_old = SelectObject(buf_dc, buf_bmp);
        let _ = ReleaseDC(None, screen_dc);

        SNIP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(SnipState {
                w: vw,
                h: vh,
                orig_dc,
                orig_bmp,
                orig_old,
                orig_pixels: orig_bits as *mut u8,
                dim_dc,
                dim_bmp,
                dim_old,
                buf_dc,
                buf_bmp,
                buf_old,
                dragging: false,
                start_x: 0,
                start_y: 0,
                cur_x: 0,
                cur_y: 0,
                captured_path: None,
            });
        });

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class_name = w!("AirNotchSnipOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(snip_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("AirNotch Snip"),
            WS_POPUP | WS_VISIBLE,
            vx,
            vy,
            vw,
            vh,
            None,
            None,
            hinst,
            None,
        );

        if let Ok(hwnd) = hwnd {
            let _ = SetForegroundWindow(hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // Cleanup GDI resources (restore stock bitmaps BEFORE DeleteObject so GDI actually frees them!)
        SNIP_STATE.with(|cell| {
            let st = cell.borrow_mut().take();
            if let Some(s) = st {
                SelectObject(s.buf_dc, s.buf_old);
                let _ = DeleteObject(s.buf_bmp);
                let _ = DeleteDC(s.buf_dc);
                SelectObject(s.dim_dc, s.dim_old);
                let _ = DeleteObject(s.dim_bmp);
                let _ = DeleteDC(s.dim_dc);
                SelectObject(s.orig_dc, s.orig_old);
                let _ = DeleteObject(s.orig_bmp);
                let _ = DeleteDC(s.orig_dc);
                s.captured_path
            } else {
                None
            }
        })
    }
}

unsafe fn crop_and_save(s: &SnipState, x1: i32, y1: i32, x2: i32, y2: i32) -> Option<PathBuf> {
    let rx = x1.min(x2).clamp(0, s.w);
    let ry = y1.min(y2).clamp(0, s.h);
    let rw = (x1.max(x2).clamp(0, s.w) - rx).max(0);
    let rh = (y1.max(y2).clamp(0, s.h) - ry).max(0);
    if rw < 8 || rh < 8 || s.orig_pixels.is_null() {
        return None;
    }

    // Build a standard bottom-up 32-bit DIB (CF_DIB compatible with all Windows apps)
    let hdr = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: rw,
        biHeight: rh, // bottom-up
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: (rw * rh * 4) as u32,
        ..Default::default()
    };
    let hdr_bytes = std::slice::from_raw_parts(
        &hdr as *const BITMAPINFOHEADER as *const u8,
        size_of::<BITMAPINFOHEADER>(),
    );
    let mut dib = Vec::with_capacity(hdr_bytes.len() + (rw * rh * 4) as usize);
    dib.extend_from_slice(hdr_bytes);

    let full_stride = (s.w as usize) * 4;
    let src_all = std::slice::from_raw_parts(s.orig_pixels, full_stride * (s.h as usize));
    for row in (0..rh as usize).rev() {
        let src_y = ry as usize + row;
        let off = src_y * full_stride + (rx as usize) * 4;
        let slice = &src_all[off..off + (rw as usize) * 4];
        for px in slice.chunks_exact(4) {
            dib.push(px[0]);
            dib.push(px[1]);
            dib.push(px[2]);
            dib.push(255);
        }
    }

    // 1. Copy cropped screenshot directly to Windows Clipboard (CF_DIB)
    let _ = clipboard::set_clipboard_dib(&dib);

    // 2. Save lossless PNG into %TEMP%\AirNotch\Snip_YYYYMMDD_HHMMSS.png for File Shelf
    let dir = std::env::temp_dir().join("AirNotch");
    let _ = std::fs::create_dir_all(&dir);
    let st = GetLocalTime();
    let stamp = format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let png_path = dir.join(format!("Snip_{stamp}.png"));
    if clipboard::save_dib_as_png(&dib, &png_path) {
        logger::info("snip", format!("Ekran görüntüsü kaydedildi: {}", png_path.display()));
        Some(png_path)
    } else {
        None
    }
}

unsafe extern "system" fn snip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN => {
            if wparam.0 as u32 == 0x1B {
                // ESC cancels
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = ReleaseCapture();
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            SNIP_STATE.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    s.dragging = true;
                    s.start_x = x;
                    s.start_y = y;
                    s.cur_x = x;
                    s.cur_y = y;
                }
            });
            SetCapture(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut redraw = false;
            SNIP_STATE.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    if s.dragging {
                        s.cur_x = x;
                        s.cur_y = y;
                        redraw = true;
                    }
                }
            });
            if redraw {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let _ = ReleaseCapture();
            SNIP_STATE.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    if s.dragging {
                        s.dragging = false;
                        s.cur_x = x;
                        s.cur_y = y;
                        s.captured_path = crop_and_save(s, s.start_x, s.start_y, s.cur_x, s.cur_y);
                    }
                }
            });
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SNIP_STATE.with(|cell| {
                if let Some(s) = cell.borrow().as_ref() {
                    // 1. Copy dimmed desktop to backbuffer
                    let _ = BitBlt(s.buf_dc, 0, 0, s.w, s.h, s.dim_dc, 0, 0, SRCCOPY);

                    // 2. If dragging, reveal crisp original desktop inside selection + draw frame & size badge
                    if s.dragging {
                        let rx = s.start_x.min(s.cur_x).clamp(0, s.w);
                        let ry = s.start_y.min(s.cur_y).clamp(0, s.h);
                        let rw = (s.start_x.max(s.cur_x).clamp(0, s.w) - rx).max(0);
                        let rh = (s.start_y.max(s.cur_y).clamp(0, s.h) - ry).max(0);
                        if rw > 0 && rh > 0 {
                            let _ = BitBlt(s.buf_dc, rx, ry, rw, rh, s.orig_dc, rx, ry, SRCCOPY);

                            // Draw bright 2px selection frame
                            let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FA_A560)); // #60A5FA (BGR)
                            let old_pen = SelectObject(s.buf_dc, pen);
                            let null_brush = windows::Win32::Graphics::Gdi::GetStockObject(
                                windows::Win32::Graphics::Gdi::NULL_BRUSH,
                            );
                            let old_brush = SelectObject(s.buf_dc, null_brush);
                            let _ = windows::Win32::Graphics::Gdi::Rectangle(
                                s.buf_dc,
                                rx,
                                ry,
                                rx + rw,
                                ry + rh,
                            );
                            SelectObject(s.buf_dc, old_brush);
                            SelectObject(s.buf_dc, old_pen);
                            let _ = DeleteObject(pen);

                            // Draw live dimension badge (e.g. "640 × 360")
                            let badge = format!(" {} × {} ", rw, rh);
                            let badge_w: Vec<u16> = badge.encode_utf16().collect();
                            let bx = rx;
                            let by = if ry >= 26 { ry - 24 } else { ry + 6 };
                            let badge_rect = RECT {
                                left: bx,
                                top: by,
                                right: bx + (badge.len() as i32 * 8 + 10),
                                bottom: by + 20,
                            };
                            let bg_brush = CreateSolidBrush(COLORREF(0x001E_1914));
                            FillRect(s.buf_dc, &badge_rect, bg_brush);
                            let _ = DeleteObject(bg_brush);
                            SetBkMode(s.buf_dc, TRANSPARENT);
                            SetTextColor(s.buf_dc, COLORREF(0x00FF_FFFF));
                            let _ = TextOutW(s.buf_dc, bx + 4, by + 2, &badge_w);
                        }
                    }

                    // 3. Present backbuffer in a single BitBlt
                    let _ = BitBlt(hdc, 0, 0, s.w, s.h, s.buf_dc, 0, 0, SRCCOPY);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
