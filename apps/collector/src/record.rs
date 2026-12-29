//! The recording itself: reads the events, names the program behind each, and writes what
//! they add up to into the history every few seconds.

use std::{
    collections::HashMap,
    net::IpAddr,
    path::PathBuf,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result};
use infernal_net::{
    Action, Capture, Event, Launch, Protocol, Traffic,
    live::{self, Activity},
};
use infernal_store::{Batch, Store};

use crate::{here::Here, summary};

/// How long to wait for an event before checking whether to stop or write.
const TICK: Duration = Duration::from_millis(200);
/// How often what was gathered is written to the history.
const WRITE_EVERY: Duration = Duration::from_secs(5);
/// How often what just happened is sent to whoever is watching.
const LIVE_EVERY: Duration = Duration::from_secs(1);
/// How often old history is made smaller.
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);

pub struct Options {
    pub database: PathBuf,
    /// Stop after this many seconds; otherwise run until told to.
    pub seconds: Option<u64>,
    /// Print each event.
    pub print: bool,
    /// Keep traffic between programs on this computer.
    pub loopback: bool,
    /// Print what the run recorded when it ends.
    pub summary: bool,
}

/// Records until `stopped` hears something or its sender goes, or the time is up.
pub fn record(options: &Options, stopped: &Receiver<()>) -> Result<()> {
    let mut store = Store::open(&options.database)?;
    store
        .prune(SystemTime::now())
        .context("making old history smaller")?;
    let (events, incoming) = mpsc::channel();
    let started = SystemTime::now();
    let capture = Capture::start(events)?;

    let deadline = options
        .seconds
        .map(|seconds| Instant::now() + Duration::from_secs(seconds));
    let mut programs = Programs::default();
    let mut here = Here::default();
    let mut names: HashMap<IpAddr, String> = HashMap::new();
    let mut batch = Batch::default();
    let mut written = Instant::now();
    let mut pruned = Instant::now();
    // Recording goes on without the feed, which another collector may already serve.
    let feed = live::serve()
        .inspect_err(|error| eprintln!("No live feed: {error:#}"))
        .ok();
    let mut happening = Happening::default();
    let mut sent = Instant::now();
    while matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Empty))
        && deadline.is_none_or(|at| Instant::now() < at)
    {
        if written.elapsed() >= WRITE_EVERY {
            write(&mut store, &mut batch)?;
            written = Instant::now();
        }
        if sent.elapsed() >= LIVE_EVERY {
            if let Some(feed) = &feed {
                feed.send(&happening.take(&names));
            }
            sent = Instant::now();
        }
        if pruned.elapsed() >= PRUNE_EVERY {
            store
                .prune(SystemTime::now())
                .context("making old history smaller")?;
            pruned = Instant::now();
        }
        let event = match incoming.recv_timeout(TICK) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match event {
            Event::Lookup(lookup) => {
                if options.print {
                    let addresses: Vec<String> =
                        lookup.addresses.iter().map(ToString::to_string).collect();
                    println!(
                        "{:<28} looked up {} -> {}",
                        summary::file_name(programs.path(lookup.pid)),
                        lookup.name,
                        addresses.join(", ")
                    );
                }
                for address in &lookup.addresses {
                    names.insert(*address, lookup.name.clone());
                }
                batch.learn(&lookup);
            }
            Event::Launch(launch) => programs.launched(launch),
            Event::Traffic(traffic) => {
                if !options.loopback && here.stays(&traffic) {
                    continue;
                }
                let program = programs.path(traffic.pid);
                if options.print {
                    println!(
                        "{:<28} {}",
                        summary::file_name(program),
                        describe(&traffic, &names)
                    );
                }
                batch.record(program, &traffic);
                if feed.as_ref().is_some_and(|feed| feed.watchers() > 0) {
                    happening.add(program, &traffic);
                }
            }
        }
    }
    drop(capture);
    write(&mut store, &mut batch)?;
    if options.summary {
        // The history is by the minute, so this takes in the rest of the minute the
        // recording started in.
        println!("\n{}", summary::render(&store.report(started)?));
    }
    Ok(())
}

/// What happened since the live feed was last sent, added up for each program and
/// remote end.
#[derive(Default)]
struct Happening {
    flows: HashMap<Flow, Counts>,
}

/// A program's path, and the remote end's address, protocol and port.
type Flow = (String, IpAddr, Protocol, u16);
/// Bytes sent, bytes received and connections opened.
type Counts = (u64, u64, u64);

impl Happening {
    fn add(&mut self, program: &str, traffic: &Traffic) {
        let (sent, received, connections) = self
            .flows
            .entry((
                program.to_owned(),
                traffic.remote.ip(),
                traffic.protocol,
                traffic.remote.port(),
            ))
            .or_default();
        match traffic.action {
            Action::Connected | Action::Accepted => *connections += 1,
            Action::Sent => *sent += traffic.bytes,
            Action::Received => *received += traffic.bytes,
        }
    }

