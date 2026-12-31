//! Voice is a second input to the existing radar actions. The recognizer
//! cannot send arbitrary menu commands. Products, views and local editors
//! open directly. Persistent changes still require review.
use super::*;
use egui::Context;
#[cfg(not(target_arch = "wasm32"))]
mod native;

#[derive(Default)]
pub(in crate::app) struct Controller {
    turn: Option<Turn>,
    #[cfg(not(target_arch = "wasm32"))]
    mic: native::Mic,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) open_requested: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) in_header: bool,
}

#[derive(PartialEq)]
struct Target {
    pane: usize,
    count: usize,
    site: Option<String>,
    live: bool,
    national: bool,
    raised: bool,
    moment: Moment,
    srv: bool,
    tilt: usize,
    custom: Option<String>,
}
struct Turn {
    id: usize,
    target: Target,
    at: f64,
    review: Option<(String, Action)>,
    undo: Option<(Moment, bool)>,
}
#[derive(PartialEq)]
enum Action {
    Play(bool),
    Step(i32),
    Product(Moment, bool),
    Tilt(i32),
    Station(&'static str),
    Place(String),
    View(usize, bool),
    Projection(bool),
    Zoom(i8),
    ZoomMax,
    ZoomMin,
    Places(String),
    AddPin(String, [f64; 2]),
    Layers,
    Warnings,
    Volume(String),
}
type Response = (&'static str, String);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static EVENTS:std::cell::RefCell<Vec<(usize,String)>>=const{std::cell::RefCell::new(Vec::new())};
}
#[cfg(target_arch = "wasm32")]
pub(super) fn enqueue(id: usize, event: &str) {
    if event.len() <= 160 {
        EVENTS.with(|q| q.borrow_mut().push((id, event.into())));
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export function voiceResult(id,state,label) {
    globalThis.dispatchEvent(new CustomEvent('hookecho-voice',{detail:{id,state,label}}));
}
"#)]
extern "C" {
    fn voiceResult(id: usize, state: &str, label: &str);
}

fn normalize(s: &str) -> String {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}
fn station(s: &str) -> Option<(&'static str, &'static str)> {
    let mut hits = wxdata::sites::sites()
        .iter()
        .filter(|site| site.id.eq_ignore_ascii_case(s) || normalize(site.city) == s);
    let hit = hits.next()?;
    hits.next().is_none().then_some((hit.id, hit.city))
}
impl HookEchoApp {
    fn voice_target(&self) -> Target {
        let v = &self.views[self.active];
        Target {
            pane: self.active,
            count: self.views.len(),
            site: v.site.clone(),
            live: v.timeline.following,
            national: self.lean_national_active(),
            raised: v.camera.pitch_deg > 0.,
            moment: v.moment,
            srv: v.srv,
            tilt: v.tilt,
            custom: v.custom_product.clone(),
        }
    }

    fn voice_resolve(&self, key: &str) -> Option<(Action, String)> {
        use Action::*;
        let v = &self.views[self.active];
        let pair = match key {
            "view:radar" if LIGHTWEIGHT_VIEWER => (View(1, false), "Radar".into()),
            "view:national" if LIGHTWEIGHT_VIEWER => (View(0, false), "National Overview".into()),
            "view:dual" if LIGHTWEIGHT_VIEWER => (View(2, false), "Dual".into()),
            "view:quad" if LIGHTWEIGHT_VIEWER => (View(4, false), "Quad".into()),
            "view:wipe"
                if LIGHTWEIGHT_VIEWER
                    && self.settings.layout == crate::workspace_style::Layout::Prism =>
            {
                (View(2, true), "Wipe".into())
            }
            "view:3d" => (Projection(true), "3D".into()),
            "view:2d" => (Projection(false), "2D".into()),
            "view:zoomMax" => (ZoomMax, "Zoom in all the way".into()),
            "view:zoomMin" => (ZoomMin, "Zoom out all the way".into()),
            "view:zoomIn" => (Zoom(1), "Zoom in".into()),
            "view:zoomOut" => (Zoom(-1), "Zoom out".into()),
            "places" if LIGHTWEIGHT_VIEWER => (Places(String::new()), "Places".into()),
            "play" | "pause" if !v.timeline.frames.is_empty() => (
                Play(key == "play"),
                if key == "play" {
                    "Play radar"
                } else {
                    "Pause radar"
                }
                .into(),
            ),
            "next" | "previous" if !v.timeline.frames.is_empty() => {
                if key == "next" {
                    (Step(1), "Next scan".into())
                } else {
                    (Step(-1), "Previous scan".into())
                }
            }
            "warnings" => (Warnings, "Open warnings".into()),
            "layers" => (Layers, "Open layers".into()),
            #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
            "volume" => {
                self.volume_focus()?;
                (
                    Volume(self.volume_object()?.into()),
                    "Open storm volume".into(),
                )
            }
            #[cfg(not(target_arch = "wasm32"))]
            "volume" if self.volume3d_supported && v.volume.is_some() => {
                (Volume(String::new()), "Open storm volume".into())
            }
            _ => {
                let (kind, arg) = key.split_once(':')?;
                match kind {
                    "product" => {
                        let srv = arg == "SRV";
                        let m = Moment::from_code(if srv { "VEL" } else { arg })?;
                        if !self.available_moments()[m.index()] {
                            return None;
                        }
                        let from = if v.moment == Moment::Velocity && v.srv {
                            "SRV"
                        } else {
                            v.moment.short_name()
                        };
                        (Product(m, srv), format!("{from} → {arg}"))
                    }
                    "station" => {
                        let (id, city) = station(arg)?;
                        (Station(id), format!("Open {id} · {city}"))
                    }
                    "find" if LIGHTWEIGHT_VIEWER && !arg.trim().is_empty() => {
                        (Places(arg.into()), "Review place search".into())
                    }
                    "center" | "pin" if LIGHTWEIGHT_VIEWER => {
                        let [lon, lat] = if kind == "pin" {
                            self.analysis_pin
                                .filter(|_| self.interface_pin_enabled() || self.analyst_open)?
                        } else {
                            let (x, y) = v.camera.center;
                            let (lon, lat) =
                                crate::render::mercator::world_to_lonlat(x.rem_euclid(1.), y);
                            [lon, lat]
                        };
                        if arg.is_empty() {
                            (AddPin(String::new(), [lon, lat]), "Save a place".into())
                        } else {
                            let name = normalize(arg);
                            if name.is_empty()
                                || name.len() > 64
                                || self
                                    .settings
                                    .markers
                                    .iter()
                                    .any(|m| normalize(&m.name) == name)
                            {
                                return None;
                            }
                            let mut label = name;
                            label[..1].make_ascii_uppercase();
                            let message = format!("Save {label} at {lat:.4}°, {lon:.4}°");
                            (AddPin(label, [lon, lat]), message)
                        }
                    }
                    "place" => {
                        let mut hits = self
                            .settings
                            .markers
                            .iter()
                            .filter(|m| normalize(&m.name) == arg);
                        let marker = hits.next()?;
                        if hits.next().is_some() {
                            return None;
                        }
                        (Place(marker.id.clone()), format!("Go to {}", marker.name))
                    }
                    "tilt" if v.preview_base_product.is_none() => {
                        let volume = crate::app::lean_modes::elevation_volume(v)?;
                        let tenths = |i: usize| (volume.elevations[i] * 10.).round() as i32;
                        let current = tenths(v.tilt.min(volume.elevations.len().checked_sub(1)?));
                        let mut options = volume.available_tilts(v.moment).into_iter().map(tenths);
                        let angle = match arg {
                            "up" => options.filter(|a| *a > current).min()?,
                            "down" => options.filter(|a| *a < current).max()?,
                            a => {
                                let value = a.parse::<i32>().ok()?;
                                options.find(|&a| a == value)?
                            }
                        };
                        let scope = if self.views.len() > 1 {
                            " · matching panes"
                        } else {
                            ""
                        };
                        (
                            Tilt(angle),
                            format!("Tilt {:.1}°{scope}", angle as f32 * 0.1),
                        )
                    }
                    _ => return None,
                }
            }
        };
        Some(pair)
    }

    fn voice_event(&mut self, ctx: &Context, blocked: bool, id: usize, event: &str) -> Response {
        use Action::*;
        let error = |msg: &str| ("error", msg.to_owned());
        let now = ctx.input(|i| i.time);
        if event == "cancel" {
            if self.voice.turn.as_ref().is_some_and(|t| t.id == id) {
                self.voice.turn = None
            }
            return ("closed", String::new());
        }
        if blocked || self.comparing_forecast() || self.worldwide_view() {
            self.voice.turn = None;
            return error("Return to station radar and try again.");
        }
        let target = self.voice_target();
        if event == "begin" {
            self.voice.turn = Some(Turn {
                id,
                target,
                at: now,
                review: None,
                undo: None,
            });
            return ("started", String::new());
        }
        let Some(mut t) = self.voice.turn.take() else {
            return error("Hold to talk again.");
        };
        if t.id != id {
            self.voice.turn = Some(t);
            return error("Command expired.");
        }
        if t.target != target || now - t.at > 30. {
            return error("Radar changed or command expired. Try again.");
        }
        if let Some((m, srv)) = t.undo.filter(|_| event == "undo" && now - t.at <= 6.) {
            self.apply_palette(PaletteAction::SetMoment(m, srv), ctx);
            return ("done", "Product restored".into());
        }
        let (action, label) = if let Some(key) = event
            .strip_prefix("heard:")
            .filter(|_| t.undo.is_none() && t.review.is_none())
        {
            if target.national
                && !key.starts_with("view:")
                && key != "places"
                && !key.starts_with("find:")
                && !key.starts_with("center:")
            {
                return error("Say “Radar” to return to station radar first.");
            }
            let Some((a, label)) = self.voice_resolve(key) else {
                return error(if key.starts_with("station:") {
                    "Unknown or ambiguous station. Spell the four letters."
                } else if key.starts_with("pin:") && self.analysis_pin.is_none() {
                    "Pin a reading first, or say “save this place as Home”."
                } else if key.starts_with("center:") || key.starts_with("pin:") {
                    "Choose a new, short name for this place."
                } else if key.starts_with("place:") {
                    "Use a unique saved place name."
                } else {
                    "Unavailable for this radar or scan."
                });
            };
            let label = format!("{} · {label}", target.site.as_deref().unwrap_or("Radar"));
            let immediate = matches!(a, Product(..) | View(..) | Projection(_) | Zoom(_) | ZoomMax | ZoomMin | Places(_))
                || matches!(&a, AddPin(name, _) if name.is_empty());
            if !immediate {
                t.review = Some((key.into(), a));
                self.voice.turn = Some(t);
                return ("review", label);
            }
            (a, label)
        } else {
            let Some((key, action)) = t.review.take() else {
                return error("Review the command first.");
            };
            if event != "apply" || self.voice_resolve(&key).is_none_or(|(a, _)| a != action) {
                return error("Radar changed. Try again.");
            }
            (action, "Command applied".into())
        };
        match action {
            Play(on) => {
                self.autoplay_pending = false;
                if self.views[self.active].timeline.playing != on {
                    self.toggle_radar_loop()
                }
            }
            Step(n) => {
                self.autoplay_pending = false;
                self.views[self.active].timeline.step_cut(n);
            }
            Product(m, srv) => {
                let undo = target.custom.is_none()
                    && !self.layer_model_on()
                    && self.views[self.active].show_radar;
                self.views[self.active].show_radar = true;
                self.apply_palette(PaletteAction::SetMoment(m, srv), ctx);
                let after = self.voice_target();
                if undo && after.tilt == target.tilt && after != target {
                    t.undo = Some((target.moment, target.srv));
                    t.target = after;
                    t.at = now;
                    self.voice.turn = Some(t);
                    return ("undo", label);
                }
            }
            Tilt(angle) => self.apply_elevation(angle as f32 * 0.1),
            Station(site) => self.views[self.active].site = Some(site.to_owned()),
            Place(id) => self.show_saved_place(id, ctx),
            View(panes, wipe) => {
                let selected = self.tool_active(library::Action::View(panes), None)
                    && (self.prism_wipe(ctx, ctx.content_rect()).is_some() == wipe);
                if selected {
                    self.analysis_focus = false;
                } else {
                    self.select_studio_view(ctx, panes, wipe);
                }
            }
            Zoom(delta) => self.zoom_active_map(delta.into()),
            ZoomMax | ZoomMin => {
                let v = &mut self.views[self.active];
                let vp = self.last_viewport;
                let limit = if action == ZoomMax {
                    crate::render::mercator::MAX_ZOOM
                } else {
                    v.camera.min_zoom(vp)
                };
                v.camera_motion.zoom_to(&mut v.camera, limit, vp, crate::ui::motion::reduced());
                ctx.request_repaint();
            }
            Projection(raised) => {
                if !raised || !target.raised {
                    self.set_projection(ctx, raised);
                }
            }
            Places(query) => {
                self.weather_layers.open = false;
                self.prepare_place_search(query);
            }
            AddPin(name, point) => {
                if name.is_empty() {
                    self.weather_layers.open = false;
                    self.new_lean_pin(point[0], point[1]);
                } else if self.save_voice_pin(&name, point) {
                    return ("done", format!("Saved {name}"));
                } else {
                    return error("Could not save this place.");
                }
            }
            Layers => {
                if !self.weather_layers.open {
                    self.toggle_weather_layers()
                }
            }
            Warnings => self.open_station_alerts(),
            Volume(_object) => {
                #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
                if let Some((site, x, y)) = self.volume_focus() {
                    crate::storm_volume::open(
                        &self.views[self.active],
                        site,
                        x,
                        y,
                        &_object,
                        false,
                        0.,
                    );
                }
                #[cfg(not(target_arch = "wasm32"))]
                self.build_volume3d();
            }
        }
        ("done", label)
    }

    pub(in crate::app) fn voice_tick(&mut self, ctx: &Context, blocked: bool) {
        let blocked = blocked
            || self.obs_mode
            || self.embed
            || self.setup.is_some()
            || self.lean_warnings.location_open
            || self.site_dialog.is_some();
        #[cfg(target_arch = "wasm32")]
        for (id, event) in EVENTS.with(|q| q.take()) {
            let (state, label) = self.voice_event(ctx, blocked, id, &event);
            voiceResult(id, state, &label);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.voice_native(ctx, blocked);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn station_resolution() {
        for name in ["kfws", "dallas fort worth"] {
            assert_eq!(super::station(name).unwrap().0, "KFWS")
        }
        for name in ["keffws", "kfw", "kfws please", ""] {
            assert_eq!(super::station(name), None)
        }
    }
}
