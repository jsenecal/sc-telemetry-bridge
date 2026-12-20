//! Configuration shared by the commands.
//!
//! The passphrase is read only from the `SCB_PASSPHRASE` environment variable (or `.env`), never
//! from a command-line flag, so it does not show in the process list or shell history.

use clap::Args;
use sc_telemetry_client::Passphrase;

/// The environment variable that holds the game telemetry passphrase.
pub const PASSPHRASE_ENV: &str = "SCB_PASSPHRASE";

/// Where the game's telemetry service listens.
#[derive(Debug, Clone, Args)]
pub struct GameArgs {
    /// Address of the game's telemetry service (`host:port`).
    #[arg(
        long,
        env = "SCB_GAME_ADDR",
        default_value = "127.0.0.1:2942",
        value_parser = parse_game_addr,
        global = true
    )]
    pub game_addr: String,
}

/// The environment variable that holds the MQTT password.
pub const MQTT_PASSWORD_ENV: &str = "SCB_MQTT_PASSWORD";

/// The MQTT broker and topic namespace.
#[derive(Debug, Clone, Args)]
pub struct MqttArgs {
    /// MQTT broker host.
    #[arg(long, env = "SCB_MQTT_HOST", default_value = "localhost")]
    pub mqtt_host: String,
    /// MQTT broker port (plain TCP).
    #[arg(long, env = "SCB_MQTT_PORT", default_value_t = 1883)]
    pub mqtt_port: u16,
    /// MQTT username. The password comes from `SCB_MQTT_PASSWORD` only.
    #[arg(long, env = "SCB_MQTT_USERNAME")]
    pub mqtt_username: Option<String>,
    /// MQTT client id. Must be unique on the broker.
    #[arg(long, env = "SCB_MQTT_CLIENT_ID", default_value = "sc-bridge")]
    pub mqtt_client_id: String,
    /// Prefix of every topic the bridge publishes or subscribes to.
    #[arg(long, env = "SCB_MQTT_BASE_TOPIC", default_value = "sc", value_parser = parse_base_topic)]
    pub base_topic: String,
}

/// What `sc-bridge run` publishes.
#[derive(Debug, Clone, Args)]
pub struct PublishArgs {
    /// Minimum time between two publishes of the same topic, in milliseconds.
    #[arg(long, env = "SCB_PUBLISH_INTERVAL_MS", default_value_t = 250)]
    pub publish_interval_ms: u64,
    /// Retained values republished per second, cycling through all of them, so a display that
    /// missed part of the retained burst on connect catches up. 0 turns it off.
    #[arg(long, env = "SCB_REFRESH_RATE", default_value_t = 10)]
    pub refresh_rate: u32,
    /// Comma-separated field ids to publish on top of the defaults (`id` or `prefix*`).
    #[arg(long, env = "SCB_FIELDS_INCLUDE", default_value = "")]
    pub fields_include: String,
    /// Comma-separated field ids not to publish (`id` or `prefix*`).
    #[arg(long, env = "SCB_FIELDS_EXCLUDE", default_value = "")]
    pub fields_exclude: String,
    /// Accept player commands on `<base>/cmd/trigger` (also needs trigger actions enabled in
    /// the game).
    #[arg(
        long,
        env = "SCB_ENABLE_COMMANDS",
        default_value_t = false,
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set
    )]
    pub enable_commands: bool,
    /// Publish Home Assistant MQTT discovery configs.
    #[arg(
        long,
        env = "SCB_HA_DISCOVERY",
        default_value_t = true,
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set
    )]
    pub ha_discovery: bool,
    /// Home Assistant discovery prefix.
    #[arg(long, env = "SCB_HA_DISCOVERY_PREFIX", default_value = "homeassistant", value_parser = parse_base_topic)]
    pub ha_discovery_prefix: String,
}

/// Checks a base topic: non-empty, no wildcards, no leading or trailing `/`.
///
/// # Errors
///
/// Returns a message for an unusable topic.
pub fn parse_base_topic(base: &str) -> Result<String, String> {
    let base = base.trim();
    if base.is_empty() || base.starts_with('/') || base.ends_with('/') || base.contains(['+', '#'])
    {
        return Err(format!(
            "`{base}` is not a usable base topic: no wildcards, no leading or trailing `/`"
        ));
    }
    Ok(base.to_owned())
}

/// Reads the MQTT password from [`MQTT_PASSWORD_ENV`]; unset or empty is `None`.
#[must_use]
pub fn mqtt_password_from_env() -> Option<String> {
    std::env::var(MQTT_PASSWORD_ENV)
        .ok()
        .filter(|p| !p.is_empty())
}

/// Reads and checks the passphrase from [`PASSPHRASE_ENV`].
///
/// Returns `Ok(None)` when the variable is unset or empty: the game will then refuse the
/// connection, which the commands report as an authentication failure.
///
/// # Errors
///
/// Returns [`crate::Error::InvalidPassphrase`] when the value is too long or not printable ASCII.
pub fn passphrase_from_env() -> Result<Option<Passphrase>, crate::Error> {
    let raw = std::env::var(PASSPHRASE_ENV).unwrap_or_default();
    Ok(Passphrase::parse(&raw)?)
}

/// Checks a game address: `host:port`, optionally prefixed with `http://` or `https://`.
///
/// The SDK retries a bad address forever, so it is rejected here, when the arguments are parsed.
///
/// # Errors
///
/// Returns a message when the host is empty or the port is not a number from 1 to 65535.
pub fn parse_game_addr(addr: &str) -> Result<String, String> {
    let trimmed = addr.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let invalid =
        || format!("`{addr}` is not a game address, expected host:port like 127.0.0.1:2942");
    let (host, port) = rest.rsplit_once(':').ok_or_else(invalid)?;
    if host.is_empty() || host.contains(['/', ' ']) {
        return Err(invalid());
    }
    match port.parse::<u16>() {
        Ok(port) if port > 0 => Ok(trimmed.to_owned()),
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_addresses() {
        for addr in [
            "127.0.0.1:2942",
            "localhost:2942",
            "[::1]:2942",
            "http://127.0.0.1:2942",
            " 192.168.1.10:2942 ",
        ] {
            assert!(parse_game_addr(addr).is_ok(), "{addr}");
        }
        assert_eq!(
            parse_game_addr(" 127.0.0.1:2942 ").unwrap(),
            "127.0.0.1:2942"
        );
    }

    #[test]
    fn base_topics() {
        assert_eq!(parse_base_topic(" sc ").unwrap(), "sc");
        assert_eq!(parse_base_topic("home/sc").unwrap(), "home/sc");
        for bad in ["", "/sc", "sc/", "sc/#", "a+b"] {
            assert!(parse_base_topic(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rejects_invalid_addresses() {
        for addr in [
            "",
            "   ",
            "127.0.0.1",
            ":2942",
            "host:",
            "host:0",
            "host:70000",
            "a/b:1",
        ] {
            assert!(parse_game_addr(addr).is_err(), "{addr:?}");
        }
    }
}
