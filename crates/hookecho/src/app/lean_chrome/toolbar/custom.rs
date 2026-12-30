//! Ordered, user-configured bottom bar. Contextual buttons keep their place
//! in the saved order even while another workspace owns their controls.
use super::{row_widths, Key, BUTTON_HEIGHT, MARGIN};
use crate::settings::ToolbarPrefs;
use egui::{pos2, vec2, Rect, Vec2};

pub(super) fn available(
    key: Key,
    national: bool,
    analysis: bool,
    day: bool,
    live: bool,
    player: bool,
) -> bool {
    use Key::*;
    match key {
        Field => false, // Studio shortcut only
        #[cfg(target_arch = "wasm32")]
        Broadcast => false,
        Detail => !national,
        Previous | Next => analysis,
        Play => analysis || (!national && !player),
        Rain | Velocity => !analysis && !national && !player,
        Mrms => !analysis && !national,
        Spc => !analysis,
        Day => !analysis && day,
        Live => live,
        Radar | National | Analysis | Controls | Layers | Forecast | Places | Colors | MapTools => {
            true
        }
    }
}

// Minimize row count, then balance the rows by minimizing the sum of squared
// widths. Every break preserves reading order. At most 19 keys, no heap scratch.
fn row_ends(keys: &[Key], room: f32) -> [usize; Key::ALL.len()] {
    let mut ends = [keys.len(); Key::ALL.len()];
    if row_widths(keys).0 <= room {
        return ends;
    }
    let mut best = [(usize::MAX, f32::INFINITY); Key::ALL.len() + 1];
    best[keys.len()] = (0, 0.);
    for start in (0..keys.len()).rev() {
        let mut width = 0.;
        for (i, key) in keys.iter().enumerate().skip(start) {
            width += key.widths().0;
            if width > room && i > start {
                break;
            }
            let (rows, cost) = best[i + 1];
            let score = (rows + 1, cost + width * width);
            if score <= best[start] {
                best[start] = score;
                ends[start] = i + 1;
            }
        }
    }
    ends
}

pub(super) fn layout(
    width: f32,
    national: bool,
    analysis: bool,
    day: bool,
    live: bool,
    player: bool,
    prefs: &ToolbarPrefs,
) -> (Vec2, Vec<(Key, Rect)>) {
    if prefs.hidden || width < 1. {
        return (Vec2::ZERO, Vec::new());
    }
    let mut keys = Key::ALL;
    let mut count = 0;
    for &key in &prefs.order {
        if prefs.enabled(key) && available(key, national, analysis, day, live, player) {
            keys[count] = key;
            count += 1;
        }
    }
    if count == 0 {
        return (Vec2::ZERO, Vec::new());
    }
    let keys = &keys[..count];
    let inset = ((width - BUTTON_HEIGHT) / 2.).clamp(0., MARGIN + 4.);
    let margin = inset.min(MARGIN);
    let room = (width - 2. * inset).floor();
    let ends = row_ends(keys, room);
    // Size a short bar to its contents, independently of the floating player.
    let mut inner = 0_f32;
    let mut start = 0;
    while start < count {
        inner = inner.max(row_widths(&keys[start..ends[start]]).1.min(room));
        start = ends[start];
    }
    let mut buttons = Vec::with_capacity(count);
    let mut top = 0.;
    start = 0;
    while start < count {
        let row = &keys[start..ends[start]];
        let (min, ideal) = row_widths(row);
        let expansion = ((inner - min) / (ideal - min).max(1.)).clamp(0., 1.);
        let extra = (inner - ideal).max(0.) / row.len() as f32;
        let mut x = 0_f32;
        for &key in row {
            let (a, b) = key.widths();
            let left = margin + x.round();
            x += a + expansion * (b - a) + extra;
            let right = margin + x.round().min(inner);
            buttons.push((
                key,
                Rect::from_min_max(pos2(left, top), pos2(right, top + BUTTON_HEIGHT)),
            ));
        }
        top += BUTTON_HEIGHT + 1.;
        start = ends[start];
    }
    (vec2(inner + margin * 2., top - 1.), buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contextual_buttons_match_the_standard_toolbar() {
        let prefs = ToolbarPrefs::default();
        for flags in 0..32 {
            let [national, analysis, day, live, player] =
                [1, 2, 4, 8, 16].map(|bit| flags & bit != 0);
            let (_, standard) = super::super::layout(1392., national, analysis, day, live, player);
            let (_, custom) = layout(1392., national, analysis, day, live, player, &prefs);
            assert_eq!(custom.len(), standard.len());
            for (key, _) in standard {
                assert!(
                    custom.iter().any(|(k, _)| *k == key),
                    "{key:?} missing for {flags}"
                );
            }
        }
    }

    #[test]
    fn custom_order_wraps_without_clipping_or_shrinking_buttons() {
        let mut prefs = ToolbarPrefs::default();
        prefs.order.reverse();
        prefs.set_enabled(Key::Layers, false);
        prefs.set_enabled(Key::Controls, false);
        for (national, analysis, player) in [
            (true, false, false),
            (false, true, false),
            (false, false, false),
            (false, false, true),
        ] {
            let expected: Vec<_> = Key::ALL
                .into_iter()
                .rev()
                .filter(|k| {
                    !matches!(k, Key::Layers | Key::Controls)
                        && available(*k, national, analysis, true, true, player)
                })
                .collect();
            for width in (280..=1450).map(|w| w as f32 + 0.5) {
                let (size, buttons) = layout(width, national, analysis, true, true, player, &prefs);
                assert!(size.x <= width);
                assert!(buttons.iter().map(|(k, _)| *k).eq(expected.iter().copied()));
                let bounds = Rect::from_min_size(egui::Pos2::ZERO, size);
                for (i, (key, rect)) in buttons.iter().enumerate() {
                    assert!(bounds.contains_rect(*rect));
                    assert!(rect.width() >= key.widths().0 && rect.height() >= 44.);
                    if i > 0 {
                        let previous = buttons[i - 1].1;
                        assert!(
                            previous.bottom() <= rect.top()
                                || (previous.top() == rect.top()
                                    && previous.right() <= rect.left())
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hidden_empty_and_unavailable_bars_reserve_no_space() {
        let mut prefs = ToolbarPrefs {
            hidden: true,
            ..Default::default()
        };
        let sweep = |prefs: &ToolbarPrefs| layout(393., false, false, false, false, true, prefs);
        assert_eq!(sweep(&prefs), (Vec2::ZERO, vec![]));
        prefs.hidden = false;
        for key in Key::ALL {
            prefs.set_enabled(key, false);
        }
        assert_eq!(sweep(&prefs), (Vec2::ZERO, vec![]));
        prefs.set_enabled(Key::Day, true);
        assert_eq!(sweep(&prefs), (Vec2::ZERO, vec![]));
        prefs.set_enabled(Key::Places, true);
        assert_eq!(
            sweep(&prefs).0,
            vec2(Key::Places.widths().1 + 2. * MARGIN, BUTTON_HEIGHT)
        );
    }

    #[test]
    fn wraps_into_balanced_rows_only_when_needed() {
        use Key::*;
        let keys = [Radar, Spc, Layers, Places, MapTools, Mrms];
        let ends = row_ends(&keys, 5. * 44.);
        assert_eq!((ends[0], ends[3]), (3, 6));
        assert_eq!(row_ends(&keys, 6. * 44.)[0], 6);
    }
}
