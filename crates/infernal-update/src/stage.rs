//! Getting a downloaded release ready to put in place, and putting it there.
//!
//! [`unpack`] copies a release into a work folder and only then checks it, so that what
//! was checked is what gets used: the folder a release was downloaded to may be one that
//! other programs can write, and the work folder is chosen by the caller to be one they
//! can't. [`swap`] then moves the programs in, keeping the ones they replace until the
//! caller says the new ones work.

use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};

use crate::{MANIFEST, Manifest, TARGET, signature::SIGNATURE, version};

/// The work folder's name inside the folder the programs are in. Being inside it puts
/// both on one disk, so a program moves in whole or not at all.
pub const WORK: &str = ".update";

/// A release whose signature and files have been checked, with its programs unpacked.
#[derive(Debug)]
pub struct Unpacked {
    pub manifest: Manifest,
    /// The work folder, which holds each component's program under its own name.
    work: PathBuf,
}

/// Empties `folder`, making it if need be.
fn empty(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("Cannot empty {}", folder.display()));
        }
        _ => {}
    }
    fs::create_dir_all(folder).with_context(|| format!("Cannot create {}", folder.display()))
}

/// Removes what an earlier update left in the work folder of `programs`, as far as it
/// can: a program still running stays until a later call.
pub fn tidy(programs: &Path) {
    let _ = fs::remove_dir_all(programs.join(WORK));
}

/// Copies the release in `from` to the work folder of `programs`, and there checks that
/// its manifest is signed by one of `keys`, that it is for this kind of computer and
/// later than `installed`, and that its download and each program unpacked from it are
/// the ones the manifest lists.
pub fn unpack(from: &Path, programs: &Path, keys: &[&str], installed: &str) -> Result<Unpacked> {
    let work = programs.join(WORK);
    empty(&work)?;
    let copy = |name: &str| -> Result<PathBuf> {
        let to = work.join(name);
        fs::copy(from.join(name), &to)
            .with_context(|| format!("Cannot copy {name} from {}", from.display()))?;
        Ok(to)
    };
    let json = fs::read(copy(MANIFEST)?)?;
    let signature = fs::read(copy(SIGNATURE)?)?;
    let manifest = Manifest::verified_with(keys, &json, &signature)?;
    ensure!(
        manifest.target == TARGET,
        "The release is for {}, and this computer is {TARGET}",
        manifest.target
    );
    ensure!(
        version::is_newer(&manifest.version, installed)?,
        "Version {} isn't later than version {installed}, which is here already",
        manifest.version
    );

    let archive = copy(&manifest.archive.file)?;
    manifest.archive.matches(&archive)?;
    let mut zip = zip::ZipArchive::new(fs::File::open(&archive)?)
        .context("The release's download isn't a zip")?;
    for part in &manifest.components {
        let to = work.join(&part.file.file);
        let packed = zip
            .by_name(&part.file.file)
            .with_context(|| format!("The release's download has no {}", part.file.file))?;
        // No more is written than the manifest says the program is long.
        let mut out = fs::File::create(&to)?;
        io::copy(&mut packed.take(part.file.bytes + 1), &mut out)
            .with_context(|| format!("Cannot unpack {}", part.file.file))?;
        drop(out);
        part.file.matches(&to)?;
    }
    drop(zip);
    fs::remove_file(&archive)?;
    Ok(Unpacked { manifest, work })
}

/// Programs moved into place, with the ones they replaced kept until [`Swap::keep`].
#[derive(Debug)]
#[must_use = "a swap is undone or kept"]
pub struct Swap {
    work: PathBuf,
    /// Where each new program went, and where the one it replaced is kept.
    moved: Vec<(PathBuf, Option<PathBuf>)>,
}

