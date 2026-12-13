//! ODIM_H5 polar volumes — the format every European weather service speaks.
//!
//! ODIM_H5 is OPERA's exchange format: an HDF5 file with one group per elevation (`dataset1`,
//! `dataset2`, …), one group per moment inside it (`data1`, `data2`, …), and all the metadata in
//! `what`/`where`/`how` group attributes. Gates are stored packed, `value = gain × raw + offset`,
//! with two reserved raw levels: `undetect` for "looked, saw nothing" and `nodata` for "didn't
//! look". Decoding it lands on the same [`Scan`] the NEXRAD path produces, so rendering, palettes,
//! SRV and thresholds treat a European radar exactly like a WSR-88D.
//!
//! [`crate::dwd`] and [`crate::opera`] fetch public single-sweep files and complete volumes.
//!
//! # Azimuth registration
//!
//! Rays retain their measured centers. Closely spaced samples share the small gaps between
//! acquisition windows. Files without usable bearings use uniformly spaced rays in file order.
//! `a1gate` describes acquisition order.

use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use hdf5lite::Value;
use nexrad_model::data::{
    MomentData, PulseWidth, Radial, RadialStatus, Scan, Sweep, VolumeCoveragePattern,
};
use nexrad_model::meta::Site;
use std::collections::HashMap;

/// Attributes of one HDF5 group, the shape ODIM metadata always arrives in.
type Attrs = HashMap<String, Value>;

fn num(a: &Attrs, key: &str) -> Option<f64> {
    a.get(key).and_then(Value::as_f64)
}

fn text<'a>(a: &'a Attrs, key: &str) -> Option<&'a str> {
    a.get(key).and_then(Value::as_str)
}

/// Parse ODIM's split date and time attributes (`20130429`, `043000`) into one instant.
fn timestamp(a: &Attrs, date_key: &str, time_key: &str) -> Option<DateTime<Utc>> {
    let d = NaiveDate::parse_from_str(text(a, date_key)?, "%Y%m%d").ok()?;
    let t = NaiveTime::parse_from_str(text(a, time_key)?, "%H%M%S").ok()?;
    Utc.from_utc_datetime(&d.and_time(t)).into()
}

/// Which [`Radial`] slot an ODIM `quantity` belongs in.
///
/// Unlisted quantities (`SQI`, `SNR`, the quality layers, dual-PRF diagnostics) are dropped: the
/// model has nowhere to put them and carrying them as a wrong moment would be worse than nothing.
fn moment_slot(quantity: &str) -> Option<usize> {
    Some(match quantity {
        "DBZH" | "DBZ" | "TH" | "DBZV" | "TV" => 0,
        "VRAD" | "VRADH" | "VRADV" | "VRADDH" => 1,
        "WRAD" | "WRADH" => 2,
        // The `U` forms are the same quantity before clutter filtering, which is how DWD
        // publishes its dual-pol products.
        "ZDR" | "UZDR" => 3,
        "PHIDP" | "UPHIDP" => 4,
        "RHOHV" | "URHOHV" => 5,
        _ => return None,
    })
}

/// One moment of one sweep, already packed into the byte layout [`MomentData`] wants.
struct Moment {
    priority: u8,
    /// `nrays × nbins` gates, big-endian when `word_bits` is 16.
    raw: Vec<u8>,
    scale: f32,
    offset: f32,
    word_bits: u8,
}

/// The `enddate`/`endtime` of the first sweep group, as `YYYYMMDDhhmmss00` — the stamp a DWD
/// filename carries.
///
/// It reads the header only, which is what makes it worth a second open of bytes already decoded:
/// a moment with no `-LATEST-` symlink is otherwise reachable only by downloading a megabyte of
/// directory index to learn one name.
pub fn end_stamp(bytes: Vec<u8>) -> Option<String> {
    stamp_of(&hdf5lite::File::open(bytes).ok()?)
}

