//! Almanac and Lookout share the data that is already on the map. Changing a
//! featured reading does not change the radar product, frame or map camera.
use super::{presets::cells as column, *};
use crate::{
    app::weather_layers::Layer,
    geo,
    render::mercator::{lonlat_to_world, world_to_lonlat},
    settings::{Marker, TempUnit},
    timefmt,
    ui::marker_window::builtin_icon,
};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};
use egui_phosphor::regular as ph;
use wxdata::metar::SurfaceOb;

const WHITE: Color32 = Color32::WHITE;
const PAPER: Color32 = Color32::from_rgb(247, 251, 255);
const INK: Color32 = Color32::from_rgb(23, 47, 66);
const SLATE: Color32 = Color32::from_rgb(68, 94, 115);
const BLUE: Color32 = Color32::from_rgb(29, 90, 150);
const ICE: Color32 = Color32::from_rgb(220, 237, 254);
const PINE: Color32 = Color32::from_rgb(17, 63, 60);
const LEAF: Color32 = Color32::from_rgb(22, 88, 82);
const MINT: Color32 = Color32::from_rgb(224, 236, 231);
const HAZE: Color32 = Color32::from_rgb(243, 247, 244);
const GOLD: Color32 = Color32::from_rgb(255, 218, 143);

fn line(ui: &Ui, r: Rect, y: f32, text: &str, size: f32, ink: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(1.));
    let p = ui.painter_at(r);
    let galley = p.layout_job(job);
    p.galley(pos2(r.left(), y - galley.size().y / 2.), galley, ink);
}

fn center(ui: &Ui, r: Rect, label: &str, size: f32, ink: Color32) {
    ui.painter_at(r).text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        ink,
    );
}

