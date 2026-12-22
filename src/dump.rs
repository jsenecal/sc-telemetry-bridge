//! `sc-bridge dump`: print decoded telemetry frames.

use std::io::Write;

use sc_telemetry_client::ConnectionStatus;

use crate::{Error, game::Game, game::StatusLog};

/// Options for [`dump`].
#[derive(Debug, Clone, Default)]
pub struct DumpOptions {
    /// Stop after this many frames. `None` runs until interrupted.
    pub count: Option<u64>,
    /// One line per frame instead of pretty-printed.
    pub compact: bool,
}

/// Writes each new frame to `out` until `options.count` frames were written.
///
/// Frames arrive at about 20 Hz; when `out` is slower, intermediate frames are skipped (the SDK
/// keeps only the newest one). Connection status changes are logged, not written to `out`.
///
/// # Errors
///
/// [`Error::AuthFailed`] if the game refuses the passphrase, [`Error::Io`] if writing fails,
/// [`Error::TaskStopped`] if the stream task ends.
pub async fn dump(
    game: &mut Game,
    out: &mut impl Write,
    options: &DumpOptions,
) -> Result<u64, Error> {
    let addr = game.addr().to_owned();
    let mut status_log = StatusLog::default();
    let mut written: u64 = 0;
    // Report the initial status too.
    game.rx.status.mark_changed();

    while options.count.is_none_or(|count| written < count) {
        tokio::select! {
            changed = game.rx.status.changed() => {
                changed.map_err(|_| Error::TaskStopped)?;
                let status = game.rx.status.borrow_and_update().clone();
                status_log.log(&addr, &status);
                if status == ConnectionStatus::Unauthenticated {
                    return Err(Error::AuthFailed);
                }
            }
            changed = game.rx.frames.changed() => {
                changed.map_err(|_| Error::TaskStopped)?;
                let Some(frame) = game.rx.frames.borrow_and_update().clone() else {
                    continue;
                };
                if options.compact {
                    writeln!(out, "{frame:?}")?;
                } else {
                    writeln!(out, "{frame:#?}")?;
                }
                out.flush()?;
                written += 1;
            }
        }
    }
    Ok(written)
}
