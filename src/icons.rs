use crate::sysmon::OemBrand;
use std::cell::RefCell;
use std::f32::consts::PI;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
};

thread_local! {
    static ROUND_STROKE: RefCell<Option<ID2D1StrokeStyle>> = const { RefCell::new(None) };
}

/// Initializes a shared rounded-cap/rounded-join stroke style on the UI thread for crisp vector arcs.
pub unsafe fn init_round_stroke_style(factory: &ID2D1Factory1) {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    if let Ok(style) = ID2D1Factory::CreateStrokeStyle(factory, &props, None) {
        ROUND_STROKE.with(|cell| {
            *cell.borrow_mut() = Some(style);
        });
    }
}

/// Releases the cached stroke style before D2D factory teardown.
pub fn clear_round_stroke_style() {
    ROUND_STROKE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// Normalized Apple HIG vector stroke weight (`1.55 px` on a `16 px` reference grid).
#[inline]
pub fn stroke_for(size: f32) -> f32 {
    (size / 16.0) * 1.55
}

#[inline]
fn with_round_stroke<F: FnOnce(Option<&ID2D1StrokeStyle>)>(f: F) {
    ROUND_STROKE.with(|cell| {
        let borrow = cell.borrow();
        f(borrow.as_ref());
    });
}

/// Crisp vector speaker icon with 0..3 curved waves or mute slash.
pub unsafe fn draw_volume_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    percent: u8,
    muted: bool,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    // Speaker cone polygon
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx - 7.0 * s,
                    y: cy - 2.6 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: cx - 4.0 * s,
                y: cy - 2.6 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 0.5 * s,
                y: cy - 6.0 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 0.5 * s,
                y: cy + 6.0 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 4.0 * s,
                y: cy + 2.6 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 7.0 * s,
                y: cy + 2.6 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }

    let sw = stroke_for(size);
    if muted || percent == 0 {
        // Clean crisp X next to speaker
        let x1 = cx + 2.2 * s;
        let x2 = cx + 7.2 * s;
        let y1 = cy - 2.6 * s;
        let y2 = cy + 2.6 * s;
        with_round_stroke(|st| {
            ctx.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                brush,
                sw,
                st,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: x2, y: y1 },
                D2D_POINT_2F { x: x1, y: y2 },
                brush,
                sw,
                st,
            );
        });
        return;
    }

    // 1..3 concentric sound-wave arcs
    let waves = if percent >= 66 {
        3
    } else if percent >= 30 {
        2
    } else {
        1
    };

    with_round_stroke(|st| {
        for w_idx in 0..waves {
            let rad = (3.0 + w_idx as f32 * 2.4) * s;
            let segs = 8;
            let start_a = -0.68f32;
            let end_a = 0.68f32;
            let mut prev = D2D_POINT_2F {
                x: cx + rad * start_a.cos(),
                y: cy + rad * start_a.sin(),
            };
            for step in 1..=segs {
                let t = step as f32 / segs as f32;
                let a = start_a + (end_a - start_a) * t;
                let next = D2D_POINT_2F {
                    x: cx + rad * a.cos(),
                    y: cy + rad * a.sin(),
                };
                ctx.DrawLine(prev, next, brush, sw * 0.96, st);
                prev = next;
            }
        }
    });
}

/// Crisp vector battery icon with live charge fill + optional charging bolt.
pub unsafe fn draw_battery_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    percent: u8,
    charging: bool,
    outline_brush: &ID2D1SolidColorBrush,
    fill_brush: &ID2D1SolidColorBrush,
) {
    let s = size / 20.0;
    let body_w = 18.0 * s;
    let body_h = 10.5 * s;
    let left = cx - body_w * 0.5 - 1.0 * s;
    let top = cy - body_h * 0.5;

    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left,
            top,
            right: left + body_w,
            bottom: top + body_h,
        },
        radiusX: 2.8 * s,
        radiusY: 2.8 * s,
    };
    ctx.DrawRoundedRectangle(&body, outline_brush, stroke_for(size), None);

    // Positive battery terminal nub
    let nub = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: left + body_w + 1.0 * s,
            top: cy - 2.3 * s,
            right: left + body_w + 2.8 * s,
            bottom: cy + 2.3 * s,
        },
        radiusX: 1.0 * s,
        radiusY: 1.0 * s,
    };
    ctx.FillRoundedRectangle(&nub, outline_brush);

    // Inner charge fill
    let pad = 2.0 * s;
    let max_fill_w = body_w - pad * 2.0;
    let fill_w = (max_fill_w * (percent as f32 / 100.0).clamp(0.0, 1.0)).max(2.0 * s);
    let inner = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: left + pad,
            top: top + pad,
            right: left + pad + fill_w,
            bottom: top + body_h - pad,
        },
        radiusX: 1.4 * s,
        radiusY: 1.4 * s,
    };
    ctx.FillRoundedRectangle(&inner, fill_brush);

    if charging {
        // Sleek geometric lightning bolt centered over the battery
        if let Ok(path) = factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                let bx = left + body_w * 0.5;
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: bx + 1.2 * s,
                        y: cy - 6.8 * s,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(D2D_POINT_2F {
                    x: bx - 3.0 * s,
                    y: cy + 0.6 * s,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: bx + 0.2 * s,
                    y: cy + 0.6 * s,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: bx - 1.2 * s,
                    y: cy + 6.8 * s,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: bx + 3.0 * s,
                    y: cy - 0.6 * s,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: bx - 0.2 * s,
                    y: cy - 0.6 * s,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                ctx.FillGeometry(&path, outline_brush, None);
            }
        }
    }
}

/// Crisp vector Caps Lock keycap + upward arrow icon.
pub unsafe fn draw_capslock_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let key = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 8.0 * s,
            top: cy - 8.0 * s,
            right: cx + 8.0 * s,
            bottom: cy + 8.0 * s,
        },
        radiusX: 3.5 * s,
        radiusY: 3.5 * s,
    };
    ctx.DrawRoundedRectangle(&key, brush, stroke_for(size), None);

    // Upward arrow head
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx,
                    y: cy - 4.6 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: cx + 4.2 * s,
                y: cy + 0.2 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx + 1.8 * s,
                y: cy + 0.2 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx + 1.8 * s,
                y: cy + 2.4 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 1.8 * s,
                y: cy + 2.4 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 1.8 * s,
                y: cy + 0.2 * s,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 4.2 * s,
                y: cy + 0.2 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }

    // Bottom bar under arrow
    let bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 2.4 * s,
            top: cy + 3.8 * s,
            right: cx + 2.4 * s,
            bottom: cy + 5.2 * s,
        },
        radiusX: 0.7 * s,
        radiusY: 0.7 * s,
    };
    ctx.FillRoundedRectangle(&bar, brush);
}

/// Crisp geometric vector weather icon (sun, partly cloudy, cloud, rain, snow, storm).
pub unsafe fn draw_weather_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    wmo_icon: &str,
    sun_brush: &ID2D1SolidColorBrush,
    cloud_brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let sw = stroke_for(size);
    let draw_sun = |sx: f32, sy: f32, r: f32| {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: sx, y: sy },
                radiusX: r,
                radiusY: r,
            },
            sun_brush,
        );
        with_round_stroke(|st| {
            for i in 0..8 {
                let a = i as f32 * (PI / 4.0);
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: sx + (r + 1.5 * s) * a.cos(),
                        y: sy + (r + 1.5 * s) * a.sin(),
                    },
                    D2D_POINT_2F {
                        x: sx + (r + 3.2 * s) * a.cos(),
                        y: sy + (r + 3.2 * s) * a.sin(),
                    },
                    sun_brush,
                    sw * 0.95,
                    st,
                );
            }
        });
    };

    let draw_cloud = |kx: f32, ky: f32, scale: f32| {
        let sc = s * scale;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: kx - 3.2 * sc,
                    y: ky + 1.0 * sc,
                },
                radiusX: 3.4 * sc,
                radiusY: 3.2 * sc,
            },
            cloud_brush,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: kx + 0.4 * sc,
                    y: ky - 1.2 * sc,
                },
                radiusX: 4.2 * sc,
                radiusY: 4.0 * sc,
            },
            cloud_brush,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: kx + 4.0 * sc,
                    y: ky + 1.2 * sc,
                },
                radiusX: 3.0 * sc,
                radiusY: 2.8 * sc,
            },
            cloud_brush,
        );
        let base = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: kx - 6.0 * sc,
                top: ky + 1.0 * sc,
                right: kx + 6.6 * sc,
                bottom: ky + 4.2 * sc,
            },
            radiusX: 1.6 * sc,
            radiusY: 1.6 * sc,
        };
        ctx.FillRoundedRectangle(&base, cloud_brush);
    };

    match wmo_icon {
        "☀" => draw_sun(cx, cy, 4.0 * s),
        "⛅" => {
            draw_sun(cx - 2.6 * s, cy - 2.6 * s, 3.0 * s);
            draw_cloud(cx + 1.2 * s, cy + 1.5 * s, 0.88);
        }
        "🌧" | "🌦" => {
            draw_cloud(cx, cy - 1.6 * s, 0.9);
            with_round_stroke(|st| {
                for dx in [-3.2f32, 0.0, 3.2] {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx + dx * s,
                            y: cy + 3.2 * s,
                        },
                        D2D_POINT_2F {
                            x: cx + (dx - 1.0) * s,
                            y: cy + 6.4 * s,
                        },
                        sun_brush,
                        sw,
                        st,
                    );
                }
            });
        }
        "❄" => {
            draw_cloud(cx, cy - 1.6 * s, 0.9);
            for dx in [-3.2f32, 0.0, 3.2] {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + dx * s,
                            y: cy + 5.0 * s,
                        },
                        radiusX: 1.1 * s,
                        radiusY: 1.1 * s,
                    },
                    cloud_brush,
                );
            }
        }
        _ => draw_cloud(cx, cy, 0.95),
    }
}

