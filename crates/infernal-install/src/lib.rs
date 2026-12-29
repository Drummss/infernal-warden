//! Installs the warden's programs for the whole computer, and reports what is installed.
//!
//! There are two components. The collector is a Windows service that records from boot,
//! whoever is signed in. The viewer is the window, with a Start Menu shortcut. Both go in
//! one folder under Program Files, which only administrators can write to, so nobody
//! without those rights can swap the program the service runs. Either one installed puts
//! an entry in Settings > Apps.
//!
//! [`firewall`] keeps chosen programs off the network with Windows Firewall rules.
//!
//! Reading what is installed ([`status`]) needs no rights. Changing it ([`setup::run`]),
//! or replacing it with a downloaded release ([`update::apply`]), needs administrator
//! rights, which [`elevate`] asks Windows for.

#[cfg(windows)]
mod elevation;
#[cfg(windows)]
mod files;
#[cfg(windows)]
pub mod firewall;
#[cfg(windows)]
pub mod service;
#[cfg(windows)]
pub mod setup;
#[cfg(windows)]
pub mod update;
mod versions;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

#[cfg(windows)]
pub use elevation::{elevate, is_elevated, start as start_elevated};

/// The name in the Start Menu and in Settings > Apps, and of the install folder.
pub const NAME: &str = "Infernal Warden";
/// The publisher Settings > Apps shows.
pub const PUBLISHER: &str = "Infernal Systems";
/// The service's name to Windows.
pub const SERVICE: &str = "InfernalWarden";
/// The service's name in the Services console.
pub const SERVICE_TITLE: &str = "Infernal Warden Collector";
/// The argument Windows starts the service's program with.
pub const SERVICE_ARGUMENT: &str = "service";
/// The uninstall entry's key, under `HKEY_LOCAL_MACHINE`.
pub const UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\InfernalWarden";

/// A part of the warden that installs by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Collector,
    Viewer,
}

impl Component {
    pub const ALL: [Component; 2] = [Component::Collector, Component::Viewer];

    /// Its name on a command line and in the versions file.
    pub fn id(self) -> &'static str {
        match self {
            Component::Collector => "collector",
            Component::Viewer => "viewer",
        }
    }

    /// The component `id` names.
    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|component| component.id() == id)
    }

    /// Its program's file name.
    pub fn file(self) -> &'static str {
        match self {
            Component::Collector => "warden-collector.exe",
            Component::Viewer => "warden.exe",
        }
    }
}

/// Which registry hive holds the uninstall entry: the computer's, or for tests the user's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hive {
    Machine,
    User,
}

/// Where the pieces of the install go.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The folder both programs install in.
    pub folder: PathBuf,
    /// The viewer's Start Menu shortcut.
    pub shortcut: PathBuf,
    pub hive: Hive,
    /// The uninstall entry's key in `hive`.
    pub key: String,
}

impl Layout {
    /// The install for the whole computer: a folder in Program Files, and a shortcut in
    /// the Start Menu everyone shares.
    pub fn machine() -> Result<Self> {
        let programs = std::env::var_os("ProgramFiles").context("ProgramFiles isn't set")?;
        let shared = std::env::var_os("ProgramData").context("ProgramData isn't set")?;
        Ok(Self {
            folder: PathBuf::from(programs).join(NAME),
            shortcut: PathBuf::from(shared)
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join(format!("{NAME}.lnk")),
            hive: Hive::Machine,
            key: UNINSTALL_KEY.to_owned(),
        })
    }

    /// Where `component`'s program installs.
    pub fn exe(&self, component: Component) -> PathBuf {
        self.folder.join(component.file())
    }

    /// The installed copy of `component`, if there is one. A program whose record is
    /// gone was uninstalled while it ran, and goes once it exits.
    pub fn installed(&self, component: Component) -> Option<Installed> {
        let path = self.exe(component);
        let version = versions::read(&self.folder, component)?;
        path.is_file().then_some(Installed { path, version })
    }
}

/// An installed program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub path: PathBuf,
    /// The version it was installed as.
    pub version: String,
}

/// How the collector's service is doing.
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

/// What is installed, and whether the service is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub collector: Option<Installed>,
    pub service: ServiceState,
    pub viewer: Option<Installed>,
}

/// What is installed under `layout`, and how the service is doing. Needs no rights.
pub fn status(layout: &Layout) -> Status {
    Status {
        collector: layout.installed(Component::Collector),
        #[cfg(windows)]
        service: service::state(),
        #[cfg(not(windows))]
        service: ServiceState::Missing,
        viewer: layout.installed(Component::Viewer),
    }
}

/// Whether `a` and `b` name the same existing file.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Runs `script` in Windows PowerShell, which is on every Windows machine and reaches the
/// registry and the shell's COM objects without unsafe code here, and returns what it
/// printed. Values go in through `env`, never into the script's text. No console window
/// opens, so a windowed app can call it too.
#[cfg(windows)]
pub(crate) fn powershell(script: &str, env: &[(&str, &std::ffi::OsStr)]) -> Result<String> {
    use std::os::windows::process::CommandExt;

    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .envs(env.iter().copied())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Cannot run Windows PowerShell")?;
    let printed = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(printed)
}

/// Starts a console program without a console window.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_are_named_on_the_command_line() {
        assert_eq!(Component::named("collector"), Some(Component::Collector));
        assert_eq!(Component::named("viewer"), Some(Component::Viewer));
        assert_eq!(Component::named("all"), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_install_is_under_program_files() -> Result<()> {
        let layout = Layout::machine()?;
        assert!(layout.folder.ends_with(NAME));
        assert!(
            layout
                .exe(Component::Collector)
                .ends_with(r"Infernal Warden\warden-collector.exe")
        );
        assert!(
            layout
                .shortcut
                .ends_with(r"Start Menu\Programs\Infernal Warden.lnk")
        );
        Ok(())
    }
}
