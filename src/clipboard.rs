use crate::logger;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::SystemInformation::GetLocalTime;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const MAX_UNPINNED: usize = 20;

static NEXT_CLIP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub enum ClipContent {
    Text(String),
    Image {
        dib_bytes: Vec<u8>,
        thumb_w: u32,
        thumb_h: u32,
        thumb_bgra: Vec<u8>,
    },
}

#[derive(Clone)]
pub struct ClipEntry {
    pub id: u64,
    pub content: ClipContent,
    pub preview: String,
    pub time_label: String,
    pub pinned: bool,
}

pub struct ClipboardHistory {
    hwnd: HWND,
    entries: Vec<ClipEntry>,
    listening: bool,
    fmt_exclude_monitor: u32,
    fmt_can_history: u32,
    ignore_until: Option<Instant>,
    pub copied_feedback: Option<(u64, Instant)>,
    pub scroll_offset: usize,
}

impl ClipboardHistory {
    pub fn start(hwnd: HWND) -> Self {
        let (listening, fmt_exclude_monitor, fmt_can_history) = unsafe {
            let ok = AddClipboardFormatListener(hwnd).is_ok();
            let f1 = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            let f2 = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            if ok {
                logger::info("clipboard", "Pano geçmişi dinleyicisi başlatıldı (şifre koruması aktif).");
            } else {
                logger::warn("clipboard", "AddClipboardFormatListener başarısız oldu.");
            }
            (ok, f1, f2)
        };

        let mut hist = Self {
            hwnd,
            entries: Vec::new(),
            listening,
            fmt_exclude_monitor,
            fmt_can_history,
            ignore_until: None,
            copied_feedback: None,
            scroll_offset: 0,
        };
        hist.load_pins();
        hist
    }

    pub fn entries(&self) -> &[ClipEntry] {
        &self.entries
    }

