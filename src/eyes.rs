use std::f32::consts::PI;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyePhase {
    Hidden,
    Awake,
    Sleepy,
    Greeting,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EyeContext {
    pub can_show: bool,
    pub idle_threshold_secs: u16,
    pub follow_mouse: bool,
    pub music_playing: bool,
    pub bass_energy: f32,
    pub low_battery: bool,
    pub high_load: bool,
    pub notch_center_screen_x: f32,
    pub notch_top_screen_y: f32,
    pub dpi_scale: f32,
}

pub struct IdleEyes {
    pub phase: EyePhase,
    /// 0.0 = hidden (normal clock pill), 1.0 = eyes fully visible
    pub presence: f32,
    presence_vel: f32,
    /// Gaze offset & velocity (critically-damped spring for organic ease-in-out)
    look_x: f32,
    look_y: f32,
    look_x_vel: f32,
    look_y_vel: f32,
    target_look_x: f32,
    target_look_y: f32,
    /// Base eyelid openness (1.0 = awake, 0.14 = sleepy) — smooth slow transitions
    openness: f32,
    /// 0.0 = normal oval, 1.0 = happy curved ^ ^ arc
    happy_blend: f32,
    /// 0.0 = hidden, 1.0 = paw fully raised & waving
    paw_blend: f32,
    /// Smoothed music bass energy for gentle groove bob
    smooth_bass: f32,
    /// Notification happy ^ ^ smile timer (seconds remaining)
    notif_happy_timer: f32,
    /// Animation timers
    total_time: f32,
    phase_time: f32,
    blink_timer: f32,
    blink_progress: f32, // < 0 means not blinking, 0..1 means blinking
    double_blink_queued: bool,
    saccade_timer: f32,
    z_time: f32,
    last_input_tick: u32,
    rng_state: u32,
}

impl IdleEyes {
    pub fn new() -> Self {
        Self {
            phase: EyePhase::Hidden,
            presence: 0.0,
            presence_vel: 0.0,
            look_x: 0.0,
            look_y: 0.0,
            look_x_vel: 0.0,
            look_y_vel: 0.0,
            target_look_x: 0.0,
            target_look_y: 0.0,
            openness: 0.18,
            happy_blend: 0.0,
            paw_blend: 0.0,
            smooth_bass: 0.0,
            notif_happy_timer: 0.0,
            total_time: 0.0,
            phase_time: 0.0,
            blink_timer: 3.4,
            blink_progress: -1.0,
            double_blink_queued: false,
            saccade_timer: 3.0,
            z_time: 0.0,
            last_input_tick: read_last_input_tick(),
            rng_state: 0x3039_91A7,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.phase != EyePhase::Hidden || self.presence > 0.008 || self.presence_vel.abs() > 0.01
    }

    pub fn time(&self) -> f32 {
        self.total_time
    }

    #[allow(dead_code)]
    pub fn dismiss(&mut self) {
        self.phase = EyePhase::Hidden;
        self.phase_time = 0.0;
    }

    /// Trigger a brief joyful `^ ^` smile on the eyes when a Windows notification arrives.
    pub fn on_notification(&mut self) {
        self.notif_happy_timer = 2.0;
    }

    fn next_rand(&mut self) -> f32 {
        // Fast deterministic xorshift32 -> [0.0, 1.0)
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x & 0x00FF_FFFF) as f32 / 16_777_216.0
    }

    /// Natural asymmetric blink lid factor: fast crisp close (~85ms), tiny pause (~40ms), soft open (~155ms).
    fn blink_lid_factor(&self) -> f32 {
        if self.blink_progress < 0.0 {
            return 1.0;
        }
        let p = self.blink_progress.clamp(0.0, 1.0);
        if p < 0.30 {
            // Smooth ease-in close
            let t = p / 0.30;
            1.0 - t * t * 0.93
        } else if p < 0.44 {
            // Brief natural closed hold
            0.07
        } else {
            // Soft cubic ease-out open
            let t = (p - 0.44) / 0.56;
            let ease = 1.0 - (1.0 - t).powi(3);
            0.07 + ease * 0.93
        }
    }

    pub fn update(&mut self, dt: f32, ctx: EyeContext) {
        let dt = dt.clamp(0.001, 0.05);
        self.total_time += dt;

        if !ctx.can_show || ctx.idle_threshold_secs == 0 {
            self.phase = EyePhase::Hidden;
        } else {
            let cur_input = read_last_input_tick();
            let now_tick = unsafe { GetTickCount() };
            let idle_ms = now_tick.wrapping_sub(cur_input);
            let threshold_ms = (ctx.idle_threshold_secs as u32).saturating_mul(1000);

            let is_night = {
                let st = unsafe { GetLocalTime() };
                st.wHour >= 23 || st.wHour < 6
            };
            let sleepy_after_secs = if is_night || ctx.low_battery {
                20.0
            } else {
                38.0
            };

            match self.phase {
                EyePhase::Hidden => {
                    if idle_ms >= threshold_ms {
                        self.phase = EyePhase::Awake;
                        self.phase_time = 0.0;
                        self.last_input_tick = cur_input;
                        self.target_look_x = 0.0;
                        self.target_look_y = 0.0;
                        self.openness = 0.16; // Gently wake up from closed slit
                        self.blink_timer = 2.6 + self.next_rand() * 2.8;
                        self.saccade_timer = 2.8 + self.next_rand() * 2.6;
                    }
                }
                EyePhase::Awake | EyePhase::Sleepy => {
                    if cur_input != self.last_input_tick {
                        // User touched mouse/keyboard: softly look at cursor, smile ^ ^ & wave paw
                        self.last_input_tick = cur_input;
                        let (gx, gy) = if ctx.follow_mouse {
                            cursor_gaze_target(
                                ctx.notch_center_screen_x,
                                ctx.notch_top_screen_y,
                                ctx.dpi_scale,
                            )
                        } else {
                            (0.0, 0.0)
                        };
                        self.target_look_x = gx;
                        self.target_look_y = gy;
                        self.phase = EyePhase::Greeting;
                        self.phase_time = 0.0;
                    } else {
                        self.phase_time += dt;
                        if self.phase == EyePhase::Awake && self.phase_time >= sleepy_after_secs {
                            self.phase = EyePhase::Sleepy;
                            self.phase_time = 0.0;
                            self.z_time = 0.0;
                            self.target_look_x = 0.0;
                            self.target_look_y = 0.5;
                        }
                    }
                }
                EyePhase::Greeting => {
                    self.phase_time += dt;
                    // Gently follow cursor while waving
                    let (gx, gy) = if ctx.follow_mouse {
                        cursor_gaze_target(
                            ctx.notch_center_screen_x,
                            ctx.notch_top_screen_y,
                            ctx.dpi_scale,
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    self.target_look_x = gx;
                    self.target_look_y = gy;
                    if self.phase_time >= 1.85 {
                        self.phase = EyePhase::Hidden;
                        self.phase_time = 0.0;
                    }
                }
            }
        }

        // Silky, unhurried presence spring (k=48, d=14 — critically damped, zero pop-in)
        let target_presence = if self.phase == EyePhase::Hidden {
            0.0
        } else {
            1.0
        };
        let acc = (target_presence - self.presence) * 48.0 - self.presence_vel * 14.0;
        self.presence_vel += acc * dt;
        self.presence = (self.presence + self.presence_vel * dt).clamp(0.0, 1.0);
        if (target_presence - self.presence).abs() < 0.002 && self.presence_vel.abs() < 0.015 {
            self.presence = target_presence;
            self.presence_vel = 0.0;
        }

        // Calm, natural gaze glances & asymmetric blinking while Awake
        if self.phase == EyePhase::Awake {
            self.saccade_timer -= dt;
            if self.saccade_timer <= 0.0 {
                self.saccade_timer = 3.2 + self.next_rand() * 3.4;
                let r = self.next_rand();
                if r < 0.42 {
                    self.target_look_x = 0.0;
                    self.target_look_y = 0.0;
                } else {
                    self.target_look_x = (self.next_rand() * 2.0 - 1.0) * 2.8;
                    self.target_look_y = (self.next_rand() * 2.0 - 1.0) * 0.75;
                }
            }

            if self.blink_progress >= 0.0 {
                // ~280ms per blink (natural human cadence)
                self.blink_progress += dt / 0.28;
                if self.blink_progress >= 1.0 {
                    self.blink_progress = -1.0;
                    if self.double_blink_queued {
                        self.double_blink_queued = false;
                        // Natural 140ms pause before the second blink
                        self.blink_timer = 0.14;
                    } else {
                        self.blink_timer = 3.6 + self.next_rand() * 3.6;
                    }
                }
            } else {
                self.blink_timer -= dt;
                if self.blink_timer <= 0.0 {
                    self.blink_progress = 0.0;
                    self.double_blink_queued = self.next_rand() < 0.18;
                }
            }
        } else {
            self.blink_progress = -1.0;
            self.double_blink_queued = false;
        }

        if self.phase == EyePhase::Sleepy {
            self.z_time = (self.z_time + dt) % 2.4;
        }

        // Smooth bass energy for gentle groove sway
        let bass_target = if ctx.music_playing {
            ctx.bass_energy.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.smooth_bass += (bass_target - self.smooth_bass) * (dt * 5.0).min(1.0);

        // Critically-damped spring for gaze (k=28, d=10.5 — organic ease-in-out, never twitchy)
        let ax = (self.target_look_x - self.look_x) * 28.0 - self.look_x_vel * 10.5;
        let ay = (self.target_look_y - self.look_y) * 28.0 - self.look_y_vel * 10.5;
        self.look_x_vel += ax * dt;
        self.look_y_vel += ay * dt;
        self.look_x += self.look_x_vel * dt;
        self.look_y += self.look_y_vel * dt;

        // Base eyelid openness (slow, natural droop when sleepy; gentle wake-up when appearing)
        let (target_open, open_speed) = match self.phase {
            EyePhase::Awake => {
                let base = if ctx.high_load {
                    0.76
                } else if ctx.low_battery {
                    0.82
                } else {
                    1.0
                };
                (base, 5.5)
            }
            EyePhase::Sleepy => (0.14, 2.2), // Heavy, slow drowsy droop
            EyePhase::Greeting => (1.0, 7.0),
            EyePhase::Hidden => (0.16, 4.5),
        };
        self.openness += (target_open - self.openness) * (dt * open_speed).min(1.0);

        // Smooth morph into happy ^ ^ arc (Greeting or recent Notification)
        if self.notif_happy_timer > 0.0 {
            self.notif_happy_timer = (self.notif_happy_timer - dt).max(0.0);
        }
        let target_happy = if self.phase == EyePhase::Greeting || self.notif_happy_timer > 0.0 {
            1.0
        } else {
            0.0
        };
        self.happy_blend += (target_happy - self.happy_blend) * (dt * 7.5).min(1.0);

        // Smooth paw rise & tuck during Greeting
        let target_paw = if self.phase == EyePhase::Greeting && self.phase_time < 1.30 {
            1.0
        } else {
            0.0
        };
        self.paw_blend += (target_paw - self.paw_blend) * (dt * 7.0).min(1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw(
        &self,
        ctx: &ID2D1DeviceContext,
        factory: &ID2D1Factory1,
        text_format: &IDWriteTextFormat,
        brush: &ID2D1SolidColorBrush,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        eye_style: &str,
        accent: D2D1_COLOR_F,
        music_playing: bool,
        _bass_energy: f32,
    ) {
        let raw_p = self.presence.clamp(0.0, 1.0);
        if raw_p < 0.01 {
            return;
        }
        // Smoothstep alpha for silky fade-in / fade-out
        let alpha = raw_p * raw_p * (3.0 - 2.0 * raw_p);

        let center_x = left + w * 0.5;
        let beat_bob = if music_playing && self.phase == EyePhase::Awake {
            -self.smooth_bass * 0.9
        } else {
            0.0
        };
        // Subtle organic living breath drift (barely perceptible, stops eyes feeling frozen)
        let breath_x = if self.phase == EyePhase::Awake {
            (self.total_time * 0.72).sin() * 0.28
        } else {
            0.0
        };
        let breath_y = match self.phase {
            EyePhase::Awake => (self.total_time * 1.15).sin() * 0.22,
            EyePhase::Sleepy => (self.total_time * 1.25).sin() * 0.30,
            EyePhase::Greeting => -self.happy_blend * 0.7,
            EyePhase::Hidden => 0.0,
        };
        let center_y = top + h * 0.5 + beat_bob + breath_y;

        let (core_rgb, glow_rgb, has_glow) = match eye_style {
            "neon" => (
                (
                    (0.75 + accent.r * 0.25).min(1.0),
                    (0.78 + accent.g * 0.22).min(1.0),
                    (0.82 + accent.b * 0.18).min(1.0),
                ),
                (accent.r, accent.g, accent.b),
                true,
            ),
            "amber" => ((1.0, 0.92, 0.76), (1.0, 0.68, 0.24), true),
            "ice" => ((0.96, 0.98, 1.0), (0.62, 0.84, 1.0), true),
            "purple" => ((0.90, 0.76, 1.0), (0.66, 0.33, 0.97), true),
            "pink" => ((1.0, 0.78, 0.88), (1.0, 0.22, 0.50), true),
            "accent" => ((accent.r, accent.g, accent.b), (accent.r, accent.g, accent.b), true),
            _ => ((1.0, 1.0, 1.0), (1.0, 1.0, 1.0), false), // "white" — pure crisp white
        };

        let mood_dim = if !has_glow {
            match self.phase {
                EyePhase::Sleepy => 0.85,
                _ => 1.0,
            }
        } else {
            match self.phase {
                EyePhase::Sleepy => 0.55,
                EyePhase::Greeting => 1.0,
                _ => 0.90 + 0.08 * (self.total_time * 1.2).sin(),
            }
        };

        // Direct asymmetric blink factor + subtle squash & stretch for organic elasticity
        let blink_f = self.blink_lid_factor();
        let effective_open = (self.openness * blink_f).clamp(0.06, 1.15);
        let squash = (1.0 - blink_f) * 0.35;
        let rx = 4.2f32 + squash;
        let ry = (effective_open * 6.2).max(0.85);
        let eye_y = center_y + self.look_y;

        // Draw left & right eyes (symmetric horizontal spacing)
        for &offset_x in &[-11.5f32, 11.5f32] {
            let ex = center_x + offset_x + self.look_x + breath_x;

            // 1. Optional colored outer glow (disabled for pure crisp "white" style)
            if has_glow {
                let glow_a = alpha * mood_dim * 0.16;
                brush.SetColor(&D2D1_COLOR_F {
                    r: glow_rgb.0,
                    g: glow_rgb.1,
                    b: glow_rgb.2,
                    a: glow_a,
                });
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: ex, y: eye_y },
                        radiusX: rx * 2.35,
                        radiusY: 2.0 + ry * 1.85,
                    },
                    brush,
                );
                brush.SetColor(&D2D1_COLOR_F {
                    r: glow_rgb.0,
                    g: glow_rgb.1,
                    b: glow_rgb.2,
                    a: glow_a * 1.35,
                });
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: ex, y: eye_y },
                        radiusX: rx * 1.55,
                        radiusY: 1.2 + ry * 1.35,
                    },
                    brush,
                );
            }

            // 2. Normal oval eye (smoothly fades out as happy ^ ^ fades in)
            let oval_a = (1.0 - self.happy_blend) * alpha * mood_dim;
            if oval_a > 0.01 {
                brush.SetColor(&D2D1_COLOR_F {
                    r: core_rgb.0,
                    g: core_rgb.1,
                    b: core_rgb.2,
                    a: oval_a,
                });
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: ex, y: eye_y },
                        radiusX: rx,
                        radiusY: ry,
                    },
                    brush,
                );
            }

            // 3. Happy curved eye arc ^ ^
            let happy_a = self.happy_blend * alpha;
            if happy_a > 0.01 {
                if let Ok(path) = factory.CreatePathGeometry() {
                    if let Ok(sink) = path.Open() {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: ex - 4.6,
                                y: eye_y + 2.0,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: D2D_POINT_2F {
                                x: ex - 2.2,
                                y: eye_y - 3.6,
                            },
                            point2: D2D_POINT_2F {
                                x: ex + 2.2,
                                y: eye_y - 3.6,
                            },
                            point3: D2D_POINT_2F {
                                x: ex + 4.6,
                                y: eye_y + 2.0,
                            },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                        brush.SetColor(&D2D1_COLOR_F {
                            r: core_rgb.0,
                            g: core_rgb.1,
                            b: core_rgb.2,
                            a: happy_a,
                        });
                        ctx.DrawGeometry(&path, brush, 2.3, None);
                    }
                }
            }
        }

        // 4. Warm, natural waving paw on the right during Greeting (~6.8 rad/s friendly swing)
        let paw_eased = self.paw_blend * self.paw_blend * (3.0 - 2.0 * self.paw_blend);
        let paw_a = paw_eased * alpha;
        if paw_a > 0.02 {
            let wave = (self.phase_time * 6.8).sin() * 2.0 * paw_eased;
            let wave_arc = -(self.phase_time * 6.8).cos().abs() * 0.6 * paw_eased;
            let px = center_x + 27.0 + wave;
            let py = center_y + 7.5 + wave_arc + (1.0 - paw_eased) * 9.0;
            let sc = 0.78 + paw_eased * 0.22;
            brush.SetColor(&D2D1_COLOR_F {
                r: core_rgb.0,
                g: core_rgb.1,
                b: core_rgb.2,
                a: paw_a * 0.96,
            });
            // Main paw pad + 4 toe pads
            let pads: [(f32, f32, f32, f32); 5] = [
                (0.0, -4.0, 3.7, 3.2),
                (-2.7, -7.5, 1.35, 1.55),
                (0.0, -8.4, 1.35, 1.65),
                (2.7, -7.5, 1.35, 1.55),
                (-4.0, -3.1, 1.25, 1.45),
            ];
            for (ox, oy, prx, pry) in pads {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: px + ox * sc,
                            y: py + oy * sc,
                        },
                        radiusX: prx * sc,
                        radiusY: pry * sc,
                    },
                    brush,
                );
            }
        }

        // 5. Slow, dreamy floating "z" during Sleepy mode (2.4s calm drift with gentle sway)
        if self.phase == EyePhase::Sleepy && alpha > 0.2 {
            let t = (self.z_time / 2.4).clamp(0.0, 1.0);
            let fade = (t * PI).sin().powf(1.3);
            let za = alpha * 0.75 * fade;
            if za > 0.02 {
                brush.SetColor(&D2D1_COLOR_F {
                    r: core_rgb.0,
                    g: core_rgb.1,
                    b: core_rgb.2,
                    a: za,
                });
                let sway = (t * PI * 1.6).sin() * 1.6;
                let zx = center_x + 20.0 + t * 6.5 + sway;
                let zy = center_y - 5.5 - t * 8.5;
                let z_rect = D2D_RECT_F {
                    left: zx - 8.0,
                    top: zy - 8.0,
                    right: zx + 8.0,
                    bottom: zy + 8.0,
                };
                let z_w: Vec<u16> = "z".encode_utf16().collect();
                ctx.DrawText(
                    &z_w,
                    text_format,
                    &z_rect,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
}

/// Draws a standalone crisp pure-white `^ ^` happy eye pair (used for Notification HUD reaction).
pub unsafe fn draw_happy_eyes_pair(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    scale: f32,
    alpha: f32,
) {
    let spacing = 7.2 * scale;
    let hw = 3.8 * scale;
    let dip = 1.6 * scale;
    let peak = 3.1 * scale;
    brush.SetColor(&D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha.clamp(0.0, 1.0),
    });
    for &ox in &[-spacing, spacing] {
        let ex = cx + ox;
        if let Ok(path) = factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: ex - hw,
                        y: cy + dip,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F {
                        x: ex - hw * 0.48,
                        y: cy - peak,
                    },
                    point2: D2D_POINT_2F {
                        x: ex + hw * 0.48,
                        y: cy - peak,
                    },
                    point3: D2D_POINT_2F {
                        x: ex + hw,
                        y: cy + dip,
                    },
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                ctx.DrawGeometry(&path, brush, 2.1 * scale, None);
            }
        }
    }
}

pub fn is_idle_ready(threshold_secs: u16) -> bool {
    if threshold_secs == 0 {
        return false;
    }
    let last = read_last_input_tick();
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(last) >= (threshold_secs as u32).saturating_mul(1000)
}

fn read_last_input_tick() -> u32 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii).as_bool() {
            lii.dwTime
        } else {
            GetTickCount()
        }
    }
}

fn cursor_gaze_target(notch_cx: f32, notch_top: f32, dpi: f32) -> (f32, f32) {
    let mut pt = POINT::default();
    let ok = unsafe { GetCursorPos(&mut pt).is_ok() };
    if !ok {
        return (0.0, 0.0);
    }
    let d = dpi.max(1.0);
    let gx = (((pt.x as f32 - notch_cx) / 60.0) / d).clamp(-3.5, 3.5);
    let gy = (((pt.y as f32 - notch_top) / 80.0) / d).clamp(-1.0, 2.0);
    (gx, gy)
}
