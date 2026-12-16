//! Forward geocoding via OpenStreetMap Nominatim for places and the US Census for street addresses.
//!
//! `// ponytail: Nominatim's usage policy asks for a real User-Agent (we send ours) and light use
//! (occasional interactive lookups — fine); swap for Mapbox/MapTiler geocoding if volume grows.`

use serde_json::Value;

type SearchResult = (String, String, f64, f64);

/// A spelling suggestion always requires an explicit choice in the location picker.
pub struct SearchChoices {
    pub results: Vec<SearchResult>,
    pub suggested: bool,
}

const NO_ADDRESS: &str = "No address match. Check the street spelling, house number and ZIP code.";

/// Geocode `query` to a short label plus latitude/longitude. `Err` with a human-readable reason
/// when the query is empty, the request fails, or nothing matches.
pub async fn search(client: &reqwest::Client, query: &str) -> Result<(String, f64, f64), String> {
    let result = search_results(client, query).await?.remove(0);
    Ok((result.0, result.2, result.3))
}

/// Return up to five address choices with their full names for disambiguation.
pub async fn search_results(client: &reqwest::Client, query: &str) -> Result<Vec<SearchResult>, String> {
    // Navigation and the classic marker picker don't prompt for spelling changes.
    let choices = search_choices(client, query).await?;
    if choices.suggested { Err(NO_ADDRESS.into()) } else { Ok(choices.results) }
}

/// Prefer exact matches. Only show corrected spellings when there are none.
pub async fn search_choices(client: &reqwest::Client, query: &str) -> Result<SearchChoices, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("Enter an address or place".into());
    }
    // The public Nominatim service asks callers to keep potentially private addresses out of it.
    if is_street_address(q) {
        let street_query = without_unit(PlaceQuery::new(q.trim_start_matches('#').trim_start()).text);
        let census = client.get(crate::net::fetch_url(
            "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress",
        )).query(&[("address", street_query.as_str()), ("benchmark", "Public_AR_Current"), ("format", "json")]);
        let choices = census_results(&request_json(census).await?, &street_query)?;
        if choices.results.is_empty() {
            return Err(NO_ADDRESS.into());
        }
        return Ok(choices);
    }
    if q.starts_with('#') { return Err("Include a street number and street name.".into()); }
    let normalized = q.replace(['’', '‘'], "'");
    let lookup = PlaceQuery::new(&normalized);
    let mut matches = lookup.search(client).await?;
    // Nominatim distinguishes possessive business names from their unpunctuated
    // spellings. Preserve exact matches and make at most one additional request.
    if matches.is_empty() {
        if let Some(alternate) = lookup.possessive_variant() {
            let retry = PlaceQuery { text: &alternate, ..lookup };
            let name = alternate.split(place_separator).next().unwrap_or_default();
            matches = retry.search(client).await?;
            matches.retain(|(_, address, _, _)| {
                address.split(',').next().is_some_and(|title| {
                    title.split_whitespace().any(|word| word.replace('’', "'").eq_ignore_ascii_case(name))
                })
            });
        }
    }
    if matches.is_empty() { Err("No match. Try a business with its city and state, a street address or a ZIP code.".into()) }
    else { Ok(SearchChoices { results: matches, suggested: false }) }
}

fn state_code(name: &str) -> Option<&'static str> {
    let name = name.replace('.', "").split_whitespace().collect::<Vec<_>>().join(" ");
    crate::spoken::US_REGIONS.iter().find_map(|&(code, full)| {
        (name.eq_ignore_ascii_case(code) || name.eq_ignore_ascii_case(full)
            || name.eq_ignore_ascii_case(full.trim_start_matches("the "))).then_some(code)
    })
}

/// Numbered addresses use street-level search and a closer map view.
pub fn is_street_address(query: &str) -> bool {
    house_number(query.trim()).is_some()
}

