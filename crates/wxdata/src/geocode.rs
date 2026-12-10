//! Forward geocoding via OpenStreetMap Nominatim for places and the US Census for street addresses.
//!
//! `// ponytail: Nominatim's usage policy asks for a real User-Agent (we send ours) and light use
//! (occasional interactive lookups — fine); swap for Mapbox/MapTiler geocoding if volume grows.`

use serde_json::Value;

type SearchResult = (String, String, f64, f64);

/// Geocode `query` to a short label plus latitude/longitude. `Err` with a human-readable reason
/// when the query is empty, the request fails, or nothing matches.
pub async fn search(client: &reqwest::Client, query: &str) -> Result<(String, f64, f64), String> {
    let result = search_results(client, query).await?.remove(0);
    Ok((result.0, result.2, result.3))
}

/// Return up to five address choices with their full names for disambiguation.
pub async fn search_results(client: &reqwest::Client, query: &str) -> Result<Vec<SearchResult>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("Enter an address or place".into());
    }
    // The public Nominatim service asks callers to keep potentially private addresses out of it.
    if let Some(number) = house_number(q) {
        let census = client.get(crate::net::fetch_url(
            "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress",
        )).query(&[("address", q), ("benchmark", "Public_AR_Current"), ("format", "json")]);
        let matches = census_results(&request_json(census).await?, number)?;
        if matches.is_empty() {
            return Err("No address match. Include the street number, city and state or ZIP code.".into());
        }
        return Ok(matches);
    }
    let nominatim = client.get(crate::net::fetch_url("https://nominatim.openstreetmap.org/search"))
        .query(&[("q", q), ("format", "json"), ("limit", "5")]);
    let matches = nominatim_results(&request_json(nominatim).await?, q)?;
    if matches.is_empty() { Err(format!("No match for \"{q}\"")) } else { Ok(matches) }
}

fn house_number(query: &str) -> Option<&str> {
    // ZIP-only searches have no second word. Ordinal street names such as 5th Ave
    // are not a house number.
    let (first, _) = query.split_once(char::is_whitespace)?;
    let number = first.trim_end_matches(',');
    let digits = number.trim_end_matches(|character: char| character.is_ascii_alphabetic());
    (digits.starts_with(|character: char| character.is_ascii_digit())
        && digits.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
        && number.len() - digits.len() <= 1).then_some(number)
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

fn nominatim_results(body: &Value, query: &str) -> Result<Vec<SearchResult>, String> {
    let results = body.as_array().ok_or("Invalid location search response")?;
    Ok(results.iter().filter_map(|result| {
        // Nominatim returns lat/lon as strings.
        let lat = result.get("lat")?.as_str()?.parse::<f64>().ok()?;
        let lon = result.get("lon")?.as_str()?.parse::<f64>().ok()?;
        if !valid_coordinates(lat, lon) { return None; }
        let address = result
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|address| !address.trim().is_empty())
            .unwrap_or(query);
        let label = address.split(',').take(2).map(str::trim).collect::<Vec<_>>().join(", ");
        Some((label, address.to_owned(), lat, lon))
    }).take(5).collect())
}

fn census_results(body: &Value, number: &str) -> Result<Vec<SearchResult>, String> {
    let matches = body.pointer("/result/addressMatches").and_then(Value::as_array)
        .ok_or("Invalid address search response")?;
    Ok(matches.iter().filter_map(|result| {
        let address = result.get("matchedAddress")?.as_str()?;
        if !address.split_whitespace().next()?.eq_ignore_ascii_case(number) { return None; }
        let lat = result.pointer("/coordinates/y")?.as_f64()?;
        let lon = result.pointer("/coordinates/x")?.as_f64()?;
        if !valid_coordinates(lat, lon) { return None; }
        // Census estimates coordinates along a street segment.
        let street = address.split(',').next()?.trim();
        Some((format!("{street} · Approximate"), format!("{address} (approximate)"), lat, lon))
    }).take(5).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nominatim_response() {
        // Shape of a real Nominatim `format=json` array (trimmed).
        let body = r#"[{"lat":"35.2225","lon":"-97.4394","display_name":"Norman, Cleveland County, Oklahoma, United States"}]"#;
        let body = serde_json::from_str(body).unwrap();
        let hits = nominatim_results(&body, "Norman").unwrap();
        let (label, _, lat, lon) = &hits[0];
        assert!((lat - 35.2225).abs() < 1e-6);
        assert!((lon + 97.4394).abs() < 1e-6);
        assert_eq!(label, "Norman, Cleveland County");
    }

    #[test]
    fn only_numbered_addresses_use_the_census_search() {
        assert_eq!(house_number("917 County Road 2108 Greenville TX"), Some("917"));
        assert_eq!(house_number("123A Main Street"), Some("123A"));
        assert_eq!(house_number("75402"), None);
        assert_eq!(house_number("5th Ave"), None);
        assert_eq!(house_number("Greenville TX"), None);
    }

    #[test]
    fn census_match_is_approximate_and_requires_the_requested_house_number() {
        let census = serde_json::json!({"result":{"addressMatches":[
            {"matchedAddress":"917 CO RD 2108, GREENVILLE, TX, 75402",
             "coordinates":{"x":-96.16569367272,"y":33.135323593284}}
        ]}});
        let results = census_results(&census, "917").unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], ("917 CO RD 2108 · Approximate".into(),
            "917 CO RD 2108, GREENVILLE, TX, 75402 (approximate)".into(), 33.135323593284, -96.16569367272));
        assert!(census_results(&census, "919").unwrap().is_empty());
    }

    // Live network check (Nominatim is public; be gentle).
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
