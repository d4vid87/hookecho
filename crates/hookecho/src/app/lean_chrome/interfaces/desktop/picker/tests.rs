use super::*;
use egui::{Event, Modifiers, PointerButton};

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .into()
}

fn click(pos: egui::Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

// Exercise real egui hit testing on a short desktop, including the initial
// sizing pass. The grid must not intercept the footer or activate on focus.
fn frame(ctx: &Context, picker: &mut Picker, events: Vec<Event>) -> (Action, egui::FullOutput) {
    let mut profile = Profiles::default();
    profile.factory = Factory::Station;
    let mut result = Action::Stay;
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
            events,
            ..Default::default()
        },
        |ui| {
            result = picker.show(ui.ctx(), &profile, active());
        },
    );
    (result, output)
}

#[test]
fn navigate_from_active_layout_and_commit_only_on_enter() {
    let ctx = Context::default();
    let mut picker = Picker::default();
    for _ in 0..3 {
        assert_eq!(frame(&ctx, &mut picker, vec![]).0, Action::Stay);
    }
    for (k, expected) in [
        (Key::ArrowDown, Factory::Compare),
        (Key::ArrowLeft, Factory::Watch),
        (Key::End, Factory::Wide),
        (Key::Home, Factory::OpenSky),
        (Key::ArrowRight, Factory::Station),
        (Key::ArrowUp, Factory::Station),
        (Key::ArrowDown, Factory::Compare),
    ] {
        assert_eq!(frame(&ctx, &mut picker, key(k)).0, Action::Stay);
        assert!(
            ctx.memory(|m| m.has_focus(Id::new((PICKER, expected)))),
            "{k:?}"
        );
    }
    assert_eq!(
        frame(&ctx, &mut picker, key(Key::Enter)).0,
        Action::Use(Factory::Compare)
    );
}

#[test]
fn compact_picker_targets_and_dismissal() {
    let ctx = Context::default();
    let mut picker = Picker::default();
    for _ in 0..3 {
        frame(&ctx, &mut picker, vec![]);
    }
    let (_, output) = frame(&ctx, &mut picker, vec![]);
    let label = |name: &str| {
        output
            .shapes
            .iter()
            .find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                if !t.galley.text().ends_with(name) {
                    return None;
                }
                let center = t.visual_bounding_rect().center();
                assert!(
                    s.clip_rect.contains(center) && center.y < 480.,
                    "{name}: {center:?}"
                );
                Some(center)
            })
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    for t in templates() {
        assert_eq!(
            frame(&ctx, &mut picker, click(label(&t.name))).0,
            Action::Use(t.id)
        );
    }
    for (target, expected) in [
        ("Previews", Action::Previews),
        ("Full map", Action::Use(Factory::Inset)),
        ("My workspace", Action::Use(Factory::Workspace)),
        ("My dock", Action::Use(Factory::Dock)),
        ("Radar controls", Action::Controls),
    ] {
        assert_eq!(
            frame(&ctx, &mut picker, click(label(target))).0,
            expected,
            "{target}"
        );
    }
    assert_eq!(frame(&ctx, &mut picker, key(Key::Escape)).0, Action::Close);
    assert_eq!(
        frame(&ctx, &mut picker, click(pos2(650., 380.))).0,
        Action::Close
    );
}
