//! Windows service: `sc-bridge service install` and `sc-bridge service uninstall`.
//!
//! The service runs `sc-bridge run` as `NT AUTHORITY\LocalService`, not as `LocalSystem`: the
//! bridge reads JSON from the network and needs no privilege. Its home is
//! `%ProgramData%\sc-bridge`: a copy of the executable, the `.env` and `logs\`. LocalService
//! cannot read a user's profile (where a download usually sits), hence the copy. The `.env` holds
//! the game passphrase and the broker password, so `install` restricts it to LocalService and
//! administrators.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use windows_service::{
    define_windows_service,
    service::{
        ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
        ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
        ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

/// The service name, as `sc.exe` and `services.msc` show it.
pub const SERVICE_NAME: &str = "sc-bridge";
const DISPLAY_NAME: &str = "Star Citizen Telemetry Bridge";
const DESCRIPTION: &str = "Publishes Star Citizen game telemetry to MQTT (sc-telemetry-bridge).";
const ACCOUNT: &str = r"NT AUTHORITY\LocalService";
/// Well-known SIDs for `icacls`: LocalService, LocalSystem, Administrators, Users.
const LOCAL_SERVICE_SID: &str = "*S-1-5-19";
const SYSTEM_SID: &str = "*S-1-5-18";
const ADMINISTRATORS_SID: &str = "*S-1-5-32-544";
const USERS_SID: &str = "*S-1-5-32-545";
const SERVICE_TYPE: ServiceType = ServiceType::OWN_PROCESS;
const EXE_NAME: &str = "sc-bridge.exe";

/// `%ProgramData%\sc-bridge`: the service's executable, `.env` and `logs\`.
#[must_use]
pub fn home() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from)
        .join("sc-bridge")
}

/// The service's log directory.
#[must_use]
pub fn log_dir() -> PathBuf {
    home().join("logs")
}

/// Whether the service manager launched this process (`sc-bridge.exe service run`).
#[must_use]
pub fn is_service_launch() -> bool {
    let mut args = std::env::args_os().skip(1);
    args.next().is_some_and(|a| a == "service") && args.next().is_some_and(|a| a == "run")
}

fn winapi(error: io::Error) -> windows_service::Error {
    windows_service::Error::Winapi(error)
}

fn icacls(path: &Path, args: &[&str]) -> io::Result<()> {
    let status = std::process::Command::new("icacls")
        .arg(path)
        .args(args)
        .stdout(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "icacls {} failed: {status}",
            path.display()
        )))
    }
}

/// Creates `%ProgramData%\sc-bridge` and `logs\`, and locks the folder down.
///
/// `%ProgramData%` lets every user create files in a new folder, so a user could plant a DLL
/// next to the service's executable. The folder gets its own ACL instead: administrators and
/// SYSTEM change it, the service and users only read it (users can read the logs). The service
/// may also write `logs\`.
///
/// # Errors
///
/// Fails when a folder cannot be created or `icacls` fails (no administrator rights).
pub fn secure_home() -> io::Result<()> {
    let home = home();
    let logs = log_dir();
    fs::create_dir_all(&logs)?;
    icacls(
        &home,
        &[
            "/inheritance:r",
            "/grant:r",
            &format!("{SYSTEM_SID}:(OI)(CI)F"),
            &format!("{ADMINISTRATORS_SID}:(OI)(CI)F"),
            &format!("{LOCAL_SERVICE_SID}:(OI)(CI)RX"),
            &format!("{USERS_SID}:(OI)(CI)RX"),
        ],
    )?;
    icacls(
        &logs,
        &["/grant", &format!("{LOCAL_SERVICE_SID}:(OI)(CI)M")],
    )
}

/// Restricts a `.env` to the service account (read) and administrators: it holds the
/// passphrase and the broker password. Creates the file, empty, if it does not exist, so that
/// content written afterwards is never readable by others.
///
/// # Errors
///
/// Fails when the file cannot be created or `icacls` fails.
pub fn protect_env(env: &Path) -> io::Result<()> {
    if !env.exists() {
        fs::write(env, "")?;
    }
    icacls(
        env,
        &[
            "/inheritance:r",
            "/grant:r",
            &format!("{LOCAL_SERVICE_SID}:R"),
            &format!("{SYSTEM_SID}:F"),
            &format!("{ADMINISTRATORS_SID}:F"),
        ],
    )
}