fn house_number(query: &str) -> Option<&str> {
    // ZIP-only searches have no second word. Ordinal street names such as 5th Ave
    // are not a house number.
    let query = query.trim_start_matches('#').trim_start();
    let (number, rest) = query.split_once(|c: char| c.is_whitespace() || c == ',')?;
    if rest.trim().is_empty() { return None; }
    let digits = number.trim_end_matches(|character: char| character.is_ascii_alphabetic());
    (digits.starts_with(|character: char| character.is_ascii_digit())
        && digits.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
        && number.len() - digits.len() <= 1).then_some(number)
}

// Census locates the street segment, not the apartment. Keep unit identifiers
// out of the request, but keep the route number in e.g. "County Road #2108".
fn without_unit(query: &str) -> String {
    let mut words = Vec::new();
    let mut iter = query.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).peekable();
    while let Some(word) = iter.next() {
        let upper = word.to_ascii_uppercase();
        let unit = upper.trim_end_matches('.');
        let road = words.last().is_some_and(|previous: &&str| matches!(
            previous.trim_end_matches('.').to_ascii_uppercase().as_str(),
            "ROAD" | "RD" | "CR" | "ROUTE" | "RTE" | "HWY" | "HIGHWAY" | "FM" | "US" | "SR" | "SH"
        ));
        if words.len() >= 2 && matches!(unit, "APT" | "APARTMENT" | "UNIT" | "SUITE" | "STE" | "BLDG" | "FLOOR") {
            if iter.peek() == Some(&"#") { iter.next(); }
            iter.next();
        } else if words.len() >= 2 && word.starts_with('#') && !road {
            if word == "#" { iter.next(); }
        } else {
            words.push(word);
        }
    }
    words.join(" ")
}

async fn request_json(request: reqwest::RequestBuilder) -> Result<Value, String> {
    let body = request.timeout(std::time::Duration::from_secs(12))
        .header("User-Agent", crate::alerts::USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| "Location search unavailable. Try again.")?
        .error_for_status()
        .map_err(|_| "Location search unavailable. Try again.")?
        .text()
        .await
        .map_err(|_| "Location search unavailable. Try again.")?;
    serde_json::from_str(&body).map_err(|_| "Invalid location search response".into())
}

fn valid_coordinates(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// Keep leading zeroes. Only the public five-digit area is needed for a ZIP+4 lookup.
fn zip5(input: &str) -> Option<&str> {
    let zip = input.get(..5)?;
    let suffix = &input[5..];
    if !suffix.is_empty() {
        let extra = suffix.strip_prefix('-').unwrap_or(suffix);
        if extra.len() != 4 || !extra.bytes().all(|c| c.is_ascii_digit()) { return None; }
    }
    zip.bytes().all(|c| c.is_ascii_digit()).then_some(zip)
}

fn place_separator(c: char) -> bool {
    c == ',' || c.is_whitespace()
}

struct PlaceQuery<'a> {
    text: &'a str,
    zip: Option<&'a str>,
    state: Option<&'static str>,
    us_only: bool,
}

impl<'a> PlaceQuery<'a> {
    fn new(text: &'a str) -> Self {
        let separator = place_separator;
        // A trailing country must not hide an explicit state ("Paris, TX, USA").
        let us_place = text.rsplit_once(',').and_then(|(place, country)| {
            ["us", "usa", "united states", "united states of america"].iter()
                .any(|name| country.trim().eq_ignore_ascii_case(name)).then_some(place.trim_end())
        }).filter(|place| !place.is_empty());
        let text = us_place.unwrap_or(text);
        let last = text.rsplit(separator).next().unwrap_or_default();
        let zip = zip5(last);
        let (town, text) = if zip.is_some() {
            let start = text.len() - last.len();
            (text[..start].trim_end_matches(separator), &text[..start + 5])
        } else { (text, text) };
        // Match the longest suffix first ("New York", "West Virginia"). A whole
        // state name on its own is a place search, not a town in a shorter state.
        let state = if state_code(town).is_some() { None } else {
            town.rmatch_indices(separator).map(|(i, _)| town[i..].trim_start_matches(separator))
                .take_while(|suffix| suffix.len() <= 40).filter_map(state_code).last()
        };
        let us_only = us_place.is_some() || zip.is_some() || state.is_some();
        Self { text, zip, state, us_only }
    }

