# AirNotch Design System (`DESIGN.md`)

> Pure Rust + Win32 + Direct2D / DirectWrite / DirectComposition desktop notch workbench — engineered around Apple Human Interface Guidelines (HIG) and Dark Liquid Glass optical depth while preserving AirNotch's signature attached-notch / floating-pill identity, 6 curated themes, 2-color gradient studio, living idle eyes, and 11-tab layout.

---

## 1. Fundamental Principles

1. **Clarity & Deference:** Strip redundant nested borders (`<= 2` structural levels). Keep one primary accent focus per view and separate information cleanly across three text opacity tiers (`98% / 68% / 42%`).
2. **Inline Living Content:** Live notifications, lyrics/captions, audio controls, file drops, and system telemetry morph smoothly inside the expanding notch rather than detaching into dark floating bars.
3. **Zero-Friction Bilingualism (`TR / EN`):** Every user-facing string routes through `crate::i18n::t("TR", "EN")` and adapts cleanly across `90% / 100% / 110%` scale factors without clipping or overlap.

---

## 2. Liquid Glass Material Stack (`src/renderer.rs`)

AirNotch renders a 4-layer optical glass surface inside the clipped Direct2D notch geometry (`build_notch_geometry`):

| Layer | Implementation | Optical Role |
|---|---|---|
| **1. Dynamic Backdrop Base** | `compute_liquid_glass_base(backdrop, frost_level)` | Anchors on Apple Dark Glass `#0E1016` (`rgba(14, 16, 22)`), blending `<= 16%` of the 1500ms-sampled screen backdrop. |
| **2. Restrained Depth Sheen + Micro-Frost** | `draw_frosted_base` | Soft `0.085 -> 0.0` top optical sheen (fading by `22%` height) + 128×128 tileable procedural crystal noise (`frost_level` `15..=92`). |
| **3. Inner `1.0 px` Top Specular Rim** | `draw_specular_top_rim` | Crisp `1.0 px` top edge highlight (`rgba(255,255,255, 0.16–0.24)` fading to `0.02` toward edges) + subtle bottom catchlight on expanded panels. |
| **4. Subtle Outer Contrast Border** | `draw_ambient_border` | Contact shadow for light wallpapers + `1.0 px` outer glass rim (`rgba(255,255,255, 0.10–0.18)` scaled by `border_glow`) or user's custom 2-color / audio-reactive gradient border. |

### WCAG AA Backdrop-Luminance Contrast Clamping
- Relative luminance of the sampled backdrop is computed as `luma = 0.2126*r + 0.7152*g + 0.0722*b`.
- When `luma > 0.40`, `compute_liquid_glass_base` progressively attenuates backdrop RGB lift (`bright_att`) and increases glass opacity (`luma_guard` up to `+0.132`), guaranteeing that even over pure white (`#FFFFFF`) wallpapers across all 6 presets:
  - **Primary text (`0.98`):** `>= 6.0:1` contrast (exceeds WCAG AA & approaches AAA)
  - **Secondary text (`0.68`):** `>= 4.5:1` contrast (WCAG AA compliant)

### Curated Theme Presets (`src/config.rs`)

| Preset | `frost_level` | `border_glow` | `ambient_glow` | Optical Character |
|---|---:|---:|---:|---|
| **Buzlu (Frosted)** | `65` | `70` | `75` | Balanced Apple Dark Liquid Glass (default) |
| **Koyu OLED** | `96` | `42` | `48` | Deep near-opaque OLED black with minimal backdrop bleed |
| **Şeffaf (Clear)** | `24` | `90` | `90` | Clearer translucent glass with WCAG AA white-wallpaper guard |
| **Nord** | `72` | `78` | `70` | Arctic slate glass + Ocean gradient rim (`#88C0D0`) |
| **Obsidian** | `88` | `82` | `80` | High-density obsidian glass + Aurora gradient (`#A855F7`) |
| **Cyber** | `78` | `96` | `92` | Animated neon Cyber gradient rim (`#FF375F -> #00D2FF`) |

---

## 3. Color & Vibrancy Tokens

### Surface & Text Hierarchy
| Token | RGBA | Usage |
|---|---|---|
| `text_brush` (Primary) | `rgba(246, 247, 251, 0.98)` | Active titles, clock digits, selected labels, active tab icons |
| `subtext_brush` (Secondary) | `rgba(246, 247, 251, 0.68)` | Artists, subtitles, inactive tab icons, secondary labels |
| `tertiary_brush` (Tertiary) | `rgba(246, 247, 251, 0.42)` | Timestamps, disabled tabs, empty-state hints, subtle metadata |
| `btn_bg_brush` (Control Surface) | `rgba(255, 255, 255, 0.08)` | Resting cards, pills, and glass controls |
| `btn_hover_brush` (Hover) | `rgba(255, 255, 255, 0.14)` | Pointer hover elevation |
| `btn_active_brush` (Active) | `rgba(255, 255, 255, 0.18)` | Selected tab pill, active sidebar row, selected toggle pill (+ `1 px` accent border) |
| `border_brush` | `rgba(255, 255, 255, 0.12)` | Subtle card and control hairlines |
| `divider_brush` | `rgba(255, 255, 255, 0.11)` | Section dividers (`1.0 px`) |

