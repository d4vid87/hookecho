//! A sandbox for the tour. All state and GPU handles belong to the open tour.
//! See data/tour/README.md for the scan times, grid and observation sources.
use super::bolt;
use crate::{colormap, render::mercator::lonlat_to_world, theme::glacier, ui::a11y::record_target};
use egui::{
    pos2, vec2, Align2, Color32 as C, FontId, Painter, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui,
};
use wxdata::level2::Moment;

const W: usize = 252;
const H: usize = 96;
const PIXELS: usize = W * H;
const DATA: &[u8; PIXELS * 4] = include_bytes!("../../../data/tour/ktlx.bin");
const CLOCK: [&str; 3] = ["3:25", "3:33", "3:38"];
const MINT: C = C::from_rgb(105, 235, 207);
const BLUE: C = C::from_rgb(151, 205, 255);
const GOLD: C = C::from_rgb(255, 214, 107);
const INK: C = C::from_rgb(7, 19, 34);
const RED: C = C::from_rgb(255, 131, 119);
const MOORE: (f64, f64) = (-97.4867, 35.3395);
const CITIES: [(&str, (f64, f64)); 3] = [
    ("Newcastle", (-97.5998, 35.2473)),
    ("Norman", (-97.4395, 35.2226)),
    ("Midwest City", (-97.397, 35.449)),
];
const STATIONS: [(&str, (f64, f64)); 3] = [
    ("OKC", (-97.6006, 35.3889)),
    ("Norman", (-97.4708, 35.2435)),
    ("Tinker", (-97.3866, 35.4147)),
];
const WARNING: [(f64, f64); 4] = [
    (-97.51, 35.29),
    (-97.56, 35.36),
    (-97.38, 35.47),
    (-97.28, 35.27),
];

