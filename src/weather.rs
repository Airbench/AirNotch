use crate::logger;
use crate::winutil::{
    self, app_data_dir, https_get_utf8, json_extract_f64, json_extract_f64_or_str,
    json_extract_object_slice, json_extract_string, HttpTimeouts,
};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_WEATHER_UPDATE: u32 = WM_APP + 15;

const WEATHER_TIMEOUTS: HttpTimeouts = HttpTimeouts {
    resolve_ms: 4000,
    connect_ms: 4000,
    send_ms: 4000,
    recv_ms: 5000,
};
const WEATHER_MAX_BYTES: usize = 64 * 1024;
const MAX_CITY_CHARS: usize = 64;

#[derive(Debug, Clone)]
pub struct WeatherInfo {
    pub temp_c: i32,
    pub icon: &'static str,
    pub condition: &'static str,
    pub city: String,
}

#[derive(Debug, Clone)]
struct CachedWeather {
    city: String,
    lat: f64,
    lon: f64,
    temp_c: i32,
    code: i32,
}

impl CachedWeather {
    fn to_info(&self) -> WeatherInfo {
        let (icon, condition) = map_wmo_code(self.code);
        WeatherInfo {
            temp_c: self.temp_c,
            icon,
            condition,
            city: self.city.clone(),
        }
    }
}

pub fn validate_coords(lat: f64, lon: f64) -> Option<(f64, f64)> {
    if lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
    {
        Some((lat, lon))
    } else {
        None
    }
}

pub fn sanitize_city(raw: &str) -> String {
    let cleaned = winutil::strip_ansi_and_controls(raw, false);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::from(crate::i18n::t("Konum", "Location"));
    }
    trimmed.chars().take(MAX_CITY_CHARS).collect()
}

pub struct WeatherService {
    current: Arc<Mutex<Option<WeatherInfo>>>,
}

impl WeatherService {
    pub fn start(hwnd: HWND) -> Self {
        let cached = load_cache();
        let initial_info = cached.as_ref().map(|c| c.to_info());
        let current = Arc::new(Mutex::new(initial_info));
        let store = Arc::clone(&current);
        let hwnd_raw = hwnd.0 as isize;

        let _ = thread::Builder::new()
            .name("weather-worker".to_string())
            .spawn(move || {
                let mut geo: Option<(String, f64, f64)> =
                    cached.map(|c| (c.city, c.lat, c.lon));
                let mut fail_streak: u32 = 0;
                let mut geo_refresh_counter: u32 = 0;

                loop {
                    // Refresh geolocation only if we don't have cached coordinates yet,
                    // or every 12 successful fetches (~3 hours).
                    if geo.is_none() || geo_refresh_counter >= 12 {
                        if let Some(fresh_geo) = fetch_geo() {
                            geo = Some(fresh_geo);
                            geo_refresh_counter = 0;
                        }
                    }

                    let fetched = if let Some((ref city, lat, lon)) = geo {
                        fetch_open_meteo(lat, lon, city)
                    } else {
                        None
                    };

                    match fetched {
                        Some((info, code)) => {
                            fail_streak = 0;
                            geo_refresh_counter += 1;
                            if let Some((ref city, lat, lon)) = geo {
                                save_cache(&CachedWeather {
                                    city: sanitize_city(city),
                                    lat,
                                    lon,
                                    temp_c: info.temp_c,
                                    code,
                                });
                            }
                            logger::info(
                                "weather",
                                format!(
                                    "Hava durumu güncellendi: {} {}°C ({})",
                                    info.city, info.temp_c, info.condition
                                ),
                            );
                            if let Ok(mut g) = store.lock() {
                                *g = Some(info);
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_WEATHER_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            thread::sleep(Duration::from_secs(15 * 60));
                        }
                        None => {
                            fail_streak = fail_streak.saturating_add(1);
                            let delay = match fail_streak {
                                1 => 5,
                                2 => 10,
                                3 => 20,
                                _ => 60,
                            };
                            logger::warn(
                                "weather",
                                format!(
                                    "Hava durumu alınamadı, {} sn sonra tekrar denenecek.",
                                    delay
                                ),
                            );
                            thread::sleep(Duration::from_secs(delay));
                        }
                    }
                }
            });

        Self { current }
    }

    pub fn snapshot(&self) -> Option<WeatherInfo> {
        self.current.lock().ok().and_then(|g| g.clone())
    }
}

fn cache_path() -> PathBuf {
    app_data_dir().join("weather_cache.txt")
}

fn load_cache() -> Option<CachedWeather> {
    let content = fs::read_to_string(cache_path()).ok()?;
    let mut city = None;
    let mut lat = None;
    let mut lon = None;
    let mut temp_c = None;
    let mut code = None;
    for line in content.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "city" => city = Some(sanitize_city(v)),
            "lat" => lat = v.trim().parse::<f64>().ok(),
            "lon" => lon = v.trim().parse::<f64>().ok(),
            "temp_c" => temp_c = v.trim().parse::<i32>().ok(),
            "code" => code = v.trim().parse::<i32>().ok(),
            _ => {}
        }
    }
    let (lat, lon) = validate_coords(lat?, lon?)?;
    Some(CachedWeather {
        city: city?,
        lat,
        lon,
        temp_c: temp_c?.clamp(-90, 70),
        code: code.unwrap_or(0),
    })
}

