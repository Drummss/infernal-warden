//! Keeps the app to one running copy for each person signed in. Started again, as from
//! the Start Menu while it sits in the notification area, it asks the copy already
//! running to show its window and leaves.
//!
//! The copy running holds a lock on a file. A later copy, finding it held, leaves a
//! second file beside it, which the first looks for.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

const LOCK: &str = "viewer.lock";
const SHOW: &str = "viewer.show";

/// The running copy's hold on being the only one.
pub struct Instance {
    /// Windows releases the lock when the program ends, however it ends.
    _lock: Option<File>,
    show: PathBuf,
}

/// What starting found.
pub enum Start {
    /// No other copy is running.
    First(Instance),
    /// Another copy is running, and has been asked to show its window.
    Second,
}

/// Claims `folder` for this copy, or asks the copy that has it to show its window.
pub fn start(folder: &Path) -> Start {
    let show = folder.join(SHOW);
    let lock = fs::create_dir_all(folder).and_then(|()| {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(LOCK))
    });
    let Ok(lock) = lock else {
        // With nowhere to keep the lock, each copy runs by itself.
        return Start::First(Instance { _lock: None, show });
    };
    if lock.try_lock().is_err() {
        let _ = fs::write(&show, b"");
        return Start::Second;
    }
    // A request left for a copy that has since ended is not for this one.
    let _ = fs::remove_file(&show);
    Start::First(Instance {
        _lock: Some(lock),
        show,
    })
}

impl Instance {
    /// Whether another copy asked for the window since the last call.
    pub fn asked(&self) -> bool {
        self.show.exists() && fs::remove_file(&self.show).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_asks_the_first_to_show_its_window() {
        let folder = tempfile::tempdir().unwrap();
        let into = folder.path().join("made");
        let Start::First(first) = start(&into) else {
            panic!("nothing else holds a new folder");
        };
        assert!(!first.asked());

        assert!(matches!(start(&into), Start::Second));
        assert!(first.asked());
        // Asked once, answered once.
        assert!(!first.asked());
    }

    #[test]
    fn the_folder_is_free_again_once_the_first_copy_ends() {
        let folder = tempfile::tempdir().unwrap();
        let Start::First(first) = start(folder.path()) else {
            panic!("nothing else holds a new folder");
        };
        drop(first);
        assert!(matches!(start(folder.path()), Start::First(_)));
    }
}
