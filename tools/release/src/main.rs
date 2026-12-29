//! Makes a release of Infernal Warden, and is never shipped in one.
//!
//! The release build packs programs already built into the zip people download and the
//! manifest that lists what is in it:
//!
//! ```text
//! cargo build --release --locked
//! cargo run --release -p infernal-release -- package
//! ```
//!
//! The maintainer then signs that manifest with the project's key, which an SSH agent
//! holds, and anyone can check the result:
//!
//! ```text
//! cargo run -p infernal-release -- sign manifest.json
//! cargo run -p infernal-release -- verify manifest.json
//! ```

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use infernal_install::Component;
use infernal_update::{
    File, MANIFEST, Manifest, Part,
    signature::{self, KEYS, NAMESPACE, SIGNATURE},
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// The files a download carries beside the programs.
const LICENCES: [&str; 2] = ["LICENSE-MIT", "LICENSE-APACHE"];

/// What the download says of itself.
const README: &str = "\
Infernal Warden shows which programs on this computer use the network, and where
their traffic goes.

Run warden.exe. It can record without being installed, and its Settings page
installs it for the whole computer.

These programs aren't signed with a certificate, so Windows may warn the first
time one runs. To check this download is the one that was published, see
https://github.com/Drummss/infernal-warden#verifying-a-download

Licensed under MIT or Apache-2.0, at your choice. See LICENSE-MIT and
LICENSE-APACHE.
";

#[derive(Parser)]
#[command(about = "Packs a release of Infernal Warden")]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Writes the download and its manifest from built programs.
    Package {
        /// The folder the programs were built in.
        #[arg(long, default_value = "target/release")]
        from: PathBuf,
        /// The repository's folder, where the licences are.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// The folder to write the release in.
        #[arg(long, default_value = "target/dist")]
        out: PathBuf,
    },
    /// Signs a manifest with the project's key, which an SSH agent must hold, and
    /// writes the signature beside it.
    Sign {
        /// The manifest to sign.
        #[arg(default_value = "target/dist/manifest.json")]
        manifest: PathBuf,
    },
    /// Checks a manifest's signature, and any of the release's files beside it.
    Verify {
        /// The manifest, with its signature beside it.
        #[arg(default_value = "target/dist/manifest.json")]
        manifest: PathBuf,
    },
}

fn main() -> Result<()> {
    match Arguments::parse().command {
        Command::Package { from, root, out } => {
            let manifest = package(&from, &root, &out, env!("CARGO_PKG_VERSION"))?;
            println!("Packed version {} in {}:", manifest.version, out.display());
            println!("  {}  {}", manifest.archive.sha256, manifest.archive.file);
            for part in &manifest.components {
                println!("  {}  {}", part.file.sha256, part.file.file);
            }
            Ok(())
        }
        Command::Sign { manifest } => {
            let read = Manifest::parse(&read(&manifest)?)?;
            println!("Signing version {}, which lists:", read.version);
            list(&read);
            let written = sign(&manifest, &keygen())?;
            println!("Signed. The signature is {}", written.display());
            Ok(())
        }
        Command::Verify { manifest } => {
            let read = verify(&manifest)?;
            println!(
                "Version {} is signed by a key this version trusts, and lists:",
                read.version
            );
            list(&read);
            Ok(())
        }
    }
}

fn list(manifest: &Manifest) {
    println!("  {}  {}", manifest.archive.sha256, manifest.archive.file);
    for part in &manifest.components {
        println!("  {}  {}", part.file.sha256, part.file.file);
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("Cannot read {}", path.display()))
}

/// Where a file named `name` goes beside `manifest`.
fn beside(manifest: &Path, name: &str) -> PathBuf {
    manifest.with_file_name(name)
}

/// The `ssh-keygen` to sign with. Windows' own talks to the agent 1Password and others
/// serve there, which the one that comes with Git doesn't.
fn keygen() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join(r"System32\OpenSSH\ssh-keygen.exe"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("ssh-keygen"))
}

/// Has `keygen` sign `manifest` with the first of the project's keys, through the SSH
/// agent that holds its private half, and returns where the signature was written. The
/// signature is checked before this returns, so one that programs would refuse is never
/// left to publish.
fn sign(manifest: &Path, keygen: &Path) -> Result<PathBuf> {
    let written = beside(manifest, SIGNATURE);
    // `ssh-keygen` names its output after its input, and asks before replacing one.
    let made = PathBuf::from(format!("{}.sig", manifest.display()));
    for old in [&written, &made] {
        if old.exists() {
            fs::remove_file(old).with_context(|| format!("Cannot replace {}", old.display()))?;
        }
    }
    // Given a public key, `ssh-keygen` asks the agent for the private half.
    let folder = tempfile::tempdir()?;
    let key = folder.path().join("release.pub");
    fs::write(&key, format!("{}\n", KEYS[0]))?;
    let status = std::process::Command::new(keygen)
        .args(["-Y", "sign", "-n", NAMESPACE, "-f"])
        .arg(&key)
        .arg(manifest)
        .status()
        .with_context(|| format!("Cannot run {}", keygen.display()))?;
    ensure!(
        status.success(),
        "The manifest wasn't signed. The SSH agent must hold the release key and allow \
         its use"
    );
    if made != written {
        fs::rename(&made, &written)?;
    }
    signature::verify(&read(manifest)?, &read(&written)?)
        .context("The signature just made isn't one programs would accept")?;
    Ok(written)
}

