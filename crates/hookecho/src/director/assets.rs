//! Only these files are reachable. The installed executable needs no working directory.
use super::{reply, Reply};

macro_rules! asset {
    ($path:literal) => {
        include_bytes!(concat!("../../../../", $path)).as_slice()
    };
}

pub(super) fn get(path: &str, radar_origin: Option<&str>) -> Option<Reply> {
    // Embedded browsers can drop cross-origin popup redirects. Link directly
    // to the loopback address constructed by serve.rs, never a request parameter.
    if let ("/", Some(origin)) = (path, radar_origin) {
        let page = include_str!("../../../../scripts/broadcast/index.html")
            .replacen("https://app.hookecho.io/", origin, 1);
        return Some(reply(200, "text/html; charset=utf-8", page));
    }
    let (kind, bytes) = match path {
        "/" => (
            "text/html; charset=utf-8",
            asset!("scripts/broadcast/index.html"),
        ),
        "/program" => (
            "text/html; charset=utf-8",
            asset!("scripts/broadcast/program.html"),
        ),
        "/style.css" => ("text/css", asset!("scripts/broadcast/style.css")),
        "/font" => (
            "font/woff2",
            asset!("site/public/fonts/InterVariable-subset.woff2"),
        ),
        "/icon" => ("image/png", asset!("web/icon-192.png")),
        "/licenses" => (
            "text/plain; charset=utf-8",
            concat!(
                include_str!("../../../../scripts/broadcast/vendor/desk.LICENSE"),
                "\n",
                include_str!("../../../../web/vendor/broadcast-tiles.LICENSE"),
                "\n",
                include_str!("../../../../web/vendor/hls-1.7.3.LICENSE"),
                "\n",
                include_str!("../../../../site/public/fonts/Inter-LICENSE.txt")
            )
            .as_bytes(),
        ),
        _ => (
            "text/javascript; charset=utf-8",
            match path {
                "/hls.js" => asset!("web/vendor/hls-1.7.3.min.js"),
                "/web/vendor/broadcast-tiles.js" => asset!("web/vendor/broadcast-tiles.js"),
                "/broadcast/direct.mjs" => asset!("scripts/broadcast/direct.mjs"),
                "/broadcast/layout.mjs" => asset!("scripts/broadcast/layout.mjs"),
                "/broadcast/desk.mjs" => asset!("scripts/broadcast/vendor/desk.mjs"),
                "/broadcast/main.mjs" => asset!("scripts/broadcast/main.mjs"),
                "/broadcast/radar.mjs" => asset!("scripts/broadcast/radar.mjs"),
                "/broadcast/model.mjs" => asset!("scripts/broadcast/model.mjs"),
                "/broadcast/graphics.mjs" => asset!("scripts/broadcast/graphics.mjs"),
                "/web/volume-preview/render.mjs" => asset!("scripts/web/volume-preview/render.mjs"),
                "/web/volume-preview/data.mjs" => asset!("scripts/web/volume-preview/data.mjs"),
                "/web/volume-preview/ground.mjs" => asset!("scripts/web/volume-preview/ground.mjs"),
                "/web/volume-preview/geography.mjs" => {
                    asset!("scripts/web/volume-preview/geography.mjs")
                }
                "/web/volume-preview/field.mjs" => asset!("scripts/web/volume-preview/field.mjs"),
                "/web/volume-preview/gpu.mjs" => asset!("scripts/web/volume-preview/gpu.mjs"),
                "/web/volume-preview/surface.mjs" => {
                    asset!("scripts/web/volume-preview/surface.mjs")
                }
                _ => return None,
            },
        ),
    };
    Some(reply(200, kind, bytes))
}
