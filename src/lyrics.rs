//! Free, zero-API-key, time-synced lyrics fetcher powered by LRCLIB (`https://lrclib.net`).
//!
//! Uses Windows `WinHttp` directly (zero extra crates), caches up to 48 tracks in memory,
//! strips YouTube/Spotify noise tags like `(Official Video)` for higher match rates, and
//! parses both synced `.lrc` lines and plain fallback lyrics.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_LYRICS_UPDATE: u32 = WM_APP + 34;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LyricsData {
    #[default]
    Idle,
    Loading,
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    NotFound,
}

#[derive(Debug, Clone)]
struct TrackQuery {
    key: String,
    title: String,
    artist: String,
    duration_secs: u64,
}

struct SharedState {
    current_key: String,
    data: LyricsData,
    cache: HashMap<String, LyricsData>,
    offsets: HashMap<String, i64>,
    pending: Option<TrackQuery>,
}

fn offsets_file_path() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("AirNotch").join("lyrics_offsets.txt")
}

fn load_offsets() -> HashMap<String, i64> {
    let mut map = HashMap::new();
    if let Ok(content) = std::fs::read_to_string(offsets_file_path()) {
        for line in content.lines() {
            if let Some((k, v)) = line.rsplit_once('\t') {
                if let Ok(ms) = v.trim().parse::<i64>() {
                    map.insert(k.to_string(), ms.clamp(-5000, 5000));
                }
            }
        }
    }
    map
}

fn save_offsets(map: &HashMap<String, i64>) {
    let path = offsets_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut out = String::new();
    for (k, v) in map.iter().take(500) {
        if *v != 0 {
            let safe_k = k.replace(['\t', '\r', '\n'], " ");
            out.push_str(&format!("{safe_k}\t{v}\n"));
        }
    }
    let _ = std::fs::write(path, out);
}

pub struct LyricsController {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
}

impl LyricsController {
    pub fn start(hwnd: HWND) -> Self {
        let shared = Arc::new((
            Mutex::new(SharedState {
                current_key: String::new(),
                data: LyricsData::Idle,
                cache: HashMap::new(),
                offsets: load_offsets(),
                pending: None,
            }),
            Condvar::new(),
        ));

        let hwnd_raw = hwnd.0 as usize;
        let bg = Arc::clone(&shared);
        let _ = thread::Builder::new()
            .name("lyrics-worker".to_string())
            .spawn(move || worker_loop(hwnd_raw, bg));

        Self { shared }
    }

    pub fn request_track(&self, title: &str, artist: &str, duration_secs: u64) {
        let t = title.trim();
        let a = artist.trim();
        if t.is_empty() {
            let (lock, _) = &*self.shared;
            if let Ok(mut g) = lock.lock() {
                if !g.current_key.is_empty() {
                    g.current_key.clear();
                    g.data = LyricsData::Idle;
                    g.pending = None;
                }
            }
            return;
        }
        let key = format!("{}|{}", t.to_ascii_lowercase(), a.to_ascii_lowercase());
        let (lock, cv) = &*self.shared;
        if let Ok(mut g) = lock.lock() {
            if g.current_key == key {
                return;
            }
            g.current_key = key.clone();
            if let Some(cached) = g.cache.get(&key).cloned() {
                g.data = cached;
                g.pending = None;
                return;
            }
            g.data = LyricsData::Loading;
            g.pending = Some(TrackQuery {
                key,
                title: t.to_string(),
                artist: a.to_string(),
                duration_secs,
            });
            cv.notify_one();
        }
    }

    pub fn snapshot(&self) -> LyricsData {
        let (lock, _) = &*self.shared;
        lock.lock()
            .map(|g| g.data.clone())
            .unwrap_or(LyricsData::Idle)
    }

    pub fn current_offset_ms(&self) -> i64 {
        let (lock, _) = &*self.shared;
        lock.lock()
            .ok()
            .and_then(|g| g.offsets.get(&g.current_key).copied())
            .unwrap_or(0)
    }

