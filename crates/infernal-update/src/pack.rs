//! Packing a release: the zip people download, and the manifest that lists it.

use std::{fs, io::Write as _, path::Path};

use anyhow::{Context, Result, ensure};
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{FORMAT, File, MANIFEST, Manifest, Part, TARGET};

/// What a release is packed from.
pub struct Contents<'a> {
    pub product: &'a str,
    pub version: &'a str,
    /// The live feed's version, and the history's.
    pub feed: u32,
    pub history: i64,
    /// Each component's name on a command line, and its built program.
    pub programs: &'a [(&'a str, &'a Path)],
    /// Other files the download carries, such as the licences, by name.
    pub extras: &'a [(&'a str, &'a [u8])],
}

/// Writes the release in `out`: a zip of the programs and extras, and the manifest,
/// which is returned.
pub fn pack(contents: &Contents, out: &Path) -> Result<Manifest> {
    fs::create_dir_all(out).with_context(|| format!("Cannot create {}", out.display()))?;
    let name = format!("infernal-warden-{}-{TARGET}.zip", contents.version);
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
    for (id, path) in contents.programs {
        let bytes = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
        ensure!(!bytes.is_empty(), "{} is empty", path.display());
        let file = File::of(path)?;
        add(&file.file, &bytes)?;
        components.push(Part {
            id: (*id).to_owned(),
            version: contents.version.to_owned(),
            file,
        });
    }
    for (name, bytes) in contents.extras {
        add(name, bytes)?;
    }
    zip.finish()
        .with_context(|| format!("Cannot finish {}", archive.display()))?;

    let manifest = Manifest {
        format: FORMAT,
        product: contents.product.to_owned(),
        version: contents.version.to_owned(),
        target: TARGET.to_owned(),
        feed: contents.feed,
        history: contents.history,
        archive: File::of(&archive)?,
        components,
    };
    let path = out.join(MANIFEST);
    fs::write(&path, manifest.to_json()?)
        .with_context(|| format!("Cannot write {}", path.display()))?;
    Ok(manifest)
}

/// Releases a test makes up, signed with a made-up key.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::path::Path;

    use ssh_key::PrivateKey;

    use super::*;
    use crate::signature::{NAMESPACE, SIGNATURE, testing::sign};

    /// Writes a signed release of `version` in `out`, whose programs are the `programs`
    /// given by component and file name with their bytes.
    pub fn release(
        out: &Path,
        version: &str,
        key: &PrivateKey,
        programs: &[(&str, &str, &[u8])],
    ) -> Manifest {
        let built = out.join("built");
        fs::create_dir_all(&built).expect("the folder can be made");
        let paths: Vec<_> = programs
            .iter()
            .map(|(id, file, bytes)| {
                let path = built.join(file);
                fs::write(&path, bytes).expect("the program can be written");
                (*id, path)
            })
            .collect();
        let programs: Vec<_> = paths
            .iter()
            .map(|(id, path)| (*id, path.as_path()))
            .collect();
        let manifest = pack(
            &Contents {
                product: "Infernal Warden",
                version,
                feed: 1,
                history: 2,
                programs: &programs,
                extras: &[("README.txt", b"A made-up release.")],
            },
            out,
        )
        .expect("the release packs");
        fs::remove_dir_all(&built).expect("the folder can go");
        let json = fs::read(out.join(MANIFEST)).expect("the manifest was written");
        fs::write(out.join(SIGNATURE), sign(key, NAMESPACE, &json))
            .expect("the signature can be written");
        manifest
    }
}
