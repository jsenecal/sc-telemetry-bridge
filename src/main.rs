//! `sc-bridge`: bridge between the Star Citizen Game Telemetry API and MQTT.

#[cfg(windows)]
mod service;
mod wizard;

use std::{
    io,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{Args, Parser, Subcommand};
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
    logfile::{self, SizeRotatingFile, remove_daily_files},
    mqtt::MqttSettings,
};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{EnvFilter, Layer, layer::SubscriberExt, util::SubscriberInitExt};

/// Star Citizen Game Telemetry API to MQTT bridge.
///
/// Settings come from flags, the environment, or a `.env` file in the working directory or next
/// to the executable. The game passphrase (`SCB_PASSPHRASE`) and the broker password
/// (`SCB_MQTT_PASSWORD`) are read only from the environment or `.env`, never from a flag.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(flatten)]
    game: GameArgs,

    /// Also write logs to files in this directory (10 MiB each, the last 5 kept).
    #[arg(long, env = "SCB_LOG_DIR", global = true)]
    log_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the bridge: publish game telemetry to MQTT.
    Run(RunArgs),
    /// Play a scripted lap (on foot, flight, quantum jump, fight, landing, drive) into MQTT,
    /// without the game: for trying displays and Home Assistant.
    Demo(RunArgs),
    /// Ask for the broker and the game passphrase, test the broker and write the `.env`.
    Setup(wizard::SetupArgs),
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
        output: Option<PathBuf>,
    },
    /// Install or remove the Windows service (from an administrator prompt).
    #[cfg(windows)]
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[cfg(windows)]
#[derive(Debug, Subcommand)]
enum ServiceAction {
    /// Install (or update) and start the service. Copies this executable and the `.env` to
    /// `%ProgramData%\sc-bridge`; logs go to its `logs` folder.
    Install,
    /// Stop and remove the service. Keeps `%ProgramData%\sc-bridge`.
    Uninstall,
}

#[derive(Debug, Args)]
struct RunArgs {
    #[command(flatten)]
    mqtt: MqttArgs,
    #[command(flatten)]
    publish: PublishArgs,
}

/// `sc-bridge run` configured from the environment alone (the Windows service).
#[cfg(windows)]
#[derive(Debug, Parser)]
struct EnvOnly {
    #[command(flatten)]
    game: GameArgs,
    #[command(flatten)]
    run: RunArgs,
}

fn main() -> ExitCode {
    #[cfg(windows)]
    if service::is_service_launch() {
        let home = service::home();
        let _ = dotenvy::from_path(home.join(".env"));
        let _guard = init_logging(Some(&service::log_dir()));
        return service::dispatch();
    }

    load_env();
    let cli = Cli::parse();
    let _guard = init_logging(cli.log_dir.as_deref());
    let result = match runtime() {
        Ok(runtime) => runtime.block_on(run(cli)),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // `sc-bridge dump | head` closes the pipe early; that is not an error.
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// `.env` from the working directory, then from next to the executable. A variable already set
/// wins over both, and the first file over the second. A missing file is fine.
fn load_env() {
    let _ = dotenvy::dotenv();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_owned))
    {
        let _ = dotenvy::from_path(dir.join(".env"));
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, Error> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}

/// Logs to stderr (`RUST_LOG`, default `info`), and to size-rotated files in `log_dir` if given.
fn init_logging(log_dir: Option<&Path>) -> Option<WorkerGuard> {
    let filter = || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_filter(filter());
    let mut problem = None;
    let (file, guard) = match log_dir.map(|dir| {
        remove_daily_files(dir, "sc-bridge");
        SizeRotatingFile::new(dir, "sc-bridge", logfile::MAX_BYTES, logfile::KEEP)
    }) {
        Some(Ok(appender)) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter());
            (Some(layer), Some(guard))
        }
        Some(Err(error)) => {
            problem = Some(error);
            (None, None)
        }
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(stderr)
        .with(file)
        .init();
    if let Some(error) = problem {
        tracing::warn!("cannot write logs to files: {error}");
    }
    guard
}

fn connect_game(game: &GameArgs) -> Result<Game, Error> {
    let passphrase = passphrase_from_env()?;
    if passphrase.is_none() {
        tracing::warn!("{PASSPHRASE_ENV} is not set; the game will refuse the connection");
    }
    Ok(Game::connect(&game.game_addr, passphrase))
}

async fn run_bridge(
    game_args: &GameArgs,
    args: RunArgs,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let game = connect_game(game_args)?;
    run_bridge_with(game, &game_args.game_addr, args, shutdown).await
}

async fn run_bridge_with(
    mut game: Game,
    game_addr: &str,
    args: RunArgs,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let RunArgs { mqtt, publish } = args;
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
        game = game_addr,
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
        refresh_rate: publish.refresh_rate,
    };
    bridge::run(&mut game, &settings, options, shutdown).await
}

/// The bridge with settings from the environment only, until `shutdown`; used by the service.
#[cfg(windows)]
fn run_bridge_from_env(shutdown: impl Future<Output = ()>) -> Result<(), Error> {
    let cli =
        EnvOnly::try_parse_from(["sc-bridge"]).map_err(|e| io::Error::other(e.to_string()))?;
    runtime()?.block_on(run_bridge(&cli.game, cli.run, shutdown))
}

async fn run(cli: Cli) -> Result<(), Error> {
    match cli.command {
        Command::Run(args) => {
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
                tracing::info!("shutting down");
            };
            run_bridge(&cli.game, args, shutdown).await
        }
        Command::Setup(args) => wizard::run(args).await,
        Command::Demo(args) => {
            let mock = sc_telemetry_bridge::demo::start().await;
            let addr = mock.addr().to_string();
            tracing::info!(
                lap_secs = sc_telemetry_bridge::demo::LAP_SECS,
                "demo: scripted laps from a mock game at {addr}; nothing reaches the real game"
            );
            let passphrase =
                sc_telemetry_client::Passphrase::parse(sc_telemetry_bridge::demo::PASSPHRASE)?;
            let game = Game::connect(&addr, passphrase);
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
                tracing::info!("shutting down");
            };
            let result = run_bridge_with(game, &addr, args, shutdown).await;
            mock.shutdown().await;
            result
        }
        #[cfg(windows)]
        Command::Service { action } => {
            let result = match action {
                ServiceAction::Install => service::install(),
                ServiceAction::Uninstall => service::uninstall(),
            };
            result.map_err(|e| Error::Io(io::Error::other(e.to_string())))
        }
        Command::Dump { count, compact } => {
            let mut game = connect_game(&cli.game)?;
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
            let mut game = connect_game(&cli.game)?;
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
