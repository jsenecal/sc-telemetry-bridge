//! Home Assistant MQTT discovery, generated from the SDK field catalog.
//!
//! One retained config per entity under `<prefix>/<component>/sc_bridge/<id>/config`:
//!
//! - catalog fields: `binary_sensor` for on/off values, `sensor` with `device_class: enum` and the
//!   proto's states for enums, `sensor` with the catalog unit and precision for numbers;
//! - alert topics: enum sensors (`normal`, `warning`, `danger`, `critical`);
//! - game state, menu, mode, and the bridge status itself.
//!
//! Every entity except the bridge status is available only while `<base>/bridge/status` is
//! `online`, so Home Assistant shows "unavailable" instead of stale values when the game or the
//! bridge is down. A `none` payload shows as "unknown".
//!
//! Only sensors are published, never buttons or switches: game actions must come from a
//! deliberate player input, and a Home Assistant entity that can trigger them would let an
//! automation do so (Star Citizen Developer Terms, PLAN.md section 6).

use sc_field_catalog::{FIELDS, FieldDef, Kind, Shape};
use serde_json::{Value, json};

use crate::{alerts, mqtt::status_topic};

/// Turns `none` into the payload Home Assistant reads as "unknown".
const VALUE_TEMPLATE: &str = "{{ 'None' if value == 'none' else value }}";

const NODE: &str = "sc_bridge";

/// One discovery message: the config topic and its retained payload (`None` deletes the entity).
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveryMessage {
    /// `<prefix>/<component>/sc_bridge/<object id>/config`.
    pub topic: String,
    /// The JSON config, or `None` to remove a previously published entity.
    pub payload: Option<String>,
}

fn device() -> Value {
    json!({
        "identifiers": [NODE],
        "name": "Star Citizen",
        "manufacturer": "sc-telemetry-bridge",
        "model": "Game Telemetry",
        "sw_version": env!("CARGO_PKG_VERSION"),
    })
}

fn origin() -> Value {
    json!({
        "name": "sc-telemetry-bridge",
        "sw": env!("CARGO_PKG_VERSION"),
        "url": "https://github.com/jsenecal/sc-telemetry-bridge",
    })
}

fn component(def: &FieldDef) -> &'static str {
    if def.kind == Kind::Bool {
        "binary_sensor"
    } else {
        "sensor"
    }
}

fn topic(prefix: &str, component: &str, object: &str) -> String {
    format!("{prefix}/{component}/{NODE}/{object}/config")
}

/// A config for `component`/`object`, with a predictable entity id: `sensor.sc_shields`.
fn message(prefix: &str, component: &str, object: &str, mut config: Value) -> DiscoveryMessage {
    config["default_entity_id"] = json!(format!("{component}.sc_{object}"));
    DiscoveryMessage {
        topic: topic(prefix, component, object),
        payload: Some(config.to_string()),
    }
}

fn base_config(base: &str, object: &str, name: &str, state_topic: &str) -> Value {
    json!({
        "name": name,
        "unique_id": format!("{NODE}_{object}"),
        "state_topic": state_topic,
        "value_template": VALUE_TEMPLATE,
        "availability_topic": status_topic(base),
        "payload_available": "online",
        "device": device(),
        "origin": origin(),
    })
}

fn field_config(base: &str, def: &FieldDef) -> Value {
    let name = def.long_label.unwrap_or(def.label);
    let mut config = base_config(base, def.id, name, &format!("{base}/state/{}", def.id));
    let obj = config.as_object_mut().expect("object");
    match (def.kind, def.shape) {
        (Kind::Bool, _) => {
            obj.insert("payload_on".into(), json!("ON"));
            obj.insert("payload_off".into(), json!("OFF"));
        }
        (_, Shape::Enum(states)) => {
            let options: Vec<&str> = states
                .iter()
                .map(|s| s.name)
                .filter(|n| *n != "UNSPECIFIED")
                .collect();
            obj.insert("device_class".into(), json!("enum"));
            obj.insert("options".into(), json!(options));
        }
        (_, Shape::Availability) => {
            obj.insert("device_class".into(), json!("enum"));
            obj.insert("options".into(), json!(["ON", "OFF", "NOT_INSTALLED"]));
        }
        (_, Shape::Str) => {}
        _ => {
            // A number.
            obj.insert("state_class".into(), json!("measurement"));
            if let Some(unit) = def.unit {
                obj.insert("unit_of_measurement".into(), json!(unit));
            }
            if let Some(precision) = def.precision {
                obj.insert("suggested_display_precision".into(), json!(precision));
            }
        }
    }
    config
}

