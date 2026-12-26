use crate::logger;
use crate::winutil::{
    self, https_get_bytes, json_extract_top_string, HttpTimeouts,
};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_UPDATE_AVAILABLE: u32 = WM_APP + 25;
pub const WM_APP_UPDATE_STATUS: u32 = WM_APP + 32;
pub const UPDATE_RESTART_WPARAM: usize = 99;
pub const RELEASES_URL: &str = "https://github.com/Airbench/AirNotch/releases/latest";

const UPDATER_ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

const UPDATER_TIMEOUTS: HttpTimeouts = HttpTimeouts {
    resolve_ms: 6000,
    connect_ms: 8000,
    send_ms: 8000,
    recv_ms: 20000,
};

static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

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
                            .map(|g| {
                                g.as_ref().map(|u| u.version.as_str())
                                    != Some(info.version.as_str())
                            })
                            .unwrap_or(false);
                        if is_new {
                            logger::info(
                                "updater",
                                format!(
                                    "Yeni AirNotch sürümü mevcut: {} ({})",
                                    info.version, info.url
                                ),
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
        if matches!(
            self.status(),
            UpdateStatus::Checking | UpdateStatus::Downloading
        ) {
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
    /// swaps the running executable safely, re-verifies on disk, spawns the new instance
    /// (`--updated`), and signals the main window (`UPDATE_RESTART_WPARAM`) to exit cleanly.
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
                        logger::info(
                            "updater",
                            format!(
                                "Güncelleme kuruldu ({}), yeniden başlatılıyor...",
                                info.version
                            ),
                        );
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
/// Accepts ONLY `RELEASES_URL` or `https://github.com/Airbench/AirNotch/releases/tag/<valid_tag>`.
pub fn is_trusted_release_url(url: &str) -> bool {
    if url.contains('%')
        || url.contains('\\')
        || url.contains("..")
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    if url == RELEASES_URL {
        return true;
    }
    if let Some(tag) = url.strip_prefix("https://github.com/Airbench/AirNotch/releases/tag/") {
        return is_valid_release_tag(tag);
    }
    false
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
        if old.exists() && !winutil::is_symlink_or_junction(&old) {
            let _ = std::fs::remove_file(&old);
        }
    }
}

fn old_exe_path(cur: &std::path::Path) -> PathBuf {
    let mut s = cur.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

fn unique_staged_exe_path(cur: &std::path::Path) -> PathBuf {
    let pid = std::process::id();
    let tick = unsafe { GetTickCount64() };
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut s = cur.as_os_str().to_os_string();
    s.push(format!(".new.{pid}.{tick}.{seq}"));
    PathBuf::from(s)
}

fn perform_self_update(tag: &str) -> Result<(), String> {
    if !is_valid_release_tag(tag) {
        return Err(String::from(crate::i18n::t(
            "Geçersiz sürüm etiketi",
            "Invalid release tag",
        )));
    }
    if !is_newer_version(tag, env!("CARGO_PKG_VERSION")) {
        return Err(String::from(crate::i18n::t(
            "Eski sürüme düşürme engellendi",
            "Downgrade blocked",
        )));
    }
    let cur_exe = std::env::current_exe().map_err(|e| format!("exe path: {e}"))?;
    if winutil::is_symlink_or_junction(&cur_exe)
        || cur_exe.parent().is_some_and(winutil::is_symlink_or_junction)
    {
        return Err(String::from(crate::i18n::t(
            "Güvenlik: sembolik bağlantı yolu reddedildi",
            "Security: symlink or junction path rejected",
        )));
    }

    let exe_path_url =
        format!("/Airbench/AirNotch/releases/download/{tag}/airnotch-windows-x64.exe");
    let sum_path_url = format!("/Airbench/AirNotch/releases/download/{tag}/SHA256SUMS.txt");

    let sum_bytes = https_get_bytes(
        "github.com",
        &sum_path_url,
        Some("Accept: application/octet-stream\r\n"),
        UPDATER_TIMEOUTS,
        64 * 1024,
        Some(UPDATER_ALLOWED_HOSTS),
    )
    .ok_or_else(|| {
        String::from(crate::i18n::t(
            "SHA256SUMS.txt indirilemedi",
            "Failed to download SHA256SUMS.txt",
        ))
    })?;
    let sum_text = String::from_utf8_lossy(&sum_bytes);
    let expected_hash = parse_sha256sums(&sum_text).ok_or_else(|| {
        String::from(crate::i18n::t(
            "SHA256 özeti okunamadı",
            "Invalid SHA256SUMS.txt",
        ))
    })?;

    let exe_bytes = https_get_bytes(
        "github.com",
        &exe_path_url,
        Some("Accept: application/octet-stream\r\n"),
        UPDATER_TIMEOUTS,
        32 * 1024 * 1024,
        Some(UPDATER_ALLOWED_HOSTS),
    )
    .ok_or_else(|| {
        String::from(crate::i18n::t(
            "Yeni sürüm indirilemedi",
            "Failed to download update binary",
        ))
    })?;
    if exe_bytes.len() < 200 * 1024 || &exe_bytes[..2] != b"MZ" {
        return Err(String::from(crate::i18n::t(
            "İndirilen dosya geçersiz",
            "Downloaded binary is invalid",
        )));
    }

    let actual_hash = sha256_hex(&exe_bytes);
    if !constant_time_eq_ascii_ci(&actual_hash, &expected_hash) {
        return Err(String::from(crate::i18n::t(
            "SHA-256 doğrulaması başarısız",
            "SHA-256 verification failed",
        )));
    }

    // Stage into a unique sibling path created exclusively with create_new(true)
    let tmp_new = unique_staged_exe_path(&cur_exe);
    let tmp_old = old_exe_path(&cur_exe);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_new)
            .map_err(|e| format!("staging open: {e}"))?;
        if let Err(e) = f.write_all(&exe_bytes).and_then(|_| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp_new);
            return Err(format!("yazma hatası: {e}"));
        }
    }

    if winutil::is_symlink_or_junction(&tmp_new) {
        let _ = std::fs::remove_file(&tmp_new);
        return Err(String::from(crate::i18n::t(
            "Güvenlik: geçici dosya bozuldu",
            "Security: staged file tampered",
        )));
    }

    if tmp_old.exists() {
        if winutil::is_symlink_or_junction(&tmp_old) {
            let _ = std::fs::remove_file(&tmp_new);
            return Err(String::from(crate::i18n::t(
                "Güvenlik: yedek yol sembolik bağlantı",
                "Security: backup path is a symlink or junction",
            )));
        }
        let _ = std::fs::remove_file(&tmp_old);
    }

    if let Err(e) = std::fs::rename(&cur_exe, &tmp_old) {
        let _ = std::fs::remove_file(&tmp_new);
        return Err(format!("yedekleme hatası: {e}"));
    }
    if let Err(e) = std::fs::rename(&tmp_new, &cur_exe) {
        let _ = std::fs::rename(&tmp_old, &cur_exe);
        let _ = std::fs::remove_file(&tmp_new);
        return Err(format!("yerleştirme hatası: {e}"));
    }

    // TOCTOU defense: re-verify non-symlink AND SHA-256 directly from disk before spawning!
    let verified_on_disk = !winutil::is_symlink_or_junction(&cur_exe)
        && std::fs::read(&cur_exe)
            .map(|disk_bytes| {
                disk_bytes.len() == exe_bytes.len()
                    && constant_time_eq_ascii_ci(&sha256_hex(&disk_bytes), &expected_hash)
            })
            .unwrap_or(false);

    if !verified_on_disk {
        let _ = std::fs::remove_file(&cur_exe);
        let _ = std::fs::rename(&tmp_old, &cur_exe);
        return Err(String::from(crate::i18n::t(
            "Disk doğrulaması başarısız, geri alındı",
            "Post-swap disk verification failed, rolled back",
        )));
    }

    if let Err(e) = std::process::Command::new(&cur_exe).arg("--updated").spawn() {
        let _ = std::fs::remove_file(&cur_exe);
        let _ = std::fs::rename(&tmp_old, &cur_exe);
        return Err(format!("yeniden başlatma hatası: {e}"));
    }

    Ok(())
}

