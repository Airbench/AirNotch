use crate::audio_viz::AudioViz;
use crate::clipboard::{ClipContent, ClipboardHistory};

#[path = "renderer_pages.rs"]
mod renderer_pages;
use crate::config::{
    format_hex_rgb, hsl_to_rgb, parse_hex_rgb, windows_system_accent_rgb, AppConfig, NUM_TABS,
};
use crate::console::{ConsoleEngine, ConsoleRunner};
use crate::drop_actions::{self, DropActionKind};
use crate::eq::{eq_band_label, AudioEq, EqPreset};
use crate::eyes::{EyeContext, IdleEyes};
use crate::hud::{ActiveDownload, AppAudioSession, HudKind, MicState, PrivacyState, SystemHud};
use crate::icons;
use crate::media::{
    MediaAction, MediaCommand, MediaController, MediaState, RepeatMode, SessionInfo,
};
use crate::shelf::{FileShelf, ShelfItem};
use crate::sysmon::{format_rate, format_uptime_tr, PowerMode, SystemMonitor};
use crate::weather::WeatherService;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::time::Instant;
use windows::core::{w, Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1BitmapBrush, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP,
    D2D1_EXTEND_MODE_WRAP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIDevice1, IDXGIDevice3, IDXGIFactory2,
    IDXGIFactory6, IDXGISurface, IDXGISwapChain1, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_GPU_PREFERENCE_MINIMUM_POWER, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub const CANVAS_LOGICAL_W: f32 = 740.0;
pub const CANVAS_LOGICAL_H: f32 = 272.0;

/// Expanded notch outer corner radius (26 px) — concentric inner cards derive via `concentric_radius`.
pub(super) const NOTCH_EXPANDED_RADIUS: f32 = 26.0;

/// Apple Dark Vibrancy semantic palette tokens.
pub(super) const SEMANTIC_BLUE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 10.0 / 255.0,
    g: 132.0 / 255.0,
    b: 1.0,
    a: 1.0,
};
pub(super) const SEMANTIC_GREEN: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 48.0 / 255.0,
    g: 209.0 / 255.0,
    b: 88.0 / 255.0,
    a: 1.0,
};
pub(super) const SEMANTIC_ORANGE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 159.0 / 255.0,
    b: 10.0 / 255.0,
    a: 1.0,
};
pub(super) const SEMANTIC_RED: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 69.0 / 255.0,
    b: 58.0 / 255.0,
    a: 1.0,
};
pub(super) const SEMANTIC_PURPLE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 191.0 / 255.0,
    g: 90.0 / 255.0,
    b: 242.0 / 255.0,
    a: 1.0,
};
pub(super) const SEMANTIC_CYAN: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 100.0 / 255.0,
    g: 210.0 / 255.0,
    b: 1.0,
    a: 1.0,
};

/// Apple HIG concentric corner radius rule: `R_inner = max(4.0, R_outer - padding)`.
#[inline]
pub(super) fn concentric_radius(outer_r: f32, pad: f32) -> f32 {
    (outer_r - pad).max(4.0)
}

const DEFAULT_ACCENT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.11,
    g: 0.73,
    b: 0.33,
    a: 1.0,
};

const DEFAULT_SECONDARY: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.14,
    g: 0.76,
    b: 0.86,
    a: 1.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum IslandMode {
    Idle,
    Compact,
    TrackToast,
    Hud,
    Expanded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandTab {
    Media,
    Clock,
    Audio,
    Clipboard,
    Shelf,
    System,
    Vault,
    Power,
    Notifications,
    Console,
    Performance,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfClick {
    SetPowerMode(PowerMode),
    SetCoolingPolicy(bool),
    SetCpuMaxPct(u8),
    ToggleAutoEcoBattery,
    RunGameBoost,
    OpenOemHub,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifClick {
    FocusSearch,
    ClearSearch,
    ClearAll,
    OpenApp(String),
    Delete(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Shutdown,
    Restart,
    Sleep,
    ScreenOff,
    Lock,
    ToggleCaffeine,
    CycleShutdownTimer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleClick {
    SelectEngine(ConsoleEngine),
    RunSnippet(usize),
    SaveCurrentSnippet,
    FocusInput,
    RunOrStop,
    CopyOutput,
    ClearOutput,
    OpenExternalTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSubTab {
    General,
    Appearance,
    Display,
    PrivacyHud,
    EyesMedia,
    Tabs,
    Devices,
    Diagnostics,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsClick {
    SubTab(SettingsSubTab),
    ApplyVisualPreset(u8),
    SetAccentMode(&'static str),
    SelectSavedColor(usize),
    SetGradientMode(String),
    CycleGradientTarget,
    ToggleGradientAnimated,
    ToggleAudioReactiveBorder,
    ToggleFastAnimation,
    ResetVisuals,
    ToggleColorBuilder,
    BuilderSlot(u8),
    FocusBuilderHex,
    StartEyedropper,
    SaveBuilderAsColor,
    SaveBuilderAsGradient,
    SelectMonitor(usize),
    ToggleFollowMouseMonitor,
    SetNotchStyle(u8),
    SetScalePct(u8),
    ResetXOffset,
    SetFrameRateMode(u8),
    ToggleBatterySaver60Hz,
    SetDeviceFilter(u8),
    ToggleUsbPopup,
    ClearDeviceHistory,
    ExportDeviceHistory,
    SetLogFilter(u8),
    ToggleDebugHud,
    CopyBugReport,
    OpenGitHubIssue,
    ClearLogs,
    MoveTabLeft(usize),
    MoveTabRight(usize),
    ToggleTabEnabled(u8),
    ResetTabOrder,
    ToggleFullscreenHide,
    ToggleHud,
    ToggleHudGlow,
    ToggleHudLockKeys,
    TogglePrivacyDots,
    ToggleStreamerMode,
    ToggleGamingMode,
    ToggleDndMode,
    ToggleAutostart,
    CycleLanguage,
    ToggleOpenTrigger,
    ToggleVaultMenuStyle,
    CheckUpdate,
    InstallUpdate,
    ScrollSidebarDown,
    ScrollSidebarUp,
    CycleHoverDelay,
    CycleCompactScroll,
    CycleMusicPlayer,
    ToggleSneakPeek,
    ToggleVinylArt,
    SetLyricsAnim(u8),
    ResetLyricsAnimSpeed,
    ReplayLyricsPreview,
    CycleIdleEyes,
    SetEyeStyle(&'static str),
    ToggleEyeFollowMouse,
    ToggleEyeNotifReact,
    CycleHotkey,
    ExportBackup,
    ImportBackup,
    OpenLiveLog,
    OpenLogDir,
    ResetAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipClick {
    Copy(usize),
    Pin(usize),
    Delete(usize),
    Clear,
    FocusSearch,
    ClearSearch,
    QuickSnip,
    QuickColorPick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemClick {
    OpenPowerSettings,
    OpenBatterySettings,
    OpenGraphicsSettings,
    OpenNetworkSettings,
    OpenResourceMonitor,
    OpenThisPc,
    OpenDeviceManager,
    OpenTaskManager,
    OpenOemHub,
    CleanTemp,
    TrimRam,
    LockScreen,
    SetPowerMode(PowerMode),
    ToggleWifi,
    ToggleBluetooth,
    ToggleAirplane,
}

struct Spring {
    value: f32,
    target: f32,
    velocity: f32,
    stiffness: f32,
    damping: f32,
    snap_eps: f32,
    vel_eps: f32,
}

impl Spring {
    /// Geometry spring (width, height, radius): organic liquid bounce (`ζ ≈ 0.77`)
    fn geometry(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness: 245.0,
            damping: 24.0,
            snap_eps: 0.15,
            vel_eps: 0.5,
        }
    }

    /// Critically-damped morph spring (expand/opacity): zero flicker
    fn morph(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness: 130.0,
            damping: 23.0,
            snap_eps: 0.002,
            vel_eps: 0.05,
        }
    }

    /// Snappy micro-interaction spring (button scale, tab pill, gear rotation)
    fn snappy(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness: 440.0,
            damping: 42.0,
            snap_eps: 0.002,
            vel_eps: 0.05,
        }
    }

    fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    fn snap_to(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
    }

    /// Sub-stepped semi-implicit Euler spring integrator
    fn step(&mut self, dt: f32, speed_mult: f32) -> bool {
        let total_dt = dt.clamp(0.001, 0.05) * speed_mult;
        let substeps = ((total_dt / 0.004).ceil() as usize).clamp(1, 16);
        let sub_dt = total_dt / substeps as f32;
        for _ in 0..substeps {
            let accel = (self.value - self.target) * -self.stiffness - self.damping * self.velocity;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
        }
        let settled =
            (self.target - self.value).abs() < self.snap_eps && self.velocity.abs() < self.vel_eps;
        if settled {
            self.value = self.target;
            self.velocity = 0.0;
        }
        !settled
    }
}

#[derive(Default, Clone, Copy)]
struct SessionButtons {
    pane: D2D_RECT_F,
    art: D2D_RECT_F,
    shuffle: D2D_RECT_F,
    seek_back: D2D_RECT_F,
    prev: D2D_RECT_F,
    play: D2D_RECT_F,
    next: D2D_RECT_F,
    seek_fwd: D2D_RECT_F,
    repeat: D2D_RECT_F,
    has_spotify_extras: bool,
    dismiss: D2D_RECT_F,
    progress: D2D_RECT_F,
    volume: D2D_RECT_F,
}

pub struct IslandRenderer {
    hwnd: HWND,
    dpi_scale: f32,
    _d3d_device: ID3D11Device,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    d2d_ctx: ID2D1DeviceContext,
    d2d_factory: ID2D1Factory1,
    _dwrite_factory: IDWriteFactory,
    wic_factory: IWICImagingFactory,
    title_format: IDWriteTextFormat,
    artist_format: IDWriteTextFormat,
    glyph_format: IDWriteTextFormat,
    mono_format: IDWriteTextFormat,
    clock_big_format: IDWriteTextFormat,
    tabular_typography: Option<IDWriteTypography>,
    bg_brush: ID2D1SolidColorBrush,
    border_brush: ID2D1SolidColorBrush,
    divider_brush: ID2D1SolidColorBrush,
    text_brush: ID2D1SolidColorBrush,
    subtext_brush: ID2D1SolidColorBrush,
    tertiary_brush: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    eq_bar_brush: ID2D1SolidColorBrush,
    btn_bg_brush: ID2D1SolidColorBrush,
    btn_hover_brush: ID2D1SolidColorBrush,
    btn_active_brush: ID2D1SolidColorBrush,
    frost_noise_brush: Option<ID2D1BitmapBrush>,
    art_cache: HashMap<u64, ID2D1Bitmap1>,
    art_colors: HashMap<u64, (D2D1_COLOR_F, D2D1_COLOR_F)>,
    current_accent: D2D1_COLOR_F,
    current_secondary: D2D1_COLOR_F,
    backdrop_color: D2D1_COLOR_F,
    target_backdrop: D2D1_COLOR_F,
    last_backdrop_sample: Instant,
    shelf_icon_cache: HashMap<u64, ID2D1Bitmap1>,
    app_icon_cache: HashMap<String, ID2D1Bitmap1>,
    clip_thumb_cache: HashMap<u64, ID2D1Bitmap1>,
    text_cache: HashMap<String, (Vec<u16>, Vec<u16>)>,
    width_spring: Spring,
    height_spring: Spring,
    radius_spring: Spring,
    expand_spring: Spring,
    tab_pill_x: Spring,
    tab_pill_w: Spring,
    tab_pill_init: bool,
    gear_rot_spring: Spring,
    play_scale_springs: [Spring; 2],
    refresh_period: f32,
    cursor_down: bool,
    last_frame: Instant,
    session_btns: [SessionButtons; 2],
    swap_btn_rect: D2D_RECT_F,
    exit_btn_rect: D2D_RECT_F,
    settings_btn_rect: D2D_RECT_F,
    top_tab_slots: Vec<(usize, D2D_RECT_F, IslandTab)>,
    pub settings_subtab: SettingsSubTab,
    settings_subtab_rects: Vec<(D2D_RECT_F, SettingsSubTab)>,
    visual_slider_rects: [D2D_RECT_F; 7],
    settings_action_rects: Vec<(D2D_RECT_F, SettingsClick)>,
    pub settings_scroll_offset: f32,
    pub color_builder_open: bool,
    pub builder_slot: u8,
    pub builder_rgb1: (u8, u8, u8),
    pub builder_rgb2: (u8, u8, u8),
    pub builder_hue: f32,
    pub builder_light: f32,
    pub builder_hex_input: String,
    pub builder_hex_focused: bool,
    pub eyedropper_active: bool,
    pub monitors_cache: Vec<(RECT, u32)>,
    pub active_refresh_hz: u32,
    pub settings_feedback: Option<(String, Instant)>,
    win_accent_cache: ((u8, u8, u8), Instant),
    anim_start: Instant,
    scale_pct_cached: u8,
    last_notch_style: u8,
    last_x_offset: i16,
    hud_vol_bar_rect: D2D_RECT_F,
    console_action_rects: Vec<(D2D_RECT_F, ConsoleClick)>,
    master_vol_rect: D2D_RECT_F,
    master_mute_rect: D2D_RECT_F,
    mic_mute_rect: D2D_RECT_F,
    output_device_rect: D2D_RECT_F,
    pub output_picker_open: bool,
    output_picker_rects: Vec<(D2D_RECT_F, String)>,
    app_mixer_rects: Vec<(u32, D2D_RECT_F, D2D_RECT_F)>,
    hud_screenshot_save_rect: D2D_RECT_F,
    hud_screenshot_shelf_rect: D2D_RECT_F,
    hud_screenshot_clip_id: Option<u64>,
    hud_usb_eject_rect: D2D_RECT_F,
    hud_usb_eject_letter: Option<char>,
    hud_notif_app_rect: D2D_RECT_F,
    hud_notif_app_name: Option<String>,
    vol_preset_rects: [(D2D_RECT_F, u8); 5],
    eq_preset_rects: [(D2D_RECT_F, EqPreset); 4],
    eq_band_rects: [D2D_RECT_F; 5],
    pub eq: AudioEq,
    clip_row_rects: Vec<(usize, D2D_RECT_F, D2D_RECT_F, D2D_RECT_F)>,
    clip_clear_rect: D2D_RECT_F,
    pub clip_search_query: String,
    pub clip_search_focused: bool,
    clip_search_rect: D2D_RECT_F,
    clip_search_clear_rect: D2D_RECT_F,
    clip_snip_rect: D2D_RECT_F,
    clip_pick_rect: D2D_RECT_F,
    launch_spotify_rect: D2D_RECT_F,
    shelf_card_rects: Vec<(D2D_RECT_F, D2D_RECT_F)>,
    shelf_drop_action_rects: Vec<(D2D_RECT_F, DropActionKind)>,
    shelf_drag_all_rect: D2D_RECT_F,
    shelf_clear_rect: D2D_RECT_F,
    shelf_snip_rect: D2D_RECT_F,
    shelf_pick_rect: D2D_RECT_F,
    vault_card_rects: Vec<(D2D_RECT_F, D2D_RECT_F)>,
    vault_clear_rect: D2D_RECT_F,
    vault_add_url_rect: D2D_RECT_F,
    vault_url_box_rect: D2D_RECT_F,
    vault_url_save_rect: D2D_RECT_F,
    pub vault_url_input_active: bool,
    pub vault_url_query: String,
    pub vault_drag_index: Option<usize>,
    pub vault_ctx_index: Option<usize>,
    vault_ctx_action_rects: Vec<(D2D_RECT_F, u8)>,
    vault_ctx_card_rect: D2D_RECT_F,
    pub update_status: crate::updater::UpdateStatus,
    pub settings_sidebar_scroll: f32,
    settings_sidebar_max_scroll: f32,
    settings_sidebar_rect: D2D_RECT_F,
    pub device_history_filter: u8,
    pub device_history_scroll: f32,
    device_history_max_scroll: f32,
    pub diag_log_filter: u8,
    pub diag_log_scroll: f32,
    diag_log_max_scroll: f32,
    fps_frames: u32,
    fps_window_start: Instant,
    pub measured_fps: u32,
    debug_hud_active: bool,
    hud_bt_card_active: bool,
    sys_action_rects: Vec<(D2D_RECT_F, SystemClick)>,
    perf_action_rects: Vec<(D2D_RECT_F, PerfClick)>,
    pub lyrics_panel_open: bool,
    pub lyrics_data: crate::lyrics::LyricsData,
    pub lyrics_offset_ms: i64,
    pub captions_enabled: bool,
    pub caption_text: Option<String>,
    lyrics_toggle_rect: D2D_RECT_F,
    cc_toggle_rect: D2D_RECT_F,
    lyrics_offset_rects: [D2D_RECT_F; 3],
    lyric_line_rects: Vec<(D2D_RECT_F, u64)>,
    inline_sub_width: f32,
    sub_anim_text: String,
    sub_anim_prev: String,
    sub_anim_since: Instant,
    sub_marquee_active: bool,
    lyrics_karaoke_active: bool,
    lyrics_active_idx: Option<usize>,
    lyrics_anim_since: Instant,
    pub(super) preview_anim_since: Instant,
    pub(super) preview_anim_toggle: bool,
    last_present_ms: f32,
    last_present_done: Instant,
    last_expanded_w: f32,
    last_expanded_h: f32,
    cached_fill_geo: Option<([i32; 7], ID2D1PathGeometry)>,
    cached_border_geo: Option<([i32; 7], ID2D1PathGeometry)>,
    power_action_rects: Vec<(D2D_RECT_F, PowerAction)>,
    power_confirm: Option<(PowerAction, Instant)>,
    pub caffeine_on: bool,
    pub shutdown_timer_end: Option<Instant>,
    pub notif_search_query: String,
    pub notif_search_focused: bool,
    pub notif_scroll_offset: usize,
    notif_search_rect: D2D_RECT_F,
    notif_search_clear_rect: D2D_RECT_F,
    notif_clear_all_rect: D2D_RECT_F,
    notif_row_rects: Vec<(u64, String, D2D_RECT_F, D2D_RECT_F)>,
    active_btn_groups: usize,
    pub scrub_override: Option<(usize, i64)>,
    cursor_logical: Option<(f32, f32)>,
    audio_viz: AudioViz,
    weather: WeatherService,
    sysmon: SystemMonitor,
    pub console: ConsoleRunner,
    pub eyes: IdleEyes,
}

impl IslandRenderer {
    pub fn new(hwnd: HWND, dpi_scale: f32) -> Result<Self> {
        unsafe {
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory1()?;
            // Prefer a low-power GPU that actually drives a display output (sleeps dGPU on Optimus
            // laptops while avoiding offline 0-output iGPUs on MUX-switch laptops like OMEN 16).
            let primary_adapter: Option<IDXGIAdapter1> = (|| {
                if let Ok(factory6) = dxgi_factory.cast::<IDXGIFactory6>() {
                    let mut fallback: Option<IDXGIAdapter1> = None;
                    let mut idx = 0u32;
                    while let Ok(a) = factory6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                        idx,
                        DXGI_GPU_PREFERENCE_MINIMUM_POWER,
                    ) {
                        idx += 1;
                        let is_sw = a
                            .GetDesc1()
                            .map(|d| (d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0)
                            .unwrap_or(false);
                        if is_sw {
                            continue;
                        }
                        if a.EnumOutputs(0).is_ok() {
                            return Some(a);
                        }
                        if fallback.is_none() {
                            fallback = Some(a);
                        }
                    }
                    if fallback.is_some() {
                        return fallback;
                    }
                }
                dxgi_factory.EnumAdapters1(0).ok()
            })();
            let adapter_ref = primary_adapter.as_ref().and_then(|a| a.cast().ok());

            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut d3d_device = None;
            D3D11CreateDevice(
                adapter_ref.as_ref(),
                D3D_DRIVER_TYPE_UNKNOWN,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
            let d3d_device =
                d3d_device.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            if let Ok(dxgi_dev1) = dxgi_device.cast::<IDXGIDevice1>() {
                let _ = dxgi_dev1.SetMaximumFrameLatency(1);
            }

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            icons::init_round_stroke_style(&d2d_factory);
            let d2d_device: ID2D1Device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx: ID2D1DeviceContext =
                d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

            let px_w = (CANVAS_LOGICAL_W * dpi_scale).round() as u32;
            let px_h = (CANVAS_LOGICAL_H * dpi_scale).round() as u32;

            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: px_w,
                Height: px_h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: windows::Win32::Graphics::Dxgi::DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain =
                dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &swap_desc, None)?;

            let surface: IDXGISurface = swap_chain.GetBuffer(0)?;
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * dpi_scale,
                dpiY: 96.0 * dpi_scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bmp = d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))?;
            d2d_ctx.SetTarget(&target_bmp);
            d2d_ctx.SetDpi(96.0 * dpi_scale, 96.0 * dpi_scale);

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };

            let title_format = dwrite_factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.5,
                w!("en-US"),
            )?;
            title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            title_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let ellipsis1 = dwrite_factory.CreateEllipsisTrimmingSign(&title_format)?;
            title_format.SetTrimming(&trimming, &ellipsis1)?;

            let artist_format = dwrite_factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                11.5,
                w!("en-US"),
            )?;
            artist_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            artist_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let ellipsis2 = dwrite_factory.CreateEllipsisTrimmingSign(&artist_format)?;
            artist_format.SetTrimming(&trimming, &ellipsis2)?;

            let glyph_format = dwrite_factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0,
                w!("en-US"),
            )?;
            glyph_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            glyph_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;

            let mono_format = dwrite_factory.CreateTextFormat(
                w!("Consolas"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                11.5,
                w!("en-US"),
            )?;
            mono_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            mono_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let ellipsis_m = dwrite_factory.CreateEllipsisTrimmingSign(&mono_format)?;
            mono_format.SetTrimming(&trimming, &ellipsis_m)?;

            let clock_big_format = dwrite_factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                34.0,
                w!("tr-TR"),
            )?;
            clock_big_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            clock_big_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;

            let tabular_typography = dwrite_factory.CreateTypography().ok().and_then(|typo| {
                let feat = DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                };
                typo.AddFontFeature(feat).ok().map(|()| typo)
            });

            let wic_factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;

            let d2d_rt: ID2D1RenderTarget = d2d_ctx.cast()?;
            let bg_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 14.0 / 255.0,
                    g: 16.0 / 255.0,
                    b: 22.0 / 255.0,
                    a: 0.94,
                },
                None,
            )?;
            let border_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.12,
                },
                None,
            )?;
            let divider_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.11,
                },
                None,
            )?;
            let text_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 246.0 / 255.0,
                    g: 247.0 / 255.0,
                    b: 251.0 / 255.0,
                    a: 0.98,
                },
                None,
            )?;
            let subtext_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 246.0 / 255.0,
                    g: 247.0 / 255.0,
                    b: 251.0 / 255.0,
                    a: 0.68,
                },
                None,
            )?;
            let tertiary_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 246.0 / 255.0,
                    g: 247.0 / 255.0,
                    b: 251.0 / 255.0,
                    a: 0.42,
                },
                None,
            )?;
            let accent_brush = d2d_rt.CreateSolidColorBrush(&DEFAULT_ACCENT, None)?;
            let eq_bar_brush = d2d_rt.CreateSolidColorBrush(&DEFAULT_ACCENT, None)?;
            let btn_bg_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                },
                None,
            )?;
            let btn_hover_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                },
                None,
            )?;
            let btn_active_brush = d2d_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.18,
                },
                None,
            )?;

            // Procedural 128x128 tileable micro-frost crystal grain for authentic frosted-ice glass
            let frost_noise_brush = create_frost_noise_brush(&d2d_ctx, &d2d_rt);

            Ok(Self {
                hwnd,
                dpi_scale,
                _d3d_device: d3d_device,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                d2d_ctx,
                d2d_factory,
                _dwrite_factory: dwrite_factory,
                wic_factory,
                title_format,
                artist_format,
                glyph_format,
                mono_format,
                clock_big_format,
                tabular_typography,
                bg_brush,
                border_brush,
                divider_brush,
                text_brush,
                subtext_brush,
                tertiary_brush,
                accent_brush,
                eq_bar_brush,
                btn_bg_brush,
                btn_hover_brush,
                btn_active_brush,
                frost_noise_brush,
                art_cache: HashMap::new(),
                art_colors: HashMap::new(),
                current_accent: DEFAULT_ACCENT,
                current_secondary: DEFAULT_SECONDARY,
                backdrop_color: D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.11,
                    b: 0.15,
                    a: 1.0,
                },
                target_backdrop: D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.11,
                    b: 0.15,
                    a: 1.0,
                },
                last_backdrop_sample: Instant::now() - std::time::Duration::from_secs(1),
                shelf_icon_cache: HashMap::new(),
                app_icon_cache: HashMap::new(),
                clip_thumb_cache: HashMap::new(),
                text_cache: HashMap::new(),
                width_spring: Spring::geometry(206.0),
                height_spring: Spring::geometry(32.0),
                radius_spring: Spring::geometry(15.0),
                expand_spring: Spring::morph(0.0),
                tab_pill_x: Spring::snappy(0.0),
                tab_pill_w: Spring::snappy(34.0),
                tab_pill_init: false,
                gear_rot_spring: Spring::snappy(0.0),
                play_scale_springs: [Spring::snappy(1.0), Spring::snappy(1.0)],
                refresh_period: detect_refresh_period(),
                cursor_down: false,
                last_frame: Instant::now(),
                session_btns: [SessionButtons::default(); 2],
                swap_btn_rect: D2D_RECT_F::default(),
                exit_btn_rect: D2D_RECT_F::default(),
                settings_btn_rect: D2D_RECT_F::default(),
                top_tab_slots: Vec::new(),
                settings_subtab: SettingsSubTab::General,
                settings_subtab_rects: Vec::new(),
                visual_slider_rects: [D2D_RECT_F::default(); 7],
                settings_action_rects: Vec::new(),
                settings_scroll_offset: 0.0,
                color_builder_open: false,
                builder_slot: 0,
                builder_rgb1: (56, 189, 248),
                builder_rgb2: (168, 85, 247),
                builder_hue: 199.0,
                builder_light: 0.58,
                builder_hex_input: String::from("#38BDF8"),
                builder_hex_focused: false,
                eyedropper_active: false,
                monitors_cache: Vec::new(),
                active_refresh_hz: 60,
                settings_feedback: None,
                win_accent_cache: (
                    windows_system_accent_rgb(),
                    Instant::now() - std::time::Duration::from_secs(10),
                ),
                anim_start: Instant::now(),
                scale_pct_cached: 100,
                last_notch_style: 0,
                last_x_offset: 0,
                hud_vol_bar_rect: D2D_RECT_F::default(),
                console_action_rects: Vec::new(),
                master_vol_rect: D2D_RECT_F::default(),
                master_mute_rect: D2D_RECT_F::default(),
                mic_mute_rect: D2D_RECT_F::default(),
                output_device_rect: D2D_RECT_F::default(),
                output_picker_open: false,
                output_picker_rects: Vec::new(),
                app_mixer_rects: Vec::new(),
                hud_screenshot_save_rect: D2D_RECT_F::default(),
                hud_screenshot_shelf_rect: D2D_RECT_F::default(),
                hud_screenshot_clip_id: None,
                hud_usb_eject_rect: D2D_RECT_F::default(),
                hud_usb_eject_letter: None,
                hud_notif_app_rect: D2D_RECT_F::default(),
                hud_notif_app_name: None,
                vol_preset_rects: [(D2D_RECT_F::default(), 0); 5],
                eq_preset_rects: [(D2D_RECT_F::default(), EqPreset::Flat); 4],
                eq_band_rects: [D2D_RECT_F::default(); 5],
                eq: AudioEq::load(),
                clip_row_rects: Vec::new(),
                clip_clear_rect: D2D_RECT_F::default(),
                clip_search_query: String::new(),
                clip_search_focused: false,
                clip_search_rect: D2D_RECT_F::default(),
                clip_search_clear_rect: D2D_RECT_F::default(),
                clip_snip_rect: D2D_RECT_F::default(),
                clip_pick_rect: D2D_RECT_F::default(),
                launch_spotify_rect: D2D_RECT_F::default(),
                shelf_card_rects: Vec::new(),
                shelf_drop_action_rects: Vec::new(),
                shelf_drag_all_rect: D2D_RECT_F::default(),
                shelf_clear_rect: D2D_RECT_F::default(),
                shelf_snip_rect: D2D_RECT_F::default(),
                shelf_pick_rect: D2D_RECT_F::default(),
                vault_card_rects: Vec::new(),
                vault_clear_rect: D2D_RECT_F::default(),
                vault_add_url_rect: D2D_RECT_F::default(),
                vault_url_box_rect: D2D_RECT_F::default(),
                vault_url_save_rect: D2D_RECT_F::default(),
                vault_url_input_active: false,
                vault_url_query: String::new(),
                vault_drag_index: None,
                vault_ctx_index: None,
                vault_ctx_action_rects: Vec::new(),
                vault_ctx_card_rect: D2D_RECT_F::default(),
                update_status: crate::updater::UpdateStatus::Idle,
                settings_sidebar_scroll: 0.0,
                settings_sidebar_max_scroll: 0.0,
                settings_sidebar_rect: D2D_RECT_F::default(),
                device_history_filter: 0,
                device_history_scroll: 0.0,
                device_history_max_scroll: 0.0,
                diag_log_filter: 0,
                diag_log_scroll: 0.0,
                diag_log_max_scroll: 0.0,
                fps_frames: 0,
                fps_window_start: Instant::now(),
                measured_fps: 0,
                debug_hud_active: false,
                hud_bt_card_active: false,
                sys_action_rects: Vec::new(),
                perf_action_rects: Vec::new(),
                lyrics_panel_open: false,
                lyrics_data: crate::lyrics::LyricsData::Idle,
                lyrics_offset_ms: 0,
                captions_enabled: false,
                caption_text: None,
                lyrics_toggle_rect: D2D_RECT_F::default(),
                cc_toggle_rect: D2D_RECT_F::default(),
                lyrics_offset_rects: [D2D_RECT_F::default(); 3],
                lyric_line_rects: Vec::new(),
                inline_sub_width: 0.0,
                sub_anim_text: String::new(),
                sub_anim_prev: String::new(),
                sub_anim_since: Instant::now()
                    .checked_sub(std::time::Duration::from_secs(5))
                    .unwrap_or_else(Instant::now),
                sub_marquee_active: false,
                lyrics_karaoke_active: false,
                lyrics_active_idx: None,
                lyrics_anim_since: Instant::now()
                    .checked_sub(std::time::Duration::from_secs(5))
                    .unwrap_or_else(Instant::now),
                preview_anim_since: Instant::now()
                    .checked_sub(std::time::Duration::from_secs(5))
                    .unwrap_or_else(Instant::now),
                preview_anim_toggle: false,
                last_present_ms: 0.0,
                last_present_done: Instant::now(),
                last_expanded_w: 440.0,
                last_expanded_h: 182.0,
                cached_fill_geo: None,
                cached_border_geo: None,
                power_action_rects: Vec::new(),
                power_confirm: None,
                caffeine_on: false,
                shutdown_timer_end: None,
                notif_search_query: String::new(),
                notif_search_focused: false,
                notif_scroll_offset: 0,
                notif_search_rect: D2D_RECT_F::default(),
                notif_search_clear_rect: D2D_RECT_F::default(),
                notif_clear_all_rect: D2D_RECT_F::default(),
                notif_row_rects: Vec::new(),
                active_btn_groups: 0,
                scrub_override: None,
                cursor_logical: None,
                audio_viz: AudioViz::start(),
                weather: WeatherService::start(hwnd),
                sysmon: SystemMonitor::start(hwnd),
                console: ConsoleRunner::new(hwnd),
                eyes: IdleEyes::new(),
            })
        }
    }

    pub fn set_cursor(&mut self, client_pos: Option<(i32, i32)>) {
        self.cursor_logical = client_pos
            .map(|(x, y)| (x as f32 / self.dpi_scale, y as f32 / self.dpi_scale));
    }

    pub fn set_cursor_down(&mut self, down: bool) {
        self.cursor_down = down;
    }

    pub fn is_collapsed(&self) -> bool {
        self.expand_spring.value < 0.08
    }

    fn brush_for_btn(&self, rect: D2D_RECT_F) -> &ID2D1SolidColorBrush {
        if let Some((cx, cy)) = self.cursor_logical {
            if point_in_rect(cx, cy, rect) {
                return &self.btn_hover_brush;
            }
        }
        &self.btn_bg_brush
    }

    pub fn set_target_mode(
        &mut self,
        mode: IslandMode,
        session_count: usize,
        tab: IslandTab,
        any_playing: bool,
    ) {
        let sf = self.cur_scale_factor();
        let top_y = if self.last_notch_style == 1 { 6.0 } else { 0.0 };
        let max_h = CANVAS_LOGICAL_H - top_y - 4.0;
        let max_w = CANVAS_LOGICAL_W - 28.0;
        let (raw_w, raw_h, raw_r, exp) = match mode {
            IslandMode::Idle => {
                if !self.lyrics_panel_open && !self.captions_enabled {
                    self.inline_sub_width = 0.0;
                }
                if self.inline_sub_width > 0.0 {
                    (self.inline_sub_width, 34.0, 16.0, 0.0)
                } else {
                    let has_weather = self.weather.snapshot().is_some();
                    let base_w = if has_weather { 224.0 } else { 176.0 };
                    let extra_w = if any_playing { 26.0 } else { 0.0 };
                    (base_w + extra_w, 32.0, 15.5, 0.0)
                }
            }
            IslandMode::Compact => {
                if self.inline_sub_width > 0.0 {
                    (self.inline_sub_width, 38.0, 16.0, 0.0)
                } else {
                    let w = if session_count >= 2 { 214.0 } else { 184.0 };
                    (w, 38.0, 16.0, 0.0)
                }
            }
            IslandMode::TrackToast => (292.0, 46.0, 18.0, 0.0),
            IslandMode::Hud => {
                if self.hud_bt_card_active {
                    (336.0, 108.0, 24.0, 0.0)
                } else {
                    (312.0, 46.0, 18.0, 0.0)
                }
            }
            IslandMode::Expanded => match tab {
                IslandTab::Media => {
                    let w = if session_count >= 2 { 610.0 } else { 424.0 };
                    let h = if session_count >= 2 { 200.0 } else { 194.0 };
                    (w, h, 26.0, 1.0)
                }
                IslandTab::Clock => (440.0, 182.0, 26.0, 1.0),
                IslandTab::Audio => (510.0, 242.0, 26.0, 1.0),
                IslandTab::Clipboard => (484.0, 208.0, 26.0, 1.0),
                IslandTab::Shelf => (476.0, 214.0, 26.0, 1.0),
                IslandTab::System => (540.0, 222.0, 26.0, 1.0),
                IslandTab::Vault => (510.0, 210.0, 26.0, 1.0),
                IslandTab::Power => (476.0, 126.0, 26.0, 1.0),
                IslandTab::Notifications => (524.0, 224.0, 26.0, 1.0),
                IslandTab::Console => (562.0, 240.0, 26.0, 1.0),
                IslandTab::Performance => (552.0, 226.0, 26.0, 1.0),
                IslandTab::Settings => (568.0, 248.0, 26.0, 1.0),
            },
        };
        let target_w = (raw_w * sf).min(max_w);
        let target_h = (raw_h * sf).min(max_h);
        if mode == IslandMode::Expanded {
            self.last_expanded_w = target_w;
            self.last_expanded_h = target_h;
        }
        self.width_spring.set_target(target_w);
        self.height_spring.set_target(target_h);
        self.radius_spring.set_target(raw_r * sf.min(1.05));
        self.expand_spring.set_target(exp);
    }

    fn cur_scale_factor(&self) -> f32 {
        if self.scale_pct_cached == 0 {
            1.0
        } else {
            (self.scale_pct_cached.clamp(85, 115) as f32) / 100.0
        }
    }

    pub fn sync_geometry_config(&mut self, config: &AppConfig) {
        self.scale_pct_cached = config.scale_pct;
        self.last_notch_style = config.notch_style;
        self.last_x_offset = config.x_offset;
    }

    pub fn set_refresh_hz(&mut self, hz: u32) {
        let clamped = hz.clamp(24, 500);
        self.active_refresh_hz = clamped;
        self.refresh_period = 1.0 / (clamped as f32);
    }

    fn notch_left_for_w(&self, w: f32) -> f32 {
        ((CANVAS_LOGICAL_W - w) * 0.5)
            .clamp(16.0, (CANVAS_LOGICAL_W - w - 16.0).max(16.0))
    }

    pub fn pill_physical_rect(&self) -> RECT {
        let w = self.width_spring.value;
        let h = self.height_spring.value;
        let floating = self.last_notch_style == 1;
        let ear = if floating { 2.0 } else { 12.0 };
        let top_y = if floating { 6.0 } else { 0.0 };
        let mut left = self.notch_left_for_w(w) - ear;
        let mut right = left + w + ear * 2.0;
        let mut bottom = top_y + h;
        if self.debug_hud_active {
            let cx = self.notch_left_for_w(w) + w * 0.5;
            let dw = 346.0_f32;
            left = left.min((cx - dw * 0.5 - 2.0).max(0.0));
            right = right.max((cx + dw * 0.5 + 2.0).min(CANVAS_LOGICAL_W));
            bottom = (top_y + h + 26.0).min(CANVAS_LOGICAL_H);
        }
        RECT {
            left: (left * self.dpi_scale).floor() as i32,
            top: (top_y * self.dpi_scale).floor() as i32,
            right: (right * self.dpi_scale).ceil() as i32,
            bottom: (bottom * self.dpi_scale).ceil() as i32,
        }
    }

    pub fn hit_test_pane(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for idx in 0..self.active_btn_groups {
            if point_in_rect(lx, ly, self.session_btns[idx].pane) {
                return Some(idx);
            }
        }
        None
    }

    pub fn volume_ratio_for_session(&self, idx: usize, client_x: i32) -> f32 {
        let lx = client_x as f32 / self.dpi_scale;
        let r = self.session_btns[idx].volume;
        if (r.right - r.left) <= 1.0 {
            return 0.0;
        }
        ((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0)
    }

    pub fn hit_test_volume(&self, client_x: i32, client_y: i32) -> Option<(usize, f32)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for idx in 0..self.active_btn_groups {
            let r = self.session_btns[idx].volume;
            let hit_r = D2D_RECT_F {
                left: r.left,
                top: r.top - 7.0,
                right: r.right,
                bottom: r.bottom + 7.0,
            };
            if point_in_rect(lx, ly, hit_r) && (r.right - r.left) > 1.0 {
                let ratio = ((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0);
                return Some((idx, ratio));
            }
        }
        None
    }

    pub fn seek_ratio_for_session(&self, idx: usize, client_x: i32) -> f32 {
        let lx = client_x as f32 / self.dpi_scale;
        let r = self.session_btns[idx].progress;
        if (r.right - r.left) <= 1.0 {
            return 0.0;
        }
        ((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0)
    }

    pub fn hit_test_seek(&self, client_x: i32, client_y: i32) -> Option<(usize, f32)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for idx in 0..self.active_btn_groups {
            let r = self.session_btns[idx].progress;
            let hit_r = D2D_RECT_F {
                left: r.left,
                top: r.top - 7.0,
                right: r.right,
                bottom: r.bottom + 7.0,
            };
            if point_in_rect(lx, ly, hit_r) && (r.right - r.left) > 1.0 {
                let ratio = ((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0);
                return Some((idx, ratio));
            }
        }
        None
    }

    pub fn hit_test_exit(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        point_in_rect(lx, ly, expand_rect(self.exit_btn_rect, 3.0, 3.0))
    }

    pub fn hit_test_settings_btn(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        point_in_rect(lx, ly, expand_rect(self.settings_btn_rect, 3.0, 3.0))
    }

    pub fn hit_test_visual_slider(&self, client_x: i32, client_y: i32) -> Option<(usize, u8)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (i, &r) in self.visual_slider_rects.iter().enumerate() {
            if (r.right - r.left) <= 1.0 {
                continue;
            }
            let hit_r = D2D_RECT_F {
                left: r.left,
                top: r.top - 9.0,
                right: r.right,
                bottom: r.bottom + 9.0,
            };
            if point_in_rect(lx, ly, hit_r) {
                let pct = (((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0) * 100.0).round() as u8;
                return Some((i, pct));
            }
        }
        None
    }

    pub fn visual_slider_pct_for_x(&self, idx: usize, client_x: i32) -> u8 {
        if idx >= self.visual_slider_rects.len() {
            return 50;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let r = self.visual_slider_rects[idx];
        if (r.right - r.left) <= 1.0 {
            return 50;
        }
        (((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0) * 100.0).round() as u8
    }

    pub fn hit_test_settings_click(&self, client_x: i32, client_y: i32) -> Option<SettingsClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(r, sub) in &self.settings_subtab_rects {
            if (r.right - r.left) > 1.0 && point_in_rect(lx, ly, r) {
                return Some(SettingsClick::SubTab(sub));
            }
        }
        for (r, click) in &self.settings_action_rects {
            if (r.right - r.left) > 1.0 && point_in_rect(lx, ly, *r) {
                return Some(click.clone());
            }
        }
        None
    }

    pub fn hit_test_console_click(&self, client_x: i32, client_y: i32) -> Option<ConsoleClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(r, click) in &self.console_action_rects {
            if (r.right - r.left) > 1.0 && point_in_rect(lx, ly, r) {
                return Some(click);
            }
        }
        None
    }

    pub fn hit_test_hud_volume(&self, client_x: i32, client_y: i32) -> Option<u8> {
        if self.expand_spring.value > 0.3 {
            return None;
        }
        let r = self.hud_vol_bar_rect;
        if (r.right - r.left) <= 1.0 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        let hit = D2D_RECT_F {
            left: r.left - 4.0,
            top: r.top - 12.0,
            right: r.right + 4.0,
            bottom: r.bottom + 12.0,
        };
        if point_in_rect(lx, ly, hit) {
            Some((((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0) * 100.0).round() as u8)
        } else {
            None
        }
    }

    pub fn hud_volume_pct_for_x(&self, client_x: i32) -> u8 {
        let r = self.hud_vol_bar_rect;
        if (r.right - r.left) <= 1.0 {
            return 50;
        }
        let lx = client_x as f32 / self.dpi_scale;
        (((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0) * 100.0).round() as u8
    }

    pub fn scroll_settings(&mut self, delta: i32) {
        let step = if delta < 0 { 28.0 } else { -28.0 };
        let over_sidebar = self
            .cursor_logical
            .map(|(mx, my)| point_in_rect(mx, my, self.settings_sidebar_rect))
            .unwrap_or(false);
        if over_sidebar && self.settings_sidebar_max_scroll > 0.5 {
            self.settings_sidebar_scroll =
                (self.settings_sidebar_scroll + step).clamp(0.0, self.settings_sidebar_max_scroll);
        } else if self.settings_subtab == SettingsSubTab::Devices {
            self.device_history_scroll =
                (self.device_history_scroll + step).clamp(0.0, self.device_history_max_scroll);
        } else if self.settings_subtab == SettingsSubTab::Diagnostics {
            self.diag_log_scroll =
                (self.diag_log_scroll + step).clamp(0.0, self.diag_log_max_scroll);
        } else {
            self.settings_scroll_offset = (self.settings_scroll_offset + step).clamp(0.0, 130.0);
        }
    }

    pub fn apply_builder_hsl(&mut self) {
        let rgb = hsl_to_rgb(self.builder_hue, 0.90, self.builder_light);
        if self.builder_slot == 0 {
            self.builder_rgb1 = rgb;
        } else {
            self.builder_rgb2 = rgb;
        }
        self.builder_hex_input = format_hex_rgb(rgb);
    }

    pub fn set_builder_rgb(&mut self, rgb: (u8, u8, u8)) {
        if self.builder_slot == 0 {
            self.builder_rgb1 = rgb;
        } else {
            self.builder_rgb2 = rgb;
        }
        self.builder_hex_input = format_hex_rgb(rgb);
    }

    pub fn hit_test_top_bar(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        let w = self.width_spring.value;
        let left = self.notch_left_for_w(w);
        let top_y = if self.last_notch_style == 1 { 6.0 } else { 0.0 };
        lx >= left && lx <= left + w && ly >= top_y && ly <= top_y + 36.0
    }

    pub fn hit_test_tab(&self, client_x: i32, client_y: i32) -> Option<IslandTab> {
        self.hit_test_tab_slot(client_x, client_y).map(|(_, t)| t)
    }

    pub fn hit_test_tab_slot(&self, client_x: i32, client_y: i32) -> Option<(usize, IslandTab)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(order_slot, rect, tab) in &self.top_tab_slots {
            if (rect.right - rect.left) > 1.0 && point_in_rect(lx, ly, expand_rect(rect, 0.0, 3.0))
            {
                return Some((order_slot, tab));
            }
        }
        None
    }

    /// Maps an X coordinate on the top tab bar to the nearest visible slot's `order_slot` index.
    pub fn tab_slot_for_x(&self, client_x: i32) -> usize {
        let lx = client_x as f32 / self.dpi_scale;
        let mut best_slot = 0usize;
        let mut best_dist = f32::MAX;
        for &(order_slot, rect, _) in &self.top_tab_slots {
            let cx = (rect.left + rect.right) * 0.5;
            let d = (lx - cx).abs();
            if d < best_dist {
                best_dist = d;
                best_slot = order_slot;
            }
        }
        best_slot
    }

    pub fn hit_test_lyrics_cc(&self, client_x: i32, client_y: i32) -> Option<u8> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if point_in_rect(lx, ly, self.lyrics_toggle_rect) {
            return Some(1);
        }
        if point_in_rect(lx, ly, self.cc_toggle_rect) {
            return Some(2);
        }
        None
    }

    pub fn hit_test_lyric_seek(&self, client_x: i32, client_y: i32) -> Option<u64> {
        if self.expand_spring.value < 0.6 || !self.lyrics_panel_open {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(r, ms) in &self.lyric_line_rects {
            if point_in_rect(lx, ly, r) {
                return Some(ms);
            }
        }
        None
    }

    pub fn hit_test_lyrics_offset(&self, client_x: i32, client_y: i32) -> Option<i64> {
        if self.expand_spring.value < 0.6 || !self.lyrics_panel_open {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        let deltas = [-200_i64, 0, 200];
        for (i, &r) in self.lyrics_offset_rects.iter().enumerate() {
            if (r.right - r.left) > 1.0 && point_in_rect(lx, ly, expand_rect(r, 0.0, 4.0)) {
                return Some(deltas[i]);
            }
        }
        None
    }

    pub fn hit_test_perf_click(&self, client_x: i32, client_y: i32) -> Option<PerfClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(r, click) in &self.perf_action_rects {
            if point_in_rect(lx, ly, r) {
                return Some(click);
            }
        }
        None
    }

    pub fn hit_test_system_click(&self, client_x: i32, client_y: i32) -> Option<SystemClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(rect, click) in &self.sys_action_rects {
            if (rect.right - rect.left) > 1.0 && point_in_rect(lx, ly, rect) {
                return Some(click);
            }
        }
        None
    }

    pub fn hit_test_power_action(&self, client_x: i32, client_y: i32) -> Option<PowerAction> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(rect, action) in &self.power_action_rects {
            if (rect.right - rect.left) > 1.0 && point_in_rect(lx, ly, rect) {
                return Some(action);
            }
        }
        None
    }

    pub fn hit_test_notif_page(&self, client_x: i32, client_y: i32) -> Option<NotifClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if (self.notif_search_clear_rect.right - self.notif_search_clear_rect.left) > 1.0
            && point_in_rect(lx, ly, self.notif_search_clear_rect)
        {
            return Some(NotifClick::ClearSearch);
        }
        if (self.notif_search_rect.right - self.notif_search_rect.left) > 1.0
            && point_in_rect(lx, ly, self.notif_search_rect)
        {
            return Some(NotifClick::FocusSearch);
        }
        if (self.notif_clear_all_rect.right - self.notif_clear_all_rect.left) > 1.0
            && point_in_rect(lx, ly, self.notif_clear_all_rect)
        {
            return Some(NotifClick::ClearAll);
        }
        for (id, app, row_r, del_r) in &self.notif_row_rects {
            if point_in_rect(lx, ly, *del_r) {
                return Some(NotifClick::Delete(*id));
            }
            if point_in_rect(lx, ly, *row_r) {
                return Some(NotifClick::OpenApp(app.clone()));
            }
        }
        None
    }

    pub fn scroll_notifications(&mut self, delta: i32, total: usize) {
        if total <= 3 {
            self.notif_scroll_offset = 0;
            return;
        }
        let max_off = total.saturating_sub(3);
        if delta < 0 {
            self.notif_scroll_offset = (self.notif_scroll_offset + 1).min(max_off);
        } else if delta > 0 {
            self.notif_scroll_offset = self.notif_scroll_offset.saturating_sub(1);
        }
    }

    /// Instant 1-click for Sleep/ScreenOff/Lock/Caffeine/Timer; 2-click confirmation (3.5s) for Shutdown/Restart.
    pub fn handle_power_click(&mut self, action: PowerAction) -> Option<PowerAction> {
        match action {
            PowerAction::Shutdown | PowerAction::Restart => {
                if let Some((armed, at)) = self.power_confirm {
                    if armed == action && at.elapsed() < std::time::Duration::from_millis(3500) {
                        self.power_confirm = None;
                        return Some(action);
                    }
                }
                self.power_confirm = Some((action, Instant::now()));
                None
            }
            _ => {
                self.power_confirm = None;
                Some(action)
            }
        }
    }

    pub fn set_power_mode(&self, mode: PowerMode) {
        self.sysmon.set_power_mode(mode);
    }

    pub fn set_sysmon_active(&self, active: bool) {
        self.sysmon.set_active(active);
    }

    /// Releases temporary DXGI/Direct3D11 driver scratch buffers and trims oversized caches
    /// when the island enters idle sleep.
    pub fn trim_gpu_memory(&mut self) {
        unsafe {
            if let Ok(dxgi3) = self._d3d_device.cast::<IDXGIDevice3>() {
                dxgi3.Trim();
            }
        }
        if self.text_cache.len() > 96 {
            self.text_cache.clear();
        }
    }

    pub fn last_present_timing(&self) -> (f32, Instant) {
        (self.last_present_ms, self.last_present_done)
    }

    pub fn dpi_scale(&self) -> f32 {
        self.dpi_scale
    }

    pub fn clean_temp_async(&self) {
        self.sysmon.clean_temp_async();
    }

    pub fn empty_recycle_bin_async(&self) {
        self.sysmon.empty_recycle_bin_async();
    }

    pub fn trim_ram_async(&self) {
        self.sysmon.trim_ram_async();
    }

    pub fn set_cooling_policy_async(&self, active: bool) {
        self.sysmon.set_cooling_policy_async(active);
    }

    pub fn set_cpu_max_pct_async(&self, pct: u8) {
        self.sysmon.set_cpu_max_pct_async(pct);
    }

    pub fn run_game_boost_async(&self) {
        self.sysmon.run_game_boost_async();
    }

    pub fn launch_oem_hub(&self) {
        self.sysmon.launch_oem_hub();
    }

    pub fn hit_test_launch_spotify(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.launch_spotify_rect.right - self.launch_spotify_rect.left) > 1.0
            && point_in_rect(lx, ly, self.launch_spotify_rect)
    }

    pub fn hit_test_clip_action(&self, client_x: i32, client_y: i32) -> Option<ClipClick> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if (self.clip_snip_rect.right - self.clip_snip_rect.left) > 1.0
            && point_in_rect(lx, ly, self.clip_snip_rect)
        {
            return Some(ClipClick::QuickSnip);
        }
        if (self.clip_pick_rect.right - self.clip_pick_rect.left) > 1.0
            && point_in_rect(lx, ly, self.clip_pick_rect)
        {
            return Some(ClipClick::QuickColorPick);
        }
        if (self.clip_search_clear_rect.right - self.clip_search_clear_rect.left) > 1.0
            && point_in_rect(lx, ly, self.clip_search_clear_rect)
        {
            return Some(ClipClick::ClearSearch);
        }
        if (self.clip_search_rect.right - self.clip_search_rect.left) > 1.0
            && point_in_rect(lx, ly, self.clip_search_rect)
        {
            return Some(ClipClick::FocusSearch);
        }
        if (self.clip_clear_rect.right - self.clip_clear_rect.left) > 1.0
            && point_in_rect(lx, ly, self.clip_clear_rect)
        {
            return Some(ClipClick::Clear);
        }
        for &(idx, row_r, pin_r, del_r) in &self.clip_row_rects {
            if point_in_rect(lx, ly, del_r) {
                return Some(ClipClick::Delete(idx));
            }
            if point_in_rect(lx, ly, pin_r) {
                return Some(ClipClick::Pin(idx));
            }
            if point_in_rect(lx, ly, row_r) {
                return Some(ClipClick::Copy(idx));
            }
        }
        None
    }

    pub fn hit_test_master_volume(&self, client_x: i32, client_y: i32) -> Option<f32> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        let r = self.master_vol_rect;
        if (r.right - r.left) <= 1.0 {
            return None;
        }
        let hit_r = D2D_RECT_F {
            left: r.left,
            top: r.top - 10.0,
            right: r.right,
            bottom: r.bottom + 10.0,
        };
        if point_in_rect(lx, ly, hit_r) {
            Some(((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0))
        } else {
            None
        }
    }

    pub fn master_volume_ratio_for_x(&self, client_x: i32) -> f32 {
        let lx = client_x as f32 / self.dpi_scale;
        let r = self.master_vol_rect;
        if (r.right - r.left) <= 1.0 {
            return 0.0;
        }
        ((lx - r.left) / (r.right - r.left)).clamp(0.0, 1.0)
    }

    pub fn hit_test_master_mute(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        point_in_rect(lx, ly, self.master_mute_rect)
    }

    pub fn hit_test_mic_mute(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.mic_mute_rect.right - self.mic_mute_rect.left) > 1.0
            && point_in_rect(lx, ly, self.mic_mute_rect)
    }

    pub fn hit_test_output_device(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.output_device_rect.right - self.output_device_rect.left) > 1.0
            && point_in_rect(lx, ly, self.output_device_rect)
    }

    pub fn hit_test_output_picker(&self, client_x: i32, client_y: i32) -> Option<String> {
        if self.expand_spring.value < 0.6 || !self.output_picker_open {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (rect, id) in &self.output_picker_rects {
            if point_in_rect(lx, ly, *rect) {
                return Some(id.clone());
            }
        }
        None
    }

    pub fn hit_test_app_mixer_mute(&self, client_x: i32, client_y: i32) -> Option<u32> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(pid, mute_r, _) in &self.app_mixer_rects {
            if point_in_rect(lx, ly, mute_r) {
                return Some(pid);
            }
        }
        None
    }

    pub fn hit_test_app_mixer_slider(&self, client_x: i32, client_y: i32) -> Option<(u32, f32)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(pid, _, slider_r) in &self.app_mixer_rects {
            let hit = D2D_RECT_F {
                left: slider_r.left,
                top: slider_r.top - 7.0,
                right: slider_r.right,
                bottom: slider_r.bottom + 7.0,
            };
            if (slider_r.right - slider_r.left) > 1.0 && point_in_rect(lx, ly, hit) {
                let ratio = ((lx - slider_r.left) / (slider_r.right - slider_r.left)).clamp(0.0, 1.0);
                return Some((pid, ratio));
            }
        }
        None
    }

    pub fn app_mixer_ratio_for_x(&self, pid: u32, client_x: i32) -> f32 {
        let lx = client_x as f32 / self.dpi_scale;
        for &(p, _, slider_r) in &self.app_mixer_rects {
            if p == pid && (slider_r.right - slider_r.left) > 1.0 {
                return ((lx - slider_r.left) / (slider_r.right - slider_r.left)).clamp(0.0, 1.0);
            }
        }
        0.0
    }

    /// Returns `Some((clip_id, save_to_desktop))` if user clicked Save or Add-to-Shelf on Screenshot HUD.
    pub fn hit_test_screenshot_action(&self, client_x: i32, client_y: i32) -> Option<(u64, bool)> {
        let clip_id = self.hud_screenshot_clip_id?;
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if (self.hud_screenshot_save_rect.right - self.hud_screenshot_save_rect.left) > 1.0
            && point_in_rect(lx, ly, self.hud_screenshot_save_rect)
        {
            return Some((clip_id, true));
        }
        if (self.hud_screenshot_shelf_rect.right - self.hud_screenshot_shelf_rect.left) > 1.0
            && point_in_rect(lx, ly, self.hud_screenshot_shelf_rect)
        {
            return Some((clip_id, false));
        }
        None
    }

    pub fn hit_test_usb_eject(&self, client_x: i32, client_y: i32) -> Option<char> {
        let letter = self.hud_usb_eject_letter?;
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if (self.hud_usb_eject_rect.right - self.hud_usb_eject_rect.left) > 1.0
            && point_in_rect(lx, ly, self.hud_usb_eject_rect)
        {
            Some(letter)
        } else {
            None
        }
    }

    pub fn hit_test_notif_open(&self, client_x: i32, client_y: i32) -> Option<String> {
        let app = self.hud_notif_app_name.as_ref()?;
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if (self.hud_notif_app_rect.right - self.hud_notif_app_rect.left) > 1.0
            && point_in_rect(lx, ly, self.hud_notif_app_rect)
        {
            Some(app.clone())
        } else {
            None
        }
    }

    pub fn hit_test_vol_preset(&self, client_x: i32, client_y: i32) -> Option<u8> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(rect, pct) in &self.vol_preset_rects {
            if (rect.right - rect.left) > 1.0 && point_in_rect(lx, ly, rect) {
                return Some(pct);
            }
        }
        None
    }

    pub fn hit_test_eq_preset(&self, client_x: i32, client_y: i32) -> Option<EqPreset> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(rect, preset) in &self.eq_preset_rects {
            if (rect.right - rect.left) > 1.0 && point_in_rect(lx, ly, rect) {
                return Some(preset);
            }
        }
        None
    }

    pub fn hit_test_eq_band(&self, client_x: i32, client_y: i32) -> Option<(usize, f32)> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (i, &r) in self.eq_band_rects.iter().enumerate() {
            if (r.bottom - r.top) > 1.0 && point_in_rect(lx, ly, r) {
                let ratio = (1.0 - (ly - r.top) / (r.bottom - r.top)).clamp(0.0, 1.0);
                let db = ratio * 24.0 - 12.0;
                return Some((i, db));
            }
        }
        None
    }

    pub fn eq_db_for_band_y(&self, band: usize, client_y: i32) -> f32 {
        if band >= 5 {
            return 0.0;
        }
        let ly = client_y as f32 / self.dpi_scale;
        let r = self.eq_band_rects[band];
        if (r.bottom - r.top) <= 1.0 {
            return 0.0;
        }
        let ratio = (1.0 - (ly - r.top) / (r.bottom - r.top)).clamp(0.0, 1.0);
        ratio * 24.0 - 12.0
    }

    pub fn hit_test_vault_launch(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (i, &(card, rm)) in self.vault_card_rects.iter().enumerate() {
            if point_in_rect(lx, ly, card) && !point_in_rect(lx, ly, rm) {
                return Some(i);
            }
        }
        None
    }

    /// Maps cursor position inside the App Vault grid to the nearest tile index for drag-reorder.
    pub fn vault_slot_for_pos(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.vault_card_rects.is_empty() {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        let mut best_idx = 0usize;
        let mut best_d2 = f32::MAX;
        for (i, &(card, _)) in self.vault_card_rects.iter().enumerate() {
            let cx = (card.left + card.right) * 0.5;
            let cy = (card.top + card.bottom) * 0.5;
            let dx = lx - cx;
            let dy = ly - cy;
            let d2 = dx * dx + dy * dy;
            if d2 < best_d2 {
                best_d2 = d2;
                best_idx = i;
            }
        }
        Some(best_idx)
    }

    pub fn hit_test_vault_remove(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (i, &(_card, rm)) in self.vault_card_rects.iter().enumerate() {
            if point_in_rect(lx, ly, rm) {
                return Some(i);
            }
        }
        None
    }

    pub fn hit_test_shelf_drop_action(&self, client_x: i32, client_y: i32) -> Option<DropActionKind> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(rect, kind) in &self.shelf_drop_action_rects {
            if point_in_rect(lx, ly, rect) {
                return Some(kind);
            }
        }
        None
    }

    pub fn hit_test_vault_ctx_action(&self, client_x: i32, client_y: i32) -> Option<u8> {
        if self.expand_spring.value < 0.6 || self.vault_ctx_index.is_none() {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for &(r, cmd) in &self.vault_ctx_action_rects {
            if point_in_rect(lx, ly, r) {
                return Some(cmd);
            }
        }
        None
    }

    pub fn hit_test_vault_ctx_card(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 || self.vault_ctx_index.is_none() {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.vault_ctx_card_rect.right - self.vault_ctx_card_rect.left) > 1.0
            && point_in_rect(lx, ly, self.vault_ctx_card_rect)
    }

    pub fn hit_test_vault_clear(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.vault_clear_rect.right - self.vault_clear_rect.left) > 1.0
            && point_in_rect(lx, ly, self.vault_clear_rect)
    }

    pub fn hit_test_vault_add_url(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.vault_add_url_rect.right - self.vault_add_url_rect.left) > 1.0
            && point_in_rect(lx, ly, self.vault_add_url_rect)
    }

    pub fn hit_test_vault_url_save(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 || !self.vault_url_input_active {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.vault_url_save_rect.right - self.vault_url_save_rect.left) > 1.0
            && point_in_rect(lx, ly, self.vault_url_save_rect)
    }

    pub fn hit_test_vault_url_box(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 || !self.vault_url_input_active {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.vault_url_box_rect.right - self.vault_url_box_rect.left) > 1.0
            && point_in_rect(lx, ly, self.vault_url_box_rect)
    }

    pub fn hit_test_shelf_snip(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.shelf_snip_rect.right - self.shelf_snip_rect.left) > 1.0
            && point_in_rect(lx, ly, self.shelf_snip_rect)
    }

    pub fn hit_test_shelf_pick(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        (self.shelf_pick_rect.right - self.shelf_pick_rect.left) > 1.0
            && point_in_rect(lx, ly, self.shelf_pick_rect)
    }

    pub fn hit_test_shelf_remove(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for (i, &(_card, rm)) in self.shelf_card_rects.iter().enumerate() {
            if point_in_rect(lx, ly, rm) {
                return Some(i);
            }
        }
        None
    }

    pub fn hit_test_shelf_clear(&self, client_x: i32, client_y: i32) -> bool {
        if self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        point_in_rect(lx, ly, self.shelf_clear_rect)
    }

    /// Returns `Some(Some(idx))` if a file card was pressed, `Some(None)` if "Hepsini Sürükle" was pressed.
    pub fn hit_test_shelf_drag_target(&self, client_x: i32, client_y: i32) -> Option<Option<usize>> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if point_in_rect(lx, ly, self.shelf_drag_all_rect) {
            return Some(None);
        }
        for (i, &(card, rm)) in self.shelf_card_rects.iter().enumerate() {
            if point_in_rect(lx, ly, card) && !point_in_rect(lx, ly, rm) {
                return Some(Some(i));
            }
        }
        None
    }

    pub fn hit_test_swap(&self, client_x: i32, client_y: i32) -> bool {
        if self.active_btn_groups < 2 || self.expand_spring.value < 0.6 {
            return false;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        point_in_rect(lx, ly, self.swap_btn_rect)
    }

    pub fn hit_test_dismiss(&self, client_x: i32, client_y: i32) -> Option<usize> {
        if self.expand_spring.value < 0.6 {
            return None;
        }
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        for idx in 0..self.active_btn_groups {
            if point_in_rect(lx, ly, expand_rect(self.session_btns[idx].dismiss, 3.0, 3.0)) {
                return Some(idx);
            }
        }
        None
    }

    pub fn hit_test_button(&self, client_x: i32, client_y: i32) -> Option<MediaCommand> {
        let lx = client_x as f32 / self.dpi_scale;
        let ly = client_y as f32 / self.dpi_scale;
        if self.expand_spring.value < 0.6 {
            return None;
        }
        for idx in 0..self.active_btn_groups {
            let b = self.session_btns[idx];
            if point_in_rect(lx, ly, b.art) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::FocusApp,
                });
            }
            if b.has_spotify_extras && point_in_rect(lx, ly, b.shuffle) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::ToggleShuffle,
                });
            }
            if point_in_rect(lx, ly, b.seek_back) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::SeekRelative(-10),
                });
            }
            if point_in_rect(lx, ly, b.prev) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::PrevOrSeek,
                });
            }
            if point_in_rect(lx, ly, b.play) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::TogglePlayPause,
                });
            }
            if point_in_rect(lx, ly, b.next) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::NextOrSeek,
                });
            }
            if point_in_rect(lx, ly, b.seek_fwd) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::SeekRelative(10),
                });
            }
            if b.has_spotify_extras && point_in_rect(lx, ly, b.repeat) {
                return Some(MediaCommand {
                    session_index: idx,
                    action: MediaAction::CycleRepeat,
                });
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        media: &MediaState,
        controller: &MediaController,
        shelf: &FileShelf,
        hud: &SystemHud,
        clipboard: &mut ClipboardHistory,
        config: &AppConfig,
        mode: IslandMode,
        tab: IslandTab,
    ) -> (bool, bool) {
        let hud_banner = hud.current();
        let bt_card_now = mode == IslandMode::Hud
            && matches!(
                hud_banner.as_ref().map(|b| &b.kind),
                Some(HudKind::BluetoothDevice { connected: true, .. })
            );
        if bt_card_now != self.hud_bt_card_active {
            self.hud_bt_card_active = bt_card_now;
            self.set_target_mode(mode, media.sessions.len(), tab, media.any_playing());
        }
        let copied_id = clipboard.active_copied_id();
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        // Refresh-rate dt stabilization: snap within ±15% of monitor frame period to eliminate timer jitter
        let dt = if self.refresh_period > 0.0
            && (raw_dt - self.refresh_period).abs() < self.refresh_period * 0.15
        {
            self.refresh_period
        } else {
            raw_dt
        };
        let speed_mult = if config.fast_animation { 1.35 } else { 1.0 };

        // Update micro-interaction spring targets (45° gear rotation, 1.08 hover / 0.92 press)
        self.gear_rot_spring
            .set_target(if tab == IslandTab::Settings { 45.0 } else { 0.0 });
        for i in 0..2 {
            let play_r = self.session_btns[i].play;
            let hovered_play = self
                .cursor_logical
                .map(|(cx, cy)| {
                    (play_r.right - play_r.left) > 1.0 && point_in_rect(cx, cy, play_r)
                })
                .unwrap_or(false);
            let target_scale = if hovered_play {
                if self.cursor_down { 0.92 } else { 1.08 }
            } else {
                1.0
            };
            self.play_scale_springs[i].set_target(target_scale);
        }

        let mut springs_moving = false;
        springs_moving |= self.width_spring.step(dt, speed_mult);
        springs_moving |= self.height_spring.step(dt, speed_mult);
        springs_moving |= self.radius_spring.step(dt, speed_mult);
        // Asymmetric closing: 0.60x speed when shrinking/collapsing for silky settle
        let expand_dt = if self.expand_spring.target < self.expand_spring.value {
            dt * 0.60
        } else {
            dt
        };
        springs_moving |= self.expand_spring.step(expand_dt, speed_mult);
        if self.tab_pill_init {
            springs_moving |= self.tab_pill_x.step(dt, speed_mult);
            springs_moving |= self.tab_pill_w.step(dt, speed_mult);
        }
        springs_moving |= self.gear_rot_spring.step(dt, speed_mult);
        springs_moving |= self.play_scale_springs[0].step(dt, speed_mult);
        springs_moving |= self.play_scale_springs[1].step(dt, speed_mult);

        self.sync_caches(media, controller);
        let need_expanded_data = mode == IslandMode::Expanded || self.expand_spring.value > 0.05;
        let (shelf_items, shelf_drag_over, vault_items) = if need_expanded_data {
            let (si, drag) = shelf.snapshot();
            let (vi, _) = shelf.vault_snapshot();
            self.sync_shelf_icons(&si, &vi);
            self.sync_app_icons(&hud.app_sessions());
            self.sync_clip_thumbs(clipboard);
            (si, drag, vi)
        } else {
            (Vec::new(), false, Vec::new())
        };

        self.sync_geometry_config(config);
        self.hud_vol_bar_rect = D2D_RECT_F::default();

        // Unified 2-color palette resolved from user's Accent Mode + optional Gradient override
        let album_pair = media
            .sessions
            .iter()
            .find(|s| s.is_playing && s.art_version != 0)
            .or_else(|| media.sessions.iter().find(|s| s.art_version != 0))
            .and_then(|s| self.art_colors.get(&s.art_version).copied())
            .unwrap_or((DEFAULT_ACCENT, DEFAULT_SECONDARY));

        let (mut target_primary, mut target_secondary) = match config.accent_mode.as_str() {
            "wallpaper" => {
                let wr = (self.backdrop_color.r * 1.45 + 0.18).clamp(0.28, 1.0);
                let wg = (self.backdrop_color.g * 1.45 + 0.18).clamp(0.28, 1.0);
                let wb = (self.backdrop_color.b * 1.45 + 0.20).clamp(0.32, 1.0);
                (
                    D2D1_COLOR_F { r: wr, g: wg, b: wb, a: 1.0 },
                    D2D1_COLOR_F {
                        r: (wb * 0.8 + 0.2).min(1.0),
                        g: (wr * 0.8 + 0.2).min(1.0),
                        b: (wg * 0.8 + 0.2).min(1.0),
                        a: 1.0,
                    },
                )
            }
            "windows" => {
                if now.duration_since(self.win_accent_cache.1).as_secs() >= 4 {
                    self.win_accent_cache = (windows_system_accent_rgb(), now);
                }
                let (r, g, b) = self.win_accent_cache.0;
                let c1 = D2D1_COLOR_F {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                };
                let c2 = D2D1_COLOR_F {
                    r: (c1.r * 0.75 + 0.25).min(1.0),
                    g: (c1.g * 0.75 + 0.25).min(1.0),
                    b: (c1.b * 0.85 + 0.15).min(1.0),
                    a: 1.0,
                };
                (c1, c2)
            }
            "custom" => {
                let (r, g, b) = config.custom_accent;
                let c1 = D2D1_COLOR_F {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                };
                (c1, album_pair.1)
            }
            _ => album_pair,
        };

        if let Some(((r1, g1, b1), (r2, g2, b2))) = config.active_gradient_colors() {
            if matches!(config.gradient_target, 2 | 3) {
                target_primary = D2D1_COLOR_F { r: r1, g: g1, b: b1, a: 1.0 };
                target_secondary = D2D1_COLOR_F { r: r2, g: g2, b: b2, a: 1.0 };
            }
        }
        let blend = (dt * 5.5).clamp(0.04, 1.0);
        self.current_accent.r += (target_primary.r - self.current_accent.r) * blend;
        self.current_accent.g += (target_primary.g - self.current_accent.g) * blend;
        self.current_accent.b += (target_primary.b - self.current_accent.b) * blend;
        self.current_secondary.r += (target_secondary.r - self.current_secondary.r) * blend;
        self.current_secondary.g += (target_secondary.g - self.current_secondary.g) * blend;
        self.current_secondary.b += (target_secondary.b - self.current_secondary.b) * blend;
        let palette_diff = (target_primary.r - self.current_accent.r).abs()
            + (target_primary.g - self.current_accent.g).abs()
            + (target_primary.b - self.current_accent.b).abs()
            + (target_secondary.r - self.current_secondary.r).abs()
            + (target_secondary.g - self.current_secondary.g).abs()
            + (target_secondary.b - self.current_secondary.b).abs();
        if palette_diff > 0.02 {
            springs_moving = true;
        }
        unsafe {
            self.accent_brush.SetColor(&self.current_accent);
        }

        let viz_needed = media.any_playing() || (mode == IslandMode::Expanded && tab == IslandTab::Audio);
        self.audio_viz.set_active(viz_needed);
        let live_bands = if media.any_playing() {
            self.audio_viz.bands()
        } else {
            [0.0; 5]
        };
        let bass_energy = (live_bands[0] * 0.65 + live_bands[1] * 0.35).clamp(0.0, 1.0);

        // Update Living Idle Eyes state machine (15s/30s/1m idle -> curious/sleepy/greeting)
        {
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            let low_battery = hud
                .power()
                .map(|(chg, pct)| !chg && pct <= 20)
                .unwrap_or(false);
            let high_load = self.sysmon.is_high_load();
            let eye_ctx = EyeContext {
                can_show: mode == IslandMode::Idle && hud_banner.is_none(),
                idle_threshold_secs: config.idle_eyes_secs,
                follow_mouse: config.eye_follow_mouse,
                music_playing: media.any_playing(),
                bass_energy,
                low_battery,
                high_load,
                notch_center_screen_x: (wr.left + wr.right) as f32 * 0.5,
                notch_top_screen_y: wr.top as f32,
                dpi_scale: self.dpi_scale,
            };
            if config.eye_notif_react
                && matches!(
                    hud_banner.as_ref().map(|b| &b.kind),
                    Some(HudKind::Notification { .. })
                )
            {
                self.eyes.on_notification();
            }
            self.eyes.update(dt, eye_ctx);
        }

        let w = self.width_spring.value;
        let h = self.height_spring.value;
        let floating_pill = config.notch_style == 1;
        let r = self.radius_spring.value.min(h * 0.48);
        let ear = if floating_pill {
            0.0
        } else {
            14.0f32.min(h * 0.45)
        };
        let left = self.notch_left_for_w(w);
        let top = if floating_pill { 6.0 } else { 0.0 };

        // Sample live screen color behind/around the notch every 1500ms (only when frost > 10%)
        // to avoid frequent DWM GPU-to-CPU stalls from GetPixel.
        if config.frost_level >= 10
            && now.duration_since(self.last_backdrop_sample).as_millis() >= 1500
        {
            self.last_backdrop_sample = now;
            if let Some(sampled) = self.sample_backdrop_color(left, w, h) {
                self.target_backdrop = sampled;
            }
        }
        let bg_blend = (dt * 4.5).clamp(0.04, 1.0);
        self.backdrop_color.r += (self.target_backdrop.r - self.backdrop_color.r) * bg_blend;
        self.backdrop_color.g += (self.target_backdrop.g - self.backdrop_color.g) * bg_blend;
        self.backdrop_color.b += (self.target_backdrop.b - self.backdrop_color.b) * bg_blend;
        let bg_diff = (self.target_backdrop.r - self.backdrop_color.r).abs()
            + (self.target_backdrop.g - self.backdrop_color.g).abs()
            + (self.target_backdrop.b - self.backdrop_color.b).abs();
        if bg_diff > 0.015 {
            springs_moving = true;
        }

        let expand_t = self.expand_spring.value.clamp(0.0, 1.0);
        let (compact_alpha, expand_alpha) = compute_morph_alphas(expand_t);
        let slide_y = (1.0 - expand_alpha) * -10.0;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let geo_key = [
                (left * 10.0).round() as i32,
                (top * 10.0_f32).round() as i32,
                (w * 10.0).round() as i32,
                (h * 10.0).round() as i32,
                (ear * 10.0).round() as i32,
                (r * 10.0).round() as i32,
                if floating_pill { 1 } else { 0 },
            ];
            let notch_geo_res = match &self.cached_fill_geo {
                Some((k, g)) if *k == geo_key => Ok(g.clone()),
                _ => {
                    let res = self.build_notch_geometry(left, top, w, h, ear, r, floating_pill, true);
                    if let Ok(ref g) = res {
                        self.cached_fill_geo = Some((geo_key, g.clone()));
                    }
                    res
                }
            };
            if let Ok(notch_geo) = notch_geo_res {
                self.draw_frosted_base(&notch_geo, left, top, w, h, config);

                // Tight layer bounds strictly around the notch pill (~28x smaller area when Idle)
                let tight_bounds = D2D_RECT_F {
                    left: (left - ear - 2.0).max(0.0),
                    top: (top - 2.0).max(0.0),
                    right: (left + w + ear + 2.0).min(CANVAS_LOGICAL_W),
                    bottom: (top + h + 2.0).min(CANVAS_LOGICAL_H),
                };

                // Clip all interior content strictly inside the living notch geometry
                let pushed_clip = if let Ok(notch_mask) = notch_geo.cast::<ID2D1Geometry>() {
                    let mut clip_params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: tight_bounds,
                        geometricMask: ManuallyDrop::new(Some(notch_mask)),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    self.d2d_ctx.PushLayer(&clip_params, None);
                    ManuallyDrop::drop(&mut clip_params.geometricMask);
                    true
                } else {
                    false
                };

                // Subtle dual-tone ambient glow radiating from the cover's palette
                if (media.has_session() || config.active_gradient_colors().is_some())
                    && config.ambient_glow > 0
                {
                    self.draw_ambient_glow(left, top, w, h, bass_energy, config.ambient_glow);
                }

                // Crisp 1 px inner top specular rim highlight (Apple Liquid Glass depth)
                self.draw_specular_top_rim(left, top, w, h, r, floating_pill, config);

                let priv_state = hud.privacy_state();

                if compact_alpha > 0.02 {
                    let pushed_compact = compact_alpha < 0.99;
                    if pushed_compact {
                        let fade_params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: tight_bounds,
                            geometricMask: ManuallyDrop::new(None),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: compact_alpha,
                            opacityBrush: ManuallyDrop::new(None),
                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                        };
                        self.d2d_ctx.PushLayer(&fade_params, None);
                    }
                    if mode == IslandMode::Hud {
                        let active_dl = hud.active_download();
                        if let Some(ref banner) = hud_banner {
                            self.active_btn_groups = 0;
                            self.draw_hud(&banner.kind, config, left, top, w, h);
                        } else {
                            self.active_btn_groups = 0;
                            self.draw_idle_with_eyes(
                                left,
                                top,
                                w,
                                h,
                                media.any_playing(),
                                bass_energy,
                                hud.mic_state(),
                                &priv_state,
                                active_dl.as_ref(),
                                config,
                                now,
                            );
                        }
                    } else if mode == IslandMode::TrackToast && media.has_session() {
                        self.active_btn_groups = 0;
                        self.draw_track_toast(media, left, top, w, h, now);
                    } else if let Some((sub_txt, is_cc, karaoke_fill)) = {
                        if let Some(ref cc) = self.caption_text {
                            if self.captions_enabled && !cc.trim().is_empty() {
                                Some((cc.trim().to_string(), true, None))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                        .or_else(|| {
                            if self.lyrics_panel_open {
                                if let Some(s0) = media
                                    .sessions
                                    .iter()
                                    .find(|s| s.is_playing)
                                    .or_else(|| media.sessions.first())
                                {
                                    let pos_ms = (s0.current_position_ticks() / 10_000
                                        + self.lyrics_offset_ms)
                                        .max(0) as u64;
                                    if let crate::lyrics::LyricsData::Synced(ref lines) =
                                        self.lyrics_data
                                    {
                                        if let Some(idx) =
                                            crate::lyrics::active_line_index(lines, pos_ms)
                                        {
                                            let line = lines[idx].text.trim();
                                            if !line.is_empty() {
                                                let end_ms = lines
                                                    .get(idx + 1)
                                                    .map(|n| n.time_ms)
                                                    .unwrap_or_else(|| {
                                                        ((s0.end_ticks.max(0) / 10_000) as u64)
                                                            .max(lines[idx].time_ms + 3000)
                                                    });
                                                let span = end_ms.saturating_sub(lines[idx].time_ms).max(400) as f32;
                                                let kf = (pos_ms.saturating_sub(lines[idx].time_ms) as f32 / span).clamp(0.0, 1.0);
                                                return Some((line.to_string(), false, Some(kf)));
                                            }
                                        }
                                    }
                                }
                            }
                            None
                        })
                    } {
                        self.active_btn_groups = 0;
                        let badge_x = left + 12.0;
                        let badge_w = if is_cc { 26.0 } else { 18.0 };
                        let mut right_pad = 16.0;
                        let has_priv = config.privacy_dots
                            && (priv_state.cam_in_use || priv_state.mic_in_use);
                        if has_priv {
                            right_pad = 26.0;
                        }
                        let exact_text_w = self.measure_text_width(&sub_txt, &self.title_format);
                        let chrome_w = 12.0 + badge_w + 4.0 + right_pad + 14.0;
                        let sf = self.cur_scale_factor().max(0.5);
                        let max_target_px = (CANVAS_LOGICAL_W - 28.0).min(540.0);
                        let target_px = (chrome_w + exact_text_w).clamp(240.0 * sf, max_target_px);
                        self.inline_sub_width = target_px / sf;
                        self.width_spring.set_target(target_px);

                        // Left badge inside the notch (CC dot or ♪ note)
                        let badge_r = D2D_RECT_F {
                            left: badge_x,
                            top,
                            right: badge_x + badge_w,
                            bottom: top + h,
                        };
                        if is_cc {
                            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                                r: 0.24,
                                g: 0.90,
                                b: 0.62,
                                a: 1.0,
                            });
                            self.draw_glyph_colored("CC", badge_r, &self.eq_bar_brush);
                        } else {
                            self.draw_glyph_colored("♪", badge_r, &self.accent_brush);
                        }

                        // Right privacy dot if active (same as idle)
                        if has_priv {
                            let _ = self.draw_privacy_dots(left + w - 12.0, top + h * 0.5, &priv_state);
                        }

                        let text_l = badge_x + badge_w + 4.0;
                        let text_r = (left + w - right_pad).max(text_l + 20.0);
                        let tr = D2D_RECT_F {
                            left: text_l,
                            top,
                            right: text_r,
                            bottom: top + h,
                        };
                        if self.sub_anim_text != sub_txt {
                            self.sub_anim_prev = std::mem::replace(&mut self.sub_anim_text, sub_txt.clone());
                            self.sub_anim_since = now;
                        }
                        let spd_pct = config.active_lyrics_speed_pct();
                        let anim_dur = Self::lyrics_anim_duration(
                            config.lyrics_anim_style,
                            spd_pct,
                        );
                        let elapsed = now.duration_since(self.sub_anim_since).as_secs_f32();
                        let progress = (elapsed / anim_dur).clamp(0.0, 1.0);
                        let prev_opt = if self.sub_anim_prev.is_empty() {
                            None
                        } else {
                            Some(self.sub_anim_prev.as_str())
                        };

                        // Only marquee when the exact measured text truly overflows the maximum pill width
                        let target_box_w = (max_target_px - (12.0 + badge_w + 4.0 + right_pad)).max(40.0);
                        let box_w = (text_r - text_l).max(20.0);
                        let spring_settled = (self.width_spring.value - self.width_spring.target).abs() < 3.0;
                        let use_marquee = exact_text_w > target_box_w + 4.0 && spring_settled && exact_text_w > box_w + 4.0;
                        let mut draw_r = tr;
                        self.sub_marquee_active = use_marquee;
                        self.lyrics_karaoke_active = config.lyrics_anim_style == 5;
                        if use_marquee {
                            let overflow = (exact_text_w - box_w + 4.0).max(0.0);
                            let pause_start = 1.0_f32;
                            let pause_end = 1.2_f32;
                            let speed_px = (38.0 * (spd_pct as f32 / 100.0)).clamp(16.0, 130.0);
                            let scroll_dur = overflow / speed_px;
                            let cycle = pause_start + scroll_dur + pause_end + scroll_dur;
                            let ct = elapsed % cycle;
                            let dx = if ct <= pause_start {
                                0.0
                            } else if ct <= pause_start + scroll_dur {
                                -((ct - pause_start) / scroll_dur) * overflow
                            } else if ct <= pause_start + scroll_dur + pause_end {
                                -overflow
                            } else {
                                -(1.0 - (ct - pause_start - scroll_dur - pause_end) / scroll_dur) * overflow
                            };
                            draw_r = D2D_RECT_F {
                                left: text_l + dx,
                                top,
                                right: text_l + dx + exact_text_w + 32.0,
                                bottom: top + h,
                            };
                            let _ = self.title_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                            let _ = self.title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                        } else {
                            let _ = self.title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                        }

                        let k_fill = karaoke_fill.unwrap_or(progress);
                        self.d2d_ctx.PushAxisAlignedClip(&tr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        self.draw_animated_text_line(
                            &sub_txt,
                            prev_opt,
                            draw_r,
                            &self.title_format,
                            progress,
                            k_fill,
                            config.lyrics_anim_style,
                            exact_text_w,
                        );
                        self.d2d_ctx.PopAxisAlignedClip();
                        if use_marquee {
                            let _ = self.title_format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                        }
                        let _ = self.title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    } else {
                        self.inline_sub_width = 0.0;
                        self.sub_marquee_active = false;
                        self.lyrics_karaoke_active = false;
                        self.sub_anim_text.clear();
                        self.sub_anim_prev.clear();
                        self.active_btn_groups = 0;
                        let active_dl = hud.active_download();
                        self.draw_idle_with_eyes(
                            left,
                            top,
                            w,
                            h,
                            media.any_playing(),
                            bass_energy,
                            hud.mic_state(),
                            &priv_state,
                            active_dl.as_ref(),
                            config,
                            now,
                        );
                    }
                    if pushed_compact {
                        self.d2d_ctx.PopLayer();
                    }
                }

                if expand_alpha > 0.02 {
                    let pushed_expand = expand_alpha < 0.99;
                    if pushed_expand {
                        let fade_params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: tight_bounds,
                            geometricMask: ManuallyDrop::new(None),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: expand_alpha.max(0.01),
                            opacityBrush: ManuallyDrop::new(None),
                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                        };
                        self.d2d_ctx.PushLayer(&fade_params, None);
                    }
                    // Render expanded content at its stable full-expanded dimensions (clipped by
                    // the outer morphing notch mask) so clock/weather/battery never crush or collide during collapse.
                    let layout_w = w.max(self.last_expanded_w);
                    let layout_h = h.max(self.last_expanded_h);
                    let layout_left = left + (w - layout_w) * 0.5;
                    self.draw_expanded(
                        media,
                        &shelf_items,
                        &vault_items,
                        shelf_drag_over,
                        hud,
                        clipboard,
                        config,
                        copied_id,
                        tab,
                        layout_left,
                        top + slide_y,
                        layout_w,
                        layout_h,
                        now,
                    );
                    if pushed_expand {
                        self.d2d_ctx.PopLayer();
                    }
                }

                if pushed_clip {
                    self.d2d_ctx.PopLayer();
                }
                let border_geo_res = match &self.cached_border_geo {
                    Some((k, g)) if *k == geo_key => Ok(g.clone()),
                    _ => {
                        let res = self.build_notch_geometry(left, top, w, h, ear, r, floating_pill, false);
                        if let Ok(ref g) = res {
                            self.cached_border_geo = Some((geo_key, g.clone()));
                        }
                        res
                    }
                };
                if let Ok(border_geo) = border_geo_res {
                    self.draw_ambient_border(
                        &border_geo,
                        left,
                        top,
                        w,
                        h,
                        bass_energy,
                        media.has_session(),
                        config,
                    );
                }

                // Live FPS counter + optional In-App Debug HUD Overlay pill floating cleanly below the notch
                self.debug_hud_active = config.debug_hud_enabled;
                self.fps_frames = self.fps_frames.saturating_add(1);
                let fps_el = now.duration_since(self.fps_window_start).as_secs_f32();
                if fps_el >= 0.5 {
                    self.measured_fps = ((self.fps_frames as f32 / fps_el).round() as u32).min(999);
                    self.fps_frames = 0;
                    self.fps_window_start = now;
                }
                if config.debug_hud_enabled {
                    let (errs, warns) = crate::logger::error_and_warn_counts();
                    let hud_txt = format!(
                        "DEV · {}Hz · {} FPS · {} ERR · {} WRN · v{}",
                        self.active_refresh_hz.max(24),
                        self.measured_fps,
                        errs,
                        warns,
                        env!("CARGO_PKG_VERSION")
                    );
                    let dw = 342.0_f32;
                    let dh = 20.0_f32;
                    let cx = left + w * 0.5;
                    let dtop = (top + h + 4.0).min(CANVAS_LOGICAL_H - dh - 2.0);
                    let dr = D2D_RECT_F {
                        left: (cx - dw * 0.5).max(4.0),
                        top: dtop,
                        right: (cx + dw * 0.5).min(CANVAS_LOGICAL_W - 4.0),
                        bottom: dtop + dh,
                    };
                    let drr = D2D1_ROUNDED_RECT {
                        rect: dr,
                        radiusX: 10.0,
                        radiusY: 10.0,
                    };
                    self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                        r: 0.05,
                        g: 0.07,
                        b: 0.12,
                        a: 0.90,
                    });
                    self.d2d_ctx.FillRoundedRectangle(&drr, &self.eq_bar_brush);
                    let border_col = if errs > 0 {
                        D2D1_COLOR_F { r: 0.98, g: 0.36, b: 0.36, a: 0.95 }
                    } else {
                        D2D1_COLOR_F { r: 0.22, g: 0.86, b: 0.98, a: 0.92 }
                    };
                    self.eq_bar_brush.SetColor(&border_col);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&drr, &self.eq_bar_brush, 0.85, None);
                    self.draw_glyph_colored(&hud_txt, dr, &self.eq_bar_brush);
                }
            }

            let _ = self.d2d_ctx.EndDraw(None, None);
            let present_t0 = Instant::now();
            let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
            self.last_present_done = Instant::now();
            self.last_present_ms = self.last_present_done.duration_since(present_t0).as_secs_f32() * 1000.0;
        }

        let anim_grad = config.gradient_animated
            && config.active_gradient_colors().is_some()
            && mode == IslandMode::Expanded;
        let sub_anim_dur = Self::lyrics_anim_duration(
            config.lyrics_anim_style,
            config.active_lyrics_speed_pct(),
        ) + 0.02;
        let preview_dur = if config.lyrics_anim_style == 5 {
            (1.8 / (config.active_lyrics_speed_pct() as f32 / 100.0)).clamp(0.5, 4.0)
        } else {
            sub_anim_dur
        };
        let lyric_anim_active = (config.lyrics_anim_style != 4
            && (now.duration_since(self.sub_anim_since).as_secs_f32() < sub_anim_dur
                || now.duration_since(self.lyrics_anim_since).as_secs_f32() < sub_anim_dur
                || now.duration_since(self.preview_anim_since).as_secs_f32() < preview_dur))
            || self.sub_marquee_active
            || self.lyrics_karaoke_active;
        (
            springs_moving || lyric_anim_active,
            media.any_playing()
                || anim_grad
                || mode == IslandMode::TrackToast
                || hud_banner.is_some()
                || hud.active_download().is_some()
                || self.eyes.is_animating()
                || copied_id.is_some()
                || (mode == IslandMode::Expanded
                    && matches!(tab, IslandTab::Clock | IslandTab::Console)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn build_notch_geometry(
        &self,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        ear: f32,
        r: f32,
        floating_pill: bool,
        closed: bool,
    ) -> Result<ID2D1PathGeometry> {
        let path = self.d2d_factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let right = left + w;
        let bot = top + h;

        if floating_pill {
            // iPhone Dynamic Island floating capsule: all 4 corners smoothly rounded at `top`
            let cr = r.min(h * 0.49).min(w * 0.49);
            let k = 0.55228475 * cr;
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: left + cr,
                    y: top,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: right - cr,
                y: top,
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: right - cr + k,
                    y: top,
                },
                point2: D2D_POINT_2F {
                    x: right,
                    y: top + cr - k,
                },
                point3: D2D_POINT_2F {
                    x: right,
                    y: top + cr,
                },
            });
            sink.AddLine(D2D_POINT_2F {
                x: right,
                y: bot - cr,
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: right,
                    y: bot - cr + k,
                },
                point2: D2D_POINT_2F {
                    x: right - cr + k,
                    y: bot,
                },
                point3: D2D_POINT_2F {
                    x: right - cr,
                    y: bot,
                },
            });
            sink.AddLine(D2D_POINT_2F {
                x: left + cr,
                y: bot,
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: left + cr - k,
                    y: bot,
                },
                point2: D2D_POINT_2F {
                    x: left,
                    y: bot - cr + k,
                },
                point3: D2D_POINT_2F {
                    x: left,
                    y: bot - cr,
                },
            });
            sink.AddLine(D2D_POINT_2F {
                x: left,
                y: top + cr,
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: left,
                    y: top + cr - k,
                },
                point2: D2D_POINT_2F {
                    x: left + cr - k,
                    y: top,
                },
                point3: D2D_POINT_2F {
                    x: left + cr,
                    y: top,
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            return Ok(path.into());
        }

        sink.BeginFigure(
            D2D_POINT_2F {
                x: left - ear,
                y: top,
            },
            if closed {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
        // Top-left concave Bezier ear (attached living notch curve)
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: D2D_POINT_2F {
                x: left - ear * 0.35,
                y: top,
            },
            point2: D2D_POINT_2F {
                x: left,
                y: top + ear * 0.35,
            },
            point3: D2D_POINT_2F {
                x: left,
                y: top + ear,
            },
        });
        sink.AddLine(D2D_POINT_2F {
            x: left,
            y: bot - r,
        });
        // Bottom-left convex corner
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: D2D_POINT_2F {
                x: left,
                y: bot - r * 0.45,
            },
            point2: D2D_POINT_2F {
                x: left + r * 0.45,
                y: bot,
            },
            point3: D2D_POINT_2F {
                x: left + r,
                y: bot,
            },
        });
        sink.AddLine(D2D_POINT_2F {
            x: right - r,
            y: bot,
        });
        // Bottom-right convex corner
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: D2D_POINT_2F {
                x: right - r * 0.45,
                y: bot,
            },
            point2: D2D_POINT_2F {
                x: right,
                y: bot - r * 0.45,
            },
            point3: D2D_POINT_2F {
                x: right,
                y: bot - r,
            },
        });
        sink.AddLine(D2D_POINT_2F {
            x: right,
            y: top + ear,
        });
        // Top-right concave Bezier ear
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: D2D_POINT_2F {
                x: right,
                y: top + ear * 0.35,
            },
            point2: D2D_POINT_2F {
                x: right + ear * 0.35,
                y: top,
            },
            point3: D2D_POINT_2F {
                x: right + ear,
                y: top,
            },
        });
        sink.EndFigure(if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        });
        sink.Close()?;
        Ok(path.into())
    }

    /// Samples 6 screen pixels right outside the notch's edges to adapt the frosted-ice base
    /// to whatever wallpaper or window sits behind the island.
    fn sample_backdrop_color(&self, left: f32, w: f32, _h: f32) -> Option<D2D1_COLOR_F> {
        unsafe {
            let mut wr = RECT::default();
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return None;
            }
            let hdc = GetDC(None);
            if hdc.is_invalid() {
                return None;
            }

            let s = self.dpi_scale;
            let px_left = wr.left + ((left - 18.0) * s) as i32;
            let px_right = wr.left + ((left + w + 18.0) * s) as i32;
            let px_top = wr.top + (14.0 * s) as i32;

            // Sample 2 edge points instead of 6 (3x fewer DWM readbacks)
            let pts = [(px_left, px_top), (px_right, px_top)];

            let mut r_sum = 0.0f32;
            let mut g_sum = 0.0f32;
            let mut b_sum = 0.0f32;
            let mut count = 0.0f32;

            for (x, y) in pts {
                let cr = GetPixel(hdc, x, y).0;
                if cr != 0xFFFF_FFFF {
                    r_sum += (cr & 0xFF) as f32 / 255.0;
                    g_sum += ((cr >> 8) & 0xFF) as f32 / 255.0;
                    b_sum += ((cr >> 16) & 0xFF) as f32 / 255.0;
                    count += 1.0;
                }
            }
            let _ = ReleaseDC(None, hdc);

            if count < 1.0 {
                return None;
            }
            Some(D2D1_COLOR_F {
                r: (r_sum / count).clamp(0.0, 1.0),
                g: (g_sum / count).clamp(0.0, 1.0),
                b: (b_sum / count).clamp(0.0, 1.0),
                a: 1.0,
            })
        }
    }

    /// Renders an Apple Liquid Glass dark-vibrancy base tinted gently by the live screen backdrop,
    /// with dynamic WCAG AA backdrop-luminance contrast clamping, restrained optical depth sheen,
    /// and micro-frost crystalline grain.
    unsafe fn draw_frosted_base(
        &self,
        notch_geo: &ID2D1PathGeometry,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        config: &AppConfig,
    ) {
        let frost = (config.frost_level as f32 / 100.0).clamp(0.0, 1.0);
        let (mut top_col, mut bot_col) =
            compute_liquid_glass_base(self.backdrop_color, config.frost_level);

        // Optional subtle colorful glass gradient tint (when target = Cam or Tümü), clamped to preserve WCAG AA
        if matches!(config.gradient_target, 1 | 3) {
            if let Some(((r1, g1, b1), (r2, g2, b2))) = config.active_gradient_colors() {
                top_col.r = (top_col.r * 0.80 + r1 * 0.14).min(0.24);
                top_col.g = (top_col.g * 0.80 + g1 * 0.14).min(0.24);
                top_col.b = (top_col.b * 0.80 + b1 * 0.16).min(0.28);
                bot_col.r = (bot_col.r * 0.80 + r2 * 0.12).min(0.20);
                bot_col.g = (bot_col.g * 0.80 + g2 * 0.12).min(0.20);
                bot_col.b = (bot_col.b * 0.80 + b2 * 0.14).min(0.24);
            }
        }

        let base_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: top_col,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: bot_col,
            },
        ];

        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &base_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: left, y: top },
                endPoint: D2D_POINT_2F {
                    x: left,
                    y: top + h,
                },
            };
            if let Ok(brush) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                self.d2d_ctx.FillGeometry(notch_geo, &brush, None);
            } else {
                self.d2d_ctx.FillGeometry(notch_geo, &self.bg_brush, None);
            }
        } else {
            self.d2d_ctx.FillGeometry(notch_geo, &self.bg_brush, None);
        }

        // Restrained Liquid Glass top optical depth sheen (never washes out white text on bright wallpapers)
        let sheen_scale = (1.0 - (frost - 0.72).max(0.0) * 1.4).clamp(0.35, 1.0);
        let sheen_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 0.94,
                    g: 0.97,
                    b: 1.0,
                    a: 0.085 * sheen_scale,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.22,
                color: D2D1_COLOR_F {
                    r: 0.90,
                    g: 0.95,
                    b: 1.0,
                    a: 0.015 * sheen_scale,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.86,
                color: D2D1_COLOR_F {
                    r: 0.88,
                    g: 0.94,
                    b: 1.0,
                    a: 0.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 0.94,
                    g: 0.97,
                    b: 1.0,
                    a: 0.045 * sheen_scale,
                },
            },
        ];
        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &sheen_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: left + w * 0.25,
                    y: top,
                },
                endPoint: D2D_POINT_2F {
                    x: left + w * 0.50,
                    y: top + h,
                },
            };
            if let Ok(sheen) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                self.d2d_ctx.FillGeometry(notch_geo, &sheen, None);
            }
        }

        // Micro-frost crystalline grain overlay (present across frosted presets, silent on near-pure OLED)
        if config.frost_level >= 15 && config.frost_level <= 92 {
            if let Some(ref noise_brush) = self.frost_noise_brush {
                self.d2d_ctx.FillGeometry(notch_geo, noise_brush, None);
            }
        }
    }

    /// Draws the signature Apple Liquid Glass `1.0 px` inner top specular rim highlight
    /// (`rgba(255,255,255, 0.16..0.22)` fading gracefully toward left/right edges).
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_specular_top_rim(
        &self,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        r: f32,
        floating_pill: bool,
        config: &AppConfig,
    ) {
        let rim_scale = (config.border_glow as f32 / 70.0).clamp(0.25, 1.25);
        let peak_a = (0.20 * rim_scale).clamp(0.10, 0.24);
        let inset = if floating_pill {
            (r * 0.65).clamp(6.0, w * 0.25)
        } else {
            4.0
        };
        let x0 = left + inset;
        let x1 = (left + w - inset).max(x0 + 8.0);
        let y_top = top + 0.75;

        let rim_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: peak_a * 0.12,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.18,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: peak_a,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.82,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: peak_a,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: peak_a * 0.12,
                },
            },
        ];
        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &rim_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: x0, y: y_top },
                endPoint: D2D_POINT_2F { x: x1, y: y_top },
            };
            if let Ok(br) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x: x0, y: y_top },
                    D2D_POINT_2F { x: x1, y: y_top },
                    &br,
                    1.0,
                    None,
                );
            }
        }

        // Subtle inner bottom catchlight on expanded glass panels
        if h >= 90.0 {
            let bx0 = left + r.clamp(8.0, w * 0.25);
            let bx1 = (left + w - r.clamp(8.0, w * 0.25)).max(bx0 + 8.0);
            let y_bot = top + h - 0.85;
            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.07 * rim_scale).clamp(0.03, 0.10),
            });
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F { x: bx0, y: y_bot },
                D2D_POINT_2F { x: bx1, y: y_bot },
                &self.eq_bar_brush,
                1.0,
                None,
            );
        }
    }

    unsafe fn draw_ambient_glow(
        &self,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        bass: f32,
        ambient_pct: u8,
    ) {
        let scale = (ambient_pct as f32 / 75.0).clamp(0.0, 1.5);
        let primary_alpha = ((0.24 + bass * 0.08) * scale).min(0.46);
        let secondary_alpha = ((0.16 + bass * 0.06) * scale).min(0.34);

        let stops1 = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: self.current_accent.r,
                    g: self.current_accent.g,
                    b: self.current_accent.b,
                    a: primary_alpha,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: self.current_accent.r,
                    g: self.current_accent.g,
                    b: self.current_accent.b,
                    a: 0.0,
                },
            },
        ];
        if let Ok(sc1) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &stops1,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props1 = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: left + (w * 0.24).min(96.0),
                    y: top + h * 0.42,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: w * 0.58,
                radiusY: h * 1.15,
            };
            if let Ok(brush1) = self.d2d_ctx.CreateRadialGradientBrush(&props1, None, &sc1) {
                let rect = D2D_RECT_F {
                    left: left - 16.0,
                    top,
                    right: left + w + 16.0,
                    bottom: top + h,
                };
                self.d2d_ctx.FillRectangle(&rect, &brush1);
            }
        }

        let stops2 = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: self.current_secondary.r,
                    g: self.current_secondary.g,
                    b: self.current_secondary.b,
                    a: secondary_alpha,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: self.current_secondary.r,
                    g: self.current_secondary.g,
                    b: self.current_secondary.b,
                    a: 0.0,
                },
            },
        ];
        if let Ok(sc2) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &stops2,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props2 = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: left + w - (w * 0.22).min(96.0),
                    y: top + h * 0.56,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: w * 0.52,
                radiusY: h * 1.05,
            };
            if let Ok(brush2) = self.d2d_ctx.CreateRadialGradientBrush(&props2, None, &sc2) {
                let rect = D2D_RECT_F {
                    left: left - 16.0,
                    top,
                    right: left + w + 16.0,
                    bottom: top + h,
                };
                self.d2d_ctx.FillRectangle(&rect, &brush2);
            }
        }
    }

    /// Draws a refined Apple Liquid Glass bevel edge: subtle dark contact shadow for separation
    /// on light wallpapers, optional pastel-tinted ice glow, and a crisp frosted-white specular rim.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_ambient_border(
        &self,
        notch_geo: &ID2D1PathGeometry,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        bass: f32,
        has_media: bool,
        config: &AppConfig,
    ) {
        let glow_scale = (config.border_glow as f32 / 70.0).clamp(0.0, 1.5);
        if glow_scale <= 0.01 {
            return;
        }
        let props_vert = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: left, y: top },
            endPoint: D2D_POINT_2F {
                x: left,
                y: top + h,
            },
        };

        // 1. Soft dark contact shadow so frosted glass reads crisply even on light wallpapers
        let shadow_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: (0.14 * glow_scale).min(0.26),
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: (0.28 * glow_scale).min(0.42),
                },
            },
        ];
        if let Ok(sc_sh) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &shadow_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            if let Ok(sh_brush) = self
                .d2d_ctx
                .CreateLinearGradientBrush(&props_vert, None, &sc_sh)
            {
                self.d2d_ctx.DrawGeometry(notch_geo, &sh_brush, 3.6, None);
            }
        }

        let bass_pulse = if config.audio_reactive_border {
            bass
        } else {
            0.0
        };

        // 2a. Custom / Preset 2-Color Gradient Border (when active & target = Kenar or Tümü)
        if matches!(config.gradient_target, 0 | 3) {
            if let Some(((r1, g1, b1), (r2, g2, b2))) = config.active_gradient_colors() {
                let phase = if config.gradient_animated {
                    (self.anim_start.elapsed().as_secs_f32() * 1.4).sin() * 0.5 + 0.5
                } else {
                    0.0
                };
                let c_start = D2D1_COLOR_F {
                    r: r1 * (1.0 - phase) + r2 * phase,
                    g: g1 * (1.0 - phase) + g2 * phase,
                    b: b1 * (1.0 - phase) + b2 * phase,
                    a: ((0.76 + bass_pulse * 0.20) * glow_scale).clamp(0.15, 0.98),
                };
                let c_end = D2D1_COLOR_F {
                    r: r2 * (1.0 - phase) + r1 * phase,
                    g: g2 * (1.0 - phase) + g1 * phase,
                    b: b2 * (1.0 - phase) + b1 * phase,
                    a: ((0.76 + bass_pulse * 0.20) * glow_scale).clamp(0.15, 0.98),
                };
                let props_diag = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: left, y: top },
                    endPoint: D2D_POINT_2F {
                        x: left + w,
                        y: top + h,
                    },
                };
                let g_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: c_start,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: c_end,
                    },
                ];
                if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                    &self.d2d_ctx,
                    &g_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    if let Ok(br) = self
                        .d2d_ctx
                        .CreateLinearGradientBrush(&props_diag, None, &sc)
                    {
                        self.d2d_ctx
                            .DrawGeometry(notch_geo, &br, 1.85 + bass_pulse * 0.85, None);
                        return;
                    }
                }
            }
        }

        // 2b. Delicate pastel-ice refraction halo (when pastel_border is enabled)
        if (has_media || config.accent_mode != "album") && config.pastel_border {
            let pa = ((0.18 + bass_pulse * 0.16) * glow_scale).clamp(0.0, 0.50);
            let p1 = D2D1_COLOR_F {
                r: 0.70 + self.current_accent.r * 0.30,
                g: 0.74 + self.current_accent.g * 0.26,
                b: 0.78 + self.current_accent.b * 0.22,
                a: pa,
            };
            let p2 = D2D1_COLOR_F {
                r: 0.70 + self.current_secondary.r * 0.30,
                g: 0.74 + self.current_secondary.g * 0.26,
                b: 0.78 + self.current_secondary.b * 0.22,
                a: pa,
            };
            let props_horiz = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: left, y: top },
                endPoint: D2D_POINT_2F {
                    x: left + w,
                    y: top + h,
                },
            };
            let pastel_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: p1,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: p2,
                },
            ];
            if let Ok(sc_p) = ID2D1RenderTarget::CreateGradientStopCollection(
                &self.d2d_ctx,
                &pastel_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(p_brush) = self
                    .d2d_ctx
                    .CreateLinearGradientBrush(&props_horiz, None, &sc_p)
                {
                    self.d2d_ctx
                        .DrawGeometry(notch_geo, &p_brush, 2.8 + bass * 0.6, None);
                }
            }
        }

        // 3. Subtle Apple Liquid Glass outer contrast border (1.0 px, rgba(255,255,255, 0.10..0.18))
        let glass_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.18 * glow_scale).clamp(0.08, 0.24),
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.55,
                color: D2D1_COLOR_F {
                    r: 0.95,
                    g: 0.97,
                    b: 1.0,
                    a: (0.11 * glow_scale).clamp(0.05, 0.16),
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.98,
                    b: 1.0,
                    a: ((0.14 + bass_pulse * 0.08) * glow_scale).clamp(0.07, 0.24),
                },
            },
        ];
        if let Ok(sc_g) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &glass_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            if let Ok(g_brush) = self
                .d2d_ctx
                .CreateLinearGradientBrush(&props_vert, None, &sc_g)
            {
                self.d2d_ctx.DrawGeometry(notch_geo, &g_brush, 1.0, None);
                return;
            }
        }
        self.d2d_ctx
            .DrawGeometry(notch_geo, &self.border_brush, 1.0, None);
    }

    unsafe fn draw_hud(
        &mut self,
        kind: &HudKind,
        config: &AppConfig,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        self.hud_screenshot_save_rect = D2D_RECT_F::default();
        self.hud_screenshot_shelf_rect = D2D_RECT_F::default();
        self.hud_screenshot_clip_id = None;
        self.hud_usb_eject_rect = D2D_RECT_F::default();
        self.hud_usb_eject_letter = None;
        self.hud_notif_app_rect = D2D_RECT_F::default();
        self.hud_notif_app_name = None;
        let cy = top + h * 0.5;
        match kind {
            &HudKind::Volume { percent, muted } => {
                let icon_brush = if muted || percent == 0 {
                    &self.subtext_brush
                } else {
                    &self.text_brush
                };
                icons::draw_volume_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    left + 24.0,
                    cy,
                    18.0,
                    percent,
                    muted,
                    icon_brush,
                );

                let bar_left = left + 44.0;
                let bar_right = left + w - 54.0;
                let bar_h = 6.5;
                let bar_rect = D2D_RECT_F {
                    left: bar_left,
                    top: cy - bar_h * 0.5,
                    right: bar_right,
                    bottom: cy + bar_h * 0.5,
                };
                self.hud_vol_bar_rect = bar_rect;
                let track = D2D1_ROUNDED_RECT {
                    rect: bar_rect,
                    radiusX: 3.25,
                    radiusY: 3.25,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&track, &self.btn_bg_brush);

                let ratio = if muted {
                    0.0
                } else {
                    (percent as f32 / 100.0).clamp(0.0, 1.0)
                };
                if ratio > 0.0 {
                    // Alcove-inspired Glow warning above 80% volume
                    let fill_c = if config.hud_glow && percent > 80 {
                        let over = ((percent - 80) as f32 / 20.0).clamp(0.0, 1.0);
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 0.68 - over * 0.42,
                            b: 0.16 + over * 0.08,
                            a: 0.98,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.94,
                            g: 0.97,
                            b: 1.0,
                            a: 0.96,
                        }
                    };
                    self.eq_bar_brush.SetColor(&fill_c);
                    let fill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_left,
                            top: cy - bar_h * 0.5,
                            right: bar_left + ((bar_right - bar_left) * ratio).max(6.5),
                            bottom: cy + bar_h * 0.5,
                        },
                        radiusX: 3.25,
                        radiusY: 3.25,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&fill, &self.eq_bar_brush);
                }

                let pct_text = if muted {
                    String::from(crate::i18n::t("Sessiz", "Muted"))
                } else {
                    format!("%{}", percent)
                };
                let pct_rect = D2D_RECT_F {
                    left: bar_right + 4.0,
                    top,
                    right: left + w - 10.0,
                    bottom: top + h,
                };
                let pct_brush = if muted {
                    &self.subtext_brush
                } else {
                    &self.text_brush
                };
                self.draw_glyph_colored(&pct_text, pct_rect, pct_brush);
            }
            &HudKind::Brightness { percent } => {
                let sun_c = D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.86,
                    b: 0.36,
                    a: 1.0,
                };
                self.eq_bar_brush.SetColor(&sun_c);
                icons::draw_weather_icon(
                    &self.d2d_ctx,
                    left + 24.0,
                    cy,
                    18.0,
                    "☀",
                    &self.eq_bar_brush,
                    &self.text_brush,
                );

                let bar_left = left + 44.0;
                let bar_right = left + w - 54.0;
                let bar_h = 6.5;
                let track = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bar_left,
                        top: cy - bar_h * 0.5,
                        right: bar_right,
                        bottom: cy + bar_h * 0.5,
                    },
                    radiusX: 3.25,
                    radiusY: 3.25,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&track, &self.btn_bg_brush);

                let ratio = (percent as f32 / 100.0).clamp(0.0, 1.0);
                if ratio > 0.0 {
                    let fill_c = D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.90,
                        b: 0.52,
                        a: 0.96,
                    };
                    self.eq_bar_brush.SetColor(&fill_c);
                    let fill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_left,
                            top: cy - bar_h * 0.5,
                            right: bar_left + ((bar_right - bar_left) * ratio).max(6.5),
                            bottom: cy + bar_h * 0.5,
                        },
                        radiusX: 3.25,
                        radiusY: 3.25,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&fill, &self.eq_bar_brush);
                }

                let pct_rect = D2D_RECT_F {
                    left: bar_right + 4.0,
                    top,
                    right: left + w - 10.0,
                    bottom: top + h,
                };
                self.draw_glyph_colored(&format!("%{}", percent), pct_rect, &self.text_brush);
            }
            &HudKind::Power {
                charging,
                percent,
                mins_to_full,
            } => {
                let label_owned = if charging {
                    if percent >= 100 {
                        String::from(crate::i18n::t("Pil Tam Dolu", "Battery Full"))
                    } else if let Some(mins) = mins_to_full {
                        if crate::i18n::is_en() {
                            format!("Charging · {}m left", mins)
                        } else {
                            format!("Şarj · {} kaldı", crate::hud::format_charge_eta_tr(mins))
                        }
                    } else {
                        String::from(crate::i18n::t("Şarj Oluyor", "Charging"))
                    }
                } else {
                    String::from(crate::i18n::t("Pil Modu", "On Battery"))
                };
                let label = label_owned.as_str();
                let tint = if charging {
                    SEMANTIC_GREEN
                } else if percent <= 20 {
                    SEMANTIC_RED
                } else {
                    D2D1_COLOR_F {
                        r: 0.85,
                        g: 0.93,
                        b: 1.0,
                        a: 1.0,
                    }
                };
                self.eq_bar_brush.SetColor(&tint);

                icons::draw_battery_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    left + 26.0,
                    cy,
                    20.0,
                    percent,
                    charging,
                    &self.text_brush,
                    &self.eq_bar_brush,
                );

                let lbl_rect = D2D_RECT_F {
                    left: left + 44.0,
                    top: top + 5.0,
                    right: left + w - 52.0,
                    bottom: top + 24.0,
                };
                self.draw_glyph_colored(label, lbl_rect, &self.text_brush);

                let bar_left = left + 48.0;
                let bar_right = left + w - 56.0;
                let bar_y = top + 30.0;
                let track = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bar_left,
                        top: bar_y,
                        right: bar_right,
                        bottom: bar_y + 4.5,
                    },
                    radiusX: 2.25,
                    radiusY: 2.25,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&track, &self.btn_bg_brush);

                let ratio = (percent as f32 / 100.0).clamp(0.0, 1.0);
                if ratio > 0.0 {
                    let fill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_left,
                            top: bar_y,
                            right: bar_left + ((bar_right - bar_left) * ratio).max(5.0),
                            bottom: bar_y + 4.5,
                        },
                        radiusX: 2.25,
                        radiusY: 2.25,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&fill, &self.eq_bar_brush);
                }

                let pct_rect = D2D_RECT_F {
                    left: bar_right + 4.0,
                    top,
                    right: left + w - 10.0,
                    bottom: top + h,
                };
                self.draw_glyph_colored(&format!("%{}", percent), pct_rect, &self.eq_bar_brush);
            }
            &HudKind::LowBattery { percent } => {
                self.eq_bar_brush.SetColor(&SEMANTIC_RED);
                icons::draw_battery_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    left + 32.0,
                    cy,
                    20.0,
                    percent,
                    false,
                    &self.eq_bar_brush,
                    &self.eq_bar_brush,
                );
                let rect = D2D_RECT_F {
                    left: left + 52.0,
                    top,
                    right: left + w - 16.0,
                    bottom: top + h,
                };
                let low_lbl = if crate::i18n::is_en() {
                    format!("Low Battery  ·  {}%", percent)
                } else {
                    format!("Düşük Pil  ·  %{}", percent)
                };
                self.draw_glyph_colored(&low_lbl, rect, &self.eq_bar_brush);
            }
            &HudKind::KeyLock { label, on } => {
                let icon_brush = if on {
                    self.eq_bar_brush.SetColor(&SEMANTIC_GREEN);
                    &self.eq_bar_brush
                } else {
                    &self.subtext_brush
                };
                icons::draw_capslock_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    left + 44.0,
                    cy,
                    18.0,
                    icon_brush,
                );
                let rect = D2D_RECT_F {
                    left: left + 60.0,
                    top,
                    right: left + w - 18.0,
                    bottom: top + h,
                };
                let text = if on {
                    format!("{label} {}", crate::i18n::t("Açık", "On"))
                } else {
                    format!("{label} {}", crate::i18n::t("Kapalı", "Off"))
                };
                self.draw_glyph_colored(&text, rect, icon_brush);
            }
            &HudKind::Mic { muted } => {
                let c = if muted { SEMANTIC_RED } else { SEMANTIC_GREEN };
                self.eq_bar_brush.SetColor(&c);
                icons::draw_mic_icon(&self.d2d_ctx, left + 44.0, cy, 18.0, muted, &self.eq_bar_brush);
                let rect = D2D_RECT_F {
                    left: left + 60.0,
                    top,
                    right: left + w - 18.0,
                    bottom: top + h,
                };
                let label = if muted {
                    crate::i18n::t("Mikrofon Kapalı", "Microphone Muted")
                } else {
                    crate::i18n::t("Mikrofon Açık", "Microphone Active")
                };
                self.draw_glyph_colored(label, rect, &self.eq_bar_brush);
            }
            &HudKind::Screenshot {
                clip_id,
                width: _,
                height: _,
            } => {
                self.hud_screenshot_clip_id = Some(clip_id);
                let thumb_rect = D2D_RECT_F {
                    left: left + 12.0,
                    top: cy - 14.0,
                    right: left + 54.0,
                    bottom: cy + 14.0,
                };
                let thumb_rr = D2D1_ROUNDED_RECT {
                    rect: thumb_rect,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                if let Some(bmp) = self.clip_thumb_cache.get(&clip_id) {
                    self.d2d_ctx.DrawBitmap(
                        bmp,
                        Some(&thumb_rect),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                } else {
                    self.d2d_ctx
                        .FillRoundedRectangle(&thumb_rr, &self.btn_bg_brush);
                }
                self.d2d_ctx
                    .DrawRoundedRectangle(&thumb_rr, &self.accent_brush, 0.9, None);

                let btn_w = 54.0;
                let btn_h = 22.0;
                let shelf_btn = D2D_RECT_F {
                    left: left + w - 12.0 - btn_w,
                    top: cy - btn_h * 0.5,
                    right: left + w - 12.0,
                    bottom: cy + btn_h * 0.5,
                };
                let save_btn = D2D_RECT_F {
                    left: shelf_btn.left - 5.0 - btn_w,
                    top: cy - btn_h * 0.5,
                    right: shelf_btn.left - 5.0,
                    bottom: cy + btn_h * 0.5,
                };
                self.hud_screenshot_save_rect = save_btn;
                self.hud_screenshot_shelf_rect = shelf_btn;

                let title_r = D2D_RECT_F {
                    left: thumb_rect.right + 8.0,
                    top: top + 6.0,
                    right: save_btn.left - 6.0,
                    bottom: top + 24.0,
                };
                let tw: Vec<u16> = crate::i18n::t("Ekran Görüntüsü", "Screenshot")
                    .encode_utf16()
                    .collect();
                self.d2d_ctx.DrawText(
                    &tw,
                    &self.title_format,
                    &title_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let sub_r = D2D_RECT_F {
                    left: thumb_rect.right + 8.0,
                    top: top + 24.0,
                    right: save_btn.left - 6.0,
                    bottom: top + h - 4.0,
                };
                let sw: Vec<u16> = crate::i18n::t("Panoya kopyalandı", "Copied to clipboard")
                    .encode_utf16()
                    .collect();
                self.d2d_ctx.DrawText(
                    &sw,
                    &self.artist_format,
                    &sub_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                for (r, lbl, accent) in [
                    (save_btn, crate::i18n::t("Kaydet", "Save"), true),
                    (shelf_btn, crate::i18n::t("Rafa At", "Shelf"), false),
                ] {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: btn_h * 0.5,
                        radiusY: btn_h * 0.5,
                    };
                    self.d2d_ctx
                        .FillRoundedRectangle(&rr, self.brush_for_btn(r));
                    self.d2d_ctx.DrawRoundedRectangle(
                        &rr,
                        if accent {
                            &self.accent_brush
                        } else {
                            &self.border_brush
                        },
                        if accent { 0.95 } else { 0.7 },
                        None,
                    );
                    self.draw_glyph_colored(lbl, r, &self.text_brush);
                }
            }
            HudKind::UsbDrive {
                letter,
                label,
                connected,
            } => {
                let tint = if *connected {
                    D2D1_COLOR_F {
                        r: 0.32,
                        g: 0.90,
                        b: 0.60,
                        a: 1.0,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.72,
                        g: 0.76,
                        b: 0.84,
                        a: 1.0,
                    }
                };
                self.eq_bar_brush.SetColor(&tint);
                icons::draw_usb_icon(&self.d2d_ctx, left + 26.0, cy, 18.0, &self.eq_bar_brush);

                let text_right = if *connected {
                    let ej_w = 58.0;
                    let ej_h = 22.0;
                    let ej_r = D2D_RECT_F {
                        left: left + w - 12.0 - ej_w,
                        top: cy - ej_h * 0.5,
                        right: left + w - 12.0,
                        bottom: cy + ej_h * 0.5,
                    };
                    self.hud_usb_eject_rect = ej_r;
                    self.hud_usb_eject_letter = Some(*letter);
                    let ej_rr = D2D1_ROUNDED_RECT {
                        rect: ej_r,
                        radiusX: 11.0,
                        radiusY: 11.0,
                    };
                    self.d2d_ctx
                        .FillRoundedRectangle(&ej_rr, self.brush_for_btn(ej_r));
                    self.d2d_ctx
                        .DrawRoundedRectangle(&ej_rr, &self.accent_brush, 0.95, None);
                    self.draw_glyph_colored(crate::i18n::t("Çıkar", "Eject"), ej_r, &self.text_brush);
                    ej_r.left - 8.0
                } else {
                    left + w - 14.0
                };

                let title_r = D2D_RECT_F {
                    left: left + 44.0,
                    top: top + 5.0,
                    right: text_right,
                    bottom: top + 24.0,
                };
                let title_w: Vec<u16> = format!("{letter}: · {label}").encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &title_w,
                    &self.title_format,
                    &title_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let sub_r = D2D_RECT_F {
                    left: left + 44.0,
                    top: top + 24.0,
                    right: text_right,
                    bottom: top + h - 4.0,
                };
                let sub_str = if *connected {
                    crate::i18n::t("USB Disk Bağlandı", "USB Drive Connected")
                } else {
                    crate::i18n::t("USB Disk Çıkarıldı", "USB Drive Removed")
                };
                let sub_w: Vec<u16> = sub_str.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &sub_w,
                    &self.artist_format,
                    &sub_r,
                    &self.eq_bar_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            HudKind::UsbDevice { name, connected } => {
                let tint = if *connected {
                    D2D1_COLOR_F {
                        r: 0.24,
                        g: 0.90,
                        b: 0.62,
                        a: 1.0,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.98,
                        g: 0.45,
                        b: 0.45,
                        a: 1.0,
                    }
                };
                self.eq_bar_brush.SetColor(&tint);
                icons::draw_usb_icon(&self.d2d_ctx, left + 26.0, cy, 18.0, &self.eq_bar_brush);

                // Crisp right-side USB transport badge
                let badge_w = 38.0;
                let badge_h = 18.0;
                let badge_r = D2D_RECT_F {
                    left: left + w - 12.0 - badge_w,
                    top: cy - badge_h * 0.5,
                    right: left + w - 12.0,
                    bottom: cy + badge_h * 0.5,
                };
                let badge_rr = D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: 9.0,
                    radiusY: 9.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&badge_rr, &self.btn_bg_brush);
                self.d2d_ctx
                    .DrawRoundedRectangle(&badge_rr, &self.eq_bar_brush, 1.0, None);
                self.draw_glyph_colored("USB", badge_r, &self.eq_bar_brush);

                let text_right = badge_r.left - 8.0;
                let title_r = D2D_RECT_F {
                    left: left + 44.0,
                    top: top + 5.0,
                    right: text_right,
                    bottom: top + 24.0,
                };
                let title_w: Vec<u16> = name.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &title_w,
                    &self.title_format,
                    &title_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let sub_r = D2D_RECT_F {
                    left: left + 44.0,
                    top: top + 24.0,
                    right: text_right,
                    bottom: top + h - 4.0,
                };
                let sub_str = if *connected {
                    crate::i18n::t("USB Cihazı Bağlandı", "USB Device Connected")
                } else {
                    crate::i18n::t("USB Cihazı Çıkarıldı", "USB Device Removed")
                };
                let sub_w: Vec<u16> = sub_str.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &sub_w,
                    &self.artist_format,
                    &sub_r,
                    &self.eq_bar_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            HudKind::BluetoothDevice {
                name,
                kind,
                battery,
                detail_battery,
                volume,
                connected,
                low_battery,
            } => {
                let is_large_card = *connected && h >= 72.0;
                let bt_c = if *low_battery {
                    D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.30, a: 1.0 }
                } else if *connected {
                    D2D1_COLOR_F { r: 0.28, g: 0.72, b: 1.0, a: 1.0 }
                } else {
                    D2D1_COLOR_F { r: 0.58, g: 0.62, b: 0.68, a: 0.9 }
                };

                if is_large_card {
                    // === AirPods / Galaxy Buds Large Animated Pop-up Card (336 x 108) ===
                    let t = self.anim_start.elapsed().as_secs_f32();
                    let float_y = (t * 3.0).sin() * 2.6;
                    let pulse = 0.5 + 0.5 * (t * 2.6).sin();

                    // Left spotlight stage with breathing radial glow + floating hardware silhouette
                    let stage_cx = left + 52.0;
                    let stage_cy = top + h * 0.5;
                    let outer_halo = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: stage_cx, y: stage_cy },
                        radiusX: 36.0 + pulse * 3.0,
                        radiusY: 36.0 + pulse * 3.0,
                    };
                    self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                        r: bt_c.r,
                        g: bt_c.g,
                        b: bt_c.b,
                        a: 0.08 + pulse * 0.07,
                    });
                    self.d2d_ctx.FillEllipse(&outer_halo, &self.eq_bar_brush);

                    let stage_disc = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: stage_cx, y: stage_cy },
                        radiusX: 30.0,
                        radiusY: 30.0,
                    };
                    self.d2d_ctx.FillEllipse(&stage_disc, &self.btn_bg_brush);
                    self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                        r: bt_c.r,
                        g: bt_c.g,
                        b: bt_c.b,
                        a: 0.38 + pulse * 0.25,
                    });
                    self.d2d_ctx.DrawEllipse(&stage_disc, &self.eq_bar_brush, 1.2, None);

                    // Draw large floating device silhouette
                    let icon_cy = stage_cy + float_y - if matches!(kind, crate::hud::BluetoothDeviceKind::Earbuds) { 3.0 } else { 0.0 };
                    self.eq_bar_brush.SetColor(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 1.0, a: 1.0 });
                    match kind {
                        crate::hud::BluetoothDeviceKind::Earbuds => {
                            icons::draw_earbuds_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                            // Crisp L / R micro labels beneath the floating earbuds
                            let l_r = D2D_RECT_F {
                                left: stage_cx - 18.0,
                                top: stage_cy + 14.0,
                                right: stage_cx - 2.0,
                                bottom: stage_cy + 27.0,
                            };
                            let r_r = D2D_RECT_F {
                                left: stage_cx + 2.0,
                                top: stage_cy + 14.0,
                                right: stage_cx + 18.0,
                                bottom: stage_cy + 27.0,
                            };
                            self.draw_glyph_colored("L", l_r, &self.subtext_brush);
                            self.draw_glyph_colored("R", r_r, &self.subtext_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Headphones => {
                            icons::draw_headphones_icon(&self.d2d_ctx, stage_cx, icon_cy, 36.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Speaker => {
                            icons::draw_volume_icon(
                                &self.d2d_ctx,
                                &self.d2d_factory,
                                stage_cx,
                                icon_cy,
                                32.0,
                                volume.unwrap_or(70),
                                false,
                                &self.eq_bar_brush,
                            );
                        }
                        crate::hud::BluetoothDeviceKind::Mouse => {
                            icons::draw_mouse_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Keyboard => {
                            icons::draw_keyboard_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Gamepad => {
                            icons::draw_gamepad_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Phone => {
                            icons::draw_phone_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Tablet => {
                            icons::draw_tablet_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Watch => {
                            icons::draw_watch_icon(&self.d2d_ctx, stage_cx, icon_cy, 34.0, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Generic => {
                            icons::draw_bluetooth_icon(&self.d2d_ctx, stage_cx, icon_cy, 32.0, &self.eq_bar_brush);
                        }
                    }

                    // Center info column
                    let info_left = left + 98.0;
                    let info_right = left + w - if battery.is_some() { 76.0 } else { 16.0 };

                    let name_r = D2D_RECT_F {
                        left: info_left,
                        top: top + 14.0,
                        right: info_right,
                        bottom: top + 34.0,
                    };
                    let name_w: Vec<u16> = name.encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &name_w,
                        &self.title_format,
                        &name_r,
                        &self.text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    // Live green/red status dot + status caption
                    let dot_c = if *low_battery {
                        D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.30, a: 1.0 }
                    } else {
                        D2D1_COLOR_F { r: 0.28, g: 0.90, b: 0.54, a: 1.0 }
                    };
                    self.eq_bar_brush.SetColor(&dot_c);
                    let st_dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: info_left + 4.0, y: top + 44.0 },
                        radiusX: 3.3,
                        radiusY: 3.3,
                    };
                    self.d2d_ctx.FillEllipse(&st_dot, &self.eq_bar_brush);
                    let st_lbl = if *low_battery {
                        String::from(crate::i18n::t("Kulaklık Pili Düşük", "Low Earbud Battery"))
                    } else if let Some(ref det) = detail_battery {
                        det.clone()
                    } else {
                        String::from(crate::i18n::t("Bağlandı", "Connected"))
                    };
                    let st_r = D2D_RECT_F {
                        left: info_left + 12.0,
                        top: top + 35.0,
                        right: info_right,
                        bottom: top + 53.0,
                    };
                    let st_w: Vec<u16> = st_lbl.encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &st_w,
                        &self.artist_format,
                        &st_r,
                        if *low_battery {
                            &self.eq_bar_brush
                        } else if detail_battery.is_some() {
                            &self.text_brush
                        } else {
                            &self.subtext_brush
                        },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    // Bottom-center Connected Output Volume mini card
                    if let Some(vol) = *volume {
                        let vol_card = D2D_RECT_F {
                            left: info_left,
                            top: top + 60.0,
                            right: info_right - 4.0,
                            bottom: top + 92.0,
                        };
                        let vol_rr = D2D1_ROUNDED_RECT {
                            rect: vol_card,
                            radiusX: 9.0,
                            radiusY: 9.0,
                        };
                        self.d2d_ctx.FillRoundedRectangle(&vol_rr, &self.btn_bg_brush);
                        self.d2d_ctx.DrawRoundedRectangle(&vol_rr, &self.border_brush, 0.65, None);

                        let vol_c = if vol > 80 {
                            D2D1_COLOR_F { r: 1.0, g: 0.72, b: 0.24, a: 1.0 }
                        } else {
                            D2D1_COLOR_F { r: 0.28, g: 0.72, b: 1.0, a: 1.0 }
                        };
                        let vol_txt = if crate::i18n::is_en() {
                            format!("Volume  {vol}%")
                        } else {
                            format!("Ses Seviyesi  %{vol}")
                        };
                        let vt_r = D2D_RECT_F {
                            left: vol_card.left + 8.0,
                            top: vol_card.top + 3.0,
                            right: vol_card.right - 8.0,
                            bottom: vol_card.top + 19.0,
                        };
                        let vt_w: Vec<u16> = vol_txt.encode_utf16().collect();
                        self.eq_bar_brush.SetColor(&vol_c);
                        self.d2d_ctx.DrawText(
                            &vt_w,
                            &self.artist_format,
                            &vt_r,
                            if vol > 80 { &self.eq_bar_brush } else { &self.text_brush },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                        self.draw_mini_bar(
                            D2D_RECT_F {
                                left: vol_card.left + 8.0,
                                top: vol_card.bottom - 9.0,
                                right: vol_card.right - 8.0,
                                bottom: vol_card.bottom - 5.0,
                            },
                            (vol as f32 / 100.0).clamp(0.0, 1.0),
                            vol_c,
                        );
                    }

                    // Right column: Large AirPods-style Circular Battery Ring (44px)
                    if let Some(pct) = *battery {
                        let bat_c = if pct <= 20 {
                            D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.30, a: 1.0 }
                        } else if pct <= 50 {
                            D2D1_COLOR_F { r: 1.0, g: 0.76, b: 0.24, a: 1.0 }
                        } else {
                            D2D1_COLOR_F { r: 0.28, g: 0.90, b: 0.54, a: 1.0 }
                        };
                        let rx = left + w - 40.0;
                        let ry = top + h * 0.5 - 6.0;
                        let ring_r = 21.0;
                        let track_el = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: rx, y: ry },
                            radiusX: ring_r,
                            radiusY: ring_r,
                        };
                        self.d2d_ctx
                            .DrawEllipse(&track_el, &self.border_brush, 3.2, None);

                        let frac = (pct as f32 / 100.0).clamp(0.02, 1.0);
                        let segs = 36usize;
                        let active_segs = ((frac * segs as f32).round() as usize).max(1);
                        self.eq_bar_brush.SetColor(&bat_c);
                        for si in 0..active_segs {
                            let a0 = -std::f32::consts::FRAC_PI_2
                                + (si as f32 / segs as f32) * std::f32::consts::TAU;
                            let a1 = -std::f32::consts::FRAC_PI_2
                                + ((si + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                            self.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: rx + ring_r * a0.cos(),
                                    y: ry + ring_r * a0.sin(),
                                },
                                D2D_POINT_2F {
                                    x: rx + ring_r * a1.cos(),
                                    y: ry + ring_r * a1.sin(),
                                },
                                &self.eq_bar_brush,
                                3.4,
                                None,
                            );
                        }
                        let pct_txt = if crate::i18n::is_en() {
                            format!("{pct}%")
                        } else {
                            format!("%{pct}")
                        };
                        let pct_r = D2D_RECT_F {
                            left: rx - 20.0,
                            top: ry - 9.0,
                            right: rx + 20.0,
                            bottom: ry + 9.0,
                        };
                        self.draw_glyph_colored(&pct_txt, pct_r, &self.eq_bar_brush);

                        let cap_r = D2D_RECT_F {
                            left: rx - 24.0,
                            top: ry + ring_r + 3.0,
                            right: rx + 24.0,
                            bottom: ry + ring_r + 17.0,
                        };
                        self.draw_glyph_colored(
                            crate::i18n::t("Şarj", "Battery"),
                            cap_r,
                            &self.subtext_brush,
                        );
                    }
                } else {
                    // Compact strip (disconnect or spring-in transition)
                    let icon_cx = left + 25.0;
                    let halo_el = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: icon_cx, y: cy },
                        radiusX: 13.5,
                        radiusY: 13.5,
                    };
                    self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                        r: bt_c.r,
                        g: bt_c.g,
                        b: bt_c.b,
                        a: 0.12,
                    });
                    self.d2d_ctx.FillEllipse(&halo_el, &self.eq_bar_brush);
                    self.eq_bar_brush.SetColor(&bt_c);
                    match kind {
                        crate::hud::BluetoothDeviceKind::Earbuds => {
                            icons::draw_earbuds_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Headphones => {
                            icons::draw_headphones_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Mouse => {
                            icons::draw_mouse_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Keyboard => {
                            icons::draw_keyboard_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Gamepad => {
                            icons::draw_gamepad_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Phone => {
                            icons::draw_phone_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Tablet => {
                            icons::draw_tablet_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        crate::hud::BluetoothDeviceKind::Watch => {
                            icons::draw_watch_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                        _ => {
                            icons::draw_bluetooth_icon(&self.d2d_ctx, icon_cx, cy, 16.5, &self.eq_bar_brush);
                        }
                    }

                    let name_r = D2D_RECT_F {
                        left: left + 45.0,
                        top: top + 5.0,
                        right: left + w - 14.0,
                        bottom: top + 23.0,
                    };
                    let name_w: Vec<u16> = name.encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &name_w,
                        &self.title_format,
                        &name_r,
                        &self.text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    let sub_lbl = if *connected {
                        crate::i18n::t("Bağlandı", "Connected")
                    } else {
                        crate::i18n::t("Bağlantı Kesildi", "Disconnected")
                    };
                    let sub_r = D2D_RECT_F {
                        left: left + 45.0,
                        top: top + 23.0,
                        right: left + w - 14.0,
                        bottom: top + h - 4.0,
                    };
                    let sw: Vec<u16> = sub_lbl.encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &sw,
                        &self.artist_format,
                        &sub_r,
                        &self.subtext_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
            HudKind::Notification { app, title, body } => {
                let tint = match app.as_str() {
                    "WhatsApp" => D2D1_COLOR_F { r: 0.18, g: 0.86, b: 0.44, a: 1.0 },
                    "Discord" => D2D1_COLOR_F { r: 0.42, g: 0.50, b: 1.0, a: 1.0 },
                    "Telegram" => D2D1_COLOR_F { r: 0.24, g: 0.76, b: 1.0, a: 1.0 },
                    "E-posta" => D2D1_COLOR_F { r: 0.28, g: 0.72, b: 1.0, a: 1.0 },
                    "Teams" => D2D1_COLOR_F { r: 0.52, g: 0.48, b: 1.0, a: 1.0 },
                    "Steam" => D2D1_COLOR_F { r: 0.40, g: 0.75, b: 0.96, a: 1.0 },
                    "Tarayıcı" => D2D1_COLOR_F { r: 0.28, g: 0.85, b: 0.96, a: 1.0 },
                    _ => self.current_accent,
                };
                // Pure-white happy `^ ^` eyes reacting gently to the incoming notification
                let bob = (self.eyes.time() * 4.2).sin() * 1.1;
                crate::eyes::draw_happy_eyes_pair(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    &self.eq_bar_brush,
                    left + 26.0,
                    cy + bob,
                    0.95,
                    1.0,
                );

                // Clickable brand icon pill on the right (replaces plain app name text)
                let icon_btn_r = D2D_RECT_F {
                    left: left + w - 38.0,
                    top: cy - 13.5,
                    right: left + w - 11.0,
                    bottom: cy + 13.5,
                };
                self.hud_notif_app_rect = icon_btn_r;
                self.hud_notif_app_name = Some(app.clone());
                let icon_rr = D2D1_ROUNDED_RECT {
                    rect: icon_btn_r,
                    radiusX: 13.5,
                    radiusY: 13.5,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&icon_rr, self.brush_for_btn(icon_btn_r));
                let rim_c = D2D1_COLOR_F {
                    r: tint.r,
                    g: tint.g,
                    b: tint.b,
                    a: 0.55,
                };
                self.eq_bar_brush.SetColor(&rim_c);
                self.d2d_ctx
                    .DrawRoundedRectangle(&icon_rr, &self.eq_bar_brush, 1.0, None);
                self.eq_bar_brush.SetColor(&tint);
                icons::draw_notif_app_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    app,
                    (icon_btn_r.left + icon_btn_r.right) * 0.5,
                    cy,
                    16.0,
                    &self.eq_bar_brush,
                );

                let title_r = D2D_RECT_F {
                    left: left + 48.0,
                    top: top + 5.0,
                    right: icon_btn_r.left - 8.0,
                    bottom: top + 24.0,
                };
                let tw: Vec<u16> = title.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &tw,
                    &self.title_format,
                    &title_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                let body_r = D2D_RECT_F {
                    left: left + 48.0,
                    top: top + 24.0,
                    right: icon_btn_r.left - 8.0,
                    bottom: top + h - 4.0,
                };
                let body_str = if body.is_empty() { app.as_str() } else { body.as_str() };
                let bw: Vec<u16> = body_str.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &bw,
                    &self.artist_format,
                    &body_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            HudKind::Toast { title, sub } => {
                let title_r = D2D_RECT_F {
                    left: left + 16.0,
                    top: top + 5.0,
                    right: left + w - 16.0,
                    bottom: top + 24.0,
                };
                self.draw_glyph_colored(title, title_r, &self.accent_brush);
                let sub_r = D2D_RECT_F {
                    left: left + 16.0,
                    top: top + 23.0,
                    right: left + w - 16.0,
                    bottom: top + h - 4.0,
                };
                self.draw_glyph_colored(sub, sub_r, &self.subtext_brush);
            }
            HudKind::AudioDevice { name, is_headphone } => {
                let tint = if *is_headphone {
                    D2D1_COLOR_F {
                        r: 0.32,
                        g: 0.82,
                        b: 1.0,
                        a: 1.0,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.94,
                        g: 0.96,
                        b: 1.0,
                        a: 1.0,
                    }
                };
                self.eq_bar_brush.SetColor(&tint);
                if *is_headphone {
                    icons::draw_headphones_icon(
                        &self.d2d_ctx,
                        left + 26.0,
                        cy,
                        18.0,
                        &self.eq_bar_brush,
                    );
                } else {
                    icons::draw_volume_icon(
                        &self.d2d_ctx,
                        &self.d2d_factory,
                        left + 26.0,
                        cy,
                        18.0,
                        80,
                        false,
                        &self.eq_bar_brush,
                    );
                }
                let name_r = D2D_RECT_F {
                    left: left + 46.0,
                    top: top + 5.0,
                    right: left + w - 14.0,
                    bottom: top + 24.0,
                };
                let name_w: Vec<u16> = name.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &name_w,
                    &self.title_format,
                    &name_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let sub_r = D2D_RECT_F {
                    left: left + 46.0,
                    top: top + 23.0,
                    right: left + w - 14.0,
                    bottom: top + h - 4.0,
                };
                let sub = if *is_headphone {
                    crate::i18n::t("Kulaklık Bağlandı", "Headphones Connected")
                } else {
                    crate::i18n::t("Ses Çıkışı Değişti", "Audio Output Changed")
                };
                let sub_w: Vec<u16> = sub.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &sub_w,
                    &self.artist_format,
                    &sub_r,
                    &self.eq_bar_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_idle_with_eyes(
        &self,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        music_playing: bool,
        bass_energy: f32,
        mic: MicState,
        priv_state: &PrivacyState,
        active_dl: Option<&ActiveDownload>,
        config: &AppConfig,
        now: Instant,
    ) {
        let eye_p = self.eyes.presence.clamp(0.0, 1.0);
        let clock_alpha = 1.0 - eye_p;
        if clock_alpha > 0.02 {
            if eye_p > 0.01 {
                let lp = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: CANVAS_LOGICAL_W,
                        bottom: CANVAS_LOGICAL_H,
                    },
                    geometricMask: ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: clock_alpha,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.d2d_ctx.PushLayer(&lp, None);
                self.draw_idle(
                    left,
                    top,
                    w,
                    h,
                    music_playing,
                    mic,
                    priv_state,
                    config.privacy_dots,
                    active_dl,
                    now,
                );
                self.d2d_ctx.PopLayer();
            } else {
                self.draw_idle(
                    left,
                    top,
                    w,
                    h,
                    music_playing,
                    mic,
                    priv_state,
                    config.privacy_dots,
                    active_dl,
                    now,
                );
            }
        }
        if eye_p > 0.01 {
            self.eyes.draw(
                &self.d2d_ctx,
                &self.d2d_factory,
                &self.glyph_format,
                &self.eq_bar_brush,
                left,
                top,
                w,
                h,
                &config.eye_style,
                self.current_accent,
                music_playing,
                bass_energy,
            );
            // Keep hardware privacy dots visible even while Idle Eyes are awake
            if config.privacy_dots && (priv_state.cam_in_use || priv_state.mic_in_use) {
                self.draw_privacy_dots(left + w - 12.0, top + h * 0.5, priv_state);
            }
        }
    }

    unsafe fn draw_privacy_dots(&self, mut right_x: f32, cy: f32, priv_state: &PrivacyState) -> f32 {
        if priv_state.cam_in_use {
            let green = D2D1_COLOR_F {
                r: 0.19,
                g: 0.82,
                b: 0.35,
                a: 1.0,
            };
            let glow = D2D1_COLOR_F {
                r: 0.19,
                g: 0.82,
                b: 0.35,
                a: 0.28,
            };
            self.eq_bar_brush.SetColor(&glow);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: right_x, y: cy },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &self.eq_bar_brush,
            );
            self.eq_bar_brush.SetColor(&green);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: right_x, y: cy },
                    radiusX: 3.4,
                    radiusY: 3.4,
                },
                &self.eq_bar_brush,
            );
            right_x -= 10.5;
        }
        if priv_state.mic_in_use {
            let orange = D2D1_COLOR_F {
                r: 1.0,
                g: 0.62,
                b: 0.04,
                a: 1.0,
            };
            let glow = D2D1_COLOR_F {
                r: 1.0,
                g: 0.62,
                b: 0.04,
                a: 0.28,
            };
            self.eq_bar_brush.SetColor(&glow);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: right_x, y: cy },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &self.eq_bar_brush,
            );
            self.eq_bar_brush.SetColor(&orange);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: right_x, y: cy },
                    radiusX: 3.4,
                    radiusY: 3.4,
                },
                &self.eq_bar_brush,
            );
            right_x -= 10.5;
        }
        right_x
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_idle(
        &self,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        music_playing: bool,
        mic: MicState,
        priv_state: &PrivacyState,
        show_privacy_dots: bool,
        active_dl: Option<&ActiveDownload>,
        now: Instant,
    ) {
        let (time_str, short_date, _) = format_local_clock_tr();
        let weather = self.weather.snapshot();
        let mut right_cursor = left + w;
        if show_privacy_dots && (priv_state.cam_in_use || priv_state.mic_in_use) {
            let next_x = self.draw_privacy_dots(left + w - 12.0, top + h * 0.5, priv_state);
            right_cursor = next_x - 3.0;
        } else if mic.available && mic.muted {
            let dot_c = D2D1_COLOR_F {
                r: 1.0,
                g: 0.28,
                b: 0.24,
                a: 1.0,
            };
            self.eq_bar_brush.SetColor(&dot_c);
            icons::draw_mic_icon(
                &self.d2d_ctx,
                left + w - 13.0,
                top + h * 0.5,
                11.0,
                true,
                &self.eq_bar_brush,
            );
            right_cursor = left + w - 22.0;
        }
        let right_edge = right_cursor;

        // Far-left animated live music indicator when audio is playing while resting on Clock/other tab
        let content_left = if music_playing {
            let bands = self.audio_viz.bands();
            let t = now.elapsed().as_secs_f32() * 6.5
                + (std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| (d.as_millis() % 10000) as f32 * 0.0065)
                    .unwrap_or(0.0));
            let bar_w = 2.5;
            let bar_gap = 2.0;
            let max_h = 13.5;
            let min_h = 4.0;
            let start_x = left + 13.0;
            let cy = top + h * 0.5;
            let phases = [0.0f32, 1.4, 2.7, 0.8];
            for i in 0..4 {
                let frac = i as f32 / 3.0;
                let bar_c = D2D1_COLOR_F {
                    r: (self.current_accent.r * (1.0 - frac) + self.current_secondary.r * frac)
                        .max(0.38),
                    g: (self.current_accent.g * (1.0 - frac) + self.current_secondary.g * frac)
                        .max(0.38),
                    b: (self.current_accent.b * (1.0 - frac) + self.current_secondary.b * frac)
                        .max(0.38),
                    a: 0.96,
                };
                self.eq_bar_brush.SetColor(&bar_c);
                let live = bands[i.min(4)].clamp(0.0, 1.0);
                let wave = 0.28 + 0.22 * (t + phases[i]).sin().abs();
                let amp = live.max(wave).clamp(0.0, 1.0);
                let bh = min_h + (max_h - min_h) * amp;
                let bx = start_x + i as f32 * (bar_w + bar_gap);
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx,
                        top: cy - bh * 0.5,
                        right: bx + bar_w,
                        bottom: cy + bh * 0.5,
                    },
                    radiusX: 1.25,
                    radiusY: 1.25,
                };
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.eq_bar_brush);
            }
            left + 35.0
        } else {
            left + 12.0
        };

        if let Some(wx) = weather {
            let text = format!("{}  ·  {}", time_str, short_date);
            let text_rect = D2D_RECT_F {
                left: content_left,
                top: top + 1.0,
                right: right_edge - 68.0,
                bottom: top + h - 1.0,
            };
            self.draw_glyph_colored(&text, text_rect, &self.text_brush);

            // Vector weather icon + temp on the right
            let sun_c = if matches!(wx.icon, "🌧" | "🌦") {
                D2D1_COLOR_F {
                    r: 0.42,
                    g: 0.78,
                    b: 1.0,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.82,
                    b: 0.28,
                    a: 1.0,
                }
            };
            self.eq_bar_brush.SetColor(&sun_c);
            icons::draw_weather_icon(
                &self.d2d_ctx,
                right_edge - 54.0,
                top + h * 0.5,
                15.0,
                wx.icon,
                &self.eq_bar_brush,
                &self.text_brush,
            );
            let temp_rect = D2D_RECT_F {
                left: right_edge - 42.0,
                top: top + 1.0,
                right: right_edge - 10.0,
                bottom: top + h - 1.0,
            };
            self.draw_glyph_colored(&format!("{}°", wx.temp_c), temp_rect, &self.text_brush);
        } else {
            let text = format!("{}  ·  {}", time_str, short_date);
            let rect = D2D_RECT_F {
                left: content_left,
                top: top + 1.0,
                right: right_edge - 10.0,
                bottom: top + h - 1.0,
            };
            self.draw_glyph_colored(&text, rect, &self.text_brush);
        }

        // Sleek glowing live download progress/shimmer bar along the very bottom rim of the notch
        if active_dl.is_some() {
            let track_left = left + 18.0;
            let track_right = left + w - 18.0;
            let track_w = (track_right - track_left).max(10.0);
            let bar_top = top + h - 3.6;
            let bar_bot = top + h - 1.2;
            let track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: track_left,
                    top: bar_top,
                    right: track_right,
                    bottom: bar_bot,
                },
                radiusX: 1.2,
                radiusY: 1.2,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&track, &self.btn_bg_brush);

            let phase = (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_millis() % 1400) as f32 / 1400.0)
                .unwrap_or(0.0))
            .clamp(0.0, 1.0);
            let seg_w = track_w * 0.34;
            let sx = track_left + (track_w - seg_w) * phase;
            let glow_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: sx,
                    top: bar_top,
                    right: (sx + seg_w).min(track_right),
                    bottom: bar_bot,
                },
                radiusX: 1.2,
                radiusY: 1.2,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&glow_rr, &self.accent_brush);
        }
    }

    unsafe fn draw_track_toast(
        &self,
        media: &MediaState,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        now: Instant,
    ) {
        let Some(sess) = media
            .sessions
            .iter()
            .find(|s| s.is_playing)
            .or_else(|| media.sessions.first())
        else {
            return;
        };

        let cy = top + h * 0.5;
        let art_size = 30.0;
        let art_rect = D2D_RECT_F {
            left: left + 12.0,
            top: cy - art_size * 0.5,
            right: left + 12.0 + art_size,
            bottom: cy + art_size * 0.5,
        };
        self.draw_art_or_placeholder(sess.art_version, art_rect, 8.0);

        let text_left = art_rect.right + 10.0;
        let text_right = left + w - 42.0;
        let title_r = D2D_RECT_F {
            left: text_left,
            top: top + 6.0,
            right: text_right,
            bottom: top + 24.0,
        };
        let title_w: Vec<u16> = sess.title.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &title_w,
            &self.title_format,
            &title_r,
            &self.text_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let sub_text = if !sess.artist.is_empty() {
            sess.artist.as_str()
        } else {
            sess.app_name.as_str()
        };
        let artist_r = D2D_RECT_F {
            left: text_left,
            top: top + 23.0,
            right: text_right,
            bottom: top + h - 5.0,
        };
        let artist_w: Vec<u16> = sub_text.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &artist_w,
            &self.artist_format,
            &artist_r,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Right-side 4-bar live animated equalizer
        let bands = self.audio_viz.bands();
        let t = now.elapsed().as_secs_f32() * 6.5
            + (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_millis() % 10000) as f32 * 0.0065)
                .unwrap_or(0.0));
        let bar_w = 2.6;
        let bar_gap = 2.2;
        let max_h = 16.0;
        let min_h = 4.5;
        let start_x = left + w - 32.0;
        let phases = [0.0f32, 1.5, 2.8, 0.9];
        for i in 0..4 {
            let frac = i as f32 / 3.0;
            let bar_c = D2D1_COLOR_F {
                r: (self.current_accent.r * (1.0 - frac) + self.current_secondary.r * frac)
                    .max(0.40),
                g: (self.current_accent.g * (1.0 - frac) + self.current_secondary.g * frac)
                    .max(0.40),
                b: (self.current_accent.b * (1.0 - frac) + self.current_secondary.b * frac)
                    .max(0.40),
                a: 0.98,
            };
            self.eq_bar_brush.SetColor(&bar_c);
            let live = bands[i.min(4)].clamp(0.0, 1.0);
            let wave = 0.28 + 0.24 * (t + phases[i]).sin().abs();
            let amp = live.max(wave).clamp(0.0, 1.0);
            let bh = min_h + (max_h - min_h) * amp;
            let bx = start_x + i as f32 * (bar_w + bar_gap);
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: cy - bh * 0.5,
                    right: bx + bar_w,
                    bottom: cy + bh * 0.5,
                },
                radiusX: 1.3,
                radiusY: 1.3,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.eq_bar_brush);
        }
    }

    #[allow(dead_code)]
    unsafe fn draw_compact(&self, media: &MediaState, left: f32, top: f32, w: f32, h: f32, _now: Instant) {
        let Some(primary) = media.sessions.first() else {
            return;
        };

        // Left side: artwork(s)
        let art_size = 24.0;
        let art_top = top + (h - 4.0 - art_size) * 0.5;
        let art_left = left + 12.0;
        let art1 = D2D_RECT_F {
            left: art_left,
            top: art_top,
            right: art_left + art_size,
            bottom: art_top + art_size,
        };
        self.draw_art_or_placeholder(primary.art_version, art1, 6.0);

        if let Some(secondary) = media.sessions.get(1) {
            let art2_left = art_left + art_size + 6.0;
            let art2 = D2D_RECT_F {
                left: art2_left,
                top: art_top,
                right: art2_left + art_size,
                bottom: art_top + art_size,
            };
            self.draw_art_or_placeholder(secondary.art_version, art2, 6.0);
        }

        // Right side: real-time 5-band WASAPI audio-reactive equalizer bars
        let playing = media.any_playing();
        let bands = if playing {
            self.audio_viz.bands()
        } else {
            [0.0; 5]
        };
        let bar_w = 3.0;
        let bar_gap = 3.0;
        let total_eq_w = 5.0 * bar_w + 4.0 * bar_gap;
        let eq_left = left + w - 12.0 - total_eq_w;
        let eq_cy = top + (h - 4.0) * 0.5;
        let min_bar_h = 3.5;
        let max_bar_h = 18.0;
        for (i, &lvl) in bands.iter().enumerate() {
            let bh = min_bar_h + lvl * (max_bar_h - min_bar_h);
            let bx = eq_left + i as f32 * (bar_w + bar_gap);
            let rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: eq_cy - bh * 0.5,
                    right: bx + bar_w,
                    bottom: eq_cy + bh * 0.5,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            if playing {
                let t = i as f32 / 4.0;
                let c = D2D1_COLOR_F {
                    r: self.current_accent.r + (self.current_secondary.r - self.current_accent.r) * t,
                    g: self.current_accent.g + (self.current_secondary.g - self.current_accent.g) * t,
                    b: self.current_accent.b + (self.current_secondary.b - self.current_accent.b) * t,
                    a: 1.0,
                };
                self.eq_bar_brush.SetColor(&c);
                self.d2d_ctx.FillRoundedRectangle(&rect, &self.eq_bar_brush);
            } else {
                self.d2d_ctx.FillRoundedRectangle(&rect, &self.subtext_brush);
            }
        }

        // Thin progress bar along the bottom of the compact pill
        let active_session = media
            .sessions
            .iter()
            .find(|s| s.is_playing && s.end_ticks > 0)
            .or_else(|| media.sessions.iter().find(|s| s.end_ticks > 0));
        if let Some(sess) = active_session {
            let cur = sess.current_position_ticks();
            let ratio = (cur as f64 / sess.end_ticks as f64).clamp(0.0, 1.0) as f32;
            let bar_margin = 16.0;
            let bar_left = left + bar_margin;
            let bar_right = left + w - bar_margin;
            let bar_top = top + h - 4.5;
            let bar_bot = top + h - 2.0;

            let track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bar_left,
                    top: bar_top,
                    right: bar_right,
                    bottom: bar_bot,
                },
                radiusX: 1.25,
                radiusY: 1.25,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&track, &self.btn_bg_brush);

            if ratio > 0.0 {
                let fill_w = (bar_right - bar_left) * ratio;
                let fill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bar_left,
                        top: bar_top,
                        right: bar_left + fill_w.max(2.5),
                        bottom: bar_bot,
                    },
                    radiusX: 1.25,
                    radiusY: 1.25,
                };
                self.d2d_ctx.FillRoundedRectangle(&fill, &self.accent_brush);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_expanded(
        &mut self,
        media: &MediaState,
        shelf_items: &[ShelfItem],
        vault_items: &[ShelfItem],
        shelf_drag_over: bool,
        hud: &SystemHud,
        clipboard: &ClipboardHistory,
        config: &AppConfig,
        copied_id: Option<u64>,
        tab: IslandTab,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        now: Instant,
    ) {
        // Top icon-only segmented tab bar rendered in user's custom `config.tab_order` (only enabled tabs)
        let tab_bar_h = 34.0;
        let tab_h = 24.0;
        let tab_y = top + 5.0;
        let icon_tab_w = 28.0;
        let shelf_w = if shelf_items.is_empty() { 28.0 } else { 38.0 };
        let tab_gap = 4.0;
        let visible_tabs: Vec<(usize, u8)> = config
            .tab_order
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, id)| config.tab_enabled.get(id as usize).copied().unwrap_or(true))
            .collect();
        let total_tabs_w: f32 = visible_tabs
            .iter()
            .map(|&(_, id)| if id == 4 { shelf_w } else { icon_tab_w })
            .sum::<f32>()
            + tab_gap * visible_tabs.len().saturating_sub(1) as f32;
        let mut cursor_x = left + (w - total_tabs_w) * 0.5;
        let icon_cy = tab_y + tab_h * 0.5;
        let (vol_pct, vol_muted) = hud.master_volume();

        self.top_tab_slots.clear();
        let mut active_slot_rect: Option<D2D_RECT_F> = None;
        for (order_slot, tab_id) in visible_tabs {
            let tab_kind = tab_from_id(tab_id);
            let tw = if tab_kind == IslandTab::Shelf {
                shelf_w
            } else {
                icon_tab_w
            };
            let rect = D2D_RECT_F {
                left: cursor_x,
                top: tab_y,
                right: cursor_x + tw,
                bottom: tab_y + tab_h,
            };
            cursor_x += tw + tab_gap;
            self.top_tab_slots.push((order_slot, rect, tab_kind));
            if tab == tab_kind {
                active_slot_rect = Some(rect);
            }
        }

        // First pass: inactive button backgrounds + smooth sliding active tab pill
        let tab_r = tab_h * 0.5;
        for &(_order_slot, rect, tab_kind) in &self.top_tab_slots {
            if tab != tab_kind {
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: tab_r,
                    radiusY: tab_r,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
            }
        }
        if let Some(ar) = active_slot_rect {
            let aw = ar.right - ar.left;
            if !self.tab_pill_init {
                self.tab_pill_x.snap_to(ar.left);
                self.tab_pill_w.snap_to(aw);
                self.tab_pill_init = true;
            } else {
                self.tab_pill_x.set_target(ar.left);
                self.tab_pill_w.set_target(aw);
            }
            let pill_rect = D2D_RECT_F {
                left: self.tab_pill_x.value,
                top: tab_y,
                right: self.tab_pill_x.value + self.tab_pill_w.value,
                bottom: tab_y + tab_h,
            };
            let pill_rr = D2D1_ROUNDED_RECT {
                rect: pill_rect,
                radiusX: tab_r,
                radiusY: tab_r,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&pill_rr, &self.btn_active_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&pill_rr, &self.accent_brush, 1.0, None);
        }

        // Second pass: crisp vector icons on top of the sliding pill
        for &(_order_slot, rect, tab_kind) in &self.top_tab_slots {
            let active = tab == tab_kind;
            let brush = if active {
                &self.text_brush
            } else {
                &self.subtext_brush
            };
            let cx = (rect.left + rect.right) * 0.5;

            match tab_kind {
                IslandTab::Media => {
                    icons::draw_music_note_icon(&self.d2d_ctx, cx, icon_cy, 13.0, brush);
                }
                IslandTab::Clock => {
                    icons::draw_clock_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                }
                IslandTab::Audio => {
                    icons::draw_volume_icon(
                        &self.d2d_ctx,
                        &self.d2d_factory,
                        cx,
                        icon_cy,
                        14.0,
                        vol_pct,
                        vol_muted,
                        brush,
                    );
                }
                IslandTab::Clipboard => {
                    icons::draw_clipboard_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                }
                IslandTab::Shelf => {
                    if shelf_items.is_empty() {
                        icons::draw_folder_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                    } else {
                        icons::draw_folder_icon(&self.d2d_ctx, rect.left + 16.0, icon_cy, 13.0, brush);
                        let badge_rect = D2D_RECT_F {
                            left: rect.left + 25.0,
                            top: tab_y,
                            right: rect.right - 4.0,
                            bottom: tab_y + tab_h,
                        };
                        self.draw_glyph_colored(
                            &shelf_items.len().to_string(),
                            badge_rect,
                            &self.accent_brush,
                        );
                    }
                }
                IslandTab::System => {
                    icons::draw_activity_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                }
                IslandTab::Vault => {
                    icons::draw_apps_grid_icon(&self.d2d_ctx, cx, icon_cy, 13.0, brush);
                }
                IslandTab::Power => {
                    icons::draw_power_icon(&self.d2d_ctx, cx, icon_cy, 13.0, brush);
                }
                IslandTab::Notifications => {
                    icons::draw_bell_icon(&self.d2d_ctx, cx, icon_cy, 13.0, brush);
                    if hud.notification_count() > 0 {
                        self.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: cx + 5.0,
                                    y: icon_cy - 4.5,
                                },
                                radiusX: 2.3,
                                radiusY: 2.3,
                            },
                            &self.accent_brush,
                        );
                    }
                }
                IslandTab::Console => {
                    icons::draw_terminal_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                    if self.console.is_running() {
                        self.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: cx + 5.2,
                                    y: icon_cy - 4.5,
                                },
                                radiusX: 2.3,
                                radiusY: 2.3,
                            },
                            &self.accent_brush,
                        );
                    }
                }
                IslandTab::Performance => {
                    icons::draw_fan_icon(&self.d2d_ctx, cx, icon_cy, 13.5, brush);
                }
                IslandTab::Settings => {}
            }
        }

        // Top-left Settings gear button (toggles Settings page open/closed; 22x22 visual, 28x28 hit)
        let gear_rect = rect_centered(left + 22.0, icon_cy, 11.0);
        self.settings_btn_rect = gear_rect;
        let gear_active = tab == IslandTab::Settings;
        let gear_rr = D2D1_ROUNDED_RECT {
            rect: gear_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if gear_active {
            self.d2d_ctx
                .FillRoundedRectangle(&gear_rr, &self.btn_active_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&gear_rr, &self.accent_brush, 1.0, None);
        } else {
            self.d2d_ctx
                .FillRoundedRectangle(&gear_rr, self.brush_for_btn(gear_rect));
        }
        let gear_cx = (gear_rect.left + gear_rect.right) * 0.5;
        let gear_cy = (gear_rect.top + gear_rect.bottom) * 0.5;
        let rot = self.gear_rot_spring.value;
        if rot.abs() > 0.05 {
            self.d2d_ctx
                .SetTransform(&rotation_matrix_around(rot, gear_cx, gear_cy));
        }
        icons::draw_gear_icon(
            &self.d2d_ctx,
            gear_cx,
            gear_cy,
            12.0,
            if gear_active {
                &self.text_brush
            } else {
                &self.subtext_brush
            },
        );
        if rot.abs() > 0.05 {
            self.d2d_ctx.SetTransform(&Matrix3x2::identity());
        }
        // Glowing emerald badge dot when a newer GitHub release is available
        if matches!(self.update_status, crate::updater::UpdateStatus::Available(_)) {
            let dot = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: gear_rect.right - 2.0,
                    y: gear_rect.top + 2.0,
                },
                radiusX: 3.4,
                radiusY: 3.4,
            };
            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                r: 0.13,
                g: 0.77,
                b: 0.37,
                a: 1.0,
            });
            self.d2d_ctx.FillEllipse(&dot, &self.eq_bar_brush);
        }

        // App exit button cleanly pinned at top-right (22x22 visual, 28x28 hit)
        let exit_rect = rect_centered(left + w - 22.0, icon_cy, 11.0);
        self.exit_btn_rect = exit_rect;
        let exit_rr = D2D1_ROUNDED_RECT {
            rect: exit_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&exit_rr, self.brush_for_btn(exit_rect));
        // Minimalist X icon for app exit (distinct from the Power tab ⏻ icon)
        let ex_cx = (exit_rect.left + exit_rect.right) * 0.5;
        let ex_cy = (exit_rect.top + exit_rect.bottom) * 0.5;
        let ex_r = 3.8;
        self.d2d_ctx.DrawLine(
            D2D_POINT_2F { x: ex_cx - ex_r, y: ex_cy - ex_r },
            D2D_POINT_2F { x: ex_cx + ex_r, y: ex_cy + ex_r },
            &self.subtext_brush,
            1.4,
            None,
        );
        self.d2d_ctx.DrawLine(
            D2D_POINT_2F { x: ex_cx + ex_r, y: ex_cy - ex_r },
            D2D_POINT_2F { x: ex_cx - ex_r, y: ex_cy + ex_r },
            &self.subtext_brush,
            1.4,
            None,
        );

        // Subtle divider under tab bar
        let body_top = top + tab_bar_h;
        let body_h = (h - tab_bar_h).max(40.0);
        self.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: left + 18.0,
                y: body_top,
            },
            D2D_POINT_2F {
                x: left + w - 18.0,
                y: body_top,
            },
            &self.divider_brush,
            1.0,
            None,
        );

        // Reset tab-specific hit areas before drawing active page
        self.master_vol_rect = D2D_RECT_F::default();
        self.master_mute_rect = D2D_RECT_F::default();
        self.mic_mute_rect = D2D_RECT_F::default();
        self.output_device_rect = D2D_RECT_F::default();
        self.output_picker_rects.clear();
        self.app_mixer_rects.clear();
        self.vol_preset_rects = [(D2D_RECT_F::default(), 0); 5];
        self.eq_preset_rects = [(D2D_RECT_F::default(), EqPreset::Flat); 4];
        self.eq_band_rects = [D2D_RECT_F::default(); 5];
        self.clip_row_rects.clear();
        self.clip_clear_rect = D2D_RECT_F::default();
        self.launch_spotify_rect = D2D_RECT_F::default();
        self.visual_slider_rects = [D2D_RECT_F::default(); 7];
        self.settings_subtab_rects.clear();
        self.settings_action_rects.clear();
        self.console_action_rects.clear();
        self.shelf_card_rects.clear();
        self.shelf_drop_action_rects.clear();
        self.shelf_drag_all_rect = D2D_RECT_F::default();
        self.shelf_clear_rect = D2D_RECT_F::default();
        self.vault_card_rects.clear();
        self.vault_clear_rect = D2D_RECT_F::default();
        self.sys_action_rects.clear();
        self.perf_action_rects.clear();
        self.lyrics_toggle_rect = D2D_RECT_F::default();
        self.cc_toggle_rect = D2D_RECT_F::default();
        self.lyrics_offset_rects = [D2D_RECT_F::default(); 3];
        self.lyric_line_rects.clear();
        self.sub_marquee_active = false;
        self.lyrics_karaoke_active = false;
        self.power_action_rects.clear();
        self.notif_row_rects.clear();
        self.notif_search_rect = D2D_RECT_F::default();
        self.notif_search_clear_rect = D2D_RECT_F::default();
        self.notif_clear_all_rect = D2D_RECT_F::default();

        match tab {
            IslandTab::Clock => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_clock_page(hud, left, body_top, w, body_h);
                return;
            }
            IslandTab::Audio => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_audio_page(media, hud, left, body_top, w, body_h);
                return;
            }
            IslandTab::Clipboard => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_clipboard_page(clipboard, copied_id, left, body_top, w, body_h);
                return;
            }
            IslandTab::Shelf => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_shelf(shelf_items, shelf_drag_over, left, body_top, w, body_h);
                return;
            }
            IslandTab::System => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_system_page(hud, left, body_top, w, body_h);
                return;
            }
            IslandTab::Vault => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_vault_page(
                    vault_items,
                    shelf_drag_over,
                    config.vault_menu_style,
                    left,
                    body_top,
                    w,
                    body_h,
                );
                return;
            }
            IslandTab::Power => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_power_page(left, body_top, w, body_h);
                return;
            }
            IslandTab::Notifications => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_notifications_page(hud, left, body_top, w, body_h);
                return;
            }
            IslandTab::Console => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_console_page(config, left, body_top, w, body_h);
                return;
            }
            IslandTab::Performance => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_performance_page(config, left, body_top, w, body_h);
                return;
            }
            IslandTab::Settings => {
                self.active_btn_groups = 0;
                self.swap_btn_rect = D2D_RECT_F::default();
                self.draw_settings_page(config, hud, left, body_top, w, body_h);
                return;
            }
            IslandTab::Media => {}
        }

        if media.sessions.len() >= 2 {
            self.active_btn_groups = 2;
            let vol_strip_h = 34.0;
            let content_h = body_h - vol_strip_h;
            let mid_x = left + w * 0.5;
            let mid_y = body_top + content_h * 0.5;
            let swap_r = 13.0;
            self.swap_btn_rect = rect_centered(mid_x, mid_y, swap_r);

            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: mid_x,
                    y: body_top + 10.0,
                },
                D2D_POINT_2F {
                    x: mid_x,
                    y: mid_y - swap_r - 4.0,
                },
                &self.divider_brush,
                1.0,
                None,
            );
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: mid_x,
                    y: mid_y + swap_r + 4.0,
                },
                D2D_POINT_2F {
                    x: mid_x,
                    y: body_top + content_h - 8.0,
                },
                &self.divider_brush,
                1.0,
                None,
            );

            let swap_rr = D2D1_ROUNDED_RECT {
                rect: self.swap_btn_rect,
                radiusX: 13.0,
                radiusY: 13.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&swap_rr, self.brush_for_btn(self.swap_btn_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&swap_rr, &self.border_brush, 1.0, None);
            let top_arrow = D2D_RECT_F {
                left: self.swap_btn_rect.left,
                top: self.swap_btn_rect.top + 1.0,
                right: self.swap_btn_rect.right,
                bottom: mid_y + 1.0,
            };
            let bot_arrow = D2D_RECT_F {
                left: self.swap_btn_rect.left,
                top: mid_y - 2.0,
                right: self.swap_btn_rect.right,
                bottom: self.swap_btn_rect.bottom - 1.0,
            };
            self.draw_glyph("→", top_arrow);
            self.draw_glyph("←", bot_arrow);

            let s0 = media.sessions[0].clone();
            let s1 = media.sessions[1].clone();
            self.draw_session_pane(0, &s0, left, body_top, w * 0.5 - 6.0, content_h, config.vinyl_art, now);
            self.draw_session_pane(1, &s1, mid_x + 6.0, body_top, w * 0.5 - 6.0, content_h, config.vinyl_art, now);

            let strip_top = body_top + content_h;
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: left + 18.0,
                    y: strip_top,
                },
                D2D_POINT_2F {
                    x: left + w - 18.0,
                    y: strip_top,
                },
                &self.divider_brush,
                1.0,
                None,
            );
            let vol_y = strip_top + vol_strip_h * 0.5;
            self.draw_volume_slider(0, &s0, left + 18.0, mid_x - 14.0, vol_y);
            self.draw_volume_slider(1, &s1, mid_x + 14.0, left + w - 18.0, vol_y);
        } else if let Some(s0) = media.sessions.first().cloned() {
            self.active_btn_groups = 1;
            let vol_strip_h = 34.0;
            let content_h = body_h - vol_strip_h;
            if self.lyrics_panel_open {
                self.draw_lyrics_pane(
                    &s0,
                    left,
                    body_top,
                    w,
                    content_h,
                    config.lyrics_anim_style,
                    config.active_lyrics_speed_pct(),
                    now,
                );
            } else {
                self.draw_session_pane(0, &s0, left, body_top, w, content_h, config.vinyl_art, now);
            }

            let strip_top = body_top + content_h;
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: left + 18.0,
                    y: strip_top,
                },
                D2D_POINT_2F {
                    x: left + w - 18.0,
                    y: strip_top,
                },
                &self.divider_brush,
                1.0,
                None,
            );
            let vol_y = strip_top + vol_strip_h * 0.5;
            let cc_w = 34.0;
            let lyr_w = 54.0;
            let pill_h = 20.0;
            let cc_r = D2D_RECT_F {
                left: left + w - 16.0 - cc_w,
                top: vol_y - pill_h * 0.5,
                right: left + w - 16.0,
                bottom: vol_y + pill_h * 0.5,
            };
            let lyr_r = D2D_RECT_F {
                left: cc_r.left - 5.0 - lyr_w,
                top: vol_y - pill_h * 0.5,
                right: cc_r.left - 5.0,
                bottom: vol_y + pill_h * 0.5,
            };
            self.lyrics_toggle_rect = lyr_r;
            self.cc_toggle_rect = cc_r;
            self.draw_volume_slider(0, &s0, left + 18.0, lyr_r.left - 10.0, vol_y);

            for (r, lbl, active) in [
                (lyr_r, crate::i18n::t("Sözler", "Lyrics"), self.lyrics_panel_open),
                (cc_r, "CC", self.captions_enabled),
            ] {
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if active { &self.btn_hover_brush } else { self.brush_for_btn(r) },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if active { &self.accent_brush } else { &self.border_brush },
                    if active { 1.1 } else { 0.7 },
                    None,
                );
                self.draw_glyph_colored(
                    lbl,
                    r,
                    if active { &self.text_brush } else { &self.subtext_brush },
                );
            }
        } else {
            self.active_btn_groups = 0;
            let cx = left + w * 0.5;
            let badge_cy = body_top + 44.0;

            // Frosted circular music badge
            let badge_rect = rect_centered(cx, badge_cy, 22.0);
            let badge_rr = D2D1_ROUNDED_RECT {
                rect: badge_rect,
                radiusX: 22.0,
                radiusY: 22.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&badge_rr, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&badge_rr, &self.accent_brush, 1.1, None);
            icons::draw_music_note_icon(&self.d2d_ctx, cx, badge_cy, 20.0, &self.accent_brush);

            let title_rect = D2D_RECT_F {
                left: left + 20.0,
                top: body_top + 74.0,
                right: left + w - 20.0,
                bottom: body_top + 96.0,
            };
            self.draw_glyph_colored(
            crate::i18n::t("Şu an bir şey çalmıyor", "Nothing Playing"),
            title_rect,
            &self.text_brush,
        );

            let sub_rect = D2D_RECT_F {
                left: left + 20.0,
                top: body_top + 96.0,
                right: left + w - 20.0,
                bottom: body_top + 116.0,
            };
            self.draw_glyph_colored(
                crate::i18n::t(
                "Müzik veya video başlattığında kontroller burada görünür",
                "Play music or video to show controls here",
            ),
                sub_rect,
                &self.subtext_brush,
            );

            // Dynamic quick launch button for user's preferred / detected music player
            let (launch_lbl, _) = config.resolved_player_button_and_target();
            let btn_w = 156.0;
            let btn_h = 26.0;
            let btn_rect = D2D_RECT_F {
                left: cx - btn_w * 0.5,
                top: body_top + body_h - 36.0,
                right: cx + btn_w * 0.5,
                bottom: body_top + body_h - 36.0 + btn_h,
            };
            self.launch_spotify_rect = btn_rect;
            let btn_rr = D2D1_ROUNDED_RECT {
                rect: btn_rect,
                radiusX: 13.0,
                radiusY: 13.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&btn_rr, self.brush_for_btn(btn_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&btn_rr, &self.accent_brush, 1.0, None);
            self.draw_glyph_colored(launch_lbl, btn_rect, &self.text_brush);
        }
    }

    unsafe fn draw_clock_page(&self, hud: &SystemHud, left: f32, top: f32, w: f32, h: f32) {
        let st = GetLocalTime();
        let time_sec = format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond);
        let (_, _, full_date) = format_local_clock_tr();
        let weather = self.weather.snapshot();

        // Big live clock with seconds (DirectWrite tabular-nums prevents 1 Hz horizontal jitter)
        let clock_w: Vec<u16> = time_sec.encode_utf16().collect();
        let clock_rect = D2D_RECT_F {
            left: left + 22.0,
            top: top + 14.0,
            right: left + w * 0.60,
            bottom: top + 64.0,
        };
        let cw = (clock_rect.right - clock_rect.left).max(40.0);
        let ch = (clock_rect.bottom - clock_rect.top).max(20.0);
        if let Ok(layout) =
            self._dwrite_factory
                .CreateTextLayout(&clock_w, &self.clock_big_format, cw, ch)
        {
            if let Some(ref typo) = self.tabular_typography {
                let _ = layout.SetTypography(
                    typo,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: clock_w.len() as u32,
                    },
                );
            }
            self.d2d_ctx.DrawTextLayout(
                D2D_POINT_2F {
                    x: clock_rect.left,
                    y: clock_rect.top,
                },
                &layout,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        } else {
            self.d2d_ctx.DrawText(
                &clock_w,
                &self.clock_big_format,
                &clock_rect,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        let date_w: Vec<u16> = full_date.encode_utf16().collect();
        let date_rect = D2D_RECT_F {
            left: left + 24.0,
            top: top + 66.0,
            right: left + w * 0.60,
            bottom: top + 90.0,
        };
        self.d2d_ctx.DrawText(
            &date_w,
            &self.title_format,
            &date_rect,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Right card: Weather
        if let Some(wx) = weather {
            let card_rect = D2D_RECT_F {
                left: left + w * 0.60,
                top: top + 14.0,
                right: left + w - 16.0,
                bottom: top + 96.0,
            };
            let card_r = concentric_radius(NOTCH_EXPANDED_RADIUS, 16.0);
            let card_rr = D2D1_ROUNDED_RECT {
                rect: card_rect,
                radiusX: card_r,
                radiusY: card_r,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&card_rr, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&card_rr, &self.border_brush, 0.8, None);

            let sun_c = if matches!(wx.icon, "🌧" | "🌦") {
                D2D1_COLOR_F {
                    r: 0.42,
                    g: 0.78,
                    b: 1.0,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.82,
                    b: 0.28,
                    a: 1.0,
                }
            };
            self.eq_bar_brush.SetColor(&sun_c);
            icons::draw_weather_icon(
                &self.d2d_ctx,
                card_rect.left + 32.0,
                card_rect.top + 22.0,
                18.0,
                wx.icon,
                &self.eq_bar_brush,
                &self.text_brush,
            );
            let temp_rect = D2D_RECT_F {
                left: card_rect.left + 44.0,
                top: card_rect.top + 8.0,
                right: card_rect.right - 8.0,
                bottom: card_rect.top + 36.0,
            };
            self.draw_glyph_colored(&format!("{}°C", wx.temp_c), temp_rect, &self.text_brush);

            let cond_rect = D2D_RECT_F {
                left: card_rect.left + 6.0,
                top: card_rect.top + 38.0,
                right: card_rect.right - 6.0,
                bottom: card_rect.top + 58.0,
            };
            self.draw_glyph_colored(
                crate::i18n::weather_cond(wx.condition),
                cond_rect,
                &self.subtext_brush,
            );

            let city_rect = D2D_RECT_F {
                left: card_rect.left + 6.0,
                top: card_rect.top + 56.0,
                right: card_rect.right - 6.0,
                bottom: card_rect.bottom - 4.0,
            };
            self.draw_glyph_colored(&wx.city, city_rect, &self.subtext_brush);
        }

        // Bottom strip: Live Laptop Battery status
        let strip_top = top + h - 38.0;
        let strip_rect = D2D_RECT_F {
            left: left + 18.0,
            top: strip_top,
            right: left + w - 18.0,
            bottom: strip_top + 26.0,
        };
        let strip_rr = D2D1_ROUNDED_RECT {
            rect: strip_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&strip_rr, &self.btn_bg_brush);

        if let Some((charging, pct)) = hud.power() {
            let tint = if charging {
                D2D1_COLOR_F {
                    r: 0.22,
                    g: 0.88,
                    b: 0.48,
                    a: 1.0,
                }
            } else if pct <= 20 {
                D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.34,
                    b: 0.30,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.85,
                    g: 0.93,
                    b: 1.0,
                    a: 1.0,
                }
            };
            self.eq_bar_brush.SetColor(&tint);
            icons::draw_battery_icon(
                &self.d2d_ctx,
                &self.d2d_factory,
                strip_rect.left + 22.0,
                strip_top + 13.0,
                18.0,
                pct,
                charging,
                &self.text_brush,
                &self.eq_bar_brush,
            );
            let status_text = if charging {
                if crate::i18n::is_en() {
                    format!("Charging  ·  {}%", pct)
                } else {
                    format!("Şarj Oluyor  ·  %{}", pct)
                }
            } else if crate::i18n::is_en() {
                format!("Battery  ·  {}%", pct)
            } else {
                format!("Pil  ·  %{}", pct)
            };
            let lbl_rect = D2D_RECT_F {
                left: strip_rect.left + 40.0,
                top: strip_top,
                right: strip_rect.right - 12.0,
                bottom: strip_top + 26.0,
            };
            self.draw_glyph_colored(&status_text, lbl_rect, &self.text_brush);
        } else {
            self.draw_glyph_colored(
            crate::i18n::t("Masaüstü Güç Modu", "Desktop Power Mode"),
            strip_rect,
            &self.subtext_brush,
        );
        }
    }

    unsafe fn draw_audio_page(
        &mut self,
        media: &MediaState,
        hud: &SystemHud,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let (pct, muted) = hud.master_volume();
        let pad = 16.0;

        // Clear stale seek rects from Media tab so clicks never seek playback
        for b in &mut self.session_btns {
            b.progress = D2D_RECT_F::default();
        }

        // 1. Top strip: Clean Master System Volume bar + Mic Mute toggle (32px tall)
        let master_card = D2D_RECT_F {
            left: left + pad,
            top: top + 8.0,
            right: left + w - pad,
            bottom: top + 40.0,
        };
        let master_rr = D2D1_ROUNDED_RECT {
            rect: master_card,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&master_rr, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&master_rr, &self.border_brush, 0.7, None);

        let cy = (master_card.top + master_card.bottom) * 0.5;
        let mute_btn = rect_centered(master_card.left + 18.0, cy, 12.0);
        self.master_mute_rect = mute_btn;
        let mute_rr = D2D1_ROUNDED_RECT {
            rect: mute_btn,
            radiusX: 12.0,
            radiusY: 12.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&mute_rr, self.brush_for_btn(mute_btn));

        let icon_brush = if muted || pct == 0 {
            &self.subtext_brush
        } else {
            &self.text_brush
        };
        icons::draw_volume_icon(
            &self.d2d_ctx,
            &self.d2d_factory,
            master_card.left + 18.0,
            cy,
            14.5,
            pct,
            muted,
            icon_brush,
        );

        // Far-right Mic Mute pill inside master strip + live VU halo ring
        let mic = hud.mic_state();
        let mic_btn = rect_centered(master_card.right - 18.0, cy, 12.0);
        self.mic_mute_rect = mic_btn;
        let mic_rr = D2D1_ROUNDED_RECT {
            rect: mic_btn,
            radiusX: 12.0,
            radiusY: 12.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&mic_rr, self.brush_for_btn(mic_btn));
        if mic.available && !mic.muted && mic.peak > 0.02 {
            let vu_c = D2D1_COLOR_F {
                r: 0.28,
                g: 0.92,
                b: 0.54,
                a: (0.35 + mic.peak * 0.65).min(1.0),
            };
            self.eq_bar_brush.SetColor(&vu_c);
            let ring_r = 12.0 + mic.peak * 3.0;
            self.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: master_card.right - 18.0,
                        y: cy,
                    },
                    radiusX: ring_r,
                    radiusY: ring_r,
                },
                &self.eq_bar_brush,
                1.4 + mic.peak * 1.2,
                None,
            );
        }
        if mic.available && (mic.muted || mic.in_use) {
            let mc = if mic.muted {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.30,
                    b: 0.26,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.62,
                    b: 0.14,
                    a: 1.0,
                }
            };
            self.eq_bar_brush.SetColor(&mc);
            self.d2d_ctx
                .DrawRoundedRectangle(&mic_rr, &self.eq_bar_brush, 1.0, None);
            icons::draw_mic_icon(
                &self.d2d_ctx,
                master_card.right - 18.0,
                cy,
                13.5,
                mic.muted,
                &self.eq_bar_brush,
            );
        } else {
            icons::draw_mic_icon(
                &self.d2d_ctx,
                master_card.right - 18.0,
                cy,
                13.5,
                mic.muted,
                &self.subtext_brush,
            );
        }

        let bar_left = master_card.left + 38.0;
        let bar_right = master_card.right - 84.0;
        let bar_h = 6.0;
        let bar_rect = D2D_RECT_F {
            left: bar_left,
            top: cy - bar_h * 0.5,
            right: bar_right,
            bottom: cy + bar_h * 0.5,
        };
        self.master_vol_rect = bar_rect;

        let track = D2D1_ROUNDED_RECT {
            rect: bar_rect,
            radiusX: 3.0,
            radiusY: 3.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&track, &self.btn_bg_brush);

        let ratio = if muted {
            0.0
        } else {
            (pct as f32 / 100.0).clamp(0.0, 1.0)
        };
        if ratio > 0.0 {
            let fill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bar_left,
                    top: bar_rect.top,
                    right: bar_left + ((bar_right - bar_left) * ratio).max(6.0),
                    bottom: bar_rect.bottom,
                },
                radiusX: 3.0,
                radiusY: 3.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&fill, &self.accent_brush);
        }

        let pct_label = if muted {
            String::from(crate::i18n::t("Sessiz", "Muted"))
        } else {
            format!("%{}", pct)
        };
        let pct_rect = D2D_RECT_F {
            left: bar_right + 4.0,
            top: master_card.top,
            right: mic_btn.left - 4.0,
            bottom: master_card.bottom,
        };
        self.draw_glyph_colored(&pct_label, pct_rect, icon_brush);

        // 1b. Smart Audio Output Device Picker (22px tall: single summary bar OR direct multi-device pill row)
        let (all_devs, active_dev_id) = hud.output_devices();
        let dev_rect = D2D_RECT_F {
            left: left + pad,
            top: top + 45.0,
            right: left + w - pad,
            bottom: top + 67.0,
        };
        if self.output_picker_open && all_devs.len() >= 2 {
            let show_n = all_devs.len().min(3);
            let gap = 5.0;
            let pill_w = ((dev_rect.right - dev_rect.left) - gap * (show_n as f32 - 1.0)) / show_n as f32;
            for (di, dev) in all_devs.iter().take(show_n).enumerate() {
                let px = dev_rect.left + di as f32 * (pill_w + gap);
                let pr = D2D_RECT_F {
                    left: px,
                    top: dev_rect.top,
                    right: px + pill_w,
                    bottom: dev_rect.bottom,
                };
                self.output_picker_rects.push((pr, dev.id.clone()));
                let is_active = active_dev_id.as_deref() == Some(dev.id.as_str());
                let prr = D2D1_ROUNDED_RECT {
                    rect: pr,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx.FillRoundedRectangle(
                    &prr,
                    if is_active {
                        &self.btn_hover_brush
                    } else {
                        self.brush_for_btn(pr)
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &prr,
                    if is_active {
                        &self.accent_brush
                    } else {
                        &self.border_brush
                    },
                    if is_active { 1.05 } else { 0.65 },
                    None,
                );
                let lbl_r = D2D_RECT_F {
                    left: pr.left + 8.0,
                    top: pr.top,
                    right: pr.right - 8.0,
                    bottom: pr.bottom,
                };
                let dev_pill_txt = if let Some(bpct) = hud.battery_for_audio_device(&dev.name) {
                    format!("{} · %{bpct}", dev.name)
                } else {
                    dev.name.clone()
                };
                self.draw_glyph_colored(
                    &dev_pill_txt,
                    lbl_r,
                    if is_active {
                        &self.text_brush
                    } else {
                        &self.subtext_brush
                    },
                );
            }
        } else {
            self.output_picker_open = false;
            let (dev_name, dev_hp, dev_idx, dev_total) = hud.active_output_summary();
            self.output_device_rect = dev_rect;
            let dev_rr = D2D1_ROUNDED_RECT {
                rect: dev_rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&dev_rr, self.brush_for_btn(dev_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&dev_rr, &self.border_brush, 0.65, None);
            let dev_cy = (dev_rect.top + dev_rect.bottom) * 0.5;
            let dev_bt_kind = crate::hud::classify_bt_device(&dev_name);
            if matches!(dev_bt_kind, crate::hud::BluetoothDeviceKind::Earbuds) {
                icons::draw_earbuds_icon(
                    &self.d2d_ctx,
                    dev_rect.left + 16.0,
                    dev_cy,
                    13.5,
                    &self.accent_brush,
                );
            } else if dev_hp || matches!(dev_bt_kind, crate::hud::BluetoothDeviceKind::Headphones) {
                icons::draw_headphones_icon(
                    &self.d2d_ctx,
                    dev_rect.left + 16.0,
                    dev_cy,
                    13.0,
                    &self.accent_brush,
                );
            } else {
                icons::draw_volume_icon(
                    &self.d2d_ctx,
                    &self.d2d_factory,
                    dev_rect.left + 16.0,
                    dev_cy,
                    13.0,
                    75,
                    false,
                    &self.accent_brush,
                );
            }
            // Match the active output device's Bluetooth battery % (fallback to any connected BT audio battery if headphone)
            let active_bt_bat = hud.battery_for_audio_device(&dev_name).or_else(|| {
                if dev_hp || !matches!(dev_bt_kind, crate::hud::BluetoothDeviceKind::Generic) {
                    hud.connected_bt_devices()
                        .into_iter()
                        .find_map(|d| d.battery)
                } else {
                    None
                }
            });
            let right_reserve = if active_bt_bat.is_some() { 150.0 } else { 98.0 };
            let dev_lbl_r = D2D_RECT_F {
                left: dev_rect.left + 30.0,
                top: dev_rect.top,
                right: dev_rect.right - right_reserve,
                bottom: dev_rect.bottom,
            };
            let dev_w: Vec<u16> = dev_name.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &dev_w,
                &self.artist_format,
                &dev_lbl_r,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            if let Some(pct) = active_bt_bat {
                let bat_c = if pct <= 20 {
                    D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.30, a: 1.0 }
                } else if pct <= 50 {
                    D2D1_COLOR_F { r: 1.0, g: 0.76, b: 0.24, a: 1.0 }
                } else {
                    D2D1_COLOR_F { r: 0.28, g: 0.90, b: 0.54, a: 1.0 }
                };
                let badge_r = D2D_RECT_F {
                    left: dev_rect.right - 144.0,
                    top: dev_rect.top + 3.0,
                    right: dev_rect.right - 96.0,
                    bottom: dev_rect.bottom - 3.0,
                };
                let badge_rr = D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                    r: bat_c.r,
                    g: bat_c.g,
                    b: bat_c.b,
                    a: 0.16,
                });
                self.d2d_ctx.FillRoundedRectangle(&badge_rr, &self.eq_bar_brush);
                self.eq_bar_brush.SetColor(&bat_c);
                self.d2d_ctx.DrawRoundedRectangle(&badge_rr, &self.eq_bar_brush, 0.75, None);
                let bat_txt = if crate::i18n::is_en() {
                    format!("{pct}%")
                } else {
                    format!("%{pct}")
                };
                self.draw_glyph_colored(&bat_txt, badge_r, &self.eq_bar_brush);
            }
            let switch_lbl = if dev_total >= 2 {
                format!("({}/{}) {} ▾", dev_idx + 1, dev_total, crate::i18n::t("Seç", "Switch"))
            } else {
                String::from(crate::i18n::t("Aktif Çıkış", "Active Output"))
            };
            let sw_r = D2D_RECT_F {
                left: dev_rect.right - 102.0,
                top: dev_rect.top,
                right: dev_rect.right - 8.0,
                bottom: dev_rect.bottom,
            };
            self.draw_glyph_colored(
                &switch_lbl,
                sw_r,
                if dev_total >= 2 {
                    &self.accent_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // 2. Middle 2-Column Split (adapts cleanly when 3-4 audio apps need 2 mixer rows)
        let app_sessions = hud.app_sessions();
        let mixer_rows = if app_sessions.len() >= 3 { 2 } else { 1 };
        let mid_top = top + 72.0;
        let mid_bot = top + h - if mixer_rows == 2 { 52.0 } else { 30.0 };
        let col_gap = 10.0;
        let inner_w = w - pad * 2.0 - col_gap;
        let left_col_w = inner_w * 0.42;
        let right_col_x = left + pad + left_col_w + col_gap;

        // Left Card: Quick Volume Presets (clean 2 rows: [%25, %50, %75] / [Sessiz, %100])
        let vol_card = D2D_RECT_F {
            left: left + pad,
            top: mid_top,
            right: left + pad + left_col_w,
            bottom: mid_bot,
        };
        let audio_card_r = concentric_radius(NOTCH_EXPANDED_RADIUS, pad);
        let vol_card_rr = D2D1_ROUNDED_RECT {
            rect: vol_card,
            radiusX: audio_card_r,
            radiusY: audio_card_r,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&vol_card_rr, &self.btn_bg_brush);

        let vp = 8.0;
        let v_gap = 6.0;
        let row_h = ((mid_bot - mid_top) - vp * 2.0 - v_gap) * 0.5;
        let top_row_w = (left_col_w - vp * 2.0 - v_gap * 2.0) / 3.0;
        let bot_row_w = (left_col_w - vp * 2.0 - v_gap) * 0.5;

        let preset_layout: [(&str, u8, D2D_RECT_F); 5] = [
            (
                "%25",
                25,
                D2D_RECT_F {
                    left: vol_card.left + vp,
                    top: vol_card.top + vp,
                    right: vol_card.left + vp + top_row_w,
                    bottom: vol_card.top + vp + row_h,
                },
            ),
            (
                "%50",
                50,
                D2D_RECT_F {
                    left: vol_card.left + vp + top_row_w + v_gap,
                    top: vol_card.top + vp,
                    right: vol_card.left + vp + top_row_w * 2.0 + v_gap,
                    bottom: vol_card.top + vp + row_h,
                },
            ),
            (
                "%75",
                75,
                D2D_RECT_F {
                    left: vol_card.left + vp + (top_row_w + v_gap) * 2.0,
                    top: vol_card.top + vp,
                    right: vol_card.right - vp,
                    bottom: vol_card.top + vp + row_h,
                },
            ),
            (
                crate::i18n::t("Sessiz", "Mute"),
                0,
                D2D_RECT_F {
                    left: vol_card.left + vp,
                    top: vol_card.top + vp + row_h + v_gap,
                    right: vol_card.left + vp + bot_row_w,
                    bottom: vol_card.bottom - vp,
                },
            ),
            (
                "%100",
                100,
                D2D_RECT_F {
                    left: vol_card.left + vp + bot_row_w + v_gap,
                    top: vol_card.top + vp + row_h + v_gap,
                    right: vol_card.right - vp,
                    bottom: vol_card.bottom - vp,
                },
            ),
        ];

        for (i, &(label, val, rect)) in preset_layout.iter().enumerate() {
            self.vol_preset_rects[i] = (rect, val);
            let active = (val == 0 && (muted || pct == 0)) || (!muted && pct == val);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
            if active {
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.accent_brush, 1.0, None);
            }
            self.draw_glyph_colored(
                label,
                rect,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // Right Card: Clean 5-Band EQ (Top row: 4 preset pills | Bottom: 5 spacious vertical faders)
        let eq_card = D2D_RECT_F {
            left: right_col_x,
            top: mid_top,
            right: left + w - pad,
            bottom: mid_bot,
        };
        let eq_card_rr = D2D1_ROUNDED_RECT {
            rect: eq_card,
            radiusX: audio_card_r,
            radiusY: audio_card_r,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&eq_card_rr, &self.btn_bg_brush);

        let eq_presets: [(&str, EqPreset); 4] = [
            (crate::i18n::t("Düz", "Flat"), EqPreset::Flat),
            (crate::i18n::t("Bas+", "Bass+"), EqPreset::BassBoost),
            (crate::i18n::t("Vokal", "Vocal"), EqPreset::Vocal),
            (crate::i18n::t("Tiz+", "Treble+"), EqPreset::Treble),
        ];
        let ep_pad = 7.0;
        let ep_gap = 5.0;
        let ep_w = ((eq_card.right - eq_card.left) - ep_pad * 2.0 - ep_gap * 3.0) / 4.0;
        let ep_top = eq_card.top + 6.0;
        let ep_bot = ep_top + 18.0;
        for (i, &(lbl, preset)) in eq_presets.iter().enumerate() {
            let rx = eq_card.left + ep_pad + i as f32 * (ep_w + ep_gap);
            let r = D2D_RECT_F {
                left: rx,
                top: ep_top,
                right: rx + ep_w,
                bottom: ep_bot,
            };
            self.eq_preset_rects[i] = (r, preset);
            let active = self.eq.preset == preset;
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 9.0,
                radiusY: 9.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(r));
            if active {
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.accent_brush, 1.0, None);
            }
            self.draw_glyph_colored(
                lbl,
                r,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // 5 vertical EQ sliders cleanly underneath the preset row
        let bands_left = eq_card.left + 10.0;
        let bands_right = eq_card.right - 10.0;
        let slot_w = (bands_right - bands_left) / 5.0;
        let slider_top = ep_bot + 7.0;
        let slider_bot = eq_card.bottom - 17.0;
        let slider_h = (slider_bot - slider_top).max(20.0);

        for i in 0..5 {
            let cx = bands_left + (i as f32 + 0.5) * slot_w;
            self.eq_band_rects[i] = D2D_RECT_F {
                left: cx - slot_w * 0.44,
                top: slider_top - 3.0,
                right: cx + slot_w * 0.44,
                bottom: slider_bot + 3.0,
            };

            let track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 2.2,
                    top: slider_top,
                    right: cx + 2.2,
                    bottom: slider_bot,
                },
                radiusX: 2.2,
                radiusY: 2.2,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&track, &self.btn_bg_brush);

            let norm = ((self.eq.gains_db[i] + 12.0) / 24.0).clamp(0.0, 1.0);
            let knob_y = slider_bot - norm * slider_h;
            let t = i as f32 / 4.0;
            let c = D2D1_COLOR_F {
                r: self.current_accent.r + (self.current_secondary.r - self.current_accent.r) * t,
                g: self.current_accent.g + (self.current_secondary.g - self.current_accent.g) * t,
                b: self.current_accent.b + (self.current_secondary.b - self.current_accent.b) * t,
                a: 1.0,
            };
            self.eq_bar_brush.SetColor(&c);

            let fill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 2.2,
                    top: knob_y,
                    right: cx + 2.2,
                    bottom: slider_bot,
                },
                radiusX: 2.2,
                radiusY: 2.2,
            };
            self.d2d_ctx.FillRoundedRectangle(&fill, &self.eq_bar_brush);

            let knob = D2D1_ROUNDED_RECT {
                rect: rect_centered(cx, knob_y, 3.8),
                radiusX: 3.8,
                radiusY: 3.8,
            };
            self.d2d_ctx.FillRoundedRectangle(&knob, &self.text_brush);

            let lbl_r = D2D_RECT_F {
                left: cx - slot_w * 0.5,
                top: slider_bot + 2.0,
                right: cx + slot_w * 0.5,
                bottom: eq_card.bottom - 1.0,
            };
            self.draw_glyph_colored(eq_band_label(i), lbl_r, &self.subtext_brush);
        }

        // 3. Bottom Strip: Real Windows App Volume Mixer (1 row for 1-2 apps, 2x2 grid for 3-4 apps)
        let _ = media;
        self.active_btn_groups = 0;
        if !app_sessions.is_empty() {
            let show_n = app_sessions.len().min(4);
            let cols = if show_n == 1 { 1 } else { 2 };
            let gap = 12.0;
            let slot_w = ((w - pad * 2.0) - gap * (cols as f32 - 1.0)) / cols as f32;
            let name_w = if cols == 1 { 108.0 } else { 64.0 };
            let max_chars = if cols == 1 { 16usize } else { 9usize };
            for (i, app) in app_sessions.iter().take(show_n).enumerate() {
                let row = i / 2;
                let col = i % 2;
                let app_y = if mixer_rows == 2 {
                    if row == 0 {
                        top + h - 38.0
                    } else {
                        top + h - 15.0
                    }
                } else {
                    top + h - 15.0
                };
                let ax = left + pad + col as f32 * (slot_w + gap);
                let icon_sz = 18.0;
                let icon_r = D2D_RECT_F {
                    left: ax,
                    top: app_y - icon_sz * 0.5,
                    right: ax + icon_sz,
                    bottom: app_y + icon_sz * 0.5,
                };
                let name_r = D2D_RECT_F {
                    left: icon_r.right + 5.0,
                    top: app_y - 9.0,
                    right: icon_r.right + 5.0 + name_w,
                    bottom: app_y + 9.0,
                };
                let mute_r = D2D_RECT_F {
                    left: ax,
                    top: app_y - 10.0,
                    right: name_r.right,
                    bottom: app_y + 10.0,
                };
                let bar_left = name_r.right + 4.0;
                let bar_right = ax + slot_w - 44.0;
                let slider_r = D2D_RECT_F {
                    left: bar_left,
                    top: app_y - 2.2,
                    right: bar_right,
                    bottom: app_y + 2.2,
                };
                self.app_mixer_rects.push((app.pid, mute_r, slider_r));

                // Native Windows app logo (faded + red slash when muted)
                if let Some(bmp) = self.app_icon_cache.get(&app.exe_path) {
                    self.d2d_ctx.DrawBitmap(
                        bmp,
                        Some(&icon_r),
                        if app.muted { 0.35 } else { 1.0 },
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                } else {
                    icons::draw_volume_icon(
                        &self.d2d_ctx,
                        &self.d2d_factory,
                        ax + icon_sz * 0.5,
                        app_y,
                        13.0,
                        app.volume,
                        app.muted,
                        if app.muted {
                            &self.subtext_brush
                        } else {
                            &self.text_brush
                        },
                    );
                }
                if app.muted {
                    let slash_c = D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.32,
                        b: 0.28,
                        a: 0.95,
                    };
                    self.eq_bar_brush.SetColor(&slash_c);
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: icon_r.left + 1.5,
                            y: icon_r.top + 1.5,
                        },
                        D2D_POINT_2F {
                            x: icon_r.right - 1.5,
                            y: icon_r.bottom - 1.5,
                        },
                        &self.eq_bar_brush,
                        1.7,
                        None,
                    );
                }

                // Cleanly truncated single-line app name (never wraps or overflows)
                let short_name = truncate_label(&app.name, max_chars);
                let name_u16: Vec<u16> = short_name.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &name_u16,
                    &self.artist_format,
                    &name_r,
                    if app.muted {
                        &self.subtext_brush
                    } else {
                        &self.text_brush
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                let track_rr = D2D1_ROUNDED_RECT {
                    rect: slider_r,
                    radiusX: 2.2,
                    radiusY: 2.2,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&track_rr, &self.btn_bg_brush);

                let ratio = if app.muted {
                    0.0
                } else {
                    (app.volume as f32 / 100.0).clamp(0.0, 1.0)
                };
                if ratio > 0.0 && bar_right > bar_left {
                    let vw = (bar_right - bar_left) * ratio;
                    let fill_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_left,
                            top: slider_r.top,
                            right: bar_left + vw.max(4.0),
                            bottom: slider_r.bottom,
                        },
                        radiusX: 2.2,
                        radiusY: 2.2,
                    };
                    self.d2d_ctx
                        .FillRoundedRectangle(&fill_rr, &self.accent_brush);
                    self.d2d_ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: bar_left + vw,
                                y: app_y,
                            },
                            radiusX: 3.6,
                            radiusY: 3.6,
                        },
                        &self.text_brush,
                    );
                }

                let pct_r = D2D_RECT_F {
                    left: bar_right + 4.0,
                    top: app_y - 9.0,
                    right: ax + slot_w + 2.0,
                    bottom: app_y + 9.0,
                };
                let pct_txt = if app.muted {
                    String::from("×")
                } else {
                    format!("%{}", app.volume)
                };
                self.draw_glyph_colored(&pct_txt, pct_r, &self.subtext_brush);
            }
        } else {
            let hint_rect = D2D_RECT_F {
                left: left + pad,
                top: top + h - 26.0,
                right: left + w - pad,
                bottom: top + h - 4.0,
            };
            self.draw_glyph_colored(
                crate::i18n::t(
                "Ses çıkaran uygulamalar burada görünür  ·  Ctrl+Shift+M: Mikrofon",
                "Apps playing audio appear here  ·  Ctrl+Shift+M: Mic Mute",
            ),
                hint_rect,
                &self.subtext_brush,
            );
        }
    }

    unsafe fn draw_system_page(&mut self, hud: &SystemHud, left: f32, top: f32, w: f32, h: f32) {
        let snap = self.sysmon.snapshot();
        let pad = 16.0;
        let gap = 7.0;
        let avail_w = w - pad * 2.0;

        // --- Row 1: 3 Clickable Glass Cards (CPU -> PowerCfg | GPU -> Graphics Settings | RAM -> ResMon) ---
        let row1_top = top + 6.0;
        let row1_h = 62.0;
        let card3_w = (avail_w - gap * 2.0) / 3.0;

        // 1. CPU Card
        let cpu_rect = D2D_RECT_F {
            left: left + pad,
            top: row1_top,
            right: left + pad + card3_w,
            bottom: row1_top + row1_h,
        };
        self.sys_action_rects
            .push((cpu_rect, SystemClick::OpenPowerSettings));
        self.draw_glass_card(cpu_rect);
        let cpu_color = load_tint(snap.cpu_pct, self.current_accent);
        self.draw_card_header(cpu_rect, "CPU", &format!("%{:.0}", snap.cpu_pct), cpu_color);
        let cpu_graph = D2D_RECT_F {
            left: cpu_rect.left + 8.0,
            top: cpu_rect.top + 24.0,
            right: cpu_rect.right - 8.0,
            bottom: cpu_rect.bottom - 6.0,
        };
        self.draw_sparkline(&snap.cpu_history, cpu_graph, cpu_color);

        // 2. GPU Card (NVIDIA NVML % + °C -> Windows Graphics Settings)
        let gpu_rect = D2D_RECT_F {
            left: cpu_rect.right + gap,
            top: row1_top,
            right: cpu_rect.right + gap + card3_w,
            bottom: row1_top + row1_h,
        };
        self.sys_action_rects
            .push((gpu_rect, SystemClick::OpenGraphicsSettings));
        self.draw_glass_card(gpu_rect);
        let gpu_val_str = match (snap.gpu_pct, snap.gpu_temp_c) {
            (Some(p), Some(t)) => format!("%{:.0} · {}°", p, t),
            (Some(p), None) => format!("%{:.0}", p),
            (None, Some(t)) => format!("{}°C", t),
            (None, None) => {
                if snap.gpu_available {
                    String::from(crate::i18n::t("Uyku", "Idle"))
                } else {
                    String::from("--")
                }
            }
        };
        let gpu_color = load_tint(snap.gpu_pct.unwrap_or(0.0), self.current_secondary);
        self.draw_card_header(gpu_rect, "GPU", &gpu_val_str, gpu_color);
        let gpu_graph_top = if let (Some(used), Some(tot)) = (snap.gpu_vram_used_gb, snap.gpu_vram_total_gb) {
            let vram_r = D2D_RECT_F {
                left: gpu_rect.left + 9.0,
                top: gpu_rect.top + 21.0,
                right: gpu_rect.right - 8.0,
                bottom: gpu_rect.top + 35.0,
            };
            let vram_w: Vec<u16> = format!("VRAM {:.1} / {:.0} GB", used, tot)
                .encode_utf16()
                .collect();
            self.d2d_ctx.DrawText(
                &vram_w,
                &self.artist_format,
                &vram_r,
                &self.subtext_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            gpu_rect.top + 36.0
        } else {
            gpu_rect.top + 24.0
        };
        let gpu_graph = D2D_RECT_F {
            left: gpu_rect.left + 8.0,
            top: gpu_graph_top,
            right: gpu_rect.right - 8.0,
            bottom: gpu_rect.bottom - 6.0,
        };
        self.draw_sparkline(&snap.gpu_history, gpu_graph, gpu_color);

        // 3. RAM Card (click -> Resource Monitor)
        let ram_rect = D2D_RECT_F {
            left: gpu_rect.right + gap,
            top: row1_top,
            right: left + w - pad,
            bottom: row1_top + row1_h,
        };
        self.sys_action_rects
            .push((ram_rect, SystemClick::OpenResourceMonitor));
        self.draw_glass_card(ram_rect);
        let ram_color = load_tint(snap.ram_pct, self.current_accent);
        self.draw_card_header(ram_rect, "RAM", &format!("%{:.0}", snap.ram_pct), ram_color);
        let ram_sub = D2D_RECT_F {
            left: ram_rect.left + 9.0,
            top: ram_rect.top + 25.0,
            right: ram_rect.right - 9.0,
            bottom: ram_rect.top + 42.0,
        };
        let ram_txt: Vec<u16> = format!("{:.1} / {:.0} GB", snap.ram_used_gb, snap.ram_total_gb)
            .encode_utf16()
            .collect();
        self.d2d_ctx.DrawText(
            &ram_txt,
            &self.artist_format,
            &ram_sub,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        self.draw_mini_bar(
            D2D_RECT_F {
                left: ram_rect.left + 9.0,
                top: ram_rect.bottom - 13.0,
                right: ram_rect.right - 9.0,
                bottom: ram_rect.bottom - 7.5,
            },
            (snap.ram_pct / 100.0).clamp(0.0, 1.0),
            ram_color,
        );

        // --- Row 2: Network Card + Quick Radio Toggles (left 43%) + Dynamic Multi-Disk Card (right 57%) ---
        let row2_top = row1_top + row1_h + 6.0;
        let row2_h = 56.0;
        let net_w = (avail_w - gap) * 0.43;
        let net_rect = D2D_RECT_F {
            left: left + pad,
            top: row2_top,
            right: left + pad + net_w,
            bottom: row2_top + row2_h,
        };
        self.draw_glass_card(net_rect);

        // 3 compact icon-only Radio toggles inside right side of Network card: Wi-Fi | Bluetooth | Airplane
        let radio = hud.radio_status();
        let rb_sz = 26.0;
        let rb_gap = 4.0;
        let rb_total_w = rb_sz * 3.0 + rb_gap * 2.0;
        let rb_left = net_rect.right - 8.0 - rb_total_w;
        let rb_top = net_rect.top + (row2_h - rb_sz) * 0.5;
        let radio_defs: [(u8, bool, D2D1_COLOR_F, SystemClick); 3] = [
            (
                0,
                radio.wifi_on,
                D2D1_COLOR_F { r: 0.28, g: 0.86, b: 0.56, a: 1.0 },
                SystemClick::ToggleWifi,
            ),
            (
                1,
                radio.bt_on,
                D2D1_COLOR_F { r: 0.28, g: 0.72, b: 1.0, a: 1.0 },
                SystemClick::ToggleBluetooth,
            ),
            (
                2,
                radio.airplane_on,
                D2D1_COLOR_F { r: 1.0, g: 0.68, b: 0.22, a: 1.0 },
                SystemClick::ToggleAirplane,
            ),
        ];
        for (ri, &(kind, active, color, click)) in radio_defs.iter().enumerate() {
            let rx = rb_left + ri as f32 * (rb_sz + rb_gap);
            let rr_rect = D2D_RECT_F {
                left: rx,
                top: rb_top,
                right: rx + rb_sz,
                bottom: rb_top + rb_sz,
            };
            self.sys_action_rects.push((rr_rect, click));
            let rr = D2D1_ROUNDED_RECT {
                rect: rr_rect,
                radiusX: 13.0,
                radiusY: 13.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if active {
                    &self.btn_hover_brush
                } else {
                    self.brush_for_btn(rr_rect)
                },
            );
            self.eq_bar_brush.SetColor(&color);
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if active {
                    &self.eq_bar_brush
                } else {
                    &self.border_brush
                },
                if active { 1.1 } else { 0.6 },
                None,
            );
            let icx = rx + rb_sz * 0.5;
            let icy = rb_top + rb_sz * 0.5;
            let br = if active {
                &self.eq_bar_brush
            } else {
                &self.subtext_brush
            };
            match kind {
                0 => icons::draw_wifi_icon(&self.d2d_ctx, icx, icy, 13.0, br),
                1 => icons::draw_bluetooth_icon(&self.d2d_ctx, icx, icy, 13.0, br),
                _ => icons::draw_airplane_icon(&self.d2d_ctx, icx, icy, 13.0, br),
            }
        }
        // Register card background click AFTER the 3 radio buttons so buttons take priority
        self.sys_action_rects
            .push((net_rect, SystemClick::OpenNetworkSettings));

        let net_text_right = rb_left - 4.0;
        let net_hdr = D2D_RECT_F {
            left: net_rect.left + 10.0,
            top: net_rect.top + 4.0,
            right: net_text_right,
            bottom: net_rect.top + 18.0,
        };
        let net_hdr_w: Vec<u16> = format!(
            "{} · {}",
            crate::i18n::t("Ağ", "Net"),
            crate::i18n::net_kind(snap.net_kind)
        )
            .encode_utf16()
            .collect();
        self.d2d_ctx.DrawText(
            &net_hdr_w,
            &self.artist_format,
            &net_hdr,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let down_r = D2D_RECT_F {
            left: net_rect.left + 10.0,
            top: net_rect.top + 18.0,
            right: net_text_right,
            bottom: net_rect.top + 35.0,
        };
        let down_w: Vec<u16> = format!("↓ {}", format_rate(snap.net_down_bps))
            .encode_utf16()
            .collect();
        self.eq_bar_brush.SetColor(&self.current_accent);
        self.d2d_ctx.DrawText(
            &down_w,
            &self.artist_format,
            &down_r,
            &self.eq_bar_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let up_r = D2D_RECT_F {
            left: net_rect.left + 10.0,
            top: net_rect.top + 35.0,
            right: net_text_right,
            bottom: net_rect.bottom - 3.0,
        };
        let up_w: Vec<u16> = format!("↑ {}", format_rate(snap.net_up_bps))
            .encode_utf16()
            .collect();
        self.eq_bar_brush.SetColor(&self.current_secondary);
        self.d2d_ctx.DrawText(
            &up_w,
            &self.artist_format,
            &up_r,
            &self.eq_bar_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Dynamic Multi-Disk Card (click -> Bu Bilgisayar)
        let disk_rect = D2D_RECT_F {
            left: net_rect.right + gap,
            top: row2_top,
            right: left + w - pad,
            bottom: row2_top + row2_h,
        };
        self.sys_action_rects
            .push((disk_rect, SystemClick::OpenThisPc));
        self.draw_glass_card(disk_rect);
        let d_count = snap.disks.len();
        if d_count == 0 {
            self.draw_glyph_colored(
                crate::i18n::t("Disk bilgisi yok", "No disk info"),
                disk_rect,
                &self.tertiary_brush,
            );
        } else if d_count == 1 {
            let d = &snap.disks[0];
            let dc = load_tint(d.used_pct, self.current_accent);
            self.draw_card_header(
                disk_rect,
                &format!("Disk {}:", d.letter),
                &format!("%{:.0}", d.used_pct),
                dc,
            );
            let sub_r = D2D_RECT_F {
                left: disk_rect.left + 10.0,
                top: disk_rect.top + 22.0,
                right: disk_rect.right - 10.0,
                bottom: disk_rect.top + 38.0,
            };
            let sub_w: Vec<u16> = if crate::i18n::is_en() {
            format!("{:.0} GB free  /  {:.0} GB total", d.free_gb, d.total_gb)
        } else {
            format!("{:.0} GB boş  /  {:.0} GB toplam", d.free_gb, d.total_gb)
        }
                .encode_utf16()
                .collect();
            self.d2d_ctx.DrawText(
                &sub_w,
                &self.artist_format,
                &sub_r,
                &self.subtext_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            self.draw_mini_bar(
                D2D_RECT_F {
                    left: disk_rect.left + 10.0,
                    top: disk_rect.bottom - 12.0,
                    right: disk_rect.right - 10.0,
                    bottom: disk_rect.bottom - 6.5,
                },
                (d.used_pct / 100.0).clamp(0.0, 1.0),
                dc,
            );
        } else if d_count == 2 {
            let row_h = (row2_h - 8.0) * 0.5;
            for (i, d) in snap.disks.iter().take(2).enumerate() {
                let ry = disk_rect.top + 4.0 + i as f32 * row_h;
                let dc = load_tint(d.used_pct, self.current_accent);
                let lbl_r = D2D_RECT_F {
                    left: disk_rect.left + 10.0,
                    top: ry,
                    right: disk_rect.right - 10.0,
                    bottom: ry + 14.0,
                };
                let txt: Vec<u16> = if crate::i18n::is_en() {
                    format!(
                        "{}:  {:.0} GB free / {:.0} GB  ({:.0}%)",
                        d.letter, d.free_gb, d.total_gb, d.used_pct
                    )
                } else {
                    format!(
                        "{}:  {:.0} GB boş / {:.0} GB  (%{:.0})",
                        d.letter, d.free_gb, d.total_gb, d.used_pct
                    )
                }
                .encode_utf16()
                .collect();
                self.d2d_ctx.DrawText(
                    &txt,
                    &self.artist_format,
                    &lbl_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                self.draw_mini_bar(
                    D2D_RECT_F {
                        left: disk_rect.left + 10.0,
                        top: ry + 16.0,
                        right: disk_rect.right - 10.0,
                        bottom: ry + 20.5,
                    },
                    (d.used_pct / 100.0).clamp(0.0, 1.0),
                    dc,
                );
            }
        } else {
            let cols = 2usize;
            let cell_w = (disk_rect.right - disk_rect.left - 18.0) / cols as f32;
            let cell_h = (row2_h - 8.0) * 0.5;
            for (i, d) in snap.disks.iter().take(4).enumerate() {
                let col = i % cols;
                let row = i / cols;
                let cx = disk_rect.left + 9.0 + col as f32 * (cell_w + 6.0);
                let cy = disk_rect.top + 4.0 + row as f32 * cell_h;
                let dc = load_tint(d.used_pct, self.current_accent);
                let lbl_r = D2D_RECT_F {
                    left: cx,
                    top: cy,
                    right: cx + cell_w - 4.0,
                    bottom: cy + 14.0,
                };
                let txt: Vec<u16> = if crate::i18n::is_en() {
                    format!("{}: {:.0}G free ({:.0}%)", d.letter, d.free_gb, d.used_pct)
                } else {
                    format!("{}: {:.0}G boş (%{:.0})", d.letter, d.free_gb, d.used_pct)
                }
                .encode_utf16()
                .collect();
                self.d2d_ctx.DrawText(
                    &txt,
                    &self.artist_format,
                    &lbl_r,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                self.draw_mini_bar(
                    D2D_RECT_F {
                        left: cx,
                        top: cy + 16.0,
                        right: cx + cell_w - 6.0,
                        bottom: cy + 20.0,
                    },
                    (d.used_pct / 100.0).clamp(0.0, 1.0),
                    dc,
                );
            }
        }

        // --- Row 3: Live Battery Status + Health + Cycles (left) | Icon Power Modes (right) ---
        let row3_top = row2_top + row2_h + 6.0;
        let row3_h = 22.0;
        let row3_cy = row3_top + row3_h * 0.5;

        let mode_btn_w = 36.0;
        let mode_gap = 5.0;
        let modes_total_w = mode_btn_w * 3.0 + mode_gap * 2.0;
        let modes_left = left + w - pad - modes_total_w;

        // Battery icon + status + charge ETA on the left
        let (has_bat, bat_pct, bat_charging, bat_mins_to_full) = match hud.power_info() {
            Some(p) => (true, p.percent, p.charging, p.mins_to_full),
            None => (false, 0, false, None),
        };
        let bat_text_left = if has_bat {
            let bat_c = if bat_charging {
                D2D1_COLOR_F {
                    r: 0.30,
                    g: 0.90,
                    b: 0.52,
                    a: 1.0,
                }
            } else if bat_pct <= 20 {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.38,
                    b: 0.38,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.92,
                    g: 0.95,
                    b: 1.0,
                    a: 1.0,
                }
            };
            self.eq_bar_brush.SetColor(&bat_c);
            icons::draw_battery_icon(
                &self.d2d_ctx,
                &self.d2d_factory,
                left + pad + 11.0,
                row3_cy,
                16.0,
                bat_pct,
                bat_charging,
                &self.text_brush,
                &self.eq_bar_brush,
            );
            left + pad + 26.0
        } else {
            left + pad + 2.0
        };
        let status_str = if has_bat {
            let en = crate::i18n::is_en();
            if bat_charging {
                if bat_pct >= 100 {
                    match snap.battery_health_pct {
                        Some(h) if en => format!("100% Full · Health {h}%"),
                        Some(h) => format!("%100 Tam Dolu · Sağlık %{h}"),
                        None if en => String::from("100% Full"),
                        None => String::from("%100 Tam Dolu"),
                    }
                } else if let Some(mins) = bat_mins_to_full {
                    if en {
                        format!("{bat_pct}% Charging · {mins}m left")
                    } else {
                        format!("%{bat_pct} Şarj · {} kaldı", crate::hud::format_charge_eta_tr(mins))
                    }
                } else {
                    match snap.battery_health_pct {
                        Some(h) if en => format!("{bat_pct}% Charging · Health {h}%"),
                        Some(h) => format!("%{bat_pct} Şarjda · Sağlık %{h}"),
                        None if en => format!("{bat_pct}% Charging"),
                        None => format!("%{bat_pct} Şarjda"),
                    }
                }
            } else {
                match (snap.battery_health_pct, snap.battery_cycles) {
                    (Some(h), Some(c)) if c > 0 => {
                        if en {
                            format!("{bat_pct}% Battery · Health {h}% · {c} cyc")
                        } else {
                            format!("%{bat_pct} Pil · Sağlık %{h} · {c}d")
                        }
                    }
                    (Some(h), _) => {
                        if en {
                            format!("{bat_pct}% Battery · Health {h}%")
                        } else {
                            format!("%{bat_pct} Pil · Sağlık %{h}")
                        }
                    }
                    _ => {
                        if en {
                            format!("{bat_pct}% Battery · {}", format_uptime_tr(snap.uptime_secs))
                        } else {
                            format!("%{bat_pct} Pilde · {}", format_uptime_tr(snap.uptime_secs))
                        }
                    }
                }
            }
        } else {
            format!("{}: {}", crate::i18n::t("Çalışma", "Uptime"), format_uptime_tr(snap.uptime_secs))
        };
        // Live Bluetooth device battery pills (up to 2 connected BT devices with battery, e.g. Earbuds + Mouse)
        let bt_pills: Vec<crate::hud::BluetoothDeviceInfo> = hud
            .connected_bt_devices()
            .into_iter()
            .filter(|d| d.battery.is_some())
            .take(2)
            .collect();
        let mut bt_strip_left = modes_left;
        if !bt_pills.is_empty() {
            let pill_w = 96.0;
            let pill_gap = 5.0;
            let mut cursor_right = modes_left - 8.0;
            for dev in bt_pills.iter().rev() {
                let pct = dev.battery.unwrap_or(0);
                let pr = D2D_RECT_F {
                    left: cursor_right - pill_w,
                    top: row3_top + 1.0,
                    right: cursor_right,
                    bottom: row3_top + row3_h - 1.0,
                };
                cursor_right = pr.left - pill_gap;
                bt_strip_left = pr.left;

                let bat_c = if pct <= 20 {
                    D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.30, a: 1.0 }
                } else if pct <= 50 {
                    D2D1_COLOR_F { r: 1.0, g: 0.76, b: 0.24, a: 1.0 }
                } else {
                    D2D1_COLOR_F { r: 0.28, g: 0.90, b: 0.54, a: 1.0 }
                };
                let prr = D2D1_ROUNDED_RECT { rect: pr, radiusX: 10.0, radiusY: 10.0 };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                    r: bat_c.r,
                    g: bat_c.g,
                    b: bat_c.b,
                    a: 0.14,
                });
                self.d2d_ctx.FillRoundedRectangle(&prr, &self.eq_bar_brush);
                self.eq_bar_brush.SetColor(&bat_c);
                self.d2d_ctx.DrawRoundedRectangle(&prr, &self.eq_bar_brush, 0.75, None);

                let icx = pr.left + 11.0;
                let icy = (pr.top + pr.bottom) * 0.5;
                match dev.kind {
                    crate::hud::BluetoothDeviceKind::Earbuds => {
                        icons::draw_earbuds_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    crate::hud::BluetoothDeviceKind::Headphones => {
                        icons::draw_headphones_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    crate::hud::BluetoothDeviceKind::Mouse => {
                        icons::draw_mouse_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    crate::hud::BluetoothDeviceKind::Keyboard => {
                        icons::draw_keyboard_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    crate::hud::BluetoothDeviceKind::Gamepad => {
                        icons::draw_gamepad_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    crate::hud::BluetoothDeviceKind::Watch => {
                        icons::draw_watch_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                    _ => {
                        icons::draw_bluetooth_icon(&self.d2d_ctx, icx, icy, 11.5, &self.eq_bar_brush);
                    }
                }
                let first_word = dev.name.split_whitespace().next().unwrap_or(&dev.name);
                let mut short_name: String = first_word.chars().take(6).collect();
                if let Some(first_c) = short_name.chars().next() {
                    if first_c.is_ascii_lowercase() {
                        short_name = format!("{}{}", first_c.to_ascii_uppercase(), &short_name[1..]);
                    }
                }
                let lbl = if crate::i18n::is_en() {
                    format!("{short_name} {pct}%")
                } else {
                    format!("{short_name} %{pct}")
                };
                let tr = D2D_RECT_F {
                    left: pr.left + 18.0,
                    top: pr.top,
                    right: pr.right - 3.0,
                    bottom: pr.bottom,
                };
                self.draw_glyph_colored(&lbl, tr, &self.eq_bar_brush);
            }
        }

        let status_r = D2D_RECT_F {
            left: bat_text_left,
            top: row3_top,
            right: bt_strip_left - 8.0,
            bottom: row3_top + row3_h,
        };
        let bat_click_r = D2D_RECT_F {
            left: left + pad,
            top: row3_top,
            right: bt_strip_left - 8.0,
            bottom: row3_top + row3_h,
        };
        self.sys_action_rects
            .push((bat_click_r, SystemClick::OpenBatterySettings));
        let status_w: Vec<u16> = status_str.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &status_w,
            &self.artist_format,
            &status_r,
            &self.text_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // 3 Icon-Only Windows 11 Power Mode pills: Leaf (Tasarruf) | Dial (Dengeli) | Bolt (Performans)
        let power_modes = [
            PowerMode::Efficiency,
            PowerMode::Balanced,
            PowerMode::Performance,
        ];
        for (i, &mode) in power_modes.iter().enumerate() {
            let mx = modes_left + i as f32 * (mode_btn_w + mode_gap);
            let r = D2D_RECT_F {
                left: mx,
                top: row3_top,
                right: mx + mode_btn_w,
                bottom: row3_top + row3_h,
            };
            self.sys_action_rects
                .push((r, SystemClick::SetPowerMode(mode)));
            let active = snap.power_mode == mode;
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if active {
                    &self.btn_hover_brush
                } else {
                    self.brush_for_btn(r)
                },
            );
            let tint = match mode {
                PowerMode::Efficiency => D2D1_COLOR_F { r: 0.34, g: 0.92, b: 0.54, a: 1.0 },
                PowerMode::Balanced => self.current_accent,
                PowerMode::Performance => D2D1_COLOR_F { r: 1.0, g: 0.72, b: 0.24, a: 1.0 },
            };
            self.eq_bar_brush.SetColor(&tint);
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if active {
                    &self.eq_bar_brush
                } else {
                    &self.border_brush
                },
                if active { 1.15 } else { 0.6 },
                None,
            );
            let icon_brush = if active {
                &self.eq_bar_brush
            } else {
                &self.subtext_brush
            };
            let icx = (r.left + r.right) * 0.5;
            match mode {
                PowerMode::Efficiency => {
                    icons::draw_leaf_icon(&self.d2d_ctx, &self.d2d_factory, icx, row3_cy, 13.0, icon_brush);
                }
                PowerMode::Balanced => {
                    icons::draw_balance_icon(&self.d2d_ctx, icx, row3_cy, 13.0, icon_brush);
                }
                PowerMode::Performance => {
                    icons::draw_bolt_icon(&self.d2d_ctx, &self.d2d_factory, icx, row3_cy, 13.0, icon_brush);
                }
            }
        }

        // --- Row 4: Pure Icon-Only Action Pills (Trash | RAM Trim | [OEM Hub] | Chip | Activity | Lock) ---
        let foot_y = top + h - 26.0;
        let foot_h = 22.0;
        let foot_cy = foot_y + foot_h * 0.5;
        let foot_gap = 6.0;
        let pill_w = 42.0;

        let mut foot_items: Vec<(u8, SystemClick, bool)> = vec![
            (0, SystemClick::CleanTemp, snap.clean_feedback.is_some()),
            (5, SystemClick::TrimRam, false),
        ];
        if snap.oem_hub.is_some() {
            foot_items.push((4, SystemClick::OpenOemHub, true));
        }
        foot_items.push((1, SystemClick::OpenDeviceManager, false));
        foot_items.push((2, SystemClick::OpenTaskManager, false));
        foot_items.push((3, SystemClick::LockScreen, false));

        let total_w = pill_w * foot_items.len() as f32
            + foot_gap * foot_items.len().saturating_sub(1) as f32;
        let mut fx = left + (w - total_w) * 0.5;
        let mut hovered_hint: Option<&'static str> = None;

        for &(icon_id, click, highlight) in &foot_items {
            let r = D2D_RECT_F {
                left: fx,
                top: foot_y,
                right: fx + pill_w,
                bottom: foot_y + foot_h,
            };
            fx += pill_w + foot_gap;
            self.sys_action_rects.push((r, click));
            if self.cursor_logical.is_some_and(|(cx, cy)| point_in_rect(cx, cy, r)) {
                hovered_hint = Some(match click {
                    SystemClick::CleanTemp => crate::i18n::t("Sol: Temp · Sağ: Çöp", "L: Temp · R: Bin"),
                    SystemClick::TrimRam => crate::i18n::t("RAM Boşalt", "Trim RAM"),
                    SystemClick::OpenOemHub => crate::i18n::t("OEM Merkezi", "OEM Hub"),
                    SystemClick::OpenDeviceManager => crate::i18n::t("Aygıt Yön.", "Device Mgr"),
                    SystemClick::OpenTaskManager => crate::i18n::t("Görev Yön.", "Task Mgr"),
                    SystemClick::LockScreen => crate::i18n::t("Kilitle", "Lock"),
                    _ => "",
                });
            }
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(r));
            let oem_brand = if icon_id == 4 {
                snap.oem_hub.as_ref().map(|h| h.brand)
            } else {
                None
            };
            if let Some(brand) = oem_brand {
                let bc = icons::oem_brand_color(brand);
                self.eq_bar_brush.SetColor(&bc);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.eq_bar_brush, 1.1, None);
            } else {
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if highlight {
                        &self.accent_brush
                    } else {
                        &self.border_brush
                    },
                    if highlight { 1.0 } else { 0.7 },
                    None,
                );
            }
            let brush = if highlight {
                &self.accent_brush
            } else {
                &self.text_brush
            };
            let icx = (r.left + r.right) * 0.5;
            match icon_id {
                0 => icons::draw_trash_icon(&self.d2d_ctx, icx, foot_cy, 12.5, brush),
                5 => icons::draw_ram_trim_icon(&self.d2d_ctx, icx, foot_cy, 12.5, brush),
                1 => icons::draw_chip_icon(&self.d2d_ctx, icx, foot_cy, 12.5, brush),
                2 => icons::draw_activity_icon(&self.d2d_ctx, icx, foot_cy, 12.5, brush),
                4 => {
                    if let Some(brand) = oem_brand {
                        icons::draw_oem_brand_logo(
                            &self.d2d_ctx,
                            &self.d2d_factory,
                            icx,
                            foot_cy,
                            15.5,
                            brand,
                            &self.eq_bar_brush,
                        );
                    } else {
                        icons::draw_bolt_icon(
                            &self.d2d_ctx,
                            &self.d2d_factory,
                            icx,
                            foot_cy,
                            12.5,
                            brush,
                        );
                    }
                }
                _ => icons::draw_lock_icon(&self.d2d_ctx, icx, foot_cy, 12.5, brush),
            }
        }

        // Brief floating feedback on the far left (cleanup/RAM result, or subtle hover hint)
        let left_fb_r = D2D_RECT_F {
            left: left + pad + 2.0,
            top: foot_y,
            right: left + (w - total_w) * 0.5 - 4.0,
            bottom: foot_y + foot_h,
        };
        if let Some((ref msg, _)) = snap.clean_feedback {
            let fb_w: Vec<u16> = msg.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &fb_w,
                &self.artist_format,
                &left_fb_r,
                &self.accent_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        } else if let Some(hint) = hovered_hint {
            if !hint.is_empty() {
                let hw: Vec<u16> = hint.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &hw,
                    &self.artist_format,
                    &left_fb_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    unsafe fn draw_power_page(&mut self, left: f32, top: f32, w: f32, h: f32) {
        if let Some((_, at)) = self.power_confirm {
            if at.elapsed() >= std::time::Duration::from_millis(3500) {
                self.power_confirm = None;
            }
        }
        if let Some(end) = self.shutdown_timer_end {
            if Instant::now() >= end {
                self.shutdown_timer_end = None;
            }
        }

        let items: [(PowerAction, &str, D2D1_COLOR_F); 7] = [
            (
                PowerAction::Shutdown,
                crate::i18n::t("Kapat", "Shut Down"),
                SEMANTIC_RED,
            ),
            (
                PowerAction::Restart,
                crate::i18n::t("Yeniden Başlat", "Restart"),
                SEMANTIC_ORANGE,
            ),
            (
                PowerAction::Sleep,
                crate::i18n::t("Uyku", "Sleep"),
                SEMANTIC_BLUE,
            ),
            (
                PowerAction::ScreenOff,
                crate::i18n::t("Ekranı Kapat", "Screen Off"),
                SEMANTIC_PURPLE,
            ),
            (
                PowerAction::Lock,
                crate::i18n::t("Kilitle", "Lock"),
                SEMANTIC_GREEN,
            ),
            (
                PowerAction::ToggleCaffeine,
                crate::i18n::t("Uyanık Tut", "Keep Awake"),
                SEMANTIC_ORANGE,
            ),
            (
                PowerAction::CycleShutdownTimer,
                crate::i18n::t("Zamanlı Kapatma", "Sleep Timer"),
                SEMANTIC_CYAN,
            ),
        ];

        let btn_sz = 50.0;
        let gap = 12.0;
        let total_w = items.len() as f32 * btn_sz + (items.len() - 1) as f32 * gap;
        let start_x = left + (w - total_w) * 0.5;
        let btn_y = top + 14.0;
        let tile_r = concentric_radius(NOTCH_EXPANDED_RADIUS, 12.0);

        let mut hint_text: Option<(String, D2D1_COLOR_F)> = None;

        for (i, &(action, label, tint)) in items.iter().enumerate() {
            let rx = start_x + i as f32 * (btn_sz + gap);
            let card = D2D_RECT_F {
                left: rx,
                top: btn_y,
                right: rx + btn_sz,
                bottom: btn_y + btn_sz,
            };
            self.power_action_rects.push((card, action));

            let armed = self.power_confirm.map(|(a, _)| a == action).unwrap_or(false);
            let active_toggle = match action {
                PowerAction::ToggleCaffeine => self.caffeine_on,
                PowerAction::CycleShutdownTimer => self.shutdown_timer_end.is_some(),
                _ => false,
            };
            let hovered = self
                .cursor_logical
                .map(|(cx, cy)| point_in_rect(cx, cy, card))
                .unwrap_or(false);

            let rr = D2D1_ROUNDED_RECT {
                rect: card,
                radiusX: tile_r,
                radiusY: tile_r,
            };

            if armed || active_toggle {
                let fill_c = D2D1_COLOR_F {
                    r: tint.r,
                    g: tint.g,
                    b: tint.b,
                    a: if armed { 0.24 } else { 0.16 },
                };
                self.eq_bar_brush.SetColor(&fill_c);
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.eq_bar_brush);
                self.eq_bar_brush.SetColor(&tint);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.eq_bar_brush, 1.2, None);
            } else {
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(card));
                if hovered {
                    let rim_c = D2D1_COLOR_F {
                        r: tint.r,
                        g: tint.g,
                        b: tint.b,
                        a: 0.60,
                    };
                    self.eq_bar_brush.SetColor(&rim_c);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&rr, &self.eq_bar_brush, 1.0, None);
                } else {
                    self.d2d_ctx
                        .DrawRoundedRectangle(&rr, &self.border_brush, 0.7, None);
                }
            }

            let icx = rx + btn_sz * 0.5;
            let icy = btn_y + btn_sz * 0.5;
            // Calm Apple HIG resting icons: subtle coral hint for Shutdown, clean white glass for others;
            // full semantic tint illuminates cleanly on hover, active toggle, or armed confirmation.
            let icon_col = if hovered || armed || active_toggle {
                tint
            } else if action == PowerAction::Shutdown {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.56,
                    b: 0.54,
                    a: 0.90,
                }
            } else {
                D2D1_COLOR_F {
                    r: 246.0 / 255.0,
                    g: 247.0 / 255.0,
                    b: 251.0 / 255.0,
                    a: 0.86,
                }
            };
            self.eq_bar_brush.SetColor(&icon_col);
            match action {
                PowerAction::Shutdown => {
                    icons::draw_power_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                }
                PowerAction::Restart => {
                    icons::draw_restart_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                }
                PowerAction::Sleep => {
                    icons::draw_sleep_moon_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                }
                PowerAction::ScreenOff => {
                    icons::draw_monitor_off_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                }
                PowerAction::Lock => {
                    icons::draw_lock_icon(&self.d2d_ctx, icx, icy, 19.0, &self.eq_bar_brush);
                }
                PowerAction::ToggleCaffeine => {
                    icons::draw_coffee_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                }
                PowerAction::CycleShutdownTimer => {
                    if let Some(end) = self.shutdown_timer_end {
                        let rem_mins = end
                            .saturating_duration_since(Instant::now())
                            .as_secs()
                            .div_ceil(60)
                            .max(1);
                        icons::draw_timer_icon(
                            &self.d2d_ctx,
                            icx,
                            icy - 6.0,
                            16.0,
                            &self.eq_bar_brush,
                        );
                        let badge_r = D2D_RECT_F {
                            left: rx + 2.0,
                            top: btn_y + btn_sz - 17.0,
                            right: rx + btn_sz - 2.0,
                            bottom: btn_y + btn_sz - 2.0,
                        };
                        let btxt = if rem_mins >= 60 {
                            format!("{}s", rem_mins / 60)
                        } else {
                            format!("{}d", rem_mins)
                        };
                        self.draw_glyph_colored(&btxt, badge_r, &self.eq_bar_brush);
                    } else {
                        icons::draw_timer_icon(&self.d2d_ctx, icx, icy, 20.0, &self.eq_bar_brush);
                    }
                }
            }

            if armed {
                hint_text = Some((
                    format!("{} · {label}", crate::i18n::t("Tekrar Tıkla", "Click Again")),
                    tint,
                ));
            } else if hovered && hint_text.is_none() {
                let txt = match action {
                    PowerAction::ToggleCaffeine => {
                        if self.caffeine_on {
                            String::from(crate::i18n::t("Uyanık Tut · Açık", "Keep Awake · On"))
                        } else {
                            String::from(crate::i18n::t("Uyanık Tut", "Keep Awake"))
                        }
                    }
                    PowerAction::CycleShutdownTimer => {
                        if let Some(end) = self.shutdown_timer_end {
                            let rem = end
                                .saturating_duration_since(Instant::now())
                                .as_secs()
                                .div_ceil(60)
                                .max(1);
                            if crate::i18n::is_en() {
                format!("Sleep Timer · {rem}m left (click to change)")
            } else {
                format!("Zamanlı Kapatma · {rem} dk kaldı (tıkla değiştir)")
            }
                        } else {
                            String::from(crate::i18n::t(
                "Zamanlı Kapatma · 30 dk / 1 sa / 2 sa",
                "Sleep Timer · 30m / 1h / 2h",
            ))
                        }
                    }
                    _ => label.to_string(),
                };
                hint_text = Some((txt, tint));
            }
        }

        // Subtle single-line hover/confirmation caption centered under the icon row
        if let Some((txt, tint)) = hint_text {
            let hint_r = D2D_RECT_F {
                left: left + 14.0,
                top: btn_y + btn_sz + 6.0,
                right: left + w - 14.0,
                bottom: top + h - 4.0,
            };
            self.eq_bar_brush.SetColor(&tint);
            self.draw_glyph_colored(&txt, hint_r, &self.eq_bar_brush);
        }
    }

    unsafe fn draw_notifications_page(
        &mut self,
        hud: &SystemHud,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let pad = 14.0;
        let all = hud.notifications();
        let query_low = self.notif_search_query.trim().to_lowercase();
        let filtered: Vec<_> = if query_low.is_empty() {
            all.iter().collect()
        } else {
            all.iter()
                .filter(|n| {
                    n.title.to_lowercase().contains(&query_low)
                        || n.body.to_lowercase().contains(&query_low)
                        || n.app.to_lowercase().contains(&query_low)
                })
                .collect()
        };

        // Clamp scroll offset safely
        let max_off = filtered.len().saturating_sub(3);
        if self.notif_scroll_offset > max_off {
            self.notif_scroll_offset = max_off;
        }

        // --- Row 0: Search Box (left) + Clear All button (right) ---
        let search_y = top + 9.0;
        let search_h = 26.0;
        let clear_w = if all.is_empty() { 0.0 } else { 68.0 };
        let clear_gap = if all.is_empty() { 0.0 } else { 8.0 };
        let search_r = D2D_RECT_F {
            left: left + pad,
            top: search_y,
            right: left + w - pad - clear_w - clear_gap,
            bottom: search_y + search_h,
        };
        self.notif_search_rect = search_r;
        let search_rr = D2D1_ROUNDED_RECT {
            rect: search_r,
            radiusX: 13.0,
            radiusY: 13.0,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &search_rr,
            if self.notif_search_focused {
                &self.btn_hover_brush
            } else {
                self.brush_for_btn(search_r)
            },
        );
        self.d2d_ctx.DrawRoundedRectangle(
            &search_rr,
            if self.notif_search_focused {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.notif_search_focused { 1.15 } else { 0.7 },
            None,
        );

        let search_cy = search_y + search_h * 0.5;
        icons::draw_search_icon(
            &self.d2d_ctx,
            search_r.left + 15.0,
            search_cy,
            13.0,
            if self.notif_search_focused {
                &self.accent_brush
            } else {
                &self.subtext_brush
            },
        );

        // Optional clear-query '×' inside search box
        let query_right = if !self.notif_search_query.is_empty() {
            let clr_r = D2D_RECT_F {
                left: search_r.right - 24.0,
                top: search_y + 3.0,
                right: search_r.right - 4.0,
                bottom: search_y + search_h - 3.0,
            };
            self.notif_search_clear_rect = clr_r;
            self.draw_glyph_colored("×", clr_r, &self.subtext_brush);
            clr_r.left - 4.0
        } else {
            search_r.right - 10.0
        };

        let input_r = D2D_RECT_F {
            left: search_r.left + 28.0,
            top: search_y,
            right: query_right,
            bottom: search_y + search_h,
        };
        let (display_txt, input_brush) = if self.notif_search_query.is_empty() {
            if self.notif_search_focused {
                (String::from("|"), &self.text_brush)
            } else {
                (
                    format!("{} ({})", crate::i18n::t("Bildirimlerde ara...", "Search notifications..."), all.len()),
                    &self.subtext_brush,
                )
            }
        } else if self.notif_search_focused {
            (format!("{}|", self.notif_search_query), &self.text_brush)
        } else {
            (self.notif_search_query.clone(), &self.text_brush)
        };
        let dw: Vec<u16> = display_txt.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &dw,
            &self.artist_format,
            &input_r,
            input_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        if !all.is_empty() {
            let clear_r = D2D_RECT_F {
                left: left + w - pad - clear_w,
                top: search_y,
                right: left + w - pad,
                bottom: search_y + search_h,
            };
            self.notif_clear_all_rect = clear_r;
            let clear_rr = D2D1_ROUNDED_RECT {
                rect: clear_r,
                radiusX: 13.0,
                radiusY: 13.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_r));
            self.d2d_ctx
                .DrawRoundedRectangle(&clear_rr, &self.border_brush, 0.7, None);
            self.draw_glyph_colored(crate::i18n::t("Temizle", "Clear"), clear_r, &self.subtext_brush);
        }

        // --- Notification Rows (3 visible at a time, mouse-wheel scrollable) ---
        let list_top = search_y + search_h + 8.0;
        let list_bot = top + h - 10.0;
        if filtered.is_empty() {
            let empty_r = D2D_RECT_F {
                left: left + pad,
                top: list_top,
                right: left + w - pad,
                bottom: list_bot,
            };
            let msg = if all.is_empty() {
                crate::i18n::t("Henüz gelen bildirim yok", "No notifications yet")
            } else {
                crate::i18n::t("Aramayla eşleşen bildirim bulunamadı", "No matching notifications")
            };
            self.draw_glyph_colored(msg, empty_r, &self.subtext_brush);
            return;
        }

        let row_gap = 6.0;
        let row_h = ((list_bot - list_top - row_gap * 2.0) / 3.0).clamp(36.0, 44.0);
        let has_scroll = filtered.len() > 3;
        let row_right = left + w - pad - if has_scroll { 8.0 } else { 0.0 };

        for (slot, rec) in filtered
            .iter()
            .skip(self.notif_scroll_offset)
            .take(3)
            .enumerate()
        {
            let ry = list_top + slot as f32 * (row_h + row_gap);
            let row_r = D2D_RECT_F {
                left: left + pad,
                top: ry,
                right: row_right,
                bottom: ry + row_h,
            };
            let del_r = D2D_RECT_F {
                left: row_r.right - 24.0,
                top: ry + (row_h - 20.0) * 0.5,
                right: row_r.right - 4.0,
                bottom: ry + (row_h + 20.0) * 0.5,
            };
            self.notif_row_rects
                .push((rec.id, rec.app.clone(), row_r, del_r));

            let rr = D2D1_ROUNDED_RECT {
                rect: row_r,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(row_r));
            self.d2d_ctx
                .DrawRoundedRectangle(&rr, &self.border_brush, 0.65, None);

            let tint = match rec.app.as_str() {
                "WhatsApp" => D2D1_COLOR_F { r: 0.18, g: 0.86, b: 0.44, a: 1.0 },
                "Discord" => D2D1_COLOR_F { r: 0.42, g: 0.50, b: 1.0, a: 1.0 },
                "Telegram" => D2D1_COLOR_F { r: 0.24, g: 0.76, b: 1.0, a: 1.0 },
                "E-posta" => D2D1_COLOR_F { r: 0.28, g: 0.72, b: 1.0, a: 1.0 },
                "Teams" => D2D1_COLOR_F { r: 0.52, g: 0.48, b: 1.0, a: 1.0 },
                "Steam" => D2D1_COLOR_F { r: 0.40, g: 0.75, b: 0.96, a: 1.0 },
                "Tarayıcı" => D2D1_COLOR_F { r: 0.28, g: 0.85, b: 0.96, a: 1.0 },
                _ => self.current_accent,
            };

            // Brand icon badge on left
            let icx = row_r.left + 20.0;
            let icy = ry + row_h * 0.5;
            let badge_bg = D2D1_COLOR_F {
                r: tint.r,
                g: tint.g,
                b: tint.b,
                a: 0.18,
            };
            self.eq_bar_brush.SetColor(&badge_bg);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: icx, y: icy },
                    radiusX: 13.0,
                    radiusY: 13.0,
                },
                &self.eq_bar_brush,
            );
            self.eq_bar_brush.SetColor(&tint);
            icons::draw_notif_app_icon(
                &self.d2d_ctx,
                &self.d2d_factory,
                &rec.app,
                icx,
                icy,
                14.5,
                &self.eq_bar_brush,
            );

            // Time label on right (next to delete '×')
            let time_r = D2D_RECT_F {
                left: del_r.left - 42.0,
                top: ry + 4.0,
                right: del_r.left - 2.0,
                bottom: ry + 20.0,
            };
            self.draw_glyph_colored(&rec.time_label, time_r, &self.subtext_brush);
            self.draw_glyph_colored("×", del_r, &self.subtext_brush);

            // Title & Body
            let title_r = D2D_RECT_F {
                left: row_r.left + 40.0,
                top: ry + 3.0,
                right: time_r.left - 4.0,
                bottom: ry + 21.0,
            };
            let tw: Vec<u16> = rec.title.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &tw,
                &self.title_format,
                &title_r,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let body_r = D2D_RECT_F {
                left: row_r.left + 40.0,
                top: ry + 20.0,
                right: del_r.left - 6.0,
                bottom: ry + row_h - 3.0,
            };
            let body_str = if rec.body.is_empty() {
                rec.app.as_str()
            } else {
                rec.body.as_str()
            };
            let bw: Vec<u16> = body_str.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &bw,
                &self.artist_format,
                &body_r,
                &self.subtext_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        // Subtle scroll thumb on far right when > 3 notifications
        if has_scroll {
            let track_x = left + w - pad - 3.0;
            let track_h = (list_bot - list_top).max(20.0);
            let thumb_h = (track_h * (3.0 / filtered.len() as f32)).max(18.0);
            let frac = self.notif_scroll_offset as f32 / max_off.max(1) as f32;
            let thumb_y = list_top + (track_h - thumb_h) * frac;
            let thumb_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: track_x - 1.5,
                    top: thumb_y,
                    right: track_x + 1.5,
                    bottom: thumb_y + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&thumb_rr, &self.accent_brush);
        }
    }

    unsafe fn draw_glass_card(&self, rect: D2D_RECT_F) {
        let cr = concentric_radius(NOTCH_EXPANDED_RADIUS, 16.0);
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: cr,
            radiusY: cr,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
        self.d2d_ctx
            .DrawRoundedRectangle(&rr, &self.border_brush, 0.7, None);
    }

    unsafe fn draw_card_header(
        &self,
        card: D2D_RECT_F,
        title: &str,
        value: &str,
        val_color: D2D1_COLOR_F,
    ) {
        let left_r = D2D_RECT_F {
            left: card.left + 9.0,
            top: card.top + 5.0,
            right: card.left + 64.0,
            bottom: card.top + 22.0,
        };
        let t_w: Vec<u16> = title.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &t_w,
            &self.artist_format,
            &left_r,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let right_r = D2D_RECT_F {
            left: card.left + 44.0,
            top: card.top + 4.0,
            right: card.right - 8.0,
            bottom: card.top + 23.0,
        };
        self.eq_bar_brush.SetColor(&val_color);
        self.draw_glyph_colored(value, right_r, &self.eq_bar_brush);
    }

    unsafe fn draw_mini_bar(&self, rect: D2D_RECT_F, ratio: f32, color: D2D1_COLOR_F) {
        let r = (rect.bottom - rect.top) * 0.5;
        let track = D2D1_ROUNDED_RECT {
            rect,
            radiusX: r,
            radiusY: r,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&track, &self.btn_bg_brush);
        let w = (rect.right - rect.left) * ratio.clamp(0.0, 1.0);
        if w > 0.5 {
            self.eq_bar_brush.SetColor(&color);
            let fill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.left,
                    top: rect.top,
                    right: rect.left + w.max(r * 2.0),
                    bottom: rect.bottom,
                },
                radiusX: r,
                radiusY: r,
            };
            self.d2d_ctx.FillRoundedRectangle(&fill, &self.eq_bar_brush);
        }
    }

    unsafe fn draw_sparkline(&self, samples: &[f32], rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        if samples.len() < 2 {
            return;
        }
        let w = (rect.right - rect.left).max(1.0);
        let h = (rect.bottom - rect.top).max(1.0);
        let step_x = w / (samples.len() - 1) as f32;

        // Subtle baseline
        self.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: rect.left,
                y: rect.bottom,
            },
            D2D_POINT_2F {
                x: rect.right,
                y: rect.bottom,
            },
            &self.divider_brush,
            0.7,
            None,
        );

        // Soft translucent fill under curve
        if let Ok(path) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: rect.left,
                        y: rect.bottom,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                for (i, &v) in samples.iter().enumerate() {
                    let x = rect.left + i as f32 * step_x;
                    let y = rect.bottom - (v.clamp(0.0, 100.0) / 100.0) * h;
                    sink.AddLine(D2D_POINT_2F { x, y });
                }
                sink.AddLine(D2D_POINT_2F {
                    x: rect.right,
                    y: rect.bottom,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                let fill_c = D2D1_COLOR_F {
                    r: color.r,
                    g: color.g,
                    b: color.b,
                    a: 0.22,
                };
                self.eq_bar_brush.SetColor(&fill_c);
                self.d2d_ctx.FillGeometry(&path, &self.eq_bar_brush, None);
            }
        }

        // Crisp sparkline stroke
        let line_c = D2D1_COLOR_F {
            r: color.r,
            g: color.g,
            b: color.b,
            a: 0.96,
        };
        self.eq_bar_brush.SetColor(&line_c);
        for i in 0..samples.len() - 1 {
            let x0 = rect.left + i as f32 * step_x;
            let y0 = rect.bottom - (samples[i].clamp(0.0, 100.0) / 100.0) * h;
            let x1 = rect.left + (i + 1) as f32 * step_x;
            let y1 = rect.bottom - (samples[i + 1].clamp(0.0, 100.0) / 100.0) * h;
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                &self.eq_bar_brush,
                1.6,
                None,
            );
        }
    }

    /// Crisp Apple/macOS-style pill toggle switch (accent fill + right white thumb when ON).
    unsafe fn draw_toggle_switch(&self, rect: D2D_RECT_F, enabled: bool) {
        let h = rect.bottom - rect.top;
        let r = h * 0.5;
        let track = D2D1_ROUNDED_RECT {
            rect,
            radiusX: r,
            radiusY: r,
        };
        if enabled {
            self.d2d_ctx.FillRoundedRectangle(&track, &self.accent_brush);
        } else {
            self.d2d_ctx.FillRoundedRectangle(&track, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&track, &self.border_brush, 0.8, None);
        }
        let knob_r = (r - 2.4).max(3.0);
        let cy = (rect.top + rect.bottom) * 0.5;
        let cx = if enabled {
            rect.right - r
        } else {
            rect.left + r
        };
        self.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: knob_r,
                radiusY: knob_r,
            },
            if enabled {
                &self.text_brush
            } else {
                &self.subtext_brush
            },
        );
    }

    unsafe fn draw_clipboard_page(
        &mut self,
        clipboard: &ClipboardHistory,
        copied_id: Option<u64>,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        self.clip_search_rect = D2D_RECT_F::default();
        self.clip_search_clear_rect = D2D_RECT_F::default();
        self.clip_snip_rect = D2D_RECT_F::default();
        self.clip_pick_rect = D2D_RECT_F::default();
        self.clip_clear_rect = D2D_RECT_F::default();

        let pad = 16.0;
        let entries = clipboard.entries();

        // Top utility strip: Instant Search Box + Quick Snip + Quick Color Picker
        let bar_y = top + 6.0;
        let bar_h = 24.0;
        let pick_w = 58.0;
        let snip_w = 64.0;
        let gap = 6.0;
        let pick_rect = D2D_RECT_F {
            left: left + w - pad - pick_w,
            top: bar_y,
            right: left + w - pad,
            bottom: bar_y + bar_h,
        };
        let snip_rect = D2D_RECT_F {
            left: pick_rect.left - gap - snip_w,
            top: bar_y,
            right: pick_rect.left - gap,
            bottom: bar_y + bar_h,
        };
        let search_rect = D2D_RECT_F {
            left: left + pad,
            top: bar_y,
            right: snip_rect.left - gap,
            bottom: bar_y + bar_h,
        };
        self.clip_search_rect = search_rect;
        self.clip_snip_rect = snip_rect;
        self.clip_pick_rect = pick_rect;

        // Draw search box
        let search_rr = D2D1_ROUNDED_RECT {
            rect: search_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&search_rr, self.brush_for_btn(search_rect));
        self.d2d_ctx.DrawRoundedRectangle(
            &search_rr,
            if self.clip_search_focused {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.clip_search_focused { 1.2 } else { 0.7 },
            None,
        );
        let search_txt_r = D2D_RECT_F {
            left: search_rect.left + 10.0,
            top: search_rect.top + 1.0,
            right: search_rect.right - if self.clip_search_query.is_empty() { 8.0 } else { 24.0 },
            bottom: search_rect.bottom - 1.0,
        };
        let search_display = if self.clip_search_query.is_empty() {
            if self.clip_search_focused {
                String::from("|")
            } else {
                String::from(crate::i18n::t("Panoda ara...", "Search clipboard..."))
            }
        } else if self.clip_search_focused {
            format!("{}|", self.clip_search_query)
        } else {
            self.clip_search_query.clone()
        };
        let search_w: Vec<u16> = search_display.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &search_w,
            &self.artist_format,
            &search_txt_r,
            if self.clip_search_query.is_empty() && !self.clip_search_focused {
                &self.subtext_brush
            } else {
                &self.text_brush
            },
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        if !self.clip_search_query.is_empty() {
            let clr_r = rect_centered(search_rect.right - 12.0, bar_y + bar_h * 0.5, 8.0);
            self.clip_search_clear_rect = clr_r;
            self.draw_glyph_colored("×", clr_r, &self.subtext_brush);
        }

        // Draw Quick Snip pill
        let snip_rr = D2D1_ROUNDED_RECT {
            rect: snip_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&snip_rr, self.brush_for_btn(snip_rect));
        self.d2d_ctx
            .DrawRoundedRectangle(&snip_rr, &self.border_brush, 0.75, None);
        self.draw_glyph_colored(crate::i18n::t("Ekran", "Snip"), snip_rect, &self.text_brush);

        // Draw Quick Color Picker pill
        let pick_rr = D2D1_ROUNDED_RECT {
            rect: pick_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&pick_rr, self.brush_for_btn(pick_rect));
        self.d2d_ctx.DrawRoundedRectangle(
            &pick_rr,
            if self.eyedropper_active {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.eyedropper_active { 1.3 } else { 0.75 },
            None,
        );
        self.draw_glyph_colored(
            crate::i18n::t("Renk", "Pick"),
            pick_rect,
            if self.eyedropper_active {
                &self.accent_brush
            } else {
                &self.text_brush
            },
        );

        let list_top = bar_y + bar_h + 6.0;
        let q = self.clip_search_query.trim().to_lowercase();
        let filtered: Vec<(usize, &crate::clipboard::ClipEntry)> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if q.is_empty() {
                    return true;
                }
                if e.preview.to_lowercase().contains(&q) {
                    return true;
                }
                if let ClipContent::Text(ref raw) = e.content {
                    if raw.to_lowercase().contains(&q) {
                        return true;
                    }
                }
                false
            })
            .collect();

        if filtered.is_empty() {
            let zone = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + pad,
                    top: list_top + 2.0,
                    right: left + w - pad,
                    bottom: top + h - 14.0,
                },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&zone, &self.btn_bg_brush);
            let empty_msg = if entries.is_empty() {
                crate::i18n::t(
                    "Metin veya ekran görüntüsü kopyaladığında burada görünür",
                    "Copied text and screenshots will appear here",
                )
            } else {
                crate::i18n::t("Eşleşen pano kaydı bulunamadı", "No matching clipboard entries")
            };
            self.draw_glyph_colored(empty_msg, zone.rect, &self.subtext_brush);
            return;
        }

        let start = clipboard.scroll_offset.min(filtered.len().saturating_sub(1));
        let row_h = 33.0;
        let row_gap = 5.0;

        for (slot, &(idx, entry)) in filtered.iter().skip(start).take(3).enumerate() {
            let ry = list_top + slot as f32 * (row_h + row_gap);
            let row_rect = D2D_RECT_F {
                left: left + pad,
                top: ry,
                right: left + w - pad,
                bottom: ry + row_h,
            };
            let cy = ry + row_h * 0.5;
            let del_rect = rect_centered(row_rect.right - 16.0, cy, 11.0);
            let pin_rect = rect_centered(row_rect.right - 41.0, cy, 11.0);
            self.clip_row_rects.push((idx, row_rect, pin_rect, del_rect));

            let is_copied = copied_id == Some(entry.id);
            let rr = D2D1_ROUNDED_RECT {
                rect: row_rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(row_rect));
            if is_copied || entry.pinned {
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if is_copied {
                        &self.accent_brush
                    } else {
                        &self.border_brush
                    },
                    if is_copied { 1.2 } else { 0.8 },
                    None,
                );
            }

            let mut text_left = row_rect.left + 12.0;
            if let ClipContent::Image { .. } = entry.content {
                let thumb_rect = D2D_RECT_F {
                    left: row_rect.left + 8.0,
                    top: ry + 5.0,
                    right: row_rect.left + 44.0,
                    bottom: ry + row_h - 5.0,
                };
                if let Some(bmp) = self.clip_thumb_cache.get(&entry.id) {
                    self.d2d_ctx.DrawBitmap(
                        bmp,
                        Some(&thumb_rect),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                }
                text_left = thumb_rect.right + 10.0;
            } else if let ClipContent::Text(ref raw_txt) = entry.content {
                if let Some((r, g, b)) = parse_hex_rgb(raw_txt.trim()) {
                    let sw_r = D2D_RECT_F {
                        left: row_rect.left + 10.0,
                        top: ry + 6.0,
                        right: row_rect.left + 30.0,
                        bottom: ry + row_h - 6.0,
                    };
                    let sw_rr = D2D1_ROUNDED_RECT {
                        rect: sw_r,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    };
                    let sw_c = D2D1_COLOR_F {
                        r: r as f32 / 255.0,
                        g: g as f32 / 255.0,
                        b: b as f32 / 255.0,
                        a: 1.0,
                    };
                    self.eq_bar_brush.SetColor(&sw_c);
                    self.d2d_ctx.FillRoundedRectangle(&sw_rr, &self.eq_bar_brush);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&sw_rr, &self.border_brush, 0.9, None);
                    text_left = sw_r.right + 10.0;
                }
            }

            let text_right = pin_rect.left - 44.0;
            let label = if is_copied {
                crate::i18n::t("Yapıştırıldı ✓", "Pasted ✓")
            } else {
                entry.preview.as_str()
            };
            let text_w: Vec<u16> = label.encode_utf16().collect();
            let text_rect = D2D_RECT_F {
                left: text_left,
                top: ry + 2.0,
                right: text_right,
                bottom: ry + row_h - 2.0,
            };
            self.d2d_ctx.DrawText(
                &text_w,
                &self.title_format,
                &text_rect,
                if is_copied {
                    &self.accent_brush
                } else {
                    &self.text_brush
                },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // Timestamp / Sabit label (Tertiary tier)
            let time_rect = D2D_RECT_F {
                left: text_right + 2.0,
                top: ry,
                right: pin_rect.left - 4.0,
                bottom: ry + row_h,
            };
            self.draw_glyph_colored(&entry.time_label, time_rect, &self.tertiary_brush);

            // Pin button
            let pin_rr = D2D1_ROUNDED_RECT {
                rect: pin_rect,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&pin_rr, self.brush_for_btn(pin_rect));
            icons::draw_pin_icon(
                &self.d2d_ctx,
                (pin_rect.left + pin_rect.right) * 0.5,
                cy,
                12.5,
                entry.pinned,
                if entry.pinned {
                    &self.accent_brush
                } else {
                    &self.subtext_brush
                },
            );

            // Delete button
            let del_rr = D2D1_ROUNDED_RECT {
                rect: del_rect,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&del_rr, self.brush_for_btn(del_rect));
            self.draw_glyph_colored("×", del_rect, &self.subtext_brush);
        }

        // Bottom strip: count/scroll indicator + Clear unpinned button
        let foot_y = top + h - 27.0;
        let end = (start + 3).min(filtered.len());
        let info_text = if filtered.len() > 3 {
            if crate::i18n::is_en() {
                format!("{}–{} / {}  ·  click to paste", start + 1, end, filtered.len())
            } else {
                format!("{}–{} / {}  ·  tıkla yapıştır", start + 1, end, filtered.len())
            }
        } else if crate::i18n::is_en() {
            format!("{} items  ·  click to paste", filtered.len())
        } else {
            format!("{} kayıt  ·  tıkla yapıştır", filtered.len())
        };
        let info_rect = D2D_RECT_F {
            left: left + pad,
            top: foot_y,
            right: left + w - pad - 88.0,
            bottom: foot_y + 21.0,
        };
        let info_w: Vec<u16> = info_text.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &info_w,
            &self.artist_format,
            &info_rect,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let clear_rect = D2D_RECT_F {
            left: left + w - pad - 80.0,
            top: foot_y,
            right: left + w - pad,
            bottom: foot_y + 21.0,
        };
        self.clip_clear_rect = clear_rect;
        let clear_rr = D2D1_ROUNDED_RECT {
            rect: clear_rect,
            radiusX: 10.5,
            radiusY: 10.5,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_rect));
        self.draw_glyph_colored(crate::i18n::t("Temizle", "Clear"), clear_rect, &self.subtext_brush);
    }

    unsafe fn draw_vault_page(
        &mut self,
        items: &[ShelfItem],
        drag_over: bool,
        vault_menu_style: u8,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        self.vault_card_rects.clear();
        self.vault_clear_rect = D2D_RECT_F::default();
        self.vault_add_url_rect = D2D_RECT_F::default();
        self.vault_url_box_rect = D2D_RECT_F::default();
        self.vault_url_save_rect = D2D_RECT_F::default();
        self.vault_ctx_action_rects.clear();
        self.vault_ctx_card_rect = D2D_RECT_F::default();
        if let Some(ci) = self.vault_ctx_index {
            if ci >= items.len() {
                self.vault_ctx_index = None;
            }
        }

        let pad = 16.0;
        let foot_y = top + h - 28.0;

        if items.is_empty() || drag_over {
            let zone = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + pad,
                    top: top + 10.0,
                    right: left + w - pad,
                    bottom: foot_y - 8.0,
                },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            let border = if drag_over {
                &self.accent_brush
            } else {
                &self.border_brush
            };
            self.d2d_ctx.FillRoundedRectangle(&zone, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&zone, border, if drag_over { 1.6 } else { 1.0 }, None);

            let label = if drag_over {
                crate::i18n::t("Bırakarak Uygulama Kasasına Ekle", "Drop to Add to App Vault")
            } else {
                crate::i18n::t(
                    "İstediğin .exe, klasör veya kısayolu buraya bırak",
                    "Drag & drop any .exe, folder, or shortcut here",
                )
            };
            let text_brush = if drag_over {
                &self.accent_brush
            } else {
                &self.subtext_brush
            };
            self.draw_glyph_colored(label, zone.rect, text_brush);
        } else {
            // Top-left aligned compact icon-only app grid (up to 27 apps: 9 cols x 3 rows)
            let tile_sz = 42.0;
            let icon_sz = 30.0;
            let gap_x = 9.0;
            let gap_y = 8.0;
            let avail_w = w - pad * 2.0;
            let cols = (((avail_w + gap_x) / (tile_sz + gap_x)).floor() as usize).max(1);
            let max_rows = 3usize;
            let max_show = items.len().min(cols * max_rows);
            let start_x = left + pad + 2.0;
            let start_y = top + 10.0;

            let mut hovered_app_name: Option<&str> = None;

            for (i, item) in items.iter().take(max_show).enumerate() {
                let row = i / cols;
                let col = i % cols;
                let cx = start_x + col as f32 * (tile_sz + gap_x);
                let cy = start_y + row as f32 * (tile_sz + gap_y);

                let card_rect = D2D_RECT_F {
                    left: cx,
                    top: cy,
                    right: cx + tile_sz,
                    bottom: cy + tile_sz,
                };
                let rm_rect = rect_centered(card_rect.right - 4.0, card_rect.top + 4.0, 6.0);
                self.vault_card_rects.push((card_rect, rm_rect));

                let is_dragged = self.vault_drag_index == Some(i);
                let is_ctx_selected = self.vault_ctx_index == Some(i);
                let is_hovered = self
                    .cursor_logical
                    .map(|(mx, my)| point_in_rect(mx, my, card_rect) || point_in_rect(mx, my, rm_rect))
                    .unwrap_or(false);
                if is_hovered || is_dragged || is_ctx_selected {
                    hovered_app_name = Some(item.name.as_str());
                    let hover_rr = D2D1_ROUNDED_RECT {
                        rect: card_rect,
                        radiusX: 10.0,
                        radiusY: 10.0,
                    };
                    self.d2d_ctx
                        .FillRoundedRectangle(&hover_rr, &self.btn_hover_brush);
                    self.d2d_ctx.DrawRoundedRectangle(
                        &hover_rr,
                        if is_dragged || is_ctx_selected {
                            &self.accent_brush
                        } else {
                            &self.border_brush
                        },
                        if is_dragged || is_ctx_selected { 1.5 } else { 0.8 },
                        None,
                    );
                }

                // Crisp compact logo only (no text under icon)
                let draw_sz = if is_dragged {
                    icon_sz * 1.12
                } else if is_hovered {
                    icon_sz * 1.08
                } else {
                    icon_sz
                };
                let icon_rect = D2D_RECT_F {
                    left: cx + (tile_sz - draw_sz) * 0.5,
                    top: cy + (tile_sz - draw_sz) * 0.5,
                    right: cx + (tile_sz + draw_sz) * 0.5,
                    bottom: cy + (tile_sz + draw_sz) * 0.5,
                };
                if let Some(bmp) = self.shelf_icon_cache.get(&item.id) {
                    self.d2d_ctx.DrawBitmap(
                        bmp,
                        Some(&icon_rect),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                } else if crate::shelf::is_web_url(&item.path.to_string_lossy()) {
                    // Crisp vector globe badge for pinned web links
                    let gx = (icon_rect.left + icon_rect.right) * 0.5;
                    let gy = (icon_rect.top + icon_rect.bottom) * 0.5;
                    let r = draw_sz * 0.42;
                    let bg_el = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: gx, y: gy },
                        radiusX: r + 2.0,
                        radiusY: r + 2.0,
                    };
                    self.d2d_ctx.FillEllipse(&bg_el, &self.btn_bg_brush);
                    let outer = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: gx, y: gy },
                        radiusX: r,
                        radiusY: r,
                    };
                    let inner = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: gx, y: gy },
                        radiusX: r * 0.48,
                        radiusY: r,
                    };
                    self.d2d_ctx.DrawEllipse(&outer, &self.accent_brush, 1.4, None);
                    self.d2d_ctx.DrawEllipse(&inner, &self.accent_brush, 1.1, None);
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: gx - r, y: gy },
                        D2D_POINT_2F { x: gx + r, y: gy },
                        &self.accent_brush,
                        1.1,
                        None,
                    );
                } else {
                    icons::draw_apps_grid_icon(
                        &self.d2d_ctx,
                        (icon_rect.left + icon_rect.right) * 0.5,
                        (icon_rect.top + icon_rect.bottom) * 0.5,
                        18.0,
                        &self.text_brush,
                    );
                }

                // Show subtle × remove badge ONLY when hovering that app (and not dragging)
                if is_hovered && self.vault_drag_index.is_none() {
                    let rm_rr = D2D1_ROUNDED_RECT {
                        rect: rm_rect,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    };
                    self.d2d_ctx
                        .FillRoundedRectangle(&rm_rr, self.brush_for_btn(rm_rect));
                    self.draw_glyph_colored("×", rm_rect, &self.text_brush);
                }
            }

            if !self.vault_url_input_active
                && !(self.vault_ctx_index.is_some() && vault_menu_style == 0)
            {
                let hint_r = D2D_RECT_F {
                    left: left + pad + 2.0,
                    top: foot_y,
                    right: left + w - pad - 154.0,
                    bottom: foot_y + 21.0,
                };
                let hint_str = if self.vault_drag_index.is_some() {
                    String::from(crate::i18n::t(
                        "Sürükle ve bırak  ·  Yeni sıralama kaydedilecek",
                        "Drag & drop  ·  Release to save new order",
                    ))
                } else {
                    match hovered_app_name {
                        Some(name) => format!(
                            "{name}  ·  {}",
                            crate::i18n::t("Sağ tık menü · Sürükle sırala", "Right-click menu · Drag to reorder")
                        ),
                        None => String::from(crate::i18n::t(
                            "Tıkla aç · Sağ tık menü · Sürükle sırala",
                            "Click to launch · Right-click menu · Drag to reorder",
                        )),
                    }
                };
                let hint_w: Vec<u16> = hint_str.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &hint_w,
                    &self.artist_format,
                    &hint_r,
                    if hovered_app_name.is_some() {
                        &self.text_brush
                    } else {
                        &self.subtext_brush
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        // Bottom strip: Style 0 Action Bar OR inline URL input box OR (+ URL & Clear pills)
        let active_ctx = self.vault_ctx_index.and_then(|ci| items.get(ci).map(|it| (ci, it)));
        if let Some((_ci, ctx_item)) = active_ctx.filter(|_| vault_menu_style == 0) {
            // Style 0: In-Notch Frosted Action Bar
            let raw = ctx_item.path.to_string_lossy();
            let is_url = crate::shelf::is_web_url(&raw);
            let is_dir = !is_url && ctx_item.path.is_dir();
            let (lbl1, lbl2) = if is_url {
                (crate::i18n::t("Aç", "Open"), crate::i18n::t("Kopyala", "Copy"))
            } else if is_dir {
                (crate::i18n::t("Aç", "Open"), crate::i18n::t("Göster", "Reveal"))
            } else {
                (crate::i18n::t("Yönetici", "Admin"), crate::i18n::t("Konum", "Folder"))
            };
            let lbl3 = crate::i18n::t("Kaldır", "Remove");

            let close_w = 24.0;
            let rm_w = 64.0;
            let b2_w = 68.0;
            let b1_w = 72.0;
            let gap = 5.0;

            let r_close = D2D_RECT_F {
                left: left + w - pad - close_w,
                top: foot_y,
                right: left + w - pad,
                bottom: foot_y + 22.0,
            };
            let r_rm = D2D_RECT_F {
                left: r_close.left - gap - rm_w,
                top: foot_y,
                right: r_close.left - gap,
                bottom: foot_y + 22.0,
            };
            let r_b2 = D2D_RECT_F {
                left: r_rm.left - gap - b2_w,
                top: foot_y,
                right: r_rm.left - gap,
                bottom: foot_y + 22.0,
            };
            let r_b1 = D2D_RECT_F {
                left: r_b2.left - gap - b1_w,
                top: foot_y,
                right: r_b2.left - gap,
                bottom: foot_y + 22.0,
            };

            let name_r = D2D_RECT_F {
                left: left + pad + 2.0,
                top: foot_y + 1.0,
                right: r_b1.left - 8.0,
                bottom: foot_y + 21.0,
            };
            let name_w: Vec<u16> = ctx_item.name.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &name_w,
                &self.artist_format,
                &name_r,
                &self.accent_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            self.vault_ctx_action_rects.push((r_b1, 1));
            self.vault_ctx_action_rects.push((r_b2, 2));
            self.vault_ctx_action_rects.push((r_rm, 3));
            self.vault_ctx_action_rects.push((r_close, 4));

            for (rect, lbl, is_accent, is_danger) in [
                (r_b1, lbl1, true, false),
                (r_b2, lbl2, false, false),
                (r_rm, lbl3, false, true),
                (r_close, "×", false, false),
            ] {
                let rr = D2D1_ROUNDED_RECT { rect, radiusX: 11.0, radiusY: 11.0 };
                self.d2d_ctx.FillRoundedRectangle(&rr, self.brush_for_btn(rect));
                if is_danger {
                    let red_c = D2D1_COLOR_F { r: 0.97, g: 0.44, b: 0.44, a: 0.95 };
                    self.eq_bar_brush.SetColor(&red_c);
                    self.d2d_ctx.DrawRoundedRectangle(&rr, &self.eq_bar_brush, 0.85, None);
                    self.draw_glyph_colored(lbl, rect, &self.eq_bar_brush);
                } else {
                    self.d2d_ctx.DrawRoundedRectangle(
                        &rr,
                        if is_accent { &self.accent_brush } else { &self.border_brush },
                        if is_accent { 0.95 } else { 0.75 },
                        None,
                    );
                    self.draw_glyph_colored(
                        lbl,
                        rect,
                        if is_accent { &self.accent_brush } else { &self.text_brush },
                    );
                }
            }
        } else if self.vault_url_input_active {
            let save_w = 64.0;
            let save_rect = D2D_RECT_F {
                left: left + w - pad - save_w,
                top: foot_y,
                right: left + w - pad,
                bottom: foot_y + 21.0,
            };
            let box_rect = D2D_RECT_F {
                left: left + pad,
                top: foot_y,
                right: save_rect.left - 6.0,
                bottom: foot_y + 21.0,
            };
            self.vault_url_box_rect = box_rect;
            self.vault_url_save_rect = save_rect;

            let box_rr = D2D1_ROUNDED_RECT {
                rect: box_rect,
                radiusX: 10.5,
                radiusY: 10.5,
            };
            self.d2d_ctx.FillRoundedRectangle(&box_rr, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&box_rr, &self.accent_brush, 1.1, None);
            let txt_r = D2D_RECT_F {
                left: box_rect.left + 10.0,
                top: box_rect.top + 1.0,
                right: box_rect.right - 8.0,
                bottom: box_rect.bottom - 1.0,
            };
            let disp = if self.vault_url_query.is_empty() {
                String::from("https://github.com |")
            } else {
                format!("{}|", self.vault_url_query)
            };
            let disp_w: Vec<u16> = disp.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &disp_w,
                &self.artist_format,
                &txt_r,
                if self.vault_url_query.is_empty() {
                    &self.subtext_brush
                } else {
                    &self.text_brush
                },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let save_rr = D2D1_ROUNDED_RECT {
                rect: save_rect,
                radiusX: 10.5,
                radiusY: 10.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&save_rr, self.brush_for_btn(save_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&save_rr, &self.accent_brush, 0.9, None);
            self.draw_glyph_colored(crate::i18n::t("Ekle", "Add"), save_rect, &self.accent_brush);
        } else {
            let clear_w = 72.0;
            let url_w = 64.0;
            let clear_rect = D2D_RECT_F {
                left: left + w - pad - clear_w,
                top: foot_y,
                right: left + w - pad,
                bottom: foot_y + 21.0,
            };
            let url_rect = if items.is_empty() {
                clear_rect
            } else {
                D2D_RECT_F {
                    left: clear_rect.left - 6.0 - url_w,
                    top: foot_y,
                    right: clear_rect.left - 6.0,
                    bottom: foot_y + 21.0,
                }
            };
            self.vault_add_url_rect = url_rect;
            let url_rr = D2D1_ROUNDED_RECT {
                rect: url_rect,
                radiusX: 10.5,
                radiusY: 10.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&url_rr, self.brush_for_btn(url_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&url_rr, &self.border_brush, 0.75, None);
            self.draw_glyph_colored("+ URL", url_rect, &self.text_brush);

            if !items.is_empty() {
                self.vault_clear_rect = clear_rect;
                let clear_rr = D2D1_ROUNDED_RECT {
                    rect: clear_rect,
                    radiusX: 10.5,
                    radiusY: 10.5,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_rect));
                self.draw_glyph_colored(crate::i18n::t("Temizle", "Clear"), clear_rect, &self.subtext_brush);
            }
        }

        // Style 1: In-Notch Dark Glass Popover Card (clamped inside notch bounds)
        if vault_menu_style == 1 {
            if let Some((ci, ctx_item)) = self.vault_ctx_index.and_then(|ci| items.get(ci).map(|it| (ci, it))) {
                let anchor = self
                    .vault_card_rects
                    .get(ci)
                    .map(|&(r, _)| r)
                    .unwrap_or(D2D_RECT_F {
                        left: left + pad,
                        top: top + 12.0,
                        right: left + pad + 42.0,
                        bottom: top + 54.0,
                    });
                let card_w = 188.0;
                let row_h = 25.0;
                let card_h = row_h * 3.0 + 13.0;
                let mut px = anchor.right + 6.0;
                if px + card_w > left + w - pad {
                    px = (anchor.left - card_w - 6.0).max(left + pad);
                }
                let py = anchor.top.clamp(top + 4.0, (top + h - card_h - 4.0).max(top + 4.0));
                let card_r = D2D_RECT_F {
                    left: px,
                    top: py,
                    right: px + card_w,
                    bottom: py + card_h,
                };
                self.vault_ctx_card_rect = card_r;

                // Soft shadow behind popover card
                let sh_r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: card_r.left + 2.0,
                        top: card_r.top + 3.0,
                        right: card_r.right + 2.0,
                        bottom: card_r.bottom + 3.0,
                    },
                    radiusX: 12.0,
                    radiusY: 12.0,
                };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.48 });
                self.d2d_ctx.FillRoundedRectangle(&sh_r, &self.eq_bar_brush);

                // Dark frosted glass card body (concentric 12 px outer -> 8 px inner rows)
                let card_rr = D2D1_ROUNDED_RECT { rect: card_r, radiusX: 12.0, radiusY: 12.0 };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F { r: 0.06, g: 0.07, b: 0.10, a: 0.96 });
                self.d2d_ctx.FillRoundedRectangle(&card_rr, &self.eq_bar_brush);
                self.d2d_ctx.DrawRoundedRectangle(&card_rr, &self.border_brush, 1.0, None);

                let raw = ctx_item.path.to_string_lossy();
                let is_url = crate::shelf::is_web_url(&raw);
                let is_dir = !is_url && ctx_item.path.is_dir();
                let (lbl1, lbl2) = if is_url {
                    (
                        crate::i18n::t("Tarayıcıda aç", "Open in Browser"),
                        crate::i18n::t("Bağlantıyı kopyala", "Copy URL"),
                    )
                } else if is_dir {
                    (
                        crate::i18n::t("Klasörü aç", "Open Folder"),
                        crate::i18n::t("Üst klasörde göster", "Show in Explorer"),
                    )
                } else {
                    (
                        crate::i18n::t("Yönetici olarak çalıştır", "Run as Administrator"),
                        crate::i18n::t("Dosya konumunu aç", "Open File Location"),
                    )
                };
                let lbl3 = crate::i18n::t("Kasadan kaldır", "Remove from Vault");

                let r1 = D2D_RECT_F {
                    left: px + 5.0,
                    top: py + 4.0,
                    right: px + card_w - 5.0,
                    bottom: py + 4.0 + row_h,
                };
                let r2 = D2D_RECT_F {
                    left: px + 5.0,
                    top: r1.bottom + 1.0,
                    right: px + card_w - 5.0,
                    bottom: r1.bottom + 1.0 + row_h,
                };
                let div_y = r2.bottom + 2.5;
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x: px + 10.0, y: div_y },
                    D2D_POINT_2F { x: px + card_w - 10.0, y: div_y },
                    &self.border_brush,
                    0.7,
                    None,
                );
                let r3 = D2D_RECT_F {
                    left: px + 5.0,
                    top: div_y + 2.5,
                    right: px + card_w - 5.0,
                    bottom: div_y + 2.5 + row_h,
                };

                self.vault_ctx_action_rects.push((r1, 1));
                self.vault_ctx_action_rects.push((r2, 2));
                self.vault_ctx_action_rects.push((r3, 3));

                for (rect, lbl, is_danger) in [(r1, lbl1, false), (r2, lbl2, false), (r3, lbl3, true)] {
                    let hovered = self
                        .cursor_logical
                        .map(|(mx, my)| point_in_rect(mx, my, rect))
                        .unwrap_or(false);
                    if hovered {
                        let hr = concentric_radius(12.0, 4.0);
                        let hrr = D2D1_ROUNDED_RECT { rect, radiusX: hr, radiusY: hr };
                        self.d2d_ctx.FillRoundedRectangle(&hrr, &self.btn_hover_brush);
                    }
                    let txt_r = D2D_RECT_F {
                        left: rect.left + 8.0,
                        top: rect.top,
                        right: rect.right - 6.0,
                        bottom: rect.bottom,
                    };
                    if is_danger {
                        self.eq_bar_brush.SetColor(&D2D1_COLOR_F { r: 0.97, g: 0.44, b: 0.44, a: 1.0 });
                        self.draw_left_text(lbl, txt_r, &self.eq_bar_brush);
                    } else {
                        self.draw_left_text(lbl, txt_r, &self.text_brush);
                    }
                }
            }
        }
    }

    unsafe fn draw_shelf(
        &mut self,
        items: &[ShelfItem],
        drag_over: bool,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        self.shelf_card_rects.clear();
        self.shelf_drop_action_rects.clear();
        self.shelf_drag_all_rect = D2D_RECT_F::default();
        self.shelf_clear_rect = D2D_RECT_F::default();
        self.shelf_snip_rect = D2D_RECT_F::default();
        self.shelf_pick_rect = D2D_RECT_F::default();

        let pad = 16.0;
        if items.is_empty() || drag_over {
            let foot_y = top + h - 30.0;
            let zone = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + pad,
                    top: top + 10.0,
                    right: left + w - pad,
                    bottom: foot_y - 8.0,
                },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            let border = if drag_over {
                &self.accent_brush
            } else {
                &self.border_brush
            };
            self.d2d_ctx.FillRoundedRectangle(&zone, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&zone, border, if drag_over { 1.6 } else { 1.0 }, None);

            let label = if drag_over {
                crate::i18n::t("Bırakarak Rafa Ekle", "Drop to Add to Shelf")
            } else {
                crate::i18n::t("Dosyaları buraya sürükleyip bırak", "Drag & drop files here")
            };
            let text_brush = if drag_over {
                &self.accent_brush
            } else {
                &self.subtext_brush
            };
            self.draw_glyph_colored(label, zone.rect, text_brush);

            // Quick Snip & Color Picker buttons right below the empty drop zone
            let btn_w = (w - pad * 2.0 - 8.0) * 0.5;
            let snip_r = D2D_RECT_F {
                left: left + pad,
                top: foot_y,
                right: left + pad + btn_w,
                bottom: foot_y + 23.0,
            };
            let pick_r = D2D_RECT_F {
                left: snip_r.right + 8.0,
                top: foot_y,
                right: left + w - pad,
                bottom: foot_y + 23.0,
            };
            self.shelf_snip_rect = snip_r;
            self.shelf_pick_rect = pick_r;
            let snip_rr = D2D1_ROUNDED_RECT { rect: snip_r, radiusX: 11.5, radiusY: 11.5 };
            self.d2d_ctx.FillRoundedRectangle(&snip_rr, self.brush_for_btn(snip_r));
            self.d2d_ctx.DrawRoundedRectangle(&snip_rr, &self.border_brush, 0.75, None);
            self.draw_glyph_colored(
                crate::i18n::t("Ekran Görüntüsü Al", "Capture Region Snip"),
                snip_r,
                &self.text_brush,
            );
            let pick_rr = D2D1_ROUNDED_RECT { rect: pick_r, radiusX: 11.5, radiusY: 11.5 };
            self.d2d_ctx.FillRoundedRectangle(&pick_rr, self.brush_for_btn(pick_r));
            self.d2d_ctx.DrawRoundedRectangle(&pick_rr, &self.border_brush, 0.75, None);
            self.draw_glyph_colored(
                crate::i18n::t("Renk Seçici (#HEX)", "Color Picker (#HEX)"),
                pick_r,
                &self.text_brush,
            );
            return;
        }

        // File cards row (up to 5 visible items)
        let max_show = items.len().min(5);
        let card_gap = 8.0;
        let avail_w = w - pad * 2.0;
        let card_w = ((avail_w - card_gap * 4.0) / 5.0).min(80.0);
        let row_w = card_w * max_show as f32 + card_gap * (max_show.saturating_sub(1)) as f32;
        let start_x = left + (w - row_w) * 0.5;
        let card_top = top + 12.0;
        let card_h = 88.0;

        for (i, item) in items.iter().take(max_show).enumerate() {
            let cx = start_x + i as f32 * (card_w + card_gap);
            let card_rect = D2D_RECT_F {
                left: cx,
                top: card_top,
                right: cx + card_w,
                bottom: card_top + card_h,
            };
            let rm_rect = rect_centered(card_rect.right - 9.0, card_rect.top + 9.0, 7.5);
            self.shelf_card_rects.push((card_rect, rm_rect));

            let shelf_r = concentric_radius(NOTCH_EXPANDED_RADIUS, pad);
            let card_rr = D2D1_ROUNDED_RECT {
                rect: card_rect,
                radiusX: shelf_r,
                radiusY: shelf_r,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&card_rr, self.brush_for_btn(card_rect));
            self.d2d_ctx
                .DrawRoundedRectangle(&card_rr, &self.border_brush, 0.8, None);

            // Native Windows file icon (34x34)
            let icon_size = 34.0;
            let icon_rect = D2D_RECT_F {
                left: cx + (card_w - icon_size) * 0.5,
                top: card_top + 14.0,
                right: cx + (card_w + icon_size) * 0.5,
                bottom: card_top + 14.0 + icon_size,
            };
            if let Some(bmp) = self.shelf_icon_cache.get(&item.id) {
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&icon_rect),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            } else {
                icons::draw_document_icon(
                    &self.d2d_ctx,
                    (icon_rect.left + icon_rect.right) * 0.5,
                    (icon_rect.top + icon_rect.bottom) * 0.5,
                    22.0,
                    &self.subtext_brush,
                );
            }

            // Truncated filename
            let name_rect = D2D_RECT_F {
                left: cx + 4.0,
                top: icon_rect.bottom + 4.0,
                right: cx + card_w - 4.0,
                bottom: card_rect.bottom - 4.0,
            };
            let name_w: Vec<u16> = item.name.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &name_w,
                &self.artist_format,
                &name_rect,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // Per-item remove × badge
            let rm_rr = D2D1_ROUNDED_RECT {
                rect: rm_rect,
                radiusX: 7.5,
                radiusY: 7.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rm_rr, self.brush_for_btn(rm_rect));
            self.draw_glyph_colored("×", rm_rect, &self.subtext_brush);
        }

        // Context-aware Drop Action pills (→ JPG, → PNG, → PDF, ZIP Yap, Base64, Yol Kopyala)
        let drop_acts = drop_actions::available_actions(items);
        if !drop_acts.is_empty() {
            let da_y = card_top + card_h + 8.0;
            let da_h = 22.0;
            let da_gap = 6.0;
            let da_w = ((w - pad * 2.0) - da_gap * (drop_acts.len() as f32 - 1.0))
                / drop_acts.len() as f32;
            for (di, &(lbl, kind)) in drop_acts.iter().enumerate() {
                let dx = left + pad + di as f32 * (da_w + da_gap);
                let dr = D2D_RECT_F {
                    left: dx,
                    top: da_y,
                    right: dx + da_w,
                    bottom: da_y + da_h,
                };
                self.shelf_drop_action_rects.push((dr, kind));
                let drr = D2D1_ROUNDED_RECT {
                    rect: dr,
                    radiusX: 11.0,
                    radiusY: 11.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&drr, self.brush_for_btn(dr));
                self.d2d_ctx
                    .DrawRoundedRectangle(&drr, &self.border_brush, 0.75, None);
                self.draw_glyph_colored(lbl, dr, &self.text_brush);
            }
        }

        // Bottom action strip: Drag All + Clear
        let action_y = top + h - 32.0;
        let drag_all_rect = D2D_RECT_F {
            left: left + pad,
            top: action_y,
            right: left + w - pad - 88.0,
            bottom: action_y + 24.0,
        };
        let clear_rect = D2D_RECT_F {
            left: left + w - pad - 80.0,
            top: action_y,
            right: left + w - pad,
            bottom: action_y + 24.0,
        };
        self.shelf_drag_all_rect = drag_all_rect;
        self.shelf_clear_rect = clear_rect;

        let drag_rr = D2D1_ROUNDED_RECT {
            rect: drag_all_rect,
            radiusX: 12.0,
            radiusY: 12.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&drag_rr, self.brush_for_btn(drag_all_rect));
        self.d2d_ctx
            .DrawRoundedRectangle(&drag_rr, &self.accent_brush, 0.9, None);
        let drag_label = if items.len() == 1 {
            String::from(crate::i18n::t("Tut ve Başka Uygulamaya Sürükle", "Drag Out to Any App"))
        } else {
            format!(
                "{} ({} {})",
                crate::i18n::t("Hepsini Sürükle", "Drag All"),
                items.len(),
                crate::i18n::t("dosya", "files")
            )
        };
        self.draw_glyph_colored(&drag_label, drag_all_rect, &self.text_brush);

        let clear_rr = D2D1_ROUNDED_RECT {
            rect: clear_rect,
            radiusX: 12.0,
            radiusY: 12.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_rect));
        self.draw_glyph_colored(crate::i18n::t("Temizle", "Clear"), clear_rect, &self.subtext_brush);
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_session_pane(
        &mut self,
        idx: usize,
        session: &SessionInfo,
        pane_left: f32,
        pane_top: f32,
        pane_w: f32,
        pane_h: f32,
        vinyl_art: bool,
        now: Instant,
    ) {
        let pad = 16.0;
        // Wide, live 16-band WASAPI spectrum visualizer glowing softly across the media pane
        if session.is_playing {
            self.draw_spectrum_backdrop(pane_left + pad, pane_top, pane_w - pad * 2.0, pane_h);
        }
        let art_size = if pane_w < 330.0 { 48.0 } else { 56.0 };
        let art_rect = D2D_RECT_F {
            left: pane_left + pad,
            top: pane_top + pad,
            right: pane_left + pad + art_size,
            bottom: pane_top + pad + art_size,
        };
        if vinyl_art {
            let acx = (art_rect.left + art_rect.right) * 0.5;
            let acy = (art_rect.top + art_rect.bottom) * 0.5;
            let deg = if session.is_playing {
                (self.anim_start.elapsed().as_secs_f32() * 28.0) % 360.0
            } else {
                0.0
            };
            self.d2d_ctx
                .SetTransform(&rotation_matrix_around(deg, acx, acy));
            self.draw_art_or_placeholder(session.art_version, art_rect, art_size * 0.5);
            self.d2d_ctx.SetTransform(&Matrix3x2::identity());
            // Vinyl outer ring + center spindle hole
            self.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: acx, y: acy },
                    radiusX: art_size * 0.5,
                    radiusY: art_size * 0.5,
                },
                &self.border_brush,
                1.1,
                None,
            );
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: acx, y: acy },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &self.bg_brush,
            );
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: acx, y: acy },
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &self.subtext_brush,
            );
        } else {
            self.draw_art_or_placeholder(session.art_version, art_rect, 11.0);
        }

        let text_left = art_rect.right + 12.0;
        let text_right = pane_left + pane_w - 58.0;
        if let Some((title_w, artist_w)) = self.text_cache.get(&session.app_id) {
            let title_rect = D2D_RECT_F {
                left: text_left,
                top: pane_top + pad + 2.0,
                right: text_right,
                bottom: pane_top + pad + 24.0,
            };
            self.d2d_ctx.DrawText(
                title_w,
                &self.title_format,
                &title_rect,
                &self.text_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let artist_rect = D2D_RECT_F {
                left: text_left,
                top: pane_top + pad + 24.0,
                right: text_right,
                bottom: pane_top + pad + 44.0,
            };
            self.d2d_ctx.DrawText(
                artist_w,
                &self.artist_format,
                &artist_rect,
                &self.subtext_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        self.draw_equalizer(
            pane_left + pane_w - 46.0,
            pane_top + pad + 34.0,
            session.is_playing,
            now,
        );

        let cy = pane_top + pane_h - 20.0;
        let cx = pane_left + pane_w * 0.5;
        let dismiss_rect = rect_centered(pane_left + pane_w - 18.0, pane_top + 16.0, 11.0);

        // Progress bar between metadata and playback controls
        let bar_y = cy - 28.0;
        let bar_left = pane_left + pad + 34.0;
        let bar_right = pane_left + pane_w - pad - 34.0;
        let progress_rect = D2D_RECT_F {
            left: bar_left,
            top: bar_y - 2.0,
            right: bar_right,
            bottom: bar_y + 2.0,
        };

        let cur_ticks = match self.scrub_override {
            Some((ov_idx, ov_ticks)) if ov_idx == idx => {
                ov_ticks.clamp(0, session.end_ticks.max(0))
            }
            _ => session.current_position_ticks(),
        };
        let ratio = if session.end_ticks > 0 {
            (cur_ticks as f64 / session.end_ticks as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let track_rr = D2D1_ROUNDED_RECT {
            rect: progress_rect,
            radiusX: 2.0,
            radiusY: 2.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&track_rr, &self.btn_bg_brush);

        if ratio > 0.0 {
            let fill_w = (bar_right - bar_left) * ratio;
            let fill_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bar_left,
                    top: bar_y - 2.0,
                    right: bar_left + fill_w.max(4.0),
                    bottom: bar_y + 2.0,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&fill_rr, &self.accent_brush);

            let knob_x = bar_left + fill_w;
            let knob_rr = D2D1_ROUNDED_RECT {
                rect: rect_centered(knob_x, bar_y, 4.5),
                radiusX: 4.5,
                radiusY: 4.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&knob_rr, &self.text_brush);
        }

        let cur_label: Vec<u16> = format_ticks(cur_ticks).encode_utf16().collect();
        let end_label: Vec<u16> = format_ticks(session.end_ticks).encode_utf16().collect();
        let cur_time_rect = D2D_RECT_F {
            left: pane_left + pad - 2.0,
            top: bar_y - 8.0,
            right: bar_left - 4.0,
            bottom: bar_y + 8.0,
        };
        let end_time_rect = D2D_RECT_F {
            left: bar_right + 4.0,
            top: bar_y - 8.0,
            right: pane_left + pane_w - pad + 2.0,
            bottom: bar_y + 8.0,
        };
        self.d2d_ctx.DrawText(
            &cur_label,
            &self.artist_format,
            &cur_time_rect,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        self.d2d_ctx.DrawText(
            &end_label,
            &self.artist_format,
            &end_time_rect,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let btn_r = if session.is_spotify { 12.5 } else { 13.5 };
        let step_x = if session.is_spotify { 38.0 } else { 42.0 };
        let btns = SessionButtons {
            pane: D2D_RECT_F {
                left: pane_left,
                top: pane_top,
                right: pane_left + pane_w,
                bottom: pane_top + pane_h + 34.0,
            },
            art: art_rect,
            shuffle: rect_centered(cx - step_x * 3.0, cy, btn_r),
            seek_back: rect_centered(cx - step_x * 2.0, cy, btn_r),
            prev: rect_centered(cx - step_x, cy, btn_r),
            play: rect_centered(cx, cy, btn_r + 2.0),
            next: rect_centered(cx + step_x, cy, btn_r),
            seek_fwd: rect_centered(cx + step_x * 2.0, cy, btn_r),
            repeat: rect_centered(cx + step_x * 3.0, cy, btn_r),
            has_spotify_extras: session.is_spotify,
            dismiss: dismiss_rect,
            progress: progress_rect,
            volume: self.session_btns[idx].volume,
        };
        self.session_btns[idx] = btns;

        let dismiss_rr = D2D1_ROUNDED_RECT {
            rect: dismiss_rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&dismiss_rr, self.brush_for_btn(dismiss_rect));
        self.draw_glyph_colored("×", dismiss_rect, &self.subtext_brush);

        if session.is_spotify {
            for rect in [btns.shuffle, btns.repeat] {
                let cr = (rect.right - rect.left) * 0.5;
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: cr,
                    radiusY: cr,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
            }
            let shuf_brush = if session.is_shuffle {
                &self.accent_brush
            } else {
                &self.subtext_brush
            };
            icons::draw_shuffle_icon(
                &self.d2d_ctx,
                (btns.shuffle.left + btns.shuffle.right) * 0.5,
                (btns.shuffle.top + btns.shuffle.bottom) * 0.5,
                13.0,
                shuf_brush,
            );

            let (single_track, rep_brush) = match session.repeat_mode {
                RepeatMode::None => (false, &self.subtext_brush),
                RepeatMode::List => (false, &self.accent_brush),
                RepeatMode::Track => (true, &self.accent_brush),
            };
            icons::draw_repeat_icon(
                &self.d2d_ctx,
                (btns.repeat.left + btns.repeat.right) * 0.5,
                (btns.repeat.top + btns.repeat.bottom) * 0.5,
                13.0,
                single_track,
                rep_brush,
            );
        }

        let play_scale = self
            .play_scale_springs
            .get(idx)
            .map(|s| s.value)
            .unwrap_or(1.0);
        for (bi, rect) in [btns.seek_back, btns.prev, btns.play, btns.next, btns.seek_fwd]
            .into_iter()
            .enumerate()
        {
            let draw_rect = if bi == 2 {
                scale_rect_centered(rect, play_scale)
            } else {
                rect
            };
            let cr = (draw_rect.right - draw_rect.left) * 0.5;
            let rr = D2D1_ROUNDED_RECT {
                rect: draw_rect,
                radiusX: cr,
                radiusY: cr,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
        }

        self.draw_glyph("-10", btns.seek_back);
        icons::draw_prev_icon(
            &self.d2d_ctx,
            &self.d2d_factory,
            (btns.prev.left + btns.prev.right) * 0.5,
            (btns.prev.top + btns.prev.bottom) * 0.5,
            13.0,
            &self.text_brush,
        );
        let play_cx = (btns.play.left + btns.play.right) * 0.5;
        let play_cy = (btns.play.top + btns.play.bottom) * 0.5;
        if session.is_playing {
            icons::draw_pause_icon(&self.d2d_ctx, play_cx, play_cy, 14.0, &self.text_brush);
        } else {
            icons::draw_play_icon(
                &self.d2d_ctx,
                &self.d2d_factory,
                play_cx,
                play_cy,
                14.0,
                &self.text_brush,
            );
        }
        icons::draw_next_icon(
            &self.d2d_ctx,
            &self.d2d_factory,
            (btns.next.left + btns.next.right) * 0.5,
            (btns.next.top + btns.next.bottom) * 0.5,
            13.0,
            &self.text_brush,
        );
        self.draw_glyph("+10", btns.seek_fwd);
    }

    unsafe fn draw_volume_slider(
        &mut self,
        idx: usize,
        session: &SessionInfo,
        area_left: f32,
        area_right: f32,
        vol_y: f32,
    ) {
        let vol_left = area_left + 24.0;
        let vol_right = area_right - 36.0;
        let vol_rect = D2D_RECT_F {
            left: vol_left,
            top: vol_y - 2.0,
            right: vol_right,
            bottom: vol_y + 2.0,
        };
        self.session_btns[idx].volume = vol_rect;

        let vol_pct = session.volume.unwrap_or(100).min(100);
        let vol_ratio = (vol_pct as f32) / 100.0;

        let vol_track_rr = D2D1_ROUNDED_RECT {
            rect: vol_rect,
            radiusX: 2.0,
            radiusY: 2.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&vol_track_rr, &self.btn_bg_brush);

        if vol_ratio > 0.0 {
            let vw = (vol_right - vol_left) * vol_ratio;
            let vol_fill_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: vol_left,
                    top: vol_y - 2.0,
                    right: vol_left + vw.max(4.0),
                    bottom: vol_y + 2.0,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&vol_fill_rr, &self.text_brush);
            let vknob = D2D1_ROUNDED_RECT {
                rect: rect_centered(vol_left + vw, vol_y, 4.0),
                radiusX: 4.0,
                radiusY: 4.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&vknob, &self.text_brush);
        }

        icons::draw_volume_icon(
            &self.d2d_ctx,
            &self.d2d_factory,
            area_left + 10.0,
            vol_y,
            13.5,
            vol_pct,
            vol_pct == 0,
            if vol_pct == 0 {
                &self.subtext_brush
            } else {
                &self.text_brush
            },
        );

        let vol_pct_w: Vec<u16> = format!("{vol_pct}%").encode_utf16().collect();
        let vol_pct_rect = D2D_RECT_F {
            left: vol_right + 6.0,
            top: vol_y - 8.0,
            right: area_right,
            bottom: vol_y + 8.0,
        };
        self.d2d_ctx.DrawText(
            &vol_pct_w,
            &self.artist_format,
            &vol_pct_rect,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    unsafe fn draw_art_or_placeholder(&self, art_version: u64, rect: D2D_RECT_F, radius: f32) {
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        if let Some(bmp) = self.art_cache.get(&art_version) {
            if let Some(mask) = self
                .d2d_factory
                .CreateRoundedRectangleGeometry(&rr)
                .ok()
                .and_then(|g| g.cast::<ID2D1Geometry>().ok())
            {
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect,
                    geometricMask: ManuallyDrop::new(Some(mask)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.d2d_ctx.PushLayer(&params, None);
                ManuallyDrop::drop(&mut params.geometricMask);
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&rect),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
                self.d2d_ctx.PopLayer();
            } else {
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&rect),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }
        } else {
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.btn_bg_brush);
        }
    }

    unsafe fn draw_glyph(&self, glyph: &str, rect: D2D_RECT_F) {
        self.draw_glyph_colored(glyph, rect, &self.text_brush);
    }

    pub(super) unsafe fn measure_text_width(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        let w: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) = self._dwrite_factory.CreateTextLayout(&w, format, 4000.0, 60.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                return m.widthIncludingTrailingWhitespace.ceil();
            }
        }
        (text.chars().count() as f32) * 6.5
    }

    pub(super) fn lyrics_anim_duration(style: u8, speed_pct: u16) -> f32 {
        let base = if style == 3 { 0.42_f32 } else { 0.34_f32 };
        let mult = (speed_pct.clamp(30, 300) as f32) / 100.0;
        (base / mult).clamp(0.08, 1.45)
    }

    pub fn trigger_lyrics_anim_preview(&mut self) {
        let now = Instant::now();
        self.sub_anim_since = now;
        self.lyrics_anim_since = now;
        self.preview_anim_since = now;
        self.preview_anim_toggle = !self.preview_anim_toggle;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_animated_text_line(
        &self,
        text: &str,
        prev: Option<&str>,
        rect: D2D_RECT_F,
        format: &IDWriteTextFormat,
        progress: f32,
        karaoke_fill: f32,
        style: u8,
        approx_text_w: f32,
    ) {
        let t = progress.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let base_c = self.text_brush.GetColor();
        let draw_str = |s: &str, r: D2D_RECT_F, alpha: f32| {
            if alpha <= 0.01 || s.is_empty() {
                return;
            }
            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                r: base_c.r,
                g: base_c.g,
                b: base_c.b,
                a: (base_c.a * alpha).clamp(0.0, 1.0),
            });
            let w: Vec<u16> = s.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &w,
                format,
                &r,
                &self.eq_bar_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        };
        if style == 5 {
            // Karaoke: dim full text + horizontally clipped bright accent fill sweep
            draw_str(text, rect, 0.42);
            let kf = karaoke_fill.clamp(0.0, 1.0);
            if kf > 0.005 {
                let rw = (rect.right - rect.left).max(1.0);
                let span = approx_text_w.clamp(16.0, rw);
                let start_x = if format.GetTextAlignment() == DWRITE_TEXT_ALIGNMENT_CENTER {
                    rect.left + (rw - span) * 0.5
                } else {
                    rect.left
                };
                let clip_r = D2D_RECT_F {
                    left: rect.left,
                    top: rect.top,
                    right: (start_x + span * kf).clamp(rect.left, rect.right),
                    bottom: rect.bottom,
                };
                self.d2d_ctx
                    .PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let w: Vec<u16> = text.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &w,
                    format,
                    &rect,
                    &self.accent_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                self.d2d_ctx.PopAxisAlignedClip();
            }
            return;
        }
        if t >= 0.999 || style == 4 {
            draw_str(text, rect, 1.0);
            return;
        }
        match style {
            0 => {
                // Slide: previous line glides up & fades out, new line rises in from below
                if let Some(p) = prev {
                    if t < 0.85 {
                        let out_a = (1.0 - t / 0.85).powi(2);
                        let dy = -ease * 13.0;
                        let pr = D2D_RECT_F {
                            left: rect.left,
                            top: rect.top + dy,
                            right: rect.right,
                            bottom: rect.bottom + dy,
                        };
                        draw_str(p, pr, out_a);
                    }
                }
                let dy = (1.0 - ease) * 13.0;
                let nr = D2D_RECT_F {
                    left: rect.left,
                    top: rect.top + dy,
                    right: rect.right,
                    bottom: rect.bottom + dy,
                };
                draw_str(text, nr, ease);
            }
            1 => {
                // Fade: smooth cross-fade
                if let Some(p) = prev {
                    draw_str(p, rect, 1.0 - ease);
                }
                draw_str(text, rect, ease);
            }
            2 => {
                // Pop: springy micro-scale overshoot + fade-in
                let s_const = 1.70158_f32;
                let u = t - 1.0;
                let back = 1.0 + (s_const + 1.0) * u * u * u + s_const * u * u;
                let scale = (0.80 + 0.20 * back).clamp(0.75, 1.07);
                let cx = (rect.left + rect.right) * 0.5;
                let cy = (rect.top + rect.bottom) * 0.5;
                let mut prev_xf = Matrix3x2::identity();
                self.d2d_ctx.GetTransform(&mut prev_xf);
                let xf = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: cx * (1.0 - scale),
                    M32: cy * (1.0 - scale),
                };
                self.d2d_ctx.SetTransform(&xf);
                draw_str(text, rect, ease);
                self.d2d_ctx.SetTransform(&prev_xf);
            }
            3 => {
                // Typewriter: smooth UTF-8 character-by-character reveal
                let total = text.chars().count();
                let shown = ((total as f32 * ease).ceil() as usize).clamp(1, total.max(1));
                let slice: String = text.chars().take(shown).collect();
                draw_str(&slice, rect, 1.0);
            }
            _ => draw_str(text, rect, 1.0),
        }
    }

    unsafe fn draw_glyph_colored(
        &self,
        glyph: &str,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        let g: Vec<u16> = glyph.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &g,
            &self.glyph_format,
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    /// Renders a wide, unmistakably visible 16-band real-time WASAPI spectrum wave across the Media pane.
    unsafe fn draw_spectrum_backdrop(&self, left: f32, top: f32, w: f32, h: f32) {
        let spec = self.audio_viz.spectrum16();
        let n = spec.len();
        let gap = 3.5;
        let bar_w = ((w - gap * (n as f32 - 1.0)) / n as f32).max(4.0);
        let base_y = top + h - 4.0;
        let max_h = (h * 0.44).clamp(24.0, 56.0);

        for (i, &raw) in spec.iter().enumerate() {
            let mult = self.eq.visual_multiplier_for_16(i);
            let lvl = (raw * mult).clamp(0.0, 1.0);
            let bh = 3.0 + lvl * (max_h - 3.0);
            let bx = left + i as f32 * (bar_w + gap);

            let t = i as f32 / (n as f32 - 1.0);
            let c = D2D1_COLOR_F {
                r: self.current_accent.r + (self.current_secondary.r - self.current_accent.r) * t,
                g: self.current_accent.g + (self.current_secondary.g - self.current_accent.g) * t,
                b: self.current_accent.b + (self.current_secondary.b - self.current_accent.b) * t,
                a: 0.24 + lvl * 0.28,
            };
            self.eq_bar_brush.SetColor(&c);

            let bar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: base_y - bh,
                    right: bx + bar_w,
                    bottom: base_y,
                },
                radiusX: bar_w * 0.45,
                radiusY: bar_w * 0.45,
            };
            self.d2d_ctx.FillRoundedRectangle(&bar, &self.eq_bar_brush);
        }
    }

    unsafe fn draw_equalizer(&self, x: f32, cy: f32, playing: bool, _now: Instant) {
        let bands = if playing {
            self.audio_viz.bands()
        } else {
            [0.0; 5]
        };
        let bar_w = 3.2;
        let bar_gap = 3.0;
        let min_h = 4.0;
        let max_h = 22.0;

        for (i, &lvl) in bands.iter().enumerate() {
            let bh = min_h + lvl * (max_h - min_h);
            let bx = x + i as f32 * (bar_w + bar_gap);
            let bar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: cy - bh * 0.5,
                    right: bx + bar_w,
                    bottom: cy + bh * 0.5,
                },
                radiusX: 1.6,
                radiusY: 1.6,
            };
            if playing {
                let t = i as f32 / 4.0;
                let c = D2D1_COLOR_F {
                    r: self.current_accent.r + (self.current_secondary.r - self.current_accent.r) * t,
                    g: self.current_accent.g + (self.current_secondary.g - self.current_accent.g) * t,
                    b: self.current_accent.b + (self.current_secondary.b - self.current_accent.b) * t,
                    a: 1.0,
                };
                self.eq_bar_brush.SetColor(&c);
                self.d2d_ctx.FillRoundedRectangle(&bar, &self.eq_bar_brush);
            } else {
                self.d2d_ctx.FillRoundedRectangle(&bar, &self.subtext_brush);
            }
        }
    }

    fn sync_caches(&mut self, media: &MediaState, controller: &MediaController) {
        let active_versions: Vec<u64> = media.sessions.iter().map(|s| s.art_version).collect();
        self.art_cache.retain(|v, _| active_versions.contains(v));
        self.art_colors.retain(|v, _| active_versions.contains(v));

        for s in &media.sessions {
            if s.art_version != 0 && !self.art_cache.contains_key(&s.art_version) {
                if let Some(bytes) = controller.take_art(s.art_version) {
                    if let Ok((bmp, accent)) = self.decode_bitmap(&bytes) {
                        self.art_cache.insert(s.art_version, bmp);
                        self.art_colors.insert(s.art_version, accent);
                    }
                }
            }

            let title = if s.title.is_empty() {
                crate::i18n::t("Medya", "Media")
            } else {
                s.title.as_str()
            };
            let artist = if s.artist.is_empty() {
                s.app_name.as_str()
            } else {
                s.artist.as_str()
            };
            self.text_cache.insert(
                s.app_id.clone(),
                (title.encode_utf16().collect(), artist.encode_utf16().collect()),
            );
        }
    }

    fn sync_clip_thumbs(&mut self, clipboard: &ClipboardHistory) {
        let entries = clipboard.entries();
        let active_ids: Vec<u64> = entries.iter().map(|e| e.id).collect();
        self.clip_thumb_cache.retain(|id, _| active_ids.contains(id));

        for e in entries {
            if self.clip_thumb_cache.contains_key(&e.id) {
                continue;
            }
            if let ClipContent::Image {
                thumb_w,
                thumb_h,
                ref thumb_bgra,
                ..
            } = e.content
            {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                unsafe {
                    if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                        D2D_SIZE_U {
                            width: thumb_w,
                            height: thumb_h,
                        },
                        Some(thumb_bgra.as_ptr() as *const _),
                        thumb_w * 4,
                        &props,
                    ) {
                        self.clip_thumb_cache.insert(e.id, bmp);
                    }
                }
            }
        }
    }

    fn sync_shelf_icons(&mut self, shelf_items: &[ShelfItem], vault_items: &[ShelfItem]) {
        let active_ids: Vec<u64> = shelf_items
            .iter()
            .chain(vault_items.iter())
            .map(|it| it.id)
            .collect();
        self.shelf_icon_cache.retain(|id, _| active_ids.contains(id));

        for item in shelf_items.iter().chain(vault_items.iter()) {
            if self.shelf_icon_cache.contains_key(&item.id) {
                continue;
            }
            if let Some((w, h, ref pixels)) = item.icon_bgra {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                unsafe {
                    if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                        D2D_SIZE_U {
                            width: w,
                            height: h,
                        },
                        Some(pixels.as_ptr() as *const _),
                        w * 4,
                        &props,
                    ) {
                        self.shelf_icon_cache.insert(item.id, bmp);
                    }
                }
            }
        }
    }

    fn sync_app_icons(&mut self, sessions: &[AppAudioSession]) {
        for s in sessions {
            if self.app_icon_cache.contains_key(&s.exe_path) {
                continue;
            }
            if let Some((w, h, ref pixels)) = s.icon_bgra {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                unsafe {
                    if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                        D2D_SIZE_U {
                            width: w,
                            height: h,
                        },
                        Some(pixels.as_ptr() as *const _),
                        w * 4,
                        &props,
                    ) {
                        self.app_icon_cache.insert(s.exe_path.clone(), bmp);
                    }
                }
            }
        }
    }

    fn decode_bitmap(&self, bytes: &[u8]) -> Result<(ID2D1Bitmap1, (D2D1_COLOR_F, D2D1_COLOR_F))> {
        use windows::Win32::Foundation::{GlobalFree, E_FAIL};
        unsafe {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                let _ = GlobalFree(hmem);
                return Err(windows::core::Error::from(E_FAIL));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            let _ = GlobalUnlock(hmem);
            let stream = match CreateStreamOnHGlobal(hmem, true) {
                Ok(s) => s,
                Err(e) => {
                    let _ = GlobalFree(hmem);
                    return Err(e);
                }
            };
            let decoder = self.wic_factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnLoad,
            )?;
            let frame = decoder.GetFrame(0)?;
            let converter = self.wic_factory.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let (mut w, mut h) = (0u32, 0u32);
            converter.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return Err(windows::core::Error::from(E_FAIL));
            }
            let buf_len = (w as usize)
                .checked_mul(h as usize)
                .and_then(|px| px.checked_mul(4))
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let stride = w
                .checked_mul(4)
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let mut buf = vec![0u8; buf_len];
            converter.CopyPixels(std::ptr::null(), stride, &mut buf)?;

            let palette = extract_cover_palette(&buf);

            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let bmp = self.d2d_ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(buf.as_ptr() as *const _),
                stride,
                &props,
            )?;
            Ok((bmp, palette))
        }
    }
}

/// Extracts a cohesive 2-color (Primary, Secondary) vibrant palette from a 32bpp PBGRA cover image
/// using 12-bin HSV hue histogramming so both colors stay vivid and harmonious on dark OLED glass.
fn extract_cover_palette(pbgra: &[u8]) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let mut bin_w = [0.0f64; 12];
    let mut bin_r = [0.0f64; 12];
    let mut bin_g = [0.0f64; 12];
    let mut bin_b = [0.0f64; 12];

    for px in pbgra.chunks_exact(16) {
        let a = px[3] as f32;
        if a < 128.0 {
            continue;
        }
        let b = (px[0] as f32 / a).clamp(0.0, 1.0);
        let g = (px[1] as f32 / a).clamp(0.0, 1.0);
        let r = (px[2] as f32 / a).clamp(0.0, 1.0);

        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        let sat = if max_c > 0.001 { delta / max_c } else { 0.0 };

        if max_c < 0.20 || min_c > 0.88 || sat < 0.22 || delta < 0.05 {
            continue;
        }

        let hue = if (max_c - r).abs() < 1e-5 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max_c - g).abs() < 1e-5 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        let bin = ((hue / 30.0).floor() as usize).min(11);
        let weight = (sat * sat * max_c) as f64;
        bin_w[bin] += weight;
        bin_r[bin] += r as f64 * weight;
        bin_g[bin] += g as f64 * weight;
        bin_b[bin] += b as f64 * weight;
    }

    let Some((best_bin, &best_w)) = bin_w
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
    else {
        return (DEFAULT_ACCENT, DEFAULT_SECONDARY);
    };

    if best_w < 1.0 {
        return (DEFAULT_ACCENT, DEFAULT_SECONDARY);
    }

    let lift_color = |r: f32, g: f32, b: f32| -> D2D1_COLOR_F {
        let peak = r.max(g).max(b).max(0.001);
        let scale = if peak < 0.80 { 0.86 / peak } else { 1.0 };
        D2D1_COLOR_F {
            r: (r * scale).min(1.0),
            g: (g * scale).min(1.0),
            b: (b * scale).min(1.0),
            a: 1.0,
        }
    };

    let primary = lift_color(
        (bin_r[best_bin] / best_w) as f32,
        (bin_g[best_bin] / best_w) as f32,
        (bin_b[best_bin] / best_w) as f32,
    );

    // Pick strongest distinct hue bin (>= 60 deg away) for Secondary
    let mut second_bin = None;
    let mut second_w = 0.0f64;
    for b in 0..12 {
        let dist = ((b as i32 - best_bin as i32).abs()).min(12 - (b as i32 - best_bin as i32).abs());
        if dist >= 2 && bin_w[b] > second_w {
            second_w = bin_w[b];
            second_bin = Some(b);
        }
    }

    let secondary = if let Some(sb) = second_bin.filter(|_| second_w > best_w * 0.12) {
        lift_color(
            (bin_r[sb] / second_w) as f32,
            (bin_g[sb] / second_w) as f32,
            (bin_b[sb] / second_w) as f32,
        )
    } else {
        // Synthesize a tasteful analogous secondary color when cover is single-hue
        lift_color(
            (primary.r * 0.65 + primary.b * 0.35).clamp(0.15, 1.0),
            (primary.g * 0.72 + primary.r * 0.28).clamp(0.15, 1.0),
            (primary.b * 0.68 + primary.g * 0.32).clamp(0.15, 1.0),
        )
    };

    (primary, secondary)
}

/// Generates a subtle 128x128 tileable micro-frost crystalline noise brush for frosted glass.
unsafe fn create_frost_noise_brush(
    ctx: &ID2D1DeviceContext,
    rt: &ID2D1RenderTarget,
) -> Option<ID2D1BitmapBrush> {
    const SZ: u32 = 128;
    let mut pixels = vec![0u8; (SZ * SZ * 4) as usize];
    let mut seed: u32 = 0x5A17_9C3D;

    for px in pixels.chunks_exact_mut(4) {
        // Fast xorshift32 PRNG
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let v = (seed & 0xFF) as u16;
        // Soft frosty ice sparkle (sparse crystalline grain, low alpha so it looks silky)
        let alpha = if v > 170 {
            ((v - 170) / 4).min(20) as u8
        } else {
            0
        };
        // Premultiplied cool ice-white (B, G, R, A)
        px[0] = alpha;
        px[1] = (alpha as u16 * 246 / 255) as u8;
        px[2] = (alpha as u16 * 232 / 255) as u8;
        px[3] = alpha;
    }

    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    let bmp1 = ctx
        .CreateBitmap(
            D2D_SIZE_U {
                width: SZ,
                height: SZ,
            },
            Some(pixels.as_ptr() as *const _),
            SZ * 4,
            &props,
        )
        .ok()?;
    let bmp: ID2D1Bitmap = bmp1.cast().ok()?;
    let brush_props = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_WRAP,
        extendModeY: D2D1_EXTEND_MODE_WRAP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    };
    rt.CreateBitmapBrush(&bmp, Some(&brush_props), None).ok()
}

fn tab_from_id(id: u8) -> IslandTab {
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

fn tab_label_tr(id: u8) -> &'static str {
    match id {
        0 => crate::i18n::t("Medya", "Media"),
        1 => crate::i18n::t("Saat", "Clock"),
        2 => crate::i18n::t("Ses", "Audio"),
        3 => crate::i18n::t("Pano", "Clip"),
        4 => crate::i18n::t("Raf", "Shelf"),
        5 => crate::i18n::t("Sistem", "System"),
        6 => crate::i18n::t("Kasa", "Vault"),
        7 => crate::i18n::t("Güç", "Power"),
        8 => crate::i18n::t("Bildirim", "Alerts"),
        9 => crate::i18n::t("Konsol", "Console"),
        10 => crate::i18n::t("Termal", "Thermal"),
        _ => "",
    }
}

fn format_local_clock_tr() -> (String, String, String) {
    let st = unsafe { GetLocalTime() };
    let time_str = format!("{:02}:{:02}", st.wHour, st.wMinute);
    let en = crate::i18n::is_en();
    let month_short = if en {
        match st.wMonth {
            1 => "Jan", 2 => "Feb", 3 => "Mar", 4 => "Apr",
            5 => "May", 6 => "Jun", 7 => "Jul", 8 => "Aug",
            9 => "Sep", 10 => "Oct", 11 => "Nov", 12 => "Dec",
            _ => "",
        }
    } else {
        match st.wMonth {
            1 => "Oca", 2 => "Şub", 3 => "Mar", 4 => "Nis",
            5 => "May", 6 => "Haz", 7 => "Tem", 8 => "Ağu",
            9 => "Eyl", 10 => "Eki", 11 => "Kas", 12 => "Ara",
            _ => "",
        }
    };
    let month_full = if en {
        match st.wMonth {
            1 => "January", 2 => "February", 3 => "March", 4 => "April",
            5 => "May", 6 => "June", 7 => "July", 8 => "August",
            9 => "September", 10 => "October", 11 => "November", 12 => "December",
            _ => "",
        }
    } else {
        match st.wMonth {
            1 => "Ocak", 2 => "Şubat", 3 => "Mart", 4 => "Nisan",
            5 => "Mayıs", 6 => "Haziran", 7 => "Temmuz", 8 => "Ağustos",
            9 => "Eylül", 10 => "Ekim", 11 => "Kasım", 12 => "Aralık",
            _ => "",
        }
    };
    let weekday = if en {
        match st.wDayOfWeek {
            0 => "Sunday", 1 => "Monday", 2 => "Tuesday", 3 => "Wednesday",
            4 => "Thursday", 5 => "Friday", 6 => "Saturday",
            _ => "",
        }
    } else {
        match st.wDayOfWeek {
            0 => "Pazar", 1 => "Pazartesi", 2 => "Salı", 3 => "Çarşamba",
            4 => "Perşembe", 5 => "Cuma", 6 => "Cumartesi",
            _ => "",
        }
    };
    let short_date = format!("{} {}", st.wDay, month_short);
    let full_date = format!("{} {} {}", st.wDay, month_full, weekday);
    (time_str, short_date, full_date)
}

fn format_ticks(ticks: i64) -> String {
    if ticks <= 0 {
        return String::from("0:00");
    }
    let total_secs = ticks / 10_000_000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn rect_centered(cx: f32, cy: f32, r: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: cx - r,
        top: cy - r,
        right: cx + r,
        bottom: cy + r,
    }
}

fn point_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn expand_rect(r: D2D_RECT_F, dx: f32, dy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left - dx,
        top: r.top - dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

impl Drop for IslandRenderer {
    fn drop(&mut self) {
        icons::clear_round_stroke_style();
    }
}

/// Computes the top & bottom Apple Liquid Glass base colors for a given sampled screen
/// backdrop and `frost_level` (`0..=100`, where `24` = Clear/Şeffaf, `65` = Frosted/Buzlu,
/// `88` = Obsidian, `96` = Koyu OLED).
///
/// Automatically applies WCAG AA dynamic backdrop-luminance contrast clamping so bright/white
/// wallpapers never wash out Primary (`0.98`) or Secondary (`0.68`) white text below `4.5:1`.
pub(crate) fn compute_liquid_glass_base(
    backdrop: D2D1_COLOR_F,
    frost_level: u8,
) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let frost = (frost_level as f32 / 100.0).clamp(0.0, 1.0);
    let br = backdrop.r.clamp(0.0, 1.0);
    let bg = backdrop.g.clamp(0.0, 1.0);
    let bb = backdrop.b.clamp(0.0, 1.0);
    let luma = 0.2126 * br + 0.7152 * bg + 0.0722 * bb;

    // Gentle backdrop vibrancy blend (12–16% on clearer glass, near-zero on Koyu OLED = 96)
    let raw_mix = 0.16 * (1.0 - frost * 0.85);
    // Attenuate bright backdrop tint so white wallpapers stay dark smoky glass, never milky gray
    let bright_att = (1.0 - (luma - 0.45).max(0.0) * 1.10).clamp(0.35, 1.0);
    let mix = raw_mix * bright_att;

    // Apple Dark Glass anchor (#0E1016 = 14/255, 16/255, 22/255), deepening slightly toward OLED
    let oled_darken = (1.0 - (frost - 0.70).max(0.0) * 1.4).clamp(0.45, 1.0);
    let base_r = (14.0 / 255.0) * oled_darken;
    let base_g = (16.0 / 255.0) * oled_darken;
    let base_b = (22.0 / 255.0) * oled_darken;

    let top_r = (base_r + br * mix).clamp(0.018, 0.18);
    let top_g = (base_g + bg * mix).clamp(0.020, 0.19);
    let top_b = (base_b + bb * mix).clamp(0.028, 0.22);

    let bot_r = (top_r * 0.72).clamp(0.014, 0.14);
    let bot_g = (top_g * 0.74).clamp(0.016, 0.15);
    let bot_b = (top_b * 0.78).clamp(0.022, 0.18);

    // Dynamic luminance guard: brighter backdrop -> higher opacity so composited luminance stays dark
    let luma_guard = ((luma - 0.40).max(0.0) * 0.22).min(0.132);
    let top_alpha = (0.76 + 0.18 * frost + luma_guard).clamp(0.76, 0.96);
    let bot_alpha = (top_alpha + 0.03).clamp(0.79, 0.97);

    (
        D2D1_COLOR_F {
            r: top_r,
            g: top_g,
            b: top_b,
            a: top_alpha,
        },
        D2D1_COLOR_F {
            r: bot_r,
            g: bot_g,
            b: bot_b,
            a: bot_alpha,
        },
    )
}

fn scale_rect_centered(r: D2D_RECT_F, scale: f32) -> D2D_RECT_F {
    if (scale - 1.0).abs() < 0.001 {
        return r;
    }
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let hw = (r.right - r.left) * 0.5 * scale;
    let hh = (r.bottom - r.top) * 0.5 * scale;
    D2D_RECT_F {
        left: cx - hw,
        top: cy - hh,
        right: cx + hw,
        bottom: cy + hh,
    }
}

fn rotation_matrix_around(deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    let rad = deg.to_radians();
    let (s, c) = rad.sin_cos();
    Matrix3x2 {
        M11: c,
        M12: s,
        M21: -s,
        M22: c,
        M31: cx - cx * c + cy * s,
        M32: cy - cx * s - cy * c,
    }
}

fn load_tint(pct: f32, base: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if pct >= 88.0 {
        D2D1_COLOR_F {
            r: 1.0,
            g: 0.36,
            b: 0.36,
            a: 1.0,
        }
    } else if pct >= 72.0 {
        D2D1_COLOR_F {
            r: 1.0,
            g: 0.74,
            b: 0.26,
            a: 1.0,
        }
    } else {
        D2D1_COLOR_F {
            r: base.r.max(0.35),
            g: base.g.max(0.45),
            b: base.b.max(0.45),
            a: 1.0,
        }
    }
}

fn detect_refresh_period() -> f32 {
    use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            && dm.dmDisplayFrequency >= 30
            && dm.dmDisplayFrequency <= 480
        {
            return 1.0 / (dm.dmDisplayFrequency as f32);
        }
    }
    1.0 / 60.0
}

fn truncate_label(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        if i + 1 >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn compute_morph_alphas(expand_t: f32) -> (f32, f32) {
    let t = expand_t.clamp(0.0, 1.0);
    let compact_alpha = 1.0 - smoothstep(0.0, 0.34, t);
    let expand_alpha = smoothstep(0.46, 0.96, t);
    (compact_alpha, expand_alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn srgb_to_linear(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(r: f32, g: f32, b: f32) -> f32 {
        0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
    }

    fn contrast_ratio(l1: f32, l2: f32) -> f32 {
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn composite_over(fg: D2D1_COLOR_F, bg: (f32, f32, f32)) -> (f32, f32, f32) {
        let a = fg.a.clamp(0.0, 1.0);
        (
            fg.r * a + bg.0 * (1.0 - a),
            fg.g * a + bg.1 * (1.0 - a),
            fg.b * a + bg.2 * (1.0 - a),
        )
    }

    #[test]
    fn liquid_glass_wcag_aa_contrast_across_all_presets_and_wallpapers() {
        let presets = [24u8, 65, 72, 78, 88, 96];
        let wallpapers = [
            ("white", (1.0f32, 1.0, 1.0)),
            ("mid_gray", (0.5, 0.5, 0.5)),
            ("black", (0.0, 0.0, 0.0)),
        ];
        let primary_fg = D2D1_COLOR_F {
            r: 246.0 / 255.0,
            g: 247.0 / 255.0,
            b: 251.0 / 255.0,
            a: 0.98,
        };
        let secondary_fg = D2D1_COLOR_F {
            r: 246.0 / 255.0,
            g: 247.0 / 255.0,
            b: 251.0 / 255.0,
            a: 0.68,
        };

        for &frost in &presets {
            for &(wp_name, wp) in &wallpapers {
                let (top_col, bot_col) = compute_liquid_glass_base(
                    D2D1_COLOR_F {
                        r: wp.0,
                        g: wp.1,
                        b: wp.2,
                        a: 1.0,
                    },
                    frost,
                );
                for surface in [top_col, bot_col] {
                    let comp_bg = composite_over(surface, wp);
                    // Include worst-case top sheen contribution (0.085 alpha white)
                    let sheen_bg = composite_over(
                        D2D1_COLOR_F {
                            r: 0.94,
                            g: 0.97,
                            b: 1.0,
                            a: 0.085,
                        },
                        comp_bg,
                    );
                    let bg_luma = relative_luminance(sheen_bg.0, sheen_bg.1, sheen_bg.2);

                    let p_rgb = composite_over(primary_fg, sheen_bg);
                    let p_ratio =
                        contrast_ratio(relative_luminance(p_rgb.0, p_rgb.1, p_rgb.2), bg_luma);
                    assert!(
                        p_ratio >= 6.0,
                        "Primary contrast too low ({p_ratio:.2}) for frost={frost} on {wp_name}"
                    );

                    let s_rgb = composite_over(secondary_fg, sheen_bg);
                    let s_ratio =
                        contrast_ratio(relative_luminance(s_rgb.0, s_rgb.1, s_rgb.2), bg_luma);
                    assert!(
                        s_ratio >= 4.5,
                        "Secondary WCAG AA contrast too low ({s_ratio:.2}) for frost={frost} on {wp_name}"
                    );
                }
            }
        }
    }

    #[test]
    fn liquid_glass_oled_is_darker_and_more_opaque_than_clear() {
        let wp = D2D1_COLOR_F {
            r: 0.4,
            g: 0.5,
            b: 0.7,
            a: 1.0,
        };
        let (clear_top, _) = compute_liquid_glass_base(wp, 24);
        let (frosted_top, _) = compute_liquid_glass_base(wp, 65);
        let (oled_top, _) = compute_liquid_glass_base(wp, 96);

        assert!(oled_top.a > frosted_top.a && frosted_top.a > clear_top.a);
        assert!(
            relative_luminance(oled_top.r, oled_top.g, oled_top.b)
                < relative_luminance(clear_top.r, clear_top.g, clear_top.b)
        );
    }

    #[test]
    fn concentric_radius_formula_invariants() {
        assert!((concentric_radius(26.0, 10.0) - 16.0).abs() < 1e-5);
        assert!((concentric_radius(26.0, 16.0) - 10.0).abs() < 1e-5);
        assert!((concentric_radius(12.0, 4.0) - 8.0).abs() < 1e-5);
        assert!((concentric_radius(10.0, 12.0) - 4.0).abs() < 1e-5);
    }

    #[test]
    fn geometry_spring_damping_ratio_and_convergence() {
        let mut sp = Spring::geometry(184.0);
        let zeta = sp.damping / (2.0 * sp.stiffness.sqrt());
        assert!(
            (0.72..=0.80).contains(&zeta),
            "Geometry spring zeta={zeta:.3} outside Apple HIG [0.72, 0.80]"
        );

        sp.set_target(568.0);
        let mut steps = 0;
        while sp.step(1.0 / 60.0, 1.0) && steps < 240 {
            assert!(sp.value.is_finite());
            assert!(sp.velocity.is_finite());
            steps += 1;
        }
        assert!(steps < 120, "Spring took too long to settle ({steps} frames)");
        assert!((sp.value - 568.0).abs() < 0.001);
        assert_eq!(sp.velocity, 0.0);
    }

    #[test]
    fn morph_alphas_never_overlap_during_collapse_or_expand() {
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let (ca, ea) = compute_morph_alphas(t);
            assert!(
                !(ca > 0.0 && ea > 0.0),
                "compact_alpha ({ca}) and expand_alpha ({ea}) overlapped at expand_t={t}"
            );
        }
    }
}
