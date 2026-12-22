//! A running connection to the game, wrapping the SDK's stream task.

use std::{sync::Arc, time::Duration};

use sc_telemetry_client::{ConnectionStatus, Dial, GameTask, Passphrase, Receivers, stream};
use sc_telemetry_proto::v1::TriggerableAction;

use crate::Error;

/// The SDK stream task plus its receivers. Dropping it stops the task.
pub struct Game {
    addr: String,
    task: GameTask,
    /// The watch channels the task publishes on.
    pub rx: Receivers,
}

impl Game {
    /// Starts connecting to the game at `addr`. Must be called inside a tokio runtime.
    #[must_use]
    pub fn connect(addr: &str, passphrase: Option<Passphrase>) -> Self {
        let (senders, rx) = stream::channels();
        let task = stream::spawn(
            Dial {
                addr: addr.to_owned(),
                passphrase,
                after_rejection: false,
                fast_until: None,
            },
            senders,
        );
        Self {
            addr: addr.to_owned(),
            task,
            rx,
        }
    }

    /// The address this connection dials.
    #[must_use]
    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Waits for the game's list of triggerable actions.
    ///
    /// # Errors
    ///
    /// [`Error::AuthFailed`] if the game refuses the passphrase, [`Error::Timeout`] if no list
    /// arrives within `timeout`, [`Error::TaskStopped`] if the stream task ends.
    pub async fn wait_for_actions(
        &mut self,
        timeout: Duration,
    ) -> Result<Arc<[TriggerableAction]>, Error> {
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            if let Some(actions) = self.rx.actions.borrow_and_update().clone() {
                return Ok(actions);
            }
            if *self.rx.status.borrow_and_update() == ConnectionStatus::Unauthenticated {
                return Err(Error::AuthFailed);
            }
            tokio::select! {
                changed = self.rx.actions.changed() => changed.map_err(|_| Error::TaskStopped)?,
                changed = self.rx.status.changed() => changed.map_err(|_| Error::TaskStopped)?,
                () = &mut deadline => {
                    return Err(Error::Timeout {
                        addr: self.addr.clone(),
                        secs: timeout.as_secs(),
                        last_error: last_error(&self.rx.status.borrow()),
                    });
                }
            }
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The error that ended the last connection attempt, if the status carries one.
#[must_use]
pub fn last_error(status: &ConnectionStatus) -> Option<String> {
    match status {
        ConnectionStatus::Disconnected { last_error } => last_error.clone(),
        _ => None,
    }
}

/// A status worth a line in the log; the others go to `debug` only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusNote {
    /// Connected; with the seconds the game was away, if it was.
    Connected(Option<u64>),
    /// The first failure since the last connection (or since the start).
    Waiting {
        /// The connection was up before.
        lost: bool,
        /// Why the attempt failed.
        error: String,
    },
    /// The game refused the passphrase.
    AuthFailed,
}

/// Logs the game connection status quietly. While the game is closed the SDK retries every
/// few seconds (backing off to 30 s), and each attempt changes the status twice. Only the first
/// failure and the next connection reach the log at `warn` and `info`: a closed game writes one
/// line, not one per attempt. Every change still shows at `RUST_LOG=debug`.
#[derive(Debug, Default)]
pub struct StatusLog {
    /// When the current failure streak began, if one is running.
    waiting_since: Option<std::time::Instant>,
    /// The connection has been up at least once.
    was_connected: bool,
}

impl StatusLog {
    /// Decides whether `status` deserves a line above `debug`.
    pub fn note(
        &mut self,
        status: &ConnectionStatus,
        now: std::time::Instant,
    ) -> Option<StatusNote> {
        match status {
            ConnectionStatus::Connected => {
                let away = self
                    .waiting_since
                    .take()
                    .map(|t| now.duration_since(t).as_secs());
                self.was_connected = true;
                Some(StatusNote::Connected(away))
            }
            ConnectionStatus::Unauthenticated => Some(StatusNote::AuthFailed),
            ConnectionStatus::Disconnected {
                last_error: Some(error),
            } if self.waiting_since.is_none() => {
                self.waiting_since = Some(now);
                Some(StatusNote::Waiting {
                    lost: self.was_connected,
                    error: error.clone(),
                })
            }
            _ => None,
        }
    }

    /// Logs `status`: at `debug` always, and once more at a fitting level if it is news.
    pub fn log(&mut self, addr: &str, status: &ConnectionStatus) {
        tracing::debug!(addr, ?status, "game connection status");
        match self.note(status, std::time::Instant::now()) {
            Some(StatusNote::Connected(None)) => tracing::info!(addr, "connected to the game"),
            Some(StatusNote::Connected(Some(secs))) => {
                tracing::info!(addr, away = %format_secs(secs), "connected to the game");
            }
            Some(StatusNote::Waiting { lost, error }) => {
                let what = if lost {
                    "game connection lost"
                } else {
                    "waiting for the game"
                };
                tracing::warn!(
                    addr,
                    error,
                    "{what}; retrying quietly, the next line is when it connects"
                );
            }
            Some(StatusNote::AuthFailed) => {
                tracing::error!(addr, "{}", sc_telemetry_client::PASSPHRASE_HINT);
            }
            None => {}
        }
    }
}

/// `1h 02m`, `3m 05s` or `42s`.
#[must_use]
pub fn format_secs(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn failed(error: &str) -> ConnectionStatus {
        ConnectionStatus::Disconnected {
            last_error: Some(error.into()),
        }
    }

    #[test]
    fn a_closed_game_is_one_line_until_it_connects() {
        let mut log = StatusLog::default();
        let t0 = Instant::now();
        assert_eq!(log.note(&ConnectionStatus::disconnected(), t0), None);
        assert_eq!(log.note(&ConnectionStatus::Connecting, t0), None);
        assert_eq!(
            log.note(&failed("refused"), t0),
            Some(StatusNote::Waiting {
                lost: false,
                error: "refused".into()
            })
        );
        for i in 1..100 {
            let t = t0 + Duration::from_secs(i);
            assert_eq!(log.note(&ConnectionStatus::Connecting, t), None);
            assert_eq!(log.note(&failed("refused again"), t), None);
        }
        assert_eq!(
            log.note(&ConnectionStatus::Connected, t0 + Duration::from_secs(125)),
            Some(StatusNote::Connected(Some(125)))
        );
        let t1 = t0 + Duration::from_secs(200);
        assert_eq!(
            log.note(&failed("reset"), t1),
            Some(StatusNote::Waiting {
                lost: true,
                error: "reset".into()
            })
        );
    }

    #[test]
    fn a_first_connection_has_no_away_time() {
        let mut log = StatusLog::default();
        assert_eq!(
            log.note(&ConnectionStatus::Connected, Instant::now()),
            Some(StatusNote::Connected(None))
        );
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_secs(42), "42s");
        assert_eq!(format_secs(185), "3m 05s");
        assert_eq!(format_secs(3720), "1h 02m");
    }
}
