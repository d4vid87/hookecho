//! Inset shares the painted station readout with the floating console.
use super::*;
use crate::app::lean_chrome::arrange;
use crate::app::lean_chrome::interfaces;
use crate::settings::ToolbarKey;

fn button(ui: &Ui, r: Rect, name: &str, hint: &str) -> Response {
    let res = ui
        .interact(r, ui.id().with(name), Sense::click())
        .named_hint(name, hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if res.hovered() || res.has_focus() {
        ui.painter()
            .rect_filled(r.shrink(1.), 4, crate::workspace_style::active().selected());
    }
    res
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn inset_station(&mut self, ui: &mut Ui, r: Rect) {
        let c = self.studio_ink();
        let info = self.scan_readout(false);
        let top = r.with_max_y(r.center().y);
        let bottom = r.with_min_y(top.bottom());
        let site = top.with_max_x(top.left() + 76.);
        let stamp = top.with_min_x(site.right()).with_max_x(top.right() - 103.);
        let status = top.with_min_x(stamp.right());
        let choose_site = arrange::control(ui, "Site", site, |ui, site| {
            text(
                ui,
                site,
                Align2::CENTER_CENTER,
                &format!("{} {}", info.displayed, ph::CARET_DOWN),
                15.,
                c.text,
            );
            button(ui, site, "Choose radar station", &info.hint)
        });
        if choose_site.clicked() {
            self.site_dialog = Some(Default::default());
        }
        let date = arrange::control(ui, "Scan time", stamp, |ui, stamp| {
            let date = button(
                ui,
                stamp,
                "Station replay date",
                "Choose a date or past storm",
            );
            text(
                ui,
                stamp.shrink(5.),
                Align2::LEFT_CENTER,
                &info.age,
                11.5,
                c.muted(),
            );
            text(
                ui,
                stamp.shrink(5.),
                Align2::RIGHT_CENTER,
                &info.clock,
                12.5,
                c.text,
            );
            date
        });
        self.archive_menu(&date);
        let view = &self.views[self.active];
        let running = view.timeline.playing;
        let state = match info.state.as_str() {
            "Replay paused" => format!("{} Paused", ph::PAUSE),
            "LIVE · Loop off" => "Live · Loop off".into(),
            s => s.replace(" of ", "/"),
        };
        let toggle = arrange::control(ui, "Loop status", status, |ui, status| {
            let toggle = button(
                ui,
                status,
                if running {
                    "Station pause"
                } else {
                    "Station play"
                },
                &info.hint,
            );
            text(
                ui,
                status,
                Align2::CENTER_CENTER,
                &state,
                12.,
                if info.caution && c.bg.r() < 160 {
                    AMBER
                } else {
                    c.secondary
                },
            );
            toggle
        });
        let moment = view.moment;
        let product = match moment {
            Moment::Reflectivity => "Reflectivity",
            Moment::Velocity if view.srv => "Storm velocity",
            Moment::Velocity => "Velocity",
            Moment::CorrelationCoefficient => "Particle mix",
            Moment::DifferentialReflectivity => "Drop shape",
            _ => moment.short_name(),
        };
        let (source, angle) = self.radar_values();
        let level = if source == "Auto" && !info.level.is_empty() {
            info.level
        } else {
            source
        };
        let gate = self.rain_map();
        let filter = if gate {
            view.active_threshold()
                .map_or_else(|| "Off".into(), |v| format!("{v} dBZ"))
        } else {
            "Colors".into()
        };
        let separator = |ui: &Ui, cell: Rect| {
            ui.painter().vline(
                cell.left(),
                cell.y_range().shrink(6.),
                Stroke::new(1., c.border),
            )
        };
        separator(ui, stamp);
        separator(ui, status);
        let mut x = bottom.left();
        let mut field = |id: &str, width: f32, value: &str, name: &str, hint: &str, fg: Color32| {
            let cell = bottom.with_min_x(x).with_max_x(x + width);
            if x > bottom.left() {
                separator(ui, cell);
            }
            x += width;
            arrange::control(ui, id, cell, |ui, cell| {
                let res = button(ui, cell, name, hint);
                text(ui, cell, Align2::CENTER_CENTER, value, 13., fg);
                res
            })
        };
        let choose = field(
            "Product",
            122.,
            &format!("{product}  {}", ph::CARET_DOWN),
            "Choose radar product",
            crate::products::name(moment, view.srv),
            c.accent,
        );
        let detail = field(
            "Source",
            89.,
            &format!("{level}  {}", ph::CARET_DOWN),
            "Radar detail",
            &format!("Source · {source} · {}", info.level),
            c.text,
        );
        let tilt = field(
            "Tilt",
            65.,
            &format!("{angle}  {}", ph::CARET_DOWN),
            "Radar tilt",
            "Choose elevation",
            c.text,
        );
        let colors = field(
            "Filter",
            90.,
            &format!("{}  {filter}", ph::SLIDERS_HORIZONTAL),
            if gate {
                "Adjust station gate filter"
            } else {
                "Product colors"
            },
            "Map & colors · Display filter",
            c.text,
        );
        if toggle.clicked() {
            self.toggle_radar_loop();
        }
        if detail.clicked() || tilt.clicked() {
            interfaces::queue_shortcut(ui.ctx(), ToolbarKey::Detail);
        }
        if colors.clicked() {
            open_colors(ui.ctx(), moment);
        }
        self.moment_menu(&choose);
    }
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn edge_scale(
        &mut self,
        ctx: &egui::Context,
        map: Rect,
        footer: Rect,
    ) {
        self.render_edge_scale(ctx, map, footer, None);
    }

    pub(in crate::app::lean_chrome) fn phone_edge_scale(
        &mut self,
        ctx: &egui::Context,
        map: Rect,
        left: bool,
    ) -> bool {
        self.render_edge_scale(ctx, map, map.with_min_y(map.bottom()), Some(left))
    }

    fn render_edge_scale(
        &mut self,
        ctx: &egui::Context,
        map: Rect,
        footer: Rect,
        phone_left: Option<bool>,
    ) -> bool {
        use crate::app::lean_chrome::layout::Part::Legend;
        let custom = self
            .instrument_plan
            .filter(|p| p.detached(Legend))
            .map(|p| p.get(Legend));
        let v = &self.views[self.active];
        if !v.show_legend
            || !v.show_radar
            || self.radar_hidden_by_layer(self.active)
            || self.map_margin_open()
        {
            return false;
        }
        // Stack below projection and the horizontal zoom group. Short windows
        // omit the latter. Keep the entire scale above the scrubber.
        let space = footer.top() - map.top();
        let top = map.top()
            + if phone_left.is_some() {
                0.
            } else if space >= 365. {
                130.
            } else {
                78.
            };
        let room = footer.top() - top - 6.;
        if room < 82. {
            return false;
        }
        let h = room.min(244.);
        let y = (map.center().y - h * 0.5).clamp(top, (footer.top() - h - 6.).max(top));
        let moment = v.moment;
        let (factor, units) = crate::app::display_units(moment, &self.settings);
        let table = v
            .appearance
            .table(&self.palettes, moment, self.settings.theme);
        let bounds = (
            v.active_threshold(),
            v.appearance.upper_bounds[moment.index()],
        );
        let c = self.studio_ink();
        let width = if moment == Moment::Reflectivity {
            48.
        } else {
            58.
        };
        let (area, width, h) = if let Some(g) = custom {
            (g.area(ctx, Legend), 58., 244.)
        } else {
            (
                egui::Area::new("Inset radar legend".into())
                    .order(egui::Order::Middle)
                    .constrain_to(map)
                    .fixed_pos(pos2(
                        if phone_left == Some(true) {
                            map.left()
                        } else {
                            map.right() - width
                        },
                        y,
                    )),
                width,
                h,
            )
        };
        let mut clicked = false;
        let area = area.show(ctx, |ui| {
            let (r, res) = ui.allocate_exact_size(vec2(width, h), Sense::click_and_drag());
            clicked = res.clicked();
            let p = ui.painter_at(r);
            p.rect(
                r,
                6,
                c.surface,
                Stroke::new(1., c.border),
                StrokeKind::Inside,
            );
            let title = if v.srv && moment == Moment::Velocity {
                "SRV"
            } else {
                moment.short_name()
            };
            text(
                ui,
                r.with_max_y(r.top() + 20.),
                Align2::CENTER_CENTER,
                title,
                12.,
                c.text,
            );
            text(
                ui,
                r.with_min_y(r.top() + 18.).with_max_y(r.top() + 32.),
                Align2::CENTER_CENTER,
                units,
                11.,
                c.muted(),
            );
            let bar = Rect::from_min_max(
                pos2(r.right() - 13., r.top() + 43.),
                r.right_bottom() - vec2(2., 12.),
            );
            let (lo, hi) = crate::ui::legend::paint_scale(&p, bar, moment, &table, bounds, true);
            let (low, high) = (lo * factor, hi * factor);
            let range = high - low;
            if !range.is_finite() || range <= 0. {
                return;
            }
            let y_of = |v: f32| bar.bottom() - (v - low) / range * bar.height();
            let digits = if range < 2. {
                2
            } else if range < 20. {
                1
            } else {
                0
            };
            let label = |v: f32| {
                let y = y_of(v);
                p.text(
                    pos2(bar.left() - 6., y),
                    Align2::RIGHT_CENTER,
                    format!("{v:.digits$}"),
                    FontId::proportional(11.),
                    c.text,
                );
                p.hline(
                    bar.left() - 4.0..=bar.left() - 1.,
                    y,
                    Stroke::new(1., c.muted()),
                );
            };
            label(low);
            label(high);
            let step = crate::ui::legend::round_step(range, (bar.height() / 30.).clamp(2., 10.));
            let first = (low / step).ceil();
            for i in 0..=10 {
                let value = (first + i as f32) * step;
                let y = y_of(value);
                if y >= bar.top() + 15. && y <= bar.bottom() - 15. {
                    label(value);
                }
            }
            for bound in [bounds.0, bounds.1].into_iter().flatten() {
                if bound > lo && bound < hi {
                    p.hline(
                        bar.x_range(),
                        y_of(bound * factor),
                        Stroke::new(2., c.accent),
                    );
                }
            }
            crate::ui::a11y::record_target(&res, "Radar color scale");
            if let Some(point) = res.interact_pointer_pos().or_else(|| res.hover_pos()) {
                let y = point.y.clamp(bar.top(), bar.bottom());
                let value = low + range * (bar.bottom() - y) / bar.height();
                let mut label = format!("{value:.prec$} {units}", prec = digits.max(1));
                if moment == Moment::Velocity && value.abs() >= 0.05 {
                    label.push_str(if value < 0. { " · Toward" } else { " · Away" });
                }
                let transform = ctx
                    .layer_transform_to_global(res.layer_id)
                    .unwrap_or_default();
                let real = transform * r;
                let y = (transform * pos2(0., y)).y;
                let bar = transform * bar;
                let left = real.left() - map.left() > 132.;
                let at = pos2(
                    if left {
                        real.left() - 8.
                    } else {
                        real.right() + 8.
                    },
                    y,
                );
                let g = p.layout_no_wrap(label, FontId::proportional(13.), c.text);
                let bubble = (if left {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                })
                .anchor_size(at, g.size());
                let overlay = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, res.id));
                overlay.rect_filled(bubble.expand(5.), 5, c.surface);
                overlay.galley(bubble.min, g, c.text);
                overlay.hline(bar.x_range(), y, Stroke::new(2., Color32::WHITE));
            }
        });
        #[cfg(target_arch = "wasm32")]
        let bounds = arrange::layer(
            ctx,
            "Color scale",
            area.response.layer_id,
            area.response.rect,
            custom.map_or_else(Default::default, |g| {
                egui::emath::TSTransform::new(g.rect.min.to_vec2(), g.zoom)
            }),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let bounds = custom.map_or(area.response.rect, |g| g.rect);
        self.mobile_occlusion.push(bounds);
        clicked
    }
}
