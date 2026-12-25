use crate::logger;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_UPDATE_AVAILABLE: u32 = WM_APP + 25;
pub const WM_APP_UPDATE_STATUS: u32 = WM_APP + 32;
pub const UPDATE_RESTART_WPARAM: usize = 99;
pub const RELEASES_URL: &str = "https://github.com/Airbench/AirNotch/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading,
    Failed(String),
}

pub struct UpdateChecker {
    hwnd_raw: isize,
    available: Arc<Mutex<Option<UpdateInfo>>>,
    status: Arc<Mutex<UpdateStatus>>,
}

impl UpdateChecker {
    /// Cleans up any `.old` executable left over from a previous 1-click self-update,
    /// then spawns a silent background thread that checks GitHub Releases 8s after startup
    /// and every 12 hours thereafter.
    pub fn start(hwnd: HWND) -> Self {
        cleanup_old_exe();

        let available: Arc<Mutex<Option<UpdateInfo>>> = Arc::new(Mutex::new(None));
        let status: Arc<Mutex<UpdateStatus>> = Arc::new(Mutex::new(UpdateStatus::Idle));
        let store = Arc::clone(&available);
        let st_store = Arc::clone(&status);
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
                                *g = Some(info.clone());
                            }
                            if let Ok(mut st) = st_store.lock() {
                                *st = UpdateStatus::Available(info);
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

        Self {
            hwnd_raw,
            available,
            status,
        }
    }

    pub fn latest_available(&self) -> Option<UpdateInfo> {
        self.available.lock().ok().and_then(|g| g.clone())
    }

    pub fn status(&self) -> UpdateStatus {
        self.status
            .lock()
            .ok()
            .map(|g| g.clone())
            .unwrap_or(UpdateStatus::Idle)
    }

