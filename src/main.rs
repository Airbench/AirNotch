#![windows_subsystem = "windows"]

mod airpods;
mod audio_viz;
mod captions;
mod clipboard;
mod config;
mod console;
mod devices;
mod drop_actions;
mod eq;
mod eyes;
mod fullscreen;
mod hud;
mod i18n;
mod icons;
mod logger;
mod lyrics;
mod media;
mod renderer;
mod shelf;
mod snip;
mod sysmon;
mod tray;
mod updater;
mod volume;
mod vsync;
mod weather;
mod winutil;

use captions::{CaptionsController, WM_APP_CAPTIONS_UPDATE};
use clipboard::ClipboardHistory;
use config::{
    format_hex_rgb, parse_hex_rgb, set_autostart, AppConfig, ConsoleSnippet, CustomGradient,
    NUM_TABS,
};
use console::WM_APP_CONSOLE_UPDATE;
use fullscreen::{
    fullscreen_state, is_cursor_captured_by_game, is_fullscreen_active, FullscreenState,
};
use hud::{SystemHud, WM_APP_HUD_UPDATE};
use lyrics::{LyricsController, WM_APP_LYRICS_UPDATE};
use media::{MediaAction, MediaCommand, MediaController, WM_APP_MEDIA_UPDATE};
use renderer::{
    ClipClick, ConsoleClick, IslandMode, IslandRenderer, IslandTab, NotifClick, PerfClick,
    PowerAction, SettingsClick, SystemClick, CANVAS_LOGICAL_H, CANVAS_LOGICAL_W,
};
use shelf::{
    FileShelf, WM_APP_SHELF_DRAG_ENTER, WM_APP_SHELF_DRAG_LEAVE, WM_APP_SHELF_UPDATED,
    WM_APP_VAULT_UPDATED,
};
use sysmon::WM_APP_SYSMON_UPDATE;
use vsync::{compute_effective_fps_cap, query_monitor_refresh_hz, VsyncPacer, WM_APP_VSYNC};
use weather::WM_APP_WEATHER_UPDATE;
use windows::Win32::System::SystemInformation::GetLocalTime;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tray::{
    TrayIcon, CMD_CLEAR_LOG, CMD_EXIT, CMD_OPEN_LIVE_LOG, CMD_OPEN_LOG_DIR, CMD_OPEN_RELEASES,
    CMD_TOGGLE_AUTOSTART, CMD_TOGGLE_FULLSCREEN_HIDE, WM_APP_TRAY,
};
use updater::{
    UpdateChecker, UpdateStatus, UPDATE_RESTART_WPARAM, WM_APP_UPDATE_AVAILABLE,
    WM_APP_UPDATE_STATUS,
};
use windows::core::w;
use windows::Win32::Foundation::{
    GetLastError, BOOL, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, SetWindowRgn, HDC, HMONITOR,
    MONITORINFO,
};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_LEFT, VK_RIGHT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, KillTimer,
    LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowPos,
    ShowWindow, TranslateMessage, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MOVESIZEEND,
    HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_COMMAND,
    WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_FULLSCREEN: usize = 2;
const TIMER_HOVER_DELAY: usize = 3;
const WM_APP_FOREGROUND_CHANGED: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_DEVICECHANGE: u32 = 0x0219;
const WM_HOTKEY: u32 = 0x0312;
const WM_KEYDOWN: u32 = 0x0100;
const HOTKEY_TOGGLE: i32 = 1;
const HOTKEY_PREV_TAB: i32 = 2;
const HOTKEY_NEXT_TAB: i32 = 3;
const HOTKEY_MIC_MUTE: i32 = 4;
const HOTKEY_LYRICS: i32 = 5;
const HOTKEY_CAPTIONS: i32 = 6;

struct AppState {
    mon_rect: RECT,
    win_origin: (i32, i32),
    config: AppConfig,
    renderer: IslandRenderer,
    media: MediaController,
    lyrics: LyricsController,
    captions: CaptionsController,
    shelf: FileShelf,
    hud: SystemHud,
    clipboard: ClipboardHistory,
    tray: TrayIcon,
    updater: UpdateChecker,
    active_tab: IslandTab,
    prev_tab: IslandTab,
    hovered: bool,
    hover_delay_pending: bool,
    pinned_expanded: bool,
    hidden_by_fullscreen: bool,
    fullscreen_peeking: bool,
    hud_peeking: bool,
    top_edge_since: Option<Instant>,
    last_fs_hide: Instant,
    animating: bool,
    vsync: VsyncPacer,
    tracking_leave: bool,
    dragging_seek: Option<usize>,
    dragging_volume: Option<usize>,
    dragging_app_vol: Option<u32>,
    dragging_master_vol: bool,
    dragging_hud_vol: bool,
    dragging_eq_band: Option<usize>,
    dragging_visual_slider: Option<usize>,
    dragging_tab_slot: Option<(usize, i32, bool)>,
    dragging_vault_slot: Option<(usize, i32, i32, bool)>,
    shelf_drag_candidate: Option<(Option<usize>, i32, i32)>,
    last_external_hwnd: Option<HWND>,
    last_clock_minute: u16,
    last_rgn_rect: RECT,
    last_track_key: Option<String>,
    track_toast_until: Option<Instant>,
    nav_hotkeys_registered: bool,
    last_mem_trim: Instant,
    last_on_battery: bool,
}

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
    static MAIN_HWND: RefCell<isize> = const { RefCell::new(0) };
}

