//! Skew-T / hodograph window for a point sounding. A simplified Skew-T (temperature + dewpoint
//! vs log-pressure, temperature skewed) beside a hodograph of the wind profile.
//!
//! Two profiles can share the plot: the HRRR forecast (solid) and, when a radiosonde site is near
//! enough, the observed ascent from that site (dashed). Seeing them together is the point — the
//! model's idea of the atmosphere against a sample of the real one.

use super::{a11y::Named, forecast_style as fs};
use egui::{Color32, RichText, Ui};
use egui_phosphor::regular as icon;
use wxdata::sounding::{ProfileModel, Sounding};

const TEMP: Color32 = Color32::from_rgb(255, 128, 119);

pub struct SoundingWindow {
    pub source: ProfileModel,
    pub open: bool,
    pub busy: bool,
    pub sounding: Option<Sounding>,
    pub error: Option<String>,
    /// The observed radiosonde ascent nearest the clicked point, and the station it came from.
    pub observed: Option<Sounding>,
    pub observed_station: String,
    /// Why there's no observed profile — no station in range, or the balloon didn't fly.
    pub observed_error: Option<String>,
    pub show_observed: bool,
    pub show_objective: bool,
    /// Forecast hour the user has dialled up; a change asks the app for a new profile.
    pub fh: u8,
    /// Set for one frame when `fh` changed, so the app refetches.
    pub refetch: bool,
}

impl Default for SoundingWindow {
    fn default() -> Self {
        Self {
            source: ProfileModel::Hrrr,
            open: false,
            busy: false,
            sounding: None,
            error: None,
            observed: None,
            observed_station: String::new(),
            observed_error: None,
            // On by default: an observed profile is the more trustworthy of the two, and hiding it
            // behind a toggle nobody finds would waste the fetch.
            show_observed: true,
            show_objective: false,
            fh: 0,
            refetch: false,
        }
    }
}

