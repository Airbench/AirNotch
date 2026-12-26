use crate::clipboard;
use crate::logger;
use crate::shelf::ShelfItem;
use crate::winutil::{self, ComGuard};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::SystemInformation::GetLocalTime;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_BASE64_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropActionKind {
    ToJpg,
    ToPng,
    ImagesToPdf,
    MakeZip,
    CopyBase64,
    CopyPath,
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_image_path(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "tif" | "tiff"
    )
}

/// Returns up to 4 context-aware 1-click actions for the current File Shelf items.
pub fn available_actions(items: &[ShelfItem]) -> Vec<(&'static str, DropActionKind)> {
    let mut actions = Vec::new();
    let has_img = items.iter().any(|it| is_image_path(&it.path));
    let has_non_jpg_img = items
        .iter()
        .any(|it| is_image_path(&it.path) && !matches!(ext_lower(&it.path).as_str(), "jpg" | "jpeg"));
    let has_non_png_img = items
        .iter()
        .any(|it| is_image_path(&it.path) && ext_lower(&it.path) != "png");

    if has_non_jpg_img {
        actions.push(("→ JPG", DropActionKind::ToJpg));
    }
    if has_non_png_img {
        actions.push(("→ PNG", DropActionKind::ToPng));
    }
    if has_img {
        actions.push(("→ PDF", DropActionKind::ImagesToPdf));
    }
    actions.push((crate::i18n::t("ZIP Yap", "Make ZIP"), DropActionKind::MakeZip));

    if actions.len() < 4 {
        let small_single = items.len() == 1
            && items[0]
                .path
                .metadata()
                .map(|m| m.is_file() && m.len() <= 5 * 1024 * 1024)
                .unwrap_or(false);
        if small_single {
            actions.push(("Base64", DropActionKind::CopyBase64));
        } else {
            actions.push((crate::i18n::t("Yol Kopyala", "Copy Path"), DropActionKind::CopyPath));
        }
    }
    if actions.len() < 4 && !actions.iter().any(|(_, k)| *k == DropActionKind::CopyPath) {
        actions.push((crate::i18n::t("Yol Kopyala", "Copy Path"), DropActionKind::CopyPath));
    }
    actions.truncate(4);
    actions
}

/// Converts all image files in `paths` to JPG (`to_jpeg = true`) or PNG (`to_jpeg = false`)
/// via native Windows WIC, saving each next to its source file.
pub fn convert_images(paths: &[PathBuf], to_jpeg: bool) -> Vec<PathBuf> {
    let mut outputs = Vec::new();
    let _com = ComGuard::init_mta();
    let ext = if to_jpeg { "jpg" } else { "png" };
    for src in paths {
        if !is_image_path(src) {
            continue;
        }
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gorsel");
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let mut dst = parent.join(format!("{stem}.{ext}"));
        if dst == *src {
            dst = parent.join(format!("{stem}_converted.{ext}"));
        }
        if convert_single_image_wic(src, &dst, to_jpeg) {
            logger::info(
                "drop",
                format!("Görsel dönüştürüldü: {} -> {}", src.display(), dst.display()),
            );
            outputs.push(dst);
        }
    }
    outputs
}

