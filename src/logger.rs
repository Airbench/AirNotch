use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::System::Diagnostics::Debug::{
    SetUnhandledExceptionFilter, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_RING_ENTRIES: usize = 250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Crash,
}

impl LogLevel {
    pub fn from_str(s: &str) -> Self {
        match s {
            "CRASH" => LogLevel::Crash,
            "ERROR" => LogLevel::Error,
            "WARN" => LogLevel::Warn,
            _ => LogLevel::Info,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERR",
            LogLevel::Crash => "CRASH",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub time: String,
    pub level: LogLevel,
    pub tag: String,
    pub msg: String,
}

static LOGGER: OnceLock<Mutex<Option<BufWriter<File>>>> = OnceLock::new();
static RING_LOGS: OnceLock<Mutex<VecDeque<LogEntry>>> = OnceLock::new();
static ERROR_COUNT: AtomicU32 = AtomicU32::new(0);
static WARN_COUNT: AtomicU32 = AtomicU32::new(0);
static PREV_CRASH_SUMMARY: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn log_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("AirNotch")
}

pub fn log_path() -> PathBuf {
    log_dir().join("dynamic_island.log")
}

fn open_log_file(truncate: bool) -> Option<BufWriter<File>> {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    let path = log_path();

    if !truncate {
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() > 2 * 1024 * 1024 {
                let old = dir.join("dynamic_island.prev.log");
                let _ = fs::rename(&path, &old);
            }
        }
    }

    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!truncate)
        .truncate(truncate)
        .open(&path)
        .ok()?;
    Some(BufWriter::new(file))
}

fn timestamp_str() -> String {
    unsafe {
        let st = GetLocalTime();
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        )
    }
}

fn short_time_str() -> String {
    unsafe {
        let st = GetLocalTime();
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
    }
}

fn push_ring_entry(level_str: &str, tag: &str, msg: &str) {
    let lvl = LogLevel::from_str(level_str);
    match lvl {
        LogLevel::Error | LogLevel::Crash => {
            ERROR_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        LogLevel::Warn => {
            WARN_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        LogLevel::Info => {}
    }
    let first_line = msg.lines().next().unwrap_or(msg).trim().to_string();
    let entry = LogEntry {
        time: short_time_str(),
        level: lvl,
        tag: tag.to_string(),
        msg: first_line,
    };
    let ring = RING_LOGS.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_RING_ENTRIES)));
    if let Ok(mut g) = ring.try_lock() {
        g.push_front(entry);
        if g.len() > MAX_RING_ENTRIES {
            g.pop_back();
        }
    }
}

pub fn write_line(level: &str, tag: &str, msg: &str) {
    push_ring_entry(level, tag, msg);
    let line = format!("[{}] [{}] [{}] {}\n", timestamp_str(), level, tag, msg);
    if let Some(lock) = LOGGER.get() {
        if let Ok(mut guard) = lock.lock() {
            if let Some(writer) = guard.as_mut() {
                let _ = writer.write_all(line.as_bytes());
                let _ = writer.flush();
                return;
            }
        }
    }
    // Fallback direct append (e.g. during fatal crash if mutex is poisoned)
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = f.write_all(line.as_bytes());
        let _ = f.flush();
    }
}

pub fn info(tag: &str, msg: impl AsRef<str>) {
    write_line("INFO", tag, msg.as_ref());
}

pub fn warn(tag: &str, msg: impl AsRef<str>) {
    write_line("WARN", tag, msg.as_ref());
}

pub fn error(tag: &str, msg: impl AsRef<str>) {
    write_line("ERROR", tag, msg.as_ref());
}

pub fn recent_entries() -> Vec<LogEntry> {
    let ring = RING_LOGS.get_or_init(|| Mutex::new(VecDeque::new()));
    ring.lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn error_and_warn_counts() -> (u32, u32) {
    (
        ERROR_COUNT.load(Ordering::Relaxed),
        WARN_COUNT.load(Ordering::Relaxed),
    )
}

pub fn take_previous_crash_summary() -> Option<String> {
    PREV_CRASH_SUMMARY
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|mut g| g.take())
}

