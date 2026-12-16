//! Timeline bulletin readout. The source alert stays intact.
use wxdata::overlay::AlertInfo;

pub(crate) struct Metric {
    pub(crate) label: &'static str,
    pub(crate) value: String,
}

pub(crate) struct Facts {
    pub(crate) subject: Option<String>,
    pub(crate) introduction: Option<String>,
    pub(crate) overview: Option<String>,
    pub(crate) metrics: Vec<Metric>,
    pub(crate) coverage: Option<String>,
    pub(crate) issuer: String,
}

impl Facts {
    pub(crate) fn new(info: &AlertInfo) -> Self {
        let issuer = info
            .provenance
            .as_ref()
            .and_then(|source| {
                source
                    .issuer
                    .as_deref()
                    .into_iter()
                    .chain([source.distribution.as_str()])
                    .map(str::trim)
                    .find(|s| !s.is_empty())
            })
            .unwrap_or("Issuer unavailable")
            .to_owned();

        let mut metrics = Vec::new();
        for (label, value) in [
            ("Detection", info.tornado_detection.as_deref()),
            ("Damage threat", info.damage_threat.as_deref()),
            (
                "Hail",
                info.max_hail_in
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .map(|n| format!("{n:.2} in"))
                    .as_deref(),
            ),
            ("Wind gusts", info.max_wind.as_deref()),
        ] {
            if let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) {
                metrics.push(Metric {
                    label,
                    value: value.replace('_', " "),
                });
            }
        }

        let what = field(&info.description, "WHAT...");
        if let Some(text) = &what {
            if let Some(value) = quantity(
                text,
                &["Total snow accumulations ", "Snow accumulations "],
                " inches",
            ) {
                metrics.push(Metric {
                    label: "Snowfall",
                    value: format!("{value} in"),
                });
            }
            if !metrics.iter().any(|m| m.label == "Wind gusts") {
                wind_metrics(&mut metrics, text);
            }
        }
        if info.event == "Flood Warning" {
            let lines = info.description.lines().map(str::trim);
            let observed = lines.clone().filter_map(|line| {
                line.strip_prefix("- At ")?
                    .split_once(" the stage was ")
                    .map(|(_, value)| value)
            });
            let threshold = lines.filter_map(|line| line.strip_prefix("- Flood stage is "));
            for (label, value) in [
                ("Observed stage", feet(observed)),
                ("Flood stage", feet(threshold)),
            ] {
                if let Some(value) = value {
                    metrics.push(Metric { label, value });
                }
            }
        }
        let subject = statement_subject(info);
        let introduction = subject
            .as_deref()
            .and_then(|title| statement_intro(info, title));
        let overview = what
            .filter(|s| !s.is_empty())
            .or_else(|| field(&info.description, "HAZARD..."))
            .map(|text| {
                text.split(". ")
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('.')
                    .to_owned()
            })
            .filter(|s| !s.is_empty() && s.len() <= 160)
            .filter(|s| {
                subject
                    .as_ref()
                    .is_none_or(|title| !title.trim_end_matches('.').eq_ignore_ascii_case(s))
            });

        // CAP areaDesc can also list forecast zones, parishes or marine waters.
        let count = info
            .area
            .split(';')
            .filter(|s| !s.trim().is_empty())
            .count();
        let coverage = (count > 1).then(|| {
            let counties = field(&info.description, "WHERE...").is_some_and(|place| {
                place.strip_suffix(" Counties.").is_some_and(|names| {
                    names.split(',').count() == count
                        && names.split(',').all(|name| {
                            let name = name.trim().trim_start_matches("and ");
                            info.area.split(';').any(|area| area.trim() == name)
                        })
                })
            });
            if counties {
                format!("{count} counties")
            } else {
                format!("{count} areas")
            }
        });
        Self {
            subject,
            introduction,
            overview,
            metrics,
            coverage,
            issuer,
        }
    }
}

