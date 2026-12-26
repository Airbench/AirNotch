use crate::winutil::{self, app_data_dir, json_escape_str, resolve_desktop_dir};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};

const MAX_CONFIG_FILE_BYTES: u64 = 256 * 1024;
const MAX_SAVED_COLORS: usize = 8;
const MAX_SAVED_GRADIENTS: usize = 6;
const MAX_CONSOLE_SNIPPETS: usize = 8;
const MAX_SNIPPET_LABEL_CHARS: usize = 32;
const MAX_SNIPPET_CODE_CHARS: usize = 240;

fn read_bounded_text(path: &Path, max_bytes: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let f = fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    f.take(max_bytes + 1).read_to_end(&mut buf).ok()?;
    if (buf.len() as u64) > max_bytes {
        return None;
    }
    String::from_utf8(buf).ok()
}

pub fn is_valid_gradient_mode(val: &str) -> bool {
    matches!(
        val,
        "off"
            | "aurora"
            | "sunset"
            | "ocean"
            | "cyber"
            | "emerald"
            | "custom_0"
            | "custom_1"
            | "custom_2"
            | "custom_3"
            | "custom_4"
            | "custom_5"
    )
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const DWM_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\DWM");
const APP_VALUE: PCWSTR = w!("AirNotch");

pub const NUM_TABS: usize = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomGradient {
    pub r1: u8,
    pub g1: u8,
    pub b1: u8,
    pub r2: u8,
    pub g2: u8,
    pub b2: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSnippet {
    pub label: String,
    pub engine: String, // "math" | "ps" | "py" | "js"
    pub code: String,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub monitor_index: usize,
    pub auto_hide_fullscreen: bool,
    pub start_with_windows: bool,
    pub hud_enabled: bool,
    /// 0..=100 frosted glass translucency & mist intensity (default 65)
    pub frost_level: u8,
    /// 0..=100 Liquid Glass border glow intensity (default 70)
    pub border_glow: u8,
    /// 0..=100 Album cover ambient glow intensity (default 75)
    pub ambient_glow: u8,
    /// true = Pastel cover-tinted refraction, false = Pure white glass rim
    pub pastel_border: bool,
    /// Persistent order of the 10 top tabs:
    /// 0=Media, 1=Clock, 2=Audio, 3=Clipboard, 4=Shelf, 5=System, 6=Vault, 7=Power, 8=Notifications, 9=Console
    pub tab_order: [u8; NUM_TABS],
    /// Visibility flags indexed by tab_id (0..10); at least 1 tab is always enabled.
    pub tab_enabled: [bool; NUM_TABS],
    /// Last active main tab (0..10)
    pub last_tab: u8,
    /// Preferred music player: "auto", "spotify", "apple", "ytmusic", "vlc", "windows"
    pub music_player: String,
    /// Global toggle hotkey: "alt_space", "alt_shift_n", "ctrl_shift_d", "off"
    pub hotkey_mode: String,
    /// UI language: "auto" (follows Windows UI language), "en", or "tr"
    pub language: String,
    /// Fast 1.35x spring animation mode
    pub fast_animation: bool,
    /// Idle eyes timeout in seconds: 15, 30, 60, or 0 (Off)
    pub idle_eyes_secs: u16,
    /// Idle eyes glow/color style: "white", "ice", "neon", "amber", "purple", "pink", "accent"
    pub eye_style: String,
    pub eye_follow_mouse: bool,
    pub eye_notif_react: bool,

    // --- Color & Gradient Studio ---
    /// Accent source: "album", "wallpaper", "windows", "custom"
    pub accent_mode: String,
    pub custom_accent: (u8, u8, u8),
    pub saved_colors: Vec<(u8, u8, u8)>,
    /// Active gradient: "off", "aurora", "sunset", "ocean", "cyber", "emerald", or "custom_0".."custom_5"
    pub gradient_mode: String,
    pub saved_gradients: Vec<CustomGradient>,
    /// 0 = Kenar (Border), 1 = Cam (Glass Base), 2 = Vurgu (Controls), 3 = Tümü (All)
    pub gradient_target: u8,
    pub gradient_animated: bool,
    pub audio_reactive_border: bool,

    // --- Display & Geometry ---
    /// 0 = Attached MacBook Notch (with concave top ears), 1 = Floating iPhone Pill
    pub notch_style: u8,
    pub follow_mouse_monitor: bool,
    /// 90 = Küçük, 100 = Normal, 110 = Büyük
    pub scale_pct: u8,
    /// Horizontal offset from monitor center in logical pixels (-120..=120)
    pub x_offset: i16,
    /// 0 = Auto Hardware VSync (native monitor Hz), 1 = 60 FPS cap, 2 = 120 FPS cap
    pub frame_rate_mode: u8,
    /// Automatically cap animations to 60 FPS while running on laptop battery
    pub battery_saver_60hz: bool,
    /// Automatically switch power mode to Efficiency when running on battery
    pub auto_eco_on_battery: bool,

    // --- Interaction & Gestures ---
    /// 0 = Hover, 1 = Click to Open
    /// 0 = In-notch Action Bar (default), 1 = In-notch Dark Glass Popover Card
    pub vault_menu_style: u8,
    pub open_trigger: u8,
    /// Hover delay before expanding: 0, 150, 300 ms
    pub hover_delay_ms: u16,
    /// Wheel scroll on collapsed notch: 0 = Master Volume, 1 = Next/Prev Track, 2 = Off
    pub compact_scroll_action: u8,

    // --- Privacy, HUD & Media ---
    pub streamer_mode: bool,
    pub gaming_mode: bool,
    pub dnd_mode: bool,
    pub privacy_dots: bool,
    pub hud_glow: bool,
    pub hud_lock_keys: bool,
    pub usb_popup_enabled: bool,
    pub debug_hud_enabled: bool,
    pub sneak_peek: bool,
    pub vinyl_art: bool,
    /// 0 = Slide, 1 = Fade, 2 = Pop, 3 = Typewriter, 4 = Off, 5 = Karaoke
    pub lyrics_anim_style: u8,
    /// Per-style animation speed percentage (30..=300 => 0.3x..=3.0x, default 100 = 1.0x)
    pub lyrics_anim_speeds: [u16; 6],

    // --- Console Quick Snippets ---
    pub console_snippets: Vec<ConsoleSnippet>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            monitor_index: 0,
            auto_hide_fullscreen: true,
            start_with_windows: is_autostart_enabled(),
            hud_enabled: true,
            frost_level: 65,
            border_glow: 70,
            ambient_glow: 75,
            pastel_border: true,
            tab_order: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            tab_enabled: [true; NUM_TABS],
            last_tab: 0,
            music_player: String::from("auto"),
            hotkey_mode: String::from("alt_space"),
            language: String::from("auto"),
            fast_animation: false,
            idle_eyes_secs: 15,
            eye_style: String::from("white"),
            eye_follow_mouse: true,
            eye_notif_react: true,

            accent_mode: String::from("album"),
            custom_accent: (56, 189, 248),
            saved_colors: vec![
                (10, 132, 255),  // macOS Blue
                (168, 85, 247),  // Purple
                (255, 55, 95),   // Pink
                (48, 209, 88),   // Green
                (255, 159, 10),  // Orange
                (56, 189, 248),  // Sky Cyan
            ],
            gradient_mode: String::from("off"),
            saved_gradients: Vec::new(),
            gradient_target: 0,
            gradient_animated: true,
            audio_reactive_border: true,

            notch_style: 0,
            follow_mouse_monitor: false,
            scale_pct: 100,
            x_offset: 0,
            frame_rate_mode: 0,
            battery_saver_60hz: true,
            auto_eco_on_battery: false,

            vault_menu_style: 0,
            open_trigger: 0,
            hover_delay_ms: 0,
            compact_scroll_action: 0,

            streamer_mode: false,
            gaming_mode: false,
            dnd_mode: false,
            privacy_dots: true,
            hud_glow: true,
            hud_lock_keys: true,
            usb_popup_enabled: true,
            debug_hud_enabled: false,
            sneak_peek: true,
            vinyl_art: false,
            lyrics_anim_style: 0,
            lyrics_anim_speeds: [100; 6],

            console_snippets: default_console_snippets(),
        }
    }
}