/// Moves each of the release's programs into `programs`, the folder its work folder is
/// in, setting aside the ones there. A program that is running can be set aside, and
/// goes on running from where it is kept. If any can't be moved, those moved are put
/// back.
pub fn swap(unpacked: &Unpacked, programs: &Path) -> Result<Swap> {
    ensure!(
        unpacked.work == programs.join(WORK),
        "The release was unpacked for another folder"
    );
    let mut swap = Swap {
        work: unpacked.work.clone(),
        moved: Vec::new(),
    };
    for part in &unpacked.manifest.components {
        let name = &part.file.file;
        let to = programs.join(name);
        let moved = (|| -> Result<Option<PathBuf>> {
            let old = to
                .is_file()
                .then(|| unpacked.work.join(format!("old-{name}")));
            if let Some(old) = &old {
                fs::rename(&to, old)
                    .with_context(|| format!("Cannot set aside {}", to.display()))?;
            }
            if let Err(error) = fs::rename(unpacked.work.join(name), &to) {
                if let Some(old) = &old {
                    let _ = fs::rename(old, &to);
                }
                return Err(error).with_context(|| format!("Cannot put {name} in place"));
            }
            Ok(old)
        })();
        match moved {
            Ok(old) => swap.moved.push((to, old)),
            Err(error) => {
                return match swap.undo() {
                    Ok(()) => Err(error),
                    Err(undoing) => Err(error.context(format!("and then: {undoing:#}"))),
                };
            }
        }
    }
    Ok(swap)
}

impl Swap {
    /// Puts back the programs that were replaced, and takes away the new ones.
    pub fn undo(self) -> Result<()> {
        let mut failed = Vec::new();
        for (to, old) in self.moved.iter().rev() {
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            // A new program that has started can still be moved away.
            let away = fs::rename(to, self.work.join(format!("failed-{name}")));
            let back = match old {
                Some(old) => fs::rename(old, to),
                None => Ok(()),
            };
            if let Err(error) = away.and(back) {
                failed.push(format!("{}: {error}", to.display()));
            }
        }
        if !failed.is_empty() {
            bail!("Cannot put back {}", failed.join(", "));
        }
        tidy_work(&self.work);
        Ok(())
    }

    /// Lets go of the programs that were replaced. One still running stays in the work
    /// folder until [`tidy`] finds it has ended; its path is returned, for a caller
    /// that can have it removed sooner.
    pub fn keep(self) -> Vec<PathBuf> {
        tidy_work(&self.work);
        self.moved
            .into_iter()
            .filter_map(|(_, old)| old)
            .filter(|old| old.exists())
            .collect()
    }
}

