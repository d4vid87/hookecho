//! SPC forecaster reasoning for the same issuance as a selected convective outlook.

use anyhow::{ensure, Context};
use chrono::{DateTime, NaiveDateTime, Utc};

const BASE: &str = "https://www.spc.noaa.gov/products/outlook";

#[derive(Debug, Clone)]
pub struct Discussion {
    pub summary: Option<String>,
    pub model_guidance: Vec<String>,
    pub text: String,
    pub source_url: String,
}

fn product(day: u8) -> Option<u8> {
    match day {
        1..=3 => Some(day),
        4..=8 => Some(48),
        _ => None,
    }
}

pub fn latest_url(day: u8) -> Option<String> {
    Some(format!("{BASE}/day{}otlk.html", product(day)?))
}

/// Use the advertised archive cycle. The cycle and actual issue minute often differ.
fn archive_url(html: &str, product: u8) -> Option<String> {
    let suffix = if product == 48 {
        "D48".to_owned()
    } else {
        format!("DY{product}")
    };
    let (_, rest) = html.split_once(&format!("/KWNSPTS{suffix}_"))?;
    let (stamp, _) = rest.split_once(".txt")?;
    let cycle = NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M").ok()?;
    Some(format!(
        "{BASE}/archive/{}/day{product}otlk_{}.html",
        cycle.format("%Y"),
        cycle.format("%Y%m%d_%H%M")
    ))
}

fn mentions_guidance(paragraph: &str) -> bool {
    const TERMS: &[&str] = &[
        "guidance",
        "model",
        "models",
        "ensemble",
        "ensembles",
        "hrrr",
        "href",
        "rap",
        "rrfs",
        "nam",
        "gfs",
        "gefs",
        "ecmwf",
        "eps",
        "cam",
        "cams",
        "mpas",
        "wrf",
        "fv3",
        "refs",
    ];
    let lower = paragraph.to_ascii_lowercase();
    lower.contains("rapid refresh")
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| TERMS.contains(&word))
}

fn parse(html: &str, day: u8, issue: DateTime<Utc>) -> anyhow::Result<Discussion> {
    let product = product(day).context("SPC outlook day out of range")?;
    ensure!(html.len() <= 1024 * 1024, "SPC discussion exceeds 1 MB");
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<pre>").context("SPC discussion missing")? + "<pre>".len();
    let end = lower[start..]
        .find("</pre>")
        .context("SPC discussion incomplete")?
        + start;
    let bulletin = crate::cpc::plain_text(&html[start..end]);
    let mut lines = bulletin.lines().map(str::trim);
    let header = format!("SPC AC {}", issue.format("%d%H%M"));
    ensure!(
        lines.any(|l| l == header
            || l.strip_prefix(&header)
                .is_some_and(|s| s.starts_with(char::is_whitespace))),
        "SPC discussion is from another issuance"
    );
    let title = if product == 48 {
        "Day 4-8".to_owned()
    } else {
        format!("Day {day}")
    };
    let title = format!("{title} Convective Outlook").to_ascii_uppercase();
    ensure!(
        lines.any(|l| l.to_ascii_uppercase().starts_with(&title)),
        "SPC discussion is for another forecast day"
    );
    ensure!(
        lines.any(|l| l.to_ascii_uppercase().starts_with("VALID ")),
        "SPC validity missing"
    );

    let signature_date = issue.format("%m/%d/%Y").to_string();
    let mut narrative = String::new();
    let signature = lines.find(|line| {
        if line.starts_with("..") && !line.starts_with("...") && line.contains(".. ") {
            return true;
        }
        narrative.push_str(line);
        narrative.push('\n');
        false
    });
    ensure!(
        signature.is_some_and(|s| s.ends_with(&signature_date)),
        "SPC signature date differs from the outlook"
    );
    ensure!(
        !narrative.trim().is_empty(),
        "SPC discussion missing forecast reasoning"
    );

    let mut summary = None;
    let mut model_guidance = Vec::new();
    let mut paragraphs = Vec::new();
    for block in narrative.trim().split("\n\n") {
        // SPC hard-wraps the narrative, sometimes immediately below a section heading.
        let (heading, words) = match block.split_once('\n') {
            Some((first, rest)) if first.starts_with("...") && first.ends_with("...") => {
                (Some(first), rest)
            }
            _ => (None, block),
        };
        let paragraph = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if heading.is_some_and(|h| h.eq_ignore_ascii_case("...SUMMARY...")) {
            summary = Some(paragraph.clone());
        }
        if mentions_guidance(&paragraph) {
            model_guidance.push(paragraph.clone());
        }
        paragraphs.push(match heading {
            Some(h) => format!("{h}\n{paragraph}"),
            None => paragraph,
        });
    }
    // Updated outlooks can reprint an older discussion after the forecaster signs off.
    let previous = lines
        .take_while(|line| !line.starts_with("CLICK TO GET") && !line.starts_with("NOTE:"))
        .collect::<Vec<_>>()
        .join("\n");
    if previous
        .trim_start()
        .to_ascii_uppercase()
        .starts_with(".PREV")
    {
        paragraphs.extend(
            previous
                .trim()
                .split("\n\n")
                .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")),
        );
    }
    Ok(Discussion {
        summary,
        model_guidance,
        text: paragraphs.join("\n\n"),
        source_url: archive_url(html, product)
            .unwrap_or_else(|| format!("{BASE}/day{product}otlk.html")),
    })
}

