<div align="center">

# AirNotch

**Ultra-lightweight (~1.3 MB) native Windows 10/11 desktop notch & floating island utility built from scratch in Rust + Win32 + Direct2D.**

[![Latest Release](https://img.shields.io/github/v/release/Airbench/AirNotch?label=Download&color=22C55E&style=for-the-badge)](https://github.com/Airbench/AirNotch/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/Airbench/AirNotch/ci.yml?branch=main&label=CI&style=for-the-badge)](https://github.com/Airbench/AirNotch/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=for-the-badge)
![Language](https://img.shields.io/badge/Rust-Win32%20%2B%20Direct2D-DEA584?style=for-the-badge)
![Binary](https://img.shields.io/badge/Size-~1.3%20MB%20Zero%20Deps-6366F1?style=for-the-badge)
![License](https://img.shields.io/badge/License-MIT-3B82F6?style=for-the-badge)

**[English](#english)** · **[Türkçe](#türkçe)** · **[Changelog](CHANGELOG.md)** · **[Download `.exe`](https://github.com/Airbench/AirNotch/releases/latest)**

<br/>

<a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_en.mp4">
  <img src="docs/en_thermal.png" alt="AirNotch v2.0.0 HD Showcase Video (Click to Watch)" width="760" />
</a>

<sub>▶ **Watch HD 1080p/720p Demo Video:** <a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_en.mp4">English (MP4)</a> · <a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_tr.mp4">Türkçe (MP4)</a></sub>

</div>

---

<a id="english"></a>
## English

### Screenshots

| Performance & Thermal | System Monitor | Multi-Engine Console | Display & VSync Settings |
| :---: | :---: | :---: | :---: |
| ![Thermal](docs/en_thermal.png) | ![System Monitor](docs/en_sysmon.png) | ![Console](docs/en_console.png) | ![Settings](docs/en_settings.png) |

### Overview
**AirNotch** is an ultra-lightweight, zero-dependency native Windows desktop notch & floating island utility written from scratch in **Rust** using **Win32** and **Direct2D**. Inspired by modern notch/island workflows, it ships as a single ~1.4 MB executable with hardware-accelerated per-monitor VSync animations (`60–360 Hz`) and **11 modular productivity tabs**.

### Key Features
- **11 Modular, Reorderable Tabs:**
  1. **Media:** Controls Spotify, YouTube Music, Apple Music, VLC, and Windows SMTC sessions with draggable seek bar, +10/-10s skip, optional vinyl cover art, adaptive album-color theming, **live synced lyrics (`LRCLIB`, click-to-seek, inline expanding notch + auto-marquee, per-track `±5.0s` sync offset, 6 animation styles incl. Karaoke + per-style `0.3×–3.0×` speed slider & live preview, `Ctrl+Shift+L` hotkey)**, and a **Windows 11 Live Captions (`CC`) bridge** via UI Automation (**`Ctrl+Alt+C`**).
  2. **Clock & Weather:** Live clock, date, and cached weather panel.
  3. **Audio & Equalizer:** Live volume control, audio visualizer, and EQ preset integration.
  4. **Clipboard History:** Multi-item clipboard manager with **instant live search**, **1-click auto-paste (`Ctrl+V`)** into your previous window, `#HEX` color swatch previews, pinned snippets, plus quick **Snip** & **Color Pick** buttons.
  5. **File Shelf & Drop Actions:** Drag-and-drop temporary file shelf + native **Region Screenshot Snip** & **Color Picker (`#HEX`)** + one-click **PNG → JPG/WEBP conversion, PDF merge, ZIP archive, and Base64 copy**.
  6. **System Monitor:** Real-time CPU, GPU & VRAM, RAM, and multi-disk telemetry, **1-click RAM Trim (`EmptyWorkingSet`)**, `%TEMP%` cleaner (left-click) + **silent Recycle Bin empty** (right-click), and live Bluetooth battery pills.
  7. **App Vault, Power & Notifications:** Quick launcher, power shortcuts, and silent notification history (with DND mode).
  8. **Multi-Engine Quick Console:** Instant in-notch runner supporting `=` (0 ms native Rust math/hex/binary evaluator), `PS` (PowerShell), `PY` (Python), and `JS` (Node.js) with pinned snippets, 15s timeout protection, and Windows Terminal handoff.
  9. **Performance & Thermal Control:** Driverless, BYOVD-free thermal dashboard with live **NVML GPU Temp / Fan % / Watt / MHz**, dual-layer **Power Mode** (`Quiet / Eco · Balanced · Performance`), **Cooling Policy** (`Active Fan` vs `Passive`), **CPU Max Cap (`60% / 80% / 99% No Turbo / 100%`)**, **Auto Battery Eco**, **⚡ Game Boost**, and 1-click **OEM Hub** launch.
- **Hardware Privacy Dots & Smart HUD:** Live webcam (green) & microphone (orange) detection via Windows ConsentStore registry, **large animated AirPods / Galaxy Buds Bluetooth pop-up card** with levitating device silhouettes (`L / R` earbuds, headphones, speaker, wireless mouse, keyboard, gamepad, phone, tablet, smartwatch), **native Apple AirPods & Beats BLE L/R/Case battery decoder**, connected **Volume %** mini-bar, 44 px circular battery ring (`DEVPKEY_Bluetooth_Battery`), automatic **≤20% low-battery alert**, plus live BT battery pills in the **Audio** & **System** tabs, draggable volume HUD with high-volume glow, and Caps/Num/Scroll Lock HUD.
- **2-Column In-Notch Settings & Gradient Studio:** 8 scrollable categories (`General`, `Appearance` with 6 themes + 2-color custom gradient builder + eyedropper, `Display` with clickable multi-monitor map + **per-monitor hardware VSync `60–360 Hz`** + **Battery 60 FPS**, `Privacy`, `Eyes & Media`, `Tabs`, **`Devices`** with **USB vs. Bluetooth separation & persistent history**, and **`DevTools`** with **In-App Debug Console, live FPS/Hz Debug HUD overlay, previous-crash alert & 1-click GitHub Bug Reporter**).
- **Streamer & Gaming Modes:** `WDA_EXCLUDEFROMCAPTURE` makes AirNotch 100% invisible on screen shares/recordings; Gaming Mode enables full-screen auto-hide or click-through (`HTTRANSPARENT`).
- **Bilingual UI (English & Turkish):** Auto-detects Windows UI language on startup (`Auto`) with instant zero-restart switching (`Auto / EN / TR`) from Settings.
- **Global Hotkey & 1-Click Self-Updater:** Toggle the notch from anywhere (`Alt + Space`, `Alt + Shift + N`, or `Ctrl + Shift + D`). When a new GitHub release drops, AirNotch notifies you with a HUD toast + green Settings badge and updates itself in 1 click with built-in **SHA-256 verification** and automatic restart.
- **Animated Idle Eyes:** Optional playful eyes that track your cursor when idle.

### File Shelf & 1-Click Drop Actions
AirNotch includes a native **OLE Drag & Drop File Shelf** inspired by macOS drop zones:
- **Drag In & Hold:** Drop any file(s) from File Explorer or desktop straight onto the notch to stage them without losing your place.
- **Drag Out to Any App:** Drag a single file—or click **Drag All**—to drop staged files directly into Discord, Slack, browsers, email, or another folder.
- **Context-Aware 1-Click Actions:**
  - `→ JPG` / `→ PNG`: Instant native Windows WIC image conversion
  - `→ PDF`: Merge dropped images into a single PDF document
  - `Make ZIP`: Package all staged files into a `.zip` archive
  - `Base64` / `Copy Path`: Copy a file's Base64 payload (≤ 5 MB) or full paths straight to the clipboard

### App Vault (Quick Launcher)
Drag and drop any `.exe`, folder, or shortcut (`.lnk`) onto the **App Vault** tab—or click **`+ URL`**—to pin your favorite apps, folders, and websites directly inside the notch:
- **Clean Native & Store App Icons:** Automatically extracts crisp native Windows icons—including Microsoft Store / UWP shortcuts (e.g. WhatsApp) via Shell PIDL resolution—with **no Windows shortcut arrow overlay**, plus crisp vector globe badges for web links.
- **Native Direct2D Right-Click Menu (2 Styles):** Right-click any tile without closing the notch to **Run as Administrator**, **Open File Location**, **Copy URL**, or remove it—switchable in Settings between an **Action Bar** and a **Dark Glass Popover Card**.
- **Drag-and-Drop Reordering:** Freely drag pinned app tiles across rows to arrange your launcher order with live visual feedback and automatic persistence.
- **1-Click Launch & Persistent Storage:** Launch apps, folders, and URLs with a single click from anywhere on your desktop; pinned entries persist across restarts.

### Architecture

```mermaid
flowchart LR
    Win32["Win32 Event Loop & Shell (main.rs · fullscreen.rs · tray.rs)"] --> D2D["Direct2D Renderer & HUD (renderer.rs · hud.rs · i18n.rs)"]
    Win32 --> Media["SMTC Media, Lyrics & CC (media.rs · lyrics.rs · captions.rs · eq.rs)"]
    Win32 --> SysMon["NVML GPU & Telemetry (sysmon.rs · weather.rs)"]
    Win32 --> OLE["OLE DropTarget & File Shelf (shelf.rs · drop_actions.rs · clipboard.rs)"]
    Win32 --> Console["Multi-Engine Console (console.rs · = / PS / PY / JS)"]
    Media --> D2D
    SysMon --> D2D
    OLE --> D2D
    Console --> D2D
```

### Download & Install

#### Option 1 — Install via Scoop (1-Command)
```powershell
scoop bucket add airnotch https://github.com/Airbench/AirNotch
scoop install airnotch
```

#### Option 2 — Direct `.exe` Download (GitHub Releases)
Pre-built binaries are automatically compiled from this source code via GitHub Actions on every release:
1. Go to the **[Releases](https://github.com/Airbench/AirNotch/releases)** page and download `airnotch-windows-x64.exe` (verify with `SHA256SUMS.txt` if desired).
2. Because this is an independent open-source binary without a commercial code-signing certificate yet, Windows SmartScreen may show *"Windows protected your PC"*. Click **More info → Run anyway**, or build directly from source below.

*(WinGet package manifests are also included under [`packaging/winget/Airbench.AirNotch`](packaging/winget/Airbench.AirNotch).)*

### Build from Source

```bash
git clone https://github.com/Airbench/AirNotch.git
cd AirNotch
cargo build --release
# Output: target/release/airnotch.exe
```

---

<a id="türkçe"></a>
## Türkçe

<p align="center">
  <a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_tr.mp4">
    <img src="docs/tr_thermal.png" alt="AirNotch v2.0.0 HD Tanıtım Videosu (İzlemek için tıkla)" width="760" />
  </a><br/>
  <sub>▶ <b>HD Tanıtım Videosunu İzle:</b> <a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_tr.mp4">Türkçe (MP4)</a> · <a href="https://github.com/Airbench/AirNotch/releases/download/v2.0.0/airnotch_v2_en.mp4">English (MP4)</a></sub>
</p>

### Ekran Görüntüleri

| Performans & Termal | Sistem İzleyici | Çoklu Motorlu Konsol | Ekran & VSync Ayarları |
| :---: | :---: | :---: | :---: |
| ![Termal](docs/tr_thermal.png) | ![Sistem İzleyici](docs/tr_sysmon.png) | ![Konsol](docs/tr_console.png) | ![Ayarlar](docs/tr_settings.png) |

### Genel Bakış
**AirNotch**, sıfırdan **Rust + Win32 + Direct2D** ile geliştirilmiş, harici DLL bağımlılığı olmayan (~1.4 MB tek `.exe`) ultra hafif bir Windows masaüstü çentik ve yüzen ada uygulamasıdır. Monitöre özel donanımsal VSync (`60–360 Hz`) yay animasyonları ve **11 modüler verimlilik sekmesi** sunar.

### Öne Çıkan Özellikler
- **11 Modüler ve Sıralanabilir Sekme:**
  1. **Medya:** Spotify, YouTube Music, Apple Music, VLC ve Windows medya oturumlarını kontrol eder; sürüklenebilir zaman çubuğu, +10/-10 sn atlama, isteğe bağlı dönen plak albüm kapağı, kapak rengine göre dinamik tema uyumu, **canlı senkronize şarkı sözleri (`LRCLIB`, tıkla-atla, çentik içi genişleme + otomatik marquee kaydırma, şarkı bazlı `±5.0s` senkron kaydırma, Karaoke dahil 6 animasyon stili + her stile özel `0.3×–3.0×` hız sürgüsü & canlı ön izleme, `Ctrl+Shift+L` kısayolu)** ve UI Automation tabanlı **Windows 11 Canlı Altyazı (`CC`) köprüsü (`Ctrl+Alt+C`)** içerir.
  2. **Saat, Hava Durumu & Pil:** Canlı saat/tarih, hava durumu ve pil/şarj durum şeridi.
  3. **Ses Mikseri & 5-Bant Ekolayzır:** Ana ses kontrolü, çıkış cihazı değiştirici, hazır profiller (`Düz / Bas+ / Vokal / Tiz+`), 5 bant EQ ve uygulama bazlı ses sürgüleri.
  4. **Akıllı Pano Geçmişi:** **Anında canlı arama**, tıklayınca önceki pencereye **otomatik yapıştırma (`Ctrl+V`)**, ekran görüntüsü önizleme, sabitleme, `#HEX` renk kutusu ve tek tıkla **Ekran Görüntüsü / Renk Seçici**.
  5. **Dosya Rafı & Sürükle-Bırak İşlemleri:** Geçici OLE dosya rafı + yerel **Bölgesel Ekran Görüntüsü (`Snip`)** ve **Renk Seçici (`#HEX`)** + tek tıkla `→ JPG / → PNG / → PDF`, `ZIP Yap`, `Base64` ve `Yol Kopyala`.
  6. **Canlı Sistem İzleyici:** Anlık CPU, GPU & VRAM, RAM, çoklu disk, pil sağlığı, güç modları, **tek tık RAM boşaltma (`EmptyWorkingSet`)**, `%TEMP%` temizleme (sol tık) + **Geri Dönüşüm Kutusunu boşaltma** (sağ tık) ve canlı Bluetooth pil rozetleri.
  7. **Uygulama Kasası:** `.exe` ve kısayollar için sürükle-bırak hızlı başlatıcı.
  8. **Güç Kontrolü & Zamanlı Kapatma:** Kapat, Yeniden Başlat, Uyku, Kilitle, Ekranı Kapat, Uyanık Tut ve Zamanlı Kapatma.
  9. **Bildirim Merkezi:** Aranabilir canlı Windows bildirim geçmişi ve Rahatsız Etme (DND) modu.
  10. **Çoklu Motorlu Hızlı Konsol:** Çentik içinden `=` (0 ms saf Rust matematik/hex/binary çözücü), `PS` (PowerShell), `PY` (Python) ve `JS` (Node.js) çalıştırma, sabitlenebilir hızlı komutlar ve Windows Terminal'de açma.
  11. **Performans & Termal Kontrol:** Sürücüsüz ve Anti-Cheat dostu termal panel; canlı **NVML GPU Sıcaklık / Fan % / Watt / MHz**, çift katmanlı **Güç Modu** (*Sessiz / Eco · Dengeli · Performans*), **Soğutma İlkesi** (*Etkin Fan* / *Pasif*), **CPU Tavan Limiti (`%60 / %80 / %99 Turbo ✕ / %100`)**, **Pilde Oto Eco**, **⚡ Oyun Boost** ve tek tık **OEM Merkezi** kısayolu.
- **Donanım Gizlilik Noktaları & Akıllı HUD:** Kamera (yeşil) ve mikrofon (turuncu) kullanımını sıfır izinle canlı algılar; **AirPods / Galaxy Buds tarzı büyük animasyonlu Bluetooth bağlantı kartı** (süzülen `L / R` kulak içi, kafaüstü, hoparlör, kablosuz fare, klavye, gamepad, telefon, tablet ve saat silüetleri, **yerel Apple AirPods & Beats BLE Sol/Sağ/Kutu pil çözücüsü**, canlı **Ses Seviyesi %** çubuğu, 44 px dairesel pil halkası, otomatik **≤%20 düşük pil uyarısı**, **Ses** ve **Sistem** sekmelerinde canlı Bluetooth pil rozetleri), sürüklenebilir ses HUD'u (%80+ uyarı parlaması) ve kilit tuşları (`Caps / Num / Scroll Lock`) HUD'u içerir.
- **8 Sayfalık 2 Sütunlu Ayarlar & Gradyan Stüdyosu:** `Genel`, `Görünüm` (6 tema + 2 renkli özel gradyan oluşturucu + ekran damlalığı), `Ekran` (tıklanabilir çoklu monitör haritası + **monitöre özel donanımsal VSync `60–360 Hz`** + **Pilde 60 FPS** + yapışık çentik / yüzen ada + ölçek), `Gizlilik`, `Göz & Medya` (fareyi takip eden canlı gözler), `Sekmeler`, **`Cihazlar`** (**USB / Bluetooth ayrımı & kalıcı bağlantı geçmişi**) ve **`Tanılama (DevTools)`** (**uygulama içi canlı log konsolu, FPS/Hz Debug HUD katmanı, önceki çökme uyarısı ve tek tık GitHub Bug Raporlayıcı**).
- **Çift Dilli Arayüz (İngilizce & Türkçe):** Windows sistem dilini otomatik algılar (`Oto`) ve Ayarlar sol altından yeniden başlatma olmadan tek tıkla `EN / TR` geçişi sunar.
- **Global Kısayol & Tek Tıkla Otomatik Güncelleyici:** Her ekrandan klavye kısayoluyla çentiği aç/kapat (`Alt + Space`, `Alt + Shift + N` veya `Ctrl + Shift + D`). Yeni sürüm çıktığında HUD bildirimi + Ayarlar yeşil rozetiyle haber verir; tek tıkla indirip **SHA-256 doğrulaması** yaparak kendini otomatik günceller ve yeniden başlatır.
- **Yayıncı & Oyun Modu:** Ekran paylaşımı ve OBS kayıtlarında %100 görünmezlik (`WDA_EXCLUDEFROMCAPTURE`) ve tam ekran oyunlarda tıklama geçirgenliği (`click-through`).

### Dosya Rafı & Tek Tıkla Sürükle-Bırak İşlemleri (File Shelf & Drop Actions)
AirNotch, yerel **Windows OLE Sürükle-Bırak** destekli bir geçici **Dosya Rafı** sunar:
- **Sürükle & Bırak:** Masaüstünden veya Dosya Gezgini'nden istediğin dosyaları çentiğin üzerine bırakarak geçici rafta tutabilirsin.
- **Başka Uygulamaya Sürükle:** Raftaki tek bir dosyayı veya **Hepsini Sürükle** ile tüm dosyaları doğrudan Discord, WhatsApp, tarayıcı, e-posta veya başka bir klasöre bırakabilirsin.
- **Dosya Türüne Duyarlı Tek Tık İşlemleri:**
  - `→ JPG` / `→ PNG`: Yerel Windows WIC ile anında görsel dönüştürme
  - `→ PDF`: Bırakılan görselleri tek bir PDF dosyasında birleştirme
  - `ZIP Yap`: Raftaki tüm dosyaları tek tıkla `.zip` arşivi haline getirme
  - `Base64` / `Yol Kopyala`: Tekil dosyanın Base64 metnini (≤ 5 MB) veya dosya yollarını panoya kopyalama

### Uygulama Kasası (Hızlı Başlatıcı)
İstediğin `.exe`, klasör veya kısayol (`.lnk`) dosyalarını **Uygulama Kasası** sekmesine sürükleyip bırakarak—ya da **`+ URL`** butonuyla web sitelerini sabitleyerek—favorilerini çentiğe ekleyebilirsin:
- **Temiz Yerel & Mağaza Uygulaması İkonları:** Klasik `.exe`, klasör ve kısayolların yanı sıra Microsoft Store / UWP kısayollarının (örn. WhatsApp) logolarını da **Windows kısayol oku olmadan** yüksek netlikte çıkarır; web linkleri için vektörel küre ikonu çizer.
- **Yerel Direct2D Sağ Tık Menüsü (2 Stil):** Herhangi bir ikona çentiği kapatmadan sağ tıklayarak **Yönetici olarak çalıştır**, **Dosya konumunu aç**, **Bağlantıyı kopyala** veya kaldır işlemlerine ulaş; Ayarlar'dan **Aksiyon Şeridi** veya **Koyu Cam Kart** stilini seç.
- **Sürükle-Bırak Sıralama:** Sabitlenen uygulama ikonlarını satırlar arasında sürükleyip bırakarak istediğin sıraya kolayca dizebilirsin; yeni sıra otomatik kaydedilir.
- **Tek Tıkla Başlatma & Kalıcı Kayıt:** Masaüstünün her yerinden tek tıkla uygulama, klasör veya site açar; sabitlenen öğeler yeniden başlatmalarda korunur.

### Mimari

```mermaid
flowchart LR
    Win32["Win32 Olay Döngüsü & Kabuk (main.rs · fullscreen.rs · tray.rs)"] --> D2D["Direct2D Çizim Motoru & HUD (renderer.rs · hud.rs · i18n.rs)"]
    Win32 --> Media["SMTC Medya, Sözler & CC (media.rs · lyrics.rs · captions.rs · eq.rs)"]
    Win32 --> SysMon["NVML GPU & Sistem İzleyici (sysmon.rs · weather.rs)"]
    Win32 --> OLE["OLE DropTarget & Dosya Rafı (shelf.rs · drop_actions.rs · clipboard.rs)"]
    Win32 --> Console["Çoklu Motorlu Konsol (console.rs · = / PS / PY / JS)"]
    Media --> D2D
    SysMon --> D2D
    OLE --> D2D
    Console --> D2D
```

### İndirme ve Kurulum

#### Seçenek 1 — Scoop ile Tek Komutta Kurulum
```powershell
scoop bucket add airnotch https://github.com/Airbench/AirNotch
scoop install airnotch
```

#### Seçenek 2 — Doğrudan `.exe` İndirme (GitHub Releases)
- Hazır derlenmiş `.exe` dosyası her sürümde GitHub Actions tarafından doğrudan bu kaynak koddan derlenerek **[Releases](https://github.com/Airbench/AirNotch/releases)** sayfasında paylaşılır (`SHA256SUMS.txt` doğrulamasıyla birlikte).
- Ticari kod imzalama sertifikası henüz bulunmadığından ilk açılışta Windows SmartScreen uyarısı çıkabilir; **Ek bilgi → Yine de çalıştır** seçeneğini kullanabilir veya doğrudan yukarıdaki `cargo build --release` komutuyla kendin derleyebilirsin.
- *(WinGet paket manifestleri de [`packaging/winget/Airbench.AirNotch`](packaging/winget/Airbench.AirNotch) klasöründe hazırdır.)*

---

## License / Lisans
MIT License — see [LICENSE](LICENSE).