/// Crisp vector Play triangle (optically centered inside circular transport controls).
pub unsafe fn draw_play_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            // Centroid at cx + 0.0*s (shifted +0.8*s right of naive bounds for optical balance)
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx - 2.8 * s,
                    y: cy - 5.2 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: cx + 5.6 * s,
                y: cy,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 2.8 * s,
                y: cy + 5.2 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }
}

/// Crisp vector Pause bars.
pub unsafe fn draw_pause_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let bar_w = 3.0 * s;
    let bar_h = 10.2 * s;
    let gap = 2.6 * s;
    let left_bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - gap * 0.5 - bar_w,
            top: cy - bar_h * 0.5,
            right: cx - gap * 0.5,
            bottom: cy + bar_h * 0.5,
        },
        radiusX: 1.2 * s,
        radiusY: 1.2 * s,
    };
    let right_bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + gap * 0.5,
            top: cy - bar_h * 0.5,
            right: cx + gap * 0.5 + bar_w,
            bottom: cy + bar_h * 0.5,
        },
        radiusX: 1.2 * s,
        radiusY: 1.2 * s,
    };
    ctx.FillRoundedRectangle(&left_bar, brush);
    ctx.FillRoundedRectangle(&right_bar, brush);
}

/// Crisp vector Previous Track icon (left bar + left triangle).
pub unsafe fn draw_prev_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.2 * s,
            top: cy - 4.6 * s,
            right: cx - 3.4 * s,
            bottom: cy + 4.6 * s,
        },
        radiusX: 0.9 * s,
        radiusY: 0.9 * s,
    };
    ctx.FillRoundedRectangle(&bar, brush);

    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx + 4.8 * s,
                    y: cy - 4.6 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: cx - 2.8 * s,
                y: cy,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx + 4.8 * s,
                y: cy + 4.6 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }
}

/// Crisp vector Next Track icon (right triangle + right bar).
pub unsafe fn draw_next_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 3.4 * s,
            top: cy - 4.6 * s,
            right: cx + 5.2 * s,
            bottom: cy + 4.6 * s,
        },
        radiusX: 0.9 * s,
        radiusY: 0.9 * s,
    };
    ctx.FillRoundedRectangle(&bar, brush);

    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx - 4.8 * s,
                    y: cy - 4.6 * s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: cx + 2.8 * s,
                y: cy,
            });
            sink.AddLine(D2D_POINT_2F {
                x: cx - 4.8 * s,
                y: cy + 4.6 * s,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }
}

/// Crisp vector Shuffle icon (two crossing arrows).
pub unsafe fn draw_shuffle_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.45 * s;
    // Top-left to bottom-right path
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.4 * s, y: cy - 3.2 * s },
        D2D_POINT_2F { x: cx - 2.2 * s, y: cy - 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.2 * s, y: cy - 3.2 * s },
        D2D_POINT_2F { x: cx + 2.2 * s, y: cy + 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.2 * s, y: cy + 3.2 * s },
        D2D_POINT_2F { x: cx + 5.2 * s, y: cy + 3.2 * s },
        brush,
        sw,
        None,
    );
    // Bottom-left to top-right path
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.4 * s, y: cy + 3.2 * s },
        D2D_POINT_2F { x: cx - 2.2 * s, y: cy + 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.2 * s, y: cy + 3.2 * s },
        D2D_POINT_2F { x: cx + 2.2 * s, y: cy - 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.2 * s, y: cy - 3.2 * s },
        D2D_POINT_2F { x: cx + 5.2 * s, y: cy - 3.2 * s },
        brush,
        sw,
        None,
    );
    // Top-right arrowhead
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.2 * s, y: cy - 5.0 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy - 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.2 * s, y: cy - 1.4 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy - 3.2 * s },
        brush,
        sw,
        None,
    );
    // Bottom-right arrowhead
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.2 * s, y: cy + 1.4 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy + 3.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.2 * s, y: cy + 5.0 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy + 3.2 * s },
        brush,
        sw,
        None,
    );
}

/// Crisp vector Repeat icon (rounded loop + arrowheads + center indicator dot for Repeat Track).
pub unsafe fn draw_repeat_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    single_track: bool,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.45 * s;
    let loop_rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.2 * s,
            top: cy - 3.6 * s,
            right: cx + 5.2 * s,
            bottom: cy + 3.6 * s,
        },
        radiusX: 2.6 * s,
        radiusY: 2.6 * s,
    };
    ctx.DrawRoundedRectangle(&loop_rr, brush, sw, None);

    // Top-right small chevron
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy - 5.4 * s },
        D2D_POINT_2F { x: cx + 4.4 * s, y: cy - 3.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy - 1.8 * s },
        D2D_POINT_2F { x: cx + 4.4 * s, y: cy - 3.6 * s },
        brush,
        sw,
        None,
    );

    // Bottom-left small chevron
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.4 * s, y: cy + 1.8 * s },
        D2D_POINT_2F { x: cx - 4.4 * s, y: cy + 3.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.4 * s, y: cy + 5.4 * s },
        D2D_POINT_2F { x: cx - 4.4 * s, y: cy + 3.6 * s },
        brush,
        sw,
        None,
    );

    if single_track {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 1.6 * s,
                radiusY: 1.6 * s,
            },
            brush,
        );
    }
}

/// Crisp vector Music Note icon (for Medya tab, optically centered around cx).
pub unsafe fn draw_music_note_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    let ox = 0.5 * s;
    with_round_stroke(|st| {
        // Left and right note stems
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 2.0 * s + ox, y: cy + 3.2 * s },
            D2D_POINT_2F { x: cx - 2.0 * s + ox, y: cy - 4.2 * s },
            brush,
            sw,
            st,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + 4.2 * s + ox, y: cy + 2.0 * s },
            D2D_POINT_2F { x: cx + 4.2 * s + ox, y: cy - 5.2 * s },
            brush,
            sw,
            st,
        );
        // Top connecting beam
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 2.0 * s + ox, y: cy - 4.2 * s },
            D2D_POINT_2F { x: cx + 4.2 * s + ox, y: cy - 5.2 * s },
            brush,
            sw * 1.35,
            st,
        );
    });
    // Two note heads
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx - 3.6 * s + ox, y: cy + 3.4 * s },
            radiusX: 2.2 * s,
            radiusY: 1.7 * s,
        },
        brush,
    );
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx + 2.6 * s + ox, y: cy + 2.2 * s },
            radiusX: 2.2 * s,
            radiusY: 1.7 * s,
        },
        brush,
    );
}

/// Crisp vector Clock icon (for Saat tab).
pub unsafe fn draw_clock_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    with_round_stroke(|st| {
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 5.4 * s,
                radiusY: 5.4 * s,
            },
            brush,
            sw,
            st,
        );
        // Vertical 12 o'clock hand
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F { x: cx, y: cy - 3.0 * s },
            brush,
            sw,
            st,
        );
        // Right-downward hand
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F { x: cx + 2.4 * s, y: cy + 1.4 * s },
            brush,
            sw,
            st,
        );
    });
}

/// Crisp vector Folder / Shelf icon (for Raf tab).
pub unsafe fn draw_folder_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    // Folder tab on top-left
    let tab = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.6 * s,
            top: cy - 4.6 * s,
            right: cx - 0.6 * s,
            bottom: cy - 1.8 * s,
        },
        radiusX: 1.2 * s,
        radiusY: 1.2 * s,
    };
    ctx.FillRoundedRectangle(&tab, brush);
    // Main folder body
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.8 * s,
            top: cy - 2.6 * s,
            right: cx + 5.8 * s,
            bottom: cy + 4.8 * s,
        },
        radiusX: 1.8 * s,
        radiusY: 1.8 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
}

/// Crisp vector Power symbol (for exit button).
pub unsafe fn draw_power_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    // Open arc from -50 deg to 230 deg (leaving gap at 12 o'clock)
    let rad = 4.6 * s;
    let segs = 14;
    let start_a = -0.35 * PI; // top-right
    let end_a = 1.35 * PI; // top-left
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx + rad * start_a.cos(),
            y: cy + rad * start_a.sin(),
        };
        for i in 1..=segs {
            let t = i as f32 / segs as f32;
            let a = start_a + (end_a - start_a) * t;
            let next = D2D_POINT_2F {
                x: cx + rad * a.cos(),
                y: cy + rad * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
        // Top vertical stem
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
            D2D_POINT_2F { x: cx, y: cy - 0.8 * s },
            brush,
            sw,
            st,
        );
    });
}

/// Crisp vector Clipboard icon (for Pano tab).
pub unsafe fn draw_clipboard_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.35 * s;
    // Top clip clasp
    let clip = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 2.4 * s,
            top: cy - 6.0 * s,
            right: cx + 2.4 * s,
            bottom: cy - 3.4 * s,
        },
        radiusX: 1.0 * s,
        radiusY: 1.0 * s,
    };
    ctx.FillRoundedRectangle(&clip, brush);
    // Board outline
    let board = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.8 * s,
            top: cy - 4.4 * s,
            right: cx + 4.8 * s,
            bottom: cy + 5.8 * s,
        },
        radiusX: 1.6 * s,
        radiusY: 1.6 * s,
    };
    ctx.DrawRoundedRectangle(&board, brush, sw, None);
    // Two mini text lines inside clipboard
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.4 * s, y: cy - 0.6 * s },
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy - 0.6 * s },
        brush,
        1.2 * s,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.4 * s, y: cy + 2.2 * s },
        D2D_POINT_2F { x: cx + 1.4 * s, y: cy + 2.2 * s },
        brush,
        1.2 * s,
        None,
    );
}

