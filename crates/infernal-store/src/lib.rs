//! Keeps the history of what each program did on the network, in a SQLite database.
//!
//! The collector, running as administrator, is the only writer. Anything else opens the
//! database with [`Store::read`], which needs no rights to change the file. The database
//! keeps SQLite's rollback journal, not a write-ahead log, because a log's side files
//! would have to be written by every reader too.
//!
//! Traffic is kept as totals for each minute, program and remote end, not packet by
//! packet, so a busy day stays small.

mod batch;
mod report;

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use infernal_net::Protocol;
use rusqlite::{Connection, OpenFlags, params};

pub use batch::Batch;
pub use report::{Contact, ProgramUsage, Totals};

/// Where the history is kept unless a program is told otherwise. Everyone on this computer
/// shares it: the collector writes it as administrator, and whoever reads it doesn't.
pub fn default_path() -> Result<PathBuf> {
    let shared = std::env::var_os("ProgramData").context("ProgramData isn't set")?;
    Ok(PathBuf::from(shared)
        .join("Infernal Warden")
        .join("history.db"))
}

/// How long traffic is kept minute by minute before it is added up by the hour.
pub const BY_THE_MINUTE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long traffic is kept at all.
pub const KEPT: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// How many first contacts are read at most.
pub const CONTACTS: usize = 500;

/// How long to wait for the other side to finish with the database.
const BUSY: Duration = Duration::from_secs(5);

/// The version of the database's layout, which goes up when it changes.
pub const VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE program (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE
);
-- What a program exchanged with one remote end during one minute.
CREATE TABLE flow (
    minute INTEGER NOT NULL,      -- minutes since 1970
    program INTEGER NOT NULL REFERENCES program (id),
    protocol INTEGER NOT NULL,    -- its IP protocol number: 6 TCP, 17 UDP
    address TEXT NOT NULL,
    port INTEGER NOT NULL,
    sent INTEGER NOT NULL,
    received INTEGER NOT NULL,
    connections INTEGER NOT NULL,
    PRIMARY KEY (minute, program, protocol, address, port)
) WITHOUT ROWID;
-- The names that addresses were looked up under, and when each last was.
CREATE TABLE name (
    address TEXT NOT NULL,
    name TEXT NOT NULL,
    seen INTEGER NOT NULL,        -- seconds since 1970
    PRIMARY KEY (address, name)
) WITHOUT ROWID;
PRAGMA user_version = 1;
";

/// What version 2 adds to a version 1 database: when each program first exchanged
/// anything with each destination, filled in from the traffic already recorded.
const FIRST_CONTACTS: &str = "
CREATE TABLE contact (
    program INTEGER NOT NULL REFERENCES program (id),
    destination TEXT NOT NULL,    -- a name, or an address never looked up under one
    first INTEGER NOT NULL,       -- seconds since 1970
    PRIMARY KEY (program, destination)
) WITHOUT ROWID;
INSERT INTO contact (program, destination, first)
SELECT flow.program,
       coalesce((SELECT name FROM name WHERE name.address = flow.address
                 ORDER BY seen DESC LIMIT 1), flow.address),
       min(flow.minute) * 60