/// Prepares `%ProgramData%\sc-bridge` and returns the path of the executable copy.
fn prepare_home() -> io::Result<PathBuf> {
    secure_home()?;
    let home = home();

    let exe = home.join(EXE_NAME);
    let current = std::env::current_exe()?;
    if !same_file(&current, &exe) {
        fs::copy(&current, &exe)?;
        tracing::info!(path = %exe.display(), "copied the executable");
    }

    let env = home.join(".env");
    let has_settings = fs::metadata(&env).is_ok_and(|m| m.len() > 0);
    if has_settings {
        tracing::info!(path = %env.display(), "keeping the existing .env");
    } else {
        let source = [
            Some(PathBuf::from(".env")),
            current.parent().map(|d| d.join(".env")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.is_file() && !same_file(p, &env));
        protect_env(&env)?;
        if let Some(source) = source {
            fs::write(&env, fs::read(&source)?)?;
            tracing::info!(from = %source.display(), to = %env.display(), "copied .env");
        } else {
            fs::write(&env, include_str!("../.env.example"))?;
            tracing::warn!(
                path = %env.display(),
                "no .env found: wrote the example; run `sc-bridge setup --service`"
            );
        }
    }
    protect_env(&env)?;
    Ok(exe)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn wait_for(service: &windows_service::service::Service, state: ServiceState) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        match service.query_status() {
            Ok(status) if status.current_state == state => return,
            Ok(_) => thread::sleep(Duration::from_millis(250)),
            Err(_) => return,
        }
    }
}

/// Installs (or updates) and starts the service. Needs an administrator prompt.
///
/// # Errors
///
/// Fails without administrator rights, or when a file or service call fails.
pub fn install() -> windows_service::Result<()> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let access = ServiceAccess::QUERY_STATUS
        | ServiceAccess::CHANGE_CONFIG
        | ServiceAccess::START
        | ServiceAccess::STOP;

    // An update: stop the running copy first, so its executable can be replaced.
    let existing = manager.open_service(SERVICE_NAME, access).ok();
    if let Some(service) = &existing
        && service.query_status()?.current_state != ServiceState::Stopped
    {
        tracing::info!("stopping the running service");
        let _ = service.stop();
        wait_for(service, ServiceState::Stopped);
    }

    let exe = prepare_home().map_err(winapi)?;
    let info = ServiceInfo {
        name: SERVICE_NAME.into(),
        display_name: DISPLAY_NAME.into(),
        service_type: SERVICE_TYPE,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec!["service".into(), "run".into()],
        dependencies: vec![],
        account_name: Some(ACCOUNT.into()),
        account_password: None,
    };
    let service = if let Some(service) = existing {
        service.change_config(&info)?;
        tracing::info!("updated the service");
        service
    } else {
        let service = manager.create_service(&info, access)?;
        tracing::info!("created the service");
        service
    };
    service.set_description(DESCRIPTION)?;
    // Restart after a crash or an error exit: 10 s, 30 s, then 60 s; the count resets daily.
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(24 * 3600)),
        reboot_msg: None,
        command: None,
        actions: Some(
            [10, 30, 60]
                .map(|secs| ServiceAction {
                    action_type: ServiceActionType::Restart,
                    delay: Duration::from_secs(secs),
                })
                .to_vec(),
        ),
    })?;
    service.set_failure_actions_on_non_crash_failures(true)?;
    service.start::<&str>(&[])?;
    tracing::info!(
        config = %home().join(".env").display(),
        logs = %log_dir().display(),
        "service {SERVICE_NAME} started"
    );
    Ok(())
}

/// Stops and removes the service. `%ProgramData%\sc-bridge` stays (config and logs).
///
/// # Errors
///
/// Fails without administrator rights, or when the service does not exist.
pub fn uninstall() -> windows_service::Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(
        SERVICE_NAME,
        ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE,
    )?;
    if service.query_status()?.current_state != ServiceState::Stopped {
        let _ = service.stop();
        wait_for(&service, ServiceState::Stopped);
    }
    service.delete()?;
    tracing::info!(
        kept = %home().display(),
        "service {SERVICE_NAME} removed; delete the folder to remove its config and logs"
    );
    Ok(())
}

define_windows_service!(ffi_service_main, service_main);

/// Hands the process to the service manager, which calls [`service_main`].
pub fn dispatch() -> ExitCode {
    match service_dispatcher::start(SERVICE_NAME, ffi_service_main) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // ERROR_FAILED_SERVICE_CONTROLLER_CONNECT: started from a console.
            tracing::error!(
                "{error}: `service run` is for the service manager; use `sc-bridge run`"
            );
            ExitCode::FAILURE
        }
    }
}

fn status(state: ServiceState, exit_code: u32) -> ServiceStatus {
    ServiceStatus {
        service_type: SERVICE_TYPE,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: ServiceExitCode::ServiceSpecific(exit_code),
        checkpoint: 0,
        wait_hint: Duration::from_secs(5),
        process_id: None,
    }
}

fn service_main(_arguments: Vec<OsString>) {
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let stop_tx = Mutex::new(Some(stop_tx));
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            if let Some(tx) = stop_tx.lock().ok().and_then(|mut tx| tx.take()) {
                let _ = tx.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let handle = match service_control_handler::register(SERVICE_NAME, handler) {
        Ok(handle) => handle,
        Err(error) => {
            tracing::error!("cannot register the service control handler: {error}");
            return;
        }
    };
    let _ = handle.set_service_status(status(ServiceState::Running, 0));
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "service started");

    let shutdown = async {
        let _ = stop_rx.await;
        tracing::info!("service stop requested");
    };
    let code = match crate::run_bridge_from_env(shutdown) {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!("{error}");
            1
        }
    };
    let _ = handle.set_service_status(status(ServiceState::Stopped, code));
}
