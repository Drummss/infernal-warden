# Infernal Supervisor

Shows which programs on this computer send what over the network, and where to.

Windows reports every connection, send and receive with the process behind it, and every
DNS lookup with its answers, through Event Tracing for Windows. The supervisor reads both,
so it needs no driver. It sees destinations and sizes, not contents.

## Layout

- `crates/infernal-net` subscribes to the events and names the program behind each one.
- `crates/infernal-store` keeps the history in a SQLite database: totals for each minute,
  program and remote end, and the names that addresses were looked up under.
- `apps/collector` records into the history and reports from it.
- `apps/viewer` is the window: each program that used the network, and where its traffic
  went.

## Recording

Starting a trace session needs administrator rights, so record from an elevated terminal:

```powershell
cargo build
.\target\debug\supervisor-collector.exe record
```

It runs until Ctrl+C, printing each event, then a summary of the run. `--seconds 30` stops
it by itself, `--quiet` leaves out the events, and `--loopback` keeps traffic between
programs on this computer.

## Reading the history

This needs no special rights:

```powershell
.\target\debug\supervisor-collector.exe report --hours 24
```

The history is at `%ProgramData%\Infernal Supervisor\history.db`, which the collector
writes as administrator and anyone can read. `--database` names another file.

## The window

```powershell
cargo run -p infernal-viewer
```

It needs no special rights either. It lists the programs that used the network over the
last hour, 24 hours or 7 days, most sent first, and shows the chosen one's destinations
with their ports, sizes and connections. It reads the history again every five seconds, so
what the collector records while it is open shows by itself. A path after the command,
as in `cargo run -p infernal-viewer -- target\check.db`, opens another database.

The window is built with GPUI through `gpui-kit`, in the same way as the Infernal Daemon
desktop app. `src/app.rs` owns the state; the pieces in `src/components/` keep none and
end with tests that draw them. Those tests compare what they draw with the screenshots in
`apps/viewer/snapshots/`. A test with no screenshot saves one and fails, so it is looked at
before it is kept; `UPDATE_SNAPSHOTS=1` replaces the screenshots of a view that changed on
purpose, and a mismatch writes what was drawn and a diff under `target/ui-snapshots/`.

The executable's icon is `apps/viewer/assets/supervisor.ico`, drawn from
`supervisor-icon.svg` beside it at each size Windows asks for, and linked in by `build.rs`.

## Checking a change

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```