    fn params(&self) -> Vec<(&str, &str)> {
        let mut params = vec![("format", "json"), ("limit", "10"), ("addressdetails", "1")];
        if self.us_only { params.push(("countrycodes", "us")); }
        params.push(if self.zip == Some(self.text) { ("postalcode", self.text) } else { ("q", self.text) });
        params
    }

    fn possessive_variant(&self) -> Option<String> {
        let (name, rest) = self.text.split_once(place_separator)?;
        let city_state = rest.strip_suffix(self.zip.unwrap_or_default())?.trim_matches(place_separator);
        // A city followed only by its state (e.g. "Dallas TX") isn't a business query.
        if (self.state.is_none() && self.zip.is_none()) || state_code(city_state).is_some()
            || name.len() < 4 || !name.ends_with(['s', 'S']) || !name.chars().all(char::is_alphabetic)
        {
            return None;
        }
        let mut alternate = self.text.to_owned();
        alternate.insert(name.len() - 1, '\'');
        Some(alternate)
    }

    async fn search(&self, client: &reqwest::Client) -> Result<Vec<SearchResult>, String> {
        // Space interactive requests, including retries, by at least one second.
        use crate::clock::Instant;
        use std::time::Duration;
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        loop {
            let delay = {
                let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                let delay = last.map(|t| Duration::from_secs(1).saturating_sub(t.elapsed())).unwrap_or_default();
                if delay.is_zero() {
                    *last = Some(Instant::now());
                    break;
                }
                delay
            };
            crate::task::sleep(delay.max(Duration::from_millis(1))).await;
        }
        let request = client.get(crate::net::fetch_url("https://nominatim.openstreetmap.org/search"))
            .query(&self.params());
        nominatim_results(&request_json(request).await?, self)
    }
}

fn nominatim_results(body: &Value, query: &PlaceQuery<'_>) -> Result<Vec<SearchResult>, String> {
    let results = body.as_array().ok_or("Invalid location search response")?;
    let mut seen = std::collections::HashSet::new();
    let mut coordinates = std::collections::HashSet::new();
    Ok(results.iter().filter_map(|result| {
        // Nominatim returns lat/lon as strings.
        let lat = result.get("lat")?.as_str()?.parse::<f64>().ok()?;
        let lon = result.get("lon")?.as_str()?.parse::<f64>().ok()?;
        if !valid_coordinates(lat, lon) { return None; }
        let parts = &result["address"];
        let us = parts["country_code"].as_str().is_some_and(|code| code.eq_ignore_ascii_case("us"));
        if query.us_only && !us { return None; }
        let state = parts["state"].as_str().and_then(state_code)
            .or_else(|| state_code(parts["ISO3166-2-lvl4"].as_str()?.strip_prefix("US-")?));
        if query.state.is_some() && state != query.state { return None; }
        if query.zip.is_some() && parts["postcode"].as_str().and_then(zip5) != query.zip { return None; }
        let address = result
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|address| !address.trim().is_empty())
            .unwrap_or(query.text);
        if !seen.insert(address.trim().to_lowercase()) || !coordinates.insert((lat.to_bits(), lon.to_bits())) {
            return None;
        }
        let town = ["city", "town", "village", "hamlet", "municipality"]
            .iter().find_map(|key| parts[*key].as_str().filter(|s| !s.trim().is_empty()));
        if let (true, Some(city), Some(code), Some(name), Some(number), Some(road)) = (
            us, town, state, result["name"].as_str().filter(|s| !s.trim().is_empty()),
            parts["house_number"].as_str(), parts["road"].as_str(),
        ) {
            let label = format!("{name}, {city}, {code}");
            let mut address = format!("{name}, {number} {road}, {city}, {code}");
            if let Some(zip) = parts["postcode"].as_str().and_then(zip5) {
                address.push(' ');
                address.push_str(zip);
            }
            return Some((label, address, lat, lon));
        }
        let label = match (us, town, state, query.zip) {
            (true, Some(city), Some(code), Some(zip)) => format!("{city}, {code} {zip}"),
            (true, Some(city), Some(code), None)
                if address.split(',').next().is_some_and(|name| name.trim().eq_ignore_ascii_case(city)) =>
                format!("{city}, {code}"),
            _ => address.split(',').take(2).map(str::trim).collect::<Vec<_>>().join(", "),
        };
        Some((label, address.to_owned(), lat, lon))
    }).take(5).collect())
}