pub fn default_console_snippets() -> Vec<ConsoleSnippet> {
    vec![
        ConsoleSnippet {
            label: String::from("Açık Portlar"),
            engine: String::from("ps"),
            code: String::from(
                "Get-NetTCPConnection -State Listen | Select-Object -First 8 LocalPort,OwningProcess | Sort-Object LocalPort | Format-Table -AutoSize",
            ),
        },
        ConsoleSnippet {
            label: String::from("IP & Ağ"),
            engine: String::from("ps"),
            code: String::from(
                "Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -ne '127.0.0.1' } | Select-Object InterfaceAlias,IPAddress | Format-Table -AutoSize",
            ),
        },
        ConsoleSnippet {
            label: String::from("Ping 1.1.1.1"),
            engine: String::from("ps"),
            code: String::from(
                "Test-Connection 1.1.1.1 -Count 2 | Select-Object Address,ResponseTime | Format-Table -AutoSize",
            ),
        },
        ConsoleSnippet {
            label: String::from("DNS Temizle"),
            engine: String::from("ps"),
            code: String::from("ipconfig /flushdns"),
        },
        ConsoleSnippet {
            label: String::from("2^16 Hex"),
            engine: String::from("math"),
            code: String::from("2 ** 16"),
        },
    ]
}

impl AppConfig {
    pub fn active_lyrics_speed_pct(&self) -> u16 {
        self.lyrics_anim_speeds[(self.lyrics_anim_style as usize).min(5)].clamp(30, 300)
    }
    pub fn cycle_hotkey_mode(&mut self) {
        self.hotkey_mode = match self.hotkey_mode.as_str() {
            "alt_space" => "alt_shift_n",
            "alt_shift_n" => "ctrl_shift_d",
            "ctrl_shift_d" => "off",
            _ => "alt_space",
        }
        .to_string();
        self.save();
    }

    pub fn cycle_idle_eyes_secs(&mut self) {
        self.idle_eyes_secs = match self.idle_eyes_secs {
            15 => 30,
            30 => 60,
            60 => 0,
            _ => 15,
        };
        self.save();
    }

    pub fn cycle_language(&mut self) {
        self.language = match self.language.as_str() {
            "auto" => "en",
            "en" => "tr",
            _ => "auto",
        }
        .to_string();
        crate::i18n::set_language(&self.language);
        self.save();
    }