#[derive(Default)]
pub(super) struct Practice {
    choice: usize,
    pub(super) advanced: bool,
    pub(super) read: bool,
    next_scan: Option<f64>,
    pub(super) bolt: bolt::Professor,
    // Three rain frames, one velocity frame, two alternate palettes.
    textures: [Option<egui::TextureHandle>; 6],
    scales: [Option<[C; 80]>; 6],
    pub(super) link_error: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Lesson {
    Places,
    Products,
    Loop,
    Alerts,
    Layers,
    Forecast,
    Analysis,
    Colors,
}

impl Practice {
    pub(super) fn reset(&mut self) {
        self.choice = 0;
        self.advanced = false;
        self.read = false;
        self.next_scan = None;
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn selection(&self) -> usize {
        // Don't flood the live region with each frame during playback.
        if self.next_scan.is_some() {
            3
        } else {
            self.choice
        }
    }

    pub(super) fn insight(&self, lesson: Lesson) -> String {
        use Lesson::*;
        let i = self.choice;
        match lesson {
            Places => [
                "Let’s put home in Moore. The gold ring covers 5 miles. Can you widen it to reach Newcastle?",
                "Yes! Newcastle is inside the 10-mile ring. A warning that overlaps the circle counts as nearby.",
                "The 20-mile ring extends past Newcastle. It includes more distant warnings. Try 10 miles for a closer watch."
            ][i],
            Products => [
                "Rain shows echo strength in dBZ. Higher numbers mean stronger echoes, often heavier rain or hail. Switch to Velocity.",
                "Velocity shows motion toward or away from the KTLX radar site. Use playback to track the whole storm."
            ][i],
            Loop if self.next_scan.is_some() => "Watch the band slide east, to the right of Moore. Pause to read a scan time. Check the latest time before relying on a loop.",
            Loop => [
                "Press Play and watch the bright band over Moore. Use the times to step through 13 minutes of radar.",
                "At 3:33 the strongest echoes are moving east of Moore. Compare the first and last scans.",
                "The band has shifted east of Moore. A gap over one town doesn’t tell you whether a warning has ended."
            ][i],
            Alerts => [
                "Radar colors alone can’t tell us. Read the warning in effect at 3:25 PM CDT. The outline changed later.",
                "Moore was inside. The sample pin is outside, but the warning reaches its 20 mi circle. Set your radius in Places."
            ][i],
            Layers => [
                "OKC airport reported 72°F with northeast winds gusting to 30 mph at 3:37 PM. Compare nearby stations.",
                "Norman reported 79°F and a south wind of just 3 mph at 3:35 PM. Surface conditions can vary over a few miles.",
                "Tinker reported 73°F and gusts to 40 mph at 3:37 PM. A station measures conditions at its own location."
            ][i],
            Forecast => [
                "In this practice forecast, rain is 70% likely at 2 PM. Pick a later hour to find a drier time for errands.",
                "At 3 PM, the chance drops to 40%. That’s the chance of rain at this point during the hour.",
                "At 4 PM, the chance is down to 10%. That’s the driest hour shown. Check the latest forecast before you leave."
            ][i],
            Analysis => return reading(i),
            Colors => [
                "Try a different Rain palette on this same scan. Compare how the strongest echoes stand out near Moore.",
                "High contrast separates the echoes into bold bands. This can make an outdoor screen easier to read.",
                "Colorblind-safe uses brightness and hue together. The readings stay the same as you switch palettes."
            ][i],
        }.to_owned()
    }

    pub(super) fn hero(&mut self, ui: &mut Ui, t: f32) {
        let rect = space(ui);
        let p = backdrop(ui, rect);
        self.scan(ui, rect, 0);
        let s = rect.height();
        let c = rect.left_center() + vec2(s * 0.58, 0.);
        let shade = C::from_rgb(10, 31, 54);
        let mut mesh = egui::Mesh::default();
        for (x, alpha) in [(0., 1.), (0.3, 0.98), (0.57, 0.)] {
            for y in [rect.top() + 1., rect.bottom() - 1.] {
                mesh.colored_vertex(
                    pos2(rect.left() + 1. + rect.width() * x, y),
                    shade.gamma_multiply(alpha),
                );
            }
        }
        for i in [0, 2] {
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 2, i + 1, i + 3);
        }
        p.add(mesh);
        for r in [0.29, 0.41, 0.54] {
            p.circle_stroke(
                c,
                s * r,
                Stroke::new(1., C::from_rgba_unmultiplied(99, 213, 254, 62)),
            );
        }
        let bearing = t * 0.72 - 0.8;
        for n in 0..24 {
            let a = bearing - n as f32 * 0.04;
            let ray = |a: f32| c + vec2(a.cos(), a.sin()) * s * 0.54;
            p.add(egui::Shape::convex_polygon(
                vec![c, ray(a), ray(a - 0.04)],
                C::from_rgba_unmultiplied(58, 238, 200, 60 - 2 * n),
                Stroke::NONE,
            ));
        }
        p.line_segment(
            [c, c + vec2(bearing.cos(), bearing.sin()) * s * 0.54],
            Stroke::new(1.4, MINT),
        );
        self.bolt.draw(&p, c, s * 0.97, t);
        marker(&p, point(rect, MOORE), "Moore", GOLD);
        tag(
            &p,
            rect.right_top() + vec2(-8., 8.),
            Align2::RIGHT_TOP,
            "ARCHIVE   MAY 20, 2013",
            GOLD,
        );
        border(ui, rect);
    }

