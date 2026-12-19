//! `sc-bridge`: bridge between the Star Citizen Game Telemetry API and MQTT.

use std::{io, process::ExitCode, time::Duration};

use clap::{Parser, Subcommand};
use sc_telemetry_bridge::{
    Error,
    actions::{ActionsFormat, format_actions},
    bridge::{self, BridgeOptions},
    config::{
        GameArgs, MqttArgs, PASSPHRASE_ENV, PublishArgs, mqtt_password_from_env,
        passphrase_from_env,
    },
    dump::{DumpOptions, dump},
    fields::{parse_patterns, select},
    game::Game,
    mqtt::MqttSettings,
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
    /// Run the bridge: publish game telemetry to MQTT.
    Run {
        #[command(flatten)]
        mqtt: MqttArgs,
        #[command(flatten)]
        publish: PublishArgs,
    },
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
        /// Write to this file (UTF-8) instead of stdout. Use it on Windows: PowerShell's `>`
        /// writes UTF-16.
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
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
        Command::Run { mqtt, publish } => {
            let settings = MqttSettings {
                host: mqtt.mqtt_host,
                port: mqtt.mqtt_port,
                username: mqtt.mqtt_username,
                password: mqtt_password_from_env(),
                client_id: mqtt.mqtt_client_id,
                base: mqtt.base_topic,
            };
            let fields = select(
                &parse_patterns(&publish.fields_include),
                &parse_patterns(&publish.fields_exclude),
            );
            tracing::info!(
                game = cli.game.game_addr,
                broker = format!("{}:{}", settings.host, settings.port),
                base = settings.base,
                fields = fields.len(),
                "starting bridge"
            );
            let options = BridgeOptions {
                fields,
                min_interval: Duration::from_millis(publish.publish_interval_ms),
                commands: publish.enable_commands,
                discovery_prefix: publish.ha_discovery.then_some(publish.ha_discovery_prefix),
            };
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
                tracing::info!("shutting down");
            };
            bridge::run(&mut game, &settings, options, shutdown).await
        }
        Command::Dump { count, compact } => {
            let options = DumpOptions { count, compact };
            let mut stdout = io::stdout().lock();
            tokio::select! {
                result = dump(&mut game, &mut stdout, &options) => result.map(|_| ()),
                _ = tokio::signal::ctrl_c() => Ok(()),
            }
        }
        Command::Actions {
            format,
            timeout,
            output,
        } => {
            let actions = game.wait_for_actions(Duration::from_secs(timeout)).await?;
            let text = format_actions(&actions, format);
            match output {
                Some(path) => {
                    std::fs::write(&path, text)?;
                    tracing::info!(path = %path.display(), actions = actions.len(), "wrote action list");
                }
                None => print!("{text}"),
            }
            Ok(())
        }
    }
}