    /// Saves a captured clipboard image (`clip_id`) to `dest_dir` as a lossless PNG (via WIC)
    /// or BMP fallback, returning the saved file path.
    pub fn save_image_file(&self, clip_id: u64, dest_dir: &std::path::Path) -> Option<PathBuf> {
        let dib = self.entries.iter().find_map(|e| {
            if e.id == clip_id {
                if let ClipContent::Image { ref dib_bytes, .. } = e.content {
                    return Some(dib_bytes.as_slice());
                }
            }
            None
        })?;
        let _ = std::fs::create_dir_all(dest_dir);
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let stamp = format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
        );
        let png_path = dest_dir.join(format!("EkranGoruntusu_{stamp}.png"));
        if save_dib_as_png(dib, &png_path) {
            return Some(png_path);
        }
        let bmp_path = dest_dir.join(format!("EkranGoruntusu_{stamp}.bmp"));
        if save_dib_as_bmp(dib, &bmp_path) {
            return Some(bmp_path);
        }
        None
    }

    pub fn scroll(&mut self, delta: i32, filtered_len: usize) {
        if filtered_len <= 3 {
            self.scroll_offset = 0;
            return;
        }
        let max_off = filtered_len.saturating_sub(3);
        if delta < 0 {
            self.scroll_offset = (self.scroll_offset + 1).min(max_off);
        } else if delta > 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(1);
        }
    }

    pub fn active_copied_id(&mut self) -> Option<u64> {
        if let Some((id, until)) = self.copied_feedback {
            if Instant::now() < until {
                return Some(id);
            }
            self.copied_feedback = None;
        }
        None
    }

    /// Called when `WM_CLIPBOARDUPDATE` arrives on the UI thread.
    /// Returns `Some((clip_id, thumb_w, thumb_h))` if a new screenshot/image was captured.
    pub fn on_clipboard_update(&mut self) -> Option<(u64, u32, u32)> {
        if let Some(until) = self.ignore_until {
            if Instant::now() < until {
                return None;
            }
            self.ignore_until = None;
        }

        unsafe {
            // Security filter: never capture passwords / sensitive entries
            if self.fmt_exclude_monitor != 0
                && IsClipboardFormatAvailable(self.fmt_exclude_monitor).is_ok()
            {
                logger::info("clipboard", "Hassas pano içeriği (şifre) filtrelendi.");
                return None;
            }

            if OpenClipboard(self.hwnd).is_err() {
                return None;
            }

            // Also check CanIncludeInClipboardHistory == 0 (Windows Password Manager flag)
            if self.fmt_can_history != 0 && IsClipboardFormatAvailable(self.fmt_can_history).is_ok() {
                if let Ok(h) = GetClipboardData(self.fmt_can_history) {
                    let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
                    let ptr = GlobalLock(hmem);
                    let mut blocked = false;
                    if !ptr.is_null() && GlobalSize(hmem) >= 4 {
                        let flag = *(ptr as *const u32);
                        if flag == 0 {
                            blocked = true;
                        }
                        let _ = GlobalUnlock(hmem);
                    }
                    if blocked {
                        let _ = CloseClipboard();
                        logger::info("clipboard", "CanIncludeInClipboardHistory=0 içeriği atlandı.");
                        return None;
                    }
                }
            }

            let captured = if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                read_clipboard_text().map(|text| (ClipContent::Text(text.clone()), make_text_preview(&text)))
            } else if IsClipboardFormatAvailable(CF_DIB).is_ok() {
                read_clipboard_dib().map(|(dib, tw, th, bgra, label)| {
                    (
                        ClipContent::Image {
                            dib_bytes: dib,
                            thumb_w: tw,
                            thumb_h: th,
                            thumb_bgra: bgra,
                        },
                        format!("{} ({})", crate::i18n::t("Ekran Görüntüsü", "Screenshot"), label),
                    )
                })
            } else {
                None
            };

            let _ = CloseClipboard();

            if let Some((content, preview)) = captured {
                let img_dims = match &content {
                    ClipContent::Image {
                        thumb_w, thumb_h, ..
                    } => Some((*thumb_w, *thumb_h)),
                    _ => None,
                };
                let new_id = self.push_entry(content, preview);
                if let (Some(id), Some((tw, th))) = (new_id, img_dims) {
                    return Some((id, tw, th));
                }
            }
        }
        None
    }

    fn push_entry(&mut self, content: ClipContent, preview: String) -> Option<u64> {
        let time_label = current_hhmm();

        // Deduplicate identical text by moving existing item to the top of its section
        if let ClipContent::Text(ref new_t) = content {
            if new_t.trim().is_empty() {
                return None;
            }
            if let Some(pos) = self.entries.iter().position(|e| {
                matches!(&e.content, ClipContent::Text(t) if t == new_t)
            }) {
                let mut existing = self.entries.remove(pos);
                existing.time_label = time_label;
                if existing.pinned {
                    self.entries.insert(0, existing);
                } else {
                    let insert_at = self.entries.iter().take_while(|e| e.pinned).count();
                    self.entries.insert(insert_at, existing);
                }
                return None;
            }
        }

        let new_id = NEXT_CLIP_ID.fetch_add(1, Ordering::Relaxed);
        let entry = ClipEntry {
            id: new_id,
            content,
            preview,
            time_label,
            pinned: false,
        };

        let insert_at = self.entries.iter().take_while(|e| e.pinned).count();
        self.entries.insert(insert_at, entry);

        // Trim unpinned history to MAX_UNPINNED
        let mut unpinned_count = 0usize;
        self.entries.retain(|e| {
            if e.pinned {
                true
            } else {
                unpinned_count += 1;
                unpinned_count <= MAX_UNPINNED
            }
        });
        Some(new_id)
    }

    /// Copies the entry at `index` back onto the Windows clipboard.
    pub fn copy_back(&mut self, index: usize) -> bool {
        let Some(entry) = self.entries.get(index).cloned() else {
            return false;
        };
        let ok = unsafe {
            if OpenClipboard(self.hwnd).is_err() {
                return false;
            }
            let _ = EmptyClipboard();
            let res = match &entry.content {
                ClipContent::Text(s) => write_clipboard_text(s),
                ClipContent::Image { dib_bytes, .. } => write_clipboard_dib(dib_bytes),
            };
            let _ = CloseClipboard();
            res
        };
        if ok {
            self.ignore_until = Some(Instant::now() + Duration::from_millis(400));
            self.copied_feedback = Some((entry.id, Instant::now() + Duration::from_millis(1200)));
        }
        ok
    }

    pub fn toggle_pin(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        let mut item = self.entries.remove(index);
        item.pinned = !item.pinned;
        if item.pinned {
            self.entries.insert(0, item);
        } else {
            let insert_at = self.entries.iter().take_while(|e| e.pinned).count();
            self.entries.insert(insert_at, item);
        }
        self.save_pins();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.entries.len() {
            let was_pinned = self.entries[index].pinned;
            self.entries.remove(index);
            if self.scroll_offset > 0 && self.scroll_offset + 3 > self.entries.len() {
                self.scroll_offset = self.entries.len().saturating_sub(3);
            }
            if was_pinned {
                self.save_pins();
            }
        }
    }

    /// Clears all unpinned items while preserving pinned favorites.
    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
        self.scroll_offset = 0;
    }

    pub fn set_plain_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        unsafe {
            if OpenClipboard(self.hwnd).is_err() {
                return false;
            }
            let _ = EmptyClipboard();
            let ok = write_clipboard_text(text);
            let _ = CloseClipboard();
            ok
        }
    }

    pub fn get_plain_text(&self) -> Option<String> {
        unsafe {
            if OpenClipboard(self.hwnd).is_err() {
                return None;
            }
            let txt = read_clipboard_text();
            let _ = CloseClipboard();
            txt
        }
    }

    fn save_pins(&self) {
        let path = pins_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::new();
        for e in &self.entries {
            if e.pinned {
                if let ClipContent::Text(ref t) = e.content {
                    // Escape newlines so each pinned item is cleanly 1 line
                    let esc = t.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "");
                    out.push_str(&esc);
                    out.push('\n');
                }
            }
        }
        let _ = fs::write(path, out);
    }

    fn load_pins(&mut self) {
        let Ok(text) = fs::read_to_string(pins_file_path()) else {
            return;
        };
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let unescaped = unescape_pin(line);
            if unescaped.trim().is_empty() {
                continue;
            }
            let preview = make_text_preview(&unescaped);
            self.entries.push(ClipEntry {
                id: NEXT_CLIP_ID.fetch_add(1, Ordering::Relaxed),
                content: ClipContent::Text(unescaped),
                preview,
                time_label: String::from("Sabit"),
                pinned: true,
            });
        }
    }
}

