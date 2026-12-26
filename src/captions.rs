//! Zero-model-size Windows 11 Live Captions bridge via UI Automation (`IUIAutomation`).
//!
//! Reads the live on-device speech transcription produced by Windows 11's built-in
//! `LiveCaptions.exe` (`LiveCaptionsDesktopWindow` -> `CaptionsTextBlock`) and
//! mirrors the latest line cleanly beneath the AirNotch pill. Sleeps at 0% CPU when disabled.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use windows::core::{w, BSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_ControlTypePropertyId, UIA_TextControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_APP, WM_CLOSE,
};

pub const WM_APP_CAPTIONS_UPDATE: u32 = WM_APP + 35;

fn live_captions_exe_path() -> PathBuf {
    crate::winutil::system32_exe("LiveCaptions.exe")
}

/// Verifies that `hwnd` is genuinely owned by Windows' built-in `System32\LiveCaptions.exe`.
fn is_genuine_live_captions_window(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(hproc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            hproc,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(hproc);
        if !ok || len == 0 {
            return false;
        }
        let actual = String::from_utf16_lossy(&buf[..len as usize]);
        let expected = live_captions_exe_path().to_string_lossy().into_owned();
        actual.eq_ignore_ascii_case(&expected)
    }
}

/// Returns `true` on Windows 11 (22H2+) where `LiveCaptions.exe` is installed.
pub fn is_supported() -> bool {
    live_captions_exe_path().exists()
}

struct Shared {
    enabled: AtomicBool,
    text: Mutex<String>,
    wake_lock: Mutex<()>,
    wake_cv: Condvar,
}

pub struct CaptionsController {
    shared: Arc<Shared>,
}

impl CaptionsController {
    pub fn start(hwnd: HWND) -> Self {
        let shared = Arc::new(Shared {
            enabled: AtomicBool::new(false),
            text: Mutex::new(String::new()),
            wake_lock: Mutex::new(()),
            wake_cv: Condvar::new(),
        });

        let hwnd_raw = hwnd.0 as usize;
        let bg = Arc::clone(&shared);
        let _ = thread::Builder::new()
            .name("live-captions-bridge".to_string())
            .spawn(move || poll_loop(hwnd_raw, bg));

        Self { shared }
    }

    pub fn is_enabled(&self) -> bool {
        self.shared.enabled.load(Ordering::Acquire)
    }

    /// Toggle Windows 11 Live Captions bridge. Returns `false` if unsupported (e.g. Windows 10).
    pub fn set_enabled(&self, on: bool) -> bool {
        if on && !is_supported() {
            return false;
        }
        self.shared.enabled.store(on, Ordering::Release);
        if on {
            let existing = unsafe { FindWindowW(w!("LiveCaptionsDesktopWindow"), None) }.ok();
            if existing.is_none() {
                let _ = Command::new(live_captions_exe_path()).spawn();
            }
            let _g = self.shared.wake_lock.lock();
            self.shared.wake_cv.notify_one();
        } else {
            if let Ok(mut g) = self.shared.text.lock() {
                g.clear();
            }
            if let Ok(lc_hwnd) = unsafe { FindWindowW(w!("LiveCaptionsDesktopWindow"), None) } {
                if is_genuine_live_captions_window(lc_hwnd) {
                    unsafe {
                        let _ = PostMessageW(lc_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
        true
    }

    pub fn latest_text(&self) -> Option<String> {
        if !self.is_enabled() {
            return None;
        }
        self.shared.text.lock().ok().and_then(|g| {
            let t = g.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        })
    }
}

fn extract_tail_line(full: &str) -> String {
    // Bound input tail before splitting so huge UIA buffers cannot allocate excessively
    let bounded = if full.len() > 8192 {
        let mut start = full.len() - 8192;
        while start < full.len() && !full.is_char_boundary(start) {
            start += 1;
        }
        &full[start..]
    } else {
        full
    };
    let Some(last_raw) = bounded.lines().rev().map(str::trim).find(|l| !l.is_empty()) else {
        return String::new();
    };
    let clean = crate::winutil::strip_ansi_and_controls(last_raw, false);
    let trimmed = clean.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 86 {
        let tail: String = chars[chars.len() - 84..].iter().collect();
        format!("…{tail}")
    } else {
        trimmed.to_string()
    }
}

fn read_captions_text(uia: &IUIAutomation, lc_hwnd: HWND) -> Option<String> {
    unsafe {
        let root = uia.ElementFromHandle(lc_hwnd).ok()?;
        let cond_id = uia
            .CreatePropertyCondition(
                UIA_AutomationIdPropertyId,
                &VARIANT::from(BSTR::from("CaptionsTextBlock")),
            )
            .ok()?;
        if let Ok(elem) = root.FindFirst(TreeScope_Descendants, &cond_id) {
            if let Ok(name) = elem.CurrentName() {
                let s = name.to_string();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
        // Fallback: first Text control inside LiveCaptionsDesktopWindow
        let cond_txt = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TextControlTypeId.0),
            )
            .ok()?;
        if let Ok(elem) = root.FindFirst(TreeScope_Descendants, &cond_txt) {
            if let Ok(name) = elem.CurrentName() {
                let s = name.to_string();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn poll_loop(hwnd_raw: usize, shared: Arc<Shared>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };

    let mut last_sent = String::new();
    loop {
        if !shared.enabled.load(Ordering::Acquire) {
            last_sent.clear();
            if let Ok(mut g) = shared.wake_lock.lock() {
                while !shared.enabled.load(Ordering::Acquire) {
                    g = match shared.wake_cv.wait(g) {
                        Ok(guard) => guard,
                        Err(e) => e.into_inner(),
                    };
                }
            }
            thread::sleep(Duration::from_millis(450));
            continue;
        }

        if let Some(ref auto) = uia {
            if let Ok(lc_hwnd) = unsafe { FindWindowW(w!("LiveCaptionsDesktopWindow"), None) } {
                if is_genuine_live_captions_window(lc_hwnd) {
                    if let Some(full) = read_captions_text(auto, lc_hwnd) {
                        let snippet = extract_tail_line(&full);
                        if snippet != last_sent {
                            last_sent = snippet.clone();
                            if let Ok(mut g) = shared.text.lock() {
                                *g = snippet;
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_CAPTIONS_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(220));
    }

    #[allow(unreachable_code)]
    unsafe {
        CoUninitialize();
    }
}
