//! Shared zero-dependency Win32 RAII guards, hardened WinHTTP client,
//! string-and-depth-aware JSON extractors, path resolvers, and sanitizers.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE, S_FALSE, S_OK};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetTickCount64, GetWindowsDirectoryW,
};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Encodes a Rust `&str` as a null-terminated UTF-16 `Vec<u16>`.
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns `%LOCALAPPDATA%\AirNotch`.
pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AirNotch")
}

/// Resolves the user's Desktop directory (handling OneDrive TR/EN redirection).
pub fn resolve_desktop_dir() -> PathBuf {
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        profile.join("OneDrive").join("Masaüstü"),
        profile.join("OneDrive").join("Desktop"),
        profile.join("Desktop"),
        profile.join("Masaüstü"),
    ];
    for c in candidates {
        if c.exists() {
            return c;
        }
    }
    profile.join("Desktop")
}

/// Resolves a qualified executable path under Windows `System32`.
pub fn system32_exe(name: &str) -> PathBuf {
    let mut buf = [0u16; 512];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    let dir = if len > 0 && len < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..len]))
    } else {
        PathBuf::from(r"C:\Windows\System32")
    };
    dir.join(name)
}

/// Resolves a qualified executable path under the Windows directory (e.g. `explorer.exe`).
pub fn windows_exe(name: &str) -> PathBuf {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowsDirectoryW(Some(&mut buf)) } as usize;
    let dir = if len > 0 && len < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..len]))
    } else {
        PathBuf::from(r"C:\Windows")
    };
    dir.join(name)
}

/// Resolves the qualified built-in Windows PowerShell 5.1 executable path.
pub fn powershell_exe() -> PathBuf {
    let ps = system32_exe(r"WindowsPowerShell\v1.0\powershell.exe");
    if ps.exists() {
        ps
    } else {
        system32_exe("powershell.exe")
    }
}

/// Returns `true` if `meta` has the NTFS `FILE_ATTRIBUTE_REPARSE_POINT` flag (symlink/junction).
pub fn is_reparse_point_meta(meta: &fs::Metadata) -> bool {
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

/// Returns `true` if `path` has `FILE_ATTRIBUTE_REPARSE_POINT` (any reparse point, including cloud).
pub fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| is_reparse_point_meta(&m))
        .unwrap_or(false)
}

/// Returns `true` for reparse tags that redirect filesystem lookups to another target:
/// any Microsoft Name-Surrogate tag (`IsReparseTagNameSurrogate`, bit 29 = `0x2000_0000`,
/// covering `IO_REPARSE_TAG_SYMLINK = 0xA000_000C` and `IO_REPARSE_TAG_MOUNT_POINT = 0xA000_0003`),
/// `IO_REPARSE_TAG_APPEXECLINK` (`0x8000_001B`), or `0` (unknown/unreadable tag fails closed).
/// Returns `false` for non-surrogate storage/cloud filter tags such as OneDrive
/// `IO_REPARSE_TAG_CLOUD*` (`0x9000_001A`..`0x9000_F01A`) and `IO_REPARSE_TAG_WOF` (`0x8000_0017`).
pub fn is_dangerous_reparse_tag(tag: u32) -> bool {
    tag == 0 || (tag & 0x2000_0000) != 0 || tag == IO_REPARSE_TAG_APPEXECLINK
}

/// Returns `true` if `path` is a dangerous symlink/junction/AppExecLink reparse point,
/// while allowing benign OneDrive cloud-filter (`IO_REPARSE_TAG_CLOUD*`) placeholders.
pub fn is_symlink_or_junction(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !is_reparse_point_meta(&meta) {
        return false;
    }
    let raw = path.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    // Bare drive root (e.g. "C:") cannot be queried via FindFirstFileW and is not a symlink/junction
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return false;
    }
    if trimmed.is_empty() {
        return true;
    }
    let wide = to_wide_null(trimmed);
    let mut data = WIN32_FIND_DATAW::default();
    unsafe {
        let Ok(handle) = FindFirstFileW(PCWSTR(wide.as_ptr()), &mut data) else {
            // Reparse point attribute was set, but tag could not be inspected: fail closed
            return true;
        };
        let _ = FindClose(handle);
        (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0
            && is_dangerous_reparse_tag(data.dwReserved0)
    }
}

