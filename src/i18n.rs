use std::sync::atomic::{AtomicU8, Ordering};

const LANG_TR: u8 = 0;
const LANG_EN: u8 = 1;

static CURRENT_LANG: AtomicU8 = AtomicU8::new(LANG_TR);

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Detects whether Windows UI language is Turkish (primary LANGID = 0x1F).
/// Any non-Turkish system defaults to English.
pub fn detect_system_is_turkish() -> bool {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    (lang_id & 0x03FF) == 0x1F
}

/// Applies the configured language mode ("auto", "en", or "tr").
pub fn set_language(mode: &str) {
    let code = match mode {
        "en" => LANG_EN,
        "tr" => LANG_TR,
        _ => {
            if detect_system_is_turkish() {
                LANG_TR
            } else {
                LANG_EN
            }
        }
    };
    CURRENT_LANG.store(code, Ordering::Relaxed);
}

/// Returns true when the active UI language is English.
#[inline]
pub fn is_en() -> bool {
    CURRENT_LANG.load(Ordering::Relaxed) == LANG_EN
}

/// Zero-allocation bilingual string selector: returns `en` when English is active, else `tr`.
#[inline]
pub fn t<'a>(tr: &'a str, en: &'a str) -> &'a str {
    if is_en() {
        en
    } else {
        tr
    }
}

/// Translates built-in console snippet labels dynamically when English is active.
pub fn snippet_label<'a>(label: &'a str) -> &'a str {
    if !is_en() {
        return label;
    }
    match label {
        "Açık Portlar" => "Open Ports",
        "IP & Ağ" => "IP & Net",
        "DNS Temizle" => "Flush DNS",
        _ => label,
    }
}

/// Translates network interface kind labels ("Yok" -> "None").
pub fn net_kind<'a>(kind: &'a str) -> &'a str {
    if !is_en() {
        return kind;
    }
    match kind {
        "Yok" => "None",
        _ => kind,
    }
}

/// Translates weather condition strings stored in cache.
pub fn weather_cond<'a>(cond: &'a str) -> &'a str {
    if !is_en() {
        return cond;
    }
    match cond {
        "Açık" => "Clear",
        "Az Bulutlu" | "Parçalı Bulutlu" => "Partly Cloudy",
        "Bulutlu" => "Cloudy",
        "Sisli" => "Foggy",
        "Çiseleme" => "Drizzle",
        "Yağmurlu" => "Rainy",
        "Karlı" => "Snowy",
        "Fırtınalı" => "Stormy",
        _ => cond,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_az_bulutlu_in_english_mode() {
        let prev_en = is_en();
        set_language("en");
        assert_eq!(weather_cond("Az Bulutlu"), "Partly Cloudy");
        assert_eq!(weather_cond("Parçalı Bulutlu"), "Partly Cloudy");
        assert_eq!(weather_cond("Açık"), "Clear");
        set_language(if prev_en { "en" } else { "tr" });
    }
}