/// The manifest at `manifest`, once the signature beside it is found good, and once
/// whichever of the files it lists are beside it are found to be those files.
fn verify(manifest: &Path) -> Result<Manifest> {
    let signature = beside(manifest, SIGNATURE);
    let verified = Manifest::verified(&read(manifest)?, &read(&signature)?)?;
    let files = verified.components.iter().map(|part| &part.file);
    let mut found = 0;
    for file in files.chain([&verified.archive]) {
        let path = beside(manifest, &file.file);
        if path.is_file() {
            file.matches(&path)?;
            found += 1;
        }
    }
    if found == 0 {
        bail!("The manifest is signed, and none of the files it lists is beside it to check");
    }
    Ok(verified)
}

/// Writes the release of `version` in `out`, from the programs in `from` and the
/// licences in `root`, and returns the manifest written.
fn package(from: &Path, root: &Path, out: &Path, version: &str) -> Result<Manifest> {
    fs::create_dir_all(out).with_context(|| format!("Cannot create {}", out.display()))?;
    let name = format!("infernal-warden-{version}-{}.zip", infernal_update::TARGET);
    let archive = out.join(&name);
    let mut zip = ZipWriter::new(
        fs::File::create(&archive)
            .with_context(|| format!("Cannot write {}", archive.display()))?,
    );
    let mut add = |name: &str, bytes: &[u8]| -> Result<()> {
        // The default options carry no time, so the same files pack to the same zip.
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(bytes)?;
        Ok(())
    };

    let mut components = Vec::new();
    for component in Component::ALL {
        let path = from.join(component.file());
        let bytes = fs::read(&path).with_context(|| {
            format!(
                "Cannot read {}. Build with `cargo build --release` first",
                path.display()
            )
        })?;
        ensure!(!bytes.is_empty(), "{} is empty", path.display());
        add(component.file(), &bytes)?;
        components.push(Part {
            id: component.id().to_owned(),
            version: version.to_owned(),
            file: File::of(&path)?,
        });
    }
    for licence in LICENCES {
        let path = root.join(licence);
        let bytes = fs::read(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        add(licence, &bytes)?;
    }
    add("README.txt", README.as_bytes())?;
    zip.finish()
        .with_context(|| format!("Cannot finish {}", archive.display()))?;

    let manifest = Manifest {
        format: infernal_update::FORMAT,
        product: infernal_install::NAME.to_owned(),
        version: version.to_owned(),
        target: infernal_update::TARGET.to_owned(),
        feed: infernal_net::live::VERSION,
        history: infernal_store::VERSION,
        archive: File::of(&archive)?,
        components,
    };
    let path = out.join(MANIFEST);
    fs::write(&path, manifest.to_json()?)
        .with_context(|| format!("Cannot write {}", path.display()))?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    /// A folder of made-up programs, and one of licences.
    fn built() -> Result<(tempfile::TempDir, tempfile::TempDir)> {
        let (from, root) = (tempfile::tempdir()?, tempfile::tempdir()?);
        for component in Component::ALL {
            fs::write(from.path().join(component.file()), component.id())?;
        }
        for licence in LICENCES {
            fs::write(root.path().join(licence), "Do as you like.")?;
        }
        Ok((from, root))
    }

    #[test]
    fn a_release_is_a_zip_and_the_manifest_that_lists_it() -> Result<()> {
        let (from, root) = built()?;
        let out = tempfile::tempdir()?;
        let manifest = package(from.path(), root.path(), out.path(), "0.2.0")?;

        // What is on disk is what was returned, and it lists the files as they are.
        let written = fs::read(out.path().join(MANIFEST))?;
        assert_eq!(Manifest::parse(&written)?, manifest);
        assert_eq!(manifest.version, "0.2.0");
        assert_eq!(
            manifest.archive.file,
            "infernal-warden-0.2.0-windows-x64.zip"
        );
        let archive = out.path().join(&manifest.archive.file);
        manifest.archive.matches(&archive)?;
        for component in Component::ALL {
            let part = manifest.part(component.id()).context("not listed")?;
            assert_eq!(part.version, "0.2.0");
            part.file.matches(&from.path().join(component.file()))?;
        }

        // The zip holds the programs, byte for byte, with the licences and a readme.
        let mut zip = zip::ZipArchive::new(fs::File::open(&archive)?)?;
        let mut names = Vec::new();
        for name in zip.file_names() {
            names.push(name?.into_owned());
        }
        names.sort();
        assert_eq!(
            names,
            [
                "LICENSE-APACHE",
                "LICENSE-MIT",
                "README.txt",
                "warden-collector.exe",
                "warden.exe"
            ]
        );
        let unpacked = tempfile::tempdir()?;
        for part in &manifest.components {
            let mut bytes = Vec::new();
            zip.by_name(&part.file.file)?.read_to_end(&mut bytes)?;
            let path = unpacked.path().join(&part.file.file);
            fs::write(&path, bytes)?;
            part.file.matches(&path)?;
        }
        Ok(())
    }

    #[test]
    fn the_same_programs_pack_to_the_same_release() -> Result<()> {
        let (from, root) = built()?;
        let (first, second) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let one = package(from.path(), root.path(), first.path(), "0.2.0")?;
        let two = package(from.path(), root.path(), second.path(), "0.2.0")?;
        assert_eq!(one, two);
        Ok(())
    }

    #[test]
    fn a_program_that_wasn_t_built_stops_the_release() -> Result<()> {
        let (from, root) = built()?;
        fs::remove_file(from.path().join(Component::Viewer.file()))?;
        let out = tempfile::tempdir()?;
        assert!(package(from.path(), root.path(), out.path(), "0.2.0").is_err());
        Ok(())
    }
}