/// The sweep end stamp from an already-open file, so a caller that is decoding anyway does not
/// open and parse the same ~190 KB a second time to read two attributes.
fn stamp_of(f: &hdf5lite::File) -> Option<String> {
    let what = f.attributes("dataset1/what").ok()?;
    let (d, t) = (text(&what, "enddate")?, text(&what, "endtime")?);
    // Anything else would name a file that cannot exist; better no velocity than a wild URL.
    (d.len() == 8 && t.len() == 6 && d.bytes().chain(t.bytes()).all(|c| c.is_ascii_digit()))
        .then(|| format!("{d}{t}00"))
}

/// Decode an ODIM_H5 polar volume into a [`Scan`], with the volume's nominal start time.
///
/// Sweeps come out in file order, which ODIM requires to be ascending elevation.
pub fn decode(bytes: Vec<u8>) -> anyhow::Result<(DateTime<Utc>, Scan)> {
    let (time, scan, _) = decode_with_stamp(bytes)?;
    Ok((time, scan))
}

/// The volume's nominal start time, without decoding a single ray.
///
/// The DWD probe only wants to know *which* volume a file belongs to; reading the root `what`
/// group answers that for the cost of an open, where a full decode allocates a `Vec` per ray per
/// moment for a scan it is about to throw away.
pub fn start_time(bytes: Vec<u8>) -> anyhow::Result<DateTime<Utc>> {
    let f = hdf5lite::File::open(bytes).map_err(|e| anyhow::anyhow!("odim: {e}"))?;
    let root_what = f.attributes("what").map_err(|e| anyhow::anyhow!("{e}"))?;
    timestamp(&root_what, "date", "time")
        .ok_or_else(|| anyhow::anyhow!("odim: no usable /what/date and /what/time"))
}

/// [`decode`], plus the sweep end stamp the DWD feed names its dual-pol files by.
pub fn decode_with_stamp(bytes: Vec<u8>) -> anyhow::Result<(DateTime<Utc>, Scan, Option<String>)> {
    let f = hdf5lite::File::open(bytes).map_err(|e| anyhow::anyhow!("odim: {e}"))?;
    let stamp = stamp_of(&f);

    let root_what = f.attributes("what").map_err(|e| anyhow::anyhow!("{e}"))?;
    let object = text(&root_what, "object").unwrap_or_default();
    if object != "PVOL" && object != "SCAN" && object != "AZIM" {
        anyhow::bail!("odim: {object:?} is not a polar volume");
    }
    let time = timestamp(&root_what, "date", "time")
        .ok_or_else(|| anyhow::anyhow!("odim: no usable /what/date and /what/time"))?;
    let root_where = f.attributes("where").map_err(|e| anyhow::anyhow!("{e}"))?;
    let minor_version = text(&f.attributes("").unwrap_or_default(), "Conventions")
        .and_then(|version| version.strip_prefix("ODIM_H5/V2_"))
        .and_then(|minor| minor.parse::<u8>().ok())
        .or_else(|| {
            text(&root_what, "version")
                .and_then(|version| version.strip_prefix("H5rad 2."))
                .and_then(|minor| minor.split('.').next()?.parse().ok())
        });
    // ODIM 2.4 switched rstart from kilometers to meters.
    let rstart_multiplier = if minor_version.is_some_and(|minor| minor >= 4) {
        1.0
    } else {
        1000.0
    };

    // Sweep groups are `dataset<n>`, and `dataset10` must not sort before `dataset2`.
    let mut groups: Vec<(u32, String)> = f
        .names()
        .iter()
        .filter_map(|n| Some((n.strip_prefix("dataset")?.parse().ok()?, n.to_string())))
        .collect();
    groups.sort_unstable();

    let mut sweeps = Vec::new();
    for (i, (_, group)) in groups.iter().enumerate() {
        match sweep(&f, group, i as u8 + 1, rstart_multiplier) {
            Ok(Some(s)) => sweeps.push(s),
            Ok(None) => {}
            // One unreadable elevation shouldn't cost the whole volume.
            Err(e) => log::warn!("odim: skipping {group}: {e}"),
        }
    }
    if sweeps.is_empty() {
        anyhow::bail!("odim: no decodable sweeps");
    }

    let site = Site::new(
        site_identifier(text(&root_what, "source").unwrap_or_default()),
        num(&root_where, "lat").unwrap_or(0.0) as f32,
        num(&root_where, "lon").unwrap_or(0.0) as f32,
        num(&root_where, "height").unwrap_or(0.0) as i16,
        // ODIM's `height` is already the antenna height above sea level; there is no separate
        // tower figure to report.
        0,
    );
    // ODIM carries no VCP: the scan strategy is a free-text `how/task`. Pattern 0 says so rather
    // than borrowing a NEXRAD number that would imply elevations this radar never scanned.
    let vcp = VolumeCoveragePattern::new(
        0,
        1,
        0.5,
        PulseWidth::Short,
        false,
        0,
        false,
        0,
        false,
        false,
        0,
        false,
        false,
        Vec::new(),
    );
    Ok((time, Scan::with_site(site, vcp, sweeps), stamp))
}