    /// Triggers an immediate manual update check in the background.
    pub fn check_now(&self) {
        if matches!(self.status(), UpdateStatus::Checking | UpdateStatus::Downloading) {
            return;
        }
        if let Ok(mut st) = self.status.lock() {
            *st = UpdateStatus::Checking;
        }
        let store = Arc::clone(&self.available);
        let st_store = Arc::clone(&self.status);
        let hwnd_raw = self.hwnd_raw;

        let _ = thread::Builder::new()
            .name("update-check-manual".to_string())
            .spawn(move || {
                match check_latest_release_result() {
                    Ok(Some(info)) => {
                        if let Ok(mut g) = store.lock() {
                            *g = Some(info.clone());
                        }
                        if let Ok(mut st) = st_store.lock() {
                            *st = UpdateStatus::Available(info);
                        }
                    }
                    Ok(None) => {
                        if let Ok(mut st) = st_store.lock() {
                            *st = UpdateStatus::UpToDate;
                        }
                    }
                    Err(e) => {
                        if let Ok(mut st) = st_store.lock() {
                            *st = UpdateStatus::Failed(e);
                        }
                    }
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_UPDATE_STATUS,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    /// Downloads the latest `airnotch-windows-x64.exe` and `SHA256SUMS.txt`, verifies SHA-256,
    /// swaps the running executable safely, spawns the new instance (`--updated`), and signals
    /// the main window (`UPDATE_RESTART_WPARAM`) to exit cleanly.
    pub fn download_and_install(&self) {
        if matches!(self.status(), UpdateStatus::Downloading) {
            return;
        }
        let Some(info) = self.latest_available() else {
            self.check_now();
            return;
        };
        if let Ok(mut st) = self.status.lock() {
            *st = UpdateStatus::Downloading;
        }
        let st_store = Arc::clone(&self.status);
        let hwnd_raw = self.hwnd_raw;

        let _ = thread::Builder::new()
            .name("update-installer".to_string())
            .spawn(move || {
                match perform_self_update(&info.version) {
                    Ok(()) => {
                        logger::info("updater", format!("Güncelleme kuruldu ({}), yeniden başlatılıyor...", info.version));
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_UPDATE_STATUS,
                                WPARAM(UPDATE_RESTART_WPARAM),
                                LPARAM(0),
                            );
                        }
                    }
                    Err(err) => {
                        logger::warn("updater", format!("Otomatik güncelleme başarısız: {err}"));
                        if let Ok(mut st) = st_store.lock() {
                            *st = UpdateStatus::Failed(err);
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_UPDATE_STATUS,
                                WPARAM(1),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });
    }
}

/// Strict allowlist for release URLs opened in the user's browser.
pub fn is_trusted_release_url(url: &str) -> bool {
    url.starts_with("https://github.com/Airbench/AirNotch/")
        && !url.contains("..")
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Strict tag format validation (`vX.Y.Z`) to block URL path traversal / injection.
pub fn is_valid_release_tag(tag: &str) -> bool {
    let Some(rest) = tag.strip_prefix('v') else {
        return false;
    };
    let parts: Vec<&str> = rest.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn constant_time_eq_ascii_ci(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

pub fn open_releases_page(url: Option<&str>) {
    let target = url
        .filter(|u| is_trusted_release_url(u))
        .unwrap_or(RELEASES_URL);
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let h_url = HSTRING::from(target);
    unsafe {
        ShellExecuteW(None, w!("open"), &h_url, None, None, SW_SHOWNORMAL);
    }
}

fn cleanup_old_exe() {
    if let Ok(cur) = std::env::current_exe() {
        let old = old_exe_path(&cur);
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
}

fn old_exe_path(cur: &std::path::Path) -> PathBuf {
    let mut s = cur.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

fn new_exe_path(cur: &std::path::Path) -> PathBuf {
    let mut s = cur.as_os_str().to_os_string();
    s.push(".new");
    PathBuf::from(s)
}

fn perform_self_update(tag: &str) -> Result<(), String> {
    if !is_valid_release_tag(tag) {
        return Err(String::from("Geçersiz sürüm etiketi"));
    }
    if !is_newer_version(tag, env!("CARGO_PKG_VERSION")) {
        return Err(String::from("Eski sürüme düşürme engellendi"));
    }
    let cur_exe = std::env::current_exe().map_err(|e| format!("exe path: {e}"))?;
    let exe_path_url = format!("/Airbench/AirNotch/releases/download/{tag}/airnotch-windows-x64.exe");
    let sum_path_url = format!("/Airbench/AirNotch/releases/download/{tag}/SHA256SUMS.txt");

    let sum_bytes = https_get_bytes("github.com", &sum_path_url, 64 * 1024)
        .ok_or_else(|| String::from("SHA256SUMS.txt indirilemedi"))?;
    let sum_text = String::from_utf8_lossy(&sum_bytes);
    let expected_hash = parse_sha256sums(&sum_text)
        .ok_or_else(|| String::from("SHA256 özeti okunamadı"))?;

    let exe_bytes = https_get_bytes("github.com", &exe_path_url, 32 * 1024 * 1024)
        .ok_or_else(|| String::from("Yeni sürüm indirilemedi"))?;
    if exe_bytes.len() < 200 * 1024 || &exe_bytes[..2] != b"MZ" {
        return Err(String::from("İndirilen dosya geçersiz"));
    }

    let actual_hash = sha256_hex(&exe_bytes);
    if !constant_time_eq_ascii_ci(&actual_hash, &expected_hash) {
        return Err(String::from("SHA-256 doğrulaması başarısız"));
    }

    let tmp_new = new_exe_path(&cur_exe);
    let tmp_old = old_exe_path(&cur_exe);
    std::fs::write(&tmp_new, &exe_bytes).map_err(|e| format!("yazma hatası: {e}"))?;

    if tmp_old.exists() {
        let _ = std::fs::remove_file(&tmp_old);
    }
    if let Err(e) = std::fs::rename(&cur_exe, &tmp_old) {
        let _ = std::fs::remove_file(&tmp_new);
        return Err(format!("yedekleme hatası: {e}"));
    }
    if let Err(e) = std::fs::rename(&tmp_new, &cur_exe) {
        // Roll back
        let _ = std::fs::rename(&tmp_old, &cur_exe);
        let _ = std::fs::remove_file(&tmp_new);
        return Err(format!("yerleştirme hatası: {e}"));
    }

    std::process::Command::new(&cur_exe)
        .arg("--updated")
        .spawn()
        .map_err(|e| format!("yeniden başlatma hatası: {e}"))?;

    Ok(())
}

fn parse_sha256sums(text: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next().map(str::trim) else {
            continue;
        };
        let Some(fname) = parts.next().map(|f| f.trim().trim_start_matches('*')) else {
            continue;
        };
        if fname.eq_ignore_ascii_case("airnotch-windows-x64.exe")
            && first.len() == 64
            && first.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(first.to_ascii_lowercase());
        }
    }
    None
}

fn check_latest_release() -> Option<UpdateInfo> {
    check_latest_release_result().ok().flatten()
}

fn check_latest_release_result() -> Result<Option<UpdateInfo>, String> {
    let bytes = https_get_bytes(
        "api.github.com",
        "/repos/Airbench/AirNotch/releases/latest",
        128 * 1024,
    )
    .ok_or_else(|| String::from("GitHub erişilemedi"))?;
    let body = String::from_utf8(bytes).map_err(|_| String::from("UTF-8 hatası"))?;
    let tag = extract_json_string(&body, "tag_name")
        .ok_or_else(|| String::from("Sürüm bilgisi okunamadı"))?;
    let current = env!("CARGO_PKG_VERSION");
    if is_newer_version(&tag, current) {
        let url = extract_json_string(&body, "html_url").unwrap_or_else(|| RELEASES_URL.to_string());
        Ok(Some(UpdateInfo { version: tag, url }))
    } else {
        Ok(None)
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

fn https_get_bytes(host: &str, path: &str, max_bytes: usize) -> Option<Vec<u8>> {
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
        let _ = WinHttpSetTimeouts(h_session, 6000, 8000, 8000, 20000);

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

        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(h_request),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                (&policy as *const u32) as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );

        let headers: Vec<u16> = if host == "api.github.com" {
            "Accept: application/vnd.github+json\r\n"
                .encode_utf16()
                .collect()
        } else {
            "Accept: application/octet-stream\r\n"
                .encode_utf16()
                .collect()
        };
        let mut body = Vec::new();
        let mut ok = WinHttpSendRequest(h_request, Some(&headers), None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();
        if ok {
            let mut status: u32 = 0;
            let mut sz = std::mem::size_of::<u32>() as u32;
            ok = WinHttpQueryHeaders(
                h_request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut sz,
                std::ptr::null_mut(),
            )
            .is_ok()
                && status == 200;
        }

        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let to_read = avail.min(32768) as usize;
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
                if body.len() > max_bytes {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if ok && !body.is_empty() && body.len() <= max_bytes {
            Some(body)
        } else {
            None
        }
    }
}

/// Pure-Rust zero-dependency FIPS 180-4 SHA-256 implementation for verifying downloaded releases.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]
    )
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

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn release_url_and_tag_validation_blocks_injection() {
        assert!(is_trusted_release_url(
            "https://github.com/Airbench/AirNotch/releases/tag/v1.13.0"
        ));
        assert!(!is_trusted_release_url("https://evil.example.com/airnotch.exe"));
        assert!(!is_trusted_release_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_trusted_release_url(
            "https://github.com/Airbench/AirNotch/../evil"
        ));

        assert!(is_valid_release_tag("v1.13.0"));
        assert!(!is_valid_release_tag("v1.13.0/../../evil"));
        assert!(!is_valid_release_tag("v1.13.0?foo=bar"));
        assert!(!is_valid_release_tag("1.13.0"));
        assert!(constant_time_eq_ascii_ci("aBcD", "AbCd"));
        assert!(!constant_time_eq_ascii_ci("abcd", "abce"));
    }
}
