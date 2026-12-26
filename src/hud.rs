use crate::logger;
use crate::shelf::extract_shell_icon_bgra;
use crate::winutil::{self, ComGuard, LoadedLibrary};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::IPropertyValue;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, SystemBatteryState, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_QWORD,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

// PKEY_Device_FriendlyName = {A45C254E-DF1C-4EFD-8020-67D146A850E0}, 14
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

// Undocumented Windows Core Audio PolicyConfig COM class for instant output switching
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

pub const WM_APP_HUD_UPDATE: u32 = WM_APP + 16;
const VK_CAPITAL: i32 = 0x14;
const VK_NUMLOCK: i32 = 0x90;
const VK_SCROLL: i32 = 0x91;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_headphone: bool,
}

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub icon_bgra: Option<(u32, u32, Vec<u8>)>,
    pub volume: u8,
    pub muted: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothDeviceKind {
    Earbuds,
    Headphones,
    Speaker,
    Mouse,
    Keyboard,
    Gamepad,
    Phone,
    Tablet,
    Watch,
    Generic,
}

impl BluetoothDeviceKind {
    pub fn is_audio(self) -> bool {
        matches!(self, Self::Earbuds | Self::Headphones | Self::Speaker)
    }
}

pub fn classify_bt_device(name: &str) -> BluetoothDeviceKind {
    let l = name.to_lowercase();
    if [
        "pods", "buds", "sonic", "tws", "earbud", "freebuds", "liberty", "qcy", "haylou",
        "enco", "airdots", "wf-", "ear (", "nothing ear", "soundcore", "tune ", "wave ",
        "tour pro", "kulak içi",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Earbuds;
    }
    if [
        "headphone", "headset", "wh-", "quietcomfort", "qc35", "qc45", "studio", "cloud",
        "arctis", "barracuda", "kraken", "major", "momentum", "xm3", "xm4", "xm5",
        "kulaklık", "jbl live", "stereo", "hands-free",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Headphones;
    }
    if [
        "speaker", "flip", "charge", "boom", "soundlink", "hoparlör", "xtreme", "emberton",
        "go 3", "go 4", "clip ",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Speaker;
    }
    if [
        "mouse", "fare", "fevell", "mx master", "mx anywhere", "viper", "deathadder",
        "superlight", "g305", "g502", "g pro", "ajazz", "attack shark", "aerox", "basilisk",
        "m720", "m650", "pebble", "lamzu", "pulsar",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Mouse;
    }
    if [
        "keyboard", "klavye", "keychron", "mx keys", "k380", "rk61", "rk84", "akko",
        "epomaker", "anne pro", "nuphy", "aula", "wooting",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Keyboard;
    }
    if [
        "xbox", "dualsense", "dualshock", "wireless controller", "gamepad", "8bitdo",
        "pro controller", "joy-con", "gamesir", "f710",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Gamepad;
    }
    if ["tab ", "ipad", "tablet"].iter().any(|k| l.contains(k)) {
        return BluetoothDeviceKind::Tablet;
    }
    if ["watch", "band", "fit ", "saat"].iter().any(|k| l.contains(k)) {
        return BluetoothDeviceKind::Watch;
    }
    if [
        "iphone", "galaxy s", "s23", "s24", "s25", "s26", "pixel", "xiaomi", "redmi",
        "oneplus", "phone", "telefon",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return BluetoothDeviceKind::Phone;
    }
    BluetoothDeviceKind::Generic
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceInfo {
    pub name: String,
    pub kind: BluetoothDeviceKind,
    pub battery: Option<u8>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RadioStatus {
    pub wifi_on: bool,
    pub bt_on: bool,
    pub airplane_on: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct ActiveDownload {
    pub filename: String,
    pub bytes: u64,
    pub speed_bps: f64,
}

#[derive(Debug, Clone)]
pub struct NotificationRecord {
    pub id: u64,
    pub app: String,
    pub title: String,
    pub body: String,
    pub time_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerInfo {
    pub charging: bool,
    pub percent: u8,
    /// Estimated minutes remaining until 100% charge when plugged in & charging.
    pub mins_to_full: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HudKind {
    Volume { percent: u8, muted: bool },
    Brightness { percent: u8 },
    Power { charging: bool, percent: u8, mins_to_full: Option<u32> },
    LowBattery { percent: u8 },
    KeyLock { label: &'static str, on: bool },
    AudioDevice { name: String, is_headphone: bool },
    Mic { muted: bool },
    Screenshot { clip_id: u64, width: u32, height: u32 },
    UsbDrive { letter: char, label: String, connected: bool },
    UsbDevice { name: String, connected: bool },
    BluetoothDevice {
        name: String,
        kind: BluetoothDeviceKind,
        battery: Option<u8>,
        detail_battery: Option<String>,
        volume: Option<u8>,
        connected: bool,
        low_battery: bool,
    },
    Notification { app: String, title: String, body: String },
    Toast { title: String, sub: String },
}

#[derive(Debug, Clone)]
pub struct HudBanner {
    pub kind: HudKind,
    pub expires_at: Instant,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MicState {
    pub available: bool,
    pub muted: bool,
    pub in_use: bool,
    pub peak: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivacyState {
    pub cam_in_use: bool,
    pub cam_app: String,
    pub mic_in_use: bool,
    pub mic_app: String,
}

pub struct SystemHud {
    hwnd_raw: isize,
    active: Arc<Mutex<Option<HudBanner>>>,
    master_vol: Arc<Mutex<(u8, bool)>>,
    mic_state: Arc<Mutex<MicState>>,
    privacy_state: Arc<Mutex<PrivacyState>>,
    output_devices: Arc<Mutex<(Vec<AudioOutputDevice>, Option<String>)>>,
    app_sessions: Arc<Mutex<Vec<AppAudioSession>>>,
    radio_status: Arc<Mutex<RadioStatus>>,
    bt_devices: Arc<Mutex<Vec<BluetoothDeviceInfo>>>,
    usb_device_count: Arc<std::sync::atomic::AtomicUsize>,
    active_download: Arc<Mutex<Option<ActiveDownload>>>,
    notification_history: Arc<Mutex<Vec<NotificationRecord>>>,
    device_history: crate::devices::DeviceHistoryStore,
    power_state: Arc<Mutex<Option<PowerInfo>>>,
    audio_panel_open: Arc<AtomicBool>,
    system_panel_open: Arc<AtomicBool>,
    dnd_enabled: Arc<AtomicBool>,
    lock_keys_enabled: Arc<AtomicBool>,
    usb_popup_enabled: Arc<AtomicBool>,
    device_change_flag: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl SystemHud {
    pub fn start(hwnd: HWND) -> Self {
        let active = Arc::new(Mutex::new(None));
        let master_vol = Arc::new(Mutex::new((50, false)));
        let mic_state = Arc::new(Mutex::new(MicState::default()));
        let privacy_state = Arc::new(Mutex::new(PrivacyState::default()));
        let output_devices = Arc::new(Mutex::new((Vec::new(), None)));
        let app_sessions = Arc::new(Mutex::new(Vec::new()));
        let radio_status = Arc::new(Mutex::new(RadioStatus::default()));
        let bt_devices = Arc::new(Mutex::new(Vec::new()));
        let usb_device_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let active_download = Arc::new(Mutex::new(None));
        let notification_history = Arc::new(Mutex::new(Vec::new()));
        let device_history = crate::devices::DeviceHistoryStore::load_or_new();
        let power_state = Arc::new(Mutex::new(read_power()));
        let audio_panel_open = Arc::new(AtomicBool::new(false));
        let system_panel_open = Arc::new(AtomicBool::new(false));
        let dnd_enabled = Arc::new(AtomicBool::new(false));
        let lock_keys_enabled = Arc::new(AtomicBool::new(true));
        let usb_popup_enabled = Arc::new(AtomicBool::new(true));
        let device_change_flag = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let active_bg = Arc::clone(&active);
        let vol_bg = Arc::clone(&master_vol);
        let mic_bg = Arc::clone(&mic_state);
        let priv_bg = Arc::clone(&privacy_state);
        let devs_bg = Arc::clone(&output_devices);
        let apps_bg = Arc::clone(&app_sessions);
        let radio_bg = Arc::clone(&radio_status);
        let bt_bg = Arc::clone(&bt_devices);
        let usb_cnt_bg = Arc::clone(&usb_device_count);
        let dl_bg = Arc::clone(&active_download);
        let notifs_bg = Arc::clone(&notification_history);
        let dev_hist_bg = device_history.clone();
        let pwr_bg = Arc::clone(&power_state);
        let audio_open_bg = Arc::clone(&audio_panel_open);
        let sys_open_bg = Arc::clone(&system_panel_open);
        let dnd_bg = Arc::clone(&dnd_enabled);
        let locks_bg = Arc::clone(&lock_keys_enabled);
        let usb_pop_bg = Arc::clone(&usb_popup_enabled);
        let dev_chg_bg = Arc::clone(&device_change_flag);
        let stop_bg = Arc::clone(&stop);
        let hwnd_raw = hwnd.0 as isize;

        let _ = thread::Builder::new()
            .name("system-hud".to_string())
            .spawn(move || {
                run_hud_monitor(
                    hwnd_raw,
                    active_bg,
                    vol_bg,
                    mic_bg,
                    priv_bg,
                    devs_bg,
                    apps_bg,
                    radio_bg,
                    bt_bg,
                    usb_cnt_bg,
                    dl_bg,
                    notifs_bg,
                    dev_hist_bg,
                    pwr_bg,
                    audio_open_bg,
                    sys_open_bg,
                    dnd_bg,
                    locks_bg,
                    usb_pop_bg,
                    dev_chg_bg,
                    stop_bg,
                );
            });

        Self {
            hwnd_raw,
            active,
            master_vol,
            mic_state,
            privacy_state,
            output_devices,
            app_sessions,
            radio_status,
            bt_devices,
            usb_device_count,
            active_download,
            notification_history,
            device_history,
            power_state,
            audio_panel_open,
            system_panel_open,
            dnd_enabled,
            lock_keys_enabled,
            usb_popup_enabled,
            device_change_flag,
            stop,
        }
    }

    pub fn sync_config_flags(&self, dnd: bool, lock_keys: bool, usb_popup: bool) {
        self.dnd_enabled.store(dnd, Ordering::Relaxed);
        self.lock_keys_enabled.store(lock_keys, Ordering::Relaxed);
        self.usb_popup_enabled.store(usb_popup, Ordering::Relaxed);
    }

    pub fn notify_device_change(&self) {
        self.device_change_flag.store(true, Ordering::Release);
    }

    pub fn device_history_snapshot(&self) -> Vec<crate::devices::DeviceEvent> {
        self.device_history.snapshot()
    }

    pub fn clear_device_history(&self) {
        self.device_history.clear();
    }

    pub fn export_device_history_csv(&self) -> Option<std::path::PathBuf> {
        self.device_history.export_csv_to_desktop()
    }

    pub fn privacy_state(&self) -> PrivacyState {
        self.privacy_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn connected_bt_devices(&self) -> Vec<BluetoothDeviceInfo> {
        self.bt_devices
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn connected_transport_counts(&self) -> (usize, usize) {
        let bt = self.bt_devices.lock().map(|g| g.len()).unwrap_or(0);
        let usb = self.usb_device_count.load(Ordering::Relaxed);
        (bt, usb)
    }

    /// Returns the live Bluetooth battery % matching an audio output device name (e.g. "TECNO Sonic 1").
    pub fn battery_for_audio_device(&self, dev_name: &str) -> Option<u8> {
        let dl = dev_name.to_lowercase();
        let list = self.connected_bt_devices();
        // 1. Exact or substring match with the specific output device name
        for d in &list {
            if let Some(pct) = d.battery {
                let nl = d.name.to_lowercase();
                if !nl.is_empty() && (dl.contains(&nl) || nl.contains(&dl)) {
                    return Some(pct);
                }
            }
        }
        None
    }

    pub fn notifications(&self) -> Vec<NotificationRecord> {
        self.notification_history
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn notification_count(&self) -> usize {
        self.notification_history
            .lock()
            .map(|g| g.len())
            .unwrap_or(0)
    }

    pub fn remove_notification(&self, id: u64) {
        if let Ok(mut g) = self.notification_history.lock() {
            g.retain(|n| n.id != id);
        }
    }

    pub fn clear_notifications(&self) {
        if let Ok(mut g) = self.notification_history.lock() {
            g.clear();
        }
    }

    pub fn set_panel_hints(&self, audio_open: bool, system_open: bool) {
        self.audio_panel_open.store(audio_open, Ordering::Relaxed);
        self.system_panel_open.store(system_open, Ordering::Relaxed);
    }

    pub fn active_download(&self) -> Option<ActiveDownload> {
        self.active_download.lock().ok().and_then(|g| g.clone())
    }

    pub fn radio_status(&self) -> RadioStatus {
        self.radio_status.lock().map(|g| *g).unwrap_or_default()
    }

    pub fn toggle_wifi(&self) {
        let cur = self.radio_status();
        let target_on = !cur.wifi_on;
        if let Ok(mut g) = self.radio_status.lock() {
            g.wifi_on = target_on;
            g.airplane_on = !g.wifi_on && !g.bt_on;
        }
        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || {
            if set_radio_kind_state(RadioKind::WiFi, target_on) {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: String::from(if target_on { crate::i18n::t("Wi-Fi Açıldı", "Wi-Fi Enabled") } else { crate::i18n::t("Wi-Fi Kapatıldı", "Wi-Fi Disabled") }),
                        sub: String::from(crate::i18n::t("Kablosuz bağlantı", "Wireless connection")),
                    },
                    Duration::from_millis(1800),
                );
            }
        });
    }

    pub fn toggle_bluetooth(&self) {
        let cur = self.radio_status();
        let target_on = !cur.bt_on;
        if let Ok(mut g) = self.radio_status.lock() {
            g.bt_on = target_on;
            g.airplane_on = !g.wifi_on && !g.bt_on;
        }
        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || {
            if set_radio_kind_state(RadioKind::Bluetooth, target_on) {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: String::from(if target_on {
                            crate::i18n::t("Bluetooth Açıldı", "Bluetooth Enabled")
                        } else {
                            crate::i18n::t("Bluetooth Kapatıldı", "Bluetooth Disabled")
                        }),
                        sub: String::from(crate::i18n::t("Kablosuz bağlantı", "Wireless connection")),
                    },
                    Duration::from_millis(1800),
                );
            }
        });
    }

    pub fn toggle_airplane(&self) {
        let cur = self.radio_status();
        let enable_airplane = !cur.airplane_on;
        let target_radios_on = !enable_airplane;
        if let Ok(mut g) = self.radio_status.lock() {
            g.airplane_on = enable_airplane;
            g.wifi_on = target_radios_on;
            g.bt_on = target_radios_on;
        }
        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || {
            let w_ok = set_radio_kind_state(RadioKind::WiFi, target_radios_on);
            let b_ok = set_radio_kind_state(RadioKind::Bluetooth, target_radios_on);
            if w_ok || b_ok {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: String::from(if enable_airplane {
                            crate::i18n::t("Uçak Modu Açık", "Airplane Mode On")
                        } else {
                            crate::i18n::t("Uçak Modu Kapalı", "Airplane Mode Off")
                        }),
                        sub: String::from(if enable_airplane {
                            crate::i18n::t("Wi-Fi ve Bluetooth kapatıldı", "Wi-Fi and Bluetooth disabled")
                        } else {
                            crate::i18n::t("Kablosuz bağlantılar açıldı", "Wireless connections enabled")
                        }),
                    },
                    Duration::from_millis(2000),
                );
            }
        });
    }

    pub fn eject_usb_drive(&self, letter: char) {
        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || {
            let ok = eject_removable_drive(letter);
            if ok {
                logger::info("hud", format!("USB disk güvenle çıkarıldı: {}:", letter));
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: format!("{}: {}", letter, crate::i18n::t("Güvenle Çıkarıldı ✓", "Safely Ejected ✓")),
                        sub: String::from(crate::i18n::t("USB belleği çıkarabilirsiniz", "Safe to remove USB drive")),
                    },
                    Duration::from_millis(2400),
                );
            } else {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: format!("{}: {}", letter, crate::i18n::t("Çıkarılamadı", "Eject Failed")),
                        sub: String::from(crate::i18n::t("Disk başka bir uygulama tarafından kullanılıyor", "Drive is in use by another app")),
                    },
                    Duration::from_millis(2400),
                );
            }
        });
    }

    pub fn master_volume(&self) -> (u8, bool) {
        self.master_vol.lock().map(|g| *g).unwrap_or((50, false))
    }

    pub fn mic_state(&self) -> MicState {
        self.mic_state.lock().map(|g| *g).unwrap_or_default()
    }

    pub fn output_devices(&self) -> (Vec<AudioOutputDevice>, Option<String>) {
        self.output_devices
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn app_sessions(&self) -> Vec<AppAudioSession> {
        self.app_sessions
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_app_volume(&self, pid: u32, percent: u8) {
        let pct = percent.min(100);
        if let Ok(mut g) = self.app_sessions.lock() {
            for s in g.iter_mut() {
                if s.pid == pid {
                    s.volume = pct;
                    if pct > 0 {
                        s.muted = false;
                    }
                }
            }
        }
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            apply_app_session_volume(pid, Some(pct), None);
        });
    }

    pub fn toggle_app_mute(&self, pid: u32) {
        let next_mute = {
            let Ok(mut g) = self.app_sessions.lock() else {
                return;
            };
            let Some(s) = g.iter_mut().find(|s| s.pid == pid) else {
                return;
            };
            s.muted = !s.muted;
            s.muted
        };
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            apply_app_session_volume(pid, None, Some(next_mute));
        });
    }

    pub fn select_output_device(&self, id: String) {
        let chosen = {
            let Ok(mut g) = self.output_devices.lock() else {
                return;
            };
            let Some(dev) = g.0.iter().find(|d| d.id == id).cloned() else {
                return;
            };
            g.1 = Some(dev.id.clone());
            dev
        };
        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            if set_default_audio_endpoint(&chosen.id) {
                logger::info("hud", format!("Ses çıkışı seçildi: {}", chosen.name));
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::AudioDevice {
                        name: chosen.name,
                        is_headphone: chosen.is_headphone,
                    },
                    Duration::from_millis(2200),
                );
            }
        });
    }

    pub fn push_toast(&self, title: String, sub: String) {
        push_hud(
            self.hwnd_raw,
            &self.active,
            HudKind::Toast { title, sub },
            Duration::from_millis(2000),
        );
    }

    /// Returns `(active_device_name, is_headphone, active_index, total_count)`.
    pub fn active_output_summary(&self) -> (String, bool, usize, usize) {
        if let Ok(g) = self.output_devices.lock() {
            let total = g.0.len();
            if let Some(ref cur_id) = g.1 {
                if let Some((idx, dev)) = g.0.iter().enumerate().find(|(_, d)| &d.id == cur_id) {
                    return (dev.name.clone(), dev.is_headphone, idx, total);
                }
            }
            if let Some(first) = g.0.first() {
                return (first.name.clone(), first.is_headphone, 0, total);
            }
        }
        (String::from(crate::i18n::t("Ses Çıkışı", "Audio Output")), false, 0, 0)
    }

    #[allow(dead_code)]
    pub fn cycle_output_device(&self) {
        let next_dev = {
            let Ok(mut g) = self.output_devices.lock() else {
                return;
            };
            if g.0.len() < 2 {
                return;
            }
            let cur_idx = g
                .1
                .as_ref()
                .and_then(|cid| g.0.iter().position(|d| &d.id == cid))
                .unwrap_or(0);
            let next_idx = (cur_idx + 1) % g.0.len();
            let dev = g.0[next_idx].clone();
            g.1 = Some(dev.id.clone());
            dev
        };

        let active = Arc::clone(&self.active);
        let hwnd_raw = self.hwnd_raw;
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            if set_default_audio_endpoint(&next_dev.id) {
                logger::info("hud", format!("Ses çıkışı değiştirildi: {}", next_dev.name));
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::AudioDevice {
                        name: next_dev.name,
                        is_headphone: next_dev.is_headphone,
                    },
                    Duration::from_millis(2200),
                );
            }
        });
    }

    pub fn toggle_mic_mute(&self) {
        let next_mute = {
            let Ok(mut g) = self.mic_state.lock() else {
                return;
            };
            if !g.available {
                return;
            }
            g.muted = !g.muted;
            g.muted
        };
        push_hud(
            self.hwnd_raw,
            &self.active,
            HudKind::Mic { muted: next_mute },
            Duration::from_millis(1600),
        );
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            if let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            {
                let dev = enumerator
                    .GetDefaultAudioEndpoint(eCapture, eCommunications)
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole));
                if let Ok(device) = dev {
                    if let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = ep.SetMute(next_mute, std::ptr::null());
                    }
                }
            }
        });
    }

    pub fn push_screenshot_hud(&self, clip_id: u64, width: u32, height: u32) {
        push_hud(
            self.hwnd_raw,
            &self.active,
            HudKind::Screenshot {
                clip_id,
                width,
                height,
            },
            Duration::from_millis(2800),
        );
    }

    pub fn power(&self) -> Option<(bool, u8)> {
        self.power_state
            .lock()
            .ok()
            .and_then(|g| g.map(|p| (p.charging, p.percent)))
    }

    pub fn power_info(&self) -> Option<PowerInfo> {
        self.power_state.lock().ok().and_then(|g| *g)
    }

    pub fn set_master_volume(&self, percent: u8) {
        let pct = percent.min(100);
        if let Ok(mut g) = self.master_vol.lock() {
            g.0 = pct;
            if pct > 0 {
                g.1 = false;
            }
        }
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            if let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            {
                if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                    if let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ =
                            ep.SetMasterVolumeLevelScalar(pct as f32 / 100.0, std::ptr::null());
                        if pct > 0 {
                            let _ = ep.SetMute(false, std::ptr::null());
                        }
                    }
                }
            }
        });
    }

    pub fn toggle_master_mute(&self) {
        let next_mute = if let Ok(mut g) = self.master_vol.lock() {
            g.1 = !g.1;
            g.1
        } else {
            return;
        };
        thread::spawn(move || unsafe {
            let _com = ComGuard::init_mta();
            if let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            {
                if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                    if let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = ep.SetMute(next_mute, std::ptr::null());
                    }
                }
            }
        });
    }

    pub fn current(&self) -> Option<HudBanner> {
        let now = Instant::now();
        if let Ok(mut guard) = self.active.lock() {
            if let Some(ref banner) = *guard {
                if now < banner.expires_at {
                    return Some(banner.clone());
                }
            }
            *guard = None;
        }
        None
    }

    pub fn is_active(&self) -> bool {
        self.current().is_some()
    }
}