fn hit(ui: &Ui, r: Rect, id: Id) -> Response {
    ui.interact(r, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn button(ui: &Ui, r: Rect, name: &str, label: &str, ink: Color32, fill: Color32) -> Response {
    let res = hit(ui, r, ui.id().with(name)).named(name);
    let hot = res.hovered() || res.has_focus();
    ui.painter().rect(
        r.shrink(2.),
        10,
        if hot {
            fill.lerp_to_gamma(ink, 0.11)
        } else {
            fill
        },
        if hot {
            Stroke::new(1., ink)
        } else {
            Stroke::NONE
        },
        StrokeKind::Inside,
    );
    center(
        ui,
        r,
        label,
        if label.chars().count() == 1 { 19. } else { 13. },
        ink,
    );
    res
}

// Reuse the landing artwork. Load once, only when this interface is opened.
fn sky(ui: &Ui, r: Rect) {
    let Some(image) = super::artwork::image(ui, "almanac") else {
        ui.painter().rect_filled(r, 0, INK);
        return;
    };
    let a = (r.aspect_ratio() / image.aspect_ratio()).max(0.01);
    let uv = Rect::from_min_size(
        pos2((1. - a.min(1.)) * 0.60, (1. - (1. / a).min(1.)) * 0.5),
        vec2(a.min(1.), (1. / a).min(1.)),
    );
    let p = ui.painter_at(r);
    p.image(image.id(), r, uv, WHITE);
    let mut wash = egui::Mesh::default();
    for (corner, alpha) in [
        (r.left_top(), 185),
        (r.right_top(), 54),
        (r.right_bottom(), 128),
        (r.left_bottom(), 214),
    ] {
        wash.colored_vertex(corner, Color32::from_rgba_unmultiplied(4, 25, 44, alpha));
    }
    wash.add_triangle(0, 1, 2);
    wash.add_triangle(2, 3, 0);
    p.add(wash);
}

// Preserve less-than and greater-than visibility qualifiers. Do not infer
// visibility from the flight category, ceiling or the remarks section.
fn visibility(raw: &str, metric: bool) -> Option<String> {
    let mut previous = "";
    for part in raw
        .split_ascii_whitespace()
        .take_while(|s| !matches!(*s, "RMK" | "TEMPO" | "BECMG"))
    {
        if let Some(v) = part.strip_suffix("SM") {
            let prefix = match v.as_bytes().first() {
                Some(b'M') => "<",
                Some(b'P') => ">",
                _ => "",
            };
            let digits = &v[prefix.len()..];
            // The ICAO station identifier itself can end in SM (e.g. KDSM).
            if !digits.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                continue;
            }
            let value = if let Some((n, d)) = digits.split_once('/') {
                let base = previous.parse::<u8>().unwrap_or(0);
                f64::from(base)
                    + f64::from(n.parse::<u8>().ok()?) / f64::from(d.parse::<u8>().ok()?)
            } else {
                digits.parse::<f64>().ok()?
            };
            if !(0.0..=999.0).contains(&value) {
                return None;
            }
            return Some(if metric {
                format!("{prefix}{:.1} km", value * geo::KM_PER_MILE)
            } else {
                format!("{prefix}{value} mi")
            });
        }
        previous = part;
    }
    None
}

fn condition(ob: &SurfaceOb) -> (&'static str, &'static str) {
    for code in ob
        .raw
        .split_ascii_whitespace()
        .take_while(|s| !matches!(*s, "RMK" | "TEMPO" | "BECMG"))
    {
        match code.trim_start_matches(['+', '-']) {
            "TSRA" | "TSRAGR" | "TSRAGS" => return (ph::CLOUD_LIGHTNING, "Thunderstorm with rain"),
            "TS" => return (ph::CLOUD_LIGHTNING, "Thunderstorm"),
            "VCTS" => return (ph::CLOUD_LIGHTNING, "Thunderstorm nearby"),
            "RA" => return (ph::CLOUD_RAIN, "Rain"),
            "SHRA" => return (ph::CLOUD_RAIN, "Rain showers"),
            "FZRA" => return (ph::CLOUD_RAIN, "Freezing rain"),
            "SN" | "SHSN" => return (ph::CLOUD_SNOW, "Snow"),
            "FG" => return (ph::CLOUD_FOG, "Fog"),
            "BR" => return (ph::CLOUD_FOG, "Mist"),
            _ => {}
        }
    }
    (ph::BROADCAST, "Station report")
}

fn temperature(c: Option<f32>, unit: TempUnit) -> String {
    c.map_or_else(
        || "—".into(),
        |t| format!("{:.0}{}", unit.from_c(t), unit.label()),
    )
}

fn readings(ob: &SurfaceOb, unit: TempUnit, metric: bool) -> [String; 6] {
    let speed = |v| {
        if metric {
            format!("{:.0} km/h", v * 1.852_f32)
        } else {
            format!("{:.0} mph", v * 1.15078_f32)
        }
    };
    let missing = || "—".to_string();
    [
        temperature(ob.temp_c, unit),
        temperature(ob.dewp_c, unit),
        match ob.wspd_kt {
            Some(0.) => "Calm".into(),
            Some(v) => speed(v),
            None => missing(),
        },
        ob.temp_c.zip(ob.dewp_c).map_or_else(missing, |(t, d)| {
            format!("{:.0}%", wxdata::stations::rh_from_dewpoint(t, d))
        }),
        visibility(&ob.raw, metric).unwrap_or_else(missing),
        ob.wgst_kt.map_or_else(missing, speed),
    ]
}

const METRICS: [(&str, &str, &str); 6] = [
    ("Temperature", "Temp", ph::THERMOMETER),
    ("Dew point", "Dew", ph::DROP),
    ("Wind", "Wind", ph::WIND),
    ("Humidity", "RH", ph::CLOUD_RAIN),
    ("Visibility", "Vis", ph::EYE),
    ("Gust", "Gust", ph::NAVIGATION_ARROW),
];

fn metric_grid(ui: &Ui, area: Rect, values: &[String; 6], active: usize, key: Id, compact: bool) {
    for (i, (title, short, icon)) in METRICS.into_iter().enumerate() {
        let cell = if compact {
            column(area, i, 6)
        } else {
            let half = area.height() * 0.5;
            let row = Rect::from_min_size(
                area.min + vec2(0., (i / 3) as f32 * half),
                vec2(area.width(), half),
            );
            column(row, i % 3, 3)
        };
        let selected = i == active;
        let res = hit(ui, cell, key.with(i))
            .named_toggle(&format!("Feature {title} · {}", values[i]), selected);
        let hot = res.hovered() || res.has_focus();
        if selected || hot {
            ui.painter().rect(
                cell.shrink(1.),
                8,
                if selected { ICE } else { WHITE },
                Stroke::new(
                    1.,
                    if hot {
                        BLUE
                    } else {
                        Color32::from_rgb(168, 202, 233)
                    },
                ),
                StrokeKind::Inside,
            );
        }
        let mid = cell.center().y;
        if compact {
            center(ui, cell.translate(vec2(0., -10.)), short, 11.5, SLATE);
            let font = if values[i].len() > 6 && cell.width() < 70. {
                10.
            } else {
                13.
            };
            center(ui, cell.translate(vec2(0., 10.)), &values[i], font, INK);
        } else {
            let inner = cell.shrink2(vec2(8., 2.));
            let label = if cell.width() < 102. && i == 0 {
                "Temp"
            } else {
                title
            };
            line(
                ui,
                inner,
                mid - 12.,
                &format!("{icon}  {label}"),
                12.,
                SLATE,
            );
            let size = if values[i].len() > 6 { 17. } else { 20. };
            line(ui, inner, mid + 11., &values[i], size, INK);
        }
        if res.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(key, i));
        }
    }
}

fn station_name(ob: &SurfaceOb) -> &str {
    if ob.name.trim().is_empty() {
        &ob.icao
    } else {
        ob.name.split(',').next().unwrap_or(&ob.icao)
    }
}

