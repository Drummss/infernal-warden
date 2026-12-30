# Changelog

What changed in each version, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com), and versions follow
[Semantic Versioning](https://semver.org).

## Unreleased

## 0.1.0 - 2026-12-30

The first version.

### Added

- A collector that records each program's network activity from Windows' event stream,
  as a service or from a terminal.
- A history kept minute by minute for 30 days and hour by hour for a year.
- A window with Programs, Destinations, New, Live and Settings pages, and a search.
- Notifications when a program uses the network for the first time.
- Who made each program, whether it is signed, and which services a service host runs.
- The country and network of each destination, from databases kept on the computer.
- Blocking a program through Windows Firewall.
- Installing, replacing and uninstalling both programs together from Settings, and
  starting, stopping and repairing each by itself.
- An icon in the notification area that the app stays behind when its window is closed.
- A notice when the databases of places are old or another version is installed.
- Checks on GitHub for every push, and a draft release built from each version tag: a
  zip and a manifest that lists it, with an attestation of where they were built.
- Signed releases: the manifest is signed with a key kept off GitHub, and the programs
  carry its public half to check with, and that of a spare key.
- A version on the live feed, and a notice when the collector and the app differ in it.
- Updates: Settings checks GitHub for a later release when asked, or automatically if
  turned on, and installs one after checking its signature, version and hashes.
- A welcome on the first run, which offers to install, to record without installing or
  to look around first.
- Recording without installing, started and stopped from the app.
- Starting at sign-in, behind the icon in the notification area, for an installed copy.
