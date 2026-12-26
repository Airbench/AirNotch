use crate::winutil::{to_wide_null, ComGuard};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, ERROR_SUCCESS, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SW_RESTORE,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionEnumerator,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Default)]
pub struct AppIdentity {
    pub display_name: Option<String>,
    pub install_dir_lower: Option<String>,
    pub is_browser: bool,
}

static AUMID_CACHE: OnceLock<Mutex<HashMap<String, AppIdentity>>> = OnceLock::new();

pub fn resolve_app_identity(app_id: &str) -> AppIdentity {
    let cache = AUMID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(existing) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(app_id)
        .cloned()
    {
        return existing;
    }

    let mut ident = lookup_aumid_in_registry(HKEY_CURRENT_USER, app_id)
        .or_else(|| lookup_aumid_in_registry(HKEY_LOCAL_MACHINE, app_id))
        .unwrap_or_default();

    let lower_id = app_id.to_ascii_lowercase();
    let lower_name = ident
        .display_name
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let lower_dir = ident
        .install_dir_lower
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();

    let is_hex_aumid = app_id.len() == 16 && app_id.chars().all(|c| c.is_ascii_hexdigit());
    ident.is_browser = is_hex_aumid
        || [
            "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "zen", "floorp",
            "waterfox", "librewolf", "browser",
        ]
        .iter()
        .any(|kw| lower_id.contains(kw) || lower_name.contains(kw) || lower_dir.contains(kw));

    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(app_id.to_string(), ident.clone());
    ident
}

fn lookup_aumid_in_registry(root: HKEY, app_id: &str) -> Option<AppIdentity> {
    unsafe {
        let subkey = windows::core::w!("Software\\Classes\\AppUserModelId");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }

        let needle = app_id.to_ascii_lowercase();
        let mut index = 0u32;
        let mut found: Option<AppIdentity> = None;

        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res != ERROR_SUCCESS {
                break;
            }
            index += 1;

            let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if key_name.to_ascii_lowercase().contains(&needle) {
                let child_w = to_wide_null(&key_name);
                let display_name = read_reg_sz(hkey, PCWSTR(child_w.as_ptr()), windows::core::w!("DisplayName"));
                let icon_uri = read_reg_sz(hkey, PCWSTR(child_w.as_ptr()), windows::core::w!("IconUri"));
                let install_dir_lower = icon_uri.and_then(|uri| extract_install_dir(&uri));
                found = Some(AppIdentity {
                    display_name,
                    install_dir_lower,
                    is_browser: false,
                });
                break;
            }
        }

        let _ = RegCloseKey(hkey);
        found
    }
}

unsafe fn read_reg_sz(parent: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut bytes = [0u8; 1024];
    let mut size = bytes.len() as u32;
    let status = RegGetValueW(
        parent,
        subkey,
        value,
        RRF_RT_REG_SZ,
        None,
        Some(bytes.as_mut_ptr() as *mut _),
        Some(&mut size),
    );
    if status != ERROR_SUCCESS || size < 2 {
        return None;
    }
    let u16_len = (size as usize / 2).saturating_sub(1);
    let slice = std::slice::from_raw_parts(bytes.as_ptr() as *const u16, u16_len);
    let s = String::from_utf16_lossy(slice).trim_end_matches('\0').to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn extract_install_dir(icon_uri: &str) -> Option<String> {
    // e.g. "C:\Program Files\Zen Browser\browser\VisualElements\VisualElements_70.png"
    // Take up to the application folder under Program Files / AppData, or parent folder
    let lower = icon_uri.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('\\').collect();
    for i in 0..parts.len() {
        if (parts[i] == "program files" || parts[i] == "program files (x86)" || parts[i] == "programs")
            && i + 1 < parts.len()
        {
            return Some(parts[..=i + 1].join("\\"));
        }
    }
    icon_uri
        .rsplit_once('\\')
        .map(|(dir, _)| dir.to_ascii_lowercase())
}

fn process_full_path_and_name(pid: u32) -> Option<(String, String)> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        let name = full.rsplit('\\').next().unwrap_or(&full).to_string();
        Some((full, name))
    }
}