impl HookEchoApp {
    pub(super) fn almanac_panel(&mut self, ui: &mut Ui, compact: bool) {
        let panel = ui.max_rect();
        let compact = panel.height() < 410. || (compact && panel.width() < 286.);
        let h = if compact {
            (panel.height() - 56.).max(62.)
        } else {
            (panel.height() * 0.47).clamp(170., (panel.height() - 240.).max(170.))
        };
        let cover = panel.with_max_y(panel.top() + h);
        ui.painter().rect_filled(panel, 0, PAPER);
        sky(ui, cover);

        let cam = self.views[self.active].camera;
        let (x, y) = world_to_lonlat(cam.center.0, cam.center.1);
        let bounds = self.view_bounds();
        let obs = &self.weather_layers.obs;
        let selected = obs.station_selection();
        let metric = self.metric();
        let unit = self.settings.temp_unit;
        let tz = self.active_tz();
        let frame = self.weather_reference_time().map(|t| t.timestamp());
        let enabled = self.layer_obs_on();
        // Keep the closest four reports in a stable order. A map-selected
        // station stays featured even if it is outside this shortlist.
        let mut nearby: Vec<(f64, &SurfaceOb)> = Vec::with_capacity(5);
        let mut picked = None;
        if enabled {
            if let Some(scan) = frame {
                for ob in obs
                    .in_view(bounds)
                    .filter(|o| o.obs_time.is_some_and(|t| (0..=5400).contains(&(scan - t))))
                {
                    if selected == Some(ob.icao.as_str()) {
                        picked = Some(ob);
                    }
                    let km = geo::great_circle([x, y], [ob.lon, ob.lat]).0;
                    let i = nearby.partition_point(|(d, _)| *d <= km);
                    if i < 4 {
                        nearby.insert(i, (km, ob));
                        nearby.truncate(4);
                    }
                }
            }
        }
        let selected = picked.or_else(|| nearby.first().map(|v| v.1));
        let Some(ob) = selected else {
            let off = !self.weather_layers.almanac_obs;
            let status = if off {
                "Surface observations are off".into()
            } else if !enabled {
                "Observations pause in forecast views".into()
            } else {
                self.layers_obs_subtitle()
            };
            let reading = cover.shrink2(vec2(16., 0.));
            line(
                ui,
                reading,
                cover.center().y - 13.,
                "Surface report",
                if compact { 20. } else { 28. },
                WHITE,
            );
            line(ui, reading, cover.center().y + 14., &status, 14., ICE);
            let btn = Rect::from_center_size(
                pos2(panel.center().x, cover.bottom() + 28.),
                vec2((panel.width() - 24.).min(284.), 44.),
            );
            let title = if off {
                "Show surface observations"
            } else {
                "Station settings"
            };
            if button(ui, btn, title, title, BLUE, ICE).clicked() {
                if off {
                    self.weather_layers.almanac_obs = true;
                } else {
                    self.inspect_weather_layer(Layer::Obs);
                }
            }
            if !compact {
                line(
                    ui,
                    panel.shrink2(vec2(18., 0.)),
                    cover.bottom() + 84.,
                    "Reports follow the displayed scan.",
                    14.,
                    SLATE,
                );
                line(
                    ui,
                    panel.shrink2(vec2(18., 0.)),
                    cover.bottom() + 106.,
                    "Zoom out to see more stations.",
                    14.,
                    SLATE,
                );
            }
            return;
        };
        let key = Id::new("almanac_featured_measurement");
        let i = ui
            .ctx()
            .data(|d| d.get_temp::<usize>(key))
            .unwrap_or(0)
            .min(5);
        let values = readings(ob, unit, metric);
        let ob_time = ob.obs_time.and_then(|s| DateTime::from_timestamp(s, 0));
        let clock = ob_time.map_or_else(String::new, |t| timefmt::fmt_date_clock(t, tz));
        let seconds = frame.zip(ob.obs_time).map_or(0, |(a, b)| a - b);
        let age_ink = if seconds >= 45 * 60 { GOLD } else { ICE };
        let mut choose = None;
        let (detail, focus);
        if compact {
            let top = cover.shrink2(vec2(9., 0.));
            let title = top.with_max_x(top.right() - 96.);
            let value = if values[i].len() > 6 { 20. } else { 27. };
            let offset = (title.width() - 67.).clamp(65., 100.);
            line(
                ui,
                title.with_max_x(title.left() + offset),
                top.center().y - 14.,
                &values[i],
                value,
                WHITE,
            );
            line(
                ui,
                title.with_min_x(title.left() + offset + 2.),
                top.center().y - 13.,
                &format!("{}  {}", ob.icao, ph::CARET_DOWN),
                14.,
                WHITE,
            );
            line(
                ui,
                title,
                top.center().y + 14.,
                &format!("{} · {clock}", METRICS[i].1),
                11.5,
                age_ink,
            );
            let switch =
                hit(ui, title, ui.id().with("almanac-station")).named("Choose nearby station");
            egui::Popup::menu(&switch).width(218.).show(|ui| {
                for (d, st) in &nearby {
                    let text = format!(
                        "{}   {}    {}",
                        st.icao,
                        temperature(st.temp_c, unit),
                        geo::fmt_distance(*d, metric, 1)
                    );
                    if ui
                        .add_sized([ui.available_width(), 43.], egui::Button::new(text))
                        .named_toggle(&format!("Show {}", st.icao), st.icao == ob.icao)
                        .clicked()
                    {
                        choose = Some(st.icao.clone());
                        ui.close();
                    }
                }
            });
            let tools =
                Rect::from_center_size(pos2(top.right() - 46., top.center().y), vec2(92., 44.));
            focus = button(
                ui,
                column(tools, 0, 2),
                "Center station on map",
                ph::CROSSHAIR,
                WHITE,
                BLUE,
            )
            .clicked();
            detail = button(
                ui,
                column(tools, 1, 2),
                "METAR details",
                ph::FILE_TEXT,
                WHITE,
                BLUE,
            )
            .clicked();
            metric_grid(ui, panel.with_min_y(cover.bottom()), &values, i, key, true);
        } else {
            let mid = cover.center().y;
            let inner = cover.shrink2(vec2(20., 0.));
            let dy = (h / 225.).clamp(0.72, 1.22);
            let (glyph, weather) = condition(ob);
            let source = if ob.name.is_empty() {
                "SURFACE REPORT".into()
            } else {
                format!("SURFACE REPORT    ·    {}", ob.icao)
            };
            line(ui, inner, mid - 87. * dy, &source, 11.5, ICE);
            line(
                ui,
                inner.with_max_x(inner.right() - 46.),
                mid - 60. * dy,
                station_name(ob),
                23. * dy,
                WHITE,
            );
            let locate =
                Rect::from_center_size(pos2(inner.right() - 19., mid - 60. * dy), vec2(42., 42.));
            focus = button(
                ui,
                locate,
                "Center station on map",
                ph::CROSSHAIR,
                WHITE,
                Color32::from_white_alpha(31),
            )
            .clicked();
            let font = if values[i].len() > 6 { 46. } else { 67. };
            line(ui, inner, mid - 6. * dy, &values[i], font * dy, WHITE);
            line(
                ui,
                inner,
                mid + 46. * dy,
                &format!("{glyph}  {weather}"),
                16.,
                WHITE,
            );
            line(
                ui,
                inner,
                mid + 69. * dy,
                &format!("{} · {clock}", METRICS[i].0),
                13.,
                age_ink,
            );
            line(
                ui,
                inner,
                mid + 90. * dy,
                &match seconds {
                    0 => "METAR  ·  At scan time".into(),
                    1..60 => "METAR  ·  <1 min before scan".into(),
                    n => format!("METAR  ·  {} min before scan", n / 60),
                },
                12.,
                age_ink,
            );
            let inner = panel.shrink2(vec2(13., 0.));
            let header = inner
                .with_min_y(cover.bottom() + 3.)
                .with_max_y(cover.bottom() + 46.);
            line(
                ui,
                header.shrink2(vec2(5., 0.)),
                header.center().y,
                "At the station",
                16.,
                INK,
            );
            detail = button(
                ui,
                header.with_min_x(header.right() - 108.),
                "METAR details",
                &format!("METAR  {}", ph::CARET_RIGHT),
                BLUE,
                ICE,
            )
            .clicked();
            let metrics = inner
                .with_min_y(header.bottom() + 2.)
                .with_max_y(header.bottom() + 122.);
            metric_grid(ui, metrics, &values, i, key, false);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("nearby-reports")
                    .max_rect(inner.with_min_y(metrics.bottom() + 8.)),
            );
            egui::ScrollArea::vertical()
                .min_scrolled_height(32.)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    for &(km, st) in &nearby {
                        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 52.));
                        let active = st.icao == ob.icao;
                        let res = hit(ui, r, ui.id().with(&st.icao))
                            .named_toggle(&format!("Show {} · {}", st.icao, st.name), active);
                        let hot = res.hovered() || res.has_focus();
                        ui.painter().rect(
                            r,
                            9,
                            if active || hot { ICE } else { WHITE },
                            Stroke::new(
                                1.,
                                if hot {
                                    BLUE
                                } else {
                                    Color32::from_rgb(204, 220, 233)
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        let body = r.shrink2(vec2(12., 0.));
                        line(
                            ui,
                            body.with_max_x(body.right() - 63.),
                            r.center().y - 9.,
                            station_name(st),
                            14.5,
                            INK,
                        );
                        let t = st
                            .obs_time
                            .and_then(|s| DateTime::from_timestamp(s, 0))
                            .map_or_else(String::new, |t| timefmt::fmt_clock(t, tz, false));
                        let sub = if st.name.is_empty() {
                            t
                        } else {
                            format!("{} · {t}", st.icao)
                        };
                        line(
                            ui,
                            body.with_max_x(body.right() - 63.),
                            r.center().y + 10.,
                            &format!("{sub} · {}", geo::fmt_distance(km, metric, 1)),
                            11.5,
                            SLATE,
                        );
                        ui.painter().text(
                            body.right_center(),
                            Align2::RIGHT_CENTER,
                            temperature(st.temp_c, unit),
                            FontId::proportional(17.),
                            BLUE,
                        );
                        if res.clicked() {
                            choose = Some(st.icao.clone());
                        }
                    }
                });
        }
        if let Some(icao) = choose {
            self.weather_layers.obs.select_station(icao);
        } else if focus || detail {
            let center = lonlat_to_world(ob.lon, ob.lat);
            let icao = ob.icao.clone();
            self.weather_layers.obs.select_station(icao);
            if focus {
                // Inspecting a METAR must not silently retune the NEXRAD site.
                for (index, view) in self.views.iter_mut().enumerate() {
                    if index == self.active || self.link_cameras {
                        view.camera.center = center;
                        view.camera.zoom = cam.zoom.max(8.);
                        view.camera_motion.cancel();
                        view.camera_placed = true;
                    }
                }
            }
            if detail {
                self.inspect_weather_layer(Layer::Obs);
            }
        }
    }
}

