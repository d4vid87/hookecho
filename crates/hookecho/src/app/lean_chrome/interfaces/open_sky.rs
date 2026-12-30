//! Desktop counterpart of the web "focus" template. Both panels reserve
//! space before we measure the map, so gestures stop at the shelf.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Playback,
    Products,
    Station,
    Scale,
    Views,
    Tools,
}

const TABS: [(Tab, &str); 6] = [
    (Tab::Playback, "Playback"),
    (Tab::Products, "Products"),
    (Tab::Station, "Station"),
    (Tab::Scale, "Scale"),
    (Tab::Views, "Views"),
    (Tab::Tools, "Tools"),
];

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn open_sky_active(&self, root: &Ui) -> bool {
        self.settings.radar_layout.open_sky()
            && self.inset_active()
            && self.layout_draft.is_none()
            && !self.worldwide_view()
            && root.available_width() >= 640.
            && root.available_height() >= 440.
    }

    pub(super) fn open_sky_header(&mut self, root: &mut Ui) {
        let c = self.studio_ink();
        let header = egui::Panel::top("Open sky header")
            .exact_size(52.)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let mut row = ui.max_rect().shrink2(vec2(10., 3.));
                let compact = row.width() < 950.;
                if !compact {
                    logo(ui, row.with_max_x(row.left() + 128.));
                    row.min.x += 139.;
                }
                let layouts = row.with_max_x(row.left() + 54.);
                let picker_icon = format!("{} {}", ph::SQUARE, ph::CARET_DOWN);
                if key(ui, layouts, &picker_icon, "Choose layout · Open sky", false)
                    .on_hover_text("Open sky · Switch layout")
                    .clicked()
                {
                    toolbar::editor::browse(ui.ctx(), &self.settings.toolbar);
                }
                row.min.x = layouts.right() + 5.;
                let station = row.with_max_x(row.left() + 80.);
                let scan = self.scan_readout(compact);
                if key(
                    ui,
                    station,
                    &format!("{} {}", scan.displayed, ph::CARET_DOWN),
                    "Choose radar station",
                    false,
                )
                .on_hover_text(&scan.hint)
                .clicked()
                {
                    self.site_dialog = Some(Default::default());
                }
                row.min.x = station.right() + 6.;
                let time = row.with_max_x(row.left() + if compact { 196. } else { 260. });
                self.storyboard(ui, time, c);
                row.min.x = time.right() + 10.;
                let edit = row.with_min_x(row.right() - 44.);
                if key(ui, edit, ph::PENCIL_SIMPLE, "Customize", false)
                    .on_hover_text("Customize · T")
                    .clicked()
                {
                    toolbar::editor::request(ui.ctx());
                }
                let colors = row.with_min_x(edit.left() - 44.).with_max_x(edit.left());
                if key(ui, colors, ph::PALETTE, "Map & colors", false)
                    .on_hover_text("Map & colors")
                    .clicked()
                {
                    open_colors(ui.ctx(), self.views[self.active].moment);
                }
                let warnings = row
                    .with_max_x(colors.left() - 4.)
                    .with_min_x(colors.left() - if compact { 124. } else { 152. });
                self.header_warnings(ui, warnings, compact);
                row.max.x = warnings.left() - 6.;
                if row.width() > 65. {
                    let view = &self.views[self.active];
                    let product = if view.moment == Moment::Velocity && view.srv {
                        "SRV"
                    } else {
                        view.moment.short_name()
                    };
                    let summary = if row.width() >= 345. {
                        format!(
                            "{product}  ·  {}  ·  {}  ·  {}",
                            scan.clock, scan.age, scan.state
                        )
                    } else if row.width() > 165. {
                        format!("{product}  ·  {}", scan.clock)
                    } else {
                        scan.clock
                    };
                    label(
                        ui,
                        row,
                        &summary,
                        14.,
                        if scan.caution { c.secondary } else { c.text },
                    );
                }
            });
        self.mobile_occlusion.push(header.response.rect);
    }

    pub(in crate::app::lean_chrome) fn open_sky_shelf(&mut self, root: &mut Ui) {
        let c = self.studio_ink();
        let shelf = egui::Panel::bottom("Open sky shelf")
            .exact_size(102.)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let id = Id::new("Open sky tab");
                let mut tab = ui.data(|d| d.get_temp::<Tab>(id).unwrap_or_default());
                let full = ui.max_rect();
                let tabs = full.with_max_y(full.top() + 34.);
                ui.painter()
                    .hline(full.x_range(), tabs.bottom(), Stroke::new(1., c.border));
                for (i, (item, name)) in TABS.into_iter().enumerate() {
                    let cell = cells(tabs.with_max_x(full.left() + 516.), i, TABS.len());
                    let response = ui
                        .interact(cell, id.with(i), Sense::click())
                        .named_toggle(name, tab == item)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        tab = item;
                        ui.data_mut(|d| d.insert_temp(id, tab));
                    }
                    let fg = studio_bar::highlight(ui, &response, tab == item, c);
                    ui.painter().text(
                        cell.center(),
                        Align2::CENTER_CENTER,
                        name,
                        FontId::proportional(13.),
                        fg,
                    );
                }
                let body = full.with_min_y(tabs.bottom()).shrink2(vec2(12., 4.));
                match tab {
                    Tab::Playback => {
                        let mut page = None;
                        self.loop_line(ui, body, &mut page);
                        if let Some(page) = page {
                            ui.data_mut(|d| {
                                d.insert_temp(Id::new("lightweight_controls_drawer"), page)
                            });
                        }
                    }
                    Tab::Products => self.shelf_products(ui, body),
                    Tab::Station => self.inset_station(
                        ui,
                        Rect::from_center_size(
                            body.center(),
                            vec2(station::INSET_WIDTH, body.height()),
                        ),
                    ),
                    Tab::Scale => self.product_legend(ui, body),
                    Tab::Views => self.studio_views(ui, body),
                    Tab::Tools => self.studio_ribbon(ui, body, false),
                }
            });
        self.mobile_occlusion.push(shelf.response.rect);
    }
}
