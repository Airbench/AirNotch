use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

pub const NUM_BANDS: usize = 16;
const WINDOW_SIZE: usize = 512;

// 16 logarithmically spaced center frequencies (60 Hz sub-bass -> 10 kHz treble)
const BAND_FREQS: [f32; NUM_BANDS] = [
    60.0, 95.0, 140.0, 200.0, 290.0, 420.0, 600.0, 860.0, 1200.0, 1700.0, 2400.0, 3400.0, 4800.0,
    6600.0, 8800.0, 11500.0,
];

// Perceptual gain curve so bass, vocals, and treble all dance vividly
const BAND_GAINS: [f32; NUM_BANDS] = [
    2.2, 2.5, 2.8, 3.2, 3.6, 4.1, 4.7, 5.3, 6.0, 6.8, 7.6, 8.5, 9.5, 10.5, 11.5, 12.5,
];

pub struct AudioViz {
    levels: Arc<[AtomicU32; NUM_BANDS]>,
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl AudioViz {
    pub fn start() -> Self {
        let levels = Arc::new(std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())));
        let active = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let levels_bg = Arc::clone(&levels);
        let active_bg = Arc::clone(&active);
        let stop_bg = Arc::clone(&stop);

        let _ = thread::Builder::new()
            .name("audio-viz".to_string())
            .spawn(move || {
                run_loopback_worker(levels_bg, active_bg, stop_bg);
            });

        Self {
            levels,
            active,
            stop,
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    /// Returns all 16 real-time frequency bands in `[0.0, 1.0]`.
    pub fn spectrum16(&self) -> [f32; NUM_BANDS] {
        std::array::from_fn(|i| f32::from_bits(self.levels[i].load(Ordering::Relaxed)))
    }

    /// Returns 5 grouped bands (for compact notch equalizer).
    pub fn bands(&self) -> [f32; 5] {
        let s = self.spectrum16();
        [
            (s[0] + s[1] + s[2]) / 3.0,
            (s[3] + s[4] + s[5]) / 3.0,
            (s[6] + s[7] + s[8]) / 3.0,
            (s[9] + s[10] + s[11]) / 3.0,
            (s[12] + s[13] + s[14] + s[15]) / 4.0,
        ]
    }
}

impl Drop for AudioViz {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn store_levels(dst: &[AtomicU32; NUM_BANDS], vals: &[f32; NUM_BANDS]) {
    for i in 0..NUM_BANDS {
        dst[i].store(vals[i].clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

fn run_loopback_worker(
    levels: Arc<[AtomicU32; NUM_BANDS]>,
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let hann: [f32; WINDOW_SIZE] = std::array::from_fn(|i| {
        0.5 * (1.0 - (2.0 * PI * i as f32 / (WINDOW_SIZE - 1) as f32).cos())
    });

    let mut smoothed = [0.0f32; NUM_BANDS];

    while !stop.load(Ordering::Relaxed) {
        // Sleep completely with zero WASAPI loopback capture when no music is playing
        if !active.load(Ordering::Relaxed) {
            if smoothed.iter().any(|&v| v > 0.001) {
                smoothed = [0.0; NUM_BANDS];
                store_levels(&levels, &smoothed);
            }
            thread::sleep(Duration::from_millis(250));
            continue;
        }
        let ok = unsafe { capture_session_loop(&levels, &active, &stop, &hann, &mut smoothed) };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        for v in &mut smoothed {
            *v *= 0.5;
        }
        store_levels(&levels, &smoothed);
        thread::sleep(Duration::from_millis(if ok { 150 } else { 500 }));
    }
}

unsafe fn capture_session_loop(
    levels: &Arc<[AtomicU32; NUM_BANDS]>,
    active: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    hann: &[f32; WINDOW_SIZE],
    smoothed: &mut [f32; NUM_BANDS],
) -> bool {
    let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    else {
        return false;
    };

    let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
        return false;
    };

    let Ok(audio_client): windows::core::Result<IAudioClient> = device.Activate(CLSCTX_ALL, None)
    else {
        return false;
    };

    let Ok(mix_ptr) = audio_client.GetMixFormat() else {
        return false;
    };

    let mix: WAVEFORMATEX = *mix_ptr;
    let sample_rate = mix.nSamplesPerSec.max(8000) as f32;
    let channels = (mix.nChannels as usize).max(1);
    let bits = mix.wBitsPerSample;

    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        250_000,
        0,
        mix_ptr,
        None,
    );
    CoTaskMemFree(Some(mix_ptr as *const _));

    if init_res.is_err() {
        return false;
    }

    let Ok(capture): windows::core::Result<IAudioCaptureClient> = audio_client.GetService() else {
        return false;
    };

    if audio_client.Start().is_err() {
        return false;
    }

    let mut ring = [0.0f32; WINDOW_SIZE];
    let mut ring_pos: usize = 0;
    let mut silent_ticks: u32 = 0;

    let coeffs: [f32; NUM_BANDS] = std::array::from_fn(|b| {
        let omega = 2.0 * PI * BAND_FREQS[b] / sample_rate;
        2.0 * omega.cos()
    });

    while !stop.load(Ordering::Relaxed) && active.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(16));

