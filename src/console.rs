use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_CONSOLE_UPDATE: u32 = WM_APP + 24;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_OUTPUT_LINES: usize = 80;
const TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleEngine {
    Math,
    PowerShell,
    Python,
    Node,
}

impl ConsoleEngine {
    pub fn from_key(key: &str) -> Self {
        match key {
            "math" | "=" => Self::Math,
            "py" | "python" => Self::Python,
            "js" | "node" => Self::Node,
            _ => Self::PowerShell,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Math => "math",
            Self::PowerShell => "ps",
            Self::Python => "py",
            Self::Node => "js",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Math => "=",
            Self::PowerShell => "PS",
            Self::Python => "PY",
            Self::Node => "JS",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Math => "Hesapla: 2**16, 0xFF << 4, (1920*1080)*4 / mb ...",
            Self::PowerShell => crate::i18n::t(
                "PowerShell komutu yazın (Enter ile çalıştır)...",
                "Type a PowerShell command (Enter to run)...",
            ),
            Self::Python => "Python kodu veya ifade: [x*x for x in range(8)] ...",
            Self::Node => "Node.js kodu veya ifade: new Date().toISOString() ...",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConsoleLine {
    pub text: String,
    pub is_err: bool,
    pub is_meta: bool,
}

#[derive(Debug, Clone)]
pub struct ConsoleSnapshot {
    pub lines: Vec<ConsoleLine>,
    pub running: bool,
    pub last_duration_ms: Option<u64>,
}

struct SharedState {
    lines: Vec<ConsoleLine>,
    running: bool,
    last_duration_ms: Option<u64>,
    active_pid: Option<u32>,
    run_gen: u64,
}

pub struct ConsoleRunner {
    hwnd_raw: isize,
    pub engine: ConsoleEngine,
    pub input: String,
    pub focused: bool,
    pub history: Vec<(ConsoleEngine, String)>,
    pub history_cursor: Option<usize>,
    pub scroll_offset: usize,
    shared: Arc<Mutex<SharedState>>,
}

impl ConsoleRunner {
    pub fn new(hwnd: HWND) -> Self {
        let welcome = vec![
            ConsoleLine {
                text: String::from(crate::i18n::t(
                    "Hazır · Motor seçin (= Matematik, PS, PY, JS) veya üstteki hızlı rozetlere tıklayın.",
                    "Ready · Choose an engine (= Math, PS, PY, JS) or click a quick snippet above.",
                )),
                is_err: false,
                is_meta: true,
            },
            ConsoleLine {
                text: String::from(crate::i18n::t(
                    "İpucu: Enter çalıştırır · ↑/↓ geçmişte gezer · Ctrl+V yapıştırır.",
                    "Tip: Enter runs · ↑/↓ navigates history · Ctrl+V pastes.",
                )),
                is_err: false,
                is_meta: true,
            },
        ];
        Self {
            hwnd_raw: hwnd.0 as isize,
            engine: ConsoleEngine::PowerShell,
            input: String::new(),
            focused: false,
            history: Vec::new(),
            history_cursor: None,
            scroll_offset: 0,
            shared: Arc::new(Mutex::new(SharedState {
                lines: welcome,
                running: false,
                last_duration_ms: None,
                active_pid: None,
                run_gen: 0,
            })),
        }
    }

    pub fn snapshot(&self) -> ConsoleSnapshot {
        let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        ConsoleSnapshot {
            lines: guard.lines.clone(),
            running: guard.running,
            last_duration_ms: guard.last_duration_ms,
        }
    }

    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    pub fn clear_output(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.lines.clear();
            guard.last_duration_ms = None;
        }
        self.scroll_offset = 0;
    }

    pub fn full_output_text(&self) -> String {
        let Ok(guard) = self.shared.lock() else {
            return String::new();
        };
        guard
            .lines
            .iter()
            .filter(|l| !l.is_meta)
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    pub fn scroll(&mut self, delta: i32, visible_rows: usize) {
        let total = self.shared.lock().map(|g| g.lines.len()).unwrap_or(0);
        if total <= visible_rows {
            self.scroll_offset = 0;
            return;
        }
        let max_off = total.saturating_sub(visible_rows);
        if delta < 0 {
            self.scroll_offset = (self.scroll_offset + 1).min(max_off);
        } else if delta > 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(1);
        }
    }

    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.history_cursor {
            Some(idx) => idx.saturating_sub(1),
            None => self.history.len() - 1,
        };
        self.history_cursor = Some(next);
        let (eng, ref cmd) = self.history[next];
        self.engine = eng;
        self.input = cmd.clone();
    }

    pub fn history_down(&mut self) {
        let Some(idx) = self.history_cursor else {
            return;
        };
        if idx + 1 < self.history.len() {
            let next = idx + 1;
            self.history_cursor = Some(next);
            let (eng, ref cmd) = self.history[next];
            self.engine = eng;
            self.input = cmd.clone();
        } else {
            self.history_cursor = None;
            self.input.clear();
        }
    }

    pub fn stop_running(&mut self) {
        let pid_opt = if let Ok(mut guard) = self.shared.lock() {
            guard.running = false;
            guard.run_gen = guard.run_gen.wrapping_add(1);
            guard.lines.push(ConsoleLine {
                text: String::from(crate::i18n::t("■ İşlem kullanıcı tarafından durduruldu.", "■ Process stopped by user.")),
                is_err: true,
                is_meta: true,
            });
            guard.active_pid.take()
        } else {
            None
        };
        if let Some(pid) = pid_opt {
            kill_process_tree(pid);
        }
    }

    pub fn run_snippet(&mut self, engine_key: &str, code: &str) {
        self.engine = ConsoleEngine::from_key(engine_key);
        self.input = code.to_string();
        self.execute_current();
    }

    pub fn execute_current(&mut self) {
        let trimmed = self.input.trim().to_string();
        if trimmed.is_empty() {
            return;
        }

        // Push into history if different from last entry
        if self
            .history
            .last()
            .map(|(e, c)| *e != self.engine || c != &trimmed)
            .unwrap_or(true)
        {
            if self.history.len() >= 40 {
                self.history.remove(0);
            }
            self.history.push((self.engine, trimmed.clone()));
        }
        self.history_cursor = None;
        self.scroll_offset = 0;

        let engine = self.engine;

        // Instant 0ms path for Math engine
        if engine == ConsoleEngine::Math {
            let t0 = Instant::now();
            let res = eval_math_expr(&trimmed);
            let elapsed = t0.elapsed().as_millis() as u64;
            if let Ok(mut guard) = self.shared.lock() {
                guard.running = false;
                guard.active_pid = None;
                guard.last_duration_ms = Some(elapsed);
                guard.lines.clear();
                guard.lines.push(ConsoleLine {
                    text: format!("> {trimmed}"),
                    is_err: false,
                    is_meta: true,
                });
                match res {
                    Ok(ans) => guard.lines.push(ConsoleLine {
                        text: ans,
                        is_err: false,
                        is_meta: false,
                    }),
                    Err(err) => guard.lines.push(ConsoleLine {
                        text: format!("{}: {err}", crate::i18n::t("Hata", "Error")),
                        is_err: true,
                        is_meta: false,
                    }),
                }
            }
            return;
        }

        // Stop any previous background task first
        let prev_pid = if let Ok(mut guard) = self.shared.lock() {
            guard.run_gen = guard.run_gen.wrapping_add(1);
            let gen_id = guard.run_gen;
            let old = guard.active_pid.take();
            guard.running = true;
            guard.last_duration_ms = None;
            guard.lines.clear();
            guard.lines.push(ConsoleLine {
                text: format!("[{}] > {}", engine.short_label(), trimmed),
                is_err: false,
                is_meta: true,
            });
            (old, gen_id)
        } else {
            return;
        };
        if let Some(pid) = prev_pid.0 {
            kill_process_tree(pid);
        }
        let my_gen = prev_pid.1;
        let shared = Arc::clone(&self.shared);
        let hwnd_raw = self.hwnd_raw;

        thread::spawn(move || {
            let t0 = Instant::now();
            let result = spawn_and_capture(engine, &trimmed, &shared, my_gen);
            let elapsed_ms = t0.elapsed().as_millis() as u64;

            if let Ok(mut guard) = shared.lock() {
                if guard.run_gen == my_gen {
                    guard.running = false;
                    guard.active_pid = None;
                    guard.last_duration_ms = Some(elapsed_ms);
                    match result {
                        Ok((out_lines, err_lines, timed_out)) => {
                            if out_lines.is_empty() && err_lines.is_empty() && !timed_out {
                                guard.lines.push(ConsoleLine {
                                    text: String::from(crate::i18n::t("✓ Tamamlandı (çıktı yok).", "✓ Completed (no output).")),
                                    is_err: false,
                                    is_meta: true,
                                });
                            } else {
                                for l in out_lines {
                                    if guard.lines.len() >= MAX_OUTPUT_LINES {
                                        break;
                                    }
                                    guard.lines.push(ConsoleLine {
                                        text: l,
                                        is_err: false,
                                        is_meta: false,
                                    });
                                }
                                for l in err_lines {
                                    if guard.lines.len() >= MAX_OUTPUT_LINES {
                                        break;
                                    }
                                    guard.lines.push(ConsoleLine {
                                        text: l,
                                        is_err: true,
                                        is_meta: false,
                                    });
                                }
                                if timed_out {
                                    guard.lines.push(ConsoleLine {
                                        text: format!(
                                            "⏱ Zaman aşımı ({TIMEOUT_SECS} sn) — işlem sonlandırıldı."
                                        ),
                                        is_err: true,
                                        is_meta: true,
                                    });
                                }
                            }
                        }
                        Err(msg) => {
                            guard.lines.push(ConsoleLine {
                                text: msg,
                                is_err: true,
                                is_meta: false,
                            });
                        }
                    }
                }
            }

            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_CONSOLE_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    pub fn open_in_external_terminal(&self) {
        let cmd_text = self.input.trim();
        let wt_exists = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .map(|p| {
                p.join("Microsoft")
                    .join("WindowsApps")
                    .join("wt.exe")
                    .exists()
            })
            .unwrap_or(false);

        if cmd_text.is_empty() {
            if wt_exists {
                let _ = Command::new("wt.exe").spawn();
            } else {
                let _ = Command::new("powershell.exe").spawn();
            }
            return;
        }

        let ps_escape = |s: &str| format!("'{}'", s.replace('\'', "''"));
        let ps_arg = match self.engine {
            ConsoleEngine::Python => format!("py -X utf8 -c {}", ps_escape(cmd_text)),
            ConsoleEngine::Node => format!("node -p {}", ps_escape(cmd_text)),
            _ => cmd_text.to_string(),
        };

        if wt_exists {
            let _ = Command::new("wt.exe")
                .args(["powershell.exe", "-NoExit", "-Command", &ps_arg])
                .spawn();
        } else {
            let _ = Command::new("powershell.exe")
                .args(["-NoExit", "-Command", &ps_arg])
                .spawn();
        }
    }
}

fn kill_process_tree(pid: u32) {
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn spawn_and_capture(
    engine: ConsoleEngine,
    code: &str,
    shared: &Arc<Mutex<SharedState>>,
    my_gen: u64,
) -> Result<(Vec<String>, Vec<String>, bool), String> {
    let mut child = match engine {
        ConsoleEngine::PowerShell => {
            let wrapped = format!(
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {code}"
            );
            Command::new("powershell.exe")
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    &wrapped,
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("{}: {e}", crate::i18n::t("PowerShell başlatılamadı", "Failed to start PowerShell")))?
        }
        ConsoleEngine::Python => {
            // Smart wrapper: prints single expressions automatically, or executes multi-statement code
            let py_boot = "import sys, math, os, json, re\n_c = sys.argv[1]\ntry:\n    _v = eval(compile(_c, '<notch>', 'eval'))\n    if _v is not None: print(_v)\nexcept SyntaxError:\n    exec(compile(_c, '<notch>', 'exec'))\n";
            Command::new("python")
                .args(["-X", "utf8", "-c", py_boot, code])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .or_else(|_| {
                    Command::new("py")
                        .args(["-X", "utf8", "-c", py_boot, code])
                        .creation_flags(CREATE_NO_WINDOW)
                        .stdin(Stdio::null())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                })
                .map_err(|_| String::from(crate::i18n::t("Python bulunamadı (PATH üzerinde 'python' veya 'py' yok).", "Python not found ('python' or 'py' not in PATH).")))?
        }
        ConsoleEngine::Node => {
            let flag = if code.contains("console.") || code.contains(';') || code.contains("const ") || code.contains("let ") {
                "-e"
            } else {
                "-p"
            };
            Command::new("node")
                .args([flag, code])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|_| String::from(crate::i18n::t("Node.js bulunamadı (PATH üzerinde 'node' yok).", "Node.js not found ('node' not in PATH).")))?
        }
        ConsoleEngine::Math => unreachable!(),
    };

    let pid = child.id();
    if let Ok(mut guard) = shared.lock() {
        if guard.run_gen != my_gen {
            drop(guard);
            kill_process_tree(pid);
            return Ok((Vec::new(), Vec::new(), false));
        }
        guard.active_pid = Some(pid);
    }

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stdout_pipe {
            let _ = p.take(64 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stderr_pipe {
            let _ = p.take(32 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + Duration::from_secs(TIMEOUT_SECS);
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    kill_process_tree(pid);
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(35));
            }
            Err(_) => break,
        }
    }

    let out_raw = out_handle.join().unwrap_or_default();
    let err_raw = err_handle.join().unwrap_or_default();

    let out_lines: Vec<String> = out_raw
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.is_empty())
        .take(MAX_OUTPUT_LINES)
        .collect();

    let err_lines: Vec<String> = err_raw
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.is_empty())
        .take(MAX_OUTPUT_LINES / 2)
        .collect();

    Ok((out_lines, err_lines, timed_out))
}

// ============================================================================
// Pure-Rust 0ms Math / Hex / Bitwise Evaluator
// Supports: +, -, *, /, %, **, parentheses, 0xHEX, 0bBIN, <<, >>, &, ^, |, ~,
// constants: pi, e, kb, mb, gb
// ============================================================================

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        self.parse_bitor()
    }

    fn parse_bitor(&mut self) -> Result<f64, String> {
        let mut v = self.parse_bitxor()?;
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'|' {
                self.pos += 1;
                let r = self.parse_bitxor()?;
                v = ((v as i64) | (r as i64)) as f64;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_bitxor(&mut self) -> Result<f64, String> {
        let mut v = self.parse_bitand()?;
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'^' {
                self.pos += 1;
                let r = self.parse_bitand()?;
                v = ((v as i64) ^ (r as i64)) as f64;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_bitand(&mut self) -> Result<f64, String> {
        let mut v = self.parse_shift()?;
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'&' {
                self.pos += 1;
                let r = self.parse_shift()?;
                v = ((v as i64) & (r as i64)) as f64;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_shift(&mut self) -> Result<f64, String> {
        let mut v = self.parse_add()?;
        loop {
            self.skip_ws();
            if self.pos + 1 < self.bytes.len()
                && self.bytes[self.pos] == b'<'
                && self.bytes[self.pos + 1] == b'<'
            {
                self.pos += 2;
                let r = self.parse_add()?;
                v = ((v as i64).wrapping_shl(r as u32)) as f64;
            } else if self.pos + 1 < self.bytes.len()
                && self.bytes[self.pos] == b'>'
                && self.bytes[self.pos + 1] == b'>'
            {
                self.pos += 2;
                let r = self.parse_add()?;
                v = ((v as i64).wrapping_shr(r as u32)) as f64;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_add(&mut self) -> Result<f64, String> {
        let mut v = self.parse_mul()?;
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'+' {
                self.pos += 1;
                v += self.parse_mul()?;
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
                self.pos += 1;
                v -= self.parse_mul()?;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_mul(&mut self) -> Result<f64, String> {
        let mut v = self.parse_pow()?;
        loop {
            self.skip_ws();
            if self.pos < self.bytes.len()
                && self.bytes[self.pos] == b'*'
                && (self.pos + 1 >= self.bytes.len() || self.bytes[self.pos + 1] != b'*')
            {
                self.pos += 1;
                v *= self.parse_pow()?;
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'/' {
                self.pos += 1;
                let d = self.parse_pow()?;
                if d == 0.0 {
                    return Err(String::from(crate::i18n::t("Sıfıra bölme hatası", "Division by zero")));
                }
                v /= d;
            } else if self.pos < self.bytes.len() && self.bytes[self.pos] == b'%' {
                self.pos += 1;
                let d = self.parse_pow()?;
                if d == 0.0 {
                    return Err(String::from(crate::i18n::t("Sıfıra mod hatası", "Modulo by zero")));
                }
                v %= d;
            } else {
                break;
            }
        }
        Ok(v)
    }

    fn parse_pow(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        self.skip_ws();
        if self.pos + 1 < self.bytes.len()
            && self.bytes[self.pos] == b'*'
            && self.bytes[self.pos + 1] == b'*'
        {
            self.pos += 2;
            let exp = self.parse_pow()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        if self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'+' => {
                    self.pos += 1;
                    return self.parse_unary();
                }
                b'-' => {
                    self.pos += 1;
                    return Ok(-self.parse_unary()?);
                }
                b'~' => {
                    self.pos += 1;
                    return Ok((!(self.parse_unary()? as i64)) as f64);
                }
                _ => {}
            }
        }
        self.parse_atom()
    }

    fn parse_atom(&mut self) -> Result<f64, String> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err(String::from(crate::i18n::t("Beklenmeyen ifade sonu", "Unexpected end of expression")));
        }
        if self.bytes[self.pos] == b'(' {
            self.pos += 1;
            let val = self.parse_expr()?;
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b')' {
                return Err(String::from("Kapanmayan parantez ')'"));
            }
            self.pos += 1;
            return Ok(val);
        }

        // Hex 0x... or Binary 0b...
        if self.pos + 2 <= self.bytes.len() && self.bytes[self.pos] == b'0' {
            let next = self.bytes[self.pos + 1];
            if next == b'x' || next == b'X' {
                self.pos += 2;
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_hexdigit() || self.bytes[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                    .unwrap_or("")
                    .replace('_', "");
                let v = i64::from_str_radix(&raw, 16)
                    .map_err(|_| String::from(crate::i18n::t("Geçersiz hex sayı", "Invalid hex number")))?;
                return Ok(v as f64);
            } else if next == b'b' || next == b'B' {
                self.pos += 2;
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && matches!(self.bytes[self.pos], b'0' | b'1' | b'_')
                {
                    self.pos += 1;
                }
                let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                    .unwrap_or("")
                    .replace('_', "");
                let v = i64::from_str_radix(&raw, 2)
                    .map_err(|_| String::from(crate::i18n::t("Geçersiz ikilik (binary) sayı", "Invalid binary number")))?;
                return Ok(v as f64);
            }
        }

        // Decimal / Float
        if self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.' {
            let start = self.pos;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_digit()
                    || self.bytes[self.pos] == b'.'
                    || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                .unwrap_or("")
                .replace('_', "");
            return raw
                .parse::<f64>()
                .map_err(|_| format!("Geçersiz sayı: {raw}"));
        }

        // Named constants
        if self.bytes[self.pos].is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphanumeric() {
                self.pos += 1;
            }
            let ident = std::str::from_utf8(&self.bytes[start..self.pos])
                .unwrap_or("")
                .to_ascii_lowercase();
            return match ident.as_str() {
                "pi" => Ok(std::f64::consts::PI),
                "e" => Ok(std::f64::consts::E),
                "kb" => Ok(1024.0),
                "mb" => Ok(1024.0 * 1024.0),
                "gb" => Ok(1024.0 * 1024.0 * 1024.0),
                _ => Err(format!("Bilinmeyen sabit: {ident}")),
            };
        }

        Err(format!(
            "Beklenmeyen karakter: '{}'",
            self.bytes[self.pos] as char
        ))
    }
}

pub fn eval_math_expr(expr: &str) -> Result<String, String> {
    let mut parser = MathParser::new(expr);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(format!(
            "Beklenmeyen ifade devamı: '{}'",
            &expr[parser.pos..]
        ));
    }
    if !val.is_finite() {
        return Err(String::from(crate::i18n::t("Sonuç tanımsız / sonsuz", "Result is NaN / infinite")));
    }
    if val.fract() == 0.0 && val.abs() <= (i64::MAX as f64) {
        let iv = val as i64;
        if iv >= 0 {
            Ok(format!("= {iv}   (0x{iv:X} · 0b{iv:b})"))
        } else {
            Ok(format!("= {iv}   (-0x{:X})", iv.unsigned_abs()))
        }
    } else {
        let formatted = format!("{val:.8}");
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        Ok(format!("= {trimmed}"))
    }
}
