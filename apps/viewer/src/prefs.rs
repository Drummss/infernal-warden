//! What the app remembers between runs: a small file in the person's own folder, one
//! `name=value` to a line.

use std::{fs, path::PathBuf};

/// The file's name in the app's folder.
const FILE: &str = "settings";

/// What is remembered. A file that can't be read or written leaves the app with what it
/// would have on a first run, and it forgets what changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    /// Where this is kept. Without it nothing is kept, as in tests.
    path: Option<PathBuf>,
    /// Whether the welcome has been seen and answered.
    pub welcomed: bool,
    /// Whether to look for a later version at start and each day after.
    pub checks_updates: bool,
}

impl Prefs {
    /// What is remembered in the app's folder, `folder`.
    pub fn load(folder: PathBuf) -> Self {
        let path = folder.join(FILE);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let is_on = |name: &str| {
            text.lines()
                .filter_map(|line| line.split_once('='))
                .any(|(key, value)| key.trim() == name && value.trim() == "yes")
        };
        Self {
            welcomed: is_on("welcomed"),
            checks_updates: is_on("checks-updates"),
            path: Some(path),
        }
    }

    /// Keeps what this holds now.
    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let word = |on: bool| if on { "yes" } else { "no" };
        let text = format!(
            "welcomed={}\nchecks-updates={}\n",
            word(self.welcomed),
            word(self.checks_updates)
        );
        if let Some(folder) = path.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_is_what_loads() {
        let folder = tempfile::tempdir().unwrap();
        let into = folder.path().join("made");
        let mut prefs = Prefs::load(into.clone());
        assert!(!prefs.welcomed && !prefs.checks_updates);

        prefs.checks_updates = true;
        prefs.save();
        let loaded = Prefs::load(into);
        assert!(loaded.checks_updates && !loaded.welcomed);
        assert_eq!(loaded, prefs);
    }

    #[test]
    fn a_file_that_makes_no_sense_is_a_first_run() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(
            folder.path().join(FILE),
            "welcomed\nchecks-updates=maybe\n\0",
        )
        .unwrap();
        let prefs = Prefs::load(folder.path().to_path_buf());
        assert!(!prefs.welcomed && !prefs.checks_updates);
    }

    #[test]
    fn without_a_file_nothing_is_kept() {
        let prefs = Prefs {
            welcomed: true,
            ..Prefs::default()
        };
        prefs.save();
        assert_eq!(prefs.path, None);
    }
}
