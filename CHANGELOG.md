# Changelog

All notable changes to **AirNotch** are documented in this file.

## [v1.8.0] - 2026-12-13
### Added
- **Native Apple AirPods & Beats BLE Battery Decoder (`src/airpods.rs`):** Zero-dependency passive WinRT `BluetoothLEAdvertisementWatcher` that decodes Apple Continuity Proximity Pairing (`CompanyId = 0x004C`, Type `0x07`) packets for AirPods (1/2/3/4), AirPods Pro (1/2/USB-C), AirPods Max, and Beats headphones/earbuds—displaying live **Left (`L %`), Right (`R %`), Charging Case (`Kutu % / Case %`)**, and charging bolt (`⚡`) telemetry right inside the animated AirPods pop-up card as well as the Audio & System tabs.

## [v1.7.0] - 2026-12-13
### Added
- **Full Peripheral Silhouette Suite (`src/icons.rs`, `src/hud.rs`, `src/renderer.rs`):** Added dedicated crisp vector silhouettes for **Wireless Mice** (e.g. Fevell Z1, Logitech MX/G Pro, Razer), **Keyboards** (Keychron, MX Keys, RK), **Gamepads** (Xbox, DualSense, DualShock, 8BitDo), **Smartphones**, **Tablets**, and **Smartwatches** alongside Earbuds, Over-Ear Headphones, and Speakers in the animated Bluetooth pop-up card.
- **System Tab Live Bluetooth Battery Strip:** Connected Bluetooth devices reporting battery (such as wireless earbuds + wireless mouse simultaneously) now appear as color-coded miniature battery pills (with device-specific icons) right inside the **System** tab footer.
- **Automated Full Release Notes on GitHub Releases (`.github/workflows/release.yml`):** Every new GitHub Release now automatically extracts and publishes its full structured `CHANGELOG.md` Added / Improved / Fixed notes plus verified `SHA-256` hash.

## [v1.6.1] - 2026-12-13
### Fixed
- **Instant Bluetooth Headphone Pop-up Card Trigger:** Fixed Windows 11 Bluetooth audio connect detection so switching audio output to any Bluetooth earbuds/headphones (`Ses cihazı değişti`) immediately launches the large animated AirPods/Galaxy Buds pop-up card (with live `cfgmgr32.dll` PnP battery + switched volume % and volume-HUD stomp protection), instead of waiting for WinRT AEP polling or showing the plain `AudioDevice` strip.

## [v1.6.0] - 2026-12-13
### Added
- **Large Animated AirPods / Galaxy Buds Pop-up Card (`336 × 108`):** When a Bluetooth headset/earbuds connects, the notch smoothly expands into an animated connection card featuring a gently levitating hardware silhouette (TWS Earbuds with `L / R` badges, Over-Ear Headphones, or Speaker) inside a breathing spotlight halo, a live connected **Volume %** mini-bar (amber warning above 80%), and a large 44 px circular **Battery Ring** (`%70` / `70%`).
- **Automatic Bluetooth Low-Battery Alert (`≤ 20%`):** Automatically pops a coral-red low-battery card once per session when your connected Bluetooth earbuds or headset drops to 20% or below.

## [v1.5.1] - 2026-12-13
### Improved
- **Device-Specific Bluetooth Silhouette, Connect Volume & Audio Tab Name+Battery:**
  - Added crisp vector **TWS Earbuds** (`draw_earbuds_icon`), **Over-Ear Headphones**, and **Speaker** silhouettes automatically matched to your Bluetooth device (e.g., TECNO Sonic, AirPods, Galaxy Buds, Sony WH/WF, JBL).
  - The Bluetooth connect HUD now displays the **connected output volume (`Ses %XX` / `Vol XX%`)** with an amber safety highlight above 80% alongside the live circular battery ring (with an automatic 1.1s follow-up refresh once Windows finishes switching the audio endpoint & reading HFP battery).
  - The **Audio** tab now displays the matching headphone's silhouette and live battery percentage (`%80` / `80%`) directly alongside its name in both the output bar and multi-device picker.

## [v1.5.0] - 2026-12-13
### Added
- **AirPods-Style Bluetooth Connect/Disconnect HUD & Live Battery Ring (`src/hud.rs`, `src/renderer.rs`):** Added native dynamic `cfgmgr32.dll` PnP battery reading (`DEVPKEY_Bluetooth_Battery`) matched by MAC address & friendly name so Windows Bluetooth headphones, speakers, mice, and controllers display a real-time circular battery ring HUD on connect, a clean bilingual disconnect HUD, and a persistent **`BT XX%`** battery badge inside the **Audio** tab.

## [v1.4.1] - 2026-12-13
### Fixed
- **Scrollable Settings Sidebar:** Added a clipped scrollable viewport, sleek 3px vertical scrollbar thumb, mouse-wheel scrolling, and a clickable `▼ / ▲` scroll bar to the Settings left sidebar so category tabs (`Sekmeler`) never overlap with the `v1.4.x` update pill at the bottom.

## [v1.4.0] - 2026-12-13
### Added
- **1-Click SHA-256 Verified Self-Updater (`src/updater.rs`):** AirNotch can now download the latest `airnotch-windows-x64.exe` and `SHA256SUMS.txt` directly from GitHub Releases over native `WinHttp`, verify the binary with a built-in pure-Rust FIPS 180-4 SHA-256 check, safely swap the running executable (`.old` cleanup on next boot), and automatically restart into the new version without opening a browser.
- **Visible Update Notifications & Manual Check:** Added a glowing emerald notification dot (`●`) on the Settings gear icon, an automatic startup HUD toast when a newer version is detected, and a permanent **Version / 1-Click Update (`↑ Güncelle / ↑ Update`)** pill in the Settings sidebar (with manual refresh).

