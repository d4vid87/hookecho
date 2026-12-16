/// The archive-day control inside the LIVE/ARCHIVE badge menu. `Some` on the frame the user
/// picks a new day.
///
/// Native gets a calendar. The web build does not: the picker widget and the `jiff` date type
/// it takes cost about 120 KB gzipped, which is a real share of the wasm budget to spend on a
/// convenience, and a typed date reaches 1991 just as directly. Everything else about the menu
/// — the carets, the UTC-day caveat — is the same on both.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn archive_day_input(ui: &mut egui::Ui, date: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
    let mut picked = to_jiff(date);
    let changed = ui
        .add(
            egui_extras::DatePickerButton::new(&mut picked)
                .id_salt("archive-day")
                .format("%Y-%m-%d")
                .highlight_weekends(false),
        )
        .on_hover_text("Archive days are UTC days — the S3 buckets are bucketed that way")
        .changed();
    changed.then(|| from_jiff(picked)).flatten()
}

/// Web: type the day instead. The buffer lives in egui's own memory rather than app state,
/// because a half-typed date is not something the app has any use for.
#[cfg(target_arch = "wasm32")]
pub(super) fn archive_day_input(ui: &mut egui::Ui, date: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
    let id = ui.make_persistent_id("archive-day-text");
    let (previous, mut buf) = ui.data(|d| d.get_temp::<(chrono::NaiveDate, String)>(id))
        .unwrap_or_else(|| (date, date.to_string()));
    if previous != date {
        buf = date.to_string();
    }
    let padding = ((ui.spacing().interact_size.y - ui.text_style_height(&egui::TextStyle::Monospace)) / 2.0)
        .ceil().max(0.0) as i8;
    let resp = ui
        .add(
            egui::TextEdit::singleline(&mut buf)
                .margin(egui::Margin::symmetric(3, padding))
                .desired_width(84.0)
                .font(egui::TextStyle::Monospace),
        )
        .on_hover_text(
            "Archive days are UTC days — the S3 buckets are bucketed that way. \
             Type YYYY-MM-DD; the archive starts 1991-06-05.",
        );
    crate::ui::a11y::record_target(&resp, "Archive date in UTC");
    let out = if resp.changed() {
        parse_archive_day(&buf).filter(|d| *d != date)
    } else {
        None
    };
    if !resp.has_focus() && out.is_none() {
        buf = date.to_string();
    }
    ui.data_mut(|d| d.insert_temp(id, (date, buf)));
    out
}

#[cfg(any(target_arch = "wasm32", test))]
fn parse_archive_day(input: &str) -> Option<chrono::NaiveDate> {
    let date = chrono::NaiveDate::parse_from_str(input, "%Y-%m-%d").ok()?;
    (date.to_string() == input).then_some(date)
}

#[test]
fn typed_archive_day_requires_a_complete_utc_date() {
    assert_eq!(parse_archive_day("2024-02-29"), chrono::NaiveDate::from_ymd_opt(2024, 2, 29));
    for partial in ["2024", "2024-0", "2024-02-", "2024-02-2", "2024-2-29", "2023-02-29"] {
        assert_eq!(parse_archive_day(partial), None, "{partial}");
    }
}

/// A chrono date as a jiff one, for `egui_extras`'s date picker.
///
/// ponytail: the two crates model a civil date identically, so this is a field copy. It exists
/// because the picker is the only jiff-speaking thing in the app and converting one widget's
/// argument is cheaper than migrating every date in the codebase. Out-of-range dates cannot
/// happen — chrono's year range is a subset of jiff's — so the fallback is the epoch.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn to_jiff(d: chrono::NaiveDate) -> jiff::civil::Date {
    use chrono::Datelike;
    jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8)
        .unwrap_or(jiff::civil::Date::ZERO)
}

/// The inverse of [`to_jiff`]; `None` for a date chrono cannot represent.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn from_jiff(d: jiff::civil::Date) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(d.year() as i32, d.month() as u32, d.day() as u32)
}
