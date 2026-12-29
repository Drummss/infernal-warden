//! Versions, such as `0.2.0`, and which of two is the later.

use anyhow::{Context, Result};

/// A version's three numbers. Releases carry nothing after them.
fn numbers(version: &str) -> Result<[u64; 3]> {
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        *number = parts
            .next()
            .and_then(|part| part.parse().ok())
            .with_context(|| format!("{version:?} isn't a version"))?;
    }
    anyhow::ensure!(parts.next().is_none(), "{version:?} isn't a version");
    Ok(numbers)
}

/// Whether `version` is later than `than`.
pub fn is_newer(version: &str, than: &str) -> Result<bool> {
    Ok(numbers(version)? > numbers(than)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_their_numbers_not_their_text() -> Result<()> {
        assert!(is_newer("0.10.0", "0.9.0")?);
        assert!(is_newer("1.0.0", "0.99.99")?);
        assert!(is_newer("0.1.1", "0.1.0")?);
        assert!(!is_newer("0.1.0", "0.1.0")?);
        assert!(!is_newer("0.1.0", "0.2.0")?);
        Ok(())
    }

    #[test]
    fn what_isn_t_a_version_is_an_error() {
        for odd in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "v1.2.3",
            "1.2.3-rc1",
            "-1.0.0",
        ] {
            assert!(is_newer(odd, "0.1.0").is_err(), "{odd}");
            assert!(is_newer("0.1.0", odd).is_err(), "{odd}");
        }
    }
}
