//! `sc-bridge setup`: asks for the settings, tests the broker, writes the `.env` and, on
//! Windows, can install the service. `--unattended` takes the answers from `SCB_SETUP_*`
//! variables instead (the Windows installer uses it, so no secret is on its command line).

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use clap::Args;
use dialoguer::{Confirm, Input, Password};
use sc_telemetry_bridge::{
    Error,
    config::{PASSPHRASE_ENV, parse_base_topic},
    setup::{set_values, test_broker},
};
use sc_telemetry_client::Passphrase;

const HOST: &str = "SCB_MQTT_HOST";
const PORT: &str = "SCB_MQTT_PORT";
const USERNAME: &str = "SCB_MQTT_USERNAME";
const PASSWORD: &str = "SCB_MQTT_PASSWORD";
const BASE: &str = "SCB_MQTT_BASE_TOPIC";
const CLIENT_ID: &str = "SCB_MQTT_CLIENT_ID";
const COMMANDS: &str = "SCB_ENABLE_COMMANDS";
/// Prefix of the unattended answers: `SCB_SETUP_MQTT_HOST` answers `SCB_MQTT_HOST`.
const UNATTENDED_PREFIX: &str = "SCB_SETUP_";
const BROKER_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Args)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent command-line flags, not a state machine"
)]
pub struct SetupArgs {
    /// The `.env` to write. Default: the one next to this executable (with `--service`, the
    /// service's own, in `%ProgramData%\sc-bridge`).
    #[arg(long)]
    env: Option<PathBuf>,
    /// Then install (or update) and start the Windows service with these settings.
    #[cfg(windows)]
    #[arg(long, conflicts_with = "env")]
    service: bool,
    /// Take the answers from `SCB_SETUP_*` variables instead of asking (for the installer).
    /// A missing or empty answer keeps the current value, or the default.
    #[arg(long, hide = true)]
    unattended: bool,
    /// Only test the broker with the answers; write nothing.
    #[arg(long, hide = true)]
    test_only: bool,
    /// Wait for Enter before exiting, for a shortcut that opens its own window.
    #[arg(long, hide = true)]
    pause: bool,
}

/// What the player answers. `None` for a secret keeps the current one.
struct Answers {
    host: String,
    port: u16,
    username: String,
    password: Option<String>,
    passphrase: Option<String>,
    base: String,
    commands: bool,
}

impl Answers {
    /// The pairs to write into the `.env`.
    fn pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = vec![
            (HOST, self.host.clone()),
            (PORT, self.port.to_string()),
            (USERNAME, self.username.clone()),
            (BASE, self.base.clone()),
            (COMMANDS, self.commands.to_string()),
        ];
        if let Some(password) = &self.password {
            pairs.push((PASSWORD, password.clone()));
        }
        if let Some(passphrase) = &self.passphrase {
            pairs.push((PASSPHRASE_ENV, passphrase.clone()));
        }
        pairs
    }
}

fn error(message: impl Into<String>) -> Error {
    Error::Io(io::Error::other(message.into()))
}