/// The four-letter id from an ODIM `source` string, which is comma-separated `KEY:value` pairs.
///
/// The model's identifier is four bytes, so the five-character `NOD` code (`bewid`) is truncated
/// to `BEWI`. That is lossy but stable and legible; the full source string stays in the file.
fn site_identifier(source: &str) -> [u8; 4] {
    let pick = |key: &str| {
        source
            .split(',')
            .find_map(|p| p.strip_prefix(key))
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let id = pick("NOD:").or_else(|| pick("RAD:")).unwrap_or("????");
    let mut out = [b'?'; 4];
    for (o, c) in out.iter_mut().zip(id.bytes()) {
        *o = c.to_ascii_uppercase();
    }
    out
}

/// Build one sweep from a `dataset<n>` group, or `None` when it holds no moment we can use.
fn sweep(f: &hdf5lite::File, group: &str, elevation_number: u8, rstart_multiplier: f64) -> anyhow::Result<Option<Sweep>> {
    let attrs = |p: String| f.attributes(&p).map_err(|e| anyhow::anyhow!("{e}"));
    let w = attrs(format!("{group}/where"))?;
    let (nrays, nbins) = (
        num(&w, "nrays").unwrap_or(0.0) as usize,
        num(&w, "nbins").unwrap_or(0.0) as usize,
    );
    let elevation = num(&w, "elangle").unwrap_or(0.0) as f32;
    let rscale = num(&w, "rscale").unwrap_or(0.0);
    let rstart_m = num(&w, "rstart").unwrap_or(0.0) * rstart_multiplier;
    if nrays == 0 || nrays > u16::MAX as usize || nbins == 0 || nbins > u16::MAX as usize || rscale <= 0.0 {
        anyhow::bail!("{group}: nrays={nrays} nbins={nbins} rscale={rscale}");
    }
    // Gate ranges in the model are to the gate's centre; ODIM's are to its near edge.
    let first_gate = (rstart_m + rscale / 2.0) as u16;
    let gate_interval = rscale as u16;

    let what = attrs(format!("{group}/what")).unwrap_or_default();
    let start_ms = timestamp(&what, "startdate", "starttime").map(|time| time.timestamp_millis());
    let end_ms = timestamp(&what, "enddate", "endtime").map(|time| time.timestamp_millis());

    let mut moments: [Option<Moment>; 6] = Default::default();
    for child in f.children(group).map_err(|e| anyhow::anyhow!("{e}"))? {
        if !child.starts_with("data") || child.starts_with("dataset") {
            continue;
        }
        if let Err(e) = read_moment(f, &format!("{group}/{child}"), nrays * nbins, &mut moments) {
            log::warn!("odim: skipping {group}/{child}: {e}");
        }
    }
    if moments.iter().all(Option::is_none) {
        return Ok(None);
    }

    // NI is the instrument's Nyquist interval in m/s, never inferred from observed gates.
    let how = f.attributes_with_arrays(&format!("{group}/how"), &[
        ("startazA", nrays), ("stopazA", nrays), ("startT", nrays), ("startazT", nrays),
    ]).unwrap_or_default();
    let root_how = f.attributes_with_arrays("how", &[("startT", nrays), ("startazT", nrays)])
        .unwrap_or_default();
    let nyquist = num(&how, "NI")
        .or_else(|| num(&root_how, "NI"))
        .filter(|v| v.is_finite() && *v > 0.0).map(|v| v as f32);
    let ray_times: Vec<_> = [&how, &root_how].into_iter()
        .flat_map(|attrs| ["startT", "startazT"].into_iter().filter_map(|key| {
            match attrs.get(key) {
                Some(Value::Numbers(times)) => Some(times),
                _ => None,
            }
        }))
        .collect();
    let spacing = 360.0 / nrays as f32;
    let mut azimuths = match (how.get("startazA"), how.get("stopazA")) {
        (Some(Value::Numbers(starts)), Some(Value::Numbers(stops))) =>
            starts.iter().zip(stops).map(|(&start, &stop)| ray_azimuth(start, stop)).collect::<Option<Vec<_>>>(),
        _ => None,
    };
    if let Some(angles) = &mut azimuths {
        space_adjacent_rays(angles);
    }
    let radials = (0..nrays)
        .map(|i| {
            let mut slots: [Option<MomentData>; 6] = Default::default();
            for (slot, moment) in moments.iter().enumerate() {
                let Some(m) = moment else { continue };
                let stride = nbins * (m.word_bits as usize / 8);
                let Some(gates) = m.raw.get(i * stride..(i + 1) * stride) else {
                    continue;
                };
                slots[slot] = Some(MomentData::from_fixed_point(
                    nbins as u16,
                    first_gate,
                    gate_interval,
                    m.word_bits,
                    m.scale,
                    m.offset,
                    gates.to_vec(),
                ));
            }
            let [refl, vel, sw, zdr, phi, rho] = slots;
            let (azimuth, width) = azimuths.as_ref().map_or(((i as f32 + 0.5) * spacing, spacing), |angles| angles[i]);
            let collected_at = ray_times.iter().map(|times| times[i])
                .filter(|time| time.is_finite() && *time > 0.0)
                .map(|time| (time * 1_000.0).round() as i64)
                .find(|&at| {
                    // Dataset timestamps have whole-second precision.
                    DateTime::from_timestamp_millis(at).is_some()
                        && start_ms.is_none_or(|start| at >= start - 1_000)
                        && end_ms.is_none_or(|end| at <= end + 1_000)
                })
                .or(start_ms)
                .unwrap_or_default();
            Radial::new(
                collected_at,
                i as u16,
                azimuth,
                width,
                RadialStatus::ScanStart,
                elevation_number,
                elevation,
                refl,
                vel,
                sw,
                zdr,
                phi,
                rho,
                None,
            ).with_nyquist_velocity_mps(nyquist)
        })
        .collect();
    Ok(Some(Sweep::new(elevation_number, radials)))
}

fn ray_azimuth(start: f64, stop: f64) -> Option<(f32, f32)> {
    if ![start, stop].iter().all(|v| (0.0..=360.0).contains(v)) { return None; }
    let span = (stop - start + 180.0).rem_euclid(360.0) - 180.0;
    if span == 0.0 || span.abs() >= 180.0 { return None; }
    Some((((start + span / 2.0) as f32).rem_euclid(360.0), span.abs() as f32))
}

/// ODIM start/stop bearings can describe just the time spent sampling. For example,
/// Lithuanian scans alternate narrow and wide windows in a complete 360-ray rotation.
/// Share the space between adjacent windows without moving a ray or inventing gates.
fn space_adjacent_rays(angles: &mut [(f32, f32)]) {
    let n = angles.len();
    if n < 3 { return; }
    let separation = |a: f32, b: f32| {
        let distance = (a - b).abs();
        distance.min(360.0 - distance)
    };
    // Median center spacing works in either rotation direction and ignores missing sectors.
    let mut scratch: Vec<_> = (0..n)
        .map(|i| separation(angles[i].0, angles[(i + 1) % n].0))
        .collect();
    let limit = 1.5 * *scratch.select_nth_unstable_by(n / 2, f32::total_cmp).1;
    scratch.fill(0.0);
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, wa) = angles[i];
        let (b, wb) = angles[j];
        let distance = separation(a, b);
        let gap = distance - (wa + wb) * 0.5;
        if gap <= 0.0 || distance > limit { continue; }
        // A radial has one symmetric width. Split the gap equally unless one window
        // already reaches the midpoint, in which case expand only the narrower one.
        let grow_a = if wa >= distance { 0.0 } else if wb >= distance { 2.0 * gap } else { gap };
        scratch[i] = scratch[i].max(grow_a);
        scratch[j] = scratch[j].max(2.0 * gap - grow_a);
    }
    for ((_, width), extra) in angles.iter_mut().zip(scratch) {
        *width += extra;
    }
}

