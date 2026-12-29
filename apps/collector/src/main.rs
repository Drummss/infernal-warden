//! Records what each program on this computer does on the network, and reports it.

#[cfg(windows)]
mod here;
#[cfg(windows)]
mod summary;

#[cfg(not(windows))]
fn main() {
    eprintln!("The collector reads Windows' event stream, so it runs only on Windows.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    windows::run()
}

#[cfg(windows)]
mod windows {
    use std::{
        collections::HashMap,
        net::IpAddr,
        path::{Path, PathBuf},
        sync::mpsc::{self, RecvTimeoutError},
        time::{Duration, Instant, SystemTime},
    };

    use anyhow::{Context, Result};
    use clap::{Parser, Subcommand};
    use infernal_net::{Action, Capture, Event, Launch, Protocol, Traffic};
    use infernal_store::{Batch, Store};

    use crate::{here::Here, summary};

    /// Shows which programs send what over the network.
    #[derive(Parser)]
    #[command(version)]
    struct Args {
        /// The history's database; by default one for the whole computer.
        #[arg(long, global = true)]
        database: Option<PathBuf>,
        #[command(subcommand)]
        command: Command,
    }

    #[derive(Subcommand)]
    enum Command {
        /// Watch the network and add what happens to the history. Needs administrator
        /// rights.
        Record {
            /// Stop after this many seconds; otherwise run until Ctrl+C.
            #[arg(long)]
            seconds: Option<u64>,
            /// Don't print each event.
            #[arg(long)]
            quiet: bool,
            /// Keep traffic between programs on this computer.
            #[arg(long)]
            loopback: bool,
        },
        /// Print where each program sent how much, from the history.
        Report {
            /// How far back to go.
            #[arg(long, default_value_t = 24)]
            hours: u64,
        },
    }

    /// How long to wait for an event before checking whether to stop or write.
    const TICK: Duration = Duration::from_millis(200);
    /// How often what was gathered is written to the history.
    const WRITE_EVERY: Duration = Duration::from_secs(5);

    pub fn run() -> Result<()> {
        let args = Args::parse();
        let database = match args.database {
            Some(path) => path,
            None => infernal_store::default_path()?,
        };
        match args.command {
            Command::Record {
                seconds,
                quiet,
                loopback,
            } => record(&database, seconds, quiet, loopback),
            Command::Report { hours } => {
                let since = SystemTime::now() - Duration::from_secs(hours * 60 * 60);
                let store = Store::read(&database)
                    .context("reading the history, which `record` makes on its first run")?;
                println!("{}", summary::render(&store.report(since)?));
                Ok(())
            }
        }
    }

    fn record(database: &Path, seconds: Option<u64>, quiet: bool, loopback: bool) -> Result<()> {
        let mut store = Store::open(database)?;
        let (events, incoming) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        ctrlc::set_handler(move || {
            let _ = stop.send(());
        })
        .context("watching for Ctrl+C")?;
        let started = SystemTime::now();
        let capture = Capture::start(events)?;
        eprintln!(
            "Recording to {}. Ctrl+C stops and prints the summary.",
            database.display()
        );

        let deadline = seconds.map(|seconds| Instant::now() + Duration::from_secs(seconds));
        let mut programs = Programs::default();
        let mut here = Here::default();
        let mut names: HashMap<IpAddr, String> = HashMap::new();
        let mut batch = Batch::default();
        let mut written = Instant::now();
        while stopped.try_recv().is_err() && deadline.is_none_or(|at| Instant::now() < at) {
            if written.elapsed() >= WRITE_EVERY {
                write(&mut store, &mut batch)?;
                written = Instant::now();
            }
            let event = match incoming.recv_timeout(TICK) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match event {
                Event::Lookup(lookup) => {
                    if !quiet {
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
                    if !loopback && here.stays(&traffic) {
                        continue;
                    }
                    let program = programs.path(traffic.pid);
                    if !quiet {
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
        // The history is by the minute, so this takes in the rest of the minute the
        // recording started in.
        println!("\n{}", summary::render(&store.report(started)?));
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
}