impl SoundingWindow {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tz: Option<wxdata::tz::Tz>,
        objective: Option<(&Sounding, &crate::fielddiff::ObjectiveSurfacePoint)>,
        objective_pending: bool,
        drawer: &mut crate::ui::drawer::Drawer,
    ) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        let Some(window) = drawer.page_sized(
            ctx,
            "Point Sounding",
            &mut open,
            false,
            606.0,
            egui::Window::new("Point Sounding"),
        ) else {
            self.open = open;
            return;
        };
        window.show(ctx, |ui| {
            fs::apply(ui);
            self.controls(ui);
            if self.refetch {
                return;
            }
            if self.busy {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
                ui.horizontal(|ui| {
                    ui.spinner();
                    fs::caption(ui, format!("Sampling {} at +{} h…", self.source.name(), self.fh));
                });
                return;
            }
            if let Some(e) = &self.error {
                ui.colored_label(fs::GOLD, format!("Sounding unavailable · {e}"));
                return;
            }
            let Some(model) = &self.sounding else {
                fs::caption(ui, "Press Ctrl+K, choose “Tool: Sounding” and select a point on the map.");
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(fs::ACCENT, icon::MAP_PIN);
                ui.strong(format!("{:.2}°, {:.2}°", model.lat, model.lon));
                ui.label(format!(
                    "Valid {}",
                    crate::timefmt::fmt_date_clock(
                        model.run + chrono::Duration::hours(model.fh as i64), tz
                    )
                ));
            });
            if let Some((_, point)) = objective {
                ui.checkbox(&mut self.show_objective, "Use HookEcho surface adjustment");
                fs::caption(ui, format!(
                    "{} · {:.0} km · {:.0}% observation weight · {} surface with HRRR aloft. Unofficial profile.",
                    point.station, point.distance_km, point.weight * 100.0, point.analysis_source
                ));
            }
            let s = if self.show_objective { objective.map_or(model, |(s, _)| s) } else { model };
            let parcel = s.parcel();
            let cape = parcel.as_ref().map_or_else(|| "—".into(), |v| format!("{:.0} J/kg", v.cape));
            let lcl = parcel.as_ref().map_or_else(|| "—".into(), |v| format!("{:.0} m", v.lcl_m));
            let shear = s.bulk_shear_kt().map_or_else(|| "—".into(), |v| format!("≈{v:.0} kt"));
            fs::metrics(ui, &[
                ("SBCAPE", &cape, fs::GOLD),
                ("LCL", &lcl, fs::MINT),
                ("0–6 km shear", &shear, fs::ACCENT),
            ]);

            if let Some(o) = &self.observed {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.show_observed, "Observed (dashed)");
                    fs::caption(ui, format!(
                        "{} · {}", self.observed_station, crate::timefmt::fmt_date_clock(o.run, tz)
                    ));
                });
            }
            let observed = self.observed.as_ref().filter(|_| self.show_observed);
            let width = ui.available_width();
            if width >= 506. {
                let left = (width - ui.spacing().item_spacing.x) * 0.54;
                let right = width - left - ui.spacing().item_spacing.x;
                let height = (left * 1.1).clamp(324., 480.);
                ui.horizontal(|ui| {
                    skewt(ui, s, observed, egui::vec2(left, height));
                    hodograph(ui, s, observed, egui::vec2(right, height));
                });
            } else {
                skewt(ui, s, observed, egui::vec2(width, 320.));
                hodograph(ui, s, observed, egui::vec2(width, width.min(350.)));
            }
            if self.observed.is_none() {
                fs::caption(ui, self.observed_error.as_ref().map_or_else(
                    || "Fetching observed sounding…".to_owned(),
                    |e| format!("Observed sounding · {e}"),
                ));
            }
            if objective.is_none() && model.fh == 0 && self.source == ProfileModel::Hrrr {
                fs::caption(ui, if objective_pending {
                    "Checking RTMA/URMA analysis and nearby observations…"
                } else {
                    "Surface adjustment unavailable. No matching analysis hour or nearby observation."
                });
            }
            compare_parcels(ui, s);
            if let Some(ix) = s.indices() {
                let level = |v: Option<f64>| v.map_or_else(|| "—".to_owned(), |m| format!("{m:.0} m"));
                fs::section(ui, icon::GAUGE, "Surface parcel & storm indices");
                fs::metrics(ui, &[
                    ("SBCIN · J/kg", &parcel.as_ref().and_then(|p| p.inhibition())
                        .map_or_else(|| "—".into(), |v| format!("{v:.0}")), fs::INK),
                    ("LFC", &level(parcel.as_ref().and_then(|p| p.lfc_m)), fs::INK),
                    ("EL", &level(parcel.as_ref().and_then(|p| p.el_m)), fs::INK),
                ]);
                fs::metrics(ui, &[
                    ("SRH 0–1 km", &format!("{:.0} m²/s²", ix.srh1), fs::ACCENT),
                    ("SRH 0–3 km", &format!("{:.0} m²/s²", ix.srh3), fs::ACCENT),
                ]);
                fs::metrics(ui, &[
                    ("SCP", &format!("{:.1}", ix.scp), fs::INK),
                    ("STP", &format!("{:.1}", ix.stp), fs::INK),
                    ("EHI 0–1 km", &format!("{:.1}", ix.ehi1), fs::INK),
                ]);
                if let Some(e) = wxdata::severe::effective_indices(s) {
                    fs::section(ui, icon::WIND, "Effective inflow layer");
                    fs::metrics(ui, &[
                        ("ESRH · m²/s²", &format!("{:.0}", e.esrh), fs::ACCENT),
                        ("EBWD", &e.ebwd_kt.map_or_else(|| "—".into(), |v| format!("{v:.0} kt")), fs::INK),
                        ("STP (eff)", &e.stp_eff.map_or_else(|| "—".into(), |v| format!("{v:.1}")), fs::INK),
                    ]);
                } else {
                    fs::caption(ui, "No effective inflow layer resolved.");
                }
            }
            fs::caption(ui, format!(
                "{} run {} · {} levels including the surface. Indices are estimates from sampled levels.",
                self.source.name(), crate::timefmt::fmt_date_clock(s.run, tz), s.levels.len()
            ));
            ui.horizontal(|ui| {
                crate::ui::csv_buttons(
                    ui,
                    "sounding.csv",
                    "The indices, then the profile they came from",
                    || {
                        let csv = s.to_csv().replacen("index,value\n", &format!("index,value\nmodel,{}\nrun,{}\nlead_h,{}\n", self.source.name(), s.run.to_rfc3339(), s.fh), 1);
                        if self.show_objective {
                            if let Some((_, point)) = objective {
                                return csv.replacen("index,value\n", &format!(
                                    "index,value\nprofile,HookEcho objective-adjusted surface\nstation,{}\nobservation_weight,{:.3}\nsurface_source,{}\nsurface_object,{}\nsurface_received,{}\naloft_source,HRRR f00\nvalid_time,{}\n",
                                    point.station, point.weight, point.analysis_source,
                                    point.analysis_identity, point.analysis_received_time.to_rfc3339(), s.run.to_rfc3339(),
                                ), 1);
                            }
                        }
                        csv
                    },
                );
            });
        });
        self.open = open;
    }

    fn controls(&mut self, ui: &mut Ui) {
        let models = [ProfileModel::Hrrr, ProfileModel::Rrfs];
        let selected = usize::from(self.source == ProfileModel::Rrfs);
        let labels = models.map(|m| m.name());
        let mut source = selected;
        let mut tabs = |ui: &mut Ui| {
            if let Some(i) = fs::tabs(ui, &labels, selected) {
                source = i;
            }
        };
        let stacked = ui.available_width() < 338.;
        if stacked {
            tabs(ui);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.spacing_mut().interact_size.y = 36.;
            if !stacked {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width() - 210., 36.),
                    egui::Layout::top_down(egui::Align::Min),
                    &mut tabs,
                );
            }
            let button = |ui: &mut Ui, enabled, glyph: &str, hint| {
                ui.add_enabled(
                    enabled,
                    egui::Button::new(RichText::new(glyph).size(17.))
                        .min_size(egui::Vec2::splat(36.)),
                )
                .named(hint)
                .clicked()
            };
            let previous = self.fh;
            if button(ui, self.fh > 0, icon::CARET_LEFT, "Previous forecast hour") {
                self.fh -= 1;
            }
            egui::ComboBox::from_id_salt("profile_lead")
                .width((ui.available_width() - 82.).max(76.))
                .selected_text(format!("+{} h", self.fh))
                .show_ui(ui, |ui| {
                    for h in 0..=48 {
                        ui.selectable_value(&mut self.fh, h, format!("+{h} h"));
                    }
                });
            if button(ui, self.fh < 48, icon::CARET_RIGHT, "Next forecast hour") {
                self.fh += 1;
            }
            let reload = button(ui, !self.busy, icon::ARROW_CLOCKWISE, "Reload sounding");
            self.refetch |= self.fh != previous || reload;
        });
        if selected != source {
            self.source = models[source];
            self.refetch = true;
        }
    }
}

