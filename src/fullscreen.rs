use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetClipCursor, GetCursorInfo, GetForegroundWindow, GetSystemMetrics,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, CURSORINFO,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenState {
    None,
    Maximized,
    TrueFullscreenOrGame,
}

/// Returns `true` when an active 3D/FPS game has either hidden the Windows cursor
/// (`CURSORINFO.flags == 0`) or clipped/trapped the cursor inside a sub-region of the screen.
pub fn is_cursor_captured_by_game() -> bool {
    unsafe {
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if GetCursorInfo(&mut ci).is_ok() && ci.flags.0 == 0 {
            return true;
        }

        let mut clip = RECT::default();
        if GetClipCursor(&mut clip).is_ok() {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if vw > 0 && vh > 0 {
                let inset_l = clip.left - vx;
                let inset_t = clip.top - vy;
                let inset_r = (vx + vw) - clip.right;
                let inset_b = (vy + vh) - clip.bottom;
                if inset_l >= 16 || inset_t >= 16 || inset_r >= 16 || inset_b >= 16 {
                    return true;
                }
            }
        }
    }
    false
}

/// Classifies the foreground window on AirNotch's monitor into:
/// - `TrueFullscreenOrGame`: Exclusive D3D fullscreen (`QUNS_RUNNING_D3D_FULL_SCREEN`),
///   borderless fullscreen covering the entire monitor including taskbar (`rcMonitor`),
///   `QUNS_BUSY` fullscreen apps, or games actively hiding/trapping the cursor.
/// - `Maximized`: Normal maximized desktop applications filling `rcWork`.
/// - `None`: Desktop or normal floating windows.
pub fn fullscreen_state(island_hwnd: HWND) -> FullscreenState {
    unsafe {
        let quns = SHQueryUserNotificationState().ok();
        if quns == Some(QUNS_RUNNING_D3D_FULL_SCREEN) {
            return FullscreenState::TrueFullscreenOrGame;
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return FullscreenState::None;
        }

        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid == GetCurrentProcessId() {
            return FullscreenState::None;
        }

        let island_mon = MonitorFromWindow(island_hwnd, MONITOR_DEFAULTTONEAREST);
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        if fg_mon.0.is_null() || fg_mon != island_mon {
            return FullscreenState::None;
        }

        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf) as usize;
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len]);
            if IGNORED_SHELL_CLASSES.contains(&class_name.as_str()) {
                return FullscreenState::None;
            }
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return if IsZoomed(fg).as_bool() {
                FullscreenState::Maximized
            } else {
                FullscreenState::None
            };
        }

        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(island_mon, &mut mon_info).as_bool() {
            return if IsZoomed(fg).as_bool() {
                FullscreenState::Maximized
            } else {
                FullscreenState::None
            };
        }

        let m = mon_info.rcMonitor;
        let w = mon_info.rcWork;

        // Borderless fullscreen or F11 covering entire monitor (including taskbar)
        let covers_monitor = win_rect.left <= m.left + 4
            && win_rect.top <= m.top + 4
            && win_rect.right >= m.right - 4
            && win_rect.bottom >= m.bottom - 4;

        // Frameless / maximized apps filling the work area
        let covers_work_area = IsZoomed(fg).as_bool()
            || (win_rect.left <= w.left + 8
                && win_rect.top <= w.top + 8
                && win_rect.right >= w.right - 8
                && win_rect.bottom >= w.bottom - 8);

        if covers_monitor
            || (quns == Some(QUNS_BUSY) && covers_work_area)
            || (covers_work_area && is_cursor_captured_by_game())
        {
            return FullscreenState::TrueFullscreenOrGame;
        }

        if covers_work_area {
            FullscreenState::Maximized
        } else {
            FullscreenState::None
        }
    }
}

/// Returns true when ANY foreground window on the island's monitor is maximized,
/// fills the screen/work area, or runs in fullscreen (games / F11 / fullscreen video).
pub fn is_fullscreen_active(island_hwnd: HWND) -> bool {
    fullscreen_state(island_hwnd) != FullscreenState::None
}
