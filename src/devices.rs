//! Persistent Bluetooth & USB device connection history + native Win32 USB PnP enumerator.
//!
//! Stores every device connect/disconnect event (with transport badge `BT` vs `USB`,
//! local date/time, optional battery %, and automatically computed session duration on
//! disconnect) in `%LOCALAPPDATA%\AirNotch\device_history.json` so records persist
//! across app restarts and reboots until explicitly cleared by the user.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{w, GUID};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_HISTORY_EVENTS: usize = 500;
const DEBOUNCE_SECS: u64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTransport {
    Bluetooth,
    Usb,
}

impl DeviceTransport {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceTransport::Bluetooth => "bt",
            DeviceTransport::Usb => "usb",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("usb") {
            DeviceTransport::Usb
        } else {
            DeviceTransport::Bluetooth
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceEventKind {
    Connected,
    Disconnected,
}

impl DeviceEventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceEventKind::Connected => "in",
            DeviceEventKind::Disconnected => "out",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("out") || s.eq_ignore_ascii_case("disconnected") {
            DeviceEventKind::Disconnected
        } else {
            DeviceEventKind::Connected
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeviceEvent {
    pub timestamp_unix: u64,
    pub time_label: String,
    pub name: String,
    pub transport: DeviceTransport,
    pub event: DeviceEventKind,
    pub battery: Option<u8>,
    pub duration_secs: Option<u64>,
}

#[derive(Clone)]
pub struct DeviceHistoryStore {
    inner: Arc<Mutex<Vec<DeviceEvent>>>,
}

impl DeviceHistoryStore {
    pub fn load_or_new() -> Self {
        let path = history_file_path();
        let events = fs::read_to_string(&path)
            .ok()
            .map(|raw| parse_history_json(&raw))
            .unwrap_or_default();
        Self {
            inner: Arc::new(Mutex::new(events)),
        }
    }

    /// Record a connect/disconnect event. Returns `true` if a new event was added
    /// (returns `false` if suppressed by the short duplicate debounce window).
    pub fn record(
        &self,
        name: String,
        transport: DeviceTransport,
        event: DeviceEventKind,
        battery: Option<u8>,
    ) -> bool {
        let clean_name = name.trim().to_string();
        if clean_name.is_empty() {
            return false;
        }
        let now_unix = unix_now_secs();
        let time_label = format_local_timestamp();

        let mut list = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };

        // Debounce duplicate rapid reports for the same device + transport + event
        if let Some(prev) = list.iter().take(6).find(|e| {
            e.transport == transport
                && e.event == event
                && e.name.eq_ignore_ascii_case(&clean_name)
        }) {
            if now_unix.saturating_sub(prev.timestamp_unix) <= DEBOUNCE_SECS {
                return false;
            }
        }

        // Compute session duration on disconnect from the latest matching connect record
        let duration_secs = if event == DeviceEventKind::Disconnected {
            list.iter()
                .find(|e| {
                    e.transport == transport
                        && e.name.eq_ignore_ascii_case(&clean_name)
                })
                .and_then(|e| {
                    if e.event == DeviceEventKind::Connected && now_unix >= e.timestamp_unix {
                        Some(now_unix - e.timestamp_unix)
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        list.insert(
            0,
            DeviceEvent {
                timestamp_unix: now_unix,
                time_label,
                name: clean_name,
                transport,
                event,
                battery,
                duration_secs,
            },
        );
        if list.len() > MAX_HISTORY_EVENTS {
            list.truncate(MAX_HISTORY_EVENTS);
        }

        let serialized = serialize_history_json(&list);
        drop(list);
        save_history_atomic(&serialized);
        true
    }

    pub fn snapshot(&self) -> Vec<DeviceEvent> {
        self.inner
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.clear();
        }
        save_history_atomic("[]\n");
    }

    pub fn export_csv_to_desktop(&self) -> Option<PathBuf> {
        let events = self.snapshot();
        let mut out = String::from("\u{FEFF}Time,Transport,Event,Device,Battery,DurationSec\r\n");
        for e in &events {
            let safe_name = e.name.replace('"', "\"\"");
            let bat = e.battery.map(|b| format!("{b}%")).unwrap_or_default();
            let dur = e.duration_secs.map(|d| d.to_string()).unwrap_or_default();
            let tr = match e.transport {
                DeviceTransport::Bluetooth => "Bluetooth",
                DeviceTransport::Usb => "USB",
            };
            let ev = match e.event {
                DeviceEventKind::Connected => "Connected",
                DeviceEventKind::Disconnected => "Disconnected",
            };
            out.push_str(&format!(
                "\"{}\",{},{},\"{}\",{},{}\r\n",
                e.time_label, tr, ev, safe_name, bat, dur
            ));
        }
        let dir = resolve_export_dir();
        let path = dir.join("AirNotch_Device_History.csv");
        fs::write(&path, out).ok()?;
        Some(path)
    }
}

pub fn format_duration_short(secs: u64) -> String {
    if secs < 60 {
        format!("{}{}", secs.max(1), crate::i18n::t("sn", "s"))
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{}{}", m, crate::i18n::t("dk", "m"))
        } else {
            format!(
                "{}{} {}{}",
                m,
                crate::i18n::t("dk", "m"),
                s,
                crate::i18n::t("sn", "s")
            )
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{}{}", h, crate::i18n::t("sa", "h"))
        } else {
            format!(
                "{}{} {}{}",
                h,
                crate::i18n::t("sa", "h"),
                m,
                crate::i18n::t("dk", "m")
            )
        }
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_local_timestamp() -> String {
    let st = unsafe { GetLocalTime() };
    format!(
        "{:02}.{:02} {:02}:{:02}:{:02}",
        st.wDay, st.wMonth, st.wHour, st.wMinute, st.wSecond
    )
}

fn history_file_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("AirNotch");
    let _ = fs::create_dir_all(&dir);
    dir.join("device_history.json")
}

fn resolve_export_dir() -> PathBuf {
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        profile.join("OneDrive").join("Masaüstü"),
        profile.join("OneDrive").join("Desktop"),
        profile.join("Desktop"),
    ];
    for c in candidates {
        if c.exists() {
            return c;
        }
    }
    history_file_path()
        .parent()
        .map(PathBuf::from)
        .unwrap_or(profile)
}

fn save_history_atomic(content: &str) {
    let path = history_file_path();
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, content).is_ok() {
        let _ = fs::rename(&tmp, &path).or_else(|_| {
            let _ = fs::remove_file(&path);
            fs::rename(&tmp, &path)
        });
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn serialize_history_json(events: &[DeviceEvent]) -> String {
    let mut out = String::from("[\n");
    for (i, e) in events.iter().enumerate() {
        let bat = match e.battery {
            Some(b) => b.to_string(),
            None => String::from("null"),
        };
        let dur = match e.duration_secs {
            Some(d) => d.to_string(),
            None => String::from("null"),
        };
        out.push_str(&format!(
            "  {{\"ts\":{},\"t\":\"{}\",\"n\":\"{}\",\"tr\":\"{}\",\"ev\":\"{}\",\"b\":{},\"d\":{}}}",
            e.timestamp_unix,
            escape_json_str(&e.time_label),
            escape_json_str(&e.name),
            e.transport.as_str(),
            e.event.as_str(),
            bat,
            dur
        ));
        if i + 1 < events.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = line.find(&needle)? + needle.len();
    let bytes = line.as_bytes();
    let mut i = start;
    let mut out = String::new();
    while i < bytes.len() {
        let ch = line[i..].chars().next()?;
        if ch == '\\' {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            let esc = line[i..].chars().next()?;
            match esc {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            i += esc.len_utf8();
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn extract_json_u64(line: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\":");
    let start = line.find(&needle)? + needle.len();
    let rest = line[start..].trim_start();
    if rest.starts_with("null") {
        return None;
    }
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse::<u64>().ok()
}

fn parse_history_json(raw: &str) -> Vec<DeviceEvent> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Some(name) = extract_json_str(trimmed, "n") else {
            continue;
        };
        let ts = extract_json_u64(trimmed, "ts").unwrap_or(0);
        let time_label = extract_json_str(trimmed, "t").unwrap_or_default();
        let tr = extract_json_str(trimmed, "tr")
            .map(|s| DeviceTransport::from_str(&s))
            .unwrap_or(DeviceTransport::Bluetooth);
        let ev = extract_json_str(trimmed, "ev")
            .map(|s| DeviceEventKind::from_str(&s))
            .unwrap_or(DeviceEventKind::Connected);
        let battery = extract_json_u64(trimmed, "b").and_then(|v| u8::try_from(v).ok());
        let duration_secs = extract_json_u64(trimmed, "d");
        out.push(DeviceEvent {
            timestamp_unix: ts,
            time_label,
            name,
            transport: tr,
            event: ev,
            battery,
            duration_secs,
        });
        if out.len() >= MAX_HISTORY_EVENTS {
            break;
        }
    }
    out
}

/// Enumerate currently present external USB devices via `cfgmgr32.dll` (zero external crates).
///
/// Returns `HashMap<canonical_usb_key, display_name>` filtered to real user-facing USB devices
/// (excluding internal Root Hubs, Generic USB Hubs, and Bluetooth radios which are tracked
/// separately under `DeviceTransport::Bluetooth`).
pub fn read_connected_usb_devices() -> HashMap<String, String> {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DevPropKey {
        fmtid: GUID,
        pid: u32,
    }

    type CmGetIdListSizeFn = unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32;
    type CmGetIdListFn = unsafe extern "system" fn(*const u16, *mut u16, u32, u32) -> u32;
    type CmLocateDevNodeFn = unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32;
    type CmGetDevNodePropFn =
        unsafe extern "system" fn(u32, *const DevPropKey, *mut u32, *mut u8, *mut u32, u32) -> u32;

    // DEVPKEY_Device_FriendlyName: {A45C254E-DF1C-4EFD-8020-67D146A850E0}, 14
    const KEY_FRIENDLY: DevPropKey = DevPropKey {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    // DEVPKEY_Device_BusReportedDeviceDesc: {540B947E-8B40-45BC-A8A2-6A0B894CBDA2}, 4
    const KEY_BUS_DESC: DevPropKey = DevPropKey {
        fmtid: GUID::from_u128(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2),
        pid: 4,
    };
    // DEVPKEY_Device_DeviceDesc: {A45C254E-DF1C-4EFD-8020-67D146A850E0}, 2
    const KEY_DEV_DESC: DevPropKey = DevPropKey {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 2,
    };

    const CM_GETIDLIST_FILTER_ENUMERATOR: u32 = 0x0000_0001;
    const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;

    let mut result: HashMap<String, String> = HashMap::new();

    unsafe {
        let Ok(hmod) = LoadLibraryW(w!("cfgmgr32.dll")) else {
            return result;
        };
        let Some(p_size) = GetProcAddress(hmod, windows::core::s!("CM_Get_Device_ID_List_SizeW"))
        else {
            return result;
        };
        let Some(p_list) = GetProcAddress(hmod, windows::core::s!("CM_Get_Device_ID_ListW")) else {
            return result;
        };
        let Some(p_loc) = GetProcAddress(hmod, windows::core::s!("CM_Locate_DevNodeW")) else {
            return result;
        };
        let Some(p_prop) = GetProcAddress(hmod, windows::core::s!("CM_Get_DevNode_PropertyW"))
        else {
            return result;
        };

        let get_size: CmGetIdListSizeFn = std::mem::transmute(p_size);
        let get_list: CmGetIdListFn = std::mem::transmute(p_list);
        let locate: CmLocateDevNodeFn = std::mem::transmute(p_loc);
        let get_prop: CmGetDevNodePropFn = std::mem::transmute(p_prop);

        let enum_usb: Vec<u16> = "USB\0".encode_utf16().collect();
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut chars: u32 = 0;
        if get_size(&mut chars, enum_usb.as_ptr(), flags) != 0 || chars < 2 {
            return result;
        }
        let mut buf = vec![0u16; chars as usize + 2];
        if get_list(enum_usb.as_ptr(), buf.as_mut_ptr(), chars, flags) != 0 {
            return result;
        }

        let read_str_prop = |devinst: u32, key: &DevPropKey| -> Option<String> {
            let mut ptype: u32 = 0;
            let mut sz: u32 = 512;
            let mut raw = vec![0u8; sz as usize];
            if get_prop(devinst, key, &mut ptype, raw.as_mut_ptr(), &mut sz, 0) == 0 && sz >= 4 {
                let u16_len = (sz as usize / 2).min(raw.len() / 2);
                let mut ws = Vec::with_capacity(u16_len);
                for chunk in raw[..u16_len * 2].chunks_exact(2) {
                    let v = u16::from_le_bytes([chunk[0], chunk[1]]);
                    if v == 0 {
                        break;
                    }
                    ws.push(v);
                }
                let s = String::from_utf16_lossy(&ws).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
            None
        };

        // Iterate multi-sz device instance IDs (e.g. USB\VID_046D&PID_C548\5&123456&0&1)
        let mut idx = 0usize;
        while idx < buf.len() && buf[idx] != 0 {
            let start = idx;
            while idx < buf.len() && buf[idx] != 0 {
                idx += 1;
            }
            let slice = &buf[start..idx];
            idx += 1;

            let id_str = String::from_utf16_lossy(slice);
            let upper = id_str.to_ascii_uppercase();
            // Skip root hubs and composite sub-interfaces (MI_XX) so each physical USB device
            // is represented once by its parent USB\VID_xxxx&PID_xxxx instance!
            if !upper.starts_with("USB\\VID_") || upper.contains("&MI_") {
                continue;
            }

            let mut dev_w = slice.to_vec();
            dev_w.push(0);
            let mut devinst: u32 = 0;
            if locate(&mut devinst, dev_w.as_ptr(), 0) != 0 {
                continue;
            }

            // Prefer BusReportedDeviceDesc (actual hardware USB product string) > FriendlyName > DeviceDesc
            let name = read_str_prop(devinst, &KEY_BUS_DESC)
                .filter(|s| !is_generic_usb_noise(s))
                .or_else(|| read_str_prop(devinst, &KEY_FRIENDLY).filter(|s| !is_generic_usb_noise(s)))
                .or_else(|| read_str_prop(devinst, &KEY_DEV_DESC).filter(|s| !is_generic_usb_noise(s)));

            let Some(clean_name) = name else {
                continue;
            };

            // Group by VID+PID so moving ports doesn't spam duplicates
            let key = upper.split('\\').nth(1).unwrap_or(&upper).to_string();
            result.entry(key).or_insert(clean_name);
        }
    }

    result
}

fn is_generic_usb_noise(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.is_empty()
        || low.contains("root hub")
        || low.contains("generic usb hub")
        || low.contains("generic superspeed usb hub")
        || low.contains("usb composite device")
        || low.contains("usb bileşik aygıt")
        || low.contains("genel usb hub")
        || low.contains("kök hub")
        || low.contains("bluetooth")
        || low.contains("integrated webcam")
        || low.contains("integrated camera")
        || low.contains("fingerprint")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip_preserves_bt_and_usb_events() {
        let events = vec![
            DeviceEvent {
                timestamp_unix: 1_734_260_000,
                time_label: "15.12 13:05:10".into(),
                name: "Tecno Sonic 1".into(),
                transport: DeviceTransport::Bluetooth,
                event: DeviceEventKind::Connected,
                battery: Some(85),
                duration_secs: None,
            },
            DeviceEvent {
                timestamp_unix: 1_734_263_660,
                time_label: "15.12 14:06:10".into(),
                name: "SanDisk \"Ultra\" (E:)".into(),
                transport: DeviceTransport::Usb,
                event: DeviceEventKind::Disconnected,
                battery: None,
                duration_secs: Some(3660),
            },
        ];
        let json = serialize_history_json(&events);
        let parsed = parse_history_json(&json);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Tecno Sonic 1");
        assert_eq!(parsed[0].transport, DeviceTransport::Bluetooth);
        assert_eq!(parsed[0].battery, Some(85));
        assert_eq!(parsed[1].name, "SanDisk \"Ultra\" (E:)");
        assert_eq!(parsed[1].transport, DeviceTransport::Usb);
        assert_eq!(parsed[1].event, DeviceEventKind::Disconnected);
        assert_eq!(parsed[1].duration_secs, Some(3660));
    }

    #[test]
    fn duration_formatting_handles_seconds_minutes_hours() {
        assert!(!format_duration_short(45).is_empty());
        assert!(!format_duration_short(125).is_empty());
        assert!(!format_duration_short(3720).is_empty());
    }
}