/// The settings already in the `.env`, if it exists and can be read.
fn current_values(env: &Path) -> HashMap<String, String> {
    dotenvy::from_path_iter(env)
        .map(|iter| iter.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

fn default_env(#[cfg_attr(not(windows), allow(unused_variables))] service: bool) -> PathBuf {
    #[cfg(windows)]
    if service {
        return crate::service::home().join(".env");
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(".env")))
        .unwrap_or_else(|| PathBuf::from(".env"))
}

fn check_passphrase(raw: &str) -> Result<(), String> {
    Passphrase::parse(raw)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn check_port(raw: &str) -> Result<u16, String> {
    match raw.trim().parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(format!("`{raw}` is not a port number")),
    }
}

fn is_true(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// The answers from `SCB_SETUP_*`, falling back to the current settings and the defaults.
fn unattended(current: &HashMap<String, String>) -> Result<Answers, Error> {
    let get = |key: &str, default: &str| {
        let suffix = key.trim_start_matches("SCB_");
        std::env::var(format!("{UNATTENDED_PREFIX}{suffix}"))
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| current.get(key).cloned().filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| default.to_owned())
    };
    let secret = |key: &str| {
        let suffix = key.trim_start_matches("SCB_");
        std::env::var(format!("{UNATTENDED_PREFIX}{suffix}"))
            .ok()
            .filter(|v| !v.is_empty())
    };
    let host = get(HOST, "localhost").trim().to_owned();
    if host.is_empty() {
        return Err(error("the broker host is empty"));
    }
    let passphrase = secret(PASSPHRASE_ENV);
    if let Some(passphrase) = &passphrase {
        check_passphrase(passphrase).map_err(error)?;
    }
    Ok(Answers {
        host,
        port: check_port(&get(PORT, "1883")).map_err(error)?,
        username: get(USERNAME, "").trim().to_owned(),
        password: secret(PASSWORD),
        passphrase,
        base: parse_base_topic(&get(BASE, "sc")).map_err(error)?,
        commands: is_true(&get(COMMANDS, "false")),
    })
}

fn prompt_error(error: dialoguer::Error) -> Error {
    match error {
        dialoguer::Error::IO(error) => Error::Io(error),
    }
}

/// Asks for every setting, offering the current one (or the default) as the answer.
fn ask(current: &HashMap<String, String>) -> Result<Answers, Error> {
    let value = |key: &str, default: &str| {
        current
            .get(key)
            .filter(|v| !v.is_empty())
            .cloned()
            .unwrap_or_else(|| default.to_owned())
    };
    let has = |key: &str| current.get(key).is_some_and(|v| !v.is_empty());

    println!("\nMQTT broker");
    let host: String = Input::new()
        .with_prompt("  Host")
        .default(value(HOST, "localhost"))
        .validate_with(|h: &String| {
            if h.trim().is_empty() {
                Err("the host is empty")
            } else {
                Ok(())
            }
        })
        .interact_text()
        .map_err(prompt_error)?;
    let port: String = Input::new()
        .with_prompt("  Port")
        .default(value(PORT, "1883"))
        .validate_with(|p: &String| check_port(p).map(|_| ()))
        .interact_text()
        .map_err(prompt_error)?;
    let username: String = Input::new()
        .with_prompt("  Username (empty for none)")
        .default(value(USERNAME, ""))
        .allow_empty(true)
        .interact_text()
        .map_err(prompt_error)?;
    let password = if username.trim().is_empty() {
        None
    } else {
        let prompt = if has(PASSWORD) {
            "  Password (empty keeps the current one)"
        } else {
            "  Password"
        };
        let password = Password::new()
            .with_prompt(prompt)
            .allow_empty_password(true)
            .interact()
            .map_err(prompt_error)?;
        (!password.is_empty() || !has(PASSWORD)).then_some(password)
    };
    let base: String = Input::new()
        .with_prompt("  Base topic")
        .default(value(BASE, "sc"))
        .validate_with(|b: &String| parse_base_topic(b).map(|_| ()))
        .interact_text()
        .map_err(prompt_error)?;

    println!("\nStar Citizen");
    println!(
        "  The passphrase is under Options > Comms, FOIP, VR & Head Tracking >\n  \
         Game Telemetry Passphrase."
    );
    let prompt = if has(PASSPHRASE_ENV) {
        "  Game telemetry passphrase (empty keeps the current one)"
    } else {
        "  Game telemetry passphrase"
    };
    let passphrase = Password::new()
        .with_prompt(prompt)
        .allow_empty_password(true)
        .validate_with(|p: &String| {
            if p.is_empty() {
                Ok(())
            } else {
                check_passphrase(p)
            }
        })
        .interact()
        .map_err(prompt_error)?;
    let commands = Confirm::new()
        .with_prompt(
            "  Accept commands from MQTT (buttons on a display or in Home Assistant)? \
             Also needs trigger actions enabled in the game",
        )
        .default(value(COMMANDS, "false").parse().unwrap_or(false))
        .interact()
        .map_err(prompt_error)?;

    Ok(Answers {
        host: host.trim().to_owned(),
        port: check_port(&port).map_err(error)?,
        username: username.trim().to_owned(),
        password,
        passphrase: (!passphrase.is_empty()).then_some(passphrase),
        base,
        commands,
    })
}

async fn test(answers: &Answers, current: &HashMap<String, String>) -> Result<(), String> {
    let password = answers
        .password
        .clone()
        .or_else(|| current.get(PASSWORD).cloned());
    let client_id = current
        .get(CLIENT_ID)
        .filter(|c| !c.is_empty())
        .map_or("sc-bridge", String::as_str);
    test_broker(
        &answers.host,
        answers.port,
        Some(answers.username.as_str()),
        password.as_deref(),
        client_id,
        BROKER_TIMEOUT,
    )
    .await
    .map_err(|e| e.to_string())
}

/// Writes the answers into the `.env`, keeping its other lines; starts from the example file
/// when there is none.
fn write(env: &Path, answers: &Answers, protect: bool) -> Result<(), Error> {
    let text = match fs::read_to_string(env) {
        Ok(text) if !text.trim().is_empty() => text,
        Ok(_) => include_str!("../.env.example").to_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => include_str!("../.env.example").to_owned(),
        Err(e) => return Err(access_hint(env, &e)),
    };
    let pairs = answers.pairs();
    let text = set_values(&text, pairs.iter().map(|(k, v)| (*k, v.as_str())));
    if let Some(dir) = env.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| access_hint(env, &e))?;
    }
    #[cfg(windows)]
    if protect {
        crate::service::protect_env(env).map_err(|e| access_hint(env, &e))?;
    }
    #[cfg(not(windows))]
    let _ = protect;
    fs::write(env, text).map_err(|e| access_hint(env, &e))?;
    Ok(())
}