    pub fn language_display_name(&self) -> &'static str {
        match self.language.as_str() {
            "en" => "Lang: EN",
            "tr" => "Dil: TR",
            _ => crate::i18n::t("Dil: Oto", "Lang: Auto"),
        }
    }

    pub fn idle_eyes_display_name(&self) -> &'static str {
        match self.idle_eyes_secs {
            0 => crate::i18n::t("Kapalı", "Off"),
            30 => crate::i18n::t("30 sn", "30s"),
            60 => crate::i18n::t("1 dk", "1m"),
            _ => crate::i18n::t("15 sn", "15s"),
        }
    }

    pub fn hotkey_display_name(&self) -> &'static str {
        match self.hotkey_mode.as_str() {
            "alt_shift_n" => "Alt + Shift + N",
            "ctrl_shift_d" => "Ctrl + Shift + D",
            "off" => crate::i18n::t("Kapalı", "Off"),
            _ => "Alt + Space",
        }
    }

    pub fn cycle_music_player(&mut self) {
        self.music_player = match self.music_player.as_str() {
            "auto" => "spotify",
            "spotify" => "apple",
            "apple" => "ytmusic",
            "ytmusic" => "vlc",
            "vlc" => "windows",
            _ => "auto",
        }
        .to_string();
        self.save();
    }

    pub fn music_player_display_name(&self) -> &'static str {
        match self.music_player.as_str() {
            "spotify" => "Spotify",
            "apple" => "Apple Music",
            "ytmusic" => "YT Music",
            "vlc" => "VLC",
            "windows" => crate::i18n::t("Medya Oynatıcı", "Media Player"),
            _ => crate::i18n::t("Otomatik", "Auto"),
        }
    }

    pub fn hover_delay_display_name(&self) -> &'static str {
        match self.hover_delay_ms {
            150 => "150 ms",
            300 => "300 ms",
            _ => crate::i18n::t("Anında", "Instant"),
        }
    }

    pub fn cycle_hover_delay(&mut self) {
        self.hover_delay_ms = match self.hover_delay_ms {
            0 => 150,
            150 => 300,
            _ => 0,
        };
        self.save();
    }

    pub fn compact_scroll_display_name(&self) -> &'static str {
        match self.compact_scroll_action {
            1 => crate::i18n::t("Şarkı Atla", "Skip Track"),
            2 => crate::i18n::t("Kapalı", "Off"),
            _ => crate::i18n::t("Ses Ayarla", "Volume"),
        }
    }

    pub fn cycle_compact_scroll(&mut self) {
        self.compact_scroll_action = (self.compact_scroll_action + 1) % 3;
        self.save();
    }

    /// Resolves the button label & launch target for the empty Media tab based on user preference
    /// or auto-detection of installed desktop players.
    pub fn resolved_player_button_and_target(&self) -> (&'static str, &'static str) {
        let key = if self.music_player == "auto" {
            detect_installed_player()
        } else {
            self.music_player.as_str()
        };
        match key {
            "spotify" => (crate::i18n::t("Spotify'ı Aç", "Open Spotify"), "spotify:"),
            "apple" => (crate::i18n::t("Apple Music'i Aç", "Open Apple Music"), "applemusic:"),
            "ytmusic" => (
                crate::i18n::t("YouTube Music'i Aç", "Open YouTube Music"),
                "https://music.youtube.com",
            ),
            "vlc" => (crate::i18n::t("VLC'yi Aç", "Open VLC"), "vlc"),
            _ => (
                crate::i18n::t("Medya Oynatıcıyı Aç", "Open Media Player"),
                "mswindowsmusic:",
            ),
        }
    }

    pub fn launch_preferred_player(&self) {
        let (_, target) = self.resolved_player_button_and_target();
        let explorer = winutil::windows_exe("explorer.exe");
        if target == "vlc" {
            let vlc_paths = [
                r"C:\Program Files\VideoLAN\VLC\vlc.exe",
                r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
            ];
            for p in vlc_paths {
                if std::path::Path::new(p).exists() {
                    let _ = std::process::Command::new(p).spawn();
                    return;
                }
            }
            let _ = std::process::Command::new(&explorer)
                .arg("mswindowsmusic:")
                .spawn();
        } else {
            let _ = std::process::Command::new(&explorer)
                .arg(target)
                .spawn();
        }
    }

    /// Applies one of the 6 curated Liquid Glass appearance presets:
    /// 0 = Buzlu Cam, 1 = Koyu OLED, 2 = Şeffaf, 3 = Nord, 4 = Obsidian, 5 = Cyber
    pub fn apply_visual_preset(&mut self, preset: u8) {
        match preset {
            1 => {
                // Koyu OLED
                self.frost_level = 96;
                self.border_glow = 42;
                self.ambient_glow = 48;
                self.pastel_border = false;
                self.gradient_mode = String::from("off");
            }
            2 => {
                // Şeffaf Kristal
                self.frost_level = 24;
                self.border_glow = 90;
                self.ambient_glow = 90;
                self.pastel_border = true;
                self.gradient_mode = String::from("off");
            }
            3 => {
                // Nord
                self.frost_level = 72;
                self.border_glow = 78;
                self.ambient_glow = 70;
                self.pastel_border = true;
                self.accent_mode = String::from("custom");
                self.custom_accent = (136, 192, 208);
                self.gradient_mode = String::from("ocean");
                self.gradient_target = 0;
            }
            4 => {
                // Obsidian
                self.frost_level = 88;
                self.border_glow = 82;
                self.ambient_glow = 80;
                self.pastel_border = true;
                self.accent_mode = String::from("custom");
                self.custom_accent = (168, 85, 247);
                self.gradient_mode = String::from("aurora");
                self.gradient_target = 3;
            }
            5 => {
                // Cyber
                self.frost_level = 78;
                self.border_glow = 96;
                self.ambient_glow = 92;
                self.pastel_border = true;
                self.accent_mode = String::from("custom");
                self.custom_accent = (255, 55, 95);
                self.gradient_mode = String::from("cyber");
                self.gradient_target = 3;
                self.gradient_animated = true;
            }
            _ => {
                // Buzlu Cam (balanced default)
                self.frost_level = 65;
                self.border_glow = 70;
                self.ambient_glow = 75;
                self.pastel_border = true;
                self.accent_mode = String::from("album");
                self.gradient_mode = String::from("off");
            }
        }
        self.save();
    }

    pub fn active_visual_preset(&self) -> Option<u8> {
        if self.frost_level == 65
            && self.border_glow == 70
            && self.ambient_glow == 75
            && self.pastel_border
            && self.gradient_mode == "off"
        {
            Some(0)
        } else if self.frost_level == 96
            && self.border_glow == 42
            && self.ambient_glow == 48
            && !self.pastel_border
            && self.gradient_mode == "off"
        {
            Some(1)
        } else if self.frost_level == 24
            && self.border_glow == 90
            && self.ambient_glow == 90
            && self.pastel_border
            && self.gradient_mode == "off"
        {
            Some(2)
        } else if self.gradient_mode == "ocean" && self.custom_accent == (136, 192, 208) {
            Some(3)
        } else if self.gradient_mode == "aurora" && self.custom_accent == (168, 85, 247) {
            Some(4)
        } else if self.gradient_mode == "cyber" && self.custom_accent == (255, 55, 95) {
            Some(5)
        } else {
            None
        }
    }

    /// Returns normalized `(r1,g1,b1), (r2,g2,b2)` in `0.0..=1.0` if a gradient is active.
    pub fn active_gradient_colors(&self) -> Option<((f32, f32, f32), (f32, f32, f32))> {
        let g = match self.gradient_mode.as_str() {
            "off" | "" => return None,
            "aurora" => CustomGradient {
                r1: 56,
                g1: 189,
                b1: 248,
                r2: 168,
                g2: 85,
                b2: 247,
            },
            "sunset" => CustomGradient {
                r1: 255,
                g1: 159,
                b1: 10,
                r2: 255,
                g2: 55,
                b2: 95,
            },
            "ocean" => CustomGradient {
                r1: 14,
                g1: 116,
                b1: 244,
                r2: 45,
                g2: 212,
                b2: 191,
            },
            "cyber" => CustomGradient {
                r1: 255,
                g1: 45,
                b1: 133,
                r2: 0,
                g2: 210,
                b2: 255,
            },
            "emerald" => CustomGradient {
                r1: 16,
                g1: 185,
                b1: 129,
                r2: 250,
                g2: 204,
                b2: 21,
            },
            other => {
                if let Some(idx_s) = other.strip_prefix("custom_") {
                    if let Ok(idx) = idx_s.parse::<usize>() {
                        if let Some(&cg) = self.saved_gradients.get(idx) {
                            cg
                        } else {
                            return None;
                        }
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            }
        };
        Some((
            (
                g.r1 as f32 / 255.0,
                g.g1 as f32 / 255.0,
                g.b1 as f32 / 255.0,
            ),
            (
                g.r2 as f32 / 255.0,
                g.g2 as f32 / 255.0,
                g.b2 as f32 / 255.0,
            ),
        ))
    }

    pub fn add_saved_color(&mut self, rgb: (u8, u8, u8)) {
        if !self.saved_colors.contains(&rgb) {
            if self.saved_colors.len() >= 8 {
                self.saved_colors.remove(0);
            }
            self.saved_colors.push(rgb);
        }
        self.custom_accent = rgb;
        self.accent_mode = String::from("custom");
        self.save();
    }

    pub fn add_saved_gradient(&mut self, grad: CustomGradient) {
        if self.saved_gradients.len() >= 6 {
            self.saved_gradients.remove(0);
        }
        self.saved_gradients.push(grad);
        let idx = self.saved_gradients.len() - 1;
        self.gradient_mode = format!("custom_{idx}");
        self.save();
    }

    pub fn reset_visuals(&mut self) {
        self.apply_visual_preset(0);
        self.gradient_target = 0;
        self.gradient_animated = true;
        self.audio_reactive_border = true;
        self.save();
    }

    pub fn reset_all(&mut self) {
        let keep_autostart = self.start_with_windows;
        *self = Self::default();
        self.start_with_windows = keep_autostart;
        self.save();
    }

    pub fn export_backup_to_desktop(&self) -> Option<PathBuf> {
        self.save();
        let src = Self::config_path();
        let desktop = resolve_desktop_dir();
        let _ = fs::create_dir_all(&desktop);
        let dst = desktop.join("AirNotch_Ayarlar_Yedek.json");
        fs::copy(&src, &dst).ok()?;
        Some(dst)
    }

    pub fn import_backup_from_desktop(&mut self) -> bool {
        let Some(user) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
            return false;
        };
        let candidates = [
            user.join("OneDrive")
                .join("Masaüstü")
                .join("AirNotch_Ayarlar_Yedek.json"),
            user.join("OneDrive")
                .join("Desktop")
                .join("AirNotch_Ayarlar_Yedek.json"),
            user.join("Desktop")
                .join("AirNotch_Ayarlar_Yedek.json"),
            user.join("Masaüstü")
                .join("AirNotch_Ayarlar_Yedek.json"),
        ];
        for p in candidates {
            if let Some(content) = read_bounded_text(&p, MAX_CONFIG_FILE_BYTES) {
                parse_json_config(&content, self);
                self.save();
                return true;
            }
        }
        false
    }

    pub fn base_dir() -> PathBuf {
        app_data_dir()
    }

    pub fn config_path() -> PathBuf {
        Self::base_dir().join("settings.json")
    }

    fn legacy_config_path() -> PathBuf {
        Self::base_dir().join("settings.txt")
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let json_path = Self::config_path();
        if let Some(content) = read_bounded_text(&json_path, MAX_CONFIG_FILE_BYTES) {
            parse_json_config(&content, &mut cfg);
        } else if let Some(legacy) = read_bounded_text(&Self::legacy_config_path(), MAX_CONFIG_FILE_BYTES) {
            parse_legacy_txt(&legacy, &mut cfg);
            cfg.save();
        } else {
            cfg.save();
        }
        cfg.start_with_windows = is_autostart_enabled();
        crate::i18n::set_language(&cfg.language);
        cfg
    }

    /// Writes `settings.json` atomically via temp file + NTFS `MoveFileExW` replace.
    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let order_parts: Vec<String> = self.tab_order.iter().map(|v| v.to_string()).collect();
        let order_json = format!("[{}]", order_parts.join(", "));

        let enabled_parts: Vec<String> = self.tab_enabled.iter().map(|v| v.to_string()).collect();
        let enabled_json = format!("[{}]", enabled_parts.join(", "));

        let colors_parts: Vec<String> = self
            .saved_colors
            .iter()
            .map(|&(r, g, b)| format!("\"{}\"", format_hex_rgb((r, g, b))))
            .collect();
        let colors_json = format!("[{}]", colors_parts.join(", "));

        let grads_parts: Vec<String> = self
            .saved_gradients
            .iter()
            .map(|g| {
                format!(
                    "\"{}:{}\"",
                    format_hex_rgb((g.r1, g.g1, g.b1)),
                    format_hex_rgb((g.r2, g.g2, g.b2))
                )
            })
            .collect();
        let grads_json = format!("[{}]", grads_parts.join(", "));

        let snip_parts: Vec<String> = self
            .console_snippets
            .iter()
            .map(|s| {
                format!(
                    "\"{}|{}|{}\"",
                    escape_pipe_and_json(&s.label),
                    escape_pipe_and_json(&s.engine),
                    escape_pipe_and_json(&s.code)
                )
            })
            .collect();
        let snips_json = format!("[{}]", snip_parts.join(", "));

        let custom_hex = format_hex_rgb(self.custom_accent);

        let body = format!(
            "{{\n  \"version\": 3,\n  \"appearance\": {{\n    \"frost_level\": {},\n    \"border_glow\": {},\n    \"ambient_glow\": {},\n    \"pastel_border\": {},\n    \"fast_animation\": {},\n    \"eye_style\": \"{}\",\n    \"eye_follow_mouse\": {},\n    \"eye_notif_react\": {},\n    \"accent_mode\": \"{}\",\n    \"custom_accent\": \"{}\",\n    \"saved_colors\": {},\n    \"gradient_mode\": \"{}\",\n    \"saved_gradients\": {},\n    \"gradient_target\": {},\n    \"gradient_animated\": {},\n    \"audio_reactive_border\": {}\n  }},\n  \"display\": {{\n    \"monitor_index\": {},\n    \"notch_style\": {},\n    \"follow_mouse_monitor\": {},\n    \"scale_pct\": {},\n    \"x_offset\": {},\n    \"frame_rate_mode\": {},\n    \"battery_saver_60hz\": {},\n    \"auto_eco_on_battery\": {}\n  }},\n  \"tabs\": {{\n    \"order\": {},\n    \"enabled\": {},\n    \"last_tab\": {}\n  }},\n  \"behavior\": {{\n    \"auto_hide_fullscreen\": {},\n    \"hud_enabled\": {},\n    \"open_trigger\": {},\n    \"vault_menu_style\": {},\n    \"hover_delay_ms\": {},\n    \"compact_scroll_action\": {},\n    \"music_player\": \"{}\",\n    \"idle_eyes_secs\": {},\n    \"sneak_peek\": {},\n    \"vinyl_art\": {},\n    \"lyrics_anim_style\": {},\n    \"lyrics_anim_speeds\": {}\n  }},\n  \"privacy\": {{\n    \"streamer_mode\": {},\n    \"gaming_mode\": {},\n    \"dnd_mode\": {},\n    \"privacy_dots\": {},\n    \"hud_glow\": {},\n    \"hud_lock_keys\": {},\n    \"usb_popup_enabled\": {},\n    \"debug_hud_enabled\": {}\n  }},\n  \"system\": {{\n    \"hotkey_mode\": \"{}\",\n    \"language\": \"{}\",\n    \"console_snippets\": {}\n  }}\n}}\n",
            self.frost_level,
            self.border_glow,
            self.ambient_glow,
            self.pastel_border,
            self.fast_animation,
            json_escape_str(&self.eye_style),
            self.eye_follow_mouse,
            self.eye_notif_react,
            json_escape_str(&self.accent_mode),
            custom_hex,
            colors_json,
            json_escape_str(&self.gradient_mode),
            grads_json,
            self.gradient_target,
            self.gradient_animated,
            self.audio_reactive_border,
            self.monitor_index,
            self.notch_style,
            self.follow_mouse_monitor,
            self.scale_pct,
            self.x_offset,
            self.frame_rate_mode,
            self.battery_saver_60hz,
            self.auto_eco_on_battery,
            order_json,
            enabled_json,
            self.last_tab,
            self.auto_hide_fullscreen,
            self.hud_enabled,
            self.open_trigger,
            self.vault_menu_style,
            self.hover_delay_ms,
            self.compact_scroll_action,
            json_escape_str(&self.music_player),
            self.idle_eyes_secs,
            self.sneak_peek,
            self.vinyl_art,
            self.lyrics_anim_style,
            format!(
                "[{},{},{},{},{},{}]",
                self.lyrics_anim_speeds[0],
                self.lyrics_anim_speeds[1],
                self.lyrics_anim_speeds[2],
                self.lyrics_anim_speeds[3],
                self.lyrics_anim_speeds[4],
                self.lyrics_anim_speeds[5]
            ),
            self.streamer_mode,
            self.gaming_mode,
            self.dnd_mode,
            self.privacy_dots,
            self.hud_glow,
            self.hud_lock_keys,
            self.usb_popup_enabled,
            self.debug_hud_enabled,
            json_escape_str(&self.hotkey_mode),
            json_escape_str(&self.language),
            snips_json,
        );

        let tmp_path = path.with_extension("json.tmp");
        if fs::write(&tmp_path, &body).is_ok() {
            let src = HSTRING::from(tmp_path.as_os_str());
            let dst = HSTRING::from(path.as_os_str());
            let replaced = unsafe {
                MoveFileExW(
                    &src,
                    &dst,
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
                .is_ok()
            };
            if !replaced {
                let _ = fs::write(&path, &body);
                let _ = fs::remove_file(&tmp_path);
            }
        } else {
            let _ = fs::write(&path, &body);
        }
    }
}

