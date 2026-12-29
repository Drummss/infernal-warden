# Contributing

Thanks for looking. This covers building the project, the checks a change must pass, and
the conventions the code keeps to. [docs/architecture.md](docs/architecture.md) explains
how the parts fit together.

## Building

You need Windows, the [Rust toolchain](https://rustup.rs) and the Visual Studio C++ build
tools. `rust-toolchain.toml` picks the compiler version.

```powershell
cargo build
```

Run the window on the shared history, or on another database:

```powershell
cargo run -p infernal-viewer
```

```powershell
cargo run -p infernal-viewer -- target\check.db
```

A copy opened on another database runs beside any other, which is handy while developing.

Record without installing anything, from an elevated terminal:

```powershell
.\target\debug\warden-collector.exe record --database target\check.db
```

`--seconds 30` stops it by itself, `--quiet` leaves out the events, and `--loopback` keeps
traffic between programs on this computer. Recording takes the trace session over from an
installed service, so stop the service first.

## Checks

A change must pass all three:

```powershell
cargo fmt --check
```

```powershell
cargo clippy --locked --all-targets -- -D warnings
```

```powershell
cargo test --locked
```

Nothing in the tests needs administrator rights or the network. Two tests in
`infernal-places` are ignored by default: one downloads the real databases and one reads
them from `target/places`.

## Screenshot tests

The viewer's tests draw the real window without a screen and compare it with the images
in `apps/viewer/snapshots/`.

- A test with no image saves one and fails, so a person looks at it before it is kept.
- `UPDATE_SNAPSHOTS=1 cargo test -p infernal-viewer` replaces the images of views that
  changed on purpose. Look at what changed before committing it.
- A mismatch writes what was drawn, and a diff, under `target/ui-snapshots/`.
- The images only match on a machine with the same graphics driver as the one that made
  them, and the checks on GitHub have no graphics adapter. They run with
  `SKIP_SNAPSHOTS=1`, which compares no images and runs the rest of each test. So run
  the tests yourself before a change to a view goes in.

The images in `docs/screenshots/` are copies of a few of these for the README. Copy them
again when the views they show change.

## Conventions

- **Unsafe code** is denied. If a change needs it, keep it in one file, allow it there,
  and say above each block why it is sound.
- **Tests come with the change.** Anything that reaches outside the program goes through
  a trait with a fixture, so the window can be tested against made-up data.
- **Comments say what is true now**, not how the code got there.
- **Commit messages** follow [Conventional Commits](https://www.conventionalcommits.org):
  `feat: ...`, `fix(viewer): ...`, `docs: ...`.
- **Line endings** are LF.

## Licence

The project is under the [MIT license](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at the user's choice. Unless you say
otherwise, anything you contribute is under both, with no further terms.

## Releases

Every push and pull request runs the checks above on GitHub. Pushing a tag such as
`v0.2.0` builds that commit, packs it and leaves a draft release, which only the
maintainer can sign and publish. The tag must be the version in `Cargo.toml`.

To pack what a release would hold from your own build:

```powershell
cargo build --release --locked
cargo run --release -p infernal-release -- package
```

That writes the zip and `manifest.json` in `target\dist`.

### Publishing, for the maintainer

A draft becomes a release once its manifest is signed with the project's key, whose
private half stays in the maintainer's SSH agent and whose public half is in
`crates/infernal-update/src/signature.rs`. A second key there is a spare. If the first
is ever lost, `sign --spare` signs with it, and that release should carry a new key in
place of the lost one.

1. Check the draft was built from the tag: `gh attestation verify` on its zip.
2. Download the draft's `manifest.json` and zip into one folder.
3. Sign, which asks the SSH agent for the key, then check what was signed:

   ```powershell
   cargo run -p infernal-release -- sign path\to\manifest.json
   cargo run -p infernal-release -- verify path\to\manifest.json
   ```

4. Add `manifest.json.sig` to the draft and publish it.

Signing is the one step that says a release is the project's, so read the version and
hashes it prints before approving the key's use.

## Things that need a person

Installing, updating, the service, recording without installing, starting at sign-in,
firewall rules and the notification-area icon can't be covered by the automated tests. If a change touches them, say in the pull request what you tried
by hand.
