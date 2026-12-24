//! Bridge between the Star Citizen Game Telemetry API and MQTT.
//!
//! The game side is handled by CIG's `sc-telemetry-client` crate; this crate adds configuration,
//! the bridge status model and the commands of the `sc-bridge` binary.

pub mod actions;
pub mod alerts;
pub mod bridge;
pub mod commands;
pub mod config;
pub mod contract;
pub mod demo;
pub mod discovery;
pub mod dump;
pub mod encode;
pub mod fields;
pub mod game;
pub mod logfile;
pub mod mqtt;
pub mod refresh;
pub mod setup;
pub mod state;
pub mod status;

use std::io;

/// Everything the bridge commands can fail with.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The game refused the passphrase. Retrying with the same one cannot succeed.
    #[error("{}", sc_telemetry_client::PASSPHRASE_HINT)]
    AuthFailed,

    /// `SCB_PASSPHRASE` is set but is not a valid passphrase.
    #[error("SCB_PASSPHRASE is invalid: {0}")]
    InvalidPassphrase(#[from] sc_telemetry_client::PassphraseError),

    /// The game did not answer in time.
    #[error("no answer from the game at {addr} within {secs}s{}", last_error_suffix(.last_error.as_deref()))]
    Timeout {
        /// The address that was dialled.
        addr: String,
        /// How long we waited, in seconds.
        secs: u64,
        /// The error that ended the last connection attempt, if any.
        last_error: Option<String>,
    },

    /// The game task stopped publishing (it panicked or was aborted).
    #[error("the telemetry task stopped unexpectedly")]
    TaskStopped,

    /// Writing the output failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

fn last_error_suffix(last_error: Option<&str>) -> String {
    last_error.map_or_else(String::new, |error| format!(" (last error: {error})"))
}
