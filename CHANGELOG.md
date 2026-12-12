# Changelog

All notable changes to **AirNotch** are documented in this file.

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