/// Crisp vector Pin icon (for pinning clipboard items).
pub unsafe fn draw_pin_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    filled: bool,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let head = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: cx, y: cy - 2.0 * s },
        radiusX: 2.8 * s,
        radiusY: 2.8 * s,
    };
    if filled {
        ctx.FillEllipse(&head, brush);
    } else {
        ctx.DrawEllipse(&head, brush, 1.3 * s, None);
    }
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 0.8 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.2 * s },
        brush,
        1.4 * s,
        None,
    );
}

/// Crisp vector Settings Gear icon (top-left corner).
pub unsafe fn draw_gear_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.4 * s;
    // Outer ring + inner hub
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 3.8 * s,
            radiusY: 3.8 * s,
        },
        brush,
        sw,
        None,
    );
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 1.4 * s,
            radiusY: 1.4 * s,
        },
        brush,
    );
    // 8 crisp gear teeth
    for i in 0..8 {
        let a = i as f32 * (PI / 4.0);
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx + 3.8 * s * a.cos(),
                y: cy + 3.8 * s * a.sin(),
            },
            D2D_POINT_2F {
                x: cx + 5.8 * s * a.cos(),
                y: cy + 5.8 * s * a.sin(),
            },
            brush,
            1.65 * s,
            None,
        );
    }
}

/// Crisp vector Headphones icon (for Bluetooth / audio device HUD).
pub unsafe fn draw_headphones_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let sw = stroke_for(size);
    // Smooth top headband arc (-PI to 0)
    let rad = 6.2 * s;
    let segs = 12;
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx - rad,
            y: cy + 0.6 * s,
        };
        for i in 1..=segs {
            let a = PI + (PI * i as f32 / segs as f32);
            let next = D2D_POINT_2F {
                x: cx + rad * a.cos(),
                y: cy + 0.6 * s + rad * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
    });
    // Left and right rounded earcups
    let left_cup = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 7.6 * s,
            top: cy + 0.2 * s,
            right: cx - 4.2 * s,
            bottom: cy + 6.4 * s,
        },
        radiusX: 1.7 * s,
        radiusY: 1.7 * s,
    };
    let right_cup = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 4.2 * s,
            top: cy + 0.2 * s,
            right: cx + 7.6 * s,
            bottom: cy + 6.4 * s,
        },
        radiusX: 1.7 * s,
        radiusY: 1.7 * s,
    };
    ctx.FillRoundedRectangle(&left_cup, brush);
    ctx.FillRoundedRectangle(&right_cup, brush);
}

/// Crisp AirPods / TWS stemmed earbuds vector silhouette (left + right pair).
pub unsafe fn draw_earbuds_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    // Left earbud head + stem
    let l_head = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 7.6 * s,
            top: cy - 5.6 * s,
            right: cx - 1.6 * s,
            bottom: cy - 0.2 * s,
        },
        radiusX: 2.7 * s,
        radiusY: 2.7 * s,
    };
    let l_stem = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.0 * s,
            top: cy - 1.4 * s,
            right: cx - 1.8 * s,
            bottom: cy + 6.4 * s,
        },
        radiusX: 1.1 * s,
        radiusY: 1.1 * s,
    };
    // Right earbud head + stem (mirrored)
    let r_head = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 1.6 * s,
            top: cy - 5.6 * s,
            right: cx + 7.6 * s,
            bottom: cy - 0.2 * s,
        },
        radiusX: 2.7 * s,
        radiusY: 2.7 * s,
    };
    let r_stem = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 1.8 * s,
            top: cy - 1.4 * s,
            right: cx + 4.0 * s,
            bottom: cy + 6.4 * s,
        },
        radiusX: 1.1 * s,
        radiusY: 1.1 * s,
    };
    ctx.FillRoundedRectangle(&l_head, brush);
    ctx.FillRoundedRectangle(&l_stem, brush);
    ctx.FillRoundedRectangle(&r_head, brush);
    ctx.FillRoundedRectangle(&r_stem, brush);
}

/// Crisp vector Wireless Mouse icon (body + scroll wheel + button divider).
pub unsafe fn draw_mouse_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let sw = stroke_for(size);
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.8 * s,
            top: cy - 7.0 * s,
            right: cx + 4.8 * s,
            bottom: cy + 7.0 * s,
        },
        radiusX: 4.5 * s,
        radiusY: 4.5 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 4.6 * s, y: cy - 1.2 * s },
        D2D_POINT_2F { x: cx + 4.6 * s, y: cy - 1.2 * s },
        brush,
        sw * 0.85,
        None,
    );
    let wheel = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 1.0 * s,
            top: cy - 5.2 * s,
            right: cx + 1.0 * s,
            bottom: cy - 2.0 * s,
        },
        radiusX: 0.9 * s,
        radiusY: 0.9 * s,
    };
    ctx.FillRoundedRectangle(&wheel, brush);
}

/// Crisp vector Wireless Keyboard icon (rounded deck + key rows + spacebar).
pub unsafe fn draw_keyboard_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let sw = 1.4 * s;
    let deck = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 8.0 * s,
            top: cy - 4.8 * s,
            right: cx + 8.0 * s,
            bottom: cy + 4.8 * s,
        },
        radiusX: 2.0 * s,
        radiusY: 2.0 * s,
    };
    ctx.DrawRoundedRectangle(&deck, brush, sw, None);
    for row in 0..2 {
        let ky = cy - 2.5 * s + row as f32 * 2.4 * s;
        for col in 0..5 {
            let kx = cx - 5.4 * s + col as f32 * 2.7 * s;
            let k = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: kx - 0.85 * s,
                    top: ky - 0.65 * s,
                    right: kx + 0.85 * s,
                    bottom: ky + 0.65 * s,
                },
                radiusX: 0.4 * s,
                radiusY: 0.4 * s,
            };
            ctx.FillRoundedRectangle(&k, brush);
        }
    }
    let space = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 3.6 * s,
            top: cy + 1.8 * s,
            right: cx + 3.6 * s,
            bottom: cy + 3.1 * s,
        },
        radiusX: 0.5 * s,
        radiusY: 0.5 * s,
    };
    ctx.FillRoundedRectangle(&space, brush);
}

/// Crisp vector Gamepad / Controller icon (ergonomic frame + D-pad + AB buttons).
pub unsafe fn draw_gamepad_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let sw = 1.45 * s;
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 7.8 * s,
            top: cy - 4.4 * s,
            right: cx + 7.8 * s,
            bottom: cy + 4.6 * s,
        },
        radiusX: 4.2 * s,
        radiusY: 4.2 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    // Left D-pad cross
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy + 0.1 * s },
        D2D_POINT_2F { x: cx - 2.2 * s, y: cy + 0.1 * s },
        brush,
        1.3 * s,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 3.7 * s, y: cy - 1.4 * s },
        D2D_POINT_2F { x: cx - 3.7 * s, y: cy + 1.6 * s },
        brush,
        1.3 * s,
        None,
    );
    // Right A/B action dots
    for (dx, dy) in [(2.8, 1.0), (4.8, -0.8)] {
        let dot = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx + dx * s, y: cy + dy * s },
            radiusX: 1.05 * s,
            radiusY: 1.05 * s,
        };
        ctx.FillEllipse(&dot, brush);
    }
}

/// Crisp vector Smartphone icon.
pub unsafe fn draw_phone_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let frame = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.4 * s,
            top: cy - 7.2 * s,
            right: cx + 4.4 * s,
            bottom: cy + 7.2 * s,
        },
        radiusX: 1.8 * s,
        radiusY: 1.8 * s,
    };
    ctx.DrawRoundedRectangle(&frame, brush, 1.45 * s, None);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.6 * s, y: cy + 5.2 * s },
        D2D_POINT_2F { x: cx + 1.6 * s, y: cy + 5.2 * s },
        brush,
        1.2 * s,
        None,
    );
}

/// Crisp vector Tablet icon.
pub unsafe fn draw_tablet_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let frame = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 7.2 * s,
            top: cy - 5.2 * s,
            right: cx + 7.2 * s,
            bottom: cy + 5.2 * s,
        },
        radiusX: 1.8 * s,
        radiusY: 1.8 * s,
    };
    ctx.DrawRoundedRectangle(&frame, brush, 1.45 * s, None);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.0 * s, y: cy + 3.4 * s },
        D2D_POINT_2F { x: cx + 2.0 * s, y: cy + 3.4 * s },
        brush,
        1.1 * s,
        None,
    );
}

/// Crisp vector Smartwatch icon.
pub unsafe fn draw_watch_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 18.0;
    let face = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.2 * s,
            top: cy - 4.4 * s,
            right: cx + 4.2 * s,
            bottom: cy + 4.4 * s,
        },
        radiusX: 2.0 * s,
        radiusY: 2.0 * s,
    };
    ctx.DrawRoundedRectangle(&face, brush, 1.45 * s, None);
    // Straps
    let top_s = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 2.2 * s,
            top: cy - 7.4 * s,
            right: cx + 2.2 * s,
            bottom: cy - 4.4 * s,
        },
        radiusX: 0.7 * s,
        radiusY: 0.7 * s,
    };
    let bot_s = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 2.2 * s,
            top: cy + 4.4 * s,
            right: cx + 2.2 * s,
            bottom: cy + 7.4 * s,
        },
        radiusX: 0.7 * s,
        radiusY: 0.7 * s,
    };
    ctx.FillRoundedRectangle(&top_s, brush);
    ctx.FillRoundedRectangle(&bot_s, brush);
    // Tiny clock hands
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy },
        D2D_POINT_2F { x: cx, y: cy - 2.2 * s },
        brush,
        1.1 * s,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy },
        D2D_POINT_2F { x: cx + 1.8 * s, y: cy + 0.6 * s },
        brush,
        1.1 * s,
        None,
    );
}

