//! Fetching the databases from DB-IP.

use std::{os::windows::process::CommandExt as _, path::Path};

use anyhow::{Context, Result, bail};

use crate::{COUNTRIES, NETWORKS};

/// Starts a console program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Fetches each database for this month, or last month's while this month's isn't out,
/// unpacks it beside the one in use, and swaps it in only once it is whole. Windows
/// PowerShell does the fetching, so this program holds no code that reaches the network.
const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$folder = $env:INFERNAL_FOLDER
$null = New-Item -ItemType Directory -Force -Path $folder
$months = (Get-Date).ToUniversalTime(), (Get-Date).ToUniversalTime().AddMonths(-1) |
    ForEach-Object { $_.ToString('yyyy-MM') }
foreach ($pair in $env:INFERNAL_FILES -split ';') {
    $source, $file = $pair -split '='
    $packed = Join-Path $folder ($file + '.gz')
    $fetched = $false
    foreach ($month in $months) {
        try {
            Invoke-WebRequest -UseBasicParsing -Uri ('https://download.db-ip.com/free/' + $source + '-' + $month + '.mmdb.gz') -OutFile $packed
            $fetched = $true
            break
        } catch {
            $why = $_.Exception.Message
        }
    }
    if (-not $fetched) { throw ('DB-IP gave no ' + $source + ' database: ' + $why) }
    $unpacked = Join-Path $folder ($file + '.new')
    $in = [IO.File]::OpenRead($packed)
    try {
        $gzip = New-Object IO.Compression.GZipStream($in, [IO.Compression.CompressionMode]::Decompress)
        $out = [IO.File]::Create($unpacked)
        try { $gzip.CopyTo($out) } finally { $out.Dispose(); $gzip.Dispose() }
    } finally { $in.Dispose() }
    Remove-Item -LiteralPath $packed
    Move-Item -LiteralPath $unpacked -Destination (Join-Path $folder $file) -Force
}
";

/// Fetches both databases into `folder`, replacing what it holds. This is the one thing
/// here that uses the network: two downloads from `download.db-ip.com`, which say nothing
/// of this computer but its address and that it asked.
pub fn download(folder: &Path) -> Result<()> {
    let files = format!("dbip-country-lite={COUNTRIES};dbip-asn-lite={NETWORKS}");
    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .env("INFERNAL_FOLDER", folder)
        .env("INFERNAL_FILES", files)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Cannot run Windows PowerShell")?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        // PowerShell follows the message with where in the script it came from.
        let why = why.lines().next().unwrap_or_default().trim();
        bail!("The databases couldn't be fetched: {why}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads the real databases, so it runs only when asked to, with `--ignored`.
    #[test]
    #[ignore = "downloads from db-ip.com"]
    fn fetching_fills_an_empty_folder_with_databases_that_read() {
        let folder = tempfile::tempdir().unwrap();
        let into = folder.path().join("places");
        download(&into).unwrap();
        assert!(crate::status(&into).fetched.is_some());
        let places = crate::Places::open(&into).unwrap().expect("the databases");
        let place = places.lookup("1.1.1.1".parse().unwrap());
        assert!(place.code.is_some() && place.network.is_some(), "{place:?}");
        // Nothing is left over from the fetching.
        assert_eq!(std::fs::read_dir(&into).unwrap().count(), 2);
    }
}
