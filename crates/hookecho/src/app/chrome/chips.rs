//! Transient chrome over the map: toasts, warning banners, info and error chips.

use super::*;

impl HookEchoApp {
    pub(crate) fn show_broadcast_overlay(&self, ctx: &egui::Context) {
        if !self.obs_mode {
            return;
        }
        let margin = self.settings.broadcast_safe_margin as f32;
        if self.settings.broadcast_clock_source
            || !self.settings.broadcast_branding.trim().is_empty()
        {
            let view = &self.views[self.active];
            let site = view.site.as_deref().unwrap_or("No radar");
            let product = view
                .custom_product
                .as_deref()
                .unwrap_or_else(|| view.moment.short_name());
            let valid = view
                .presented_time()
                .map(|time| time.format("%H:%MZ").to_string())
                .unwrap_or_else(|| "waiting".into());
            egui::Area::new("broadcast_source".into())
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(margin, margin))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(egui::Color32::from_black_alpha(180))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            if self.settings.broadcast_clock_source {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{site} · {product} · valid {valid} · {}",
                                        chrono::Utc::now().format("%H:%M:%SZ")
                                    ))
                                    .color(egui::Color32::WHITE),
                                );
                            }
                            if !self.settings.broadcast_branding.trim().is_empty() {
                                ui.weak(self.settings.broadcast_branding.trim());
                            }
                        });
                });
            if self.settings.broadcast_clock_source {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        if self.settings.broadcast_warning_crawl {
            let crawl: String = self
                .active_alert_features()
                .iter()
                .filter(|feature| feature.kind == wxdata::overlay::FeatureKind::Warning)
                .map(|feature| feature.title.as_str())
                .take(6)
                .collect::<Vec<_>>()
                .join("  •  ")
                .chars()
                .take(240)
                .collect();
            if !crawl.is_empty() {
                egui::Area::new("broadcast_warning_crawl".into())
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -margin))
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(145, 20, 20))
                            .inner_margin(egui::Margin::symmetric(14, 7))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(crawl)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                );
                            });
                    });
            }
        }
    }

    /// Persistent, session-only notice while the automatic performance guard is active.
    pub(crate) fn quality_chip(&self, ctx: &egui::Context) {
        if !crate::ui::motion::degraded() {
            return;
        }
        egui::Area::new(egui::Id::new("quality_chip"))
            .constrain_to(self.chrome_rect)
            .anchor(
                egui::Align2::RIGHT_BOTTOM,
                egui::vec2(
                    -14.0,
                    if super::overlay::compact(ctx) {
                        -174.0
                    } else {
                        crate::ui::style::LANE_BOTTOM_CHIP
                    },
                ),
            )
            .interactable(false)
            .show(ctx, |ui| {
                crate::ui::style::glass(ui, 236)
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgb(235, 180, 70),
                    ))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Visual quality reduced")
                                .size(crate::ui::style::FONT_SM)
                                .color(egui::Color32::from_rgb(245, 205, 105)),
                        );
                    });
            });
    }

    /// Show a warning banner, or refresh the matching one already on screen — a repeated event
    /// bumps its clock instead of stacking a duplicate card over the radar.
    pub(crate) fn banner(&mut self, event: String, area: String) {
        // ponytail: linear scan; the lane holds a handful of cards at most.
        if let Some(b) = self
            .warning_banners
            .iter_mut()
            .find(|(e, _, _)| *e == event)
        {
            b.1 = area;
            b.2 = Instant::now();
        } else {
            self.warning_banners.push((event, area, Instant::now()));
        }
    }

    /// Say something happened. Operation results used to reach the user only through the log.
    pub(crate) fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            at: Instant::now(),
        });
    }

    /// Say something once, ever. A hint is for the thing that is discoverable only if somebody
    /// tells you it is there — the ⓘ links, the fact that panes are independent — and it earns
    /// exactly one appearance per install.
    pub(crate) fn hint(&mut self, id: &str, text: &str) {
        if self.settings.hints_seen.iter().any(|s| s == id) {
            return;
        }
        self.settings.hints_seen.push(id.to_string());
        self.request_settings_save();
        self.toast(ToastKind::Info, text);
    }

    /// Toast stack, below the right-hand control column. Expires after ~4 s, fading out over the
    /// last second; click to dismiss.
    /// ponytail: clock-based fade, no per-toast animation ids.
    pub(crate) fn show_toasts(&mut self, ctx: &egui::Context) {
        const LIFE: f32 = 4.0;
        self.toasts.retain(|t| t.at.elapsed().as_secs_f32() < LIFE);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let accent = crate::theme::accent(self.settings.theme);
        let mut dismiss = None;
        // On short landscape screens even a single dismissible message
        // could intercept taps on the rightmost toolbar buttons.
        let mut bounds = self.chrome_rect;
        if let Some(bottom) = crate::ui::drawer::footer_limit(ctx) {
            bounds.max.y = bottom.clamp(bounds.top(), bounds.bottom());
        }
        egui::Area::new(egui::Id::new("toasts"))
            .constrain_to(bounds)
            .anchor(
                egui::Align2::RIGHT_TOP,
                egui::vec2(
                    crate::ui::style::LANE_RIGHT_BADGE_X,
                    crate::ui::style::lane_right_badge_y(6),
                ),
            )
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    let left = LIFE - t.at.elapsed().as_secs_f32();
                    let alpha = left.min(1.0).clamp(0.0, 1.0);
                    let stripe = match t.kind {
                        ToastKind::Info => accent,
                        ToastKind::Success => crate::ui::style::ZETA_GREEN,
                        ToastKind::Error => egui::Color32::from_rgb(220, 90, 90),
                    };
                    let resp = crate::ui::style::glass(ui, (220.0 * alpha) as u8)
                        .stroke(egui::Stroke::new(1.0, stripe.gamma_multiply(alpha)))
                        .show(ui, |ui| {
                            ui.set_max_width(320.0);
                            ui.label(
                                egui::RichText::new(&t.text)
                                    .size(crate::ui::style::FONT_BASE)
                                    .color(egui::Color32::from_gray(235).gamma_multiply(alpha)),
                            );
                        })
                        .response;
                    if resp.interact(egui::Sense::click()).clicked() {
                        dismiss = Some(i);
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
    }

    /// Keep a verified local warning a single tap from its bulletin, after its cue is read.
    pub(crate) fn show_local_warning(&mut self, ctx: &egui::Context) {
        use crate::ui::a11y::Named as _;

        let now = Utc::now();
        let markers = &self.settings.markers;
        if self.local_warnings.markers != local_alerts::marker_key(markers) {
            self.local_warnings.update(&self.alert_features, markers, now, false);
        }
        let priority = (!self.obs_mode && !self.embed && !markers.is_empty() && self.warnings_seeded)
            .then(|| self.local_warnings.priority(&self.alert_features, markers, now)).flatten();
        #[cfg(target_arch = "wasm32")]
        {
            let cue = priority.as_ref().and_then(|local| local.cue
                .map(|cue| format!("{} for {}. {cue}.", local.alert.event, local.place.name)));
            local_alerts::update_browser_cue(cue.as_deref(),
                priority.as_ref().filter(|local| local.cue.is_some()).map(|local| local.alert.event.as_str()));
        }

        let Some(local) = priority else { return };
        if self.map_margin_open() {
            return;
        }
        let Some(expires) = local.alert.expires else { return };
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if let Ok(delay) = (expires - now).to_std() {
            ctx.request_repaint_after(delay);
        }
        if let Some(age) = health.last_success.filter(|age| *age <= health.freshness_window) {
            ctx.request_repaint_after(health.freshness_window.saturating_sub(age) + std::time::Duration::from_secs(1));
        }
        let until = crate::timefmt::fmt_clock(expires, self.active_tz(), false);
        let label = format!("{} · {}", local.place.name, local.alert.event);
        let detail = format!("Live · {} · Until {until}", local.alert.area);
        let notice = ui::alert_panel::feed_notice(health.last_success, health.freshness_window,
            health.error.is_some(), true);
        let mut opened = false;
        let accent = crate::theme::accent(self.settings.theme);
        let compact = super::overlay::compact(ctx);
        let response = egui::Area::new(egui::Id::new("local_warning_strip"))
            .order(egui::Order::Foreground)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, if compact { 76.0 } else { 84.0 }))
            .show(ctx, |ui| {
                ui.set_max_width((self.chrome_rect.width() - 28.0).clamp(100.0, 480.0));
                crate::ui::style::glass(ui, 255)
                    .stroke(egui::Stroke::new(if local.cue.is_some() { 2.0 } else { 1.0 }, accent))
                    .show(ui, |ui| {
                        let text = format!("{label}  ›
{detail}");
                        opened = ui.add(egui::Button::new(egui::RichText::new(text).strong()).wrap()
                            .frame(false).min_size(egui::vec2(0.0, if compact { 44.0 } else { 30.0 })))
                            .named(&format!("{label}. {detail}. Open bulletin"))
                            .clicked();
                        if let Some(cue) = local.cue { ui.weak(cue); }
                        if let Some(notice) = &notice { ui.weak(notice); }
                    });
            }).response.rect;
        if compact { self.mobile_occlusion.push(response); }
        if opened {
            if let Some(card) = self.alert_features.iter()
                .find(|feature| feature.alert.as_ref().is_some_and(|alert| alert.id == local.alert.id))
                .and_then(ui::warning_window::WarnCard::from_feature)
            {
                self.acknowledge_local_warning(&card.info.event_key());
                self.open_warning_card(card, true);
                ctx.request_repaint();
            }
        }
    }

    /// Draw new-warning banners at top-center (auto-expire ~45s; click to dismiss all).
    pub(crate) fn show_warning_banners(&mut self, ctx: &egui::Context) {
        self.warning_banners
            .retain(|(_, _, at)| at.elapsed().as_secs() < 45);
        if self.warning_banners.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("warning_banners"))
            .constrain_to(self.chrome_rect)
            // Read-only banner that self-expires in 45 s. Interactable layers occlude the map's
            // pinch test (`layer_id_at`), and a banner across the top of a phone screen is exactly
            // where a two-finger gesture lands, so it must not take input.
            .interactable(false)
            .anchor(
                egui::Align2::CENTER_TOP,
                egui::vec2(0.0, crate::ui::style::LANE_TOP_BANNER),
            )
            .show(ctx, |ui| {
                for (event, area, at) in &self.warning_banners {
                    // Fade out over the last two seconds instead of vanishing mid-read.
                    let a = ((45.0 - at.elapsed().as_secs_f32()) / 2.0).clamp(0.0, 1.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(150, 20, 20).gamma_multiply(a))
                        .stroke(egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgb(255, 120, 120).gamma_multiply(a),
                        ))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(egui_phosphor::regular::WARNING)
                                        .size(16.0)
                                        .color(egui::Color32::WHITE.gamma_multiply(a)),
                                );
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("New {event}"))
                                            .strong()
                                            .color(egui::Color32::WHITE.gamma_multiply(a)),
                                    );
                                    if !area.is_empty() {
                                        ui.label(egui::RichText::new(area).small().color(
                                            egui::Color32::from_gray(230).gamma_multiply(a),
                                        ));
                                    }
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
            });
        // Fast enough for the fade-out; the banner is only up for 45 s.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    pub(crate) fn info_chip(&mut self, ctx: &egui::Context) {
        use crate::ui::style;
        use egui_phosphor::regular as ph;
        // Icon, tool name, and what to do with it — an armed tool should look armed, not leave a
        // sentence of instructions as the only sign anything changed.
        let (glyph, name, hint) = match self.tool {
            MapTool::BoxZoom => (ph::MAGNIFYING_GLASS_PLUS, "Zoom to area", "drag from one corner to the opposite corner"),
            MapTool::Measure => (ph::RULER, "Measure", "click two points"),
            MapTool::StormTrack => (ph::PATH, "Storm track", "click storm center, then projected endpoint"),
            MapTool::RegionStats => (ph::SELECTION, "Area statistics", "click two corners"),
            MapTool::Marker => (ph::MAP_PIN, "Drop marker", "click the map"),
            MapTool::CrossSection => (ph::CHART_LINE, "Cross-section", "click two points"),
            MapTool::Sounding => (ph::THERMOMETER_SIMPLE, "Sounding", "click a point"),
            MapTool::Forecast => (ph::CLOUD_SUN, "Forecast", "click a point"),
            MapTool::Chase => (ph::CROSSHAIR, "Chase", "click your location"),
            MapTool::Route => (ph::PATH, "Route", "click start, waypoints, destination"),
            MapTool::Climatology => (ph::TORNADO, "Climatology", "click a point"),
            MapTool::Draw => (ph::PENCIL_SIMPLE, "Draw", "drag to draw or erase"),
            MapTool::AlertZone => (
                ph::POLYGON,
                "Watch zone",
                "click each corner · double-click to close",
            ),
            MapTool::Interrogate => ("", "", ""),
        };
        // Nothing armed, nothing to say. The chip used to be a permanent readout of the cursor's
        // lat/lon and the zoom level — numbers nobody was reading, in the corner where the map is.
        if hint.is_empty() {
            return;
        }
        let accent = crate::theme::accent(self.settings.theme);
        // An armed tool changes what a click means, so the cursor says so over the whole map.
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let compact = super::overlay::compact(ctx);
        if compact && (self.panel_open || self.drawer.is_open() || self.forecast_open
            || ctx.memory(|m| m.top_modal_layer().is_some())) {
            return;
        }
        let area_rect = tool_control_area(ctx, self.chrome_rect, compact, |ui, content_width, controls_height| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(glyph).size(15.0).color(accent));
                        ui.label(
                            egui::RichText::new(name)
                                .size(style::FONT_BASE)
                                .color(accent)
                                .strong(),
                        );
                        if ui.add(egui::Button::new("Done").min_size(egui::vec2(44.0, 44.0)))
                            .on_hover_text("Return to the map; keep existing drawings and measurements")
                            .clicked()
                        {
                            self.tool = MapTool::Interrogate;
                        }
                        let hint = if compact { hint.replace("click", "tap") } else { hint.to_owned() };
                        ui.label(egui::RichText::new(hint).size(style::FONT_SM).weak());
                        if !compact {
                            ui.label(egui::RichText::new("· Esc exits").size(style::FONT_SM).weak());
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("tool_controls")
                        .max_height(controls_height)
                        .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if self.tool != MapTool::Draw {
                            return;
                        }
                        ui.separator();
                        if ui.selectable_label(!self.draw_eraser, "Pencil").clicked() {
                            self.draw_eraser = false;
                        }
                        if ui.selectable_label(self.draw_eraser, "Eraser").on_hover_text("Drag across a drawing to erase the touched portion").clicked() {
                            self.draw_eraser = true;
                        }
                        ui.add_enabled_ui(!self.draw_eraser, |ui| {
                            ui.menu_button("Pen", |ui| {
                                ui.set_max_width(content_width);
                                ui.horizontal_wrapped(|ui| {
                                    for c in DRAW_COLORS {
                                        let sel = self.draw_color == c;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::Vec2::splat(if compact { 44.0 } else { 24.0 }), egui::Sense::click(),
                                        );
                                        let p = ui.painter_at(rect);
                                        p.circle_filled(rect.center(), 8.0, c);
                                        if sel {
                                            p.circle_stroke(rect.center(), 10.0, egui::Stroke::new(1.5, egui::Color32::WHITE));
                                        }
                                        if resp.clicked() { self.draw_color = c; }
                                    }
                                });
                                ui.label("Custom color");
                                ui.color_edit_button_srgba(&mut self.draw_color);
                                ui.add(egui::Slider::new(&mut self.draw_width, 1.0..=12.0).text("Size").suffix(" px"));
                            });
                        });
                        ui.separator();
                        if ui
                            .add_enabled(!self.draw_undo.is_empty(), egui::Button::new("Undo"))
                            .clicked()
                        {
                            if let Some(previous) = self.draw_undo.pop() {
                                self.draw_redo.push(std::mem::replace(&mut self.strokes, previous));
                            }
                        }
                        if ui
                            .add_enabled(!self.draw_redo.is_empty(), egui::Button::new("Redo"))
                            .clicked()
                        {
                            if let Some(next) = self.draw_redo.pop() {
                                self.draw_undo.push(std::mem::replace(&mut self.strokes, next));
                            }
                        }
                        if ui
                            .add_enabled(!self.strokes.is_empty(), egui::Button::new("Clear"))
                            .clicked()
                        {
                            self.draw_undo.push(self.strokes.clone());
                            if self.draw_undo.len() > 16 { self.draw_undo.remove(0); }
                            self.draw_redo.clear();
                            self.strokes.clear();
                        }
                        if ui
                            .add_enabled(
                                self.strokes.iter().any(|stroke| stroke.points.len() >= 2),
                                egui::Button::new("Export"),
                            )
                            .on_hover_text("Export annotations as GeoJSON")
                            .clicked()
                        {
                            self.export_annotations();
                        }
                    });
                    if self.tool == MapTool::StormTrack {
                        manual_track_controls(ui, &mut self.manual_storm_track, compact);
                    }
                    });
            });
        self.mobile_occlusion.push(area_rect);
    }

    /// Top-center chip when a newer release exists: says so, links to the download, dismisses.
    ///
    /// The session's one update check already toasted this, and a toast is four seconds long —
    /// which is how a stale build stays stale. This persists for the session instead. There is no
    /// self-update: the chip's whole job is to send you to the release page.
    ///
    /// ponytail: dismissal is session-only, not a settings field. Re-appearing once per launch is
    /// the point; a "don't tell me about 0.13" preference is a preference nobody asked for.
    pub(crate) fn update_chip(&mut self, ctx: &egui::Context) {
        let crate::ui::about_window::UpdateState::Newer(tag) = self.update_state.clone() else {
            return;
        };
        // A weather warning owns the top lane while it is up. This can wait.
        if self.update_chip_hidden || !self.warning_banners.is_empty() {
            return;
        }
        let accent = crate::theme::accent(self.settings.theme);
        let mut hide = false;
        egui::Area::new(egui::Id::new("update_chip"))
            .constrain_to(self.chrome_rect)
            .anchor(
                egui::Align2::CENTER_TOP,
                egui::vec2(0.0, crate::ui::style::LANE_TOP_BANNER),
            )
            .show(ctx, |ui| {
                crate::ui::style::glass(ui, 236)
                    .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.8)))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{} is available", crate::ui::about_window::release_label(&tag)))
                                    .size(crate::ui::style::FONT_BASE)
                                    .color(accent),
                            );
                            ui.hyperlink_to(
                                egui::RichText::new("Download").size(crate::ui::style::FONT_BASE),
                                format!("{}/releases/tag/{tag}", crate::ui::about_window::REPO),
                            );
                            if ui
                                .small_button(egui_phosphor::regular::X)
                                .on_hover_text("Dismiss until next launch")
                                .clicked()
                            {
                                hide = true;
                            }
                        });
                    });
            });
        self.update_chip_hidden |= hide;
    }

}

