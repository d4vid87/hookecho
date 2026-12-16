//! The main thread's half of the Web Worker decode bridge.
//!
//! A browser tab runs the UI, the network and the radar decode on one thread, and a Level 2
//! volume is tens of MB of bzip2 — long enough that the map freezes for seconds while it lands.
//! `web/index.html` compiles the wasm module once, hands the same `WebAssembly.Module` to
//! `web/decode-worker.js`, and publishes
//! `globalThis.__decodeVolume(bytes, op) -> Promise<Uint8Array>`.
//! This calls it. The worker instantiates a second, throwaway heap, so the ~150 MB of decode
//! scratch never touches the heap the map is drawing from.
//!
//! Everything here is best-effort: no worker (old browser, `file://`, a trap that poisoned the
//! worker heap) means [`Error::Unavailable`], and the caller decodes inline as it always did. A
//! trap retires that worker instance, but the page builds a fresh one, so "inline" is normally
//! one job and not the rest of the session.

use wasm_bindgen::JsCast;

/// Why the worker could not be used. Never a decode failure — those come back as `Err(other)`.
#[derive(Debug)]
pub enum Error {
    /// No bridge on the page, or the worker died and index.html retired it.
    Unavailable,
    /// The worker ran and rejected: a genuinely bad volume.
    Decode(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unavailable => write!(f, "decode worker unavailable"),
            Error::Decode(e) => write!(f, "decode worker: {e}"),
        }
    }
}

/// Decode `bytes` in the worker, returning the postcard-encoded `Scan`.
pub async fn decode_volume(bytes: &[u8], object: &str) -> Result<Vec<u8>, Error> {
    call_named("decode", bytes, Some(object)).await
}

/// Assemble a framed live chunk window in the worker, returning the postcard-encoded partial
/// `Scan`. Same bridge, same fallback: [`Error::Unavailable`] means "assemble it inline".
pub async fn assemble_chunks(framed: Vec<u8>, object: &str) -> Result<Vec<u8>, Error> {
    call_named("assemble", &framed, Some(object)).await
}

/// Bin a selected cut without pausing map input.
pub async fn bin_display(payload: Vec<u8>, object: &str) -> Result<Vec<u8>, Error> {
    call_named("bin", &payload, Some(object)).await
}

pub async fn build_volume3d(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("volume3d", payload).await
}

/// Decode MRMS and prepare its display grid on the worker heap.
pub async fn decode_mrms(payload: Vec<u8>, object: &str) -> Result<Vec<u8>, Error> {
    call_named("mrms", &payload, Some(object)).await
}

pub async fn sample_mrms_precip_rate(payload: Vec<u8>, object: &str) -> Result<Vec<u8>, Error> {
    call_named("mrms-point", &payload, Some(object)).await
}

pub async fn sample_model_point(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("model-point", payload).await
}

pub async fn decode_model(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("model", payload).await
}

/// Decode an OPERA continental composite on the worker heap.
pub async fn decode_opera(bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("opera", bytes).await
}

pub async fn decode_cwa(bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("cwa", bytes).await
}

pub async fn decode_kma(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("kma", payload).await
}

/// Build a vector basemap tile off the thread handling map input.
pub async fn tessellate_vector(payload: &[u8]) -> Result<Vec<u8>, Error> {
    call_named("vector", payload, None).await
}

/// Decode a GOES band into a bounded display grid on the worker heap.
pub async fn decode_abi(bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("abi", bytes).await
}

/// Compose three decoded GOES bands without pausing map input.
pub async fn compose_abi(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("abi-rgb", payload).await
}

pub async fn project_abi(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    call("abi-project", payload).await
}

/// Prepare a bounded user document without blocking map input.
pub async fn prepare_import(payload: Vec<u8>) -> Result<Vec<u8>, Error> {
    use futures_util::future::{select, Either};
    match select(Box::pin(call("import", payload)), Box::pin(gloo_timers::future::TimeoutFuture::new(60_000))).await {
        Either::Left((result, _)) => result,
        // Dropping the call invokes CancelOnDrop, removing its queued bridge job.
        Either::Right(_) => Err(Error::Decode("import timed out; retry after reloading the app".into())),
    }
}

/// Run one job on the worker. `op` names the export it should call.
async fn call(op: &str, bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    call_named(op, &bytes, None).await
}

async fn call_named(op: &str, bytes: &[u8], object: Option<&str>) -> Result<Vec<u8>, Error> {
    let global = js_sys::global();
    let f = js_sys::Reflect::get(&global, &"__decodeVolume".into())
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        .ok_or(Error::Unavailable)?;

    // A JS-heap copy, deliberately: the worker takes ownership of the buffer (it is transferred),
    // and transferring a view of wasm memory detaches the entire wasm heap out from under the app.
    let arg = js_sys::Uint8Array::from(bytes);
    if let Some(object) = object {
        crate::stats::radar_event("worker_queued", object, serde_json::json!({"op": op, "bytes": bytes.len()}));
    }
    let promise: js_sys::Promise = f
        .call3(&global, &arg, &op.into(), &object.map_or(wasm_bindgen::JsValue::NULL, wasm_bindgen::JsValue::from_str))
        .map_err(|_| Error::Unavailable)?
        .dyn_into()
        .map_err(|_| Error::Unavailable)?;

    struct CancelOnDrop(Option<js_sys::Function>);
    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            if let Some(cancel) = self.0.take() {
                let _ = cancel.call0(&wasm_bindgen::JsValue::UNDEFINED);
            }
        }
    }
    let mut cancel = CancelOnDrop(js_sys::Reflect::get(&promise, &"cancel".into()).ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok()));
    let result = wasm_bindgen_futures::JsFuture::from(promise).await;
    if let Some(object) = object {
        crate::stats::radar_event("worker_received", object, serde_json::json!({"op": op, "ok": result.is_ok()}));
    }
    cancel.0 = None;
    match result {
        // The bridge already wraps the transferred buffer in a Uint8Array.
        // Constructing another typed array from it copies the entire result.
        Ok(v) => v.dyn_into::<js_sys::Uint8Array>()
            .map(|bytes| bytes.to_vec())
            .map_err(|_| Error::Unavailable),
        Err(e) => {
            let msg = e
                .as_string()
                .or_else(|| {
                    js_sys::Reflect::get(&e, &"message".into())
                        .ok()?
                        .as_string()
                })
                .unwrap_or_else(|| "worker rejected".into());
            // The bridge rejects with this exact string once it has terminated a dead worker, so
            // the caller falls back inline instead of reporting a broken volume.
            if msg.contains("worker unavailable") {
                Err(Error::Unavailable)
            } else {
                Err(Error::Decode(msg))
            }
        }
    }
}
