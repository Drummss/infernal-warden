//! The changes to what is installed, each of which needs administrator rights: installing
//! and removing a component, and starting and stopping the service.

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::{Component, Layout, files, is_same_file, service};

/// A change to what is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Installs the component from beside the running program, or replaces the installed
    /// copy with that one.
    Install,
    Uninstall,
    /// Starts the collector's service.
    Start,
    /// Stops the collector's service.
    Stop,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::Install,
        Action::Uninstall,
        Action::Start,
        Action::Stop,
    ];

    /// Its name on a command line.
    pub fn id(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Uninstall => "uninstall",
            Action::Start => "start",
            Action::Stop => "stop",
        }
    }
}

/// Makes the change to `components` under `layout`. `current` is the running program,
/// the collector, which installs itself and the viewer beside it as `version`.
pub fn run(
    layout: &Layout,
    action: Action,
    components: &[Component],
    current: &Path,
    version: &str,
) -> Result<()> {
    match action {
        Action::Start => service::start(),
        Action::Stop => service::stop(),
        Action::Install => {
            for component in components {
                install(layout, *component, current, version)?;
            }
            Ok(())
        }
        Action::Uninstall => {
            // The viewer first, so the collector can still be found by Settings > Apps
            // if removing the viewer fails.
            for component in [Component::Viewer, Component::Collector] {
                if components.contains(&component) {
                    uninstall(layout, component, current)?;
                }
            }
            Ok(())
        }
    }
}

fn install(layout: &Layout, component: Component, current: &Path, version: &str) -> Result<()> {
    let from = match component {
        Component::Collector => current.to_path_buf(),
        Component::Viewer => current
            .parent()
            .context("The collector has no folder")?
            .join(component.file()),
    };
    if !from.is_file() {
        bail!("{} isn't beside the collector to install", from.display());
    }
    match component {
        Component::Collector => {
            // Windows doesn't allow replacing the program of a running service.
            if !is_same_file(&from, &layout.exe(component)) {
                service::stop()?;
            }
            files::install(layout, component, &from, version)?;
            service::register(&layout.exe(component))?;
            service::start()
        }
        Component::Viewer => files::install(layout, component, &from, version),
    }
}

fn uninstall(layout: &Layout, component: Component, current: &Path) -> Result<()> {
    if component == Component::Collector {
        service::remove()?;
    }
    files::uninstall(layout, component, current)
}
