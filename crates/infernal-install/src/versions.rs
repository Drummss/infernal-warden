//! The record of which version of each component is installed: a `versions` file in the
//! install folder, one `component=version` to a line.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use crate::Component;

fn file(folder: &Path) -> PathBuf {
    folder.join("versions")
}

fn entries(folder: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(file(folder)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(id, version)| (id.trim().to_owned(), version.trim().to_owned()))
        .collect()
}

/// The version `component` was installed as.
pub fn read(folder: &Path, component: Component) -> Option<String> {
    entries(folder)
        .into_iter()
        .find(|(id, _)| id == component.id())
        .map(|(_, version)| version)
}

/// Records `component` as `version`, or as not installed. The file goes with its last
/// entry.
#[cfg_attr(not(windows), expect(dead_code))]
pub fn write(folder: &Path, component: Component, version: Option<&str>) -> Result<()> {
    let mut entries = entries(folder);
    entries.retain(|(id, _)| id != component.id());
    if let Some(version) = version {
        entries.push((component.id().to_owned(), version.to_owned()));
    }
    entries.sort();
    let path = file(folder);
    if entries.is_empty() {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("Cannot remove {}", path.display()))
            }
            _ => Ok(()),
        };
    }
    let text: String = entries
        .iter()
        .map(|(id, version)| format!("{id}={version}\n"))
        .collect();
    fs::write(&path, text).with_context(|| format!("Cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_component_keeps_its_own_version() -> Result<()> {
        let folder = tempfile::tempdir()?;
        assert_eq!(read(folder.path(), Component::Viewer), None);
        write(folder.path(), Component::Viewer, Some("0.1.0"))?;
        write(folder.path(), Component::Collector, Some("0.2.0"))?;
        write(folder.path(), Component::Viewer, Some("0.3.0"))?;
        assert_eq!(
            read(folder.path(), Component::Viewer).as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            read(folder.path(), Component::Collector).as_deref(),
            Some("0.2.0")
        );
        Ok(())
    }

    #[test]
    fn the_file_goes_with_its_last_entry() -> Result<()> {
        let folder = tempfile::tempdir()?;
        write(folder.path(), Component::Viewer, Some("0.1.0"))?;
        write(folder.path(), Component::Viewer, None)?;
        assert!(!file(folder.path()).exists());
        // Forgetting what was never recorded is fine too.
        write(folder.path(), Component::Collector, None)?;
        Ok(())
    }
}