fn manual_track_controls(ui: &mut egui::Ui, track: &mut ManualStormTrack, compact: bool) {
    ui.separator();
    ui.label("User-defined motion · click twice to place or replace the track");
    ui.horizontal_wrapped(|ui| {
        ui.label("Direction");
        ui.add(egui::DragValue::new(&mut track.bearing_deg).range(0.0..=359.0).suffix("°"));
        if compact { ui.end_row(); }
        ui.label("Horizon");
        ui.add(egui::Slider::new(&mut track.horizon_min, 15..=120).step_by(15.0).suffix(" min"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Speed");
        let (factor, suffix) = match track.speed_unit {
            1 => (1.150_779, " mph"),
            2 => (1.852, " km/h"),
            _ => (1.0, " kt"),
        };
        let mut speed = track.speed_kt * factor;
        if ui.add(egui::DragValue::new(&mut speed).range(0.0..=150.0 * factor).suffix(suffix)).changed() {
            track.speed_kt = speed / factor;
        }
        egui::ComboBox::from_id_salt("storm_track_speed_unit")
            .selected_text(match track.speed_unit { 1 => "mph", 2 => "km/h", _ => "kt" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut track.speed_unit, 0, "kt");
                ui.selectable_value(&mut track.speed_unit, 1, "mph");
                ui.selectable_value(&mut track.speed_unit, 2, "km/h");
            });
        if compact { ui.end_row(); }
        ui.label("Cone ±");
        ui.add(egui::DragValue::new(&mut track.cone_half_angle_deg).range(0.0..=45.0).suffix("°"));
        if ui.button("Clear").clicked() { track.origin = None; track.endpoint_set = false; }
    });
}

fn tool_control_area(
    ctx: &egui::Context,
    bounds: egui::Rect,
    compact: bool,
    content: impl FnOnce(&mut egui::Ui, f32, f32),
) -> egui::Rect {
    let width = (bounds.width() - 54.0).clamp(44.0, 720.0);
    let controls_height = if compact { (bounds.height() - 480.0).clamp(70.0, 230.0) } else { 400.0 };
    egui::Area::new(egui::Id::new("info_chip"))
        .constrain_to(bounds)
        .anchor(
            if compact { egui::Align2::RIGHT_TOP } else { egui::Align2::RIGHT_BOTTOM },
            egui::vec2(-14.0, if compact { 164.0 } else { crate::ui::style::LANE_BOTTOM_CHIP }),
        )
        .default_width(width + 24.0)
        .interactable(true)
        .show(ctx, |ui| {
            crate::ui::style::glass(ui, 238).show(ui, |ui| {
                ui.set_max_width(width);
                // Area caches the preceding tool's size. Set this before laying out the header:
                // set_max_height also updates the cursor, so calling it later overlaps widgets.
                ui.set_max_height(controls_height + 96.0);
                if compact { ui.spacing_mut().interact_size = egui::vec2(44.0, 44.0); }
                content(ui, width, controls_height);
            });
        }).response.rect
}

#[cfg(test)]
mod tool_control_tests {
    #[test]
    fn richer_phone_tools_expand_without_overlapping_done_or_transport() {
        for (width, height) in [(390.0, 844.0), (320.0, 568.0)] {
            let ctx = egui::Context::default();
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            // Reuse the same Area so the richer controls must overcome the short Forecast size.
            for (name, controls) in [
                ("Forecast", &[][..]),
                ("Draw", &["Pencil", "Eraser", "Pen", "Undo", "Redo", "Clear", "Export"][..]),
                ("Storm track", &["Direction", "Horizon", "Speed", "Cone", "Clear"][..]),
            ] {
                for _ in 0..3 {
                    let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(bounds), ..Default::default() }, |ui| {
                        let mut done = egui::Rect::NOTHING;
                        let mut body = egui::Rect::NOTHING;
                        let area = super::tool_control_area(ui.ctx(), bounds, true, |ui, _, max_height| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(name);
                                done = ui.button("Done").rect;
                                ui.label("Tap the map to use this tool");
                            });
                            if !controls.is_empty() {
                                let scroll = egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
                                    if name == "Storm track" {
                                        super::manual_track_controls(ui, &mut super::ManualStormTrack::default(), true);
                                    } else {
                                        ui.horizontal_wrapped(|ui| {
                                            for label in controls { let _ = ui.button(*label); }
                                        });
                                    }
                                });
                                body = scroll.inner_rect;
                                assert!(scroll.content_size.x <= body.width() + 1.0, "{name}: controls overflow horizontally");
                                if width >= 390.0 && name == "Draw" {
                                    assert!(scroll.content_size.y <= body.height() + 1.0,
                                        "{name}: richer controls inherited the short Forecast height");
                                }
                            }
                        });
                        assert!(done.bottom() < height - 190.0, "{name}: Done stays above transport");
                        assert!(area.contains_rect(done), "{name}: Done stays in its card");
                        assert!(area.width() <= bounds.width(), "{name}: card wider than phone");
                        if !controls.is_empty() {
                            assert!(body.top() >= done.bottom(), "{name}: body overlaps Done");
                            assert!(body.height() >= 44.0, "{name}: visible touch controls");
                            assert!(body.bottom() < height - 190.0, "{name}: body covers transport");
                        }
                    });
                }
            }
        }
    }
}