pub fn clear_log() {
    if let Some(lock) = LOGGER.get() {
        if let Ok(mut guard) = lock.lock() {
            *guard = open_log_file(true);
        }
    }
    if let Some(ring) = RING_LOGS.get() {
        if let Ok(mut g) = ring.lock() {
            g.clear();
        }
    }
    ERROR_COUNT.store(0, Ordering::Relaxed);
    WARN_COUNT.store(0, Ordering::Relaxed);
    info("logger", "Log dosyası kullanıcı tarafından temizlendi.");
}

/// Redact local Windows usernames (`C:\Users\<name>\`) and common secret token prefixes
/// before copying diagnostic logs or pre-filling a public GitHub Issue.
pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = input.to_string();

    // 1. Mask Windows user profile name (both `C:\Users\name` and `%USERNAME%`)
    if let Ok(user) = std::env::var("USERNAME") {
        if user.len() >= 2 {
            let pat_bs = format!("\\Users\\{user}");
            let pat_fs = format!("/Users/{user}");
            out = out.replace(&pat_bs, "\\Users\\<USER>");
            out = out.replace(&pat_fs, "/Users/<USER>");
        }
    }

    // 2. Redact common API / GitHub / OAuth token prefixes if ever logged
    for prefix in ["ghp_", "github_pat_", "gho_", "AIza", "sk-", "Bearer "] {
        while let Some(pos) = out.find(prefix) {
            let start = pos;
            let mut end = pos + prefix.len();
            let bytes = out.as_bytes();
            while end < bytes.len()
                && !bytes[end].is_ascii_whitespace()
                && bytes[end] != b'"'
                && bytes[end] != b'\''
                && bytes[end] != b')'
            {
                end += 1;
            }
            out.replace_range(start..end, "<REDACTED>");
        }
    }

    // Mask any legacy notification titles after "Canlı bildirim: [App] <title>"
    if let Some(pos) = out.find("Canlı bildirim: [") {
        if let Some(rel_close) = out[pos..].find(']') {
            let after_bracket = pos + rel_close + 1;
            if after_bracket < out.len() {
                out.replace_range(after_bracket.., "");
            }
        }
    }

    // Mask weather city names ("Hava durumu güncellendi: <city>, ...")
    for prefix in ["Hava durumu güncellendi: ", "Weather updated: "] {
        if let Some(pos) = out.find(prefix) {
            let start = pos + prefix.len();
            if let Some(rel_sep) = out[start..].find(|c: char| c == ',' || c == '(' || c == '·') {
                out.replace_range(start..start + rel_sep, "<CITY>");
            }
        }
    }

    out
}

pub fn truncate_utf8_safe(s: &mut String, max_bytes: usize) {
    if s.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

pub fn build_bug_report_text(version: &str, monitor_hz: u32, dpi_scale: f32) -> String {
    let (errs, warns) = error_and_warn_counts();
    let mut out = format!(
        "### AirNotch Diagnostic Report\n- Version: v{version}\n- Monitor: {monitor_hz} Hz @ {:.0}% DPI\n- Errors: {errs} | Warnings: {warns}\n\n### Recent Logs\n```\n",
        dpi_scale * 100.0
    );
    let entries = recent_entries();
    for e in entries.iter().take(35).rev() {
        out.push_str(&format!(
            "[{}] [{}] [{}] {}\n",
            e.time,
            e.level.label(),
            e.tag,
            redact_sensitive_text(&e.msg)
        ));
    }
    out.push_str("```\n");
    out
}

pub fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            b'\n' => out.push_str("%0A"),
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

pub fn open_github_bug_issue(version: &str, monitor_hz: u32, dpi_scale: f32) {
    let entries = recent_entries();
    let headline = entries
        .iter()
        .find(|e| matches!(e.level, LogLevel::Crash | LogLevel::Error))
        .map(|e| format!("[Bug v{version}]: {}", e.msg.chars().take(72).collect::<String>()))
        .unwrap_or_else(|| format!("[Bug v{version}]: "));

    let mut body = build_bug_report_text(version, monitor_hz, dpi_scale);
    if body.len() > 1600 {
        truncate_utf8_safe(&mut body, 1600);
        body.push_str("\n...\n```\n");
    }
    let url = format!(
        "https://github.com/Airbench/AirNotch/issues/new?labels=bug&title={}&body={}",
        url_encode_query(&headline),
        url_encode_query(&body)
    );
    // Launch directly via ShellExecuteW (never cmd.exe /C start) to eliminate shell metacharacter injection
    if url.starts_with("https://github.com/Airbench/AirNotch/") {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let target = HSTRING::from(url);
        unsafe {
            ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL);
        }
    }
}