/// Crisp vector Activity / Pulse waveform icon for the System Monitor tab.
pub unsafe fn draw_activity_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    let pts = [
        D2D_POINT_2F { x: cx - 6.2 * s, y: cy + 0.5 * s },
        D2D_POINT_2F { x: cx - 3.4 * s, y: cy + 0.5 * s },
        D2D_POINT_2F { x: cx - 1.6 * s, y: cy - 4.8 * s },
        D2D_POINT_2F { x: cx + 1.2 * s, y: cy + 4.8 * s },
        D2D_POINT_2F { x: cx + 3.2 * s, y: cy - 1.2 * s },
        D2D_POINT_2F { x: cx + 6.2 * s, y: cy - 1.2 * s },
    ];
    with_round_stroke(|st| {
        for w in pts.windows(2) {
            ctx.DrawLine(w[0], w[1], brush, sw, st);
        }
    });
}

/// Crisp vector Leaf icon (Power Efficiency / Eco mode).
pub unsafe fn draw_leaf_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.4 * s;
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F { x: cx - 4.2 * s, y: cy + 4.2 * s },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: cx - 5.2 * s, y: cy - 2.0 * s },
                point2: D2D_POINT_2F { x: cx - 0.5 * s, y: cy - 5.4 * s },
                point3: D2D_POINT_2F { x: cx + 5.0 * s, y: cy - 5.0 * s },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: cx + 5.2 * s, y: cy + 0.8 * s },
                point2: D2D_POINT_2F { x: cx + 1.8 * s, y: cy + 4.8 * s },
                point3: D2D_POINT_2F { x: cx - 4.2 * s, y: cy + 4.2 * s },
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.DrawGeometry(&path, brush, sw, None);
        }
    }
    // Center vein + stem
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy + 5.2 * s },
        D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 1.8 * s },
        brush,
        sw * 0.9,
        None,
    );
}

/// Crisp vector Gauge / Balanced Dial icon (Balanced power mode).
pub unsafe fn draw_balance_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    let r = 5.4 * s;
    let segs = 12;
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx - r,
            y: cy + 2.2 * s,
        };
        for i in 1..=segs {
            let a = PI + (PI * i as f32 / segs as f32);
            let next = D2D_POINT_2F {
                x: cx + r * a.cos(),
                y: cy + 2.2 * s + r * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
        // Vertical centered needle + hub dot
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy + 2.2 * s },
            D2D_POINT_2F { x: cx, y: cy - 2.6 * s },
            brush,
            sw,
            st,
        );
    });
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy + 2.2 * s },
            radiusX: 1.5 * s,
            radiusY: 1.5 * s,
        },
        brush,
    );
}

/// Crisp vector Lightning Bolt icon (Best Performance power mode).
pub unsafe fn draw_bolt_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F { x: cx + 1.0 * s, y: cy - 5.8 * s },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F { x: cx - 4.2 * s, y: cy + 0.6 * s });
            sink.AddLine(D2D_POINT_2F { x: cx - 0.4 * s, y: cy + 0.6 * s });
            sink.AddLine(D2D_POINT_2F { x: cx - 1.4 * s, y: cy + 5.8 * s });
            sink.AddLine(D2D_POINT_2F { x: cx + 4.2 * s, y: cy - 0.8 * s });
            sink.AddLine(D2D_POINT_2F { x: cx + 0.4 * s, y: cy - 0.8 * s });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&path, brush, None);
        }
    }
}

/// Crisp vector Trash / Clean icon (Temp cleanup).
pub unsafe fn draw_trash_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.35 * s;
    // Lid bar + handle
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.0 * s, y: cy - 3.6 * s },
        D2D_POINT_2F { x: cx + 5.0 * s, y: cy - 3.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.8 * s, y: cy - 5.4 * s },
        D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 5.4 * s },
        brush,
        sw,
        None,
    );
    // Bin body
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 3.8 * s,
            top: cy - 3.4 * s,
            right: cx + 3.8 * s,
            bottom: cy + 5.2 * s,
        },
        radiusX: 1.2 * s,
        radiusY: 1.2 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    // Inner vertical ribs
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.4 * s, y: cy - 1.2 * s },
        D2D_POINT_2F { x: cx - 1.4 * s, y: cy + 3.0 * s },
        brush,
        sw * 0.85,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 1.4 * s, y: cy - 1.2 * s },
        D2D_POINT_2F { x: cx + 1.4 * s, y: cy + 3.0 * s },
        brush,
        sw * 0.85,
        None,
    );
}

/// Crisp vector RAM Stick / Memory Trim icon (System tab).
pub unsafe fn draw_ram_trim_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    // Horizontal DIMM body
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 6.0 * s,
            top: cy - 3.6 * s,
            right: cx + 6.0 * s,
            bottom: cy + 2.2 * s,
        },
        radiusX: 1.3 * s,
        radiusY: 1.3 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    // Three memory IC chips inside the DIMM
    for dx in [-3.4_f32, 0.0, 3.4] {
        let chip = D2D_RECT_F {
            left: cx + (dx - 1.0) * s,
            top: cy - 2.0 * s,
            right: cx + (dx + 1.0) * s,
            bottom: cy + 0.6 * s,
        };
        ctx.FillRectangle(&chip, brush);
    }
    // Bottom contact pins
    for dx in [-4.0_f32, -2.0, 0.0, 2.0, 4.0] {
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + dx * s, y: cy + 2.4 * s },
            D2D_POINT_2F { x: cx + dx * s, y: cy + 4.8 * s },
            brush,
            sw * 0.9,
            None,
        );
    }
}

/// Crisp vector 4-blade Cooling Fan icon (Performance & Thermal tab).
pub unsafe fn draw_fan_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = stroke_for(size);
    // Outer shroud ring
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 5.8 * s,
            radiusY: 5.8 * s,
        },
        brush,
        sw,
        None,
    );
    // Center hub
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 1.5 * s,
            radiusY: 1.5 * s,
        },
        brush,
    );
    // 4 curved-style fan blades
    let blades: [(f32, f32, f32, f32); 4] = [
        (0.0, -1.6, 2.6, -4.4),
        (1.6, 0.0, 4.4, 2.6),
        (0.0, 1.6, -2.6, 4.4),
        (-1.6, 0.0, -4.4, -2.6),
    ];
    for (x1, y1, x2, y2) in blades {
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx + x1 * s,
                y: cy + y1 * s,
            },
            D2D_POINT_2F {
                x: cx + x2 * s,
                y: cy + y2 * s,
            },
            brush,
            sw * 1.15,
            None,
        );
    }
}

/// Crisp vector Microchip / Hardware icon (Device Manager).
pub unsafe fn draw_chip_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.3 * s;
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 3.6 * s,
            top: cy - 3.6 * s,
            right: cx + 3.6 * s,
            bottom: cy + 3.6 * s,
        },
        radiusX: 1.3 * s,
        radiusY: 1.3 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    // Core dot
    let core = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 1.3 * s,
            top: cy - 1.3 * s,
            right: cx + 1.3 * s,
            bottom: cy + 1.3 * s,
        },
        radiusX: 0.5 * s,
        radiusY: 0.5 * s,
    };
    ctx.FillRoundedRectangle(&core, brush);
    // Pins on all 4 sides
    for off in [-1.6 * s, 1.6 * s] {
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + off, y: cy - 3.8 * s },
            D2D_POINT_2F { x: cx + off, y: cy - 5.6 * s },
            brush,
            sw * 0.9,
            None,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + off, y: cy + 3.8 * s },
            D2D_POINT_2F { x: cx + off, y: cy + 5.6 * s },
            brush,
            sw * 0.9,
            None,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 3.8 * s, y: cy + off },
            D2D_POINT_2F { x: cx - 5.6 * s, y: cy + off },
            brush,
            sw * 0.9,
            None,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + 3.8 * s, y: cy + off },
            D2D_POINT_2F { x: cx + 5.6 * s, y: cy + off },
            brush,
            sw * 0.9,
            None,
        );
    }
}

/// Crisp vector Padlock icon (Lock Workstation).
pub unsafe fn draw_lock_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.4 * s;
    // Shackle arch
    let r = 2.6 * s;
    let segs = 10;
    let mut prev = D2D_POINT_2F {
        x: cx - r,
        y: cy - 1.2 * s,
    };
    for i in 1..=segs {
        let a = PI + (PI * i as f32 / segs as f32);
        let next = D2D_POINT_2F {
            x: cx + r * a.cos(),
            y: cy - 2.6 * s + r * a.sin(),
        };
        ctx.DrawLine(prev, next, brush, sw, None);
        prev = next;
    }
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - r, y: cy - 2.6 * s },
        D2D_POINT_2F { x: cx - r, y: cy - 0.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + r, y: cy - 2.6 * s },
        D2D_POINT_2F { x: cx + r, y: cy - 0.6 * s },
        brush,
        sw,
        None,
    );
    // Lock body
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.4 * s,
            top: cy - 0.8 * s,
            right: cx + 4.4 * s,
            bottom: cy + 5.2 * s,
        },
        radiusX: 1.5 * s,
        radiusY: 1.5 * s,
    };
    ctx.DrawRoundedRectangle(&body, brush, sw, None);
    // Keyhole dot
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy + 2.2 * s },
            radiusX: 1.1 * s,
            radiusY: 1.1 * s,
        },
        brush,
    );
}

/// Crisp vector 2x2 rounded App Grid icon for the App Vault (Uygulama Kasası) tab.
pub unsafe fn draw_apps_grid_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 14.0;
    let sw = 1.35 * s;
    let cell = 4.2 * s;
    let gap = 2.0 * s;
    let half = cell + gap * 0.5;
    for row in 0..2 {
        for col in 0..2 {
            let x = cx - half + col as f32 * (cell + gap);
            let y = cy - half + row as f32 * (cell + gap);
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + cell,
                    bottom: y + cell,
                },
                radiusX: 1.2 * s,
                radiusY: 1.2 * s,
            };
            ctx.DrawRoundedRectangle(&rr, brush, sw, None);
        }
    }
}