fn compare_parcels(ui: &mut egui::Ui, s: &Sounding) {
    let Some(surface) = s.levels.first() else {
        return;
    };
    fs::section(ui, icon::STACK, "Parcel comparison");
    fs::card(ui, |ui| {
        let p = surface.pressure_hpa;
        let values = [
            ("Surface", s.parcel().map(|v| (p, v))),
            ("Mixed", s.mixed_layer().map(|v| (p, v))),
            ("Unstable", s.most_unstable()),
        ];
        let gap = ((ui.available_width() - 228.) / 4.).max(4.);
        egui::Grid::new("profile_parcels")
            .spacing([gap, 5.])
            .min_col_width(0.)
            .show(ui, |ui| {
                for key in ["Parcel", "hPa", "CAPE", "CIN", "LCL"] {
                    ui.label(RichText::new(key).size(13.).color(fs::MUTED));
                }
                ui.end_row();
                for (key, result) in values {
                    ui.colored_label(fs::ACCENT, key);
                    let row = result.map_or([None; 4], |(level, v)| {
                        [Some(level), Some(v.cape), v.inhibition(), Some(v.lcl_m)]
                    });
                    for n in row {
                        ui.label(n.map_or_else(|| "—".to_string(), |x| format!("{x:.0}")));
                    }
                    ui.end_row();
                }
            });
        fs::caption(ui, "CAPE and CIN in J/kg · LCL in meters above the parcel.");
        ui.collapsing("Parcel and chart guide", |ui| {
            ui.label("CAPE measures available energy. CIN resists lift and is omitted without a level of free convection. LCL estimates cloud base.");
            ui.label("Mixed averages the lowest 100 hPa. Unstable starts at the highest equivalent potential temperature in the lowest 300 hPa. These estimates do not predict storm initiation.");
            ui.label("Red shows temperature, green shows dew point and gold traces a lifted surface parcel. Dashed lines show the balloon observation. The wind plot shows how direction and speed change with height.");
        });
    });
}

