use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW,
    RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, IDI_APPLICATION, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_CLOSE,
};

pub const WM_APP_TRAY: u32 = WM_APP + 2;
pub const CMD_TOGGLE_FULLSCREEN_HIDE: usize = 1001;
pub const CMD_TOGGLE_AUTOSTART: usize = 1002;
pub const CMD_OPEN_LIVE_LOG: usize = 1004;
pub const CMD_OPEN_LOG_DIR: usize = 1005;
pub const CMD_CLEAR_LOG: usize = 1006;
pub const CMD_EXIT: usize = 1003;

pub struct TrayIcon {
    hwnd: HWND,
    pub taskbar_created_msg: u32,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let tray = Self {
            hwnd,
            taskbar_created_msg,
        };
        tray.add();
        tray
    }

    pub fn add(&self) {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let hicon = LoadIconW(hinst, PCWSTR(1 as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default();

            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_APP_TRAY,
                hIcon: hicon,
                ..Default::default()
            };

            let tip = "AirNotch";
            for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
                *dst = src;
            }

            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    pub fn show_context_menu_for(hwnd: HWND, auto_hide_fs: bool, autostart: bool) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };

            let fs_flags = MF_STRING | if auto_hide_fs { MF_CHECKED } else { MF_UNCHECKED };
            let start_flags = MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED };

            let _ = AppendMenuW(
                menu,
                fs_flags,
                CMD_TOGGLE_FULLSCREEN_HIDE,
                w!("Tam Ekranda Gizle"),
            );
            let _ = AppendMenuW(
                menu,
                start_flags,
                CMD_TOGGLE_AUTOSTART,
                w!("Windows ile Başlat"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_LIVE_LOG, w!("Canlı Logları Aç"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_LOG_DIR, w!("Log Klasörünü Aç"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CLEAR_LOG, w!("Logu Temizle"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Çıkış"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_APP + 99, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }

    pub fn remove(&self) {
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    pub fn request_exit(hwnd: HWND) {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}
