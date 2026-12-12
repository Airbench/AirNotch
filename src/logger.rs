use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use windows::Win32::System::Diagnostics::Debug::{
    SetUnhandledExceptionFilter, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

static LOGGER: OnceLock<Mutex<Option<BufWriter<File>>>> = OnceLock::new();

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

pub fn write_line(level: &str, tag: &str, msg: &str) {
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

pub fn clear_log() {
    if let Some(lock) = LOGGER.get() {
        if let Ok(mut guard) = lock.lock() {
            *guard = open_log_file(true);
        }
    }
    info("logger", "Log dosyası kullanıcı tarafından temizlendi.");
}

pub fn open_live_log_window() {
    let path = log_path();
    let ps_cmd = format!(
        "$Host.UI.RawUI.WindowTitle = 'AirNotch - Canlı Log'; Write-Host 'Log dosyası: {}' -ForegroundColor Cyan; Get-Content -Path '{}' -Wait -Tail 80 -Encoding UTF8",
        path.display(),
        path.display().to_string().replace('\'', "''")
    );
    let _ = Command::new("powershell.exe")
        .args(["-NoExit", "-Command", &ps_cmd])
        .spawn();
}

pub fn open_log_folder() {
    let _ = Command::new("explorer.exe").arg(log_dir()).spawn();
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