/// Signature brand accent color for each Windows OEM control center.
pub fn oem_brand_color(brand: OemBrand) -> D2D1_COLOR_F {
    match brand {
        OemBrand::Omen => D2D1_COLOR_F { r: 1.00, g: 0.34, b: 0.28, a: 1.0 },
        OemBrand::MyHp => D2D1_COLOR_F { r: 0.05, g: 0.62, b: 0.90, a: 1.0 },
        OemBrand::ArmouryCrate => D2D1_COLOR_F { r: 0.94, g: 0.16, b: 0.24, a: 1.0 },
        OemBrand::GHelper => D2D1_COLOR_F { r: 0.32, g: 0.92, b: 1.00, a: 1.0 },
        OemBrand::LenovoVantage => D2D1_COLOR_F { r: 0.22, g: 0.56, b: 1.00, a: 1.0 },
        OemBrand::MsiCenter => D2D1_COLOR_F { r: 0.90, g: 0.18, b: 0.24, a: 1.0 },
        OemBrand::NitroSense => D2D1_COLOR_F { r: 0.95, g: 0.22, b: 0.22, a: 1.0 },
        OemBrand::PredatorSense => D2D1_COLOR_F { r: 0.24, g: 0.88, b: 0.94, a: 1.0 },
        OemBrand::Alienware => D2D1_COLOR_F { r: 0.52, g: 0.96, b: 1.00, a: 1.0 },
        OemBrand::Gigabyte => D2D1_COLOR_F { r: 1.00, g: 0.48, b: 0.14, a: 1.0 },
        OemBrand::RazerSynapse => D2D1_COLOR_F { r: 0.26, g: 0.98, b: 0.22, a: 1.0 },
        OemBrand::ControlCenter => D2D1_COLOR_F { r: 0.32, g: 0.90, b: 0.84, a: 1.0 },
    }
}

/// Crisp brand-specific Direct2D vector logo for all 12 Windows PC OEM control centers.
pub unsafe fn draw_oem_brand_logo(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brand: OemBrand,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let white = D2D1_COLOR_F { r: 0.96, g: 0.97, b: 1.0, a: 1.0 };
    let dark = D2D1_COLOR_F { r: 0.08, g: 0.10, b: 0.14, a: 1.0 };
    let accent = oem_brand_color(brand);

    match brand {
        OemBrand::Omen => {
            // Iconic HP OMEN coral-red/orange 45° diamond outline
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    let r = 6.2 * s;
                    sink.BeginFigure(D2D_POINT_2F { x: cx, y: cy - r }, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(D2D_POINT_2F { x: cx + r, y: cy });
                    sink.AddLine(D2D_POINT_2F { x: cx, y: cy + r });
                    sink.AddLine(D2D_POINT_2F { x: cx - r, y: cy });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    // Subtle warm glow underneath
                    let glow = D2D1_COLOR_F { r: 1.0, g: 0.42, b: 0.26, a: 0.32 };
                    brush.SetColor(&glow);
                    ctx.DrawGeometry(&path, brush, 2.8 * s, None);
                    // Crisp coral-red diamond stroke
                    brush.SetColor(&accent);
                    ctx.DrawGeometry(&path, brush, 1.65 * s, None);
                }
            }
        }
        OemBrand::MyHp => {
            // Iconic HP blue circle with slanted 'hp' strokes
            brush.SetColor(&accent);
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 6.4 * s,
                    radiusY: 6.4 * s,
                },
                brush,
            );
            brush.SetColor(&white);
            let sw = 1.25 * s;
            // Stylized slanted 'h'
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.3 * s, y: cy - 4.4 * s },
                D2D_POINT_2F { x: cx - 4.0 * s, y: cy + 3.2 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 3.1 * s, y: cy - 0.5 * s },
                D2D_POINT_2F { x: cx - 1.1 * s, y: cy - 0.5 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 1.1 * s, y: cy - 0.5 * s },
                D2D_POINT_2F { x: cx - 1.8 * s, y: cy + 3.2 * s },
                brush,
                sw,
                None,
            );
            // Stylized slanted 'p'
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 1.3 * s, y: cy - 0.8 * s },
                D2D_POINT_2F { x: cx - 0.2 * s, y: cy + 4.8 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 1.2 * s, y: cy - 0.6 * s },
                D2D_POINT_2F { x: cx + 3.4 * s, y: cy - 0.6 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 3.4 * s, y: cy - 0.6 * s },
                D2D_POINT_2F { x: cx + 2.8 * s, y: cy + 2.2 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 2.8 * s, y: cy + 2.2 * s },
                D2D_POINT_2F { x: cx + 0.6 * s, y: cy + 2.2 * s },
                brush,
                sw,
                None,
            );
        }
        OemBrand::ArmouryCrate => {
            // Iconic ROG angular eye wing (white top sweep + crimson eye core)
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx - 6.6 * s, y: cy + 0.6 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx - 1.8 * s, y: cy + 3.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 6.6 * s, y: cy - 3.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 2.2 * s, y: cy - 3.0 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 2.0 * s, y: cy + 1.0 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&white);
                    ctx.FillGeometry(&path, brush, None);
                }
            }
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx - 0.8 * s, y: cy + 2.0 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.8 * s, y: cy - 1.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 3.8 * s, y: cy + 3.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 0.4 * s, y: cy + 3.4 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.FillGeometry(&path, brush, None);
                }
            }
        }
        OemBrand::GHelper => {
            // Glowing cyan 'G' ring with crisp crossbar
            let r = 5.4 * s;
            let segs = 18;
            let start_a = -0.35f32;
            let end_a = 2.0 * PI - 0.72;
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: cx + r * start_a.cos(),
                            y: cy + r * start_a.sin(),
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    for i in 1..=segs {
                        let a = start_a + (end_a - start_a) * (i as f32 / segs as f32);
                        sink.AddLine(D2D_POINT_2F {
                            x: cx + r * a.cos(),
                            y: cy + r * a.sin(),
                        });
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.DrawGeometry(&path, brush, 1.8 * s, None);
                }
            }
            brush.SetColor(&accent);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 0.2 * s, y: cy + 0.4 * s },
                D2D_POINT_2F { x: cx + 5.4 * s, y: cy + 0.4 * s },
                brush,
                1.7 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 5.2 * s, y: cy + 0.4 * s },
                D2D_POINT_2F { x: cx + 5.2 * s, y: cy + 3.6 * s },
                brush,
                1.7 * s,
                None,
            );
        }
        OemBrand::LenovoVantage => {
            // Bold cobalt-blue 'V' with crisp white 'L' inside
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx - 5.6 * s, y: cy - 5.4 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx - 1.6 * s, y: cy - 3.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx, y: cy + 1.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 1.6 * s, y: cy - 3.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.6 * s, y: cy - 5.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx, y: cy + 6.4 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.FillGeometry(&path, brush, None);
                }
            }
            brush.SetColor(&white);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.0 * s, y: cy - 3.4 * s },
                D2D_POINT_2F { x: cx + 0.2 * s, y: cy + 2.0 * s },
                brush,
                1.5 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 0.0 * s, y: cy + 1.8 * s },
                D2D_POINT_2F { x: cx + 4.4 * s, y: cy + 1.8 * s },
                brush,
                1.5 * s,
                None,
            );
        }
        OemBrand::MsiCenter => {
            // Crimson MSI gaming shield + metallic white outline + inner dragon S-crest
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx, y: cy - 6.2 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.2 * s, y: cy - 4.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 4.4 * s, y: cy + 2.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx, y: cy + 6.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 4.4 * s, y: cy + 2.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 5.2 * s, y: cy - 4.2 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.FillGeometry(&path, brush, None);
                    brush.SetColor(&white);
                    ctx.DrawGeometry(&path, brush, 1.0 * s, None);
                }
            }
            // Stylized white dragon crest stroke inside shield
            brush.SetColor(&white);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 2.6 * s },
                D2D_POINT_2F { x: cx - 1.8 * s, y: cy - 0.8 * s },
                brush,
                1.3 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 1.8 * s, y: cy - 0.8 * s },
                D2D_POINT_2F { x: cx + 2.0 * s, y: cy + 1.2 * s },
                brush,
                1.3 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 2.0 * s, y: cy + 1.2 * s },
                D2D_POINT_2F { x: cx - 1.2 * s, y: cy + 3.4 * s },
                brush,
                1.3 * s,
                None,
            );
        }
        OemBrand::NitroSense => {
            // Sharp fiery-red angular gaming 'N'
            brush.SetColor(&accent);
            let sw = 1.85 * s;
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 3.6 * s, y: cy + 5.2 * s },
                D2D_POINT_2F { x: cx - 3.6 * s, y: cy - 5.2 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 3.6 * s, y: cy - 5.0 * s },
                D2D_POINT_2F { x: cx + 3.6 * s, y: cy + 5.0 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 3.6 * s, y: cy + 5.2 * s },
                D2D_POINT_2F { x: cx + 3.6 * s, y: cy - 5.2 * s },
                brush,
                sw,
                None,
            );
        }
        OemBrand::PredatorSense => {
            // Ice-cyan armored Predator shield + inner triple-prong emblem
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx, y: cy - 6.2 * s }, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.6 * s, y: cy - 4.0 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 4.4 * s, y: cy + 2.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx, y: cy + 6.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 4.4 * s, y: cy + 2.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 5.6 * s, y: cy - 4.0 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.DrawGeometry(&path, brush, 1.4 * s, None);
                }
            }
            brush.SetColor(&white);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.6 * s, y: cy - 2.4 * s },
                D2D_POINT_2F { x: cx - 2.6 * s, y: cy + 2.4 * s },
                brush,
                1.3 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 2.6 * s, y: cy - 2.4 * s },
                D2D_POINT_2F { x: cx + 2.6 * s, y: cy + 2.4 * s },
                brush,
                1.3 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.6 * s, y: cy - 1.2 * s },
                D2D_POINT_2F { x: cx, y: cy + 1.8 * s },
                brush,
                1.2 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 2.6 * s, y: cy - 1.2 * s },
                D2D_POINT_2F { x: cx, y: cy + 1.8 * s },
                brush,
                1.2 * s,
                None,
            );
        }
        OemBrand::Alienware => {
            // Glowing cyan Alienware head silhouette + angled dark almond eyes
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx, y: cy - 6.2 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx + 5.6 * s, y: cy - 6.0 * s },
                        point2: D2D_POINT_2F { x: cx + 5.4 * s, y: cy + 1.6 * s },
                        point3: D2D_POINT_2F { x: cx, y: cy + 6.4 * s },
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx - 5.4 * s, y: cy + 1.6 * s },
                        point2: D2D_POINT_2F { x: cx - 5.6 * s, y: cy - 6.0 * s },
                        point3: D2D_POINT_2F { x: cx, y: cy - 6.2 * s },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&accent);
                    ctx.FillGeometry(&path, brush, None);
                }
            }
            brush.SetColor(&dark);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 3.2 * s, y: cy - 0.6 * s },
                D2D_POINT_2F { x: cx - 1.0 * s, y: cy + 1.4 * s },
                brush,
                1.7 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 3.2 * s, y: cy - 0.6 * s },
                D2D_POINT_2F { x: cx + 1.0 * s, y: cy + 1.4 * s },
                brush,
                1.7 * s,
                None,
            );
        }
        OemBrand::Gigabyte => {
            // Sharp white + orange AORUS falcon silhouette
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: cx - 5.6 * s, y: cy - 1.6 * s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: cx + 5.4 * s, y: cy - 5.6 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 2.2 * s, y: cy - 0.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 4.0 * s, y: cy + 1.8 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 1.0 * s, y: cy + 5.8 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 3.6 * s, y: cy + 2.2 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 2.6 * s, y: cy - 0.6 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    brush.SetColor(&white);
                    ctx.FillGeometry(&path, brush, None);
                    brush.SetColor(&accent);
                    ctx.DrawGeometry(&path, brush, 1.1 * s, None);
                }
            }
        }
        OemBrand::RazerSynapse => {
            // Neon green glowing circle + 3-way spiral triskelion
            brush.SetColor(&accent);
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 5.8 * s,
                    radiusY: 5.8 * s,
                },
                brush,
                1.45 * s,
                None,
            );
            for i in 0..3 {
                let a = -PI * 0.5 + (i as f32) * (2.0 * PI / 3.0);
                let a2 = a + 0.85;
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: cx + 1.2 * s * a.cos(),
                        y: cy + 1.2 * s * a.sin(),
                    },
                    D2D_POINT_2F {
                        x: cx + 3.8 * s * a2.cos(),
                        y: cy + 3.8 * s * a2.sin(),
                    },
                    brush,
                    1.25 * s,
                    None,
                );
            }
        }
        OemBrand::ControlCenter => {
            // Clean white + cyan performance speedometer gauge
            let r = 5.4 * s;
            let segs = 12;
            let start_a = PI * 0.82;
            let end_a = PI * 2.18;
            brush.SetColor(&white);
            let mut prev = D2D_POINT_2F {
                x: cx + r * start_a.cos(),
                y: cy + 1.2 * s + r * start_a.sin(),
            };
            for i in 1..=segs {
                let a = start_a + (end_a - start_a) * (i as f32 / segs as f32);
                let next = D2D_POINT_2F {
                    x: cx + r * a.cos(),
                    y: cy + 1.2 * s + r * a.sin(),
                };
                if i > 8 {
                    brush.SetColor(&accent);
                }
                ctx.DrawLine(prev, next, brush, 1.5 * s, None);
                prev = next;
            }
            // Speedometer needle
            brush.SetColor(&accent);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx, y: cy + 1.8 * s },
                D2D_POINT_2F { x: cx + 3.2 * s, y: cy - 2.2 * s },
                brush,
                1.45 * s,
                None,
            );
            brush.SetColor(&white);
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy + 1.8 * s },
                    radiusX: 1.3 * s,
                    radiusY: 1.3 * s,
                },
                brush,
            );
        }
    }
}

