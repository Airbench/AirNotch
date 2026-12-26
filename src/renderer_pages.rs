use super::*;

impl IslandRenderer {
    pub(super) unsafe fn draw_settings_page(
        &mut self,
        config: &AppConfig,
        hud: &SystemHud,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        // Expire transient settings feedback banner after 2.6s
        if let Some((_, until)) = self.settings_feedback {
            if Instant::now() >= until {
                self.settings_feedback = None;
            }
        }

        // === Left Settings Sidebar (6 colored icon badge categories) ===
        let side_x = left + 10.0;
        let side_w = 132.0;
        let div_x = side_x + side_w + 5.0;

        self.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: div_x,
                y: top + 6.0,
            },
            D2D_POINT_2F {
                x: div_x,
                y: top + h - 8.0,
            },
            &self.divider_brush,
            0.8,
            None,
        );

        let cats: [(SettingsSubTab, &str, (f32, f32, f32)); 8] = [
            (SettingsSubTab::General, crate::i18n::t("Genel", "General"), (0.56, 0.56, 0.58)),
            (SettingsSubTab::Appearance, crate::i18n::t("Görünüm", "Appearance"), (0.66, 0.33, 0.97)),
            (SettingsSubTab::Display, crate::i18n::t("Ekran", "Display"), (0.37, 0.36, 0.90)),
            (SettingsSubTab::PrivacyHud, crate::i18n::t("Gizlilik", "Privacy"), (1.0, 0.27, 0.23)),
            (SettingsSubTab::EyesMedia, crate::i18n::t("Göz & Medya", "Eyes & Media"), (0.22, 0.74, 0.97)),
            (SettingsSubTab::Tabs, crate::i18n::t("Sekmeler", "Tabs"), (0.19, 0.78, 0.35)),
            (SettingsSubTab::Devices, crate::i18n::t("Cihazlar", "Devices"), (0.10, 0.76, 0.65)),
            (SettingsSubTab::Diagnostics, crate::i18n::t("Tanılama", "DevTools"), (0.98, 0.56, 0.14)),
        ];

        let item_h = 25.0;
        let item_gap = 2.5;
        let side_top = top + 6.0;
        // Reserve clean space at the bottom for the scroll arrow (14px), Update pill (20px), and Language pill (20px)
        let upd_r = D2D_RECT_F {
            left: side_x,
            top: top + h - 48.0,
            right: side_x + side_w,
            bottom: top + h - 28.0,
        };
        let scroll_btn_h = 13.0;
        let scroll_btn_r = D2D_RECT_F {
            left: side_x,
            top: upd_r.top - scroll_btn_h - 3.0,
            right: side_x + side_w,
            bottom: upd_r.top - 3.0,
        };
        let side_view_bottom = scroll_btn_r.top - 3.0;
        let view_h = (side_view_bottom - side_top).max(40.0);
        let total_h = cats.len() as f32 * item_h + (cats.len().saturating_sub(1)) as f32 * item_gap;
        let max_scroll = (total_h - view_h).max(0.0);
        self.settings_sidebar_max_scroll = max_scroll;
        self.settings_sidebar_scroll = self.settings_sidebar_scroll.clamp(0.0, max_scroll);
        let side_view_rect = D2D_RECT_F {
            left: side_x - 2.0,
            top: side_top,
            right: side_x + side_w + 2.0,
            bottom: side_view_bottom,
        };
        self.settings_sidebar_rect = D2D_RECT_F {
            left: side_x - 2.0,
            top: side_top,
            right: side_x + side_w + 2.0,
            bottom: upd_r.top,
        };

        let item_w = if max_scroll > 0.5 { side_w - 6.0 } else { side_w };

        self.d2d_ctx
            .PushAxisAlignedClip(&side_view_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        for (i, &(sub, label, (br, bg, bb))) in cats.iter().enumerate() {
            let iy = side_top + i as f32 * (item_h + item_gap) - self.settings_sidebar_scroll;
            let r = D2D_RECT_F {
                left: side_x,
                top: iy,
                right: side_x + item_w,
                bottom: iy + item_h,
            };
            // Only register hit-test rect clamped to the visible viewport
            let hit_top = r.top.max(side_top);
            let hit_bot = r.bottom.min(side_view_bottom);
            if hit_bot > hit_top + 2.0 {
                self.settings_subtab_rects.push((
                    D2D_RECT_F {
                        left: r.left,
                        top: hit_top,
                        right: r.right,
                        bottom: hit_bot,
                    },
                    sub,
                ));
            }
            if r.bottom <= side_top || r.top >= side_view_bottom {
                continue;
            }
            let active = self.settings_subtab == sub;
            let hovered = self
                .cursor_logical
                .map(|(mx, my)| {
                    point_in_rect(mx, my, side_view_rect) && point_in_rect(mx, my, r)
                })
                .unwrap_or(false);

            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 8.5,
                radiusY: 8.5,
            };
            if active {
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, &self.btn_active_brush);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.accent_brush, 0.95, None);
            } else if hovered {
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, &self.btn_bg_brush);
            }

            // Colored rounded square icon badge
            let bsz = 19.0;
            let bx = r.left + 6.0;
            let by = iy + (item_h - bsz) * 0.5;
            let badge_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + bsz,
                    bottom: by + bsz,
                },
                radiusX: 5.5,
                radiusY: 5.5,
            };
            let badge_c = D2D1_COLOR_F {
                r: br,
                g: bg,
                b: bb,
                a: if active { 0.96 } else { 0.78 },
            };
            self.eq_bar_brush.SetColor(&badge_c);
            self.d2d_ctx
                .FillRoundedRectangle(&badge_rr, &self.eq_bar_brush);

            let icx = bx + bsz * 0.5;
            let icy = by + bsz * 0.5;
            match sub {
                SettingsSubTab::General => {
                    icons::draw_gear_icon(&self.d2d_ctx, icx, icy, 11.5, &self.text_brush);
                }
                SettingsSubTab::Appearance => {
                    icons::draw_palette_icon(&self.d2d_ctx, icx, icy, 12.0, &self.text_brush);
                }
                SettingsSubTab::Display => {
                    icons::draw_display_icon(&self.d2d_ctx, icx, icy, 12.0, &self.text_brush);
                }
                SettingsSubTab::PrivacyHud => {
                    icons::draw_shield_icon(
                        &self.d2d_ctx,
                        &self.d2d_factory,
                        icx,
                        icy,
                        12.0,
                        &self.text_brush,
                    );
                }
                SettingsSubTab::EyesMedia => {
                    icons::draw_eye_badge_icon(&self.d2d_ctx, icx, icy, 12.0, &self.text_brush);
                }
                SettingsSubTab::Tabs => {
                    icons::draw_apps_grid_icon(&self.d2d_ctx, icx, icy, 11.0, &self.text_brush);
                }
                SettingsSubTab::Devices => {
                    icons::draw_usb_icon(&self.d2d_ctx, icx, icy, 11.5, &self.text_brush);
                }
                SettingsSubTab::Diagnostics => {
                    icons::draw_activity_icon(&self.d2d_ctx, icx, icy, 11.5, &self.text_brush);
                }
            }

            let lbl_r = D2D_RECT_F {
                left: bx + bsz + 7.0,
                top: iy,
                right: r.right - 4.0,
                bottom: iy + item_h,
            };
            let lw: Vec<u16> = label.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &lw,
                &self.artist_format,
                &lbl_r,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        self.d2d_ctx.PopAxisAlignedClip();

        // Sleek 3px scrollbar thumb + clickable ▲ / ▼ bar when sidebar overflows
        if max_scroll > 0.5 {
            let track_x = side_x + side_w - 3.0;
            let thumb_h = ((view_h / total_h) * view_h).clamp(18.0, view_h);
            let frac = self.settings_sidebar_scroll / max_scroll;
            let thumb_y = side_top + frac * (view_h - thumb_h);
            let thumb_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: track_x,
                    top: thumb_y,
                    right: track_x + 3.0,
                    bottom: thumb_y + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx.FillRoundedRectangle(&thumb_rr, &self.border_brush);

            let at_bottom = self.settings_sidebar_scroll >= max_scroll - 1.0;
            let (arrow_lbl, arrow_click) = if at_bottom {
                ("▲", SettingsClick::ScrollSidebarUp)
            } else {
                ("▼", SettingsClick::ScrollSidebarDown)
            };
            self.draw_settings_pill(scroll_btn_r, arrow_lbl, false, arrow_click);
        }

        // 1-Click Update / Version check pill right above language switcher
        let (upd_lbl, upd_active, upd_click) = match self.update_status.clone() {
            crate::updater::UpdateStatus::Available(info) => (
                if crate::i18n::is_en() {
                    format!("↑ Update {}", info.version)
                } else {
                    format!("↑ Güncelle {}", info.version)
                },
                true,
                SettingsClick::InstallUpdate,
            ),
            crate::updater::UpdateStatus::Downloading => (
                String::from(crate::i18n::t("İndiriliyor...", "Updating...")),
                true,
                SettingsClick::InstallUpdate,
            ),
            crate::updater::UpdateStatus::Checking => (
                String::from(crate::i18n::t("Kontrol...", "Checking...")),
                false,
                SettingsClick::CheckUpdate,
            ),
            crate::updater::UpdateStatus::UpToDate => (
                format!("v{} ✓", env!("CARGO_PKG_VERSION")),
                false,
                SettingsClick::CheckUpdate,
            ),
            crate::updater::UpdateStatus::Idle | crate::updater::UpdateStatus::Failed(_) => (
                format!("v{} ↻", env!("CARGO_PKG_VERSION")),
                false,
                SettingsClick::CheckUpdate,
            ),
        };
        self.draw_settings_pill(upd_r, &upd_lbl, upd_active, upd_click);

        // Language switcher pill at bottom of sidebar (Auto | EN | TR)
        let lang_r = D2D_RECT_F {
            left: side_x,
            top: top + h - 25.0,
            right: side_x + side_w,
            bottom: top + h - 5.0,
        };
        self.draw_settings_pill(
            lang_r,
            config.language_display_name(),
            config.language != "auto",
            SettingsClick::CycleLanguage,
        );

        // === Right Content Pane ===
        let rx = div_x + 9.0;
        let rw = ((left + w - 12.0) - rx).max(200.0);
        let ry_top = top + 7.0;
        let rh = (h - 14.0).max(120.0);

        match self.settings_subtab {
            SettingsSubTab::General => self.draw_settings_general(config, rx, ry_top, rw, rh),
            SettingsSubTab::Appearance => {
                self.draw_settings_appearance(config, rx, ry_top, rw, rh);
            }
            SettingsSubTab::Display => self.draw_settings_display(config, rx, ry_top, rw, rh),
            SettingsSubTab::PrivacyHud => {
                self.draw_settings_privacy(config, rx, ry_top, rw, rh);
            }
            SettingsSubTab::EyesMedia => {
                self.draw_settings_eyes_media(config, rx, ry_top, rw, rh);
            }
            SettingsSubTab::Tabs => self.draw_settings_tabs(config, rx, ry_top, rw, rh),
            SettingsSubTab::Devices => self.draw_settings_devices(config, hud, rx, ry_top, rw, rh),
            SettingsSubTab::Diagnostics => self.draw_settings_diagnostics(config, rx, ry_top, rw, rh),
        }
    }

    unsafe fn draw_settings_general(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        let row_h = 22.8;
        let gap = 3.2;

        // Row 0: Windows ile Başlat (Toggle)
        self.draw_settings_toggle_row(
            rx,
            ry_top,
            rw,
            row_h,
            crate::i18n::t("Windows ile Otomatik Başlat", "Start with Windows"),
            config.start_with_windows,
            SettingsClick::ToggleAutostart,
        );

        // Row 1: Açılma Yöntemi (Hover / Tıklama) + Hover Gecikmesi
        let y1 = ry_top + (row_h + gap);
        let r1 = D2D_RECT_F {
            left: rx,
            top: y1,
            right: rx + rw,
            bottom: y1 + row_h,
        };
        let rr1 = D2D1_ROUNDED_RECT {
            rect: r1,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr1, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&rr1, &self.border_brush, 0.6, None);
        self.draw_left_text(
            crate::i18n::t("Açılma Yöntemi", "Open Trigger"),
            D2D_RECT_F {
                left: rx + 10.0,
                top: y1,
                right: rx + 130.0,
                bottom: y1 + row_h,
            },
            &self.text_brush,
        );
        let delay_r = D2D_RECT_F {
            left: rx + rw - 74.0,
            top: y1 + 3.0,
            right: rx + rw - 6.0,
            bottom: y1 + row_h - 3.0,
        };
        let trig_r = D2D_RECT_F {
            left: delay_r.left - 122.0,
            top: y1 + 3.0,
            right: delay_r.left - 5.0,
            bottom: y1 + row_h - 3.0,
        };
        let trig_lbl = if config.open_trigger == 0 {
            crate::i18n::t("Üzerine Gelince", "On Hover")
        } else {
            crate::i18n::t("Tıklayınca Aç", "On Click")
        };
        self.draw_settings_pill(trig_r, trig_lbl, true, SettingsClick::ToggleOpenTrigger);
        self.draw_settings_pill(
            delay_r,
            config.hover_delay_display_name(),
            config.open_trigger == 0,
            SettingsClick::CycleHoverDelay,
        );

        // Row 2: Kapalı Çentikte Tekerlek
        let y2 = ry_top + 2.0 * (row_h + gap);
        self.draw_settings_pill_row(
            rx,
            y2,
            rw,
            row_h,
            crate::i18n::t("Kapalı Çentikte Fare Tekerleği", "Collapsed Scroll Action"),
            config.compact_scroll_display_name(),
            config.compact_scroll_action != 2,
            SettingsClick::CycleCompactScroll,
        );

        // Row 3: Global Kısayol
        let y3 = ry_top + 3.0 * (row_h + gap);
        self.draw_settings_pill_row(
            rx,
            y3,
            rw,
            row_h,
            crate::i18n::t("Aç / Kapa Global Kısayolu", "Global Toggle Hotkey"),
            config.hotkey_display_name(),
            config.hotkey_mode != "off",
            SettingsClick::CycleHotkey,
        );

        // Row 4: Hızlı Animasyon (1.35x)
        let y4 = ry_top + 4.0 * (row_h + gap);
        self.draw_settings_toggle_row(
            rx,
            y4,
            rw,
            row_h,
            crate::i18n::t("Hızlı Yay Animasyonu (1.35×)", "Fast Spring Animation (1.35×)"),
            config.fast_animation,
            SettingsClick::ToggleFastAnimation,
        );

        // Row 5: Uygulama Kasası Sağ Tık Menüsü (Aksiyon Şeridi / Koyu Cam Kart)
        let y5 = ry_top + 5.0 * (row_h + gap);
        let vm_lbl = if config.vault_menu_style == 0 {
            crate::i18n::t("Aksiyon Şeridi", "Action Bar")
        } else {
            crate::i18n::t("Koyu Cam Kart", "Glass Card")
        };
        self.draw_settings_pill_row(
            rx,
            y5,
            rw,
            row_h,
            crate::i18n::t("Kasa Sağ Tık Menüsü", "Vault Right-Click Menu"),
            vm_lbl,
            true,
            SettingsClick::ToggleVaultMenuStyle,
        );

        // Bottom Strip: Export | Import | Folder | Reset All (or transient feedback)
        let fy = ry_top + rh - 24.0;
        let fh = 22.0;
        if let Some((ref msg, _)) = self.settings_feedback {
            let fb_r = D2D_RECT_F {
                left: rx,
                top: fy,
                right: rx + rw,
                bottom: fy + fh,
            };
            self.draw_glyph_colored(msg, fb_r, &self.accent_brush);
        } else {
            let b_gap = 5.0;
            let bw = (rw - b_gap * 3.0) / 4.0;
            let btns = [
                (crate::i18n::t("Dışa Aktar", "Export"), SettingsClick::ExportBackup, false),
                (crate::i18n::t("İçe Aktar", "Import"), SettingsClick::ImportBackup, false),
                (crate::i18n::t("Klasörü Aç", "Open Folder"), SettingsClick::OpenLogDir, false),
                (crate::i18n::t("Sıfırla", "Reset"), SettingsClick::ResetAll, true),
            ];
            for (bi, (lbl, click, warn)) in btns.into_iter().enumerate() {
                let bx = rx + bi as f32 * (bw + b_gap);
                let br = D2D_RECT_F {
                    left: bx,
                    top: fy,
                    right: bx + bw,
                    bottom: fy + fh,
                };
                self.settings_action_rects.push((br, click));
                let rr = D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(br));
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.border_brush, 0.65, None);
                if warn {
                    let red = D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.42,
                        b: 0.40,
                        a: 0.95,
                    };
                    self.eq_bar_brush.SetColor(&red);
                    self.draw_glyph_colored(lbl, br, &self.eq_bar_brush);
                } else {
                    self.draw_glyph_colored(lbl, br, &self.subtext_brush);
                }
            }
        }
    }

    unsafe fn draw_settings_appearance(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        if self.color_builder_open {
            self.draw_color_gradient_builder(rx, ry_top, rw, rh);
            return;
        }

        // Row 0: 6 Curated Themes
        let y0 = ry_top;
        let h0 = 22.0;
        let presets: [(&str, u8); 6] = [
            (crate::i18n::t("Buzlu", "Frosted"), 0),
            ("OLED", 1),
            (crate::i18n::t("Şeffaf", "Clear"), 2),
            ("Nord", 3),
            ("Obsidian", 4),
            ("Cyber", 5),
        ];
        let active_preset = config.active_visual_preset();
        let pg = 4.0;
        let pw = (rw - pg * 5.0) / 6.0;
        for (i, &(name, id)) in presets.iter().enumerate() {
            let px = rx + i as f32 * (pw + pg);
            let pr = D2D_RECT_F {
                left: px,
                top: y0,
                right: px + pw,
                bottom: y0 + h0,
            };
            self.draw_settings_pill(
                pr,
                name,
                active_preset == Some(id),
                SettingsClick::ApplyVisualPreset(id),
            );
        }

        // Row 1: Vurgu Rengi (Albüm | Duvar | Win) + Saved Color Dots + [+ Özel]
        let y1 = y0 + h0 + 6.0;
        let h1 = 23.0;
        let mode_btns: [(&str, &'static str, f32); 3] = [
            (crate::i18n::t("Albüm", "Album"), "album", 46.0),
            (crate::i18n::t("Duvar", "Wall"), "wallpaper", 44.0),
            ("Win", "windows", 34.0),
        ];
        let mut cx = rx;
        for &(lbl, key, bw) in &mode_btns {
            let r = D2D_RECT_F {
                left: cx,
                top: y1,
                right: cx + bw,
                bottom: y1 + h1,
            };
            self.draw_settings_pill(
                r,
                lbl,
                config.accent_mode == key,
                SettingsClick::SetAccentMode(key),
            );
            cx += bw + 4.0;
        }

        let add_w = 56.0;
        let add_r = D2D_RECT_F {
            left: rx + rw - add_w,
            top: y1,
            right: rx + rw,
            bottom: y1 + h1,
        };
        self.draw_settings_pill(add_r, crate::i18n::t("+ Özel", "+ Custom"), false, SettingsClick::ToggleColorBuilder);

        // Saved custom color dots
        let dot_cy = y1 + h1 * 0.5;
        let mut dot_x = cx + 8.0;
        for (idx, &(cr, cg, cb)) in config.saved_colors.iter().enumerate() {
            if dot_x + 10.0 > add_r.left - 4.0 {
                break;
            }
            let dot_r = rect_centered(dot_x, dot_cy, 8.5);
            self.settings_action_rects
                .push((dot_r, SettingsClick::SelectSavedColor(idx)));
            let selected = config.accent_mode == "custom" && config.custom_accent == (cr, cg, cb);
            let col = D2D1_COLOR_F {
                r: cr as f32 / 255.0,
                g: cg as f32 / 255.0,
                b: cb as f32 / 255.0,
                a: 1.0,
            };
            self.eq_bar_brush.SetColor(&col);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: dot_x,
                        y: dot_cy,
                    },
                    radiusX: 7.2,
                    radiusY: 7.2,
                },
                &self.eq_bar_brush,
            );
            if selected {
                self.d2d_ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_x,
                            y: dot_cy,
                        },
                        radiusX: 9.2,
                        radiusY: 9.2,
                    },
                    &self.text_brush,
                    1.4,
                    None,
                );
            }
            dot_x += 20.5;
        }

        // Row 2: Gradyan Seçici ([Yok] + 5 Hazır + Kayıtlı Özel Gradyanlar + Hedef Butonu)
        let y2 = y1 + h1 + 6.0;
        let h2 = 24.0;
        let off_r = D2D_RECT_F {
            left: rx,
            top: y2,
            right: rx + 36.0,
            bottom: y2 + h2,
        };
        self.draw_settings_pill(
            off_r,
            crate::i18n::t("Yok", "None"),
            config.gradient_mode == "off",
            SettingsClick::SetGradientMode(String::from("off")),
        );

        let target_lbl = match config.gradient_target {
            1 => crate::i18n::t("Cam", "Glass"),
            2 => crate::i18n::t("Vurgu", "Accent"),
            3 => crate::i18n::t("Tümü", "All"),
            _ => crate::i18n::t("Kenar", "Border"),
        };
        let tgt_r = D2D_RECT_F {
            left: rx + rw - 56.0,
            top: y2,
            right: rx + rw,
            bottom: y2 + h2,
        };
        self.draw_settings_pill(
            tgt_r,
            target_lbl,
            config.gradient_mode != "off",
            SettingsClick::CycleGradientTarget,
        );

        let grad_presets: [(&str, (u8, u8, u8), (u8, u8, u8)); 5] = [
            ("aurora", (56, 189, 248), (168, 85, 247)),
            ("sunset", (255, 159, 10), (255, 55, 95)),
            ("ocean", (14, 116, 244), (45, 212, 191)),
            ("cyber", (255, 45, 133), (0, 210, 255)),
            ("emerald", (16, 185, 129), (250, 204, 21)),
        ];
        let mut gx = off_r.right + 12.0;
        let gcy = y2 + h2 * 0.5;
        for &(key, c1, c2) in &grad_presets {
            if gx + 10.0 > tgt_r.left - 4.0 {
                break;
            }
            self.draw_gradient_swatch(
                gx,
                gcy,
                c1,
                c2,
                config.gradient_mode == key,
                SettingsClick::SetGradientMode(key.to_string()),
            );
            gx += 22.0;
        }
        for (gi, cg) in config.saved_gradients.iter().enumerate() {
            if gx + 10.0 > tgt_r.left - 4.0 {
                break;
            }
            let key = format!("custom_{gi}");
            self.draw_gradient_swatch(
                gx,
                gcy,
                (cg.r1, cg.g1, cg.b1),
                (cg.r2, cg.g2, cg.b2),
                config.gradient_mode == key,
                SettingsClick::SetGradientMode(key),
            );
            gx += 22.0;
        }

        // Row 3..5: 3 Live Sliders (Buzlu Cam, Kenar Işığı, Ambiyans)
        let sliders: [(&str, u8); 3] = [
            (crate::i18n::t("Buzlu Cam", "Frosted Glass"), config.frost_level),
            (crate::i18n::t("Kenar Işığı", "Border Glow"), config.border_glow),
            (crate::i18n::t("Ambiyans", "Ambient"), config.ambient_glow),
        ];
        let s_top = y2 + h2 + 7.0;
        let s_h = 22.0;
        for (i, &(lbl, val)) in sliders.iter().enumerate() {
            let sy = s_top + i as f32 * s_h;
            let cy = sy + s_h * 0.5;
            self.draw_left_text(
                lbl,
                D2D_RECT_F {
                    left: rx,
                    top: sy,
                    right: rx + 76.0,
                    bottom: sy + s_h,
                },
                &self.text_brush,
            );
            let bl = rx + 80.0;
            let br = rx + rw - 38.0;
            let bar_r = D2D_RECT_F {
                left: bl,
                top: cy - 2.5,
                right: br,
                bottom: cy + 2.5,
            };
            self.visual_slider_rects[i] = bar_r;
            let track = D2D1_ROUNDED_RECT {
                rect: bar_r,
                radiusX: 2.5,
                radiusY: 2.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&track, &self.btn_bg_brush);
            let ratio = (val as f32 / 100.0).clamp(0.0, 1.0);
            if ratio > 0.0 {
                let fill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bl,
                        top: bar_r.top,
                        right: bl + ((br - bl) * ratio).max(5.0),
                        bottom: bar_r.bottom,
                    },
                    radiusX: 2.5,
                    radiusY: 2.5,
                };
                self.d2d_ctx.FillRoundedRectangle(&fill, &self.accent_brush);
            }
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: bl + (br - bl) * ratio,
                        y: cy,
                    },
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                &self.text_brush,
            );
            self.draw_glyph_colored(
                &format!("%{val}"),
                D2D_RECT_F {
                    left: br + 3.0,
                    top: sy,
                    right: rx + rw,
                    bottom: sy + s_h,
                },
                &self.subtext_brush,
            );
        }

        // Footer Row: Akışkan Gradyan | Ritim Kenar | Sıfırla (proportional so 90%/100%/110% TR/EN fit cleanly)
        let fy = ry_top + rh - 24.0;
        let fh = 22.0;
        let fgap = 5.0;
        let w1 = ((rw - fgap * 2.0) * 0.40).round();
        let w2 = ((rw - fgap * 2.0) * 0.40).round();
        let b1 = D2D_RECT_F {
            left: rx,
            top: fy,
            right: rx + w1,
            bottom: fy + fh,
        };
        let b2 = D2D_RECT_F {
            left: b1.right + fgap,
            top: fy,
            right: b1.right + fgap + w2,
            bottom: fy + fh,
        };
        let b3 = D2D_RECT_F {
            left: b2.right + fgap,
            top: fy,
            right: rx + rw,
            bottom: fy + fh,
        };
        self.draw_settings_pill(
            b1,
            if config.gradient_animated {
                crate::i18n::t("Akışkan: Açık", "Animated: On")
            } else {
                crate::i18n::t("Akışkan: Sabit", "Animated: Static")
            },
            config.gradient_animated,
            SettingsClick::ToggleGradientAnimated,
        );
        self.draw_settings_pill(
            b2,
            if config.audio_reactive_border {
                crate::i18n::t("Ritim Kenar: Açık", "Audio Rim: On")
            } else {
                crate::i18n::t("Ritim Kenar: Kapalı", "Audio Rim: Off")
            },
            config.audio_reactive_border,
            SettingsClick::ToggleAudioReactiveBorder,
        );
        self.draw_settings_pill(b3, crate::i18n::t("Sıfırla", "Reset"), false, SettingsClick::ResetVisuals);
    }

    /// Inline Custom Color & 2-Color Gradient Studio inside the Appearance pane.
    unsafe fn draw_color_gradient_builder(&mut self, rx: f32, ry_top: f32, rw: f32, rh: f32) {
        // Header Row: [Renk 1] -> [Renk 2] + Live Gradient Preview + [← Geri]
        let h0 = 26.0;
        let back_r = D2D_RECT_F {
            left: rx + rw - 54.0,
            top: ry_top,
            right: rx + rw,
            bottom: ry_top + h0,
        };
        self.draw_settings_pill(
            back_r,
            crate::i18n::t("← Geri", "← Back"),
            false,
            SettingsClick::ToggleColorBuilder,
        );

        let slot_w = 104.0;
        let s0_r = D2D_RECT_F {
            left: rx,
            top: ry_top,
            right: rx + slot_w,
            bottom: ry_top + h0,
        };
        let s1_r = D2D_RECT_F {
            left: s0_r.right + 6.0,
            top: ry_top,
            right: s0_r.right + 6.0 + slot_w,
            bottom: ry_top + h0,
        };
        for (slot_idx, rect, rgb, lbl) in [
            (0u8, s0_r, self.builder_rgb1, crate::i18n::t("Renk 1", "Color 1")),
            (1u8, s1_r, self.builder_rgb2, crate::i18n::t("Renk 2", "Color 2")),
        ] {
            let active = self.builder_slot == slot_idx;
            self.settings_action_rects
                .push((rect, SettingsClick::BuilderSlot(slot_idx)));
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 9.0,
                radiusY: 9.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if active {
                    &self.btn_hover_brush
                } else {
                    self.brush_for_btn(rect)
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if active {
                    &self.accent_brush
                } else {
                    &self.border_brush
                },
                if active { 1.15 } else { 0.65 },
                None,
            );
            let col = D2D1_COLOR_F {
                r: rgb.0 as f32 / 255.0,
                g: rgb.1 as f32 / 255.0,
                b: rgb.2 as f32 / 255.0,
                a: 1.0,
            };
            self.eq_bar_brush.SetColor(&col);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: rect.left + 13.0,
                        y: ry_top + h0 * 0.5,
                    },
                    radiusX: 6.5,
                    radiusY: 6.5,
                },
                &self.eq_bar_brush,
            );
            self.draw_left_text(
                lbl,
                D2D_RECT_F {
                    left: rect.left + 25.0,
                    top: ry_top,
                    right: rect.right - 4.0,
                    bottom: ry_top + h0,
                },
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // Live 2-color gradient preview strip between Slot 2 and Back button
        let prev_r = D2D_RECT_F {
            left: s1_r.right + 8.0,
            top: ry_top + 2.0,
            right: back_r.left - 8.0,
            bottom: ry_top + h0 - 2.0,
        };
        if prev_r.right - prev_r.left > 24.0 {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: self.builder_rgb1.0 as f32 / 255.0,
                        g: self.builder_rgb1.1 as f32 / 255.0,
                        b: self.builder_rgb1.2 as f32 / 255.0,
                        a: 1.0,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: self.builder_rgb2.0 as f32 / 255.0,
                        g: self.builder_rgb2.1 as f32 / 255.0,
                        b: self.builder_rgb2.2 as f32 / 255.0,
                        a: 1.0,
                    },
                },
            ];
            if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                &self.d2d_ctx,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: prev_r.left,
                        y: prev_r.top,
                    },
                    endPoint: D2D_POINT_2F {
                        x: prev_r.right,
                        y: prev_r.top,
                    },
                };
                if let Ok(br) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                    let prr = D2D1_ROUNDED_RECT {
                        rect: prev_r,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&prr, &br);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&prr, &self.border_brush, 0.8, None);
                }
            }
        }

        // Rainbow Hue Slider (index 3)
        let hue_y = ry_top + h0 + 14.0;
        let hue_r = D2D_RECT_F {
            left: rx + 46.0,
            top: hue_y,
            right: rx + rw - 4.0,
            bottom: hue_y + 14.0,
        };
        self.visual_slider_rects[3] = hue_r;
        self.draw_left_text(
            crate::i18n::t("Ton", "Hue"),
            D2D_RECT_F {
                left: rx,
                top: hue_y - 3.0,
                right: rx + 42.0,
                bottom: hue_y + 17.0,
            },
            &self.subtext_brush,
        );
        let rainbow_stops = [
            D2D1_GRADIENT_STOP { position: 0.00, color: D2D1_COLOR_F { r: 1.0, g: 0.0, b: 0.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 0.17, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 0.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 0.33, color: D2D1_COLOR_F { r: 0.0, g: 1.0, b: 0.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 0.50, color: D2D1_COLOR_F { r: 0.0, g: 1.0, b: 1.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 0.67, color: D2D1_COLOR_F { r: 0.0, g: 0.0, b: 1.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 0.83, color: D2D1_COLOR_F { r: 1.0, g: 0.0, b: 1.0, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 1.00, color: D2D1_COLOR_F { r: 1.0, g: 0.0, b: 0.0, a: 1.0 } },
        ];
        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &rainbow_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: hue_r.left, y: hue_y },
                endPoint: D2D_POINT_2F { x: hue_r.right, y: hue_y },
            };
            if let Ok(br) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                let hrr = D2D1_ROUNDED_RECT {
                    rect: hue_r,
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&hrr, &br);
            }
        }
        let hx = hue_r.left + (hue_r.right - hue_r.left) * (self.builder_hue / 360.0).clamp(0.0, 1.0);
        self.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: hx,
                    y: hue_y + 7.0,
                },
                radiusX: 6.5,
                radiusY: 6.5,
            },
            &self.text_brush,
            2.0,
            None,
        );

        // Lightness Slider (index 4)
        let lgt_y = hue_y + 24.0;
        let lgt_r = D2D_RECT_F {
            left: rx + 46.0,
            top: lgt_y,
            right: rx + rw - 4.0,
            bottom: lgt_y + 12.0,
        };
        self.visual_slider_rects[4] = lgt_r;
        self.draw_left_text(
            crate::i18n::t("Işık", "Light"),
            D2D_RECT_F {
                left: rx,
                top: lgt_y - 4.0,
                right: rx + 42.0,
                bottom: lgt_y + 16.0,
            },
            &self.subtext_brush,
        );
        let mid_rgb = hsl_to_rgb(self.builder_hue, 0.90, 0.52);
        let lgt_stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 0.08, g: 0.08, b: 0.10, a: 1.0 } },
            D2D1_GRADIENT_STOP {
                position: 0.5,
                color: D2D1_COLOR_F {
                    r: mid_rgb.0 as f32 / 255.0,
                    g: mid_rgb.1 as f32 / 255.0,
                    b: mid_rgb.2 as f32 / 255.0,
                    a: 1.0,
                },
            },
            D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 0.98, g: 0.98, b: 1.0, a: 1.0 } },
        ];
        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &lgt_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: lgt_r.left, y: lgt_y },
                endPoint: D2D_POINT_2F { x: lgt_r.right, y: lgt_y },
            };
            if let Ok(br) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                let lrr = D2D1_ROUNDED_RECT {
                    rect: lgt_r,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&lrr, &br);
            }
        }
        let l_ratio = ((self.builder_light - 0.15) / 0.70).clamp(0.0, 1.0);
        let lx = lgt_r.left + (lgt_r.right - lgt_r.left) * l_ratio;
        self.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: lx,
                    y: lgt_y + 6.0,
                },
                radiusX: 5.8,
                radiusY: 5.8,
            },
            &self.text_brush,
            2.0,
            None,
        );

        // HEX Input + Screen Eyedropper Row
        let hex_y = lgt_y + 24.0;
        let hex_h = 26.0;
        let hex_r = D2D_RECT_F {
            left: rx,
            top: hex_y,
            right: rx + 168.0,
            bottom: hex_y + hex_h,
        };
        self.settings_action_rects
            .push((hex_r, SettingsClick::FocusBuilderHex));
        let hex_rr = D2D1_ROUNDED_RECT {
            rect: hex_r,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &hex_rr,
            if self.builder_hex_focused {
                &self.btn_hover_brush
            } else {
                self.brush_for_btn(hex_r)
            },
        );
        self.d2d_ctx.DrawRoundedRectangle(
            &hex_rr,
            if self.builder_hex_focused {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.builder_hex_focused { 1.1 } else { 0.65 },
            None,
        );
        let hex_txt = if self.builder_hex_focused {
            format!("HEX  {}|", self.builder_hex_input)
        } else {
            format!("HEX  {}", self.builder_hex_input)
        };
        let hw: Vec<u16> = hex_txt.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &hw,
            &self.mono_format,
            &D2D_RECT_F {
                left: hex_r.left + 10.0,
                top: hex_y,
                right: hex_r.right - 8.0,
                bottom: hex_y + hex_h,
            },
            &self.text_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let eye_r = D2D_RECT_F {
            left: hex_r.right + 8.0,
            top: hex_y,
            right: rx + rw,
            bottom: hex_y + hex_h,
        };
        self.settings_action_rects
            .push((eye_r, SettingsClick::StartEyedropper));
        let eye_rr = D2D1_ROUNDED_RECT {
            rect: eye_r,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &eye_rr,
            if self.eyedropper_active {
                &self.btn_hover_brush
            } else {
                self.brush_for_btn(eye_r)
            },
        );
        self.d2d_ctx.DrawRoundedRectangle(
            &eye_rr,
            if self.eyedropper_active {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.eyedropper_active { 1.2 } else { 0.7 },
            None,
        );
        icons::draw_eyedropper_icon(
            &self.d2d_ctx,
            eye_r.left + 18.0,
            hex_y + hex_h * 0.5,
            14.0,
            &self.accent_brush,
        );
        let eye_lbl = if self.eyedropper_active {
            crate::i18n::t("Ekranda bir yere tıkla (ESC iptal)", "Click anywhere on screen (ESC cancels)")
        } else {
            crate::i18n::t("Ekrandan Renk Seç (Damlalık)", "Pick Color from Screen (Eyedropper)")
        };
        self.draw_left_text(
            eye_lbl,
            D2D_RECT_F {
                left: eye_r.left + 32.0,
                top: hex_y,
                right: eye_r.right - 6.0,
                bottom: hex_y + hex_h,
            },
            &self.text_brush,
        );

        // Save Action Buttons Row
        let sy = ry_top + rh - 26.0;
        let sh = 24.0;
        let half = (rw - 8.0) * 0.5;
        let save_c = D2D_RECT_F {
            left: rx,
            top: sy,
            right: rx + half,
            bottom: sy + sh,
        };
        let save_g = D2D_RECT_F {
            left: save_c.right + 8.0,
            top: sy,
            right: rx + rw,
            bottom: sy + sh,
        };
        self.draw_settings_pill(
            save_c,
            crate::i18n::t("Tek Renk Kaydet & Uygula", "Save & Apply Solid Color"),
            false,
            SettingsClick::SaveBuilderAsColor,
        );
        self.draw_settings_pill(
            save_g,
            crate::i18n::t("2-Renk Gradyan Kaydet", "Save 2-Color Gradient"),
            true,
            SettingsClick::SaveBuilderAsGradient,
        );
    }

    unsafe fn draw_settings_display(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        // Dynamic vertical layout that cleanly fits 90%, 100%, and 110% notch scales without overlap
        let row_h = (rh * 0.114).clamp(18.5, 22.0);
        let gap = (rh * 0.017).clamp(2.5, 3.5);
        let map_h = (rh - 5.0 * row_h - 5.0 * gap - 2.0).clamp(36.0, 62.0);
        let compact_w = rw < 345.0;

        // Top Card: Live Clickable Multi-Monitor Map (with per-monitor live Hz)
        let map_r = D2D_RECT_F {
            left: rx,
            top: ry_top,
            right: rx + rw,
            bottom: ry_top + map_h,
        };
        let map_rr = D2D1_ROUNDED_RECT {
            rect: map_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&map_rr, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&map_rr, &self.border_brush, 0.7, None);

        let mons: Vec<(RECT, u32)> = if self.monitors_cache.is_empty() {
            vec![(
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                self.active_refresh_hz.max(60),
            )]
        } else {
            self.monitors_cache.clone()
        };

        let min_x = mons.iter().map(|(m, _)| m.left).min().unwrap_or(0) as f32;
        let min_y = mons.iter().map(|(m, _)| m.top).min().unwrap_or(0) as f32;
        let max_x = mons.iter().map(|(m, _)| m.right).max().unwrap_or(1920) as f32;
        let max_y = mons.iter().map(|(m, _)| m.bottom).max().unwrap_or(1080) as f32;
        let total_w = (max_x - min_x).max(1.0);
        let total_h = (max_y - min_y).max(1.0);

        let pad_x = 12.0;
        let pad_y = 7.0;
        let avail_w = rw - pad_x * 2.0;
        let avail_h = map_h - pad_y * 2.0;
        let scale = (avail_w / total_w).min(avail_h / total_h);
        let draw_w = total_w * scale;
        let draw_h = total_h * scale;
        let off_x = rx + (rw - draw_w) * 0.5;
        let off_y = ry_top + (map_h - draw_h) * 0.5;

        for (mi, (mr, hz)) in mons.iter().enumerate() {
            let bx = off_x + (mr.left as f32 - min_x) * scale + 2.0;
            let by = off_y + (mr.top as f32 - min_y) * scale + 2.0;
            let bw = ((mr.right - mr.left) as f32 * scale - 4.0).max(56.0);
            let bh = ((mr.bottom - mr.top) as f32 * scale - 4.0).max(30.0);
            let box_r = D2D_RECT_F {
                left: bx,
                top: by,
                right: bx + bw,
                bottom: by + bh,
            };
            self.settings_action_rects
                .push((box_r, SettingsClick::SelectMonitor(mi)));
            let active = config.monitor_index == mi;
            let brr = D2D1_ROUNDED_RECT {
                rect: box_r,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &brr,
                if active {
                    &self.btn_hover_brush
                } else {
                    self.brush_for_btn(box_r)
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &brr,
                if active {
                    &self.accent_brush
                } else {
                    &self.border_brush
                },
                if active { 1.4 } else { 0.8 },
                None,
            );
            // Mini notch indicator on the selected monitor
            if active {
                let nw = (bw * 0.34).clamp(16.0, 34.0);
                let n_top = if config.notch_style == 1 {
                    by + 3.0
                } else {
                    by + 1.0
                };
                let n_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx + (bw - nw) * 0.5,
                        top: n_top,
                        right: bx + (bw + nw) * 0.5,
                        bottom: n_top + 4.0,
                    },
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&n_rr, &self.accent_brush);
            }
            let res_lbl = if bw >= 115.0 {
                format!(
                    "{} · {}×{} · {}Hz",
                    mi + 1,
                    mr.right - mr.left,
                    mr.bottom - mr.top,
                    hz
                )
            } else {
                format!("{} · {}Hz", mi + 1, hz)
            };
            self.draw_glyph_colored(
                &res_lbl,
                box_r,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // Row 1: Fareyi Takip Et (Follow Mouse Monitor)
        let y1 = ry_top + map_h + gap + 1.0;
        self.draw_settings_toggle_row(
            rx,
            y1,
            rw,
            row_h,
            crate::i18n::t("Fare Hangi Ekrandaysa Çentiği Taşı", "Follow Active Cursor Monitor"),
            config.follow_mouse_monitor,
            SettingsClick::ToggleFollowMouseMonitor,
        );

        // Row 2: Çentik Formu (Yapışık Çentik | Yüzen Ada)
        let y2 = y1 + row_h + gap;
        self.draw_left_text(
            crate::i18n::t("Çentik Formu", "Notch Style"),
            D2D_RECT_F {
                left: rx + 2.0,
                top: y2,
                right: rx + 110.0,
                bottom: y2 + row_h,
            },
            &self.text_brush,
        );
        let seg_w = (rw - 116.0 - 5.0) * 0.5;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: rx + 116.0,
                top: y2 + 1.0,
                right: rx + 116.0 + seg_w,
                bottom: y2 + row_h - 1.0,
            },
            crate::i18n::t("Yapışık Çentik", "Attached Notch"),
            config.notch_style == 0,
            SettingsClick::SetNotchStyle(0),
        );
        self.draw_settings_pill(
            D2D_RECT_F {
                left: rx + 116.0 + seg_w + 5.0,
                top: y2 + 1.0,
                right: rx + rw,
                bottom: y2 + row_h - 1.0,
            },
            crate::i18n::t("Yüzen Ada (Pill)", "Floating Pill"),
            config.notch_style == 1,
            SettingsClick::SetNotchStyle(1),
        );

        // Row 3: Boyut Ölçeği (%90 | %100 | %110)
        let y3 = y2 + row_h + gap;
        let lbl_w3 = if compact_w { 86.0 } else { 110.0 };
        let x3_start = rx + lbl_w3 + 4.0;
        self.draw_left_text(
            crate::i18n::t("Boyut Ölçeği", "Scale"),
            D2D_RECT_F {
                left: rx + 2.0,
                top: y3,
                right: rx + lbl_w3,
                bottom: y3 + row_h,
            },
            &self.text_brush,
        );
        let sw3 = (rw - (lbl_w3 + 4.0) - 10.0) / 3.0;
        let scale_labels: [(&str, u8); 3] = if compact_w {
            [("%90", 90u8), ("%100", 100u8), ("%110", 110u8)]
        } else {
            [
                (crate::i18n::t("Küçük %90", "Small 90%"), 90u8),
                (crate::i18n::t("Normal %100", "Normal 100%"), 100u8),
                (crate::i18n::t("Büyük %110", "Large 110%"), 110u8),
            ]
        };
        for (si, &(lbl, pct)) in scale_labels.iter().enumerate() {
            let sx = x3_start + si as f32 * (sw3 + 5.0);
            self.draw_settings_pill(
                D2D_RECT_F {
                    left: sx,
                    top: y3 + 1.0,
                    right: sx + sw3,
                    bottom: y3 + row_h - 1.0,
                },
                lbl,
                config.scale_pct == pct,
                SettingsClick::SetScalePct(pct),
            );
        }

        // Row 4: Kare Hızı / VSync (Oto · XXXHz | 60 | 120 | Pilde 60)
        let y_fps = y3 + row_h + gap;
        let fps_lbl_w = if compact_w { 68.0 } else { 88.0 };
        self.draw_left_text(
            crate::i18n::t("Kare Hızı", "Refresh Rate"),
            D2D_RECT_F {
                left: rx + 2.0,
                top: y_fps,
                right: rx + fps_lbl_w,
                bottom: y_fps + row_h,
            },
            &self.text_brush,
        );
        let auto_lbl = format!(
            "{} · {}Hz",
            crate::i18n::t("Oto", "Auto"),
            self.active_refresh_hz.max(24)
        );
        let fps_x0 = rx + fps_lbl_w + 4.0;
        let fps_avail = (rw - (fps_lbl_w + 4.0)).max(160.0);
        let fgap = 3.5;
        let w_auto = (fps_avail * 0.35).max(68.0);
        let w_60 = (fps_avail * 0.16).max(32.0);
        let w_120 = (fps_avail * 0.19).max(38.0);
        let w_bat = (fps_avail - w_auto - w_60 - w_120 - fgap * 3.0).max(52.0);
        let mut fx = fps_x0;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: fx,
                top: y_fps + 1.0,
                right: fx + w_auto,
                bottom: y_fps + row_h - 1.0,
            },
            &auto_lbl,
            config.frame_rate_mode == 0,
            SettingsClick::SetFrameRateMode(0),
        );
        fx += w_auto + fgap;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: fx,
                top: y_fps + 1.0,
                right: fx + w_60,
                bottom: y_fps + row_h - 1.0,
            },
            "60",
            config.frame_rate_mode == 1,
            SettingsClick::SetFrameRateMode(1),
        );
        fx += w_60 + fgap;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: fx,
                top: y_fps + 1.0,
                right: fx + w_120,
                bottom: y_fps + row_h - 1.0,
            },
            "120",
            config.frame_rate_mode == 2,
            SettingsClick::SetFrameRateMode(2),
        );
        fx += w_120 + fgap;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: fx,
                top: y_fps + 1.0,
                right: fx + w_bat,
                bottom: y_fps + row_h - 1.0,
            },
            crate::i18n::t("Pilde 60", "Bat 60"),
            config.battery_saver_60hz,
            SettingsClick::ToggleBatterySaver60Hz,
        );

        // Row 5: Yatay Konum (Full-screen X-Offset -100%..+100% slider index 5 + Ortala button)
        let y4 = y_fps + row_h + gap;
        let cy4 = y4 + row_h * 0.5;
        let pos_lbl = if config.x_offset == 0 {
            String::from(crate::i18n::t("Yatay Konum", "Position"))
        } else {
            format!(
                "{} {:+}%",
                crate::i18n::t("Konum", "Pos"),
                config.x_offset
            )
        };
        let pos_lbl_w = if compact_w { 76.0 } else { 88.0 };
        self.draw_left_text(
            &pos_lbl,
            D2D_RECT_F {
                left: rx + 2.0,
                top: y4,
                right: rx + pos_lbl_w,
                bottom: y4 + row_h,
            },
            &self.text_brush,
        );
        let center_w = if compact_w { 48.0 } else { 54.0 };
        let center_btn = D2D_RECT_F {
            left: rx + rw - center_w,
            top: y4 + 1.0,
            right: rx + rw,
            bottom: y4 + row_h - 1.0,
        };
        self.draw_settings_pill(
            center_btn,
            crate::i18n::t("Ortala", "Center"),
            config.x_offset == 0,
            SettingsClick::ResetXOffset,
        );
        let bl = rx + pos_lbl_w + 4.0;
        let br = center_btn.left - 8.0;
        let bar_r = D2D_RECT_F {
            left: bl,
            top: cy4 - 2.5,
            right: br,
            bottom: cy4 + 2.5,
        };
        self.visual_slider_rects[5] = bar_r;
        let track = D2D1_ROUNDED_RECT {
            rect: bar_r,
            radiusX: 2.5,
            radiusY: 2.5,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&track, &self.btn_bg_brush);
        let ratio = ((config.x_offset as f32 + 100.0) / 200.0).clamp(0.0, 1.0);
        let kx = bl + (br - bl) * ratio;
        self.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: kx, y: cy4 },
                radiusX: 4.8,
                radiusY: 4.8,
            },
            &self.accent_brush,
        );
    }

    unsafe fn draw_settings_privacy(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        let items: [(&str, bool, SettingsClick); 8] = [
            (
                crate::i18n::t("Kamera / Mik Noktası", "Cam / Mic Privacy Dots"),
                config.privacy_dots,
                SettingsClick::TogglePrivacyDots,
            ),
            (
                crate::i18n::t("Yayıncı Gizliliği", "Streamer Privacy"),
                config.streamer_mode,
                SettingsClick::ToggleStreamerMode,
            ),
            (
                crate::i18n::t("Oyun Modu (Click-Thru)", "Gaming Mode (Click-Thru)"),
                config.gaming_mode,
                SettingsClick::ToggleGamingMode,
            ),
            (
                crate::i18n::t("Tam Ekranda Gizle", "Hide in Fullscreen"),
                config.auto_hide_fullscreen,
                SettingsClick::ToggleFullscreenHide,
            ),
            (
                crate::i18n::t("Rahatsız Etme (DND)", "Do Not Disturb (DND)"),
                config.dnd_mode,
                SettingsClick::ToggleDndMode,
            ),
            (
                crate::i18n::t("Canlı Sistem HUD", "Live System HUD"),
                config.hud_enabled,
                SettingsClick::ToggleHud,
            ),
            (
                crate::i18n::t("Glow Ses Uyarısı (%80+)", "High Volume Glow (80%+)"),
                config.hud_glow,
                SettingsClick::ToggleHudGlow,
            ),
            (
                crate::i18n::t("Kilit Tuşları HUD", "Lock Keys HUD"),
                config.hud_lock_keys,
                SettingsClick::ToggleHudLockKeys,
            ),
        ];

        let col_gap = 7.0;
        let row_gap = 6.0;
        let cw = (rw - col_gap) * 0.5;
        let ch = 36.0;
        for (i, (lbl, on, click)) in items.into_iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let cx = rx + col as f32 * (cw + col_gap);
            let cy = ry_top + row as f32 * (ch + row_gap);
            self.draw_settings_toggle_row(cx, cy, cw, ch, lbl, on, click);
        }

        // Bottom info line
        let hint_r = D2D_RECT_F {
            left: rx + 2.0,
            top: ry_top + rh - 22.0,
            right: rx + rw,
            bottom: ry_top + rh,
        };
        let hint_txt = if config.streamer_mode {
            crate::i18n::t("Yayıncı Modu aktif · Ekran paylaşımı ve OBS kayıtlarında çentik gizli", "Streamer Mode active · Hidden from screen shares and OBS captures")
        } else {
            crate::i18n::t("Kamera (yeşil) & Mikrofon (turuncu) gizlilik noktaları sıfır izinle canlı çalışır", "Camera (green) & Mic (orange) privacy dots work live with zero permissions")
        };
        self.draw_left_text(hint_txt, hint_r, &self.subtext_brush);
    }

    unsafe fn draw_settings_eyes_media(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        let gap = 2.6;
        let row_h = ((rh - 7.0 * gap) / 8.0).clamp(17.5, 20.5);

        // Row 0: Canlı Göz Bekleme Süresi
        self.draw_settings_pill_row(
            rx,
            ry_top,
            rw,
            row_h,
            crate::i18n::t("Canlı Gözler Bekleme Süresi", "Idle Eyes Timeout"),
            config.idle_eyes_display_name(),
            config.idle_eyes_secs > 0,
            SettingsClick::CycleIdleEyes,
        );

        // Row 1: Göz Rengi Noktaları
        let y1 = ry_top + (row_h + gap);
        let r1 = D2D_RECT_F {
            left: rx,
            top: y1,
            right: rx + rw,
            bottom: y1 + row_h,
        };
        let rr1 = D2D1_ROUNDED_RECT {
            rect: r1,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr1, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&rr1, &self.border_brush, 0.6, None);
        self.draw_left_text(
            crate::i18n::t("Göz Rengi", "Eye Style"),
            D2D_RECT_F {
                left: rx + 10.0,
                top: y1,
                right: rx + 96.0,
                bottom: y1 + row_h,
            },
            &self.text_brush,
        );
        let eye_swatches: [(&'static str, (f32, f32, f32)); 7] = [
            ("white", (1.0, 1.0, 1.0)),
            ("ice", (0.62, 0.86, 1.0)),
            ("neon", (0.20, 0.94, 0.54)),
            ("amber", (1.0, 0.72, 0.22)),
            ("purple", (0.72, 0.42, 1.0)),
            ("pink", (1.0, 0.34, 0.62)),
            (
                "accent",
                (
                    self.current_accent.r,
                    self.current_accent.g,
                    self.current_accent.b,
                ),
            ),
        ];
        let mut ex = rx + rw - 18.0 - (eye_swatches.len() as f32 - 1.0) * 24.0;
        let ecy = y1 + row_h * 0.5;
        for &(key, (cr, cg, cb)) in &eye_swatches {
            let dr = rect_centered(ex, ecy, 9.0);
            self.settings_action_rects
                .push((dr, SettingsClick::SetEyeStyle(key)));
            let col = D2D1_COLOR_F {
                r: cr,
                g: cg,
                b: cb,
                a: 1.0,
            };
            self.eq_bar_brush.SetColor(&col);
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: ex, y: ecy },
                    radiusX: 7.2,
                    radiusY: 7.2,
                },
                &self.eq_bar_brush,
            );
            if config.eye_style == key {
                self.d2d_ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: ex, y: ecy },
                        radiusX: 9.4,
                        radiusY: 9.4,
                    },
                    &self.accent_brush,
                    1.5,
                    None,
                );
            }
            ex += 24.0;
        }

        // Row 2: Fareyi Takip Et + Bildirim Sevinci (^ ^)
        let y2 = ry_top + 2.0 * (row_h + gap);
        let half = (rw - 6.0) * 0.5;
        self.draw_settings_toggle_row(
            rx,
            y2,
            half,
            row_h,
            crate::i18n::t("Fareyi Takip Et", "Follow Cursor"),
            config.eye_follow_mouse,
            SettingsClick::ToggleEyeFollowMouse,
        );
        self.draw_settings_toggle_row(
            rx + half + 6.0,
            y2,
            half,
            row_h,
            crate::i18n::t("Bildirim Sevinci (^ ^)", "Notification Joy (^ ^)"),
            config.eye_notif_react,
            SettingsClick::ToggleEyeNotifReact,
        );

        // Row 3: Varsayılan Müzik Uygulaması
        let y3 = ry_top + 3.0 * (row_h + gap);
        self.draw_settings_pill_row(
            rx,
            y3,
            rw,
            row_h,
            crate::i18n::t("Varsayılan Müzik Uygulaması", "Default Music Player"),
            config.music_player_display_name(),
            true,
            SettingsClick::CycleMusicPlayer,
        );

        // Row 4: Sneak Peek + Dönen Plak (Vinyl)
        let y4 = ry_top + 4.0 * (row_h + gap);
        self.draw_settings_toggle_row(
            rx,
            y4,
            half,
            row_h,
            crate::i18n::t("Şarkı Geçişi (Sneak)", "Track Sneak Peek"),
            config.sneak_peek,
            SettingsClick::ToggleSneakPeek,
        );
        self.draw_settings_toggle_row(
            rx + half + 6.0,
            y4,
            half,
            row_h,
            crate::i18n::t("Dönen Plak Kapak", "Spinning Vinyl Art"),
            config.vinyl_art,
            SettingsClick::ToggleVinylArt,
        );

        // Row 5: Söz & Altyazı Animasyonu (5 selectable styles)
        let y5 = ry_top + 5.0 * (row_h + gap);
        let r5 = D2D_RECT_F {
            left: rx,
            top: y5,
            right: rx + rw,
            bottom: y5 + row_h,
        };
        let rr5 = D2D1_ROUNDED_RECT {
            rect: r5,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx.FillRoundedRectangle(&rr5, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&rr5, &self.border_brush, 0.6, None);
        let lbl_w = if rw < 360.0 { 80.0 } else { 100.0 };
        self.draw_left_text(
            crate::i18n::t("Söz Animasyonu", "Lyrics Anim"),
            D2D_RECT_F {
                left: rx + 10.0,
                top: y5,
                right: rx + lbl_w,
                bottom: y5 + row_h,
            },
            &self.text_brush,
        );
        let p_gap = 2.5;
        let pills_left = rx + lbl_w + 2.0;
        let pills_w = (rx + rw - 6.0 - pills_left).max(140.0);
        let pw = (pills_w - p_gap * 5.0) / 6.0;
        let tight_pills = pw < 44.0;
        let anim_opts: [(u8, &str); 6] = [
            (0, crate::i18n::t("Kayma", "Slide")),
            (1, crate::i18n::t("Solma", "Fade")),
            (2, crate::i18n::t("Yay", "Pop")),
            (
                3,
                if tight_pills {
                    crate::i18n::t("Dakt.", "Type")
                } else {
                    crate::i18n::t("Daktilo", "Type")
                },
            ),
            (5, if tight_pills { "Kar." } else { "Karaoke" }),
            (4, crate::i18n::t("Yok", "Off")),
        ];
        let ph = (row_h - 6.0).max(14.0);
        let py = y5 + (row_h - ph) * 0.5;
        for (i, &(id, lbl)) in anim_opts.iter().enumerate() {
            let pr = D2D_RECT_F {
                left: pills_left + i as f32 * (pw + p_gap),
                top: py,
                right: pills_left + i as f32 * (pw + p_gap) + pw,
                bottom: py + ph,
            };
            self.settings_action_rects
                .push((pr, SettingsClick::SetLyricsAnim(id)));
            let active = config.lyrics_anim_style == id;
            let prr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: ph * 0.5,
                radiusY: ph * 0.5,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &prr,
                if active {
                    &self.btn_hover_brush
                } else {
                    self.brush_for_btn(pr)
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &prr,
                if active {
                    &self.accent_brush
                } else {
                    &self.border_brush
                },
                if active { 1.0 } else { 0.55 },
                None,
            );
            let _ = self.artist_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let lw: Vec<u16> = lbl.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &lw,
                &self.artist_format,
                &pr,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            let _ = self.artist_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        // Row 6: Animasyon Hızı sürgüsü (her stil için ayrı) + Canlı Sistem Günlüğü butonu
        let y6 = ry_top + 6.0 * (row_h + gap);
        let log_w = 80.0;
        let spd_w = (rw - log_w - 6.0).max(180.0);
        let r6 = D2D_RECT_F {
            left: rx,
            top: y6,
            right: rx + spd_w,
            bottom: y6 + row_h,
        };
        let rr6 = D2D1_ROUNDED_RECT {
            rect: r6,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.d2d_ctx.FillRoundedRectangle(&rr6, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&rr6, &self.border_brush, 0.6, None);
        let spd_lbl_w = 94.0;
        self.draw_left_text(
            crate::i18n::t("Animasyon Hızı", "Anim Speed"),
            D2D_RECT_F {
                left: rx + 10.0,
                top: y6,
                right: rx + spd_lbl_w,
                bottom: y6 + row_h,
            },
            &self.text_brush,
        );
        let is_off = config.lyrics_anim_style == 4;
        let cur_pct = config.active_lyrics_speed_pct();
        let val_w = 40.0;
        let val_h = (row_h - 6.0).max(14.0);
        let val_r = D2D_RECT_F {
            left: rx + spd_w - 6.0 - val_w,
            top: y6 + (row_h - val_h) * 0.5,
            right: rx + spd_w - 6.0,
            bottom: y6 + (row_h + val_h) * 0.5,
        };
        let val_rr = D2D1_ROUNDED_RECT {
            rect: val_r,
            radiusX: val_h * 0.5,
            radiusY: val_h * 0.5,
        };
        if !is_off {
            self.settings_action_rects
                .push((val_r, SettingsClick::ResetLyricsAnimSpeed));
        }
        self.d2d_ctx.FillRoundedRectangle(
            &val_rr,
            if is_off {
                &self.btn_bg_brush
            } else {
                self.brush_for_btn(val_r)
            },
        );
        self.d2d_ctx
            .DrawRoundedRectangle(&val_rr, &self.border_brush, 0.55, None);
        let _ = self
            .artist_format
            .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let val_txt = if is_off {
            "—".to_string()
        } else if cur_pct % 10 == 0 {
            format!("{:.1}×", cur_pct as f32 / 100.0)
        } else {
            format!("{:.2}×", cur_pct as f32 / 100.0)
        };
        let val_w16: Vec<u16> = val_txt.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &val_w16,
            &self.artist_format,
            &val_r,
            if is_off {
                &self.subtext_brush
            } else {
                &self.text_brush
            },
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let cy6 = y6 + row_h * 0.5;
        let bl = rx + spd_lbl_w + 6.0;
        let br = (val_r.left - 8.0).max(bl + 30.0);
        let bar_r = D2D_RECT_F {
            left: bl,
            top: cy6 - 2.4,
            right: br,
            bottom: cy6 + 2.4,
        };
        if !is_off {
            self.visual_slider_rects[6] = bar_r;
        }
        let track = D2D1_ROUNDED_RECT {
            rect: bar_r,
            radiusX: 2.4,
            radiusY: 2.4,
        };
        self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: if is_off { 0.08 } else { 0.16 },
        });
        self.d2d_ctx
            .FillRoundedRectangle(&track, &self.eq_bar_brush);
        let ratio = ((cur_pct as f32 - 30.0) / 270.0).clamp(0.0, 1.0);
        let kx = bl + (br - bl) * ratio;
        if !is_off && kx > bl + 1.0 {
            let fill_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bl,
                    top: cy6 - 2.4,
                    right: kx,
                    bottom: cy6 + 2.4,
                },
                radiusX: 2.4,
                radiusY: 2.4,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&fill_rr, &self.accent_brush);
        }
        self.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: kx, y: cy6 },
                radiusX: 4.5,
                radiusY: 4.5,
            },
            if is_off {
                &self.subtext_brush
            } else {
                &self.accent_brush
            },
        );

        let log_r = D2D_RECT_F {
            left: rx + spd_w + 6.0,
            top: y6,
            right: rx + rw,
            bottom: y6 + row_h,
        };
        let log_rr = D2D1_ROUNDED_RECT {
            rect: log_r,
            radiusX: 9.0,
            radiusY: 9.0,
        };
        self.settings_action_rects
            .push((log_r, SettingsClick::OpenLiveLog));
        self.d2d_ctx
            .FillRoundedRectangle(&log_rr, self.brush_for_btn(log_r));
        self.d2d_ctx
            .DrawRoundedRectangle(&log_rr, &self.border_brush, 0.6, None);
        let log_lbl: Vec<u16> = crate::i18n::t("Günlük Aç", "Live Log")
            .encode_utf16()
            .collect();
        self.d2d_ctx.DrawText(
            &log_lbl,
            &self.artist_format,
            &log_r,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let _ = self
            .artist_format
            .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

        // Row 7: Canlı Animasyon Ön İzleme (tıklayınca tekrar oynatır)
        let y7 = ry_top + 7.0 * (row_h + gap);
        let r7 = D2D_RECT_F {
            left: rx,
            top: y7,
            right: rx + rw,
            bottom: y7 + row_h,
        };
        let rr7 = D2D1_ROUNDED_RECT {
            rect: r7,
            radiusX: row_h * 0.5,
            radiusY: row_h * 0.5,
        };
        self.settings_action_rects
            .push((r7, SettingsClick::ReplayLyricsPreview));
        self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
            r: 0.04,
            g: 0.05,
            b: 0.08,
            a: 0.42,
        });
        self.d2d_ctx.FillRoundedRectangle(&rr7, &self.eq_bar_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&rr7, &self.border_brush, 0.55, None);
        let note_r = D2D_RECT_F {
            left: rx + 10.0,
            top: y7,
            right: rx + 24.0,
            bottom: y7 + row_h,
        };
        self.draw_glyph_colored("♪", note_r, &self.accent_brush);
        let rep_r = D2D_RECT_F {
            left: rx + rw - 24.0,
            top: y7,
            right: rx + rw - 8.0,
            bottom: y7 + row_h,
        };
        self.draw_glyph_colored("↻", rep_r, &self.subtext_brush);
        let pv_r = D2D_RECT_F {
            left: rx + 26.0,
            top: y7,
            right: rx + rw - 26.0,
            bottom: y7 + row_h,
        };
        let (sample_cur, sample_prev) = if self.preview_anim_toggle {
            (
                crate::i18n::t("Müziğin ritmini çentikte hisset", "Feel the rhythm right in your notch"),
                crate::i18n::t("Canlı şarkı sözü ve altyazı ön izleme", "Live lyrics & captions preview"),
            )
        } else {
            (
                crate::i18n::t("Canlı şarkı sözü ve altyazı ön izleme", "Live lyrics & captions preview"),
                crate::i18n::t("Müziğin ritmini çentikte hisset", "Feel the rhythm right in your notch"),
            )
        };
        let now_pv = Instant::now();
        let pv_el = now_pv.duration_since(self.preview_anim_since).as_secs_f32();
        let spd_pct = config.active_lyrics_speed_pct();
        let pv_dur = Self::lyrics_anim_duration(config.lyrics_anim_style, spd_pct);
        let pv_prog = (pv_el / pv_dur).clamp(0.0, 1.0);
        let k_dur = (1.8 / (spd_pct as f32 / 100.0)).clamp(0.5, 4.0);
        let pv_kf = (pv_el / k_dur).clamp(0.0, 1.0);
        let exact_w = self
            .measure_text_width(sample_cur, &self.artist_format)
            .min(pv_r.right - pv_r.left);
        let _ = self
            .artist_format
            .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        self.d2d_ctx
            .PushAxisAlignedClip(&pv_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        self.draw_animated_text_line(
            sample_cur,
            Some(sample_prev),
            pv_r,
            &self.artist_format,
            pv_prog,
            pv_kf,
            config.lyrics_anim_style,
            exact_w,
        );
        self.d2d_ctx.PopAxisAlignedClip();
        let _ = self
            .artist_format
            .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
    }

    unsafe fn draw_settings_tabs(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        // 2 rows × 6 columns for all 11 tabs
        let cols = 6usize;
        let gap_x = 4.5;
        let gap_y = 6.0;
        let card_w = (rw - gap_x * (cols as f32 - 1.0)) / cols as f32;
        let card_h = 72.0;

        for (slot, &tab_id) in config.tab_order.iter().enumerate() {
            let row = slot / cols;
            let col = slot % cols;
            let cx = rx + col as f32 * (card_w + gap_x);
            let cy = ry_top + row as f32 * (card_h + gap_y);
            let enabled = config
                .tab_enabled
                .get(tab_id as usize)
                .copied()
                .unwrap_or(true);

            let card = D2D_RECT_F {
                left: cx,
                top: cy,
                right: cx + card_w,
                bottom: cy + card_h,
            };
            let toggle_area = D2D_RECT_F {
                left: cx,
                top: cy,
                right: cx + card_w,
                bottom: cy + 48.0,
            };
            self.settings_action_rects
                .push((toggle_area, SettingsClick::ToggleTabEnabled(tab_id)));

            let card_rr = D2D1_ROUNDED_RECT {
                rect: card,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &card_rr,
                if enabled {
                    self.brush_for_btn(toggle_area)
                } else {
                    &self.btn_bg_brush
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &card_rr,
                if enabled {
                    &self.accent_brush
                } else {
                    &self.border_brush
                },
                if enabled { 0.95 } else { 0.55 },
                None,
            );

            let icx = cx + card_w * 0.5;
            let icy = cy + 16.0;
            let icon_brush = if enabled {
                &self.text_brush
            } else {
                &self.tertiary_brush
            };
            match tab_from_id(tab_id) {
                IslandTab::Media => {
                    icons::draw_music_note_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Clock => {
                    icons::draw_clock_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Audio => {
                    icons::draw_volume_icon(
                        &self.d2d_ctx,
                        &self.d2d_factory,
                        icx,
                        icy,
                        14.0,
                        80,
                        false,
                        icon_brush,
                    );
                }
                IslandTab::Clipboard => {
                    icons::draw_clipboard_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Shelf => {
                    icons::draw_folder_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::System => {
                    icons::draw_activity_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Vault => {
                    icons::draw_apps_grid_icon(&self.d2d_ctx, icx, icy, 13.0, icon_brush);
                }
                IslandTab::Power => {
                    icons::draw_power_icon(&self.d2d_ctx, icx, icy, 13.0, icon_brush);
                }
                IslandTab::Notifications => {
                    icons::draw_bell_icon(&self.d2d_ctx, icx, icy, 13.0, icon_brush);
                }
                IslandTab::Console => {
                    icons::draw_terminal_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Performance => {
                    icons::draw_fan_icon(&self.d2d_ctx, icx, icy, 13.5, icon_brush);
                }
                IslandTab::Settings => {}
            }

            let name_r = D2D_RECT_F {
                left: cx + 2.0,
                top: cy + 28.0,
                right: cx + card_w - 2.0,
                bottom: cy + 45.0,
            };
            self.draw_glyph_colored(
                if enabled {
                    tab_label_tr(tab_id)
                } else {
                    crate::i18n::t("Gizli", "Hidden")
                },
                name_r,
                if enabled {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );

            let btn_y = cy + 49.0;
            let btn_h = 19.0;
            let btn_w = (card_w - 14.0) * 0.5;
            let left_btn = D2D_RECT_F {
                left: cx + 5.0,
                top: btn_y,
                right: cx + 5.0 + btn_w,
                bottom: btn_y + btn_h,
            };
            let right_btn = D2D_RECT_F {
                left: cx + card_w - 5.0 - btn_w,
                top: btn_y,
                right: cx + card_w - 5.0,
                bottom: btn_y + btn_h,
            };
            if slot > 0 {
                self.settings_action_rects
                    .push((left_btn, SettingsClick::MoveTabLeft(slot)));
                let rr = D2D1_ROUNDED_RECT {
                    rect: left_btn,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(left_btn));
                self.draw_glyph_colored("←", left_btn, &self.text_brush);
            }
            if slot + 1 < NUM_TABS {
                self.settings_action_rects
                    .push((right_btn, SettingsClick::MoveTabRight(slot)));
                let rr = D2D1_ROUNDED_RECT {
                    rect: right_btn,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rr, self.brush_for_btn(right_btn));
                self.draw_glyph_colored("→", right_btn, &self.text_brush);
            }
        }

        // Bottom hint + Reset Order
        let fy = ry_top + rh - 24.0;
        self.draw_left_text(
            crate::i18n::t("Karta tıkla: Gizle/Göster · Oklar: Sırala", "Click card: Toggle · Arrows: Reorder"),
            D2D_RECT_F {
                left: rx + 2.0,
                top: fy,
                right: rx + rw - 86.0,
                bottom: fy + 22.0,
            },
            &self.subtext_brush,
        );
        self.draw_settings_pill(
            D2D_RECT_F {
                left: rx + rw - 80.0,
                top: fy,
                right: rx + rw,
                bottom: fy + 22.0,
            },
            crate::i18n::t("Sıfırla", "Reset"),
            false,
            SettingsClick::ResetTabOrder,
        );
    }

    // ========================================================================
    // Multi-Engine In-Notch Quick Console Tab (`>_ Konsol`)
    // ========================================================================
    pub(super) unsafe fn draw_console_page(
        &mut self,
        config: &AppConfig,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let pad = 14.0;
        let snap = self.console.snapshot();

        // Row 0: Engine Selector [= | PS | PY | JS] + Quick Snippets + [+ Sabitle] + [↗ Term]
        let r0_y = top + 7.0;
        let r0_h = 23.0;
        let engines = [
            ConsoleEngine::Math,
            ConsoleEngine::PowerShell,
            ConsoleEngine::Python,
            ConsoleEngine::Node,
        ];
        let seg_w = 112.0;
        let seg_r = D2D_RECT_F {
            left: left + pad,
            top: r0_y,
            right: left + pad + seg_w,
            bottom: r0_y + r0_h,
        };
        let seg_rr = D2D1_ROUNDED_RECT {
            rect: seg_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&seg_rr, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&seg_rr, &self.border_brush, 0.65, None);

        let ew = (seg_w - 4.0) / 4.0;
        for (i, eng) in engines.into_iter().enumerate() {
            let er = D2D_RECT_F {
                left: seg_r.left + 2.0 + i as f32 * ew,
                top: r0_y + 2.0,
                right: seg_r.left + 2.0 + (i + 1) as f32 * ew,
                bottom: r0_y + r0_h - 2.0,
            };
            self.console_action_rects
                .push((er, ConsoleClick::SelectEngine(eng)));
            let active = self.console.engine == eng;
            if active {
                let er_rad = (er.bottom - er.top) * 0.5;
                let err = D2D1_ROUNDED_RECT {
                    rect: er,
                    radiusX: er_rad,
                    radiusY: er_rad,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&err, &self.btn_active_brush);
                self.d2d_ctx
                    .DrawRoundedRectangle(&err, &self.accent_brush, 0.95, None);
            }
            self.draw_glyph_colored(
                eng.short_label(),
                er,
                if active {
                    &self.text_brush
                } else {
                    &self.subtext_brush
                },
            );
        }

        // Far-right external terminal button + Pin current command button
        let ext_r = D2D_RECT_F {
            left: left + w - pad - 68.0,
            top: r0_y,
            right: left + w - pad,
            bottom: r0_y + r0_h,
        };
        let pin_r = D2D_RECT_F {
            left: ext_r.left - 76.0,
            top: r0_y,
            right: ext_r.left - 5.0,
            bottom: r0_y + r0_h,
        };
        self.draw_console_pill(ext_r, "↗ Term", false, ConsoleClick::OpenExternalTerminal);
        self.draw_console_pill(
            pin_r,
            crate::i18n::t("+ Sabitle", "+ Pin"),
            !self.console.input.trim().is_empty(),
            ConsoleClick::SaveCurrentSnippet,
        );

        // Quick snippet badges in the middle (measured accurately via DirectWrite CreateTextLayout)
        let mut sx = seg_r.right + 7.0;
        let max_sx = pin_r.left - 6.0;
        for (idx, snip) in config.console_snippets.iter().enumerate() {
            let disp_lbl = crate::i18n::snippet_label(&snip.label);
            let short_lbl = truncate_label(disp_lbl, 12);
            let bw = (self.measure_text_width(&short_lbl, &self.glyph_format) + 18.0)
                .clamp(44.0, 96.0);
            if sx + bw > max_sx {
                break;
            }
            let sr = D2D_RECT_F {
                left: sx,
                top: r0_y + 0.5,
                right: sx + bw,
                bottom: r0_y + r0_h - 0.5,
            };
            self.draw_console_pill(
                sr,
                &short_lbl,
                false,
                ConsoleClick::RunSnippet(idx),
            );
            sx += bw + 4.5;
        }

        // Row 1: Prompt Input Bar + [▶ Çalıştır / ■ Durdur]
        let r1_y = r0_y + r0_h + 6.0;
        let r1_h = 27.0;
        let run_w = 72.0;
        let run_r = D2D_RECT_F {
            left: left + w - pad - run_w,
            top: r1_y,
            right: left + w - pad,
            bottom: r1_y + r1_h,
        };
        let inp_r = D2D_RECT_F {
            left: left + pad,
            top: r1_y,
            right: run_r.left - 6.0,
            bottom: r1_y + r1_h,
        };
        self.console_action_rects
            .push((inp_r, ConsoleClick::FocusInput));
        let inp_rr = D2D1_ROUNDED_RECT {
            rect: inp_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &inp_rr,
            if self.console.focused {
                &self.btn_hover_brush
            } else {
                self.brush_for_btn(inp_r)
            },
        );
        self.d2d_ctx.DrawRoundedRectangle(
            &inp_rr,
            if self.console.focused {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if self.console.focused { 1.15 } else { 0.7 },
            None,
        );

        let prefix = format!("{}>", self.console.engine.short_label());
        self.draw_glyph_colored(
            &prefix,
            D2D_RECT_F {
                left: inp_r.left + 4.0,
                top: r1_y,
                right: inp_r.left + 34.0,
                bottom: r1_y + r1_h,
            },
            &self.accent_brush,
        );

        let (inp_txt, inp_brush) = if self.console.input.is_empty() {
            if self.console.focused {
                (String::from("|"), &self.text_brush)
            } else {
                (
                    self.console.engine.placeholder().to_string(),
                    &self.subtext_brush,
                )
            }
        } else if self.console.focused {
            (format!("{}|", self.console.input), &self.text_brush)
        } else {
            (self.console.input.clone(), &self.text_brush)
        };
        let iw: Vec<u16> = inp_txt.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &iw,
            &self.mono_format,
            &D2D_RECT_F {
                left: inp_r.left + 36.0,
                top: r1_y,
                right: inp_r.right - 8.0,
                bottom: r1_y + r1_h,
            },
            inp_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Run / Stop Button
        self.console_action_rects
            .push((run_r, ConsoleClick::RunOrStop));
        let run_rr = D2D1_ROUNDED_RECT {
            rect: run_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if snap.running {
            self.d2d_ctx
                .FillRoundedRectangle(&run_rr, self.brush_for_btn(run_r));
            self.eq_bar_brush.SetColor(&SEMANTIC_RED);
            self.d2d_ctx
                .DrawRoundedRectangle(&run_rr, &self.eq_bar_brush, 1.2, None);
            self.draw_glyph_colored(
                crate::i18n::t("■ Durdur", "■ Stop"),
                run_r,
                &self.eq_bar_brush,
            );
        } else {
            self.d2d_ctx
                .FillRoundedRectangle(&run_rr, self.brush_for_btn(run_r));
            self.d2d_ctx
                .DrawRoundedRectangle(&run_rr, &self.accent_brush, 1.05, None);
            self.draw_glyph_colored(crate::i18n::t("▶ Çalıştır", "▶ Run"), run_r, &self.text_brush);
        }

        // Row 2: Scrollable Monospace Output Card
        let out_top = r1_y + r1_h + 6.0;
        let out_bot = top + h - 30.0;
        let out_r = D2D_RECT_F {
            left: left + pad,
            top: out_top,
            right: left + w - pad,
            bottom: out_bot,
        };
        let out_rr = D2D1_ROUNDED_RECT {
            rect: out_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        let dark_term = D2D1_COLOR_F {
            r: 0.02,
            g: 0.03,
            b: 0.05,
            a: 0.62,
        };
        self.eq_bar_brush.SetColor(&dark_term);
        self.d2d_ctx
            .FillRoundedRectangle(&out_rr, &self.eq_bar_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&out_rr, &self.border_brush, 0.7, None);

        let visible_rows = 5usize;
        let line_h = ((out_bot - out_top - 8.0) / visible_rows as f32).max(16.0);
        let total = snap.lines.len();
        let max_off = total.saturating_sub(visible_rows);
        if self.console.scroll_offset > max_off {
            self.console.scroll_offset = max_off;
        }
        let start_idx = self.console.scroll_offset;
        let has_scroll = total > visible_rows;

        for (slot, line) in snap
            .lines
            .iter()
            .skip(start_idx)
            .take(visible_rows)
            .enumerate()
        {
            let ly = out_top + 4.0 + slot as f32 * line_h;
            let lr = D2D_RECT_F {
                left: out_r.left + 10.0,
                top: ly,
                right: out_r.right - if has_scroll { 14.0 } else { 8.0 },
                bottom: ly + line_h,
            };
            let lw: Vec<u16> = line.text.encode_utf16().collect();
            if line.is_err {
                let err_c = D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.44,
                    b: 0.42,
                    a: 1.0,
                };
                self.eq_bar_brush.SetColor(&err_c);
                self.d2d_ctx.DrawText(
                    &lw,
                    &self.mono_format,
                    &lr,
                    &self.eq_bar_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                self.d2d_ctx.DrawText(
                    &lw,
                    &self.mono_format,
                    &lr,
                    if line.is_meta {
                        &self.subtext_brush
                    } else {
                        &self.text_brush
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        if has_scroll {
            let track_h = (out_bot - out_top - 12.0).max(16.0);
            let thumb_h = (track_h * (visible_rows as f32 / total as f32)).max(16.0);
            let frac = self.console.scroll_offset as f32 / max_off.max(1) as f32;
            let ty = out_top + 6.0 + (track_h - thumb_h) * frac;
            let t_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: out_r.right - 7.0,
                    top: ty,
                    right: out_r.right - 4.0,
                    bottom: ty + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&t_rr, &self.accent_brush);
        }

        // Footer Row: Status + [Kopyala] + [Temizle]
        let fy = top + h - 25.0;
        let fh = 20.0;
        let status_txt = if snap.running {
            String::from(crate::i18n::t("⏳ Çalıştırılıyor...", "⏳ Running..."))
        } else if let Some(ms) = snap.last_duration_ms {
            if crate::i18n::is_en() {
                format!("✓ Done · {ms} ms  (↑/↓ history · wheel scrolls)")
            } else {
                format!("✓ Tamamlandı · {ms} ms  (↑/↓ geçmiş · tekerlek kaydırır)")
            }
        } else {
            String::from(crate::i18n::t(
                "Hazır · Enter çalıştırır · ↑/↓ geçmiş",
                "Ready · Enter runs · ↑/↓ history",
            ))
        };
        self.draw_left_text(
            &status_txt,
            D2D_RECT_F {
                left: left + pad + 2.0,
                top: fy,
                right: left + w - pad - 144.0,
                bottom: fy + fh,
            },
            &self.subtext_brush,
        );

        let clr_r = D2D_RECT_F {
            left: left + w - pad - 62.0,
            top: fy,
            right: left + w - pad,
            bottom: fy + fh,
        };
        let copy_r = D2D_RECT_F {
            left: clr_r.left - 74.0,
            top: fy,
            right: clr_r.left - 6.0,
            bottom: fy + fh,
        };
        self.draw_console_pill(copy_r, crate::i18n::t("Kopyala", "Copy"), false, ConsoleClick::CopyOutput);
        self.draw_console_pill(clr_r, crate::i18n::t("Temizle", "Clear"), false, ConsoleClick::ClearOutput);
    }

    // ========================================================================
    // Compact Shared UI Helpers for Settings & Console
    // ========================================================================

    pub(super) unsafe fn draw_left_text(&self, text: &str, rect: D2D_RECT_F, brush: &ID2D1SolidColorBrush) {
        let w: Vec<u16> = text.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &w,
            &self.artist_format,
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    unsafe fn draw_settings_pill(
        &mut self,
        rect: D2D_RECT_F,
        label: &str,
        active: bool,
        click: SettingsClick,
    ) {
        self.settings_action_rects.push((rect, click));
        let r = (rect.bottom - rect.top) * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: r,
            radiusY: r,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &rr,
            if active {
                &self.btn_active_brush
            } else {
                self.brush_for_btn(rect)
            },
        );
        self.d2d_ctx.DrawRoundedRectangle(
            &rr,
            if active {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if active { 1.0 } else { 0.65 },
            None,
        );
        self.draw_glyph_colored(
            label,
            rect,
            if active {
                &self.text_brush
            } else {
                &self.subtext_brush
            },
        );
    }

    unsafe fn draw_console_pill(
        &mut self,
        rect: D2D_RECT_F,
        label: &str,
        accent: bool,
        click: ConsoleClick,
    ) {
        self.console_action_rects.push((rect, click));
        let r = (rect.bottom - rect.top) * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: r,
            radiusY: r,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr, self.brush_for_btn(rect));
        self.d2d_ctx.DrawRoundedRectangle(
            &rr,
            if accent {
                &self.accent_brush
            } else {
                &self.border_brush
            },
            if accent { 0.95 } else { 0.65 },
            None,
        );
        self.draw_glyph_colored(
            label,
            rect,
            if accent {
                &self.text_brush
            } else {
                &self.subtext_brush
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_settings_toggle_row(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        enabled: bool,
        click: SettingsClick,
    ) {
        let r = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        self.settings_action_rects.push((r, click));
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr, self.brush_for_btn(r));
        self.d2d_ctx
            .DrawRoundedRectangle(&rr, &self.border_brush, 0.6, None);
        self.draw_left_text(
            label,
            D2D_RECT_F {
                left: x + 10.0,
                top: y,
                right: x + w - 42.0,
                bottom: y + h,
            },
            &self.text_brush,
        );
        let sw_h = 15.0;
        let sw_r = D2D_RECT_F {
            left: x + w - 36.0,
            top: y + (h - sw_h) * 0.5,
            right: x + w - 8.0,
            bottom: y + (h + sw_h) * 0.5,
        };
        self.draw_toggle_switch(sw_r, enabled);
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_settings_pill_row(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        value: &str,
        accent_val: bool,
        click: SettingsClick,
    ) {
        let r = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        self.settings_action_rects.push((r, click));
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&rr, self.brush_for_btn(r));
        self.d2d_ctx
            .DrawRoundedRectangle(&rr, &self.border_brush, 0.6, None);
        self.draw_left_text(
            label,
            D2D_RECT_F {
                left: x + 10.0,
                top: y,
                right: x + w - 114.0,
                bottom: y + h,
            },
            &self.text_brush,
        );
        let pill = D2D_RECT_F {
            left: x + w - 108.0,
            top: y + 3.0,
            right: x + w - 7.0,
            bottom: y + h - 3.0,
        };
        let pr = (pill.bottom - pill.top) * 0.5;
        let prr = D2D1_ROUNDED_RECT {
            rect: pill,
            radiusX: pr,
            radiusY: pr,
        };
        self.d2d_ctx.FillRoundedRectangle(
            &prr,
            if accent_val {
                &self.btn_active_brush
            } else {
                &self.btn_bg_brush
            },
        );
        // Subtle tone-shift only when inactive (eliminates 3-level nested borders)
        if accent_val {
            self.d2d_ctx
                .DrawRoundedRectangle(&prr, &self.accent_brush, 0.9, None);
        }
        self.draw_glyph_colored(
            value,
            pill,
            if accent_val {
                &self.text_brush
            } else {
                &self.subtext_brush
            },
        );
    }

    unsafe fn draw_gradient_swatch(
        &mut self,
        cx: f32,
        cy: f32,
        c1: (u8, u8, u8),
        c2: (u8, u8, u8),
        selected: bool,
        click: SettingsClick,
    ) {
        let hit = rect_centered(cx, cy, 9.5);
        self.settings_action_rects.push((hit, click));
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: c1.0 as f32 / 255.0,
                    g: c1.1 as f32 / 255.0,
                    b: c1.2 as f32 / 255.0,
                    a: 1.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: c2.0 as f32 / 255.0,
                    g: c2.1 as f32 / 255.0,
                    b: c2.2 as f32 / 255.0,
                    a: 1.0,
                },
            },
        ];
        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
            &self.d2d_ctx,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: cx - 7.5,
                    y: cy - 7.5,
                },
                endPoint: D2D_POINT_2F {
                    x: cx + 7.5,
                    y: cy + 7.5,
                },
            };
            if let Ok(br) = self.d2d_ctx.CreateLinearGradientBrush(&props, None, &sc) {
                self.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 7.5,
                        radiusY: 7.5,
                    },
                    &br,
                );
            }
        }
        if selected {
            self.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 9.6,
                    radiusY: 9.6,
                },
                &self.text_brush,
                1.4,
                None,
            );
        }
    }

    unsafe fn draw_settings_devices(
        &mut self,
        config: &AppConfig,
        hud: &SystemHud,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        use crate::devices::{format_duration_short, DeviceEventKind, DeviceTransport};

        // Top Filter Bar: [Tümü] [BT] [USB]   ...   [USB Kartı]
        let top_h = 21.0;
        let gap = 4.0;
        let mut fx = rx;
        let filter_defs: [(u8, &str, f32); 3] = [
            (0, crate::i18n::t("Tümü", "All"), 52.0),
            (1, "BT", 40.0),
            (2, "USB", 44.0),
        ];
        for (fid, lbl, bw) in filter_defs {
            self.draw_settings_pill(
                D2D_RECT_F {
                    left: fx,
                    top: ry_top,
                    right: fx + bw,
                    bottom: ry_top + top_h,
                },
                lbl,
                self.device_history_filter == fid,
                SettingsClick::SetDeviceFilter(fid),
            );
            fx += bw + gap;
        }

        let pop_w = 82.0;
        let (live_bt, live_usb) = hud.connected_transport_counts();
        let live_lbl = format!(
            "{}: {} BT · {} USB",
            crate::i18n::t("Bağlı", "Live"),
            live_bt,
            live_usb
        );
        self.draw_glyph_colored(
            &live_lbl,
            D2D_RECT_F {
                left: fx + 2.0,
                top: ry_top,
                right: rx + rw - pop_w - 4.0,
                bottom: ry_top + top_h,
            },
            &self.subtext_brush,
        );
        self.draw_settings_pill(
            D2D_RECT_F {
                left: rx + rw - pop_w,
                top: ry_top,
                right: rx + rw,
                bottom: ry_top + top_h,
            },
            crate::i18n::t("USB Kartı", "USB Pop-up"),
            config.usb_popup_enabled,
            SettingsClick::ToggleUsbPopup,
        );

        // Footer Bar: Count | Export CSV | Clear
        let foot_h = 21.0;
        let foot_y = ry_top + rh - foot_h;

        // Scrollable Persistent History List
        let list_top = ry_top + top_h + 6.0;
        let list_bottom = foot_y - 6.0;
        let list_h = (list_bottom - list_top).max(40.0);

        let all_events = hud.device_history_snapshot();
        let filtered: Vec<_> = all_events
            .iter()
            .filter(|e| match self.device_history_filter {
                1 => e.transport == DeviceTransport::Bluetooth,
                2 => e.transport == DeviceTransport::Usb,
                _ => true,
            })
            .collect();

        let row_h = 26.0;
        let row_gap = 4.0;
        let total_h = if filtered.is_empty() {
            0.0
        } else {
            filtered.len() as f32 * row_h + (filtered.len() - 1) as f32 * row_gap
        };
        let max_scroll = (total_h - list_h).max(0.0);
        self.device_history_max_scroll = max_scroll;
        self.device_history_scroll = self.device_history_scroll.clamp(0.0, max_scroll);

        let clip_r = D2D_RECT_F {
            left: rx,
            top: list_top,
            right: rx + rw,
            bottom: list_bottom,
        };
        let list_bg_rr = D2D1_ROUNDED_RECT {
            rect: clip_r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&list_bg_rr, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&list_bg_rr, &self.border_brush, 0.65, None);

        self.d2d_ctx
            .PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if filtered.is_empty() {
            let empty_msg = crate::i18n::t(
                "Henüz cihaz kaydı yok · Bluetooth veya USB takınca kalıcı olarak burada listelenir",
                "No device events yet · Connected BT & USB devices are logged persistently here",
            );
            self.draw_glyph_colored(empty_msg, clip_r, &self.subtext_brush);
        } else {
            let inner_w = if max_scroll > 0.5 { rw - 14.0 } else { rw - 10.0 };
            for (idx, ev) in filtered.iter().enumerate() {
                let y = list_top + 4.0 + idx as f32 * (row_h + row_gap) - self.device_history_scroll;
                if y + row_h < list_top || y > list_bottom {
                    continue;
                }
                let row_r = D2D_RECT_F {
                    left: rx + 5.0,
                    top: y,
                    right: rx + 5.0 + inner_w,
                    bottom: y + row_h,
                };
                let row_rr = D2D1_ROUNDED_RECT {
                    rect: row_r,
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&row_rr, &self.btn_bg_brush);

                // Transport Badge: BT (blue) vs USB (emerald)
                let (tr_lbl, tr_col) = match ev.transport {
                    DeviceTransport::Bluetooth => (
                        "BT",
                        D2D1_COLOR_F {
                            r: 0.28,
                            g: 0.68,
                            b: 1.0,
                            a: 1.0,
                        },
                    ),
                    DeviceTransport::Usb => (
                        "USB",
                        D2D1_COLOR_F {
                            r: 0.22,
                            g: 0.88,
                            b: 0.60,
                            a: 1.0,
                        },
                    ),
                };
                let badge_r = D2D_RECT_F {
                    left: row_r.left + 4.0,
                    top: y + 4.0,
                    right: row_r.left + 38.0,
                    bottom: y + row_h - 4.0,
                };
                let badge_rr = D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: 5.0,
                    radiusY: 5.0,
                };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                    r: tr_col.r,
                    g: tr_col.g,
                    b: tr_col.b,
                    a: 0.20,
                });
                self.d2d_ctx
                    .FillRoundedRectangle(&badge_rr, &self.eq_bar_brush);
                self.eq_bar_brush.SetColor(&tr_col);
                self.d2d_ctx
                    .DrawRoundedRectangle(&badge_rr, &self.eq_bar_brush, 0.8, None);
                self.draw_glyph_colored(tr_lbl, badge_r, &self.eq_bar_brush);

                // Status dot: green = Connected, coral = Disconnected
                let dot_col = match ev.event {
                    DeviceEventKind::Connected => D2D1_COLOR_F {
                        r: 0.26,
                        g: 0.90,
                        b: 0.50,
                        a: 1.0,
                    },
                    DeviceEventKind::Disconnected => D2D1_COLOR_F {
                        r: 0.98,
                        g: 0.42,
                        b: 0.42,
                        a: 1.0,
                    },
                };
                self.eq_bar_brush.SetColor(&dot_col);
                self.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: badge_r.right + 7.5,
                            y: y + row_h * 0.5,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &self.eq_bar_brush,
                );

                // Right-aligned single-line timestamp using crisp compact artist_format (no wrapping)
                let time_w = 96.0;
                let time_r = D2D_RECT_F {
                    left: row_r.right - time_w - 6.0,
                    top: y,
                    right: row_r.right - 6.0,
                    bottom: y + row_h,
                };
                let tw: Vec<u16> = ev.time_label.encode_utf16().collect();
                self.d2d_ctx.DrawText(
                    &tw,
                    &self.artist_format,
                    &time_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Middle text: Device Name · Status (duration or battery %)
                let status_txt = match ev.event {
                    DeviceEventKind::Connected => {
                        if let Some(b) = ev.battery {
                            format!("{} · {b}%", crate::i18n::t("Bağlandı", "In"))
                        } else {
                            String::from(crate::i18n::t("Bağlandı", "In"))
                        }
                    }
                    DeviceEventKind::Disconnected => {
                        if let Some(d) = ev.duration_secs {
                            format!(
                                "{} · {}",
                                crate::i18n::t("Çıktı", "Out"),
                                format_duration_short(d)
                            )
                        } else {
                            String::from(crate::i18n::t("Çıktı", "Out"))
                        }
                    }
                };
                let line = format!("{} · {}", ev.name, status_txt);
                let name_r = D2D_RECT_F {
                    left: badge_r.right + 14.0,
                    top: y,
                    right: time_r.left - 4.0,
                    bottom: y + row_h,
                };
                self.draw_left_text(&line, name_r, &self.text_brush);
            }
        }

        self.d2d_ctx.PopAxisAlignedClip();

        // Thin scrollbar thumb when list overflows
        if max_scroll > 0.5 {
            let thumb_h = ((list_h / total_h.max(1.0)) * list_h).clamp(16.0, list_h);
            let ratio = self.device_history_scroll / max_scroll;
            let thumb_y = list_top + 2.0 + ratio * (list_h - thumb_h - 4.0);
            let thumb_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rx + rw - 5.0,
                    top: thumb_y,
                    right: rx + rw - 2.0,
                    bottom: thumb_y + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&thumb_rr, &self.subtext_brush);
        }

        // Bottom bar: record count (left) + Export CSV + Clear (right)
        let count_lbl = if let Some((ref fb, _)) = self.settings_feedback {
            fb.clone()
        } else {
            format!(
                "{} {}",
                filtered.len(),
                crate::i18n::t("kayıt (kalıcı)", "events (saved)")
            )
        };
        self.draw_left_text(
            &count_lbl,
            D2D_RECT_F {
                left: rx + 2.0,
                top: foot_y,
                right: rx + rw - 166.0,
                bottom: foot_y + foot_h,
            },
            &self.subtext_brush,
        );

        let clear_w = 68.0;
        let exp_w = 90.0;
        let exp_r = D2D_RECT_F {
            left: rx + rw - clear_w - exp_w - 6.0,
            top: foot_y,
            right: rx + rw - clear_w - 6.0,
            bottom: foot_y + foot_h,
        };
        self.draw_settings_pill(
            exp_r,
            crate::i18n::t("Dışa Aktar", "Export CSV"),
            false,
            SettingsClick::ExportDeviceHistory,
        );
        let clear_r = D2D_RECT_F {
            left: rx + rw - clear_w,
            top: foot_y,
            right: rx + rw,
            bottom: foot_y + foot_h,
        };
        let clear_rr = D2D1_ROUNDED_RECT {
            rect: clear_r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.settings_action_rects
            .push((clear_r, SettingsClick::ClearDeviceHistory));
        self.d2d_ctx
            .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_r));
        self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
            r: 0.98,
            g: 0.36,
            b: 0.36,
            a: 0.92,
        });
        self.d2d_ctx
            .DrawRoundedRectangle(&clear_rr, &self.eq_bar_brush, 0.95, None);
        self.draw_glyph_colored(
            crate::i18n::t("Temizle", "Clear"),
            clear_r,
            &self.eq_bar_brush,
        );
    }

    unsafe fn draw_settings_diagnostics(
        &mut self,
        config: &AppConfig,
        rx: f32,
        ry_top: f32,
        rw: f32,
        rh: f32,
    ) {
        use crate::logger::{error_and_warn_counts, recent_entries, LogLevel};

        let (errs, warns) = error_and_warn_counts();

        // Top Filter Bar: [Tümü] [Hata (N)] [Uyarı (N)]   ...   [Debug HUD]
        let top_h = 21.0;
        let gap = 4.0;
        let mut fx = rx;
        let err_lbl = format!("{} ({})", crate::i18n::t("Hata", "Err"), errs);
        let warn_lbl = format!("{} ({})", crate::i18n::t("Uyarı", "Warn"), warns);
        let filters: [(u8, &str, f32); 3] = [
            (0, crate::i18n::t("Tümü", "All"), 48.0),
            (1, &err_lbl, 64.0),
            (2, &warn_lbl, 68.0),
        ];
        for (fid, lbl, bw) in filters {
            self.draw_settings_pill(
                D2D_RECT_F {
                    left: fx,
                    top: ry_top,
                    right: fx + bw,
                    bottom: ry_top + top_h,
                },
                lbl,
                self.diag_log_filter == fid,
                SettingsClick::SetLogFilter(fid),
            );
            fx += bw + gap;
        }

        let hud_w = 88.0;
        self.draw_settings_pill(
            D2D_RECT_F {
                left: rx + rw - hud_w,
                top: ry_top,
                right: rx + rw,
                bottom: ry_top + top_h,
            },
            "Debug HUD",
            config.debug_hud_enabled,
            SettingsClick::ToggleDebugHud,
        );

        let foot_h = 21.0;
        let foot_y = ry_top + rh - foot_h;
        let list_top = ry_top + top_h + 6.0;
        let list_bottom = foot_y - 6.0;
        let list_h = (list_bottom - list_top).max(40.0);

        let all_logs = recent_entries();
        let filtered: Vec<_> = all_logs
            .iter()
            .filter(|e| match self.diag_log_filter {
                1 => matches!(e.level, LogLevel::Error | LogLevel::Crash),
                2 => e.level == LogLevel::Warn,
                _ => true,
            })
            .collect();

        let row_h = 21.0;
        let row_gap = 2.5;
        let total_h = if filtered.is_empty() {
            0.0
        } else {
            filtered.len() as f32 * row_h + (filtered.len() - 1) as f32 * row_gap
        };
        let max_scroll = (total_h - list_h).max(0.0);
        self.diag_log_max_scroll = max_scroll;
        self.diag_log_scroll = self.diag_log_scroll.clamp(0.0, max_scroll);

        let clip_r = D2D_RECT_F {
            left: rx,
            top: list_top,
            right: rx + rw,
            bottom: list_bottom,
        };
        let list_bg_rr = D2D1_ROUNDED_RECT {
            rect: clip_r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.d2d_ctx
            .FillRoundedRectangle(&list_bg_rr, &self.btn_bg_brush);
        self.d2d_ctx
            .DrawRoundedRectangle(&list_bg_rr, &self.border_brush, 0.65, None);

        self.d2d_ctx
            .PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if filtered.is_empty() {
            let empty_msg = crate::i18n::t(
                "Temiz — bu filtrede hata veya uyarı kaydı yok ✓",
                "All clear — no errors or warnings in this filter ✓",
            );
            self.draw_glyph_colored(empty_msg, clip_r, &self.subtext_brush);
        } else {
            let inner_w = if max_scroll > 0.5 { rw - 14.0 } else { rw - 10.0 };
            for (idx, entry) in filtered.iter().enumerate() {
                let y = list_top + 4.0 + idx as f32 * (row_h + row_gap) - self.diag_log_scroll;
                if y + row_h < list_top || y > list_bottom {
                    continue;
                }
                let row_r = D2D_RECT_F {
                    left: rx + 5.0,
                    top: y,
                    right: rx + 5.0 + inner_w,
                    bottom: y + row_h,
                };
                let (lvl_col, bg_alpha) = match entry.level {
                    LogLevel::Crash => (
                        D2D1_COLOR_F { r: 1.0, g: 0.28, b: 0.34, a: 1.0 },
                        0.22,
                    ),
                    LogLevel::Error => (
                        D2D1_COLOR_F { r: 0.98, g: 0.42, b: 0.38, a: 1.0 },
                        0.18,
                    ),
                    LogLevel::Warn => (
                        D2D1_COLOR_F { r: 0.98, g: 0.74, b: 0.22, a: 1.0 },
                        0.15,
                    ),
                    LogLevel::Info => (
                        D2D1_COLOR_F { r: 0.62, g: 0.72, b: 0.84, a: 1.0 },
                        0.08,
                    ),
                };

                let badge_r = D2D_RECT_F {
                    left: row_r.left + 2.0,
                    top: y + 3.0,
                    right: row_r.left + 40.0,
                    bottom: y + row_h - 3.0,
                };
                let badge_rr = D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: 4.5,
                    radiusY: 4.5,
                };
                self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                    r: lvl_col.r,
                    g: lvl_col.g,
                    b: lvl_col.b,
                    a: bg_alpha,
                });
                self.d2d_ctx
                    .FillRoundedRectangle(&badge_rr, &self.eq_bar_brush);
                self.eq_bar_brush.SetColor(&lvl_col);
                self.draw_glyph_colored(entry.level.label(), badge_r, &self.eq_bar_brush);

                let time_w = 54.0;
                let time_r = D2D_RECT_F {
                    left: row_r.right - time_w - 2.0,
                    top: y,
                    right: row_r.right - 2.0,
                    bottom: y + row_h,
                };
                self.draw_glyph_colored(&entry.time, time_r, &self.subtext_brush);

                let line = format!("[{}] {}", entry.tag, entry.msg);
                let msg_r = D2D_RECT_F {
                    left: badge_r.right + 6.0,
                    top: y,
                    right: time_r.left - 4.0,
                    bottom: y + row_h,
                };
                self.draw_left_text(
                    &line,
                    msg_r,
                    if matches!(entry.level, LogLevel::Crash | LogLevel::Error) {
                        &self.eq_bar_brush
                    } else {
                        &self.text_brush
                    },
                );
            }
        }

        self.d2d_ctx.PopAxisAlignedClip();

        if max_scroll > 0.5 {
            let thumb_h = ((list_h / total_h.max(1.0)) * list_h).clamp(16.0, list_h);
            let ratio = self.diag_log_scroll / max_scroll;
            let thumb_y = list_top + 2.0 + ratio * (list_h - thumb_h - 4.0);
            let thumb_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rx + rw - 5.0,
                    top: thumb_y,
                    right: rx + rw - 2.0,
                    bottom: thumb_y + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&thumb_rr, &self.subtext_brush);
        }

        // Bottom Bug Reporter Bar: feedback/Hz (left) + [Raporu Kopyala] [GitHub Bildir] [Temizle]
        let status_lbl = if let Some((ref fb, _)) = self.settings_feedback {
            fb.clone()
        } else {
            format!(
                "v{} · {}Hz",
                env!("CARGO_PKG_VERSION"),
                self.active_refresh_hz.max(24)
            )
        };
        let clear_w = 58.0;
        let gh_w = 88.0;
        let copy_w = 82.0;
        self.draw_left_text(
            &status_lbl,
            D2D_RECT_F {
                left: rx + 2.0,
                top: foot_y,
                right: rx + rw - clear_w - gh_w - copy_w - 14.0,
                bottom: foot_y + foot_h,
            },
            &self.subtext_brush,
        );

        let copy_r = D2D_RECT_F {
            left: rx + rw - clear_w - gh_w - copy_w - 10.0,
            top: foot_y,
            right: rx + rw - clear_w - gh_w - 10.0,
            bottom: foot_y + foot_h,
        };
        self.draw_settings_pill(
            copy_r,
            crate::i18n::t("Kopyala", "Copy Log"),
            false,
            SettingsClick::CopyBugReport,
        );

        let gh_r = D2D_RECT_F {
            left: rx + rw - clear_w - gh_w - 5.0,
            top: foot_y,
            right: rx + rw - clear_w - 5.0,
            bottom: foot_y + foot_h,
        };
        self.draw_settings_pill(
            gh_r,
            crate::i18n::t("Bug Bildir", "Report Bug"),
            errs > 0,
            SettingsClick::OpenGitHubIssue,
        );

        let clear_r = D2D_RECT_F {
            left: rx + rw - clear_w,
            top: foot_y,
            right: rx + rw,
            bottom: foot_y + foot_h,
        };
        let clear_rr = D2D1_ROUNDED_RECT {
            rect: clear_r,
            radiusX: 10.0,
            radiusY: 10.0,
        };
        self.settings_action_rects
            .push((clear_r, SettingsClick::ClearLogs));
        self.d2d_ctx
            .FillRoundedRectangle(&clear_rr, self.brush_for_btn(clear_r));
        self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
            r: 0.98,
            g: 0.36,
            b: 0.36,
            a: 0.92,
        });
        self.d2d_ctx
            .DrawRoundedRectangle(&clear_rr, &self.eq_bar_brush, 0.95, None);
        self.draw_glyph_colored(
            crate::i18n::t("Temizle", "Clear"),
            clear_r,
            &self.eq_bar_brush,
        );
    }

    // ========================================================================
    // Performance & Thermal Control Tab (Fan / Power / Cooling Policy / Boost)
    // ========================================================================
    pub(super) unsafe fn draw_performance_page(
        &mut self,
        config: &AppConfig,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let snap = self.sysmon.snapshot();
        let pad = 14.0;
        let inner_w = (w - pad * 2.0).max(240.0);

        // --- Row 1: 3 Live Thermal / Fan / Power Telemetry Cards ---
        let r1_y = top + 7.0;
        let r1_h = 46.0;
        let cgap = 7.0;
        let cw = (inner_w - cgap * 2.0) / 3.0;

        let temp_col = match snap.gpu_temp_c {
            Some(t) if t >= 80 => D2D1_COLOR_F { r: 1.0, g: 0.34, b: 0.34, a: 1.0 },
            Some(t) if t >= 66 => D2D1_COLOR_F { r: 1.0, g: 0.72, b: 0.22, a: 1.0 },
            _ => D2D1_COLOR_F { r: 0.22, g: 0.88, b: 0.66, a: 1.0 },
        };

        let gpu_top_val = match (snap.gpu_temp_c, snap.gpu_fan_pct) {
            (Some(t), Some(f)) => format!("{t}°C · Fan %{f}"),
            (Some(t), None) => format!("{t}°C · GPU"),
            (None, _) => format!("CPU {:.0}%", snap.cpu_pct),
        };
        let gpu_sub_val = match (snap.gpu_power_w, snap.gpu_clock_mhz) {
            (Some(pw), Some(mhz)) => format!("{pw:.1} W · {mhz} MHz"),
            (Some(pw), None) => format!("{pw:.1} W"),
            (None, Some(mhz)) => format!("{mhz} MHz"),
            (None, None) => format!(
                "{}: {:.0}%",
                crate::i18n::t("RAM", "RAM"),
                snap.ram_pct
            ),
        };

        let mode_lbl = match snap.power_mode {
            PowerMode::Efficiency => crate::i18n::t("Sessiz / Eco", "Quiet / Eco"),
            PowerMode::Balanced => crate::i18n::t("Dengeli", "Balanced"),
            PowerMode::Performance => crate::i18n::t("Performans", "Performance"),
        };
        let cool_lbl = if snap.cooling_active {
            crate::i18n::t("Etkin Fan", "Active Fan")
        } else {
            crate::i18n::t("Pasif (Sessiz)", "Passive (Quiet)")
        };
        let cpu_cap_lbl = if snap.cpu_max_pct == 99 {
            String::from(crate::i18n::t("CPU %99 (Turbo ✕)", "CPU 99% (No Turbo)"))
        } else {
            format!("CPU {} %{}", crate::i18n::t("Tavan", "Cap"), snap.cpu_max_pct)
        };

        let cards: [(&str, String, String, D2D1_COLOR_F); 3] = [
            (
                crate::i18n::t("TERMAL & FAN", "THERMAL & FAN"),
                gpu_top_val,
                gpu_sub_val,
                temp_col,
            ),
            (
                crate::i18n::t("GÜÇ PROFİLİ", "POWER PROFILE"),
                String::from(mode_lbl),
                if snap.oem_power_locked {
                    String::from(crate::i18n::t("OEM Kilitli", "OEM Managed"))
                } else {
                    String::from(cool_lbl)
                },
                D2D1_COLOR_F { r: 0.34, g: 0.74, b: 1.0, a: 1.0 },
            ),
            (
                crate::i18n::t("İŞLEMCİ & BELLEK", "CPU & MEMORY"),
                cpu_cap_lbl,
                format!("CPU {:.0}% · RAM {:.0}%", snap.cpu_pct, snap.ram_pct),
                D2D1_COLOR_F { r: 0.74, g: 0.56, b: 1.0, a: 1.0 },
            ),
        ];

        for (ci, (hdr, main_val, sub_val, col)) in cards.iter().enumerate() {
            let cx = left + pad + ci as f32 * (cw + cgap);
            let cr = D2D_RECT_F {
                left: cx,
                top: r1_y,
                right: cx + cw,
                bottom: r1_y + r1_h,
            };
            let crr = D2D1_ROUNDED_RECT {
                rect: cr,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&crr, &self.btn_bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&crr, &self.border_brush, 0.7, None);
            self.draw_left_text(
                hdr,
                D2D_RECT_F {
                    left: cx + 8.0,
                    top: r1_y + 3.0,
                    right: cx + cw - 6.0,
                    bottom: r1_y + 15.0,
                },
                &self.subtext_brush,
            );
            self.eq_bar_brush.SetColor(col);
            self.draw_left_text(
                main_val,
                D2D_RECT_F {
                    left: cx + 8.0,
                    top: r1_y + 15.0,
                    right: cx + cw - 6.0,
                    bottom: r1_y + 31.0,
                },
                &self.eq_bar_brush,
            );
            self.draw_left_text(
                sub_val,
                D2D_RECT_F {
                    left: cx + 8.0,
                    top: r1_y + 30.0,
                    right: cx + cw - 6.0,
                    bottom: r1_y + r1_h - 2.0,
                },
                &self.subtext_brush,
            );
        }

        // Helper closure-like drawing for clickable performance pills
        let draw_perf_pill = |this: &mut Self, r: D2D_RECT_F, label: &str, active: bool, click: PerfClick| {
            this.perf_action_rects.push((r, click));
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            this.d2d_ctx.FillRoundedRectangle(
                &rr,
                if active {
                    &this.btn_hover_brush
                } else {
                    this.brush_for_btn(r)
                },
            );
            this.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if active {
                    &this.accent_brush
                } else {
                    &this.border_brush
                },
                if active { 1.15 } else { 0.7 },
                None,
            );
            this.draw_glyph_colored(
                label,
                r,
                if active {
                    &this.text_brush
                } else {
                    &this.subtext_brush
                },
            );
        };

        // --- Row 2: Power Mode Selector (Sessiz / Eco | Dengeli | Performans) ---
        let r2_y = r1_y + r1_h + 7.0;
        let row_h = 24.0;
        let lbl_w = 88.0;
        self.draw_left_text(
            crate::i18n::t("Güç Modu", "Power Mode"),
            D2D_RECT_F {
                left: left + pad + 2.0,
                top: r2_y,
                right: left + pad + lbl_w,
                bottom: r2_y + row_h,
            },
            &self.text_brush,
        );
        let p_avail = inner_w - lbl_w - 4.0;
        let pw3 = (p_avail - 10.0) / 3.0;
        for (pi, &(lbl, mode)) in [
            (crate::i18n::t("Sessiz / Eco", "Quiet / Eco"), PowerMode::Efficiency),
            (crate::i18n::t("Dengeli", "Balanced"), PowerMode::Balanced),
            (crate::i18n::t("Performans", "Performance"), PowerMode::Performance),
        ]
        .iter()
        .enumerate()
        {
            let px = left + pad + lbl_w + 4.0 + pi as f32 * (pw3 + 5.0);
            draw_perf_pill(
                self,
                D2D_RECT_F {
                    left: px,
                    top: r2_y + 1.0,
                    right: px + pw3,
                    bottom: r2_y + row_h - 1.0,
                },
                lbl,
                snap.power_mode == mode,
                PerfClick::SetPowerMode(mode),
            );
        }

        // --- Row 3: Cooling Policy (Fan Öncelikli | Pasif) ---
        let r3_y = r2_y + row_h + 5.0;
        self.draw_left_text(
            crate::i18n::t("Soğutma", "Cooling"),
            D2D_RECT_F {
                left: left + pad + 2.0,
                top: r3_y,
                right: left + pad + lbl_w,
                bottom: r3_y + row_h,
            },
            &self.text_brush,
        );
        let cw2 = (p_avail - 5.0) * 0.5;
        draw_perf_pill(
            self,
            D2D_RECT_F {
                left: left + pad + lbl_w + 4.0,
                top: r3_y + 1.0,
                right: left + pad + lbl_w + 4.0 + cw2,
                bottom: r3_y + row_h - 1.0,
            },
            crate::i18n::t("Etkin Fan (Hızlı Soğutma)", "Active Fan (Max Cooling)"),
            snap.cooling_active,
            PerfClick::SetCoolingPolicy(true),
        );
        draw_perf_pill(
            self,
            D2D_RECT_F {
                left: left + pad + lbl_w + 4.0 + cw2 + 5.0,
                top: r3_y + 1.0,
                right: left + pad + inner_w,
                bottom: r3_y + row_h - 1.0,
            },
            crate::i18n::t("Pasif (Sessiz Fan)", "Passive (Quiet Fan)"),
            !snap.cooling_active,
            PerfClick::SetCoolingPolicy(false),
        );

        // --- Row 4: CPU Max Cap (%60 | %80 | %99 Turbo Kapat | %100) ---
        let r4_y = r3_y + row_h + 5.0;
        self.draw_left_text(
            crate::i18n::t("CPU Tavan", "CPU Cap"),
            D2D_RECT_F {
                left: left + pad + 2.0,
                top: r4_y,
                right: left + pad + lbl_w,
                bottom: r4_y + row_h,
            },
            &self.text_brush,
        );
        let caps: [(&str, u8, f32); 4] = [
            ("%60", 60, 0.18),
            ("%80", 80, 0.18),
            (crate::i18n::t("%99 · Turbo ✕", "99% · No Turbo"), 99, 0.42),
            ("%100", 100, 0.22),
        ];
        let mut cx = left + pad + lbl_w + 4.0;
        let cap_gap = 4.0;
        let cap_total = p_avail - cap_gap * 3.0;
        for (lbl, pct, frac) in caps {
            let bw = cap_total * frac;
            draw_perf_pill(
                self,
                D2D_RECT_F {
                    left: cx,
                    top: r4_y + 1.0,
                    right: cx + bw,
                    bottom: r4_y + row_h - 1.0,
                },
                lbl,
                snap.cpu_max_pct == pct,
                PerfClick::SetCpuMaxPct(pct),
            );
            cx += bw + cap_gap;
        }

        // --- Row 5 (Footer): Feedback + [Pilde Oto Eco] + [Oyun Boost] + [OEM Hub] ---
        let foot_h = 22.0;
        let foot_y = top + h - foot_h - 5.0;
        let has_oem = snap.oem_hub.is_some();
        let oem_w = if has_oem { 86.0 } else { 0.0 };
        let boost_w = 96.0;
        let eco_w = 98.0;
        let right_block = eco_w + boost_w + oem_w + if has_oem { 10.0 } else { 5.0 };

        if let Some((ref msg, _)) = snap.clean_feedback {
            self.draw_left_text(
                msg,
                D2D_RECT_F {
                    left: left + pad + 2.0,
                    top: foot_y,
                    right: left + pad + inner_w - right_block - 6.0,
                    bottom: foot_y + foot_h,
                },
                &self.accent_brush,
            );
        } else {
            let idle_lbl = if inner_w < 490.0 {
                crate::i18n::t("Sürücüsüz Termal", "Driverless Thermal")
            } else {
                crate::i18n::t("Güvenli · Sürücüsüz Termal Kontrol", "Safe · Driverless Thermal Control")
            };
            self.draw_left_text(
                idle_lbl,
                D2D_RECT_F {
                    left: left + pad + 2.0,
                    top: foot_y,
                    right: left + pad + inner_w - right_block - 6.0,
                    bottom: foot_y + foot_h,
                },
                &self.tertiary_brush,
            );
        }

        let mut bx = left + pad + inner_w - right_block;
        draw_perf_pill(
            self,
            D2D_RECT_F {
                left: bx,
                top: foot_y,
                right: bx + eco_w,
                bottom: foot_y + foot_h,
            },
            crate::i18n::t("Pilde Oto Eco", "Auto Bat Eco"),
            config.auto_eco_on_battery,
            PerfClick::ToggleAutoEcoBattery,
        );
        bx += eco_w + 5.0;

        draw_perf_pill(
            self,
            D2D_RECT_F {
                left: bx,
                top: foot_y,
                right: bx + boost_w,
                bottom: foot_y + foot_h,
            },
            crate::i18n::t("⚡ Oyun Boost", "⚡ Game Boost"),
            false,
            PerfClick::RunGameBoost,
        );
        bx += boost_w + 5.0;

        if let Some(ref oem) = snap.oem_hub {
            let short_oem = match oem.brand {
                crate::sysmon::OemBrand::Omen => "OMEN Hub",
                crate::sysmon::OemBrand::ArmouryCrate => "Armoury",
                crate::sysmon::OemBrand::LenovoVantage => "Vantage",
                crate::sysmon::OemBrand::MsiCenter => "MSI Center",
                crate::sysmon::OemBrand::NitroSense => "NitroSense",
                crate::sysmon::OemBrand::PredatorSense => "Predator",
                crate::sysmon::OemBrand::Alienware => "Alienware",
                _ => "OEM Hub",
            };
            draw_perf_pill(
                self,
                D2D_RECT_F {
                    left: bx,
                    top: foot_y,
                    right: bx + oem_w,
                    bottom: foot_y + foot_h,
                },
                short_oem,
                false,
                PerfClick::OpenOemHub,
            );
        }
    }

    pub(super) unsafe fn draw_lyrics_pane(
        &mut self,
        s0: &crate::media::SessionInfo,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        anim_style: u8,
        anim_speed_pct: u16,
        now: Instant,
    ) {
        let pad_x = 18.0;
        let inner_l = left + pad_x;
        let inner_r = left + w - pad_x;
        let header_h = 20.0;
        // Top-right sync offset controls: [ − ] [ 0.0s ] [ + ] (20 px tall visual, 28 px hit target)
        let off_btn_w = 22.0;
        let off_val_w = 40.0;
        let off_gap = 3.0;
        let off_total = off_btn_w * 2.0 + off_val_w + off_gap * 2.0;
        let off_y = top + 5.0;
        let off_h = 20.0;
        let off_x0 = inner_r - off_total;
        let r_minus = D2D_RECT_F { left: off_x0, top: off_y, right: off_x0 + off_btn_w, bottom: off_y + off_h };
        let r_val = D2D_RECT_F { left: r_minus.right + off_gap, top: off_y, right: r_minus.right + off_gap + off_val_w, bottom: off_y + off_h };
        let r_plus = D2D_RECT_F { left: r_val.right + off_gap, top: off_y, right: r_val.right + off_gap + off_btn_w, bottom: off_y + off_h };
        self.lyrics_offset_rects = [r_minus, r_val, r_plus];

        let header_r = D2D_RECT_F {
            left: inner_l,
            top: top + 6.0,
            right: (off_x0 - 8.0).max(inner_l + 60.0),
            bottom: top + 6.0 + header_h,
        };

        let _ = self.artist_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = self.title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);

        let hdr = if s0.artist.trim().is_empty() {
            format!("♪  {}", s0.title)
        } else {
            format!("♪  {}  ·  {}", s0.title, s0.artist)
        };
        let hdr_w: Vec<u16> = hdr.encode_utf16().collect();
        self.d2d_ctx.DrawText(
            &hdr_w,
            &self.artist_format,
            &header_r,
            &self.subtext_brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let off_secs = self.lyrics_offset_ms as f32 / 1000.0;
        let off_label = if self.lyrics_offset_ms > 0 {
            format!("+{off_secs:.1}s")
        } else {
            format!("{off_secs:.1}s")
        };
        for (idx_b, (br, lbl)) in [
            (r_minus, "−"),
            (r_val, off_label.as_str()),
            (r_plus, "+"),
        ]
        .iter()
        .enumerate()
        {
            let brr = D2D1_ROUNDED_RECT {
                rect: *br,
                radiusX: off_h * 0.5,
                radiusY: off_h * 0.5,
            };
            let is_nonzero = idx_b == 1 && self.lyrics_offset_ms != 0;
            self.d2d_ctx.FillRoundedRectangle(&brr, self.brush_for_btn(*br));
            self.d2d_ctx.DrawRoundedRectangle(
                &brr,
                if is_nonzero { &self.accent_brush } else { &self.border_brush },
                if is_nonzero { 0.9 } else { 0.5 },
                None,
            );
            let lw: Vec<u16> = lbl.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &lw,
                &self.artist_format,
                br,
                if is_nonzero { &self.text_brush } else { &self.subtext_brush },
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        let body_top = header_r.bottom + 4.0;
        let body_h = (top + h - 6.0 - body_top).max(40.0);
        let center_r = D2D_RECT_F {
            left: inner_l,
            top: body_top,
            right: inner_r,
            bottom: body_top + body_h,
        };

        match &self.lyrics_data {
            crate::lyrics::LyricsData::Loading => {
                let msg: Vec<u16> = crate::i18n::t("Sözler yükleniyor...", "Loading lyrics...")
                    .encode_utf16()
                    .collect();
                self.d2d_ctx.DrawText(
                    &msg,
                    &self.artist_format,
                    &center_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            crate::lyrics::LyricsData::Idle | crate::lyrics::LyricsData::NotFound => {
                let msg: Vec<u16> = crate::i18n::t(
                    "Bu şarkı için söz bulunamadı",
                    "No lyrics found for this track",
                )
                .encode_utf16()
                .collect();
                self.d2d_ctx.DrawText(
                    &msg,
                    &self.artist_format,
                    &center_r,
                    &self.subtext_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            crate::lyrics::LyricsData::Synced(lines) => {
                if lines.is_empty() {
                    let msg: Vec<u16> = crate::i18n::t(
                        "Bu şarkı için söz bulunamadı",
                        "No lyrics found for this track",
                    )
                    .encode_utf16()
                    .collect();
                    self.d2d_ctx.DrawText(
                        &msg,
                        &self.artist_format,
                        &center_r,
                        &self.subtext_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else {
                    let pos_ms = (s0.current_position_ticks() / 10_000 + self.lyrics_offset_ms)
                        .max(0) as u64;
                    let active = crate::lyrics::active_line_index(lines, pos_ms).unwrap_or(0);
                    let end_ms = lines
                        .get(active + 1)
                        .map(|n| n.time_ms)
                        .unwrap_or_else(|| {
                            ((s0.end_ticks.max(0) / 10_000) as u64)
                                .max(lines[active].time_ms + 3000)
                        });
                    let span = end_ms.saturating_sub(lines[active].time_ms).max(400) as f32;
                    let karaoke_fill =
                        (pos_ms.saturating_sub(lines[active].time_ms) as f32 / span).clamp(0.0, 1.0);
                    self.lyrics_karaoke_active = anim_style == 5;
                    if self.lyrics_active_idx != Some(active) {
                        self.lyrics_active_idx = Some(active);
                        self.lyrics_anim_since = now;
                    }
                    let anim_dur = Self::lyrics_anim_duration(anim_style, anim_speed_pct);
                    let active_prog = (now.duration_since(self.lyrics_anim_since).as_secs_f32()
                        / anim_dur)
                        .clamp(0.0, 1.0);
                    let row_h = (body_h / 5.0).clamp(16.0, 26.0);
                    let total_h = row_h * 5.0;
                    let start_y = body_top + (body_h - total_h) * 0.5;
                    for slot in 0..5usize {
                        let offset = slot as isize - 2;
                        let idx_i = active as isize + offset;
                        if idx_i < 0 || idx_i >= lines.len() as isize {
                            continue;
                        }
                        let idx = idx_i as usize;
                        let line = &lines[idx];
                        let ry = start_y + slot as f32 * row_h;
                        let rr_rect = D2D_RECT_F {
                            left: inner_l,
                            top: ry,
                            right: inner_r,
                            bottom: ry + row_h,
                        };
                        let is_active = offset == 0;
                        let hovered = self
                            .cursor_logical
                            .is_some_and(|(cx, cy)| point_in_rect(cx, cy, rr_rect));
                        if is_active || hovered {
                            let bg_rr = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: rr_rect.left - 4.0,
                                    top: rr_rect.top + 1.0,
                                    right: rr_rect.right + 4.0,
                                    bottom: rr_rect.bottom - 1.0,
                                },
                                radiusX: 8.0,
                                radiusY: 8.0,
                            };
                            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: if is_active { 0.10 } else { 0.06 },
                            });
                            self.d2d_ctx.FillRoundedRectangle(&bg_rr, &self.eq_bar_brush);
                        }
                        if is_active {
                            let exact_w = self
                                .measure_text_width(&line.text, &self.title_format)
                                .min(rr_rect.right - rr_rect.left);
                            self.d2d_ctx
                                .PushAxisAlignedClip(&rr_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                            self.draw_animated_text_line(
                                &line.text,
                                None,
                                rr_rect,
                                &self.title_format,
                                active_prog,
                                karaoke_fill,
                                anim_style,
                                exact_w,
                            );
                            self.d2d_ctx.PopAxisAlignedClip();
                        } else {
                            let tw: Vec<u16> = line.text.encode_utf16().collect();
                            let alpha = if offset.abs() == 1 { 0.72 } else { 0.42 };
                            self.eq_bar_brush.SetColor(&D2D1_COLOR_F {
                                r: 0.88,
                                g: 0.90,
                                b: 0.95,
                                a: alpha,
                            });
                            self.d2d_ctx.DrawText(
                                &tw,
                                &self.artist_format,
                                &rr_rect,
                                &self.eq_bar_brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        self.lyric_line_rects.push((rr_rect, line.time_ms));
                    }
                }
            }
            crate::lyrics::LyricsData::Plain(rows) => {
                let row_h = (body_h / 5.0).clamp(16.0, 26.0);
                let visible: Vec<&String> = rows.iter().filter(|l| !l.trim().is_empty()).take(5).collect();
                if visible.is_empty() {
                    let msg: Vec<u16> = crate::i18n::t(
                        "Bu şarkı için söz bulunamadı",
                        "No lyrics found for this track",
                    )
                    .encode_utf16()
                    .collect();
                    self.d2d_ctx.DrawText(
                        &msg,
                        &self.artist_format,
                        &center_r,
                        &self.subtext_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else {
                    let total_h = row_h * visible.len() as f32;
                    let start_y = body_top + (body_h - total_h) * 0.5;
                    for (i, line) in visible.iter().enumerate() {
                        let rr_rect = D2D_RECT_F {
                            left: inner_l,
                            top: start_y + i as f32 * row_h,
                            right: inner_r,
                            bottom: start_y + (i + 1) as f32 * row_h,
                        };
                        let tw: Vec<u16> = line.encode_utf16().collect();
                        self.d2d_ctx.DrawText(
                            &tw,
                            &self.artist_format,
                            &rr_rect,
                            if i == 0 { &self.text_brush } else { &self.subtext_brush },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
        }

        let _ = self.artist_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = self.title_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
    }
}
