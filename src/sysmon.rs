use crate::logger;
use crate::winutil::{self, LoadedLibrary};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{s, w, GUID, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_SYSMON_UPDATE: u32 = WM_APP + 17;

const HISTORY_LEN: usize = 30;
const DRIVE_FIXED: u32 = 3;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    Efficiency,
    Balanced,
    Performance,
}

#[derive(Debug, Clone)]
pub struct DiskInfo {
    pub letter: char,
    pub total_gb: f64,
    pub free_gb: f64,
    pub used_pct: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OemBrand {
    Omen,
    MyHp,
    ArmouryCrate,
    GHelper,
    LenovoVantage,
    MsiCenter,
    NitroSense,
    PredatorSense,
    Alienware,
    Gigabyte,
    RazerSynapse,
    ControlCenter,
}

#[derive(Debug, Clone)]
pub struct OemHubInfo {
    pub brand: OemBrand,
    pub label: &'static str,
    pub target: String,
    pub device_model: String,
}

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub cpu_pct: f32,
    pub cpu_history: Vec<f32>,
    pub gpu_available: bool,
    pub gpu_pct: Option<f32>,
    pub gpu_temp_c: Option<u32>,
    pub gpu_vram_used_gb: Option<f64>,
    pub gpu_vram_total_gb: Option<f64>,
    pub gpu_fan_pct: Option<u8>,
    pub gpu_power_w: Option<f32>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_history: Vec<f32>,
    pub ram_pct: f32,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub net_down_bps: f64,
    pub net_up_bps: f64,
    pub net_kind: &'static str,
    pub disks: Vec<DiskInfo>,
    pub uptime_secs: u64,
    pub power_mode: PowerMode,
    pub cooling_active: bool,
    pub cpu_max_pct: u8,
    pub oem_power_locked: bool,
    pub battery_health_pct: Option<u8>,
    pub battery_cycles: Option<u32>,
    pub clean_feedback: Option<(String, Instant)>,
    pub oem_hub: Option<OemHubInfo>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_pct: 0.0,
            cpu_history: vec![0.0; HISTORY_LEN],
            gpu_available: false,
            gpu_pct: None,
            gpu_temp_c: None,
            gpu_vram_used_gb: None,
            gpu_vram_total_gb: None,
            gpu_fan_pct: None,
            gpu_power_w: None,
            gpu_clock_mhz: None,
            gpu_history: vec![0.0; HISTORY_LEN],
            ram_pct: 0.0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            net_down_bps: 0.0,
            net_up_bps: 0.0,
            net_kind: "Yok",
            disks: Vec::new(),
            uptime_secs: 0,
            power_mode: PowerMode::Balanced,
            cooling_active: true,
            cpu_max_pct: 100,
            oem_power_locked: false,
            battery_health_pct: None,
            battery_cycles: None,
            clean_feedback: None,
            oem_hub: None,
        }
    }
}

pub struct SystemMonitor {
    state: Arc<Mutex<SystemSnapshot>>,
    active: Arc<AtomicBool>,
    hwnd_raw: isize,
}

