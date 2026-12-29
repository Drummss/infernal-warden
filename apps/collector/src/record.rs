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
use infernal_net::{Action, Capture, Event, Launch, Protocol, Traffic};
use infernal_store::{Batch, Store};

use crate::{here::Here, summary};

/// How long to wait for an event before checking whether to stop or write.
const TICK: Duration = Duration::from_millis(200);
/// How often what was gathered is written to the history.
const WRITE_EVERY: Duration = Duration::from_secs(5);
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
    while matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Empty))
        && deadline.is_none_or(|at| Instant::now() < at)
    {
        if written.elapsed() >= WRITE_EVERY {
            write(&mut store, &mut batch)?;
            written = Instant::now();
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
    /// kernel's two processes by name, and one that can't be opened by its ID.
    fn path(&mut self, pid: u32) -> &str {
        self.known.entry(pid).or_insert_with(|| match pid {
            0 => String::from("Idle"),
            4 => String::from("System"),
            _ => infernal_net::image_path(pid)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("pid {pid}")),
        })
    }
}
