//! Who made a program: [`Local`] asks Windows about each file's signature and what it
//! says of itself, which the app uses; tests give the window a fixture instead.

use std::collections::HashMap;

use anyhow::Result;

/// How many programs are asked about at once, which keeps the list within what one
/// environment variable holds.
pub const BATCH: usize = 40;

/// What a program's file says about itself and who vouches for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// What the file calls itself, such as `Firefox`.
    pub description: Option<String>,
    /// Who the file says made it. Anyone can write anything here.
    pub company: Option<String>,
    pub signature: Signature,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Signature {
    /// Signed, and Windows trusts the signer named.
    Signed(String),
    /// Not signed at all.
    Unsigned,
    /// Signed, but Windows doesn't accept the signature, for the reason given.
    Rejected(String),
    /// The file is no longer where the program ran from.
    #[default]
    Gone,
}

impl Identity {
    /// One line for under the program's path.
    pub fn line(&self) -> String {
        let made = match (&self.description, &self.company) {
            (Some(description), Some(company)) => Some(format!("{description}, by {company}")),
            (Some(one), None) | (None, Some(one)) => Some(one.clone()),
            (None, None) => None,
        };
        let vouched = match &self.signature {
            Signature::Signed(signer) => format!("Signed by {signer}"),
            Signature::Unsigned => String::from("Not signed"),
            Signature::Rejected(why) => format!("Signature not accepted ({why})"),
            Signature::Gone => return String::from("The file is no longer there"),
        };
        match made {
            Some(made) => format!("{made} · {vouched}"),
            None => vouched,
        }
    }

    /// Whether the line deserves a second look.
    pub fn doubtful(&self) -> bool {
        matches!(self.signature, Signature::Unsigned | Signature::Rejected(_))
    }
}

/// Tells who made programs, by their paths. Used off the window's thread, so it is `Send`
/// and `Sync`.
pub trait Identities: Send + Sync {
    /// What is known of each of `paths`, at most [`BATCH`] of them.
    fn identify(&self, paths: &[String]) -> Result<HashMap<String, Identity>>;
}

/// This computer's files.
pub struct Local;

/// Prints a line for each path: the path, the signature's status, its signer, what the
/// file calls itself and who it says made it, between tabs.
#[cfg(windows)]
const SCRIPT: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
function Clean($text) { "$text" -replace '[\t\r\n]', ' ' }
foreach ($path in ($env:INFERNAL_PATHS -split "`n")) {
    if (-not $path) { continue }
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        "$path`tGone"
        continue
    }
    $about = (Get-Item -LiteralPath $path).VersionInfo
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    $signer = ''
    if ($signature.SignerCertificate) {
        $signer = $signature.SignerCertificate.GetNameInfo('SimpleName', $false)
    }
    "$path`t$($signature.Status)`t$(Clean $signer)`t$(Clean $about.FileDescription)`t$(Clean $about.CompanyName)"
}
"#;

#[cfg(windows)]
impl Identities for Local {
    fn identify(&self, paths: &[String]) -> Result<HashMap<String, Identity>> {
        use std::os::windows::process::CommandExt as _;

        use anyhow::Context as _;

        let output = std::process::Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                SCRIPT,
            ])
            .env("INFERNAL_PATHS", paths.join("\n"))
            .stdin(std::process::Stdio::null())
            .creation_flags(infernal_install::CREATE_NO_WINDOW)
            .output()
            .context("Cannot run Windows PowerShell")?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(parse)
            .collect())
    }
}

#[cfg(not(windows))]
impl Identities for Local {
    fn identify(&self, _: &[String]) -> Result<HashMap<String, Identity>> {
        Ok(HashMap::new())
    }
}

/// One line of the script's answer.
#[cfg_attr(not(windows), expect(dead_code))]
fn parse(line: &str) -> Option<(String, Identity)> {
    let mut fields = line.trim_end_matches(['\r', '\n']).split('\t');
    let path = fields.next().filter(|path| !path.is_empty())?;
    let status = fields.next()?;
    let mut field = || {
        fields
            .next()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let signer = field();
    let signature = match status {
        "Gone" => Signature::Gone,
        "Valid" => Signature::Signed(signer.unwrap_or_else(|| String::from("an unnamed signer"))),
        "NotSigned" => Signature::Unsigned,
        other => Signature::Rejected(reason(other)),
    };
    Some((
        path.to_owned(),
        Identity {
            description: field(),
            company: field(),
            signature,
        },
    ))
}

/// Why Windows didn't accept a signature, from the status it gives.
#[cfg_attr(not(windows), expect(dead_code))]
fn reason(status: &str) -> String {
    match status {
        "HashMismatch" => String::from("the file changed after it was signed"),
        "NotTrusted" => String::from("the signer isn't trusted"),
        "NotSupportedFileFormat" | "Incompatible" => String::from("it can't be checked"),
        other => other.to_owned(),
    }
}

#[cfg(test)]
pub mod fixture {
    use std::{collections::HashMap, sync::Arc};

    use anyhow::Result;

    use super::{Identities, Identity};

    /// Knows the programs it is made with and no others.
    pub struct Fixture(HashMap<String, Identity>);

    impl Fixture {
        pub fn new(known: impl IntoIterator<Item = (&'static str, Identity)>) -> Arc<Self> {
            Arc::new(Self(
                known
                    .into_iter()
                    .map(|(path, identity)| (path.to_owned(), identity))
                    .collect(),
            ))
        }
    }

    impl Identities for Fixture {
        fn identify(&self, paths: &[String]) -> Result<HashMap<String, Identity>> {
            Ok(paths
                .iter()
                .filter_map(|path| Some((path.clone(), self.0.get(path)?.clone())))
                .collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_answer_is_one_program() {
        let (path, identity) =
            parse("C:\\app\\app.exe\tValid\tExample Corp\tExample App\tExample Corporation\r")
                .unwrap();
        assert_eq!(path, r"C:\app\app.exe");
        assert_eq!(
            identity.line(),
            "Example App, by Example Corporation · Signed by Example Corp"
        );
        assert!(!identity.doubtful());
    }

    #[test]
    fn an_unsigned_program_with_nothing_to_say_is_doubtful() {
        let (_, identity) = parse("C:\\app\\app.exe\tNotSigned\t\t\t").unwrap();
        assert_eq!(identity.line(), "Not signed");
        assert!(identity.doubtful());
    }

    #[test]
    fn a_changed_file_says_why_its_signature_fails() {
        let (_, identity) = parse("C:\\app.exe\tHashMismatch\tExample Corp\tApp\t").unwrap();
        assert_eq!(
            identity.line(),
            "App · Signature not accepted (the file changed after it was signed)"
        );
    }

    #[test]
    fn a_program_that_was_removed_is_gone() {
        let (_, identity) = parse("C:\\app.exe\tGone").unwrap();
        assert_eq!(identity.line(), "The file is no longer there");
        assert!(!identity.doubtful());
    }

    /// Asking needs no rights. Windows signs its own command interpreter.
    #[cfg(windows)]
    #[test]
    fn this_computer_vouches_for_its_own_programs() {
        let system = std::env::var("SystemRoot").unwrap();
        let cmd = format!(r"{system}\System32\cmd.exe");
        let missing = format!(r"{system}\no-such-program.exe");
        let found = Local.identify(&[cmd.clone(), missing.clone()]).unwrap();
        assert!(matches!(found[&cmd].signature, Signature::Signed(_)));
        assert!(found[&cmd].company.is_some());
        assert_eq!(found[&missing].signature, Signature::Gone);
    }
}
