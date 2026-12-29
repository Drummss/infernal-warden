//! The databases that say where destinations are, and fetching them: [`Local`] is the
//! folder on this computer, which the app uses; tests give the window a fixture instead.

use std::path::PathBuf;

use anyhow::Result;
pub use infernal_places::Status;

/// Tells what databases there are and fetches them. Used off the window's thread, so it
/// is `Send` and `Sync`.
pub trait Source: Send + Sync {
    fn status(&self) -> Status;
    /// Downloads the databases, replacing any there are. This returns once they are in
    /// place or the download has failed.
    fn fetch(&self) -> Result<()>;
}

/// The databases in a folder on this computer.
pub struct Local {
    folder: PathBuf,
}

impl Local {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }
}

impl Source for Local {
    fn status(&self) -> Status {
        infernal_places::status(&self.folder)
    }

    #[cfg(windows)]
    fn fetch(&self) -> Result<()> {
        infernal_places::download(&self.folder)
    }

    #[cfg(not(windows))]
    fn fetch(&self) -> Result<()> {
        anyhow::bail!("The supervisor fetches the databases only on Windows")
    }
}

#[cfg(test)]
pub mod fixture {
    use std::{
        path::PathBuf,
        sync::{Arc, Mutex},
        time::{Duration, SystemTime},
    };

    use anyhow::{Result, anyhow};

    use super::{Source, Status};

    pub const FOLDER: &str = r"C:\Users\you\AppData\Local\Infernal Supervisor\places";

    /// Databases a test makes up, which a fetch puts in place.
    pub struct Fixture {
        status: Mutex<Status>,
        /// What a fetch fails with, if fetches fail.
        failure: Mutex<Option<String>>,
    }

    impl Fixture {
        /// With the databases fetched or not.
        pub fn new(fetched: bool) -> Arc<Self> {
            let fixture = Arc::new(Self {
                status: Mutex::new(Status {
                    folder: PathBuf::from(FOLDER),
                    fetched: None,
                    bytes: 0,
                }),
                failure: Mutex::new(None),
            });
            if fetched {
                fixture.fetch().unwrap();
            }
            fixture
        }

        /// With databases fetched `days` ago.
        pub fn aged(days: u64) -> Arc<Self> {
            let fixture = Self::new(true);
            fixture.status.lock().unwrap().fetched =
                Some(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60));
            fixture
        }

        /// Makes every fetch fail with `why`.
        pub fn fail(&self, why: &str) {
            *self.failure.lock().unwrap() = Some(why.to_owned());
        }
    }

    impl Source for Fixture {
        fn status(&self) -> Status {
            self.status.lock().unwrap().clone()
        }

        fn fetch(&self) -> Result<()> {
            if let Some(why) = self.failure.lock().unwrap().clone() {
                return Err(anyhow!(why));
            }
            let mut status = self.status.lock().unwrap();
            status.fetched = Some(SystemTime::now());
            status.bytes = 18 * 1024 * 1024;
            Ok(())
        }
    }
}
