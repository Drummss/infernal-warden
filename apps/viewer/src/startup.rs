//! Starting with Windows: [`Local`] lists the installed app among the programs Windows
//! starts when this person signs in, where it waits in the notification area. Tests
//! give the window a fixture instead.

use anyhow::Result;

/// The argument the app is started with at sign-in, which keeps its window closed.
pub const HIDDEN: &str = "--hidden";

/// Whether the app starts at sign-in, and changing that. Used off the window's thread,
/// so it is `Send` and `Sync`.
pub trait Startup: Send + Sync {
    fn enabled(&self) -> bool;
    fn set(&self, enabled: bool) -> Result<()>;
}

/// This person's list of programs to start, in the registry.
pub struct Local {
    /// The value's name in the list.
    #[cfg_attr(not(windows), expect(dead_code))]
    name: String,
    /// The list's key, under `HKEY_CURRENT_USER`.
    #[cfg_attr(not(windows), expect(dead_code))]
    key: String,
}

impl Local {
    pub fn new() -> Self {
        Self {
            name: infernal_install::NAME.to_owned(),
            key: String::from(r"Software\Microsoft\Windows\CurrentVersion\Run"),
        }
    }
}

#[cfg(windows)]
impl Local {
    /// Runs `script` in Windows PowerShell with this list's key and name, and returns
    /// what it printed.
    fn run(&self, script: &str, command: &str) -> Result<String> {
        use std::os::windows::process::CommandExt as _;

        use anyhow::{Context as _, bail};

        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .env("INFERNAL_KEY", &self.key)
            .env("INFERNAL_NAME", &self.name)
            .env("INFERNAL_COMMAND", command)
            .stdin(std::process::Stdio::null())
            .creation_flags(infernal_install::CREATE_NO_WINDOW)
            .output()
            .context("Cannot run Windows PowerShell")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

#[cfg(windows)]
impl Startup for Local {
    fn enabled(&self) -> bool {
        const SCRIPT: &str = r"
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:INFERNAL_KEY)
if ($key -and $key.GetValue($env:INFERNAL_NAME)) { 'on' } else { 'off' }
";
        self.run(SCRIPT, "").is_ok_and(|printed| printed == "on")
    }

    fn set(&self, enabled: bool) -> Result<()> {
        use anyhow::Context as _;

        const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($env:INFERNAL_KEY)
try {
    if ($env:INFERNAL_COMMAND) { $key.SetValue($env:INFERNAL_NAME, $env:INFERNAL_COMMAND) }
    else { $key.DeleteValue($env:INFERNAL_NAME, $false) }
} finally { $key.Close() }
";
        let command = if enabled {
            // The installed copy, whichever copy is asking.
            let exe = infernal_install::Layout::machine()?.exe(infernal_install::Component::Viewer);
            format!("\"{}\" {HIDDEN}", exe.display())
        } else {
            String::new()
        };
        self.run(SCRIPT, &command)
            .map(drop)
            .context("Cannot change what starts at sign-in")
    }
}

#[cfg(not(windows))]
impl Startup for Local {
    fn enabled(&self) -> bool {
        false
    }

    fn set(&self, _: bool) -> Result<()> {
        anyhow::bail!("Infernal Warden starts at sign-in only on Windows")
    }
}

#[cfg(test)]
pub mod fixture {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use anyhow::Result;

    use super::Startup;

    /// A list of programs to start that a test makes up.
    #[derive(Default)]
    pub struct Fixture(AtomicBool);

    impl Fixture {
        pub fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }
    }

    impl Startup for Fixture {
        fn enabled(&self) -> bool {
            self.0.load(Ordering::Relaxed)
        }

        fn set(&self, enabled: bool) -> Result<()> {
            self.0.store(enabled, Ordering::Relaxed);
            Ok(())
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The real registry, under a key of the test's own and never the list Windows
    /// reads.
    #[test]
    fn the_list_remembers_whether_the_app_starts() -> Result<()> {
        let list = Local {
            name: String::from("Infernal Warden"),
            key: format!(
                r"Software\InfernalWardenTest-startup-{}",
                std::process::id()
            ),
        };
        assert!(!list.enabled());
        list.set(true)?;
        assert!(list.enabled());
        let command = list.run(
            r"[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:INFERNAL_KEY).GetValue($env:INFERNAL_NAME)",
            "",
        )?;
        assert!(
            command.ends_with(r#"\Infernal Warden\warden.exe" --hidden"#),
            "{command}"
        );
        list.set(false)?;
        assert!(!list.enabled());
        list.run(
            r"[Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($env:INFERNAL_KEY, $false)",
            "",
        )?;
        Ok(())
    }
}