// A saved point may be outside a polygon that touches its radius. Never turn a
// missing warning feed or an unloaded archive frame into an all-clear.
#[derive(Clone)]
struct PlaceStatus {
    relation: &'static str,
    warning: Option<(String, String)>,
    caveat: Option<&'static str>,
}

#[derive(Clone)]
struct SavedStatus {
    frame: DisplayedOverlayFrame,
    generations: (u64, u64),
    point: (f64, f64, f64),
    when: Instant,
    status: PlaceStatus,
}

fn place_card(
    ui: &Ui,
    r: Rect,
    m: &Marker,
    status: &PlaceStatus,
    selected: bool,
    metric: bool,
) -> Response {
    let name = if m.name.trim().is_empty() {
        "Saved place"
    } else {
        m.name.trim()
    };
    let radius = if m.alert_radius_mi > 0. {
        geo::fmt_distance(m.alert_radius_mi * geo::KM_PER_MILE, metric, 0)
    } else {
        "Pin only".into()
    };
    let detail = status.warning.as_ref().map_or("", |(_, s)| s.as_str());
    let info = status
        .caveat
        .filter(|_| detail.is_empty())
        .unwrap_or(status.relation);
    let label = format!("{name} · {radius} · {info} {detail}");
    let response = hit(ui, r, ui.id().with(("lookout-card", &m.id))).named_toggle_hint(
        &format!("View radar at {name}"),
        selected,
        &label,
    );
    let hot = response.hovered() || response.has_focus();
    let fill = if selected {
        PINE
    } else if hot {
        MINT
    } else {
        WHITE
    };
    let ink = if selected { WHITE } else { PINE };
    let muted = if selected { MINT } else { SLATE };
    let p = ui.painter_at(r);
    p.rect(
        r,
        13,
        fill,
        Stroke::new(
            if hot { 2. } else { 1. },
            if hot {
                LEAF
            } else if selected {
                PINE
            } else {
                Color32::from_rgb(204, 219, 213)
            },
        ),
        StrokeKind::Inside,
    );
    let mark = Rect::from_center_size(r.left_center() + vec2(29., 0.), vec2(35., 35.));
    p.circle_filled(
        mark.center(),
        17.5,
        if selected {
            Color32::from_white_alpha(26)
        } else {
            HAZE
        },
    );
    let glyph = builtin_icon(m.icon.as_deref(), m.home).unwrap_or(ph::MAP_PIN);
    center(ui, mark, glyph, 18., ink);
    let body = r.with_min_x(r.left() + 55.).with_max_x(r.right() - 12.);
    let top = r.center().y - if detail.is_empty() { 10. } else { 17. };
    line(
        ui,
        body.with_max_x(body.right() - 55.),
        top,
        name,
        15.5,
        ink,
    );
    p.text(
        pos2(body.right(), top),
        Align2::RIGHT_CENTER,
        &radius,
        FontId::proportional(12.),
        muted,
    );
    let risk = if selected {
        GOLD
    } else {
        Color32::from_rgb(151, 67, 19)
    };
    let tint = if status.warning.is_some() || status.caveat.is_some() {
        risk
    } else {
        muted
    };
    line(ui, body, top + 21., info, 12., tint);
    if !detail.is_empty() {
        line(ui, body, top + 37., detail, 12., tint);
    }
    response
}

