use super::*;

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_tool_catalog() {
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
    assert_eq!(app.settings.layout, crate::workspace_style::Layout::Sweep);
    assert_eq!(
        app.settings.colorway,
        crate::workspace_style::Colorway::Midnight
    );
    assert!(app.settings.toolbar.library.current().is_none());
    let rows = app.tool_index(&ctx);
    assert_eq!(rows.len(), 703);
    let mut names = std::collections::HashSet::new();
    let mut lib = Library::default();
    for set in rows.chunks(PINS * TABS) {
        lib.create(vec![]);
        let current = lib.current_mut().unwrap();
        for (i, items) in set.chunks(PINS).enumerate() {
            if i > 0 {
                current.add_tab();
            }
            for e in items {
                assert!(
                    names.insert(e.name.to_lowercase()),
                    "duplicate name {}",
                    e.name
                );
                assert!(e.search.contains(&e.name.to_lowercase()), "{}", e.id);
                current.tabs[i].items.push(e.id.clone());
            }
        }
    }
    assert!(lib.valid());
    let mut saved = app.settings.toolbar.clone();
    saved.library = lib;
    app.settings.toolbar = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(app.settings.toolbar.library, saved.library);
    let mut tested = 0;
    for (i, set) in saved.library.sets.iter().enumerate() {
        for (j, tab) in set.tabs.iter().enumerate() {
            for id in &tab.items {
                let e = lookup(&rows, id).unwrap();
                let lib = &mut app.settings.toolbar.library;
                lib.active = Some(i);
                let current = lib.current_mut().unwrap();
                current.active = j;
                // A single pin isolates each command from paging and adjacent hitboxes.
                current.tabs[j].items = vec![id.clone()];
                click_pin(&mut app, &ctx);
                use Action::*;
                match e.action {
                    Product | Replay => {
                        assert!(egui::Popup::is_any_open(&ctx), "{id}");
                        egui::Popup::close_all(&ctx);
                    }
                    Shortcut(key) => assert_eq!(interfaces::take_shortcut(&ctx), Some(key), "{id}"),
                    action => {
                        let queued =
                            ctx.data(|d| d.get_temp::<Option<Action>>(Id::new(LIBRARY)).flatten());
                        assert_eq!(queued, Some(action), "{id}");
                        check_command(&mut app, &ctx, e);
                    }
                }
                tested += 1;
            }
        }
    }
    assert_eq!(tested, rows.len());
    println!("{tested} catalog entries passed");
    // A pinned return to radar must keep the active pane and its product.
    let mut page = None;
    for n in [0, 2, 4, 1, 1] {
        if n == 1 && app.views.len() > 1 {
            app.active = 2;
            app.views[2].moment = Moment::Velocity;
        }
        queue(&ctx, Action::View(n));
        app.take_library_action(&ctx, &mut page);
        assert!(app.tool_active(Action::View(n), page), "view {n}");
        if n == 1 {
            assert_eq!(app.views[app.active].moment, Moment::Velocity);
        }
    }
}

fn click_pin(app: &mut HookEchoApp, ctx: &Context) {
    use egui::{pos2, Event, PointerButton, RawInput, Rect};
    let pos = pos2(180., 29.);
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 800.))),
        ..Default::default()
    };
    for event in [
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ] {
        input.events = vec![event];
        let _ = ctx.run_ui(input.clone(), |ui| {
            app.tool_ribbon(
                ui,
                Rect::from_min_size(pos2(0., 0.), vec2(800., 58.)),
                None,
                false,
            );
        });
    }
}