/// Read one `data<n>` group into packed gate bytes plus the scale and offset that invert
/// ODIM's packing.
fn read_moment(f: &hdf5lite::File, path: &str, gates: usize, moments: &mut [Option<Moment>; 6]) -> anyhow::Result<()> {
    let what = f
        .attributes(&format!("{path}/what"))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let quantity = text(&what, "quantity").unwrap_or_default();
    let Some(slot) = moment_slot(quantity) else {
        return Ok(());
    };
    // Prefer filtered horizontal reflectivity to other polarizations and unfiltered total power.
    let priority = match quantity {
        "DBZH" => 4,
        "DBZ" => 3,
        "DBZV" => 2,
        "TH" => 1,
        _ => 0,
    };
    if moments[slot].as_ref().is_some_and(|selected| selected.priority > priority) {
        return Ok(());
    }

    let data = format!("{path}/data");
    let ds = f.dataset(&data).map_err(|e| anyhow::anyhow!("{e}"))?;
    let floating = matches!(ds.dtype, hdf5lite::Datatype::Float { .. });
    let word_bits = match ds.dtype.size_of() {
        1 => 8u8,
        2 => 16,
        4 | 8 if floating => 16,
        n => anyhow::bail!("{path}: {n}-byte gates"),
    };
    let signed = matches!(ds.dtype, hdf5lite::Datatype::Int { signed: true, .. });
    let values = f.read_f64(&data).map_err(|e| anyhow::anyhow!("{e}"))?;
    if values.len() < gates {
        anyhow::bail!("{path}: {} gates, expected {gates}", values.len());
    }

    if floating {
        // Spain publishes already-calibrated floating-point gates. The model stores at most 16
        // bits per gate, so retain 0.01-unit resolution over a ±327-unit span. Codes 0/1 remain
        // reserved for missing/folded data; these files declare their own nodata/undetect values.
        let gain = num(&what, "gain").unwrap_or(1.0);
        let physical_offset = num(&what, "offset").unwrap_or(0.0);
        let undetect = num(&what, "undetect");
        let nodata = num(&what, "nodata");
        let mut raw = Vec::with_capacity(gates * 2);
        for &v in &values[..gates] {
            let code = if !v.is_finite() || Some(v) == undetect || Some(v) == nodata {
                0u16
            } else {
                ((v.mul_add(gain, physical_offset) * 100.0 + 32768.0).round())
                    .clamp(2.0, u16::MAX as f64) as u16
            };
            raw.extend_from_slice(&code.to_be_bytes());
        }
        moments[slot] = Some(Moment { priority, raw, scale: 100.0, offset: 32768.0, word_bits: 16 });
        return Ok(());
    }

    // The model decodes a gate as `(raw − offset) / scale`; ODIM packs it as `gain × raw + off`.
    // Equating the two gives `scale = 1/gain` and `offset = −off/gain`.
    let gain = num(&what, "gain").unwrap_or(1.0);
    if gain == 0.0 {
        anyhow::bail!("{path}: zero gain");
    }
    // MomentData reserves codes 0 and 1 and interprets every other code as unsigned. Swedish
    // ODIM uses signed int16 gates with -32768/-32767 as nodata/undetect: biasing by 32768 maps
    // those sentinels to 0/1 and keeps valid negative velocities on the correct side of zero.
    let bias = if signed { 1i32 << (word_bits - 1) } else { 0 };
    let (scale, offset) = (1.0 / gain, bias as f64 - num(&what, "offset").unwrap_or(0.0) / gain);

    // Raw 0 means below threshold to the model, which is exactly ODIM's `undetect`. `nodata` has
    // no separate representation, so it collapses onto the same level.
    //
    // ponytail: this also claims raw 1 as "range folded" for every moment, so a genuine gate at
    // level 1 reads as folded. At the usual DBZH packing that level is −31.5 dBZ, below anything
    // that renders. Give ODIM its own gate status if a quantity ever needs level 1 back.
    let undetect = num(&what, "undetect");
    let nodata = num(&what, "nodata");
    let mut raw = Vec::with_capacity(gates * word_bits as usize / 8);
    for &v in &values[..gates] {
        let v = if Some(v) == undetect || Some(v) == nodata || v.is_nan() {
            0
        } else {
            (v as i32 + bias) as u32
        };
        if word_bits == 8 {
            raw.push(v as u8);
        } else {
            raw.extend_from_slice(&(v as u16).to_be_bytes());
        }
    }
    moments[slot] = Some(Moment {
        priority,
        raw,
        scale: scale as f32,
        offset: offset as f32,
        word_bits,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexrad_model::data::{DataMoment, MomentValue};

    #[test]
    fn specific_phase_is_never_mislabeled_as_differential_phase() {
        assert_eq!(moment_slot("PHIDP"), Some(4));
        assert_eq!(moment_slot("UPHIDP"), Some(4));
        assert_eq!(moment_slot("KDP"), None);
        assert_eq!(moment_slot("UKDP"), None);
    }

    /// The same Belgian volume hdf5lite's goldens are built from — five sweeps of DBZH.
    fn fixture() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../hdf5lite/tests/data/bewid.h5"
        );
        std::fs::read(p).expect("bewid.h5 fixture")
    }

    #[test]
    fn a_real_volume_decodes_to_a_scan() {
        let (time, scan) = decode(fixture()).expect("decode");
        assert_eq!(time.to_rfc3339(), "2013-04-29T04:30:00+00:00");
        assert_eq!(scan.site().unwrap().identifier_string(), "BEWI");
        assert!((scan.site().unwrap().latitude() - 49.9143).abs() < 1e-4);

        // Five elevations, ascending, exactly as the file lists them.
        let elevations: Vec<f32> = scan
            .sweeps()
            .iter()
            .map(|s| s.radials()[0].elevation_angle_degrees())
            .collect();
        assert_eq!(elevations, vec![0.3, 0.9, 1.8, 3.3, 6.0]);

        let sweep = &scan.sweeps()[0];
        assert_eq!(sweep.radials().len(), 360);
        let r = &sweep.radials()[0];
        assert_eq!(r.azimuth_angle_degrees(), 0.5);
        assert_eq!(r.azimuth_spacing_degrees(), 1.0);
        assert_eq!(r.collection_timestamp(), 1_367_209_800_000);
        assert!(r.velocity().is_none(), "the file carries DBZH only");
    }

    /// gain 0.5 / offset −32 must come back out as dBZ, and the reserved levels as gate status.
    #[test]
    fn gain_and_offset_invert_to_the_original_dbz() {
        let (_, scan) = decode(fixture()).expect("decode");
        let refl = scan.sweeps()[0].radials()[0]
            .reflectivity()
            .expect("reflectivity");
        assert_eq!(refl.gate_count(), 960);
        assert_eq!(refl.gate_interval_km(), 0.25);
        assert_eq!(refl.first_gate_range_km(), 0.125);

        // Raw gates 0,0,0,0,0,0,42,40 from the file: undetect, then 0.5×42−32 and 0.5×40−32.
        let v = refl.values();
        assert_eq!(v[0], MomentValue::BelowThreshold);
        assert_eq!(v[6], MomentValue::Value(-11.0));
        assert_eq!(v[7], MomentValue::Value(-12.0));

        // No gate may decode above the 95 dBZ the packing tops out at, which is what a scale or
        // offset applied the wrong way round would produce.
        for sweep in scan.sweeps() {
            for radial in sweep.radials() {
                for value in radial.reflectivity().unwrap().iter() {
                    if let MomentValue::Value(dbz) = value {
                        assert!((-32.0..=96.0).contains(&dbz), "{dbz} dBZ out of range");
                    }
                }
            }
        }
    }

    #[test]
    fn signed_swedish_velocity_retains_its_sign() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../hdf5lite/tests/data/seang.h5");
        let (_, scan) = decode(std::fs::read(p).expect("seang.h5 fixture")).expect("decode");
        let sweep = &scan.sweeps()[0];
        // DBZH marks this gate undetected; the unfiltered TH reports 42.59 dBZ.
        assert_eq!(sweep.radials()[0].reflectivity().unwrap().values()[1], MomentValue::BelowThreshold);
        assert!((sweep.radials()[0].nyquist_velocity_mps().unwrap() - 24.069).abs() < 0.001);
        let negative = sweep.radials()[2].velocity().unwrap().values()[1];
        let positive = sweep.radials()[1].velocity().unwrap().values()[1];
        assert!(matches!(negative, MomentValue::Value(v) if (v + 0.24069).abs() < 0.001), "{negative:?}");
        assert!(matches!(positive, MomentValue::Value(v) if (v - 0.48138).abs() < 0.001), "{positive:?}");
        assert_eq!(sweep.radials()[0].velocity().unwrap().values()[0], MomentValue::BelowThreshold);
        let binned = crate::level2::bin_scan(&scan, crate::level2::Moment::Velocity, 0).unwrap();
        assert!(binned.data.iter().filter(|&&v| v >= 2).count() > 1_000);
    }

    #[test]
    fn dwd_sweep_preserves_instrument_nyquist() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dwd-boo-tilt00.h5");
        let (_, scan) = decode(std::fs::read(path).unwrap()).unwrap();
        assert!(scan.sweeps()[0].radials().iter().all(|radial|
            radial.nyquist_velocity_mps().is_some_and(|value| (value - 31.9683).abs() < 0.001)));
    }

    #[test]
    fn dwd_cut_uses_per_ray_collection_times() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dwd-boo-tilt00.h5");
        let (_, scan) = decode(std::fs::read(path).unwrap()).unwrap();
        let cut = crate::level2::cut_chronology(&scan)[0];
        assert_eq!(cut.started_at_ms, 1_787_627_135_453);
        assert_eq!(cut.ended_at_ms, 1_787_627_157_894);
    }

    #[test]
    fn swedish_scan_uses_current_odim_collection_times() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../hdf5lite/tests/data/seang.h5");
        let (_, scan) = decode(std::fs::read(p).unwrap()).unwrap();
        let radial = &scan.sweeps()[0].radials()[0];
        assert_eq!(radial.collection_timestamp(), 1_792_049_427_021);
    }

    #[test]
    fn odim_24_range_start_is_in_meters() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/esahr.h5");
        let (_, scan) = decode(std::fs::read(p).unwrap()).unwrap();
        let sweep = crate::level2::bin_scan(&scan, crate::level2::Moment::Reflectivity, 0).unwrap();
        assert!((sweep.first_gate_km - 0.450).abs() < 1e-6, "{}", sweep.first_gate_km);
    }

    #[test]
    fn floating_spanish_gates_keep_physical_values_and_missing_code() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/esahr.h5");
        let (_, scan) = decode(std::fs::read(p).expect("esahr.h5 fixture")).expect("decode");
        assert_eq!(scan.sweeps().len(), 2);
        let radial = &scan.sweeps()[0].radials()[0];
        assert!((radial.azimuth_angle_degrees() - 0.997011).abs() < 0.0001);
        assert!((radial.azimuth_spacing_degrees() - 1.01624).abs() < 0.0001);
        let reflectivity = radial.reflectivity().expect("DBZH").values();
        let velocity = radial.velocity().expect("VRADH").values();
        assert_eq!(reflectivity[0], MomentValue::BelowThreshold);
        assert_eq!(reflectivity[3], MomentValue::Value(-24.0));
        assert!(matches!(velocity[3], MomentValue::Value(v) if (v - 2.20).abs() < 0.02), "{:?}", velocity[3]);
        assert!(matches!(velocity[4], MomentValue::Value(v) if (v - 5.03).abs() < 0.02), "{:?}", velocity[4]);
        let single_ray = Sweep::new(1, vec![radial.clone()]);
        let binned = crate::level2::bin_sweep(&single_ray, crate::level2::Moment::Reflectivity, 0.0, 0.0).unwrap();
        let rows: Vec<_> = binned.data.chunks(binned.gate_count).enumerate()
            .filter_map(|(i, gates)| (gates[3] >= 2).then_some(i)).collect();
        assert_eq!(rows, [1, 2], "beam edges 0.489° and 1.505° span the half-degree rows centered at 0.75° and 1.25°");
    }

    #[test]
    fn measured_beams_wrap_north_in_either_direction() {
        assert_eq!(ray_azimuth(359.5, 0.5), Some((0.0, 1.0)));
        assert_eq!(ray_azimuth(0.5, 359.5), Some((0.0, 1.0)));
        assert_eq!(ray_azimuth(f64::NAN, 0.5), None);
        assert_eq!(ray_azimuth(0.5, 0.5), None);
    }

    fn covered_rows(angles: &[(f32, f32)]) -> [bool; 720] {
        let mut rows = [false; 720];
        for &(center, width) in angles {
            for row in nexrad_level3::azimuth_rows(center - width * 0.5, width) {
                rows[row] = true;
            }
        }
        rows
    }

    #[test]
    fn alternating_sample_windows_cover_a_full_rotation_in_either_direction() {
        // Rounded from one LTLAU low tilt. Each second window starts late enough
        // to leave one of its half-degree rows blank when taken literally.
        for reverse in [false, true] {
            let mut angles: Vec<_> = (0..360).map(|i| {
                let start = i as f64 + if i % 2 == 0 { -0.40 } else { -0.13 };
                let stop = i as f64 + 0.52;
                ray_azimuth(start.rem_euclid(360.0), stop).unwrap()
            }).collect();
            if reverse { angles.reverse(); }
            let before = angles.clone();
            assert_eq!(covered_rows(&angles).iter().filter(|&&v| !v).count(), 180);
            space_adjacent_rays(&mut angles);
            assert!(covered_rows(&angles).iter().all(|&v| v));
            for (&(center, width), (original, window)) in angles.iter().zip(before) {
                assert_eq!(center, original);
                assert!(width >= window);
            }
        }
    }

    #[test]
    fn missing_sectors_stay_empty_including_across_north() {
        for n in [360, 720] {
            let spacing = 360.0 / n as f32;
            let mut angles: Vec<_> = (0..n)
                .map(|i| ((i as f32 + 0.5) * spacing, spacing * 0.4))
                .filter(|&(center, _)| (8.0..353.0).contains(&center) && !(40.0..41.0).contains(&center))
                .collect();
            space_adjacent_rays(&mut angles);
            for (row, covered) in covered_rows(&angles).into_iter().enumerate() {
                assert_eq!(covered, (16..706).contains(&row) && !(80..82).contains(&row));
            }
        }
    }

    #[test]
    fn junk_is_rejected_rather_than_guessed_at() {
        assert!(decode(Vec::new()).is_err());
        assert!(decode(vec![0u8; 4096]).is_err());
        let mut truncated = fixture();
        truncated.truncate(2048);
        assert!(decode(truncated).is_err());
    }
}