## [v1.3.1] - 2026-12-13
### Improved
- **Native Direct2D In-Notch Vault Right-Click Menus:** Replaced the classic white Win32 popup menu with two theme-matched, zero-focus-loss Direct2D in-notch menu styles selectable in **Settings → General (`Kasa Sağ Tık Menüsü / Vault Right-Click Menu`)**:
  - **Action Bar (`Aksiyon Şeridi`):** Highlights the selected icon and transforms the Vault footer into frosted glass action pills (`Admin / Folder / Remove / ×`).
  - **Glass Card (`Koyu Cam Kart`):** Renders a dark frosted floating popover card clamped neatly inside the notch bounds with hover highlights and coral-red remove action.

## [v1.3.0] - 2026-12-13
### Added
- **App Vault Right-Click Menu, Folders & Web Links:** Right-click any App Vault item for context actions (*Run as Administrator*, *Open File Location*, *Copy URL*, *Remove*); drop folders directly onto the Vault, or click **`+ URL`** to pin any website (auto-detects URLs in clipboard or opens an inline input bar with vector globe badge).
- **Clipboard Instant Search & Auto-Paste:** Added a live search bar inside the Clipboard tab to filter copied text & `#HEX` entries in real time; clicking any entry copies it and automatically restores focus & pastes (`Ctrl+V`) into your previous active window.
- **Native Region Screenshot (`Snip`) & Quick Color Picker (`Pick`):** Added 1-click **Capture Region Snip** (`src/snip.rs` — fullscreen dimmed Win32 overlay with live `W × H` pixel badge, `Esc` cancel, automatic `CF_DIB` clipboard copy + lossless PNG staged straight into File Shelf) and 1-click **Color Picker (`#HEX`)** shortcuts in both the Clipboard and File Shelf tabs.

## [v1.2.1] - 2026-12-13
### Added
- **App Vault Drag-and-Drop Reordering:** Drag and drop any pinned app icon inside the App Vault (`Uygulama Kasası`) to reorder your shortcuts freely across rows, with live visual feedback and automatic persistence.

### Fixed
- **Clean UWP / Microsoft Store Shortcut Icons:** Resolved `.lnk` target `ITEMIDLIST` (PIDL) via `IShellItemImageFactory` (64×64, `SIIGBF_ICONONLY`) with `SHGFI_PIDL` fallback so Microsoft Store / UWP shortcuts (e.g. WhatsApp) render crisp native app logos without the Windows shortcut arrow overlay.

## [v1.2.0] - 2026-12-12
### Added
- **Silent GitHub Releases Update Checker (`src/updater.rs`):** Zero-dependency native `WinHttp` background check (8s after startup, every 12h) with non-intrusive feedback and 1-click Releases link in the system tray menu.
- **Additional Global Hotkey Preset:** Added `Alt + Shift + N` alongside `Alt + Space` and `Ctrl + Shift + D` for conflict-free toggling.
- **Scoop & WinGet Packaging:** Added self-hosted Scoop bucket (`bucket/airnotch.json` with `autoupdate`) and WinGet portable manifests (`packaging/winget/Airbench.AirNotch/`).
- **CI & Open-Source Polish:** Added GitHub Actions CI workflow (`ci.yml`), Community Standards (`CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, PR/Issue templates), Mermaid architecture diagram, and 1280×640 Social Preview card (`docs/social_preview.png`).

## [v1.1.1] - 2026-12-12
### Added
- Completed English & Turkish (`EN / TR`) localization across all 10 tabs, 6 Settings pages, 5-band Equalizer, Clock/Weather, Clipboard, App Vault, File Shelf Drop Actions (`Make ZIP`, `Copy Path`), and HUD notifications.
- Added dedicated **File Shelf & 1-Click Drop Actions** and **App Vault** documentation sections plus 16-page inline EN/TR feature tour GIFs in `README.md`.

## [v1.1.0] - 2026-12-12
### Added
- Zero-dependency bilingual `EN / TR` localization (`src/i18n.rs`) with automatic Windows UI locale detection (`GetUserDefaultUILanguage`) and instant zero-restart switching (`Auto / EN / TR`) in Settings.

### Fixed
- Fixed text wrapping overflow on the Settings `"Üzerine Gelince"` open-trigger pill and the Console `"+ Sabitle"` pin button.

## [v1.0.0] - 2026-12-12
### Added
- Initial public release of **AirNotch** — ~1.3 MB zero-dependency native Windows 10/11 notch & floating island utility written in Rust + Win32 + Direct2D.
- 10 reorderable modular tabs: Media (SMTC), Clock & Weather, Audio & 5-Band EQ, Clipboard History, OLE File Shelf & Drop Actions, System Monitor (CPU/NVML GPU/RAM/Disk/Battery), App Vault, Power & Sleep Timer, Notifications, and Multi-Engine Console (`= / PS / PY / JS`).
- 2-Column In-Notch Settings with 6 themes, 2-color custom gradient studio, screen eyedropper, clickable multi-monitor map, hardware camera/mic privacy dots, Streamer Mode (`WDA_EXCLUDEFROMCAPTURE`), and Gaming Mode (`HTTRANSPARENT`).
- Automated GitHub Actions Windows release workflow with `SHA256SUMS.txt`.
