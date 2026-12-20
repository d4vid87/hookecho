//! Live browser volume. Use the app's shared S3 catalog and object transfers.
//! Decode and grid in the existing worker, keeping the map thread responsive.
use wasm_bindgen::prelude::*;
use wxdata::level2;

#[wasm_bindgen(inline_js = r#"
export function volumeAvailable(){return typeof globalThis.__openStormVolume === 'function'}
export function openSection(site,lon,lat){globalThis.__openStormVolume(site,lon,lat,true)}
export function openVolume(site,lon,lat){globalThis.__openStormVolume(site,lon,lat)}
"#)]
extern "C" {
    #[wasm_bindgen(js_name=volumeAvailable)]
    pub fn available() -> bool;
    #[wasm_bindgen(js_name=openSection)]
    pub fn section(site: &str, lon: f64, lat: f64);
    #[wasm_bindgen(js_name=openVolume)]
    pub fn open(site: &str, lon: f64, lat: f64);
}

#[wasm_bindgen]
pub async fn latest_storm_volume(
    station: String,
    lon: f64,
    lat: f64,
    previous: String,
) -> Result<js_sys::Uint8Array, JsValue> {
    if station.len() != 4
        || !station.bytes().all(|b| b.is_ascii_alphanumeric())
        || !wxdata::sites::is_nexrad(&station)
        || wxdata::sites::site_by_id(&station).is_none()
    {
        return Err("Select a NEXRAD radar site".into());
    }
    let id = level2::latest_identifier(&station)
        .await
        .map_err(|_| "Level II listing unavailable")?;
    if id.name() == previous {
        return Ok(js_sys::Uint8Array::new_with_length(0));
    }
    if id.site() != Some(&station[..]) || !id.name().is_ascii() || id.name().len() > 64 {
        return Err("Unexpected Level II identifier".into());
    }
    let name = id.name().to_string();
    let mut bytes = level2::volume_bytes(id)
        .await
        .map_err(|_| "Level II download unavailable")?;
    // A small suffix avoids moving the compressed file twice before transfer.
    bytes.extend(lon.to_le_bytes());
    bytes.extend(lat.to_le_bytes());
    bytes.extend(name.as_bytes());
    bytes.push(name.len() as u8);
    Ok(js_sys::Uint8Array::from(bytes.as_slice()))
}

#[wasm_bindgen]
pub fn measured_volume(mut packet: Vec<u8>) -> Result<Vec<u8>, JsValue> {
    let len = packet.pop().ok_or("Empty volume")? as usize;
    let offset = packet
        .len()
        .checked_sub(len + 16)
        .ok_or("Truncated volume")?;
    let name = std::str::from_utf8(&packet[offset + 16..])
        .map_err(|_| "Invalid name")?
        .to_owned();
    let id = level2::Identifier::new(name);
    let site = id.site().ok_or("Missing site")?;
    let start = id
        .date_time()
        .ok_or("Missing scan time")?
        .timestamp_millis();
    let lon = f64::from_le_bytes(packet[offset..offset + 8].try_into().unwrap());
    let lat = f64::from_le_bytes(packet[offset + 8..offset + 16].try_into().unwrap());
    packet.truncate(offset);
    let scan = level2::decode_volume(packet).map_err(|_| "Unable to decode this scan")?;
    let (mut meta, records) =
        wxdata::volume3d::native::snapshot::completed(&scan, site, start, lon, lat)
            .map_err(|e| e.to_string())?;
    meta["object"] = serde_json::json!(id.name());
    let header = serde_json::to_vec(&meta).map_err(|_| "Invalid volume metadata")?;
    let mut out = Vec::with_capacity(4 + header.len() + records.len());
    out.extend((header.len() as u32).to_le_bytes());
    out.extend(header);
    out.extend(records);
    Ok(out)
}