fn radius_picker(ui: &Ui, r: Rect, place: &Marker, metric: bool) -> Option<f64> {
    let (options, scale, suffix) = if metric {
        ([3, 8, 16, 32], geo::KM_PER_MILE, "km")
    } else {
        ([2, 5, 10, 20], 1., "mi")
    };
    ui.painter().rect_filled(r, 10, MINT);
    let mut change = None;
    for (i, n) in options.into_iter().enumerate() {
        let rect = column(r, i, 4);
        let active = (place.alert_radius_mi * scale).round() == f64::from(n);
        let label = format!("{n} {suffix}");
        let res = hit(ui, rect, ui.id().with(("lookout-radius", &place.id, n)))
            .named_toggle(&format!("{} watch radius {label}", place.name), active);
        let hot = res.hovered() || res.has_focus();
        if active || hot {
            ui.painter().rect(
                rect.shrink(3.),
                8,
                if active { LEAF } else { WHITE },
                if hot {
                    Stroke::new(1., PINE)
                } else {
                    Stroke::NONE
                },
                StrokeKind::Inside,
            );
        }
        center(ui, rect, &label, 13., if active { WHITE } else { PINE });
        if res.clicked() && !active {
            change = Some(f64::from(n) / scale);
        }
    }
    change
}

fn warning_for_place(
    features: &[GeoFeature],
    m: &Marker,
    frame: DisplayedOverlayFrame,
    caveat: Option<&'static str>,
) -> PlaceStatus {
    let live = frame == DisplayedOverlayFrame::Live;
    let at = frame.warning_time();
    let found = features
        .iter()
        .filter_map(|f| {
            // Archive windows already select the revision in force at the scan.
            let a = if live {
                lean_warnings::eligible(f, at)?
            } else {
                f.alert.as_ref()?
            };
            if !warning_tones::warning_in_bounds(f, f.bbox()?, m) {
                return None;
            }
            Some((f.contains(m.lon, m.lat), a))
        })
        .max_by_key(|(inside, a)| (lean_warnings::sort_warning(a), *inside));
    let relation = match found {
        Some((true, _)) => "Point inside warning",
        Some((false, _)) => "Radius overlaps · Pin outside",
        None if live => "No reported warning here",
        None => "No matching archived warning",
    };
    let warning = found.map(|(_, a)| (a.id.clone(), a.event.clone()));
    PlaceStatus {
        relation,
        warning,
        caveat,
    }
}

