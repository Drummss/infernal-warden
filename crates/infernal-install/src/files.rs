//! The files and registrations of an install: the programs in their folder, the viewer's
//! Start Menu shortcut, the record of versions, and the entry in Settings > Apps.

use std::{fs, path::Path};

use anyhow::{Context, Result};

use crate::{Component, Hive, Layout, NAME, PUBLISHER, is_same_file, versions};

/// The link Settings > Apps shows for the app.
const ABOUT_URL: &str = "https://github.com/Drummss/infernal-warden";

/// Puts `component`'s program `from` in the install folder as `version`, replacing any
/// copy there, with the viewer's shortcut, and lists the install in Settings > Apps.
/// Installing the installed copy only registers again.
pub fn install(layout: &Layout, component: Component, from: &Path, version: &str) -> Result<()> {
    let exe = layout.exe(component);
    if !is_same_file(from, &exe) {
        copy_binary(from, &exe)?;
    }
    versions::write(&layout.folder, component, Some(version))?;
    if component == Component::Viewer {
        shortcut(layout)?;
    }
    register(layout, version)
}

/// Removes `component`'s program, with the viewer's shortcut. With nothing left
/// installed, the entry in Settings > Apps and the folder go too. A program that is
/// running, `current` or another, goes once it has exited.
pub fn uninstall(layout: &Layout, component: Component, current: &Path) -> Result<()> {
    let exe = layout.exe(component);
    if component == Component::Viewer {
        remove(&layout.shortcut)?;
    }
    versions::write(&layout.folder, component, None)?;
    // Windows doesn't allow deleting a program while it runs: this one, or a viewer
    // left open. Such a program goes once it has exited.
    let running = is_same_file(current, &exe);
    let in_use = !running && exe.is_file() && remove(&exe).is_err();
    let left = Component::ALL
        .into_iter()
        .any(|other| other != component && versions::read(&layout.folder, other).is_some());
    if !left {
        unregister(layout)?;
    }
    if running {
        remove_after_exit(&exe, Some(std::process::id()))?;
    } else if in_use {
        remove_after_exit(&exe, None)?;
    } else {
        // Only an empty folder goes.
        let _ = fs::remove_dir(&layout.folder);
    }
    Ok(())
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("Cannot remove {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Copies the program beside the destination first and then renames it over, so a failed
/// copy never leaves half a program.
fn copy_binary(from: &Path, to: &Path) -> Result<()> {
    let dir = to.parent().context("The install folder has no parent")?;
    fs::create_dir_all(dir).with_context(|| format!("Cannot create {}", dir.display()))?;
    let staged = tempfile::Builder::new()
        .prefix(".warden-")
        .tempfile_in(dir)?
        .into_temp_path();
    fs::copy(from, &staged)
        .with_context(|| format!("Cannot copy {} to {}", from.display(), dir.display()))?;
    staged.persist(to).map_err(|error| {
        anyhow::anyhow!(
            "Cannot replace {}: {}. Close any copy running from there and try again",
            to.display(),
            error.error
        )
    })?;
    Ok(())
}

fn hive(layout: &Layout) -> &'static str {
    match layout.hive {
        Hive::Machine => "LocalMachine",
        Hive::User => "CurrentUser",
    }
}

/// Writes the viewer's Start Menu shortcut.
pub(crate) fn shortcut(layout: &Layout) -> Result<()> {
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $env:INFERNAL_SHORTCUT) | Out-Null
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($env:INFERNAL_SHORTCUT)
$link.TargetPath = $env:INFERNAL_EXE
$link.WorkingDirectory = Split-Path -Parent $env:INFERNAL_EXE
$link.IconLocation = "$env:INFERNAL_EXE,0"
$link.Description = $env:INFERNAL_NAME
$link.Save()
'linked'
"#;
    let printed = crate::powershell(
        SCRIPT,
        &[
            ("INFERNAL_EXE", layout.exe(Component::Viewer).as_os_str()),
            ("INFERNAL_SHORTCUT", layout.shortcut.as_os_str()),
            ("INFERNAL_NAME", NAME.as_ref()),
        ],
    )
    .context("Cannot add the Start Menu shortcut")?;
    anyhow::ensure!(
        printed.ends_with("linked"),
        "Cannot add the Start Menu shortcut: {printed}"
    );
    Ok(())
}

/// What Settings > Apps runs to uninstall: the installed collector, which removes
/// everything, or the viewer's uninstall when only the viewer is installed.
pub fn uninstall_command(layout: &Layout) -> String {
    format!(
        "\"{}\" setup uninstall",
        layout.exe(Component::Collector).display()
    )
}