/// Removes what it can of a work folder, and the folder if that empties it.
fn tidy_work(work: &Path) {
    if let Ok(entries) = fs::read_dir(work) {
        for entry in entries.flatten() {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(work);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pack::testing::release,
        signature::testing::{key, sign},
    };

    const PROGRAMS: &[(&str, &str, &[u8])] = &[
        ("collector", "warden-collector.exe", b"a newer collector"),
        ("viewer", "warden.exe", b"a newer viewer"),
    ];

    /// A download folder holding a release of `version` signed by key 1, and a folder
    /// of programs with an older collector in it.
    fn folders(version: &str) -> Result<(tempfile::TempDir, tempfile::TempDir, String)> {
        let (download, programs) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let (key, public) = key(1);
        release(download.path(), version, &key, PROGRAMS);
        fs::write(
            programs.path().join("warden-collector.exe"),
            "an older collector",
        )?;
        Ok((download, programs, public))
    }

    #[test]
    fn a_good_release_unpacks_and_moves_in() -> Result<()> {
        let (download, programs, public) = folders("0.2.0")?;
        let unpacked = unpack(download.path(), programs.path(), &[&public], "0.1.0")?;
        assert_eq!(unpacked.manifest.version, "0.2.0");
        // Nothing has moved yet.
        assert_eq!(
            fs::read_to_string(programs.path().join("warden-collector.exe"))?,
            "an older collector"
        );

        let swap = swap(&unpacked, programs.path())?;
        assert_eq!(
            fs::read_to_string(programs.path().join("warden-collector.exe"))?,
            "a newer collector"
        );
        assert_eq!(
            fs::read_to_string(programs.path().join("warden.exe"))?,
            "a newer viewer"
        );
        // Nothing is running, so nothing is left behind.
        assert!(swap.keep().is_empty());
        assert!(!programs.path().join(WORK).exists());
        Ok(())
    }

    #[test]
    fn an_undone_swap_leaves_what_was_there() -> Result<()> {
        let (download, programs, public) = folders("0.2.0")?;
        let unpacked = unpack(download.path(), programs.path(), &[&public], "0.1.0")?;
        swap(&unpacked, programs.path())?.undo()?;
        assert_eq!(
            fs::read_to_string(programs.path().join("warden-collector.exe"))?,
            "an older collector"
        );
        // The viewer wasn't there before, and isn't now.
        assert!(!programs.path().join("warden.exe").exists());
        assert!(!programs.path().join(WORK).exists());
        Ok(())
    }

    #[test]
    fn a_release_that_isn_t_later_is_refused() -> Result<()> {
        let (download, programs, public) = folders("0.2.0")?;
        for installed in ["0.2.0", "0.3.0", "1.0.0"] {
            let refused = unpack(download.path(), programs.path(), &[&public], installed);
            assert!(refused.is_err(), "{installed}");
        }
        Ok(())
    }

    #[test]
    fn a_release_signed_by_another_key_is_refused() -> Result<()> {
        let (download, programs, _) = folders("0.2.0")?;
        let (_, other) = key(2);
        assert!(unpack(download.path(), programs.path(), &[&other], "0.1.0").is_err());
        assert!(
            unpack(
                download.path(),
                programs.path(),
                crate::signature::KEYS,
                "0.1.0"
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn a_download_changed_after_signing_is_refused() -> Result<()> {
        let (download, programs, public) = folders("0.2.0")?;
        let manifest = Manifest::parse(&fs::read(download.path().join(MANIFEST))?)?;
        let archive = download.path().join(&manifest.archive.file);
        let mut bytes = fs::read(&archive)?;
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&archive, bytes)?;
        assert!(unpack(download.path(), programs.path(), &[&public], "0.1.0").is_err());
        Ok(())
    }

    #[test]
    fn a_program_that_isn_t_the_one_listed_is_refused() -> Result<()> {
        // A manifest, properly signed, whose zip is right but whose program hash is of
        // other bytes: the zip passes, and the program unpacked from it doesn't.
        let (download, programs, public) = folders("0.2.0")?;
        let (key, _) = key(1);
        let path = download.path().join(MANIFEST);
        let mut manifest = Manifest::parse(&fs::read(&path)?)?;
        manifest.components[1].file.sha256 = manifest.components[0].file.sha256.clone();
        let json = manifest.to_json()?;
        fs::write(&path, &json)?;
        fs::write(
            download.path().join(SIGNATURE),
            sign(&key, crate::signature::NAMESPACE, json.as_bytes()),
        )?;
        assert!(unpack(download.path(), programs.path(), &[&public], "0.1.0").is_err());
        Ok(())
    }

    #[test]
    fn a_download_swapped_after_the_check_isn_t_what_gets_used() -> Result<()> {
        // Once unpacked, the work folder is what counts: changing the download changes
        // nothing that moves in.
        let (download, programs, public) = folders("0.2.0")?;
        let unpacked = unpack(download.path(), programs.path(), &[&public], "0.1.0")?;
        for entry in fs::read_dir(download.path())? {
            fs::write(entry?.path(), "swapped")?;
        }
        swap(&unpacked, programs.path())?.keep();
        assert_eq!(
            fs::read_to_string(programs.path().join("warden.exe"))?,
            "a newer viewer"
        );
        Ok(())
    }
}