impl HookEchoApp {
    fn lookout_status(&self, ui: &Ui, m: &Marker) -> PlaceStatus {
        let key = Id::new(("lookout-status", &m.id));
        let frame = self.archive_warning_frame();
        let generations = (self.overlay_gen, self.archive_warning_generation);
        let point = (m.lon, m.lat, m.alert_radius_mi);
        if let Some(cached) = ui.ctx().data(|d| d.get_temp::<SavedStatus>(key)) {
            if cached.generations == generations
                && cached.frame == frame
                && cached.point == point
                && cached.when.elapsed().as_secs() < 1
            {
                return cached.status;
            }
        }
        let live = frame == DisplayedOverlayFrame::Live;
        let caveat = if live {
            let health = self.request_health(RequestLane::Feed("Weather alerts"));
            if health.last_update_failed()
                || health
                    .last_success
                    .is_some_and(|t| t > health.freshness_window)
            {
                Some("Warning updates delayed")
            } else if health.last_success.is_none() {
                Some("Checking warnings…")
            } else if !self
                .alert_coverage
                .covers_watch(warning_tones::watch_bounds(m.lon, m.lat, m.alert_radius_mi))
            {
                Some("Warning coverage incomplete")
            } else {
                None
            }
        } else {
            self.archive_warning_notice(frame)
        };
        let status = warning_for_place(self.active_alert_features(), m, frame, caveat);
        let cached = SavedStatus {
            frame,
            generations,
            point,
            when: Instant::now(),
            status: status.clone(),
        };
        ui.ctx().data_mut(|d| d.insert_temp(key, cached));
        status
    }

