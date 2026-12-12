use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed,
};

const IGNORED_SHELL_CLASSES: [&str; 7] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "Shell_InputSwitchTopLevelWindow",
    "XamlExplorerHostIslandWindow",
];

/// Returns true when ANY foreground window on the island's monitor is maximized,
/// fills the screen/work area, or runs in fullscreen (games / F11 / fullscreen video).
/// Desktop and normal non-maximized windows always return false.
pub fn is_fullscreen_active(island_hwnd: HWND) -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid == GetCurrentProcessId() {
            return false;
        }

        let island_mon = MonitorFromWindow(island_hwnd, MONITOR_DEFAULTTONEAREST);
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        if fg_mon.0.is_null() || fg_mon != island_mon {
            return false;
        }

        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf) as usize;
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len]);
            if IGNORED_SHELL_CLASSES.contains(&class_name.as_str()) {
                return false;
            }
        }

        // Any maximized application window hides the island (hover top-center to peek)
        if IsZoomed(fg).as_bool() {
            return true;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return false;
        }

        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(island_mon, &mut mon_info).as_bool() {
            return false;
        }

        let m = mon_info.rcMonitor;
        let w = mon_info.rcWork;

        // Borderless fullscreen or F11 covering entire monitor
        let covers_monitor = win_rect.left <= m.left + 4
            && win_rect.top <= m.top + 4
            && win_rect.right >= m.right - 4
            && win_rect.bottom >= m.bottom - 4;

        // Frameless / custom-sized apps filling the entire work area without WS_MAXIMIZE
        let covers_work_area = win_rect.left <= w.left + 8
            && win_rect.top <= w.top + 8
            && win_rect.right >= w.right - 8
            && win_rect.bottom >= w.bottom - 8;

        covers_monitor || covers_work_area
    }
}
