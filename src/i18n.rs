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
