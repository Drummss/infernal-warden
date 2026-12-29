//! The collector as a Windows service: recording from the moment Windows starts it until
//! Windows stops it or shuts down. A service has no terminal, so what goes wrong is added
//! to `collector.log` beside the history.

// `define_windows_service!` writes the function Windows calls, which reads the raw
// arguments Windows passes.
#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::Write,
    sync::mpsc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use infernal_install::SERVICE;
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

use crate::record::{self, Options};

define_windows_service!(ffi_service_main, service_main);

/// Hands this process to Windows' service manager, which calls [`service_main`]. Returns
/// when the service has stopped, and fails at once when Windows didn't start this process
/// as a service.
pub fn run() -> Result<()> {
    service_dispatcher::start(SERVICE, ffi_service_main)
        .context("running as a service, which only Windows can start")
}

fn service_main(_arguments: Vec<OsString>) {
    if let Err(error) = serve() {
        log(&format!("{error:#}"));
    }
}

fn serve() -> Result<()> {
    let (stop, stopped) = mpsc::channel();
    let status = service_control_handler::register(SERVICE, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })
    .context("registering with Windows' service manager")?;
    let report = |state, accepted, exit| {
        status
            .set_service_status(ServiceStatus {
                service_type: ServiceType::OWN_PROCESS,
                current_state: state,
                controls_accepted: accepted,
                exit_code: ServiceExitCode::Win32(exit),
                checkpoint: 0,
                wait_hint: Duration::default(),
                process_id: None,
            })
            .context("telling Windows how the service is doing")
    };
    report(
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        0,
    )?;
    let recorded = infernal_store::default_path().and_then(|database| {
        record::record(
            &Options {
                database,
                seconds: None,
                print: false,
                loopback: false,
                summary: false,
            },
            &stopped,
        )
    });
    // Windows restarts nothing by itself, so a failed recording shows as a stopped
    // service with an error, and the log says why.
    report(
        ServiceState::Stopped,
        ServiceControlAccept::empty(),
        u32::from(recorded.is_err()),
    )?;
    recorded
}

/// Adds `message` to the log, with the time in seconds since 1970. A log that can't be
/// written has nowhere to say so.
fn log(message: &str) {
    let Ok(database) = infernal_store::default_path() else {
        return;
    };
    let path = database.with_file_name("collector.log");
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{at} {message}");
    }
}
