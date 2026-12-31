use super::*;
use crate::settings::{radar_layout::Factory, Settings};
use std::collections::HashSet;

fn validate(tiles: &[Tile], seen: &mut HashSet<Tab>) {
    assert_eq!(tiles.iter().map(|tile| tile.weight).sum::<f32>(), 100.);
    for tile in tiles {
        assert!(tile.weight > 0.);
        assert_ne!(tile.split.is_empty(), tile.tabs.is_empty());
        if !tile.split.is_empty() {
            validate(&tile.split, seen);
        } else {
            if tile.contains_map() {
                assert_eq!(tile.tabs, [Tab::Map]);
            }
            for &tab in &tile.tabs {
                assert!(seen.insert(tab), "duplicate {tab:?}");
            }
        }
    }
}

#[test]
fn desktop_templates_round_trip_and_reserve_a_map() {
    let mut ids = HashSet::new();
    let mut all_tabs = HashSet::new();
    assert_eq!(templates().len(), 10);
    assert_eq!(templates()[0].id, Factory::OpenSky);
    let ctx = Context::default();
    for t in templates() {
        assert!(ids.insert(t.id));
        let mut tabs = HashSet::new();
        validate(&t.tiles, &mut tabs);
        assert!(tabs.contains(&Tab::Map));
        all_tabs.extend(tabs);
        let mut s = Settings::default();
        s.radar_layout.factory = t.id;
        assert!(!s.radar_layout.can_save_as(&t.name));
        let saved: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(saved.radar_layout.template().unwrap().id, t.id);
        assert_eq!(saved.colorway, Colorway::Midnight);
        let _ = ctx.run_ui(Default::default(), |ui| {
            let area = Rect::from_min_size(pos2(0., 0.), vec2(520., 340.));
            let map = preview(ui, area, &t.tiles, true, active());
            assert!(area.contains_rect(map) && map.width() > 250. && map.height() > 180.);
        });
    }
    assert_eq!(all_tabs.len(), 22);
}

#[test]
fn layout_picker_has_one_hover_hint() {
    let ctx = Context::default();
    let frame = |time| {
        ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                events: if time == 0.1 {
                    vec![egui::Event::PointerMoved(pos2(30., 28.))]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |ui| {
                ui.set_max_width(550.);
                picker(ui, None);
            },
        )
    };
    for time in [0., 0.1, 1., 1.1] {
        frame(time);
    }
    let output = frame(1.3);
    let text: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert_eq!(
        text.iter().filter(|&&s| s == templates()[0].hint).count(),
        1,
        "{text:?}"
    );
    assert!(!text.contains(&"Use Open sky"));
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_desktop_layouts() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let ctx = Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx.clone());
    creation.wgpu_render_state = Some(
        rt.block_on(egui_wgpu::RenderState::create(
            &egui_wgpu::WgpuConfiguration::default(),
            &wgpu::Instance::default(),
            None,
            egui_wgpu::RendererOptions::default(),
        ))
        .unwrap(),
    );
    let settings = crate::settings::Settings {
        setup_done: true,
        seeded_workspaces: true,
        ..Default::default()
    };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    app.persistence = crate::persistence::Writer::in_memory();
    let index = app.tool_index(&ctx);
    for key in [
        "menu.trends",
        "menu.active",
        "menu.browse",
        "menu.lab",
        "menu.briefing",
        "menu.local",
        "layers.Storm",
        "layers.Obs",
        "layers.Sat",
        "layers.Models",
        "layers.Cameras",
        "layers.Tropical",
        "field.Route",
        "field.Offline",
        "draw.Measure",
        "draw.Storm track",
        "draw.Identify",
        "tool.Broadcast",
    ] {
        assert!(library::lookup(&index, key).is_some(), "{key}");
    }
    for size in [vec2(1280., 800.), vec2(720., 480.)] {
        for t in templates() {
            app.settings.radar_layout.factory = t.id;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                    ..Default::default()
                },
                |ui| {
                    app.desktop_header(ui, t);
                    app.template_panels(ui, t);
                    let area = ui.available_rect_before_wrap();
                    assert!(
                        area.width() >= size.x * 0.54 && area.height() >= size.y * 0.4,
                        "{} {area:?}",
                        t.name
                    );
                    if t.id == Factory::Station && size.x > 1000. {
                        assert!(area.left() > 265., "{area:?}");
                    }
                },
            );
        }
    }
    for t in templates() {
        app.settings.radar_layout.factory = t.id;
        workspace::start(&app, &ctx, t);
        for size in [vec2(1280., 800.), vec2(720., 480.)] {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                    ..Default::default()
                },
                |ui| {
                    app.desktop_header(ui, t);
                    app.template_panels(ui, t);
                    let area = ui.available_rect_before_wrap();
                    assert!(area.is_positive(), "{} {area:?}", t.name);
                },
            );
        }
        assert!(app.settings.radar_layout.docks.is_empty());
    }
    let mut seen = HashSet::new();
    for t in templates() {
        let mut tabs = vec![];
        collect_tabs(&t.tiles, &mut tabs);
        for tab in tabs {
            if !seen.insert(tab) {
                continue;
            }
            for size in [vec2(320., 270.), vec2(980., 108.)] {
                let _ = ctx.run_ui(Default::default(), |ui| {
                    let mut content =
                        child_ui(ui, Rect::from_min_size(pos2(0., 0.), size), Id::new(tab));
                    app.panel_body(&mut content, tab);
                });
            }
        }
    }
}