/// Returns `true` for UNC network paths (`\\server\share`), extended-length/device paths
/// (`\\?\...`, `\\.\...`), forward-slash (`//server/share`), or mixed-slash (`/\`, `\/`) UNC paths.
pub fn is_unc_or_device_path(raw: &str) -> bool {
    let starts_two_slashes = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 2 && matches!(b[0], b'\\' | b'/') && matches!(b[1], b'\\' | b'/')
    };
    starts_two_slashes(raw) || starts_two_slashes(raw.trim())
}

/// Creates a uniquely-named private temp file inside `%LOCALAPPDATA%\AirNotch\tmp` using
/// `create_new(true)` (no predictable names, refuses symlink/junction directories).
pub fn create_unique_temp_file(prefix: &str, ext: &str) -> std::io::Result<(PathBuf, File)> {
    let base = app_data_dir();
    if is_symlink_or_junction(&base) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "AirNotch app data directory is a symlink or junction",
        ));
    }
    let tmp_dir = base.join("tmp");
    fs::create_dir_all(&tmp_dir)?;
    if is_symlink_or_junction(&tmp_dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "AirNotch tmp directory is a symlink or junction",
        ));
    }

    let pid = std::process::id();
    let tick = unsafe { GetTickCount64() };
    for _ in 0..16 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = tmp_dir.join(format!("{prefix}_{pid}_{tick}_{seq}.{ext}"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to create unique temp file",
    ))
}

/// RAII wrapper around `LoadLibraryW` / `FreeLibrary` to prevent `HMODULE` leaks.
pub struct LoadedLibrary(HMODULE);

impl LoadedLibrary {
    pub unsafe fn load(name: PCWSTR) -> Option<Self> {
        let h = LoadLibraryW(name).ok()?;
        if h.is_invalid() {
            None
        } else {
            Some(Self(h))
        }
    }

    pub unsafe fn get_proc(&self, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
        GetProcAddress(self.0, name)
    }
}

impl Drop for LoadedLibrary {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = FreeLibrary(self.0);
            }
        }
    }
}

/// RAII wrapper for `CoInitializeEx(COINIT_MULTITHREADED)`.
/// Calls `CoUninitialize` on drop strictly if `CoInitializeEx` returned `S_OK` or `S_FALSE`.
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn init_mta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Pure-Rust standard Base64 encoder (RFC 4648).
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Returns `true` for Unicode BiDi override/isolate control characters used in Trojan Source / UI spoofing.
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Strips ANSI CSI/OSC/ESC escape sequences, C0/C1 control characters, and Unicode BiDi overrides.
/// When `allow_newlines` is `false`, `\r`/`\n`/`\t` are replaced with spaces.
pub fn strip_ansi_and_controls(raw: &str, allow_newlines: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    // CSI sequence: ESC [ <params 0x30..=0x3F>* <interm 0x20..=0x2F>* <final 0x40..=0x7E>
                    chars.next();
                    while let Some(c) = chars.next() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // OSC sequence: ESC ] ... (BEL | ESC \)
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' {
                            break;
                        }
                        if c == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    // 2-byte ESC sequence
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if is_bidi_control(ch) {
            continue;
        }
        match ch {
            '\n' => {
                if allow_newlines {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            '\r' => {
                if !allow_newlines {
                    out.push(' ');
                }
            }
            '\t' => out.push(' '),
            c if (c as u32) < 0x20 || c == '\x7f' || ('\u{0080}'..='\u{009F}').contains(&c) => {}
            c => out.push(c),
        }
    }
    out
}

/// Escapes a string safely for JSON serialization.
pub fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || is_bidi_control(c) => {}
            c => out.push(c),
        }
    }
    out
}

// ============================================================================
// Hardened Shared WinHTTP HTTPS Client (TLS 1.2/1.3, RAII handles, no truncation)
// ============================================================================

struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }

    fn raw(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HttpTimeouts {
    pub resolve_ms: i32,
    pub connect_ms: i32,
    pub send_ms: i32,
    pub recv_ms: i32,
}

pub fn is_host_allowed(host: &str, allowed: &[&str]) -> bool {
    allowed.iter().any(|a| host.eq_ignore_ascii_case(a))
}

/// Parses an HTTPS `Location` redirect header into `(host, path_and_query)`.
/// Rejects non-HTTPS schemes, credentials (`@`), ports other than default 443, and control chars.
pub fn parse_https_redirect_target(location: &str, current_host: &str) -> Option<(String, String)> {
    let loc = location.trim();
    if loc.is_empty() || loc.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        return Some((current_host.to_string(), loc.to_string()));
    }
    let rest = loc.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('\\')
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    Some((authority.to_ascii_lowercase(), path.to_string()))
}

unsafe fn set_winhttp_u32_option(handle: *mut c_void, option: u32, val: u32) -> bool {
    WinHttpSetOption(
        Some(handle),
        option,
        Some(std::slice::from_raw_parts(
            (&val as *const u32) as *const u8,
            std::mem::size_of::<u32>(),
        )),
    )
    .is_ok()
}

unsafe fn query_location_header(h_request: *mut c_void) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut byte_len = (buf.len() * 2) as u32;
    WinHttpQueryHeaders(
        h_request,
        WINHTTP_QUERY_LOCATION,
        PCWSTR::null(),
        Some(buf.as_mut_ptr() as *mut _),
        &mut byte_len,
        std::ptr::null_mut(),
    )
    .ok()?;
    let u16_len = (byte_len as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..u16_len]);
    let trimmed = s.trim_end_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Performs an HTTPS GET request via WinHTTP with strict TLS 1.2/1.3 enforcement,
/// non-truncating `max_bytes` checks, and optional redirect host allowlisting.
pub fn https_get_bytes(
    host: &str,
    path: &str,
    extra_headers: Option<&str>,
    timeouts: HttpTimeouts,
    max_bytes: usize,
    allowed_hosts: Option<&[&str]>,
) -> Option<Vec<u8>> {
    if let Some(allowed) = allowed_hosts {
        if !is_host_allowed(host, allowed) {
            return None;
        }
    }

    unsafe {
        let agent = to_wide_null(&format!(
            "AirNotch/{} (https://github.com/Airbench/AirNotch)",
            env!("CARGO_PKG_VERSION")
        ));
        let h_session = WinHttpHandle::new(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        let _ = WinHttpSetTimeouts(
            h_session.raw(),
            timeouts.resolve_ms,
            timeouts.connect_ms,
            timeouts.send_ms,
            timeouts.recv_ms,
        );

        // Enforce TLS 1.2 + TLS 1.3 (fallback to TLS 1.2 on older Win10 builds lacking TLS 1.3 flag; fail closed).
        let tls_12_13 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if !set_winhttp_u32_option(h_session.raw(), WINHTTP_OPTION_SECURE_PROTOCOLS, tls_12_13)
            && !set_winhttp_u32_option(
                h_session.raw(),
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            )
        {
            return None;
        }

        let verb_w = to_wide_null("GET");
        let mut cur_host = host.to_string();
        let mut cur_path = path.to_string();

        for hop in 0..=5 {
            let host_w = to_wide_null(&cur_host);
            let path_w = to_wide_null(&cur_path);

            let h_connect =
                WinHttpHandle::new(WinHttpConnect(h_session.raw(), PCWSTR(host_w.as_ptr()), 443, 0))?;
            let h_request = WinHttpHandle::new(WinHttpOpenRequest(
                h_connect.raw(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ))?;

            let redir_policy = if allowed_hosts.is_some() {
                WINHTTP_OPTION_REDIRECT_POLICY_NEVER
            } else {
                WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
            };
            if !set_winhttp_u32_option(h_request.raw(), WINHTTP_OPTION_REDIRECT_POLICY, redir_policy)
            {
                return None;
            }

            let headers_w: Option<Vec<u16>> = if hop == 0 {
                extra_headers.map(|h| h.encode_utf16().collect())
            } else {
                None
            };
            if WinHttpSendRequest(h_request.raw(), headers_w.as_deref(), None, 0, 0, 0).is_err() {
                return None;
            }
            if WinHttpReceiveResponse(h_request.raw(), std::ptr::null_mut()).is_err() {
                return None;
            }

            let mut status: u32 = 0;
            let mut sz = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                h_request.raw(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut sz,
                std::ptr::null_mut(),
            )
            .is_err()
            {
                return None;
            }

            if let Some(allowed) = allowed_hosts {
                if matches!(status, 301 | 302 | 303 | 307 | 308) {
                    if hop >= 5 {
                        return None;
                    }
                    let loc = query_location_header(h_request.raw())?;
                    let (next_host, next_path) = parse_https_redirect_target(&loc, &cur_host)?;
                    if !is_host_allowed(&next_host, allowed) {
                        return None;
                    }
                    cur_host = next_host;
                    cur_path = next_path;
                    continue;
                }
            }

            if status != 200 {
                return None;
            }

            let mut body = Vec::new();
            let limit_plus_one = max_bytes.saturating_add(1);
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request.raw(), &mut avail).is_err() {
                    return None;
                }
                if avail == 0 {
                    break;
                }
                let remaining = limit_plus_one.saturating_sub(body.len());
                if remaining == 0 {
                    return None;
                }
                let to_read = (avail as usize).min(32768).min(remaining);
                let mut chunk = vec![0u8; to_read];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request.raw(),
                    chunk.as_mut_ptr() as *mut _,
                    to_read as u32,
                    &mut read,
                )
                .is_err()
                {
                    return None;
                }
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > max_bytes {
                    // Fail closed rather than returning truncated payload
                    return None;
                }
            }

            if body.is_empty() {
                return None;
            }
            return Some(body);
        }
        None
    }
}

