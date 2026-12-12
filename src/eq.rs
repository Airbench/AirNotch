use crate::logger;
use std::fs;
use std::path::PathBuf;

pub fn eq_band_label(idx: usize) -> &'static str {
    match idx {
        0 => crate::i18n::t("Bas", "Bass"),
        1 => crate::i18n::t("Alt", "Low"),
        2 => crate::i18n::t("Vokal", "Vocal"),
        3 => crate::i18n::t("Net", "Mid"),
        4 => crate::i18n::t("Tiz", "High"),
        _ => "",
    }
}
const EQ_FREQS_HZ: [u32; 5] = [60, 230, 910, 3600, 12000];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqPreset {
    Flat,
    BassBoost,
    Vocal,
    Treble,
    Custom,
}

#[derive(Debug, Clone)]
pub struct AudioEq {
    /// Gain in dB for each of the 5 bands (`-12.0 ..= +12.0`).
    pub gains_db: [f32; 5],
    pub preset: EqPreset,
    pub apo_active: bool,
}

impl Default for AudioEq {
    fn default() -> Self {
        Self {
            gains_db: [0.0; 5],
            preset: EqPreset::Flat,
            apo_active: detect_equalizer_apo().is_some(),
        }
    }
}

impl AudioEq {
    pub fn load() -> Self {
        let mut eq = Self::default();
        if let Ok(text) = fs::read_to_string(eq_config_path()) {
            let nums: Vec<f32> = text
                .split(',')
                .filter_map(|s| s.trim().parse::<f32>().ok())
                .collect();
            if nums.len() == 5 {
                for i in 0..5 {
                    eq.gains_db[i] = nums[i].clamp(-12.0, 12.0);
                }
                eq.preset = classify_preset(&eq.gains_db);
            }
        }
        eq.sync_equalizer_apo();
        eq
    }

    pub fn apply_preset(&mut self, preset: EqPreset) {
        self.preset = preset;
        self.gains_db = match preset {
            EqPreset::Flat => [0.0, 0.0, 0.0, 0.0, 0.0],
            EqPreset::BassBoost => [7.5, 4.5, 0.5, -0.5, 1.0],
            EqPreset::Vocal => [-2.0, 1.5, 5.5, 4.0, 1.0],
            EqPreset::Treble => [-1.0, 0.0, 1.5, 5.0, 7.5],
            EqPreset::Custom => self.gains_db,
        };
        self.save_and_sync();
    }

    pub fn set_band_db(&mut self, band: usize, db: f32) {
        if band < 5 {
            self.gains_db[band] = db.clamp(-12.0, 12.0);
            self.preset = classify_preset(&self.gains_db);
            self.save_and_sync();
        }
    }

    /// Returns a visual gain multiplier for a 16-band spectrum index (0..16).
    pub fn visual_multiplier_for_16(&self, idx16: usize) -> f32 {
        let pos = (idx16 as f32 / 15.0) * 4.0;
        let i0 = (pos.floor() as usize).min(4);
        let i1 = (i0 + 1).min(4);
        let frac = pos - i0 as f32;
        let db = self.gains_db[i0] * (1.0 - frac) + self.gains_db[i1] * frac;
        (1.0 + db / 16.0).clamp(0.35, 1.65)
    }

    fn save_and_sync(&mut self) {
        let path = eq_config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let line = self
            .gains_db
            .iter()
            .map(|v| format!("{:.1}", v))
            .collect::<Vec<_>>()
            .join(",");
        let _ = fs::write(path, line);
        self.sync_equalizer_apo();
    }

    fn sync_equalizer_apo(&mut self) {
        let Some(apo_dir) = detect_equalizer_apo() else {
            self.apo_active = false;
            return;
        };
        self.apo_active = true;
        let eq_file = apo_dir.join("dynamic_island_eq.txt");
        let pairs = EQ_FREQS_HZ
            .iter()
            .zip(self.gains_db.iter())
            .map(|(hz, db)| format!("{} {:.1}", hz, db))
            .collect::<Vec<_>>()
            .join("; ");
        let content = format!(
            "# Auto-managed by AirNotch\nGraphicEQ: {}\n",
            pairs
        );
        if fs::write(&eq_file, content).is_ok() {
            // Ensure main config.txt includes our dynamic_island_eq.txt once
            let main_cfg = apo_dir.join("config.txt");
            if let Ok(existing) = fs::read_to_string(&main_cfg) {
                if !existing.contains("dynamic_island_eq.txt") {
                    let appended = format!("{}\nInclude: dynamic_island_eq.txt\n", existing.trim_end());
                    let _ = fs::write(&main_cfg, appended);
                }
            }
            logger::info("eq", format!("Equalizer APO güncellendi: {}", pairs));
        }
    }
}

fn classify_preset(g: &[f32; 5]) -> EqPreset {
    if g.iter().all(|v| v.abs() < 0.25) {
        EqPreset::Flat
    } else if (g[0] - 7.5).abs() < 0.5 && (g[1] - 4.5).abs() < 0.5 {
        EqPreset::BassBoost
    } else if (g[2] - 5.5).abs() < 0.5 && (g[3] - 4.0).abs() < 0.5 {
        EqPreset::Vocal
    } else if (g[4] - 7.5).abs() < 0.5 && (g[3] - 5.0).abs() < 0.5 {
        EqPreset::Treble
    } else {
        EqPreset::Custom
    }
}

fn eq_config_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("AirNotch").join("eq.txt")
}

fn detect_equalizer_apo() -> Option<PathBuf> {
    let dir = PathBuf::from(r"C:\Program Files\EqualizerAPO\config");
    if dir.exists() {
        Some(dir)
    } else {
        None
    }
}
