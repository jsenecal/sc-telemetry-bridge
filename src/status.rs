//! The bridge status published on `sc/bridge/status` (PLAN.md section 4).

use std::fmt;

use sc_telemetry_client::ConnectionStatus;

/// What the bridge reports about itself and the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStatus {
    /// The bridge is running and frames arrive from the game.
    Online,
    /// The bridge is running but the game is not reachable (not running, telemetry off, no
    /// passphrase in the game yet). The client keeps retrying.
    GameOffline,
    /// The game refused the passphrase. The client has stopped retrying.
    AuthFailed,
    /// The bridge itself is gone. Only ever published as the MQTT last will.
    Offline,
}

impl BridgeStatus {
    /// The payload published on the status topic.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::GameOffline => "game_offline",
            Self::AuthFailed => "auth_failed",
            Self::Offline => "offline",
        }
    }
}

impl fmt::Display for BridgeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&ConnectionStatus> for BridgeStatus {
    fn from(status: &ConnectionStatus) -> Self {
        match status {
            ConnectionStatus::Connected => Self::Online,
            ConnectionStatus::Unauthenticated => Self::AuthFailed,
            ConnectionStatus::Connecting
            | ConnectionStatus::Disconnected { .. }
            | ConnectionStatus::Stale => Self::GameOffline,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_connection_status() {
        let cases = [
            (ConnectionStatus::Connected, BridgeStatus::Online),
            (ConnectionStatus::Unauthenticated, BridgeStatus::AuthFailed),
            (ConnectionStatus::Connecting, BridgeStatus::GameOffline),
            (ConnectionStatus::Stale, BridgeStatus::GameOffline),
            (ConnectionStatus::disconnected(), BridgeStatus::GameOffline),
            (
                ConnectionStatus::Disconnected {
                    last_error: Some("boom".into()),
                },
                BridgeStatus::GameOffline,
            ),
        ];
        for (connection, expected) in cases {
            assert_eq!(BridgeStatus::from(&connection), expected, "{connection:?}");
        }
    }

    #[test]
    fn payloads_match_mqtt_contract() {
        assert_eq!(BridgeStatus::Online.to_string(), "online");
        assert_eq!(BridgeStatus::GameOffline.to_string(), "game_offline");
        assert_eq!(BridgeStatus::AuthFailed.to_string(), "auth_failed");
        assert_eq!(BridgeStatus::Offline.to_string(), "offline");
    }
}