pub fn open_live_log_window() {
    let path = log_path();
    let escaped = path.display().to_string().replace('\'', "''");
    let ps_cmd = format!(
        "$Host.UI.RawUI.WindowTitle = 'AirNotch - Canlı Log'; Write-Host 'Log dosyası: {escaped}' -ForegroundColor Cyan; Get-Content -LiteralPath '{escaped}' -Wait -Tail 80 -Encoding UTF8"
    );
    let _ = Command::new("powershell.exe")
        .args(["-NoExit", "-Command", &ps_cmd])
        .spawn();
}

pub fn open_log_folder() {
    let _ = Command::new("explorer.exe").arg(log_dir()).spawn();
}

fn scan_previous_session_crash() {
    let Ok(content) = fs::read_to_string(log_path()) else {
        return;
    };
    // Inspect only the last session block (after the last "AirNotch başlatılıyor")
    let tail = match content.rfind("AirNotch başlatılıyor") {
        Some(pos) => &content[pos..],
        None => content.as_str(),
    };
    if let Some(crash_line) = tail.lines().find(|l| l.contains("[CRASH]")) {
        let summary = crash_line
            .split("[CRASH]")
            .nth(1)
            .unwrap_or(crash_line)
            .trim()
            .chars()
            .take(110)
            .collect::<String>();
        let _ = PREV_CRASH_SUMMARY.set(Mutex::new(Some(summary.clone())));
        // Seed the in-app Diagnostics console with the previous crash so the user can inspect & report it!
        push_ring_entry("CRASH", "prev-session", &summary);
    }
}

unsafe extern "system" fn seh_exception_filter(info_ptr: *const EXCEPTION_POINTERS) -> i32 {
    if !info_ptr.is_null() {
        let rec = (*info_ptr).ExceptionRecord;
        if !rec.is_null() {
            let code = (*rec).ExceptionCode.0 as u32;
            let addr = (*rec).ExceptionAddress as usize;
            let msg = format!(
                "UNHANDLED WIN32 EXCEPTION! code=0x{:08X} addr=0x{:016X}",
                code, addr
            );
            write_line("CRASH", "seh", &msg);
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

pub fn init() {
    let _ = RING_LOGS.set(Mutex::new(VecDeque::with_capacity(MAX_RING_ENTRIES)));
    scan_previous_session_crash();
    let _ = LOGGER.set(Mutex::new(open_log_file(false)));

    std::panic::set_hook(Box::new(|panic_info| {
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let loc = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let bt = Backtrace::force_capture();
        write_line(
            "CRASH",
            "panic",
            &format!(
                "PANIC on thread '{}' at {}: {}\nBacktrace:\n{}",
                thread_name, loc, payload, bt
            ),
        );
    }));

    unsafe {
        SetUnhandledExceptionFilter(Some(seh_exception_filter));
    }

    info(
        "startup",
        format!(
            "================ AirNotch başlatılıyor (pid={}) ================",
            std::process::id()
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_and_paths() {
        let sample = "auth header Bearer secret12345 and ghp_abc123XYZ done";
        let redacted = redact_sensitive_text(sample);
        assert!(!redacted.contains("secret12345"));
        assert!(!redacted.contains("ghp_abc123XYZ"));
        assert!(redacted.contains("<REDACTED>"));
    }

    #[test]
    fn truncate_utf8_safe_never_panics_on_turkish_chars() {
        let mut s = "şğıöüç° ".repeat(300);
        truncate_utf8_safe(&mut s, 1600);
        assert!(s.len() <= 1600);
        assert!(s.is_char_boundary(s.len()));
    }

    #[test]
    fn redacts_notification_titles_and_cities() {
        let n = redact_sensitive_text("Canlı bildirim: [WhatsApp] Özel Sohbet Başlığı");
        assert_eq!(n, "Canlı bildirim: [WhatsApp]");
        let w = redact_sensitive_text("Hava durumu güncellendi: İstanbul, 12°C");
        assert!(w.contains("<CITY>"));
        assert!(!w.contains("İstanbul"));
    }
}
