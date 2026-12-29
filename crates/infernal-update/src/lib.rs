//! What a release of Infernal Warden holds: its [`Manifest`], which names the release's
//! version and each file in it with its size and SHA-256.
//!
//! A release is trusted through its manifest. Whoever publishes signs the manifest's
//! bytes, and a file is part of the release when it [`matches`](File::matches) what the
//! manifest says of it, wherever it was downloaded from. [`Manifest::verified`] reads a
//! manifest only once its [`signature`] is one of the project's.

#[cfg(windows)]
pub mod fetch;
pub mod pack;
pub mod signature;
pub mod stage;
pub mod version;

use std::{
    fs,
    io::{self, Read as _},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The manifest's file name in a release.
pub const MANIFEST: &str = "manifest.json";

/// The version of the manifest's own layout, which goes up when a reader of the version
/// before would misread it.
pub const FORMAT: u32 = 1;

/// The only kind of computer releases are built for.
pub const TARGET: &str = "windows-x64";

/// A release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The layout this manifest is written in, [`FORMAT`].
    pub format: u32,
    pub product: String,
    /// The release's version, such as `0.1.0`.
    pub version: String,
    /// The kind of computer it is built for, [`TARGET`].
    pub target: String,
    /// The version of the live feed its collector serves and its viewer reads.
    pub feed: u32,
    /// The version of the history its collector writes.
    pub history: i64,
    /// The download that holds every component.
    pub archive: File,
    pub components: Vec<Part>,
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its name, with no folder.
    pub file: String,
    pub bytes: u64,
    /// Its SHA-256, as 64 lower-case hex digits.
    pub sha256: String,
}

/// A program of a release, which carries a version of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// The component's name on a command line, such as `collector`.
    pub id: String,
    pub version: String,
    #[serde(flatten)]
    pub file: File,
}

impl Manifest {
    /// The manifest as the bytes a release publishes and its signature covers.
    pub fn to_json(&self) -> Result<String> {
        let mut json = serde_json::to_string_pretty(self).context("writing the manifest")?;
        json.push('\n');
        Ok(json)
    }

    /// The manifest `json` holds. One in a later layout, or with a file name that leads
    /// out of the folder it is unpacked in, is refused.
    pub fn parse(json: &[u8]) -> Result<Self> {
        let manifest: Self = serde_json::from_slice(json).context("reading the manifest")?;
        ensure!(
            manifest.format <= FORMAT,
            "The manifest is in layout {}, and this version reads up to {FORMAT}",
            manifest.format
        );
        let files = manifest.components.iter().map(|part| &part.file);
        for file in files.chain([&manifest.archive]) {
            file.check()?;
        }
        Ok(manifest)
    }

    /// The manifest `json` holds, once `signature` is found to be one of the project's
    /// keys' over exactly those bytes. Nothing of `json` is read before that.
    pub fn verified(json: &[u8], signature: &[u8]) -> Result<Self> {
        Self::verified_with(signature::KEYS, json, signature)
    }

    /// As [`Manifest::verified`], with `keys` as the ones that may have signed.
    pub fn verified_with(keys: &[&str], json: &[u8], signature: &[u8]) -> Result<Self> {
        signature::verify_with(keys, json, signature)?;
        Self::parse(json)
    }

    /// The component named `id`.
    pub fn part(&self, id: &str) -> Option<&Part> {
        self.components.iter().find(|part| part.id == id)
    }
}

impl File {
    /// What a manifest says of the file at `path`.
    pub fn of(path: &Path) -> Result<Self> {
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("{} has no plain name", path.display()))?
            .to_owned();
        let (bytes, sha256) = hash(path)?;
        Ok(Self {
            file,
            bytes,
            sha256,
        })
    }

    /// Fails unless the file at `path` is the one the manifest lists, byte for byte.
    pub fn matches(&self, path: &Path) -> Result<()> {
        let (bytes, sha256) = hash(path)?;
        if bytes != self.bytes || sha256 != self.sha256 {
            bail!(
                "{} isn't the {} this release lists",
                path.display(),
                self.file
            );
        }
        Ok(())
    }

    /// Fails unless the name is a plain file name and the hash is a SHA-256.
    fn check(&self) -> Result<()> {
        let plain = !self.file.is_empty()
            && self.file != "."
            && self.file != ".."
            && !self.file.contains(['/', '\\', ':']);
        ensure!(plain, "The manifest names a file {:?}", self.file);
        let hashed = self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        ensure!(hashed, "The manifest's hash of {} isn't one", self.file);
        Ok(())
    }
}