/// Use the issuing office's words. The CAP headline often contains only the
/// product name and time, and older cached statements have no NWSheadline.
pub(crate) fn statement_subject(info: &AlertInfo) -> Option<String> {
    if !info.event.eq_ignore_ascii_case("Special Weather Statement") {
        return None;
    }
    let meaningful = |text: &str| {
        let text = text
            .trim()
            .trim_start_matches("...")
            .trim_end_matches("...")
            .trim();
        let lower = text.to_ascii_lowercase();
        (text.chars().any(char::is_alphabetic)
            && !lower.starts_with("special weather statement")
            && !lower.starts_with("issued by ")
            && !lower.starts_with("national weather service ")
            && !lower.starts_with("locations impacted")
            && !text.starts_with(['*', '$'])
            && ![
                "WHERE...",
                "WHEN...",
                "SOURCE...",
                "LAT...LON",
                "TIME...MOT...LOC",
            ]
            .iter()
            .any(|key| text.starts_with(key))
            && !text.eq_ignore_ascii_case(info.area.trim()))
        .then(|| text.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    if let Some(title) = info.statement_headline.as_deref().and_then(meaningful) {
        return Some(title);
    }
    for prefix in ["WHAT...", "HAZARD..."] {
        if let Some(text) = field(&info.description, prefix).filter(|s| !s.is_empty()) {
            return Some(lead_sentence(&text).trim_end_matches('.').to_owned());
        }
    }
    let mut lines = info.description.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        let Some(mut lead) = meaningful(line) else {
            continue;
        };
        if line.ends_with("...") {
            return Some(lead);
        }
        while let Some(next) =
            lines.next_if(|s| !s.is_empty() && !s.starts_with('*') && !s.starts_with("..."))
        {
            lead.push(' ');
            lead.push_str(next);
            if next.ends_with("...") {
                break;
            }
        }
        if let Some(title) = meaningful(lead_sentence(&lead).trim_end_matches('.')) {
            return Some(title);
        }
    }
    meaningful(&info.headline)
}

/// Keep complete sentences, including decimals and common abbreviations.
fn lead_sentence(text: &str) -> &str {
    for (i, _) in text.match_indices(". ") {
        let word = text[..i].split_whitespace().next_back().unwrap_or("");
        if word.len() > 1
            && !word.ends_with('.')
            && !matches!(word, "St" | "Mt" | "Dr" | "U.S" | "a.m" | "p.m")
        {
            return &text[..=i];
        }
    }
    text
}

/// Give a short NWS subject some context without repeating a fallback title
/// or exposing raw CAP field names and location lists in the header.
fn statement_intro(info: &AlertInfo, title: &str) -> Option<String> {
    info.statement_headline.as_ref()?;
    let first = info
        .description
        .trim()
        .lines()
        .map(str::trim)
        .take_while(|line| !line.is_empty() && !line.starts_with('*') && !line.contains("..."))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    if first.is_empty()
        || first
            .to_ascii_lowercase()
            .starts_with("special weather statement")
        || first.eq_ignore_ascii_case(info.area.trim())
        || first
            .to_ascii_lowercase()
            .starts_with(&title.to_ascii_lowercase())
    {
        return None;
    }
    let one = lead_sentence(&first);
    let two = lead_sentence(first[one.len()..].trim_start());
    if one.len() + two.len() < 280 && !two.is_empty() {
        Some(format!("{one} {two}"))
    } else {
        (one.len() <= 280).then(|| one.to_owned())
    }
}

fn wind_metrics(metrics: &mut Vec<Metric>, text: &str) {
    if let Some(value) = quantity(text, &["Winds gusting ", "Wind gusts "], " mph") {
        metrics.push(Metric {
            label: "Wind gusts",
            value: format!("{value} mph"),
        });
        return;
    }
    // A single outlook, e.g. "South winds 20 to 30 mph with gusts up to 60 mph possible."
    let text = text.trim_end_matches('.');
    let text = text
        .strip_suffix(" possible")
        .or_else(|| text.strip_suffix(" expected"))
        .unwrap_or(text);
    if let Some((wind, gust)) = text.split_once(" with gusts up to ") {
        let words = wind.split_whitespace().collect::<Vec<_>>();
        if let [_, "winds", a, "to", b, "mph"] = words.as_slice() {
            let speed = |s: &str| s.parse::<u16>().ok();
            let Some(gust) = gust.strip_suffix(" mph").and_then(speed) else {
                return;
            };
            if matches!((speed(a), speed(b)), (Some(lo), Some(hi)) if lo <= hi && hi <= gust) {
                metrics.push(Metric {
                    label: "Wind",
                    value: format!("{a}–{b} mph"),
                });
                metrics.push(Metric {
                    label: "Wind gusts",
                    value: format!("Up to {gust} mph"),
                });
            }
        }
    }
}

/// Avoid summarizing several gauges or inferring stage from an impact threshold.
fn feet<'a>(mut values: impl Iterator<Item = &'a str>) -> Option<String> {
    let level = values.next()?.strip_suffix(" feet.")?;
    (values.next().is_none() && level.parse::<f32>().ok()?.is_finite())
        .then(|| format!("{level} ft"))
}

