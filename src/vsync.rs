//! Per-monitor hardware VSync & high-resolution frame pacer.
//!
//! Solves 165 Hz / 144 Hz / 240 Hz judder and mixed-refresh multi-monitor setups
//! (e.g., 60 Hz primary + 144/165 Hz secondary) by waiting directly on the
//! `IDXGIOutput::WaitForVBlank()` signal of whichever `HMONITOR` AirNotch currently
//! occupies, with a `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` fallback when VBlank is
//! unavailable (RDP, monitor sleep, or non-integer FPS caps).

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, ENUM_CURRENT_SETTINGS, HMONITOR,
    MONITORINFOEXW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_VSYNC: u32 = WM_APP + 33;

/// Query the actual current refresh rate (in Hz) of a specific monitor via `EnumDisplaySettingsW`.
pub fn query_monitor_refresh_hz(hmon: HMONITOR) -> u32 {
    if hmon.0.is_null() {
        return 60;
    }
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
            return 60;
        }
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut dm,
        )
        .as_bool()
        {
            let hz = dm.dmDisplayFrequency;
            if (24..=500).contains(&hz) {
                return hz;
            }
        }
    }
    60
}

/// Returns `true` when the machine is currently running on battery power (`ACLineStatus == 0`).
pub fn is_on_battery() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            return status.ACLineStatus == 0;
        }
    }
    false
}

/// Find the `IDXGIOutput` corresponding to the given `HMONITOR` across all DXGI adapters.
fn find_dxgi_output_for_monitor(target: HMONITOR) -> Option<IDXGIOutput> {
    if target.0.is_null() {
        return None;
    }
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut adapter_idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(adapter_idx) {
            let mut out_idx = 0u32;
            while let Ok(output) = adapter.EnumOutputs(out_idx) {
                if let Ok(desc) = output.GetDesc() {
                    if desc.Monitor == target {
                        return Some(output);
                    }
                }
                out_idx += 1;
            }
            adapter_idx += 1;
        }
    }
    None
}

/// Choose an integer VBlank divisor (`>= 1`) when `fps_cap` divides `monitor_hz` cleanly,
/// or when we want a judder-free sub-rate for background animations (EQ / idle eyes).
pub fn choose_vblank_divisor(monitor_hz: u32, fps_cap: u32) -> Option<u32> {
    let hz = monitor_hz.max(24);
    if fps_cap == 0 || fps_cap >= hz {
        return Some(1);
    }
    if hz % fps_cap == 0 {
        return Some((hz / fps_cap).max(1));
    }
    None
}

/// Pick an exact divisor-derived sub-rate of `hz` closest to `desired` (at least `min_hz`),
/// guaranteeing zero VBlank judder on 60/75/120/144/165/240/360 Hz displays.
fn closest_clean_subrate(hz: u32, desired: u32, min_hz: u32) -> u32 {
    if hz <= desired {
        return 0; // Run at native VBlank
    }
    let mut best = desired;
    let mut best_diff = u32::MAX;
    for div in 1..=hz {
        if hz % div == 0 {
            let rate = hz / div;
            if rate >= min_hz {
                let diff = rate.abs_diff(desired);
                if diff < best_diff {
                    best_diff = diff;
                    best = rate;
                }
            }
        }
    }
    best
}

/// Compute the target FPS cap (`0` = full monitor hardware VBlank) for the current frame state.
///
/// - `frame_rate_mode`: `0` = Auto VSync, `1` = 60 FPS cap, `2` = 120 FPS cap
/// - `battery_saver_60hz`: when `true` and `on_battery`, caps active animations to 60 FPS
/// - `springs_moving`: active morph/expand/tab spring animations
/// - `playing_or_hud`: active music EQ, HUD toast, or track toast (springs settled)
pub fn compute_effective_fps_cap(
    monitor_hz: u32,
    frame_rate_mode: u8,
    battery_saver_60hz: bool,
    on_battery: bool,
    springs_moving: bool,
    playing_or_hud: bool,
) -> u32 {
    let hz = monitor_hz.max(24);

    // User or battery cap
    let mut max_cap = match frame_rate_mode {
        1 => 60,
        2 => 120,
        _ => 0, // Auto VSync (native monitor Hz)
    };
    if battery_saver_60hz && on_battery && (max_cap == 0 || max_cap > 60) {
        max_cap = 60;
    }

    if springs_moving {
        if max_cap == 0 || max_cap >= hz {
            0 // Native monitor VBlank (60 / 144 / 165 / 240 / 360 Hz)
        } else {
            max_cap
        }
    } else if playing_or_hud {
        // Pick an exact divisor of monitor_hz closest to ~60 Hz so 165 Hz (55 FPS) &
        // 144 Hz (72/48 FPS) stay 100% judder-free while saving GPU power.
        let desired = if max_cap > 0 { max_cap.min(60) } else { 60 };
        closest_clean_subrate(hz, desired, 30)
    } else {
        // Calm idle eyes: pick an exact divisor near ~30 Hz (e.g. 165/5=33, 144/5? -> 144/4=36, 60/2=30)
        closest_clean_subrate(hz, 30, 24)
    }
}

