use crate::logger;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
    BluetoothLEScanningMode,
};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;

const APPLE_COMPANY_ID: u16 = 0x004C;
const MIN_NEARBY_RSSI_DBM: i16 = -62;
const TELEMETRY_TTL_SECS: u64 = 25;
const RSSI_STICKY_SECS: u64 = 6;
const MAX_MFR_ENTRIES: u32 = 16;
const BLE_CALLBACK_COOLDOWN_MS: u64 = 200;

fn should_replace_telemetry(
    prev_model: &str,
    prev_rssi: i16,
    prev_age_secs: u64,
    new_model: &str,
    new_rssi: i16,
) -> bool {
    if prev_age_secs >= RSSI_STICKY_SECS {
        return true;
    }
    if prev_model == new_model {
        return new_rssi >= prev_rssi.saturating_sub(8);
    }
    new_rssi >= prev_rssi.saturating_sub(3)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirPodsTelemetry {
    pub model: String,
    pub is_max: bool,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub left_charging: bool,
    pub right_charging: bool,
    pub case_charging: bool,
}

impl AirPodsTelemetry {
    /// Returns the combined headline battery percentage (minimum of active buds, or case).
    pub fn primary_percent(&self) -> Option<u8> {
        match (self.left, self.right) {
            (Some(l), Some(r)) => Some(l.min(r)),
            (Some(l), None) => Some(l),
            (None, Some(r)) => Some(r),
            (None, None) => self.case,
        }
    }
}

/// Decodes an Apple Continuity Proximity Pairing BLE manufacturer payload (`CompanyId = 0x004C`).
/// Expects payload starting with `[0x07, 0x19, ...]` (at least 16 bytes).
pub fn parse_apple_proximity_pairing(data: &[u8]) -> Option<AirPodsTelemetry> {
    if data.len() < 16 || data[0] != 0x07 || data[1] < 0x19 {
        return None;
    }
    if (data[1] as usize).checked_add(2)? > data.len() {
        return None;
    }

    let model_id = u16::from_be_bytes([data[3], data[4]]);
    let (model, is_max) = match model_id {
        0x0220 => ("AirPods", false),
        0x0F20 => ("AirPods (2nd Gen)", false),
        0x1320 => ("AirPods (3rd Gen)", false),
        0x1920 => ("AirPods 4", false),
        0x1B20 => ("AirPods 4 (ANC)", false),
        0x0E20 => ("AirPods Pro", false),
        0x1420 => ("AirPods Pro 2", false),
        0x2420 => ("AirPods Pro 2 (USB-C)", false),
        0x0A20 => ("AirPods Max", true),
        0x1F20 => ("AirPods Max (USB-C)", true),
        0x0520 => ("BeatsX", false),
        0x0320 => ("Powerbeats3", false),
        0x0B20 => ("Powerbeats Pro", false),
        0x1020 => ("Beats Flex", false),
        0x1120 => ("Beats Studio Buds", false),
        0x1620 => ("Beats Studio Buds+", false),
        0x1220 => ("Beats Fit Pro", false),
        _ => return None,
    };

    let status = data[5];
    let flipped = (status & 0x20) == 0;
    let raw_hi = (data[6] >> 4) & 0x0F;
    let raw_lo = data[6] & 0x0F;
    let (raw_left, raw_right) = if flipped {
        (raw_hi, raw_lo)
    } else {
        (raw_lo, raw_hi)
    };
    let raw_case = data[7] & 0x0F;
    let charge_flags = (data[7] >> 4) & 0x0F;

    let decode_nibble = |n: u8| -> Option<u8> {
        if n <= 10 {
            Some((n * 10).min(100))
        } else {
            None
        }
    };

    let (left_chg, right_chg) = if flipped {
        ((charge_flags & 0x02) != 0, (charge_flags & 0x01) != 0)
    } else {
        ((charge_flags & 0x01) != 0, (charge_flags & 0x02) != 0)
    };
    let case_chg = (charge_flags & 0x04) != 0;

    Some(AirPodsTelemetry {
        model: model.to_string(),
        is_max,
        left: decode_nibble(raw_left),
        right: decode_nibble(raw_right),
        case: decode_nibble(raw_case),
        left_charging: left_chg,
        right_charging: right_chg,
        case_charging: case_chg,
    })
}

pub struct AirPodsWatcher {
    watcher: Option<BluetoothLEAdvertisementWatcher>,
    latest: Arc<Mutex<Option<(AirPodsTelemetry, i16, Instant)>>>,
}

impl AirPodsWatcher {
    /// Starts a zero-overhead passive BLE advertisement watcher for nearby Apple AirPods / Beats.
    /// Gracefully no-ops on systems without Bluetooth LE hardware.
    pub fn start() -> Self {
        let latest: Arc<Mutex<Option<(AirPodsTelemetry, i16, Instant)>>> =
            Arc::new(Mutex::new(None));
        let store = Arc::clone(&latest);
        let last_event = Arc::new(Mutex::new(
            Instant::now() - Duration::from_millis(BLE_CALLBACK_COOLDOWN_MS),
        ));

        let watcher = (|| -> windows::core::Result<BluetoothLEAdvertisementWatcher> {
            let w = BluetoothLEAdvertisementWatcher::new()?;
            let _ = w.SetScanningMode(BluetoothLEScanningMode::Passive);

            let handler = TypedEventHandler::<
                BluetoothLEAdvertisementWatcher,
                BluetoothLEAdvertisementReceivedEventArgs,
            >::new(move |_sender, args| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                if let Ok(mut last_t) = last_event.lock() {
                    if last_t.elapsed() < Duration::from_millis(BLE_CALLBACK_COOLDOWN_MS) {
                        return Ok(());
                    }
                    *last_t = Instant::now();
                }
                let rssi = args.RawSignalStrengthInDBm().unwrap_or(-127);
                if rssi < MIN_NEARBY_RSSI_DBM {
                    return Ok(());
                }
                let Ok(adv) = args.Advertisement() else {
                    return Ok(());
                };
                let Ok(mfr_list) = adv.ManufacturerData() else {
                    return Ok(());
                };
                let count = mfr_list.Size().unwrap_or(0).min(MAX_MFR_ENTRIES);
                for i in 0..count {
                    let Ok(item) = mfr_list.GetAt(i) else {
                        continue;
                    };
                    if item.CompanyId().unwrap_or(0) != APPLE_COMPANY_ID {
                        continue;
                    }
                    let Ok(buf) = item.Data() else {
                        continue;
                    };
                    let Ok(reader) = DataReader::FromBuffer(&buf) else {
                        continue;
                    };
                    let len = reader.UnconsumedBufferLength().unwrap_or(0) as usize;
                    if len < 16 || len > 64 {
                        continue;
                    }
                    let mut bytes = vec![0u8; len];
                    if reader.ReadBytes(&mut bytes).is_ok() {
                        if let Some(telem) = parse_apple_proximity_pairing(&bytes) {
                            if let Ok(mut g) = store.lock() {
                                let replace = match g.as_ref() {
                                    None => true,
                                    Some((prev, prev_rssi, prev_at)) => should_replace_telemetry(
                                        &prev.model,
                                        *prev_rssi,
                                        prev_at.elapsed().as_secs(),
                                        &telem.model,
                                        rssi,
                                    ),
                                };
                                if replace {
                                    *g = Some((telem, rssi, Instant::now()));
                                }
                            }
                        }
                    }
                }
                Ok(())
            });

            w.Received(&handler)?;
            w.Start()?;
            logger::info("airpods", "Apple AirPods / Beats BLE pil dinleyicisi başlatıldı (pasif mod).");
            Ok(w)
        })()
        .ok();

        Self { watcher, latest }
    }

    pub fn latest(&self) -> Option<AirPodsTelemetry> {
        let guard = self.latest.lock().ok()?;
        let (telem, _rssi, at) = guard.as_ref()?;
        if at.elapsed() <= Duration::from_secs(TELEMETRY_TTL_SECS) {
            Some(telem.clone())
        } else {
            None
        }
    }
}

