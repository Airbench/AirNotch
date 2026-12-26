use crate::logger;
use crate::winutil::{self, app_data_dir, is_unc_or_device_path, to_wide_null};
use std::mem::{size_of, ManuallyDrop};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{implement, w, Error, Interface, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GlobalFree, BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
    DV_E_FORMATETC, E_NOTIMPL, HGLOBAL, HWND, LPARAM, POINTL, SIZE, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC,
    IEnumSTATDATA, IPersistFile, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, STGMEDIUM,
    STGMEDIUM_0, STGM_READ, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK,
    DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    DragQueryFileW, IShellItem, IShellItemImageFactory, IShellLinkW, SHCreateItemFromIDList,
    SHGetFileInfoW, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW, ShellLink,
    DROPFILES, HDROP, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
    SIGDN_DESKTOPABSOLUTEPARSING, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, PostMessageW, HICON, ICONINFO, SW_SHOWNORMAL, WM_APP,
};

pub const WM_APP_SHELF_DRAG_ENTER: u32 = WM_APP + 10;
pub const WM_APP_SHELF_DRAG_LEAVE: u32 = WM_APP + 11;
pub const WM_APP_SHELF_UPDATED: u32 = WM_APP + 12;
pub const WM_APP_VAULT_UPDATED: u32 = WM_APP + 13;

const MAX_DROP_BATCH: usize = 64;
const MAX_SHELF_ITEMS: usize = 128;

static NEXT_SHELF_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VaultItemKind {
    App,
    Folder,
    Url,
}

fn is_valid_url_host(authority: &str) -> bool {
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains("..")
        || authority.starts_with('.')
        || authority.ends_with('.')
    {
        return false;
    }
    let (host, port_opt) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if host.len() < 3 || !host.contains('.') {
        return false;
    }
    if let Some(p) = port_opt {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        if p.parse::<u16>().ok().filter(|&n| n > 0).is_none() {
            return false;
        }
    }
    host.chars()
        .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
}

pub fn is_web_url(s: &str) -> bool {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && normalize_web_url(trimmed).is_some()
}

/// Normalizes and strictly validates a user-supplied URL or bare domain (e.g. `github.com`)
/// into `https://...`, blocking whitespace, control/BiDi chars, quotes, angle brackets, and `\`.
pub fn normalize_web_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    if trimmed.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || winutil::is_bidi_control(c)
            || matches!(c, '"' | '\'' | '<' | '>' | '\\')
    }) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = &trimmed[trimmed.find("://")? + 3..];
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if !is_valid_url_host(authority) {
            return None;
        }
        return Some(trimmed.to_string());
    }
    // Accept bare domains like "github.com" or "youtube.com/watch?v=..."
    if trimmed.contains('.') && !trimmed.starts_with('.') {
        let authority = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        if is_valid_url_host(authority) {
            return Some(format!("https://{trimmed}"));
        }
    }
    None
}

#[derive(Clone)]
pub struct ShelfItem {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub icon_bgra: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Default)]
pub struct ShelfStore {
    pub items: Vec<ShelfItem>,
    pub vault_items: Vec<ShelfItem>,
    pub vault_drop_mode: bool,
    pub drag_over: bool,
}

pub struct FileShelf {
    hwnd: HWND,
    store: Arc<Mutex<ShelfStore>>,
    registered: bool,
}

impl FileShelf {
    pub fn register(hwnd: HWND) -> Self {
        let mut initial = ShelfStore::default();
        initial.vault_items = load_vault_items();
        let store = Arc::new(Mutex::new(initial));
        let target: IDropTarget = ShelfDropTarget {
            hwnd_raw: hwnd.0 as isize,
            store: Arc::clone(&store),
        }
        .into();

        let registered = unsafe {
            match RegisterDragDrop(hwnd, &target) {
                Ok(()) => {
                    logger::info("shelf", "OLE IDropTarget başarıyla kaydedildi.");
                    true
                }
                Err(e) => {
                    logger::error("shelf", format!("RegisterDragDrop başarısız: {:?}", e));
                    false
                }
            }
        };

        Self {
            hwnd,
            store,
            registered,
        }
    }

    pub fn snapshot(&self) -> (Vec<ShelfItem>, bool) {
        if let Ok(guard) = self.store.lock() {
            (guard.items.clone(), guard.drag_over)
        } else {
            (Vec::new(), false)
        }
    }