/// Writes the entry in Settings > Apps, which lists the install as `version`.
pub(crate) fn register(layout: &Layout, version: &str) -> Result<()> {
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::($env:INFERNAL_HIVE).CreateSubKey($env:INFERNAL_KEY)
try {
    $key.SetValue('DisplayName', $env:INFERNAL_NAME)
    $key.SetValue('DisplayVersion', $env:INFERNAL_VERSION)
    $key.SetValue('Publisher', $env:INFERNAL_PUBLISHER)
    if ($env:INFERNAL_ICON) { $key.SetValue('DisplayIcon', "$env:INFERNAL_ICON,0") }
    $key.SetValue('InstallLocation', $env:INFERNAL_FOLDER)
    if ($env:INFERNAL_UNINSTALL) {
        $key.SetValue('UninstallString', $env:INFERNAL_UNINSTALL)
        $key.SetValue('QuietUninstallString', $env:INFERNAL_UNINSTALL)
    }
    $key.SetValue('URLInfoAbout', $env:INFERNAL_URL)
    $key.SetValue('InstallDate', (Get-Date -Format 'yyyyMMdd'))
    $key.SetValue('EstimatedSize', [int]$env:INFERNAL_SIZE_KB, 'DWord')
    $key.SetValue('NoModify', 1, 'DWord')
    $key.SetValue('NoRepair', 1, 'DWord')
} finally {
    $key.Close()
}
'registered'
"#;
    let size_kb = Component::ALL
        .into_iter()
        .filter_map(|component| fs::metadata(layout.exe(component)).ok())
        .map(|file| file.len())
        .sum::<u64>()
        .div_ceil(1024)
        .min(0x7fff_ffff)
        .to_string();
    let viewer = layout.exe(Component::Viewer);
    let icon = if viewer.is_file() {
        viewer.into_os_string()
    } else {
        Default::default()
    };
    // Settings > Apps can only uninstall through the collector, which knows how; a
    // viewer installed by itself is removed from its own Settings page.
    let uninstall = if layout.exe(Component::Collector).is_file() {
        uninstall_command(layout)
    } else {
        String::new()
    };
    let printed = crate::powershell(
        SCRIPT,
        &[
            ("INFERNAL_HIVE", hive(layout).as_ref()),
            ("INFERNAL_KEY", layout.key.as_ref()),
            ("INFERNAL_NAME", NAME.as_ref()),
            ("INFERNAL_VERSION", version.as_ref()),
            ("INFERNAL_PUBLISHER", PUBLISHER.as_ref()),
            ("INFERNAL_ICON", icon.as_ref()),
            ("INFERNAL_FOLDER", layout.folder.as_os_str()),
            ("INFERNAL_UNINSTALL", uninstall.as_ref()),
            ("INFERNAL_URL", ABOUT_URL.as_ref()),
            ("INFERNAL_SIZE_KB", size_kb.as_ref()),
        ],
    )
    .context("Cannot add the entry in Settings > Apps")?;
    anyhow::ensure!(
        printed.ends_with("registered"),
        "Cannot add the entry in Settings > Apps: {printed}"
    );
    Ok(())
}

/// Removes the entry in Settings > Apps, which may be missing already.
fn unregister(layout: &Layout) -> Result<()> {
    const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
[Microsoft.Win32.Registry]::($env:INFERNAL_HIVE).DeleteSubKeyTree($env:INFERNAL_KEY, $false)
'unregistered'
";
    let printed = crate::powershell(
        SCRIPT,
        &[
            ("INFERNAL_HIVE", hive(layout).as_ref()),
            ("INFERNAL_KEY", layout.key.as_ref()),
        ],
    )
    .context("Cannot remove the entry in Settings > Apps")?;
    anyhow::ensure!(
        printed.ends_with("unregistered"),
        "Cannot remove the entry in Settings > Apps: {printed}"
    );
    Ok(())
}