pub fn format_hex_rgb((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some((r, g, b))
    } else if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some((r, g, b))
    } else {
        None
    }
}

/// Converts Hue `[0..360)`, Saturation `[0..1]`, Lightness `[0..1]` into `(R, G, B)`.
pub fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Reads Windows 11 system accent color from `HKCU\Software\Microsoft\Windows\DWM\AccentColor` (ABGR DWORD).
pub fn windows_system_accent_rgb() -> (u8, u8, u8) {
    unsafe {
        let mut val: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            DWM_KEY,
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut _ as *mut _),
            Some(&mut sz),
        );
        if status == ERROR_SUCCESS {
            let r = (val & 0xFF) as u8;
            let g = ((val >> 8) & 0xFF) as u8;
            let b = ((val >> 16) & 0xFF) as u8;
            if r != 0 || g != 0 || b != 0 {
                return (r, g, b);
            }
        }
    }
    (10, 132, 255)
}

fn escape_pipe_and_json(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "'")
        .replace('|', "¦")
        .replace('\n', " ")
        .replace('\r', "")
}

fn unescape_pipe_and_json(s: &str) -> String {
    s.replace("¦", "|").replace("\\\\", "\\")
}

fn json_find_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    if let Some(after_quote) = val.strip_prefix('"') {
        let bytes = after_quote.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                return Some(&after_quote[..i]);
            }
            i += 1;
        }
        None
    } else if let Some(after_bracket) = val.strip_prefix('[') {
        // String-aware array scan so `]` inside quoted strings never truncates the array!
        let bytes = after_bracket.as_bytes();
        let mut i = 0usize;
        let mut in_str = false;
        let mut depth = 1usize;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
                i += 1;
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&after_bracket[..i]);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    } else {
        let end = val
            .find(|c: char| matches!(c, ',' | '}' | '\n' | '\r'))
            .unwrap_or(val.len());
        Some(val[..end].trim())
    }
}