fn alert_config(base: &str, def: &FieldDef) -> Value {
    let object = format!("{}_alert", def.id);
    let name = format!("{} alert", def.long_label.unwrap_or(def.label));
    let mut config = base_config(base, &object, &name, &format!("{base}/alert/{}", def.id));
    let obj = config.as_object_mut().expect("object");
    obj.insert("device_class".into(), json!("enum"));
    obj.insert(
        "options".into(),
        json!(["normal", "warning", "danger", "critical"]),
    );
    obj.insert("icon".into(), json!("mdi:alert"));
    config
}

fn extra_configs(base: &str, prefix: &str) -> Vec<DiscoveryMessage> {
    let mut game_state = base_config(
        base,
        "game_state",
        "Game state",
        &format!("{base}/state/game_state"),
    );
    game_state["device_class"] = json!("enum");
    game_state["options"] = json!(["FRONT_END", "LOADING", "IN_GAME"]);

    let mut menu = base_config(
        base,
        "game_menu_open",
        "Game menu open",
        &format!("{base}/state/game_menu_open"),
    );
    menu["payload_on"] = json!("ON");
    menu["payload_off"] = json!("OFF");

    let mode = base_config(
        base,
        "game_mode",
        "Game mode",
        &format!("{base}/state/game_mode"),
    );

    let contract = [
        ("contract_title", "Tracked contract", "mdi:clipboard-text"),
        ("contract_giver", "Contract giver", "mdi:account-tie"),
        (
            "contract_objective",
            "Contract objective",
            "mdi:flag-checkered",
        ),
        (
            "contract_progress",
            "Contract progress",
            "mdi:progress-check",
        ),
        ("contract_ends_at", "Contract deadline", "mdi:timer-sand"),
        ("contract_id", "Contract id", "mdi:identifier"),
    ]
    .map(|(object, name, icon)| {
        let mut config = base_config(base, object, name, &format!("{base}/state/{object}"));
        config["icon"] = json!(icon);
        match object {
            "contract_ends_at" => config["device_class"] = json!("timestamp"),
            "contract_id" => config["entity_category"] = json!("diagnostic"),
            _ => {}
        }
        ("sensor", object, config)
    });

    // The bridge status is always available: it is what explains everything else.
    let status = json!({
        "name": "Bridge status",
        "unique_id": format!("{NODE}_bridge_status"),
        "state_topic": status_topic(base),
        "device_class": "enum",
        "options": ["online", "game_offline", "auth_failed", "offline"],
        "entity_category": "diagnostic",
        "icon": "mdi:lan-connect",
        "device": device(),
        "origin": origin(),
    });

    [
        ("sensor", "game_state", game_state),
        ("binary_sensor", "game_menu_open", menu),
        ("sensor", "game_mode", mode),
        ("sensor", "bridge_status", status),
    ]
    .into_iter()
    .chain(contract)
    .map(|(component, object, config)| message(prefix, component, object, config))
    .collect()
}