/// Crisp vector Microphone icon with optional diagonal mute slash.
pub unsafe fn draw_mic_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    muted: bool,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    // Capsule head
    let head = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 2.3 * s,
            top: cy - 5.8 * s,
            right: cx + 2.3 * s,
            bottom: cy + 0.8 * s,
        },
        radiusX: 2.3 * s,
        radiusY: 2.3 * s,
    };
    ctx.FillRoundedRectangle(&head, brush);

    // U-shaped cradle arc around lower half of mic
    let r = 4.2 * s;
    let segs = 10;
    let sw = stroke_for(size);
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx - r,
            y: cy - 0.6 * s,
        };
        for i in 1..=segs {
            let a = PI - (PI * i as f32 / segs as f32);
            let next = D2D_POINT_2F {
                x: cx + r * a.cos(),
                y: cy - 0.6 * s + r * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }

        // Stem + base
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy + 3.6 * s },
            D2D_POINT_2F { x: cx, y: cy + 6.0 * s },
            brush,
            sw,
            st,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 2.6 * s, y: cy + 6.0 * s },
            D2D_POINT_2F { x: cx + 2.6 * s, y: cy + 6.0 * s },
            brush,
            sw,
            st,
        );

        if muted {
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 5.4 * s, y: cy - 5.2 * s },
                D2D_POINT_2F { x: cx + 5.4 * s, y: cy + 5.2 * s },
                brush,
                sw * 1.15,
                st,
            );
        }
    });
}

/// Crisp vector USB plug / trident icon.
pub unsafe fn draw_usb_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.4 * s;
    // Main vertical stem
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 5.8 * s },
        D2D_POINT_2F { x: cx, y: cy - 5.2 * s },
        brush,
        sw,
        None,
    );
    // Top arrowhead
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.0 * s, y: cy - 3.4 * s },
        D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.0 * s, y: cy - 3.4 * s },
        D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
        brush,
        sw,
        None,
    );
    // Left branch + circle
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 1.8 * s },
        D2D_POINT_2F { x: cx - 3.6 * s, y: cy - 0.6 * s },
        brush,
        sw * 0.9,
        None,
    );
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx - 3.8 * s, y: cy - 1.4 * s },
            radiusX: 1.3 * s,
            radiusY: 1.3 * s,
        },
        brush,
    );
    // Right branch + square
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 0.4 * s },
        D2D_POINT_2F { x: cx + 3.6 * s, y: cy - 1.8 * s },
        brush,
        sw * 0.9,
        None,
    );
    let sq = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 2.5 * s,
            top: cy - 3.4 * s,
            right: cx + 4.9 * s,
            bottom: cy - 1.0 * s,
        },
        radiusX: 0.4 * s,
        radiusY: 0.4 * s,
    };
    ctx.FillRoundedRectangle(&sq, brush);
    // Bottom base circle
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy + 5.6 * s },
            radiusX: 1.5 * s,
            radiusY: 1.5 * s,
        },
        brush,
    );
}

/// Crisp vector Wi-Fi signal arcs icon.
pub unsafe fn draw_wifi_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    let base_y = cy + 4.4 * s;
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: base_y },
            radiusX: 1.25 * s,
            radiusY: 1.25 * s,
        },
        brush,
    );
    with_round_stroke(|st| {
        for rad in [3.8 * s, 6.8 * s, 9.8 * s] {
            let segs = 10;
            let start_a = -PI * 0.76;
            let end_a = -PI * 0.24;
            let mut prev = D2D_POINT_2F {
                x: cx + rad * start_a.cos(),
                y: base_y + rad * start_a.sin(),
            };
            for i in 1..=segs {
                let a = start_a + (end_a - start_a) * (i as f32 / segs as f32);
                let next = D2D_POINT_2F {
                    x: cx + rad * a.cos(),
                    y: base_y + rad * a.sin(),
                };
                ctx.DrawLine(prev, next, brush, sw, st);
                prev = next;
            }
        }
    });
}

/// Crisp vector Bluetooth rune icon.
pub unsafe fn draw_bluetooth_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.4 * s;
    // Vertical spine
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy - 5.8 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.8 * s },
        brush,
        sw,
        None,
    );
    // Upper diamond wing
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
        D2D_POINT_2F { x: cx + 3.8 * s, y: cy - 2.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.8 * s, y: cy - 2.6 * s },
        D2D_POINT_2F { x: cx - 3.4 * s, y: cy + 2.8 * s },
        brush,
        sw,
        None,
    );
    // Lower diamond wing
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 3.4 * s, y: cy - 2.8 * s },
        D2D_POINT_2F { x: cx + 3.8 * s, y: cy + 2.6 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 3.8 * s, y: cy + 2.6 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.6 * s },
        brush,
        sw,
        None,
    );
}

/// Crisp vector Airplane Mode icon.
pub unsafe fn draw_airplane_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.55 * s;
    // Fuselage (vertical)
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.4 * s },
        brush,
        sw,
        None,
    );
    // Swept main wings
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy - 1.6 * s },
        D2D_POINT_2F { x: cx - 5.6 * s, y: cy + 1.4 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy - 1.6 * s },
        D2D_POINT_2F { x: cx + 5.6 * s, y: cy + 1.4 * s },
        brush,
        sw,
        None,
    );
    // Tail stabilizer
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.4 * s, y: cy + 5.0 * s },
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy + 5.0 * s },
        brush,
        sw * 0.9,
        None,
    );
}