FROM flow GROUP BY 1, 2;
PRAGMA user_version = 2;
";

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens the database at `path` for the collector, creating it and its folder.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        let connection =
            Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        Self::prepare(connection, true)
    }

    /// Opens the database at `path` to read, which fails if the collector never made it.
    /// One an older collector made is read as it is, without what later versions added.
    pub fn read(path: &Path) -> Result<Self> {
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("opening {}", path.display()))?;
        Self::prepare(connection, false)
    }

    /// A database that lasts as long as this value, for tests.
    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?, true)
    }

    /// Brings the database to this version when it is `writable`, which only the
    /// collector's is.
    fn prepare(mut connection: Connection, writable: bool) -> Result<Self> {
        connection.busy_timeout(BUSY)?;
        let version = version(&connection)?;
        if version > VERSION {
            bail!("the database is version {version}, from a newer warden");
        }
        if writable && version < VERSION {
            let transaction = connection.transaction()?;
            if version < 1 {
                transaction
                    .execute_batch(SCHEMA)
                    .context("creating the tables")?;
            }
            transaction
                .execute_batch(FIRST_CONTACTS)
                .context("adding first contacts")?;
            transaction.commit()?;
        }
        Ok(Self { connection })
    }

    /// Adds `batch` to the history, all of it or none.
    pub fn write(&mut self, batch: &Batch) -> Result<()> {
        let transaction = self.connection.transaction()?;
        {
            let mut add_name = transaction.prepare_cached(
                "INSERT INTO name (address, name, seen) VALUES (?1, ?2, ?3)
                 ON CONFLICT (address, name) DO UPDATE SET seen = max(seen, excluded.seen)",
            )?;
            for ((address, name), seen) in &batch.names {
                add_name.execute(params![address.to_string(), name, seen])?;
            }
            let mut add_program =
                transaction.prepare_cached("INSERT OR IGNORE INTO program (path) VALUES (?1)")?;
            // The names are in by now, so a destination looked up in this batch goes by
            // its name from its first contact on.
            let mut add_contact = transaction.prepare_cached(
                "INSERT OR IGNORE INTO contact (program, destination, first)
                 VALUES (?1,
                         coalesce((SELECT name FROM name WHERE address = ?2
                                   ORDER BY seen DESC LIMIT 1), ?2),
                         ?3)",
            )?;
            let mut find_program =
                transaction.prepare_cached("SELECT id FROM program WHERE path = ?1")?;
            let mut add_flow = transaction.prepare_cached(
                "INSERT INTO flow
                     (minute, program, protocol, address, port, sent, received, connections)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (minute, program, protocol, address, port) DO UPDATE SET
                     sent = sent + excluded.sent,
                     received = received + excluded.received,
                     connections = connections + excluded.connections",
            )?;
            let mut programs: HashMap<&str, i64> = HashMap::new();
            for (flow, counts) in &batch.flows {
                let program = match programs.get(flow.program.as_str()) {
                    Some(id) => *id,
                    None => {
                        add_program.execute([&flow.program])?;
                        let id = find_program.query_row([&flow.program], |row| row.get(0))?;
                        programs.insert(&flow.program, id);
                        id
                    }
                };
                add_flow.execute(params![
                    flow.minute,
                    program,
                    number(flow.protocol),
                    flow.remote.ip().to_string(),
                    flow.remote.port(),
                    counts.sent as i64,
                    counts.received as i64,
                    counts.connections as i64,
                ])?;
                add_contact.execute(params![
                    program,
                    flow.remote.ip().to_string(),
                    flow.minute * 60,
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Makes old history smaller, as of `now`. Traffic older than [`BY_THE_MINUTE`] is
    /// added up by the hour, and traffic older than [`KEPT`] goes, with the names no
    /// address has been looked up under since.
    pub fn prune(&mut self, now: SystemTime) -> Result<()> {
        let now = seconds(now);
        // Whole hours, so an hour is never half added up.
        let hourly = (now - BY_THE_MINUTE.as_secs() as i64) / 3600 * 60;
        let gone = now - KEPT.as_secs() as i64;
        let transaction = self.connection.transaction()?;
        transaction.execute(
            "INSERT INTO flow (minute, program, protocol, address, port,
                               sent, received, connections)
             SELECT minute / 60 * 60, program, protocol, address, port,
                    sum(sent), sum(received), sum(connections)
             FROM flow WHERE minute < ?1 AND minute % 60 != 0
             GROUP BY 1, 2, 3, 4, 5
             ON CONFLICT (minute, program, protocol, address, port) DO UPDATE SET
                 sent = sent + excluded.sent,
                 received = received + excluded.received,
                 connections = connections + excluded.connections",
            [hourly],
        )?;
        transaction.execute(
            "DELETE FROM flow WHERE minute < ?1 AND minute % 60 != 0",
            [hourly],
        )?;
        transaction.execute("DELETE FROM flow WHERE minute < ?1", [gone / 60])?;
        transaction.execute("DELETE FROM name WHERE seen < ?1", [gone])?;
        transaction.commit()?;
        Ok(())
    }

    /// How each program's traffic was spread from `since` to `until`: the bytes it sent
    /// and received in each of `buckets` equal stretches, oldest first. Traffic recorded
    /// by the hour counts where its hour starts.
    pub fn timelines(
        &self,
        since: SystemTime,
        until: SystemTime,
        buckets: usize,
    ) -> Result<BTreeMap<String, Vec<(u64, u64)>>> {
        let start = seconds(since) / 60 * 60;
        let span = (seconds(until) - start).max(1);
        let mut statement = self.connection.prepare(
            "SELECT program.path, flow.minute, sum(flow.sent), sum(flow.received)
             FROM flow JOIN program ON program.id = flow.program
             WHERE flow.minute >= ?1 AND flow.minute * 60 < ?2
             GROUP BY 1, 2",
        )?;
        let mut rows = statement.query([start / 60, seconds(until)])?;
        let mut timelines: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let minute: i64 = row.get(1)?;
            let into = ((minute * 60 - start) as i128 * buckets as i128 / span as i128) as usize;
            let timeline = timelines
                .entry(row.get(0)?)
                .or_insert_with(|| vec![(0, 0); buckets]);
            if let Some((sent, received)) = timeline.get_mut(into) {
                *sent += row.get::<_, i64>(2)? as u64;
                *received += row.get::<_, i64>(3)? as u64;
            }
        }
        Ok(timelines)
    }

    /// The destinations programs first exchanged anything with from `since` on, newest
    /// first, up to [`CONTACTS`] of them. A database from before first contacts were
    /// kept has none.
    pub fn contacts(&self, since: SystemTime) -> Result<Vec<Contact>> {
        if version(&self.connection)? < 2 {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "SELECT program.path, contact.destination, contact.first,
                    contact.first = (SELECT min(first) FROM contact AS other
                                     WHERE other.program = contact.program)
             FROM contact JOIN program ON program.id = contact.program
             WHERE contact.first >= ?1
             ORDER BY contact.first DESC, 1, 2
             LIMIT ?2",
        )?;
        let mut rows = statement.query([seconds(since), CONTACTS as i64])?;
        let mut contacts = Vec::new();
        while let Some(row) = rows.next()? {
            contacts.push(Contact {
                program: row.get(0)?,
                destination: row.get(1)?,
                at: UNIX_EPOCH + Duration::from_secs(row.get::<_, i64>(2)? as u64),
                new_program: row.get(3)?,
            });
        }
        Ok(contacts)
    }

    /// What each program exchanged with each destination from `since` on, most sent first.
    /// The history is by the minute, so this starts with the minute `since` falls in.
    /// The name each address was last looked up under.
    fn names(&self) -> Result<HashMap<IpAddr, String>> {
        let mut names = HashMap::new();
        // Oldest first, so that the name an address was last looked up under is kept.
        let mut statement = self
            .connection
            .prepare("SELECT address, name FROM name ORDER BY seen")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let address: String = row.get(0)?;
            names.insert(address.parse::<IpAddr>()?, row.get::<_, String>(1)?);
        }
        Ok(names)
    }

    /// An address behind each destination that [`Store::report`] names for the same
    /// period: the one most was exchanged with, for a name that several answer to.
    pub fn addresses(&self, since: SystemTime) -> Result<HashMap<String, IpAddr>> {
        let names = self.names()?;
        let mut statement = self.connection.prepare(
            "SELECT address FROM flow WHERE minute >= ?1
             GROUP BY 1 ORDER BY sum(sent) + sum(received) DESC, 1",
        )?;
        let mut rows = statement.query([seconds(since) / 60])?;
        let mut found = HashMap::new();
        while let Some(row) = rows.next()? {
            let text: String = row.get(0)?;
            let address: IpAddr = text.parse()?;
            let destination = names.get(&address).cloned().unwrap_or(text);
            found.entry(destination).or_insert(address);
        }
        Ok(found)
    }

    pub fn report(&self, since: SystemTime) -> Result<Vec<ProgramUsage>> {
        let names = self.names()?;

        let mut statement = self.connection.prepare(
            "SELECT program.path, flow.address, flow.protocol, flow.port,
                    sum(flow.sent), sum(flow.received), sum(flow.connections)
             FROM flow JOIN program ON program.id = flow.program
             WHERE flow.minute >= ?1
             GROUP BY 1, 2, 3, 4",
        )?;
        let mut rows = statement.query([seconds(since) / 60])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let address: String = row.get(1)?;
            found.push(report::Row {
                program: row.get(0)?,
                address: address.parse()?,
                protocol: protocol(row.get(2)?)?,
                port: row.get(3)?,
                sent: row.get::<_, i64>(4)? as u64,
                received: row.get::<_, i64>(5)? as u64,
                connections: row.get::<_, i64>(6)? as u64,
            });
        }
        Ok(report::fold(found, &names))
    }
}