#[test]
fn dock_edits_round_trip_independently_for_every_template() {
    use crate::settings::radar_layout::dock::*;
    let mut settings = Settings::default();
    let profiles = &mut settings.radar_layout;
    for t in templates() {
        let mut dock = Dock::new(t);
        assert!(dock.valid());
        let item = Item::Panel(Tab::Layers);
        assert!(!dock.place(MAP, Destination::Float));
        assert!(!dock.place(item.clone(), Destination::With(MAP)));
        for side in [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom] {
            assert!(dock.place(item.clone(), Destination::Beside(MAP, side)));
            assert!(dock.valid());
            assert_eq!(dock.items().iter().filter(|i| **i == item).count(), 1);
        }
        // Case review uses the combined history player instead of a Playback tab.
        let player = if t.id == Factory::Replay {
            Tab::History
        } else {
            Tab::Playback
        };
        assert!(
            dock.place(item.clone(), Destination::With(Item::Panel(player))),
            "{}",
            t.name
        );
        dock.pinned.push(item.clone());
        assert!(!dock.place(item.clone(), Destination::Close));
        assert!(!dock.place(item.clone(), Destination::Drawer(Edge::Right)));
        dock.pinned.clear();
        assert!(dock.place(item.clone(), Destination::Drawer(Edge::Right)));
        let zoom = Item::Control("menu.zoom-in".into());
        assert!(dock.place(zoom.clone(), Destination::Float));
        dock.slots.insert("Layers".into(), (Edge::Bottom, 0.42));
        dock.dock_camera = true;
        dock.camera = Some([0.17, 0.88]);
        profiles.docks.insert(t.id, dock.clone());
        assert!(dock.place(zoom, Destination::Close));
        dock.stack(Edge::Left);
        assert!(dock.valid() && dock.drawers.is_empty() && dock.floats.is_empty());
        assert!(dock.place(item, Destination::Close));
    }
    let mut json = serde_json::to_value(&settings).unwrap();
    let saved: Settings = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(saved.radar_layout, settings.radar_layout);
    let mut invalid_camera = json.clone();
    invalid_camera["radar_layout"]["docks"]["Station"]["camera"] = serde_json::json!([1.2, 0.]);
    let checked: Settings = serde_json::from_value(invalid_camera).unwrap();
    assert_eq!(checked.radar_layout.docks.len(), 9);
    assert_eq!(saved.radar_layout.factory, Factory::OpenSky);
    assert_eq!(saved.colorway, Colorway::Midnight);
    json["radar_layout"]["docks"]["OpenSky"]["root"]["Split"]["share"] = serde_json::json!(2.);
    json["radar_layout"]["docks"]["Station"]["root"] =
        serde_json::json!({"Group":{"tabs":[],"active":0}});
    let saved: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(saved.radar_layout.docks.len(), 8);
    assert_eq!(saved.radar_layout.template().unwrap().id, Factory::OpenSky);
}