impl Drop for SystemHud {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn push_hud(
    hwnd_raw: isize,
    active: &Arc<Mutex<Option<HudBanner>>>,
    kind: HudKind,
    dur: Duration,
) {
    if let Ok(mut guard) = active.lock() {
        *guard = Some(HudBanner {
            kind,
            expires_at: Instant::now() + dur,
        });
    }
    unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_APP_HUD_UPDATE,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

/// Switches Windows default audio output device across Console, Multimedia & Communications roles
/// via the native Core Audio `IPolicyConfig::SetDefaultEndpoint` COM vtable (slot 13).
unsafe fn set_default_audio_endpoint(device_id: &str) -> bool {
    #[link(name = "ole32")]
    extern "system" {
        fn CoCreateInstance(
            rclsid: *const GUID,
            punkouter: *mut c_void,
            dwclscontext: u32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT;
    }

    let mut raw: *mut c_void = std::ptr::null_mut();
    let hr = CoCreateInstance(
        &CLSID_POLICY_CONFIG_CLIENT,
        std::ptr::null_mut(),
        CLSCTX_ALL.0,
        &IID_POLICY_CONFIG,
        &mut raw,
    );
    if hr.is_err() || raw.is_null() {
        return false;
    }

    type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;
    type FnSetDefaultEndpoint = unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT;

    let vtable = *(raw as *const *const *const c_void);
    let set_default: FnSetDefaultEndpoint = std::mem::transmute(*vtable.add(13));
    let release: FnRelease = std::mem::transmute(*vtable.add(2));

    let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
    let r0 = set_default(raw, PCWSTR(wide.as_ptr()), 0); // eConsole
    let r1 = set_default(raw, PCWSTR(wide.as_ptr()), 1); // eMultimedia
    let _r2 = set_default(raw, PCWSTR(wide.as_ptr()), 2); // eCommunications
    release(raw);

    r0.is_ok() || r1.is_ok()
}

fn read_device_info(device: &IMMDevice) -> Option<AudioOutputDevice> {
    unsafe {
        let id_pwstr = device.GetId().ok()?;
        let id = id_pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id_pwstr.0 as *const _));

        let mut friendly = String::from("Ses Cihazı");
        if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
            if let Ok(mut pv) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) {
                let s = pv.to_string();
                if !s.trim().is_empty() {
                    friendly = s.trim().to_string();
                }
                let _ = PropVariantClear(&mut pv);
            }
        }

