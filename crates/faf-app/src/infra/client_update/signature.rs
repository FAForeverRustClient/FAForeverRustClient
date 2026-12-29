//! Whether the maintainers made an installer.
//!
//! The release workflow signs every installer with a key only its approved
//! runs can read (`scripts/installer-signatures.mjs`), and the public half is
//! compiled in here. The published checksum cannot answer this question: it
//! comes from the release, and so from whoever put the installer there.

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};

/// The release asset that holds the signatures, beside the installers: a line
/// each, the signature in base64 and the installer's name.
pub(super) const FILE_NAME: &str = "installer-signatures.txt";
/// A line is about 150 bytes, and a release has five installers.
pub(super) const MAX_BYTES: u64 = 64 * 1024;

const SHIPPED: &str = include_str!("signature/trusted-keys.txt");

/// The public keys whose signature an installer needs. With none, installers
/// are taken without one.
#[derive(Debug, Clone, Default)]
pub struct TrustedKeys(Vec<Vec<u8>>);

impl TrustedKeys {
    /// The keys this client was built with.
    pub fn shipped() -> Self {
        Self::parse(SHIPPED)
    }

    /// A line that is no key stays in the list as one nothing can match: a
    /// slip in the file must not turn the check off.
    fn parse(text: &str) -> Self {
        Self(
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(|line| decode(line).unwrap_or_default())
                .collect(),
        )
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `signatures`, the text of a release's [`FILE_NAME`], holds one
    /// by a trusted key for this installer.
    pub(super) fn vouch_for(
        &self,
        signatures: &str,
        version: &str,
        name: &str,
        digest: &[u8; 32],
    ) -> bool {
        let statement = statement(version, name, digest);
        signatures
            .lines()
            .filter_map(|line| line.trim_end().split_once(' '))
            .filter(|(_, signed)| *signed == name)
            .filter_map(|(signature, _)| decode(signature))
            .any(|signature| {
                self.0.iter().any(|key| {
                    UnparsedPublicKey::new(&ED25519, key)
                        .verify(statement.as_bytes(), &signature)
                        .is_ok()
                })
            })
    }
}

fn decode(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/// What is signed. The version and the name are in it so that an old
/// installer, whose signature stays good, cannot be offered as a new release.
/// The script builds the same text.
fn statement(version: &str, name: &str, digest: &[u8; 32]) -> String {
    let sha256: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("FAForever Client installer\n{version}\n{name}\n{sha256}\n")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    /// A key pair for tests, the same for the same `seed`.
    fn key(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).expect("a seed of 32 bytes")
    }

    /// The keys of a client that trusts these test keys.
    pub(in super::super) fn trusting(seeds: &[u8]) -> TrustedKeys {
        TrustedKeys(
            seeds
                .iter()
                .map(|seed| key(*seed).public_key().as_ref().to_vec())
                .collect(),
        )
    }

    /// The line a release signed with test key `seed` has for an installer.
    pub(in super::super) fn signed(
        seed: u8,
        version: &str,
        name: &str,
        digest: &[u8; 32],
    ) -> String {
        let signature = key(seed).sign(statement(version, name, digest).as_bytes());
        let signature = base64::engine::general_purpose::STANDARD.encode(signature);
        format!("{signature} {name}\n")
    }

    const NAME: &str = "FAForever.Client_1.3.0_x64-setup.exe";
    const DIGEST: [u8; 32] = [0xab; 32];

    /// Made by `scripts/installer-signatures.mjs` with test key 7, whose own
    /// test expects the same line. Either side changing what is signed fails.
    const BY_THE_SCRIPT: &str = "SdKefOgABKaBTGlb2B0shRq54HlT8FvKsngNmInkIN6AqDkbaZGrdpisg6fLDWVvCIV8zmEgI/u0Pd6C3F3aDQ== FAForever.Client_1.3.0_x64-setup.exe\n";

    #[test]
    fn what_the_release_script_signs_is_what_is_checked_here() {
        assert_eq!(signed(7, "1.3.0", NAME, &DIGEST), BY_THE_SCRIPT);
        assert!(trusting(&[7]).vouch_for(BY_THE_SCRIPT, "1.3.0", NAME, &DIGEST));
        // A second key is trusted beside it: that is how one replaces another.
        assert!(trusting(&[9, 7]).vouch_for(BY_THE_SCRIPT, "1.3.0", NAME, &DIGEST));
    }

    #[test]
    fn a_signature_counts_for_one_installer_of_one_release_by_a_trusted_key() {
        let keys = trusting(&[7]);
        let good = signed(7, "1.3.0", NAME, &DIGEST);
        let renamed = good.replace(NAME, "other-setup.exe");
        for (signatures, version, name, digest, what) in [
            (
                &good,
                "1.4.0",
                NAME,
                DIGEST,
                "an old installer as a newer release",
            ),
            (
                &good,
                "1.3.0",
                "other-setup.exe",
                DIGEST,
                "another installer",
            ),
            (
                &renamed,
                "1.3.0",
                "other-setup.exe",
                DIGEST,
                "a relabelled signature",
            ),
            (&good, "1.3.0", NAME, [0; 32], "another file"),
            (
                &signed(9, "1.3.0", NAME, &DIGEST),
                "1.3.0",
                NAME,
                DIGEST,
                "an unknown key",
            ),
            (&format!("{NAME}\n"), "1.3.0", NAME, DIGEST, "no signature"),
            (&String::new(), "1.3.0", NAME, DIGEST, "an empty file"),
        ] {
            assert!(
                !keys.vouch_for(signatures, version, name, &digest),
                "{what}"
            );
        }
        assert!(keys.vouch_for(&good, "1.3.0", NAME, &DIGEST));
    }

    #[test]
    fn a_line_that_is_no_key_keeps_the_check_on() {
        let keys = TrustedKeys::parse("# a comment\n\nnot a key\n");
        assert!(!keys.is_empty());
        assert!(!keys.vouch_for(BY_THE_SCRIPT, "1.3.0", NAME, &DIGEST));
        assert!(TrustedKeys::parse("# only a comment\n").is_empty());
    }

    #[test]
    fn every_shipped_key_is_one() {
        for key in TrustedKeys::shipped().0 {
            assert_eq!(
                key.len(),
                32,
                "a line of trusted-keys.txt is no Ed25519 key"
            );
        }
    }
}