/// Crisp vector Notification Bell icon.
pub unsafe fn draw_bell_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    // Top dome arch
    let r = 4.0 * s;
    let segs = 10;
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx - r,
            y: cy - 1.4 * s,
        };
        for i in 1..=segs {
            let a = PI + (PI * i as f32 / segs as f32);
            let next = D2D_POINT_2F {
                x: cx + r * a.cos(),
                y: cy - 1.4 * s + r * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
        // Bell sides flaring slightly out
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - r, y: cy - 1.4 * s },
            D2D_POINT_2F { x: cx - 5.2 * s, y: cy + 3.2 * s },
            brush,
            sw,
            st,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + r, y: cy - 1.4 * s },
            D2D_POINT_2F { x: cx + 5.2 * s, y: cy + 3.2 * s },
            brush,
            sw,
            st,
        );
        // Rim
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 5.6 * s, y: cy + 3.2 * s },
            D2D_POINT_2F { x: cx + 5.6 * s, y: cy + 3.2 * s },
            brush,
            sw,
            st,
        );
    });
    // Clapper dot
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy + 5.2 * s },
            radiusX: 1.4 * s,
            radiusY: 1.4 * s,
        },
        brush,
    );
}

/// Crisp brand vector icon for incoming notification sources (WhatsApp, Discord, Telegram, Mail, Teams, Steam, Browser, Default).
pub unsafe fn draw_notif_app_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    app: &str,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    match app {
        "WhatsApp" => {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy - 0.3 * s },
                    radiusX: 5.8 * s,
                    radiusY: 5.5 * s,
                },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 4.0 * s, y: cy + 3.8 * s },
                D2D_POINT_2F { x: cx - 6.0 * s, y: cy + 5.8 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 6.0 * s, y: cy + 5.8 * s },
                D2D_POINT_2F { x: cx - 2.0 * s, y: cy + 4.9 * s },
                brush,
                sw,
                None,
            );
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F { x: cx - 2.3 * s, y: cy - 2.4 * s },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx - 2.6 * s, y: cy + 1.0 * s },
                        point2: D2D_POINT_2F { x: cx - 0.6 * s, y: cy + 2.6 * s },
                        point3: D2D_POINT_2F { x: cx + 2.4 * s, y: cy + 2.0 * s },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    ctx.DrawGeometry(&path, brush, 1.8 * s, None);
                }
            }
        }
        "Discord" => {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 6.0 * s,
                    top: cy - 4.2 * s,
                    right: cx + 6.0 * s,
                    bottom: cy + 4.2 * s,
                },
                radiusX: 3.6 * s,
                radiusY: 3.4 * s,
            };
            ctx.DrawRoundedRectangle(&rr, brush, sw, None);
            for &ox in &[-2.2 * s, 2.2 * s] {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx + ox, y: cy + 0.2 * s },
                        radiusX: 1.35 * s,
                        radiusY: 1.55 * s,
                    },
                    brush,
                );
            }
        }
        "Telegram" => {
            if let Ok(path) = factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F { x: cx + 5.8 * s, y: cy - 4.8 * s },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddLine(D2D_POINT_2F { x: cx - 5.8 * s, y: cy - 0.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx - 1.0 * s, y: cy + 1.4 * s });
                    sink.AddLine(D2D_POINT_2F { x: cx + 2.2 * s, y: cy + 5.0 * s });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    ctx.DrawGeometry(&path, brush, sw, None);
                }
            }
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + 5.6 * s, y: cy - 4.6 * s },
                D2D_POINT_2F { x: cx - 1.0 * s, y: cy + 1.4 * s },
                brush,
                sw * 0.85,
                None,
            );
        }
        "E-posta" => {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 6.0 * s,
                    top: cy - 4.2 * s,
                    right: cx + 6.0 * s,
                    bottom: cy + 4.2 * s,
                },
                radiusX: 1.8 * s,
                radiusY: 1.8 * s,
            };
            ctx.DrawRoundedRectangle(&rr, brush, sw, None);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 5.4 * s, y: cy - 3.6 * s },
                D2D_POINT_2F { x: cx, y: cy + 0.8 * s },
                brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx, y: cy + 0.8 * s },
                D2D_POINT_2F { x: cx + 5.4 * s, y: cy - 3.6 * s },
                brush,
                sw,
                None,
            );
        }
        "Teams" => {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 5.4 * s,
                    top: cy - 5.2 * s,
                    right: cx + 5.4 * s,
                    bottom: cy + 5.2 * s,
                },
                radiusX: 2.2 * s,
                radiusY: 2.2 * s,
            };
            ctx.DrawRoundedRectangle(&rr, brush, sw, None);
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.8 * s, y: cy - 2.2 * s },
                D2D_POINT_2F { x: cx + 2.8 * s, y: cy - 2.2 * s },
                brush,
                1.65 * s,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx, y: cy - 2.2 * s },
                D2D_POINT_2F { x: cx, y: cy + 3.0 * s },
                brush,
                1.65 * s,
                None,
            );
        }
        "Steam" => {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 5.8 * s,
                    radiusY: 5.8 * s,
                },
                brush,
                sw,
                None,
            );
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 1.5 * s },
                    radiusX: 1.9 * s,
                    radiusY: 1.9 * s,
                },
                brush,
                sw * 0.9,
                None,
            );
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx - 2.1 * s, y: cy + 2.1 * s },
                    radiusX: 1.4 * s,
                    radiusY: 1.4 * s,
                },
                brush,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.1 * s, y: cy + 2.1 * s },
                D2D_POINT_2F { x: cx + 0.5 * s, y: cy - 0.3 * s },
                brush,
                1.5 * s,
                None,
            );
        }
        "Tarayıcı" => {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 5.6 * s,
                    radiusY: 5.6 * s,
                },
                brush,
                sw,
                None,
            );
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 2.6 * s,
                    radiusY: 5.6 * s,
                },
                brush,
                sw * 0.8,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 5.4 * s, y: cy },
                D2D_POINT_2F { x: cx + 5.4 * s, y: cy },
                brush,
                sw * 0.8,
                None,
            );
        }
        _ => {
            draw_bell_icon(ctx, cx, cy, size, brush);
        }
    }
}

/// Crisp Restart circular arrow icon (clockwise open ring + tangent arrowhead).
pub unsafe fn draw_restart_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    let r = 5.2 * s;
    let segs = 24;
    let start_deg = 40.0f32;
    let sweep_deg = 295.0f32; // clockwise to 335 deg (-25 deg, ~2 o'clock)
    with_round_stroke(|st| {
        let mut prev = D2D_POINT_2F {
            x: cx + r * start_deg.to_radians().cos(),
            y: cy + r * start_deg.to_radians().sin(),
        };
        for i in 1..=segs {
            let a = (start_deg + sweep_deg * (i as f32 / segs as f32)).to_radians();
            let next = D2D_POINT_2F {
                x: cx + r * a.cos(),
                y: cy + r * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
        // Symmetric arrowhead at the end of the clockwise arc (-25 deg)
        let end_rad = (start_deg + sweep_deg).to_radians();
        let tip = D2D_POINT_2F {
            x: cx + r * end_rad.cos(),
            y: cy + r * end_rad.sin(),
        };
        let back_angle = end_rad - std::f32::consts::FRAC_PI_2; // reverse of clockwise tangent
        let wing_len = 3.2 * s;
        let spread = 36.0f32.to_radians();
        let w1 = D2D_POINT_2F {
            x: tip.x + wing_len * (back_angle + spread).cos(),
            y: tip.y + wing_len * (back_angle + spread).sin(),
        };
        let w2 = D2D_POINT_2F {
            x: tip.x + wing_len * (back_angle - spread).cos(),
            y: tip.y + wing_len * (back_angle - spread).sin(),
        };
        ctx.DrawLine(tip, w1, brush, sw, st);
        ctx.DrawLine(tip, w2, brush, sw, st);
    });
}

/// Crisp Sleep crescent moon icon.
pub unsafe fn draw_sleep_moon_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    let r = 5.2 * s;
    with_round_stroke(|st| {
        // Outer C-arc (from 40 deg to 250 deg)
        let segs = 12;
        let mut prev = D2D_POINT_2F {
            x: cx + r * 40.0f32.to_radians().cos(),
            y: cy + r * 40.0f32.to_radians().sin(),
        };
        for i in 1..=segs {
            let a = (40.0 + 210.0 * (i as f32 / segs as f32)).to_radians();
            let next = D2D_POINT_2F {
                x: cx + r * a.cos(),
                y: cy + r * a.sin(),
            };
            ctx.DrawLine(prev, next, brush, sw, st);
            prev = next;
        }
        // Inner crescent curve
        let r2 = 4.2 * s;
        let icx = cx + 2.2 * s;
        let icy = cy - 1.6 * s;
        let mut prev2 = D2D_POINT_2F {
            x: icx + r2 * 78.0f32.to_radians().cos(),
            y: icy + r2 * 78.0f32.to_radians().sin(),
        };
        for i in 1..=8 {
            let a = (78.0 + 132.0 * (i as f32 / 8.0)).to_radians();
            let next2 = D2D_POINT_2F {
                x: icx + r2 * a.cos(),
                y: icy + r2 * a.sin(),
            };
            ctx.DrawLine(prev2, next2, brush, sw, st);
            prev2 = next2;
        }
    });
}

/// Crisp Hibernate snowflake / freeze crystal icon.
#[allow(dead_code)]
pub unsafe fn draw_hibernate_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    let r = 5.4 * s;
    for k in 0..3 {
        let a = (k as f32 * 60.0).to_radians();
        let dx = r * a.cos();
        let dy = r * a.sin();
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - dx, y: cy - dy },
            D2D_POINT_2F { x: cx + dx, y: cy + dy },
            brush,
            sw,
            None,
        );
    }
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 2.1 * s,
            radiusY: 2.1 * s,
        },
        brush,
        sw * 0.85,
        None,
    );
}

