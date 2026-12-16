//! Nearest native grid cell on the Lambert CONUS model grids. Project one location
//! rather than inverse-projecting several million cells per pressure level.
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};

fn index(axis: &[f64], target: f64) -> Result<usize> {
    ensure!(axis.len() >= 2, "missing model grid axis");
    let i = ((target - axis[0]) / (axis[1] - axis[0])).round();
    ensure!(i >= 0. && i < axis.len() as f64, "outside model domain");
    Ok(i as usize)
}

fn decode(bytes: &[u8], point: [f64; 2], run: i64, end: i64) -> Result<f64> {
    use gribberish::{message::read_message, message_metadata::MessageMetadata};
    let msg = read_message(bytes, 0).ok_or_else(|| anyhow::anyhow!("missing GRIB message"))?;
    let m = MessageMetadata::try_from(&msg).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    ensure!(
        m.reference_date.timestamp() == run
            && m.forecast_end_date.unwrap_or(m.forecast_date).timestamp() == end,
        "model time mismatch"
    );
    ensure!(
        m.projector.proj_name() == "lcc"
            && (-150.0..=-45.0).contains(&point[0])
            && (10.0..=65.0).contains(&point[1]),
        "outside CONUS grid"
    );
    let (xs, ys) = m.xy();
    // gribberish project_xy wraps forward projection and returns (northing, easting).
    let (y, x) = m.projector.project_xy(point[0], point[1]);
    let idx = index(&ys, y)? * xs.len() + index(&xs, x)?;
    let data = msg.data().map_err(|e| anyhow::anyhow!("{e:?}"))?;
    ensure!(data.len() == xs.len() * ys.len(), "model dimensions differ");
    ensure!(data[idx].is_finite(), "missing grid value");
    Ok(data[idx])
}

#[cfg(target_arch = "wasm32")]
pub fn worker(payload: Vec<u8>) -> Result<Vec<u8>> {
    let (bytes, point, run, end): (&[u8], [f64; 2], i64, i64) = postcard::from_bytes(&payload)?;
    Ok(decode(bytes, point, run, end)?.to_le_bytes().to_vec())
}

pub(crate) async fn sample(
    http: &reqwest::Client,
    url: &str,
    range: (u64, Option<u64>),
    point: [f64; 2],
    run: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<f64> {
    let bytes = crate::object_cache::fetch_range(http, url, range.0, range.1)
        .await?
        .bytes;
    let (run, end) = (run.timestamp(), end.timestamp());
    #[cfg(target_arch = "wasm32")]
    {
        let payload = postcard::to_allocvec(&(bytes.as_slice(), point, run, end))?;
        match crate::wasm_worker::sample_model_point(payload).await {
            Ok(v) => return Ok(f64::from_le_bytes(v.as_slice().try_into()?)),
            Err(crate::wasm_worker::Error::Unavailable) => (),
            Err(e) => anyhow::bail!("{e}"),
        }
    }
    crate::task::blocking(move || {
        crate::task::guarded(|| decode(&bytes, point, run, end))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("GRIB point decode failed")))
    })
    .await?
}

#[cfg(test)]
mod tests {
    #[test]
    fn respects_grid_edges_and_reversed_axes() {
        assert_eq!(super::index(&[5., 3., 1.], 2.9).unwrap(), 1);
        assert!(super::index(&[0., 2.], 3.1).is_err());
        assert!(super::index(&[1., 2.], f64::NAN).is_err());
    }
}
