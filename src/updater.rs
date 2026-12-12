use crate::logger;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_UPDATE_AVAILABLE: u32 = WM_APP + 25;
pub const RELEASES_URL: &str = "https://github.com/Airbench/AirNotch/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

pub struct UpdateChecker {
    available: Arc<Mutex<Option<UpdateInfo>>>,
}

impl UpdateChecker {
    /// Spawns a silent background thread that checks GitHub Releases 8 seconds after startup
    /// and every 12 hours thereafter. Never blocks startup or throws UI popups on failure.
    pub fn start(hwnd: HWND) -> Self {
        let available: Arc<Mutex<Option<UpdateInfo>>> = Arc::new(Mutex::new(None));
        let store = Arc::clone(&available);
        let hwnd_raw = hwnd.0 as isize;

        let _ = thread::Builder::new()
            .name("update-checker".to_string())
            .spawn(move || {
                thread::sleep(Duration::from_secs(8));
                loop {
                    if let Some(info) = check_latest_release() {
                        let is_new = store
                            .lock()
                            .ok()
                            .map(|g| g.as_ref().map(|u| u.version.as_str()) != Some(info.version.as_str()))
                            .unwrap_or(false);
                        if is_new {
                            logger::info(
                                "updater",
                                format!("Yeni AirNotch sürümü mevcut: {} ({})", info.version, info.url),
                            );
                            if let Ok(mut g) = store.lock() {
                                *g = Some(info);
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_UPDATE_AVAILABLE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                    thread::sleep(Duration::from_secs(12 * 60 * 60));
                }
            });

        Self { available }
    }

    pub fn latest_available(&self) -> Option<UpdateInfo> {
        self.available.lock().ok().and_then(|g| g.clone())
    }
}

pub fn open_releases_page(url: Option<&str>) {
    let target = url.unwrap_or(RELEASES_URL);
    let _ = std::process::Command::new("explorer.exe").arg(target).spawn();
}

fn check_latest_release() -> Option<UpdateInfo> {
    let body = https_get_json("api.github.com", "/repos/Airbench/AirNotch/releases/latest")?;
    let tag = extract_json_string(&body, "tag_name")?;
    let current = env!("CARGO_PKG_VERSION");
    if is_newer_version(&tag, current) {
        let url = extract_json_string(&body, "html_url").unwrap_or_else(|| RELEASES_URL.to_string());
        Some(UpdateInfo { version: tag, url })
    } else {
        None
    }
}

pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":", key);
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn https_get_json(host: &str, path: &str) -> Option<String> {
    unsafe {
        let agent: Vec<u16> = format!("AirNotch/{}\0", env!("CARGO_PKG_VERSION"))
            .encode_utf16()
            .collect();
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let verb_w: Vec<u16> = "GET\0".encode_utf16().collect();

        let h_session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(h_session, 4000, 4000, 4000, 5000);

        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), 443, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let h_request = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let headers: Vec<u16> = "Accept: application/vnd.github+json\r\n"
            .encode_utf16()
            .collect();
        let mut body = Vec::new();
        let ok = WinHttpSendRequest(h_request, Some(&headers), None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();

        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let to_read = avail.min(8192) as usize;
                let mut chunk = vec![0u8; to_read];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request,
                    chunk.as_mut_ptr() as *mut _,
                    to_read as u32,
                    &mut read,
                )
                .is_err()
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > 64 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if ok && !body.is_empty() {
            String::from_utf8(body).ok()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v1.2.1", "1.2.0"));
        assert!(is_newer_version("v2.0.0", "1.9.9"));
        assert!(!is_newer_version("v1.2.0", "1.2.0"));
        assert!(!is_newer_version("v1.1.1", "1.2.0"));
        assert!(!is_newer_version("invalid", "1.2.0"));
    }

    #[test]
    fn json_string_extraction_works() {
        let sample = r#"{"tag_name": "v1.2.1", "html_url": "https://github.com/Airbench/AirNotch/releases/tag/v1.2.1"}"#;
        assert_eq!(extract_json_string(sample, "tag_name").as_deref(), Some("v1.2.1"));
        assert_eq!(
            extract_json_string(sample, "html_url").as_deref(),
            Some("https://github.com/Airbench/AirNotch/releases/tag/v1.2.1")
        );
    }
}