/// Starts a hidden Windows PowerShell that deletes `exe` once it can, trying for half a
/// minute, and its folder if that leaves it empty. It first waits for the process
/// `after` to exit, when that is the one running `exe`.
pub(crate) fn remove_after_exit(exe: &Path, after: Option<u32>) -> Result<()> {
    use std::os::windows::process::CommandExt;

    const SCRIPT: &str = r"
$exe = $env:INFERNAL_EXE
if ($env:INFERNAL_PID) { Wait-Process -Id ([int]$env:INFERNAL_PID) -ErrorAction SilentlyContinue }
for ($i = 0; $i -lt 30 -and (Test-Path -LiteralPath $exe); $i++) {
    Remove-Item -LiteralPath $exe -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $exe) { Start-Sleep -Seconds 1 }
}
$folder = Split-Path -Parent $exe
if ((Test-Path -LiteralPath $folder) -and -not (Get-ChildItem -LiteralPath $folder -Force)) {
    Remove-Item -LiteralPath $folder -ErrorAction SilentlyContinue
}
";
    /// Lets the helper outlive a job that closes with the uninstaller, where allowed.
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let spawn = |flags: u32| {
        std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                SCRIPT,
            ])
            .env("INFERNAL_EXE", exe)
            .env(
                "INFERNAL_PID",
                after.map(|pid| pid.to_string()).unwrap_or_default(),
            )
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    spawn(crate::CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| spawn(crate::CREATE_NO_WINDOW))
        .with_context(|| format!("Cannot start removing {}", exe.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A layout in a temporary folder, with the uninstall entry under a key of its own
    /// in the user's hive, outside the Uninstall list.
    fn layout(root: &Path) -> Layout {
        Layout {
            folder: root.join("Program Files").join(NAME),
            shortcut: root.join("Start Menu").join(format!("{NAME}.lnk")),
            hive: Hive::User,
            key: format!(
                r"Software\InfernalWardenTest-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
        }
    }

    fn value(layout: &Layout, name: &str) -> Result<String> {
        crate::powershell(
            r"
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:KEY)
if ($key) { $key.GetValue($env:NAME) } else { 'no key' }
",
            &[("KEY", layout.key.as_ref()), ("NAME", name.as_ref())],
        )
    }

    #[test]
    fn both_components_install_and_uninstall() -> Result<()> {
        let root = tempfile::tempdir()?;
        let download = root.path().join("download");
        fs::create_dir_all(&download)?;
        for component in Component::ALL {
            fs::write(download.join(component.file()), vec![0u8; 3000])?;
        }
        let layout = layout(root.path());
        let elsewhere = root.path().join("elsewhere.exe");

        install(
            &layout,
            Component::Collector,
            &download.join(Component::Collector.file()),
            "0.1.0",
        )?;
        assert_eq!(
            layout.installed(Component::Collector),
            Some(crate::Installed {
                path: layout.exe(Component::Collector),
                version: String::from("0.1.0"),
            })
        );
        assert_eq!(layout.installed(Component::Viewer), None);
        assert!(!layout.shortcut.exists());
        assert_eq!(
            value(&layout, "UninstallString")?,
            uninstall_command(&layout)
        );

        install(
            &layout,
            Component::Viewer,
            &download.join(Component::Viewer.file()),
            "0.2.0",
        )?;
        assert!(layout.shortcut.exists());
        assert_eq!(value(&layout, "DisplayVersion")?, "0.2.0");
        assert_eq!(value(&layout, "EstimatedSize")?, "6");

        // With the collector gone the viewer is still installed, so the entry stays.
        uninstall(&layout, Component::Collector, &elsewhere)?;
        assert_eq!(layout.installed(Component::Collector), None);
        assert!(layout.installed(Component::Viewer).is_some());
        assert_eq!(value(&layout, "DisplayName")?, NAME);

        uninstall(&layout, Component::Viewer, &elsewhere)?;
        assert!(!layout.shortcut.exists());
        assert!(!layout.folder.exists());
        assert_eq!(value(&layout, "DisplayName")?, "no key");
        Ok(())
    }

    #[test]
    fn installing_the_installed_copy_only_registers_again() -> Result<()> {
        let root = tempfile::tempdir()?;
        let layout = layout(root.path());
        fs::create_dir_all(&layout.folder)?;
        let exe = layout.exe(Component::Collector);
        fs::write(&exe, b"collector")?;
        // A program with no record of its version doesn't count as installed.
        assert_eq!(layout.installed(Component::Collector), None);
        install(&layout, Component::Collector, &exe, "0.3.0")?;
        assert_eq!(fs::read(&exe)?, b"collector");
        assert_eq!(value(&layout, "DisplayVersion")?, "0.3.0");
        uninstall(
            &layout,
            Component::Collector,
            &root.path().join("elsewhere.exe"),
        )?;
        assert_eq!(value(&layout, "DisplayName")?, "no key");
        Ok(())
    }
}
