# Changelog / Değişiklik Günlüğü

All notable changes to **AirNotch** are documented in this file in both **English** and **Türkçe**.  
**AirNotch** projesindeki tüm önemli değişiklikler hem **İngilizce** hem **Türkçe** olarak burada belgelenir.

---

## [v2.4.1] - 2026-12-26

### ENG — Smart Windows Game Detection, Anti-Flicker Fullscreen Peek & Collapse Overlap Fix
- **Native Windows Game Detection (`src/fullscreen.rs`):** Added `FullscreenState` (`None` / `Maximized` / `TrueFullscreenOrGame`) and `is_cursor_captured_by_game()` combining 4 Win32 signals: `SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_BUSY`), borderless full-monitor coverage (`rcMonitor` including taskbar), hidden 3D game cursors (`GetCursorInfo`), and trapped/clipped cursors (`GetClipCursor`).
- **Anti-Flicker Fullscreen Peek & True Gaming Mode Hide (`src/main.rs`):** Gaming Mode now completely hides AirNotch (`SW_HIDE` + `vsync.pause()`) during exclusive/borderless games (still summonable via hotkey). Fullscreen top-edge peek now ignores hidden/trapped game cursors and applies a `220 ms` dwell + `500 ms` re-open cooldown, eliminating rapid expand/collapse flickering during gameplay.
- **Zero-Overlap Collapse Animation (`src/renderer.rs`):** Separated `compact_alpha` (`0.0..0.34`) and `expand_alpha` (`0.46..0.96`) into non-overlapping crossfade windows (`compute_morph_alphas`) and rendered expanded content at its stable target layout size clipped cleanly by the morphing notch mask—eliminating text collision (clock, battery, weather overlapping) during collapse.

### TR — Akıllı Windows Oyun Algılama, Tam Ekran Titreme & Kapanma Üst Üste Binme Düzeltmesi
- **Yerel Windows Oyun Algılama (`src/fullscreen.rs`):** 4 yerel Win32 sinyalini birleştiren `FullscreenState` (`None` / `Maximized` / `TrueFullscreenOrGame`) ve `is_cursor_captured_by_game()` eklendi: `SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_BUSY`), görev çubuğunu da kaplayan çerçevesiz tam ekran (`rcMonitor`), gizli 3D oyun imleci (`GetCursorInfo`) ve hapsedilmiş imleç (`GetClipCursor`).
- **Tam Ekran Titreme Engeli & Gerçek Oyun Modu Gizleme (`src/main.rs`):** Oyun Modu artık tam ekran/çerçevesiz oyunlarda çentiği tamamen gizler (`SW_HIDE` + `vsync.pause()`, kısayolla yine çağrılabilir). Tam ekran üst kenar hover'ı gizli/kilitli oyun imlecini yok sayar ve `220 ms` bekleme + `500 ms` yeniden açılma soğuma süresiyle oyun içi hızlı açılıp kapanma titremesini tamamen engeller.
- **Çakışmasız Kapanma Animasyonu (`src/renderer.rs`):** `compact_alpha` (`0.0..0.34`) ve `expand_alpha` (`0.46..0.96`) pencereleri çakışmayacak şekilde ayrıldı (`compute_morph_alphas`) ve genişletilmiş içerik daralan cam maskesi içinde sabit hedef boyutunda çizilerek kapanma sırasında saat, pil ve hava durumu yazılarının üst üste binmesi giderildi.

---

## [v2.4.0] - 2026-12-26

### ENG — Apple HIG & Liquid Glass Polish, Red-Team Security Audit & Refactoring
- **Apple HIG & Liquid Glass UI Polish (`src/renderer.rs`, `src/renderer_pages.rs`, `src/icons.rs`, `DESIGN.md` — Audit `73/100 → 95/100`):**
  - Added `compute_liquid_glass_base` with fixed `frost_level` semantics (`Clear 24 < Frosted 65 < Obsidian 88 < OLED 96`), dynamic backdrop-luminance contrast clamping guaranteeing **WCAG AA** (`Primary >= 6.0:1`, `Secondary >= 4.5:1`) even on white wallpapers, and a crisp `1.0 px` inner top specular rim (`draw_specular_top_rim`).
  - Established a 3-tier text hierarchy (`0.98 / 0.68 / 0.42`), Dark Vibrancy surfaces (`0.08 / 0.14 / 0.18`), unified `SEMANTIC_*` colors, concentric corner radii (`R_inner = max(4.0, R_outer - pad)`), true capsule pills (`height / 2`), `>= 28 px` hit targets, and `%90 / %100 / %110` `TR/EN` layout safety.
  - Enabled `tabular-nums` (`DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES`) for the live clock, replaced the last rough `char_count * 6.4` estimates with DirectWrite `measure_text_width`, normalized `src/icons.rs` stroke weights (`1.55 px` on `16 px` grid) with a shared rounded `ID2D1StrokeStyle`, fixed optical centering on Play/Music/Coffee icons, replaced raw emojis (`🔇/🔊`, `📄`) with vector icons, localized remaining hardcoded TR strings, and tuned `Spring::geometry` damping (`ζ = 0.77`) with monitor-switch `set_refresh_hz` sync.
  - Added **[DESIGN.md](DESIGN.md)** documenting AirNotch's full Liquid Glass, typography, geometry, iconography, and motion design system.