impl Drop for ClipboardHistory {
    fn drop(&mut self) {
        if self.listening {
            unsafe {
                let _ = RemoveClipboardFormatListener(self.hwnd);
            }
        }
    }
}

fn unescape_pin(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn pins_file_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("AirNotch").join("clipboard_pins.txt")
}

fn current_hhmm() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

fn make_text_preview(text: &str) -> String {
    let compact: String = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    for (i, ch) in compact.chars().enumerate() {
        if i >= 64 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

unsafe fn read_clipboard_text() -> Option<String> {
    let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
    let ptr = GlobalLock(hmem) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let max_u16 = (GlobalSize(hmem) / 2).min(64 * 1024);
    let mut len = 0usize;
    while len < max_u16 && *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    let text = String::from_utf16_lossy(slice);
    let _ = GlobalUnlock(hmem);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

unsafe fn write_clipboard_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
        return false;
    };
    let ptr = GlobalLock(hmem);
    if ptr.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
    let _ = GlobalUnlock(hmem);
    SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok()
}

unsafe fn read_clipboard_dib() -> Option<(Vec<u8>, u32, u32, Vec<u8>, String)> {
    let handle = GetClipboardData(CF_DIB).ok()?;
    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
    let size = GlobalSize(hmem);
    if size < std::mem::size_of::<BITMAPINFOHEADER>() || size > 16 * 1024 * 1024 {
        return None;
    }
    let ptr = GlobalLock(hmem) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let dib = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(hmem);

    let hdr = &*(dib.as_ptr() as *const BITMAPINFOHEADER);
    let w = hdr.biWidth.unsigned_abs();
    let h = hdr.biHeight.unsigned_abs();
    let bpp = hdr.biBitCount;
    if w == 0 || h == 0 || (bpp != 24 && bpp != 32) {
        return None;
    }

    let header_sz = hdr.biSize as usize;
    let extra_masks = if hdr.biCompression == 3 && header_sz == 40 {
        12
    } else {
        0
    };
    let pixel_off = header_sz + extra_masks;
    if pixel_off >= dib.len() {
        return None;
    }

    let stride = (((w * bpp as u32) + 31) / 32 * 4) as usize;
    let top_down = hdr.biHeight < 0;

    // Downsample to a crisp 36x24 premultiplied BGRA thumbnail
    let tw = 36u32;
    let th = 24u32;
    let mut thumb = vec![0u8; (tw * th * 4) as usize];
    let bytes_per_px = (bpp / 8) as usize;

    for ty in 0..th {
        let sy = ((ty as u64 * h as u64) / th as u64).min(h as u64 - 1) as usize;
        let row_idx = if top_down { sy } else { (h as usize - 1) - sy };
        let row_start = pixel_off + row_idx * stride;
        for tx in 0..tw {
            let sx = ((tx as u64 * w as u64) / tw as u64).min(w as u64 - 1) as usize;
            let src = row_start + sx * bytes_per_px;
            let dst = ((ty * tw + tx) * 4) as usize;
            if src + bytes_per_px <= dib.len() {
                thumb[dst] = dib[src];
                thumb[dst + 1] = dib[src + 1];
                thumb[dst + 2] = dib[src + 2];
                thumb[dst + 3] = 255;
            }
        }
    }

    Some((dib, tw, th, thumb, format!("{}×{}", w, h)))
}

fn save_dib_as_bmp(dib: &[u8], path: &std::path::Path) -> bool {
    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return false;
    }
    let hdr = unsafe { &*(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let header_sz = hdr.biSize as usize;
    let extra_masks = if hdr.biCompression == 3 && header_sz == 40 {
        12
    } else {
        0
    };
    let pixel_off = (14 + header_sz + extra_masks) as u32;
    let file_sz = (14 + dib.len()) as u32;

    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_sz.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pixel_off.to_le_bytes());
    out.extend_from_slice(dib);
    std::fs::write(path, out).is_ok()
}

pub fn save_dib_as_png(dib: &[u8], path: &std::path::Path) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
        IWICImagingFactory, WICBitmapEncoderNoCache,
    };
    use windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return false;
    }
    let hdr = unsafe { &*(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let w = hdr.biWidth.unsigned_abs();
    let h = hdr.biHeight.unsigned_abs();
    let bpp = hdr.biBitCount;
    if w == 0 || h == 0 || (bpp != 24 && bpp != 32) {
        return false;
    }
    let header_sz = hdr.biSize as usize;
    let extra_masks = if hdr.biCompression == 3 && header_sz == 40 {
        12
    } else {
        0
    };
    let pixel_off = header_sz + extra_masks;
    if pixel_off >= dib.len() {
        return false;
    }
    let src_stride = (((w * bpp as u32) + 31) / 32 * 4) as usize;
    let top_down = hdr.biHeight < 0;
    let bytes_per_px = (bpp / 8) as usize;

    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        let row_idx = if top_down { y } else { (h as usize - 1) - y };
        let row_start = pixel_off + row_idx * src_stride;
        for x in 0..w as usize {
            let src = row_start + x * bytes_per_px;
            let dst = (y * w as usize + x) * 4;
            if src + bytes_per_px <= dib.len() {
                bgra[dst] = dib[src];
                bgra[dst + 1] = dib[src + 1];
                bgra[dst + 2] = dib[src + 2];
                bgra[dst + 3] = 255;
            }
        }
    }

    unsafe {
        let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        let Ok(stream) = factory.CreateStream() else {
            return false;
        };
        let path_h = HSTRING::from(path.as_os_str());
        if stream
            .InitializeFromFilename(&path_h, FILE_GENERIC_WRITE.0)
            .is_err()
        {
            return false;
        }
        let Ok(encoder) = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) else {
            return false;
        };
        if encoder.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut frame = None;
        let mut props = None;
        if encoder.CreateNewFrame(&mut frame, &mut props).is_err() {
            return false;
        }
        let Some(frame) = frame else {
            return false;
        };
        if frame.Initialize(props.as_ref()).is_err() {
            return false;
        }
        if frame.SetSize(w, h).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        if frame.SetPixelFormat(&mut fmt).is_err() {
            return false;
        }
        if frame.WritePixels(h, w * 4, &bgra).is_err() {
            return false;
        }
        if frame.Commit().is_err() {
            return false;
        }
        encoder.Commit().is_ok()
    }
}

pub fn copy_text_to_clipboard(text: &str) -> bool {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let res = write_clipboard_text(text);
        let _ = CloseClipboard();
        res
    }
}

pub fn set_clipboard_dib(dib: &[u8]) -> bool {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = write_clipboard_dib(dib);
        let _ = CloseClipboard();
        ok
    }
}

unsafe fn write_clipboard_dib(dib: &[u8]) -> bool {
    let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, dib.len()) else {
        return false;
    };
    let ptr = GlobalLock(hmem);
    if ptr.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr as *mut u8, dib.len());
    let _ = GlobalUnlock(hmem);
    SetClipboardData(CF_DIB, HANDLE(hmem.0)).is_ok()
}