/// All discovery messages for the selected `fields`: a config for each selected field (and its
/// alert), an empty payload removing every catalog field that is not selected, and the extras.
#[must_use]
pub fn messages(base: &str, prefix: &str, fields: &[&'static FieldDef]) -> Vec<DiscoveryMessage> {
    let mut out = Vec::new();
    for def in FIELDS {
        let selected = fields.iter().any(|f| f.id == def.id);
        let alert = format!("{}_alert", def.id);
        if selected {
            out.push(message(
                prefix,
                component(def),
                def.id,
                field_config(base, def),
            ));
            if alerts::has_limits(def) {
                out.push(message(prefix, "sensor", &alert, alert_config(base, def)));
            }
        } else {
            out.push(DiscoveryMessage {
                topic: topic(prefix, component(def), def.id),
                payload: None,
            });
            if alerts::has_limits(def) {
                out.push(DiscoveryMessage {
                    topic: topic(prefix, "sensor", &alert),
                    payload: None,
                });
            }
        }
    }
    out.extend(extra_configs(base, prefix));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::select;
    use sc_field_catalog::field;

    fn config_for(messages: &[DiscoveryMessage], topic: &str) -> Value {
        let message = messages
            .iter()
            .find(|m| m.topic == topic)
            .unwrap_or_else(|| panic!("no message on {topic}"));
        serde_json::from_str(message.payload.as_deref().expect("a config")).unwrap()
    }

    #[test]
    fn numeric_sensor() {
        let messages = messages("sc", "homeassistant", &select(&[], &[]));
        let shields = config_for(&messages, "homeassistant/sensor/sc_bridge/shields/config");
        assert_eq!(shields["state_topic"], "sc/state/shields");
        assert_eq!(shields["unit_of_measurement"], "%");
        assert_eq!(shields["state_class"], "measurement");
        assert_eq!(shields["suggested_display_precision"], 0);
        assert_eq!(shields["unique_id"], "sc_bridge_shields");
        assert_eq!(shields["availability_topic"], "sc/bridge/status");
        assert_eq!(shields["payload_available"], "online");
        assert_eq!(shields["device"]["identifiers"][0], "sc_bridge");
        assert_eq!(shields["default_entity_id"], "sensor.sc_shields");
    }

    #[test]
    fn binary_and_enum_sensors() {
        let messages = messages("sc", "homeassistant", &select(&[], &[]));
        let lights = config_for(
            &messages,
            "homeassistant/binary_sensor/sc_bridge/lights/config",
        );
        assert_eq!(lights["payload_on"], "ON");
        assert_eq!(lights["default_entity_id"], "binary_sensor.sc_lights");
        let gear = config_for(&messages, "homeassistant/sensor/sc_bridge/gear/config");
        assert_eq!(gear["device_class"], "enum");
        let options: Vec<&str> = gear["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(options.contains(&"DEPLOYED"));
        assert!(!options.contains(&"UNSPECIFIED"));
        let esp = config_for(&messages, "homeassistant/sensor/sc_bridge/ifcs_esp/config");
        assert_eq!(esp["options"][2], "NOT_INSTALLED");
    }

    #[test]
    fn alerts_and_extras() {
        let messages = messages("sc", "homeassistant", &select(&[], &[]));
        let alert = config_for(
            &messages,
            "homeassistant/sensor/sc_bridge/oxygen_alert/config",
        );
        assert_eq!(alert["state_topic"], "sc/alert/oxygen");
        assert_eq!(alert["options"][3], "critical");
        assert_eq!(alert["default_entity_id"], "sensor.sc_oxygen_alert");
        let status = config_for(
            &messages,
            "homeassistant/sensor/sc_bridge/bridge_status/config",
        );
        assert_eq!(status.get("availability_topic"), None);
        config_for(
            &messages,
            "homeassistant/sensor/sc_bridge/game_state/config",
        );
    }

    #[test]
    fn unselected_fields_are_removed() {
        let messages = messages("sc", "homeassistant", &select(&[], &[]));
        let ff = messages
            .iter()
            .find(|m| m.topic == "homeassistant/sensor/sc_bridge/ff_gunfire/config")
            .unwrap();
        assert_eq!(ff.payload, None);
    }

    #[test]
    fn no_command_entities() {
        let messages = messages("sc", "homeassistant", &select(&[], &[]));
        assert!(messages.iter().all(|m| {
            let component = m.topic.split('/').nth(1).unwrap();
            component == "sensor" || component == "binary_sensor"
        }));
    }

    #[test]
    fn custom_base_and_prefix() {
        let fields = vec![field("hull").unwrap()];
        let messages = messages("home/sc", "ha", &fields);
        let hull = config_for(&messages, "ha/sensor/sc_bridge/hull/config");
        assert_eq!(hull["state_topic"], "home/sc/state/hull");
        assert_eq!(hull["availability_topic"], "home/sc/bridge/status");
    }
}
