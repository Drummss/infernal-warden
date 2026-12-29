//! Recording without installing: [`Local`] starts the collector beside this copy with
//! administrator rights, which Windows asks for each time, and stops it again. Tests
//! give the window a fixture instead.
//!
//! A collector started this way records until it is stopped or the person signs out.
//! It is told to stop through a file it watches for, since a program without those
//! rights can't end one that has them.

use anyhow::Result;

/// Starts and stops a collector that isn't a service. Used off the window's thread, so
/// it is `Send` and `Sync`.
pub trait Recorder: Send + Sync {
    /// Starts the collector. Windows asks for administrator rights first, and this
    /// returns once it has started or the person has said no. The live feed says when
    /// it is recording.
    fn start(&self) -> Result<()>;
    /// Asks the collector to stop, which it does within a second.
    fn stop(&self) -> Result<()>;
    /// Why the collector last started here gave up, if it has.
    fn problem(&self) -> Option<String>;
}

/// The collector beside this copy of the viewer.
pub struct Local {
    /// The app's folder, where the file that stops a recording and the collector's
    /// account of what went wrong are kept.
    #[cfg_attr(not(windows), expect(dead_code))]
    folder: std::path::PathBuf,
    /// Whether this copy started a recording, which it then stops when it quits.
    started: std::sync::atomic::AtomicBool,
}

impl Local {
    pub fn new(folder: std::path::PathBuf) -> Self {
        Self {
            folder,
            started: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Stops the recording this copy started, if it started one.
    pub fn stop_own(&self) {
        if self
            .started
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            let _ = self.stop();
        }
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.stop_own();
    }
}

#[cfg(windows)]
impl Local {
    fn stop_file(&self) -> std::path::PathBuf {
        self.folder.join("stop-recording")
    }

    fn report(&self) -> std::path::PathBuf {
        self.folder.join("recording-problem.txt")
    }
}

#[cfg(windows)]
impl Recorder for Local {
    fn start(&self) -> Result<()> {
        use anyhow::Context as _;

        let collector = crate::setup::collector()?;
        std::fs::create_dir_all(&self.folder)
            .with_context(|| format!("Cannot create {}", self.folder.display()))?;
        let (stop, report) = (self.stop_file(), self.report());
        let _ = std::fs::remove_file(&stop);
        let _ = std::fs::remove_file(&report);
        infernal_install::start_elevated(
            &collector,
            &[
                "record",
                "--quiet",
                "--stop-file",
                &stop.to_string_lossy(),
                "--report",
                &report.to_string_lossy(),
            ],
        )?;
        self.started
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn stop(&self) -> Result<()> {
        use anyhow::Context as _;

        std::fs::create_dir_all(&self.folder)
            .and_then(|()| std::fs::write(self.stop_file(), b""))
            .with_context(|| format!("Cannot write in {}", self.folder.display()))
    }

    fn problem(&self) -> Option<String> {
        let why = std::fs::read_to_string(self.report()).ok()?;
        let why = why.trim();
        (!why.is_empty()).then(|| why.to_owned())
    }
}

#[cfg(not(windows))]
impl Recorder for Local {
    fn start(&self) -> Result<()> {
        anyhow::bail!("Infernal Warden records only on Windows")
    }

    fn stop(&self) -> Result<()> {
        Ok(())
    }

    fn problem(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
pub mod fixture {
    use std::sync::{Arc, Mutex};

    use anyhow::{Result, anyhow};

    use super::Recorder;

    /// A collector a test makes up, which notes what is asked of it.
    #[derive(Default)]
    pub struct Fixture {
        pub asked: Mutex<Vec<&'static str>>,
        /// What starting fails with, if it fails.
        failure: Mutex<Option<String>>,
    }

    impl Fixture {
        pub fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }

        /// Makes starting fail with `why`.
        pub fn fail(&self, why: &str) {
            *self.failure.lock().unwrap() = Some(why.to_owned());
        }
    }

    impl Recorder for Fixture {
        fn start(&self) -> Result<()> {
            self.asked.lock().unwrap().push("start");
            match self.failure.lock().unwrap().clone() {
                Some(why) => Err(anyhow!(why)),
                None => Ok(()),
            }
        }

        fn stop(&self) -> Result<()> {
            self.asked.lock().unwrap().push("stop");
            Ok(())
        }

        fn problem(&self) -> Option<String> {
            None
        }
    }
}
