# Architecture

Infernal Warden is two programs and the libraries they share. The collector records;
the viewer shows. They meet at a SQLite database, and for the live view at a named pipe.

```
 Windows (ETW)            collector                     viewer
 ───────────────          ─────────────────             ──────────────────
 Kernel-Network  ─┐
 DNS-Client      ─┼─▶  infernal-net  ─▶  infernal-store ─▶  history.db ─▶  reads it
 Kernel-Process  ─┘         │                                              read-only
                            └────────▶  named pipe  ─────────────────────▶ Live page
```

## The parts

| Path | What it is |
|---|---|
| `crates/infernal-net` | Subscribes to Windows' events, names the program and services behind each, and carries the live feed |
| `crates/infernal-store` | The history: a SQLite database of what each program exchanged with each remote end |
| `crates/infernal-places` | Tells which country and network an address is in, from databases on this computer |
| `crates/infernal-install` | Installs the programs, controls the service, manages firewall rules, and reports what is installed |
| `crates/infernal-update` | A release's manifest, whether the project signed it, fetching one, and swapping the programs in a folder for it |
| `apps/collector` | `warden-collector`: records as a service or from a terminal, and is the command line |
| `apps/viewer` | `warden`: the window |
| `tools/release` | Packs a release's download and manifest, and signs and checks a manifest. Never shipped |

## Recording

Windows reports network activity through Event Tracing for Windows. The collector listens
to three providers:

- **Kernel-Network** for every TCP and UDP connection, send and receive, with the process
  ID behind it.
- **DNS-Client** for every lookup and its answers, which is how an address gets a name.
- **Kernel-Process** for programs starting, so a short-lived process is named before it
  exits.

Starting a trace session needs administrator rights, which is why the collector runs as a
service. It adds up what each program exchanged with each remote address and port in each
minute and writes that once a minute. Traffic that never leaves the computer is left out.

## The history

`%ProgramData%\Infernal Warden\history.db` holds:

- `flow`: bytes sent and received and connections opened, by minute, program, protocol,
  address and port.
- `name`: the names addresses were looked up under, and when.
- `contact`: when each program first reached each destination.

Minutes older than 30 days are added up into hours, and anything older than a year is
dropped. The collector writes the file as administrator; anyone signed in can read it.
The database carries a version, and a newer collector upgrades an older file in place.

## The live feed

The collector serves a one-way named pipe, `\\.\pipe\infernal-warden-live`, with
what each program exchanged in each second, as tab-separated lines. The viewer follows it
while its window is open. It accepts no input and refuses remote clients.

The first line each reader gets names the feed's version, `live::VERSION`, which goes up
whenever an older reader would misread the lines. A viewer that meets another version
shows nothing from the feed and says whether the collector or the app is the older one.

## The viewer

The window is built with GPUI through `gpui-kit`.

- `src/app.rs` owns the state, and each page has a file under `src/app/`.
- `src/components/` holds the pieces pages are drawn from. They keep no state.
- Everything the window gets from the outside world comes through a small trait with two
  implementations: the real one, and a fixture for tests. That covers the history, the
  install, the live feed, notifications, program identity, the firewall, the databases
  of places, recording without installing, updates and starting at sign-in.

Slow work, such as reading the database or checking a signature, runs off the window's
thread.

The app keeps to one running copy. Closing the window leaves it behind an icon in the
notification area, where a watch that belongs to the app, not the window, goes on looking
for programs that are new to the network. Started with `--hidden`, as Windows starts it
at sign-in, it opens no window until asked.

What the app remembers, such as whether to look for updates, is a small text file in
`%LocalAppData%\Infernal Warden`.

`src/app/upkeep.rs` is the app looking after itself: the welcome a first run gets,
recording without installing, updates and starting at sign-in.

## Updating

The programs hold no network code. The viewer fetches a release the way it fetches the
databases of places, by running Windows' own PowerShell: first `manifest.json` and its
signature, then, if the signed manifest names a later version, the zip.

An installed copy hands the downloaded folder to `warden-collector update`, which runs
elevated and trusts nothing the viewer did. It copies the files into `.update` under the
install folder, where only administrators can write, and there checks the signature, the
version and every hash again before it stops the service. The programs are swapped by
renaming the old ones aside, so a failure at any step renames them back and starts the
service again. A release that is not later than the one installed is refused, so an old
signed release can't be used to go backwards.

A copy that isn't installed does the same swap in its own folder, without elevation.

Recording without installing runs `warden-collector record` elevated, and tells it to stop by
writing a file it watches for, since a program without those rights can't signal one
that has them.

## Installing and rights

Only these need administrator rights: installing, updating or removing the programs,
starting or stopping the service, recording without the service, and changing firewall
rules. The viewer never runs
elevated. For each of those it runs the collector's command line, which asks Windows to
run a copy of itself as administrator, so every change is one visible prompt.

Both programs install to `%ProgramFiles%\Infernal Warden`, which only administrators
can write to, so nobody without those rights can swap the program the service runs.

## Unsafe code

Unsafe code is denied across the workspace and allowed in three files: the two in
`infernal-net` that call Windows directly, `process.rs` and `services.rs`, where each
block says why it is sound, and the collector's `service.rs`, where the entry point
Windows calls a service through is generated. Where a safe route exists it is taken, even a slower
one: elevation, shortcuts, firewall rules, signatures and notifications go through
Windows PowerShell.
