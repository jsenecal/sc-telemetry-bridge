//! A running connection to the game, wrapping the SDK's stream task.

use std::{sync::Arc, time::Duration};

use sc_telemetry_client::{ConnectionStatus, Dial, GameTask, Passphrase, Receivers, stream};
use sc_telemetry_proto::v1::TriggerableAction;

use crate::{Error, status::BridgeStatus};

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

/// Logs a connection status change at a level that fits it.
pub fn log_status(addr: &str, status: &ConnectionStatus) {
    let bridge = BridgeStatus::from(status);
    match status {
        ConnectionStatus::Unauthenticated => {
            tracing::error!(addr, %bridge, "{}", sc_telemetry_client::PASSPHRASE_HINT);
        }
        ConnectionStatus::Disconnected {
            last_error: Some(error),
        } => tracing::warn!(addr, %bridge, error, "game connection lost"),
        _ => tracing::info!(addr, %bridge, ?status, "game connection status"),
    }
}