fn access_hint(env: &Path, error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::PermissionDenied {
        let hint = if cfg!(windows) {
            "permission denied; run setup from an administrator prompt"
        } else {
            "permission denied; run setup as a user who can write it"
        };
        error_at(env, hint)
    } else {
        error_at(env, &error.to_string())
    }
}

fn error_at(env: &Path, message: &str) -> Error {
    error(format!("{}: {message}", env.display()))
}

/// The editor for the `.env`: Notepad on Windows; `$VISUAL`, `$EDITOR`, then nano or vi
/// elsewhere.
fn editor() -> Option<String> {
    if cfg!(windows) {
        return Some("notepad.exe".into());
    }
    ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|var| std::env::var(var).ok().filter(|v| !v.trim().is_empty()))
        .or_else(|| {
            ["nano", "vi"]
                .iter()
                .find(|e| {
                    std::process::Command::new("sh")
                        .args(["-c", &format!("command -v {e}")])
                        .stdout(std::process::Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success())
                })
                .map(|e| (*e).to_owned())
        })
}

/// Offers to open the `.env` for the settings the setup does not ask about (published fields,
/// refresh rate, Home Assistant discovery, log folder...), and waits for the editor to close.
fn offer_editor(env: &Path) -> Result<(), Error> {
    let open = Confirm::new()
        .with_prompt(
            "Open the .env to change other settings (fields, refresh rate, Home Assistant \
             discovery, ...)?",
        )
        .default(false)
        .interact()
        .map_err(prompt_error)?;
    if !open {
        return Ok(());
    }
    let Some(editor) = editor() else {
        println!("No editor found; edit {} by hand.", env.display());
        return Ok(());
    };
    // $EDITOR may carry arguments ("code --wait").
    let mut parts = editor.split_whitespace();
    let program = parts.next().unwrap_or("notepad.exe");
    let status = std::process::Command::new(program)
        .args(parts)
        .arg(env)
        .status();
    match status {
        Ok(_) => println!("Closed the editor."),
        Err(e) => println!(
            "Cannot start {program}: {e}; edit {} by hand.",
            env.display()
        ),
    }
    Ok(())
}

fn pause() {
    println!("\nPress Enter to close.");
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
}

pub async fn run(args: SetupArgs) -> Result<(), Error> {
    let result = setup(&args).await;
    if args.pause {
        if let Err(error) = &result {
            println!("\nSetup failed: {error}");
        }
        pause();
    }
    result
}

async fn setup(args: &SetupArgs) -> Result<(), Error> {
    #[cfg(windows)]
    let service = args.service;
    #[cfg(not(windows))]
    let service = false;
    let env = args.env.clone().unwrap_or_else(|| default_env(service));
    // The service's .env is admin-only: without the rights, stop before asking anything
    // rather than offering blank answers and failing at the end.
    if !args.test_only && env.exists() {
        fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&env)
            .map_err(|e| access_hint(&env, &e))?;
    }
    let current = current_values(&env);

    let answers = if args.unattended {
        let answers = unattended(&current)?;
        if args.test_only {
            // The installer shows this line as it is.
            return match test(&answers, &current).await {
                Ok(()) => {
                    println!("Connected to the broker.");
                    Ok(())
                }
                Err(message) => {
                    // Only this line, not the error log as well: the installer shows it.
                    println!("{message}");
                    let _ = io::Write::flush(&mut io::stdout());
                    std::process::exit(1);
                }
            };
        }
        answers
    } else {
        println!("sc-bridge setup: writes {}", env.display());
        loop {
            let answers = ask(&current)?;
            println!(
                "\nTesting the broker at {}:{}...",
                answers.host, answers.port
            );
            match test(&answers, &current).await {
                Ok(()) => {
                    println!("  Connected.");
                    break answers;
                }
                Err(message) => {
                    println!("  {message}");
                    let again = Confirm::new()
                        .with_prompt("Change the settings?")
                        .default(true)
                        .interact()
                        .map_err(prompt_error)?;
                    if !again {
                        break answers;
                    }
                }
            }
        }
    };
    if args.test_only {
        return Ok(());
    }

    #[cfg(windows)]
    if service {
        crate::service::secure_home().map_err(|e| access_hint(&env, &e))?;
    }
    write(&env, &answers, service)?;
    println!("Saved {}", env.display());
    if !args.unattended {
        offer_editor(&env)?;
    }

    #[cfg(windows)]
    if service {
        crate::service::install().map_err(|e| error(e.to_string()))?;
        println!("The service sc-bridge is running. It waits for the game.");
        return Ok(());
    }
    if !args.unattended {
        println!("Start the bridge with `sc-bridge run`.");
    }
    Ok(())
}
