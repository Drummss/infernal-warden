# Security

Infernal Warden runs a service with high privileges and can change firewall rules, so
problems here are taken seriously.

## Reporting a problem

Please don't open a public issue for a vulnerability. Use the **Report a vulnerability**
button under the repository's Security tab, which opens a private report only the
maintainers can see. Say what you found, how to reproduce it, and which version or commit
you were on.

Only the latest version is supported.

## What the design relies on

These are the properties a report is most likely to be about:

- **The install folder is administrator-only.** Both programs install to
  `%ProgramFiles%\Infernal Warden`, so nobody without administrator rights can replace
  the program the service runs.
- **The viewer never runs elevated.** Changes that need administrator rights go through
  the collector's command line, each behind its own Windows prompt.
- **The live feed is one-way.** The named pipe sends and never reads, and refuses remote
  clients.
- **The history is readable by every user of the computer.** That is deliberate, so the
  viewer needs no special rights, and it means the history is not private between people
  who share a computer.
- **Nothing is sent anywhere.** The only network use is the download of the databases of
  places and the check for a later release, each when asked. Checking for releases
  automatically is off until turned on.
- **An update is the project's or it isn't installed.** A release's manifest is signed
  with a key kept off GitHub, whose public half is built into both programs, beside
  that of a spare. The elevated collector checks the signature, the version and every
  file's hash itself, in a folder only administrators can write to, and refuses a
  release that is not later than the one installed.
- **A copy that isn't installed is only as safe as its folder.** Recording without
  installing runs the collector elevated from wherever it was unpacked, which other
  programs of the same user may be able to change. Installing is the safer way.