    #[allow(dead_code)]
    pub fn count(&self) -> usize {
        self.store.lock().map(|g| g.items.len()).unwrap_or(0)
    }

    pub fn is_drag_over(&self) -> bool {
        self.store.lock().map(|g| g.drag_over).unwrap_or(false)
    }

    pub fn remove_item(&self, index: usize) {
        if let Ok(mut guard) = self.store.lock() {
            if index < guard.items.len() {
                let removed = guard.items.remove(index);
                logger::info("shelf", format!("Dosya raftan kaldırıldı: {}", removed.name));
            }
        }
    }

    pub fn add_file_path(&self, path: PathBuf) {
        let path_str = path.to_string_lossy().to_string();
        if is_unc_or_device_path(&path_str) || !path.exists() {
            return;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path_str)
            .to_string();
        let icon_bgra = extract_vault_icon_bgra(&path_str);
        if let Ok(mut guard) = self.store.lock() {
            if guard.items.len() >= MAX_SHELF_ITEMS
                || guard.items.iter().any(|it| it.path == path)
            {
                return;
            }
            guard.items.push(ShelfItem {
                id: NEXT_SHELF_ID.fetch_add(1, Ordering::Relaxed),
                path,
                name: name.clone(),
                icon_bgra,
            });
            logger::info("shelf", format!("Dosya rafa eklendi: {}", name));
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.store.lock() {
            let n = guard.items.len();
            guard.items.clear();
            if n > 0 {
                logger::info("shelf", format!("Raf temizlendi ({} dosya).", n));
            }
        }
    }

    pub fn paths_for_index(&self, index: Option<usize>) -> Vec<PathBuf> {
        if let Ok(guard) = self.store.lock() {
            match index {
                Some(i) => guard.items.get(i).map(|it| vec![it.path.clone()]).unwrap_or_default(),
                None => guard.items.iter().map(|it| it.path.clone()).collect(),
            }
        } else {
            Vec::new()
        }
    }

    pub fn set_vault_drop_mode(&self, active: bool) {
        if let Ok(mut guard) = self.store.lock() {
            guard.vault_drop_mode = active;
        }
    }

    pub fn vault_snapshot(&self) -> (Vec<ShelfItem>, bool) {
        if let Ok(guard) = self.store.lock() {
            (guard.vault_items.clone(), guard.drag_over)
        } else {
            (Vec::new(), false)
        }
    }

    pub fn vault_item_kind(&self, index: usize) -> Option<VaultItemKind> {
        let path = self
            .store
            .lock()
            .ok()
            .and_then(|g| g.vault_items.get(index).map(|it| it.path.clone()))?;
        let s = path.to_string_lossy();
        if is_web_url(&s) {
            Some(VaultItemKind::Url)
        } else if path.is_dir() {
            Some(VaultItemKind::Folder)
        } else {
            Some(VaultItemKind::App)
        }
    }

    pub fn vault_item_path_str(&self, index: usize) -> Option<String> {
        self.store
            .lock()
            .ok()
            .and_then(|g| g.vault_items.get(index).map(|it| it.path.to_string_lossy().to_string()))
    }

    pub fn add_vault_url(&self, raw: &str) -> Option<String> {
        let url = normalize_web_url(raw)?;
        let path = PathBuf::from(&url);
        let name = display_app_name(&path);
        if let Ok(mut guard) = self.store.lock() {
            if guard.vault_items.iter().any(|it| it.path == path) {
                return Some(name);
            }
            guard.vault_items.push(ShelfItem {
                id: NEXT_SHELF_ID.fetch_add(1, Ordering::Relaxed),
                path,
                name: name.clone(),
                icon_bgra: None,
            });
            save_vault_items(&guard.vault_items);
            logger::info("vault", format!("Web bağlantısı kasaya eklendi: {}", url));
        }
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_APP_VAULT_UPDATED, WPARAM(0), LPARAM(0));
        }
        Some(name)
    }

    pub fn launch_vault_item(&self, index: usize) {
        let path_opt = self
            .store
            .lock()
            .ok()
            .and_then(|g| g.vault_items.get(index).map(|it| it.path.clone()));
        let Some(path) = path_opt else {
            return;
        };
        let path_str = path.to_string_lossy();
        let is_url = path_str.trim().to_ascii_lowercase().starts_with("http://")
            || path_str.trim().to_ascii_lowercase().starts_with("https://");
        let (path_h, dir_h) = if is_url {
            let Some(clean_url) = normalize_web_url(&path_str) else {
                logger::warn("vault", "Geçersiz URL başlatılması engellendi.");
                return;
            };
            (HSTRING::from(clean_url), None)
        } else {
            if is_unc_or_device_path(&path_str)
                || (is_lnk_path(&path_str) && lnk_references_unc(&path_str))
            {
                logger::warn("vault", "UNC/aygıt yolu başlatılması engellendi.");
                return;
            }
            (
                HSTRING::from(path.as_os_str()),
                path.parent().map(|p| HSTRING::from(p.as_os_str())),
            )
        };
        logger::info("vault", format!("Uygulama başlatılıyor: {}", path.display()));
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &path_h,
                None,
                dir_h.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
                SW_SHOWNORMAL,
            );
        }
    }

    pub fn launch_vault_item_admin(&self, index: usize) {
        let path_opt = self
            .store
            .lock()
            .ok()
            .and_then(|g| g.vault_items.get(index).map(|it| it.path.clone()));
        let Some(path) = path_opt else {
            return;
        };
        let path_str = path.to_string_lossy();
        if is_web_url(&path_str) || path.is_dir() {
            self.launch_vault_item(index);
            return;
        }
        if is_unc_or_device_path(&path_str)
            || (is_lnk_path(&path_str) && lnk_references_unc(&path_str))
        {
            logger::warn("vault", "UNC/aygıt yolu yönetici olarak başlatılması engellendi.");
            return;
        }
        let path_h = HSTRING::from(path.as_os_str());
        let dir_h = path.parent().map(|p| HSTRING::from(p.as_os_str()));
        logger::info("vault", format!("Yönetici olarak başlatılıyor: {}", path.display()));
        unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                &path_h,
                None,
                dir_h.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
                SW_SHOWNORMAL,
            );
        }
    }

    pub fn open_vault_item_location(&self, index: usize) {
        let path_opt = self
            .store
            .lock()
            .ok()
            .and_then(|g| g.vault_items.get(index).map(|it| it.path.clone()));
        let Some(path) = path_opt else {
            return;
        };
        let raw = path.to_string_lossy().to_string();
        if is_web_url(&raw) {
            self.launch_vault_item(index);
            return;
        }
        if is_unc_or_device_path(&raw) || (is_lnk_path(&raw) && lnk_references_unc(&raw)) {
            return;
        }
        // For .lnk files, prefer revealing the resolved local target .exe if it exists
        let target_str = if is_lnk_path(&raw) {
            resolve_lnk_icon_source(&raw).unwrap_or(raw)
        } else {
            raw
        };
        if is_unc_or_device_path(&target_str) || !std::path::Path::new(&target_str).exists() {
            return;
        }
        logger::info("vault", format!("Dosya konumu açılıyor: {}", target_str));
        reveal_in_explorer(&target_str);
    }

    pub fn move_vault_item(&self, from: usize, to: usize) -> bool {
        if let Ok(mut guard) = self.store.lock() {
            let len = guard.vault_items.len();
            if from < len && to < len && from != to {
                let item = guard.vault_items.remove(from);
                guard.vault_items.insert(to, item);
                return true;
            }
        }
        false
    }

    pub fn save_vault(&self) {
        if let Ok(guard) = self.store.lock() {
            save_vault_items(&guard.vault_items);
        }
    }

    pub fn remove_vault_item(&self, index: usize) {
        if let Ok(mut guard) = self.store.lock() {
            if index < guard.vault_items.len() {
                let removed = guard.vault_items.remove(index);
                logger::info("vault", format!("Uygulama kasadan kaldırıldı: {}", removed.name));
                save_vault_items(&guard.vault_items);
            }
        }
    }

    pub fn clear_vault(&self) {
        if let Ok(mut guard) = self.store.lock() {
            let n = guard.vault_items.len();
            guard.vault_items.clear();
            if n > 0 {
                logger::info("vault", format!("Uygulama kasası temizlendi ({} öğe).", n));
                save_vault_items(&guard.vault_items);
            }
        }
    }
}

