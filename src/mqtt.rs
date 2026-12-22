//! The MQTT connection: options, last will, and an event-loop task that reconnects.

use std::time::Duration;

use rumqttc::{AsyncClient, ConnectionError, Event, EventLoop, LastWill, MqttOptions, Packet, QoS};
use tokio::{sync::mpsc, task::JoinHandle};

use crate::status::BridgeStatus;

/// Where and how to connect.
#[derive(Debug, Clone)]
pub struct MqttSettings {
    /// Broker host.
    pub host: String,
    /// Broker port.
    pub port: u16,
    /// Username, if the broker requires one.
    pub username: Option<String>,
    /// Password. Never logged.
    pub password: Option<String>,
    /// Client id.
    pub client_id: String,
    /// Topic prefix.
    pub base: String,
}

/// The retained status topic, also the last will.
#[must_use]
pub fn status_topic(base: &str) -> String {
    format!("{base}/bridge/status")
}

/// Largest MQTT packet the bridge sends or accepts. rumqttc defaults to 10 KiB, which the
/// retained action list (about 15 KB for the game's 191 actions) already exceeds. EMQX and
/// Mosquitto accept 1 MiB by default.
pub const MAX_PACKET_SIZE: usize = 1024 * 1024;

/// Builds the client options. The last will marks the bridge `offline` (retained) if it vanishes.
#[must_use]
pub fn options(settings: &MqttSettings) -> MqttOptions {
    let mut options = MqttOptions::new(&settings.client_id, &settings.host, settings.port);
    options
        .set_keep_alive(Duration::from_secs(30))
        .set_clean_session(true)
        .set_max_packet_size(MAX_PACKET_SIZE, MAX_PACKET_SIZE)
        .set_last_will(LastWill::new(
            status_topic(&settings.base),
            BridgeStatus::Offline.as_str(),
            QoS::AtLeastOnce,
            true,
        ));
    if let Some(username) = settings.username.as_deref().filter(|u| !u.is_empty()) {
        options.set_credentials(username, settings.password.clone().unwrap_or_default());
    }
    options
}

/// What the event-loop task reports to the bridge.
#[derive(Debug)]
pub enum MqttEvent {
    /// The broker accepted the connection (first connect or reconnect).
    Connected,
    /// A message arrived on a subscribed topic.
    Message {
        /// Its topic.
        topic: String,
        /// Its payload.
        payload: Vec<u8>,
        /// Whether the broker delivered it as a retained message.
        retain: bool,
    },
    /// The connection failed or dropped; the task retries after a backoff.
    Disconnected(String),
}

/// Connects and starts the event-loop task.
///
/// The task polls rumqttc (which reconnects on the next poll after an error), backs off from
/// 1 s to 30 s between failed attempts, and ends after a clean disconnect or when the receiver is
/// dropped.
#[must_use]
pub fn connect(
    settings: &MqttSettings,
) -> (AsyncClient, mpsc::Receiver<MqttEvent>, JoinHandle<()>) {
    let (client, eventloop) = AsyncClient::new(options(settings), 1024);
    let (tx, rx) = mpsc::channel(256);
    let addr = format!("{}:{}", settings.host, settings.port);
    let handle = tokio::spawn(drive(eventloop, tx, addr));
    (client, rx, handle)
}

async fn drive(mut eventloop: EventLoop, tx: mpsc::Sender<MqttEvent>, addr: String) {
    const MIN_BACKOFF: Duration = Duration::from_secs(1);
    const MAX_BACKOFF: Duration = Duration::from_secs(30);
    let mut backoff = MIN_BACKOFF;
    // When the current run of failed attempts began: only its first failure is logged above
    // debug, so a broker that stays down writes one line until it is back.
    let mut failing_since: Option<std::time::Instant> = None;
    let mut ever_connected = false;
    loop {
        let event = match eventloop.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                if let Some(since) = failing_since.take() {
                    tracing::info!(
                        addr,
                        away = %crate::game::format_secs(since.elapsed().as_secs()),
                        "connected to MQTT broker"
                    );
                } else {
                    tracing::info!(addr, "connected to MQTT broker");
                }
                backoff = MIN_BACKOFF;
                ever_connected = true;
                MqttEvent::Connected
            }
            Ok(Event::Incoming(Packet::Publish(publish))) => MqttEvent::Message {
                topic: publish.topic,
                payload: publish.payload.to_vec(),
                retain: publish.retain,
            },
            Ok(Event::Outgoing(rumqttc::Outgoing::Disconnect)) => {
                // Let rumqttc flush the disconnect, then stop.
                let _ = tokio::time::timeout(Duration::from_secs(2), eventloop.poll()).await;
                return;
            }
            Ok(_) => continue,
            Err(error) => {
                let message = describe(&error);
                if failing_since.is_none() {
                    failing_since = Some(std::time::Instant::now());
                    let what = if ever_connected {
                        "MQTT connection lost"
                    } else {
                        "cannot reach the MQTT broker"
                    };
                    tracing::warn!(
                        addr,
                        error = message,
                        "{what}; retrying quietly (up to every 30 s), the next line is when it connects"
                    );
                } else {
                    tracing::debug!(addr, error = message, retry_in = ?backoff, "MQTT still unreachable");
                }
                if tx.send(MqttEvent::Disconnected(message)).await.is_err() {
                    return;
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };
        if tx.send(event).await.is_err() {
            return;
        }
    }
}

fn describe(error: &ConnectionError) -> String {
    match error {
        ConnectionError::ConnectionRefused(code) => {
            format!(
                "broker refused the connection ({code:?}); check SCB_MQTT_USERNAME / SCB_MQTT_PASSWORD"
            )
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(username: Option<&str>) -> MqttSettings {
        MqttSettings {
            host: "broker".into(),
            port: 1883,
            username: username.map(str::to_owned),
            password: Some("secret".into()),
            client_id: "sc-bridge".into(),
            base: "sc".into(),
        }
    }

    #[test]
    fn last_will_is_retained_offline_status() {
        let options = options(&settings(None));
        let will = options.last_will().expect("last will set");
        assert_eq!(will.topic, "sc/bridge/status");
        assert_eq!(&will.message[..], b"offline");
        assert!(will.retain);
        assert_eq!(options.credentials(), None);
    }

    #[test]
    fn credentials_only_with_a_username() {
        let with = options(&settings(Some("sc-bridge")));
        assert!(with.credentials().is_some());
        let empty = options(&settings(Some("")));
        assert_eq!(empty.credentials(), None);
    }
}