/// Join wrapped lines within one NWS block. Stop before any following field.
fn field(text: &str, prefix: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim);
    let first = lines.find_map(|line| {
        line.trim_start_matches('*')
            .trim_start()
            .strip_prefix(prefix)
    })?;
    let rest = lines
        .take_while(|line| !line.is_empty() && !line.starts_with('*') && !line.contains("..."));
    Some(
        std::iter::once(first)
            .chain(rest)
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Accept only unambiguous, complete measurements. A regional qualifier,
/// mixed units or a second forecast must stay in the original bulletin.
fn quantity(text: &str, prefixes: &[&str], unit: &str) -> Option<String> {
    let mut values = text
        .trim_end_matches('.')
        .split(". ")
        .filter_map(|sentence| {
            prefixes
                .iter()
                .find_map(|prefix| sentence.strip_prefix(prefix))
        });
    let value = values.next()?.strip_suffix(unit)?;
    if values.next().is_some() {
        return None;
    }
    let words = value.split_whitespace().collect::<Vec<_>>();
    let number = |n: &str| n.parse::<u16>().ok();
    match words.as_slice() {
        [a, "to", b] | ["of", a, "to", b] | ["between", a, "and" | "to", b]
            if number(a)? <= number(b)? =>
        {
            Some(format!("{a}–{b}"))
        }
        ["up", "to", n] | ["as", "high", "as", n] if number(n).is_some() => {
            Some(format!("Up to {n}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn alert(text: &str) -> AlertInfo {
        serde_json::from_value(serde_json::json!({
            "id": "test", "event": "Winter Storm Warning", "headline": "",
            "description": text, "instruction": "", "area": "Greene; Webster; Barry",
            "provenance": { "issuer":"NWS Springfield MO", "distribution": "NWS alert" }
        }))
        .unwrap()
    }

    #[test]
    fn special_statement_keeps_the_office_subject_and_first_two_sentences() {
        let mut a = alert(
            "Snow showers will move west to east through the region from late\r\n\
            this evening until the early morning hours. Light accumulations of\n\
            0.5 inch are possible in the mountains. A third sentence follows.",
        );
        a.event = "Special Weather Statement".into();
        a.headline = "Special Weather Statement issued December 15 by NWS Morristown TN".into();
        a.statement_headline =
            Some("Light Accumulating Snowfall Tonight\ninto Wednesday Morning".into());
        let facts = Facts::new(&a);
        assert_eq!(
            facts.subject.as_deref(),
            Some("Light Accumulating Snowfall Tonight into Wednesday Morning")
        );
        assert_eq!(facts.introduction.as_deref(), Some(
            "Snow showers will move west to east through the region from late this evening until the early morning hours. Light accumulations of 0.5 inch are possible in the mountains."
        ));
        a.statement_headline = None;
        let facts = Facts::new(&a);
        assert_eq!(facts.subject.as_deref(), Some("Snow showers will move west to east through the region from late this evening until the early morning hours"));
        assert!(facts.introduction.is_none());
        a.description.clear();
        assert!(statement_subject(&a).is_none());
        a.headline = "Patchy fog possible overnight".into();
        assert_eq!(statement_subject(&a).as_deref(), Some(a.headline.as_str()));
    }

    #[test]
    fn special_statement_fallback_uses_weather_and_preserves_qualifiers() {
        for (body, expected) in [
            ("* WHAT...Patchy black ice possible.\n* WHERE...Greene County.", "Patchy black ice possible"),
            ("At 9 PM, a storm was located near town.\nHAZARD...Wind gusts up to 50 mph.\nSOURCE...Radar.", "Wind gusts up to 50 mph"),
            ("...DENSE FOG POSSIBLE\nTHIS EVENING...\nVisibility could drop.", "DENSE FOG POSSIBLE THIS EVENING"),
            ("Special Weather Statement issued by NWS\n\nUp to 0.5 inch possible near St. Louis. Roads may be slick.", "Up to 0.5 inch possible near St. Louis"),
        ] {
            let mut a = alert(body);
            assert!(statement_subject(&a).is_none());
            a.event = "Special Weather Statement".into();
            let facts = Facts::new(&a);
            assert_eq!(facts.subject.as_deref(), Some(expected));
            assert!(facts.overview.is_none());
        }
        let mut a = alert("Greene; Webster; Barry");
        a.event = "Special Weather Statement".into();
        assert!(statement_subject(&a).is_none());
    }

    #[test]
    fn preserves_the_issued_snow_and_gust_ranges() {
        let a = alert("* WHAT...Heavy snow expected. Total snow accumulations between 5 and\n7 inches. Winds gusting between 25 to 35 mph.\n\n* WHERE...Barry, Greene, and Webster Counties.");
        let f = Facts::new(&a);
        assert_eq!(f.overview.as_deref(), Some("Heavy snow expected"));
        assert_eq!(f.coverage.as_deref(), Some("3 counties"));
        assert_eq!(f.issuer, "NWS Springfield MO");
        assert_eq!(f.metrics.len(), 2);
        assert_eq!(f.metrics[0].value, "5–7 in");
        assert_eq!(f.metrics[1].value, "25–35 mph");
    }

    #[test]
    fn honors_structured_tags_and_distribution_for_other_products() {
        let mut a = alert("* WHAT...Winds gusting as high as 25 mph.");
        a.provenance = Some(wxdata::overlay::AlertProvenance {
            issuer: None,
            distribution: "MeteoAlarm".into(),
        });
        a.tornado_detection = Some("RADAR_INDICATED".into());
        a.damage_threat = Some("CONSIDERABLE".into());
        a.max_wind = Some("60 MPH".into());
        a.max_hail_in = Some(1.25);
        let f = Facts::new(&a);
        assert_eq!(f.issuer, "MeteoAlarm");
        assert_eq!(f.coverage.as_deref(), Some("3 areas"));
        let values: Vec<_> = f.metrics.iter().map(|m| m.value.as_str()).collect();
        assert_eq!(
            values,
            ["RADAR INDICATED", "CONSIDERABLE", "1.25 in", "60 MPH"]
        );
    }

    #[test]
    fn distinguishes_wind_from_gusts_and_keeps_the_watch_qualifier() {
        let facts = Facts::new(&alert(
            "* WHAT...South winds 20 to 30 mph with gusts up to 60 mph possible.",
        ));
        assert_eq!(facts.metrics[0].value, "20–30 mph");
        assert_eq!(facts.metrics[1].value, "Up to 60 mph");
        assert!(facts.overview.unwrap().ends_with("possible"));
    }

    #[test]
    fn extracts_only_the_reported_stage_and_flood_threshold() {
        let mut a = alert("* IMPACT...At 10 feet road flooding is possible.\n- At 6:15 PM CST Sunday the stage was 10.1 feet.\n- Bankfull stage is 8.0 feet.\n- Flood stage is 9.0 feet.");
        a.event = "Flood Warning".into();
        let f = Facts::new(&a);
        assert_eq!(f.metrics.len(), 2);
        assert_eq!(f.metrics[0].value, "10.1 ft");
        assert_eq!(f.metrics[1].value, "9.0 ft");
    }

    #[test]
    fn skips_ambiguous_quantities_and_missing_fields() {
        let mut a = alert("* WHAT...Snow expected. Total snow accumulations up to 4 inches above 3000 feet.\n* IMPACTS...Winds gusting as high as 70 mph.");
        a.provenance = None;
        a.area.clear();
        let f = Facts::new(&a);
        assert_eq!(f.issuer, "Issuer unavailable");
        assert!(f.metrics.is_empty());
        assert!(f.coverage.is_none());
        assert_eq!(
            Facts::new(&alert("HAZARD...Pea size hail.\nSOURCE...Radar indicated."))
                .overview
                .as_deref(),
            Some("Pea size hail")
        );
        assert!(Facts::new(&alert("")).overview.is_none());
    }
}