    /// Empties this into the feed's activities, with addresses called by their `names`.
    fn take(&mut self, names: &HashMap<IpAddr, String>) -> Vec<Activity> {
        let at = SystemTime::now();
        self.flows
            .drain()
            .map(
                |((program, address, protocol, port), (sent, received, connections))| Activity {
                    at,
                    program,
                    destination: match names.get(&address) {
                        Some(name) => name.clone(),
                        None => address.to_string(),
                    },
                    protocol,
                    port,
                    sent,
                    received,
                    connections,
                },
            )
            .collect()
    }
}

/// Moves what `batch` holds into the history.
fn write(store: &mut Store, batch: &mut Batch) -> Result<()> {
    if !batch.is_empty() {
        store
            .write(&std::mem::take(batch))
            .context("writing to the history")?;
    }
    Ok(())
}

fn describe(traffic: &Traffic, names: &HashMap<IpAddr, String>) -> String {
    let protocol = match traffic.protocol {
        Protocol::Tcp => "tcp",
        Protocol::Udp => "udp",
    };
    let to = match names.get(&traffic.remote.ip()) {
        Some(name) => format!("{name} ({})", traffic.remote),
        None => traffic.remote.to_string(),
    };
    match traffic.action {
        Action::Connected => format!("{protocol} connected to {to}"),
        Action::Accepted => format!("{protocol} accepted from {to}"),
        Action::Sent => format!("{protocol} sent {} bytes to {to}", traffic.bytes),
        Action::Received => format!("{protocol} received {} bytes from {to}", traffic.bytes),
    }
}

/// The program behind each process. One seen starting is known from then on. One
/// that was already running is asked for when its first event comes, which finds
/// nothing if it has exited since.
#[derive(Default)]
struct Programs {
    known: HashMap<u32, String>,
}

impl Programs {
    /// Takes `launch`'s process ID from whatever process had it before.
    fn launched(&mut self, launch: Launch) {
        self.known
            .insert(launch.pid, launch.program.to_string_lossy().into_owned());
    }

    /// The path of the executable `pid` runs, or what stands in for one: the
    /// kernel's two processes by name, and one that can't be opened by its ID. A process
    /// hosting Windows services has them after its path, as [`hosting`] writes them.
    fn path(&mut self, pid: u32) -> &str {
        self.known.entry(pid).or_insert_with(|| match pid {
            0 => String::from("Idle"),
            4 => String::from("System"),
            _ => match infernal_net::image_path(pid) {
                Some(path) => {
                    let path = path.to_string_lossy().into_owned();
                    if hosts_services(&path) {
                        let services = infernal_net::hosted().remove(&pid);
                        hosting(path, &services.unwrap_or_default())
                    } else {
                        path
                    }
                }
                None => format!("pid {pid}"),
            },
        })
    }
}

/// Whether `path` is the program Windows runs its shared services in, whose path alone
/// doesn't tell one copy's traffic from another's.
fn hosts_services(path: &str) -> bool {
    path.rsplit('\\')
        .next()
        .is_some_and(|file| file.eq_ignore_ascii_case("svchost.exe"))
}

/// A service host named with the services it runs, as in
/// `C:\Windows\System32\svchost.exe [Dnscache]`, or by its path alone if it runs none.
fn hosting(path: String, services: &[String]) -> String {
    if services.is_empty() {
        path
    } else {
        format!("{path} [{}]", services.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traffic(action: Action, remote: &str, bytes: u64) -> Traffic {
        Traffic {
            at: SystemTime::now(),
            pid: 1,
            protocol: Protocol::Tcp,
            action,
            local: "192.168.1.2:50000".parse().unwrap(),
            remote: remote.parse().unwrap(),
            bytes,
        }
    }

    #[test]
    fn a_service_host_is_named_with_its_services() {
        let host = r"C:\Windows\System32\svchost.exe";
        assert!(hosts_services(host));
        assert!(hosts_services(r"C:\Windows\System32\SvcHost.exe"));
        assert!(!hosts_services(r"C:\Tools\not-svchost.exe"));
        assert_eq!(
            hosting(
                host.to_owned(),
                &[String::from("Dhcp"), String::from("Dnscache")]
            ),
            r"C:\Windows\System32\svchost.exe [Dhcp, Dnscache]"
        );
        assert_eq!(hosting(host.to_owned(), &[]), host);
    }

    #[test]
    fn what_happens_is_added_up_until_it_is_sent() {
        let mut happening = Happening::default();
        happening.add("app", &traffic(Action::Connected, "1.1.1.1:443", 0));
        happening.add("app", &traffic(Action::Sent, "1.1.1.1:443", 100));
        happening.add("app", &traffic(Action::Sent, "1.1.1.1:443", 50));
        happening.add("app", &traffic(Action::Received, "1.1.1.1:443", 7));
        let names = HashMap::from([("1.1.1.1".parse().unwrap(), String::from("one.example"))]);
        let sent = happening.take(&names);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].destination, "one.example");
        assert_eq!(
            (sent[0].sent, sent[0].received, sent[0].connections),
            (150, 7, 1)
        );
        assert!(happening.take(&names).is_empty());
    }
}
