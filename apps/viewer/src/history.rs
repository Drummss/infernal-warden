//! Where the window reads what programs did: [`Local`] is the collector's database, which
//! the app uses; tests give the window a fixture instead, so it draws the same from known
//! data.

use std::{path::PathBuf, time::SystemTime};

use anyhow::Result;
use infernal_store::{ProgramUsage, Store};

#[cfg(test)]
pub mod fixture;

/// What each program exchanged since a moment. Read off the window's thread, so it is
/// `Send` and `Sync`.
pub trait History: Send + Sync {
    /// Each program's traffic since `since`, most sent first, or `None` while nothing has
    /// ever been recorded.
    fn report(&self, since: SystemTime) -> Result<Option<Vec<ProgramUsage>>>;
}

/// The collector's database: the one at `path`, or the shared one.
pub struct Local {
    path: Option<PathBuf>,
}

impl Local {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path }
    }
}

impl History for Local {
    fn report(&self, since: SystemTime) -> Result<Option<Vec<ProgramUsage>>> {
        let path = match &self.path {
            Some(path) => path.clone(),
            None => infernal_store::default_path()?,
        };
        // The collector makes the database on its first run.
        if !path.exists() {
            return Ok(None);
        }
        // Opened for each read, so the window holds the file only while it reads.
        Store::read(&path)?.report(since).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use infernal_net::{Action, Protocol, Traffic};
    use infernal_store::Batch;

    use super::*;

    #[test]
    fn a_database_that_was_never_made_reads_as_nothing_recorded() {
        let folder = tempfile::tempdir().unwrap();
        let local = Local::new(Some(folder.path().join("history.db")));
        assert_eq!(local.report(SystemTime::now()).unwrap(), None);
    }

    #[test]
    fn what_the_collector_wrote_is_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.db");
        let now = SystemTime::now();
        let mut batch = Batch::default();
        batch.record(
            r"C:\App\app.exe",
            &Traffic {
                at: now,
                pid: 7,
                protocol: Protocol::Tcp,
                action: Action::Sent,
                local: "192.168.1.30:50000".parse().unwrap(),
                remote: "1.1.1.1:443".parse().unwrap(),
                bytes: 2048,
            },
        );
        Store::open(&path).unwrap().write(&batch).unwrap();

        let usage = Local::new(Some(path))
            .report(now - Duration::from_secs(3600))
            .unwrap()
            .unwrap();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].program, r"C:\App\app.exe");
        assert_eq!(usage[0].total.sent, 2048);
    }
}