fn main() -> windows::core::Result<()> {
    logger::init();
    let t0 = Instant::now();
    unsafe {
        // Harden DLL search order against DLL hijacking (System32 only + strip CWD)
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        extern "system" {
            fn SetDllDirectoryW(lp_path_name: *const u16) -> i32;
        }
        let empty: [u16; 1] = [0];
        let _ = SetDllDirectoryW(empty.as_ptr());
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let is_restarting = std::env::args().any(|a| a == "--updated");
        let mut _mutex = CreateMutexW(None, true, w!("Local\\AirNotch.SingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if is_restarting {
                let mut acquired = false;
                for _ in 0..24 {
                    let _ = windows::Win32::Foundation::CloseHandle(_mutex);
                    std::thread::sleep(Duration::from_millis(150));
                    _mutex = CreateMutexW(None, true, w!("Local\\AirNotch.SingleInstance"))?;
                    if GetLastError() != ERROR_ALREADY_EXISTS {
                        acquired = true;
                        break;
                    }
                }
                if !acquired {
                    logger::info("startup", "Güncelleme sonrası eski örnek kapanmadı, çıkılıyor.");
                    return Ok(());
                }
            } else {
                logger::info("startup", "Zaten çalışan bir örnek bulundu, çıkılıyor.");
                return Ok(());
            }
        }

        let _ = OleInitialize(None);

        let hinst = GetModuleHandleW(None)?;
        let hcursor = LoadCursorW(None, IDC_ARROW)?;

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: hcursor,
            lpszClassName: w!("AirNotchWindow"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let config = AppConfig::load();
        let (init_hmon, mon_rect, dpi_scale, mon_hz) = target_monitor_info(config.monitor_index);
        let win_w = (CANVAS_LOGICAL_W * dpi_scale).round() as i32;
        let win_h = (CANVAS_LOGICAL_H * dpi_scale).round() as i32;
        let win_x = compute_window_x(mon_rect, dpi_scale, config.x_offset);
        let win_y = mon_rect.top;

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
            w!("AirNotchWindow"),
            w!("AirNotch"),
            WS_POPUP,
            win_x,
            win_y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )?;

        MAIN_HWND.with(|h| *h.borrow_mut() = hwnd.0 as isize);

        let t_rend = Instant::now();
        let mut renderer = match IslandRenderer::new(hwnd, dpi_scale) {
            Ok(r) => {
                logger::info(
                    "startup",
                    format!(
                        "Renderer hazır ({} ms, dpi={:.2}, monitor={}x{})",
                        t_rend.elapsed().as_millis(),
                        dpi_scale,
                        mon_rect.right - mon_rect.left,
                        mon_rect.bottom - mon_rect.top
                    ),
                );
                r
            }
            Err(e) => {
                logger::error("startup", format!("Renderer başlatılamadı: {:?}", e));
                return Err(e);
            }
        };
        renderer.monitors_cache = all_monitors_with_hz();
        renderer.set_refresh_hz(mon_hz);
        renderer.sync_geometry_config(&config);
        let vsync = VsyncPacer::new(hwnd, init_hmon, mon_hz);
        let media = MediaController::start(hwnd);
        let lyrics = LyricsController::start(hwnd);
        let captions = CaptionsController::start(hwnd);
        let shelf = FileShelf::register(hwnd);
        let hud = SystemHud::start(hwnd);
        hud.sync_config_flags(config.dnd_mode, config.hud_lock_keys, config.usb_popup_enabled);
        if let Some(prev_crash) = logger::take_previous_crash_summary() {
            hud.push_toast(
                crate::i18n::t("Önceki oturumda çökme yakalandı", "Previous session crash detected")
                    .to_string(),
                format!(
                    "{} · {}",
                    crate::i18n::t("Ayarlar → Tanılama", "Settings → DevTools"),
                    prev_crash.chars().take(42).collect::<String>()
                ),
            );
        }
        apply_streamer_mode(hwnd, config.streamer_mode);
        let clipboard = ClipboardHistory::start(hwnd);
        let tray = TrayIcon::new(hwnd);
        TASKBAR_CREATED_MSG.store(tray.taskbar_created_msg, Ordering::Relaxed);

        let updater = UpdateChecker::start(hwnd);
        let initial_hotkey = config.hotkey_mode.clone();
        let saved_tab = id_to_tab(config.last_tab);
        let initial_tab = if is_tab_enabled(&config, saved_tab) {
            saved_tab
        } else {
            first_enabled_tab(&config)
        };
        shelf.set_vault_drop_mode(initial_tab == IslandTab::Vault);
        APP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(AppState {
                mon_rect,
                win_origin: (win_x, win_y),
                config,
                renderer,
                media,
                lyrics,
                captions,
                shelf,
                hud,
                clipboard,
                tray,
                updater,
                active_tab: initial_tab,
                prev_tab: initial_tab,
                hovered: false,
                hover_delay_pending: false,
                pinned_expanded: false,
                hidden_by_fullscreen: false,
                fullscreen_peeking: false,
                hud_peeking: false,
                top_edge_since: None,
                last_fs_hide: Instant::now()
                    .checked_sub(Duration::from_secs(5))
                    .unwrap_or_else(Instant::now),
                animating: true,
                vsync,
                tracking_leave: false,
                dragging_seek: None,
                dragging_volume: None,
                dragging_app_vol: None,
                dragging_master_vol: false,
                dragging_hud_vol: false,
                dragging_eq_band: None,
                dragging_visual_slider: None,
                dragging_tab_slot: None,
                dragging_vault_slot: None,
                shelf_drag_candidate: None,
                last_external_hwnd: None,
                last_clock_minute: GetLocalTime().wMinute,
                last_rgn_rect: RECT::default(),
                last_track_key: None,
                track_toast_until: None,
                nav_hotkeys_registered: false,
                last_mem_trim: Instant::now() - Duration::from_secs(30),
                last_on_battery: vsync::is_on_battery(),
            });
        });

        register_toggle_hotkey(hwnd, &initial_hotkey);
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_MIC_MUTE,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            'M' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_LYRICS,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            'L' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_CAPTIONS,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'C' as u32,
        );

        // Clip window hit-region immediately to the visible notch so windows underneath (e.g. WhatsApp) are 100% clickable/draggable
        APP_STATE.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(s) = guard.as_mut() {
                    let r = s.renderer.pill_physical_rect();
                    sync_window_region(hwnd, &mut s.last_rgn_rect, r);
                }
            }
        });

        let hook_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let hook_move = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TIMER_FULLSCREEN, 100, None);
        logger::info(
            "startup",
            format!("Pencere gösterildi ve mesaj döngüsü başlıyor (toplam {} ms).", t0.elapsed().as_millis()),
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook_fg.is_invalid() {
            let _ = UnhookWinEvent(hook_fg);
        }
        if !hook_move.is_invalid() {
            let _ = UnhookWinEvent(hook_move);
        }
        OleUninitialize();
    }

    Ok(())
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    MAIN_HWND.with(|h| {
        let raw = *h.borrow();
        if raw != 0 {
            let _ = PostMessageW(
                HWND(raw as *mut _),
                WM_APP_FOREGROUND_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        APP_STATE.with(|cell| {
            if let Ok(guard) = cell.try_borrow() {
                if let Some(s) = guard.as_ref() {
                    s.tray.add();
                }
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_NCHITTEST => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x, y };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);

            let inside = APP_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|guard| {
                        guard.as_ref().map(|s| {
                            if s.renderer.eyedropper_active {
                                return true;
                            }
                            if s.config.gaming_mode
                                && !s.pinned_expanded
                                && is_fullscreen_active(hwnd)
                            {
                                return false;
                            }
                            let r = s.renderer.pill_physical_rect();
                            pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom
                        })
                    })
                    .unwrap_or(false)
            });

            return LRESULT(if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            });
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut drag_out_paths: Option<Vec<std::path::PathBuf>> = None;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.renderer.set_cursor(Some((x, y)));
                        if let Some((target, dx, dy)) = s.shelf_drag_candidate {
                            if (x - dx).abs() > 5 || (y - dy).abs() > 5 {
                                s.shelf_drag_candidate = None;
                                let paths = s.shelf.paths_for_index(target);
                                if !paths.is_empty() {
                                    drag_out_paths = Some(paths);
                                }
                                return;
                            }
                        }
                        if let Some(idx) = s.dragging_seek {
                            let ratio = s.renderer.seek_ratio_for_session(idx, x);
                            let snap = s.media.snapshot();
                            if let Some(sess) = snap.sessions.get(idx) {
                                if sess.end_ticks > 0 {
                                    let target = ((sess.end_ticks as f64) * (ratio as f64)) as i64;
                                    s.renderer.scrub_override = Some((idx, target));
                                    let mode = compute_mode(s, &snap);
                                    s.renderer.set_target_mode(
                                        mode,
                                        snap.sessions.len(),
                                        s.active_tab,
                                        snap.any_playing(),
                                    );
                                    let _ = s.renderer.render(
                                        &snap,
                                        &s.media,
                                        &s.shelf,
                                        &s.hud,
                                        &mut s.clipboard,
                                        &s.config,
                                        mode,
                                        s.active_tab,
                                    );
                                }
                            }
                            return;
                        }
                        if let Some((cur_slot, start_x, moved)) = s.dragging_tab_slot {
                            let has_moved = moved || (x - start_x).abs() > 6;
                            if has_moved {
                                let target_slot = s.renderer.tab_slot_for_x(x);
                                if target_slot != cur_slot
                                    && target_slot < NUM_TABS
                                    && cur_slot < NUM_TABS
                                {
                                    s.config.tab_order.swap(cur_slot, target_slot);
                                    s.dragging_tab_slot = Some((target_slot, x, true));
                                    let snap = s.media.snapshot();
                                    let mode = compute_mode(s, &snap);
                                    let _ = s.renderer.render(
                                        &snap,
                                        &s.media,
                                        &s.shelf,
                                        &s.hud,
                                        &mut s.clipboard,
                                        &s.config,
                                        mode,
                                        s.active_tab,
                                    );
                                } else {
                                    s.dragging_tab_slot = Some((cur_slot, start_x, true));
                                }
                            }
                            return;
                        }
                        if let Some((cur_idx, sx, sy, moved)) = s.dragging_vault_slot {
                            let has_moved = moved || (x - sx).abs() > 6 || (y - sy).abs() > 6;
                            if has_moved {
                                s.renderer.vault_drag_index = Some(cur_idx);
                                if let Some(target_idx) = s.renderer.vault_slot_for_pos(x, y) {
                                    if target_idx != cur_idx
                                        && s.shelf.move_vault_item(cur_idx, target_idx)
                                    {
                                        s.dragging_vault_slot = Some((target_idx, x, y, true));
                                        s.renderer.vault_drag_index = Some(target_idx);
                                    } else {
                                        s.dragging_vault_slot = Some((cur_idx, sx, sy, true));
                                    }
                                } else {
                                    s.dragging_vault_slot = Some((cur_idx, sx, sy, true));
                                }
                                let snap = s.media.snapshot();
                                let mode = compute_mode(s, &snap);
                                let _ = s.renderer.render(
                                    &snap,
                                    &s.media,
                                    &s.shelf,
                                    &s.hud,
                                    &mut s.clipboard,
                                    &s.config,
                                    mode,
                                    s.active_tab,
                                );
                            }
                            return;
                        }
                        if let Some(idx) = s.dragging_visual_slider {
                            let pct = s.renderer.visual_slider_pct_for_x(idx, x);
                            apply_visual_slider(&mut s.config, &mut s.renderer, idx, pct);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if s.dragging_hud_vol {
                            let pct = s.renderer.hud_volume_pct_for_x(x);
                            s.hud.set_master_volume(pct);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if let Some(band) = s.dragging_eq_band {
                            let db = s.renderer.eq_db_for_band_y(band, y);
                            s.renderer.eq.set_band_db(band, db);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if let Some(pid) = s.dragging_app_vol {
                            let ratio = s.renderer.app_mixer_ratio_for_x(pid, x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.hud.set_app_volume(pid, pct);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if s.dragging_master_vol {
                            let ratio = s.renderer.master_volume_ratio_for_x(x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.hud.set_master_volume(pct);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if let Some(idx) = s.dragging_volume {
                            let ratio = s.renderer.volume_ratio_for_session(idx, x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.media.send(MediaCommand {
                                session_index: idx,
                                action: MediaAction::SetVolume(pct),
                            });
                            let updated = s.media.snapshot();
                            let mode = compute_mode(s, &updated);
                            s.renderer.set_target_mode(
                                mode,
                                updated.sessions.len(),
                                s.active_tab,
                                updated.any_playing(),
                            );
                            let _ = s.renderer.render(
                                &updated,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if !s.tracking_leave {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            s.tracking_leave = true;
                        }
                        if !s.hovered && !s.pinned_expanded {
                            if s.config.open_trigger == 0 {
                                if s.config.hover_delay_ms == 0 {
                                    s.hovered = true;
                                    wake_animation(s);
                                } else if !s.hover_delay_pending {
                                    s.hover_delay_pending = true;
                                    SetTimer(
                                        hwnd,
                                        TIMER_HOVER_DELAY,
                                        s.config.hover_delay_ms as u32,
                                        None,
                                    );
                                }
                            }
                        } else if !s.animating {
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                        }
                    }
                }
            });
            // Run OLE DoDragDrop strictly OUTSIDE APP_STATE borrow!
            if let Some(paths) = drag_out_paths {
                shelf::start_drag_out(&paths);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let sx = (lparam.0 & 0xffff) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let delta = ((wparam.0 >> 16) & 0xffff) as i16;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if s.renderer.is_collapsed() {
                            match s.config.compact_scroll_action {
                                0 => {
                                    let (cur, _) = s.hud.master_volume();
                                    let step = if delta > 0 { 4 } else { -4 };
                                    let next = (cur as i32 + step).clamp(0, 100) as u8;
                                    s.hud.set_master_volume(next);
                                    wake_animation(s);
                                }
                                1 => {
                                    let snap = s.media.snapshot();
                                    if snap.has_session() {
                                        let idx = snap
                                            .sessions
                                            .iter()
                                            .position(|sess| sess.is_playing)
                                            .unwrap_or(0);
                                        s.media.send(MediaCommand {
                                            session_index: idx,
                                            action: if delta > 0 {
                                                MediaAction::PrevOrSeek
                                            } else {
                                                MediaAction::NextOrSeek
                                            },
                                        });
                                        wake_animation(s);
                                    }
                                }
                                _ => {}
                            }
                            return;
                        }
                        if s.renderer.hit_test_top_bar(pt.x, pt.y) {
                            let step = if delta > 0 { -1 } else { 1 };
                            cycle_enabled_tab(s, step);
                            wake_animation(s);
                            return;
                        }
                        if s.active_tab == IslandTab::Console {
                            s.renderer.console.scroll(delta as i32, 5);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if s.active_tab == IslandTab::Settings {
                            s.renderer.scroll_settings(delta as i32);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                            return;
                        }
                        if s.active_tab == IslandTab::Clipboard {
                            let q = s.renderer.clip_search_query.trim().to_lowercase();
                            let filtered_len = if q.is_empty() {
                                s.clipboard.entries().len()
                            } else {
                                s.clipboard
                                    .entries()
                                    .iter()
                                    .filter(|e| {
                                        e.preview.to_lowercase().contains(&q)
                                            || matches!(&e.content, clipboard::ClipContent::Text(raw) if raw.to_lowercase().contains(&q))
                                    })
                                    .count()
                            };
                            s.clipboard.scroll(delta as i32, filtered_len);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                        } else if s.active_tab == IslandTab::Notifications {
                            let all = s.hud.notifications();
                            let q = s.renderer.notif_search_query.trim().to_lowercase();
                            let total = if q.is_empty() {
                                all.len()
                            } else {
                                all.iter()
                                    .filter(|n| {
                                        n.title.to_lowercase().contains(&q)
                                            || n.body.to_lowercase().contains(&q)
                                            || n.app.to_lowercase().contains(&q)
                                    })
                                    .count()
                            };
                            s.renderer.scroll_notifications(delta as i32, total);
                            let snap = s.media.snapshot();
                            let mode = compute_mode(s, &snap);
                            let _ = s.renderer.render(
                                &snap,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                        } else if s.active_tab == IslandTab::Media {
                            if let Some(idx) = s.renderer.hit_test_pane(pt.x, pt.y) {
                                let snap = s.media.snapshot();
                                if let Some(sess) = snap.sessions.get(idx) {
                                    let cur = sess.volume.unwrap_or(100) as i32;
                                    let step = if delta > 0 { 5 } else { -5 };
                                    let next = (cur + step).clamp(0, 100) as u8;
                                    s.media.send(MediaCommand {
                                        session_index: idx,
                                        action: MediaAction::SetVolume(next),
                                    });
                                    let updated = s.media.snapshot();
                                    let mode = compute_mode(s, &updated);
                                    s.renderer.set_target_mode(
                                        mode,
                                        updated.sessions.len(),
                                        s.active_tab,
                                        updated.any_playing(),
                                    );
                                    let _ = s.renderer.render(
                                        &updated,
                                        &s.media,
                                        &s.shelf,
                                        &s.hud,
                                        &mut s.clipboard,
                                        &s.config,
                                        mode,
                                        s.active_tab,
                                    );
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.tracking_leave = false;
                        if s.hover_delay_pending {
                            s.hover_delay_pending = false;
                            let _ = KillTimer(hwnd, TIMER_HOVER_DELAY);
                        }
                        s.shelf_drag_candidate = None;
                        s.renderer.set_cursor(None);
                        s.renderer.set_cursor_down(false);
                        if s.dragging_seek.is_none()
                            && s.dragging_volume.is_none()
                            && s.dragging_app_vol.is_none()
                            && !s.dragging_master_vol
                            && !s.dragging_hud_vol
                            && s.dragging_eq_band.is_none()
                            && s.dragging_visual_slider.is_none()
                            && s.dragging_tab_slot.is_none()
                            && s.dragging_vault_slot.is_none()
                            && !s.renderer.eyedropper_active
                            && !s.shelf.is_drag_over()
                        {
                            s.hovered = false;
                            wake_animation(s);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut captured = false;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                        if !fg.is_invalid() && fg != hwnd {
                            s.last_external_hwnd = Some(fg);
                        }
                        s.renderer.set_cursor_down(true);
                        if s.renderer.eyedropper_active {
                            s.renderer.eyedropper_active = false;
                            let _ = ReleaseCapture();
                            if let Some(rgb) = sample_screen_pixel_rgb() {
                                s.renderer.set_builder_rgb(rgb);
                                let hex = format_hex_rgb(rgb);
                                s.clipboard.set_plain_text(&hex);
                                s.renderer.settings_feedback = Some((
                                    format!("{}: {hex}", crate::i18n::t("Renk Seçildi ve Kopyalandı", "Color Picked & Copied")),
                                    Instant::now() + Duration::from_millis(2600),
                                ));
                                s.hud.push_toast(
                                    String::from(crate::i18n::t("Renk Kopyalandı ✓", "Color Copied ✓")),
                                    hex,
                                );
                                wake_animation(s);
                            }
                            return;
                        }
                        if s.renderer.is_collapsed() {
                            if let Some(pct) = s.renderer.hit_test_hud_volume(x, y) {
                                s.dragging_hud_vol = true;
                                captured = true;
                                s.hud.set_master_volume(pct);
                                wake_animation(s);
                                return;
                            }
                            if s.config.open_trigger == 1 {
                                s.hovered = true;
                                s.pinned_expanded = true;
                                wake_animation(s);
                                return;
                            }
                        }
                        if let Some((slot, _tab)) = s.renderer.hit_test_tab_slot(x, y) {
                            s.dragging_tab_slot = Some((slot, x, false));
                            captured = true;
                            return;
                        }
                        if s.active_tab == IslandTab::Settings {
                            if let Some((idx, pct)) = s.renderer.hit_test_visual_slider(x, y) {
                                s.dragging_visual_slider = Some(idx);
                                captured = true;
                                apply_visual_slider(&mut s.config, &mut s.renderer, idx, pct);
                                let snap = s.media.snapshot();
                                let mode = compute_mode(s, &snap);
                                let _ = s.renderer.render(
                                    &snap,
                                    &s.media,
                                    &s.shelf,
                                    &s.hud,
                                    &mut s.clipboard,
                                    &s.config,
                                    mode,
                                    s.active_tab,
                                );
                                return;
                            }
                            return;
                        }
                        if s.active_tab == IslandTab::Shelf {
                            if let Some(target) = s.renderer.hit_test_shelf_drag_target(x, y) {
                                s.shelf_drag_candidate = Some((target, x, y));
                            }
                            return;
                        }
                        if s.active_tab == IslandTab::Vault {
                            if s.renderer.vault_ctx_index.is_none()
                                && !s.renderer.vault_url_input_active
                            {
                                if let Some(idx) = s.renderer.hit_test_vault_launch(x, y) {
                                    s.dragging_vault_slot = Some((idx, x, y, false));
                                    captured = true;
                                }
                            }
                            return;
                        }
                        if s.active_tab == IslandTab::Audio {
                            if let Some((band, db)) = s.renderer.hit_test_eq_band(x, y) {
                                s.dragging_eq_band = Some(band);
                                captured = true;
                                s.renderer.eq.set_band_db(band, db);
                                let snap = s.media.snapshot();
                                let mode = compute_mode(s, &snap);
                                let _ = s.renderer.render(
                                    &snap,
                                    &s.media,
                                    &s.shelf,
                                    &s.hud,
                                    &mut s.clipboard,
                                    &s.config,
                                    mode,
                                    s.active_tab,
                                );
                                return;
                            }
                            if let Some(ratio) = s.renderer.hit_test_master_volume(x, y) {
                                s.dragging_master_vol = true;
                                captured = true;
                                let pct = (ratio * 100.0).round() as u8;
                                s.hud.set_master_volume(pct);
                                let snap = s.media.snapshot();
                                let mode = compute_mode(s, &snap);
                                let _ = s.renderer.render(
                                    &snap,
                                    &s.media,
                                    &s.shelf,
                                    &s.hud,
                                    &mut s.clipboard,
                                    &s.config,
                                    mode,
                                    s.active_tab,
                                );
                                return;
                            }
                        }
                        if s.active_tab == IslandTab::Audio {
                            if let Some((pid, ratio)) = s.renderer.hit_test_app_mixer_slider(x, y) {
                                s.dragging_app_vol = Some(pid);
                                captured = true;
                                let pct = (ratio * 100.0).round() as u8;
                                s.hud.set_app_volume(pid, pct);
                                let snap = s.media.snapshot();
                                let mode = compute_mode(s, &snap);
                                let _ = s.renderer.render(
                                    &snap,
                                    &s.media,
                                    &s.shelf,
                                    &s.hud,
                                    &mut s.clipboard,
                                    &s.config,
                                    mode,
                                    s.active_tab,
                                );
                                return;
                            }
                        }
                        if s.active_tab == IslandTab::Media {
                            if let Some((idx, ratio)) = s.renderer.hit_test_seek(x, y) {
                                s.dragging_seek = Some(idx);
                                captured = true;
                                let snap = s.media.snapshot();
                                if let Some(sess) = snap.sessions.get(idx) {
                                    if sess.end_ticks > 0 {
                                        let target = ((sess.end_ticks as f64) * (ratio as f64)) as i64;
                                        s.renderer.scrub_override = Some((idx, target));
                                        let mode = compute_mode(s, &snap);
                                        s.renderer.set_target_mode(
                                            mode,
                                            snap.sessions.len(),
                                            s.active_tab,
                                            snap.any_playing(),
                                        );
                                        let _ = s.renderer.render(
                                            &snap,
                                            &s.media,
                                            &s.shelf,
                                            &s.hud,
                                            &mut s.clipboard,
                                            &s.config,
                                            mode,
                                            s.active_tab,
                                        );
                                    }
                                }
                                return;
                            }
                        }
                        if let Some((idx, ratio)) = s.renderer.hit_test_volume(x, y) {
                            s.dragging_volume = Some(idx);
                            captured = true;
                            let pct = (ratio * 100.0).round() as u8;
                            s.media.send(MediaCommand {
                                session_index: idx,
                                action: MediaAction::SetVolume(pct),
                            });
                            let updated = s.media.snapshot();
                            let mode = compute_mode(s, &updated);
                            s.renderer.set_target_mode(
                                mode,
                                updated.sessions.len(),
                                s.active_tab,
                                updated.any_playing(),
                            );
                            let _ = s.renderer.render(
                                &updated,
                                &s.media,
                                &s.shelf,
                                &s.hud,
                                &mut s.clipboard,
                                &s.config,
                                mode,
                                s.active_tab,
                            );
                        }
                    }
                }
            });
            if captured {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut should_exit = false;
            let mut was_dragging = false;
            let mut move_window_to: Option<(i32, i32)> = None;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.renderer.set_cursor_down(false);
                        s.shelf_drag_candidate = None;
                        if let Some((_slot, _sx, moved)) = s.dragging_tab_slot.take() {
                            was_dragging = true;
                            if moved {
                                s.config.save();
                            } else if let Some(new_tab) = s.renderer.hit_test_tab(x, y) {
                                set_active_tab(s, new_tab);
                            }
                        } else if let Some((idx, _sx, _sy, moved)) = s.dragging_vault_slot.take() {
                            was_dragging = true;
                            s.renderer.vault_drag_index = None;
                            if moved {
                                s.shelf.save_vault();
                            } else {
                                s.shelf.launch_vault_item(idx);
                            }
                        } else if let Some(idx) = s.dragging_seek.take() {
                            was_dragging = true;
                            s.renderer.scrub_override = None;
                            let ratio = s.renderer.seek_ratio_for_session(idx, x);
                            let snap = s.media.snapshot();
                            if let Some(sess) = snap.sessions.get(idx) {
                                if sess.end_ticks > 0 {
                                    let target = ((sess.end_ticks as f64) * (ratio as f64)) as i64;
                                    s.media.send(MediaCommand {
                                        session_index: idx,
                                        action: MediaAction::SeekTo(target),
                                    });
                                }
                            }
                        } else if let Some(idx) = s.dragging_visual_slider.take() {
                            was_dragging = true;
                            let pct = s.renderer.visual_slider_pct_for_x(idx, x);
                            apply_visual_slider(&mut s.config, &mut s.renderer, idx, pct);
                            s.config.save();
                            if idx == 5 {
                                let nx = compute_window_x(
                                    s.mon_rect,
                                    s.renderer.dpi_scale(),
                                    s.config.x_offset,
                                );
                                s.win_origin = (nx, s.mon_rect.top);
                                move_window_to = Some((nx, s.mon_rect.top));
                            }
                        } else if s.dragging_hud_vol {
                            s.dragging_hud_vol = false;
                            was_dragging = true;
                            let pct = s.renderer.hud_volume_pct_for_x(x);
                            s.hud.set_master_volume(pct);
                        } else if let Some(band) = s.dragging_eq_band.take() {
                            was_dragging = true;
                            let db = s.renderer.eq_db_for_band_y(band, y);
                            s.renderer.eq.set_band_db(band, db);
                        } else if let Some(pid) = s.dragging_app_vol.take() {
                            was_dragging = true;
                            let ratio = s.renderer.app_mixer_ratio_for_x(pid, x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.hud.set_app_volume(pid, pct);
                        } else if s.dragging_master_vol {
                            s.dragging_master_vol = false;
                            was_dragging = true;
                            let ratio = s.renderer.master_volume_ratio_for_x(x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.hud.set_master_volume(pct);
                        } else if let Some(idx) = s.dragging_volume.take() {
                            was_dragging = true;
                            let ratio = s.renderer.volume_ratio_for_session(idx, x);
                            let pct = (ratio * 100.0).round() as u8;
                            s.media.send(MediaCommand {
                                session_index: idx,
                                action: MediaAction::SetVolume(pct),
                            });
                        } else if let Some(letter) = s.renderer.hit_test_usb_eject(x, y) {
                            s.hud.eject_usb_drive(letter);
                        } else if let Some(app_name) = s.renderer.hit_test_notif_open(x, y) {
                            open_notification_app(&app_name);
                        } else if let Some((clip_id, save_desktop)) =
                            s.renderer.hit_test_screenshot_action(x, y)
                        {
                            if save_desktop {
                                let desktop = winutil::resolve_desktop_dir();
                                if let Some(saved) = s.clipboard.save_image_file(clip_id, &desktop) {
                                    let fname = saved
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("EkranGoruntusu.png")
                                        .to_string();
                                    s.hud.push_toast(
                                        String::from(crate::i18n::t("Masaüstüne Kaydedildi ✓", "Saved to Desktop ✓")),
                                        fname,
                                    );
                                }
                            } else {
                                let tmp = std::env::temp_dir();
                                if let Some(saved) = s.clipboard.save_image_file(clip_id, &tmp) {
                                    let fname = saved
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("EkranGoruntusu.png")
                                        .to_string();
                                    s.shelf.add_file_path(saved);
                                    set_active_tab(s, IslandTab::Shelf);
                                    s.hud.push_toast(
                                        String::from(crate::i18n::t("Dosya Rafına Eklendi ✓", "Added to File Shelf ✓")),
                                        fname,
                                    );
                                }
                            }
                        } else if s.renderer.hit_test_exit(x, y) {
                            should_exit = true;
                            return;
                        } else if s.renderer.hit_test_settings_btn(x, y) {
                            if s.active_tab == IslandTab::Settings {
                                s.active_tab = s.prev_tab;
                                s.renderer.builder_hex_focused = false;
                                s.renderer.color_builder_open = false;
                            } else {
                                s.prev_tab = s.active_tab;
                                s.active_tab = IslandTab::Settings;
                                s.renderer.monitors_cache = all_monitors_with_hz();
                            }
                        } else if let Some(new_tab) = s.renderer.hit_test_tab(x, y) {
                            set_active_tab(s, new_tab);
                        } else if s.active_tab == IslandTab::Settings {
                            if let Some(click) = s.renderer.hit_test_settings_click(x, y) {
                                s.renderer.builder_hex_focused = false;
                                match click {
                                    SettingsClick::SubTab(sub) => {
                                        s.renderer.settings_subtab = sub;
                                        s.renderer.settings_scroll_offset = 0.0;
                                        s.renderer.color_builder_open = false;
                                        if sub == renderer::SettingsSubTab::Display {
                                            s.renderer.monitors_cache = all_monitors_with_hz();
                                        }
                                    }
                                    SettingsClick::ApplyVisualPreset(preset) => {
                                        s.config.apply_visual_preset(preset);
                                    }
                                    SettingsClick::SetAccentMode(mode) => {
                                        s.config.accent_mode = mode.to_string();
                                        s.config.save();
                                    }
                                    SettingsClick::SelectSavedColor(idx) => {
                                        if let Some(&rgb) = s.config.saved_colors.get(idx) {
                                            s.config.custom_accent = rgb;
                                            s.config.accent_mode = String::from("custom");
                                            s.config.save();
                                        }
                                    }
                                    SettingsClick::SetGradientMode(mode) => {
                                        s.config.gradient_mode = mode;
                                        s.config.save();
                                    }
                                    SettingsClick::CycleGradientTarget => {
                                        s.config.gradient_target = (s.config.gradient_target + 1) % 4;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleGradientAnimated => {
                                        s.config.gradient_animated = !s.config.gradient_animated;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleAudioReactiveBorder => {
                                        s.config.audio_reactive_border = !s.config.audio_reactive_border;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleFastAnimation => {
                                        s.config.fast_animation = !s.config.fast_animation;
                                        s.config.save();
                                    }
                                    SettingsClick::ResetVisuals => {
                                        s.config.reset_visuals();
                                    }
                                    SettingsClick::ToggleColorBuilder => {
                                        s.renderer.color_builder_open = !s.renderer.color_builder_open;
                                        if s.renderer.color_builder_open {
                                            s.renderer.builder_rgb1 = s.config.custom_accent;
                                            s.renderer.builder_hex_input =
                                                format_hex_rgb(s.renderer.builder_rgb1);
                                        }
                                    }
                                    SettingsClick::BuilderSlot(slot) => {
                                        s.renderer.builder_slot = slot.min(1);
                                        let rgb = if s.renderer.builder_slot == 0 {
                                            s.renderer.builder_rgb1
                                        } else {
                                            s.renderer.builder_rgb2
                                        };
                                        s.renderer.builder_hex_input = format_hex_rgb(rgb);
                                    }
                                    SettingsClick::FocusBuilderHex => {
                                        s.renderer.builder_hex_focused = true;
                                        s.pinned_expanded = true;
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                                    }
                                    SettingsClick::StartEyedropper => {
                                        s.renderer.eyedropper_active = true;
                                        s.pinned_expanded = true;
                                        let _ = SetCapture(hwnd);
                                    }
                                    SettingsClick::SaveBuilderAsColor => {
                                        let rgb = if s.renderer.builder_slot == 0 {
                                            s.renderer.builder_rgb1
                                        } else {
                                            s.renderer.builder_rgb2
                                        };
                                        s.config.add_saved_color(rgb);
                                        s.renderer.color_builder_open = false;
                                    }
                                    SettingsClick::SaveBuilderAsGradient => {
                                        let g = CustomGradient {
                                            r1: s.renderer.builder_rgb1.0,
                                            g1: s.renderer.builder_rgb1.1,
                                            b1: s.renderer.builder_rgb1.2,
                                            r2: s.renderer.builder_rgb2.0,
                                            g2: s.renderer.builder_rgb2.1,
                                            b2: s.renderer.builder_rgb2.2,
                                        };
                                        s.config.add_saved_gradient(g);
                                        s.renderer.color_builder_open = false;
                                    }
                                    SettingsClick::SelectMonitor(mi) => {
                                        s.config.monitor_index = mi;
                                        s.config.save();
                                        let (hmon, mr, dpi, hz) = target_monitor_info(mi);
                                        let win_x = compute_window_x(mr, dpi, s.config.x_offset);
                                        s.mon_rect = mr;
                                        s.win_origin = (win_x, mr.top);
                                        s.vsync.set_monitor(hmon, hz);
                                        s.renderer.set_refresh_hz(hz);
                                        move_window_to = Some((win_x, mr.top));
                                    }
                                    SettingsClick::ToggleFollowMouseMonitor => {
                                        s.config.follow_mouse_monitor = !s.config.follow_mouse_monitor;
                                        s.config.save();
                                    }
                                    SettingsClick::SetNotchStyle(st) => {
                                        s.config.notch_style = st.min(1);
                                        s.config.save();
                                        s.renderer.sync_geometry_config(&s.config);
                                    }
                                    SettingsClick::SetScalePct(pct) => {
                                        s.config.scale_pct = pct;
                                        s.config.save();
                                        s.renderer.sync_geometry_config(&s.config);
                                    }
                                    SettingsClick::ResetXOffset => {
                                        s.config.x_offset = 0;
                                        s.config.save();
                                        s.renderer.sync_geometry_config(&s.config);
                                        let nx = compute_window_x(
                                            s.mon_rect,
                                            s.renderer.dpi_scale(),
                                            0,
                                        );
                                        s.win_origin = (nx, s.mon_rect.top);
                                        move_window_to = Some((nx, s.mon_rect.top));
                                    }
                                    SettingsClick::SetFrameRateMode(m) => {
                                        s.config.frame_rate_mode = m.min(2);
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleBatterySaver60Hz => {
                                        s.config.battery_saver_60hz = !s.config.battery_saver_60hz;
                                        s.config.save();
                                    }
                                    SettingsClick::SetDeviceFilter(fid) => {
                                        s.renderer.device_history_filter = fid.min(2);
                                        s.renderer.device_history_scroll = 0.0;
                                    }
                                    SettingsClick::ToggleUsbPopup => {
                                        s.config.usb_popup_enabled = !s.config.usb_popup_enabled;
                                        s.hud.sync_config_flags(
                                            s.config.dnd_mode,
                                            s.config.hud_lock_keys,
                                            s.config.usb_popup_enabled,
                                        );
                                        s.config.save();
                                    }
                                    SettingsClick::ClearDeviceHistory => {
                                        s.hud.clear_device_history();
                                        s.renderer.device_history_scroll = 0.0;
                                        s.renderer.settings_feedback = Some((
                                            crate::i18n::t("Geçmiş temizlendi ✓", "History cleared ✓").to_string(),
                                            Instant::now() + Duration::from_millis(2400),
                                        ));
                                    }
                                    SettingsClick::ExportDeviceHistory => {
                                        let ok = s.hud.export_device_history_csv().is_some();
                                        s.renderer.settings_feedback = Some((
                                            if ok {
                                                crate::i18n::t("Masaüstüne CSV kaydedildi ✓", "CSV exported to Desktop ✓").to_string()
                                            } else {
                                                crate::i18n::t("Dışa aktarma başarısız", "Export failed").to_string()
                                            },
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                    SettingsClick::SetLogFilter(fid) => {
                                        s.renderer.diag_log_filter = fid.min(2);
                                        s.renderer.diag_log_scroll = 0.0;
                                    }
                                    SettingsClick::ToggleDebugHud => {
                                        s.config.debug_hud_enabled = !s.config.debug_hud_enabled;
                                        s.config.save();
                                    }
                                    SettingsClick::CopyBugReport => {
                                        let report = logger::build_bug_report_text(
                                            env!("CARGO_PKG_VERSION"),
                                            s.renderer.active_refresh_hz,
                                            s.renderer.dpi_scale(),
                                        );
                                        clipboard::copy_text_to_clipboard(&report);
                                        s.renderer.settings_feedback = Some((
                                            crate::i18n::t("Rapor panoya kopyalandı ✓", "Report copied ✓").to_string(),
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                    SettingsClick::OpenGitHubIssue => {
                                        logger::open_github_bug_issue(
                                            env!("CARGO_PKG_VERSION"),
                                            s.renderer.active_refresh_hz,
                                            s.renderer.dpi_scale(),
                                        );
                                        s.renderer.settings_feedback = Some((
                                            crate::i18n::t("GitHub Issues açıldı ✓", "GitHub Issues opened ✓").to_string(),
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                    SettingsClick::ClearLogs => {
                                        logger::clear_log();
                                        s.renderer.diag_log_scroll = 0.0;
                                        s.renderer.settings_feedback = Some((
                                            crate::i18n::t("Loglar temizlendi ✓", "Logs cleared ✓").to_string(),
                                            Instant::now() + Duration::from_millis(2400),
                                        ));
                                    }
                                    SettingsClick::MoveTabLeft(slot) => {
                                        if slot > 0 && slot < NUM_TABS {
                                            s.config.tab_order.swap(slot, slot - 1);
                                            s.config.save();
                                        }
                                    }
                                    SettingsClick::MoveTabRight(slot) => {
                                        if slot + 1 < NUM_TABS {
                                            s.config.tab_order.swap(slot, slot + 1);
                                            s.config.save();
                                        }
                                    }
                                    SettingsClick::ToggleTabEnabled(tab_id) => {
                                        let idx = tab_id as usize;
                                        if idx < NUM_TABS {
                                            let enabled_count =
                                                s.config.tab_enabled.iter().filter(|&&b| b).count();
                                            if !s.config.tab_enabled[idx] || enabled_count > 1 {
                                                s.config.tab_enabled[idx] = !s.config.tab_enabled[idx];
                                                if !is_tab_enabled(&s.config, s.prev_tab) {
                                                    s.prev_tab = first_enabled_tab(&s.config);
                                                    if let Some(id) = tab_to_id(s.prev_tab) {
                                                        s.config.last_tab = id as u8;
                                                    }
                                                }
                                                s.config.save();
                                            }
                                        }
                                    }
                                    SettingsClick::ResetTabOrder => {
                                        s.config.tab_order = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
                                        s.config.tab_enabled = [true; NUM_TABS];
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleFullscreenHide => {
                                        s.config.auto_hide_fullscreen = !s.config.auto_hide_fullscreen;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleHud => {
                                        s.config.hud_enabled = !s.config.hud_enabled;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleHudGlow => {
                                        s.config.hud_glow = !s.config.hud_glow;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleHudLockKeys => {
                                        s.config.hud_lock_keys = !s.config.hud_lock_keys;
                                        s.hud.sync_config_flags(
                                            s.config.dnd_mode,
                                            s.config.hud_lock_keys,
                                            s.config.usb_popup_enabled,
                                        );
                                        s.config.save();
                                    }
                                    SettingsClick::TogglePrivacyDots => {
                                        s.config.privacy_dots = !s.config.privacy_dots;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleStreamerMode => {
                                        s.config.streamer_mode = !s.config.streamer_mode;
                                        apply_streamer_mode(hwnd, s.config.streamer_mode);
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleGamingMode => {
                                        s.config.gaming_mode = !s.config.gaming_mode;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleDndMode => {
                                        s.config.dnd_mode = !s.config.dnd_mode;
                                        s.hud.sync_config_flags(
                                            s.config.dnd_mode,
                                            s.config.hud_lock_keys,
                                            s.config.usb_popup_enabled,
                                        );
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleAutostart => {
                                        s.config.start_with_windows = !s.config.start_with_windows;
                                        set_autostart(s.config.start_with_windows);
                                        s.config.save();
                                    }
                                    SettingsClick::CycleLanguage => {
                                        s.config.cycle_language();
                                    }
                                    SettingsClick::ToggleOpenTrigger => {
                                        s.config.open_trigger = if s.config.open_trigger == 0 { 1 } else { 0 };
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleVaultMenuStyle => {
                                        s.config.vault_menu_style = if s.config.vault_menu_style == 0 { 1 } else { 0 };
                                        s.config.save();
                                    }
                                    SettingsClick::CheckUpdate => {
                                        s.updater.check_now();
                                        s.renderer.update_status = s.updater.status();
                                    }
                                    SettingsClick::InstallUpdate => {
                                        s.updater.download_and_install();
                                        s.renderer.update_status = s.updater.status();
                                        s.hud.push_toast(
                                            String::from(crate::i18n::t("Güncelleme İndiriliyor...", "Downloading Update...")),
                                            String::from(crate::i18n::t("SHA-256 doğrulaması ile kurulacak", "Verifying SHA-256 & restarting")),
                                        );
                                    }
                                    SettingsClick::ScrollSidebarDown => {
                                        s.renderer.settings_sidebar_scroll =
                                            (s.renderer.settings_sidebar_scroll + 56.0).min(1000.0);
                                    }
                                    SettingsClick::ScrollSidebarUp => {
                                        s.renderer.settings_sidebar_scroll = 0.0;
                                    }
                                    SettingsClick::CycleHoverDelay => {
                                        s.config.cycle_hover_delay();
                                    }
                                    SettingsClick::CycleCompactScroll => {
                                        s.config.cycle_compact_scroll();
                                    }
                                    SettingsClick::CycleMusicPlayer => {
                                        s.config.cycle_music_player();
                                    }
                                    SettingsClick::ToggleSneakPeek => {
                                        s.config.sneak_peek = !s.config.sneak_peek;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleVinylArt => {
                                        s.config.vinyl_art = !s.config.vinyl_art;
                                        s.config.save();
                                    }
                                    SettingsClick::SetLyricsAnim(style) => {
                                        s.config.lyrics_anim_style = style.min(5);
                                        s.config.save();
                                        s.renderer.trigger_lyrics_anim_preview();
                                    }
                                    SettingsClick::ResetLyricsAnimSpeed => {
                                        let slot = (s.config.lyrics_anim_style as usize).min(5);
                                        s.config.lyrics_anim_speeds[slot] = 100;
                                        s.config.save();
                                        s.renderer.trigger_lyrics_anim_preview();
                                    }
                                    SettingsClick::ReplayLyricsPreview => {
                                        s.renderer.trigger_lyrics_anim_preview();
                                    }
                                    SettingsClick::CycleIdleEyes => {
                                        s.config.cycle_idle_eyes_secs();
                                    }
                                    SettingsClick::SetEyeStyle(style) => {
                                        s.config.eye_style = style.to_string();
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleEyeFollowMouse => {
                                        s.config.eye_follow_mouse = !s.config.eye_follow_mouse;
                                        s.config.save();
                                    }
                                    SettingsClick::ToggleEyeNotifReact => {
                                        s.config.eye_notif_react = !s.config.eye_notif_react;
                                        s.config.save();
                                    }
                                    SettingsClick::CycleHotkey => {
                                        s.config.cycle_hotkey_mode();
                                        register_toggle_hotkey(hwnd, &s.config.hotkey_mode);
                                    }
                                    SettingsClick::ExportBackup => {
                                        let msg = if s.config.export_backup_to_desktop().is_some() {
                                            crate::i18n::t("Masaüstüne yedeklendi ✓", "Backed up to Desktop ✓")
                                        } else {
                                            crate::i18n::t("Yedekleme başarısız", "Backup failed")
                                        };
                                        s.renderer.settings_feedback = Some((
                                            msg.to_string(),
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                    SettingsClick::ImportBackup => {
                                        let ok = s.config.import_backup_from_desktop();
                                        if ok {
                                            s.hud.sync_config_flags(
                                                s.config.dnd_mode,
                                                s.config.hud_lock_keys,
                                                s.config.usb_popup_enabled,
                                            );
                                            apply_streamer_mode(hwnd, s.config.streamer_mode);
                                            register_toggle_hotkey(hwnd, &s.config.hotkey_mode);
                                            set_autostart(s.config.start_with_windows);
                                            s.renderer.sync_geometry_config(&s.config);
                                        }
                                        s.renderer.settings_feedback = Some((
                                            if ok {
                                                crate::i18n::t("Yedek yüklendi ✓", "Backup restored ✓").to_string()
                                            } else {
                                                crate::i18n::t("Masaüstünde yedek bulunamadı", "No backup found on Desktop").to_string()
                                            },
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                    SettingsClick::OpenLiveLog => logger::open_live_log_window(),
                                    SettingsClick::OpenLogDir => logger::open_log_folder(),
                                    SettingsClick::ResetAll => {
                                        s.config.reset_all();
                                        s.hud.sync_config_flags(
                                            s.config.dnd_mode,
                                            s.config.hud_lock_keys,
                                            s.config.usb_popup_enabled,
                                        );
                                        apply_streamer_mode(hwnd, s.config.streamer_mode);
                                        register_toggle_hotkey(hwnd, &s.config.hotkey_mode);
                                        set_autostart(s.config.start_with_windows);
                                        s.renderer.sync_geometry_config(&s.config);
                                        s.renderer.settings_feedback = Some((
                                            crate::i18n::t("Tüm ayarlar varsayılana sıfırlandı ✓", "All settings reset to default ✓").to_string(),
                                            Instant::now() + Duration::from_millis(2600),
                                        ));
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Console {
                            if let Some(click) = s.renderer.hit_test_console_click(x, y) {
                                match click {
                                    ConsoleClick::SelectEngine(eng) => {
                                        s.renderer.console.engine = eng;
                                    }
                                    ConsoleClick::RunSnippet(idx) => {
                                        if let Some(sn) = s.config.console_snippets.get(idx).cloned() {
                                            s.renderer.console.run_snippet(&sn.engine, &sn.code);
                                        }
                                    }
                                    ConsoleClick::SaveCurrentSnippet => {
                                        let code = s.renderer.console.input.trim().to_string();
                                        if !code.is_empty() {
                                            let lbl: String = code.chars().take(12).collect();
                                            if s.config.console_snippets.len() >= 8 {
                                                s.config.console_snippets.remove(0);
                                            }
                                            s.config.console_snippets.push(ConsoleSnippet {
                                                label: lbl,
                                                engine: s.renderer.console.engine.as_key().to_string(),
                                                code,
                                            });
                                            s.config.save();
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("Komut Sabitlendi ✓", "Command Pinned ✓")),
                                                String::from(crate::i18n::t("Üst satırdan tek tıkla çalıştırabilirsin", "Run it anytime with one click above")),
                                            );
                                        }
                                    }
                                    ConsoleClick::FocusInput => {
                                        s.renderer.console.focused = true;
                                        s.pinned_expanded = true;
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                                    }
                                    ConsoleClick::RunOrStop => {
                                        if s.renderer.console.is_running() {
                                            s.renderer.console.stop_running();
                                        } else {
                                            s.renderer.console.execute_current();
                                        }
                                    }
                                    ConsoleClick::CopyOutput => {
                                        let out = s.renderer.console.full_output_text();
                                        if !out.is_empty() && s.clipboard.set_plain_text(&out) {
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("Konsol Çıktısı Kopyalandı ✓", "Console Output Copied ✓")),
                                                String::from(crate::i18n::t("Panoya aktarıldı", "Copied to clipboard")),
                                            );
                                        }
                                    }
                                    ConsoleClick::ClearOutput => {
                                        s.renderer.console.clear_output();
                                    }
                                    ConsoleClick::OpenExternalTerminal => {
                                        s.renderer.console.open_in_external_terminal();
                                    }
                                }
                            } else {
                                s.renderer.console.focused = false;
                            }
                        } else if s.active_tab == IslandTab::Audio {
                            if let Some(dev_id) = s.renderer.hit_test_output_picker(x, y) {
                                s.hud.select_output_device(dev_id);
                                s.renderer.output_picker_open = false;
                            } else if s.renderer.hit_test_master_mute(x, y) {
                                s.hud.toggle_master_mute();
                            } else if s.renderer.hit_test_mic_mute(x, y) {
                                s.hud.toggle_mic_mute();
                            } else if s.renderer.hit_test_output_device(x, y) {
                                let (devs, _) = s.hud.output_devices();
                                if devs.len() >= 2 {
                                    s.renderer.output_picker_open = !s.renderer.output_picker_open;
                                }
                            } else if let Some(pid) = s.renderer.hit_test_app_mixer_mute(x, y) {
                                s.hud.toggle_app_mute(pid);
                            } else if let Some(pct) = s.renderer.hit_test_vol_preset(x, y) {
                                if pct == 0 {
                                    s.hud.toggle_master_mute();
                                } else {
                                    s.hud.set_master_volume(pct);
                                }
                            } else if let Some(preset) = s.renderer.hit_test_eq_preset(x, y) {
                                s.renderer.eq.apply_preset(preset);
                            } else if let Some((band, db)) = s.renderer.hit_test_eq_band(x, y) {
                                s.renderer.eq.set_band_db(band, db);
                            }
                        } else if s.active_tab == IslandTab::Clipboard {
                            if let Some(act) = s.renderer.hit_test_clip_action(x, y) {
                                match act {
                                    ClipClick::Copy(idx) => {
                                        s.renderer.clip_search_focused = false;
                                        s.clipboard.copy_back(idx);
                                        if let Some(target) = s.last_external_hwnd {
                                            s.pinned_expanded = false;
                                            s.hovered = false;
                                            auto_paste_to_window(target);
                                        }
                                    }
                                    ClipClick::Pin(idx) => {
                                        s.clipboard.toggle_pin(idx);
                                    }
                                    ClipClick::Delete(idx) => {
                                        s.clipboard.remove(idx);
                                    }
                                    ClipClick::Clear => {
                                        s.clipboard.clear_unpinned();
                                    }
                                    ClipClick::FocusSearch => {
                                        s.renderer.clip_search_focused = true;
                                        s.pinned_expanded = true;
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                                    }
                                    ClipClick::ClearSearch => {
                                        s.renderer.clip_search_query.clear();
                                        s.clipboard.scroll_offset = 0;
                                    }
                                    ClipClick::QuickSnip => {
                                        s.renderer.clip_search_focused = false;
                                        snip::start_region_snip(hwnd);
                                    }
                                    ClipClick::QuickColorPick => {
                                        s.renderer.clip_search_focused = false;
                                        s.renderer.eyedropper_active = true;
                                        SetCapture(hwnd);
                                    }
                                }
                            } else {
                                s.renderer.clip_search_focused = false;
                            }
                        } else if s.active_tab == IslandTab::Clock {
                            // No-op click inside Clock page (keeps expanded)
                        } else if s.active_tab == IslandTab::Shelf {
                            if s.renderer.hit_test_shelf_snip(x, y) {
                                snip::start_region_snip(hwnd);
                            } else if s.renderer.hit_test_shelf_pick(x, y) {
                                s.renderer.eyedropper_active = true;
                                SetCapture(hwnd);
                            } else if let Some(kind) = s.renderer.hit_test_shelf_drop_action(x, y) {
                                let paths = s.shelf.paths_for_index(None);
                                match kind {
                                    drop_actions::DropActionKind::ToJpg => {
                                        let outs = drop_actions::convert_images(&paths, true);
                                        if let Some(first) = outs.first() {
                                            let fname = first
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("gorsel.jpg")
                                                .to_string();
                                            for p in outs {
                                                s.shelf.add_file_path(p);
                                            }
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("JPG'ye Dönüştürüldü ✓", "Converted to JPG ✓")),
                                                fname,
                                            );
                                        }
                                    }
                                    drop_actions::DropActionKind::ToPng => {
                                        let outs = drop_actions::convert_images(&paths, false);
                                        if let Some(first) = outs.first() {
                                            let fname = first
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("gorsel.png")
                                                .to_string();
                                            for p in outs {
                                                s.shelf.add_file_path(p);
                                            }
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("PNG'ye Dönüştürüldü ✓", "Converted to PNG ✓")),
                                                fname,
                                            );
                                        }
                                    }
                                    drop_actions::DropActionKind::ImagesToPdf => {
                                        if let Some(pdf) = drop_actions::images_to_pdf(&paths) {
                                            let fname = pdf
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("Belge.pdf")
                                                .to_string();
                                            s.shelf.add_file_path(pdf);
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("PDF Oluşturuldu ✓", "PDF Created ✓")),
                                                fname,
                                            );
                                        }
                                    }
                                    drop_actions::DropActionKind::MakeZip => {
                                        if let Some(zip) = drop_actions::make_zip_archive(&paths) {
                                            let fname = zip
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("Arsiv.zip")
                                                .to_string();
                                            s.shelf.add_file_path(zip);
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("ZIP Oluşturuldu ✓", "ZIP Created ✓")),
                                                fname,
                                            );
                                        }
                                    }
                                    drop_actions::DropActionKind::CopyBase64 => {
                                        if let Some(first) = paths.first() {
                                            if drop_actions::copy_file_base64(first) {
                                                let fname = first
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("Dosya")
                                                    .to_string();
                                                s.hud.push_toast(
                                                    String::from(crate::i18n::t("Base64 Kopyalandı ✓", "Base64 Copied ✓")),
                                                    fname,
                                                );
                                            }
                                        }
                                    }
                                    drop_actions::DropActionKind::CopyPath => {
                                        if drop_actions::copy_paths_to_clipboard(&paths) {
                                            s.hud.push_toast(
                                                String::from(crate::i18n::t("Dosya Yolu Kopyalandı ✓", "File Path Copied ✓")),
                                                format!("{} {}", paths.len(), crate::i18n::t("öğe panoda", "item(s) in clipboard")),
                                            );
                                        }
                                    }
                                }
                            } else if let Some(idx) = s.renderer.hit_test_shelf_remove(x, y) {
                                s.shelf.remove_item(idx);
                            } else if s.renderer.hit_test_shelf_clear(x, y) {
                                s.shelf.clear();
                            }
                        } else if s.active_tab == IslandTab::Notifications {
                            if let Some(click) = s.renderer.hit_test_notif_page(x, y) {
                                match click {
                                    NotifClick::FocusSearch => {
                                        s.renderer.notif_search_focused = true;
                                        s.pinned_expanded = true;
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                                    }
                                    NotifClick::ClearSearch => {
                                        s.renderer.notif_search_query.clear();
                                        s.renderer.notif_scroll_offset = 0;
                                    }
                                    NotifClick::ClearAll => {
                                        s.hud.clear_notifications();
                                        s.renderer.notif_scroll_offset = 0;
                                    }
                                    NotifClick::Delete(id) => {
                                        s.hud.remove_notification(id);
                                    }
                                    NotifClick::OpenApp(app) => {
                                        s.renderer.notif_search_focused = false;
                                        open_notification_app(&app);
                                    }
                                }
                            } else {
                                s.renderer.notif_search_focused = false;
                            }
                        } else if s.active_tab == IslandTab::Power {
                            if let Some(action) = s.renderer.hit_test_power_action(x, y) {
                                if let Some(confirmed) = s.renderer.handle_power_click(action) {
                                    execute_power_action(confirmed, s);
                                }
                            }
                        } else if s.active_tab == IslandTab::Vault {
                            if let Some(ctx_idx) = s.renderer.vault_ctx_index {
                                if let Some(cmd) = s.renderer.hit_test_vault_ctx_action(x, y) {
                                    let kind = s.shelf.vault_item_kind(ctx_idx);
                                    s.renderer.vault_ctx_index = None;
                                    if let Some(kind) = kind {
                                        match (kind, cmd) {
                                            (shelf::VaultItemKind::App, 1) => s.shelf.launch_vault_item_admin(ctx_idx),
                                            (shelf::VaultItemKind::App, 2) => s.shelf.open_vault_item_location(ctx_idx),
                                            (shelf::VaultItemKind::Folder, 1) => s.shelf.launch_vault_item(ctx_idx),
                                            (shelf::VaultItemKind::Folder, 2) => s.shelf.open_vault_item_location(ctx_idx),
                                            (shelf::VaultItemKind::Url, 1) => s.shelf.launch_vault_item(ctx_idx),
                                            (shelf::VaultItemKind::Url, 2) => {
                                                if let Some(url) = s.shelf.vault_item_path_str(ctx_idx) {
                                                    s.clipboard.set_plain_text(&url);
                                                    s.hud.push_toast(
                                                        String::from(crate::i18n::t("Bağlantı Kopyalandı ✓", "URL Copied ✓")),
                                                        url,
                                                    );
                                                }
                                            }
                                            (_, 3) => s.shelf.remove_vault_item(ctx_idx),
                                            _ => {}
                                        }
                                    }
                                } else if !s.renderer.hit_test_vault_ctx_card(x, y) {
                                    s.renderer.vault_ctx_index = None;
                                }
                            } else if s.renderer.hit_test_vault_url_save(x, y) {
                                let raw = s.renderer.vault_url_query.clone();
                                if let Some(name) = s.shelf.add_vault_url(&raw) {
                                    s.renderer.vault_url_input_active = false;
                                    s.renderer.vault_url_query.clear();
                                    s.hud.push_toast(
                                        String::from(crate::i18n::t("Web Bağlantısı Eklendi ✓", "Web Link Pinned ✓")),
                                        name,
                                    );
                                }
                            } else if s.renderer.hit_test_vault_url_box(x, y) {
                                s.pinned_expanded = true;
                                let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                            } else if s.renderer.hit_test_vault_add_url(x, y) {
                                // Smart 1-click: if clipboard already has a valid URL, pin it immediately!
                                let clip_url = s
                                    .clipboard
                                    .get_plain_text()
                                    .and_then(|t| shelf::normalize_web_url(&t));
                                if let Some(url) = clip_url {
                                    if let Some(name) = s.shelf.add_vault_url(&url) {
                                        s.hud.push_toast(
                                            String::from(crate::i18n::t("Web Bağlantısı Eklendi ✓", "Web Link Pinned ✓")),
                                            name,
                                        );
                                    }
                                } else {
                                    s.renderer.vault_url_input_active = true;
                                    s.renderer.vault_url_query.clear();
                                    s.pinned_expanded = true;
                                    let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                                }
                            } else if let Some(idx) = s.renderer.hit_test_vault_remove(x, y) {
                                s.shelf.remove_vault_item(idx);
                            } else if s.renderer.hit_test_vault_clear(x, y) {
                                s.shelf.clear_vault();
                            } else if let Some(idx) = s.renderer.hit_test_vault_launch(x, y) {
                                s.renderer.vault_url_input_active = false;
                                s.shelf.launch_vault_item(idx);
                            } else {
                                s.renderer.vault_url_input_active = false;
                            }
                        } else if s.active_tab == IslandTab::System {
                            if let Some(click) = s.renderer.hit_test_system_click(x, y) {
                                use windows::Win32::UI::Shell::ShellExecuteW;
                                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
                                match click {
                                    SystemClick::OpenPowerSettings => {
                                        ShellExecuteW(None, w!("open"), w!("control.exe"), w!("powercfg.cpl"), None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenBatterySettings => {
                                        ShellExecuteW(None, w!("open"), w!("ms-settings:powersleep"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenGraphicsSettings => {
                                        ShellExecuteW(None, w!("open"), w!("ms-settings:display-advancedgraphics"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenNetworkSettings => {
                                        ShellExecuteW(None, w!("open"), w!("ms-settings:network"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenResourceMonitor => {
                                        ShellExecuteW(None, w!("open"), w!("resmon.exe"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenThisPc => {
                                        ShellExecuteW(None, w!("open"), w!("shell:MyComputerFolder"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenDeviceManager => {
                                        ShellExecuteW(None, w!("open"), w!("devmgmt.msc"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenTaskManager => {
                                        ShellExecuteW(None, w!("open"), w!("taskmgr.exe"), None, None, SW_SHOWNORMAL);
                                    }
                                    SystemClick::OpenOemHub => {
                                        s.renderer.launch_oem_hub();
                                    }
                                    SystemClick::CleanTemp => {
                                        s.renderer.clean_temp_async();
                                    }
                                    SystemClick::TrimRam => {
                                        s.renderer.trim_ram_async();
                                    }
                                    SystemClick::LockScreen => {
                                        sysmon::lock_workstation();
                                    }
                                    SystemClick::SetPowerMode(mode) => {
                                        s.renderer.set_power_mode(mode);
                                    }
                                    SystemClick::ToggleWifi => {
                                        s.hud.toggle_wifi();
                                    }
                                    SystemClick::ToggleBluetooth => {
                                        s.hud.toggle_bluetooth();
                                    }
                                    SystemClick::ToggleAirplane => {
                                        s.hud.toggle_airplane();
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Performance {
                            if let Some(click) = s.renderer.hit_test_perf_click(x, y) {
                                match click {
                                    PerfClick::SetPowerMode(mode) => {
                                        s.renderer.set_power_mode(mode);
                                    }
                                    PerfClick::SetCoolingPolicy(active) => {
                                        s.renderer.set_cooling_policy_async(active);
                                    }
                                    PerfClick::SetCpuMaxPct(pct) => {
                                        s.renderer.set_cpu_max_pct_async(pct);
                                    }
                                    PerfClick::ToggleAutoEcoBattery => {
                                        s.config.auto_eco_on_battery = !s.config.auto_eco_on_battery;
                                        s.config.save();
                                        if s.config.auto_eco_on_battery && vsync::is_on_battery() {
                                            s.renderer.set_power_mode(sysmon::PowerMode::Efficiency);
                                        }
                                    }
                                    PerfClick::RunGameBoost => {
                                        s.renderer.run_game_boost_async();
                                    }
                                    PerfClick::OpenOemHub => {
                                        s.renderer.launch_oem_hub();
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Media
                            && s.renderer.hit_test_lyrics_cc(x, y).is_some()
                        {
                            let btn = s.renderer.hit_test_lyrics_cc(x, y).unwrap_or(0);
                            if btn == 1 {
                                toggle_lyrics_panel(s);
                            } else if btn == 2 {
                                toggle_live_captions(s);
                            }
                        } else if s.active_tab == IslandTab::Media
                            && s.renderer.hit_test_lyrics_offset(x, y).is_some()
                        {
                            if let Some(delta) = s.renderer.hit_test_lyrics_offset(x, y) {
                                s.renderer.lyrics_offset_ms = s.lyrics.adjust_offset_ms(delta);
                            }
                        } else if s.active_tab == IslandTab::Media
                            && s.renderer.hit_test_lyric_seek(x, y).is_some()
                        {
                            if let Some(ms) = s.renderer.hit_test_lyric_seek(x, y) {
                                s.media.send(MediaCommand {
                                    session_index: 0,
                                    action: MediaAction::SeekTo((ms as i64) * 10_000),
                                });
                            }
                        } else if s.renderer.hit_test_launch_spotify(x, y) {
                            s.config.launch_preferred_player();
                        } else if s.renderer.hit_test_swap(x, y) {
                            s.media.swap_sessions();
                        } else if let Some(idx) = s.renderer.hit_test_dismiss(x, y) {
                            s.media.dismiss_session(idx);
                        } else if let Some(cmd) = s.renderer.hit_test_button(x, y) {
                            s.media.send(cmd);
                        } else {
                            s.pinned_expanded = !s.pinned_expanded;
                            sync_tab_nav_hotkeys(hwnd, s.pinned_expanded, &mut s.nav_hotkeys_registered);
                        }
                        if was_dragging {
                            let r = s.renderer.pill_physical_rect();
                            s.hovered = x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
                        }
                        let media_state = s.media.snapshot();
                        let mode = compute_mode(s, &media_state);
                        s.renderer.set_target_mode(
                            mode,
                            media_state.sessions.len(),
                            s.active_tab,
                            media_state.any_playing(),
                        );
                        let _ = s.renderer.render(
                            &media_state,
                            &s.media,
                            &s.shelf,
                            &s.hud,
                            &mut s.clipboard,
                            &s.config,
                            mode,
                            s.active_tab,
                        );
                        wake_animation(s);
                    }
                }
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            if let Some((nx, ny)) = move_window_to {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            if should_exit {
                TrayIcon::request_exit(hwnd);
            }
            LRESULT(0)
        }
        WM_APP_VSYNC => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.vsync.mark_frame_consumed();
                        if s.hidden_by_fullscreen {
                            s.animating = false;
                            s.vsync.pause();
                            return;
                        }
                        let expanded = s.hovered || s.pinned_expanded;
                        let sysmon_open = expanded
                            && matches!(s.active_tab, IslandTab::System | IslandTab::Performance);
                        let audio_open = expanded && s.active_tab == IslandTab::Audio;
                        s.renderer.set_sysmon_active(sysmon_open);
                        s.hud.set_panel_hints(audio_open, sysmon_open);
                        let media_state = s.media.snapshot();
                        let mode = compute_mode(s, &media_state);
                        s.renderer.set_target_mode(
                            mode,
                            media_state.sessions.len(),
                            s.active_tab,
                            media_state.any_playing(),
                        );
                        let (springs_moving, playing_eq) = s.renderer.render(
                            &media_state,
                            &s.media,
                            &s.shelf,
                            &s.hud,
                            &mut s.clipboard,
                            &s.config,
                            mode,
                            s.active_tab,
                        );
                        let (present_ms, present_done) = s.renderer.last_present_timing();
                        s.vsync.observe_present_latency(present_ms, present_done);
                        let r = s.renderer.pill_physical_rect();
                        sync_window_region(hwnd, &mut s.last_rgn_rect, r);
                        if springs_moving || playing_eq {
                            let hz = s.vsync.current_hz();
                            let on_bat = s.vsync.on_battery_cached();
                            let playing_or_hud = media_state.any_playing()
                                || mode == IslandMode::Hud
                                || mode == IslandMode::TrackToast;
                            let cap = compute_effective_fps_cap(
                                hz,
                                s.config.frame_rate_mode,
                                s.config.battery_saver_60hz,
                                on_bat,
                                springs_moving,
                                playing_or_hud,
                            );
                            s.vsync.set_active(cap);
                        } else {
                            s.animating = false;
                            s.vsync.pause();
                            // Trim GPU scratch buffers & cold startup/idle pages when entering sleep
                            if s.last_mem_trim.elapsed() >= Duration::from_secs(20) {
                                s.last_mem_trim = Instant::now();
                                s.renderer.trim_gpu_memory();
                                trim_process_working_set();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_HOVER_DELAY {
                let _ = KillTimer(hwnd, TIMER_HOVER_DELAY);
                APP_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(s) = guard.as_mut() {
                            if s.hover_delay_pending {
                                s.hover_delay_pending = false;
                                if s.tracking_leave {
                                    s.hovered = true;
                                    wake_animation(s);
                                }
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_FULLSCREEN {
                let cur_min = GetLocalTime().wMinute;
                let mut follow_move: Option<(i32, i32)> = None;
                APP_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(s) = guard.as_mut() {
                            if s.last_clock_minute != cur_min {
                                s.last_clock_minute = cur_min;
                                wake_animation(s);
                            }
                            let cur_bat = s.vsync.on_battery_cached();
                            if cur_bat != s.last_on_battery {
                                s.last_on_battery = cur_bat;
                                if s.config.auto_eco_on_battery {
                                    if cur_bat {
                                        s.renderer.set_power_mode(sysmon::PowerMode::Efficiency);
                                        s.hud.push_toast(
                                            crate::i18n::t("Pilde Oto Eco", "Auto Battery Eco").to_string(),
                                            crate::i18n::t("Güç Verimliliği · 60 FPS", "Efficiency · 60 FPS").to_string(),
                                        );
                                    } else {
                                        s.renderer.set_power_mode(sysmon::PowerMode::Balanced);
                                        s.hud.push_toast(
                                            crate::i18n::t("Prize Takıldı", "Plugged In").to_string(),
                                            crate::i18n::t("Dengeli · Tam Hz", "Balanced · Native Hz").to_string(),
                                        );
                                    }
                                    wake_animation(s);
                                }
                            }
                            if s.config.follow_mouse_monitor && !s.hovered && !s.pinned_expanded {
                                if let Some(mi) = monitor_index_at_cursor() {
                                    if mi != s.config.monitor_index {
                                        s.config.monitor_index = mi;
                                        let (hmon, mr, dpi, hz) = target_monitor_info(mi);
                                        let win_x = compute_window_x(mr, dpi, s.config.x_offset);
                                        s.mon_rect = mr;
                                        s.win_origin = (win_x, mr.top);
                                        s.vsync.set_monitor(hmon, hz);
                                        s.renderer.set_refresh_hz(hz);
                                        follow_move = Some((win_x, mr.top));
                                    }
                                }
                            }
                        }
                    }
                });
                if let Some((nx, ny)) = follow_move {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                update_fullscreen_visibility(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        // Cancel Eyedropper or Vault context menu with ESC
                        if vk == 0x1B && s.renderer.vault_ctx_index.is_some() {
                            s.renderer.vault_ctx_index = None;
                            wake_animation(s);
                            return;
                        }
                        if vk == 0x1B && s.renderer.eyedropper_active {
                            s.renderer.eyedropper_active = false;
                            let _ = ReleaseCapture();
                            wake_animation(s);
                            return;
                        }
                        let ctrl = (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11)
                            & (0x8000u16 as i16))
                            != 0;
                        if s.active_tab == IslandTab::Console && s.renderer.console.focused {
                            match vk {
                                0x0D => {
                                    // Enter -> Execute
                                    s.renderer.console.execute_current();
                                    wake_animation(s);
                                }
                                0x26 => {
                                    // Up arrow -> History Up
                                    s.renderer.console.history_up();
                                    wake_animation(s);
                                }
                                0x28 => {
                                    // Down arrow -> History Down
                                    s.renderer.console.history_down();
                                    wake_animation(s);
                                }
                                0x1B => {
                                    // Escape -> Unfocus
                                    s.renderer.console.focused = false;
                                    wake_animation(s);
                                }
                                0x56 if ctrl => {
                                    // Ctrl+V -> Paste plain text
                                    if let Some(txt) = s.clipboard.get_plain_text() {
                                        let one_line = txt.replace(['\r', '\n'], " ");
                                        if s.renderer.console.input.chars().count()
                                            + one_line.chars().count()
                                            <= 240
                                        {
                                            s.renderer.console.input.push_str(&one_line);
                                            wake_animation(s);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        } else if s.active_tab == IslandTab::Settings
                            && s.renderer.builder_hex_focused
                        {
                            if vk == 0x0D {
                                if let Some(rgb) = parse_hex_rgb(&s.renderer.builder_hex_input) {
                                    s.renderer.set_builder_rgb(rgb);
                                }
                                s.renderer.builder_hex_focused = false;
                                wake_animation(s);
                            } else if vk == 0x1B {
                                s.renderer.builder_hex_focused = false;
                                wake_animation(s);
                            } else if vk == 0x56 && ctrl {
                                if let Some(txt) = s.clipboard.get_plain_text() {
                                    if let Some(rgb) = parse_hex_rgb(txt.trim()) {
                                        s.renderer.set_builder_rgb(rgb);
                                        wake_animation(s);
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Clipboard
                            && s.renderer.clip_search_focused
                        {
                            if vk == 0x1B {
                                s.renderer.clip_search_focused = false;
                                wake_animation(s);
                            } else if vk == 0x56 && ctrl {
                                if let Some(txt) = s.clipboard.get_plain_text() {
                                    let one_line = txt.replace(['\r', '\n'], " ");
                                    for ch in one_line.chars() {
                                        if s.renderer.clip_search_query.chars().count() < 48 {
                                            s.renderer.clip_search_query.push(ch);
                                        }
                                    }
                                    s.clipboard.scroll_offset = 0;
                                    wake_animation(s);
                                }
                            }
                        } else if s.active_tab == IslandTab::Vault
                            && s.renderer.vault_url_input_active
                        {
                            if vk == 0x0D {
                                let raw = s.renderer.vault_url_query.clone();
                                if let Some(name) = s.shelf.add_vault_url(&raw) {
                                    s.renderer.vault_url_input_active = false;
                                    s.renderer.vault_url_query.clear();
                                    s.hud.push_toast(
                                        String::from(crate::i18n::t("Web Bağlantısı Eklendi ✓", "Web Link Pinned ✓")),
                                        name,
                                    );
                                    wake_animation(s);
                                }
                            } else if vk == 0x1B {
                                s.renderer.vault_url_input_active = false;
                                s.renderer.vault_url_query.clear();
                                wake_animation(s);
                            } else if vk == 0x56 && ctrl {
                                if let Some(txt) = s.clipboard.get_plain_text() {
                                    let trimmed = txt.trim().replace(['\r', '\n'], "");
                                    for ch in trimmed.chars() {
                                        if s.renderer.vault_url_query.chars().count() < 160 {
                                            s.renderer.vault_url_query.push(ch);
                                        }
                                    }
                                    wake_animation(s);
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CHAR => {
            let code = wparam.0 as u32;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if s.active_tab == IslandTab::Console && s.renderer.console.focused {
                            if code == 8 {
                                s.renderer.console.input.pop();
                                wake_animation(s);
                            } else if code >= 32 {
                                if let Some(ch) = char::from_u32(code) {
                                    if s.renderer.console.input.chars().count() < 240 {
                                        s.renderer.console.input.push(ch);
                                        wake_animation(s);
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Settings
                            && s.renderer.builder_hex_focused
                        {
                            if code == 8 {
                                s.renderer.builder_hex_input.pop();
                                wake_animation(s);
                            } else if code >= 32 {
                                if let Some(ch) = char::from_u32(code) {
                                    if (ch == '#' || ch.is_ascii_hexdigit())
                                        && s.renderer.builder_hex_input.len() < 7
                                    {
                                        s.renderer
                                            .builder_hex_input
                                            .push(ch.to_ascii_uppercase());
                                        if let Some(rgb) =
                                            parse_hex_rgb(&s.renderer.builder_hex_input)
                                        {
                                            if s.renderer.builder_slot == 0 {
                                                s.renderer.builder_rgb1 = rgb;
                                            } else {
                                                s.renderer.builder_rgb2 = rgb;
                                            }
                                        }
                                        wake_animation(s);
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Notifications
                            && s.renderer.notif_search_focused
                        {
                            if code == 8 {
                                // Backspace
                                s.renderer.notif_search_query.pop();
                                s.renderer.notif_scroll_offset = 0;
                                wake_animation(s);
                            } else if code == 27 {
                                // Escape
                                s.renderer.notif_search_focused = false;
                                wake_animation(s);
                            } else if code >= 32 {
                                if let Some(ch) = char::from_u32(code) {
                                    if s.renderer.notif_search_query.chars().count() < 48 {
                                        s.renderer.notif_search_query.push(ch);
                                        s.renderer.notif_scroll_offset = 0;
                                        wake_animation(s);
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Clipboard
                            && s.renderer.clip_search_focused
                        {
                            if code == 8 {
                                s.renderer.clip_search_query.pop();
                                s.clipboard.scroll_offset = 0;
                                wake_animation(s);
                            } else if code == 27 {
                                s.renderer.clip_search_focused = false;
                                wake_animation(s);
                            } else if code >= 32 {
                                if let Some(ch) = char::from_u32(code) {
                                    if s.renderer.clip_search_query.chars().count() < 48 {
                                        s.renderer.clip_search_query.push(ch);
                                        s.clipboard.scroll_offset = 0;
                                        wake_animation(s);
                                    }
                                }
                            }
                        } else if s.active_tab == IslandTab::Vault
                            && s.renderer.vault_url_input_active
                        {
                            if code == 8 {
                                s.renderer.vault_url_query.pop();
                                wake_animation(s);
                            } else if code == 27 {
                                s.renderer.vault_url_input_active = false;
                                s.renderer.vault_url_query.clear();
                                wake_animation(s);
                            } else if code >= 32 {
                                if let Some(ch) = char::from_u32(code) {
                                    if s.renderer.vault_url_query.chars().count() < 160 {
                                        s.renderer.vault_url_query.push(ch);
                                        wake_animation(s);
                                    }
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_CONSOLE_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        snip::WM_APP_SNIP_DONE => {
            let captured = wparam.0 != 0;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if captured {
                            if let Some(path) = snip::take_last_snip_path() {
                                s.shelf.add_file_path(path);
                                s.hud.push_toast(
                                    String::from(crate::i18n::t("Ekran Görüntüsü Hazır ✓", "Screenshot Ready ✓")),
                                    String::from(crate::i18n::t("Panoda + Dosya Rafında", "In Clipboard + File Shelf")),
                                );
                            }
                        }
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut handled_vault = false;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if s.active_tab == IslandTab::Vault {
                            if let Some(idx) = s.renderer.hit_test_vault_launch(x, y) {
                                s.renderer.vault_ctx_index = if s.renderer.vault_ctx_index == Some(idx) {
                                    None
                                } else {
                                    Some(idx)
                                };
                                s.renderer.vault_url_input_active = false;
                                s.pinned_expanded = true;
                                wake_animation(s);
                                handled_vault = true;
                            } else if s.renderer.vault_ctx_index.is_some() {
                                s.renderer.vault_ctx_index = None;
                                wake_animation(s);
                                handled_vault = true;
                            }
                        } else if s.active_tab == IslandTab::System {
                            if let Some(SystemClick::CleanTemp) = s.renderer.hit_test_system_click(x, y) {
                                s.renderer.empty_recycle_bin_async();
                                wake_animation(s);
                                handled_vault = true;
                            }
                        }
                    }
                }
            });
            if handled_vault {
                return LRESULT(0);
            }

            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        let snap = s.media.snapshot();
                        if snap.has_session() {
                            let idx = snap
                                .sessions
                                .iter()
                                .position(|sess| sess.is_playing)
                                .unwrap_or(0);
                            s.media.send(MediaCommand {
                                session_index: idx,
                                action: MediaAction::TogglePlayPause,
                            });
                            wake_animation(s);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Quick Play/Pause toggle without needing to open the Media page
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        let snap = s.media.snapshot();
                        if snap.has_session() {
                            let idx = snap
                                .sessions
                                .iter()
                                .position(|sess| sess.is_playing)
                                .unwrap_or(0);
                            s.media.send(MediaCommand {
                                session_index: idx,
                                action: MediaAction::TogglePlayPause,
                            });
                            wake_animation(s);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            let mut need_show = false;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        match id {
                            HOTKEY_TOGGLE => {
                                let opening = !(s.pinned_expanded || s.hovered);
                                if opening {
                                    s.pinned_expanded = true;
                                    s.hovered = true;
                                    if s.hidden_by_fullscreen {
                                        s.hidden_by_fullscreen = false;
                                        s.fullscreen_peeking = true;
                                        need_show = true;
                                    }
                                    sync_tab_nav_hotkeys(
                                        hwnd,
                                        true,
                                        &mut s.nav_hotkeys_registered,
                                    );
                                } else {
                                    s.pinned_expanded = false;
                                    s.hovered = false;
                                    sync_tab_nav_hotkeys(
                                        hwnd,
                                        false,
                                        &mut s.nav_hotkeys_registered,
                                    );
                                }
                                wake_animation(s);
                            }
                            HOTKEY_PREV_TAB => {
                                cycle_enabled_tab(s, -1);
                                wake_animation(s);
                            }
                            HOTKEY_NEXT_TAB => {
                                cycle_enabled_tab(s, 1);
                                wake_animation(s);
                            }
                            HOTKEY_MIC_MUTE => {
                                s.hud.toggle_mic_mute();
                                wake_animation(s);
                            }
                            HOTKEY_LYRICS => {
                                toggle_lyrics_panel(s);
                                let on = s.renderer.lyrics_panel_open;
                                s.hud.push_toast(
                                    crate::i18n::t("Şarkı Sözleri", "Lyrics").to_string(),
                                    if on {
                                        crate::i18n::t("Açık (Ctrl+Shift+L)", "On (Ctrl+Shift+L)")
                                    } else {
                                        crate::i18n::t("Kapalı (Ctrl+Shift+L)", "Off (Ctrl+Shift+L)")
                                    }
                                    .to_string(),
                                );
                                wake_animation(s);
                            }
                            HOTKEY_CAPTIONS => {
                                let was_on = s.renderer.captions_enabled;
                                toggle_live_captions(s);
                                if s.renderer.captions_enabled != was_on {
                                    s.hud.push_toast(
                                        crate::i18n::t("Canlı Altyazı (CC)", "Live Captions (CC)")
                                            .to_string(),
                                        if s.renderer.captions_enabled {
                                            crate::i18n::t("Açık (Ctrl+Alt+C)", "On (Ctrl+Alt+C)")
                                        } else {
                                            crate::i18n::t("Kapalı (Ctrl+Alt+C)", "Off (Ctrl+Alt+C)")
                                        }
                                        .to_string(),
                                    );
                                }
                                wake_animation(s);
                            }
                            _ => {}
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_APP_MEDIA_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        let snap = s.media.snapshot();
                        if let Some(playing) = snap.sessions.iter().find(|sess| sess.is_playing) {
                            if !playing.title.is_empty() {
                                let key = format!("{}||{}", playing.title, playing.artist);
                                if s.last_track_key.as_deref() != Some(key.as_str()) {
                                    let had_prev = s.last_track_key.is_some();
                                    s.last_track_key = Some(key);
                                    if had_prev
                                        && s.config.sneak_peek
                                        && !s.hovered
                                        && !s.pinned_expanded
                                    {
                                        s.track_toast_until =
                                            Some(Instant::now() + Duration::from_millis(2800));
                                    }
                                }
                            }
                        }
                        if let Some(primary) = snap
                            .sessions
                            .iter()
                            .find(|sess| sess.is_playing)
                            .or_else(|| snap.sessions.first())
                        {
                            if s.renderer.lyrics_panel_open {
                                s.lyrics.request_track(
                                    &primary.title,
                                    &primary.artist,
                                    (primary.end_ticks.max(0) / 10_000_000) as u64,
                                );
                                s.renderer.lyrics_data = s.lyrics.snapshot();
                                s.renderer.lyrics_offset_ms = s.lyrics.current_offset_ms();
                            }
                        }
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_LYRICS_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.renderer.lyrics_data = s.lyrics.snapshot();
                        s.renderer.lyrics_offset_ms = s.lyrics.current_offset_ms();
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_CAPTIONS_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.renderer.caption_text = s.captions.latest_text();
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WEATHER_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_UPDATE_AVAILABLE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        s.renderer.update_status = s.updater.status();
                        if let Some(info) = s.updater.latest_available() {
                            let msg = if i18n::is_en() {
                                format!("Update available: {}", info.version)
                            } else {
                                format!("Yeni sürüm mevcut: {}", info.version)
                            };
                            s.renderer.settings_feedback =
                                Some((msg, Instant::now() + Duration::from_secs(10)));
                            s.hud.push_toast(
                                String::from(i18n::t("AirNotch Güncellemesi ✨", "AirNotch Update ✨")),
                                if i18n::is_en() {
                                    format!("{} ready · 1-click update in Settings", info.version)
                                } else {
                                    format!("{} mevcut · Ayarlar'dan tek tıkla güncelle", info.version)
                                },
                            );
                        }
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_UPDATE_STATUS => {
            if wparam.0 == UPDATE_RESTART_WPARAM {
                TrayIcon::request_exit(hwnd);
                return LRESULT(0);
            }
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        let st = s.updater.status();
                        s.renderer.update_status = st.clone();
                        match st {
                            UpdateStatus::Available(info) => {
                                s.renderer.settings_feedback = Some((
                                    if i18n::is_en() {
                                        format!("Update ready: {} (click ↑ to install)", info.version)
                                    } else {
                                        format!("Güncelleme hazır: {} (kurmak için ↑ tıkla)", info.version)
                                    },
                                    Instant::now() + Duration::from_secs(8),
                                ));
                            }
                            UpdateStatus::UpToDate => {
                                s.renderer.settings_feedback = Some((
                                    String::from(i18n::t("AirNotch güncel ✓", "AirNotch is up to date ✓")),
                                    Instant::now() + Duration::from_secs(4),
                                ));
                            }
                            UpdateStatus::Failed(err) => {
                                s.renderer.settings_feedback = Some((
                                    format!("{}: {err}", i18n::t("Güncelleme hatası", "Update error")),
                                    Instant::now() + Duration::from_secs(6),
                                ));
                                s.hud.push_toast(
                                    String::from(i18n::t("Güncelleme Başarısız", "Update Failed")),
                                    err,
                                );
                            }
                            _ => {}
                        }
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_SYSMON_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if s.hidden_by_fullscreen {
                            return;
                        }
                        if (s.active_tab == IslandTab::System && (s.hovered || s.pinned_expanded))
                            || (!s.hovered
                                && !s.pinned_expanded
                                && (s.renderer.eyes.is_animating()
                                    || eyes::is_idle_ready(s.config.idle_eyes_secs)))
                        {
                            wake_animation(s);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            APP_STATE.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(s) = guard.as_ref() {
                        s.hud.notify_device_change();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if let Some((clip_id, tw, th)) = s.clipboard.on_clipboard_update() {
                            if s.config.hud_enabled {
                                s.hud.push_screenshot_hud(clip_id, tw, th);
                                wake_animation(s);
                            }
                        }
                        if s.active_tab == IslandTab::Clipboard {
                            wake_animation(s);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_HUD_UPDATE => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        wake_animation(s);
                    }
                }
            });
            update_fullscreen_visibility(hwnd);
            LRESULT(0)
        }
        WM_APP_SHELF_DRAG_ENTER => {
            let need_show = APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if s.active_tab != IslandTab::Vault {
                            s.active_tab = IslandTab::Shelf;
                        }
                        s.hovered = true;
                        let was_hidden = s.hidden_by_fullscreen;
                        s.hidden_by_fullscreen = false;
                        wake_animation(s);
                        return was_hidden;
                    }
                }
                false
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_APP_SHELF_DRAG_LEAVE | WM_APP_SHELF_UPDATED | WM_APP_VAULT_UPDATED => {
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        if msg == WM_APP_VAULT_UPDATED {
                            set_active_tab(s, IslandTab::Vault);
                        } else if msg == WM_APP_SHELF_UPDATED {
                            set_active_tab(s, IslandTab::Shelf);
                        }
                        wake_animation(s);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_FOREGROUND_CHANGED => {
            update_fullscreen_visibility(hwnd);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = (lparam.0 & 0xffff) as u32;
            if event == WM_RBUTTONUP {
                let menu_flags = APP_STATE.with(|cell| {
                    cell.try_borrow().ok().and_then(|guard| {
                        guard.as_ref().map(|s| {
                            (
                                s.config.auto_hide_fullscreen,
                                s.config.start_with_windows,
                                s.updater.latest_available().map(|u| u.version),
                            )
                        })
                    })
                });
                if let Some((auto_hide_fs, autostart, available_update)) = menu_flags {
                    // Called strictly outside APP_STATE borrow because TrackPopupMenu runs a nested message loop
                    TrayIcon::show_context_menu_for(
                        hwnd,
                        auto_hide_fs,
                        autostart,
                        available_update.as_deref(),
                    );
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xffff;
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(s) = guard.as_mut() {
                        match cmd {
                            CMD_TOGGLE_FULLSCREEN_HIDE => {
                                s.config.auto_hide_fullscreen = !s.config.auto_hide_fullscreen;
                                s.config.save();
                                logger::info(
                                    "config",
                                    format!("auto_hide_fullscreen={}", s.config.auto_hide_fullscreen),
                                );
                            }
                            CMD_TOGGLE_AUTOSTART => {
                                s.config.start_with_windows = !s.config.start_with_windows;
                                set_autostart(s.config.start_with_windows);
                                s.config.save();
                                logger::info(
                                    "config",
                                    format!("start_with_windows={}", s.config.start_with_windows),
                                );
                            }
                            CMD_OPEN_LIVE_LOG => logger::open_live_log_window(),
                            CMD_OPEN_LOG_DIR => logger::open_log_folder(),
                            CMD_CLEAR_LOG => logger::clear_log(),
                            CMD_OPEN_RELEASES => {
                                if s.updater.latest_available().is_some() {
                                    s.updater.download_and_install();
                                    s.renderer.update_status = s.updater.status();
                                    s.hud.push_toast(
                                        String::from(i18n::t("Güncelleme İndiriliyor...", "Downloading Update...")),
                                        String::from(i18n::t("SHA-256 doğrulaması ile kurulacak", "Verifying SHA-256 & restarting")),
                                    );
                                    wake_animation(s);
                                } else {
                                    updater::open_releases_page(None);
                                }
                            }
                            CMD_EXIT => {
                                logger::info("lifecycle", "Kullanıcı sistem tepsisinden çıkış istedi.");
                                TrayIcon::request_exit(hwnd);
                            }
                            _ => {}
                        }
                    }
                }
            });
            if cmd == CMD_TOGGLE_FULLSCREEN_HIDE {
                update_fullscreen_visibility(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            logger::info("lifecycle", "WM_DESTROY alındı, uygulama temizce kapanıyor.");
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_PREV_TAB);
            let _ = UnregisterHotKey(hwnd, HOTKEY_NEXT_TAB);
            let _ = UnregisterHotKey(hwnd, HOTKEY_MIC_MUTE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_LYRICS);
            let _ = UnregisterHotKey(hwnd, HOTKEY_CAPTIONS);
            let _ = KillTimer(hwnd, TIMER_FULLSCREEN);
            let _ = KillTimer(hwnd, TIMER_HOVER_DELAY);
            APP_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    *guard = None;
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn sync_window_region(hwnd: HWND, last: &mut RECT, target: RECT) {
    if *last == target {
        return;
    }
    *last = target;
    unsafe {
        let hrgn = CreateRectRgn(target.left, target.top, target.right, target.bottom);
        if !hrgn.is_invalid() {
            // Windows takes ownership of hrgn ONLY when SetWindowRgn succeeds (non-zero);
            // otherwise we must free hrgn to avoid a GDI handle leak.
            if SetWindowRgn(hwnd, hrgn, false) == 0 {
                let _ = DeleteObject(hrgn);
            }
        }
    }
}

fn id_to_tab(id: u8) -> IslandTab {
    match id {
        0 => IslandTab::Media,
        1 => IslandTab::Clock,
        2 => IslandTab::Audio,
        3 => IslandTab::Clipboard,
        4 => IslandTab::Shelf,
        5 => IslandTab::System,
        6 => IslandTab::Vault,
        7 => IslandTab::Power,
        8 => IslandTab::Notifications,
        9 => IslandTab::Console,
        10 => IslandTab::Performance,
        _ => IslandTab::Media,
    }
}

fn set_active_tab(s: &mut AppState, tab: IslandTab) {
    s.active_tab = tab;
    s.prev_tab = tab;
    if tab != IslandTab::Notifications {
        s.renderer.notif_search_focused = false;
    }
    if tab != IslandTab::Console {
        s.renderer.console.focused = false;
    }
    if tab != IslandTab::Settings {
        s.renderer.builder_hex_focused = false;
        s.renderer.color_builder_open = false;
    }
    s.shelf.set_vault_drop_mode(tab == IslandTab::Vault);
    if let Some(id) = tab_to_id(tab) {
        if s.config.last_tab != id as u8 {
            s.config.last_tab = id as u8;
            s.config.save();
        }
    }
}

fn tab_to_id(tab: IslandTab) -> Option<usize> {
    match tab {
        IslandTab::Media => Some(0),
        IslandTab::Clock => Some(1),
        IslandTab::Audio => Some(2),
        IslandTab::Clipboard => Some(3),
        IslandTab::Shelf => Some(4),
        IslandTab::System => Some(5),
        IslandTab::Vault => Some(6),
        IslandTab::Power => Some(7),
        IslandTab::Notifications => Some(8),
        IslandTab::Console => Some(9),
        IslandTab::Performance => Some(10),
        IslandTab::Settings => None,
    }
}

fn is_tab_enabled(cfg: &AppConfig, tab: IslandTab) -> bool {
    tab_to_id(tab)
        .map(|id| cfg.tab_enabled[id])
        .unwrap_or(true)
}

fn first_enabled_tab(cfg: &AppConfig) -> IslandTab {
    for &id in &cfg.tab_order {
        if cfg.tab_enabled.get(id as usize).copied().unwrap_or(false) {
            return id_to_tab(id);
        }
    }
    IslandTab::Media
}

fn toggle_lyrics_panel(s: &mut AppState) {
    s.renderer.lyrics_panel_open = !s.renderer.lyrics_panel_open;
    if s.renderer.lyrics_panel_open {
        let snap = s.media.snapshot();
        if let Some(s0) = snap
            .sessions
            .iter()
            .find(|sess| sess.is_playing)
            .or_else(|| snap.sessions.first())
        {
            s.lyrics.request_track(
                &s0.title,
                &s0.artist,
                (s0.end_ticks.max(0) / 10_000_000) as u64,
            );
        }
        s.renderer.lyrics_data = s.lyrics.snapshot();
        s.renderer.lyrics_offset_ms = s.lyrics.current_offset_ms();
    }
}

fn toggle_live_captions(s: &mut AppState) {
    let next = !s.captions.is_enabled();
    if s.captions.set_enabled(next) {
        s.renderer.captions_enabled = next;
        s.renderer.caption_text = s.captions.latest_text();
    } else {
        s.hud.push_toast(
            crate::i18n::t("Desteklenmiyor", "Unsupported").to_string(),
            crate::i18n::t(
                "Canlı Altyazı Windows 11 gerektirir",
                "Live Captions requires Windows 11",
            )
            .to_string(),
        );
    }
}

fn apply_visual_slider(cfg: &mut AppConfig, renderer: &mut IslandRenderer, idx: usize, pct: u8) {
    match idx {
        0 => cfg.frost_level = pct.min(100),
        1 => cfg.border_glow = pct.min(100),
        2 => cfg.ambient_glow = pct.min(100),
        3 => {
            renderer.builder_hue = (pct as f32 / 100.0) * 359.0;
            renderer.apply_builder_hsl();
        }
        4 => {
            renderer.builder_light = 0.15 + (pct as f32 / 100.0) * 0.70;
            renderer.apply_builder_hsl();
        }
        5 => {
            let off = ((pct as f32 / 100.0) * 200.0 - 100.0).round() as i16;
            cfg.x_offset = off.clamp(-100, 100);
            renderer.sync_geometry_config(cfg);
        }
        6 => {
            if cfg.lyrics_anim_style != 4 {
                let raw = (30.0 + (pct as f32 / 100.0) * 270.0).round() as u16;
                let snapped = (((raw + 2) / 5) * 5).clamp(30, 300);
                let slot = (cfg.lyrics_anim_style as usize).min(5);
                cfg.lyrics_anim_speeds[slot] = snapped;
                renderer.trigger_lyrics_anim_preview();
            }
        }
        _ => {}
    }
}

fn compute_window_x(mon_rect: RECT, dpi: f32, x_offset_pct: i16) -> i32 {
    let mon_w = mon_rect.right - mon_rect.left;
    let win_w = (CANVAS_LOGICAL_W * dpi).round() as i32;
    let center_x = mon_rect.left + (mon_w - win_w) / 2;
    // Allow sliding all the way from the monitor's left edge to right edge without clipping the expanded panel
    let max_shift = ((mon_w as f32 - 580.0 * dpi) * 0.5).max(0.0);
    let clamped = x_offset_pct.clamp(-100, 100) as f32 / 100.0;
    center_x + (clamped * max_shift).round() as i32
}

fn apply_streamer_mode(hwnd: HWND, enabled: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    unsafe {
        let flag = if enabled {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let _ = SetWindowDisplayAffinity(hwnd, flag);
    }
}

fn all_monitors_with_hz() -> Vec<(RECT, u32)> {
    let mut monitors: Vec<(HMONITOR, RECT)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_mon_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors
        .into_iter()
        .map(|(hmon, r)| (r, query_monitor_refresh_hz(hmon)))
        .collect()
}

fn monitor_index_at_cursor() -> Option<usize> {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
    }
    let rects = all_monitors_with_hz();
    rects.iter().position(|(r, _)| {
        pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
    })
}

fn sample_screen_pixel_rgb() -> Option<(u8, u8, u8)> {
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let cr = GetPixel(hdc, pt.x, pt.y).0;
        let _ = ReleaseDC(None, hdc);
        if cr == 0xFFFF_FFFF {
            return None;
        }
        Some((
            (cr & 0xFF) as u8,
            ((cr >> 8) & 0xFF) as u8,
            ((cr >> 16) & 0xFF) as u8,
        ))
    }
}

fn register_toggle_hotkey(hwnd: HWND, mode: &str) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE);
        match mode {
            "alt_space" => {
                if RegisterHotKey(
                    hwnd,
                    HOTKEY_TOGGLE,
                    MOD_ALT | MOD_NOREPEAT,
                    VK_SPACE.0 as u32,
                )
                .is_ok()
                {
                    logger::info("hotkey", "Global kısayol kaydedildi: Alt + Space");
                } else {
                    logger::warn(
                        "hotkey",
                        "Alt + Space başka bir uygulama tarafından kullanılıyor (örn. PowerToys). Ayarlar > Sistem'den Ctrl + Shift + D seçebilirsiniz.",
                    );
                }
            }
            "alt_shift_n" => {
                if RegisterHotKey(
                    hwnd,
                    HOTKEY_TOGGLE,
                    MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    0x4E, // 'N'
                )
                .is_ok()
                {
                    logger::info("hotkey", "Global kısayol kaydedildi: Alt + Shift + N");
                } else {
                    logger::warn("hotkey", "Alt + Shift + N kaydedilemedi.");
                }
            }
            "ctrl_shift_d" => {
                if RegisterHotKey(
                    hwnd,
                    HOTKEY_TOGGLE,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    0x44, // 'D'
                )
                .is_ok()
                {
                    logger::info("hotkey", "Global kısayol kaydedildi: Ctrl + Shift + D");
                } else {
                    logger::warn("hotkey", "Ctrl + Shift + D kaydedilemedi.");
                }
            }
            _ => {
                logger::info("hotkey", "Global kısayol devre dışı.");
            }
        }
    }
}

fn sync_tab_nav_hotkeys(hwnd: HWND, active: bool, registered: &mut bool) {
    if *registered == active {
        return;
    }
    unsafe {
        if active {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_PREV_TAB,
                MOD_ALT | MOD_NOREPEAT,
                VK_LEFT.0 as u32,
            );
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_NEXT_TAB,
                MOD_ALT | MOD_NOREPEAT,
                VK_RIGHT.0 as u32,
            );
            *registered = true;
        } else {
            let _ = UnregisterHotKey(hwnd, HOTKEY_PREV_TAB);
            let _ = UnregisterHotKey(hwnd, HOTKEY_NEXT_TAB);
            *registered = false;
        }
    }
}

fn cycle_enabled_tab(s: &mut AppState, step: isize) {
    let enabled: Vec<IslandTab> = s
        .config
        .tab_order
        .iter()
        .copied()
        .filter(|&id| s.config.tab_enabled.get(id as usize).copied().unwrap_or(false))
        .map(id_to_tab)
        .collect();
    if enabled.is_empty() {
        return;
    }
    let cur = if s.active_tab == IslandTab::Settings {
        s.prev_tab
    } else {
        s.active_tab
    };
    let pos = enabled.iter().position(|&t| t == cur).unwrap_or(0) as isize;
    let len = enabled.len() as isize;
    let next_idx = (pos + step).rem_euclid(len) as usize;
    set_active_tab(s, enabled[next_idx]);
}

fn compute_mode(s: &AppState, media: &media::MediaState) -> IslandMode {
    if s.hovered
        || s.pinned_expanded
        || s.dragging_seek.is_some()
        || s.dragging_volume.is_some()
        || s.dragging_app_vol.is_some()
        || s.dragging_master_vol
        || s.dragging_eq_band.is_some()
        || s.dragging_visual_slider.is_some()
        || s.dragging_tab_slot.is_some()
        || s.dragging_vault_slot.is_some()
        || s.shelf.is_drag_over()
    {
        IslandMode::Expanded
    } else if s.config.hud_enabled && s.hud.is_active() {
        IslandMode::Hud
    } else if media.any_playing()
        && s.track_toast_until.is_some_and(|until| Instant::now() < until)
    {
        IslandMode::TrackToast
    } else {
        IslandMode::Idle
    }
}

fn wake_animation(s: &mut AppState) {
    if s.hidden_by_fullscreen {
        s.animating = false;
        s.vsync.pause();
        return;
    }
    let media_state = s.media.snapshot();
    let mode = compute_mode(s, &media_state);
    s.renderer.set_target_mode(
        mode,
        media_state.sessions.len(),
        s.active_tab,
        media_state.any_playing(),
    );
    let hz = s.vsync.current_hz();
    let on_bat = s.vsync.on_battery_cached();
    let cap = compute_effective_fps_cap(
        hz,
        s.config.frame_rate_mode,
        s.config.battery_saver_60hz,
        on_bat,
        true,
        false,
    );
    s.animating = true;
    s.vsync.set_active(cap);
}

fn trim_process_working_set() {
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(hprocess: isize, min: usize, max: usize) -> i32;
    }
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn update_fullscreen_visibility(hwnd: HWND) {
    #[derive(Clone, Copy)]
    enum VisAction {
        None,
        Hide(&'static str),
        Show(&'static str),
    }

    let action = APP_STATE.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return VisAction::None;
        };
        let Some(s) = guard.as_mut() else {
            return VisAction::None;
        };

        let fs_state = fullscreen_state(hwnd);
        let in_true_game = fs_state == FullscreenState::TrueFullscreenOrGame;
        let hide_for_gaming = s.config.gaming_mode && in_true_game;
        let fs_active =
            hide_for_gaming || (s.config.auto_hide_fullscreen && fs_state != FullscreenState::None);

        let mut pt = POINT::default();
        let has_cursor = unsafe { GetCursorPos(&mut pt).is_ok() };
        let center_x = (s.mon_rect.left + s.mon_rect.right) / 2;
        let cursor_captured = in_true_game && is_cursor_captured_by_game();
        let at_top_center = !hide_for_gaming
            && !cursor_captured
            && has_cursor
            && pt.y >= s.mon_rect.top
            && pt.y <= s.mon_rect.top + 4
            && (pt.x - center_x).abs() <= 110;

        if !fs_active {
            s.fullscreen_peeking = false;
            s.hud_peeking = false;
            s.top_edge_since = None;
            if s.hidden_by_fullscreen {
                s.hidden_by_fullscreen = false;
                wake_animation(s);
                return VisAction::Show("Masaüstüne/küçük pencereye dönüldü");
            }
            return VisAction::None;
        }

        // Maximized / fullscreen window or game is active:
        let hud_now = !hide_for_gaming && s.config.hud_enabled && s.hud.is_active();
        if s.fullscreen_peeking {
            let pill = s.renderer.pill_physical_rect();
            let pad = 12;
            let in_pill = !hide_for_gaming
                && !cursor_captured
                && has_cursor
                && pt.x >= s.win_origin.0 + pill.left - pad
                && pt.x <= s.win_origin.0 + pill.right + pad
                && pt.y >= s.win_origin.1 + pill.top
                && pt.y <= s.win_origin.1 + pill.bottom + pad;

            let interacting = in_pill
                || at_top_center
                || s.pinned_expanded
                || s.dragging_seek.is_some()
                || s.dragging_volume.is_some();

            if !interacting {
                if s.hovered || s.pinned_expanded {
                    s.hovered = false;
                    s.pinned_expanded = false;
                    sync_tab_nav_hotkeys(hwnd, false, &mut s.nav_hotkeys_registered);
                    wake_animation(s);
                }
                if s.renderer.is_collapsed() && !hud_now {
                    s.fullscreen_peeking = false;
                    s.hud_peeking = false;
                    s.top_edge_since = None;
                    s.last_fs_hide = Instant::now();
                    s.hidden_by_fullscreen = true;
                    s.animating = false;
                    s.vsync.pause();
                    return VisAction::Hide("Üst orta kontrol bitti, tekrar gizleniyor");
                }
            }
        } else if at_top_center {
            // 220ms dwell + 500ms cooldown prevents rapid expand/collapse flickering in games
            if s.last_fs_hide.elapsed() >= Duration::from_millis(500) {
                let since = *s.top_edge_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(220) {
                    s.top_edge_since = None;
                    s.fullscreen_peeking = true;
                    s.hud_peeking = false;
                    s.hidden_by_fullscreen = false;
                    s.hovered = true;
                    wake_animation(s);
                    return VisAction::Show("Tam ekranda üst orta hover ile açıldı");
                }
            }
        } else {
            s.top_edge_since = None;
            if hud_now {
                if s.hidden_by_fullscreen {
                    s.hud_peeking = true;
                    s.hidden_by_fullscreen = false;
                    wake_animation(s);
                    return VisAction::Show("Sistem HUD bildirimi için geçici açıldı");
                }
            } else if s.hud_peeking {
                s.hud_peeking = false;
                s.last_fs_hide = Instant::now();
                s.hidden_by_fullscreen = true;
                s.animating = false;
                s.vsync.pause();
                return VisAction::Hide("Sistem HUD bitti, tekrar gizleniyor");
            } else if !s.hidden_by_fullscreen {
                s.hovered = false;
                s.pinned_expanded = false;
                s.last_fs_hide = Instant::now();
                s.hidden_by_fullscreen = true;
                s.animating = false;
                s.vsync.pause();
                return VisAction::Hide("Büyütülmüş/tam ekran pencere algılandı, gizleniyor");
            }
        }

        VisAction::None
    });

    // Execute Win32 visibility calls strictly OUTSIDE APP_STATE borrow to prevent RefCell re-entrancy panic!
    unsafe {
        match action {
            VisAction::None => {}
            VisAction::Hide(reason) => {
                logger::info("fullscreen", reason);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            VisAction::Show(reason) => {
                logger::info("fullscreen", reason);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

fn target_monitor_info(index: usize) -> (HMONITOR, RECT, f32, u32) {
    let mut monitors: Vec<(HMONITOR, RECT)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_mon_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }

    if let Some((hmon, rect)) = monitors.get(index).or_else(|| monitors.first()).copied() {
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        unsafe {
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        }
        let hz = query_monitor_refresh_hz(hmon);
        return (hmon, rect, (dpi_x as f32 / 96.0).max(1.0), hz);
    }

    (
        HMONITOR::default(),
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        1.0,
        60,
    )
}

unsafe extern "system" fn enum_mon_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<(HMONITOR, RECT)>);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut info).as_bool() {
        list.push((hmon, info.rcMonitor));
    }
    BOOL(1)
}

fn execute_power_action(action: PowerAction, s: &mut AppState) {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Power::{
        SetSuspendState, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
        ES_SYSTEM_REQUIRED,
    };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let shutdown_exe = winutil::system32_exe("shutdown.exe");
    logger::info("power", format!("Güç eylemi çalıştırılıyor: {:?}", action));
    match action {
        PowerAction::Shutdown => {
            let _ = std::process::Command::new(&shutdown_exe)
                .args(["/s", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        PowerAction::Restart => {
            let _ = std::process::Command::new(&shutdown_exe)
                .args(["/r", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        PowerAction::Sleep => {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                unsafe {
                    let _ = SetSuspendState(false, false, false);
                }
            });
        }
        PowerAction::ScreenOff => {
            // Delay 300ms so mouse-up does not immediately wake the display back up
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                unsafe {
                    let _ = PostMessageW(
                        HWND(0xFFFF as *mut _),
                        0x0112, // WM_SYSCOMMAND
                        WPARAM(0xF170), // SC_MONITORPOWER
                        LPARAM(2),      // Power off
                    );
                }
            });
        }
        PowerAction::Lock => {
            let _ = std::process::Command::new(winutil::system32_exe("rundll32.exe"))
                .args(["user32.dll,LockWorkStation"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        PowerAction::ToggleCaffeine => {
            s.renderer.caffeine_on = !s.renderer.caffeine_on;
            unsafe {
                if s.renderer.caffeine_on {
                    SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
                } else {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            }
            s.hud.push_toast(
                String::from(if s.renderer.caffeine_on {
                    crate::i18n::t("Uyanık Tut Açık ☕", "Keep Awake On ☕")
                } else {
                    crate::i18n::t("Uyanık Tut Kapalı", "Keep Awake Off")
                }),
                String::from(if s.renderer.caffeine_on {
                    crate::i18n::t("Ekran ve uyku modu engellendi", "Display and sleep prevented")
                } else {
                    crate::i18n::t("Normal güç ayarlarına dönüldü", "Returned to normal power settings")
                }),
            );
        }
        PowerAction::CycleShutdownTimer => {
            // Cycle: Off -> 30m -> 60m -> 120m -> Off
            let next_mins: Option<u64> = match s.renderer.shutdown_timer_end {
                None => Some(30),
                Some(end) => {
                    let rem = end.saturating_duration_since(Instant::now()).as_secs() / 60;
                    if rem <= 35 {
                        Some(60)
                    } else if rem <= 65 {
                        Some(120)
                    } else {
                        None
                    }
                }
            };
            // Always cancel any existing Windows shutdown timer first
            let _ = std::process::Command::new(&shutdown_exe)
                .arg("/a")
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            if let Some(mins) = next_mins {
                let secs = (mins * 60).to_string();
                let _ = std::process::Command::new(&shutdown_exe)
                    .args(["/s", "/t", &secs])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
                s.renderer.shutdown_timer_end = Some(Instant::now() + Duration::from_secs(mins * 60));
                let label = if mins >= 60 {
                    format!("{} {}", mins / 60, crate::i18n::t("saat", "hr"))
                } else {
                    format!("{mins} {}", crate::i18n::t("dakika", "min"))
                };
                s.hud.push_toast(
                    format!("{} · {label}", crate::i18n::t("Zamanlı Kapatma", "Shutdown Timer")),
                    String::from(crate::i18n::t(
                        "Süre dolunca bilgisayar kapanacak",
                        "PC will shut down when timer ends",
                    )),
                );
            } else {
                s.renderer.shutdown_timer_end = None;
                s.hud.push_toast(
                    String::from(crate::i18n::t(
                        "Zamanlı Kapatma İptal ✓",
                        "Shutdown Timer Cancelled ✓",
                    )),
                    String::from(crate::i18n::t(
                        "Otomatik kapatma kaldırıldı",
                        "Scheduled shutdown removed",
                    )),
                );
            }
        }
    }
}

fn open_notification_app(app_name: &str) {
    let uri = match app_name {
        "WhatsApp" => "whatsapp:",
        "Discord" => "discord:",
        "Telegram" => "tg:",
        "E-posta" => "ms-mail:",
        "Teams" => "msteams:",
        "Steam" => "steam://open/main",
        "Tarayıcı" => "https://",
        _ => "ms-actioncenter:",
    };
    let target = windows::core::HSTRING::from(uri);
    unsafe {
        let _ = windows::Win32::UI::Shell::ShellExecuteW(
            None,
            w!("open"),
            &target,
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

/// Restores focus to the previously active external window and dispatches Ctrl+V for instant paste.
fn auto_paste_to_window(target: HWND) {
    let raw = target.0 as usize;
    std::thread::spawn(move || {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
            VK_CONTROL,
        };
        use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};

        let hwnd = HWND(raw as *mut _);
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                return;
            }
            let _ = SetForegroundWindow(hwnd);
        }
        std::thread::sleep(Duration::from_millis(75));
        unsafe {
            let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: if up {
                            KEYEVENTF_KEYUP
                        } else {
                            Default::default()
                        },
                        ..Default::default()
                    },
                },
            };
            let inputs = [
                make_key(VK_CONTROL, false),
                make_key(VIRTUAL_KEY(0x56), false), // 'V'
                make_key(VIRTUAL_KEY(0x56), true),
                make_key(VK_CONTROL, true),
            ];
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    });
}
