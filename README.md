# Infernal Warden

See which programs on your Windows computer use the network, how much they send, and
where it goes.

![The Programs page: a program's traffic over a day and each destination it reached](docs/screenshots/programs.png)

Infernal Warden records every program's network activity in the background and shows
it in a native window. It reads what Windows itself reports, so it needs no driver and
never sees the contents of anything, only who talked to where and how much. Everything it
records stays on your computer.

> **Status: early.** It has been run on Windows 11 only, on 64-bit Intel and AMD
> processors.

## What it shows

- **Programs.** Each program that used the network over the last hour, day or week, with
  a chart of its traffic and every destination it reached: ports, bytes each way and
  connections.
- **Destinations.** The same history from the other side: each place traffic went, and
  which programs reached it.
- **New.** The destinations each program reached for the first time. A program that has
  never used the network before raises a Windows notification.
- **Live.** What is being sent and received right now, second by second.
- **Who made a program.** What the file calls itself, and whether Windows accepts its
  signature. Unsigned programs stand out.
- **Which service.** Copies of `svchost.exe` are named with the Windows services they run,
  as in `svchost.exe [Dnscache]`.
- **Where a destination is.** Its country and the organisation whose network it is in,
  looked up in databases kept on your computer.
- **Blocking.** One button keeps a program off the network with Windows Firewall rules.
- **Search.** Find a program or destination by name, country or network.

| | |
|---|---|
| ![Destinations](docs/screenshots/destinations.png) | ![New destinations](docs/screenshots/new.png) |
| ![Live](docs/screenshots/live.png) | ![Settings](docs/screenshots/settings.png) |

The screenshots show made-up data.

## Privacy

A tool for seeing what phones home should not phone home.

- The history is a SQLite file on your computer and is never sent anywhere.
- There is no telemetry, no account and no crash reporting.
- Infernal Warden uses the network itself in two cases, both only when you ask:
  - **Download** in Settings fetches the databases of places, which is two files from
    `download.db-ip.com`. Looking a destination up afterwards reads those files and
    tells nobody.
  - **Check for updates** in Settings asks GitHub for the latest release, which tells
    GitHub this computer's address and nothing else. Checking automatically is off
    until you turn it on.
- It records destinations, ports and sizes. It cannot see what was sent.

## Getting it

Releases are on the project's
[Releases page](https://github.com/Drummss/infernal-warden/releases). If none is there
yet, the first hasn't been published, and building from source below is the way.

Download the zip of the latest release, unpack it anywhere and run `warden.exe`. The zip
holds two programs, which must stay side by side:

- `warden.exe`, the window.
- `warden-collector.exe`, which records.

### Building from source

You need Windows, the [Rust toolchain](https://rustup.rs) and the Visual Studio C++
build tools. Clone this repository, and in its folder:

```powershell
cargo build --release
```

That makes both programs in `target\release`.

### Verifying a download

A release is a zip and a `manifest.json` that lists the zip and each program in it with
its size and SHA-256. Both are built by GitHub from the tagged commit, with an
attestation that says so, which the [GitHub CLI](https://cli.github.com) checks:

```powershell
gh attestation verify infernal-warden-0.1.0-windows-x64.zip --repo Drummss/infernal-warden
```

To compare a file with the manifest by hand:

```powershell
Get-FileHash infernal-warden-0.1.0-windows-x64.zip -Algorithm SHA256
```

The manifest is signed by the maintainer with a key that is kept off GitHub, and
`manifest.json.sig` is that signature. Windows' own OpenSSH checks it:

```powershell
cmd /c "ssh-keygen -Y check-novalidate -n infernal-warden-release -s manifest.json.sig < manifest.json"
```

It should answer with a good signature by the key
`SHA256:ee3vtlHVOtAshYB/kpizK14jvAS2+JwiX5kUJvuMJYk`, or by the spare kept in case that
one is lost, `SHA256:G93lIH5TDccFptu0q5KrLtXG/UZcJ1q2Qlgn2ahrApw`. Their public halves
are in
[signature.rs](crates/infernal-update/src/signature.rs).

The programs themselves aren't signed with a certificate, so Windows may warn the first
time one runs.

## Installing

Run `warden.exe` with the collector beside it. The first time, with nothing installed,
it opens on a welcome that offers to install, to record without installing, or to look
around first. Settings does the same later: its **Install** button installs both programs
together, and the same card replaces them with another version or uninstalls them. Under
it, each program has a card of its own that says how it is doing, with **Repair** to
install that one again, and for the collector **Start** and **Stop**.

- The **collector** installs as a Windows service that records from boot, whoever is
  signed in.
- The **viewer** gets a Start Menu shortcut.

Both go in `%ProgramFiles%\Infernal Warden`, and the install is listed in Windows'
Settings > Apps. Windows asks for administrator rights for each change. Uninstalling
leaves your history and any firewall rules where they are.

### Without installing

**Start recording**, on the welcome and in Settings, runs the collector beside the app
without installing anything. Windows asks for administrator rights each time, and the
recording ends when you stop it or quit the app. Nothing is added to the computer but
the history.

Installing is the safer way to run it. An installed collector runs from a folder only
administrators can change. A collector run from your Downloads folder is a file any
program of yours could replace before you next approve it.

### Starting at sign-in

Once installed, the viewer's card in Settings has **Start at sign-in**. It adds the app
to the programs Windows starts for you, and the app then waits behind its icon in the
notification area without opening a window. A copy that isn't installed doesn't offer
this.

## Updating

Settings has an **Updates** card. **Check for updates** asks GitHub whether a later
release exists, and **Check automatically** does that when the app starts and once a day
after. Nothing is ever installed without you pressing **Update**.

An update is checked before anything is replaced: the release's manifest must carry the
project's signature, be a later version than yours, and match the downloaded files by
size and SHA-256. An installed copy is updated by the collector, behind one Windows
prompt: it checks the release again itself, stops the service, swaps both programs,
starts the service and puts the old programs back if anything fails. A copy that isn't
installed swaps the programs in its own folder. Either way the app then restarts, and
your history is left alone.

## Using it

**The window** reads the history again every few seconds, so it follows what is being
recorded. Closing it leaves the app in the taskbar's notification area, so notifications
about new programs keep coming; click the icon to open the window again, or use its menu
to quit.

**Places.** Settings has a Places card with a Download button. It fetches DB-IP's free
country and network databases, about 18 MB, into
`%LocalAppData%\Infernal Warden\places`. DB-IP publishes new ones each month, and the
window tells you when yours are over a month old.

**Blocking.** The Block button on a program adds two Windows Firewall rules for its path,
one for each direction, in a group called Infernal Warden. Windows does the blocking
whether or not Infernal Warden is running, and the rules show in Windows' own firewall
console. Settings lists what is blocked. A service host can't be blocked this way, since
every copy of `svchost.exe` shares one path.

**The history** is kept minute by minute for 30 days and hour by hour for a year, then
dropped. It lives at `%ProgramData%\Infernal Warden\history.db`.

### From a terminal

Everything the window does can also be done with the collector:

| Command | What it does |
|---|---|
| `warden-collector report --hours 24` | Prints where each program sent how much |
| `warden-collector record` | Records until Ctrl+C. Needs an elevated terminal |
| `warden-collector setup install` | Installs both programs and starts the service |
| `warden-collector setup uninstall` | Removes them |
| `warden-collector setup start` / `stop` | Starts or stops the service |
| `warden-collector block <path>` | Keeps a program off the network |
| `warden-collector unblock <path>` | Lets it back on |
| `warden-collector blocked` | Lists the blocked programs |

`--help` on any of them says more.

## How it works

Windows reports every connection, send and receive with the process behind it, and every
DNS lookup with its answers, through Event Tracing for Windows. The collector subscribes
to those events, names the program behind each one, and adds up what each program
exchanged with each remote address every minute. The names come from the DNS lookups the
programs themselves made, so a destination shows as the name the program asked for.

The viewer never talks to the collector to read history. It opens the same database
read-only, which is why it needs no special rights. Only the live view is fed directly,
over a one-way named pipe.

[docs/architecture.md](docs/architecture.md) goes through the parts.

## Limits

- Windows only.
- It sees destinations and sizes, not contents, and names destinations only when it saw
  the DNS lookup.
- Blocking is per program, not per destination.
- The history and the live feed can be read by anyone signed in to the computer.
- The app's **Stop recording** stops a recording the app started. One started from a
  terminal with `record` is stopped there, with Ctrl+C.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers building, the checks a change must pass and how
the window's screenshot tests work. Security problems go through
[SECURITY.md](SECURITY.md).

## License

Infernal Warden is free and open source, under either of

- the [MIT license](LICENSE-MIT), or
- the [Apache License, Version 2.0](LICENSE-APACHE),

at your option. Use it, change it and share it as you like; it comes with no warranty.

Copyright © 2026 The Infernal Warden authors.

## Credits

- The window is drawn with [GPUI](https://www.gpui.rs).
- Network events are read with [ferrisetw](https://github.com/n4r1b/ferrisetw).
- IP geolocation by [DB-IP](https://db-ip.com), under the Creative Commons Attribution
  4.0 licence. The databases are fetched by you and are not part of this repository.