    pub(super) fn show(&mut self, ui: &mut Ui, lesson: Lesson) {
        use Lesson::*;
        let now = ui.input(|i| i.time);
        if let Some(mut deadline) = self.next_scan {
            if now >= deadline {
                self.choice = (self.choice + 1) % 3;
                deadline = now + if self.choice == 2 { 1.8 } else { 1.1 };
                self.next_scan = Some(deadline);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
        }
        let i = self.choice;
        self.advanced |= lesson == Loop && i != 0;
        self.read |= lesson == Alerts && i == 1;
        let frame = match lesson {
            Products => 2 + i,
            Loop => i,
            Layers | Analysis => 2,
            Colors if i != 0 => 3 + i,
            _ => 0,
        };
        let r = space(ui);
        let p = backdrop(ui, r);
        if lesson == Forecast {
            hours(&p, r, i);
        } else {
            self.scan(ui, r, frame);
            let moore = point(r, MOORE);
            match lesson {
                Places => {
                    // 1.06 degrees of longitude at Moore spans about 59.8 miles.
                    let radius = r.width() * [5., 10., 20.][i] / 59.8;
                    p.circle(
                        moore,
                        radius,
                        C::from_rgba_unmultiplied(255, 204, 90, 23),
                        Stroke::new(4., INK),
                    );
                    p.circle_stroke(moore, radius, Stroke::new(2., GOLD));
                    marker(&p, point(r, CITIES[0].1), "Newcastle", C::WHITE);
                }
                Alerts if i == 1 => {
                    let polygon = WARNING.iter().map(|&ll| point(r, ll)).collect::<Vec<_>>();
                    p.add(egui::Shape::convex_polygon(
                        polygon.clone(),
                        C::from_rgba_unmultiplied(246, 60, 60, 42),
                        Stroke::new(5., INK),
                    ));
                    p.add(egui::Shape::closed_line(polygon, Stroke::new(2.6, RED)));
                    let pin = point(r, (-97.74, 35.34));
                    p.circle_stroke(pin, r.width() * 20. / 59.8, Stroke::new(1.8, GOLD));
                    marker(&p, pin, "20 mi", GOLD);
                }
                Layers | Analysis => {
                    let points = if lesson == Layers { STATIONS } else { CITIES };
                    for (j, (_, ll)) in points.iter().enumerate() {
                        if i != j {
                            dot(&p, point(r, *ll), C::WHITE);
                        }
                    }
                    let (name, ll) = points[i];
                    let label = if lesson == Layers {
                        format!("{}  {}°F", name, [72, 79, 73][i])
                    } else {
                        format!("{}  {} dBZ", name, values(i).0)
                    };
                    marker(&p, point(r, ll), &label, GOLD);
                }
                Products | Colors => {
                    let colors = self.scales[frame].get_or_insert_with(|| legend(frame));
                    scale(&p, r, frame, colors);
                    if frame == 3 {
                        marker(&p, point(r, (-97.2775, 35.333)), "KTLX", MINT);
                    }
                }
                _ => {}
            }
            if !matches!(lesson, Layers | Analysis) && frame != 3 {
                marker(&p, moore, "Moore", GOLD);
            }
            tag(
                &p,
                r.left_top() + vec2(7., 7.),
                Align2::LEFT_TOP,
                "ARCHIVE   MAY 20, 2013",
                GOLD,
            );
            let time = format!(
                "{} PM CDT",
                CLOCK[if frame <= 3 { frame.min(2) } else { 0 }]
            );
            tag(
                &p,
                r.right_top() + vec2(-7., 7.),
                Align2::RIGHT_TOP,
                &time,
                C::WHITE,
            );
        }
        border(ui, r);
        if lesson == Alerts && i == 1 {
            ui.add_space(8.);
            ui.label(RichText::new("Tornado Warning · NWS Norman").strong().color(RED));
            ui.label("May 20, 2013 · Scheduled to expire at 3:45 PM CDT");
        }
        ui.add_space(9.);
        let options: &[&str] = match lesson {
            Places => &["5 mi", "10 mi", "20 mi"],
            Products => &["Rain", "Velocity"],
            Loop => &CLOCK,
            Alerts => &["Radar only", "Read warning"],
            Layers => &["OKC", "Norman", "Tinker"],
            Forecast => &["2 PM", "3 PM", "4 PM"],
            Analysis => &["Newcastle", "Norman", "Midwest City"],
            Colors => &["Ben’s BR", "High contrast", "Colorblind-safe"],
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding.x = 2.;
            if lesson == Loop {
                let running = self.next_scan.is_some();
                if option(ui, if running { "Pause" } else { "Play" }, running, 58.) {
                    self.next_scan = if running { None } else { Some(now + 1.1) };
                }
            }
            let width = (ui.available_width() + 4.) / options.len() as f32 - 4.;
            for (index, name) in options.iter().enumerate() {
                if option(ui, name, index == i, width) {
                    self.choice = index;
                    self.next_scan = None;
                }
            }
        });
    }

