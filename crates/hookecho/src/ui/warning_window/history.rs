//! Storm-specific warning timeline, separate from map-wide warning activity.
use super::*;
use directory::{accent, tone};
use egui::{vec2, Button, Stroke};
use std::sync::Arc;

pub(crate) struct Row {
    pub at: DateTime<Utc>,
    pub label: &'static str,
    pub detail: String,
    pub observation: bool,
}

pub(crate) struct View {
    pub end: Option<DateTime<Utc>>,
    pub live: bool,
    pub rows: Arc<[Row]>,
    pub gaps: bool,
    pub reports_unavailable: bool,
    pub status: String,
    pub busy: bool,
}

pub(crate) fn supported(card: &WarnCard) -> bool {
    card.is_warning()
        && matches!(
            card.info.event.as_str(),
            "Tornado Warning" | "Severe Thunderstorm Warning" | "Flash Flood Warning"
        )
}

pub(super) fn show(
    ui: &mut Ui,
    history: Option<&View>,
    minimum: f32,
    tz: Option<Tz>,
) -> Option<MarginAction> {
    if timeline::disclosure(
        ui,
        ph::CLOCK_COUNTER_CLOCKWISE,
        "Storm history",
        history.is_some(),
        minimum,
    )
    .clicked()
    {
        return Some(MarginAction::StormHistory);
    }
    let history = history?;
    let Some(end) = history.end else {
        ui.weak("Waiting for a radar scan to set the history time.");
        return None;
    };
    let mut action = None;
    let blue = accent(ui);
    let amber = alert_accent(ui, FeatureKind::Watch);
    let at = crate::timefmt::fmt_date_clock(end, tz);
    let mode = if history.live { "Live" } else { "Archive" };
    ui.label(RichText::new(format!("{mode} · Hour ending {at}")).strong());
    ui.small(
        "NWS updates via IEM · Preliminary reports inside the warning at the time of the event.",
    );
    if history.gaps || history.reports_unavailable {
        ui.label(
            RichText::new(match (history.gaps, history.reports_unavailable) {
                (true, true) => "Warning and report history may be incomplete.",
                (true, false) => "Some warning intervals are unavailable.",
                _ => "Report coverage is incomplete.",
            })
            .size(12.)
            .color(amber),
        );
    }
    if history.rows.is_empty() {
        ui.weak("No matching events loaded for this hour.");
    } else {
        ui.small("Select an event to replay the nearest scan at this station (within 5 minutes).");
    }
    if !history.status.is_empty() {
        ui.label(RichText::new(&history.status).color(blue));
    }
    for row in history.rows.iter() {
        let when = crate::timefmt::fmt_clock(row.at, tz, false);
        let color = if row.observation { blue } else { amber };
        let title = format!("{when}  ·  {}", row.label);
        let text = if row.detail.is_empty() {
            title.clone()
        } else {
            format!("{title}\n{}", row.detail)
        };
        let button = Button::new(RichText::new(text).size(13.))
            .right_text(RichText::new(ph::PLAY_CIRCLE).size(18.).color(color))
            .wrap()
            .corner_radius(8)
            .min_size(vec2(ui.available_width(), minimum.max(44.)))
            .fill(tone(ui, color, 0.07))
            .stroke(Stroke::new(1., tone(ui, color, 0.22)));
        if ui
            .add_enabled(!history.busy, button)
            .named(&format!("Replay {title}"))
            .clicked()
        {
            action = Some(MarginAction::ReplayEvent(row.at));
        }
    }
    action
}
