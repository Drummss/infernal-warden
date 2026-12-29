//! Which programs are kept off the network, and changing that: [`Local`] reads Windows
//! Firewall's rules and runs the collector's `block` and `unblock` commands, which the
//! app uses; tests give the window a fixture instead.

use anyhow::Result;

/// Reads and changes what is blocked. Used off the window's thread, so it is `Send` and
/// `Sync`.
pub trait Firewall: Send + Sync {
    /// The paths of the blocked programs.
    fn blocked(&self) -> Result<Vec<String>>;
    /// Blocks or unblocks the program at `path`. Windows asks for administrator rights
    /// first, and this returns once the change is made or has failed.
    fn set(&self, path: &str, blocked: bool) -> Result<()>;
}

/// This computer's firewall.
pub struct Local;

#[cfg(windows)]
impl Firewall for Local {
    fn blocked(&self) -> Result<Vec<String>> {
        infernal_install::firewall::blocked()
    }

    fn set(&self, path: &str, blocked: bool) -> Result<()> {
        use std::os::windows::process::CommandExt as _;

        use anyhow::{Context as _, bail};

        let collector = crate::setup::collector()?;
        let output = std::process::Command::new(&collector)
            .arg(if blocked { "block" } else { "unblock" })
            .arg(path)
            .creation_flags(infernal_install::CREATE_NO_WINDOW)
            .output()
            .with_context(|| format!("Cannot run {}", collector.display()))?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
impl Firewall for Local {
    fn blocked(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn set(&self, _: &str, _: bool) -> Result<()> {
        anyhow::bail!("Infernal Warden blocks programs only on Windows")
    }
}

/// Whether two paths name the same program, as Windows compares them.
pub fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

#[cfg(test)]
pub mod fixture {
    use std::sync::{Arc, Mutex};

    use anyhow::{Result, anyhow};

    use super::Firewall;

    /// A firewall a test makes up, which makes the changes asked of it.
    #[derive(Default)]
    pub struct Fixture {
        blocked: Mutex<Vec<String>>,
        /// What each change fails with, if changes fail.
        failure: Mutex<Option<String>>,
    }

    impl Fixture {
        pub fn new(blocked: &[&str]) -> Arc<Self> {
            Arc::new(Self {
                blocked: Mutex::new(blocked.iter().map(|path| (*path).to_owned()).collect()),
                failure: Mutex::new(None),
            })
        }

        /// Makes every change fail with `why`.
        pub fn fail(&self, why: &str) {
            *self.failure.lock().unwrap() = Some(why.to_owned());
        }
    }

    impl Firewall for Fixture {
        fn blocked(&self) -> Result<Vec<String>> {
            Ok(self.blocked.lock().unwrap().clone())
        }

        fn set(&self, path: &str, blocked: bool) -> Result<()> {
            if let Some(why) = self.failure.lock().unwrap().clone() {
                return Err(anyhow!(why));
            }
            let mut list = self.blocked.lock().unwrap();
            list.retain(|other| other != path);
            if blocked {
                list.push(path.to_owned());
                list.sort();
            }
            Ok(())
        }
    }
}