struct DriverCapState {
    slow_streak: u8,
    active: bool,
    period_us: u64,
    last_present_done: Instant,
    next_probe_at: Instant,
}

impl DriverCapState {
    fn new(now: Instant) -> Self {
        Self {
            slow_streak: 0,
            active: false,
            period_us: 34_500,
            last_present_done: now,
            next_probe_at: now,
        }
    }

    fn observe(&mut self, present_ms: f32, done_at: Instant) {
        self.last_present_done = done_at;
        if present_ms >= 12.0 {
            self.slow_streak = self.slow_streak.saturating_add(1);
            if self.slow_streak >= 2 {
                self.active = true;
                let target_ms = (present_ms + 2.0).clamp(18.0, 52.0);
                self.period_us = (target_ms * 1000.0).round() as u64;
                self.next_probe_at = done_at + Duration::from_secs(15);
            }
        } else if self.active {
            if done_at >= self.next_probe_at {
                // Re-probe succeeded without driver spin-wait; return to native VSync
                self.active = false;
                self.slow_streak = 0;
            }
        } else {
            self.slow_streak = 0;
        }
    }

    fn next_capped_sleep(&self, now: Instant) -> Option<Duration> {
        if !self.active || now >= self.next_probe_at {
            return None;
        }
        let target = self.last_present_done + Duration::from_micros(self.period_us);
        Some(target.saturating_duration_since(now))
    }
}

struct PacerShared {
    active: AtomicBool,
    pending_frame: AtomicBool,
    shutdown: AtomicBool,
    target_hmon: AtomicIsize,
    target_hz: AtomicU32,
    fps_cap: AtomicU32,
    driver_cap: Mutex<DriverCapState>,
    wake_lock: Mutex<()>,
    wake_cv: Condvar,
}

/// Background VSync pacer that sleeps with 0% CPU when idle and locks to the
/// active monitor's hardware VBlank whenever animations are running.
pub struct VsyncPacer {
    shared: Arc<PacerShared>,
    last_battery_check: Instant,
    cached_on_battery: bool,
}

impl VsyncPacer {
    pub fn new(hwnd: HWND, initial_hmon: HMONITOR, initial_hz: u32) -> Self {
        let shared = Arc::new(PacerShared {
            active: AtomicBool::new(true),
            pending_frame: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            target_hmon: AtomicIsize::new(initial_hmon.0 as isize),
            target_hz: AtomicU32::new(initial_hz.max(24)),
            fps_cap: AtomicU32::new(0),
            driver_cap: Mutex::new(DriverCapState::new(Instant::now())),
            wake_lock: Mutex::new(()),
            wake_cv: Condvar::new(),
        });

        let hwnd_raw = hwnd.0 as usize;
        let s = Arc::clone(&shared);
        let _ = thread::Builder::new()
            .name("vsync-pacer".to_string())
            .spawn(move || pacer_thread(hwnd_raw, s));

        Self {
            shared,
            last_battery_check: Instant::now() - Duration::from_secs(5),
            cached_on_battery: is_on_battery(),
        }
    }

    pub fn set_monitor(&self, hmon: HMONITOR, hz: u32) {
        self.shared
            .target_hmon
            .store(hmon.0 as isize, Ordering::Release);
        self.shared.target_hz.store(hz.max(24), Ordering::Release);
    }

    pub fn current_hz(&self) -> u32 {
        self.shared.target_hz.load(Ordering::Acquire).max(24)
    }

    pub fn on_battery_cached(&mut self) -> bool {
        if self.last_battery_check.elapsed() >= Duration::from_secs(3) {
            self.cached_on_battery = is_on_battery();
            self.last_battery_check = Instant::now();
        }
        self.cached_on_battery
    }