fn convert_single_image_wic(src: &Path, dst: &Path, to_jpeg: bool) -> bool {
    unsafe {
        let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        let src_h = HSTRING::from(src.as_os_str());
        let Ok(decoder) = factory.CreateDecoderFromFilename(
            &src_h,
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        ) else {
            return false;
        };
        let Ok(src_frame) = decoder.GetFrame(0) else {
            return false;
        };
        let Ok(converter) = factory.CreateFormatConverter() else {
            return false;
        };
        let target_px = if to_jpeg {
            GUID_WICPixelFormat24bppBGR
        } else {
            GUID_WICPixelFormat32bppBGRA
        };
        if converter
            .Initialize(
                &src_frame,
                &target_px,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .is_err()
        {
            return false;
        }

        let Ok(stream) = factory.CreateStream() else {
            return false;
        };
        let dst_h = HSTRING::from(dst.as_os_str());
        if stream
            .InitializeFromFilename(&dst_h, FILE_GENERIC_WRITE.0)
            .is_err()
        {
            return false;
        }
        let fmt_guid = if to_jpeg {
            &GUID_ContainerFormatJpeg
        } else {
            &GUID_ContainerFormatPng
        };
        let Ok(encoder) = factory.CreateEncoder(fmt_guid, std::ptr::null()) else {
            return false;
        };
        if encoder.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut out_frame = None;
        let mut props = None;
        if encoder.CreateNewFrame(&mut out_frame, &mut props).is_err() {
            return false;
        }
        let Some(out_frame) = out_frame else {
            return false;
        };
        if out_frame.Initialize(props.as_ref()).is_err() {
            return false;
        }
        if out_frame.WriteSource(&converter, std::ptr::null()).is_err() {
            return false;
        }
        if out_frame.Commit().is_err() {
            return false;
        }
        encoder.Commit().is_ok()
    }
}

/// Converts 1 or more images into a clean, standard multi-page PDF 1.4 document using
/// native WIC JPEG encoding + zero-dependency PDF writer.
pub fn images_to_pdf(paths: &[PathBuf]) -> Option<PathBuf> {
    let _com = ComGuard::init_mta();
    let img_paths: Vec<&PathBuf> = paths.iter().filter(|p| is_image_path(p)).collect();
    if img_paths.is_empty() {
        return None;
    }

    let mut pages: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    for p in &img_paths {
        let Ok((tmp_jpg, f)) = winutil::create_unique_temp_file("pdf_page", "jpg") else {
            continue;
        };
        drop(f);
        if convert_single_image_wic(p, &tmp_jpg, true) {
            if let Ok(bytes) = std::fs::read(&tmp_jpg) {
                if let Some((w, h)) = parse_jpeg_dimensions(&bytes) {
                    pages.push((w, h, bytes));
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_jpg);
    }
    if pages.is_empty() {
        return None;
    }

    let parent = img_paths[0].parent().unwrap_or_else(|| Path::new("."));
    let stem = img_paths[0]
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Belge");
    let dst = if pages.len() == 1 {
        parent.join(format!("{stem}.pdf"))
    } else {
        let st = unsafe { GetLocalTime() };
        parent.join(format!(
            "Birlesik_{:02}{:02}{:02}.pdf",
            st.wHour, st.wMinute, st.wSecond
        ))
    };

    let pdf_bytes = build_jpeg_pdf(&pages);
    if std::fs::write(&dst, pdf_bytes).is_ok() {
        logger::info("drop", format!("PDF oluşturuldu: {}", dst.display()));
        Some(dst)
    } else {
        None
    }
}

fn parse_jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        let seg_len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) && i + 8 < data.len() {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        if seg_len < 2 {
            break;
        }
        i += 2 + seg_len;
    }
    None
}

fn build_jpeg_pdf(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let n = pages.len();
    // Object 1: Catalog, Object 2: Pages
    // For each page i (0..n):
    //   page_obj    = 3 + i*3
    //   content_obj = 4 + i*3
    //   img_obj     = 5 + i*3
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    offsets.push(out.len());
    let mut kids = String::new();
    for i in 0..n {
        kids.push_str(&format!("{} 0 R ", 3 + i * 3));
    }
    out.extend_from_slice(
        format!("2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n", kids.trim(), n)
            .as_bytes(),
    );

    for (i, (w, h, jpg)) in pages.iter().enumerate() {
        let page_id = 3 + i * 3;
        let cont_id = 4 + i * 3;
        let img_id = 5 + i * 3;
        // Scale to fit comfortably in points (72 DPI)
        let pw = (*w as f32).min(1200.0);
        let ph = pw * (*h as f32 / (*w as f32).max(1.0));

        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {cont_id} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );

        let stream_cmd = format!("q\n{pw:.2} 0 0 {ph:.2} 0 0 cm\n/Im0 Do\nQ\n");
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{cont_id} 0 obj\n<< /Length {} >>\nstream\n{stream_cmd}endstream\nendobj\n",
                stream_cmd.len()
            )
            .as_bytes(),
        );

        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                jpg.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(jpg);
        out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_pos = out.len();
    let total_objs = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {total_objs}\n0000000000 65535 f \n").as_bytes());
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {total_objs} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
        )
        .as_bytes(),
    );
    out
}