/// Parses `SHA256SUMS.txt` strictly: rejects trailing tokens on matching lines and rejects
/// duplicate conflicting hashes for `airnotch-windows-x64.exe`.
pub fn parse_sha256sums(text: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let Some(fname_raw) = parts.next() else {
            continue;
        };
        let fname = fname_raw.trim_start_matches('*');
        if fname.eq_ignore_ascii_case("airnotch-windows-x64.exe") {
            // Reject any extra trailing tokens on the target hash line
            if parts.next().is_some() {
                return None;
            }
            if first.len() != 64 || !first.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let lower = first.to_ascii_lowercase();
            if let Some(ref prev) = found {
                if !constant_time_eq_ascii_ci(prev, &lower) {
                    return None;
                }
            } else {
                found = Some(lower);
            }
        }
    }
    found
}

fn check_latest_release() -> Option<UpdateInfo> {
    check_latest_release_result().ok().flatten()
}

pub fn parse_release_response(body: &str, current_version: &str) -> Result<Option<UpdateInfo>, String> {
    let tag = json_extract_top_string(body, "tag_name")
        .ok_or_else(|| String::from(crate::i18n::t("Sürüm bilgisi okunamadı", "Could not read release tag")))?;
    if !is_valid_release_tag(&tag) {
        return Err(String::from(crate::i18n::t("Geçersiz sürüm etiketi", "Invalid release tag")));
    }
    if is_newer_version(&tag, current_version) {
        let url = json_extract_top_string(body, "html_url")
            .filter(|u| is_trusted_release_url(u))
            .unwrap_or_else(|| RELEASES_URL.to_string());
        Ok(Some(UpdateInfo { version: tag, url }))
    } else {
        Ok(None)
    }
}