// Keep word boundaries and every number. In particular, a road number is part
// of its name, so "County Road 21" must not match "County Road 2108".
fn address_words(text: &str) -> Vec<String> {
    let text = text.to_uppercase().replace(['.', '\'', '’', '#'], "");
    let mut words: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | '-')).filter(|s| !s.is_empty()) {
        let word = match word {
            "NORTH" => "N", "SOUTH" => "S", "EAST" => "E", "WEST" => "W",
            "NORTHEAST" => "NE", "NORTHWEST" => "NW", "SOUTHEAST" => "SE", "SOUTHWEST" => "SW",
            "STREET" | "SAINT" => "ST", "AVENUE" | "AV" => "AVE", "ROAD" => "RD",
            "BOULEVARD" => "BLVD", "DRIVE" => "DR", "LANE" => "LN", "COURT" => "CT",
            "CIRCLE" => "CIR", "PARKWAY" => "PKWY", "PLACE" => "PL", "TERRACE" => "TER",
            "TRAIL" => "TRL", "SQUARE" => "SQ", "CENTER" => "CTR", "TURNPIKE" => "TPKE",
            "MOUNT" => "MT", "FORT" => "FT", "HEIGHTS" => "HTS",
            "COUNTY" | "CNTY" => "CO", "HIGHWAY" => "HWY", "ROUTE" => "RTE",
            _ => word,
        };
        let previous = words.last().map(String::as_str).unwrap_or_default();
        let pair = match (previous, word) {
            ("N", "W") => "NW", ("N", "E") => "NE", ("S", "E") => "SE", ("S", "W") => "SW",
            ("CO", "RD" | "RTE") => "CR",
            ("STATE", "HWY" | "RTE" | "RD") | ("ST", "HWY") => "SR",
            ("US", "HWY" | "RTE") => "US",
            ("FM", "RD") => "FM",
            _ => "",
        };
        if !pair.is_empty() {
            words.pop();
            words.push(pair.into());
        } else if let Some(index) = word.find(|c: char| c.is_ascii_digit()) {
            let (prefix, number) = word.split_at(index);
            if matches!(prefix, "CR" | "FM" | "SR" | "SH" | "US" | "HWY") {
                words.push(if prefix == "SH" { "SR" } else { prefix }.into());
                words.push(number.into());
            } else {
                words.push(word.into());
            }
        } else {
            words.push(if word == "SH" { "SR" } else { word }.into());
        }
    }
    words
}

