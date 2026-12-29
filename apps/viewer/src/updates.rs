//! Later versions: [`Local`] looks the latest release up where the project publishes
//! them and puts it in place, which the app uses; tests give the window a fixture
//! instead.
//!
//! A release is trusted only through its manifest's signature. An installed copy hands
//! the release to the installed collector, which checks it again with administrator
//! rights inside the install folder. A copy that isn't installed replaces the programs
//! in its own folder.

use anyhow::Result;

/// Looks for and installs later versions. Used off the window's thread, so it is `Send`
/// and `Sync`.
pub trait Updates: Send + Sync {
    /// The latest release's version, if it is later than this copy. This is the one
    /// thing here that happens without being asked for, when the person has allowed
    /// it, and tells the publisher nothing but this computer's address.
    fn check(&self) -> Result<Option<String>>;
    /// Downloads the release last found by [`Updates::check`] and puts it in place.
    /// Windows asks for administrator rights first when this copy is installed. The
    /// app then wants starting again.
    fn install(&self) -> Result<()>;
}

/// This copy's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The project's releases, for this copy of the app.
pub struct Local {
    /// Where a release is downloaded to.
    #[cfg_attr(not(windows), expect(dead_code))]
    folder: std::path::PathBuf,
}

impl Local {
    /// Releases downloaded to a folder of their own in the app's folder, `folder`.
    pub fn new(folder: &std::path::Path) -> Self {
        Self {
            folder: folder.join("update"),
        }
    }
}

#[cfg(windows)]
impl Updates for Local {
    fn check(&self) -> Result<Option<String>> {
        use infernal_update::{fetch, signature::KEYS, version};

        let manifest = fetch::latest(&fetch::Source::github(), &self.folder, KEYS)?;
        Ok(version::is_newer(&manifest.version, VERSION)?.then_some(manifest.version))
    }

    fn install(&self) -> Result<()> {
        use std::os::windows::process::CommandExt as _;

        use anyhow::{Context as _, bail};
        use infernal_install::{Component, Layout};
        use infernal_update::{
            MANIFEST, Manifest, fetch,
            signature::{KEYS, SIGNATURE},
            stage,
        };

        let manifest = Manifest::verified(
            &std::fs::read(self.folder.join(MANIFEST)).context("No release has been found")?,
            &std::fs::read(self.folder.join(SIGNATURE)).context("No release has been found")?,
        )?;
        fetch::download(&fetch::Source::github(), &self.folder, &manifest)?;

        let exe = std::env::current_exe().context("finding this program")?;
        let layout = Layout::machine()?;
        if infernal_install::is_same_file(&exe, &layout.exe(Component::Viewer)) {
            // The installed collector checks the release again where only administrators
            // can write, and asks for the rights to do so itself.
            let collector = layout.exe(Component::Collector);
            let output = std::process::Command::new(&collector)
                .arg("update")
                .arg(&self.folder)
                .creation_flags(infernal_install::CREATE_NO_WINDOW)
                .output()
                .with_context(|| format!("Cannot run {}", collector.display()))?;
            if !output.status.success() {
                bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
            }
        } else {
            let programs = exe.parent().context("This program has no folder")?;
            let unpacked = stage::unpack(&self.folder, programs, KEYS, VERSION)?;
            // A program still running goes on from where it was set aside, and is
            // removed the next time the app starts.
            let _ = stage::swap(&unpacked, programs)?.keep();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
        Ok(())
    }
}

#[cfg(not(windows))]
impl Updates for Local {
    fn check(&self) -> Result<Option<String>> {
        anyhow::bail!("Infernal Warden updates only on Windows")
    }

    fn install(&self) -> Result<()> {
        anyhow::bail!("Infernal Warden updates only on Windows")
    }
}

#[cfg(test)]
pub mod fixture {
    use std::sync::{Arc, Mutex};

    use anyhow::{Result, anyhow};

    use super::Updates;

    /// Releases a test makes up.
    #[derive(Default)]
    pub struct Fixture {
        /// The later version there is, if any.
        latest: Mutex<Option<String>>,
        /// What looking and installing fail with, if they fail.
        failure: Mutex<Option<String>>,
        pub asked: Mutex<Vec<&'static str>>,
    }

    impl Fixture {
        /// Releases with nothing later than this copy.
        pub fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }

        /// A later version is published.
        pub fn publish(&self, version: &str) {
            *self.latest.lock().unwrap() = Some(version.to_owned());
        }

        /// Makes looking and installing fail with `why`.
        pub fn fail(&self, why: &str) {
            *self.failure.lock().unwrap() = Some(why.to_owned());
        }

        fn answer<T>(&self, asked: &'static str, value: T) -> Result<T> {
            self.asked.lock().unwrap().push(asked);
            match self.failure.lock().unwrap().clone() {
                Some(why) => Err(anyhow!(why)),
                None => Ok(value),
            }
        }
    }

    impl Updates for Fixture {
        fn check(&self) -> Result<Option<String>> {
            let latest = self.latest.lock().unwrap().clone();
            self.answer("check", latest)
        }

        fn install(&self) -> Result<()> {
            self.answer("install", ())
        }
    }
}
