//! Fetching a release from where the project publishes them.
//!
//! Windows PowerShell does the fetching, so the programs themselves hold no code that
//! reaches the network. What is fetched is trusted only through its manifest's
//! signature, never because of where it came from.

use std::{os::windows::process::CommandExt as _, path::Path};

use anyhow::{Context, Result, bail};

use crate::{MANIFEST, Manifest, signature::SIGNATURE};

/// Starts a console program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where releases are published.
#[derive(Clone, Debug)]
pub struct Source {
    /// The address the latest release's files are under, with no `/` at its end.
    pub latest: String,
    /// The address each release's files are under, by its tag, with no `/` at its end.
    pub releases: String,
}

impl Source {
    /// The project's releases on GitHub.
    pub fn github() -> Self {
        const REPOSITORY: &str = "https://github.com/Drummss/infernal-warden";
        Self {
            latest: format!("{REPOSITORY}/releases/latest/download"),
            releases: format!("{REPOSITORY}/releases/download"),
        }
    }
}

const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$null = New-Item -ItemType Directory -Force -Path $env:INFERNAL_FOLDER
foreach ($name in $env:INFERNAL_FILES -split ';') {
    $to = Join-Path $env:INFERNAL_FOLDER $name
    Invoke-WebRequest -UseBasicParsing -Uri ($env:INFERNAL_FROM + '/' + $name) -OutFile ($to + '.part')
    Move-Item -LiteralPath ($to + '.part') -Destination $to -Force
}
";

/// Fetches each of `files` from under `from` into `folder`.
fn fetch(from: &str, files: &[&str], folder: &Path) -> Result<()> {
    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .env("INFERNAL_FROM", from)
        .env("INFERNAL_FILES", files.join(";"))
        .env("INFERNAL_FOLDER", folder)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Cannot run Windows PowerShell")?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        // PowerShell follows the message with where in the script it came from.
        bail!("{}", why.lines().next().unwrap_or_default().trim());
    }
    Ok(())
}

/// Fetches the latest release's manifest and signature into `folder`, and returns the
/// manifest once its signature is found to be by one of `keys`. This is one of two
/// things here that use the network, and says nothing of this computer but its address
/// and that it asked.
pub fn latest(source: &Source, folder: &Path, keys: &[&str]) -> Result<Manifest> {
    let _ = std::fs::remove_dir_all(folder);
    fetch(&source.latest, &[MANIFEST, SIGNATURE], folder)
        .context("The latest release couldn't be looked up")?;
    let json = std::fs::read(folder.join(MANIFEST))?;
    let signature = std::fs::read(folder.join(SIGNATURE))?;
    Manifest::verified_with(keys, &json, &signature)
}

/// Fetches the download of the release `manifest` lists into `folder`, beside the
/// manifest, and checks it is the one listed.
pub fn download(source: &Source, folder: &Path, manifest: &Manifest) -> Result<()> {
    let from = format!("{}/v{}", source.releases, manifest.version);
    let name = manifest.archive.file.as_str();
    fetch(&from, &[name], folder).context("The release couldn't be downloaded")?;
    manifest.archive.matches(&folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pack::testing::release, signature::testing::key};

    /// A folder as an address PowerShell fetches from.
    fn address(folder: &Path) -> String {
        format!(
            "file:///{}",
            folder.display().to_string().replace('\\', "/")
        )
    }

    /// Fetches the project's real latest release, so it runs only when asked to, with
    /// `--ignored`.
    #[test]
    #[ignore = "downloads from github.com"]
    fn the_published_release_is_the_project_s() -> Result<()> {
        let into = tempfile::tempdir()?;
        let folder = into.path().join("update");
        let source = Source::github();
        let manifest = latest(&source, &folder, crate::signature::KEYS)?;
        assert_eq!(manifest.target, crate::TARGET);
        download(&source, &folder, &manifest)
    }

    #[test]
    fn a_release_is_looked_up_and_downloaded() -> Result<()> {
        let published = tempfile::tempdir()?;
        let (key, public) = key(1);
        let tagged = published.path().join("v0.2.0");
        let listed = release(
            &tagged,
            "0.2.0",
            &key,
            &[("viewer", "warden.exe", b"viewer")],
        );
        let source = Source {
            latest: address(&tagged),
            releases: address(published.path()),
        };

        let into = tempfile::tempdir()?;
        let folder = into.path().join("update");
        let manifest = latest(&source, &folder, &[&public])?;
        assert_eq!(manifest, listed);
        download(&source, &folder, &manifest)?;
        manifest
            .archive
            .matches(&folder.join(&manifest.archive.file))?;

        // Signed by a key that isn't trusted, the same release is refused.
        let (_, other) = self::key(2);
        assert!(latest(&source, &folder, &[&other]).is_err());
        Ok(())
    }

    #[test]
    fn no_release_is_an_error_that_says_so() {
        let nowhere = tempfile::tempdir().unwrap();
        let source = Source {
            latest: address(&nowhere.path().join("none")),
            releases: address(nowhere.path()),
        };
        let folder = nowhere.path().join("update");
        let error = latest(&source, &folder, &[]).unwrap_err();
        assert!(format!("{error:#}").starts_with("The latest release couldn't be looked up"));
    }
}
