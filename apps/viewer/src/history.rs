//! Where the window reads what programs did: [`Local`] is the collector's database, which
//! the app uses; tests give the window a fixture instead, so it draws the same from known
//! data.

use std::{collections::BTreeMap, path::PathBuf, time::SystemTime};

use anyhow::Result;
use infernal_store::{Contact, ProgramUsage, Store};

#[cfg(test)]
pub mod fixture;

/// How many bars a period's chart has.
pub const BUCKETS: usize = 48;

/// What the history holds for a period.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// Each program's traffic, most sent first.
    pub usage: Vec<ProgramUsage>,
    /// How each program's traffic was spread over the period: the bytes sent and
    /// received in each of [`BUCKETS`] equal stretches, oldest first.
    pub timelines: BTreeMap<String, Vec<(u64, u64)>>,
    /// The destinations programs first exchanged anything with, newest first.
    pub contacts: Vec<Contact>,
}

/// What programs did over a period. Read off the window's thread, so it is `Send` and
/// `Sync`.
pub trait History: Send + Sync {
    /// The history from `since` to `until`, or `None` while nothing has ever been
    /// recorded.
    fn read(&self, since: SystemTime, until: SystemTime) -> Result<Option<Read>>;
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
    fn read(&self, since: SystemTime, until: SystemTime) -> Result<Option<Read>> {
        let path = match &self.path {
            Some(path) => path.clone(),
            None => infernal_store::default_path()?,
        };
        // The collector makes the database on its first run.
        if !path.exists() {
            return Ok(None);
        }
        // Opened for each read, so the window holds the file only while it reads.
        let store = Store::read(&path)?;
        Ok(Some(Read {
            usage: store.report(since)?,
            timelines: store.timelines(since, until, BUCKETS)?,
            contacts: store.contacts(since)?,
        }))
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
        let now = SystemTime::now();
        assert_eq!(local.read(now, now).unwrap(), None);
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

        let read = Local::new(Some(path))
            .read(
                now - Duration::from_secs(3600),
                now + Duration::from_secs(60),
            )
            .unwrap()
            .unwrap();
        assert_eq!(read.usage.len(), 1);
        assert_eq!(read.usage[0].program, r"C:\App\app.exe");
        assert_eq!(read.usage[0].total.sent, 2048);
        let timeline = &read.timelines[r"C:\App\app.exe"];
        assert_eq!(timeline.len(), BUCKETS);
        assert_eq!(timeline.iter().map(|(sent, _)| sent).sum::<u64>(), 2048);
        assert_eq!(read.contacts.len(), 1);
        assert_eq!(read.contacts[0].destination, "1.1.1.1");
        assert!(read.contacts[0].new_program);
    }
}