        let lower = friendly.to_ascii_lowercase();
        let is_headphone = [
            "headphone",
            "headset",
            "kulak",
            "airpods",
            "buds",
            "pods",
            "hands-free",
            "bluetooth",
            "earphone",
            "earbud",
            "jbl",
            "sony wh",
            "sony wf",
            "hyperx",
            "razer",
            "steelseries",
            "logitech g",
        ]
        .iter()
        .any(|kw| lower.contains(kw));

        Some(AudioOutputDevice {
            id,
            name: shorten_device_name(&friendly),
            is_headphone,
        })
    }
}

fn enumerate_output_devices() -> (Vec<AudioOutputDevice>, Option<AudioOutputDevice>) {
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return (Vec::new(), None);
        };
        let default_dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .and_then(|d| read_device_info(&d));

        let mut list = Vec::new();
        if let Ok(coll) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            if let Ok(count) = coll.GetCount() {
                for i in 0..count {
                    if let Ok(dev) = coll.Item(i) {
                        if let Some(info) = read_device_info(&dev) {
                            list.push(info);
                        }
                    }
                }
            }
        }
        (list, default_dev)
    }
}

fn read_mic_state() -> MicState {
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return MicState::default();
        };
        let Ok(device) = enumerator
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole))
        else {
            return MicState::default();
        };

        let muted = device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
            .and_then(|ep| ep.GetMute().ok())
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let peak = if muted {
            0.0
        } else {
            device
                .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                .ok()
                .and_then(|m| m.GetPeakValue().ok())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0)
        };

        let mut in_use = false;
        if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
            if let Ok(enum_sess) = mgr.GetSessionEnumerator() {
                if let Ok(count) = enum_sess.GetCount() {
                    for i in 0..count {
                        if let Ok(ctrl) = enum_sess.GetSession(i) {
                            if let Ok(state) = ctrl.GetState() {
                                if state == AudioSessionStateActive {
                                    in_use = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        MicState {
            available: true,
            muted,
            in_use,
            peak,
        }
    }
}

fn process_friendly_name_and_path(pid: u32) -> Option<(String, String)> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = std::path::Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())?
            .trim();
        if stem.is_empty()
            || stem.eq_ignore_ascii_case("dynamic_island")
            || stem.eq_ignore_ascii_case("airnotch")
        {
            return None;
        }
        let pretty = match stem.to_ascii_lowercase().as_str() {
            "chrome" => "Chrome".to_string(),
            "msedge" => "Edge".to_string(),
            "firefox" => "Firefox".to_string(),
            "zen" => "Zen".to_string(),
            "brave" => "Brave".to_string(),
            "opera" => "Opera".to_string(),
            "spotify" => "Spotify".to_string(),
            "discord" => "Discord".to_string(),
            "vlc" => "VLC".to_string(),
            "steamwebhelper" => "Steam".to_string(),
            "whatsapp" => "WhatsApp".to_string(),
            "telegram" => "Telegram".to_string(),
            "teams" | "ms-teams" => "Teams".to_string(),
            _ => {
                let mut chars = stem.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                    None => stem.to_string(),
                }
            }
        };
        Some((pretty, path))
    }
}

fn enumerate_app_audio_sessions(
    icon_cache: &mut HashMap<String, Option<(u32, u32, Vec<u8>)>>,
) -> Vec<AppAudioSession> {
    let mut out: Vec<AppAudioSession> = Vec::new();
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return out;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return out;
        };
        let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return out;
        };
        let Ok(enum_sess) = mgr.GetSessionEnumerator() else {
            return out;
        };
        let Ok(count) = enum_sess.GetCount() else {
            return out;
        };

        for i in 0..count {
            let Ok(ctrl) = enum_sess.GetSession(i) else {
                continue;
            };
            let Ok(state) = ctrl.GetState() else {
                continue;
            };
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = ctrl2.GetProcessId() else {
                continue;
            };
            let Some((name, exe_path)) = process_friendly_name_and_path(pid) else {
                continue;
            };
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let level = vol.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let active = state == AudioSessionStateActive;
            if let Some(existing) = out.iter_mut().find(|s| s.pid == pid) {
                existing.active |= active;
            } else {
                let icon_bgra = icon_cache
                    .entry(exe_path.clone())
                    .or_insert_with(|| extract_shell_icon_bgra(&exe_path))
                    .clone();
                out.push(AppAudioSession {
                    pid,
                    name,
                    exe_path,
                    icon_bgra,
                    volume: (level * 100.0).round() as u8,
                    muted,
                    active,
                });
            }
        }
    }
    out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.cmp(&b.name)));
    out.truncate(8);
    out
}

unsafe fn apply_app_session_volume(pid: u32, percent: Option<u8>, mute: Option<bool>) {
    let Ok(enumerator) =
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    else {
        return;
    };
    let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
        return;
    };
    let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
        return;
    };
    let Ok(enum_sess) = mgr.GetSessionEnumerator() else {
        return;
    };
    let Ok(count) = enum_sess.GetCount() else {
        return;
    };
    for i in 0..count {
        let Ok(ctrl) = enum_sess.GetSession(i) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        if ctrl2.GetProcessId().ok() != Some(pid) {
            continue;
        }
        if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
            if let Some(pct) = percent {
                let _ = vol.SetMasterVolume(pct as f32 / 100.0, std::ptr::null());
                if pct > 0 {
                    let _ = vol.SetMute(false, std::ptr::null());
                }
            }
            if let Some(m) = mute {
                let _ = vol.SetMute(m, std::ptr::null());
            }
        }
    }
}