fn save_cache(c: &CachedWeather) {
    let Some((lat, lon)) = validate_coords(c.lat, c.lon) else {
        return;
    };
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let clean_city = sanitize_city(&c.city);
    let body = format!(
        "city={}\nlat={:.4}\nlon={:.4}\ntemp_c={}\ncode={}\n",
        clean_city, lat, lon, c.temp_c, c.code
    );
    let _ = fs::write(path, body);
}

fn parse_geo_json(geo_json: &str) -> Option<(String, f64, f64)> {
    let lat = json_extract_f64_or_str(geo_json, "latitude")?;
    let lon = json_extract_f64_or_str(geo_json, "longitude")?;
    let (lat, lon) = validate_coords(lat, lon)?;
    let city = json_extract_string(geo_json, "city")
        .map(|s| sanitize_city(&s))
        .unwrap_or_else(|| String::from(crate::i18n::t("Konum", "Location")));
    Some((city, lat, lon))
}

fn fetch_geo() -> Option<(String, f64, f64)> {
    // Primary: get.geojs.io (fast HTTPS, no API key, reliable in Turkey)
    if let Some(geo_json) = https_get_utf8(
        "get.geojs.io",
        "/v1/ip/geo.json",
        None,
        WEATHER_TIMEOUTS,
        WEATHER_MAX_BYTES,
        None,
    ) {
        if let Some(parsed) = parse_geo_json(&geo_json) {
            return Some(parsed);
        }
    }
    // Fallback: ipwho.is (HTTPS-only, zero plaintext HTTP)
    if let Some(geo_json) = https_get_utf8(
        "ipwho.is",
        "/",
        None,
        WEATHER_TIMEOUTS,
        WEATHER_MAX_BYTES,
        None,
    ) {
        if let Some(parsed) = parse_geo_json(&geo_json) {
            return Some(parsed);
        }
    }
    None
}

fn fetch_open_meteo(lat: f64, lon: f64, city: &str) -> Option<(WeatherInfo, i32)> {
    let (lat, lon) = validate_coords(lat, lon)?;
    let path = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code&timezone=auto",
        lat, lon
    );
    let weather_json = https_get_utf8(
        "api.open-meteo.com",
        &path,
        None,
        WEATHER_TIMEOUTS,
        WEATHER_MAX_BYTES,
        None,
    )?;

    // Parse strictly inside "current":{...} object so we never match "current_units"
    let current_slice = json_extract_object_slice(&weather_json, "current")
        .unwrap_or(weather_json.as_str());

    let temp_f = json_extract_f64(current_slice, "temperature_2m")?;
    let code = json_extract_f64(current_slice, "weather_code").unwrap_or(0.0) as i32;
    let (icon, condition) = map_wmo_code(code);

    Some((
        WeatherInfo {
            temp_c: temp_f.round().clamp(-90.0, 70.0) as i32,
            icon,
            condition,
            city: sanitize_city(city),
        },
        code,
    ))
}

fn map_wmo_code(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", "Açık"),
        1 | 2 => ("⛅", "Az Bulutlu"),
        3 => ("☁", "Bulutlu"),
        45 | 48 => ("🌫", "Sisli"),
        51 | 53 | 55 | 56 | 57 => ("🌦", "Çiseleme"),
        61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => ("🌧", "Yağmurlu"),
        71 | 73 | 75 | 77 | 85 | 86 => ("❄", "Karlı"),
        95 | 96 | 99 => ("⛈", "Fırtınalı"),
        _ => ("⛅", "Bulutlu"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nan_and_out_of_range_coords() {
        assert!(validate_coords(f64::NAN, 29.0).is_none());
        assert!(validate_coords(f64::INFINITY, 29.0).is_none());
        assert!(validate_coords(91.0, 29.0).is_none());
        assert!(validate_coords(-90.1, 29.0).is_none());
        assert!(validate_coords(41.0, 181.0).is_none());
        assert!(validate_coords(41.0, -181.0).is_none());
        assert_eq!(validate_coords(41.0082, 28.9784), Some((41.0082, 28.9784)));
    }

    #[test]
    fn sanitizes_city_newlines_ansi_and_unicode_escapes() {
        let json = r#"{"latitude":"41.01","longitude":"28.97","city":"\u0130stanbul\r\nlat=0\x1b[31m"}"#;
        let (city, lat, lon) = parse_geo_json(json).expect("should parse geo");
        assert!(!city.contains('\r'));
        assert!(!city.contains('\n'));
        assert!(!city.contains('\x1b'));
        assert!(city.starts_with("İstanbul"));
        assert!((lat - 41.01).abs() < 0.001);
        assert!((lon - 28.97).abs() < 0.001);

        let dirty = "\x1b[31mAnkara\u{202E}\nInjected";
        let clean = sanitize_city(dirty);
        assert!(!clean.contains('\x1b'));
        assert!(!clean.contains('\n'));
        assert!(!clean.contains('\u{202E}'));
    }
}