// Compare only a street name returned by Census. Avoid fuzzy matching directions,
// house/route numbers or short tokens. Allow one typo, including swapped letters.
fn spelling_variant(a: &str, b: &str) -> bool {
    let (a, b) = if a.len() >= b.len() { (a.as_bytes(), b.as_bytes()) } else { (b.as_bytes(), a.as_bytes()) };
    if b.len() < 4 || a.len() > b.len() + 1 || !a.iter().chain(b).all(u8::is_ascii_alphabetic) {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() != b.len() {
        return a[i + 1..] == b[i..];
    }
    i < b.len() && (a[i + 1..] == b[i + 1..]
        || (i + 1 < b.len() && a[i] == b[i + 1] && b[i] == a[i + 1] && a[i + 2..] == b[i + 2..]))
}

#[derive(PartialEq, Eq, Debug)]
enum StreetMatch { Exact, Suggestion }

fn street_match(query: &str, address: &str) -> Option<StreetMatch> {
    let number = house_number(query)?;
    let mut fields = address.split(',').map(str::trim);
    let street = fields.next().unwrap_or_default();
    if !house_number(street)?.eq_ignore_ascii_case(number) { return None; }
    let city = address_words(fields.next().unwrap_or_default());
    let region = fields.next().unwrap_or_default();
    let mut parts = region.split_whitespace();
    let state = parts.next().unwrap_or_default();
    let zip = fields.next().or_else(|| parts.next()).and_then(zip5);
    let street = address_words(&street[number.len()..]);
    let query = address_words(&query[number.len()..]);
    if street.is_empty() { return None; }
    let (entered, mut tail) = query.split_at_checked(street.len())?;
    // The provider supplies a complete address. The caller may omit any of
    // city, state, or ZIP, but a supplied value must agree with this candidate.
    let requested_zip = tail.last().and_then(|word| zip5(word));
    if let Some(last) = requested_zip {
        if zip != Some(last) { return None; }
        tail = &tail[..tail.len() - 1];
    }
    let matches_state = |words: &[String]| {
        words.is_empty() || crate::spoken::US_REGIONS.iter().any(|&(code, full)| {
            code.eq_ignore_ascii_case(state) && ((words.len() == 1 && words[0] == code)
                || words == address_words(full.trim_start_matches("the ")))
        })
    };
    let city_state = tail.strip_prefix(city.as_slice());
    if !matches_state(tail) && !city_state.is_some_and(matches_state) { return None; }
    if entered == street { return Some(StreetMatch::Exact); }
    // A close spelling needs a matching ZIP or both city and state.
    if requested_zip.is_none() && (city.is_empty() || !city_state.is_some_and(|s| !s.is_empty() && matches_state(s))) {
        return None;
    }
    let mut differences = entered.iter().zip(&street).filter(|(a, b)| a != b);
    let (a, b) = differences.next()?;
    (differences.next().is_none() && spelling_variant(a, b)).then_some(StreetMatch::Suggestion)
}

fn census_results(body: &Value, query: &str) -> Result<SearchChoices, String> {
    let matches = body.pointer("/result/addressMatches").and_then(Value::as_array)
        .ok_or("Invalid address search response")?;
    let mut exact = Vec::new();
    let mut suggestions = Vec::new();
    for (kind, entry) in matches.iter().filter_map(|result| {
        let address = result.get("matchedAddress")?.as_str()?;
        let kind = street_match(query, address)?;
        let lat = result.pointer("/coordinates/y")?.as_f64()?;
        let lon = result.pointer("/coordinates/x")?.as_f64()?;
        if !valid_coordinates(lat, lon) { return None; }
        // Census estimates coordinates along a street segment.
        let street = address.split(',').next()?.trim();
        Some((kind, (format!("{street} · Approximate"), format!("{address} (approximate)"), lat, lon)))
    }) {
        let list = match kind {
            StreetMatch::Exact => &mut exact,
            StreetMatch::Suggestion => &mut suggestions,
        };
        if list.len() < 5 && !list.contains(&entry) { list.push(entry); }
    }
    let suggested = exact.is_empty() && !suggestions.is_empty();
    Ok(SearchChoices { results: if suggested { suggestions } else { exact }, suggested })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches_street(query: &str, address: &str) -> bool {
        street_match(query, address) == Some(StreetMatch::Exact)
    }

    #[test]
    fn close_spelling_requires_the_same_house_direction_route_and_locality() {
        let address = "175 E BROOK ST, TULSA, OK, 74103";
        for q in ["175 E Brooke Street Tulsa OK", "175 East Brok St 74103",
            "175 E BrookE St Tulsa 74103",
            "175 E Brrok St Tulsa OK", "175 E Borok St Tulsa Oklahoma"] {
            assert_eq!(street_match(q, address), Some(StreetMatch::Suggestion), "{q}");
        }
        for q in ["175 E Brooke St", "175 E Brooke St Tulsa", "175 E Brooke St OK",
            "176 E Brooke St Tulsa OK", "175 W Brooke St Tulsa OK", "175 E Brooke Dr Tulsa OK",
            "175 E Brooke St Tulsa TX", "175 E Brooke St Tulsa OK 74104", "175 E Brooke St Tula OK",
            "175 E Broad St Tulsa OK", "175 E Brooke St Tulsa OK 74103 extra"] {
            assert_eq!(street_match(q, address), None, "{q}");
        }
        assert_eq!(street_match("175 CR 6008 74103", "175 CO RD 6009, TULSA, OK, 74103"), None);
    }

    #[test]
    fn census_prefers_exact_results_and_never_relabels_a_suggestion_as_the_requested_street() {
        let response = |streets: &[&str]| serde_json::json!({"result":{"addressMatches":
            streets.iter().map(|name| serde_json::json!({
                "matchedAddress":format!("175 E {name} ST, TULSA, OK, 74103"),
                "coordinates":{"x":-95.9,"y":36.1}
            })).collect::<Vec<_>>()
        }});
        let query = "175 E Brooke Street Tulsa OK 74103";
        let choices = census_results(&response(&["BROOK", "BROOK"]), query).unwrap();
        assert!(choices.suggested);
        assert_eq!(choices.results.len(), 1);
        assert_eq!(choices.results[0].0, "175 E BROOK ST · Approximate");
        let choices = census_results(&response(&["BROOK", "BROOKE"]), query).unwrap();
        assert!(!choices.suggested);
        assert_eq!(choices.results.len(), 1);
        assert_eq!(choices.results[0].0, "175 E BROOKE ST · Approximate");
    }

    #[test]
    fn possessive_retry_needs_a_name_and_location_and_preserves_location_filters() {
        for (q, expected) in [
            ("milos norman ok", "milo's norman ok"),
            ("Nicks, Fort Worth, Texas", "Nick's, Fort Worth, Texas"),
            ("TRADERS 73069-1234", "TRADER'S 73069"),
            ("Daves Corner, Tulsa OK 74103", "Dave's Corner, Tulsa OK 74103"),
        ] {
            assert_eq!(PlaceQuery::new(q).possessive_variant().as_deref(), Some(expected));
        }
        for q in ["Milo's Norman OK", "Dallas TX", "Dallas, TX 75201", "Charleston, West Virginia",
                  "Paris, IL, USA", "Las Vegas NV", "Queens", "73069", "US 75 TX", "School, Norman OK"] {
            assert_eq!(PlaceQuery::new(q).possessive_variant(), None, "{q}");
        }
    }

    #[test]
    fn a_business_match_keeps_the_store_name_and_local_address() {
        let body = serde_json::json!([{
            "lat":"35.2156", "lon":"-97.4492", "name":"Milo's",
            "display_name":"Milo's, 302, Example Road, Campus Corner, Norman, Cleveland County, Oklahoma, 73069, United States",
            "address":{"shop":"Milo's", "house_number":"302", "road":"Example Road",
                       "hamlet":"Campus Corner", "town":"Norman", "state":"Oklahoma", "postcode":"73069", "country_code":"us"}
        }]);
        for q in ["Milo's Norman OK", "Milo's 73069"] {
            let hits = nominatim_results(&body, &PlaceQuery::new(q)).unwrap();
            assert_eq!(hits, [("Milo's, Norman, OK".into(),
                "Milo's, 302 Example Road, Norman, OK 73069".into(), 35.2156, -97.4492)]);
        }
        for q in ["Milo's Norman SC", "Milo's 73071"] {
            assert!(nominatim_results(&body, &PlaceQuery::new(q)).unwrap().is_empty());
        }
    }

    #[test]
    fn parses_nominatim_response() {
        // Shape of a real Nominatim `format=json` array (trimmed).
        let body = r#"[{"lat":"35.2225","lon":"-97.4394","display_name":"Norman, Cleveland County, Oklahoma, United States"}]"#;
        let body = serde_json::from_str(body).unwrap();
        let hits = nominatim_results(&body, &PlaceQuery::new("Norman")).unwrap();
        let (label, _, lat, lon) = &hits[0];
        assert!((lat - 35.2225).abs() < 1e-6);
        assert!((lon + 97.4394).abs() < 1e-6);
        assert_eq!(label, "Norman, Cleveland County");
    }

    #[test]
    fn zip_lookups_are_us_only_and_never_send_the_plus_four() {
        for input in ["02108", "02108-1234", "021081234"] {
            let lookup = PlaceQuery::new(input);
            assert_eq!(lookup.params(), [
                ("format", "json"), ("limit", "10"), ("addressdetails", "1"),
                ("countrycodes", "us"), ("postalcode", "02108"),
            ]);
        }
        for other in ["1234", "123456", "12345-678", "12345-ABCD", "H2X 1Y4", "Québec"] {
            assert_eq!(zip5(other), None);
        }
        let lookup = PlaceQuery::new("Greenville, tx 75402-1234");
        assert_eq!((lookup.text, lookup.state, lookup.zip), ("Greenville, tx 75402", Some("TX"), Some("75402")));
    }

    #[test]
    fn zip_results_require_a_matching_postcode_and_country() {
        let body = serde_json::json!([
            {"lat":"35","lon":"-95","address":{"postcode":"75401","country_code":"us"}},
            {"lat":"48","lon":"2","address":{"postcode":"75402","country_code":"fr"}},
            {"lat":"33.0983920","lon":"-96.1001324","display_name":"75402, Greenville, Hunt County, Texas, United States",
             "address":{"postcode":"75402","town":"Greenville","state":"Texas","country_code":"us"}}
        ]);
        let hits = nominatim_results(&body, &PlaceQuery::new("75402-1234")).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "Greenville, TX 75402");
    }

    #[test]
    fn city_queries_respect_the_state_and_keep_distinct_results() {
        let correct = serde_json::json!({
            "lat":"38.35","lon":"-81.63","display_name":"Charleston, Kanawha County, West Virginia, United States",
            "address":{"city":"Charleston","ISO3166-2-lvl4":"US-WV","country_code":"us"}
        });
        let body = serde_json::json!([
            {"lat":"32.78","lon":"-79.93","display_name":"Charleston, South Carolina, United States",
             "address":{"city":"Charleston","state":"South Carolina","country_code":"us"}},
            {"lat":"43","lon":"-71","address":{"state":"West Virginia","country_code":"ca"}},
            correct, correct
        ]);
        for q in ["Charleston, West Virginia", "Charleston wv", "Charleston,WV", "Charleston, WV, USA"] {
            let lookup = PlaceQuery::new(q);
            assert!(lookup.params().contains(&("countrycodes", "us")));
            let hits = nominatim_results(&body, &lookup).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].0, "Charleston, WV");
        }
        let foreign = PlaceQuery::new("Montréal, QC");
        assert!(!foreign.params().iter().any(|(k, _)| *k == "countrycodes"));
        let body = serde_json::json!([{"lat":"45.5","lon":"-73.6","display_name":"Montréal, Québec, Canada",
            "address":{"city":"Montréal","state":"Québec","country_code":"ca"}}]);
        assert_eq!(nominatim_results(&body, &foreign).unwrap()[0].0, "Montréal, Québec");
    }

    #[test]
    fn only_numbered_addresses_use_the_census_search() {
        assert_eq!(house_number("917 County Road 2108 Greenville TX"), Some("917"));
        assert_eq!(house_number("123A Main Street"), Some("123A"));
        assert!(is_street_address(" #123A Main Street "));
        assert!(is_street_address("12-34 Main Street"));
        assert_eq!(house_number("75402"), None);
        assert!(!is_street_address("75402-1234"));
        assert!(!is_street_address("754021234"));
        assert_eq!(house_number("5th Ave"), None);
        assert_eq!(house_number("Greenville TX"), None);
    }

    #[test]
    fn census_match_is_approximate_and_requires_the_requested_house_number() {
        let census = serde_json::json!({"result":{"addressMatches":[
            {"matchedAddress":"917 CO RD 2108, GREENVILLE, TX, 75402",
             "coordinates":{"x":-96.16569367272,"y":33.135323593284}}
        ]}});
        let results = census_results(&census, "917 County Road 2108 Greenville TX").unwrap().results;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], ("917 CO RD 2108 · Approximate".into(),
            "917 CO RD 2108, GREENVILLE, TX, 75402 (approximate)".into(), 33.135323593284, -96.16569367272));
        assert!(census_results(&census, "919 County Road 2108 Greenville TX").unwrap().results.is_empty());
    }

    #[test]
    fn street_match_keeps_route_number_and_supplied_locality() {
        let address = "917 CO RD 2108, GREENVILLE, TX, 75402";
        for query in [
            "917 County Road 2108 Greenville Texas", "917 CR-2108, Greenville, TX 75402",
            "917 CR2108 75402", "917 County Rd #2108", "917 CR 2108 TX",
        ] {
            assert!(matches_street(query, address), "{query}");
        }
        for query in [
            "917 County Road 21 Greenville TX", "917 CR 2109 Greenville TX", "917 US 2108 Greenville TX",
            "917 CR 2108 Paris TX", "917 CR 2108 Greenville TN", "917 CR 2108 Greenville TX 75401",
        ] {
            assert!(!matches_street(query, address), "{query}");
        }
    }

    #[test]
    fn census_ignores_unit_and_zip_extension_but_checks_street_and_direction() {
        let address = "123A NW 5TH ST, FORT WORTH, TX, 76102";
        for query in [
            "123a N.W. 5th Street, Apt. 4B, Ft. Worth, Texas 76102-4400",
            "123A Northwest 5th St #30 Fort Worth TX 76102",
            "123A North West 5th St Suite # 3 Fort Worth TX",
        ] {
            let street = without_unit(PlaceQuery::new(query).text);
            assert!(matches_street(&street, address), "{street}");
        }
        for query in [
            "123 NW 5th St", "123A SW 5th St", "123A NW 6th St", "123A NW 5th Ave",
            "123A NW 5th St Fort Smith TX",
        ] {
            assert!(!matches_street(query, address), "{query}");
        }
        assert!(matches_street("24 US-75 N, Dallas TX", "24 US HWY 75 N, DALLAS, TX, 75201"));
        assert!(matches_street("14 Main St Raleigh North Carolina", "14 MAIN ST, RALEIGH, NC, 27601"));
        assert!(matches_street("500 E. Broadway, St. Louis MO", "500 EAST BROADWAY, SAINT LOUIS, MO, 63102"));
    }

    // Live network check (Nominatim is public; be gentle).
    #[tokio::test]
    #[ignore = "network"]
    async fn geocodes_business_without_apostrophe() {
        let choices = search_choices(&reqwest::Client::new(), "macys new york ny").await.unwrap();
        let (name, address, lat, lon) = &choices.results[0];
        assert!(!choices.suggested);
        assert!(name.contains("Macy") && address.contains("NY"));
        assert!((lat - 40.75).abs() < 0.5 && (lon + 74.0).abs() < 0.5);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn geocodes_a_real_place() {
        let client = reqwest::Client::new();
        let (label, lat, lon) = search(&client, "Norman, OK").await.unwrap();
        eprintln!("{label} @ {lat},{lon}");
        assert!((lat - 35.2).abs() < 0.5 && (lon + 97.4).abs() < 0.5);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn geocodes_a_public_street_address() {
        let client = reqwest::Client::new();
        let (label, lat, lon) = search(&client, "917 County Road 2108 Greenville TX").await.unwrap();
        assert!(label.contains("Approximate"));
        assert!((lat - 33.1353).abs() < 0.005 && (lon + 96.1657).abs() < 0.005);
    }
}