    pub(super) fn lookout_panel(&mut self, ui: &mut Ui, compact: bool) {
        let panel = ui.max_rect();
        let compact = panel.height() < 376. || (compact && panel.width() < 286.);
        let r = panel.shrink2(if compact {
            vec2(10., 4.)
        } else {
            vec2(20., 17.)
        });
        ui.painter().rect_filled(panel, 0, HAZE);
        let metric = self.metric();
        let places = &self.settings.markers;
        let chosen = self
            .selected_saved_place()
            .and_then(|id| crate::settings::marker_index(places, id))
            .or_else(|| places.iter().position(|m| m.home))
            .unwrap_or(0);
        let place = places.get(chosen);
        let live = self.archive_warning_frame() == DisplayedOverlayFrame::Live;
        let lead = if live {
            "Live warnings"
        } else {
            "Archived warnings"
        };
        let top = r.with_max_y(r.top() + 44.);
        let add = top.with_min_x(r.right() - 44.);
        if button(ui, add, "Add a place", ph::PLUS, PINE, MINT).clicked() {
            self.open_lean_location(None);
            return;
        }
        if place.is_none() || !compact {
            line(
                ui,
                top.with_max_x(add.left()),
                top.center().y,
                "My places",
                if compact { 20. } else { 25. },
                PINE,
            );
        }
        let Some(m) = place else {
            let s = top.bottom() + if compact { 11. } else { 30. };
            line(
                ui,
                r,
                s,
                "Save a place to check its warning radius.",
                13.,
                SLATE,
            );
            if !compact {
                line(
                    ui,
                    r,
                    s + 22.,
                    "Use + to search or use your location.",
                    13.,
                    SLATE,
                );
            }
            let (x, y) = self.views[self.active].camera.center;
            let (lon, lat, action) = match self.analysis_pin {
                Some([lon, lat]) => (lon, lat, "Save pinned point"),
                None => {
                    let (lon, lat) = world_to_lonlat(x, y);
                    (overlay::longitude_near(lon, 0.), lat, "Save map center")
                }
            };
            let button_y = if compact {
                s + 37.
            } else {
                // Identify the actual candidate point. These rings are an
                // illustration, never painted on the map as an alert radius.
                let h = (r.height() - 220.).clamp(92., 220.);
                let r = r.with_min_y(s + 44.).with_max_y(s + 44. + h);
                let p = ui.painter_at(r);
                p.rect_filled(r, 14, MINT);
                let dot = r.center() - vec2(0., 12.);
                let map = ui.painter_at(r.shrink(2.).with_max_y(r.bottom() - 28.));
                for i in [0.32, 0.52, 0.72] {
                    map.circle_stroke(dot, h * i, Stroke::new(1., LEAF.gamma_multiply(0.17)));
                }
                map.circle_filled(dot, 22., LEAF);
                center(
                    ui,
                    Rect::from_center_size(dot, vec2(36., 36.)),
                    ph::MAP_PIN,
                    23.,
                    WHITE,
                );
                center(
                    ui,
                    r.with_min_y(r.bottom() - 30.),
                    &format!("{lat:.4}°, {lon:.4}°"),
                    13.,
                    LEAF,
                );
                r.bottom() + 35.
            };
            let area = Rect::from_center_size(pos2(r.center().x, button_y), vec2(r.width(), 46.));
            if button(
                ui,
                area,
                action,
                &format!("{}   {action}", ph::MAP_PIN_PLUS),
                WHITE,
                LEAF,
            )
            .clicked()
            {
                self.new_lean_pin(lon, lat);
            }
            return;
        };
        let status = self.lookout_status(ui, m);
        let mut jump = None;
        let mut bulletin = None;
        let mut forecast = false;
        let (edit, radius);
        if compact {
            let pencil = top.with_min_x(add.left() - 45.).with_max_x(add.left());
            edit = button(
                ui,
                pencil,
                "Edit saved place",
                ph::PENCIL_SIMPLE,
                PINE,
                MINT,
            )
            .clicked();
            let pick = top.with_max_x(pencil.left() - 2.);
            let range = geo::fmt_distance(m.alert_radius_mi * geo::KM_PER_MILE, metric, 0);
            let selected = hit(ui, pick, ui.id().with("lookout-place")).named("Choose saved place");
            line(
                ui,
                pick.with_max_x(pick.right() - 26.),
                top.center().y - 8.,
                &m.name,
                17.,
                PINE,
            );
            line(
                ui,
                pick,
                top.center().y + 11.,
                &format!("{lead}  ·  {range} radius"),
                11.5,
                SLATE,
            );
            center(
                ui,
                pick.with_min_x(pick.right() - 26.),
                ph::CARET_DOWN,
                16.,
                LEAF,
            );
            egui::Popup::menu(&selected).width(266.).show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height(286.)
                    .show(ui, |ui| {
                        for (idx, p) in places.iter().enumerate() {
                            let (_, card) = ui.allocate_space(vec2(ui.available_width(), 70.));
                            if place_card(
                                ui,
                                card,
                                p,
                                &self.lookout_status(ui, p),
                                idx == chosen,
                                metric,
                            )
                            .clicked()
                            {
                                jump = Some(p.id.clone());
                                ui.close();
                            }
                        }
                    });
            });
            let details = r.with_min_y(top.bottom()).with_max_y(r.bottom() - 45.);
            if let Some((id, event)) = &status.warning {
                let label = format!("{event}  {}", ph::CARET_RIGHT);
                if hit(ui, details, ui.id().with("lookout-bulletin"))
                    .named("Open warning bulletin")
                    .clicked()
                {
                    bulletin = Some(id.clone());
                }
                line(
                    ui,
                    details,
                    details.center().y - 9.,
                    &label,
                    13.,
                    Color32::from_rgb(151, 67, 19),
                );
                line(
                    ui,
                    details,
                    details.center().y + 9.,
                    status.caveat.unwrap_or(status.relation),
                    12.,
                    PINE,
                );
            } else {
                line(
                    ui,
                    details,
                    details.center().y,
                    status.caveat.unwrap_or(status.relation),
                    13.,
                    SLATE,
                );
            }
            radius = radius_picker(ui, r.with_min_y(r.bottom() - 44.), m, metric);
        } else {
            line(ui, r, top.bottom() + 11., lead, 13., SLATE);
            let y = top.bottom() + 37.;
            let avail =
                (r.bottom() - y - 158. - if status.caveat.is_some() { 22. } else { 0. }).max(76.);
            let rows = (places.len() as f32 * 84. - 8.).min(avail);
            let list = r.with_min_y(y).with_max_y(y + rows);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("lookout-list")
                    .max_rect(list),
            );
            child.spacing_mut().item_spacing.y = 8.;
            egui::ScrollArea::vertical()
                .min_scrolled_height(60.)
                .show_rows(&mut child, 76., places.len(), |ui, rows| {
                    for i in rows {
                        let p = &places[i];
                        let (_, card) = ui.allocate_space(vec2(ui.available_width(), 76.));
                        if place_card(
                            ui,
                            card,
                            p,
                            &self.lookout_status(ui, p),
                            chosen == i,
                            metric,
                        )
                        .clicked()
                        {
                            jump = Some(p.id.clone());
                        }
                    }
                });
            let divider = list.bottom() + 14.;
            ui.painter().hline(
                r.x_range(),
                divider,
                Stroke::new(1., Color32::from_rgb(201, 218, 212)),
            );
            let title = r.with_min_y(divider + 5.).with_max_y(divider + 49.);
            line(
                ui,
                title.with_max_x(title.right() - 46.),
                title.center().y,
                &format!("{} radius", m.name),
                16.,
                PINE,
            );
            edit = button(
                ui,
                title.with_min_x(title.right() - 44.),
                "Edit saved place",
                ph::PENCIL_SIMPLE,
                PINE,
                MINT,
            )
            .clicked();
            let chips = r
                .with_min_y(title.bottom() + 3.)
                .with_max_y(title.bottom() + 47.);
            radius = radius_picker(ui, chips, m, metric);
            let commands = r
                .with_min_y(chips.bottom() + 6.)
                .with_max_y(chips.bottom() + 50.);
            if let Some((id, _)) = &status.warning {
                if button(
                    ui,
                    column(commands, 0, 2),
                    "Open warning bulletin",
                    "Read bulletin",
                    WHITE,
                    LEAF,
                )
                .clicked()
                {
                    bulletin = Some(id.clone());
                }
                forecast = button(
                    ui,
                    column(commands, 1, 2),
                    "Forecast for saved place",
                    "Forecast",
                    PINE,
                    MINT,
                )
                .clicked();
            } else {
                forecast = button(
                    ui,
                    commands,
                    "Forecast for saved place",
                    &format!("{}   Local forecast", ph::CLOUD_SUN),
                    PINE,
                    MINT,
                )
                .clicked();
            }
            if let Some(note) = status.caveat.filter(|_| status.warning.is_some()) {
                line(
                    ui,
                    r,
                    commands.bottom() + 13.,
                    note,
                    12.,
                    Color32::from_rgb(151, 67, 19),
                );
            }
        }
        if let Some(id) = jump {
            self.show_saved_place(id, ui.ctx());
        } else if edit {
            self.open_lean_location(Some(m.id.clone()));
        } else if let Some(id) = bulletin {
            self.open_alert_popup(&id);
        } else if forecast {
            let (name, id) = (m.name.clone(), m.id.clone());
            self.fetch_point_forecast(ui.ctx(), m.lon, m.lat);
            self.forecast_label = Some(name);
            self.forecast_marker = Some(id);
        } else if let Some(mi) = radius {
            self.settings.markers[chosen].alert_radius_mi = mi;
            self.save_place_settings();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn almanac_does_not_fill_in_unreported_observations() {
        let reports = wxdata::metar::parse(
            r#"[{"icaoId":"KTEST","lat":35.0,"lon":-97.0,"temp":20,"rawOb":"KTEST 122053Z 00000KT 10SM CLR RMK TSRA"}]"#,
        );
        let ob = &reports[0];
        assert_eq!(condition(ob).1, "Station report");
        assert_eq!(
            readings(ob, TempUnit::Fahrenheit, false),
            ["68°F", "—", "—", "—", "10 mi", "—"]
        );
    }

    #[test]
    fn almanac_distinguishes_mixed_numbers_bounds_and_remarks() {
        assert_eq!(
            visibility("00000KT 1 1/2SM TSRA", false).as_deref(),
            Some("1.5 mi")
        );
        assert_eq!(
            visibility("00000KT 1 1/2SM TSRA", true).as_deref(),
            Some("2.4 km")
        );
        assert_eq!(visibility("M1/4SM", false).as_deref(), Some("<0.25 mi"));
        assert_eq!(visibility("P6SM", false).as_deref(), Some(">6 mi"));
        assert_eq!(
            visibility("KDSM 122053Z 00000KT 5SM", false).as_deref(),
            Some("5 mi")
        );
        assert_eq!(visibility("RMK 2SM", false), None);
        assert_eq!(visibility("1/0SM", false), None);
    }

    #[test]
    fn almanac_reports_observed_storm_and_respects_units() {
        let reports = wxdata::metar::parse(
            r#"[{"icaoId":"KDSM","lat":41.5,"lon":-93.6,"temp":12,"dewp":12,"wspd":10,"wgst":20,"rawOb":"KDSM 122053Z 16010G20KT 1 1/2SM +TSRA"}]"#,
        );
        let ob = &reports[0];
        assert_eq!(condition(ob).1, "Thunderstorm with rain");
        assert_eq!(
            readings(ob, TempUnit::Celsius, true),
            ["12°C", "12°C", "19 km/h", "100%", "2.4 km", "37 km/h"]
        );
    }

    #[test]
    fn lookout_distinguishes_inside_nearby_and_expired() {
        use serde_json::json;
        let mut m: Marker = serde_json::from_value(json!({
            "id":"farm","name":"Farm","lat":0.,"lon":0.,"alert_radius_mi":5.
        }))
        .unwrap();
        let now = Utc::now();
        let mut features = [GeoFeature {
            rings: vec![vec![[0.1, -0.1], [0.3, -0.1], [0.3, 0.1], [0.1, 0.1]]],
            fill: [0; 4],
            stroke: [0; 4],
            kind: overlay::FeatureKind::Warning,
            title: "Flood Warning".into(),
            detail: String::new(),
            alert: Some(
                serde_json::from_value(json!({
                    "id":"a","event":"Flood Warning","headline":"","area":"",
                    "description":"","instruction":"","sent_at":now,
                    "expires":now+chrono::TimeDelta::hours(1),
                }))
                .unwrap(),
            ),
        }];
        let live = DisplayedOverlayFrame::Live;
        assert!(warning_for_place(&features, &m, live, None)
            .warning
            .is_none());
        m.alert_radius_mi = 10.;
        let nearby = warning_for_place(&features, &m, live, None);
        assert_eq!(nearby.relation, "Radius overlaps · Pin outside");
        assert_eq!(nearby.warning.unwrap().0, "a");
        m.lon = 0.2;
        assert_eq!(
            warning_for_place(&features, &m, live, None).relation,
            "Point inside warning"
        );
        features[0].alert.as_mut().unwrap().expires = Some(now);
        assert!(warning_for_place(&features, &m, live, None)
            .warning
            .is_none());
    }
}