pub fn https_get_utf8(
    host: &str,
    path: &str,
    extra_headers: Option<&str>,
    timeouts: HttpTimeouts,
    max_bytes: usize,
    allowed_hosts: Option<&[&str]>,
) -> Option<String> {
    let bytes = https_get_bytes(host, path, extra_headers, timeouts, max_bytes, allowed_hosts)?;
    String::from_utf8(bytes).ok()
}

// ============================================================================
// String- and Depth-Aware JSON Extractors (RFC 8259 escapes + UTF-16 surrogates)
// ============================================================================

/// Decodes a JSON string starting immediately after the opening `"` quote.
/// Returns `(decoded_string, bytes_consumed_including_closing_quote)`.
pub fn decode_json_string_at(s: &str) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut out = String::new();
    while i < bytes.len() {
        let ch = s[i..].chars().next()?;
        i += ch.len_utf8();
        match ch {
            '"' => return Some((out, i)),
            '\\' => {
                if i >= bytes.len() {
                    return None;
                }
                let esc = s[i..].chars().next()?;
                i += esc.len_utf8();
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let hex = s.get(i..i + 4)?;
                        if !hex.is_ascii() {
                            return None;
                        }
                        let code = u16::from_str_radix(hex, 16).ok()?;
                        i += 4;
                        if (0xD800..=0xDBFF).contains(&code) {
                            // High surrogate: must be followed by \uXXXX low surrogate
                            if s.get(i..i + 2) == Some("\\u") {
                                let lo_hex = s.get(i + 2..i + 6)?;
                                if lo_hex.is_ascii() {
                                    if let Ok(lo) = u16::from_str_radix(lo_hex, 16) {
                                        if (0xDC00..=0xDFFF).contains(&lo) {
                                            i += 6;
                                            let combined = 0x10000
                                                + (((code as u32 - 0xD800) << 10)
                                                    | (lo as u32 - 0xDC00));
                                            if let Some(c) = char::from_u32(combined) {
                                                out.push(c);
                                            }
                                            continue;
                                        }
                                    }
                                }
                            }
                            out.push('\u{FFFD}');
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            out.push('\u{FFFD}');
                        } else if let Some(c) = char::from_u32(code as u32) {
                            out.push(c);
                        }
                    }
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

/// Finds the byte offset of the value immediately following `"key" :` inside `json`,
/// properly skipping string literals and tracking nesting depth.
/// If `required_depth` is `Some(d)`, only matches keys at that exact brace/bracket depth
/// (e.g., `Some(1)` for top-level object members).
fn find_json_value_start(json: &str, key: &str, required_depth: Option<usize>) -> Option<usize> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let (decoded, consumed) = decode_json_string_at(&json[i + 1..])?;
                let after_str = i + 1 + consumed;
                let mut ws = after_str;
                while ws < bytes.len() && bytes[ws].is_ascii_whitespace() {
                    ws += 1;
                }
                if ws < bytes.len() && bytes[ws] == b':' {
                    let depth_ok = required_depth.map(|d| depth == d).unwrap_or(true);
                    if depth_ok && decoded == key {
                        let mut val_i = ws + 1;
                        while val_i < bytes.len() && bytes[val_i].is_ascii_whitespace() {
                            val_i += 1;
                        }
                        return Some(val_i);
                    }
                }
                i = after_str;
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

/// Extracts a top-level (`depth == 1`) JSON string value for `key`, immune to keys embedded
/// inside string values or nested objects/arrays.
pub fn json_extract_top_string(json: &str, key: &str) -> Option<String> {
    let val_start = find_json_value_start(json, key, Some(1))?;
    let rest = json.get(val_start..)?.strip_prefix('"')?;
    let (decoded, _) = decode_json_string_at(rest)?;
    Some(decoded)
}

/// Extracts a JSON string value for `key` at any object depth (ignoring occurrences inside string values).
pub fn json_extract_string(json: &str, key: &str) -> Option<String> {
    let val_start = find_json_value_start(json, key, None)?;
    let rest = json.get(val_start..)?.strip_prefix('"')?;
    let (decoded, _) = decode_json_string_at(rest)?;
    Some(decoded)
}

/// Extracts a JSON numeric `f64` value for `key` (ignoring occurrences inside string values).
pub fn json_extract_f64(json: &str, key: &str) -> Option<f64> {
    let val_start = find_json_value_start(json, key, None)?;
    let rest = json.get(val_start..)?;
    if rest.starts_with('"') || rest.starts_with("null") {
        return None;
    }
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(rest.len());
    let num = rest[..end].parse::<f64>().ok()?;
    if num.is_finite() {
        Some(num)
    } else {
        None
    }
}

/// Extracts a JSON numeric `f64` or stringified number (`"41.01"`) for `key`.
pub fn json_extract_f64_or_str(json: &str, key: &str) -> Option<f64> {
    if let Some(n) = json_extract_f64(json, key) {
        return Some(n);
    }
    let s = json_extract_string(json, key)?;
    let n = s.trim().parse::<f64>().ok()?;
    if n.is_finite() {
        Some(n)
    } else {
        None
    }
}

/// Extracts a JSON unsigned integer `u64` value for `key` (returns `None` on `null`).
pub fn json_extract_u64(json: &str, key: &str) -> Option<u64> {
    let val_start = find_json_value_start(json, key, None)?;
    let rest = json.get(val_start..)?;
    if rest.starts_with("null") {
        return None;
    }
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<u64>().ok()
}

/// Extracts the balanced `{ ... }` object slice for a given key (ignoring keys inside strings).
pub fn json_extract_object_slice<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let val_start = find_json_value_start(json, key, None)?;
    let bytes = json.as_bytes();
    if bytes.get(val_start) != Some(&b'{') {
        return None;
    }
    let mut i = val_start;
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let (_, consumed) = decode_json_string_at(&json[i + 1..])?;
                i = i + 1 + consumed;
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
                if depth == 0 {
                    return json.get(val_start..i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_decodes_turkish_unicode_and_surrogate_pairs() {
        let sample = r#"{"city":"\u0130stanbul \u015fehir","emoji":"\uD83D\uDE00","escaped":"a\"b\\c\nd"}"#;
        assert_eq!(
            json_extract_top_string(sample, "city").as_deref(),
            Some("İstanbul şehir")
        );
        assert_eq!(
            json_extract_top_string(sample, "emoji").as_deref(),
            Some("😀")
        );
        assert_eq!(
            json_extract_top_string(sample, "escaped").as_deref(),
            Some("a\"b\\c\nd")
        );
    }

    #[test]
    fn json_top_string_defeats_key_confusion_in_body_and_nested_objects() {
        let spoof = r#"{"body":"fake \"tag_name\":\"v9.9.9\"","nested":{"tag_name":"v8.8.8"},"tag_name":"v2.4.0"}"#;
        assert_eq!(
            json_extract_top_string(spoof, "tag_name").as_deref(),
            Some("v2.4.0")
        );
    }

    #[test]
    fn json_object_slice_and_numbers_work() {
        let meteo = r#"{"current_units":{"temperature_2m":"°C"},"current":{"temperature_2m":-4.5,"weather_code":2}}"#;
        let cur = json_extract_object_slice(meteo, "current").expect("current block");
        assert_eq!(json_extract_f64(cur, "temperature_2m"), Some(-4.5));
        assert_eq!(json_extract_u64(cur, "weather_code"), Some(2));
    }

    #[test]
    fn redirect_target_validation_blocks_http_and_evil_hosts() {
        let allowed = ["github.com", "objects.githubusercontent.com"];
        let (h, p) = parse_https_redirect_target(
            "https://objects.githubusercontent.com/dl/file.exe?sig=1",
            "github.com",
        )
        .expect("valid https redirect");
        assert_eq!(h, "objects.githubusercontent.com");
        assert_eq!(p, "/dl/file.exe?sig=1");
        assert!(is_host_allowed(&h, &allowed));

        assert!(parse_https_redirect_target("http://github.com/downgrade", "github.com").is_none());
        assert!(
            parse_https_redirect_target("https://user@github.com/trick", "github.com").is_none()
        );
        let (evil, _) =
            parse_https_redirect_target("https://evil.example/a.exe", "github.com").unwrap();
        assert!(!is_host_allowed(&evil, &allowed));
    }

    #[test]
    fn to_wide_null_and_unc_detection() {
        let w = to_wide_null("Şğı");
        assert_eq!(*w.last().unwrap(), 0);
        assert_eq!(String::from_utf16_lossy(&w[..w.len() - 1]), "Şğı");
        assert!(is_unc_or_device_path(r"\\attacker\share\evil.ico"));
        assert!(is_unc_or_device_path(r"\\?\UNC\attacker\share"));
        assert!(is_unc_or_device_path("//attacker/share"));
        assert!(is_unc_or_device_path(r"/\remote.invalid\share\a.ico"));
        assert!(is_unc_or_device_path(r"\/remote.invalid/share/a.exe"));
        assert!(is_unc_or_device_path(r"  /\server\share"));
        assert!(!is_unc_or_device_path(r"C:\Users\test\file.txt"));
        assert!(!is_unc_or_device_path(r"C:\Program Files\App\app.exe"));
        assert!(!is_unc_or_device_path("https://github.com/Airbench/AirNotch"));
    }

    #[test]
    fn reparse_tag_classifier_allows_onedrive_cloud_and_blocks_symlinks() {
        assert!(is_dangerous_reparse_tag(0xA000_000C)); // IO_REPARSE_TAG_SYMLINK
        assert!(is_dangerous_reparse_tag(0xA000_0003)); // IO_REPARSE_TAG_MOUNT_POINT
        assert!(is_dangerous_reparse_tag(0x8000_001B)); // IO_REPARSE_TAG_APPEXECLINK
        assert!(is_dangerous_reparse_tag(0));           // unknown -> fail closed

        assert!(!is_dangerous_reparse_tag(0x9000_001A)); // IO_REPARSE_TAG_CLOUD
        assert!(!is_dangerous_reparse_tag(0x9000_101A)); // IO_REPARSE_TAG_CLOUD_1
        assert!(!is_dangerous_reparse_tag(0x9000_F01A)); // IO_REPARSE_TAG_CLOUD_F
        assert!(!is_dangerous_reparse_tag(0x8000_0017)); // IO_REPARSE_TAG_WOF
    }

    #[test]
    fn strip_ansi_and_controls_removes_csi_osc_and_bidi() {
        let dirty = "ok\x1b[31mRED\x1b[0m\x1b]0;title\x07\u{202E}spoof\r\nnext";
        assert_eq!(strip_ansi_and_controls(dirty, false), "okREDspoof  next");
    }
}
