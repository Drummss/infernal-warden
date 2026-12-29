//! Running a program with administrator rights, which Windows asks the person at the
//! computer to allow.

use std::{ffi::OsString, fs, path::Path};

use anyhow::{Context, Result, bail};

/// Whether this process has administrator rights.
pub fn is_elevated() -> bool {
    crate::service::may_change()
}

/// Starts `exe` with `arguments` and administrator rights, without a window, and leaves
/// it running. Windows shows its prompt first. Nothing the program prints comes back, so
/// one that should say what went wrong is given somewhere to write it in `arguments`.
pub fn start(exe: &Path, arguments: &[&str]) -> Result<()> {
    const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
try {
    $null = Start-Process -FilePath $env:INFERNAL_EXE -ArgumentList $env:INFERNAL_ARGUMENTS -Verb RunAs -WindowStyle Hidden -PassThru
} catch {
    'declined'
    exit 0
}
'started'
";
    let line: Vec<String> = arguments.iter().map(|argument| quoted(argument)).collect();
    let printed = crate::powershell(
        SCRIPT,
        &[
            ("INFERNAL_EXE", exe.as_os_str()),
            (
                "INFERNAL_ARGUMENTS",
                OsString::from(line.join(" ")).as_ref(),
            ),
        ],
    )?;
    match printed.lines().last().unwrap_or_default().trim() {
        "started" => Ok(()),
        _ => bail!("Windows didn't give administrator rights, so nothing was started"),
    }
}

/// Runs `exe` with `arguments` and administrator rights, without a window, and waits for
/// it. Windows shows its prompt first. The program is given `--report` and a file to
/// write what went wrong to, since nothing it prints comes back; that is this function's
/// error when the program fails.
pub fn elevate(exe: &Path, arguments: &[&str]) -> Result<()> {
    const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
try {
    $process = Start-Process -FilePath $env:INFERNAL_EXE -ArgumentList $env:INFERNAL_ARGUMENTS -Verb RunAs -WindowStyle Hidden -Wait -PassThru
} catch {
    'declined'
    exit 0
}
'exit ' + $process.ExitCode
";
    let report = tempfile::Builder::new()
        .prefix("infernal-warden-setup-")
        .suffix(".txt")
        .tempfile()
        .context("Cannot make a file for the result")?
        .into_temp_path();
    let mut line: Vec<String> = arguments.iter().map(|argument| quoted(argument)).collect();
    line.push(String::from("--report"));
    line.push(quoted(&report.to_string_lossy()));
    let printed = crate::powershell(
        SCRIPT,
        &[
            ("INFERNAL_EXE", exe.as_os_str()),
            (
                "INFERNAL_ARGUMENTS",
                OsString::from(line.join(" ")).as_ref(),
            ),
        ],
    )?;
    match printed.lines().last().unwrap_or_default().trim() {
        "exit 0" => Ok(()),
        "declined" => bail!("Windows didn't give administrator rights, so nothing was changed"),
        _ => {
            let why = fs::read_to_string(&report).unwrap_or_default();
            if why.trim().is_empty() {
                bail!("{} failed without saying why", exe.display());
            }
            bail!("{}", why.trim());
        }
    }
}

/// `argument` as one word of a Windows command line.
fn quoted(argument: &str) -> String {
    if argument.is_empty() || argument.contains([' ', '\t']) {
        format!("\"{argument}\"")
    } else {
        argument.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_with_spaces_are_quoted() {
        assert_eq!(quoted("install"), "install");
        assert_eq!(
            quoted(r"C:\Temp Files\report.txt"),
            r#""C:\Temp Files\report.txt""#
        );
    }
}