/// A skewed temperature axis over log pressure. Keep both scales outside the data clip.
fn skewt(ui: &mut Ui, s: &Sounding, observed: Option<&Sounding>, size: egui::Vec2) {
    use egui::{pos2, vec2, Align2, FontId, Stroke};
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10., ui.visuals().extreme_bg_color);
    let title = rect.left_top() + vec2(12., 16.);
    p.text(
        title,
        Align2::LEFT_CENTER,
        "Skew-T",
        FontId::proportional(15.),
        fs::INK,
    );
    p.text(
        rect.right_top() + vec2(-12., 16.),
        Align2::RIGHT_CENTER,
        "hPa  /  °C",
        FontId::proportional(12.),
        fs::MUTED,
    );
    for (offset, key, color) in [
        (0., "Temp", TEMP),
        (62., "Dew point", fs::MINT),
        (150., "Parcel", fs::GOLD),
    ] {
        let a = title + vec2(offset, 21.);
        p.line_segment([a, a + vec2(12., 0.)], Stroke::new(2.5, color));
        p.text(
            a + vec2(16., 0.),
            Align2::LEFT_CENTER,
            key,
            FontId::proportional(12.),
            fs::MUTED,
        );
    }
    let graph = egui::Rect::from_min_max(rect.min + vec2(38., 57.), rect.max - vec2(15., 25.));
    let bottom = 1050f64;
    let y_of = |hpa: f64| {
        graph.bottom() - graph.height() * ((bottom / hpa).ln() / (bottom / 200.).ln()) as f32
    };
    let x_of = |temp_c: f64, hpa: f64| {
        let skew = 40. * (bottom / hpa).ln() / (bottom / 200.).ln();
        graph.left() + graph.width() * ((temp_c + 40. + skew) / 80.) as f32
    };
    for hpa in [1000., 850., 700., 500., 400., 300., 250., 200.] {
        let y = y_of(hpa);
        p.hline(graph.x_range(), y, Stroke::new(1., fs::EDGE));
        p.text(
            pos2(graph.left() - 6., y),
            Align2::RIGHT_CENTER,
            format!("{hpa:.0}"),
            FontId::proportional(11.),
            fs::MUTED,
        );
    }
    let plot = p.with_clip_rect(graph);
    for t in (-80..=40).step_by(10) {
        let color = if t == 0 {
            fs::ACCENT.gamma_multiply(0.5)
        } else {
            fs::EDGE.gamma_multiply(0.7)
        };
        plot.line_segment(
            [
                pos2(x_of(t as f64, bottom), graph.bottom()),
                pos2(x_of(t as f64, 200.), graph.top()),
            ],
            Stroke::new(1., color),
        );
        if t >= -40 && t % 20 == 0 {
            p.text(
                pos2(x_of(t as f64, bottom), graph.bottom() + 5.),
                Align2::CENTER_TOP,
                t.to_string(),
                FontId::proportional(11.),
                fs::MUTED,
            );
        }
    }
    if let Some(pos) = response.hover_pos().filter(|pos| graph.contains(*pos)) {
        if let Some(level) = s
            .levels
            .iter()
            .filter(|l| l.pressure_hpa >= 200.)
            .min_by(|a, b| {
                (y_of(a.pressure_hpa) - pos.y)
                    .abs()
                    .total_cmp(&(y_of(b.pressure_hpa) - pos.y).abs())
            })
        {
            plot.hline(
                graph.x_range(),
                y_of(level.pressure_hpa),
                Stroke::new(1., fs::MUTED),
            );
            response.on_hover_ui_at_pointer(|ui| {
                ui.strong(format!("{:.0} hPa", level.pressure_hpa));
                ui.label(format!("Temperature  {:.1} °C", level.temp_c));
                ui.label(format!("Dew point  {:.1} °C", level.dewpt_c));
            });
        }
    }
    let p = plot;
    let trace = |src: &Sounding,
                 color: egui::Color32,
                 dashed: bool,
                 pick: &dyn Fn(&wxdata::sounding::SoundingLevel) -> f64| {
        let pts: Vec<egui::Pos2> = src
            .levels
            .iter()
            .filter(|l| l.pressure_hpa >= 195.0) // the plot stops at 200 hPa
            .map(|l| egui::pos2(x_of(pick(l), l.pressure_hpa), y_of(l.pressure_hpa)))
            .collect();
        if pts.len() < 2 {
            return;
        }
        let stroke = egui::Stroke::new(2.0, color);
        if dashed {
            p.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
        } else {
            p.add(egui::Shape::line(pts, stroke));
        }
    };
    let (green, red) = (fs::MINT, TEMP);
    // Observed underneath, so the forecast trace stays readable where they overlap.
    if let Some(o) = observed {
        trace(o, green.gamma_multiply(0.85), true, &|l| l.dewpt_c);
        trace(o, red.gamma_multiply(0.85), true, &|l| l.temp_c);
    }
    trace(s, green, false, &|l| l.dewpt_c);
    trace(s, red, false, &|l| l.temp_c);
    // Highlight layers where the lifted parcel is warmer than its environment.
    if let Some(parcel) = s.parcel() {
        let pts: Vec<egui::Pos2> = s
            .levels
            .iter()
            .zip(&parcel.trace_c)
            .filter(|(l, _)| l.pressure_hpa >= 195.0)
            .map(|(l, &t)| egui::pos2(x_of(t, l.pressure_hpa), y_of(l.pressure_hpa)))
            .collect();
        let env: Vec<egui::Pos2> = s
            .levels
            .iter()
            .filter(|l| l.pressure_hpa >= 195.0)
            .map(|l| egui::pos2(x_of(l.temp_c, l.pressure_hpa), y_of(l.pressure_hpa)))
            .collect();
        // Positive-area shading, one quad per layer where the parcel is warmer than the air.
        for i in 1..pts.len().min(env.len()) {
            if pts[i - 1].x > env[i - 1].x && pts[i].x > env[i].x {
                p.add(egui::Shape::convex_polygon(
                    vec![env[i - 1], pts[i - 1], pts[i], env[i]],
                    egui::Color32::from_rgba_unmultiplied(240, 90, 90, 34),
                    egui::Stroke::NONE,
                ));
            }
        }
        if pts.len() >= 2 {
            p.add(egui::Shape::line(pts, egui::Stroke::new(1.6, fs::GOLD)));
        }
    }
}

