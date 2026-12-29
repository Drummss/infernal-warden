//! The collector's Windows service: asking how it is doing, which anyone may, and
//! registering, starting, stopping and removing it, which need administrator rights.

use std::{
    ffi::OsString,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use windows_service::{
    service::{
        Service, ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType,
        ServiceState as Reported, ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

use crate::{SERVICE, SERVICE_ARGUMENT, SERVICE_TITLE};

/// What Windows says when asked for a service it doesn't have.
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
/// What Windows says when asked to stop a service that isn't running.
const ERROR_SERVICE_NOT_ACTIVE: i32 = 1062;
/// How long a start or stop may take before it counts as failed.
const PATIENCE: Duration = Duration::from_secs(20);

/// How the service is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    /// Windows has no such service.
    Missing,
    Stopped,
    Starting,
    Running,
    Stopping,
    /// Windows wouldn't say.
    Unknown,
}

/// How the service is doing. Needs no rights.
pub fn state() -> ServiceState {
    match open(ServiceManagerAccess::CONNECT, ServiceAccess::QUERY_STATUS) {
        Ok(Some(service)) => query(&service).unwrap_or(ServiceState::Unknown),
        Ok(None) => ServiceState::Missing,
        Err(_) => ServiceState::Unknown,
    }
}

fn query(service: &Service) -> Result<ServiceState> {
    Ok(match service.query_status()?.current_state {
        Reported::Stopped => ServiceState::Stopped,
        Reported::StartPending | Reported::ContinuePending => ServiceState::Starting,
        Reported::Running => ServiceState::Running,
        Reported::StopPending | Reported::PausePending | Reported::Paused => ServiceState::Stopping,
    })
}

/// The service opened for `access`, or `None` if Windows has no such service.
fn open(manager: ServiceManagerAccess, access: ServiceAccess) -> Result<Option<Service>> {
    let manager = ServiceManager::local_computer(None::<&str>, manager)
        .context("Cannot reach Windows' service manager")?;
    match manager.open_service(SERVICE, access) {
        Ok(service) => Ok(Some(service)),
        Err(error) if code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
        Err(error) => Err(error).context("Cannot open the collector's service"),
    }
}

/// Windows' number for `error`, when it came from Windows.
fn code(error: &windows_service::Error) -> Option<i32> {
    match error {
        windows_service::Error::Winapi(error) => error.raw_os_error(),
        _ => None,
    }
}

/// Whether this process may change services, which takes administrator rights.
pub(crate) fn may_change() -> bool {
    ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CREATE_SERVICE).is_ok()
}

/// Registers the service to run `exe` from boot as the system, or points the service
/// already registered at it.
pub fn register(exe: &Path) -> Result<()> {
    let info = ServiceInfo {
        name: OsString::from(SERVICE),
        display_name: OsString::from(SERVICE_TITLE),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.to_path_buf(),
        launch_arguments: vec![OsString::from(SERVICE_ARGUMENT)],
        dependencies: Vec::new(),
        // The system account, which may start a trace session.
        account_name: None,
        account_password: None,
    };
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_STATUS;
    let service = match open(ServiceManagerAccess::CONNECT, access)? {
        Some(service) => {
            service
                .change_config(&info)
                .context("Cannot update the collector's service")?;
            service
        }
        None => ServiceManager::local_computer(
            None::<&str>,
            ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
        )
        .context("Cannot reach Windows' service manager")?
        .create_service(&info, access)
        .context("Cannot register the collector's service")?,
    };
    service
        .set_description("Records which programs use the network, and where their traffic goes.")
        .context("Cannot describe the collector's service")?;
    Ok(())
}

/// Starts the service and waits until it runs. Does nothing if it runs already.
pub fn start() -> Result<()> {
    let access = ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let Some(service) = open(ServiceManagerAccess::CONNECT, access)? else {
        bail!("The collector's service isn't installed");
    };
    if query(&service)? == ServiceState::Stopped {
        service
            .start::<&str>(&[])
            .context("Cannot start the collector's service")?;
    }
    wait_for(&service, ServiceState::Running).context(
        "The collector's service didn't start. Its log, collector.log beside the history, \
         says why",
    )
}

/// Stops the service and waits until it has. Does nothing if there is none or it is stopped.
pub fn stop() -> Result<()> {
    let access = ServiceAccess::STOP | ServiceAccess::QUERY_STATUS;
    let Some(service) = open(ServiceManagerAccess::CONNECT, access)? else {
        return Ok(());
    };
    match service.stop() {
        Ok(_) => {}
        Err(error) if code(&error) == Some(ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
        Err(error) => return Err(error).context("Cannot stop the collector's service"),
    }
    wait_for(&service, ServiceState::Stopped).context("The collector's service didn't stop")
}

/// Stops the service and takes it out of Windows' list. Does nothing if there is none.
pub fn remove() -> Result<()> {
    stop()?;
    if let Some(service) = open(ServiceManagerAccess::CONNECT, ServiceAccess::DELETE)? {
        service
            .delete()
            .context("Cannot remove the collector's service")?;
    }
    Ok(())
}

fn wait_for(service: &Service, wanted: ServiceState) -> Result<()> {
    let started = Instant::now();
    loop {
        let state = query(service)?;
        if state == wanted {
            return Ok(());
        }
        // A service that went back to stopped while starting has failed.
        if wanted == ServiceState::Running && state == ServiceState::Stopped {
            bail!("it stopped again");
        }
        if started.elapsed() > PATIENCE {
            bail!(
                "it was still {state:?} after {} seconds",
                PATIENCE.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asking needs no rights, so this runs anywhere; what it answers depends on the
    /// computer.
    #[test]
    fn anyone_may_ask_how_the_service_is_doing() {
        assert_ne!(state(), ServiceState::Unknown);
    }
}