    pub fn set_active(&self, fps_cap: u32) {
        self.shared.fps_cap.store(fps_cap, Ordering::Release);
        if !self.shared.active.swap(true, Ordering::AcqRel) {
            let _g = self.shared.wake_lock.lock();
            self.shared.wake_cv.notify_one();
        }
    }

    pub fn pause(&self) {
        self.shared.active.store(false, Ordering::Release);
    }

    pub fn mark_frame_consumed(&self) {
        self.shared.pending_frame.store(false, Ordering::Release);
    }

    /// Feeds the measured `swap_chain.Present(0, 0)` latency into the pacer so it can detect
    /// GPU driver background FPS limiters (e.g., NVIDIA Background Application Max Frame Rate
    /// spin-waiting ~32.6 ms in `nvwgf2umx.dll`) and sleep at 0% CPU until the driver window opens.
    pub fn observe_present_latency(&self, present_ms: f32, done_at: Instant) {
        let mut g = self
            .shared
            .driver_cap
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        g.observe(present_ms, done_at);
    }
}

impl Drop for VsyncPacer {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        self.shared.active.store(false, Ordering::Release);
        let _g = self.shared.wake_lock.lock();
        self.shared.wake_cv.notify_one();
    }
}

fn create_high_res_timer() -> Option<HANDLE> {
    unsafe {
        CreateWaitableTimerExW(
            None,
            None,
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            0x001F0003, // TIMER_ALL_ACCESS
        )
        .ok()
    }
}

fn sleep_high_res(timer: Option<HANDLE>, dur: Duration) {
    if dur.is_zero() {
        return;
    }
    if let Some(h) = timer {
        // Negative value in 100-nanosecond units = relative due time
        let ticks = -((dur.as_nanos() / 100).max(1) as i64);
        unsafe {
            if SetWaitableTimer(h, &ticks, 0, None, None, false).is_ok() {
                let _ = WaitForSingleObject(h, INFINITE);
                return;
            }
        }
    }
    thread::sleep(dur);
}