    pub fn adjust_offset_ms(&self, delta_ms: i64) -> i64 {
        let (lock, _) = &*self.shared;
        let Ok(mut g) = lock.lock() else {
            return 0;
        };
        if g.current_key.is_empty() {
            return 0;
        }
        let key = g.current_key.clone();
        let next = if delta_ms == 0 {
            0
        } else {
            (g.offsets.get(&key).copied().unwrap_or(0) + delta_ms).clamp(-5000, 5000)
        };
        if next == 0 {
            g.offsets.remove(&key);
        } else {
            g.offsets.insert(key, next);
        }
        let copy = g.offsets.clone();
        drop(g);
        save_offsets(&copy);
        next
    }
}

fn worker_loop(hwnd_raw: usize, shared: Arc<(Mutex<SharedState>, Condvar)>) {
    let (lock, cv) = &*shared;
    loop {
        let query = {
            let Ok(mut g) = lock.lock() else {
                break;
            };
            while g.pending.is_none() {
                g = match cv.wait(g) {
                    Ok(guard) => guard,
                    Err(e) => e.into_inner(),
                };
            }
            g.pending.take()
        };
        let Some(q) = query else {
            continue;
        };

        let fetched = fetch_lrclib(&q.title, &q.artist, q.duration_secs);

        if let Ok(mut g) = lock.lock() {
            if g.cache.len() >= 48 {
                if let Some(first_k) = g.cache.keys().next().cloned() {
                    g.cache.remove(&first_k);
                }
            }
            g.cache.insert(q.key.clone(), fetched.clone());
            if g.current_key == q.key {
                g.data = fetched;
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_LYRICS_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }
}

/// Find the currently active lyric line index for `pos_ms` (with a subtle +120 ms lead for visual smoothness).
pub fn active_line_index(lines: &[LyricLine], pos_ms: u64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let adj = pos_ms.saturating_add(120);
    let mut best = None;
    for (i, line) in lines.iter().enumerate() {
        if line.time_ms <= adj {
            best = Some(i);
        } else {
            break;
        }
    }
    best
}

/// Strip noisy suffixes commonly appended on YouTube / Spotify titles to improve LRCLIB match rates.
pub fn clean_track_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for sep in [" | ", " - Official", " (Official", " [Official", " (Lyrics", " [Lyrics", " (Audio", " [Audio", " (Music Video", " (HD)", " (4K)", " (Visualizer"] {
        if let Some(pos) = s.to_ascii_lowercase().find(&sep.to_ascii_lowercase()) {
            s.truncate(pos);
        }
    }
    // Also strip trailing "(feat. ...)" / "(with ...)" if title gets cleaner
    for sep in [" (feat.", " (ft.", " [feat.", " (with "] {
        if let Some(pos) = s.to_ascii_lowercase().find(sep) {
            if pos >= 2 {
                s.truncate(pos);
            }
        }
    }
    s.trim().to_string()
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    for row in raw.lines() {
        let mut rest = row.trim();
        let mut timestamps: Vec<u64> = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..close_idx];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                timestamps.push(ms);
                rest = after_open[close_idx + 1..].trim_start();
            } else {
                // Metadata tag like [ar:...] or [ti:...]
                timestamps.clear();
                rest = "";
                break;
            }
        }
        let text = rest.trim();
        if !timestamps.is_empty() && !text.is_empty() {
            for ms in timestamps {
                lines.push(LyricLine {
                    time_ms: ms,
                    text: text.to_string(),
                });
            }
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let mut parts = tag.split(':');
    let mins: u64 = parts.next()?.trim().parse().ok()?;
    let sec_part = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let (secs, frac_ms) = if let Some((s, f)) = sec_part.split_once('.') {
        let sv: u64 = s.parse().ok()?;
        let fv: u64 = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (sv, fv)
    } else {
        (sec_part.parse::<u64>().ok()?, 0)
    };
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}