fn parse_quoted_array(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'"' {
                    out.push(raw[start..j].to_string());
                    i = j + 1;
                    break;
                }
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn apply_tab_order(raw: &str, cfg: &mut AppConfig) {
    let mut nums: Vec<u8> = raw
        .split(',')
        .filter_map(|s| s.trim().parse::<u8>().ok())
        .collect();
    for next_id in 5u8..(NUM_TABS as u8) {
        if nums.len() == next_id as usize && !nums.contains(&next_id) {
            nums.push(next_id);
        }
    }
    if nums.len() == NUM_TABS {
        let mut seen = [false; NUM_TABS];
        let mut ok = true;
        for &n in &nums {
            if (n as usize) >= NUM_TABS || seen[n as usize] {
                ok = false;
                break;
            }
            seen[n as usize] = true;
        }
        if ok {
            cfg.tab_order.copy_from_slice(&nums);
        }
    }
}

fn apply_tab_enabled(raw: &str, cfg: &mut AppConfig) {
    let mut flags: Vec<bool> = raw
        .split(',')
        .filter_map(|s| s.trim().parse::<bool>().ok())
        .collect();
    while flags.len() >= 5 && flags.len() < NUM_TABS {
        flags.push(true);
    }
    if flags.len() == NUM_TABS && flags.iter().any(|&b| b) {
        cfg.tab_enabled.copy_from_slice(&flags);
    }
}

fn parse_json_config(content: &str, cfg: &mut AppConfig) {
    if let Some(v) = json_find_raw(content, "monitor_index").and_then(|s| s.parse().ok()) {
        cfg.monitor_index = v;
    }
    if let Some(v) = json_find_raw(content, "auto_hide_fullscreen").and_then(|s| s.parse().ok()) {
        cfg.auto_hide_fullscreen = v;
    }
    if let Some(v) = json_find_raw(content, "hud_enabled").and_then(|s| s.parse().ok()) {
        cfg.hud_enabled = v;
    }
    if let Some(v) = json_find_raw(content, "frost_level").and_then(|s| s.parse::<u8>().ok()) {
        cfg.frost_level = v.min(100);
    }
    if let Some(v) = json_find_raw(content, "border_glow").and_then(|s| s.parse::<u8>().ok()) {
        cfg.border_glow = v.min(100);
    }
    if let Some(v) = json_find_raw(content, "ambient_glow").and_then(|s| s.parse::<u8>().ok()) {
        cfg.ambient_glow = v.min(100);
    }
    if let Some(v) = json_find_raw(content, "pastel_border").and_then(|s| s.parse().ok()) {
        cfg.pastel_border = v;
    }
    if let Some(v) = json_find_raw(content, "fast_animation").and_then(|s| s.parse().ok()) {
        cfg.fast_animation = v;
    }
    if let Some(raw) = json_find_raw(content, "order") {
        apply_tab_order(raw, cfg);
    }
    if let Some(raw) = json_find_raw(content, "enabled") {
        apply_tab_enabled(raw, cfg);
    }
    if let Some(v) = json_find_raw(content, "last_tab").and_then(|s| s.parse::<u8>().ok()) {
        if (v as usize) < NUM_TABS {
            cfg.last_tab = v;
        }
    }
    if let Some(val) = json_find_raw(content, "music_player") {
        if matches!(
            val,
            "auto" | "spotify" | "apple" | "ytmusic" | "vlc" | "windows"
        ) {
            cfg.music_player = val.to_string();
        }
    }
    if let Some(val) = json_find_raw(content, "hotkey_mode") {
        if matches!(val, "alt_space" | "alt_shift_n" | "ctrl_shift_d" | "off") {
            cfg.hotkey_mode = val.to_string();
        }
    }
    if let Some(val) = json_find_raw(content, "language") {
        if matches!(val, "auto" | "en" | "tr") {
            cfg.language = val.to_string();
        }
    }
    if let Some(v) = json_find_raw(content, "idle_eyes_secs").and_then(|s| s.parse::<u16>().ok()) {
        if matches!(v, 0 | 15 | 30 | 60) {
            cfg.idle_eyes_secs = v;
        }
    }
    if let Some(val) = json_find_raw(content, "eye_style") {
        if matches!(
            val,
            "white" | "ice" | "neon" | "amber" | "purple" | "pink" | "accent"
        ) {
            cfg.eye_style = val.to_string();
        }
    }
    if let Some(v) = json_find_raw(content, "eye_follow_mouse").and_then(|s| s.parse().ok()) {
        cfg.eye_follow_mouse = v;
    }
    if let Some(v) = json_find_raw(content, "eye_notif_react").and_then(|s| s.parse().ok()) {
        cfg.eye_notif_react = v;
    }
    if let Some(val) = json_find_raw(content, "accent_mode") {
        if matches!(val, "album" | "wallpaper" | "windows" | "custom") {
            cfg.accent_mode = val.to_string();
        }
    }
    if let Some(val) = json_find_raw(content, "custom_accent").and_then(parse_hex_rgb) {
        cfg.custom_accent = val;
    }
    if let Some(raw) = json_find_raw(content, "saved_colors") {
        let parsed: Vec<(u8, u8, u8)> = parse_quoted_array(raw)
            .into_iter()
            .filter_map(|s| parse_hex_rgb(&s))
            .take(MAX_SAVED_COLORS)
            .collect();
        if !parsed.is_empty() {
            cfg.saved_colors = parsed;
        }
    }
    if let Some(val) = json_find_raw(content, "gradient_mode") {
        if is_valid_gradient_mode(val) {
            cfg.gradient_mode = val.to_string();
        }
    }
    if let Some(raw) = json_find_raw(content, "saved_gradients") {
        let mut grads = Vec::new();
        for item in parse_quoted_array(raw).into_iter().take(MAX_SAVED_GRADIENTS) {
            if let Some((a, b)) = item.split_once(':') {
                if let (Some((r1, g1, b1)), Some((r2, g2, b2))) =
                    (parse_hex_rgb(a), parse_hex_rgb(b))
                {
                    grads.push(CustomGradient {
                        r1,
                        g1,
                        b1,
                        r2,
                        g2,
                        b2,
                    });
                }
            }
        }
        cfg.saved_gradients = grads;
    }
    if let Some(v) = json_find_raw(content, "gradient_target").and_then(|s| s.parse::<u8>().ok()) {
        cfg.gradient_target = v.min(3);
    }
    if let Some(v) = json_find_raw(content, "gradient_animated").and_then(|s| s.parse().ok()) {
        cfg.gradient_animated = v;
    }
    if let Some(v) = json_find_raw(content, "audio_reactive_border").and_then(|s| s.parse().ok()) {
        cfg.audio_reactive_border = v;
    }
    if let Some(v) = json_find_raw(content, "notch_style").and_then(|s| s.parse::<u8>().ok()) {
        cfg.notch_style = v.min(1);
    }
    if let Some(v) = json_find_raw(content, "follow_mouse_monitor").and_then(|s| s.parse().ok()) {
        cfg.follow_mouse_monitor = v;
    }
    if let Some(v) = json_find_raw(content, "scale_pct").and_then(|s| s.parse::<u8>().ok()) {
        if matches!(v, 90 | 100 | 110) {
            cfg.scale_pct = v;
        }
    }
    if let Some(v) = json_find_raw(content, "x_offset").and_then(|s| s.parse::<i16>().ok()) {
        cfg.x_offset = v.clamp(-100, 100);
    }
    if let Some(v) = json_find_raw(content, "frame_rate_mode").and_then(|s| s.parse::<u8>().ok()) {
        cfg.frame_rate_mode = v.min(2);
    }
    if let Some(v) = json_find_raw(content, "battery_saver_60hz").and_then(|s| s.parse().ok()) {
        cfg.battery_saver_60hz = v;
    }
    if let Some(v) = json_find_raw(content, "auto_eco_on_battery").and_then(|s| s.parse().ok()) {
        cfg.auto_eco_on_battery = v;
    }
    if let Some(v) = json_find_raw(content, "open_trigger").and_then(|s| s.parse::<u8>().ok()) {
        cfg.open_trigger = v.min(1);
    }
    if let Some(v) = json_find_raw(content, "vault_menu_style").and_then(|s| s.parse::<u8>().ok()) {
        cfg.vault_menu_style = v.min(1);
    }
    if let Some(v) = json_find_raw(content, "hover_delay_ms").and_then(|s| s.parse::<u16>().ok()) {
        if matches!(v, 0 | 150 | 300) {
            cfg.hover_delay_ms = v;
        }
    }
    if let Some(v) =
        json_find_raw(content, "compact_scroll_action").and_then(|s| s.parse::<u8>().ok())
    {
        cfg.compact_scroll_action = v.min(2);
    }
    if let Some(v) = json_find_raw(content, "streamer_mode").and_then(|s| s.parse().ok()) {
        cfg.streamer_mode = v;
    }
    if let Some(v) = json_find_raw(content, "gaming_mode").and_then(|s| s.parse().ok()) {
        cfg.gaming_mode = v;
    }
    if let Some(v) = json_find_raw(content, "dnd_mode").and_then(|s| s.parse().ok()) {
        cfg.dnd_mode = v;
    }
    if let Some(v) = json_find_raw(content, "privacy_dots").and_then(|s| s.parse().ok()) {
        cfg.privacy_dots = v;
    }
    if let Some(v) = json_find_raw(content, "hud_glow").and_then(|s| s.parse().ok()) {
        cfg.hud_glow = v;
    }
    if let Some(v) = json_find_raw(content, "hud_lock_keys").and_then(|s| s.parse().ok()) {
        cfg.hud_lock_keys = v;
    }
    if let Some(v) = json_find_raw(content, "usb_popup_enabled").and_then(|s| s.parse().ok()) {
        cfg.usb_popup_enabled = v;
    }
    if let Some(v) = json_find_raw(content, "debug_hud_enabled").and_then(|s| s.parse().ok()) {
        cfg.debug_hud_enabled = v;
    }
    if let Some(v) = json_find_raw(content, "sneak_peek").and_then(|s| s.parse().ok()) {
        cfg.sneak_peek = v;
    }
    if let Some(v) = json_find_raw(content, "vinyl_art").and_then(|s| s.parse().ok()) {
        cfg.vinyl_art = v;
    }
    if let Some(v) = json_find_raw(content, "lyrics_anim_style").and_then(|s| s.parse::<u8>().ok()) {
        cfg.lyrics_anim_style = v.min(5);
    }
    if let Some(raw) = json_find_raw(content, "lyrics_anim_speeds") {
        let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
        for (i, part) in inner.split(',').enumerate() {
            if i >= 6 {
                break;
            }
            if let Ok(v) = part.trim().parse::<u16>() {
                cfg.lyrics_anim_speeds[i] = v.clamp(30, 300);
            }
        }
    }
    if let Some(raw) = json_find_raw(content, "console_snippets") {
        let mut snips = Vec::new();
        for item in parse_quoted_array(raw) {
            if snips.len() >= MAX_CONSOLE_SNIPPETS {
                break;
            }
            let mut parts = item.splitn(3, '|');
            if let (Some(l), Some(e), Some(c)) = (parts.next(), parts.next(), parts.next()) {
                let eng = unescape_pipe_and_json(e).trim().to_ascii_lowercase();
                if !matches!(eng.as_str(), "math" | "ps" | "py" | "js") {
                    continue;
                }
                let label: String = winutil::strip_ansi_and_controls(&unescape_pipe_and_json(l), false)
                    .trim()
                    .chars()
                    .take(MAX_SNIPPET_LABEL_CHARS)
                    .collect();
                let code: String = winutil::strip_ansi_and_controls(&unescape_pipe_and_json(c), false)
                    .trim()
                    .chars()
                    .take(MAX_SNIPPET_CODE_CHARS)
                    .collect();
                if label.is_empty() || code.is_empty() {
                    continue;
                }
                snips.push(ConsoleSnippet {
                    label,
                    engine: eng,
                    code,
                });
            }
        }
        if !snips.is_empty() {
            cfg.console_snippets = snips;
        }
    }
}

fn parse_legacy_txt(content: &str, cfg: &mut AppConfig) {
    for line in content.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "monitor_index" => {
                if let Ok(idx) = v.trim().parse::<usize>() {
                    cfg.monitor_index = idx;
                }
            }
            "auto_hide_fullscreen" => {
                if let Ok(flag) = v.trim().parse::<bool>() {
                    cfg.auto_hide_fullscreen = flag;
                }
            }
            "hud_enabled" => {
                if let Ok(flag) = v.trim().parse::<bool>() {
                    cfg.hud_enabled = flag;
                }
            }
            "frost_level" => {
                if let Ok(val) = v.trim().parse::<u8>() {
                    cfg.frost_level = val.min(100);
                }
            }
            "border_glow" => {
                if let Ok(val) = v.trim().parse::<u8>() {
                    cfg.border_glow = val.min(100);
                }
            }
            "ambient_glow" => {
                if let Ok(val) = v.trim().parse::<u8>() {
                    cfg.ambient_glow = val.min(100);
                }
            }
            "pastel_border" => {
                if let Ok(flag) = v.trim().parse::<bool>() {
                    cfg.pastel_border = flag;
                }
            }
            "tab_order" => apply_tab_order(v, cfg),
            "tab_enabled" => apply_tab_enabled(v, cfg),
            "last_tab" => {
                if let Ok(val) = v.trim().parse::<u8>() {
                    if (val as usize) < NUM_TABS {
                        cfg.last_tab = val;
                    }
                }
            }
            "music_player" => {
                let val = v.trim();
                if matches!(
                    val,
                    "auto" | "spotify" | "apple" | "ytmusic" | "vlc" | "windows"
                ) {
                    cfg.music_player = val.to_string();
                }
            }
            "hotkey_mode" => {
                let val = v.trim();
                if matches!(val, "alt_space" | "alt_shift_n" | "ctrl_shift_d" | "off") {
                    cfg.hotkey_mode = val.to_string();
                }
            }
            "fast_animation" => {
                if let Ok(flag) = v.trim().parse::<bool>() {
                    cfg.fast_animation = flag;
                }
            }
            _ => {}
        }
    }
}