fn pacer_thread(hwnd_raw: usize, shared: Arc<PacerShared>) {
    let hi_timer = create_high_res_timer();
    let mut cached_hmon: isize = 0;
    let mut cached_output: Option<IDXGIOutput> = None;
    let mut last_output_retry = Instant::now() - Duration::from_secs(5);
    let mut next_deadline = Instant::now();

    loop {
        if shared.shutdown.load(Ordering::Acquire) {
            break;
        }
        if !shared.active.load(Ordering::Acquire) {
            if let Ok(mut guard) = shared.wake_lock.lock() {
                while !shared.active.load(Ordering::Acquire)
                    && !shared.shutdown.load(Ordering::Acquire)
                {
                    guard = match shared.wake_cv.wait(guard) {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                }
            }
            next_deadline = Instant::now();
            continue;
        }

        let target_hmon = shared.target_hmon.load(Ordering::Acquire);
        let monitor_hz = shared.target_hz.load(Ordering::Acquire).max(24);
        let fps_cap = shared.fps_cap.load(Ordering::Acquire);

        // If a GPU driver background FPS cap (e.g. NVIDIA 30 FPS) is active, sleep with 0% CPU
        // until the driver's frame window has elapsed so Present(0, 0) never enters user-space spin-wait.
        let capped_sleep = shared
            .driver_cap
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_capped_sleep(Instant::now());
        if let Some(wait_dur) = capped_sleep {
            sleep_high_res(hi_timer, wait_dur);
            next_deadline = Instant::now();
            if !shared.active.load(Ordering::Acquire) || shared.shutdown.load(Ordering::Acquire) {
                continue;
            }
            if !shared.pending_frame.swap(true, Ordering::AcqRel) {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_VSYNC,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            continue;
        }

        // Refresh DXGI output whenever AirNotch moves to another monitor (e.g., 60 Hz <-> 165 Hz)
        if target_hmon != cached_hmon
            || (cached_output.is_none() && last_output_retry.elapsed() >= Duration::from_secs(2))
        {
            cached_hmon = target_hmon;
            cached_output = find_dxgi_output_for_monitor(HMONITOR(target_hmon as *mut _));
            last_output_retry = Instant::now();
        }

        let mut waited_vblank = false;
        if let Some(divisor) = choose_vblank_divisor(monitor_hz, fps_cap) {
            if let Some(ref out) = cached_output {
                let mut ok = true;
                for _ in 0..divisor {
                    if !shared.active.load(Ordering::Acquire)
                        || shared.shutdown.load(Ordering::Acquire)
                    {
                        ok = false;
                        break;
                    }
                    let t_before = Instant::now();
                    if unsafe { out.WaitForVBlank() }.is_err() {
                        cached_output = None;
                        ok = false;
                        break;
                    }
                    // Guard against bogus immediate returns when monitor is off / RDP
                    if t_before.elapsed() < Duration::from_micros(400) {
                        cached_output = None;
                        ok = false;
                        break;
                    }
                }
                if ok {
                    waited_vblank = true;
                    next_deadline = Instant::now();
                }
            }
        }

        if !waited_vblank {
            let eff_hz = if fps_cap == 0 || fps_cap >= monitor_hz {
                monitor_hz
            } else {
                fps_cap
            }
            .max(24);
            let frame_dur = Duration::from_micros(1_000_000 / eff_hz as u64);
            let now = Instant::now();
            if next_deadline <= now {
                next_deadline = now + frame_dur;
            } else if next_deadline.duration_since(now) > frame_dur * 2 {
                next_deadline = now + frame_dur;
            }
            let wait_dur = next_deadline.saturating_duration_since(now);
            sleep_high_res(hi_timer, wait_dur);
            next_deadline += frame_dur;
        }

        if !shared.active.load(Ordering::Acquire) || shared.shutdown.load(Ordering::Acquire) {
            continue;
        }

        // Coalesce: never pile up WM_APP_VSYNC messages if the UI thread is momentarily busy
        if !shared.pending_frame.swap(true, Ordering::AcqRel) {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_VSYNC,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    if let Some(h) = hi_timer {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_vsync_uses_native_vblank_on_all_refresh_rates() {
        for hz in [60, 75, 120, 144, 165, 240, 360] {
            assert_eq!(
                compute_effective_fps_cap(hz, 0, false, false, true, false),
                0,
                "Auto VSync should lock to native VBlank at {hz} Hz"
            );
            assert_eq!(choose_vblank_divisor(hz, 0), Some(1));
        }
    }

    #[test]
    fn battery_saver_caps_to_60_only_on_battery() {
        assert_eq!(
            compute_effective_fps_cap(165, 0, true, true, true, false),
            60
        );
        assert_eq!(
            compute_effective_fps_cap(165, 0, true, false, true, false),
            0
        );
    }

    #[test]
    fn eq_and_idle_pick_clean_divisors_for_165hz_and_144hz() {
        // 165 Hz -> 55 FPS (divisor 3) for EQ, 33 FPS (divisor 5) for idle eyes
        let eq_165 = compute_effective_fps_cap(165, 0, false, false, false, true);
        assert_eq!(165 % eq_165, 0);
        assert_eq!(choose_vblank_divisor(165, eq_165), Some(165 / eq_165));

        let idle_165 = compute_effective_fps_cap(165, 0, false, false, false, false);
        assert_eq!(165 % idle_165, 0);

        // 144 Hz -> 72 FPS (divisor 2) for EQ, 36 FPS (divisor 4) for idle eyes
        let eq_144 = compute_effective_fps_cap(144, 0, false, false, false, true);
        assert_eq!(144 % eq_144, 0);
    }

    #[test]
    fn driver_cap_engages_after_two_slow_presents_and_recovers_on_probe() {
        let t0 = Instant::now();
        let mut st = DriverCapState::new(t0);
        // Single slow frame does not trigger yet
        st.observe(32.6, t0 + Duration::from_millis(33));
        assert!(!st.active);
        // Second consecutive slow frame engages 0% CPU capped pacing (~34.6 ms)
        let t1 = t0 + Duration::from_millis(66);
        st.observe(32.6, t1);
        assert!(st.active);
        assert!((34_000..=35_500).contains(&st.period_us));
        assert!(st.next_capped_sleep(t1 + Duration::from_millis(1)).is_some());
        // After 15s, re-probe yields None (falls back to native VSync) and fast Present exits cap
        let t_probe = t1 + Duration::from_secs(16);
        assert!(st.next_capped_sleep(t_probe).is_none());
        st.observe(0.2, t_probe + Duration::from_millis(1));
        assert!(!st.active);
    }
}
