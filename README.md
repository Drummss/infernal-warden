# Infernal Supervisor

Shows which programs on this computer send what over the network, and where to.

Windows reports every connection, send and receive with the process behind it, and every
DNS lookup with its answers, through Event Tracing for Windows. The supervisor reads both,
so it needs no driver. It sees destinations and sizes, not contents.

## Layout

- `crates/infernal-net` subscribes to the events and names the program behind each one.
- `crates/infernal-store` keeps the history in a SQLite database: totals for each minute,
  program and remote end, the names that addresses were looked up under, and when each
  program first reached each destination.
- `crates/infernal-places` tells which country and network an address is in, from two
  databases kept on this computer.
- `crates/infernal-install` installs the programs for the whole computer, controls the
  collector's service, and reports what is installed.
- `apps/collector` records into the history, as a service or from a terminal, and reports
  from it.
- `apps/viewer` is the window: each program that used the network, and where its traffic
  went.

## Installing

Run the viewer from wherever it was built or unpacked, with `supervisor-collector.exe`
beside it, and open Settings. Each part is listed with whether it is installed, where, at
which version, and for the collector whether its service is running, and has buttons to
install, replace, start, stop and uninstall it. Windows asks for administrator rights each
time, since the parts install for the whole computer:

- The collector becomes a Windows service that records from boot, whoever is signed in.
- The viewer gets a Start Menu shortcut.

Both go in `%ProgramFiles%\Infernal Supervisor`, which only administrators can write to,
and the install is listed in Settings > Apps. The same changes can be made from a terminal:

```powershell
.\target\debug\supervisor-collector.exe setup install
```

`setup` takes `install`, `uninstall`, `start` or `stop`, and then `collector` or `viewer`
to change only one. Uninstalling leaves the history. If the service stops by itself,
`collector.log` beside the history says why.

## Where destinations are

Settings has a Places card with a Download button. It fetches two databases from
`download.db-ip.com` into `%LocalAppData%\Infernal Supervisor\places`: DB-IP's free
"IP to Country Lite" and "IP to ASN Lite", which DB-IP publishes each month under the
Creative Commons Attribution 4.0 licence. With them, each destination is followed by its
country and the organisation whose network it is in, the Destinations page says so under
the name, and the search finds destinations by either.

Looking a destination up reads those files and tells nobody. The download is the only
time the supervisor itself uses the network, and only when the button is pressed; the
databases stay as they were fetched until it is pressed again.

## Blocking a program

The Programs page has a Block button for the chosen program, and Settings lists what is
blocked. Blocking adds two Windows Firewall rules for the program's path, one for each
direction, in a group called Infernal Supervisor, so Windows does the blocking whether or
not anything of the supervisor is running, and the rules show in Windows' own firewall
console. Windows asks for administrator rights each time. From a terminal:

```powershell
.\target\debug\supervisor-collector.exe block "C:\Tools\updater.exe"
```

`unblock` removes the rules and `blocked` lists the programs that have them. A service
host can't be blocked from the window, since every copy of `svchost.exe` shares one path.
Uninstalling leaves the rules in place.

## Recording by hand

The collector also records from a terminal without being installed. Starting a trace
session needs administrator rights, so use an elevated one:

```powershell
cargo build
.\target\debug\supervisor-collector.exe record
```

It runs until Ctrl+C, printing each event, then a summary of the run. `--seconds 30` stops
it by itself, `--quiet` leaves out the events, and `--loopback` keeps traffic between
programs on this computer. It takes the trace session over from the service, so stop the
service first.

## Reading the history

This needs no special rights:

```powershell
.\target\debug\supervisor-collector.exe report --hours 24
```

The history is at `%ProgramData%\Infernal Supervisor\history.db`, which the collector
writes as administrator and anyone can read. `--database` names another file. Traffic is
kept minute by minute for 30 days and hour by hour for a year, then dropped.

## The window

```powershell
cargo run -p infernal-viewer
```

It needs no special rights either, and looks back over the last hour, 24 hours or 7 days:

- Programs lists each program that used the network, most sent first, and shows the chosen
  one's traffic over the period and its destinations with their ports, sizes and
  connections.
  Under its path it says what the file calls itself and whether Windows accepts its
  signature. A copy of `svchost.exe` is named with the Windows services it runs, as in
  `svchost.exe [Dnscache]`, since its path alone says little.
- Destinations turns that around: each place traffic went, and the programs that reached
  it.
- New lists the destinations each program reached for the first time, newest first, and
  marks the programs that had never used the network before. Its tab counts those that
  arrived since it was last looked at, and a program using the network for the first
  time shows a Windows notification.

The search box narrows either list to the programs and destinations with the text in
their names. The window reads the history again every five seconds, so what the collector
records while it is open shows by itself. A path after the command, as in
`cargo run -p infernal-viewer -- target\check.db`, opens another database.

The viewer puts an icon in the taskbar's notification area and stays behind it when its
window is closed, so the notifications go on. A click on the icon opens the window again,
and its menu also quits. Started a second time, as from the Start Menu, it asks the copy
already running to show its window and leaves; a copy opened on another database runs
beside it. If the icon can't be shown, closing the window quits as usual.

A strip under the toolbar says when something wants updating: the databases of places
once they are over 35 days old, with a button that fetches new ones, and the installed
programs when this copy is another version, with a button to Settings. Either can be
dismissed until the window is next opened.

The Live page shows what is happening now: the collector serves a feed on a named pipe,
`\\.\pipe\infernal-supervisor-live`, with what each program exchanged in each second, and
the window follows it while open. Like the history, anyone signed in to this computer may
read it, and it only goes one way. The light in the toolbar is green while a collector is
serving the feed, however it was started.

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