fn check_latest_release_result() -> Result<Option<UpdateInfo>, String> {
    let bytes = https_get_bytes(
        "api.github.com",
        "/repos/Airbench/AirNotch/releases/latest",
        Some("Accept: application/vnd.github+json\r\n"),
        UPDATER_TIMEOUTS,
        128 * 1024,
        Some(UPDATER_ALLOWED_HOSTS),
    )
    .ok_or_else(|| String::from(crate::i18n::t("GitHub erişilemedi", "GitHub unreachable")))?;
    let body = String::from_utf8(bytes)
        .map_err(|_| String::from(crate::i18n::t("UTF-8 hatası", "UTF-8 error")))?;
    parse_release_response(&body, env!("CARGO_PKG_VERSION"))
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
    fn release_parser_resists_json_key_confusion_and_untrusted_urls() {
        let spoof = r#"{"body":"spoof \"tag_name\":\"v9.9.9\" \"html_url\":\"https://evil.test/x\"","author":{"tag_name":"v8.0.0"},"tag_name":"v2.4.0","html_url":"https://github.com/Airbench/AirNotch/issues/1"}"#;
        let info = parse_release_response(spoof, "2.3.0")
            .expect("ok")
            .expect("newer");
        assert_eq!(info.version, "v2.4.0");
        // Untrusted /issues/1 html_url must fall back to RELEASES_URL
        assert_eq!(info.url, RELEASES_URL);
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
        assert!(is_trusted_release_url(RELEASES_URL));
        assert!(is_trusted_release_url(
            "https://github.com/Airbench/AirNotch/releases/tag/v1.13.0"
        ));
        assert!(!is_trusted_release_url(
            "https://github.com/Airbench/AirNotch/issues/1"
        ));
        assert!(!is_trusted_release_url(
            "https://github.com/Airbench/AirNotch/releases/tag/v1.13.0%2e%2e"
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

    #[test]
    fn parse_sha256sums_rejects_trailing_tokens_and_conflicting_duplicates() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        assert_eq!(
            parse_sha256sums(&format!("{h1}  airnotch-windows-x64.exe\n")),
            Some(h1.clone())
        );
        // Trailing token rejected
        assert!(parse_sha256sums(&format!("{h1}  airnotch-windows-x64.exe extra\n")).is_none());
        // Conflicting duplicates rejected
        assert!(parse_sha256sums(&format!(
            "{h1}  airnotch-windows-x64.exe\n{h2}  airnotch-windows-x64.exe\n"
        ))
        .is_none());
    }
}