impl SystemMonitor {
    pub fn start(hwnd: HWND) -> Self {
        let state = Arc::new(Mutex::new(SystemSnapshot::default()));
        let active = Arc::new(AtomicBool::new(false));
        let store = Arc::clone(&state);
        let active_bg = Arc::clone(&active);
        let hwnd_raw = hwnd.0 as isize;

        let _ = thread::Builder::new()
            .name("sysmon-worker".to_string())
            .spawn(move || {
                let mut prev_cpu = read_cpu_times();
                let mut prev_net = read_net_totals();
                let mut prev_time = Instant::now();
                let mut cpu_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
                let mut gpu_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
                let mut disks = read_fixed_disks();
                let mut disk_tick: u32 = 0;

                let nvml = NvmlClient::try_load();
                if nvml.is_some() {
                    logger::info("sysmon", "NVIDIA NVML başarıyla yüklendi (canlı GPU % ve °C aktif).");
                } else {
                    logger::info("sysmon", "NVML bulunamadı, GPU göstergesi beklemede kalacak.");
                }

                // Initial immediate snapshot for RAM, Disks, Power Mode & Battery Health
                {
                    let (ram_pct, ram_used_gb, ram_total_gb) = read_ram();
                    let uptime_secs = unsafe { GetTickCount64() / 1000 };
                    let pmode = read_windows_power_mode();
                    let init_cpu_max = query_powercfg_subproc("PROCTHROTTLEMAX")
                        .map(|v| (v as u8).clamp(40, 100));
                    let init_cooling = query_powercfg_subproc("SYSCOOLPOL").map(|v| v != 0);
                    let (bat_health, bat_cycles) = read_battery_health();
                    let oem_hub = detect_oem_hub();
                    if let Some(ref hub) = oem_hub {
                        logger::info(
                            "sysmon",
                            format!(
                                "Üretici kontrol paneli algılandı: {} [{:?}] | Model: {} | Hedef: {}",
                                hub.label, hub.brand, hub.device_model, hub.target
                            ),
                        );
                    }
                    if let Some(h) = bat_health {
                        logger::info(
                            "sysmon",
                            format!(
                                "Pil sağlığı algılandı: %{} (döngü: {:?})",
                                h, bat_cycles
                            ),
                        );
                    }
                    if let Ok(mut g) = store.lock() {
                        g.ram_pct = ram_pct;
                        g.ram_used_gb = ram_used_gb;
                        g.ram_total_gb = ram_total_gb;
                        g.disks = disks.clone();
                        g.uptime_secs = uptime_secs;
                        g.gpu_available = nvml.is_some();
                        g.power_mode = pmode;
                        if let Some(pct) = init_cpu_max {
                            g.cpu_max_pct = pct;
                        }
                        if let Some(cool) = init_cooling {
                            g.cooling_active = cool;
                        }
                        g.battery_health_pct = bat_health;
                        g.battery_cycles = bat_cycles;
                        g.oem_hub = oem_hub;
                    }
                }

                loop {
                    let is_active = active_bg.load(Ordering::Relaxed);
                    thread::sleep(Duration::from_secs(if is_active { 1 } else { 3 }));

                    let now = Instant::now();
                    let elapsed = now.duration_since(prev_time).as_secs_f64().max(0.2);
                    prev_time = now;

                    // CPU % (lightweight GetSystemTimes, always updated)
                    let cur_cpu = read_cpu_times();
                    let cpu_pct = compute_cpu_pct(prev_cpu, cur_cpu);
                    prev_cpu = cur_cpu;
                    cpu_hist.pop_front();
                    cpu_hist.push_back(cpu_pct);

                    if !active_bg.load(Ordering::Relaxed) {
                        // System tab is closed: skip NVML (keeps discrete GPU asleep on battery),
                        // GetIfTable2, disk & power-mode polling.
                        if let Ok(mut g) = store.lock() {
                            g.cpu_pct = cpu_pct;
                            g.cpu_history.clear();
                            g.cpu_history.extend(cpu_hist.iter().copied());
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_SYSMON_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        continue;
                    }

                    // GPU % + Temp + VRAM + Fan + Power + Clock via NVML (only when System/Performance tab is open)
                    let (
                        gpu_pct,
                        gpu_temp_c,
                        gpu_vram_used,
                        gpu_vram_total,
                        gpu_fan_pct,
                        gpu_power_w,
                        gpu_clock_mhz,
                    ) = if let Some(ref client) = nvml {
                        client.poll()
                    } else {
                        (None, None, None, None, None, None, None)
                    };
                    gpu_hist.pop_front();
                    gpu_hist.push_back(gpu_pct.unwrap_or(0.0));

                    // RAM
                    let (ram_pct, ram_used_gb, ram_total_gb) = read_ram();

                    // Network bytes/sec + connection kind
                    let cur_net = read_net_totals();
                    let (net_down_bps, net_up_bps, net_kind) = match (prev_net, cur_net) {
                        (Some((prx, ptx, _)), Some((crx, ctx, kind))) => (
                            (crx.saturating_sub(prx) as f64) / elapsed,
                            (ctx.saturating_sub(ptx) as f64) / elapsed,
                            kind,
                        ),
                        (_, Some((_, _, kind))) => (0.0, 0.0, kind),
                        _ => (0.0, 0.0, "Yok"),
                    };
                    prev_net = cur_net;

                    // Refresh disk list every 10s
                    disk_tick = disk_tick.wrapping_add(1);
                    if disk_tick % 10 == 0 {
                        disks = read_fixed_disks();
                    }

                    let uptime_secs = unsafe { GetTickCount64() / 1000 };
                    let pmode = if disk_tick % 2 == 0 {
                        Some(read_windows_power_mode())
                    } else {
                        None
                    };

                    if let Ok(mut g) = store.lock() {
                        g.cpu_pct = cpu_pct;
                        g.cpu_history.clear();
                        g.cpu_history.extend(cpu_hist.iter().copied());
                        g.gpu_available = nvml.is_some();
                        g.gpu_pct = gpu_pct;
                        g.gpu_temp_c = gpu_temp_c;
                        g.gpu_vram_used_gb = gpu_vram_used;
                        g.gpu_vram_total_gb = gpu_vram_total;
                        g.gpu_fan_pct = gpu_fan_pct;
                        g.gpu_power_w = gpu_power_w;
                        g.gpu_clock_mhz = gpu_clock_mhz;
                        g.gpu_history.clear();
                        g.gpu_history.extend(gpu_hist.iter().copied());
                        g.ram_pct = ram_pct;
                        g.ram_used_gb = ram_used_gb;
                        g.ram_total_gb = ram_total_gb;
                        g.net_down_bps = net_down_bps;
                        g.net_up_bps = net_up_bps;
                        g.net_kind = net_kind;
                        g.disks = disks.clone();
                        g.uptime_secs = uptime_secs;
                        if let Some(m) = pmode {
                            g.power_mode = m;
                        }
                        if g.clean_feedback
                            .as_ref()
                            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(4))
                        {
                            g.clean_feedback = None;
                        }
                    }

                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_SYSMON_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });

        Self {
            state,
            active,
            hwnd_raw,
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> SystemSnapshot {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Lightweight lock-only check for idle eyes high-load reaction without cloning `SystemSnapshot`.
    pub fn is_high_load(&self) -> bool {
        self.state
            .lock()
            .map(|g| g.cpu_pct >= 75.0 || g.gpu_pct.unwrap_or(0.0) >= 75.0)
            .unwrap_or(false)
    }

    pub fn set_power_mode(&self, mode: PowerMode) {
        let applied = apply_windows_power_mode(mode);
        if let Ok(mut g) = self.state.lock() {
            if applied {
                g.power_mode = mode;
                g.oem_power_locked = false;
            } else {
                g.oem_power_locked = true;
                g.clean_feedback = Some((
                    String::from(crate::i18n::t(
                        "Güç modu OEM tarafından yönetiliyor",
                        "Power mode managed by OEM Hub",
                    )),
                    Instant::now(),
                ));
            }
        }
    }

    pub fn set_cooling_policy_async(&self, active: bool) {
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.cooling_active = active;
        }
        let _ = thread::Builder::new()
            .name("cooling-policy".to_string())
            .spawn(move || {
                let val = if active { "1" } else { "0" };
                let ok = apply_powercfg_subproc("SYSCOOLPOL", val);
                let msg = if ok {
                    if active {
                        crate::i18n::t("✓ Soğutma: Etkin (Fan)", "✓ Cooling: Active (Fan)")
                    } else {
                        crate::i18n::t("✓ Soğutma: Sessiz (Pasif)", "✓ Cooling: Quiet (Passive)")
                    }
                } else {
                    crate::i18n::t("Soğutma ayarı OEM kilitli", "Cooling locked by OEM")
                };
                if let Ok(mut g) = store.lock() {
                    g.clean_feedback = Some((String::from(msg), Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub fn set_cpu_max_pct_async(&self, pct: u8) {
        let clamped = pct.clamp(50, 100);
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.cpu_max_pct = clamped;
        }
        let _ = thread::Builder::new()
            .name("cpu-cap".to_string())
            .spawn(move || {
                let s_val = clamped.to_string();
                let ok = apply_powercfg_subproc("PROCTHROTTLEMAX", &s_val);
                let msg = if ok {
                    if clamped == 99 {
                        String::from(crate::i18n::t(
                            "✓ CPU %99 (Turbo Kapalı)",
                            "✓ CPU 99% (Turbo Off)",
                        ))
                    } else {
                        format!(
                            "✓ CPU {} %{}",
                            crate::i18n::t("Tavan", "Cap"),
                            clamped
                        )
                    }
                } else {
                    String::from(crate::i18n::t("CPU tavanı uygulanamadı", "CPU cap unavailable"))
                };
                logger::info("sysmon", format!("CPU tavan limiti uygulandı: %{clamped} (ok={ok})"));
                if let Ok(mut g) = store.lock() {
                    g.clean_feedback = Some((msg, Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub fn run_game_boost_async(&self) {
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.clean_feedback = Some((
                String::from(crate::i18n::t("Oyun Boost uygulanıyor...", "Applying Game Boost...")),
                Instant::now(),
            ));
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_SYSMON_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        let _ = thread::Builder::new()
            .name("game-boost".to_string())
            .spawn(move || {
                let freed = trim_system_working_sets();
                let _ = apply_windows_power_mode(PowerMode::Performance);
                let _ = apply_powercfg_subproc("SYSCOOLPOL", "1");
                let _ = apply_powercfg_subproc("PROCTHROTTLEMAX", "100");
                let (ram_pct, ram_used_gb, ram_total_gb) = read_ram();
                let mb = freed / (1024 * 1024);
                let msg = if mb > 0 {
                    format!(
                        "✓ Boost: {} MB RAM + {}",
                        mb,
                        crate::i18n::t("Performans", "Perf")
                    )
                } else {
                    String::from(crate::i18n::t(
                        "✓ Boost: Performans + Etkin Fan",
                        "✓ Boost: Perf + Active Fan",
                    ))
                };
                logger::info("sysmon", format!("Game Boost tamamlandı: {msg}"));
                if let Ok(mut g) = store.lock() {
                    g.ram_pct = ram_pct;
                    g.ram_used_gb = ram_used_gb;
                    g.ram_total_gb = ram_total_gb;
                    g.power_mode = PowerMode::Performance;
                    g.cooling_active = true;
                    g.cpu_max_pct = 100;
                    g.clean_feedback = Some((msg, Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub fn launch_oem_hub(&self) {
        let target = self
            .state
            .lock()
            .ok()
            .and_then(|g| g.oem_hub.as_ref().map(|h| h.target.clone()));
        let Some(target) = target else {
            return;
        };
        use windows::core::HSTRING;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let h_target = HSTRING::from(target);
        unsafe {
            ShellExecuteW(None, w!("open"), &h_target, None, None, SW_SHOWNORMAL);
        }
    }

    pub fn clean_temp_async(&self) {
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.clean_feedback = Some((
                String::from(crate::i18n::t("Temizleniyor...", "Cleaning...")),
                Instant::now(),
            ));
        }
        let _ = thread::Builder::new()
            .name("temp-cleaner".to_string())
            .spawn(move || {
                let freed = clean_user_temp();
                let msg = if freed >= 1024 * 1024 {
                    format!(
                        "✓ {:.0} MB {}",
                        freed as f64 / (1024.0 * 1024.0),
                        crate::i18n::t("silindi", "freed")
                    )
                } else if freed >= 1024 {
                    format!(
                        "✓ {:.0} KB {}",
                        freed as f64 / 1024.0,
                        crate::i18n::t("silindi", "freed")
                    )
                } else {
                    String::from(crate::i18n::t("✓ Zaten temiz", "✓ Already clean"))
                };
                logger::info("sysmon", format!("Temp temizliği tamamlandı: {}", msg));
                let fresh_disks = read_fixed_disks();
                if let Ok(mut g) = store.lock() {
                    g.disks = fresh_disks;
                    g.clean_feedback = Some((msg, Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub fn empty_recycle_bin_async(&self) {
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.clean_feedback = Some((
                String::from(crate::i18n::t("Çöp boşaltılıyor...", "Emptying bin...")),
                Instant::now(),
            ));
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_SYSMON_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        let _ = thread::Builder::new()
            .name("recycle-bin-cleaner".to_string())
            .spawn(move || {
                let (items, bytes, emptied) = empty_windows_recycle_bin();
                let msg = if !emptied && items == 0 {
                    String::from(crate::i18n::t("✓ Kutu zaten boş", "✓ Bin empty"))
                } else if bytes >= 1024 * 1024 {
                    format!(
                        "✓ {:.0} MB {}",
                        bytes as f64 / (1024.0 * 1024.0),
                        crate::i18n::t("çöp silindi", "bin freed")
                    )
                } else if bytes >= 1024 {
                    format!(
                        "✓ {:.0} KB {}",
                        bytes as f64 / 1024.0,
                        crate::i18n::t("çöp silindi", "bin freed")
                    )
                } else {
                    String::from(crate::i18n::t("✓ Çöp boşaltıldı", "✓ Bin emptied"))
                };
                logger::info(
                    "sysmon",
                    format!("Geri Dönüşüm Kutusu temizlendi (items={items}, bytes={bytes}): {msg}"),
                );
                let fresh_disks = read_fixed_disks();
                if let Ok(mut g) = store.lock() {
                    g.disks = fresh_disks;
                    g.clean_feedback = Some((msg, Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub fn trim_ram_async(&self) {
        let store = Arc::clone(&self.state);
        let hwnd_raw = self.hwnd_raw;
        if let Ok(mut g) = store.lock() {
            g.clean_feedback = Some((
                String::from(crate::i18n::t("RAM boşaltılıyor...", "Trimming RAM...")),
                Instant::now(),
            ));
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_SYSMON_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        let _ = thread::Builder::new()
            .name("ram-trimmer".to_string())
            .spawn(move || {
                let freed_bytes = trim_system_working_sets();
                let (ram_pct, ram_used_gb, ram_total_gb) = read_ram();
                let msg = if freed_bytes >= 1024 * 1024 {
                    format!(
                        "✓ {:.0} MB RAM",
                        freed_bytes as f64 / (1024.0 * 1024.0)
                    )
                } else {
                    String::from(crate::i18n::t("✓ RAM optimize", "✓ RAM optimized"))
                };
                logger::info("sysmon", format!("RAM çalışma seti kırpıldı: {}", msg));
                if let Ok(mut g) = store.lock() {
                    g.ram_pct = ram_pct;
                    g.ram_used_gb = ram_used_gb;
                    g.ram_total_gb = ram_total_gb;
                    g.clean_feedback = Some((msg, Instant::now()));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_SYSMON_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }
}

fn empty_windows_recycle_bin() -> (i64, i64, bool) {
    use windows::Win32::UI::Shell::{
        SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI,
        SHERB_NOSOUND, SHQUERYRBINFO,
    };
    unsafe {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        let _ = SHQueryRecycleBinW(None, &mut info);
        if info.i64NumItems <= 0 && info.i64Size <= 0 {
            return (0, 0, false);
        }
        let ok = SHEmptyRecycleBinW(
            None,
            None,
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
        .is_ok();
        (info.i64NumItems, info.i64Size, ok)
    }
}

fn read_avail_phys_bytes() -> u64 {
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            return mem.ullAvailPhys;
        }
    }
    0
}

fn trim_system_working_sets() -> u64 {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    type EnumProcessesFn = unsafe extern "system" fn(*mut u32, u32, *mut u32) -> i32;
    type EmptyWorkingSetFn = unsafe extern "system" fn(isize) -> i32;

    extern "system" {
        fn SetProcessWorkingSetSize(hprocess: isize, min: usize, max: usize) -> i32;
    }

    let before = read_avail_phys_bytes();

    unsafe {
        let lib = LoadedLibrary::load(w!("psapi.dll"))
            .or_else(|| LoadedLibrary::load(w!("kernel32.dll")));

        if let Some(hmod) = lib {
            let enum_fn: Option<EnumProcessesFn> =
                hmod.get_proc(s!("EnumProcesses"))
                    .or_else(|| hmod.get_proc(s!("K32EnumProcesses")))
                    .map(|p| std::mem::transmute(p));
            let empty_fn: Option<EmptyWorkingSetFn> =
                hmod.get_proc(s!("EmptyWorkingSet"))
                    .or_else(|| hmod.get_proc(s!("K32EmptyWorkingSet")))
                    .map(|p| std::mem::transmute(p));

            if let Some(enum_procs) = enum_fn {
                let mut pids = vec![0u32; 2048];
                let mut needed = 0u32;
                if enum_procs(
                    pids.as_mut_ptr(),
                    (pids.len() * std::mem::size_of::<u32>()) as u32,
                    &mut needed,
                ) != 0
                {
                    let count = (needed as usize / std::mem::size_of::<u32>()).min(pids.len());
                    for &pid in &pids[..count] {
                        if pid <= 4 {
                            continue;
                        }
                        if let Ok(hproc) = OpenProcess(
                            PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                            false,
                            pid,
                        ) {
                            let trimmed = if let Some(empty_ws) = empty_fn {
                                empty_ws(hproc.0 as isize) != 0
                            } else {
                                false
                            };
                            if !trimmed {
                                let _ = SetProcessWorkingSetSize(
                                    hproc.0 as isize,
                                    usize::MAX,
                                    usize::MAX,
                                );
                            }
                            let _ = CloseHandle(hproc);
                        }
                    }
                }
            }
        }

        // Also trim AirNotch itself
        let _ = SetProcessWorkingSetSize(GetCurrentProcess().0 as isize, usize::MAX, usize::MAX);
    }

    // Give Windows Memory Manager a short moment to move trimmed pages to standby/free list
    thread::sleep(Duration::from_millis(80));
    let after = read_avail_phys_bytes();
    after.saturating_sub(before)
}

fn clean_user_temp() -> u64 {
    let dir = std::env::temp_dir();
    if winutil::is_reparse_point(&dir) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut freed: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if winutil::is_reparse_point_meta(&meta) {
            continue;
        }
        if meta.is_file() {
            let len = meta.len();
            if std::fs::remove_file(&path).is_ok() {
                freed = freed.saturating_add(len);
            }
        } else if meta.is_dir() {
            let sub_size = dir_size_quick(&path, 0);
            if remove_dir_safe_no_reparse(&path, 0) {
                freed = freed.saturating_add(sub_size);
            }
        }
    }
    freed
}

fn remove_dir_safe_no_reparse(path: &std::path::Path, depth: u8) -> bool {
    if depth > 6 {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if winutil::is_reparse_point_meta(&meta) {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return false;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if winutil::is_reparse_point_meta(&m) {
            continue;
        }
        if m.is_file() {
            let _ = std::fs::remove_file(&p);
        } else if m.is_dir() {
            let _ = remove_dir_safe_no_reparse(&p, depth + 1);
        }
    }
    std::fs::remove_dir(path).is_ok()
}

fn dir_size_quick(path: &std::path::Path, depth: u8) -> u64 {
    if depth > 3 {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut sum = 0u64;
    for e in rd.flatten() {
        let p = e.path();
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if winutil::is_reparse_point_meta(&m) {
                continue;
            }
            if m.is_file() {
                sum = sum.saturating_add(m.len());
            } else if m.is_dir() {
                sum = sum.saturating_add(dir_size_quick(&p, depth + 1));
            }
        }
    }
    sum
}

pub fn lock_workstation() {
    type FnLock = unsafe extern "system" fn() -> i32;
    unsafe {
        if let Some(lib) = LoadedLibrary::load(w!("user32.dll")) {
            if let Some(proc) = lib.get_proc(s!("LockWorkStation")) {
                let func: FnLock = std::mem::transmute(proc);
                let _ = func();
            }
        }
    }
}

fn has_hkcr_protocol(scheme: &str) -> bool {
    let wide: Vec<u16> = scheme.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(wide.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegCloseKey(hkey);
            return true;
        }
    }
    false
}

fn read_hklm_string(subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value_name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut buf = [0u16; 256];
        let mut cb_data = (buf.len() * 2) as u32;
        let mut reg_type = REG_VALUE_TYPE(0);
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut cb_data),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok || cb_data < 2 {
            return None;
        }
        let len = ((cb_data as usize) / 2).min(buf.len());
        let nul = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
        let s = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

fn read_bios_identity() -> (String, String) {
    let key = r"HARDWARE\DESCRIPTION\System\BIOS";
    let mfg = read_hklm_string(key, "SystemManufacturer").unwrap_or_default();
    let model = read_hklm_string(key, "SystemProductName").unwrap_or_default();
    (mfg, model)
}

fn infer_brand_from_bios(mfg: &str, model: &str) -> Option<OemBrand> {
    let m = mfg.to_ascii_lowercase();
    let p = model.to_ascii_lowercase();
    let full = format!("{m} {p}");
    if full.contains("omen") || full.contains("victus") {
        Some(OemBrand::Omen)
    } else if m.contains("hp") || m.contains("hewlett") {
        Some(OemBrand::MyHp)
    } else if full.contains("alienware") || m.contains("dell") {
        Some(OemBrand::Alienware)
    } else if full.contains("predator") {
        Some(OemBrand::PredatorSense)
    } else if full.contains("nitro") || m.contains("acer") {
        Some(OemBrand::NitroSense)
    } else if m.contains("asus") || full.contains("rog") || full.contains("tuf") {
        Some(OemBrand::ArmouryCrate)
    } else if m.contains("lenovo") || full.contains("legion") || full.contains("thinkpad") {
        Some(OemBrand::LenovoVantage)
    } else if m.contains("msi") || m.contains("micro-star") {
        Some(OemBrand::MsiCenter)
    } else if m.contains("gigabyte") || full.contains("aorus") {
        Some(OemBrand::Gigabyte)
    } else if m.contains("razer") {
        Some(OemBrand::RazerSynapse)
    } else if m.contains("monster")
        || m.contains("casper")
        || m.contains("excalibur")
        || m.contains("clevo")
        || m.contains("tongfang")
    {
        Some(OemBrand::ControlCenter)
    } else {
        None
    }
}

fn detect_oem_hub() -> Option<OemHubInfo> {
    let (mfg, model) = read_bios_identity();
    let device_model = if !model.is_empty() {
        model.clone()
    } else if !mfg.is_empty() {
        mfg.clone()
    } else {
        String::from("Windows PC")
    };
    let bios_brand = infer_brand_from_bios(&mfg, &model);

    // 1. Registered URI protocol handlers (instant, works for Store/UWP OEM hubs)
    let protocols: [(&str, OemBrand, &'static str); 9] = [
        ("omencommandcenter", OemBrand::Omen, "OMEN Gaming Hub"),
        ("armourycrate", OemBrand::ArmouryCrate, "Armoury Crate"),
        ("lenovo-vantage3", OemBrand::LenovoVantage, "Lenovo Vantage"),
        ("lenovo-vantage", OemBrand::LenovoVantage, "Lenovo Vantage"),
        ("msicenter", OemBrand::MsiCenter, "MSI Center"),
        ("nitrosense", OemBrand::NitroSense, "NitroSense"),
        ("predatorsense", OemBrand::PredatorSense, "PredatorSense"),
        ("awcc", OemBrand::Alienware, "Alienware Command Center"),
        ("razer-synapse", OemBrand::RazerSynapse, "Razer Synapse"),
    ];
    for (scheme, brand, label) in protocols {
        if has_hkcr_protocol(scheme) {
            return Some(OemHubInfo {
                brand,
                label,
                target: format!("{scheme}:"),
                device_model,
            });
        }
    }

    // 2. Classic desktop OEM utilities (G-Helper, Gigabyte GCC, Razer Synapse, Monster/Clevo Control Center)
    let exe_candidates: [(&str, OemBrand, &'static str); 7] = [
        (
            r"C:\Program Files\GHelper\GHelper.exe",
            OemBrand::GHelper,
            "G-Helper",
        ),
        (
            r"C:\Program Files\GIGABYTE\Control Center\GCC.exe",
            OemBrand::Gigabyte,
            "Gigabyte Control Center",
        ),
        (
            r"C:\Program Files\GIGABYTE\GCC\GCC.exe",
            OemBrand::Gigabyte,
            "Gigabyte Control Center",
        ),
        (
            r"C:\Program Files\Razer\RazerAppEngine\RazerAppEngine.exe",
            OemBrand::RazerSynapse,
            "Razer Synapse",
        ),
        (
            r"C:\Program Files (x86)\Razer\Synapse3\WPFUI\Framework\Razer Synapse 3 Host\Razer Synapse 3.exe",
            OemBrand::RazerSynapse,
            "Razer Synapse",
        ),
        (
            r"C:\Program Files\OEM\Control Center\ControlCenter.exe",
            OemBrand::ControlCenter,
            "Control Center",
        ),
        (
            r"C:\Program Files (x86)\ControlCenter\ControlCenter.exe",
            OemBrand::ControlCenter,
            "Control Center",
        ),
    ];
    for (path, brand, label) in exe_candidates {
        if std::path::Path::new(path).exists() {
            return Some(OemHubInfo {
                brand,
                label,
                target: path.to_string(),
                device_model,
            });
        }
    }

    // 3. Fallback: myHP protocol
    if has_hkcr_protocol("myhp") {
        let brand = if bios_brand == Some(OemBrand::Omen) {
            OemBrand::Omen
        } else {
            OemBrand::MyHp
        };
        return Some(OemHubInfo {
            brand,
            label: "myHP",
            target: String::from("myhp:"),
            device_model,
        });
    }

    // 4. BIOS hardware model fallback: show the exact computer brand logo and open Microsoft Store search if app isn't installed yet
    if let Some(brand) = bios_brand {
        let (label, query) = match brand {
            OemBrand::Omen => ("OMEN Gaming Hub", "OMEN Gaming Hub"),
            OemBrand::MyHp => ("myHP", "myHP"),
            OemBrand::ArmouryCrate => ("Armoury Crate", "Armoury Crate"),
            OemBrand::GHelper => ("G-Helper", "G-Helper"),
            OemBrand::LenovoVantage => ("Lenovo Vantage", "Lenovo Vantage"),
            OemBrand::MsiCenter => ("MSI Center", "MSI Center"),
            OemBrand::NitroSense => ("NitroSense", "NitroSense"),
            OemBrand::PredatorSense => ("PredatorSense", "PredatorSense"),
            OemBrand::Alienware => ("Alienware Command Center", "Alienware Command Center"),
            OemBrand::Gigabyte => ("Gigabyte Control Center", "Gigabyte Control Center"),
            OemBrand::RazerSynapse => ("Razer Synapse", "Razer Synapse"),
            OemBrand::ControlCenter => ("Control Center", "Control Center"),
        };
        return Some(OemHubInfo {
            brand,
            label,
            target: format!("ms-windows-store://search/?query={}", query.replace(' ', "%20")),
            device_model,
        });
    }

    None
}

fn read_battery_health() -> (Option<u8>, Option<u32>) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok((tmp, f)) = winutil::create_unique_temp_file("battery", "xml") else {
        return (None, None);
    };
    drop(f);
    let ok = Command::new(winutil::system32_exe("powercfg.exe"))
        .args(["/batteryreport", "/xml", "/output"])
        .arg(&tmp)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return (None, None);
    }
    let xml = std::fs::read_to_string(&tmp).ok();
    let _ = std::fs::remove_file(&tmp);
    let Some(xml) = xml else {
        return (None, None);
    };
    let design = extract_xml_u64(&xml, "DesignCapacity");
    let full = extract_xml_u64(&xml, "FullChargeCapacity");
    let cycles = extract_xml_u64(&xml, "CycleCount").map(|v| v as u32);
    let health = match (design, full) {
        (Some(d), Some(f)) if d > 0 => Some(((f as f64 / d as f64) * 100.0).round().clamp(1.0, 100.0) as u8),
        _ => None,
    };
    (health, cycles)
}

fn extract_xml_u64(xml: &str, tag: &str) -> Option<u64> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    rest[..end].trim().parse::<u64>().ok()
}

// --- Windows 11 Power Mode Overlay API (powrprof.dll) ---
const OVERLAY_EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const OVERLAY_PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

type FnPowerGetEffectiveOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type FnPowerSetActiveOverlay = unsafe extern "system" fn(*const GUID) -> u32;

fn read_windows_power_mode() -> PowerMode {
    unsafe {
        if let Some(lib) = LoadedLibrary::load(w!("powrprof.dll")) {
            if let Some(proc) = lib.get_proc(s!("PowerGetEffectiveOverlayScheme")) {
                let func: FnPowerGetEffectiveOverlay = std::mem::transmute(proc);
                let mut guid = GUID::zeroed();
                if func(&mut guid) == 0 {
                    if guid == OVERLAY_EFFICIENCY {
                        return PowerMode::Efficiency;
                    } else if guid == OVERLAY_PERFORMANCE {
                        return PowerMode::Performance;
                    }
                    return PowerMode::Balanced;
                }
            }
        }
    }
    PowerMode::Balanced
}

fn query_powercfg_subproc(setting_alias: &str) -> Option<u32> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(winutil::system32_exe("powercfg.exe"))
        .args(["/q", "SCHEME_CURRENT", "SUB_PROCESSOR", setting_alias])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // powercfg /q ends with Current AC Power Setting Index: 0x... then Current DC Power Setting Index: 0x...
    let mut hex_vals: Vec<u32> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.rfind("0x") {
            let hex = trimmed[pos + 2..].trim();
            if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    hex_vals.push(v);
                }
            }
        }
    }
    if hex_vals.len() >= 2 {
        let on_bat = crate::vsync::is_on_battery();
        Some(if on_bat {
            hex_vals[hex_vals.len() - 1]
        } else {
            hex_vals[hex_vals.len() - 2]
        })
    } else {
        hex_vals.last().copied()
    }
}

fn apply_powercfg_subproc(setting_alias: &str, value: &str) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let powercfg = winutil::system32_exe("powercfg.exe");
    let ac = std::process::Command::new(&powercfg)
        .args(["/setacvalueindex", "SCHEME_CURRENT", "SUB_PROCESSOR", setting_alias, value])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let dc = std::process::Command::new(&powercfg)
        .args(["/setdcvalueindex", "SCHEME_CURRENT", "SUB_PROCESSOR", setting_alias, value])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let act = std::process::Command::new(&powercfg)
        .args(["/setactive", "SCHEME_CURRENT"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    (ac || dc) && act
}

fn apply_windows_power_mode(mode: PowerMode) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let guid = match mode {
        PowerMode::Efficiency => OVERLAY_EFFICIENCY,
        PowerMode::Balanced => OVERLAY_BALANCED,
        PowerMode::Performance => OVERLAY_PERFORMANCE,
    };
    unsafe {
        if let Some(lib) = LoadedLibrary::load(w!("powrprof.dll")) {
            if let Some(proc) = lib.get_proc(s!("PowerSetActiveOverlayScheme")) {
                let func: FnPowerSetActiveOverlay = std::mem::transmute(proc);
                let res = func(&guid);
                if res == 0 {
                    logger::info("sysmon", format!("Windows güç modu değiştirildi: {:?}", mode));
                    return true;
                }
                logger::warn(
                    "sysmon",
                    format!("PowerSetActiveOverlayScheme hata kodu: {}, klasik güç planı deneniyor.", res),
                );
            }
        }
    }
    // Fallback to classic Windows Power Schemes when OEM/custom scheme disables overlay slider
    let scheme_guid = match mode {
        PowerMode::Efficiency => "a1841308-3541-4fab-bc81-f71556f20b4a",
        PowerMode::Balanced => "381b4222-f694-41f0-9685-ff5bb260df2e",
        PowerMode::Performance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
    };
    let ok = std::process::Command::new(winutil::system32_exe("powercfg.exe"))
        .args(["/setactive", scheme_guid])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        logger::info("sysmon", format!("Klasik Windows güç planına geçildi: {:?}", mode));
    }
    ok
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> Option<(u64, u64, u64)> {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            Some((ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user)))
        } else {
            None
        }
    }
}

fn compute_cpu_pct(prev: Option<(u64, u64, u64)>, cur: Option<(u64, u64, u64)>) -> f32 {
    let (Some((pi, pk, pu)), Some((ci, ck, cu))) = (prev, cur) else {
        return 0.0;
    };
    let di = ci.saturating_sub(pi);
    let dk = ck.saturating_sub(pk);
    let du = cu.saturating_sub(pu);
    let total = dk.saturating_add(du);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(di);
    ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

fn read_ram() -> (f32, f64, f64) {
    unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() && ms.ullTotalPhys > 0 {
            let gb = 1024.0 * 1024.0 * 1024.0;
            let total = ms.ullTotalPhys as f64 / gb;
            let used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys) as f64 / gb;
            let pct = ms.dwMemoryLoad as f32;
            return (pct.clamp(0.0, 100.0), used, total);
        }
    }
    (0.0, 0.0, 0.0)
}

fn read_net_totals() -> Option<(u64, u64, &'static str)> {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
            return None;
        }
        let table = &*table_ptr;
        let count = table.NumEntries as usize;
        let rows = std::slice::from_raw_parts(table.Table.as_ptr(), count);
        let mut rx: u64 = 0;
        let mut tx: u64 = 0;
        let mut has_wifi = false;
        let mut has_eth = false;
        for row in rows {
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.Type == IF_TYPE_TUNNEL {
                continue;
            }
            // Bit 0 = HardwareInterface, Bit 1 = FilterInterface -> count only hardware interfaces to avoid double counting
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            let is_hw = (flags & 0x01) != 0;
            let is_filter = (flags & 0x02) != 0;
            if is_hw && !is_filter {
                rx = rx.saturating_add(row.InOctets);
                tx = tx.saturating_add(row.OutOctets);
                if row.Type == IF_TYPE_IEEE80211 {
                    has_wifi = true;
                } else if row.Type == IF_TYPE_ETHERNET {
                    has_eth = true;
                }
            }
        }
        FreeMibTable(table_ptr as *const c_void);
        let kind = if has_eth {
            "Ethernet"
        } else if has_wifi {
            "Wi-Fi"
        } else {
            "Yok"
        };
        Some((rx, tx, kind))
    }
}

fn read_fixed_disks() -> Vec<DiskInfo> {
    let mut out = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if (mask & (1 << i)) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
                continue;
            }
            let mut free_avail: u64 = 0;
            let mut total_bytes: u64 = 0;
            let mut total_free: u64 = 0;
            if GetDiskFreeSpaceExW(
                PCWSTR(root.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
            .is_ok()
                && total_bytes > 0
            {
                let gb = 1024.0 * 1024.0 * 1024.0;
                let total_gb = total_bytes as f64 / gb;
                let free_gb = total_free as f64 / gb;
                let used_pct = (((total_bytes.saturating_sub(total_free)) as f64
                    / total_bytes as f64)
                    * 100.0)
                    .clamp(0.0, 100.0) as f32;
                out.push(DiskInfo {
                    letter,
                    total_gb,
                    free_gb,
                    used_pct,
                });
            }
        }
    }
    out
}

pub fn format_rate(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
    } else if bps >= 1024.0 {
        format!("{:.0} KB/s", bps / 1024.0)
    } else {
        format!("{:.0} B/s", bps.max(0.0))
    }
}

pub fn format_uptime_tr(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let d_u = crate::i18n::t("g", "d");
    let h_u = crate::i18n::t("s", "h");
    let m_u = crate::i18n::t("dk", "m");
    if days > 0 {
        format!("{days}{d_u} {hours}{h_u} {mins}{m_u}")
    } else if hours > 0 {
        format!("{hours}{h_u} {mins}{m_u}")
    } else {
        format!("{mins}{m_u}")
    }
}

// --- Lightweight Dynamic NVML Client (zero external crates) ---

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnNvmlGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type FnNvmlGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnNvmlGetMem = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;

type FnNvmlGetFan = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type FnNvmlGetPower = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type FnNvmlGetClock = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlClient {
    _lib: LoadedLibrary,
    device: *mut c_void,
    get_util: FnNvmlGetUtil,
    get_temp: FnNvmlGetTemp,
    get_mem: Option<FnNvmlGetMem>,
    get_fan: Option<FnNvmlGetFan>,
    get_power: Option<FnNvmlGetPower>,
    get_clock: Option<FnNvmlGetClock>,
}

unsafe impl Send for NvmlClient {}

impl NvmlClient {
    fn try_load() -> Option<Self> {
        unsafe {
            let lib = LoadedLibrary::load(w!("nvml.dll")).or_else(|| {
                LoadedLibrary::load(w!(
                    "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll"
                ))
            })?;
            let init_fn: FnNvmlInit = std::mem::transmute(lib.get_proc(s!("nvmlInit_v2"))?);
            let handle_fn: FnNvmlGetHandle =
                std::mem::transmute(lib.get_proc(s!("nvmlDeviceGetHandleByIndex_v2"))?);
            let get_util: FnNvmlGetUtil =
                std::mem::transmute(lib.get_proc(s!("nvmlDeviceGetUtilizationRates"))?);
            let get_temp: FnNvmlGetTemp =
                std::mem::transmute(lib.get_proc(s!("nvmlDeviceGetTemperature"))?);
            let get_mem: Option<FnNvmlGetMem> = lib
                .get_proc(s!("nvmlDeviceGetMemoryInfo"))
                .map(|p| std::mem::transmute(p));
            let get_fan: Option<FnNvmlGetFan> = lib
                .get_proc(s!("nvmlDeviceGetFanSpeed"))
                .map(|p| std::mem::transmute(p));
            let get_power: Option<FnNvmlGetPower> = lib
                .get_proc(s!("nvmlDeviceGetPowerUsage"))
                .map(|p| std::mem::transmute(p));
            let get_clock: Option<FnNvmlGetClock> = lib
                .get_proc(s!("nvmlDeviceGetClockInfo"))
                .map(|p| std::mem::transmute(p));

            if init_fn() != 0 {
                return None;
            }
            let mut device: *mut c_void = std::ptr::null_mut();
            if handle_fn(0, &mut device) != 0 || device.is_null() {
                return None;
            }
            Some(Self {
                _lib: lib,
                device,
                get_util,
                get_temp,
                get_mem,
                get_fan,
                get_power,
                get_clock,
            })
        }
    }

    fn poll(
        &self,
    ) -> (
        Option<f32>,
        Option<u32>,
        Option<f64>,
        Option<f64>,
        Option<u8>,
        Option<f32>,
        Option<u32>,
    ) {
        unsafe {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let pct = if (self.get_util)(self.device, &mut util) == 0 {
                Some((util.gpu as f32).clamp(0.0, 100.0))
            } else {
                None
            };
            let mut temp: u32 = 0;
            let temp_c = if (self.get_temp)(self.device, 0, &mut temp) == 0 && temp < 130 {
                Some(temp)
            } else {
                None
            };
            let (vram_used, vram_total) = if let Some(mem_fn) = self.get_mem {
                let mut mem = NvmlMemory {
                    total: 0,
                    free: 0,
                    used: 0,
                };
                if mem_fn(self.device, &mut mem) == 0 && mem.total > 0 {
                    let gb = 1024.0 * 1024.0 * 1024.0;
                    (Some(mem.used as f64 / gb), Some(mem.total as f64 / gb))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };
            let fan_pct = self.get_fan.and_then(|f| {
                let mut v = 0u32;
                if f(self.device, &mut v) == 0 && v <= 100 {
                    Some(v as u8)
                } else {
                    None
                }
            });
            let power_w = self.get_power.and_then(|f| {
                let mut mw = 0u32;
                if f(self.device, &mut mw) == 0 && mw > 0 && mw < 1_000_000 {
                    Some(mw as f32 / 1000.0)
                } else {
                    None
                }
            });
            let clock_mhz = self.get_clock.and_then(|f| {
                let mut mhz = 0u32;
                if f(self.device, 0, &mut mhz) == 0 && mhz > 0 && mhz < 6000 {
                    Some(mhz)
                } else {
                    None
                }
            });
            (pct, temp_c, vram_used, vram_total, fan_pct, power_w, clock_mhz)
        }
    }
}
