//! Offline checks of the installed desk, including ownership changes between two operators.
#![cfg(not(any(target_os = "android", target_arch = "wasm32")))]

use hookecho::director::Director;
use reqwest::{Client, RequestBuilder};
use serde_json::Value;

struct LocalDesk {
    _desk: Director,
    client: Client,
    url: String,
}
impl LocalDesk {
    fn open() -> Self {
        let desk = Director::start(&tokio::runtime::Handle::current(), 0).unwrap();
        Self {
            url: format!("http://127.0.0.1:{}", desk.port),
            client: Client::builder().no_proxy().build().unwrap(),
            _desk: desk,
        }
    }
    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(format!("{}{path}", self.url))
    }
    fn post(&self, path: &str, owner: &str) -> RequestBuilder {
        self.client
            .post(format!("{}{path}", self.url))
            .header("Origin", &self.url)
            .header("X-Director", owner)
    }
    async fn arm(&self) -> String {
        json(self.post("/arm", "desk")).await["owner"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    async fn publish(&self, owner: &str) -> bool {
        let result = json(self.post("/publish", owner).body(vec![255, 216, 255, 217])).await;
        result["connected"].as_bool().unwrap()
    }
}
async fn json(request: RequestBuilder) -> Value {
    let response = request.send().await.unwrap().error_for_status().unwrap();
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}
async fn status(request: RequestBuilder) -> u16 {
    request.send().await.unwrap().status().as_u16()
}

#[tokio::test]
async fn desk_bundles_resources_and_rejects_invalid_requests() {
    let desk = LocalDesk::open();
    for path in [
        "/",
        "/program",
        "/broadcast/main.mjs",
        "/broadcast/desk.mjs",
        "/broadcast/layout.mjs",
        "/broadcast/direct.mjs",
        "/broadcast/model.mjs",
        "/broadcast/radar.mjs",
        "/broadcast/graphics.mjs",
        "/web/volume-preview/render.mjs",
        "/web/vendor/broadcast-tiles.js",
        "/hls.js",
        "/style.css",
        "/icon",
        "/font",
        "/licenses",
    ] {
        assert_eq!(status(desk.get(path)).await, 200, "{path}");
    }
    let page = desk.get("/").send().await.unwrap().text().await.unwrap();
    assert!(page.contains(r#"data-layout="presenter" aria-pressed="true""#));
    assert!(page.contains(r#"data-layout="director" aria-pressed="false""#));
    assert!(page.contains(r#"href="https://app.hookecho.io/""#));
    let sites = json(desk.get("/sites")).await;
    assert!(sites.as_array().unwrap().iter().any(|s| s["id"] == "KFWS"));
    for path in [
        "/scans?site=KFWS&day=invalid",
        "/scans?site=BAD&day=2019-10-21",
        "/data?object=KFWS20191021_021306_V06_MDM&product=REF&tilt=0",
        "/data?object=KFWS20191021_021306_V06&product=VEL&tilt=41",
        "/data?object=KFWS20191021_021306_V06&product=VOLUME&tilt=0&lon=NaN&lat=33",
        "/tile/2/8/0",
        "/warnings?time=unknown",
    ] {
        assert_eq!(status(desk.get(path)).await, 400, "{path}");
    }
    assert_eq!(status(desk.get("/Cargo.toml")).await, 404);
    assert_eq!(
        status(desk.get("/").header("Host", "example.org")).await,
        403
    );
    assert_eq!(
        status(desk.get("/").header("Sec-Fetch-Site", "cross-site")).await,
        403
    );
    assert_eq!(
        status(
            desk.client
                .post(format!("{}/arm", desk.url))
                .header("X-Director", "other")
        )
        .await,
        403
    );
}

#[tokio::test]
async fn radar_can_open_only_the_disarmed_desk_by_top_level_navigation() {
    let desk = LocalDesk::open();
    for site in ["same-site", "cross-site"] {
        let navigate = |path: &str| {
            desk.get(path)
                .header("Sec-Fetch-Site", site)
                .header("Sec-Fetch-Mode", "navigate")
                .header("Sec-Fetch-User", "?1")
        };
        assert_eq!(
            status(navigate("/").header("Sec-Fetch-Dest", "document")).await,
            200
        );
        assert_eq!(
            status(navigate("/").header("Sec-Fetch-Dest", "iframe")).await,
            403
        );
        for path in ["/program", "/frame", "/sites", "/arm"] {
            assert_eq!(
                status(navigate(path).header("Sec-Fetch-Dest", "document")).await,
                403
            );
        }
        assert_eq!(
            status(desk.post("/arm", "other").header("Sec-Fetch-Site", site)).await,
            403
        );
    }
    assert_eq!(status(desk.get("/frame")).await, 204);
}

#[tokio::test]
async fn program_is_local_exclusive_and_forgets_old_acknowledgements() {
    let desk = LocalDesk::open();
    let other = LocalDesk::open();
    assert_eq!(status(desk.get("/frame")).await, 204);
    let owner = desk.arm().await;
    assert_eq!(status(desk.post("/arm", "second")).await, 409);
    assert_eq!(
        status(desk.post("/publish", &owner).body("bad frame")).await,
        400
    );
    assert!(!desk.publish(&owner).await);
    assert_eq!(status(other.get("/frame")).await, 204);
    let frame = desk.get("/frame").send().await.unwrap();
    assert_eq!(frame.headers()["x-revision"], "1");
    assert_eq!(status(desk.get("/frame?id=1")).await, 304);
    assert_eq!(status(desk.post("/seen?id=1", "monitor")).await, 200);
    assert!(desk.publish(&owner).await);
    assert_eq!(status(desk.post("/stop", "second")).await, 409);
    assert_eq!(status(desk.post("/stop", &owner)).await, 200);
    assert_eq!(status(desk.get("/frame")).await, 204);
    let second = desk.arm().await;
    assert!(!desk.publish(&second).await);
    assert_eq!(status(desk.post("/seen?id=2", "monitor")).await, 200);
    assert!(!desk.publish(&second).await);
    assert_eq!(status(desk.post("/stop", &owner)).await, 409);
    tokio::time::sleep(std::time::Duration::from_millis(5100)).await;
    assert_eq!(status(desk.get("/frame")).await, 204);
    assert_eq!(status(desk.post("/publish", &second)).await, 409);
    assert_ne!(desk.arm().await, second);
}

#[tokio::test]
async fn layout_store_rejects_invalid_or_untrusted_changes() {
    let desk = LocalDesk::open();
    let path = "/layouts?mode=presenter";
    let request = || {
        desk.client
            .post(format!("{}{path}", desk.url))
            .header("Sec-Fetch-Site", "same-origin")
            .header("Content-Type", "application/json")
            .header("X-HookEcho-Layout", "1")
    };
    assert_eq!(status(desk.get(path)).await, 403);
    assert_eq!(status(request().header("Origin", "http://example.org")).await, 403);
    let write = || request().header("Origin", &desk.url);
    assert_eq!(status(write().header("X-Director", "operator")).await, 403);
    assert_eq!(status(write().body(vec![0; 32769])).await, 413);
    assert_eq!(
        status(write().body(r#"{"revision":0,"active":null,"presets":[],"camera":"private"}"#)).await,
        400
    );
}