fn read_master_volume(vol_if: &mut Option<IAudioEndpointVolume>) -> Option<(u8, bool)> {
    unsafe {
        if vol_if.is_none() {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let ep: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            *vol_if = Some(ep);
        }

        let ep = vol_if.as_ref()?;
        match (ep.GetMasterVolumeLevelScalar(), ep.GetMute()) {
            (Ok(scalar), Ok(muted)) => {
                let pct = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
                Some((pct, muted.as_bool()))
            }
            _ => {
                *vol_if = None;
                None
            }
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct SystemBatteryStateRaw {
    ac_on_line: u8,
    battery_present: u8,
    charging: u8,
    discharging: u8,
    spare1: [u8; 3],
    tag: u8,
    max_capacity: u32,
    remaining_capacity: u32,
    rate: i32,
    estimated_time: u32,
    default_alert1: u32,
    default_alert2: u32,
}

fn read_charge_mins_to_full() -> Option<u32> {
    unsafe {
        let mut raw = SystemBatteryStateRaw::default();
        let status = CallNtPowerInformation(
            SystemBatteryState,
            None,
            0,
            Some(&mut raw as *mut _ as *mut c_void),
            std::mem::size_of::<SystemBatteryStateRaw>() as u32,
        );
        if status.0 != 0 || raw.battery_present == 0 || raw.charging == 0 {
            return None;
        }
        if raw.max_capacity > raw.remaining_capacity && raw.rate > 0 {
            let missing_mwh = (raw.max_capacity - raw.remaining_capacity) as f64;
            let mins = ((missing_mwh / (raw.rate as f64)) * 60.0).round() as u32;
            Some(mins.clamp(1, 600))
        } else {
            None
        }
    }
}

pub fn format_charge_eta_tr(mins: u32) -> String {
    let m_u = crate::i18n::t("dk", "m");
    let h_u = crate::i18n::t("sa", "h");
    if mins < 60 {
        format!("~{} {m_u}", mins.max(1))
    } else {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("~{h} {h_u}")
        } else {
            format!("~{h} {h_u} {m} {m_u}")
        }
    }
}

fn read_power() -> Option<PowerInfo> {
    unsafe {
        let mut st = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut st).is_err() {
            return None;
        }
        if st.BatteryLifePercent == 255 {
            return None;
        }
        let charging = st.ACLineStatus == 1;
        let percent = st.BatteryLifePercent.min(100);
        let mins_to_full = if charging && percent < 100 {
            read_charge_mins_to_full()
        } else {
            None
        };
        Some(PowerInfo {
            charging,
            percent,
            mins_to_full,
        })
    }
}

fn read_key_toggled(vk: i32) -> bool {
    unsafe { (GetKeyState(vk) & 1) != 0 }
}

const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const GENERIC_READ_FLAG: u32 = 0x8000_0000;

extern "system" {
    fn DeviceIoControl(
        hdevice: *mut std::ffi::c_void,
        dwiocontrolcode: u32,
        lpinbuffer: *const std::ffi::c_void,
        ninbuffersize: u32,
        lpoutbuffer: *mut std::ffi::c_void,
        noutbuffersize: u32,
        lpbytesreturned: *mut u32,
        lpoverlapped: *mut std::ffi::c_void,
    ) -> i32;
}

fn open_lcd_handle() -> Option<HANDLE> {
    unsafe {
        let h = CreateFileW(
            w!("\\\\.\\LCD"),
            GENERIC_READ_FLAG,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        if h.is_invalid() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(h)
        }
    }
}

fn read_lcd_brightness(handle: HANDLE) -> Option<u8> {
    unsafe {
        let mut buf = [0u8; 8];
        let mut ret = 0u32;
        let ok = DeviceIoControl(
            handle.0,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            std::ptr::null(),
            0,
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        );
        if ok != 0 && ret >= 3 {
            let val = if buf[0] == 2 { buf[2] } else { buf[1] };
            Some(val.min(100))
        } else {
            None
        }
    }
}

fn shorten_device_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 36 {
        return trimmed.to_string();
    }
    let mut out = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        if i >= 35 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

const DRIVE_REMOVABLE: u32 = 2;
const GENERIC_WRITE_FLAG: u32 = 0x4000_0000;
const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
const IOCTL_STORAGE_MEDIA_REMOVAL: u32 = 0x002D_4804;
const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;

fn read_removable_drives() -> HashMap<char, String> {
    let mut out = HashMap::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if (mask & (1 << i)) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_REMOVABLE {
                continue;
            }
            let mut vol_buf = [0u16; 128];
            let mut label = String::from("USB Disk");
            if GetVolumeInformationW(
                PCWSTR(root.as_ptr()),
                Some(&mut vol_buf),
                None,
                None,
                None,
                None,
            )
            .is_ok()
            {
                let nul = vol_buf.iter().position(|&c| c == 0).unwrap_or(0);
                let s = String::from_utf16_lossy(&vol_buf[..nul]).trim().to_string();
                if !s.is_empty() {
                    label = s;
                }
            }
            out.insert(letter, label);
        }
    }
    out
}