fn detect_installed_player() -> &'static str {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if PathBuf::from(&appdata)
            .join("Spotify")
            .join("Spotify.exe")
            .exists()
        {
            return "spotify";
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let apps = PathBuf::from(&local).join("Microsoft").join("WindowsApps");
        if apps.join("Spotify.exe").exists() {
            return "spotify";
        }
    }
    if std::path::Path::new(r"C:\Program Files\VideoLAN\VLC\vlc.exe").exists()
        || std::path::Path::new(r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe").exists()
    {
        return "vlc";
    }
    "windows"
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut size = 0u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            APP_VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        );
        status == ERROR_SUCCESS
    }
}

pub fn set_autostart(enabled: bool) {
    unsafe {
        if enabled {
            let mut buf = [0u16; 4096];
            let len = GetModuleFileNameW(None, &mut buf) as usize;
            if len == 0 || len >= buf.len() {
                return;
            }
            let exe = String::from_utf16_lossy(&buf[..len]);
            if exe.contains('"') || exe.contains('\0') {
                return;
            }
            let quoted = HSTRING::from(format!("\"{exe}\""));
            let bytes: &[u8] = std::slice::from_raw_parts(
                quoted.as_ptr() as *const u8,
                (quoted.len() + 1) * 2,
            );
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                APP_VALUE,
                REG_SZ.0,
                Some(bytes.as_ptr() as *const _),
                bytes.len() as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, APP_VALUE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_config_preserves_alt_shift_n_and_rejects_bad_gradient_mode() {
        let mut cfg = AppConfig::default();
        let json = r#"{
            "appearance": { "gradient_mode": "evil\",\"injected\":true" },
            "system": { "hotkey_mode": "alt_shift_n" }
        }"#;
        parse_json_config(json, &mut cfg);
        assert_eq!(cfg.hotkey_mode, "alt_shift_n");
        assert_eq!(cfg.gradient_mode, "off");

        let valid_json = r#"{"appearance":{"gradient_mode":"custom_3"}}"#;
        parse_json_config(valid_json, &mut cfg);
        assert_eq!(cfg.gradient_mode, "custom_3");
    }

    #[test]
    fn json_find_raw_handles_brackets_inside_quoted_snippets_and_caps_count() {
        let mut items = Vec::new();
        items.push("\"Bracket|py|[x*x for x in range(8)]\"".to_string());
        items.push("\"BadEng|cmd|calc\"".to_string());
        for i in 0..12 {
            items.push(format!("\"S{i}|math|1+{i}\""));
        }
        let json = format!(r#"{{"console_snippets": [{}]}}"#, items.join(", "));
        let mut cfg = AppConfig::default();
        parse_json_config(&json, &mut cfg);
        assert_eq!(cfg.console_snippets.len(), MAX_CONSOLE_SNIPPETS);
        assert_eq!(cfg.console_snippets[0].code, "[x*x for x in range(8)]");
        assert!(cfg.console_snippets.iter().all(|s| s.engine != "cmd"));
    }
}
