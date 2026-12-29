//! An install a test makes up, which records the changes asked of it.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::{Result, anyhow};
use infernal_install::{Component, Installed, ServiceState, setup::Action};

pub use super::Components;
use super::Setup;

pub const FOLDER: &str = r"C:\Program Files\Infernal Supervisor";

pub struct Fixture {
    components: Mutex<Components>,
    /// What each change fails with, if changes fail.
    failure: Mutex<Option<String>>,
    pub asked: Mutex<Vec<(Action, Option<Component>)>>,
}

impl Fixture {
    pub fn new(components: Components) -> Arc<Self> {
        Arc::new(Self {
            components: Mutex::new(components),
            failure: Mutex::new(None),
            asked: Mutex::new(Vec::new()),
        })
    }

    /// Makes every change fail with `why`.
    pub fn fail(&self, why: &str) {
        *self.failure.lock().unwrap() = Some(why.to_owned());
    }
}

impl Setup for Fixture {
    fn components(&self) -> Result<Components> {
        Ok(self.components.lock().unwrap().clone())
    }

    /// Records the change, and makes it as the real one would.
    fn change(&self, action: Action, component: Option<Component>) -> Result<()> {
        self.asked.lock().unwrap().push((action, component));
        if let Some(why) = self.failure.lock().unwrap().clone() {
            return Err(anyhow!(why));
        }
        let mut components = self.components.lock().unwrap();
        let version = components.version.clone();
        let both = component.is_none();
        match action {
            Action::Start => components.service = ServiceState::Running,
            Action::Stop => components.service = ServiceState::Stopped,
            Action::Install => {
                if both || component == Some(Component::Collector) {
                    components.collector = Some(installed(Component::Collector, &version));
                    components.service = ServiceState::Running;
                }
                if both || component == Some(Component::Viewer) {
                    components.viewer = Some(installed(Component::Viewer, &version));
                }
            }
            Action::Uninstall => {
                if both || component == Some(Component::Collector) {
                    components.collector = None;
                    components.service = ServiceState::Missing;
                }
                if both || component == Some(Component::Viewer) {
                    components.viewer = None;
                }
            }
        }
        Ok(())
    }
}

pub fn installed(component: Component, version: &str) -> Installed {
    Installed {
        path: PathBuf::from(FOLDER).join(component.file()),
        version: version.to_owned(),
    }
}

/// A copy run from a download folder, with nothing installed.
pub fn fresh() -> Components {
    Components {
        collector: None,
        service: ServiceState::Missing,
        viewer: None,
        folder: PathBuf::from(FOLDER),
        version: String::from("0.2.0"),
        exe: PathBuf::from(r"C:\Users\you\Downloads\supervisor\supervisor-viewer.exe"),
        installed_copy: false,
        has_source: true,
        history: PathBuf::from(r"C:\ProgramData\Infernal Supervisor\history.db"),
        history_bytes: None,
    }
}

/// The installed viewer, with the service recording.
pub fn running() -> Components {
    Components {
        collector: Some(installed(Component::Collector, "0.2.0")),
        service: ServiceState::Running,
        viewer: Some(installed(Component::Viewer, "0.2.0")),
        exe: PathBuf::from(FOLDER).join(Component::Viewer.file()),
        installed_copy: true,
        history_bytes: Some(48_300_000),
        ..fresh()
    }
}

/// A newer copy run from a download folder, over an older install whose service is
/// stopped.
pub fn outdated() -> Components {
    Components {
        collector: Some(installed(Component::Collector, "0.1.0")),
        service: ServiceState::Stopped,
        viewer: Some(installed(Component::Viewer, "0.1.0")),
        history_bytes: Some(1_250_000),
        ..fresh()
    }
}