/// Hodograph: wind (u, v) at each level, connected surface→top, in knots.
fn hodograph(ui: &mut Ui, s: &Sounding, observed: Option<&Sounding>, size: egui::Vec2) {
    use egui::{pos2, vec2, Align2, FontId, Stroke};
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10., ui.visuals().extreme_bg_color);
    let title = rect.left_top() + vec2(12., 16.);
    p.text(
        title,
        Align2::LEFT_CENTER,
        "Hodograph",
        FontId::proportional(15.),
        fs::INK,
    );
    p.text(
        rect.right_top() + vec2(-12., 16.),
        Align2::RIGHT_CENTER,
        "Wind  /  kt",
        FontId::proportional(12.),
        fs::MUTED,
    );
    p.circle_filled(title + vec2(4., 21.), 3.5, fs::INK);
    p.text(
        title + vec2(14., 21.),
        Align2::LEFT_CENTER,
        "Surface",
        FontId::proportional(12.),
        fs::MUTED,
    );
    let a = title + vec2(85., 21.);
    p.line_segment([a, a + vec2(14., 0.)], Stroke::new(2., fs::ACCENT));
    p.text(
        a + vec2(20., 0.),
        Align2::LEFT_CENTER,
        "Wind profile",
        FontId::proportional(12.),
        fs::MUTED,
    );
    let center = rect.center() + vec2(0., 23.);
    let peak = s
        .levels
        .iter()
        .chain(
            observed
                .into_iter()
                .flat_map(|o| o.levels.iter())
                .filter(|l| l.pressure_hpa >= 250.),
        )
        .map(|l| (l.u_ms.hypot(l.v_ms) * 1.943_844) as f32)
        .fold(0., f32::max);
    let step = (peak / 40.).ceil().max(1.) * 10.;
    let max_kt = step * 4.;
    let r_px = (rect.width().min(rect.height() - 46.) / 2.) - 21.;
    let grid = Stroke::new(1., fs::EDGE);
    for (x, y, key) in [(0., -1., "N"), (1., 0., "E"), (0., 1., "S"), (-1., 0., "W")] {
        let delta = vec2(x, y);
        p.line_segment([center, center + delta * r_px], grid);
        p.text(
            center + delta * (r_px + 12.),
            Align2::CENTER_CENTER,
            key,
            FontId::proportional(11.),
            fs::MUTED,
        );
    }
    for ring in 1..=4 {
        let kt = step * ring as f32;
        let r = r_px * kt / max_kt;
        p.circle_stroke(center, r, grid);
        p.text(
            pos2(center.x - r, center.y + 3.),
            Align2::CENTER_TOP,
            format!("{kt:.0}"),
            FontId::proportional(10.5),
            fs::MUTED,
        );
    }

    let to_px = |u_ms: f64, v_ms: f64| {
        let (u_kt, v_kt) = (u_ms * 1.943_844, v_ms * 1.943_844);
        // East = +x, North = +y (up on screen).
        egui::pos2(
            center.x + r_px * (u_kt as f32 / max_kt),
            center.y - r_px * (v_kt as f32 / max_kt),
        )
    };
    // The observed hodograph is dashed and dimmer, drawn first so the forecast sits on top. Its
    // levels are thinned to the plotted layer: a 111-level radiosonde otherwise draws a hairball
    // of stratospheric wind above everything a chaser cares about.
    if let Some(o) = observed {
        let opts: Vec<egui::Pos2> = o
            .levels
            .iter()
            .filter(|l| l.pressure_hpa >= 250.0)
            .map(|l| to_px(l.u_ms, l.v_ms))
            .collect();
        if opts.len() >= 2 {
            p.extend(egui::Shape::dashed_line(
                &opts,
                egui::Stroke::new(2.0, fs::ACCENT.gamma_multiply(0.7)),
                5.0,
                4.0,
            ));
        }
    }
    let pts: Vec<egui::Pos2> = s.levels.iter().map(|l| to_px(l.u_ms, l.v_ms)).collect();
    if pts.len() >= 2 {
        p.add(egui::Shape::line(
            pts.clone(),
            egui::Stroke::new(2.0, fs::ACCENT),
        ));
    }
    if let Some(sfc) = pts.first() {
        p.circle_filled(*sfc, 3.0, egui::Color32::WHITE); // surface marker
    }
}
