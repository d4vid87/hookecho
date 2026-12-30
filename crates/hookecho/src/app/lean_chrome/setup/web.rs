//! React owns the temporary form. The same native setup transaction validates
//! coverage and commits the station, layout and theme together.
use super::*;
use serde_json::json;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
export function beginSetup(state) { return globalThis.__setup?.open(JSON.parse(state)) ?? false; }
export function takeSetup() { return globalThis.__setup?.take() ?? "fallback"; }
export function setupError(message) { globalThis.__setup?.error(message); }
"#)]
extern "C" {
    #[wasm_bindgen(js_name = beginSetup)]
    fn begin_setup(state: &str) -> bool;
    #[wasm_bindgen(js_name = takeSetup)]
    fn take_setup() -> String;
    #[wasm_bindgen(js_name = setupError)]
    fn setup_error(message: &str);
}

#[wasm_bindgen]
pub async fn setup_search(query: String) -> Result<String, JsValue> {
    let found = wxdata::geocode::search_choices(&reqwest::Client::new(), query.trim()).await?;
    Ok(json!({"hits":found.results, "suggested":found.suggested}).to_string())
}

#[derive(serde::Deserialize)]
struct Selection {
    mobile: bool,
    phone: PhoneLayout,
    theme: Colorway,
    #[serde(default)]
    theme_chosen: bool,
    location: Option<(String, [f64; 2])>,
}

impl HookEchoApp {
    pub(super) fn web_setup(
        &mut self,
        ctx: &egui::Context,
        d: &mut Setup,
        linked: bool,
        handset: bool,
        allow_mobile: bool,
    ) -> bool {
        let active =
            d.browser.get_or_insert_with(|| {
                let sites: Vec<_> = wxdata::sites::all()
                    .filter(|s| wxdata::sites::is_nexrad(s.id))
                    .map(|s| (s.id, s.city, s.longitude, s.latitude))
                    .collect();
                let saved: Vec<_> = self
                    .settings
                    .markers
                    .iter()
                    .map(|m| (&m.name, [m.lon, m.lat]))
                    .collect();
                let themes = super::super::react::theme_catalog();
                begin_setup(&json!({
                "sites": sites, "saved": saved, "themes": themes,
                "current": self.views[self.active].site, "done": self.settings.setup_done,
                "linked": linked, "allowMobile": allow_mobile, "mobile": d.mobile || handset,
                "phone": d.phone_layout, "theme": d.theme,
                "profile": self.settings.radar_layout.active.as_deref().unwrap_or(""),
            }).to_string())
            });
        if !*active {
            return false;
        }
        let value = take_setup();
        match value.as_str() {
            "" => return true,
            "fallback" => {
                d.browser = Some(false);
                return false;
            }
            "cancel" => self.finish_setup(ctx, d, None, false, true),
            _ => {
                let Ok(choice) = serde_json::from_str::<Selection>(&value) else {
                    setup_error("Please select a layout and try again.");
                    return true;
                };
                d.mobile = allow_mobile && choice.mobile;
                d.theme = choice.theme;
                d.theme_chosen = choice.theme_chosen;
                d.phone_layout = choice.phone;
                let keep = choice.location.is_none() && (self.settings.setup_done || linked);
                self.finish_setup(ctx, d, choice.location, keep, false);
                if self.tour.open {
                    setup_error(&d.error);
                }
            }
        }
        ctx.request_repaint();
        true
    }
}
