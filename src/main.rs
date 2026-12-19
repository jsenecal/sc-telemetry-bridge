//! `sc-bridge`: bridge between the Star Citizen Game Telemetry API and MQTT.

use std::{io, process::ExitCode, time::Duration};

use clap::{Parser, Subcommand};
use sc_telemetry_bridge::{
    Error,
    actions::{ActionsFormat, format_actions},
    config::{GameArgs, PASSPHRASE_ENV, passphrase_from_env},
    dump::{DumpOptions, dump},
    game::Game,
};
use tracing_subscriber::EnvFilter;

/// Star Citizen Game Telemetry API to MQTT bridge.
///
/// The game telemetry passphrase is read from the `SCB_PASSPHRASE` environment variable or a
/// `.env` file in the working directory, never from a flag.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(flatten)]
    game: GameArgs,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print decoded telemetry frames.
    Dump {
        /// Stop after this many frames.
        #[arg(short = 'n', long)]
        count: Option<u64>,
        /// One line per frame instead of pretty-printed.
        #[arg(long)]
        compact: bool,
    },
    /// List the game actions this client may trigger.
    Actions {
        /// Output format.
        #[arg(long, value_enum, default_value_t)]
        format: ActionsFormat,
        /// Seconds to wait for the game.
        #[arg(long, default_value_t = 15)]
        timeout: u64,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    // A missing .env is fine; settings can come from the real environment.
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(io::stderr)
        .init();

    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        // `sc-bridge dump | head` closes the pipe early; that is not an error.
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), Error> {
    let passphrase = passphrase_from_env()?;
    if passphrase.is_none() {
        tracing::warn!("{PASSPHRASE_ENV} is not set; the game will refuse the connection");
    }
    let mut game = Game::connect(&cli.game.game_addr, passphrase);

    match cli.command {
        Command::Dump { count, compact } => {
            let options = DumpOptions { count, compact };
            let mut stdout = io::stdout().lock();
            tokio::select! {
                result = dump(&mut game, &mut stdout, &options) => result.map(|_| ()),
                _ = tokio::signal::ctrl_c() => Ok(()),
            }
        }
        Command::Actions { format, timeout } => {
            let actions = game.wait_for_actions(Duration::from_secs(timeout)).await?;
            print!("{}", format_actions(&actions, format));
            Ok(())
        }
    }
}
