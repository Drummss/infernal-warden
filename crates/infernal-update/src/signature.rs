//! Whether a manifest was signed by the project.
//!
//! A release's `manifest.json.sig` is a signature over the manifest's bytes, made the way
//! OpenSSH signs a file (`ssh-keygen -Y sign`), so the key can stay in an SSH agent and
//! never be a file. The public halves of the keys that may sign are [`KEYS`], built into
//! every program that checks. The private halves are kept by the maintainer, away from
//! where releases are built, so nobody who can change the repository or its builds can
//! make a release these programs accept.

use anyhow::{Context, Result, bail};
use ssh_key::{PublicKey, SshSig};

/// The signature's file name in a release.
pub const SIGNATURE: &str = "manifest.json.sig";

/// What the signature says it is for. A signature the same key made for anything else,
/// such as a commit, isn't one over a release.
pub const NAMESPACE: &str = "infernal-warden-release";

/// The keys that may sign a release, as OpenSSH writes public keys. A release signed by
/// any one of them is accepted, so a key can be added here some versions before it
/// takes over from another.
///
/// The first is the one releases are signed with. The second is a spare, for the day
/// the first is lost: a release it signs can name the key that comes next.
pub const KEYS: &[&str] = &[
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIKUAlR0Qaqwc9X97/X1aB/SW1GoiJikRsNUDC/rVBo8c",
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINk4Ad38rnGjDTF2fi9gcfwiajUM9jQSB7PqXN4UfRx+",
];

/// Fails unless `signature` is one of the project's keys' over exactly `manifest`.
pub fn verify(manifest: &[u8], signature: &[u8]) -> Result<()> {
    verify_with(KEYS, manifest, signature)
}

/// Fails unless `signature` is over exactly `manifest`, for [`NAMESPACE`], by one of
/// `keys`.
pub fn verify_with(keys: &[&str], manifest: &[u8], signature: &[u8]) -> Result<()> {
    let signature = SshSig::from_pem(signature).context("The release's signature isn't one")?;
    for key in keys {
        let key = PublicKey::from_openssh(key).context("A built-in release key isn't one")?;
        // The key is compared first, so that a signature by another key is told apart
        // from one by this key over other bytes.
        if key.key_data() != signature.public_key() {
            continue;
        }
        return key
            .verify(NAMESPACE, manifest, &signature)
            .ok()
            .context("The release's signature doesn't match its manifest");
    }
    bail!("The release isn't signed by a key this version trusts")
}

/// Keys and signatures a test makes up. None of them is one of the project's.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use ssh_key::{HashAlg, LineEnding, PrivateKey, private::Ed25519Keypair};

    /// A key made from `seed`, and its public half as [`KEYS`](super::KEYS) holds them.
    pub fn key(seed: u8) -> (PrivateKey, String) {
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]));
        let public = key
            .public_key()
            .to_openssh()
            .expect("a made-up key writes as OpenSSH does");
        (key, public)
    }

    /// `key`'s signature over `bytes` for `namespace`, as a release publishes it.
    pub fn sign(key: &PrivateKey, namespace: &str, bytes: &[u8]) -> Vec<u8> {
        key.sign(namespace, HashAlg::Sha512, bytes)
            .and_then(|signature| signature.to_pem(LineEnding::LF))
            .expect("a made-up key signs")
            .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        testing::{key, sign},
        *,
    };

    #[test]
    fn the_built_in_keys_are_keys() {
        assert!(!KEYS.is_empty());
        let keys: Vec<_> = KEYS
            .iter()
            .map(|key| PublicKey::from_openssh(key).unwrap())
            .collect();
        // A spare that is the same key as the first would be no spare.
        assert_ne!(keys[0].key_data(), keys[1].key_data());
    }

    #[test]
    fn a_signature_by_a_trusted_key_over_these_bytes_passes() {
        let (key, public) = key(1);
        let (_, other) = self::key(2);
        let signature = sign(&key, NAMESPACE, b"manifest");
        verify_with(&[&public], b"manifest", &signature).unwrap();
        // Any one of the keys will do, wherever it is in the list.
        verify_with(&[&other, &public], b"manifest", &signature).unwrap();
    }

    #[test]
    fn a_signature_over_other_bytes_fails() {
        let (key, public) = key(1);
        let signature = sign(&key, NAMESPACE, b"manifest");
        assert!(verify_with(&[&public], b"manifest ", &signature).is_err());
        assert!(verify_with(&[&public], b"", &signature).is_err());
    }

    #[test]
    fn a_signature_by_a_key_that_isn_t_trusted_fails() {
        let (key, _) = key(1);
        let (_, other) = self::key(2);
        let signature = sign(&key, NAMESPACE, b"manifest");
        assert!(verify_with(&[&other], b"manifest", &signature).is_err());
        assert!(verify_with(&[], b"manifest", &signature).is_err());
        // The project's own keys didn't make it either.
        assert!(verify(b"manifest", &signature).is_err());
    }

    #[test]
    fn a_signature_made_for_something_else_fails() {
        let (key, public) = key(1);
        // What git signs a commit as.
        let signature = sign(&key, "git", b"manifest");
        assert!(verify_with(&[&public], b"manifest", &signature).is_err());
    }

    #[test]
    fn what_isn_t_a_signature_fails() {
        let (_, public) = key(1);
        assert!(verify_with(&[&public], b"manifest", b"").is_err());
        assert!(verify_with(&[&public], b"manifest", b"manifest").is_err());
    }
}
