use crate::logger;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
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
const MAX_DIB_DIM: u32 = 8192;
const MAX_DIB_PIXELS: u64 = 33_554_432;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidatedDib {
    pub w: u32,
    pub h: u32,
    pub bpp: u16,
    pub top_down: bool,
    pub pixel_off: usize,
    pub stride: usize,
}

/// Strictly validates a CF_DIB header using unaligned reads and checked arithmetic so
/// malformed/oversized clipboard bitmaps can never overflow, read out of bounds, or OOM.
pub fn validate_dib_header(dib: &[u8]) -> Option<ValidatedDib> {
    let min_hdr = std::mem::size_of::<BITMAPINFOHEADER>();
    if dib.len() < min_hdr {
        return None;
    }
    let hdr = unsafe { std::ptr::read_unaligned(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let header_sz = hdr.biSize as usize;
    if header_sz < min_hdr || header_sz > dib.len() {
        return None;
    }
    if hdr.biWidth <= 0 {
        return None;
    }
    let w = hdr.biWidth as u32;
    let h_signed = hdr.biHeight.checked_abs()?;
    if h_signed <= 0 {
        return None;
    }
    let h = h_signed as u32;
    if w > MAX_DIB_DIM || h > MAX_DIB_DIM {
        return None;
    }
    if (w as u64).checked_mul(h as u64)? > MAX_DIB_PIXELS {
        return None;
    }
    let bpp = hdr.biBitCount;
    if bpp != 24 && bpp != 32 {
        return None;
    }
    let extra_masks = if hdr.biCompression == 3 && header_sz == 40 {
        12usize
    } else {
        0usize
    };
    let pixel_off = header_sz.checked_add(extra_masks)?;
    let stride = (((w as usize).checked_mul(bpp as usize)?.checked_add(31)?) / 32).checked_mul(4)?;
    let total_img = (h as usize).checked_mul(stride)?;
    if pixel_off.checked_add(total_img)? > dib.len() {
        return None;
    }
    Some(ValidatedDib {
        w,
        h,
        bpp,
        top_down: hdr.biHeight < 0,
        pixel_off,
        stride,
    })
}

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
    fmt_viewer_ignore: u32,
    ignore_until: Option<Instant>,
    pub copied_feedback: Option<(u64, Instant)>,
    pub scroll_offset: usize,
}

impl ClipboardHistory {
    pub fn start(hwnd: HWND) -> Self {
        let (listening, fmt_exclude_monitor, fmt_can_history, fmt_viewer_ignore) = unsafe {
            let ok = AddClipboardFormatListener(hwnd).is_ok();
            let f1 = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            let f2 = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            let f3 = RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"));
            if ok {
                logger::info("clipboard", "Pano geçmişi dinleyicisi başlatıldı (şifre koruması aktif).");
            } else {
                logger::warn("clipboard", "AddClipboardFormatListener başarısız oldu.");
            }
            (ok, f1, f2, f3)
        };

        let mut hist = Self {
            hwnd,
            entries: Vec::new(),
            listening,
            fmt_exclude_monitor,
            fmt_can_history,
            fmt_viewer_ignore,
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
            if (self.fmt_exclude_monitor != 0
                && IsClipboardFormatAvailable(self.fmt_exclude_monitor).is_ok())
                || (self.fmt_viewer_ignore != 0
                    && IsClipboardFormatAvailable(self.fmt_viewer_ignore).is_ok())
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
                    if !ptr.is_null() {
                        if GlobalSize(hmem) >= 4 {
                            let flag = std::ptr::read_unaligned(ptr as *const u32);
                            if flag == 0 {
                                blocked = true;
                            }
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
                time_label: String::from(crate::i18n::t("Sabit", "Pinned")),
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
    crate::winutil::app_data_dir().join("clipboard_pins.txt")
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
    let wide = crate::winutil::to_wide_null(text);
    let bytes = wide.len() * 2;
    let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
        return false;
    };
    let ptr = GlobalLock(hmem);
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
    let _ = GlobalUnlock(hmem);
    if SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok() {
        true
    } else {
        let _ = GlobalFree(hmem);
        false
    }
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

    let v = validate_dib_header(&dib)?;

    // Downsample to a crisp 36x24 premultiplied BGRA thumbnail
    let tw = 36u32;
    let th = 24u32;
    let mut thumb = vec![0u8; (tw * th * 4) as usize];
    let bytes_per_px = (v.bpp / 8) as usize;

    for ty in 0..th {
        let sy = ((ty as u64 * v.h as u64) / th as u64).min(v.h as u64 - 1) as usize;
        let row_idx = if v.top_down { sy } else { (v.h as usize - 1) - sy };
        let row_start = v.pixel_off + row_idx * v.stride;
        for tx in 0..tw {
            let sx = ((tx as u64 * v.w as u64) / tw as u64).min(v.w as u64 - 1) as usize;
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

    Some((dib, tw, th, thumb, format!("{}×{}", v.w, v.h)))
}

fn save_dib_as_bmp(dib: &[u8], path: &std::path::Path) -> bool {
    let Some(v) = validate_dib_header(dib) else {
        return false;
    };
    let Some(pixel_off) = 14usize.checked_add(v.pixel_off).and_then(|x| u32::try_from(x).ok()) else {
        return false;
    };
    let Some(file_sz) = 14usize.checked_add(dib.len()).and_then(|x| u32::try_from(x).ok()) else {
        return false;
    };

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

    let Some(v) = validate_dib_header(dib) else {
        return false;
    };
    let w = v.w;
    let h = v.h;
    let bytes_per_px = (v.bpp / 8) as usize;
    let Some(bgra_len) = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return false;
    };

    let mut bgra = vec![0u8; bgra_len];
    for y in 0..h as usize {
        let row_idx = if v.top_down { y } else { (h as usize - 1) - y };
        let row_start = v.pixel_off + row_idx * v.stride;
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
        let _ = GlobalFree(hmem);
        return false;
    }
    std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr as *mut u8, dib.len());
    let _ = GlobalUnlock(hmem);
    if SetClipboardData(CF_DIB, HANDLE(hmem.0)).is_ok() {
        true
    } else {
        let _ = GlobalFree(hmem);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dib_bytes(w: i32, h: i32, bpp: u16, extra_pixel_bytes: usize) -> Vec<u8> {
        let hdr = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: h,
            biPlanes: 1,
            biBitCount: bpp,
            biCompression: 0,
            ..Default::default()
        };
        let mut out = Vec::with_capacity(40 + extra_pixel_bytes);
        let hdr_slice = unsafe {
            std::slice::from_raw_parts(
                &hdr as *const BITMAPINFOHEADER as *const u8,
                std::mem::size_of::<BITMAPINFOHEADER>(),
            )
        };
        out.extend_from_slice(hdr_slice);
        out.resize(40 + extra_pixel_bytes, 0);
        out
    }

    #[test]
    fn dib_validation_rejects_oom_overflow_and_i32_min() {
        // 32000x32000 OOM bomb
        assert!(validate_dib_header(&make_dib_bytes(32000, 32000, 32, 64)).is_none());
        // Integer overflow width
        assert!(validate_dib_header(&make_dib_bytes(0x1000_0000, 1, 32, 64)).is_none());
        // i32::MIN height (checked_abs must reject cleanly)
        assert!(validate_dib_header(&make_dib_bytes(4, i32::MIN, 32, 64)).is_none());
        // Valid 2x2 32bpp DIB
        let ok = validate_dib_header(&make_dib_bytes(2, -2, 32, 16)).expect("valid 2x2");
        assert_eq!((ok.w, ok.h, ok.top_down), (2, 2, true));
    }
}