fn version(connection: &Connection) -> Result<i64> {
    Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// Seconds since 1970, which a time before then counts as zero.
pub(crate) fn seconds(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

fn number(protocol: Protocol) -> i64 {
    match protocol {
        Protocol::Tcp => 6,
        Protocol::Udp => 17,
    }
}

fn protocol(number: i64) -> Result<Protocol> {
    Ok(match number {
        6 => Protocol::Tcp,
        17 => Protocol::Udp,
        other => bail!("the database names protocol {other}"),
    })
}

#[cfg(test)]
mod tests {
    use infernal_net::{Action, Lookup, Traffic};

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn traffic(seconds: u64, action: Action, remote: &str, bytes: u64) -> Traffic {
        Traffic {
            at: at(seconds),
            pid: 1,
            protocol: Protocol::Tcp,
            action,
            local: "192.168.1.2:50000".parse().unwrap(),
            remote: remote.parse().unwrap(),
            bytes,
        }
    }

    fn lookup(seconds: u64, name: &str, address: &str) -> Lookup {
        Lookup {
            at: at(seconds),
            pid: 1,
            name: name.to_owned(),
            addresses: vec![address.parse().unwrap()],
        }
    }

    fn batch(events: &[Traffic]) -> Batch {
        let mut batch = Batch::default();
        for event in events {
            batch.record(r"C:\app.exe", event);
        }
        batch
    }

    #[test]
    fn batches_for_the_same_minute_add_up() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.write(&batch(&[
            traffic(600, Action::Connected, "1.1.1.1:443", 0),
            traffic(601, Action::Sent, "1.1.1.1:443", 100),
        ]))?;
        store.write(&batch(&[
            traffic(630, Action::Sent, "1.1.1.1:443", 50),
            traffic(631, Action::Received, "1.1.1.1:443", 7),
        ]))?;
        let report = store.report(at(0))?;
        assert_eq!(report.len(), 1);
        assert_eq!(report[0].program, r"C:\app.exe");
        assert_eq!(report[0].total.sent, 150);
        assert_eq!(report[0].total.received, 7);
        assert_eq!(report[0].total.connections, 1);
        let rows: i64 = store
            .connection
            .query_row("SELECT count(*) FROM flow", [], |row| row.get(0))?;
        assert_eq!(rows, 1);
        Ok(())
    }

    #[test]
    fn a_report_leaves_out_what_came_before() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.write(&batch(&[
            traffic(60, Action::Sent, "1.1.1.1:443", 1),
            traffic(6000, Action::Sent, "1.1.1.1:443", 20),
        ]))?;
        assert_eq!(store.report(at(6000))?[0].total.sent, 20);
        assert!(store.report(at(60_000))?.is_empty());
        Ok(())
    }

    #[test]
    fn an_address_goes_by_the_name_it_was_last_looked_up_under() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut first = batch(&[traffic(600, Action::Sent, "1.1.1.1:443", 1)]);
        first.learn(&lookup(700, "new.example.com", "1.1.1.1"));
        store.write(&first)?;
        let mut second = Batch::default();
        second.learn(&lookup(100, "old.example.com", "1.1.1.1"));
        store.write(&second)?;
        assert_eq!(store.report(at(0))?[0].destinations[0].0, "new.example.com");
        Ok(())
    }

    #[test]
    fn a_destination_has_the_address_most_was_exchanged_with() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut batch = batch(&[
            traffic(600, Action::Sent, "1.1.1.1:443", 10),
            traffic(600, Action::Sent, "1.0.0.1:443", 500),
            traffic(600, Action::Sent, "9.9.9.9:443", 1),
            // Before the period asked for.
            traffic(60, Action::Sent, "8.8.8.8:443", 1),
        ]);
        batch.learn(&lookup(600, "one.example.com", "1.1.1.1"));
        batch.learn(&lookup(600, "one.example.com", "1.0.0.1"));
        store.write(&batch)?;
        let addresses = store.addresses(at(300))?;
        assert_eq!(addresses.len(), 2);
        assert_eq!(addresses["one.example.com"], "1.0.0.1".parse::<IpAddr>()?);
        assert_eq!(addresses["9.9.9.9"], "9.9.9.9".parse::<IpAddr>()?);
        Ok(())
    }

    #[test]
    fn the_history_is_still_there_when_reopened_to_read() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("made").join("history.db");
        Store::open(&path)?.write(&batch(&[traffic(600, Action::Sent, "1.1.1.1:443", 9)]))?;
        // Opening it again must not try to create the tables a second time.
        Store::open(&path)?;
        assert_eq!(Store::read(&path)?.report(at(0))?[0].total.sent, 9);
        Ok(())
    }

    #[test]
    fn old_traffic_is_added_up_by_the_hour_and_the_oldest_goes() -> Result<()> {
        const DAY: u64 = 24 * 60 * 60;
        let now = 800 * DAY;
        let mut store = Store::in_memory()?;
        let old = now - 40 * DAY;
        let mut first = batch(&[
            // Two minutes of one hour forty days back, and one of the next hour.
            traffic(old, Action::Sent, "1.1.1.1:443", 10),
            traffic(old + 120, Action::Sent, "1.1.1.1:443", 5),
            traffic(old + 3600, Action::Sent, "1.1.1.1:443", 3),
            // Yesterday stays by the minute.
            traffic(now - DAY, Action::Sent, "1.1.1.1:443", 100),
            traffic(now - DAY + 120, Action::Sent, "1.1.1.1:443", 100),
            // Two years back goes.
            traffic(now - 730 * DAY, Action::Sent, "1.1.1.1:443", 7),
        ]);
        first.learn(&lookup(now - 730 * DAY, "gone.example.com", "2.2.2.2"));
        first.learn(&lookup(now - DAY, "kept.example.com", "1.1.1.1"));
        store.write(&first)?;

        store.prune(at(now))?;
        // Pruning again changes nothing more.
        store.prune(at(now))?;

        let count = |sql: &str| -> Result<i64> {
            Ok(store.connection.query_row(sql, [], |row| row.get(0))?)
        };
        assert_eq!(count("SELECT count(*) FROM flow")?, 4);
        assert_eq!(count("SELECT sum(sent) FROM flow")?, 218);
        assert_eq!(count("SELECT count(*) FROM name")?, 1);
        assert_eq!(
            store.report(at(0))?[0].destinations[0].0,
            "kept.example.com"
        );
        Ok(())
    }

    #[test]
    fn traffic_is_spread_over_the_stretches_it_fell_in() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.write(&batch(&[
            traffic(3600, Action::Sent, "1.1.1.1:443", 10),
            traffic(3660, Action::Received, "1.1.1.1:443", 4),
            traffic(3600 + 45 * 60, Action::Sent, "2.2.2.2:443", 7),
            // Before and after the hour asked for.
            traffic(600, Action::Sent, "1.1.1.1:443", 1000),
            traffic(7200, Action::Sent, "1.1.1.1:443", 1000),
        ]))?;
        let timelines = store.timelines(at(3600), at(7200), 4)?;
        assert_eq!(timelines[r"C:\app.exe"], [(10, 4), (0, 0), (0, 0), (7, 0)]);
        Ok(())
    }

    #[test]
    fn a_destination_is_a_first_contact_once() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut first = batch(&[
            traffic(600, Action::Sent, "1.1.1.1:443", 1),
            traffic(600, Action::Sent, "9.9.9.9:443", 1),
        ]);
        first.learn(&lookup(590, "one.example.com", "1.1.1.1"));
        store.write(&first)?;
        // The same name at another address, later, isn't new; another name is.
        let mut second = batch(&[
            traffic(9000, Action::Sent, "1.0.0.1:443", 1),
            traffic(9000, Action::Sent, "2.2.2.2:443", 1),
        ]);
        second.learn(&lookup(8990, "one.example.com", "1.0.0.1"));
        second.learn(&lookup(8990, "two.example.com", "2.2.2.2"));
        store.write(&second)?;

        let all = store.contacts(at(0))?;
        let named: Vec<_> = all
            .iter()
            .map(|contact| (contact.destination.as_str(), contact.new_program))
            .collect();
        assert_eq!(
            named,
            [
                ("two.example.com", false),
                ("9.9.9.9", true),
                ("one.example.com", true),
            ]
        );
        assert_eq!(all[0].at, at(9000));
        assert_eq!(store.contacts(at(1000))?.len(), 1);
        Ok(())
    }

    #[test]
    fn an_older_database_gains_first_contacts_from_its_traffic() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("history.db");
        {
            let connection = Connection::open(&path)?;
            connection.execute_batch(SCHEMA)?;
            connection.execute_batch(
                "INSERT INTO program (id, path) VALUES (1, 'app');
                 INSERT INTO flow VALUES (10, 1, 6, '1.1.1.1', 443, 5, 0, 0);
                 INSERT INTO flow VALUES (20, 1, 6, '1.1.1.1', 443, 5, 0, 0);
                 INSERT INTO flow VALUES (30, 1, 6, '2.2.2.2', 443, 5, 0, 0);
                 INSERT INTO name VALUES ('1.1.1.1', 'one.example.com', 100);",
            )?;
        }
        // Until the collector opens it, it reads as it is, with no first contacts.
        let old = Store::read(&path)?;
        assert_eq!(old.report(at(0))?[0].total.sent, 15);
        assert!(old.contacts(at(0))?.is_empty());
        drop(old);

        Store::open(&path)?;
        let contacts = Store::read(&path)?.contacts(at(0))?;
        assert_eq!(contacts.len(), 2);
        assert_eq!(contacts[0].destination, "2.2.2.2");
        assert_eq!(contacts[0].at, at(30 * 60));
        assert_eq!(contacts[1].destination, "one.example.com");
        assert_eq!(contacts[1].at, at(10 * 60));
        Ok(())
    }

    #[test]
    fn reading_a_database_that_was_never_made_fails() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Store::read(&folder.path().join("none.db")).is_err());
    }
}