/// Compresses all shelf files/folders into a `.zip` archive next to the first item.
/// Uses a unique private UTF-8 path list + environment variables + 100% static PowerShell script
/// (zero string interpolation — completely immune to quote/Unicode smart-quote injection).
pub fn make_zip_archive(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut valid_paths: Vec<String> = Vec::new();
    for p in paths {
        let s = p.to_string_lossy();
        if s.is_empty()
            || s.contains('\r')
            || s.contains('\n')
            || s.contains('\0')
            || winutil::is_unc_or_device_path(&s)
        {
            continue;
        }
        valid_paths.push(s.into_owned());
    }
    if valid_paths.is_empty() {
        return None;
    }

    let first = PathBuf::from(&valid_paths[0]);
    let parent = first.parent().unwrap_or_else(|| Path::new("."));
    let st = unsafe { GetLocalTime() };
    let zip_name = if valid_paths.len() == 1 {
        let stem = first
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Arsiv");
        format!("{stem}.zip")
    } else {
        format!("Arsiv_{:02}{:02}{:02}.zip", st.wHour, st.wMinute, st.wSecond)
    };
    let dst = parent.join(zip_name);
    let dst_s = dst.to_string_lossy();
    if dst_s.contains('\r')
        || dst_s.contains('\n')
        || dst_s.contains('\0')
        || winutil::is_unc_or_device_path(&dst_s)
    {
        return None;
    }

    let (list_path, mut list_file) = winutil::create_unique_temp_file("zip_list", "txt").ok()?;
    let write_res = (|| -> std::io::Result<()> {
        for line in &valid_paths {
            list_file.write_all(line.as_bytes())?;
            list_file.write_all(b"\n")?;
        }
        list_file.flush()
    })();
    drop(list_file);
    if write_res.is_err() {
        let _ = std::fs::remove_file(&list_path);
        return None;
    }

    const STATIC_ZIP_PS: &str = "$ErrorActionPreference = 'Stop'; $src = @([System.IO.File]::ReadAllLines($env:AIRNOTCH_ZIP_LIST, [System.Text.Encoding]::UTF8) | Where-Object { $_ -ne '' }); Compress-Archive -LiteralPath $src -DestinationPath $env:AIRNOTCH_ZIP_DST -Force";

    let ok = Command::new(winutil::powershell_exe())
        .env("AIRNOTCH_ZIP_LIST", &list_path)
        .env("AIRNOTCH_ZIP_DST", &dst)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            STATIC_ZIP_PS,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let _ = std::fs::remove_file(&list_path);

    if ok && dst.exists() {
        logger::info("drop", format!("ZIP oluşturuldu: {}", dst.display()));
        Some(dst)
    } else {
        None
    }
}

/// Copies a file's Base64 representation (with `data:<mime>;base64,` prefix for images) to clipboard.
/// Strictly bounded to `MAX_BASE64_BYTES` (5 MiB) to prevent memory exhaustion.
pub fn copy_file_base64(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_BASE64_BYTES {
        return false;
    }
    let Ok(f) = std::fs::File::open(path) else {
        return false;
    };
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    if f.take(MAX_BASE64_BYTES + 1).read_to_end(&mut bytes).is_err()
        || (bytes.len() as u64) > MAX_BASE64_BYTES
    {
        return false;
    }
    let encoded = winutil::base64_encode(&bytes);
    let text = match ext_lower(path).as_str() {
        "png" => format!("data:image/png;base64,{encoded}"),
        "jpg" | "jpeg" => format!("data:image/jpeg;base64,{encoded}"),
        "webp" => format!("data:image/webp;base64,{encoded}"),
        "gif" => format!("data:image/gif;base64,{encoded}"),
        "svg" => format!("data:image/svg+xml;base64,{encoded}"),
        _ => encoded,
    };
    clipboard::copy_text_to_clipboard(&text)
}

pub fn copy_paths_to_clipboard(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let joined = paths
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("\r\n");
    clipboard::copy_text_to_clipboard(&joined)
}