struct PidlGuard(*mut ITEMIDLIST);

impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0 as *const _));
            }
        }
    }
}

/// Reveals a local file/folder in Windows Explorer using native `SHParseDisplayName` +
/// `SHOpenFolderAndSelectItems` (completely immune to `explorer.exe /select,"..."` quote injection).
fn reveal_in_explorer(local_path: &str) {
    if is_unc_or_device_path(local_path) {
        return;
    }
    unsafe {
        let wide = to_wide_null(local_path);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_ok()
            && !pidl.is_null()
        {
            let _guard = PidlGuard(pidl);
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
        }
    }
}

fn vault_config_path() -> PathBuf {
    app_data_dir().join("app_vault.txt")
}

fn display_app_name(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    if is_web_url(&raw) {
        if let Some(pos) = raw.find("://") {
            let after = &raw[pos + 3..];
            let host = after.split('/').next().unwrap_or(after);
            let clean = host.strip_prefix("www.").unwrap_or(host);
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .or_else(|| path.file_name().and_then(|s| s.to_str()))
        .unwrap_or("Uygulama");
    stem.to_string()
}

fn load_vault_items() -> Vec<ShelfItem> {
    let mut out = Vec::new();
    let Ok(content) = std::fs::read_to_string(vault_config_path()) else {
        return out;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let looks_like_url = lower.starts_with("http://") || lower.starts_with("https://");
        let (path, icon_bgra) = if looks_like_url {
            let Some(clean_url) = normalize_web_url(trimmed) else {
                continue;
            };
            (PathBuf::from(clean_url), None)
        } else {
            if is_unc_or_device_path(trimmed) {
                continue;
            }
            let p = PathBuf::from(trimmed);
            if !p.exists() {
                continue;
            }
            let icon = extract_vault_icon_bgra(trimmed);
            (p, icon)
        };
        out.push(ShelfItem {
            id: NEXT_SHELF_ID.fetch_add(1, Ordering::Relaxed),
            name: display_app_name(&path),
            path,
            icon_bgra,
        });
    }
    out
}

fn save_vault_items(items: &[ShelfItem]) {
    let path = vault_config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut body = String::new();
    for it in items {
        body.push_str(&it.path.to_string_lossy());
        body.push('\n');
    }
    let _ = std::fs::write(path, body);
}

impl Drop for FileShelf {
    fn drop(&mut self) {
        if self.registered {
            unsafe {
                let _ = RevokeDragDrop(self.hwnd);
            }
        }
    }
}

/// Initiates a native Windows OLE drag-out operation for one or more files.
/// MUST be called strictly outside any `APP_STATE` RefCell borrow!
pub fn start_drag_out(paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    logger::info("shelf", format!("OLE DoDragDrop başlatılıyor ({} dosya).", paths.len()));
    unsafe {
        let data_obj: IDataObject = FileDropDataObject {
            paths: paths.to_vec(),
        }
        .into();
        let drop_src: IDropSource = SimpleDropSource.into();
        let mut effect = DROPEFFECT_NONE;
        let hr = DoDragDrop(
            &data_obj,
            &drop_src,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
        logger::info(
            "shelf",
            format!("OLE DoDragDrop bitti: hr=0x{:08X} effect={}", hr.0 as u32, effect.0),
        );
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

#[implement(IDropTarget)]
struct ShelfDropTarget {
    hwnd_raw: isize,
    store: Arc<Mutex<ShelfStore>>,
}

impl IDropTarget_Impl for ShelfDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        unsafe {
            let fmt = hdrop_format();
            let accepts = pdataobj
                .map(|obj| obj.QueryGetData(&fmt) == S_OK)
                .unwrap_or(false);
            if !pdweffect.is_null() {
                *pdweffect = if accepts { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
            if accepts {
                if let Ok(mut g) = self.store.lock() {
                    g.drag_over = true;
                }
                let _ = PostMessageW(
                    HWND(self.hwnd_raw as *mut _),
                    WM_APP_SHELF_DRAG_ENTER,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        unsafe {
            if !pdweffect.is_null() {
                let over = self.store.lock().map(|g| g.drag_over).unwrap_or(false);
                *pdweffect = if over { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Ok(mut g) = self.store.lock() {
            g.drag_over = false;
        }
        unsafe {
            let _ = PostMessageW(
                HWND(self.hwnd_raw as *mut _),
                WM_APP_SHELF_DRAG_LEAVE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if let Ok(mut g) = self.store.lock() {
            g.drag_over = false;
        }

        let Some(obj) = pdataobj else {
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = DROPEFFECT_NONE;
                }
            }
            return Ok(());
        };

        unsafe {
            let fmt = hdrop_format();
            if let Ok(mut medium) = obj.GetData(&fmt) {
                let hdrop = HDROP(medium.u.hGlobal.0);
                let count = (DragQueryFileW(hdrop, 0xFFFF_FFFF, None) as usize).min(MAX_DROP_BATCH);
                let mut added = 0usize;

                let mut dropped_paths: Vec<(String, PathBuf)> = Vec::new();
                for i in 0..count as u32 {
                    let len = DragQueryFileW(hdrop, i, None);
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                    if is_unc_or_device_path(&path_str) {
                        continue;
                    }
                    let path = PathBuf::from(&path_str);
                    dropped_paths.push((path_str, path));
                }

                let to_vault = self
                    .store
                    .lock()
                    .map(|g| g.vault_drop_mode)
                    .unwrap_or(false);

                for (path_str, path) in dropped_paths {
                    if to_vault {
                        let already = self
                            .store
                            .lock()
                            .map(|g| g.vault_items.iter().any(|it| it.path == path))
                            .unwrap_or(false);
                        if already {
                            continue;
                        }
                        let icon_bgra = extract_vault_icon_bgra(&path_str);
                        let item = ShelfItem {
                            id: NEXT_SHELF_ID.fetch_add(1, Ordering::Relaxed),
                            name: display_app_name(&path),
                            path,
                            icon_bgra,
                        };
                        if let Ok(mut g) = self.store.lock() {
                            g.vault_items.push(item);
                            save_vault_items(&g.vault_items);
                            added += 1;
                        }
                    } else {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&path_str)
                            .to_string();
                        let already_or_full = self
                            .store
                            .lock()
                            .map(|g| {
                                g.items.len() >= MAX_SHELF_ITEMS
                                    || g.items.iter().any(|it| it.path == path)
                            })
                            .unwrap_or(false);
                        if already_or_full {
                            continue;
                        }
                        let icon_bgra = extract_vault_icon_bgra(&path_str);
                        let item = ShelfItem {
                            id: NEXT_SHELF_ID.fetch_add(1, Ordering::Relaxed),
                            path,
                            name,
                            icon_bgra,
                        };
                        if let Ok(mut g) = self.store.lock() {
                            g.items.push(item);
                            added += 1;
                        }
                    }
                }

                ReleaseStgMedium(&mut medium);

                if !pdweffect.is_null() {
                    *pdweffect = DROPEFFECT_COPY;
                }
                if added > 0 {
                    let msg = if to_vault {
                        logger::info("vault", format!("Uygulama kasasına {} öğe eklendi.", added));
                        WM_APP_VAULT_UPDATED
                    } else {
                        logger::info("shelf", format!("Rafa {} dosya bırakıldı.", added));
                        WM_APP_SHELF_UPDATED
                    };
                    let _ = PostMessageW(
                        HWND(self.hwnd_raw as *mut _),
                        msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            } else if !pdweffect.is_null() {
                *pdweffect = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}

#[implement(IDropSource)]
struct SimpleDropSource;

impl IDropSource_Impl for SimpleDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject)]
struct FileDropDataObject {
    paths: Vec<PathBuf>,
}

impl FileDropDataObject {
    unsafe fn build_hdrop_global(&self) -> windows::core::Result<HGLOBAL> {
        let mut wide_chars: Vec<u16> = Vec::new();
        for p in &self.paths {
            let s = p.to_string_lossy();
            wide_chars.extend(s.encode_utf16());
            wide_chars.push(0);
        }
        wide_chars.push(0); // double-null terminator

        let header_size = size_of::<DROPFILES>();
        let total_bytes = header_size + wide_chars.len() * size_of::<u16>();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_bytes)?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err(Error::from(DV_E_FORMATETC));
        }

        let df = DROPFILES {
            pFiles: header_size as u32,
            pt: Default::default(),
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        std::ptr::write(ptr as *mut DROPFILES, df);
        let dst = (ptr as *mut u8).add(header_size) as *mut u16;
        std::ptr::copy_nonoverlapping(wide_chars.as_ptr(), dst, wide_chars.len());
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

impl IDataObject_Impl for FileDropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        unsafe {
            if pformatetcin.is_null() {
                return Err(Error::from(DV_E_FORMATETC));
            }
            let fmt = &*pformatetcin;
            if fmt.cfFormat == CF_HDROP.0
                && (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
                && fmt.dwAspect == DVASPECT_CONTENT.0
            {
                let hmem = self.build_hdrop_global()?;
                return Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: hmem },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }
            Err(Error::from(DV_E_FORMATETC))
        }
    }

    fn GetDataHere(
        &self,
        _pformatetcin: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        unsafe {
            if pformatetc.is_null() {
                return DV_E_FORMATETC;
            }
            let fmt = &*pformatetc;
            if fmt.cfFormat == CF_HDROP.0
                && (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
                && fmt.dwAspect == DVASPECT_CONTENT.0
            {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        unsafe {
            if !pformatetcout.is_null() {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        S_FALSE
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, _dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        Err(Error::from(E_NOTIMPL))
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(Error::from(E_NOTIMPL))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(Error::from(E_NOTIMPL))
    }
}

fn is_lnk_path(path: &str) -> bool {
    path.trim().to_ascii_lowercase().ends_with(".lnk")
}

/// Pure predicate checking whether any `.lnk` path field references a UNC/device path.
pub fn lnk_fields_reference_unc(
    target_path: &str,
    icon_path: &str,
    pidl_parsing_name: &str,
    working_dir: &str,
) -> bool {
    is_unc_or_device_path(target_path)
        || is_unc_or_device_path(icon_path)
        || is_unc_or_device_path(pidl_parsing_name)
        || is_unc_or_device_path(working_dir)
}

fn read_wide_cstr(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Parses a local `.lnk` shortcut via `IShellLinkW` and returns `true` if its target path,
/// icon location, PIDL parsing name, or working directory references a UNC/device path
/// (or fails closed if the `.lnk` cannot be parsed cleanly), preventing outbound SMB/Net-NTLMv2 leaks.
fn lnk_references_unc(lnk_path: &str) -> bool {
    if !is_lnk_path(lnk_path) {
        return false;
    }
    if is_unc_or_device_path(lnk_path) {
        return true;
    }
    let _com = winutil::ComGuard::init_mta();
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return true;
        };
        let Ok(pf) = link.cast::<IPersistFile>() else {
            return true;
        };
        let wide = to_wide_null(lnk_path);
        if pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_err() {
            return true;
        }

        let mut target_buf = [0u16; 1024];
        let target_path = if link
            .GetPath(&mut target_buf, std::ptr::null_mut(), 0)
            .is_ok()
        {
            read_wide_cstr(&target_buf)
        } else {
            String::new()
        };
        // Also inspect raw (unexpanded) path in case SLGP_RAWPATH (4) exposes a UNC target
        let mut raw_target_buf = [0u16; 1024];
        let raw_target_path = if link
            .GetPath(&mut raw_target_buf, std::ptr::null_mut(), 4)
            .is_ok()
        {
            read_wide_cstr(&raw_target_buf)
        } else {
            String::new()
        };

        let mut icon_buf = [0u16; 1024];
        let mut icon_idx: i32 = 0;
        let icon_path = if link.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
            read_wide_cstr(&icon_buf)
        } else {
            String::new()
        };

        let mut wd_buf = [0u16; 1024];
        let working_dir = if link.GetWorkingDirectory(&mut wd_buf).is_ok() {
            read_wide_cstr(&wd_buf)
        } else {
            String::new()
        };

        let mut pidl_parsing_name = String::new();
        if let Ok(pidl) = link.GetIDList() {
            if !pidl.is_null() {
                let _pidl_guard = PidlGuard(pidl);
                if let Ok(item) = SHCreateItemFromIDList::<IShellItem>(pidl) {
                    if let Ok(pw) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                        if let Ok(s) = pw.to_string() {
                            pidl_parsing_name = s;
                        }
                        CoTaskMemFree(Some(pw.0 as *const _));
                    }
                }
            }
        }

        is_unc_or_device_path(&raw_target_path)
            || lnk_fields_reference_unc(&target_path, &icon_path, &pidl_parsing_name, &working_dir)
    }
}

/// Resolves a `.lnk` shortcut to its real local target `.exe` or custom icon path so the extracted
/// app logo has NO Windows shortcut arrow overlay. Blocks UNC/device paths to prevent Net-NTLMv2 leaks.
fn resolve_lnk_icon_source(lnk_path: &str) -> Option<String> {
    if is_unc_or_device_path(lnk_path) || lnk_references_unc(lnk_path) {
        return None;
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let wide = to_wide_null(lnk_path);
        pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        // 1. Prefer explicit custom icon path if present, local (non-UNC), and exists
        let mut icon_buf = [0u16; 520];
        let mut icon_idx: i32 = 0;
        if link.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
            let len = icon_buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                let icon_path = String::from_utf16_lossy(&icon_buf[..len]);
                if !is_unc_or_device_path(&icon_path) && std::path::Path::new(&icon_path).exists() {
                    return Some(icon_path);
                }
            }
        }

        // 2. Otherwise use the resolved local target .exe path (never has shortcut arrow overlay!)
        let mut target_buf = [0u16; 520];
        if link
            .GetPath(&mut target_buf, std::ptr::null_mut(), 0)
            .is_ok()
        {
            let len = target_buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                let target_path = String::from_utf16_lossy(&target_buf[..len]);
                if !is_unc_or_device_path(&target_path)
                    && std::path::Path::new(&target_path).exists()
                {
                    return Some(target_path);
                }
            }
        }
    }
    None
}

/// Extracts a clean target app logo for UWP / Microsoft Store / Shell PIDL `.lnk` shortcuts
/// (such as `WhatsApp.lnk` whose `GetPath()` is empty because it targets `shell:AppsFolder\<AUMID>`).
/// By resolving the target `ITEMIDLIST` directly instead of querying the `.lnk` file, Windows returns
/// the crisp app logo with NO shortcut arrow overlay.
fn extract_lnk_pidl_icon_bgra(lnk_path: &str) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let wide: Vec<u16> = lnk_path.encode_utf16().chain(std::iter::once(0)).collect();
        pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let pidl = link.GetIDList().ok()?;
        if pidl.is_null() {
            return None;
        }

        // 1. Prefer IShellItemImageFactory on the resolved target PIDL (crisp 64x64, no arrow overlay)
        let mut result: Option<(u32, u32, Vec<u8>)> = None;
        if let Ok(item) = SHCreateItemFromIDList::<IShellItem>(pidl) {
            if let Ok(factory) = item.cast::<IShellItemImageFactory>() {
                if let Ok(hbmp) = factory.GetImage(
                    SIZE { cx: 64, cy: 64 },
                    SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
                ) {
                    if !hbmp.is_invalid() {
                        result = hbitmap_to_bgra(hbmp);
                        let _ = DeleteObject(hbmp);
                    }
                }
            }
        }

        // 2. Fallback: SHGetFileInfoW with SHGFI_PIDL on the target PIDL (also no arrow overlay)
        if result.is_none() {
            let mut shfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(pidl as *const u16),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut shfi),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
            );
            if res != 0 && !shfi.hIcon.is_invalid() {
                result = hicon_to_bgra(shfi.hIcon);
            }
        }

        CoTaskMemFree(Some(pidl as *const _));
        result
    }
}

/// Extracts a clean app logo without shortcut arrow overlays for App Vault items.
/// Short-circuits immediately (zero fallthrough to PIDL or `SHGetFileInfoW`) if a `.lnk`
/// references any UNC/device path.
fn extract_vault_icon_bgra(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    if is_unc_or_device_path(path) {
        return None;
    }
    if is_lnk_path(path) {
        if lnk_references_unc(path) {
            return None;
        }
        if let Some(resolved) = resolve_lnk_icon_source(path) {
            if let Some(icon) = extract_shell_icon_bgra(&resolved) {
                return Some(icon);
            }
        }
        if let Some(icon) = extract_lnk_pidl_icon_bgra(path) {
            return Some(icon);
        }
    }
    extract_shell_icon_bgra(path)
}

/// Converts a 32-bit GDI `HBITMAP` into premultiplied BGRA pixels for Direct2D.
unsafe fn hbitmap_to_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbmp.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    let (w, h) = if GetObjectW(
        hbmp,
        size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) > 0
        && bm.bmWidth > 0
        && bm.bmHeight > 0
    {
        (bm.bmWidth as u32, bm.bmHeight as u32)
    } else {
        return None;
    };

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let hdc = CreateCompatibleDC(None);
    let ok = if !hdc.is_invalid() {
        GetDIBits(
            hdc,
            hbmp,
            0,
            h,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        ) != 0
    } else {
        false
    };
    if !hdc.is_invalid() {
        let _ = DeleteDC(hdc);
    }
    if !ok {
        return None;
    }

    // Some opaque 32-bit GDI bitmaps leave the alpha byte at 0 for all pixels.
    let has_any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    if !has_any_alpha {
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
    } else {
        // Premultiply alpha for Direct2D (DXGI_FORMAT_B8G8R8A8_UNORM + D2D1_ALPHA_MODE_PREMULTIPLIED)
        for px in pixels.chunks_exact_mut(4) {
            let a = px[3] as u16;
            px[0] = ((px[0] as u16 * a) / 255) as u8;
            px[1] = ((px[1] as u16 * a) / 255) as u8;
            px[2] = ((px[2] as u16 * a) / 255) as u8;
        }
    }

    Some((w, h, pixels))
}

/// Converts a Win32 `HICON` to premultiplied BGRA pixels and destroys the `HICON`.
unsafe fn hicon_to_bgra(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let mut icon_info = ICONINFO::default();
    if GetIconInfo(hicon, &mut icon_info).is_err() {
        let _ = DestroyIcon(hicon);
        return None;
    }

    let result = hbitmap_to_bgra(icon_info.hbmColor);

    if !icon_info.hbmColor.is_invalid() {
        let _ = DeleteObject(icon_info.hbmColor);
    }
    if !icon_info.hbmMask.is_invalid() {
        let _ = DeleteObject(icon_info.hbmMask);
    }
    let _ = DestroyIcon(hicon);

    result
}

/// Extracts a native premultiplied BGRA bitmap from the Windows Shell icon of a local file/folder/exe.
pub fn extract_shell_icon_bgra(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    if is_unc_or_device_path(path) || (is_lnk_path(path) && lnk_references_unc(path)) {
        return None;
    }
    unsafe {
        let wide = to_wide_null(path);
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        hicon_to_bgra(shfi.hIcon)
    }
}

#[allow(dead_code)]
fn _unused_pwstr(_: PWSTR) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_web_url_validates_and_rejects_injection_chars() {
        assert_eq!(
            normalize_web_url("github.com/Airbench/AirNotch").as_deref(),
            Some("https://github.com/Airbench/AirNotch")
        );
        assert_eq!(
            normalize_web_url("https://localhost.local:8080/test").as_deref(),
            Some("https://localhost.local:8080/test")
        );
        assert!(normalize_web_url("https://evil.com/\tcalc").is_none());
        assert!(normalize_web_url("https://evil.com/\"quote").is_none());
        assert!(normalize_web_url("https://evil.com/'quote").is_none());
        assert!(normalize_web_url("https://evil.com/<script>").is_none());
        assert!(normalize_web_url("https://evil.com\\smb").is_none());
        assert!(normalize_web_url("https://evil.com/\u{202E}spoof").is_none());
        assert!(normalize_web_url("javascript:alert(1)").is_none());
    }

    #[test]
    fn lnk_fields_reference_unc_detects_all_unc_vectors() {
        assert!(lnk_fields_reference_unc(r"\\attacker\share\app.exe", "", "", ""));
        assert!(lnk_fields_reference_unc(
            r"C:\Windows\notepad.exe",
            r"/\remote.invalid\share\icon.ico",
            "",
            ""
        ));
        assert!(lnk_fields_reference_unc(
            "",
            "",
            r"\/remote.invalid/share/app.exe",
            ""
        ));
        assert!(lnk_fields_reference_unc(
            r"C:\Windows\notepad.exe",
            "",
            "",
            r"\\attacker\cwd"
        ));
        assert!(!lnk_fields_reference_unc(
            r"C:\Program Files\App\app.exe",
            r"C:\Program Files\App\app.ico",
            r"C:\Program Files\App\app.exe",
            r"C:\Program Files\App"
        ));
    }
}