impl Drop for AirPodsWatcher {
    fn drop(&mut self) {
        if let Some(ref w) = self.watcher {
            let _ = w.Stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_airpods_pro_2_payload() {
        // Apple Proximity Pairing (0x07, 0x19), model 0x1420 (AirPods Pro 2), status 0x00 (flipped),
        // L=90% (9), R=80% (8), Case=60% (6), Case charging (bit 2 = 0x4)
        let mut pkt = [0u8; 27];
        pkt[0] = 0x07;
        pkt[1] = 0x19;
        pkt[2] = 0x01;
        pkt[3] = 0x14;
        pkt[4] = 0x20;
        pkt[5] = 0x00;
        pkt[6] = (9 << 4) | 8;
        pkt[7] = (0x04 << 4) | 6;
        let t = parse_apple_proximity_pairing(&pkt).expect("should parse AirPods Pro 2");
        assert_eq!(t.model, "AirPods Pro 2");
        assert!(!t.is_max);
        assert_eq!(t.left, Some(90));
        assert_eq!(t.right, Some(80));
        assert_eq!(t.case, Some(60));
        assert!(t.case_charging);
        assert_eq!(t.primary_percent(), Some(80));
    }

    #[test]
    fn parses_airpods_max_payload() {
        let mut pkt = [0u8; 27];
        pkt[0] = 0x07;
        pkt[1] = 0x19;
        pkt[2] = 0x01;
        pkt[3] = 0x0A;
        pkt[4] = 0x20;
        pkt[5] = 0x00;
        pkt[6] = (7 << 4) | 0x0F; // L=70%, R=unavailable
        pkt[7] = 0x0F; // Case=unavailable
        let t = parse_apple_proximity_pairing(&pkt).expect("should parse AirPods Max");
        assert_eq!(t.model, "AirPods Max");
        assert!(t.is_max);
        assert_eq!(t.left, Some(70));
        assert_eq!(t.right, None);
        assert_eq!(t.case, None);
        assert_eq!(t.primary_percent(), Some(70));
    }

    #[test]
    fn rssi_priority_blocks_weaker_stranger_airpods() {
        // Closer user's AirPods (-48 dBm) should not be overwritten by a weaker nearby stranger (-60 dBm)
        assert!(!should_replace_telemetry("AirPods Pro 2", -48, 2, "AirPods (3rd Gen)", -60));
        // Same model with slight RSSI jitter still updates
        assert!(should_replace_telemetry("AirPods Pro 2", -48, 2, "AirPods Pro 2", -52));
        // Stale entry (>= 6s) is always replaced
        assert!(should_replace_telemetry("AirPods Pro 2", -48, 7, "AirPods (3rd Gen)", -60));
        // i16::MIN RSSI must never underflow
        assert!(should_replace_telemetry("AirPods Pro 2", i16::MIN, 1, "AirPods Pro 2", -50));
        assert!(should_replace_telemetry("AirPods Pro 2", i16::MIN, 1, "AirPods (3rd Gen)", -50));
    }

    #[test]
    fn rejects_short_tlv_payload() {
        // Claims TLV length 0x19 (25 bytes -> needs 27 total) but only provides 16 bytes
        let mut short = [0u8; 16];
        short[0] = 0x07;
        short[1] = 0x19;
        short[3] = 0x14;
        short[4] = 0x20;
        assert!(parse_apple_proximity_pairing(&short).is_none());
    }
}