        let mut got_audio = false;

        loop {
            let packet_frames = match capture.GetNextPacketSize() {
                Ok(n) => n,
                Err(_) => {
                    let _ = audio_client.Stop();
                    return true;
                }
            };
            if packet_frames == 0 {
                break;
            }

            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;

            if capture
                .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                .is_err()
            {
                let _ = audio_client.Stop();
                return true;
            }

            let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
            let frame_count = frames as usize;

            if !is_silent && !data_ptr.is_null() && frame_count > 0 {
                got_audio = true;
                if bits == 32 {
                    let samples =
                        std::slice::from_raw_parts(data_ptr as *const f32, frame_count * channels);
                    for f in 0..frame_count {
                        let base = f * channels;
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += samples[base + c];
                        }
                        ring[ring_pos] = sum / channels as f32;
                        ring_pos = (ring_pos + 1) % WINDOW_SIZE;
                    }
                } else if bits == 16 {
                    let samples =
                        std::slice::from_raw_parts(data_ptr as *const i16, frame_count * channels);
                    for f in 0..frame_count {
                        let base = f * channels;
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += samples[base + c] as f32 / 32768.0;
                        }
                        ring[ring_pos] = sum / channels as f32;
                        ring_pos = (ring_pos + 1) % WINDOW_SIZE;
                    }
                }
            }

            let _ = capture.ReleaseBuffer(frames);
        }

        if got_audio {
            silent_ticks = 0;
            for b in 0..NUM_BANDS {
                let coeff = coeffs[b];
                let mut s1 = 0.0f32;
                let mut s2 = 0.0f32;
                for i in 0..WINDOW_SIZE {
                    let idx = (ring_pos + i) % WINDOW_SIZE;
                    let x = ring[idx] * hann[i];
                    let s0 = x + coeff * s1 - s2;
                    s2 = s1;
                    s1 = s0;
                }
                let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
                let mag = power.sqrt() / (WINDOW_SIZE as f32 * 0.5);
                let target = (mag * BAND_GAINS[b]).sqrt().clamp(0.0, 1.0);
                let alpha = if target > smoothed[b] { 0.65 } else { 0.24 };
                smoothed[b] += (target - smoothed[b]) * alpha;
            }
        } else {
            silent_ticks = silent_ticks.saturating_add(1);
            if silent_ticks >= 2 {
                for v in smoothed.iter_mut() {
                    *v *= 0.72;
                    if *v < 0.01 {
                        *v = 0.0;
                    }
                }
            }
        }

        store_levels(levels, smoothed);
    }

    let _ = audio_client.Stop();
    true
}