    fn scan(&mut self, ui: &Ui, r: Rect, frame: usize) {
        let texture = self.textures[frame].get_or_insert_with(|| {
            let table = palette(frame);
            let offset = if frame > 3 { 0 } else { frame * PIXELS };
            let pixels = DATA[offset..offset + PIXELS]
                .iter()
                .map(|&v| {
                    if frame == 3 {
                        if v == 128 {
                            C::TRANSPARENT
                        } else {
                            color(&table, (v as i8) as f32 / 1.943844)
                        }
                    } else if v < 16 {
                        C::TRANSPARENT
                    } else {
                        color(&table, v as f32)
                    }
                })
                .collect();
            ui.ctx().load_texture(
                "KTLX tour",
                egui::ColorImage::new([W, H], pixels),
                egui::TextureOptions::NEAREST,
            )
        });
        egui::Image::new(&*texture)
            .corner_radius(10)
            .paint_at(ui, r);
    }
}

fn space(ui: &mut Ui) -> Rect {
    let w = ui.available_width();
    ui.allocate_exact_size(vec2(w, w * H as f32 / W as f32), Sense::hover())
        .0
}

fn backdrop(ui: &Ui, r: Rect) -> Painter {
    let p = ui.painter_at(r.shrink(1.));
    p.rect_filled(r, 10, INK);
    let step = r.width() / 12.;
    for i in 1..12 {
        let x = r.left() + step * i as f32;
        let y = r.top() + step * i as f32;
        p.vline(x, r.y_range(), Stroke::new(1., C::from_white_alpha(14)));
        if y < r.bottom() {
            p.hline(r.x_range(), y, Stroke::new(1., C::from_white_alpha(14)));
        }
    }
    p
}

fn border(ui: &Ui, r: Rect) {
    ui.painter()
        .rect_stroke(r, 10, Stroke::new(1., glacier::EDGE), StrokeKind::Inside);
}

fn uv(ll: (f64, f64)) -> egui::Vec2 {
    let (x, y) = lonlat_to_world(ll.0, ll.1);
    let (left, top) = lonlat_to_world(-98.08, 35.519502);
    let width = 1.06 / 360.;
    vec2(
        ((x - left) / width) as f32,
        ((y - top) / width * W as f64 / H as f64) as f32,
    )
}

fn point(r: Rect, ll: (f64, f64)) -> Pos2 {
    r.min + r.size() * uv(ll)
}

fn values(city: usize) -> (u8, i8) {
    let v = uv(CITIES[city].1);
    let idx = (v.y * H as f32) as usize * W + (v.x * W as f32) as usize;
    (DATA[PIXELS * 2 + idx], DATA[PIXELS * 3 + idx] as i8)
}

fn reading(city: usize) -> String {
    let (dbz, kt) = values(city);
    let dir = if kt < 0 { "toward" } else { "away from" };
    format!("At {}, the echo is {dbz} dBZ and particles are moving {} knots {dir} the radar. Pick another town to compare.",CITIES[city].0,kt.abs())
}

fn palette(frame: usize) -> colormap::ColorTable {
    use Moment::*;
    let name = match frame {
        3 => return colormap::default_table(Velocity).clone(),
        4 => "High contrast (reflectivity)",
        5 => "Colorblind-safe (viridis)",
        _ => return colormap::default_table(Reflectivity).clone(),
    };
    colormap::builtin_alt(Reflectivity, name).expect("built-in tour palette")
}

fn color(table: &colormap::ColorTable, v: f32) -> C {
    let [r, g, b, a] = table.sample(v).unwrap_or_default();
    C::from_rgba_unmultiplied(r, g, b, a)
}

fn legend(frame: usize) -> [C; 80] {
    let (lo, hi) = if frame == 3 { (-36., 36.) } else { (20., 65.) };
    let table = palette(frame);
    std::array::from_fn(|i| color(&table, lo + (hi - lo) * i as f32 / 79.))
}

fn scale(p: &Painter, r: Rect, frame: usize, colors: &[C; 80]) {
    let (left, right) = if frame == 3 {
        ("Toward", "Away")
    } else {
        ("20 dBZ", "65 dBZ")
    };
    let bar = Rect::from_min_size(r.left_bottom() + vec2(9., -27.), vec2(r.width() - 18., 20.));
    p.rect_filled(bar, 5, INK);
    let dx = (bar.width() - 106.) / 80.;
    for (i, &fill) in colors.iter().enumerate() {
        let x = bar.left() + 53. + i as f32 * dx;
        p.rect_filled(
            Rect::from_min_size(pos2(x, bar.top() + 6.), vec2(dx + 0.6, 8.)),
            0,
            fill,
        );
    }
    p.text(
        bar.left_center() + vec2(6., 0.),
        Align2::LEFT_CENTER,
        left,
        FontId::proportional(12.),
        C::WHITE,
    );
    p.text(
        bar.right_center() - vec2(6., 0.),
        Align2::RIGHT_CENTER,
        right,
        FontId::proportional(12.),
        C::WHITE,
    );
}

fn dot(p: &Painter, c: Pos2, color: C) {
    p.circle(c, 4.5, color, Stroke::new(2., INK));
}

fn marker(p: &Painter, c: Pos2, label: &str, color: C) {
    p.circle_stroke(c, 8., Stroke::new(1.6, color));
    dot(p, c, color);
    // Keep the tag below the archive date and scan clock at short map heights.
    let bounds = p.clip_rect();
    let side = if (0.5..=0.62).contains(&((c.x - bounds.left()) / bounds.width())) {
        1.
    } else {
        -1.
    };
    let y = c.y.max(bounds.top() + 42.);
    tag(
        p,
        pos2(c.x + side * 11., y),
        if side < 0. {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        },
        label,
        color,
    );
}

fn tag(p: &Painter, pt: Pos2, align: Align2, text: &str, color: C) {
    let font = FontId::proportional(if p.clip_rect().width() < 345. {
        11.
    } else {
        12.
    });
    let g = p.layout_no_wrap(text.to_owned(), font, color);
    let mut r = align.anchor_size(pt, g.size() + vec2(12., 7.));
    let bounds = p.clip_rect().shrink(4.);
    r = r.translate(vec2(
        (bounds.left() - r.left()).max(0.) + (bounds.right() - r.right()).min(0.),
        (bounds.top() - r.top()).max(0.) + (bounds.bottom() - r.bottom()).min(0.),
    ));
    p.rect_filled(r, 5, INK);
    p.galley(r.min + vec2(6., 3.), g, color);
}

fn hours(p: &Painter, r: Rect, selected: usize) {
    tag(
        p,
        r.left_top() + vec2(7., 6.),
        Align2::LEFT_TOP,
        "EXAMPLE   RAIN CHANCE",
        GOLD,
    );
    for (i, chance) in [70, 40, 10].into_iter().enumerate() {
        let x = r.left() + r.width() * (i as f32 + 0.5) / 3.;
        let h = (r.height() - 60.) * chance as f32 / 70.;
        let top = r.bottom() - 10. - h;
        let color = if i == selected { MINT } else { BLUE };
        p.rect_filled(
            Rect::from_center_size(pos2(x, top + h / 2.), vec2(r.width() * 0.21, h)),
            4,
            color,
        );
        p.text(
            pos2(x, top - 3.),
            Align2::CENTER_BOTTOM,
            format!("{chance}%"),
            FontId::proportional(15.),
            color,
        );
    }
}

fn option(ui: &mut Ui, name: &str, selected: bool, width: f32) -> bool {
    let label = RichText::new(name)
        .size(if width < 95. { 12. } else { 14. })
        .strong()
        .color(if selected { glacier::ON_ACCENT } else { BLUE });
    let btn = egui::Button::new(label)
        .selected(selected)
        .corner_radius(8)
        .fill(if selected {
            glacier::ACCENT
        } else {
            glacier::TINT
        })
        .stroke(Stroke::new(
            1.,
            if selected {
                glacier::ACCENT
            } else {
                glacier::EDGE
            },
        ));
    let r = ui.add_sized(vec2(width, 42.), btn);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name));
    record_target(&r, &format!("Practice {name}"));
    r.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_points_match_both_radar_products() {
        assert_eq!(
            [values(0), values(1), values(2)],
            [(44, -14), (26, -14), (36, 3)]
        );
        for i in 0..6 {
            assert!(!palette(i).stops.is_empty());
        }
    }
}
