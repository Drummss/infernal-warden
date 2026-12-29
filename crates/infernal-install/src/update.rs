//! Replacing what is installed with a release that was downloaded, which needs
//! administrator rights.
//!
//! The release is copied into the install folder, which only administrators can write,
//! and is checked there: its signature, that it is later than what is installed, and
//! each of its files. So what was checked is what is installed, whatever happens
//! meanwhile to the folder it was downloaded to. The programs replaced are kept until
//! the new collector's service has started, and put back if it doesn't.

use std::path::Path;

use anyhow::{Context, Result, bail};
use infernal_update::{stage, version};

use crate::{Component, Layout, files, service, versions};

/// The collector's service, as an update needs it: the real one, or a test's.
pub trait Services {
    /// Stops the service, if there is one and it runs.
    fn stop(&self) -> Result<()>;
    /// Registers the service to run `exe`, or points it there.
    fn register(&self, exe: &Path) -> Result<()>;
    /// Starts the service and waits until it runs.
    fn start(&self) -> Result<()>;
}

/// Windows' own service manager.
pub struct Windows;

impl Services for Windows {
    fn stop(&self) -> Result<()> {
        service::stop()
    }

    fn register(&self, exe: &Path) -> Result<()> {
        service::register(exe)
    }

    fn start(&self) -> Result<()> {
        service::start()
    }
}

/// The latest version of anything installed under `layout`.
fn installed(layout: &Layout) -> Result<String> {
    let mut latest: Option<String> = None;
    for component in Component::ALL {
        let Some(installed) = layout.installed(component) else {
            continue;
        };
        let later = match &latest {
            Some(latest) => version::is_newer(&installed.version, latest)?,
            None => true,
        };
        if later {
            latest = Some(installed.version);
        }
    }
    latest.context("Nothing is installed to update")
}

