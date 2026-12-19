//! Retained Home Assistant discovery messages.

use super::POLL;

/// The Home Assistant discovery configs, as `(topic, payload)` pairs.
///
/// Published retained so Home Assistant finds the device whenever it restarts, and republished on
/// every reconnect — which is idempotent, since a retained config is overwritten rather than
/// appended.
pub(super) fn discovery(prefix: &str) -> Vec<(String, String)> {
    discovery_for_identity(prefix, crate::paths::application_id(), crate::paths::application_name())
}

fn discovery_for_identity(prefix: &str, app_id: &str, app_name: &str) -> Vec<(String, String)> {
    let device = serde_json::json!({
        "identifiers": [app_id],
        "name": app_name,
        "manufacturer": "HookEcho",
        "model": "radar",
    });
    vec![
        (
            format!("homeassistant/sensor/{app_id}_status/config"),
            serde_json::json!({
                "name": format!("{app_name} status"),
                "unique_id": format!("{app_id}_status"),
                "state_topic": format!("{prefix}/status"),
                "availability_topic": format!("{prefix}/availability"),
                "expire_after": POLL.as_secs() * 2,
                "value_template": "{{ value_json | length }}",
                "json_attributes_topic": format!("{prefix}/nearest"),
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/sensor/{app_id}_nearest/config"),
            serde_json::json!({
                "name": format!("{app_name} nearest cell"),
                "unique_id": format!("{app_id}_nearest"),
                "state_topic": format!("{prefix}/nearest"),
                "availability_topic": format!("{prefix}/availability"),
                "expire_after": POLL.as_secs() * 2,
                // A cell that is not there is `null`, which has no distance — the sensor goes
                // unavailable rather than reporting a made-up zero.
                "value_template": "{{ value_json.distance_km | default('unavailable') }}",
                "unit_of_measurement": "km",
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/sensor/{app_id}_alerts/config"),
            serde_json::json!({
                "name": format!("{app_name} last alert"),
                "unique_id": format!("{app_id}_alerts"),
                "state_topic": format!("{prefix}/alerts"),
                "value_template": "{{ value_json.title }}",
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/switch/{app_id}_mute/config"),
            serde_json::json!({
                "name": format!("{app_name} mute"),
                "unique_id": format!("{app_id}_mute"),
                "command_topic": format!("{prefix}/cmd/mute"),
                "payload_on": "on",
                "payload_off": "off",
                "optimistic": true,
                "device": device,
            })
            .to_string(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_discovery_identity_is_distinct_without_rewriting_user_prefixes() {
        let ordinary = discovery_for_identity("my/selected/topic", "hookecho", "HookEcho");
        let standalone = discovery_for_identity("my/selected/topic", "hookecho-radar-workspace", "HookEcho Radar Workspace");
        for (index, ((normal_topic, normal), (workspace_topic, workspace))) in ordinary.iter().zip(&standalone).enumerate() {
            let kind = ["status", "nearest", "alerts", "mute"][index];
            let component = if kind == "mute" { "switch" } else { "sensor" };
            assert_eq!(normal_topic, &format!("homeassistant/{component}/hookecho_{kind}/config"));
            assert_ne!(normal_topic, workspace_topic);
            let normal: serde_json::Value = serde_json::from_str(normal).unwrap();
            let workspace: serde_json::Value = serde_json::from_str(workspace).unwrap();
            assert_eq!(normal["unique_id"], format!("hookecho_{kind}"));
            assert_eq!(workspace["unique_id"], format!("hookecho-radar-workspace_{kind}"));
            assert_eq!(normal["device"]["identifiers"][0], "hookecho");
            assert_eq!(workspace["device"]["identifiers"][0], "hookecho-radar-workspace");
            assert_eq!(workspace["device"]["name"], "HookEcho Radar Workspace");
            for key in ["state_topic", "command_topic", "json_attributes_topic"] {
                assert_eq!(normal.get(key), workspace.get(key));
                if let Some(topic) = workspace.get(key).and_then(|v| v.as_str()) {
                    assert!(topic.starts_with("my/selected/topic/"));
                }
            }
        }
    }

    #[test]
    fn discovery_configs_are_distinct_and_point_at_our_prefix() {
        let configs = discovery("home/weather");
        assert_eq!(configs.len(), 4);
        let mut ids: Vec<String> = Vec::new();
        for (topic, payload) in &configs {
            assert!(topic.starts_with("homeassistant/"), "{topic}");
            let v: serde_json::Value = serde_json::from_str(payload).expect("config is JSON");
            let id = v["unique_id"].as_str().expect("unique_id").to_string();
            assert!(!ids.contains(&id), "duplicate unique_id {id}");
            ids.push(id);
            let points_at_us = v["state_topic"]
                .as_str()
                .or_else(|| v["command_topic"].as_str())
                .expect("a topic");
            assert!(points_at_us.starts_with("home/weather/"), "{points_at_us}");
            assert_eq!(v["device"]["identifiers"][0], "hookecho");
        }
        // The switch commands the topic the subscribe loop actually listens on.
        let (_, mute) = configs.last().unwrap();
        assert!(mute.contains("home/weather/cmd/mute"));
    }
}