fn fetch_lrclib(title: &str, artist: &str, duration_secs: u64) -> LyricsData {
    let clean_t = clean_track_title(title);
    let clean_a = artist.replace(" - Topic", "").trim().to_string();

    // 1. Exact endpoint
    let mut path = format!(
        "/api/get?track_name={}&artist_name={}",
        crate::logger::url_encode_query(&clean_t),
        crate::logger::url_encode_query(&clean_a)
    );
    if duration_secs > 10 && duration_secs < 3600 {
        path.push_str(&format!("&duration={duration_secs}"));
    }
    if let Some(body) = https_get_utf8("lrclib.net", &path) {
        if let Some(parsed) = parse_lrclib_object(&body) {
            return parsed;
        }
    }

    // 2. Fallback search endpoint (handles YouTube "Artist - Title" formats)
    let q = if clean_a.is_empty() {
        clean_t
    } else {
        format!("{clean_a} {clean_t}")
    };
    let search_path = format!("/api/search?q={}", crate::logger::url_encode_query(&q));
    if let Some(body) = https_get_utf8("lrclib.net", &search_path) {
        // Parse the first object that contains syncedLyrics, otherwise first with plainLyrics
        if let Some(pos) = body.find("\"syncedLyrics\":\"") {
            if let Some(synced) = extract_json_escaped_string(&body[pos..], "syncedLyrics") {
                let lrc = parse_lrc(&synced);
                if !lrc.is_empty() {
                    return LyricsData::Synced(lrc);
                }
            }
        }
        if let Some(pos) = body.find("\"plainLyrics\":\"") {
            if let Some(plain) = extract_json_escaped_string(&body[pos..], "plainLyrics") {
                let rows: Vec<String> = plain
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if !rows.is_empty() {
                    return LyricsData::Plain(rows);
                }
            }
        }
    }

    LyricsData::NotFound
}

fn parse_lrclib_object(body: &str) -> Option<LyricsData> {
    if let Some(synced) = extract_json_escaped_string(body, "syncedLyrics") {
        let lrc = parse_lrc(&synced);
        if !lrc.is_empty() {
            return Some(LyricsData::Synced(lrc));
        }
    }
    if let Some(plain) = extract_json_escaped_string(body, "plainLyrics") {
        let rows: Vec<String> = plain
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if !rows.is_empty() {
            return Some(LyricsData::Plain(rows));
        }
    }
    None
}

fn extract_json_escaped_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":");
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        hex.push(chars.next()?);
                    }
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                    }
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

fn https_get_utf8(host: &str, path: &str) -> Option<String> {
    unsafe {
        let ua: Vec<u16> = "AirNotch/2.1.0 (https://github.com/Airbench/AirNotch)\0"
            .encode_utf16()
            .collect();
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(h_session, 3000, 3500, 3500, 4500);
        let host_w: Vec<u16> = format!("{host}\0").encode_utf16().collect();
        let h_conn = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), 443, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }
        let path_w: Vec<u16> = format!("{path}\0").encode_utf16().collect();
        let h_req = WinHttpOpenRequest(
            h_conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(h_req),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                (&policy as *const u32) as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );
        let mut buf: Vec<u8> = Vec::new();
        let max_bytes: usize = 512 * 1024;
        let mut ok = WinHttpSendRequest(h_req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();
        if ok {
            let mut status: u32 = 0;
            let mut sz = std::mem::size_of::<u32>() as u32;
            ok = WinHttpQueryHeaders(
                h_req,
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
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let take = (avail as usize).min(max_bytes.saturating_sub(buf.len()));
                if take == 0 {
                    break;
                }
                let mut chunk = vec![0u8; take];
                let mut read = 0u32;
                if WinHttpReadData(h_req, chunk.as_mut_ptr() as *mut _, take as u32, &mut read)
                    .is_err()
                    || read == 0
                {
                    break;
                }
                buf.extend_from_slice(&chunk[..read as usize]);
            }
        }
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);
        if buf.is_empty() {
            None
        } else {
            String::from_utf8(buf).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lrc_and_finds_active_line() {
        let sample = "[ti:Test]\n[00:12.50] First line\n[00:18.00][01:00.250] Chorus line\n";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, 12_500);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[2].time_ms, 60_250);

        assert_eq!(active_line_index(&lines, 5_000), None);
        assert_eq!(active_line_index(&lines, 13_000), Some(0));
        assert_eq!(active_line_index(&lines, 18_500), Some(1));
        assert_eq!(active_line_index(&lines, 65_000), Some(2));
    }

    #[test]
    fn cleans_youtube_and_spotify_title_noise() {
        assert_eq!(
            clean_track_title("Bulletproof (with XYLØ) (Official Video)"),
            "Bulletproof"
        );
        assert_eq!(
            clean_track_title("Unstoppable [Official Audio]"),
            "Unstoppable"
        );
    }
}