- **Red-Team Security Hardening (`[SEC-01]`..`[SEC-12]` + Phase 3 Re-Verification `SIGN-OFF CLEAN`):**
  - Eliminated PowerShell Unicode smart-quote (`U+2018`–`U+201B`) & `wt.exe` injection (`drop_actions.rs`, `logger.rs`, `console.rs`) via static scripts, env-var indirection, temp path files, and UTF-16LE Base64 `-EncodedCommand`.
  - Hardened `.lrc` parsing against UTF-8 slice panics, integer overflow, and OOM tag bombs (`lyrics.rs`); hardened self-updater with `create_new(true)` staging, post-swap re-hash + rollback, manual HTTPS redirect host allowlist (`UPDATER_ALLOWED_HOSTS`), top-level depth-aware JSON parsing, and OneDrive-compatible `is_symlink_or_junction` (`updater.rs`, `winutil.rs`).
  - Added `read_unaligned` DIB header validation & `u64` / WIC `<= 4096×4096` bounds + `"Clipboard Viewer Ignore"` (`clipboard.rs`, `media.rs`, `renderer.rs::decode_bitmap`).
  - Hardened `.lnk` handling against UNC/Net-NTLMv2 leaks (including mixed-slash `/\`, `\/` & PIDL checks), replaced `explorer.exe /select` quoting with `SHOpenFolderAndSelectItems`, and tightened Vault URL validation (`shelf.rs`).
  - Added ANSI/BiDi/newline log sanitization, exact-column `[CRASH]` detection, case-insensitive redaction (`logger.rs`, `console.rs`), CSV formula neutralization (`devices.rs`), `MathParser` length/depth caps (`console.rs`), backup import limits/allowlists (`config.rs`), reparse-point-safe temp cleaning (`sysmon.rs`), finite coordinate/TLS 1.2–1.3 checks (`weather.rs`, `winutil.rs`), fully qualified `System32`/`Windows` executable paths, `set_autostart` truncation checks (`config.rs`), and BLE/LiveCaptions owner/WAL bounds (`airpods.rs`, `captions.rs`, `hud.rs`).
- **Codebase Refactoring & Resource Leak Fixes (`src/winutil.rs`, `src/snip.rs`, `src/sysmon.rs`, `src/devices.rs`, `src/main.rs`):**
  - Extracted shared zero-dependency `src/winutil.rs` (hardened WinHTTP client, depth-aware JSON parser with UTF-16 surrogate decoding, RAII `LoadedLibrary`, `ComGuard`, `WinHttpHandle`, path resolvers) and eliminated duplicated clipboard/HTTP/JSON boilerplate.
  - Fixed a ~30–100 MB per-snip GDI bitmap leak (`src/snip.rs`), recurring `LoadLibraryW` `HMODULE` leaks (`sysmon.rs`, `devices.rs`), error-path `HGLOBAL`/`HRGN`/timer leaks, poison-unsafe mutex `.unwrap()` calls (`media.rs`, `volume.rs`), `"alt_shift_n"` hotkey persistence (`config.rs`), `dragging_app_vol` collapse bug (`main.rs`), and `hud.rs` polling cadence & `"airnotch"` filter.
  - Expanded offline unit test suite from `18` to **`47` passing tests** (`0` errors, `0` warnings).

### TR — Apple HIG & Liquid Glass Tasarım Cilası, Red-Team Güvenlik Sertleştirmesi & Refactor
- **Apple HIG & Liquid Glass Arayüz İyileştirmeleri (`src/renderer.rs`, `src/renderer_pages.rs`, `src/icons.rs`, `DESIGN.md` — Denetim `73/100 → 95/100`):**
  - `compute_liquid_glass_base` ile ters çalışan `frost_level` semantiği düzeltildi (`Şeffaf 24 < Buzlu 65 < Obsidian 88 < Koyu OLED 96`), beyaz/parlak duvar kâğıtlarında dinamik luminans kilidiyle **WCAG AA** (`Primary >= 6.0:1`, `Secondary >= 4.5:1`) kontrast koruması ve `1.0 px` üst speküler cam parlaması (`draw_specular_top_rim`) eklendi.
  - 3 katmanlı metin hiyerarşisi (`0.98 / 0.68 / 0.42`), Dark Vibrancy yüzeyler (`0.08 / 0.14 / 0.18`), birleşik `SEMANTIC_*` renkler, eşmerkezli köşe yarıçapları (`R_inner = max(4.0, R_outer - pad)`), gerçek kapsül (`height / 2`) pill butonlar, `>= 28 px` tıklama alanları ve `%90 / %100 / %110` `TR/EN` taşma düzeltmeleri uygulandı.
  - Canlı saate `tabular-nums` (`DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES`) eklendi, kalan `char_count * 6.4` tahminleri DirectWrite `measure_text_width` ölçümüne taşındı, `src/icons.rs` çizgi kalınlıkları (`16 px` ızgarada `1.55 px`) ve yuvarlak uç/birleşim (`ID2D1StrokeStyle`) birleştirildi, Play/Müzik/Kahve optik ortalamaları düzeltildi, ham emojiler (`🔇/🔊`, `📄`) vektör ikonlarla değiştirildi, kalan sabit TR metinler yerelleştirildi ve `Spring::geometry` (`ζ = 0.77`) ile monitör değişiminde `set_refresh_hz` senkronu ayarlandı.
  - AirNotch'un tüm tasarım sistemini belgeleyen **[DESIGN.md](DESIGN.md)** eklendi.
- **Red-Team Siber Güvenlik Sertleştirmesi (`[SEC-01]`..`[SEC-12]` + Faz 3 Yeniden Doğrulama `SIGN-OFF CLEAN`):**
  - PowerShell Unicode akıllı tırnak (`U+2018`–`U+201B`) ve `wt.exe` enjeksiyonu (`drop_actions.rs`, `logger.rs`, `console.rs`) statik betikler, ortam değişkenleri ve UTF-16LE Base64 `-EncodedCommand` ile kapatıldı.
  - `.lrc` ayrıştırıcısında UTF-8 dilimleme paniği, tamsayı taşması ve OOM etiket bombası (`lyrics.rs`); güncelleyicide `create_new(true)` staging, değişim sonrası tekrar SHA-256 doğrulaması + rollback, `UPDATER_ALLOWED_HOSTS` manuel HTTPS yönlendirme beyaz listesi, derinlik-duyarlı JSON ayrıştırma ve OneDrive uyumlu `is_symlink_or_junction` (`updater.rs`, `winutil.rs`) sertleştirildi.
  - `CF_DIB` hizasız okuma/taşma/OOM kontrolleri, WIC `<= 4096×4096` sınırı ve `"Clipboard Viewer Ignore"` desteği (`clipboard.rs`, `media.rs`, `renderer.rs::decode_bitmap`) eklendi.
  - `.lnk` UNC/Net-NTLMv2 sızıntı koruması (karışık eğik çizgi `/\`, `\/` ve PIDL dahil), `SHOpenFolderAndSelectItems` ile güvenli Explorer açılışı ve sıkı Vault URL doğrulaması (`shelf.rs`) uygulandı.
  - ANSI/BiDi/satır-sonu log temizliği, kesin sütun `[CRASH]` algılama ve başlık maskeleme (`logger.rs`, `console.rs`), CSV formül koruması (`devices.rs`), `MathParser` derinlik sınırı (`console.rs`), yedek içe aktarma doğrulaması (`config.rs`), reparse-point güvenli `%TEMP%` temizleyici (`sysmon.rs`), koordinat/TLS 1.2–1.3 kontrolleri (`weather.rs`, `winutil.rs`), tam nitelikli `System32`/`Windows` yolları, `set_autostart` kesilme kontrolü (`config.rs`) ve BLE/LiveCaptions/WAL sınırları (`airpods.rs`, `captions.rs`, `hud.rs`) eklendi.
- **Kod Düzenleme & Kaynak Sızıntısı Düzeltmeleri (`src/winutil.rs`, `src/snip.rs`, `src/sysmon.rs`, `src/devices.rs`, `src/main.rs`):**
  - Sıfır harici bağımlılıkla ortak `src/winutil.rs` (sertleştirilmiş WinHTTP, UTF-16 vekil çift destekli JSON ayrıştırıcı, RAII `LoadedLibrary`, `ComGuard`, `WinHttpHandle`, yol çözümleyiciler) oluşturuldu ve tekrarlı kodlar temizlendi.
  - Ekran kırpma başına ~30–100 MB GDI bitmap sızıntısı (`src/snip.rs`), `LoadLibraryW` `HMODULE` sızıntıları (`sysmon.rs`, `devices.rs`), hata yolu `HGLOBAL`/`HRGN`/zamanlayıcı sızıntıları, `.lock().unwrap()` panik riskleri (`media.rs`, `volume.rs`), `"alt_shift_n"` kısayol kaybı (`config.rs`), `dragging_app_vol` kapanma hatası (`main.rs`) ve `hud.rs` yoklama zamanlayıcısı/süreç filtresi düzeltildi.
  - Çevrimdışı birim test sayısı `18`'den **`47` başarılı teste** yükseltildi (`0` hata, `0` uyarı).

---

## [v2.3.0] - 2026-12-26

### ENG — NVIDIA Background FPS Spin-Wait Fix, GPU/D2D Optimization & Security/Stability Hardening
- **NVIDIA Background Application Max Frame Rate Fix (`src/vsync.rs`, `src/renderer.rs`, `src/main.rs`):** Measured `swap_chain.Present(0, 0)` latency per frame and fed it into `VsyncPacer::observe_present_latency`. When GPU drivers (e.g., NVIDIA's 30 FPS Background Application Max Frame Rate on `WS_EX_NOACTIVATE` windows) spin-wait `>= 12 ms` for 2 consecutive frames, the pacer automatically switches to 0% CPU `CreateWaitableTimerExW` pacing past the driver's frame window and re-probes native VSync every 15 seconds—dropping single-core CPU usage from ~58% down to ~1% (`0.03%` system-wide) during playback.
- **Fullscreen VSync Pause & Display-Output GPU Selection (`src/main.rs`, `src/renderer.rs`):** Fullscreen auto-hide now immediately pauses `VsyncPacer` and short-circuits hidden `WM_APP_VSYNC` / `WM_APP_SYSMON_UPDATE` wakes. GPU initialization now uses `IDXGIFactory6::EnumAdapterByGpuPreference(MINIMUM_POWER)` preferring adapters with an active display output (`EnumOutputs(0).is_ok()`), keeping dGPUs asleep on Optimus laptops while avoiding cross-adapter copies on MUX-switch laptops.
- **D2D Geometry Caching & Per-Frame Copy Reduction (`src/renderer.rs`, `src/sysmon.rs`):** Cached closed & border `ID2D1PathGeometry`, narrowed `PushLayer` `contentBounds` strictly to the notch bounding box (~28× smaller idle layer area), skipped cloning Shelf/Vault/App/Clipboard buffers while collapsed, and added lock-only `SystemMonitor::is_high_load()`.
- **Crash, Privacy & Security Hardening (`src/logger.rs`, `src/hud.rs`, `src/updater.rs`, `src/weather.rs`, `src/lyrics.rs`, `src/console.rs`, `src/media.rs`):**
  - Fixed UTF-8 panic (`truncate_utf8_safe`) on Turkish multi-byte characters in GitHub bug report truncation.
  - Removed private notification titles from disk logs (`hud.rs`) and extended `redact_sensitive_text` for notification titles & weather cities.
  - Enforced HTTP `200` status verification and `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP` across all WinHTTP clients, verified `airnotch-windows-x64.exe` filename in `parse_sha256sums`, and replaced plaintext `http://ip-api.com` with HTTPS `ipwho.is`.
  - Switched external terminal launcher (`console.rs`) & live log window (`logger.rs`) to proper PowerShell single-quote literal escaping (`'...'` / `''`), and hardened all `Mutex::lock()` calls in `media.rs` & `console.rs` against mutex poisoning.
- **Real Startup Power Settings Sync (`src/sysmon.rs`):** Reads the active Windows power scheme's real `PROCTHROTTLEMAX` and `SYSCOOLPOL` values at startup instead of assuming `100% / Active`.

### TR — NVIDIA Arka Plan FPS Spin-Wait Düzeltmesi, GPU/D2D Optimizasyonu & Güvenlik/Kararlılık Sertleştirmesi
- **NVIDIA 30 FPS Arka Plan Sınırlayıcı Düzeltmesi (`src/vsync.rs`, `src/renderer.rs`, `src/main.rs`):** Her karede `swap_chain.Present(0, 0)` süresi ölçülerek `VsyncPacer::observe_present_latency` içine aktarılıyor. `WS_EX_NOACTIVATE` pencerelerinde NVIDIA sürücüsünün 30 FPS arka plan sınırlayıcısı yüzünden `Present(0, 0)` arka arkaya 2 kare `>= 12 ms` spin-wait yaparsa, zamanlayıcı sürücü penceresi dolana kadar `%0` CPU'lu `CreateWaitableTimerExW` ile uyuyor ve 15 saniyede bir yerel VSync'i yokluyor (tek çekirdek CPU tüketimi ~%58'den ~%1'e düşer).
- **Tam Ekranda VSync Durdurma & Ekran Çıkışlı GPU Seçimi (`src/main.rs`, `src/renderer.rs`):** Tam ekran gizlenmesinde `VsyncPacer` anında durdurulup gizli çizimler kesildi. GPU seçimi artık `IDXGIFactory6::EnumAdapterByGpuPreference(MINIMUM_POWER)` ile aktif ekran çıkışı olan (`EnumOutputs(0).is_ok()`) adaptörü seçerek hem Optimus laptoplarda harici GPU'yu uyutuyor hem MUX modlu cihazlarda çıkışsız iGPU kopyalama maliyetini önlüyor.
- **D2D Geometri Önbelleği & Kopya Azaltma (`src/renderer.rs`, `src/sysmon.rs`):** Çentik dolgu ve kenarlık `ID2D1PathGeometry` önbelleğe alındı, `PushLayer` `contentBounds` alanı yalnızca çentik kutusuna daraltıldı (boşta ~28× daha küçük katman), daraltılmış modda Raf/Kasa/Uygulama/Pano kopyalamaları kaldırıldı ve sıfır kopyalı `SystemMonitor::is_high_load()` eklendi.
- **Çökme, Gizlilik & Güvenlik Sertleştirmesi (`src/logger.rs`, `src/hud.rs`, `src/updater.rs`, `src/weather.rs`, `src/lyrics.rs`, `src/console.rs`, `src/media.rs`):**
  - Bug raporlayıcıda Türkçe çok baytlı karakter sınırında çökmeye yol açan `truncate` yerine güvenli `truncate_utf8_safe` eklendi.
  - Özel sohbet/bildirim başlıklarının diske loglanması kaldırıldı (`hud.rs`) ve `redact_sensitive_text` bildirim başlığı/şehir adı maskelemesiyle genişletildi.
  - Tüm WinHTTP istemcilerine HTTP `200` doğrulaması ve `DISALLOW_HTTPS_TO_HTTP` eklendi, `parse_sha256sums` dosya adını (`airnotch-windows-x64.exe`) doğrulayacak şekilde sıkılaştırıldı ve şifresiz `http://ip-api.com` yerine HTTPS `ipwho.is` geçildi.
  - Harici terminal (`console.rs`) ve canlı log penceresi (`logger.rs`) PowerShell tek tırnak kaçışına geçirildi; `media.rs` ve `console.rs` içindeki tüm `Mutex::lock()` çağrıları poison-safe yapıldı.
- **Gerçek Başlangıç Güç Ayarı Senkronu (`src/sysmon.rs`):** Açılışta sabit `%100 / Aktif` varsaymak yerine aktif Windows güç planındaki gerçek `PROCTHROTTLEMAX` ve `SYSCOOLPOL` değerleri okunuyor.

---

## [v2.2.3] - 2026-12-20

### ENG — Power Tab Restart Icon Polish
- **Fixed Restart Icon Arrowhead (`src/icons.rs`):** Rebuilt `draw_restart_icon` with a smoother 24-segment clockwise arc (`40° → 335°`) and a properly tangent symmetric arrowhead at the arc tip, eliminating the crooked/sticking-out chevron on the Power tab's Restart button.

### TR — Güç Sekmesi Yeniden Başlat İkonu Düzeltmesi
- **Yeniden Başlat Ok Ucu Düzeltildi (`src/icons.rs`):** `draw_restart_icon` daha pürüzsüz 24 segmentli saat yönü yay (`40° → 335°`) ve yay ucuna tam teğet simetrik ok ucuyla yeniden çizildi; dışa taşan eğri ok görünümü tamamen giderildi.

---

## [v2.2.2] - 2026-12-20

### ENG — Connected-Only AirPods BLE Filter & RSSI Priority
- **Blocked Nearby Strangers' AirPods (`src/hud.rs`):** Passive Apple BLE Proximity Pairing packets no longer insert unconnected devices into the connected Bluetooth list. AirNotch now enriches **only** AirPods / Beats that are actually connected to your Windows PC—so someone opening their AirPods next to you will never trigger a pop-up or pollute your Device History.
- **Closest-Signal (RSSI) Priority (`src/airpods.rs`):** Tightened the proximity threshold (`-62 dBm`) and added RSSI priority stickiness so a weaker nearby stranger's AirPods cannot overwrite your closer connected AirPods' L / R / Case battery telemetry.

### TR — Yalnızca Bağlı AirPods Filtresi & En Yakın Sinyal (RSSI) Önceliği
- **Yakındaki Başkasının AirPods'u Engellendi (`src/hud.rs`):** Pasif Apple BLE yayınları artık bilgisayara bağlı olmayan cihazları listeye eklemiyor. AirNotch bundan sonra **yalnızca bu Windows bilgisayara gerçekten bağlı** olan AirPods / Beats cihazlarının pil bilgisini zenginleştirir; yanındaki biri kapağını açtığında pop-up çıkmaz ve Cihaz Geçmişi kirlenmez.
- **En Yakın Sinyal (RSSI) Önceliği (`src/airpods.rs`):** Yakınlık eşiği (`-62 dBm`) sıkılaştırıldı ve RSSI önceliği eklendi; böylece aynı ortamda başka bir AirPods olsa bile daha zayıf sinyal senin bağlı kulaklığının Sol / Sağ / Kutu pil bilgisini ezemez.

---

## [v2.2.1] - 2026-12-17

### ENG — Exact DirectWrite Text Width & Marquee Fix
- **Fixed False Left-Clipping on Short Lyrics (`src/renderer.rs`, `src/renderer_pages.rs`):** Replaced the rough `char_count * 7.4` width estimate with exact DirectWrite glyph measurement (`IDWriteFactory::CreateTextLayout` → `DWRITE_TEXT_METRICS`). Proportional fonts, privacy-dot right padding, and `90% / 100% / 110%` notch scales are now accounted for accurately so lines that fit inside the notch stay cleanly centered with zero clipped leading characters or awkward right-side gaps.
- **Smooth Ping-Pong Marquee & Pixel-Accurate Karaoke:** Marquee scrolling now activates **only** when a line genuinely exceeds the maximum pill width (`540 px`) and waits until the width spring settles, gliding smoothly back and forth without jumping. Karaoke sweep width now also uses exact DirectWrite metrics.

### TR — Kesin DirectWrite Genişlik Ölçümü & Kaydırma Düzeltmesi
- **Kısa Satırlarda Sol Kesilme Düzeltildi (`src/renderer.rs`, `src/renderer_pages.rs`):** Yaklaşık `karakter × 7.4` genişlik tahmini yerine gerçek DirectWrite metin ölçümü (`IDWriteFactory::CreateTextLayout` → `DWRITE_TEXT_METRICS`) kullanıldı. Orantılı yazı tipleri, gizlilik noktası sağ boşluğu ve `%90 / %100 / %110` çentik ölçekleri tam hesaplandığı için çentiğe sığan satırlar artık baştan harf kesmeden ve sağda boşluk bırakmadan tam ortalı durur.
- **Akıcı Gidiş-Dönüş Marquee & Piksel Hassas Karaoke:** Yatay kaydırma artık **yalnızca** metin gerçekten maksimum çentik genişliğini (`540 px`) aştığında ve genişleme yayı durduğunda başlar; atlama yapmadan yumuşakça ileri-geri kayar. Karaoke renk dolgusu da artık gerçek DirectWrite genişliğini kullanır.

---

## [v2.2.0] - 2026-12-17

### ENG — Karaoke, Auto-Marquee, Per-Track Sync Offset, Live Preview & Global Hotkeys
- **Karaoke Sweep Style (`src/renderer.rs`, `src/config.rs`):** Added a 6th option (**`Karaoke`**) alongside `Slide`, `Fade`, `Pop`, `Type`, and `Off`. The active lyric line sweeps left-to-right in your accent color synced to the exact playback duration between timestamps (with its own independent speed slider slot in `lyrics_anim_speeds`).
- **Auto-Marquee for Long Lines (`src/renderer.rs`):** When a lyric line or `CC` caption exceeds the collapsed notch width, it pauses briefly and then glides smoothly horizontally instead of truncating with `...` (speed scales with the active style's slider).
- **Per-Track Sync Offset (`src/lyrics.rs`, `src/renderer_pages.rs`):** Added compact **`−` | `0.0s` | `+`** (`±0.2s` steps, range `-5.0s` to `+5.0s`, click readout to reset) pills to the top-right of the Media → Lyrics header. Offsets are saved per track in `%LOCALAPPDATA%\AirNotch\lyrics_offsets.txt` and applied to both the expanded pane and the inline collapsed notch.
- **In-Settings Live Animation Preview (`src/renderer_pages.rs`):** Added a live preview strip at the bottom of **Settings → Eyes & Media** that replays the active animation style and speed immediately when you switch styles, drag the slider, or click the preview bar (`↻`).
- **Global Hotkeys (`src/main.rs`):** Added **`Ctrl+Shift+L`** to toggle Live Lyrics and **`Ctrl+Alt+C`** to toggle Windows 11 Live Captions (`CC`) from anywhere without opening the notch (avoiding conflicts with terminal/DevTools `Ctrl+Shift+C`).

### TR — Karaoke, Otomatik Kaydırma, Şarkı Bazlı Senkron Kaydırma, Canlı Ön İzleme & Kısayollar
- **Karaoke Animasyon Stili (`src/renderer.rs`, `src/config.rs`):** `Kayma`, `Solma`, `Yay`, `Daktilo` ve `Yok` yanına 6. seçenek olarak **`Karaoke`** eklendi. Aktif şarkı sözü satırı, zaman damgaları arasındaki süreye uyumlu biçimde soldan sağa tema renginle dolar (`lyrics_anim_speeds` içinde kendi hız sürgüsüne sahiptir).
- **Uzun Satırlar İçin Otomatik Kaydırma (Marquee) (`src/renderer.rs`):** Daraltılmış çentik genişliğini aşan uzun şarkı sözleri veya `CC` altyazıları artık `...` ile kesilmek yerine kısa bir beklemenin ardından yatay olarak akıcı biçimde kayar (hızı aktif stilin sürgüsüne göre ölçeklenir).
- **Şarkı Bazlı Senkron Kaydırma (Offset) (`src/lyrics.rs`, `src/renderer_pages.rs`):** Medya → Sözler başlığının sağ üstüne **`−` | `0.0s` | `+`** (`±0.2s` adım, `-5.0s` – `+5.0s` aralığı, değere tıklayınca sıfırlama) butonları eklendi. Kaydırmalar `%LOCALAPPDATA%\AirNotch\lyrics_offsets.txt` dosyasında şarkı bazında saklanır ve hem geniş panelde hem çentik içinde geçerli olur.
- **Ayarlar İçi Canlı Animasyon Ön İzleme (`src/renderer_pages.rs`):** **Ayarlar → Göz & Medya** en altına eklenen canlı ön izleme şeridi; stil değiştirince, hız sürgüsünü çekince veya şeride (`↻`) tıklayınca seçili efekti anında oynatır.
- **Global Kısayol Tuşları (`src/main.rs`):** Çentiği açmadan her yerden **Şarkı Sözleri** için **`Ctrl+Shift+L`**, **Windows 11 Canlı Altyazı (`CC`)** için **`Ctrl+Alt+C`** kısayolları eklendi (terminal/DevTools `Ctrl+Shift+C` ile çakışmaması için `Alt` kullanıldı).

---

## [v2.1.4] - 2026-12-17

### ENG — Per-Animation Speed Slider
- **Draggable Speed Slider (`src/config.rs`, `src/renderer.rs`, `src/renderer_pages.rs`, `src/main.rs`):** Replaced the 4 fixed speed buttons in **Settings → Eyes & Media → Anim Speed** with a smooth draggable slider bar (`0.3×` to `3.0×` in `0.05×` steps) and a live readout badge (click the badge to instantly reset that animation style back to `1.0×`).
- **Independent Speed Per Style (`lyrics_anim_speeds`):** Each animation style (`Slide`, `Fade`, `Pop`, `Type`) now stores its own speed independently in `settings.json` (`[100,100,100,100,100]` default). Switching between styles automatically restores each style's saved speed; when **Off** is selected, the slider cleanly dims and displays `—`.

### TR — Her Animasyon İçin Ayrı Hız Sürgüsü
- **Sürüklenebilir Hız Çubuğu (`src/config.rs`, `src/renderer.rs`, `src/renderer_pages.rs`, `src/main.rs`):** **Ayarlar → Göz & Medya → Animasyon Hızı** satırındaki 4 sabit buton yerine `0.3×` – `3.0×` arası (`0.05×` adımlı) akıcı sürüklenebilir hız çubuğu ve canlı değer göstergesi eklendi (değere tıklayınca seçili animasyon anında `1.0×` hızına sıfırlanır).
- **Her Stil İçin Bağımsız Hız (`lyrics_anim_speeds`):** `Kayma`, `Solma`, `Yay` ve `Daktilo` animasyonlarının her biri artık `settings.json` içinde kendi hızını ayrı ayrı saklar. Stiller arasında geçiş yaptığında her biri kendi kayıtlı hızıyla devam eder; **Yok** seçiliyken sürgü pasif görünür ve `—` gösterir.

---

## [v2.1.3] - 2026-12-17

### ENG — Lyrics & Captions Animation Speed Control
- **Animation Speed Selector (`src/config.rs`, `src/renderer.rs`, `src/renderer_pages.rs`):** Added a 4-level **`Anim Speed` / `Animasyon Hızı`** selector right beneath **Lyrics Anim** in **Settings → Eyes & Media** (`Slow` `0.55×`, `Normal` `1.0×`, `Fast` `1.6×`, `2x` `2.3×`), persisted in `settings.json` (`lyrics_anim_speed`), with a compact **`Live Log` / `Günlük Aç`** button beside it to keep the 7-row layout crisp at every scale.
- **VSync-Matched Duration:** Both the inline collapsed notch and the expanded Media → Lyrics pane share the exact speed-scaled duration (`lyrics_anim_duration`) so smooth VSync frames always finish cleanly on slower cinematic speeds.

### TR — Şarkı Sözü & Altyazı Animasyon Hızı Ayarı
- **Animasyon Hızı Seçicisi (`src/config.rs`, `src/renderer.rs`, `src/renderer_pages.rs`):** **Ayarlar → Göz & Medya** sekmesinde **Söz Animasyonu** satırının hemen altına 4 kademeli **`Animasyon Hızı` / `Anim Speed`** ayarı (`Yavaş` `0.55×`, `Normal` `1.0×`, `Hızlı` `1.6×`, `2x` `2.3×`) eklendi ve `settings.json` (`lyrics_anim_speed`) içine kalıcı olarak kaydedildi. 7 satırlık temiz düzeni korumak için **`Günlük Aç` / `Live Log`** butonu aynı satırın sağına kompakt olarak yerleştirildi.
- **VSync Uyumlu Süre:** Hem daraltılmış çentik içi hem de genişletilmiş Medya → Sözler görünümü aynı hız ölçekli süreyi (`lyrics_anim_duration`) kullanır; böylece yavaş/sinematik geçişlerde bile VSync animasyon bitene kadar kesintisiz çalışır.

---

## [v2.1.2] - 2026-12-17

### ENG — Selectable Lyrics & Captions Transition Animations
- **5 Transition Styles (`src/renderer.rs`, `src/renderer_pages.rs`, `src/config.rs`):** Added smooth, VSync-driven line transition animations for both the **inline collapsed notch** and the **expanded Media → Lyrics pane**, persisted in `settings.json` (`lyrics_anim_style`):
  - **Slide (`Kayma`):** Previous line glides upward and fades out while the next line rises smoothly from below (default).
  - **Fade (`Solma`):** Gentle cross-fade between lines with zero vertical motion.
  - **Pop (`Yay`):** Springy micro-scale overshoot (`0.80 → 1.07 → 1.0`) with fade-in.
  - **Type (`Daktilo`):** Smooth UTF-8 character-by-character typewriter reveal (full Turkish character support).
  - **Off (`Yok`):** Instant line switch.
- **Settings → Eyes & Media Selector:** Added a crisp 5-pill **`Lyrics Anim` / `Söz Animasyonu`** row with responsive vertical spacing so all rows fit cleanly at every notch scale.

### TR — Seçilebilir Şarkı Sözü & Altyazı Geçiş Animasyonları
- **5 Farklı Geçiş Animasyonu (`src/renderer.rs`, `src/renderer_pages.rs`, `src/config.rs`):** Hem **daraltılmış çentik içi** hem de **genişletilmiş Medya → Sözler** görünümü için VSync destekli, akıcı satır geçiş animasyonları eklendi ve `settings.json` (`lyrics_anim_style`) içine kalıcı olarak kaydedildi:
  - **Kayma (`Slide`):** Eski satır yukarı kayıp solarken yeni satır alttan yumuşakça yükselir (varsayılan).
  - **Solma (`Fade`):** Dikey hareket olmadan yumuşak geçişli çapraz solma.
  - **Yay (`Pop`):** Hafif sıçramalı yay ölçeklemesi (`0.80 → 1.07 → 1.0`) ve belirme.
  - **Daktilo (`Type`):** Türkçe karakter uyumlu (UTF-8) harf harf akıcı yazılma efekti.
  - **Yok (`Off`):** Anında satır değişimi.
- **Ayarlar → Göz & Medya Seçicisi:** Her çentik ölçeğine sığan duyarlı satır aralığıyla 5 butonlu **`Söz Animasyonu` / `Lyrics Anim`** satırı eklendi.

---

## [v2.1.1] - 2026-12-17

### ENG — Inline Notch Lyrics & Captions
- **Native Inline Notch Rendering (`src/renderer.rs`):** Removed the separate dark floating bar beneath the notch. When collapsed with active **Lyrics** or **Live Captions (`CC`)**, the notch itself now smoothly expands horizontally to fit each line and renders the centered text directly inside the frosted-glass pill with a crisp `♪` / `CC` indicator and native privacy dot alignment.

### TR — Çentik İçi Şarkı Sözü & Canlı Altyazı
- **Doğrudan Çentik İçinde Gösterim (`src/renderer.rs`):** Çentiğin altında açılan ayrı koyu renkli yüzen şerit kaldırıldı. Daraltılmış halde **Sözler** veya **Canlı Altyazı (`CC`)** aktifken artık çentiğin kendisi satır uzunluğuna göre akıcı biçimde genişleyerek metni doğrudan kendi buzlu cam kutusunun içinde (`♪` / `CC` simgesi ve gizlilik noktasıyla uyumlu) gösterir.

---

## [v2.1.0] - 2026-12-17

### ENG — Live Synced Lyrics & Windows 11 Live Captions Bridge
- **Live Synced Lyrics (`src/lyrics.rs`, `src/renderer.rs`, `src/renderer_pages.rs`):** Added a zero-API-key, zero-extra-crate `LRCLIB` (`https://lrclib.net`) lyrics engine using native Windows `WinHttp` with an in-memory 48-track cache, automatic title noise stripping (e.g. `(Official Video)`), `/api/get` + `/api/search` fallback, and both synced `.lrc` and plain-text support.
- **Media Tab `Lyrics` View & Click-to-Seek:** Added a **`Lyrics`** pill to the Media tab footer. Clicking any synced lyric line immediately seeks the active media session to that exact timestamp. When the notch is collapsed while lyrics are enabled, the currently playing line mirrors in a floating frosted-glass pill beneath the notch.
- **Windows 11 Live Captions Bridge (`src/captions.rs`):** Added a **`CC`** pill in the Media tab footer that connects to Windows 11's built-in `LiveCaptions.exe` via UI Automation (`IUIAutomation` reading `CaptionsTextBlock`) with zero extra model size and 0% CPU sleep when disabled. Live speech captions render in the floating glass bar beneath the notch (displays a helpful toast on Windows 10 if unsupported).

### TR — Canlı Senkronize Şarkı Sözleri & Windows 11 Canlı Altyazı Köprüsü
- **Canlı Senkronize Şarkı Sözleri (`src/lyrics.rs`, `src/renderer.rs`, `src/renderer_pages.rs`):** API anahtarsız ve ek bağımlılık olmadan doğrudan Windows `WinHttp` ile çalışan `LRCLIB` (`https://lrclib.net`) motoru eklendi. 48 şarkılık bellek içi önbellek, `(Official Video)` gibi başlık gürültüsü temizleme, `/api/get` + `/api/search` yedek arama ve hem zaman senkronlu `.lrc` hem düz metin desteği sunar.
- **Medya Sekmesi `Sözler` Görünümü & Tıkla-Atla:** Medya sekmesi alt şeridine **`Sözler`** butonu eklendi. Senkronlu herhangi bir satıra tıklandığında şarkı anında o saniyeye sarılır. Sözler açıkken çentik daraltıldığında aktif satır çentiğin hemen altında yüzen cam şeritte gösterilir.
- **Windows 11 Canlı Altyazı Köprüsü (`src/captions.rs`):** Medya sekmesi alt şeridine eklenen **`CC`** butonu, ek model indirmeden Windows 11'in yerleşik `LiveCaptions.exe` aracına UI Automation (`IUIAutomation` → `CaptionsTextBlock`) ile bağlanır ve kapalıyken `%0` CPU'da uyur. Canlı konuşma altyazıları çentiğin altındaki yüzen cam şeritte akar (Windows 10'da desteklenmediğine dair bildirim gösterir).

---

## [v2.0.0] - 2026-12-15

### ENG — Major Stable Release (v2.0)
- **Live AC ↔ Battery Auto-Eco Automation (`src/main.rs`):** When **Auto Bat Eco** is enabled in the **Thermal** tab, unplugging your laptop automatically switches to **Efficiency + 60 FPS** with a HUD toast, and plugging back in restores **Balanced + Native Hz**.
- **Live Connected Devices Summary (`src/hud.rs`, `src/renderer_pages.rs`):** Added a real-time **`Live: X BT · Y USB`** counter pill directly inside **Settings → Devices** alongside the persistent connection history log.
- **Complete v2.0 Feature Set:** 11 modular reorderable tabs (Media, Clock & Weather, Audio & 5-Band EQ, Clipboard History + Live Search + Auto-Paste, OLE File Shelf + Region Snip + Color Picker, System Monitor + 1-Click RAM Trim + Right-Click Recycle Bin, App Vault, Power & Shutdown Timer, Searchable Notifications, Multi-Engine Console, and Driverless Performance & Thermal Control), per-monitor hardware VSync (`60–360 Hz`), native Apple AirPods/Beats BLE + USB/Bluetooth separation, In-App DevTools & Crash Reporter, and full Security Hardening (DLL hijacking lock, ShellExecute URL allowlist, downgrade-proof SHA-256 Self-Updater, PII redaction).
- **Updated HD Showcase Media:** Refreshed `README.md` showcase video & screenshots for `v2.0.0`.

### TR — Büyük Kararlı Sürüm (v2.0)
- **Canlı Priz ↔ Pil Oto Eco Otomasyonu (`src/main.rs`):** **Termal** sekmesinde **Pilde Oto Eco** açıkken laptop prizden çekildiği anda otomatik **Güç Verimliliği + 60 FPS** moduna geçer ve bildirim verir; prize takıldığında **Dengeli + Tam Hz** moduna döner.
- **Canlı Bağlı Cihaz Özeti (`src/hud.rs`, `src/renderer_pages.rs`):** **Ayarlar → Cihazlar** sekmesinin üst şeridine o an aktif bağlı cihaz sayısını gösteren canlı **`Bağlı: X BT · Y USB`** göstergesi eklendi.
- **Tamamlanmış v2.0 Özellik Paketi:** 11 modüler ve sıralanabilir sekme (Medya, Saat & Hava Durumu, Ses & 5-Bant EQ, Aranabilir Pano & Otomatik Yapıştırma, OLE Dosya Rafı & Snip & Renk Seçici, Sistem İzleyici & Tek Tık RAM Boşaltma & Sağ Tık Geri Dönüşüm Kutusu, Uygulama Kasası, Güç & Zamanlı Kapatma, Bildirim Merkezi, Çoklu Motorlu Konsol ve Sürücüsüz Termal/Performans Paneli), monitöre özel donanımsal VSync (`60–360 Hz`), yerel Apple AirPods/Beats BLE + USB/Bluetooth ayrımı, uygulama içi DevTools & Bug Raporlayıcı ve tam Güvenlik Sertleştirmesi.
- **Güncel HD Vitrin Medyası:** `v2.0.0` için yenilenmiş HD tanıtım videosu ve güncel ekran görüntüleri.

---

## [v1.13.0] - 2026-12-15

### ENG — Security Hardening
- **DLL Hijacking Hardening (`src/main.rs`):** Added `SetDllDirectoryW("")` alongside `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` at startup to strip the current working directory from the Windows DLL search path.
- **Command & URL Injection Elimination (`src/logger.rs`, `src/updater.rs`):** Removed `cmd.exe /C start` and unchecked `explorer.exe` URL launches in favor of direct Win32 `ShellExecuteW` gated by a strict `https://github.com/Airbench/AirNotch/` allowlist.
- **Self-Updater Supply-Chain Hardening (`src/updater.rs`):** Enforced strict `vX.Y.Z` tag format validation (blocking path traversal/query injection), in-updater downgrade protection, and constant-time SHA-256 verification.
- **Automatic PII & Token Redaction (`src/logger.rs`):** Diagnostic bug reports (`Copy Log` / `Report Bug`) now automatically mask local Windows usernames (`\Users\<USER>`) and common API/GitHub token prefixes (`ghp_`, `github_pat_`, `AIza`, `Bearer`) before leaving the machine.

### TR — Güvenlik Sertleştirmesi
- **DLL Hijacking Koruması (`src/main.rs`):** Uygulama başlangıcında `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` yanına `SetDllDirectoryW("")` eklenerek mevcut çalışma dizini DLL arama yolundan tamamen çıkarıldı.
- **Komut & URL Enjeksiyon Koruması (`src/logger.rs`, `src/updater.rs`):** `cmd.exe /C start` ve kontrolsüz URL açma kaldırılıp, yalnızca `https://github.com/Airbench/AirNotch/` beyaz listesini kabul eden doğrudan `ShellExecuteW` çağrısına geçildi.
- **Self-Updater Tedarik Zinciri Sertleştirmesi (`src/updater.rs`):** Sıkı `vX.Y.Z` etiket doğrulaması (path traversal/enjeksiyon engeli), sürüm düşürme (downgrade) koruması ve sabit-zamanlı (constant-time) SHA-256 doğrulaması eklendi.
- **Otomatik Kişisel Veri & Token Maskeleme (`src/logger.rs`):** Tanılama raporları (`Kopyala` / `Bug Bildir`) panoya kopyalanmadan veya GitHub'a açılmadan önce Windows kullanıcı adlarını (`\Users\<USER>`) ve olası API/GitHub token'larını (`ghp_`, `github_pat_`, `AIza`, `Bearer`) otomatik maskeler.

---

## [v1.12.1] - 2026-12-15

### ENG — Fixed
- **Devices Tab Timestamp Wrapping & Badge Spacing (`src/renderer_pages.rs`):** Switched the right-side timestamp in **Settings → Devices** to compact single-line `artist_format` (`96 px` column) and widened the `USB / BT` transport badge to `34 px` (`row_h = 26 px`) so dates/times never wrap onto two lines or collide between rows.

### TR — Düzeltilenler
- **Cihazlar Sekmesi Tarih-Saat Taşması ve Rozet Genişliği (`src/renderer_pages.rs`):** **Ayarlar → Cihazlar** geçmiş listesindeki sağ tarih-saat sütunu tek satırlık net `artist_format` yazı tipine geçirildi ve `USB / BT` rozeti ferahlatılarak satırlar arası üst üste binme tamamen giderildi.

---

## [v1.12.0] - 2026-12-15

### ENG — Added
- **New Modular Tab #11 — Performance & Thermal (`src/sysmon.rs`, `src/icons.rs`, `src/renderer_pages.rs`):** Added a dedicated fan-icon **Thermal / Performance** tab (reorderable & toggleable in *Settings → Tabs*) with zero third-party kernel drivers (100% BYOVD-free, Medium Integrity, Anti-Cheat safe):
  - **Live GPU Thermal, Fan %, Power (W) & Clock (MHz) Telemetry:** Extended `nvml.dll` polling to show live GPU temperature, fan speed %, wattage, and graphics clock alongside CPU/RAM load.
  - **Dual-Layer Power Mode + OEM Lock Detection:** Switches Windows Overlay power modes (`Quiet / Eco · Balanced · Performance`) with automatic fallback to classic Windows Power Schemes (`powercfg /setactive`), and notifies cleanly when power policy is managed by an OEM hub.
  - **Cooling Policy & CPU Max Cap:** 1-click toggle between **Active Fan (Max Cooling)** and **Passive (Quiet Fan)** cooling policy (`SYSCOOLPOL`), plus **CPU Max Cap (`60% · 80% · 99% No Turbo · 100%`)** (`PROCTHROTTLEMAX`) to instantly cut laptop heat & fan noise.
  - **Auto Battery Eco + ⚡ Game Boost + OEM Hub Shortcut:** Includes an **Auto Bat Eco** toggle, a 1-click **⚡ Game Boost** action (trims background RAM + activates Performance + Active Fan + 100% CPU), and a direct shortcut to your detected OEM Control Hub (OMEN Gaming Hub, Vantage, Armoury Crate, MSI Center, etc.).

### TR — Eklenenler
- **Yeni 11. Modüler Sekme — Performans & Termal (`src/sysmon.rs`, `src/icons.rs`, `src/renderer_pages.rs`):** Üst sekme çubuğuna fan ikonlu yeni **Termal / Performans** sekmesi eklendi (*Ayarlar → Sekmeler*'den sıralanıp açılıp kapatılabilir; sıfır 3. parti sürücü / BYOVD yok, Anti-Cheat ve Defender ile %100 uyumlu):
  - **Canlı GPU Sıcaklık, Fan %, Güç (W) & Saat (MHz) Telemetrisi:** `nvml.dll` üzerinden canlı GPU sıcaklığı, fan yüzdesi, anlık Watt tüketimi ve MHz hızı.
  - **Çift Katmanlı Güç Modu + OEM Kilit Algılama:** *Sessiz / Eco · Dengeli · Performans* geçişleri hem Windows Overlay hem de klasik güç planı (`powercfg`) yedeğiyle çalışır; OEM uygulaması kilitliyse kullanıcıyı bilgilendirir.
  - **Soğutma İlkesi & CPU Tavan Limiti:** Tek tıkla **Etkin Fan (Hızlı Soğutma)** / **Pasif (Sessiz Fan)** (`SYSCOOLPOL`) ve **CPU Tavan (`%60 · %80 · %99 Turbo ✕ · %100`)** (`PROCTHROTTLEMAX`) ile laptop sıcaklığını ve fan sesini anında düşürme.
  - **Pilde Oto Eco + ⚡ Oyun Boost + OEM Merkezi:** **Pilde Oto Eco** anahtarı, tek tıkla RAM boşaltıp Performans + Etkin Fan açan **⚡ Oyun Boost** ve algılanan üretici kontrol merkezine (OMEN Hub, Vantage, Armoury Crate vb.) doğrudan kısayol.

---

## [v1.11.3] - 2026-12-15

### ENG — Fixed
- **Debug HUD Pill Width (`src/renderer.rs`):** Widened the floating Debug HUD pill to `342 × 20` so `DEV · Hz · FPS · ERR · WRN · vX.Y.Z` fits comfortably on a single crisp line with generous horizontal padding.

### TR — Düzeltilenler
- **Debug HUD Şerit Genişliği (`src/renderer.rs`):** Yüzen Debug HUD hapı `342 × 20` boyutuna genişletilerek `DEV · Hz · FPS · ERR · WRN · vX.Y.Z` metninin kenarlardan taşmadan tek satırda net görünmesi sağlandı.

---

## [v1.11.2] - 2026-12-15

### ENG — Fixed
- **Debug HUD Overlay Positioning & Single-Line Pill (`src/renderer.rs`):** Moved the **Debug HUD** (`DEV · Hz · FPS · ERR · WRN · vX.Y.Z`) into a dedicated floating `272 × 18` glass pill positioned cleanly *below* the notch (`top + h + 4 px`) and extended `pill_physical_rect()` when active—eliminating overlap with footer buttons and preventing text wrapping.

### TR — Düzeltilenler
- **Debug HUD Konumu ve Tek Satır Düzeni Düzeltildi (`src/renderer.rs`):** **Debug HUD** katmanı (`DEV · Hz · FPS · ERR · WRN · vX.Y.Z`) artık çentiğin içindeki alt butonların üstüne binmeden, çentiğin hemen *altında* (`272 × 18`) yüzen tek satırlık temiz bir cam hap olarak konumlanıyor.

---

## [v1.11.1] - 2026-12-15

### ENG — Fixed
- **90% Scale Display Settings Overlap (`src/renderer_pages.rs`):** Made the **Settings → Display** monitor map, row heights, gaps, and scale pill labels dynamically responsive to `rh` / `rw` so `Small 90%`, `Normal 100%`, and `Large 110%` never wrap text onto two lines or overlap the Refresh Rate and Horizontal Offset rows.
- **Full-Screen Horizontal Positioning (`src/main.rs`, `src/renderer.rs`, `src/config.rs`):** Horizontal Offset (`-100%` to `+100%`) now moves the actual Win32 window across the entire monitor width (all the way to the left and right edges without clipping) instead of being trapped inside the central `±120 px` canvas window.

### TR — Düzeltilenler
- **Küçük %90 Ölçekte Yazı ve Satır Çakışması Düzeltildi (`src/renderer_pages.rs`):** **Ayarlar → Ekran** sayfasındaki harita yüksekliği, satır aralıkları ve ölçek buton etiketleri pencere boyutuna dinamik uyarlandı; artık `%90`, `%100` ve `%110` ölçeklerinin hiçbirinde yazılar iki satıra kırılmaz ve *Kare Hızı / Yatay Konum* satırları üst üste binmez.
- **Tam Ekran Genişliğinde Yatay Hizalama (`src/main.rs`, `src/renderer.rs`, `src/config.rs`):** *Yatay Konum* sürgüsü artık çentiği sadece ortadaki `±120 px` alanla sınırlamak yerine gerçek Win32 penceresini monitörün **en solundan en sağına kadar (`-100%..+100%`)** sorunsuz taşır.

---

## [v1.11.0] - 2026-12-15

### ENG — Fixed & Added
- **Fixed Settings Crash (`src/renderer.rs`, `src/renderer_pages.rs`):** Replaced the fixed-size `[_; 6]` `settings_subtab_rects` array with a dynamic `Vec` so opening Settings with 7+ sidebar categories never panics with index-out-of-bounds.
- **In-App DevTools Console, Debug HUD Overlay & Bug Reporter (`src/logger.rs`, `src/renderer_pages.rs`, `src/renderer.rs`):**
  - Added an in-memory live ring-buffer logger (last 250 `INFO / WARN / ERROR / CRASH` events) plus automatic previous-session crash detection with a startup HUD alert toast.
  - Added a new **Settings → DevTools** (`Tanılama`) tab with **`All · Err (N) · Warn (N)`** filter pills, scrollable color-coded live log stream, optional **Debug HUD** overlay strip (`DEV · Hz · FPS · ERR · WRN · vX.Y.Z`), one-click **Copy Log** diagnostic report, **Report Bug** (pre-filled GitHub Issue link), and **Clear**.

### TR — Düzeltilenler & Eklenenler
- **Ayarlar Çökme Hatası Düzeltildi (`src/renderer.rs`, `src/renderer_pages.rs`):** Sabit 6 elemanlı `settings_subtab_rects` dizisi dinamik `Vec` yapısına çevrilerek 7+ kategoriyle Ayarlar açıldığında oluşan `index out of bounds` çökmesi kökten giderildi.
- **Uygulama İçi DevTools Konsolu, Debug HUD & Hata Raporlayıcı (`src/logger.rs`, `src/renderer_pages.rs`, `src/renderer.rs`):**
  - Bellekte canlı son 250 `INFO / WARN / ERROR / CRASH` kaydını tutan motor ve önceki oturumda çökme olduysa açılışta uyaran otomatik çökme algılayıcı eklendi.
  - **Ayarlar → Tanılama (`DevTools`)** sekmesi eklendi: **`Tümü · Hata (N) · Uyarı (N)`** filtreleri, renk kodlu kaydırılabilir canlı log konsolu, isteğe bağlı **Debug HUD** performans/hata katmanı (`DEV · Hz · FPS · ERR · WRN`), tek tıkla **`Kopyala`** (tam tanılama raporu), **`Bug Bildir`** (hazır dolu GitHub Issue açar) ve **`Temizle`**.

---

## [v1.10.0] - 2026-12-15

### ENG — Added
- **USB vs. Bluetooth Transport Separation & USB Pop-up Card (`src/devices.rs`, `src/hud.rs`, `src/renderer.rs`):** AirNotch now distinguishes wired/2.4 GHz **USB** peripherals (headsets, mice, keyboards, dongles, phones/tablets, removable drives via `cfgmgr32.dll` + instant `WM_DEVICECHANGE`) from wireless **Bluetooth (`BT`)** devices, displaying a dedicated emerald/coral **`USB` badge pop-up card** whenever a USB device connects or disconnects.
- **Persistent Device Connection History (`%LOCALAPPDATA%\AirNotch\device_history.json`):** Every Bluetooth and USB connect/disconnect event is permanently stored on disk (up to 500 events, surviving app restarts and reboots until manually cleared) with transport badge (`BT` / `USB`), exact local date & time, optional battery %, and automatically calculated **connected session duration** on disconnect.
- **Settings → Devices Tab (`src/renderer_pages.rs`):** Added a new **Devices** category in the scrollable Settings sidebar featuring **`All · BT · USB`** filter pills, a **`USB Pop-up`** on/off toggle, a scrollable persistent event log, one-click **Export CSV** to Desktop, and a manual **Clear** button.

### TR — Eklenenler
- **USB / Bluetooth Ayrımı & USB Bağlantı Kartı (`src/devices.rs`, `src/hud.rs`, `src/renderer.rs`):** AirNotch artık kablolu/2.4 GHz **USB** cihazları (kulaklık, fare, klavye, dongle, telefon/tablet ve flash bellekler — `cfgmgr32.dll` + anlık `WM_DEVICECHANGE`) ile kablosuz **Bluetooth (`BT`)** cihazları net biçimde ayırır; bir USB cihazı takıldığında veya çıkarıldığında zümrüt/kırmızı **`USB` rozetli bildirim kartı** gösterir.
- **Kalıcı Cihaz Bağlantı Geçmişi (`%LOCALAPPDATA%\AirNotch\device_history.json`):** Tüm Bluetooth ve USB bağlanma/çıkma olayları diskte kalıcı olarak saklanır (son 500 kayıt — uygulama kapansa veya PC yeniden başlasa bile sen silmedikçe silinmez); her kayıtta `BT` / `USB` rozeti, tam tarih-saat, varsa pil % ve çıkış olaylarında otomatik hesaplanan **bağlı kalma süresi** yer alır.
- **Ayarlar → Cihazlar Sekmesi (`src/renderer_pages.rs`):** Kaydırılabilir Ayarlar sol menüsüne yeni **Cihazlar** sekmesi eklendi: **`Tümü · BT · USB`** filtre butonları, **`USB Kartı`** aç/kapa anahtarı, kaydırılabilir kalıcı geçmiş listesi, Masaüstü'ne **`Dışa Aktar` (.csv)** ve manuel **`Temizle`** butonu.

---

## [v1.9.0] - 2026-12-15

### ENG — Added & Fixed
- **Per-Monitor Hardware VSync & Zero-Judder High-Refresh Engine (`src/vsync.rs`):** Replaced the fixed `SetTimer` loop (which caused 2–3 frame VBlank judder on **165 Hz** monitors) with a dedicated per-monitor `IDXGIOutput::WaitForVBlank()` pacer + `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` fallback. Animations now lock cleanly to **60 / 75 / 120 / 144 / 165 / 240 / 360 Hz** on whichever monitor AirNotch occupies (including mixed-refresh multi-monitor setups like **60 Hz + 144/165 Hz**), while sleeping at **0% CPU** when idle.
- **Display Settings — Refresh Rate & Battery Saver 60 FPS (`Settings → Display`):** Added live per-monitor Hz labels on the interactive monitor map (`1 · 1920×1080 · 165Hz`), a **Refresh Rate** selector (**Auto · Hz** / **60** / **120**), and a **Battery 60 FPS (`Bat 60`)** toggle that automatically caps laptop animations to 60 FPS on battery and restores full native Hz when plugged in.
- **One-Click RAM Trim (`src/sysmon.rs`, `src/icons.rs`):** Added a dedicated RAM stick icon next to the Trash button in the **System** tab footer that safely trims background process working sets (`EmptyWorkingSet` / `SetProcessWorkingSetSize`) and reports freed MB live.
- **Right-Click Empty Recycle Bin (`src/sysmon.rs`):** Right-clicking the **Trash** button in the **System** tab now silently empties the Windows Recycle Bin (`SHEmptyRecycleBinW`) and reports freed space, while left-clicking continues to clean `%TEMP%` (with a live hover hint).

### TR — Eklenenler & Düzeltmeler
- **Monitöre Özel Donanımsal VSync & Sıfır Kasma Motoru (`src/vsync.rs`):** **165 Hz** ekranlarda 2–3 kare VBlank zıplaması (judder) yaratan sabit `SetTimer` döngüsü kaldırılıp, AirNotch'un bulunduğu monitöre özel `IDXGIOutput::WaitForVBlank()` + `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` yedekli zamanlayıcıya geçildi. Animasyonlar artık **60 / 75 / 120 / 144 / 165 / 240 / 360 Hz** tüm ekranlarda ve karma çift monitörlerde (**60 Hz + 144/165 Hz**) monitör değiştikçe anında o ekranın gerçek hızına kilitlenip yağ gibi akar; boşta yine **%0 CPU** ile uyur.
- **Ekran Ayarları — Kare Hızı & Pilde 60 FPS (`Ayarlar → Ekran`):** Etkileşimli monitör haritasına canlı Hz etiketleri (`1 · 1920×1080 · 165Hz`), **Kare Hızı** seçici (**Oto · Hz** / **60** / **120**) ve laptop pildeyken otomatik 60 FPS'e düşüp prizde tam Hz'e dönen **Pilde 60** anahtarı eklendi.
- **Tek Tık RAM Boşaltma (`src/sysmon.rs`, `src/icons.rs`):** **Sistem** sekmesinin alt şeridine, çöp kutusunun hemen yanına yeni RAM ikonu eklendi; tıklayınca arka plan işlemlerinin fazla çalışma belleğini güvenle boşaltır (`EmptyWorkingSet`) ve serbest kalan MB miktarını canlı gösterir.
- **Sağ Tıkla Geri Dönüşüm Kutusunu Boşaltma (`src/sysmon.rs`):** **Sistem** sekmesindeki **Çöp Kutusu** ikonuna **sol tık** `%TEMP%` temizlerken, **sağ tık** artık Windows Geri Dönüşüm Kutusu'nu sessizce boşaltır (`SHEmptyRecycleBinW`) ve boşaltılan alanı gösterir (üzerine gelince sol altta ipucu çıkar).

---

## [v1.8.0] - 2026-12-13

### ENG — Added
- **Native Apple AirPods & Beats BLE Battery Decoder (`src/airpods.rs`):** Zero-dependency passive WinRT `BluetoothLEAdvertisementWatcher` that decodes Apple Continuity Proximity Pairing (`CompanyId = 0x004C`, Type `0x07`) packets for AirPods (1/2/3/4), AirPods Pro (1/2/USB-C), AirPods Max, and Beats headphones/earbuds—displaying live **Left (`L %`), Right (`R %`), Charging Case (`Case %`)**, and charging bolt (`⚡`) telemetry inside the animated AirPods pop-up card as well as the Audio & System tabs.

### TR — Eklenenler
- **Yerel Apple AirPods & Beats BLE Pil Çözücüsü (`src/airpods.rs`):** Sıfır bağımlılıklı pasif WinRT `BluetoothLEAdvertisementWatcher` ile AirPods (1/2/3/4), AirPods Pro (1/2/USB-C), AirPods Max ve Beats kulaklıkların Apple Continuity Proximity Pairing (`CompanyId = 0x004C`, Type `0x07`) yayınlarını çözer; canlı **Sol (`L %`), Sağ (`R %`), Şarj Kutusu (`Kutu %`)** ve şarj simgesi (`⚡`) bilgilerini animasyonlu açılır kartta, Ses ve Sistem sekmelerinde gösterir.

---

## [v1.7.0] - 2026-12-13

### ENG — Added
- **Full Peripheral Silhouette Suite (`src/icons.rs`, `src/hud.rs`, `src/renderer.rs`):** Added dedicated crisp vector silhouettes for **Wireless Mice** (e.g. Fevell Z1, Logitech MX/G Pro, Razer), **Keyboards** (Keychron, MX Keys, RK), **Gamepads** (Xbox, DualSense, DualShock, 8BitDo), **Smartphones**, **Tablets**, and **Smartwatches** alongside Earbuds, Over-Ear Headphones, and Speakers in the animated Bluetooth pop-up card.
- **System Tab Live Bluetooth Battery Strip:** Connected Bluetooth devices reporting battery (such as wireless earbuds + wireless mouse simultaneously) now appear as color-coded miniature battery pills (with device-specific icons) right inside the **System** tab footer.
- **Automated Bilingual Release Notes (`.github/workflows/release.yml`):** Every new GitHub Release now automatically extracts and publishes its full structured `CHANGELOG.md` notes plus verified `SHA-256` hash.

### TR — Eklenenler
- **Tam Çevre Birimi Silüet Paketi (`src/icons.rs`, `src/hud.rs`, `src/renderer.rs`):** Animasyonlu Bluetooth açılır kartına Kulak İçi, Kulak Üstü ve Hoparlör yanında **Kablosuz Fare** (Fevell Z1, Logitech MX/G Pro, Razer vb.), **Klavye** (Keychron, MX Keys, RK), **Oyun Kolu** (Xbox, DualSense, DualShock, 8BitDo), **Akıllı Telefon**, **Tablet** ve **Akıllı Saat** vektör silüetleri eklendi.
- **Sistem Sekmesi Canlı Bluetooth Pil Şeridi:** Pil bilgisi bildiren bağlı Bluetooth cihazları (ör. aynı anda kablosuz kulaklık + kablosuz fare) artık **Sistem** sekmesinin alt kısmında cihaza özel ikonlu, renk kodlu pil rozetleri olarak canlı görünür.
- **Otomatik Çift Dilli Sürüm Notları (`.github/workflows/release.yml`):** Her yeni GitHub Release artık `CHANGELOG.md` içindeki eksiksiz EN/TR sürüm notlarını ve doğrulanmış `SHA-256` özetini otomatik olarak yayınlar.

---

## [v1.6.1] - 2026-12-13

### ENG — Fixed
- **Instant Bluetooth Headphone Pop-up Card Trigger:** Fixed Windows 11 Bluetooth audio connect detection so switching audio output to any Bluetooth earbuds/headphones immediately launches the large animated AirPods/Galaxy Buds pop-up card (with live `cfgmgr32.dll` PnP battery + switched volume % and volume-HUD stomp protection), instead of waiting for WinRT AEP polling or showing the plain audio strip.

### TR — Düzeltilenler
- **Anında Bluetooth Kulaklık Açılır Kart Tetiklemesi:** Windows 11 Bluetooth ses çıkışı algılaması düzeltildi; ses çıkışı herhangi bir Bluetooth kulaklığa geçtiği anda WinRT sorgusunu beklemeden veya düz ses şeridi göstermeden doğrudan büyük animasyonlu AirPods/Galaxy Buds açılır kartı (canlı `cfgmgr32.dll` PnP pili + bağlanma ses % ve ses HUD çakışma korumasıyla) açılır.

---

## [v1.6.0] - 2026-12-13

### ENG — Added
- **Large Animated AirPods / Galaxy Buds Pop-up Card (`336 × 108`):** When a Bluetooth headset/earbuds connects, the notch smoothly expands into an animated connection card featuring a gently levitating hardware silhouette (TWS Earbuds with `L / R` badges, Over-Ear Headphones, or Speaker) inside a breathing spotlight halo, a live connected **Volume %** mini-bar (amber warning above 80%), and a large 44 px circular **Battery Ring** (`70%`).
- **Automatic Bluetooth Low-Battery Alert (`≤ 20%`):** Automatically pops a coral-red low-battery card once per session when your connected Bluetooth earbuds or headset drops to 20% or below.

### TR — Eklenenler
- **Büyük Animasyonlu AirPods / Galaxy Buds Açılır Kartı (`336 × 108`):** Bluetooth kulaklık bağlandığında çentik yumuşakça genişleyerek nefes alan ışık halesi içinde süzülen cihaz silüeti (`L / R` rozetli TWS kulaklık, kulak üstü veya hoparlör), canlı **Bağlantı Sesi %** çubuğu (%80 üstü sarı uyarı) ve 44 px dairesel **Pil Halkası** (`%70`) gösterir.
- **Otomatik Düşük Pil Uyarısı (`≤ %20`):** Bağlı Bluetooth kulaklığınızın şarjı %20 veya altına düştüğünde oturum başına bir kez mercan-kırmızı düşük pil kartı otomatik olarak belirir.

---

## [v1.5.1] - 2026-12-13

### ENG — Improved
- **Device-Specific Bluetooth Silhouette, Connect Volume & Audio Tab Name+Battery:**
  - Added crisp vector **TWS Earbuds** (`draw_earbuds_icon`), **Over-Ear Headphones**, and **Speaker** silhouettes automatically matched to your Bluetooth device (e.g. TECNO Sonic, AirPods, Galaxy Buds, Sony WH/WF, JBL).
  - The Bluetooth connect HUD now displays the **connected output volume (`Vol XX%`)** with an amber safety highlight above 80% alongside the live circular battery ring (with an automatic 1.1s follow-up refresh).
  - The **Audio** tab now displays the matching headphone's silhouette and live battery percentage (`80%`) directly alongside its name in both the output bar and multi-device picker.

### TR — İyileştirilenler
- **Cihaza Özel Bluetooth Silüeti, Bağlantı Sesi ve Ses Sekmesinde İsim+Pil:**
  - Bluetooth cihazınıza (TECNO Sonic, AirPods, Galaxy Buds, Sony WH/WF, JBL vb.) otomatik eşleşen keskin vektör **TWS Kulak İçi**, **Kulak Üstü** ve **Hoparlör** silüetleri eklendi.
  - Bluetooth bağlantı HUD'ı artık dairesel pil halkasının yanında **bağlandığı anki ses düzeyini (`Ses %XX`)** (%80 üstünde sarı güvenlik uyarısıyla) gösterir ve 1.1 sn sonra otomatik tazeleme yapar.
  - **Ses** sekmesinde hem aktif çıkış çubuğunda hem de çoklu cihaz seçicide kulaklık silüeti ve canlı şarj yüzdesi (`%80`) doğrudan cihaz adının yanında gösterilir.

---

## [v1.5.0] - 2026-12-13

### ENG — Added
- **AirPods-Style Bluetooth Connect/Disconnect HUD & Live Battery Ring (`src/hud.rs`, `src/renderer.rs`):** Added native dynamic `cfgmgr32.dll` PnP battery reading (`DEVPKEY_Bluetooth_Battery`) matched by MAC address & friendly name so Windows Bluetooth headphones, speakers, mice, and controllers display a real-time circular battery ring HUD on connect, a clean bilingual disconnect HUD, and a persistent **`BT XX%`** battery badge inside the **Audio** tab.

### TR — Eklenenler
- **AirPods Tarzı Bluetooth Bağlantı/Kopma HUD'ı ve Canlı Pil Halkası (`src/hud.rs`, `src/renderer.rs`):** MAC adresi ve cihaz adıyla eşleşen yerel dinamik `cfgmgr32.dll` PnP pil okuyucusu (`DEVPKEY_Bluetooth_Battery`) eklendi; Windows Bluetooth kulaklık, hoparlör, fare ve kontrolcüler bağlandığında canlı dairesel pil halkası HUD'ı, koptuğunda çift dilli bildirim ve **Ses** sekmesinde kalıcı **`BT XX%`** rozeti gösterir.

---

## [v1.4.1] - 2026-12-13

### ENG — Fixed
- **Scrollable Settings Sidebar:** Added a clipped scrollable viewport, sleek 3px vertical scrollbar thumb, mouse-wheel scrolling, and a clickable `▼ / ▲` scroll bar to the Settings left sidebar so category tabs never overlap with the `v1.4.x` update pill at the bottom.

### TR — Düzeltilenler
- **Kaydırılabilir Ayarlar Sol Menüsü:** Ayarlar sol kenar çubuğuna kırpılmış kaydırılabilir alan, ince 3px kaydırma çubuğu, fare tekerleği desteği ve tıklanabilir `▼ / ▲` kaydırma şeridi eklendi; böylece kategori sekmeleri (`Sekmeler`) alttaki sürüm/güncelleme hapıyla artık asla üst üste binmez.

---

## [v1.4.0] - 2026-12-13

### ENG — Added
- **1-Click SHA-256 Verified Self-Updater (`src/updater.rs`):** AirNotch can now download the latest `airnotch-windows-x64.exe` and `SHA256SUMS.txt` directly from GitHub Releases over native `WinHttp`, verify the binary with a built-in pure-Rust FIPS 180-4 SHA-256 check, safely swap the running executable (`.old` cleanup on next boot), and automatically restart into the new version without opening a browser.
- **Visible Update Notifications & Manual Check:** Added a glowing emerald notification dot (`●`) on the Settings gear icon, an automatic startup HUD toast when a newer version is detected, and a permanent **Version / 1-Click Update (`↑ Update`)** pill in the Settings sidebar (with manual refresh).

### TR — Eklenenler
- **Tek Tıkla SHA-256 Doğrulamalı Otomatik Güncelleyici (`src/updater.rs`):** AirNotch artık tarayıcı açmadan yerel `WinHttp` üzerinden en son `airnotch-windows-x64.exe` ve `SHA256SUMS.txt` dosyalarını indirir, yerleşik saf Rust FIPS 180-4 SHA-256 doğrulamasından geçirir, çalışan `.exe`'yi güvenle değiştirip (`.old` temizliğiyle) yeni sürüme otomatik yeniden başlar.
- **Görünür Güncelleme Bildirimleri ve Manuel Kontrol:** Ayarlar dişli ikonuna parlayan zümrüt bildirim noktası (`●`), açılışta yeni sürüm algılandığında HUD bildirimi ve Ayarlar kenar çubuğuna kalıcı **Sürüm / Tek Tıkla Güncelle (`↑ Güncelle`)** hapı eklendi.

---

## [v1.3.1] - 2026-12-13

### ENG — Improved
- **Native Direct2D In-Notch Vault Right-Click Menus:** Replaced the classic white Win32 popup menu with two theme-matched, zero-focus-loss Direct2D in-notch menu styles selectable in **Settings → General (`Vault Right-Click Menu`)**:
  - **Action Bar:** Highlights the selected icon and transforms the Vault footer into frosted glass action pills (`Admin / Folder / Remove / ×`).
  - **Glass Card:** Renders a dark frosted floating popover card clamped neatly inside the notch bounds with hover highlights and coral-red remove action.

### TR — İyileştirilenler
- **Yerel Direct2D Çentik İçi Kasa Sağ Tık Menüleri:** Klasik beyaz Win32 sağ tık menüsü kaldırılarak **Ayarlar → Genel (`Kasa Sağ Tık Menüsü`)** üzerinden seçilebilen, temaya uyumlu ve odak çalmayan iki yeni Direct2D çentik içi menü stili eklendi:
  - **Aksiyon Şeridi:** Seçili ikonu vurgular ve Kasa alt çubuğunu buzlu cam aksiyon haplarına (`Yönetici / Konum / Kaldır / ×`) dönüştürür.
  - **Koyu Cam Kart:** Çentik sınırlarına tam oturan koyu buzlu cam açılır kart içinde üzerine gelme vurguları ve kırmızı kaldırma eylemi sunar.

---

## [v1.3.0] - 2026-12-13

### ENG — Added
- **App Vault Right-Click Menu, Folders & Web Links:** Right-click any App Vault item for context actions (*Run as Administrator*, *Open File Location*, *Copy URL*, *Remove*); drop folders directly onto the Vault, or click **`+ URL`** to pin any website (auto-detects URLs in clipboard or opens an inline input bar with vector globe badge).
- **Clipboard Instant Search & Auto-Paste:** Added a live search bar inside the Clipboard tab to filter copied text & `#HEX` entries in real time; clicking any entry copies it and automatically restores focus & pastes (`Ctrl+V`) into your previous active window.
- **Native Region Screenshot (`Snip`) & Quick Color Picker (`Pick`):** Added 1-click **Capture Region Snip** (`src/snip.rs` — fullscreen dimmed Win32 overlay with live `W × H` pixel badge, `Esc` cancel, automatic `CF_DIB` clipboard copy + lossless PNG staged straight into File Shelf) and 1-click **Color Picker (`#HEX`)** shortcuts in both the Clipboard and File Shelf tabs.

### TR — Eklenenler
- **Uygulama Kasası Sağ Tık Menüsü, Klasörler ve Web Linkleri:** Kasadaki herhangi bir öğeye sağ tıklayarak *Yönetici olarak çalıştır*, *Dosya konumunu aç*, *URL kopyala* veya *Kaldır* işlemlerini yapın; klasörleri doğrudan sürükleyip bırakın ya da **`+ URL`** ile web sitelerini sabitleyin.
- **Pano Anında Arama ve Otomatik Yapıştırma:** Pano sekmesine kopyalanan metin ve `#HEX` renkleri gerçek zamanlı filtreleyen arama kutusu eklendi; herhangi bir kayda tıkladığınızda önceki aktif pencereye odağı geri döndürüp otomatik `Ctrl+V` ile yapıştırır.
- **Yerel Bölgesel Ekran Görüntüsü (`Ekran Al`) ve Hızlı Renk Seçici (`Renk Seç`):** Pano ve Dosya Rafı sekmelerine tek tıkla bölgesel ekran görüntüsü alma (`src/snip.rs` — canlı `G × Y` piksel rozeti, otomatik panoya kopyalama + Dosya Rafı'na kayıpsız PNG ekleme) ve `#HEX` renk seçici kısayolları eklendi.

---

## [v1.2.1] - 2026-12-13

### ENG
#### Added
- **App Vault Drag-and-Drop Reordering:** Drag and drop any pinned app icon inside the App Vault to reorder your shortcuts freely across rows, with live visual feedback and automatic persistence.

#### Fixed
- **Clean UWP / Microsoft Store Shortcut Icons:** Resolved `.lnk` target `ITEMIDLIST` (PIDL) via `IShellItemImageFactory` (64×64, `SIIGBF_ICONONLY`) with `SHGFI_PIDL` fallback so Microsoft Store / UWP shortcuts (e.g. WhatsApp) render crisp native app logos without the Windows shortcut arrow overlay.

### TR
#### Eklenenler
- **Uygulama Kasası Sürükle-Bırak Sıralama:** Uygulama Kasası içindeki sabitlenmiş uygulama ikonlarını satırlar arasında özgürce sürükleyip bırakarak sıralayın; değişiklikler anında kaydedilir.

#### Düzeltilenler
- **Temiz UWP / Microsoft Store Kısayol İkonları:** `.lnk` hedeflerinin `ITEMIDLIST` (PIDL) yapısı `IShellItemImageFactory` (64×64, `SIIGBF_ICONONLY`) ile çözülerek WhatsApp gibi Microsoft Store uygulamalarının Windows kısayol oku olmadan temiz yerel logolarıyla görünmesi sağlandı.

---

## [v1.2.0] - 2026-12-12

### ENG — Added
- **Silent GitHub Releases Update Checker (`src/updater.rs`):** Zero-dependency native `WinHttp` background check (8s after startup, every 12h) with non-intrusive feedback and 1-click Releases link in the system tray menu.
- **Additional Global Hotkey Preset:** Added `Alt + Shift + N` alongside `Alt + Space` and `Ctrl + Shift + D` for conflict-free toggling.
- **Scoop & WinGet Packaging:** Added self-hosted Scoop bucket (`bucket/airnotch.json` with `autoupdate`) and WinGet portable manifests (`packaging/winget/Airbench.AirNotch/`).
- **CI & Open-Source Polish:** Added GitHub Actions CI workflow (`ci.yml`), Community Standards (`CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, PR/Issue templates), Mermaid architecture diagram, and 1280×640 Social Preview card (`docs/social_preview.png`).

### TR — Eklenenler
- **Sessiz GitHub Releases Güncelleme Denetleyici (`src/updater.rs`):** Sıfır bağımlılıklı yerel `WinHttp` arka plan kontrolü (açılıştan 8 sn sonra, 12 saatte bir) ve sistem tepsisi menüsünde tek tıkla Releases bağlantısı eklendi.
- **Ek Global Kısayol Seçeneği:** Çakışmasız kullanım için `Alt + Space` ve `Ctrl + Shift + D` yanına `Alt + Shift + N` eklendi.
- **Scoop ve WinGet Paketleme:** Kendi kendini güncelleyen Scoop deposu (`bucket/airnotch.json`) ve WinGet taşınabilir paket manifestoları (`packaging/winget/Airbench.AirNotch/`) eklendi.
- **CI ve Açık Kaynak Altyapısı:** GitHub Actions CI iş akışı (`ci.yml`), topluluk standartları (`CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`), Mermaid mimari diyagramı ve 1280×640 sosyal önizleme kartı eklendi.

---

## [v1.1.1] - 2026-12-12

### ENG — Added
- Completed English & Turkish (`EN / TR`) localization across all 10 tabs, 6 Settings pages, 5-band Equalizer, Clock/Weather, Clipboard, App Vault, File Shelf Drop Actions (`Make ZIP`, `Copy Path`), and HUD notifications.
- Added dedicated **File Shelf & 1-Click Drop Actions** and **App Vault** documentation sections plus bilingual inline EN/TR feature tour GIFs in `README.md`.

### TR — Eklenenler
- 10 sekme, 6 Ayar sayfası, 5-bant Ekolayzer, Saat/Hava Durumu, Pano, Uygulama Kasası, Dosya Rafı Eylemleri (`ZIP Yap`, `Yolu Kopyala`) ve HUD bildirimlerinin tamamında İngilizce ve Türkçe (`EN / TR`) yerelleştirme tamamlandı.
- `README.md` içerisine özel **Dosya Rafı & Tek Tıkla Eylemler** ve **Uygulama Kasası** bölümleri ile çift dilli EN/TR tanıtım GIF'leri eklendi.

---

## [v1.1.0] - 2026-12-12

### ENG
#### Added
- Zero-dependency bilingual `EN / TR` localization (`src/i18n.rs`) with automatic Windows UI locale detection (`GetUserDefaultUILanguage`) and instant zero-restart switching (`Auto / EN / TR`) in Settings.

#### Fixed
- Fixed text wrapping overflow on the Settings `"Üzerine Gelince"` open-trigger pill and the Console `"+ Sabitle"` pin button.

### TR
#### Eklenenler
- Otomatik Windows arayüz dili algılama (`GetUserDefaultUILanguage`) ve Ayarlar içinden yeniden başlatmasız anında geçiş (`Oto / TR / EN`) sunan sıfır bağımlılıklı çift dilli yerelleştirme (`src/i18n.rs`) eklendi.

#### Düzeltilenler
- Ayarlar'daki `"Üzerine Gelince"` açılma yöntemi hapı ve Konsol'daki `"+ Sabitle"` düğmesindeki metin taşma sorunları giderildi.

---

## [v1.0.0] - 2026-12-12

### ENG — Added
- Initial public release of **AirNotch** — ~1.3 MB zero-dependency native Windows 10/11 notch & floating island utility written in Rust + Win32 + Direct2D.
- 10 reorderable modular tabs: Media (SMTC), Clock & Weather, Audio & 5-Band EQ, Clipboard History, OLE File Shelf & Drop Actions, System Monitor (CPU/NVML GPU/RAM/Disk/Battery), App Vault, Power & Sleep Timer, Notifications, and Multi-Engine Console (`= / PS / PY / JS`).
- 2-Column In-Notch Settings with 6 themes, 2-color custom gradient studio, screen eyedropper, clickable multi-monitor map, hardware camera/mic privacy dots, Streamer Mode (`WDA_EXCLUDEFROMCAPTURE`), and Gaming Mode (`HTTRANSPARENT`).
- Automated GitHub Actions Windows release workflow with `SHA256SUMS.txt`.

### TR — Eklenenler
- **AirNotch** ilk genel sürümü — Rust + Win32 + Direct2D ile yazılmış ~1.3 MB sıfır bağımlılıklı yerel Windows 10/11 çentik ve yüzen ada uygulaması.
- Sıralanabilir 10 modüler sekme: Medya (SMTC), Saat & Hava Durumu, Ses & 5-Bant EQ, Pano Geçmişi, OLE Dosya Rafı, Sistem İzleyici (CPU/NVML GPU/RAM/Disk/Pil), Uygulama Kasası, Güç & Zamanlı Kapatma, Bildirimler ve Çoklu Motorlu Konsol (`= / PS / PY / JS`).
- 6 tema, 2 renkli özel gradyan stüdyosu, ekran renk seçici, tıklanabilir çoklu monitör haritası, donanım kamera/mikrofon gizlilik noktaları, Yayıncı Modu (`WDA_EXCLUDEFROMCAPTURE`) ve Oyun Modu (`HTTRANSPARENT`) içeren 2 sütunlu çentik içi Ayarlar.
- `SHA256SUMS.txt` doğrulamalı otomatik GitHub Actions Windows sürüm iş akışı.