### Unified Semantic Palette
| Constant | Hex | Usage |
|---|---|---|
| `SEMANTIC_BLUE` | `#0A84FF` | Sleep, Bluetooth, informational accents |
| `SEMANTIC_GREEN` | `#30D158` | Charging, Camera privacy dot, Lock, Eco/healthy status |
| `SEMANTIC_ORANGE` | `#FF9F0A` | Mic privacy dot, Restart, Caffeine, warnings (`>= 72%` load / `> 80%` volume) |
| `SEMANTIC_RED` | `#FF453A` | Shutdown, Mic muted, Low battery, Stop, critical errors |
| `SEMANTIC_PURPLE` | `#BF5AF2` | Screen Off, Obsidian / custom accents |
| `SEMANTIC_CYAN` | `#64D2FF` | Sleep Timer, network/audio accents |

---

## 4. 8pt Spatial Grid, Concentric Geometry & Hit Targets

- **Spacing Rhythm:** `4, 8, 12, 16, 20, 24, 32 px` logical units (`CANVAS_LOGICAL_W = 740`, `CANVAS_LOGICAL_H = 272`, Per-Monitor DPI V2).
- **Concentric Corner Formula (`concentric_radius`):**
  ```rust
  R_inner = max(4.0, R_outer - padding)
  ```
  - Expanded notch outer radius: `NOTCH_EXPANDED_RADIUS = 26.0 px`.
  - Inner glass cards with `pad = 16 px` → `R_inner = 10.0 px`; cards with `pad = 12 px` → `14.0 px`; popover (`R = 12 px`, `pad = 4 px`) → `8.0 px`.
  - Capsule pills & circular buttons always use exact `height * 0.5` (never arbitrarily capped).
- **Desktop Hit Targets:**
  - Standard interactive controls and hit-padded compact icons maintain `>= 28 px` effective hit area (`expand_rect` for top bar tabs `24 -> 30 px`, gear/exit `22 -> 28 px`, lyrics sync `20 -> 28 px`, sliders `±7..12 px`) with zero overlap between neighbors.
- **Scale Responsiveness (`90% / 100% / 110%`):**
  - Proportional footer widths and `compact_w` / `tight_pills` breakpoints prevent label clipping in both Turkish and English at `90%` scale.

---

## 5. Typography & DirectWrite Standards

| Role | Font / Size / Weight | Alignment & Features |
|---|---|---|
| **Display Clock** | Segoe UI, `34.0 px` Bold | Leading, `DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES` (`tabular-nums`) for zero horizontal jitter |
| **Title / Active** | Segoe UI, `13.5 px` Bold | Character ellipsis trimming |
| **Body / Pill Glyph** | Segoe UI, `13.0 px` Bold | Centered inside pills & status strips |
| **Caption / Meta** | Segoe UI, `11.5 px` Regular | Character ellipsis trimming |
| **Console / HEX Mono** | Consolas, `11.5 px` Regular | Character ellipsis trimming |

- **Exact Text Measurement:** All dynamic pill widths, lyrics karaoke sweeps, and marquee overflow checks MUST use DirectWrite `IslandRenderer::measure_text_width` (`CreateTextLayout` + `DWRITE_TEXT_METRICS`), never `char_count * px` approximations.

---

## 6. Vector Iconography (`src/icons.rs`)

- **Normalized Stroke Weight:** `stroke_for(size) = (size / 16.0) * 1.55` keeps all icons consistently within `1.5–1.75 px` on a `16 px` reference grid regardless of local coordinate scaling.
- **Rounded Caps & Joins:** A single UI-thread `ID2D1StrokeStyle` (`D2D1_CAP_STYLE_ROUND`, `D2D1_LINE_JOIN_ROUND`) initialized in `IslandRenderer::new` and cleared in `Drop` ensures smooth, facet-free arcs and polylines.
- **Optical Centering:** Asymmetric silhouettes (`draw_play_icon`, `draw_music_note_icon`, `draw_coffee_icon`) apply optical center-of-mass offsets rather than naive bounding-box centering.
- **No Raw Emojis in Chrome:** All controls and fallback states render crisp Direct2D vector paths (`draw_volume_icon`, `draw_document_icon`, etc.).

---

## 7. Fluid Motion & Hardware VSync (`src/renderer.rs`, `src/vsync.rs`)

| Spring Profile | Stiffness (`k`) | Damping (`d`) | Damping Ratio (`ζ`) | Role |
|---|---:|---:|---:|---|
| **Geometry** | `245.0` | `24.0` | `0.77` (Bouncy) | Width, height, corner radius morphs with organic settle |
| **Morph** | `130.0` | `23.0` | `1.01` (Smooth) | Expand/collapse opacity & slide (`0.60×` asymmetric close speed) |
| **Snappy** | `440.0` | `42.0` | `1.00` (Snappy) | Sliding tab pill, 45° gear rotation, Play button hover/press scale |

- **VSync & Zero Idle CPU:** `VsyncPacer` locks to the active monitor's `IDXGIOutput::WaitForVBlank()`, derives exact integer sub-rate divisors (`60 / 120 / 144 / 165 / 240 / 360 Hz`), syncs `IslandRenderer::set_refresh_hz` on monitor switches, detects GPU driver background FPS caps, and parks on a `Condvar` at `0%` CPU when settled.