/// Crisp Sign Out (door + arrow) icon.
#[allow(dead_code)]
pub unsafe fn draw_signout_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.5 * s;
    // Door frame on left
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 0.8 * s, y: cy - 5.2 * s },
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy - 5.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy - 5.2 * s },
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy + 5.2 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 5.2 * s, y: cy + 5.2 * s },
        D2D_POINT_2F { x: cx - 0.8 * s, y: cy + 5.2 * s },
        brush,
        sw,
        None,
    );
    // Outgoing arrow on right
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.5 * s, y: cy },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy - 3.0 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 2.4 * s, y: cy + 3.0 * s },
        D2D_POINT_2F { x: cx + 5.4 * s, y: cy },
        brush,
        sw,
        None,
    );
}

/// Crisp Monitor-Off (Screen Off) icon.
pub unsafe fn draw_monitor_off_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.8 * s,
            top: cy - 4.8 * s,
            right: cx + 5.8 * s,
            bottom: cy + 2.4 * s,
        },
        radiusX: 1.6 * s,
        radiusY: 1.6 * s,
    };
    ctx.DrawRoundedRectangle(&rr, brush, sw, None);
    // Stand neck + base
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 2.4 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.0 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 2.8 * s, y: cy + 5.0 * s },
        D2D_POINT_2F { x: cx + 2.8 * s, y: cy + 5.0 * s },
        brush,
        sw,
        None,
    );
    // Diagonal slash across screen
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 4.6 * s, y: cy - 4.0 * s },
        D2D_POINT_2F { x: cx + 4.6 * s, y: cy + 1.8 * s },
        brush,
        sw * 0.95,
        None,
    );
}

/// Crisp Caffeine coffee cup + steam icon (optically centered around cx).
pub unsafe fn draw_coffee_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    let ox = 0.4 * s;
    // Cup body
    let cup = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.6 * s + ox,
            top: cy - 1.2 * s,
            right: cx + 3.0 * s + ox,
            bottom: cy + 5.0 * s,
        },
        radiusX: 1.8 * s,
        radiusY: 2.0 * s,
    };
    ctx.DrawRoundedRectangle(&cup, brush, sw, None);
    // Handle on right
    let handle = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + 2.8 * s + ox,
            top: cy - 0.2 * s,
            right: cx + 5.4 * s + ox,
            bottom: cy + 3.2 * s,
        },
        radiusX: 1.4 * s,
        radiusY: 1.4 * s,
    };
    ctx.DrawRoundedRectangle(&handle, brush, sw * 0.9, None);
    // Two gentle steam wisps above cup
    with_round_stroke(|st| {
        for &sx in &[-2.2 * s + ox, 0.6 * s + ox] {
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + sx, y: cy - 2.8 * s },
                D2D_POINT_2F { x: cx + sx + 0.4 * s, y: cy - 5.4 * s },
                brush,
                sw * 0.9,
                st,
            );
        }
    });
}

/// Crisp Sleep-Timer stopwatch icon.
pub unsafe fn draw_timer_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    // Top button bar
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.8 * s, y: cy - 6.0 * s },
        D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 6.0 * s },
        brush,
        sw,
        None,
    );
    // Watch dial
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy + 0.6 * s },
            radiusX: 4.8 * s,
            radiusY: 4.8 * s,
        },
        brush,
        sw,
        None,
    );
    // Clock hands (pointing to 12 and 2)
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 0.6 * s },
        D2D_POINT_2F { x: cx, y: cy - 2.2 * s },
        brush,
        sw * 0.95,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 0.6 * s },
        D2D_POINT_2F { x: cx + 2.3 * s, y: cy + 0.6 * s },
        brush,
        sw * 0.95,
        None,
    );
}

/// Crisp magnifying-glass Search icon.
pub unsafe fn draw_search_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: cx - 1.2 * s,
                y: cy - 1.2 * s,
            },
            radiusX: 4.0 * s,
            radiusY: 4.0 * s,
        },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F {
            x: cx + 1.8 * s,
            y: cy + 1.8 * s,
        },
        D2D_POINT_2F {
            x: cx + 5.2 * s,
            y: cy + 5.2 * s,
        },
        brush,
        sw * 1.15,
        None,
    );
}

/// Crisp Terminal / Console (`>_`) icon.
pub unsafe fn draw_terminal_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    let box_rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 6.0 * s,
            top: cy - 5.0 * s,
            right: cx + 6.0 * s,
            bottom: cy + 5.0 * s,
        },
        radiusX: 2.0 * s,
        radiusY: 2.0 * s,
    };
    ctx.DrawRoundedRectangle(&box_rr, brush, sw * 0.9, None);
    // '>' chevron
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 3.6 * s, y: cy - 2.1 * s },
        D2D_POINT_2F { x: cx - 1.1 * s, y: cy },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 1.1 * s, y: cy },
        D2D_POINT_2F { x: cx - 3.6 * s, y: cy + 2.1 * s },
        brush,
        sw,
        None,
    );
    // '_' cursor bar
    ctx.DrawLine(
        D2D_POINT_2F { x: cx + 0.4 * s, y: cy + 2.2 * s },
        D2D_POINT_2F { x: cx + 3.6 * s, y: cy + 2.2 * s },
        brush,
        sw,
        None,
    );
}

/// Crisp Eyedropper / Color Picker pipette icon.
pub unsafe fn draw_eyedropper_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.45 * s;
    // Diagonal pipette tube
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 4.8 * s, y: cy + 4.8 * s },
        D2D_POINT_2F { x: cx + 1.8 * s, y: cy - 1.8 * s },
        brush,
        sw,
        None,
    );
    // Cross-guard collar
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 0.6 * s, y: cy - 3.4 * s },
        D2D_POINT_2F { x: cx + 3.4 * s, y: cy + 0.6 * s },
        brush,
        sw * 1.15,
        None,
    );
    // Bulb top-right
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx + 3.3 * s, y: cy - 3.3 * s },
            radiusX: 2.1 * s,
            radiusY: 2.1 * s,
        },
        brush,
    );
}

/// Crisp Monitor / Display icon for Settings sidebar badge.
pub unsafe fn draw_display_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = 1.4 * s;
    let scr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 5.6 * s,
            top: cy - 4.8 * s,
            right: cx + 5.6 * s,
            bottom: cy + 2.6 * s,
        },
        radiusX: 1.5 * s,
        radiusY: 1.5 * s,
    };
    ctx.DrawRoundedRectangle(&scr, brush, sw, None);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: cy + 2.6 * s },
        D2D_POINT_2F { x: cx, y: cy + 5.0 * s },
        brush,
        sw,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: cx - 3.0 * s, y: cy + 5.0 * s },
        D2D_POINT_2F { x: cx + 3.0 * s, y: cy + 5.0 * s },
        brush,
        sw,
        None,
    );
}

/// Crisp Palette / Sparkle Appearance icon for Settings sidebar badge.
pub unsafe fn draw_palette_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    ctx.DrawEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 5.4 * s,
            radiusY: 5.0 * s,
        },
        brush,
        sw,
        None,
    );
    for (dx, dy) in [(-2.2, -1.6), (0.8, -2.4), (2.5, 0.2), (-1.4, 2.0)] {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + dx * s,
                    y: cy + dy * s,
                },
                radiusX: 1.05 * s,
                radiusY: 1.05 * s,
            },
            brush,
        );
    }
}

/// Crisp Privacy Shield icon for Settings sidebar badge.
pub unsafe fn draw_shield_icon(
    ctx: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    if let Ok(path) = factory.CreatePathGeometry() {
        if let Ok(sink) = path.Open() {
            sink.BeginFigure(
                D2D_POINT_2F { x: cx, y: cy - 5.6 * s },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLine(D2D_POINT_2F { x: cx + 4.8 * s, y: cy - 3.6 * s });
            sink.AddLine(D2D_POINT_2F { x: cx + 4.4 * s, y: cy + 1.2 * s });
            sink.AddLine(D2D_POINT_2F { x: cx, y: cy + 5.6 * s });
            sink.AddLine(D2D_POINT_2F { x: cx - 4.4 * s, y: cy + 1.2 * s });
            sink.AddLine(D2D_POINT_2F { x: cx - 4.8 * s, y: cy - 3.6 * s });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.DrawGeometry(&path, brush, stroke_for(size), None);
        }
    }
}

/// Crisp Twin-Eyes icon for Settings sidebar badge.
pub unsafe fn draw_eye_badge_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    for dx in [-2.6 * s, 2.6 * s] {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx + dx, y: cy },
                radiusX: 1.7 * s,
                radiusY: 3.2 * s,
            },
            brush,
        );
    }
}

/// Crisp vector Document / File fallback icon (replaces raw emoji in File Shelf).
pub unsafe fn draw_document_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let s = size / 16.0;
    let sw = stroke_for(size);
    let page = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - 4.8 * s,
            top: cy - 6.0 * s,
            right: cx + 4.8 * s,
            bottom: cy + 6.0 * s,
        },
        radiusX: 1.6 * s,
        radiusY: 1.6 * s,
    };
    ctx.DrawRoundedRectangle(&page, brush, sw, None);
    with_round_stroke(|st| {
        for &(y_off, right_off) in &[(-2.2 * s, 2.4 * s), (0.6 * s, 2.4 * s), (3.2 * s, 0.8 * s)] {
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - 2.4 * s, y: cy + y_off },
                D2D_POINT_2F { x: cx + right_off, y: cy + y_off },
                brush,
                sw * 0.85,
                st,
            );
        }
    });
}