/// The size and SHA-256 of the file at `path`.
fn hash(path: &Path) -> Result<(u64, String)> {
    let mut file =
        fs::File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut bytes = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                hasher.update(&buffer[..read]);
                bytes += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(error).with_context(|| format!("Cannot read {}", path.display()));
            }
        }
    }
    let sha256 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((bytes, sha256))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SHA-256 of `abc`, from the standard's own examples.
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn manifest() -> Manifest {
        let file = |name: &str| File {
            file: name.to_owned(),
            bytes: 3,
            sha256: ABC.to_owned(),
        };
        Manifest {
            format: FORMAT,
            product: String::from("Infernal Warden"),
            version: String::from("0.2.0"),
            target: TARGET.to_owned(),
            feed: 1,
            history: 2,
            archive: file("infernal-warden-0.2.0-windows-x64.zip"),
            components: vec![
                Part {
                    id: String::from("collector"),
                    version: String::from("0.2.0"),
                    file: file("warden-collector.exe"),
                },
                Part {
                    id: String::from("viewer"),
                    version: String::from("0.2.0"),
                    file: file("warden.exe"),
                },
            ],
        }
    }

    #[test]
    fn a_manifest_reads_back_as_what_was_written() -> Result<()> {
        let json = manifest().to_json()?;
        assert!(json.ends_with("}\n"));
        assert_eq!(Manifest::parse(json.as_bytes())?, manifest());
        assert_eq!(
            manifest()
                .part("viewer")
                .map(|part| part.file.file.as_str()),
            Some("warden.exe")
        );
        assert_eq!(manifest().part("driver"), None);
        Ok(())
    }

    #[test]
    fn a_later_manifest_s_extra_fields_are_passed_over() -> Result<()> {
        let json = manifest()
            .to_json()?
            .replacen('{', "{\n  \"notes\": \"Faster.\",", 1);
        assert_eq!(Manifest::parse(json.as_bytes())?, manifest());
        Ok(())
    }

    #[test]
    fn a_manifest_this_version_can_t_read_is_refused() -> Result<()> {
        let later = Manifest {
            format: FORMAT + 1,
            ..manifest()
        };
        assert!(Manifest::parse(later.to_json()?.as_bytes()).is_err());
        assert!(Manifest::parse(b"{}").is_err());
        assert!(Manifest::parse(b"not json").is_err());
        Ok(())
    }

    #[test]
    fn a_file_name_that_leaves_its_folder_is_refused() -> Result<()> {
        for name in [
            r"..\warden.exe",
            "../warden.exe",
            r"C:\warden.exe",
            "..",
            "",
        ] {
            let mut odd = manifest();
            odd.components[0].file.file = name.to_owned();
            assert!(
                Manifest::parse(odd.to_json()?.as_bytes()).is_err(),
                "{name}"
            );
        }
        let mut odd = manifest();
        odd.archive.sha256 = ABC.to_uppercase();
        assert!(Manifest::parse(odd.to_json()?.as_bytes()).is_err());
        Ok(())
    }

    #[test]
    fn a_file_matches_only_what_the_manifest_lists() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("warden.exe");
        fs::write(&path, "abc")?;
        let listed = File::of(&path)?;
        assert_eq!(
            listed,
            File {
                file: String::from("warden.exe"),
                bytes: 3,
                sha256: ABC.to_owned(),
            }
        );
        listed.matches(&path)?;

        fs::write(&path, "abd")?;
        assert!(listed.matches(&path).is_err());
        assert!(listed.matches(&folder.path().join("missing.exe")).is_err());
        Ok(())
    }

    #[test]
    fn a_manifest_is_read_only_once_its_signature_is_found_good() -> Result<()> {
        // No test holds the project's key, so nothing a test signs is verified.
        let (key, public) = signature::testing::key(1);
        let json = manifest().to_json()?;
        let signed = signature::testing::sign(&key, signature::NAMESPACE, json.as_bytes());
        assert!(Manifest::verified(json.as_bytes(), &signed).is_err());
        assert_eq!(
            Manifest::verified_with(&[&public], json.as_bytes(), &signed)?,
            manifest()
        );
        Ok(())
    }
}
