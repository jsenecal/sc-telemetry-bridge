//! `sc-bridge setup`: the settings a player gives, written into a `.env`, and a broker test.
//!
//! The `.env` is edited in place: a key the setup sets replaces its line (or the commented-out
//! example line from `.env.example`), and every other line stays as it was.

use std::time::Duration;

use rumqttc::{AsyncClient, ConnectReturnCode, ConnectionError, Event, MqttOptions, Packet};

use crate::mqtt::MAX_PACKET_SIZE;

/// Quotes a value for the `.env`: double quotes, with `\`, `"` and `$` escaped so dotenvy reads
/// the value back exactly (no `$VAR` substitution).
#[must_use]
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        if matches!(c, '\\' | '"' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The key of a `KEY=value` line, active or commented out (`# KEY=value`).
fn line_key(line: &str) -> Option<(&str, bool)> {
    let trimmed = line.trim_start();
    let (commented, rest) = match trimmed.strip_prefix('#') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, trimmed),
    };
    let rest = rest.strip_prefix("export ").unwrap_or(rest);
    let (key, _) = rest.split_once('=')?;
    let key = key.trim_end();
    let valid = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    valid.then_some((key, commented))
}

/// Sets `key` to `value` in the text of a `.env`. Replaces the active line for the key, or else
/// its commented-out example, or else appends a line. Other lines are kept as they are.
#[must_use]
pub fn set_value(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={}", quote(value));
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let find = |commented: bool| {
        lines
            .iter()
            .position(|l| line_key(l) == Some((key, commented)))
    };
    match find(false).or_else(|| find(true)) {
        Some(index) => lines[index] = line,
        None => lines.push(line),
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Sets every pair in order; see [`set_value`].
#[must_use]
pub fn set_values<'a>(text: &str, values: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    values
        .into_iter()
        .fold(text.to_owned(), |text, (key, value)| {
            set_value(&text, key, value)
        })
}

/// Why the broker test failed, worded for the player.
#[derive(Debug, thiserror::Error)]
pub enum BrokerTestError {
    /// The broker refused the username or password.
    #[error("the broker refused the username or password")]
    BadCredentials,
    /// The broker refused the connection for another reason.
    #[error("the broker refused the connection: {0:?}")]
    Refused(ConnectReturnCode),
    /// No connection: wrong host or port, broker down, or a firewall.
    #[error("cannot reach {addr}: {reason}")]
    Unreachable {
        /// `host:port`.
        addr: String,
        /// What failed.
        reason: String,
    },
    /// No answer in time.
    #[error("no answer from {0} in time")]
    Timeout(String),
}

/// Connects to the broker once and disconnects. A separate client id (`<client_id>-setup`)
/// keeps a running bridge connected, and there is no last will, so the test never marks the
/// bridge offline.
///
/// # Errors
///
/// Returns why the broker could not be reached or refused the connection.
pub async fn test_broker(
    host: &str,
    port: u16,
    username: Option<&str>,
    password: Option<&str>,
    client_id: &str,
    timeout: Duration,
) -> Result<(), BrokerTestError> {
    let addr = format!("{host}:{port}");
    let mut options = MqttOptions::new(format!("{client_id}-setup"), host, port);
    options
        .set_keep_alive(Duration::from_secs(10))
        .set_clean_session(true)
        .set_max_packet_size(MAX_PACKET_SIZE, MAX_PACKET_SIZE);
    if let Some(username) = username.filter(|u| !u.is_empty()) {
        options.set_credentials(username, password.unwrap_or_default());
    }
    let (client, mut events) = AsyncClient::new(options, 4);
    let connect = async {
        loop {
            match events.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(ack))) => {
                    return match ack.code {
                        ConnectReturnCode::Success => Ok(()),
                        ConnectReturnCode::BadUserNamePassword
                        | ConnectReturnCode::NotAuthorized => Err(BrokerTestError::BadCredentials),
                        code => Err(BrokerTestError::Refused(code)),
                    };
                }
                Ok(_) => {}
                Err(ConnectionError::ConnectionRefused(
                    ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
                )) => return Err(BrokerTestError::BadCredentials),
                Err(ConnectionError::ConnectionRefused(code)) => {
                    return Err(BrokerTestError::Refused(code));
                }
                Err(error) => {
                    return Err(BrokerTestError::Unreachable {
                        addr: addr.clone(),
                        reason: error.to_string(),
                    });
                }
            }
        }
    };
    let result = tokio::time::timeout(timeout, connect)
        .await
        .unwrap_or_else(|_| Err(BrokerTestError::Timeout(addr.clone())));
    if result.is_ok() {
        let _ = client.disconnect().await;
        // Send the DISCONNECT before the client goes away.
        let _ = tokio::time::timeout(Duration::from_secs(1), events.poll()).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<(String, String)> {
        dotenvy::from_read_iter(text.as_bytes())
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn quoted_values_round_trip() {
        for value in [
            "",
            "plain",
            "with space",
            "it's",
            "''",
            r#"dollar $HOME ${X} "dq" \back\slash # hash"#,
            "trailing\\",
        ] {
            let text = set_value("", "K", value);
            assert_eq!(parse(&text), [("K".to_owned(), value.to_owned())], "{text}");
        }
    }

    #[test]
    fn replaces_the_active_line_then_the_example() {
        let text = "# A comment\n#SCB_LOG_DIR=logs\nSCB_MQTT_HOST=localhost\nOTHER=1\n";
        let text = set_values(
            text,
            [("SCB_MQTT_HOST", "broker.lan"), ("SCB_LOG_DIR", "C:\\logs")],
        );
        assert_eq!(
            text,
            "# A comment\nSCB_LOG_DIR=\"C:\\\\logs\"\nSCB_MQTT_HOST=\"broker.lan\"\nOTHER=1\n"
        );
    }

    #[test]
    fn appends_a_missing_key_and_keeps_the_rest() {
        let text = set_value("A=1\n\n# note: B=2 is fine\n", "NEW", "x");
        assert_eq!(text, "A=1\n\n# note: B=2 is fine\nNEW=\"x\"\n");
    }

    #[test]
    fn fills_the_example_file() {
        let example = include_str!("../.env.example");
        let text = set_values(
            example,
            [
                ("SCB_PASSPHRASE", "p'ass phrase"),
                ("SCB_MQTT_HOST", "broker.lan"),
            ],
        );
        let parsed = parse(&text);
        let get = |k: &str| {
            parsed
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("SCB_PASSPHRASE"), Some("p'ass phrase"));
        assert_eq!(get("SCB_MQTT_HOST"), Some("broker.lan"));
        assert_eq!(get("SCB_MQTT_PORT"), Some("1883"));
        assert_eq!(text.matches("SCB_MQTT_HOST=").count(), 1);
    }
}
