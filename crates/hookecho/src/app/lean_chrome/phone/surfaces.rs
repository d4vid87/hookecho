//! Phone surfaces are measured in logical points. Only the actual buttons
//! claim space over the map. The gaps in the Arc fan still pan and pinch.
use super::*;
use Action::*;

fn part(r: Rect, top: f32, height: f32) -> Rect {
    Rect::from_min_size(r.min + vec2(0., top), vec2(r.width(), height))
}

// Fit the station name, source, tilt and age without dropping the last glyph.
fn station_line(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32) {
    if r.width() <= 2. { return; }
    let painter = ui.painter_at(r);
    let mut font = FontId::proportional(size);
    let mut line = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if line.size().x > r.width() {
        font.size *= (r.width() - 2.) / line.size().x;
        line = painter.layout_no_wrap(text.to_owned(), font, color);
    }
    painter.galley(pos2(r.left(), r.center().y - line.size().y / 2.), line, color);
}

fn plate(ui: &Ui, r: Rect, c: Paint) {
    ui.painter()
        .rect(r, 18, c.bg, Stroke::new(1., c.line), StrokeKind::Inside);
}

fn switch(ui: &mut Ui, r: Rect, c: Paint, name: &str, action: &mut Option<Action>) {
    let icon = if r.width() <= 46. {
        Rect::from_center_size(pos2(r.left() + 18., r.center().y), vec2(24., 24.))
    } else {
        Rect::from_center_size(pos2(r.left() + 20., r.center().y), vec2(29., 29.))
    };
    let logo = crate::icon::texture(ui.ctx(), 64);
    ui.painter().image(
        logo.id(),
        icon,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    if r.width() > 55. {
        label(
            ui,
            r.with_min_x(r.left() + 40.),
            Align2::LEFT_CENTER,
            &format!("{name} {}", ph::CARET_DOWN),
            15.,
            c.ink,
        );
    } else {
        label(
            ui,
            r.with_min_x(r.right() - 14.),
            Align2::CENTER_CENTER,
            ph::CARET_DOWN,
            12.,
            c.muted,
        );
    }
    if hit(ui, r, "Switch interface").clicked() {
        *action = Some(Show(Sheet::Switch));
    }
}

impl HookEchoApp {
    fn phone_station(&self) -> String {
        let v = &self.views[self.active];
        let station = v
            .displayed_station()
            .or(v.site.as_deref())
            .unwrap_or("Radar");
        let source = v.painted_nexrad_level().map_or("", |level| level.label());
        let tilt = crate::app::lean_modes::elevation_volume(v)
            .and_then(|volume| volume.elevations.get(v.tilt))
            .map_or_else(String::new, |angle| format!(" · {angle:.1}°"));
        format!("{station} {source}{tilt}")
    }

    fn phone_age(&self) -> String {
        let v = &self.views[self.active];
        if self.phone_model_active() {
            return self.phone_model_status();
        }
        if !v.timeline.following {
            return format!("Archive  ·  {}", v.timeline.date.format("%b %-d, %Y"));
        }
        if v.displayed_station()
            .is_some_and(|id| Some(id) != v.site.as_deref())
        {
            return format!("Loading {}", v.site.as_deref().unwrap_or("radar"));
        }
        v.presented_time().map_or_else(
            || "Loading radar…".into(),
            |t| {
                let minutes = (Utc::now() - t).num_minutes().max(0);
                if minutes == 0 {
                    "Scanned just now".into()
                } else {
                    format!("Scanned {minutes} min ago")
                }
            },
        )
    }

    fn product_title(&self) -> String {
        let v = &self.views[self.active];
        if self.phone_model_active() {
            return self.phone_model_label();
        }
        if let Some((_, name, _)) = crate::app::lean_modes::analysis_field(v) {
            return name.into();
        }
        crate::products::name(v.moment, v.srv)
            .split(" (")
            .next()
            .unwrap_or("Product")
            .into()
    }

    fn phone_scale(&self, ui: &mut Ui, r: Rect, action: &mut Option<Action>) {
        let v = &self.views[self.active];
        let model = self.phone_model_active();
        if !v.show_legend && !model {
            return;
        }
        let row = Rect::from_center_size(
            r.center(),
            vec2(
                r.width(),
                if model {
                    22.
                } else {
                    crate::ui::legend::HORIZONTAL_HEIGHT
                },
            ),
        );
        if model {
            ui.painter().rect_filled(row.expand(2.), 5, NIGHT);
            self.phone_model_legend(ui, row);
        } else {
            crate::ui::legend::draw_horizontal(
                &ui.painter_at(row),
                row,
                v.moment,
                &v.appearance
                    .table(&self.palettes, v.moment, self.settings.theme),
                (
                    v.active_threshold(),
                    v.appearance.upper_bounds[v.moment.index()],
                ),
                display_units(v.moment, &self.settings),
            );
        }
        if hit(ui, r, "Legend settings").clicked() {
            *action = Some(if model { Models } else { Colors });
        }
    }

    fn phone_key(&self, ui: &mut Ui, r: Rect, c: Paint, a: Action, action: &mut Option<Action>) {
        let (icon, name) = self.key_title(a);
        let res = hit(ui, r, name);
        if res.hovered() {
            ui.painter()
                .rect_filled(r.shrink(2.), 12, c.bg.lerp_to_gamma(c.accent, 0.10));
        }
        if a == View {
            label(ui, r, Align2::CENTER_CENTER, icon, 15., c.ink);
            if res.clicked() {
                *action = Some(a);
            }
            return;
        }
        let small = r.height() <= 48.;
        let top = r.center().y - if small { 20. } else { 24. };
        let split = top + if small { 22. } else { 27. };
        label(
            ui,
            r.with_min_y(top).with_max_y(split + 2.),
            Align2::CENTER_CENTER,
            icon,
            if small { 19. } else if r.height() > 65. { 26. } else { 22. },
            c.accent,
        );
        label(
            ui,
            r.with_min_y(split).with_max_y(split + if small { 18. } else { 20. }),
            Align2::CENTER_CENTER,
            if a == Show(Sheet::More) { "More" } else { name },
            if small { 12. } else { 12.5 },
            c.ink,
        );
        if res.clicked() {
            *action = Some(a);
        }
    }

    pub(super) fn key_title(&self, a: Action) -> (&'static str, &'static str) {
        match a {
            View if self.views[self.active].camera.pitch_deg > 0. => ("2D", "2D map"),
            View => ("3D", "3D view"),
            Show(Sheet::Product) => (ph::BROADCAST, self.views[self.active].moment.short_name()),
            _ => a.info(),
        }
    }
    fn alerts_key(&mut self, ui: &mut Ui, r: Rect, action: &mut Option<Action>) {
        let mut alert = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        glacier::apply(&mut alert);
        if self.lean_warning_button(&mut alert, true).clicked() {
            *action = Some(Alerts);
        }
    }

    pub(super) fn phone_header(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        c: Paint,
        action: &mut Option<Action>,
    ) {
        let layout = self.settings.phone_layout;
        let grid = self.analysis_grid();
        let external = self.lean_national_active() || self.comparing_forecast();
        if !grid && !external && layout == Phone::Beacon {
            let brand = part(r, 0., 44.);
            switch(
                ui,
                brand.with_max_x(r.left() + 121.),
                c,
                layout.name(),
                action,
            );
            let age = brand.with_min_x(r.left() + 123.);
            let model = self.phone_model_active();
            if model {
                label(
                    ui,
                    part(age, 0., 22.),
                    Align2::RIGHT_CENTER,
                    &self.phone_model_label(),
                    13.,
                    c.ink,
                );
            }
            label(
                ui,
                if model { part(age, 22., 22.) } else { age },
                Align2::RIGHT_CENTER,
                &self.phone_age(),
                13.,
                c.muted,
            );
            if hit(
                ui,
                age,
                if model {
                    "Forecast model"
                } else {
                    "Radar archive"
                },
            )
            .clicked()
            {
                *action = Some(if model { Models } else { Show(Sheet::Archive) });
            }
            let places = part(r, 44., 44.);
            let title = self
                .phone_place()
                .or(self.views[self.active].site.as_deref())
                .unwrap_or("Choose place");
            label(
                ui,
                places.with_max_x(r.right() - 86.),
                Align2::LEFT_CENTER,
                title,
                23.,
                c.ink,
            );
            label(
                ui,
                places,
                Align2::RIGHT_CENTER,
                &format!("Places  {}", ph::CARET_DOWN),
                15.,
                c.accent,
            );
            if hit(ui, places, "Choose a place").clicked() {
                *action = Some(Places);
            }
            return;
        }
        let logo = r.with_max_x(r.left() + if grid { 44. } else { 50. });
        switch(ui, logo, c, layout.name(), action);
        let end = r.with_min_x(r.right() - 48.);
        let middle = r.with_min_x(logo.right() + 5.).with_max_x(end.left() - 6.);
        if !grid && !external && layout == Phone::Reel {
            ui.painter()
                .rect_filled(middle, 16, Color32::BLACK);
            let model = self.phone_model_active();
            for (i, name) in ["Radar", "Forecast"].into_iter().enumerate() {
                let tab = cells(middle, i, 2);
                let active = model == (i == 1);
                if active {
                    ui.painter().rect_filled(tab.shrink(3.), 13, c.accent);
                }
                label(
                    ui,
                    tab,
                    Align2::CENTER_CENTER,
                    name,
                    15.,
                    if active { NIGHT } else { TEXT },
                );
                if hit(ui, tab, name).clicked() && !active {
                    *action = Some(ModelToggle);
                }
            }
            if hit(ui, end, "More tools").clicked() {
                *action = Some(Show(Sheet::More));
            }
            label(ui, end, Align2::CENTER_CENTER, ph::DOTS_THREE, 27., TEXT);
            return;
        }
        let alert = if grid { middle } else { r }
            .with_min_x(if grid { middle.right() } else { r.right() } - 88.);
        self.alerts_key(ui, alert, action);
        let details = middle.with_max_x(alert.left() - 4.);
        if grid {
            station_line(ui, part(details, 1., 22.), &self.phone_station(), 13., TEXT);
            station_line(ui, part(details, 22., 20.), &self.phone_age(), 11.5, c.accent);
            if hit(ui, details, "Station").clicked() {
                *action = Some(Show(Sheet::Station));
            }
            label(
                ui,
                end,
                Align2::CENTER_CENTER,
                ph::SQUARES_FOUR,
                23.,
                c.accent,
            );
            if hit(ui, end, "Choose panes").clicked() {
                *action = Some(Show(Sheet::Compare));
            }
        } else {
            label(
                ui,
                details,
                Align2::LEFT_CENTER,
                if self.lean_national_active() {
                    "National"
                } else {
                    "Model comparison"
                },
                17.,
                TEXT,
            );
        }
    }

    fn product_line(&self, ui: &mut Ui, r: Rect, c: Paint, action: &mut Option<Action>) {
        let model = self.phone_model_active();
        let time = r.with_min_x(r.right() - 109.);
        let product = r.with_max_x(time.left() - 4.);
        label(
            ui,
            product.with_max_x(product.right() - 20.),
            Align2::LEFT_CENTER,
            &self.product_title(),
            if self.touch_prefs(ui.ctx()).large { 17. } else { 15. },
            c.ink,
        );
        label(
            ui,
            product,
            Align2::RIGHT_CENTER,
            ph::CARET_DOWN,
            14.,
            c.accent,
        );
        label(
            ui,
            time,
            Align2::RIGHT_CENTER,
            &self.phone_time(),
            14.,
            c.ink,
        );
        if hit(
            ui,
            product,
            if model {
                "Forecast model"
            } else {
                "Choose radar product"
            },
        )
        .clicked()
        {
            *action = Some(if model { Models } else { Show(Sheet::Product) });
        }
        if hit(ui, time, "Time details").clicked() {
            *action = Some(if model { Models } else { Show(Sheet::Archive) });
        }
    }

    pub(super) fn phone_dock(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        c: Paint,
        compact: bool,
        side: bool,
        action: &mut Option<Action>,
    ) {
        let prefs = self.touch_prefs(ui.ctx());
        let dock = DockSize::new(prefs.large);
        let layout = self.settings.phone_layout;
        let more = Show(Sheet::More);
        let grid = self.analysis_grid();
        if self.lean_national_active() || self.comparing_forecast() {
            for (i, a) in [Local, Layers, Places, more].into_iter().enumerate() {
                self.phone_key(ui, cells(r, if prefs.left { (i+1)%4 } else { i }, 4), c, a, action);
            }
            return;
        }
        if compact || (!grid && layout == Phone::Arc) {
            let end = if prefs.left { r.with_max_x(r.left()+46.) } else { r.with_min_x(r.right()-46.) };
            let mut track = if prefs.left { r.with_min_x(end.right()+4.) } else { r.with_max_x(end.left()-4.) };
            let key = if self.views[self.active].camera.pitch_deg > 0. {
                View
            } else if grid {
                Show(Sheet::Compare)
            } else if self.phone_model_active() {
                Models
            } else {
                Show(Sheet::Product)
            };
            if r.width() >= 282. {
                let first = track.with_max_x(track.left() + if r.width() > 380. { 88. } else { 60. });
                self.phone_key(ui, first, c, key, action);
                track.min.x = first.right() + 3.;
            }
            self.phone_transport(
                ui,
                part(track, (r.height() - dock.play) * 0.5, dock.play),
                c.accent,
                compact && track.width() > 232.,
            );
            label(ui, end, Align2::CENTER_CENTER, ph::DOTS_THREE, 28., c.ink);
            if hit(ui, end, "More tools").clicked() {
                *action = Some(more);
            }
            return;
        }
        if layout == Phone::Reel && !grid {
            self.phone_scale(ui, part(r, 0., 22.), action);
            self.reel_deck(ui, part(r, 22., 187.), c.accent);
            return;
        }
        let nav = r.with_min_y(r.bottom() - dock.nav);
        if grid || layout == Phone::Beacon {
            let playback = part(r, nav.top() - r.top() - dock.gap - dock.play, dock.play);
            self.phone_transport(ui, playback, c.accent, true);
            if !grid {
                self.beacon_card(ui, r.with_max_y(playback.top() - 5.), c, action);
            }
        } else {
            let grip = Rect::from_center_size(
                pos2(r.center().x, r.top() + (dock.grip * 0.5).max(3.)), vec2(32., 3.),
            );
            ui.painter().rect_filled(grip, 2, c.line);
            let play_first = prefs.playback_first && layout == Phone::Midnight;
            let product = part(r, dock.grip + if play_first { dock.play } else { 0. }, dock.product);
            let play = part(r, dock.grip + if play_first { 0. } else { dock.product }, dock.play);
            let drag = ui.interact(product, ui.id().with("pull up"), Sense::drag());
            if drag.total_drag_delta().is_some_and(|delta| delta.y < -24. && -delta.y > delta.x.abs()) {
                *action = Some(more);
            }
            self.product_line(ui, product, c, action);
            self.phone_transport(ui, play, c.accent, false);
            if !side {
                self.phone_scale(ui, part(r, dock.grip + dock.product + dock.play, dock.legend), action);
            }
        }
        ui.painter()
            .hline(nav.x_range(), nav.top(), Stroke::new(1., c.line));
        for (i, a) in self.shortcuts(ui.ctx()).into_iter().chain([more]).enumerate() {
            self.phone_key(ui, cells(nav, if prefs.left {(i+1)%4} else {i}, 4), c, a, action);
        }
    }

    fn beacon_card(&mut self, ui: &mut Ui, r: Rect, c: Paint, action: &mut Option<Action>) {
        let alert = self.phone_warning();
        let urgent = Color32::from_rgb(171, 29, 43);
        let health = self.warnings_health_label();
        let headline = alert
            .as_ref()
            .map_or("Weather alerts", |(_, name, _)| *name);
        let detail = if !self.views[self.active].timeline.following {
            "Live alerts are separate from replay"
        } else {
            alert.as_ref().map_or(health, |(_, _, scope)| *scope)
        };
        let hue = if alert.is_some() { urgent } else { c.accent };
        let icon = Rect::from_center_size(pos2(r.left() + 27., r.center().y), vec2(46., 46.));
        ui.painter()
            .rect_filled(icon, 15, c.bg.lerp_to_gamma(hue, 0.1));
        label(
            ui,
            icon,
            Align2::CENTER_CENTER,
            if alert.is_some() {
                ph::WARNING
            } else {
                ph::BELL
            },
            24.,
            hue,
        );
        let body = r.with_min_x(icon.right() + 10.).with_max_x(r.right() - 23.);
        label(
            ui,
            part(body, 8., 30.),
            Align2::LEFT_CENTER,
            headline,
            18.,
            c.ink,
        );
        label(
            ui,
            part(body, 37., 22.),
            Align2::LEFT_CENTER,
            detail,
            13.,
            hue,
        );
        label(ui, r, Align2::RIGHT_CENTER, ph::CARET_RIGHT, 18., c.ink);
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(1., c.line));
        if hit(ui, r, "Open weather alerts").clicked() {
            if let Some((key, _, _)) = alert {
                self.lean_warnings.selected = Some(key);
            } else {
                *action = Some(Alerts);
            }
        }
    }

    fn floating(
        &mut self,
        ctx: &Context,
        rect: Rect,
        id: &str,
        draw: impl FnOnce(&mut Self, &mut Ui, Rect),
    ) {
        let area = egui::Area::new(Id::new(("phone", id)))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .constrain_to(self.chrome_rect)
            .movable(false)
            .fade_in(false)
            .default_size(rect.size())
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                let bounds = Rect::from_min_size(ui.min_rect().min, rect.size());
                draw(self, ui, bounds);
            });
        self.mobile_occlusion.push(area.response.rect);
    }

    pub(super) fn phone_pin(&mut self, ctx: &Context, map: Rect) {
        let Some([lon, lat]) = self.analysis_pin else {
            return;
        };
        // Keep the pinned reading clear of the fan, scales and swap button.
        let bottom: f32 = match self.settings.phone_layout {
            Phone::Arc if !self.analysis_grid() => 226.,
            Phone::Beacon if !self.analysis_grid() => 96.,
            _ => 52.,
        };
        let rect = Rect::from_center_size(
            pos2(map.center().x, map.bottom() - bottom.min(map.height() / 2.)),
            vec2((map.width() - 136.).clamp(122., 260.), 46.),
        );
        self.floating(ctx, rect, "pin", |app, ui, r| {
            plate(ui, r, paint());
            let text = r.shrink2(vec2(12., 0.)).with_max_x(r.right() - 35.);
            label(
                ui,
                part(text, 4., 19.),
                Align2::LEFT_CENTER,
                &format!("{lat:.3}°, {lon:.3}°"),
                11.5,
                MUTED,
            );
            label(
                ui,
                part(text, 21., 22.),
                Align2::LEFT_CENTER,
                &app.analysis_reading(app.active, [lon, lat]),
                14.,
                TEXT,
            );
            label(
                ui,
                r.with_min_x(r.right() - 35.),
                Align2::CENTER_CENTER,
                ph::X,
                17.,
                TEXT,
            );
            if hit(ui, r, "Clear pinned readings").clicked() {
                app.analysis_pin = None;
            }
        });
    }

    fn float_key(
        &mut self,
        ctx: &Context,
        rect: Rect,
        c: Paint,
        a: Action,
        action: &mut Option<Action>,
    ) {
        let (icon, name) = self.key_title(a);
        let rect = if self.touch_prefs(ctx).large { rect.expand(3.) } else { rect };
        self.floating(ctx, rect, name, |_, ui, r| {
            ui.painter()
                .rect(r, 25, c.bg, Stroke::new(1., c.line), StrokeKind::Inside);
            let wide = r.width() > 66.;
            let icon_box = if wide {
                r.with_max_x(r.left() + 42.)
            } else {
                r
            };
            label(
                ui,
                icon_box,
                Align2::CENTER_CENTER,
                icon,
                if a == View { 15. } else { 22. },
                if wide { c.accent } else { c.ink },
            );
            if wide {
                label(
                    ui,
                    r.with_min_x(icon_box.right()),
                    Align2::LEFT_CENTER,
                    name,
                    13.,
                    c.ink,
                );
            }
            if hit(ui, r, name).clicked() {
                *action = Some(a);
            }
        });
    }

    // Don't repeat a floating control when it already has a dock shortcut.
    fn map_keys(
        &mut self,
        ctx: &Context,
        mut at: egui::Pos2,
        dy: f32,
        c: Paint,
        action: &mut Option<Action>,
    ) {
        let dock = self.shortcuts(ctx);
        for key in [Gps, View] {
            if !dock.contains(&key) {
                self.float_key(ctx, Rect::from_min_size(at, vec2(48., 48.)), c, key, action);
                at.y += dy;
            }
        }
    }

    pub(super) fn phone_float(
        &mut self,
        ctx: &Context,
        map: Rect,
        c: Paint,
        brand: bool,
        compact: bool,
        action: &mut Option<Action>,
    ) {
        let layout = self.settings.phone_layout;
        let arc = layout == Phone::Arc && !compact;
        let small = !arc && !self.phone_model_active();
        let w = (map.width() - 118.).clamp(136., if small { 188. } else { 226. });
        let plate_rect = Rect::from_min_size(
            map.min + vec2(10., 10.),
            vec2(w, if arc { 126. } else if small { 48. } else { 62. }),
        );
        let alerts = Rect::from_min_size(map.right_top() + vec2(-98., 12.), vec2(88., 44.));
        if brand {
            self.floating(ctx, plate_rect, "interface", |app, ui, r| {
                plate(ui, r, c);
                let info = if small { r } else { part(r, 2., 58.) };
                let logo = info.with_max_x(info.left() + if small { 44. } else { 51. });
                switch(ui, logo, c, layout.name(), action);
                let title = info
                    .with_min_x(logo.right() + 3.)
                    .with_max_x(r.right() - 7.);
                let name = if arc {
                    app.phone_time()
                } else if app.phone_model_active() {
                    app.phone_model_label()
                } else {
                    app.phone_station()
                };
                if small {
                    station_line(ui, part(title, 3., 22.), &name, 13., c.ink);
                } else {
                    label(ui, part(title, 6., 24.), Align2::LEFT_CENTER, &name, if arc { 18. } else { 15. }, c.ink);
                }
                let age = app.phone_age();
                let hue = if app.views[app.active].timeline.following {
                    c.muted
                } else {
                    c.accent
                };
                if small {
                    station_line(ui, part(title, 24., 20.), &age, 11.5, hue);
                } else {
                    label(ui, part(title, 30., 22.), Align2::LEFT_CENTER, &age, 12., hue);
                }
                if hit(ui, title, "Station").clicked() {
                    *action = Some(Show(Sheet::Station));
                }
                if arc {
                    let row = part(r, 60., 30.).shrink2(vec2(11., 0.));
                    let source = if app.phone_model_active() {
                        app.phone_model_label()
                    } else {
                        app.phone_station()
                    };
                    label(ui, row, Align2::LEFT_CENTER, &source, 13., c.muted);
                    app.phone_scale(ui, part(r, 87., 32.).shrink2(vec2(7., 0.)), action);
                }
            });
        }
        if layout != Phone::Beacon || compact {
            self.floating(ctx, alerts, "alerts", |app, ui, r| {
                app.alerts_key(ui, r, action)
            });
        }
        let square = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(48., 48.));
        let right = map.right() - 59.;
        let bottom = map.bottom() - 66.;
        let reach = if self.touch_prefs(ctx).left { map.left()+11. } else { right };
        if compact {
            if self.views[self.active].camera.pitch_deg <= 0. && map.height() > 145. {
                self.float_key(ctx, square(reach, bottom), c, Gps, action);
            }
            return;
        }
        match layout {
            Phone::Arc => {
                let left = self.settings.phone_left_handed;
                let start = map.left() + 11.;
                let hand = if left { right } else { start };
                let hub = if left { start } else { right };
                let id = Id::new("arc expanded");
                let expanded = ctx.data(|d| d.get_temp(id).unwrap_or(true));
                let gps_in_fan = expanded && self.shortcuts(ctx).contains(&Gps);
                if !gps_in_fan {
                    self.float_key(ctx, square(hand, bottom), c, Gps, action);
                }
                self.float_key(
                    ctx,
                    square(hand, if gps_in_fan { bottom } else { bottom - 57. }),
                    c,
                    Hand,
                    action,
                );
                let hub_rect = square(hub, bottom).expand(4.);
                self.floating(ctx, hub_rect, "arc", |_, ui, r| {
                    ui.painter()
                        .circle_filled(r.center(), r.width() / 2., c.accent);
                    label(
                        ui,
                        r,
                        Align2::CENTER_CENTER,
                        if expanded { ph::X } else { ph::PLUS },
                        25.,
                        NIGHT,
                    );
                    if hit(ui, r, "Quick actions").clicked() {
                        ctx.data_mut(|d| d.insert_temp(id, !expanded));
                    }
                });
                if expanded {
                    for (i, a) in self.shortcuts(ctx).into_iter().enumerate() {
                        let offset = [0., 48., 70.][i];
                        let x = if left {
                            start + offset
                        } else {
                            right - 66. - offset
                        };
                        self.float_key(
                            ctx,
                            Rect::from_min_size(
                                pos2(x, bottom - (2 - i) as f32 * 57.),
                                vec2(114., 48.),
                            ),
                            c,
                            a,
                            action,
                        );
                    }
                }
            }
            Phone::Reel => {
                self.floating(
                    ctx,
                    plate_rect.with_max_y(plate_rect.top() + 54.),
                    "reel product",
                    |app, ui, r| {
                        plate(ui, r, c);
                        let model = app.phone_model_active();
                        let row = r.shrink2(vec2(12., 0.));
                        label(
                            ui,
                            part(row, 3., 25.).with_max_x(row.right() - 16.),
                            Align2::LEFT_CENTER,
                            &app.product_title(),
                            14.5,
                            TEXT,
                        );
                        label(
                            ui,
                            part(row, 28., 20.),
                            Align2::LEFT_CENTER,
                            &app.phone_age(),
                            12.,
                            MUTED,
                        );
                        label(ui, row, Align2::RIGHT_CENTER, ph::CARET_DOWN, 14., c.accent);
                        if hit(
                            ui,
                            r,
                            if model {
                                "Forecast model"
                            } else {
                                "Choose radar product"
                            },
                        )
                        .clicked()
                        {
                            *action = Some(if model { Models } else { Show(Sheet::Product) });
                        }
                    },
                );
                for (i, a) in self.shortcuts(ctx).into_iter().rev().enumerate() {
                    self.float_key(ctx, square(reach, bottom - 55. * i as f32), c, a, action);
                }
            }
            Phone::Beacon => {
                self.map_keys(ctx, pos2(reach, map.top()+12.), 56., c, action);
                self.floating(
                    ctx,
                    Rect::from_min_size(
                        map.left_bottom() + vec2(10., -62.),
                        vec2(map.width() - 20., 36.),
                    ),
                    "scale",
                    |app, ui, r| {
                        ui.painter().rect_filled(r, 13, NIGHT);
                        app.phone_scale(ui, r.shrink2(vec2(9., 0.)), action);
                    },
                );
            }
            _ => {
                self.map_keys(ctx, pos2(reach, bottom), -56., c, action);
            }
        }
    }
}