pub async fn fetch(
    client: &reqwest::Client,
    day: u8,
    issued: DateTime<Utc>,
) -> anyhow::Result<Discussion> {
    let url = latest_url(day).context("SPC outlook day out of range")?;
    let body = client
        .get(crate::net::fetch_url(&url))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", crate::alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse(&body, day, issued)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(stamp: &str) -> DateTime<Utc> {
        NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M")
            .unwrap()
            .and_utc()
    }

    const DAY2: &str = r#"<html><pre>
   SPC AC 041730

   Day 2 Convective Outlook
   NWS Storm Prediction Center Norman OK
   1130 AM CST Fri Dec 04 2026

   Valid 051200Z - 061200Z

   ...SUMMARY...
   Storms are possible in northern
   Texas.

   ...Discussion...
   The Rapid Refresh has a different track.

   Other conditions remain uncertain.

   ..Kerr.. 12/04/2026

   CLICK TO GET <a href="archive/2026/KWNSPTSDY2_202612041730.txt">source</a>
   </pre>map navigation</html>"#;

    #[test]
    fn returns_issue_specific_summary_and_original_guidance() {
        let discussion = parse(DAY2, 2, issue("202612041730")).unwrap();
        assert_eq!(
            discussion.summary.as_deref(),
            Some("Storms are possible in northern Texas.")
        );
        assert_eq!(
            discussion.model_guidance,
            ["The Rapid Refresh has a different track."]
        );
        assert!(discussion
            .text
            .contains("Other conditions remain uncertain."));
        assert!(!discussion.text.contains("CLICK TO GET"));
        assert_eq!(
            discussion.source_url,
            "https://www.spc.noaa.gov/products/outlook/archive/2026/day2otlk_20261204_1730.html"
        );
    }

    #[test]
    fn rejects_neighboring_issues_and_different_products() {
        for issued in ["202612041729", "202611041730"] {
            assert!(parse(DAY2, 2, issue(issued)).is_err(), "{issued}");
        }
        assert!(parse(DAY2, 1, issue("202612041730")).is_err());
    }

    #[test]
    fn retains_reprinted_prior_discussion_without_attributing_its_guidance_to_the_update() {
        let updated = DAY2.replace(
            "   CLICK TO GET",
            "   .PREV DISCUSSION...\n   Earlier HRRR guidance disagreed.\n\n   CLICK TO GET",
        );
        let discussion = parse(&updated, 2, issue("202612041730")).unwrap();
        assert!(discussion.text.contains("Earlier HRRR guidance disagreed."));
        assert_eq!(
            discussion.model_guidance,
            ["The Rapid Refresh has a different track."]
        );
    }

    #[test]
    fn multi_day_discussion_can_have_neither_summary_nor_models() {
        let long_range = DAY2
            .replace("Day 2 Convective", "Day 4-8 Convective")
            .replace("...SUMMARY...", "...DISCUSSION...")
            .replace(
                "The Rapid Refresh has a different track.",
                "The track is uncertain.",
            )
            .replace("KWNSPTSDY2_202612041730", "KWNSPTSD48_202612042130");
        let discussion = parse(&long_range, 7, issue("202612041730")).unwrap();
        assert!(discussion.summary.is_none());
        assert!(discussion.model_guidance.is_empty());
        assert!(discussion
            .source_url
            .ends_with("/day48otlk_20261204_2130.html"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    #[ignore = "uses live SPC outlooks"]
    async fn live_discussion_matches_published_contours() {
        let client = reqwest::Client::new();
        for day in [1, 2, 3, 4] {
            let layer =
                crate::spc::fetch_outlook_layer(&client, day, crate::spc::OutlookKind::Categorical)
                    .await
                    .unwrap();
            let discussion = fetch(&client, day, layer.issuance.unwrap().issued)
                .await
                .unwrap();
            assert!(!discussion.text.is_empty());
            assert!(discussion.source_url.contains("/archive/"));
            client
                .get(discussion.source_url)
                .timeout(crate::net::FEED_TIMEOUT)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
    }
}