fn eject_removable_drive(letter: char) -> bool {
    unsafe {
        let dev_path = HSTRING::from(format!("\\\\.\\{letter}:"));
        let Ok(h) = CreateFileW(
            &dev_path,
            GENERIC_READ_FLAG | GENERIC_WRITE_FLAG,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        ) else {
            return false;
        };
        if h.is_invalid() || h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut ret = 0u32;
        let _ = DeviceIoControl(
            h.0,
            FSCTL_LOCK_VOLUME,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
        let _ = DeviceIoControl(
            h.0,
            FSCTL_DISMOUNT_VOLUME,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
        let prevent: u8 = 0;
        let _ = DeviceIoControl(
            h.0,
            IOCTL_STORAGE_MEDIA_REMOVAL,
            &prevent as *const u8 as *const _,
            1,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
        let ejected = DeviceIoControl(
            h.0,
            IOCTL_STORAGE_EJECT_MEDIA,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        ) != 0;
        let _ = CloseHandle(h);
        ejected
    }
}

fn read_radio_status() -> RadioStatus {
    let mut st = RadioStatus::default();
    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.get() {
            let mut saw_any = false;
            for radio in radios {
                if let (Ok(kind), Ok(state)) = (radio.Kind(), radio.State()) {
                    let is_on = state == RadioState::On;
                    if kind == RadioKind::WiFi {
                        st.wifi_on = is_on;
                        saw_any = true;
                    } else if kind == RadioKind::Bluetooth {
                        st.bt_on = is_on;
                        saw_any = true;
                    }
                }
            }
            if saw_any {
                st.airplane_on = !st.wifi_on && !st.bt_on;
            }
        }
    }
    st
}

fn set_radio_kind_state(target_kind: RadioKind, on: bool) -> bool {
    let target_state = if on { RadioState::On } else { RadioState::Off };
    let mut changed = false;
    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.get() {
            for radio in radios {
                if radio.Kind().ok() == Some(target_kind) {
                    if let Ok(set_op) = radio.SetStateAsync(target_state) {
                        let _ = set_op.get();
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

/// Dynamically reads `DEVPKEY_Bluetooth_Battery` (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, 2`)
/// across all currently present Windows Bluetooth PnP nodes via `cfgmgr32.dll`.
/// Returns a map keyed by lowercase 12-hex MAC address AND lowercase device name -> battery %.
fn read_pnp_bluetooth_batteries() -> HashMap<String, u8> {
    use windows::core::PCSTR;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DevPropKey {
        fmtid: GUID,
        pid: u32,
    }

    type FnGetListSize = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
    type FnGetList = unsafe extern "system" fn(PCWSTR, *mut u16, u32, u32) -> u32;
    type FnLocate = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
    type FnGetProp = unsafe extern "system" fn(u32, *const DevPropKey, *mut u32, *mut u8, *mut u32, u32) -> u32;

    const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;
    const DEVPKEY_BT_BATTERY: DevPropKey = DevPropKey {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    const DEVPKEY_FRIENDLY_NAME: DevPropKey = DevPropKey {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };

    let mut out = HashMap::new();
    unsafe {
        let Some(lib) = LoadedLibrary::load(w!("cfgmgr32.dll")) else {
            return out;
        };
        let p_size = lib.get_proc(PCSTR(b"CM_Get_Device_ID_List_SizeW\0".as_ptr()));
        let p_list = lib.get_proc(PCSTR(b"CM_Get_Device_ID_ListW\0".as_ptr()));
        let p_loc = lib.get_proc(PCSTR(b"CM_Locate_DevNodeW\0".as_ptr()));
        let p_prop = lib.get_proc(PCSTR(b"CM_Get_DevNode_PropertyW\0".as_ptr()));

        if let (Some(f_size), Some(f_list), Some(f_loc), Some(f_prop)) = (p_size, p_list, p_loc, p_prop) {
            let get_size: FnGetListSize = std::mem::transmute(f_size);
            let get_list: FnGetList = std::mem::transmute(f_list);
            let locate: FnLocate = std::mem::transmute(f_loc);
            let get_prop: FnGetProp = std::mem::transmute(f_prop);

            let mut list_len: u32 = 0;
            if get_size(&mut list_len, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT) == 0
                && list_len > 1
                && list_len < 4 * 1024 * 1024
            {
                let mut buf = vec![0u16; list_len as usize];
                if get_list(PCWSTR::null(), buf.as_mut_ptr(), list_len, CM_GETIDLIST_FILTER_PRESENT) == 0 {
                    let mut start = 0usize;
                    while start < buf.len() && buf[start] != 0 {
                        let end = buf[start..].iter().position(|&c| c == 0).map(|o| start + o).unwrap_or(buf.len());
                        let id_slice = &buf[start..end];
                        let id_str = String::from_utf16_lossy(id_slice);
                        let upper = id_str.to_ascii_uppercase();
                        if upper.starts_with("BTHENUM\\") || upper.starts_with("BTHLE\\") || upper.starts_with("BTHLEDEVICE\\") {
                            let mut devinst: u32 = 0;
                            if locate(&mut devinst, PCWSTR(buf[start..].as_ptr()), 0) == 0 {
                                let mut prop_type: u32 = 0;
                                let mut bat: u8 = 0;
                                let mut bat_len: u32 = 1;
                                if get_prop(
                                    devinst,
                                    &DEVPKEY_BT_BATTERY,
                                    &mut prop_type,
                                    &mut bat as *mut u8,
                                    &mut bat_len,
                                    0,
                                ) == 0
                                    && bat <= 100
                                {
                                    if let Some(mac) = extract_bt_mac_hex(&upper) {
                                        out.insert(mac, bat);
                                    }
                                    let mut name_buf = [0u16; 128];
                                    let mut name_bytes = (name_buf.len() * 2) as u32;
                                    let mut name_type: u32 = 0;
                                    if get_prop(
                                        devinst,
                                        &DEVPKEY_FRIENDLY_NAME,
                                        &mut name_type,
                                        name_buf.as_mut_ptr() as *mut u8,
                                        &mut name_bytes,
                                        0,
                                    ) == 0
                                    {
                                        let nlen = name_buf.iter().position(|&c| c == 0).unwrap_or(0);
                                        if nlen > 0 {
                                            let fname = String::from_utf16_lossy(&name_buf[..nlen]).to_lowercase();
                                            out.insert(fname, bat);
                                        }
                                    }
                                }
                            }
                        }
                        start = end + 1;
                    }
                }
            }
        }
    }
    out
}

/// Extracts a 12-hex-character Bluetooth MAC address from a Windows PnP or AEP device ID.
fn extract_bt_mac_hex(id: &str) -> Option<String> {
    // 1. Colon-separated MAC in AEP IDs: "...-08:e4:df:77:5a:64"
    if let Some(pos) = id.rfind('-') {
        let tail = &id[pos + 1..];
        let hex: String = tail.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() == 12 {
            return Some(hex.to_ascii_lowercase());
        }
    }
    // 2. Contiguous 12-hex MAC in PnP IDs: "DEV_08E4DF775A64", "BLUETOOTHDEVICE_08E4DF775A64", "_4BE5C013BBC1"
    for part in id.split(['\\', '&', '_']) {
        if part.len() == 12 && part.chars().all(|c| c.is_ascii_hexdigit()) {
            let lower = part.to_ascii_lowercase();
            if lower != "000000000000" {
                return Some(lower);
            }
        }
    }
    None
}

fn format_airpods_detail(ap: &crate::airpods::AirPodsTelemetry) -> Option<String> {
    let mut parts = Vec::new();
    let en = crate::i18n::is_en();
    if let Some(l) = ap.left {
        let chg = if ap.left_charging { "⚡" } else { "" };
        parts.push(if en { format!("L {l}%{chg}") } else { format!("L %{l}{chg}") });
    }
    if let Some(r) = ap.right {
        let chg = if ap.right_charging { "⚡" } else { "" };
        parts.push(if en { format!("R {r}%{chg}") } else { format!("R %{r}{chg}") });
    }
    if let Some(c) = ap.case {
        let chg = if ap.case_charging { "⚡" } else { "" };
        parts.push(if en { format!("Case {c}%{chg}") } else { format!("Kutu %{c}{chg}") });
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

/// Cleans Windows Core Audio endpoint prefixes like `"Kulaklıklar (TECNO Sonic 1)"` -> `"TECNO Sonic 1"`.
fn clean_headphone_display_name(raw: &str) -> String {
    let t = raw.trim();
    if let (Some(l), Some(r)) = (t.find('('), t.rfind(')')) {
        if r > l + 1 {
            let inner = t[l + 1..r].trim();
            let stripped = inner
                .trim_end_matches(" Stereo")
                .trim_end_matches(" Hands-Free AG Audio")
                .trim_end_matches(" Hands-Free")
                .trim();
            if !stripped.is_empty() {
                return stripped.to_string();
            }
        }
    }
    t.trim_end_matches(" Hands-Free AG")
        .trim_end_matches(" Hands-Free")
        .trim()
        .to_string()
}

fn read_connected_bluetooth_devices() -> HashMap<String, (String, Option<u8>)> {
    let mut out = HashMap::new();
    let pnp_bats = read_pnp_bluetooth_batteries();
    // 1. Direct cfgmgr32 PnP Bluetooth devices that report DEVPKEY_Bluetooth_Battery (100% reliable on Win10/11!)
    //    `pnp_bats` contains both 12-hex MAC keys and lowercase friendly name keys; keep friendly names.
    for (k, &bat) in &pnp_bats {
        let is_mac = k.len() == 12 && k.chars().all(|c| c.is_ascii_hexdigit());
        if !is_mac && !k.is_empty() {
            let clean = clean_headphone_display_name(k);
            // Preserve nice casing if possible (fallback to title-like clean name)
            out.insert(format!("pnp:{}", clean.to_lowercase()), (clean, Some(bat)));
        }
    }
    // 2. Also merge WinRT DeviceInformation AEP query (for devices with nicer display casing or without battery)
    let aqs = HSTRING::from(
        "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\") AND System.Devices.Aep.IsConnected:=System.StructuredQueryType.Boolean#True",
    );
    let prop_key = HSTRING::from("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&aqs) {
        if let Ok(list) = op.get() {
            for dev in list {
                let Ok(id) = dev.Id().map(|s| s.to_string()) else {
                    continue;
                };
                let Ok(name) = dev.Name().map(|s| s.to_string()) else {
                    continue;
                };
                if name.trim().is_empty() {
                    continue;
                }
                let mut battery: Option<u8> = None;
                if let Ok(map) = dev.Properties() {
                    if let Ok(val) = map.Lookup(&prop_key) {
                        if let Ok(pv) = val.cast::<IPropertyValue>() {
                            if let Ok(b) = pv.GetUInt8() {
                                if b <= 100 {
                                    battery = Some(b);
                                }
                            }
                        }
                    }
                }
                if battery.is_none() {
                    if let Some(mac) = extract_bt_mac_hex(&id) {
                        battery = pnp_bats.get(&mac).copied();
                    }
                }
                if battery.is_none() {
                    let lname = name.to_lowercase();
                    battery = pnp_bats
                        .iter()
                        .find(|(k, _)| k.contains(&lname) || lname.contains(k.as_str()))
                        .map(|(_, &v)| v);
                }
                let clean = shorten_device_name(&name);
                // Remove duplicate pnp: entry if WinRT gave us the nicer cased name
                out.remove(&format!("pnp:{}", clean.to_lowercase()));
                out.insert(id, (clean, battery));
            }
        }
    }
    out
}

// --- Live Windows Notification Mirror (zero-dependency WAL XML tailer) ---

struct NotificationWatcher {
    wal_path: std::path::PathBuf,
    last_len: u64,
    seen: HashSet<u64>,
}

impl NotificationWatcher {
    fn new() -> Self {
        let local = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let wal_path = local
            .join("Microsoft")
            .join("Windows")
            .join("Notifications")
            .join("wpndatabase.db-wal");
        let last_len = std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
        let mut seen = HashSet::new();
        // Seed recent hashes from the tail so historical toasts never replay on startup
        if last_len > 0 {
            let start = last_len.saturating_sub(65_536);
            if let Some(chunk) = read_shared_slice(&wal_path, start, 65_536) {
                for (h, _, _, _) in extract_toasts_from_bytes(&chunk) {
                    seen.insert(h);
                }
            }
        }
        Self {
            wal_path,
            last_len,
            seen,
        }
    }

    fn poll(&mut self) -> Option<(String, String, String)> {
        let cur_len = std::fs::metadata(&self.wal_path).ok()?.len();
        if cur_len == self.last_len {
            return None;
        }
        let start = if cur_len > self.last_len {
            self.last_len.saturating_sub(512)
        } else {
            // WAL was checkpointed/truncated
            0
        };
        let to_read = (cur_len - start).min(131_072) as usize;
        self.last_len = cur_len;
        let chunk = read_shared_slice(&self.wal_path, start, to_read)?;
        let mut latest: Option<(String, String, String)> = None;
        for (h, app, title, body) in extract_toasts_from_bytes(&chunk) {
            if self.seen.insert(h) {
                latest = Some((app, title, body));
            }
        }
        if self.seen.len() > 2048 {
            self.seen.clear();
        }
        latest
    }
}

fn read_shared_slice(path: &std::path::Path, offset: u64, max_len: usize) -> Option<Vec<u8>> {
    // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE = 0x7
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x7)
        .open(path)
        .ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; max_len];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(buf)
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn extract_toasts_from_bytes(bytes: &[u8]) -> Vec<(u64, String, String, String)> {
    let mut out = Vec::new();
    let open = b"<toast";
    let close = b"</toast>";
    let mut pos = 0usize;
    while pos + open.len() < bytes.len() {
        let Some(rel) = bytes[pos..].windows(open.len()).position(|w| w == open) else {
            break;
        };
        let start = pos + rel;
        let search_end = (start + 8192).min(bytes.len());
        let Some(rel_end) = bytes[start..search_end]
            .windows(close.len())
            .position(|w| w == close)
        else {
            pos = start + open.len();
            continue;
        };
        let end = start + rel_end + close.len();
        let xml_slice = &bytes[start..end];
        if let Ok(xml) = std::str::from_utf8(xml_slice) {
            let texts = extract_xml_text_nodes(xml);
            if let Some(first) = texts.first() {
                let title: String = winutil::strip_ansi_and_controls(first, false)
                    .trim()
                    .chars()
                    .take(128)
                    .collect();
                let body: String = texts
                    .get(1)
                    .map(|b| {
                        winutil::strip_ansi_and_controls(b, false)
                            .trim()
                            .chars()
                            .take(256)
                            .collect()
                    })
                    .unwrap_or_default();
                let app = infer_toast_app(xml);
                if !title.is_empty() {
                    let h = fnv1a_64(format!("{app}|{title}|{body}").as_bytes());
                    out.push((h, app, title, body));
                }
            }
        }
        pos = end;
    }
    out
}

fn extract_xml_text_nodes(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<text") {
        rest = &rest[pos + 5..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        if rest[..gt].ends_with('/') {
            rest = &rest[gt + 1..];
            continue;
        }
        rest = &rest[gt + 1..];
        let Some(end) = rest.find("</text>") else {
            break;
        };
        let raw = xml_unescape(rest[..end].trim());
        if !raw.is_empty() {
            out.push(raw);
        }
        rest = &rest[end + 7..];
        if out.len() >= 3 {
            break;
        }
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

fn infer_toast_app(xml: &str) -> String {
    let low = xml.to_ascii_lowercase();
    if low.contains("whatsapp") {
        String::from("WhatsApp")
    } else if low.contains("discord") {
        String::from("Discord")
    } else if low.contains("telegram") {
        String::from("Telegram")
    } else if low.contains("outlook") || low.contains("mail") {
        String::from("E-posta")
    } else if low.contains("teams") {
        String::from("Teams")
    } else if low.contains("steam") {
        String::from("Steam")
    } else if low.contains("chrome") || low.contains("edge") || low.contains("zen") {
        String::from(crate::i18n::t("Tarayıcı", "Browser"))
    } else {
        String::from(crate::i18n::t("Bildirim", "Notification"))
    }
}

// --- Active Browser / App Download Tracker (Downloads folder partial files) ---

struct DownloadTracker {
    dirs: Vec<std::path::PathBuf>,
    prev_sizes: HashMap<std::path::PathBuf, (u64, Instant)>,
}

impl DownloadTracker {
    fn new() -> Self {
        let mut dirs = Vec::new();
        if let Some(profile) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) {
            let d1 = profile.join("Downloads");
            if d1.exists() {
                dirs.push(d1);
            }
            let d2 = profile.join("OneDrive").join("Downloads");
            if d2.exists() {
                dirs.push(d2);
            }
        }
        Self {
            dirs,
            prev_sizes: HashMap::new(),
        }
    }

    /// Returns `(current_active_download, optional_just_completed_filename)`.
    fn poll(&mut self) -> (Option<ActiveDownload>, Option<String>) {
        let now = Instant::now();
        let mut found: HashMap<std::path::PathBuf, u64> = HashMap::new();
        let mut best: Option<ActiveDownload> = None;

        for dir in &self.dirs {
            let Ok(rd) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let path = entry.path();
                let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "crdownload" | "part" | "opdownload" | "download" | "!ut"
                ) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let modified_recent = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|e| e <= Duration::from_secs(12))
                    .unwrap_or(false);
                if !modified_recent {
                    continue;
                }
                let sz = meta.len();
                found.insert(path.clone(), sz);

                let speed = if let Some(&(prev_sz, prev_t)) = self.prev_sizes.get(&path) {
                    let dt = now.duration_since(prev_t).as_secs_f64().max(0.2);
                    (sz.saturating_sub(prev_sz) as f64) / dt
                } else {
                    0.0
                };
                let fname = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_else(|| crate::i18n::t("İndirme", "Download"))
                    .to_string();
                let cand = ActiveDownload {
                    filename: shorten_device_name(&fname),
                    bytes: sz,
                    speed_bps: speed,
                };
                if best.as_ref().map(|b| cand.bytes > b.bytes).unwrap_or(true) {
                    best = Some(cand);
                }
            }
        }

        // Detect completed download (partial file disappeared after reaching >= 128 KB)
        let mut completed: Option<String> = None;
        for (old_path, &(old_sz, _)) in &self.prev_sizes {
            if !found.contains_key(old_path) && old_sz >= 128 * 1024 {
                if let Some(stem) = old_path.file_stem().and_then(|s| s.to_str()) {
                    completed = Some(shorten_device_name(stem));
                }
            }
        }

        self.prev_sizes.clear();
        for (p, sz) in found {
            self.prev_sizes.insert(p, (sz, now));
        }

        (best, completed)
    }
}

/// Scans Windows 11 `CapabilityAccessManager\ConsentStore\<cap>` (`webcam` or `microphone`,
/// both UWP packaged and `NonPackaged` desktop Win32 subkeys) to see if any process currently
/// has `LastUsedTimeStart > 0` and `LastUsedTimeStop == 0`.
fn read_capability_in_use(cap: &str) -> Option<String> {
    fn check_subkeys_under(base_path: &str, non_packaged: bool) -> Option<String> {
        unsafe {
            let wide_base = HSTRING::from(base_path);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &wide_base, 0, KEY_READ, &mut hkey).is_err() {
                return None;
            }
            let mut found: Option<String> = None;
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                idx += 1;
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if !non_packaged && sub_name.eq_ignore_ascii_case("NonPackaged") {
                    continue;
                }

                let sub_w = HSTRING::from(&sub_name);
                let mut start_t: u64 = 0;
                let mut start_sz = std::mem::size_of::<u64>() as u32;
                let mut stop_t: u64 = 1;
                let mut stop_sz = std::mem::size_of::<u64>() as u32;

                let ok_start = RegGetValueW(
                    hkey,
                    &sub_w,
                    w!("LastUsedTimeStart"),
                    RRF_RT_REG_QWORD,
                    None,
                    Some(&mut start_t as *mut _ as *mut _),
                    Some(&mut start_sz),
                )
                .is_ok();
                let ok_stop = RegGetValueW(
                    hkey,
                    &sub_w,
                    w!("LastUsedTimeStop"),
                    RRF_RT_REG_QWORD,
                    None,
                    Some(&mut stop_t as *mut _ as *mut _),
                    Some(&mut stop_sz),
                )
                .is_ok();

                if ok_start && ok_stop && start_t > 0 && stop_t == 0 {
                    found = Some(prettify_consent_app_name(&sub_name));
                    break;
                }
            }
            let _ = RegCloseKey(hkey);
            found
        }
    }

    let root = format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{cap}"
    );
    let non_pkg = format!("{root}\\NonPackaged");
    check_subkeys_under(&non_pkg, true).or_else(|| check_subkeys_under(&root, false))
}

fn prettify_consent_app_name(raw: &str) -> String {
    // NonPackaged format: C:#Users#...#Discord.exe
    let last_seg = raw
        .rsplit(['#', '\\', '/'])
        .next()
        .unwrap_or(raw)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE");
    let base = last_seg.split('_').next().unwrap_or(last_seg);
    let base = base.rsplit('.').next().unwrap_or(base);
    match base.to_ascii_lowercase().as_str() {
        "windowscamera" | "camera" => String::from(crate::i18n::t("Kamera", "Camera")),
        "discord" => String::from("Discord"),
        "teams" | "ms-teams" => String::from("Teams"),
        "zoom" => String::from("Zoom"),
        "obs64" | "obs" => String::from("OBS Studio"),
        "chrome" => String::from("Chrome"),
        "msedge" => String::from("Edge"),
        "firefox" => String::from("Firefox"),
        "telegram" => String::from("Telegram"),
        "whatsapp" => String::from("WhatsApp"),
        _ => {
            let mut chars = base.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::from(crate::i18n::t("Uygulama", "App")),
            }
        }
    }
}

/// Prevents cross-model BLE telemetry overwrites (e.g. a nearby Beats or AirPods Max overwriting
/// a connected AirPods Pro's battery), while still matching generic `"AirPods"` names.
fn apple_ble_matches_bt_name(bt_name: &str, ble_model: &str) -> bool {
    let b = bt_name.to_ascii_lowercase();
    let m = ble_model.to_ascii_lowercase();
    let b_is_beats = b.contains("beats");
    let m_is_beats = m.contains("beats");
    if b_is_beats != m_is_beats {
        return false;
    }
    if b.contains("max") != m.contains("max") && (b.contains("max") || m.contains("max")) {
        return false;
    }
    if b.contains("pro") && !m.contains("pro") {
        return false;
    }
    b.contains("airpods") || b_is_beats
}

#[allow(clippy::too_many_arguments)]
fn run_hud_monitor(
    hwnd_raw: isize,
    active: Arc<Mutex<Option<HudBanner>>>,
    master_vol: Arc<Mutex<(u8, bool)>>,
    mic_state: Arc<Mutex<MicState>>,
    privacy_state: Arc<Mutex<PrivacyState>>,
    output_devices: Arc<Mutex<(Vec<AudioOutputDevice>, Option<String>)>>,
    app_sessions: Arc<Mutex<Vec<AppAudioSession>>>,
    radio_status: Arc<Mutex<RadioStatus>>,
    bt_devices: Arc<Mutex<Vec<BluetoothDeviceInfo>>>,
    usb_device_count: Arc<std::sync::atomic::AtomicUsize>,
    active_download: Arc<Mutex<Option<ActiveDownload>>>,
    notification_history: Arc<Mutex<Vec<NotificationRecord>>>,
    device_history: crate::devices::DeviceHistoryStore,
    power_state: Arc<Mutex<Option<PowerInfo>>>,
    audio_panel_open: Arc<AtomicBool>,
    system_panel_open: Arc<AtomicBool>,
    dnd_enabled: Arc<AtomicBool>,
    lock_keys_enabled: Arc<AtomicBool>,
    usb_popup_enabled: Arc<AtomicBool>,
    device_change_flag: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let _com = ComGuard::init_mta();

    let mut vol_if: Option<IAudioEndpointVolume> = None;
    let mut last_vol = read_master_volume(&mut vol_if);
    if let Some(v) = last_vol {
        if let Ok(mut g) = master_vol.lock() {
            *g = v;
        }
    }
    let mut last_mic = read_mic_state();
    if let Ok(mut g) = mic_state.lock() {
        *g = last_mic;
    }
    let (init_devs, init_def) = enumerate_output_devices();
    let mut last_audio_dev_id = init_def.as_ref().map(|d| d.id.clone());
    if let Ok(mut g) = output_devices.lock() {
        *g = (init_devs, last_audio_dev_id.clone());
    }

    let mut last_power = read_power();
    if let Ok(mut g) = power_state.lock() {
        *g = last_power;
    }
    let mut last_caps = read_key_toggled(VK_CAPITAL);
    let mut last_num = read_key_toggled(VK_NUMLOCK);
    let mut last_scroll = read_key_toggled(VK_SCROLL);
    let lcd_handle = open_lcd_handle();
    let mut last_brightness = lcd_handle.and_then(read_lcd_brightness);
    let mut warned_low_battery = last_power
        .map(|p| !p.charging && p.percent <= 20)
        .unwrap_or(false);
    let mut notified_full_battery = last_power
        .map(|p| p.charging && p.percent >= 100)
        .unwrap_or(false);
    let mut app_icon_cache: HashMap<String, Option<(u32, u32, Vec<u8>)>> = HashMap::new();
    let mut last_drive_mask: u32 = unsafe { GetLogicalDrives() };
    let mut last_usb = read_removable_drives();
    let mut last_usb_devs = crate::devices::read_connected_usb_devices();
    usb_device_count.store(last_usb_devs.len() + last_usb.len(), Ordering::Relaxed);
    let mut last_bt = read_connected_bluetooth_devices();
    if let Ok(mut g) = bt_devices.lock() {
        *g = last_bt
            .values()
            .map(|(name, battery)| BluetoothDeviceInfo {
                name: name.clone(),
                kind: classify_bt_device(name),
                battery: *battery,
            })
            .collect();
    }
    let mut warned_bt_low: HashSet<String> = HashSet::new();
    let airpods_watcher = crate::airpods::AirPodsWatcher::start();
    let mut notif_watcher = NotificationWatcher::new();
    let mut dl_tracker = DownloadTracker::new();
    let init_radio = read_radio_status();
    if let Ok(mut g) = radio_status.lock() {
        *g = init_radio;
    }
    let mut tick: u32 = 0;
    let mut slow_tick: u32 = 0;

    logger::info(
        "hud",
        format!(
            "Sistem HUD izleyici başlatıldı (Ses, Mikrofon={}, Parlaklık={}, Pil, Kilit Tuşları, Ses Cihazı).",
            last_mic.available,
            last_brightness.is_some()
        ),
    );

    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(80));
        tick = tick.wrapping_add(1);

        // 1. Master system volume / mute (60ms)
        if let Some((pct, muted)) = read_master_volume(&mut vol_if) {
            if let Ok(mut g) = master_vol.lock() {
                *g = (pct, muted);
            }
            if let Some((prev_pct, prev_muted)) = last_vol {
                if pct != prev_pct || muted != prev_muted {
                    push_hud(
                        hwnd_raw,
                        &active,
                        HudKind::Volume { percent: pct, muted },
                        Duration::from_millis(1800),
                    );
                }
            }
            last_vol = Some((pct, muted));
        }

        // 1b. Laptop screen brightness (60ms via native \\.\LCD IOCTL)
        if let Some(h) = lcd_handle {
            if let Some(b) = read_lcd_brightness(h) {
                if let Some(prev_b) = last_brightness {
                    if b != prev_b {
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::Brightness { percent: b },
                            Duration::from_millis(1800),
                        );
                    }
                }
                last_brightness = Some(b);
            }
        }

        // 2. CapsLock / NumLock / ScrollLock toggles (80ms)
        let show_locks = lock_keys_enabled.load(Ordering::Relaxed);
        let caps = read_key_toggled(VK_CAPITAL);
        if caps != last_caps {
            last_caps = caps;
            if show_locks {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::KeyLock {
                        label: "Caps Lock",
                        on: caps,
                    },
                    Duration::from_millis(1500),
                );
            }
        }
        let num = read_key_toggled(VK_NUMLOCK);
        if num != last_num {
            last_num = num;
            if show_locks {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::KeyLock {
                        label: "Num Lock",
                        on: num,
                    },
                    Duration::from_millis(1500),
                );
            }
        }
        let scroll = read_key_toggled(VK_SCROLL);
        if scroll != last_scroll {
            last_scroll = scroll;
            if show_locks {
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::KeyLock {
                        label: "Scroll Lock",
                        on: scroll,
                    },
                    Duration::from_millis(1500),
                );
            }
        }

        // 3. Charger / battery, Mic & Webcam privacy state & Audio output device list (every ~640ms)
        if tick % 8 == 0 {
            slow_tick = slow_tick.wrapping_add(1);
            let mic = read_mic_state();
            let mic_changed = mic.muted != last_mic.muted || mic.in_use != last_mic.in_use;
            if let Ok(mut g) = mic_state.lock() {
                *g = mic;
            }
            if slow_tick % 2 == 0 || mic_changed {
                let cam_app = read_capability_in_use("webcam");
                let mic_reg_app = read_capability_in_use("microphone");
                let mic_active = mic.in_use || mic_reg_app.is_some();
                let next_priv = PrivacyState {
                    cam_in_use: cam_app.is_some(),
                    cam_app: cam_app.unwrap_or_default(),
                    mic_in_use: mic_active && !mic.muted,
                    mic_app: mic_reg_app.unwrap_or_else(|| {
                        if mic.in_use {
                            String::from(crate::i18n::t("Mikrofon", "Microphone"))
                        } else {
                            String::new()
                        }
                    }),
                };
                let priv_changed = if let Ok(mut g) = privacy_state.lock() {
                    let diff = *g != next_priv;
                    *g = next_priv;
                    diff
                } else {
                    false
                };
                if priv_changed {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_HUD_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            if mic_changed {
                if mic.muted != last_mic.muted && mic.available {
                    push_hud(
                        hwnd_raw,
                        &active,
                        HudKind::Mic { muted: mic.muted },
                        Duration::from_millis(1600),
                    );
                } else {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_HUD_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            last_mic = mic;

            let audio_open = audio_panel_open.load(Ordering::Relaxed);
            let sys_open = system_panel_open.load(Ordering::Relaxed);

            // Output devices: every ~1.28s (and live every ~640ms when Audio panel is open) for instant headphone pop-up!
            if audio_open || slow_tick % 2 == 0 {
                let (devs, def_dev) = enumerate_output_devices();
                if let Some(ref cur) = def_dev {
                    if let Some(ref prev_id) = last_audio_dev_id {
                        if *prev_id != cur.id {
                            vol_if = None;
                            // Immediately read the newly switched device's volume AND sync last_vol so Volume HUD never stomps on the headphone pop-up!
                            let new_vol = read_master_volume(&mut vol_if);
                            if let Some(v) = new_vol {
                                last_vol = Some(v);
                                if let Ok(mut g) = master_vol.lock() {
                                    *g = v;
                                }
                            }
                            logger::info("hud", format!("Ses cihazı değişti: {}", cur.name));
                            let clean_name = clean_headphone_display_name(&cur.name);
                            let bt_kind = classify_bt_device(&cur.name);
                            let pnp_bats = read_pnp_bluetooth_batteries();
                            let cl = clean_name.to_lowercase();
                            let mut bat = pnp_bats
                                .iter()
                                .find(|(k, _)| {
                                    let is_mac = k.len() == 12 && k.chars().all(|c| c.is_ascii_hexdigit());
                                    !is_mac && (k.contains(&cl) || cl.contains(k.as_str()))
                                })
                                .map(|(_, &v)| v);
                            let mut detail_bat: Option<String> = None;
                            if cl.contains("airpods") || cl.contains("beats") {
                                if let Some(ap) = airpods_watcher.latest() {
                                    if apple_ble_matches_bt_name(&clean_name, &ap.model) {
                                        if bat.is_none() {
                                            bat = ap.primary_percent();
                                        }
                                        detail_bat = format_airpods_detail(&ap);
                                    }
                                }
                            }

                            // If switching to headphones/earbuds/Bluetooth audio -> launch the LARGE animated AirPods pop-up card!
                            if cur.is_headphone || bat.is_some() || !matches!(bt_kind, BluetoothDeviceKind::Generic) {
                                let card_kind = if !matches!(bt_kind, BluetoothDeviceKind::Generic) {
                                    bt_kind
                                } else {
                                    BluetoothDeviceKind::Headphones
                                };
                                let vol_pct = new_vol.map(|(p, m)| if m { 0 } else { p });
                                // Also refresh bt_devices cache immediately
                                if let Some(bpct) = bat {
                                    if let Ok(mut g) = bt_devices.lock() {
                                        if let Some(existing) = g.iter_mut().find(|d| d.name.eq_ignore_ascii_case(&clean_name)) {
                                            existing.battery = Some(bpct);
                                        } else {
                                            g.insert(0, BluetoothDeviceInfo {
                                                name: clean_name.clone(),
                                                kind: card_kind,
                                                battery: Some(bpct),
                                            });
                                        }
                                    }
                                }
                                push_hud(
                                    hwnd_raw,
                                    &active,
                                    HudKind::BluetoothDevice {
                                        name: clean_name.clone(),
                                        kind: card_kind,
                                        battery: bat,
                                        detail_battery: detail_bat,
                                        volume: vol_pct,
                                        connected: true,
                                        low_battery: bat.map(|b| b <= 20).unwrap_or(false),
                                    },
                                    Duration::from_millis(4800),
                                );
                                // 1.1s follow-up check in case Windows HFP battery arrives slightly after audio endpoint switch
                                let active_clone = Arc::clone(&active);
                                let bt_clone = Arc::clone(&bt_devices);
                                let cname_bg = clean_name;
                                let _ = thread::spawn(move || {
                                    thread::sleep(Duration::from_millis(1100));
                                    let bats2 = read_pnp_bluetooth_batteries();
                                    let cl2 = cname_bg.to_lowercase();
                                    let b2 = bats2
                                        .iter()
                                        .find(|(k, _)| {
                                            let is_mac = k.len() == 12 && k.chars().all(|c| c.is_ascii_hexdigit());
                                            !is_mac && (k.contains(&cl2) || cl2.contains(k.as_str()))
                                        })
                                        .map(|(_, &v)| v);
                                    if let Some(bpct) = b2 {
                                        if let Ok(mut g) = bt_clone.lock() {
                                            for item in g.iter_mut() {
                                                if item.name.eq_ignore_ascii_case(&cname_bg) {
                                                    item.battery = Some(bpct);
                                                }
                                            }
                                        }
                                        if let Ok(mut guard) = active_clone.lock() {
                                            if let Some(b) = guard.as_mut() {
                                                if let HudKind::BluetoothDevice {
                                                    name: ref bn,
                                                    battery: ref mut bb,
                                                    low_battery: ref mut lb,
                                                    connected: true,
                                                    ..
                                                } = b.kind
                                                {
                                                    if bn == &cname_bg {
                                                        *bb = Some(bpct);
                                                        *lb = bpct <= 20;
                                                    }
                                                }
                                            }
                                        }
                                        unsafe {
                                            let _ = PostMessageW(
                                                HWND(hwnd_raw as *mut _),
                                                WM_APP_HUD_UPDATE,
                                                WPARAM(0),
                                                LPARAM(0),
                                            );
                                        }
                                    }
                                });
                            } else {
                                push_hud(
                                    hwnd_raw,
                                    &active,
                                    HudKind::AudioDevice {
                                        name: cur.name.clone(),
                                        is_headphone: cur.is_headphone,
                                    },
                                    Duration::from_millis(2400),
                                );
                            }
                        }
                    }
                    last_audio_dev_id = Some(cur.id.clone());
                }
                if let Ok(mut g) = output_devices.lock() {
                    *g = (devs, last_audio_dev_id.clone());
                }
            }

            // Per-app volume mixer: only enumerate processes/COM sessions when Audio tab is open
            if audio_open {
                let apps = enumerate_app_audio_sessions(&mut app_icon_cache);
                if let Ok(mut g) = app_sessions.lock() {
                    *g = apps;
                }
            }

            // Live Windows Notification Mirror (~640ms WAL tail) + persistent session history
            if let Some((app, title, body)) = notif_watcher.poll() {
                logger::info("hud", format!("Canlı bildirim: [{}]", app));
                let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                let time_label = format!("{:02}:{:02}", st.wHour, st.wMinute);
                if let Ok(mut hist) = notification_history.lock() {
                    let next_id = hist.first().map(|n| n.id + 1).unwrap_or(1);
                    hist.insert(
                        0,
                        NotificationRecord {
                            id: next_id,
                            app: app.clone(),
                            title: title.clone(),
                            body: body.clone(),
                            time_label,
                        },
                    );
                    if hist.len() > 100 {
                        hist.truncate(100);
                    }
                }
                if !dnd_enabled.load(Ordering::Relaxed) {
                    push_hud(
                        hwnd_raw,
                        &active,
                        HudKind::Notification { app, title, body },
                        Duration::from_millis(4200),
                    );
                } else {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_HUD_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }

            // Active Download Tracker (~640ms Downloads partial file monitor)
            let (cur_dl, completed_dl) = dl_tracker.poll();
            let dl_changed = {
                if let Ok(mut g) = active_download.lock() {
                    let prev_some = g.is_some();
                    let next_some = cur_dl.is_some();
                    *g = cur_dl;
                    prev_some != next_some || next_some
                } else {
                    false
                }
            };
            if let Some(done_name) = completed_dl {
                logger::info("hud", format!("İndirme tamamlandı: {}", done_name));
                push_hud(
                    hwnd_raw,
                    &active,
                    HudKind::Toast {
                        title: String::from(crate::i18n::t("İndirme Tamamlandı ✓", "Download Complete ✓")),
                        sub: done_name,
                    },
                    Duration::from_millis(2800),
                );
            } else if dl_changed {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_HUD_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }

            // USB removable drive connect/disconnect: zero-I/O bitmask check, only query volume on change!
            let cur_drive_mask = unsafe { GetLogicalDrives() };
            let show_usb_pop = usb_popup_enabled.load(Ordering::Relaxed);
            if cur_drive_mask != last_drive_mask {
                last_drive_mask = cur_drive_mask;
                let cur_usb = read_removable_drives();
                for (&letter, label) in &cur_usb {
                    if !last_usb.contains_key(&letter) {
                        logger::info("hud", format!("USB disk takıldı: {}: ({})", letter, label));
                        device_history.record(
                            format!("{} ({}:)", label, letter),
                            crate::devices::DeviceTransport::Usb,
                            crate::devices::DeviceEventKind::Connected,
                            None,
                        );
                        if show_usb_pop {
                            push_hud(
                                hwnd_raw,
                                &active,
                                HudKind::UsbDrive {
                                    letter,
                                    label: label.clone(),
                                    connected: true,
                                },
                                Duration::from_millis(5500),
                            );
                        }
                    }
                }
                for (&letter, label) in &last_usb {
                    if !cur_usb.contains_key(&letter) {
                        logger::info("hud", format!("USB disk çıkarıldı: {}: ({})", letter, label));
                        device_history.record(
                            format!("{} ({}:)", label, letter),
                            crate::devices::DeviceTransport::Usb,
                            crate::devices::DeviceEventKind::Disconnected,
                            None,
                        );
                        if show_usb_pop {
                            push_hud(
                                hwnd_raw,
                                &active,
                                HudKind::UsbDrive {
                                    letter,
                                    label: label.clone(),
                                    connected: false,
                                },
                                Duration::from_millis(2200),
                            );
                        }
                    }
                }
                last_usb = cur_usb;
            }

            // General USB PnP devices (headsets, mice, keyboards, 2.4G dongles, phones/tablets)
            if slow_tick % 4 == 0 || device_change_flag.swap(false, Ordering::AcqRel) {
                let cur_usb_devs = crate::devices::read_connected_usb_devices();
                for (key, name) in &cur_usb_devs {
                    if !last_usb_devs.contains_key(key) {
                        logger::info("hud", format!("USB cihazı bağlandı: {} ({})", name, key));
                        let recorded = device_history.record(
                            name.clone(),
                            crate::devices::DeviceTransport::Usb,
                            crate::devices::DeviceEventKind::Connected,
                            None,
                        );
                        if recorded && show_usb_pop {
                            push_hud(
                                hwnd_raw,
                                &active,
                                HudKind::UsbDevice {
                                    name: name.clone(),
                                    connected: true,
                                },
                                Duration::from_millis(4000),
                            );
                        }
                    }
                }
                for (key, name) in &last_usb_devs {
                    if !cur_usb_devs.contains_key(key) {
                        logger::info("hud", format!("USB cihazı çıkarıldı: {} ({})", name, key));
                        let recorded = device_history.record(
                            name.clone(),
                            crate::devices::DeviceTransport::Usb,
                            crate::devices::DeviceEventKind::Disconnected,
                            None,
                        );
                        if recorded && show_usb_pop {
                            push_hud(
                                hwnd_raw,
                                &active,
                                HudKind::UsbDevice {
                                    name: name.clone(),
                                    connected: false,
                                },
                                Duration::from_millis(2200),
                            );
                        }
                    }
                }
                last_usb_devs = cur_usb_devs;
                usb_device_count.store(last_usb_devs.len() + last_usb.len(), Ordering::Relaxed);
            }

            // Radio status & Bluetooth device connect/disconnect + live battery: ~1.9s when open, ~3.2s idle
            let bt_period = if sys_open { 3 } else { 5 };
            if slow_tick % bt_period == 0 {
                let r_st = read_radio_status();
                if let Ok(mut g) = radio_status.lock() {
                    *g = r_st;
                }
                let mut cur_bt = read_connected_bluetooth_devices();
                // Enrich ALREADY-CONNECTED Apple AirPods / Beats with matching BLE L/R/Case battery.
                // Never insert unconnected nearby devices or cross-overwrite mismatched Apple models.
                if let Some(ap) = airpods_watcher.latest() {
                    if let Some(pct) = ap.primary_percent() {
                        for (name, bat) in cur_bt.values_mut() {
                            if apple_ble_matches_bt_name(name, &ap.model) {
                                *bat = Some(pct);
                            }
                        }
                    }
                }
                if let Ok(mut g) = bt_devices.lock() {
                    let mut list: Vec<BluetoothDeviceInfo> = cur_bt
                        .values()
                        .map(|(name, battery)| BluetoothDeviceInfo {
                            name: name.clone(),
                            kind: classify_bt_device(name),
                            battery: *battery,
                        })
                        .collect();
                    list.sort_by(|a, b| b.battery.is_some().cmp(&a.battery.is_some()).then_with(|| a.name.cmp(&b.name)));
                    *g = list;
                }
                for (id, (name, battery)) in &cur_bt {
                    if !last_bt.contains_key(id) {
                        let kind = classify_bt_device(name);
                        let is_audio = kind.is_audio();
                        let vol_now = if is_audio {
                            master_vol.lock().ok().map(|v| if v.1 { 0 } else { v.0 })
                        } else {
                            None
                        };
                        logger::info(
                            "hud",
                            format!("Bluetooth cihazı bağlandı: {} ({:?}, pil: {:?}, ses: {:?})", name, kind, battery, vol_now),
                        );
                        device_history.record(
                            name.clone(),
                            crate::devices::DeviceTransport::Bluetooth,
                            crate::devices::DeviceEventKind::Connected,
                            *battery,
                        );
                        let ap_detail = airpods_watcher
                            .latest()
                            .filter(|ap| apple_ble_matches_bt_name(name, &ap.model))
                            .and_then(|ap| format_airpods_detail(&ap));
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::BluetoothDevice {
                                name: name.clone(),
                                kind,
                                battery: *battery,
                                detail_battery: ap_detail,
                                volume: vol_now,
                                connected: true,
                                low_battery: battery.map(|b| b <= 20).unwrap_or(false),
                            },
                            Duration::from_millis(4800),
                        );
                        // Spawn a quick 1.1s follow-up check so late Windows HFP battery & switched endpoint volume update the active HUD live!
                        if is_audio {
                            let active_clone = Arc::clone(&active);
                            let vol_clone = Arc::clone(&master_vol);
                            let bt_clone = Arc::clone(&bt_devices);
                            let dev_id = id.clone();
                            let dev_name = name.clone();
                            let _ = thread::spawn(move || {
                                thread::sleep(Duration::from_millis(1100));
                                let refreshed = read_connected_bluetooth_devices();
                                if let Some((rname, rbat)) = refreshed.get(&dev_id) {
                                    let rvol = vol_clone.lock().ok().map(|v| if v.1 { 0 } else { v.0 });
                                    if let Ok(mut g) = bt_clone.lock() {
                                        for item in g.iter_mut() {
                                            if item.name == *rname && rbat.is_some() {
                                                item.battery = *rbat;
                                            }
                                        }
                                    }
                                    let mut updated = false;
                                    if let Ok(mut guard) = active_clone.lock() {
                                        if let Some(b) = guard.as_mut() {
                                            if let HudKind::BluetoothDevice {
                                                name: ref bn,
                                                battery: ref mut bb,
                                                volume: ref mut bv,
                                                connected: true,
                                                ..
                                            } = b.kind
                                            {
                                                if bn == &dev_name {
                                                    if rbat.is_some() {
                                                        *bb = *rbat;
                                                    }
                                                    *bv = rvol;
                                                    updated = true;
                                                }
                                            }
                                        }
                                    }
                                    if updated {
                                        unsafe {
                                            let _ = PostMessageW(
                                                HWND(hwnd_raw as *mut _),
                                                WM_APP_HUD_UPDATE,
                                                WPARAM(0),
                                                LPARAM(0),
                                            );
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
                // Trigger a coral-red low-battery card once when a connected BT device drops to <= 20%
                for (id, (name, battery)) in &cur_bt {
                    if let Some(pct) = *battery {
                        if pct <= 20 && !warned_bt_low.contains(id) {
                            warned_bt_low.insert(id.clone());
                            let kind = classify_bt_device(name);
                            let vol_now = if kind.is_audio() {
                                master_vol.lock().ok().map(|v| if v.1 { 0 } else { v.0 })
                            } else {
                                None
                            };
                            push_hud(
                                hwnd_raw,
                                &active,
                                HudKind::BluetoothDevice {
                                    name: name.clone(),
                                    kind,
                                    battery: Some(pct),
                                    detail_battery: None,
                                    volume: vol_now,
                                    connected: true,
                                    low_battery: true,
                                },
                                Duration::from_millis(4600),
                            );
                        } else if pct >= 30 {
                            warned_bt_low.remove(id);
                        }
                    }
                }
                for (id, (name, _)) in &last_bt {
                    if !cur_bt.contains_key(id) {
                        warned_bt_low.remove(id);
                        let kind = classify_bt_device(name);
                        logger::info("hud", format!("Bluetooth bağlantısı kesildi: {}", name));
                        device_history.record(
                            name.clone(),
                            crate::devices::DeviceTransport::Bluetooth,
                            crate::devices::DeviceEventKind::Disconnected,
                            None,
                        );
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::BluetoothDevice {
                                name: name.clone(),
                                kind,
                                battery: None,
                                detail_battery: None,
                                volume: None,
                                connected: false,
                                low_battery: false,
                            },
                            Duration::from_millis(2400),
                        );
                    }
                }
                last_bt = cur_bt;
            }

            if let Some(pwr) = read_power() {
                if let Ok(mut g) = power_state.lock() {
                    *g = Some(pwr);
                }
                if let Some(prev) = last_power {
                    if pwr.charging != prev.charging {
                        if pwr.charging {
                            warned_low_battery = false;
                            notified_full_battery = pwr.percent >= 100;
                        } else {
                            notified_full_battery = false;
                        }
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::Power {
                                charging: pwr.charging,
                                percent: pwr.percent,
                                mins_to_full: pwr.mins_to_full,
                            },
                            Duration::from_millis(if pwr.charging { 3200 } else { 2000 }),
                        );
                    } else if pwr.charging && pwr.percent >= 100 && !notified_full_battery {
                        notified_full_battery = true;
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::Toast {
                                title: String::from(crate::i18n::t("Pil Tam Dolu ✓", "Battery Full ✓")),
                                sub: String::from(crate::i18n::t("%100 · Şarjdan çıkarabilirsiniz", "100% · You can unplug now")),
                            },
                            Duration::from_millis(3200),
                        );
                    } else if !pwr.charging && pwr.percent <= 20 && !warned_low_battery {
                        warned_low_battery = true;
                        push_hud(
                            hwnd_raw,
                            &active,
                            HudKind::LowBattery { percent: pwr.percent },
                            Duration::from_millis(3000),
                        );
                    } else if pwr.percent > 22 {
                        warned_low_battery = false;
                    }
                }
                last_power = Some(pwr);
            }
        }
    }
    if let Some(h) = lcd_handle {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}
