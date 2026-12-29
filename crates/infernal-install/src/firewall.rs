//! Keeping programs off the network with Windows Firewall rules.
//!
//! Each blocked program has two rules, one for what it sends and one for what reaches it,
//! in a group named after the supervisor, so they show together in Windows' own firewall
//! console and can be removed there too. Reading them needs no rights; changing them
//! needs administrator rights.

use std::{ffi::OsStr, path::Path};

use anyhow::{Context, Result, bail};

use crate::{NAME, powershell};

/// Sets up the group's name and the list of its rules with the program each is for.
const RULES: &str = r"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$group = $env:INFERNAL_GROUP
function Rules {
    foreach ($rule in @(Get-NetFirewallRule -Group $group -ErrorAction SilentlyContinue)) {
        $filter = $rule | Get-NetFirewallApplicationFilter
        [pscustomobject]@{ Rule = $rule; Program = $filter.Program }
    }
}
";

/// The programs kept off the network, in the order of their paths.
pub fn blocked() -> Result<Vec<String>> {
    let script = format!("{RULES}\nRules | ForEach-Object {{ $_.Program }} | Sort-Object -Unique");
    let printed = powershell(&script, &[("INFERNAL_GROUP", OsStr::new(NAME))])
        .context("Cannot read the firewall's rules")?;
    Ok(printed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Keeps the program at `path` off the network in both directions, replacing any rules
/// the group already has for it.
pub fn block(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        bail!("{} isn't the full path of a program", path.display());
    }
    let script = format!(
        r"{RULES}
$program = $env:INFERNAL_PROGRAM
Rules | Where-Object {{ $_.Program -eq $program }} | ForEach-Object {{ $_.Rule | Remove-NetFirewallRule }}
$name = Split-Path -Leaf $program
foreach ($direction in 'Outbound', 'Inbound') {{
    $null = New-NetFirewallRule -DisplayName ($group + ': block ' + $name) -Group $group `
        -Description ('Added by ' + $group + '.') -Direction $direction -Program $program -Action Block
}}
"
    );
    powershell(
        &script,
        &[
            ("INFERNAL_GROUP", OsStr::new(NAME)),
            ("INFERNAL_PROGRAM", path.as_os_str()),
        ],
    )
    .with_context(|| format!("Cannot block {}", path.display()))?;
    Ok(())
}

/// Removes the group's rules for the program at `path`. Doing so for a program with none
/// changes nothing.
pub fn unblock(path: &Path) -> Result<()> {
    let script = format!(
        r"{RULES}
$program = $env:INFERNAL_PROGRAM
Rules | Where-Object {{ $_.Program -eq $program }} | ForEach-Object {{ $_.Rule | Remove-NetFirewallRule }}
"
    );
    powershell(
        &script,
        &[
            ("INFERNAL_GROUP", OsStr::new(NAME)),
            ("INFERNAL_PROGRAM", path.as_os_str()),
        ],
    )
    .with_context(|| format!("Cannot unblock {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reading needs no rights; what it answers depends on the computer.
    #[test]
    fn this_computer_lists_what_is_blocked() {
        let blocked = blocked().unwrap();
        assert!(blocked.iter().all(|path| !path.is_empty()));
    }

    #[test]
    fn only_a_full_path_can_be_blocked() {
        let error = block(Path::new("app.exe")).unwrap_err();
        assert!(format!("{error:#}").contains("full path"));
    }
}
