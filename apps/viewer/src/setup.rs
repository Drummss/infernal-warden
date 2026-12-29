//! What is installed on this computer and the changes to it: [`Local`] asks Windows and
//! runs the collector's `setup` command, which the app uses; tests give the window a
//! fixture instead.

use std::path::{Path, PathBuf};

use anyhow::Result;
use infernal_install::{Component, Installed, ServiceState, setup::Action};

#[cfg(test)]
pub mod fixture;

/// What is installed, how the service is doing, and what this copy could install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Components {
    pub collector: Option<Installed>,
    pub service: ServiceState,
    pub viewer: Option<Installed>,
    /// The folder programs install in.
    pub folder: PathBuf,
    /// The version of the running viewer, and of the collector beside it.
    pub version: String,
    /// The running viewer's program.
    pub exe: PathBuf,
    /// Whether the running viewer is the installed copy.
    pub installed_copy: bool,
    /// Whether a collector sits beside the running viewer, to install from.
    pub has_source: bool,
    /// The history's database, and its size if it has been made.
    pub history: PathBuf,
    pub history_bytes: Option<u64>,
}

impl Components {
    /// The installed copy of `component`.
    pub fn installed(&self, component: Component) -> Option<&Installed> {
        match component {
            Component::Collector => self.collector.as_ref(),
            Component::Viewer => self.viewer.as_ref(),
        }
    }

    /// Whether this copy could replace the installed `component` with another version.
    pub fn offers_update(&self, component: Component) -> bool {
        self.has_source
            && !self.installed_copy
            && self
                .installed(component)
                .is_some_and(|installed| installed.version != self.version)
    }
}

/// Reads and changes what is installed. Used off the window's thread, so it is `Send` and
/// `Sync`.
pub trait Setup: Send + Sync {
    fn components(&self) -> Result<Components>;
    /// Makes the change to `component`, or to both. Windows asks for administrator rights
    /// first, and this returns once the change is made or has failed.
    fn change(&self, action: Action, component: Option<Component>) -> Result<()>;
}

/// This computer's install.
pub struct Local {
    /// The history the window shows.
    history: Option<PathBuf>,
}

impl Local {
    pub fn new(history: Option<PathBuf>) -> Self {
        Self { history }
    }
}

#[cfg(windows)]
impl Setup for Local {
    fn components(&self) -> Result<Components> {
        use anyhow::Context as _;

        let layout = infernal_install::Layout::machine()?;
        let status = infernal_install::status(&layout);
        let exe = std::env::current_exe().context("finding this program")?;
        let history = match &self.history {
            Some(path) => path.clone(),
            None => infernal_store::default_path()?,
        };
        Ok(Components {
            installed_copy: infernal_install::is_same_file(&exe, &layout.exe(Component::Viewer)),
            has_source: beside(&exe).is_some_and(|collector| collector.is_file()),
            history_bytes: std::fs::metadata(&history).ok().map(|file| file.len()),
            history,
            folder: layout.folder,
            collector: status.collector,
            service: status.service,
            viewer: status.viewer,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            exe,
        })
    }

    fn change(&self, action: Action, component: Option<Component>) -> Result<()> {
        use std::os::windows::process::CommandExt as _;

        use anyhow::{Context as _, bail};

        // The collector beside this copy is the one to install. Any other change goes
        // through whichever collector there is.
        let collector = if action == Action::Install {
            let exe = std::env::current_exe().context("finding this program")?;
            match beside(&exe).filter(|collector| collector.is_file()) {
                Some(beside) => beside,
                None => bail!("The collector's program isn't beside this copy to install from"),
            }
        } else {
            collector()?
        };
        let mut command = std::process::Command::new(&collector);
        command.arg("setup").arg(action.id());
        command.args(component.map(Component::id));
        let output = command
            .creation_flags(infernal_install::CREATE_NO_WINDOW)
            .output()
            .with_context(|| format!("Cannot run {}", collector.display()))?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
impl Setup for Local {
    fn components(&self) -> Result<Components> {
        let _ = &self.history;
        anyhow::bail!("The supervisor installs only on Windows")
    }

    fn change(&self, _: Action, _: Option<Component>) -> Result<()> {
        anyhow::bail!("The supervisor installs only on Windows")
    }
}

/// The collector's program to run commands through: the installed one, or else the one
/// beside this copy of the viewer.
#[cfg(windows)]
pub fn collector() -> Result<PathBuf> {
    use anyhow::Context as _;

    let installed = infernal_install::Layout::machine()?.exe(Component::Collector);
    if installed.is_file() {
        return Ok(installed);
    }
    let exe = std::env::current_exe().context("finding this program")?;
    match beside(&exe).filter(|collector| collector.is_file()) {
        Some(beside) => Ok(beside),
        None => anyhow::bail!("The collector isn't installed"),
    }
}

/// Where the collector would be beside the program `exe`.
#[cfg_attr(not(windows), expect(dead_code))]
fn beside(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(Component::Collector.file()))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Asking needs no rights, so this runs anywhere; what it answers depends on the
    /// computer.
    #[test]
    fn this_computer_says_what_is_installed() {
        let components = Local::new(None).components().unwrap();
        assert!(components.folder.ends_with("Infernal Supervisor"));
        assert_eq!(components.version, env!("CARGO_PKG_VERSION"));
        assert_ne!(components.service, ServiceState::Unknown);
    }
}
