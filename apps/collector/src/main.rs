//! Records what each program on this computer does on the network, and reports it.
//!
//! `record` watches from a terminal until it is stopped. Installed, the same recording runs
//! as a Windows service from boot (`service`, which only Windows starts). `setup` installs
//! and removes the programs and controls the service, and `update` replaces them with a
//! downloaded release; both ask for administrator rights.

#[cfg(windows)]
mod here;
#[cfg(windows)]
mod record;
#[cfg(windows)]
mod service;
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
        path::PathBuf,
        sync::mpsc,
        time::{Duration, SystemTime},
    };

    use anyhow::{Context, Result};
    use clap::{Parser, Subcommand, ValueEnum};
    use infernal_install::{Component, Layout, setup};
    use infernal_store::Store;

    use crate::{record, service, summary};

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
            /// Stop once this file appears, which is how the viewer stops a recording
            /// it started.
            #[arg(long, hide = true)]
            stop_file: Option<PathBuf>,
            #[arg(long, hide = true)]
            report: Option<PathBuf>,
        },
        /// Print where each program sent how much, from the history.
        Report {
            /// How far back to go.
            #[arg(long, default_value_t = 24)]
            hours: u64,
        },
        /// Install or remove Infernal Warden's programs, or start or stop the service
        /// that records. Asks for administrator rights.
        Setup {
            action: Change,
            /// The one program to install or remove; both if left out.
            component: Option<Part>,
            /// Where to write what went wrong, for the program that started this one.
            #[arg(long, hide = true)]
            report: Option<PathBuf>,
        },
        /// Replace the installed programs with a release downloaded to a folder, once
        /// its signature and files are checked. Asks for administrator rights.
        Update {
            /// The folder holding the release's manifest, signature and download.
            from: PathBuf,
            #[arg(long, hide = true)]
            report: Option<PathBuf>,
        },
        /// Keep a program off the network with Windows Firewall rules. Asks for
        /// administrator rights.
        Block {
            /// The program's full path.
            program: PathBuf,
            #[arg(long, hide = true)]
            report: Option<PathBuf>,
        },
        /// Remove the rules `block` made for a program. Asks for administrator rights.
        Unblock {
            /// The program's full path.
            program: PathBuf,
            #[arg(long, hide = true)]
            report: Option<PathBuf>,
        },
        /// Print the programs kept off the network.
        Blocked,
        /// Record as the Windows service. Only Windows starts this.
        #[command(hide = true)]
        Service,
    }

    #[derive(Clone, Copy, ValueEnum)]
    enum Change {
        Install,
        Uninstall,
        Start,
        Stop,
    }

    impl Change {
        fn action(self) -> setup::Action {
            match self {
                Change::Install => setup::Action::Install,
                Change::Uninstall => setup::Action::Uninstall,
                Change::Start => setup::Action::Start,
                Change::Stop => setup::Action::Stop,
            }
        }
    }

    #[derive(Clone, Copy, ValueEnum)]
    enum Part {
        Collector,
        Viewer,
    }

    impl Part {
        fn component(self) -> Component {
            match self {
                Part::Collector => Component::Collector,
                Part::Viewer => Component::Viewer,
            }
        }
    }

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
                stop_file,
                report,
            } => {
                let (stop, stopped) = mpsc::channel();
                let interrupted = stop.clone();
                ctrlc::set_handler(move || {
                    let _ = interrupted.send(());
                })
                .context("watching for Ctrl+C")?;
                if let Some(file) = stop_file {
                    // One left from an earlier recording isn't for this one.
                    let _ = std::fs::remove_file(&file);
                    std::thread::spawn(move || {
                        while !file.exists() {
                            std::thread::sleep(Duration::from_millis(500));
                        }
                        let _ = std::fs::remove_file(&file);
                        let _ = stop.send(());
                    });
                }
                eprintln!(
                    "Recording to {}. Ctrl+C stops and prints the summary.",
                    database.display()
                );
                finish(
                    record::record(
                        &record::Options {
                            database,
                            seconds,
                            print: !quiet,
                            loopback,
                            summary: true,
                        },
                        &stopped,
                    ),
                    report,
                )
            }
            Command::Report { hours } => {
                let since = SystemTime::now() - Duration::from_secs(hours * 60 * 60);
                let store = Store::read(&database)
                    .context("reading the history, which `record` makes on its first run")?;
                println!("{}", summary::render(&store.report(since)?));
                Ok(())
            }
            Command::Setup {
                action,
                component,
                report,
            } => finish(
                change(action.action(), component.map(Part::component)),
                report,
            ),
            Command::Update { from, report } => finish(update(&from), report),
            Command::Block { program, report } => finish(block(&program, true), report),
            Command::Unblock { program, report } => finish(block(&program, false), report),
            Command::Blocked => {
                for program in infernal_install::firewall::blocked()? {
                    println!("{program}");
                }
                Ok(())
            }
            Command::Service => service::run(),
        }
    }

    /// Ends a command that changes the computer: a failure is one line, for the viewer to
    /// show as it is, also written to `report` for the program that started this one.
    fn finish(result: Result<()>, report: Option<PathBuf>) -> Result<()> {
        if let Err(error) = result {
            let why = format!("{error:#}");
            if let Some(report) = report {
                let _ = std::fs::write(report, &why);
            }
            eprintln!("{why}");
            std::process::exit(1);
        }
        Ok(())
    }

    /// Replaces what is installed with the release in `from`, as administrator: this
    /// process if it is one, or else a copy of it that Windows is asked to run as one.
    fn update(from: &std::path::Path) -> Result<()> {
        if !infernal_install::is_elevated() {
            let exe = std::env::current_exe().context("finding this program")?;
            return infernal_install::elevate(&exe, &["update", &from.to_string_lossy()]);
        }
        let version = infernal_install::update::apply(
            &Layout::machine()?,
            from,
            infernal_update::signature::KEYS,
            &infernal_install::update::Windows,
        )?;
        println!("Version {version} is installed.");
        Ok(())
    }

    /// Blocks or unblocks `program`, as administrator: this process if it is one, or else
    /// a copy of it that Windows is asked to run as one.
    fn block(program: &std::path::Path, blocked: bool) -> Result<()> {
        if !infernal_install::is_elevated() {
            let exe = std::env::current_exe().context("finding this program")?;
            let program = program.to_string_lossy();
            let command = if blocked { "block" } else { "unblock" };
            return infernal_install::elevate(&exe, &[command, &program]);
        }
        if blocked {
            infernal_install::firewall::block(program)
        } else {
            infernal_install::firewall::unblock(program)
        }
    }

    /// Makes a change to what is installed, as administrator: this process if it is one,
    /// or else a copy of it that Windows is asked to run as one.
    fn change(action: setup::Action, component: Option<Component>) -> Result<()> {
        let exe = std::env::current_exe().context("finding this program")?;
        if !infernal_install::is_elevated() {
            let mut arguments = vec!["setup", action.id()];
            arguments.extend(component.map(Component::id));
            return infernal_install::elevate(&exe, &arguments);
        }
        let components = match component {
            Some(component) => vec![component],
            None => Component::ALL.to_vec(),
        };
        setup::run(
            &Layout::machine()?,
            action,
            &components,
            &exe,
            env!("CARGO_PKG_VERSION"),
        )
    }
}