fn check_command(app: &mut HookEchoApp, ctx: &Context, entry: &Entry) {
    use Action::*;
    use PaletteAction as A;
    let a = entry.action;
    let id = &entry.id;
    let mut page = None;
    // Stop at the command boundary for external services and OS actions. The
    // test must never launch a browser, request GPS or overwrite user files.
    match a {
        Step(_) | Restart | Palette(A::InstantReplay | A::GoLive | A::Reload) => {
            let t = &mut app.views[app.active].timeline;
            t.frames = (0..3)
                .map(|i| wxdata::level2::Identifier::new(format!("KDMX20220305_170{i}00_V06")))
                .collect();
            t.playhead = 1;
            t.playing = false;
            t.following = false;
            t.frames_key = Some(("KDMX".into(), t.date));
        }
        Warnings
        | Projection(_)
        | Zoom(_)
        | Monitor
        | Tour
        | Hazards
        | Storms
        | Palette(A::CycleBasemap | A::ToggleMute)
        | Base(_)
        | Paint(..)
        | Marker(_)
        | Alert(_)
        | Loop(_)
        | Field(_)
        | Color(_)
        | Map(_)
        | Bookmark(_)
        | Page(_)
        | Browse(_)
        | Layer(_)
        | Sites
        | Reading
        | Palette(A::ToggleField(_) | A::ToggleOverlay(_) | A::SetContours(_) | A::SetMoment(..)) =>
            {}
        _ => {
            ctx.data_mut(|d| d.remove::<Option<Action>>(Id::new(LIBRARY)));
            return;
        }
    }
    let before = app.tool_active(a, None);
    let muted = app.settings.mute_alerts;
    let base = app.views[app.active].basemap;
    let zoom = app.views[app.active].camera.zoom;
    app.take_library_action(ctx, &mut page);
    let t = &mut app.views[app.active].timeline;
    match a {
        Warnings => assert!(app.warning_popup.take().is_some()),
        Monitor => assert!(app.monitor.take().is_some()),
        Tour => {
            assert!(app.tour.open);
            app.tour.open = false;
        }
        Hazards => assert!(
            app.forecast_tools.open
                && matches!(app.forecast_tools.page, forecast_tools::Page::Hazards)
        ),
        Storms => assert!(
            app.forecast_tools.open
                && matches!(app.forecast_tools.page, forecast_tools::Page::Storms)
        ),
        Zoom(_) => {
            let view = &mut app.views[app.active];
            assert!(
                view.camera_motion.active() || view.camera.zoom != zoom,
                "{id}"
            );
            view.camera_motion.cancel();
        }
        Palette(A::CycleBasemap) => assert_ne!(app.views[app.active].basemap, base),
        Palette(A::ToggleMute) => assert_ne!(app.settings.mute_alerts, muted),
        Palette(A::InstantReplay) => assert!(t.playing && t.playhead == 0 && t.loop_enabled),
        Palette(A::Reload) => assert!(t.frames_key.is_none()),
        Palette(A::GoLive) => assert!(t.following && t.playhead == 2),
        Step(0) => assert!(t.playing, "{id}"),
        Step(n) => assert_eq!(t.playhead, (1 + n) as usize, "{id}"),
        Restart => assert!(t.playhead == 0 && t.playing, "{id}"),
        Bookmark((_, _, site, at, _, _, _)) => {
            assert_eq!(t.seek_target, Some(at.parse().unwrap()), "{id}");
            assert_eq!(app.views[app.active].site.as_deref(), Some(site), "{id}");
        }
        Sites => assert!(app.site_dialog.take().is_some()),
        Field(tab) => {
            assert_eq!(page, Some(ControlsPage::Field));
            assert_eq!(
                ctx.data_mut(|d| d.remove_temp::<FieldTab>(
                    Id::new("lightweight_controls_drawer").with("field tab")
                )),
                Some(tab)
            );
        }
        Color(tab) => assert_eq!(
            ctx.data_mut(|d| d.remove_temp::<Option<colors::Tab>>(Id::new("tool palette tab"))),
            Some(Some(tab))
        ),
        Browse(_) | Layer(_) => assert!(app.weather_layers.open, "{id}"),
        Palette(A::ToggleOverlay(
            OverlayToggle::Tropical | OverlayToggle::Spotters | OverlayToggle::Webcams,
        )) => {
            app.sync_weather_layers(ctx);
            assert!(app.weather_layers.open && app.tool_active(a, page), "{id}");
        }
        Palette(A::ToggleField(_) | A::ToggleOverlay(_)) => {
            app.sync_weather_layers(ctx);
            assert_ne!(app.tool_active(a, page), before, "{id}");
            queue(ctx, a);
            app.take_library_action(ctx, &mut page);
            assert_eq!(app.tool_active(a, page), before, "{id}");
        }
        _ => assert!(app.tool_active(a, page), "{id}"),
    }
    match a {
        Step(_) | Restart | Bookmark(_) | Palette(A::InstantReplay | A::Reload) => {
            app.views[app.active].timeline.go_head()
        }
        Projection(true) => app.set_projection(ctx, false),
        Map(_) => app.finish_map_tools(),
        Reading => app.analysis_pick = false,
        Layer(_) => *app.layer_prefs_mut() = Default::default(),
        _ => {}
    }
}