fn app_id_matches_process(app_id: &str, ident: &AppIdentity, full_path: &str, exe_name: &str) -> bool {
    let app = app_id.to_ascii_lowercase();
    let exe_stem = exe_name.trim_end_matches(".exe");
    if !exe_stem.is_empty() && (app.contains(exe_name) || app.contains(exe_stem)) {
        return true;
    }

    if let Some(dir) = &ident.install_dir_lower {
        if !dir.is_empty() && full_path.starts_with(dir) {
            return true;
        }
    }

    if let Some(disp) = &ident.display_name {
        let first_word = disp
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if !first_word.is_empty() && exe_stem == first_word {
            return true;
        }
    }

    // Fallback for 16-hex Mozilla AUMIDs (Zen, Firefox, Floorp, Waterfox, LibreWolf)
    if app.len() == 16 && app.chars().all(|c| c.is_ascii_hexdigit()) {
        if matches!(
            exe_stem,
            "zen" | "firefox" | "floorp" | "waterfox" | "librewolf"
        ) {
            return true;
        }
    }

    if app.contains("spotify") && exe_stem.contains("spotify") {
        return true;
    }
    if app.contains("chrome") && exe_stem.contains("chrome") {
        return true;
    }
    if app.contains("msedge") && exe_stem.contains("msedge") {
        return true;
    }

    false
}

fn enum_audio_sessions() -> Option<(ComGuard, IAudioSessionEnumerator)> {
    unsafe {
        let com = ComGuard::init_mta();
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
        let sessions = mgr.GetSessionEnumerator().ok()?;
        Some((com, sessions))
    }
}

pub fn get_app_volume(app_id: &str) -> Option<f32> {
    if app_id.is_empty() {
        return None;
    }
    let ident = resolve_app_identity(app_id);
    let mut fallback: Option<f32> = None;
    unsafe {
        let (_com, sessions) = enum_audio_sessions()?;
        let count = sessions.GetCount().ok()?;
        for i in 0..count {
            let Ok(ctrl) = sessions.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            let Some((full_path, exe_name)) = process_full_path_and_name(pid) else {
                continue;
            };
            if app_id_matches_process(app_id, &ident, &full_path, &exe_name) {
                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    if let Ok(level) = vol.GetMasterVolume() {
                        let clamped = level.clamp(0.0, 1.0);
                        if ctrl.GetState().ok() == Some(AudioSessionStateActive) {
                            return Some(clamped);
                        }
                        if fallback.is_none() {
                            fallback = Some(clamped);
                        }
                    }
                }
            }
        }
    }
    fallback
}

pub fn set_app_volume(app_id: &str, level: f32) -> Option<f32> {
    if app_id.is_empty() {
        return None;
    }
    let ident = resolve_app_identity(app_id);
    let clamped = level.clamp(0.0, 1.0);
    let mut updated = false;
    unsafe {
        let (_com, sessions) = enum_audio_sessions()?;
        let count = sessions.GetCount().ok()?;
        for i in 0..count {
            let Ok(ctrl) = sessions.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            let Some((full_path, exe_name)) = process_full_path_and_name(pid) else {
                continue;
            };
            if app_id_matches_process(app_id, &ident, &full_path, &exe_name) {
                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    if vol.SetMasterVolume(clamped, std::ptr::null()).is_ok() {
                        updated = true;
                    }
                }
            }
        }
    }
    if updated {
        Some(clamped)
    } else {
        None
    }
}

struct FocusSearch<'a> {
    app_id: &'a str,
    ident: &'a AppIdentity,
    found: Option<HWND>,
}

pub fn focus_app_window(app_id: &str) {
    if app_id.is_empty() {
        return;
    }
    let ident = resolve_app_identity(app_id);
    let mut ctx = FocusSearch {
        app_id,
        ident: &ident,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_focus_proc),
            LPARAM(&mut ctx as *mut FocusSearch as isize),
        );
        if let Some(hwnd) = ctx.found {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

unsafe extern "system" fn enum_focus_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FocusSearch);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if let Some((full_path, exe_name)) = process_full_path_and_name(pid) {
        if app_id_matches_process(ctx.app_id, ctx.ident, &full_path, &exe_name) {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}