/// Replaces what is installed under `layout` with the release downloaded to `from`,
/// once that release is found to be signed by one of `keys` and later than what is
/// installed, and returns its version. If the new collector's service doesn't start,
/// what was installed is put back and this fails.
pub fn apply(
    layout: &Layout,
    from: &Path,
    keys: &[&str],
    services: &dyn Services,
) -> Result<String> {
    let before: Vec<_> = Component::ALL
        .into_iter()
        .map(|component| (component, versions::read(&layout.folder, component)))
        .collect();
    let unpacked = stage::unpack(from, &layout.folder, keys, &installed(layout)?)?;
    let release = unpacked.manifest.version.clone();

    // Windows doesn't let go of a running service's program cleanly, so it stops first.
    services.stop()?;
    let swap = match stage::swap(&unpacked, &layout.folder) {
        Ok(swap) => swap,
        Err(error) => {
            // Nothing changed, so what was running runs again.
            let _ = services.start();
            return Err(error);
        }
    };
    let finish = || -> Result<()> {
        for part in &unpacked.manifest.components {
            if let Some(component) = Component::named(&part.id) {
                versions::write(&layout.folder, component, Some(&part.version))?;
            }
        }
        files::shortcut(layout)?;
        files::register(layout, &release)?;
        services.register(&layout.exe(Component::Collector))?;
        services.start()
    };
    if let Err(error) = finish() {
        let undone = (|| -> Result<()> {
            services.stop()?;
            swap.undo()?;
            for (component, version) in &before {
                versions::write(&layout.folder, *component, version.as_deref())?;
            }
            if let Some(version) = before.iter().find_map(|(_, version)| version.as_deref()) {
                files::register(layout, version)?;
            }
            if before
                .iter()
                .any(|(component, version)| *component == Component::Collector && version.is_some())
            {
                services.start()?;
            }
            Ok(())
        })();
        return match undone {
            Ok(()) => Err(error.context(format!(
                "Version {release} was taken out again, and what was installed is back"
            ))),
            Err(undoing) => bail!(
                "Version {release} didn't install ({error:#}), and what was installed \
                 couldn't all be put back ({undoing:#}). Installing again from a download \
                 repairs it"
            ),
        };
    }
    // A replaced program that is still running, as the viewer that asked for this is,
    // goes once it has ended.
    for old in swap.keep() {
        let _ = files::remove_after_exit(&old, None);
    }
    Ok(release)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, fs};

    use infernal_update::{pack::testing::release, signature::testing::key};

    use super::*;
    use crate::{Hive, NAME};

    /// A service that notes what is asked of it, and can refuse to start a program whose
    /// bytes are `broken`.
    #[derive(Default)]
    struct Fake {
        asked: RefCell<Vec<String>>,
        exe: RefCell<Option<std::path::PathBuf>>,
        broken: Option<&'static [u8]>,
    }

    impl Services for Fake {
        fn stop(&self) -> Result<()> {
            self.asked.borrow_mut().push(String::from("stop"));
            Ok(())
        }

        fn register(&self, exe: &Path) -> Result<()> {
            self.asked.borrow_mut().push(String::from("register"));
            *self.exe.borrow_mut() = Some(exe.to_path_buf());
            Ok(())
        }

        fn start(&self) -> Result<()> {
            self.asked.borrow_mut().push(String::from("start"));
            let running = self
                .exe
                .borrow()
                .as_ref()
                .and_then(|exe| fs::read(exe).ok());
            if self.broken.is_some() && running.as_deref() == self.broken {
                bail!("it stopped again");
            }
            Ok(())
        }
    }

    fn layout(root: &Path) -> Layout {
        Layout {
            folder: root.join("Program Files").join(NAME),
            shortcut: root.join("Start Menu").join(format!("{NAME}.lnk")),
            hive: Hive::User,
            key: format!(
                r"Software\InfernalWardenTest-update-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
        }
    }

    /// Version 0.1.0 installed under a layout in `root`, and a signed release of
    /// `version` downloaded beside it, with the key that signed it.
    fn installed_with_download(
        root: &Path,
        version: &str,
    ) -> Result<(Layout, std::path::PathBuf, String)> {
        let layout = layout(root);
        let built = root.join("built");
        fs::create_dir_all(&built)?;
        for component in Component::ALL {
            let from = built.join(component.file());
            fs::write(&from, format!("{} 0.1.0", component.id()))?;
            files::install(&layout, component, &from, "0.1.0")?;
        }
        let (key, public) = key(1);
        let download = root.join("download");
        release(
            &download,
            version,
            &key,
            &[
                (
                    "collector",
                    Component::Collector.file(),
                    b"collector, newer",
                ),
                ("viewer", Component::Viewer.file(), b"viewer, newer"),
            ],
        );
        Ok((layout, download, public))
    }

    fn remove(layout: &Layout) -> Result<()> {
        let elsewhere = layout.folder.join("elsewhere.exe");
        for component in Component::ALL {
            files::uninstall(layout, component, &elsewhere)?;
        }
        Ok(())
    }

    #[test]
    fn a_later_release_replaces_what_is_installed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (layout, download, public) = installed_with_download(root.path(), "0.2.0")?;
        let services = Fake::default();

        assert_eq!(apply(&layout, &download, &[&public], &services)?, "0.2.0");
        for component in Component::ALL {
            let installed = layout.installed(component).context("installed")?;
            assert_eq!(installed.version, "0.2.0");
            assert_eq!(
                fs::read_to_string(installed.path)?,
                format!("{}, newer", component.id())
            );
        }
        assert_eq!(*services.asked.borrow(), ["stop", "register", "start"]);
        assert!(!layout.folder.join(stage::WORK).exists());
        remove(&layout)
    }

    #[test]
    fn a_release_whose_service_won_t_start_is_taken_out_again() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (layout, download, public) = installed_with_download(root.path(), "0.2.0")?;
        let services = Fake {
            broken: Some(b"collector, newer"),
            ..Fake::default()
        };

        let error = apply(&layout, &download, &[&public], &services).unwrap_err();
        assert!(
            format!("{error:#}").contains("what was installed is back"),
            "{error:#}"
        );
        for component in Component::ALL {
            let installed = layout.installed(component).context("installed")?;
            assert_eq!(installed.version, "0.1.0");
            assert_eq!(
                fs::read_to_string(installed.path)?,
                format!("{} 0.1.0", component.id())
            );
        }
        // The old service was started again once its program was back.
        assert_eq!(
            *services.asked.borrow(),
            ["stop", "register", "start", "stop", "start"]
        );
        remove(&layout)
    }

    #[test]
    fn a_release_that_isn_t_later_or_isn_t_signed_changes_nothing() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (layout, download, public) = installed_with_download(root.path(), "0.1.0")?;
        let services = Fake::default();
        // The same version as is installed.
        assert!(apply(&layout, &download, &[&public], &services).is_err());
        // A later one, by a key that isn't trusted.
        let (other, _) = key(2);
        let later = root.path().join("later");
        release(
            &later,
            "0.3.0",
            &other,
            &[("viewer", Component::Viewer.file(), b"evil")],
        );
        assert!(apply(&layout, &later, &[&public], &services).is_err());

        assert!(services.asked.borrow().is_empty());
        assert_eq!(
            fs::read_to_string(layout.exe(Component::Viewer))?,
            "viewer 0.1.0"
        );
        remove(&layout)
    }

    #[test]
    fn with_nothing_installed_there_is_nothing_to_update() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (key, public) = key(1);
        let download = root.path().join("download");
        release(
            &download,
            "0.2.0",
            &key,
            &[("viewer", Component::Viewer.file(), b"viewer")],
        );
        let services = Fake::default();
        assert!(apply(&layout(root.path()), &download, &[&public], &services).is_err());
        Ok(())
    }
}
