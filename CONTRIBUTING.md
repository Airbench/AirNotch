# Contributing to AirNotch

Thank you for your interest in contributing to **AirNotch**! Whether it's a bug fix, UI polish, localization tweak, or a new modular feature, contributions are always welcome.

## Design Principles
AirNotch aims to stay **ultra-lightweight (~1.3 MB)**, fast, and **zero-dependency** on Windows:
- Prefer native **Win32 / Direct2D / DirectWrite / WIC / SMTC** APIs over heavy external crates or runtimes.
- Keep all user-facing strings localized in both **English and Turkish** via [`src/i18n.rs`](src/i18n.rs).
- Avoid blocking the Win32 UI thread; run slow or I/O-heavy operations on background threads.

## Local Development Setup
1. Install the latest stable [Rust toolchain](https://rustup.rs/) (`x86_64-pc-windows-msvc`).
2. Clone and build:
   ```bash
   git clone https://github.com/Airbench/AirNotch.git
   cd AirNotch
   cargo run
   ```
3. Build an optimized release binary:
   ```bash
   cargo build --release
   # Output: target/release/airnotch.exe
   ```

## Submitting a Pull Request
1. Fork the repository and create a descriptive branch (`git checkout -b fix/tray-dpi-scale`).
2. Keep changes focused and verify the project compiles cleanly (`cargo check` & `cargo build --release`).
3. Test both **English (`EN`)** and **Turkish (`TR`)** UI modes if you modified any UI text or layout.
4. Open a Pull Request describing the change and attach a screenshot or short clip for visual updates.

## Reporting Issues
Please use the provided [Bug Report](.github/ISSUE_TEMPLATE/bug_report.md) or [Feature Request](.github/ISSUE_TEMPLATE/feature_request.md) templates and include relevant lines from `%LOCALAPPDATA%\AirNotch\dynamic_island.log` when reporting crashes.
