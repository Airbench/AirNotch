use crate::logger;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_WEATHER_UPDATE: u32 = WM_APP + 15;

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
                                    city: city.clone(),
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
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AirNotch").join("weather_cache.txt")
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
            "city" => city = Some(v.trim().to_string()),
            "lat" => lat = v.trim().parse::<f64>().ok(),
            "lon" => lon = v.trim().parse::<f64>().ok(),
            "temp_c" => temp_c = v.trim().parse::<i32>().ok(),
            "code" => code = v.trim().parse::<i32>().ok(),
            _ => {}
        }
    }
    Some(CachedWeather {
        city: city?,
        lat: lat?,
        lon: lon?,
        temp_c: temp_c?,
        code: code.unwrap_or(0),
    })
}

fn save_cache(c: &CachedWeather) {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = format!(
        "city={}\nlat={:.4}\nlon={:.4}\ntemp_c={}\ncode={}\n",
        c.city, c.lat, c.lon, c.temp_c, c.code
    );
    let _ = fs::write(path, body);
}

fn fetch_geo() -> Option<(String, f64, f64)> {
    // Primary: get.geojs.io (fast HTTPS, no API key, reliable in Turkey)
    if let Some(geo_json) = http_get("get.geojs.io", 443, "/v1/ip/geo.json", true) {
        if let (Some(lat), Some(lon)) = (
            extract_json_number_or_str(&geo_json, "latitude"),
            extract_json_number_or_str(&geo_json, "longitude"),
        ) {
            let city = extract_json_string(&geo_json, "city")
                .unwrap_or_else(|| String::from("Konum"));
            return Some((city, lat, lon));
        }
    }
    // Fallback: ipwho.is (HTTPS-only, zero plaintext HTTP)
    if let Some(geo_json) = http_get("ipwho.is", 443, "/", true) {
        if let (Some(lat), Some(lon)) = (
            extract_json_number_or_str(&geo_json, "latitude"),
            extract_json_number_or_str(&geo_json, "longitude"),
        ) {
            let city = extract_json_string(&geo_json, "city")
                .unwrap_or_else(|| String::from("Konum"));
            return Some((city, lat, lon));
        }
    }
    None
}

fn fetch_open_meteo(lat: f64, lon: f64, city: &str) -> Option<(WeatherInfo, i32)> {
    let path = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code&timezone=auto",
        lat, lon
    );
    let weather_json = http_get("api.open-meteo.com", 443, &path, true)?;

    // Parse inside "current":{...} block so we don't match "current_units"
    let current_slice = weather_json
        .find("\"current\"")
        .map(|i| &weather_json[i..])
        .unwrap_or(&weather_json);

    let temp_f = extract_json_number(current_slice, "temperature_2m")?;
    let code = extract_json_number(current_slice, "weather_code").unwrap_or(0.0) as i32;
    let (icon, condition) = map_wmo_code(code);

    Some((
        WeatherInfo {
            temp_c: temp_f.round() as i32,
            icon,
            condition,
            city: city.to_string(),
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

fn http_get(host: &str, port: u16, path: &str, https: bool) -> Option<String> {
    unsafe {
        let agent: Vec<u16> = "AirNotch/1.0\0".encode_utf16().collect();
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let verb_w: Vec<u16> = "GET\0".encode_utf16().collect();

        let h_session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        // Tight timeouts so slow DNS/proxy never stalls weather for 30s
        let _ = WinHttpSetTimeouts(h_session, 4000, 4000, 4000, 5000);

        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let h_request = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(h_request),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                (&policy as *const u32) as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );

        let mut body = Vec::new();
        let mut ok = WinHttpSendRequest(h_request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();
        if ok {
            let mut status: u32 = 0;
            let mut sz = std::mem::size_of::<u32>() as u32;
            ok = WinHttpQueryHeaders(
                h_request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut sz,
                std::ptr::null_mut(),
            )
            .is_ok()
                && status == 200;
        }

        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let to_read = avail.min(8192) as usize;
                let mut chunk = vec![0u8; to_read];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request,
                    chunk.as_mut_ptr() as *mut _,
                    to_read as u32,
                    &mut read,
                )
                .is_err()
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > 64 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if ok && !body.is_empty() {
            String::from_utf8(body).ok()
        } else {
            None
        }
    }
}

fn extract_json_number(json: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{}\":", key);
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().ok()
}

fn extract_json_number_or_str(json: &str, key: &str) -> Option<f64> {
    if let Some(n) = extract_json_number(json, key) {
        return Some(n);
    }
    extract_json_string(json, key)?.parse::<f64>().ok()
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":", key);
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}
