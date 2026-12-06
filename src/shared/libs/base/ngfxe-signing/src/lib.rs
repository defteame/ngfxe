// SPDX-License-Identifier: MPL-2.0

//! ngfxe's detached Ed25519 signatures (ngfxe.sig/1), made from a seed and checked against trusted keys, and its public
//! keys.
//!
//! What ngfxe publishes for its programs to trust (its registry's index, the desktop programs' update manifests) is
//! signed over its exact bytes by its publishing workflow. The signature sits beside the file, named with [`SUFFIX`]
//! added (`registry.json.sig`).
//!
//! The signature file (`ngfxe.sig/1`) is JSON: `schema`, `key` (the signer's public key) and `signature` (Ed25519's 64
//! bytes, RFC 8032, over the signed file's bytes), both in lower-case hexadecimal; other fields are ignored. The named
//! key lets a reader that trusts several (the current one and the backup) pick it, and one that pins a third party's
//! key on first use see which it was.
//!
//! [`Signature::verify`] refuses a signature by a key the reader does not trust before it looks at the bytes; then
//! Ed25519 decides. [`Seed::sign`] takes the private key's 32-byte seed; [`Seed::generate`] makes one from the system's
//! random source. Ed25519 comes from `ring`, which the programs' TLS already uses (native only: the web build verifies
//! nothing and links none of it).

use std::fmt;

use ngfxe_digest::{Hex, sha256, unhex_lower};
use serde::{Deserialize, Serialize};

pub mod keys;

/// ngfxe's own registry index, signed by ngfxe's keys: the default of every build (the web app without an environment
/// file of ngfxe's, the desktop app once the person turns it on, the command line's `--server ngfxe`).
pub const REGISTRY: &str = "https://files.ngfxe.com/registry.json";

/// The signature file's schema id.
pub const SCHEMA: &str = "ngfxe.sig/1";
/// What a signed file's name gains to name its signature.
pub const SUFFIX: &str = ".sig";
/// The largest signature file read.
pub const SIG_MAX: usize = 4096;

/// Why a key, a seed or a signature was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SigError {
    /// Not a key or a seed: 64 lower-case hexadecimal digits.
    NotAKey(String),
    /// Not a signature file: why.
    NotASignature(String),
    /// Signed by a key the reader does not trust: its fingerprint.
    Untrusted(String),
    /// The signature does not match the bytes under the key it names.
    Mismatch(String),
    /// No key is trusted (ngfxe's keys are not set in this build).
    NoKeys,
    /// The system's random source failed.
    Random,
}

impl fmt::Display for SigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SigError::NotAKey(why) => write!(f, "not a key: {why}"),
            SigError::NotASignature(why) => write!(f, "not a signature ({SCHEMA}): {why}"),
            SigError::Untrusted(fp) => write!(f, "signed by a key this program does not trust ({fp})"),
            SigError::Mismatch(fp) => write!(f, "the signature does not match the file (key {fp})"),
            SigError::NoKeys => f.write_str("this build has no signing keys set"),
            SigError::Random => f.write_str("the system's random source failed"),
        }
    }
}

impl std::error::Error for SigError {}

/// 32 bytes from 64 lower-case hexadecimal digits.
fn hex32(text: &str) -> Result<[u8; 32], SigError> {
    let t = text.trim();
    unhex_lower::<32>(t).ok_or_else(|| {
        SigError::NotAKey(
            if lower_shaped(t, 64) {
                "a character that is not a hexadecimal digit"
            } else {
                "64 lower-case hexadecimal digits are due"
            }
            .to_owned(),
        )
    })
}

/// Whether `t` is `digits` long with no upper-case letter: what a refusal of lower-case hexadecimal says was wrong.
fn lower_shaped(t: &str, digits: usize) -> bool {
    t.len() == digits && !t.bytes().any(|c| c.is_ascii_uppercase())
}

/// An Ed25519 public key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// A key from its 32 bytes.
    #[must_use]
    pub const fn from_bytes(b: [u8; 32]) -> PublicKey {
        PublicKey(b)
    }

    /// A key from its text: 64 lower-case hexadecimal digits.
    ///
    /// # Errors
    /// [`SigError::NotAKey`].
    pub fn parse(text: &str) -> Result<PublicKey, SigError> {
        hex32(text).map(PublicKey)
    }

    /// Its bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Its text (lower-case hexadecimal).
    #[must_use]
    pub fn hex(&self) -> String {
        Hex(&self.0).to_string()
    }

    /// What people compare: the first 8 bytes of the key's SHA-256, four groups of four digits (`1a2b 3c4d 5e6f 7a8b`).
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let h = Hex(sha256(&self.0).get(..8).unwrap_or_default()).to_string();
        let mut out = String::with_capacity(19);
        for (i, c) in h.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                out.push(' ');
            }
            out.push(c);
        }
        out
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.fingerprint())
    }
}

/// ngfxe's own public keys as this build has them ([`keys`]): the current one first, then the backup; none where
/// they are not set.
#[must_use]
pub fn built_in() -> Vec<PublicKey> {
    [keys::CURRENT, keys::BACKUP]
        .iter()
        .filter(|k| !k.is_empty())
        .filter_map(|k| PublicKey::parse(k).ok())
        .collect()
}

/// A private key: Ed25519's 32-byte seed. Never printed by `Debug`; written out only by [`Seed::hex`]; wiped on drop
/// (`zeroize`, whose writes the compiler cannot remove as dead).
pub struct Seed([u8; 32]);

impl fmt::Debug for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seed(…)")
    }
}

impl Drop for Seed {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl Seed {
    /// A seed from its text: 64 lower-case hexadecimal digits (a secret store's value).
    ///
    /// # Errors
    /// [`SigError::NotAKey`], whose text never repeats the seed.
    pub fn parse(text: &str) -> Result<Seed, SigError> {
        hex32(text).map(Seed)
    }

    /// A seed from its bytes.
    #[must_use]
    pub const fn from_bytes(b: [u8; 32]) -> Seed {
        Seed(b)
    }

    /// Its text, for a secret store (or a person, once).
    #[must_use]
    pub fn hex(&self) -> String {
        Hex(&self.0).to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Seed {
    /// A new seed from the system's random source.
    ///
    /// # Errors
    /// [`SigError::Random`].
    pub fn generate() -> Result<Seed, SigError> {
        use ring::rand::{SecureRandom as _, SystemRandom};
        let mut b = [0u8; 32];
        SystemRandom::new().fill(&mut b).map_err(|_| SigError::Random)?;
        Ok(Seed(b))
    }

    fn pair(&self) -> ring::signature::Ed25519KeyPair {
        // a 32-byte seed is always a key (RFC 8032 §5.1.5): ring refuses only a seed of another length
        ring::signature::Ed25519KeyPair::from_seed_unchecked(&self.0).expect("a 32-byte seed is an Ed25519 key")
    }

    /// Its public key.
    #[must_use]
    pub fn public(&self) -> PublicKey {
        use ring::signature::KeyPair as _;
        let mut b = [0u8; 32];
        b.copy_from_slice(self.pair().public_key().as_ref());
        PublicKey(b)
    }

    /// The signature of `message` (its exact bytes) under this key.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> Signature {
        let pair = self.pair();
        let mut sig = [0u8; 64];
        sig.copy_from_slice(pair.sign(message).as_ref());
        Signature {
            key: self.public(),
            bytes: sig,
        }
    }
}

/// A detached signature: the key it names and its 64 bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Signature {
    /// The signer's public key, as the file names it.
    pub key: PublicKey,
    /// Ed25519's 64 bytes.
    pub bytes: [u8; 64],
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature(by {})", self.key.fingerprint())
    }
}

/// The file's JSON.
#[derive(Serialize, Deserialize)]
struct File {
    schema: String,
    key: String,
    signature: String,
}

impl Signature {
    /// Reads a signature file.
    ///
    /// # Errors
    /// [`SigError::NotASignature`]: larger than [`SIG_MAX`], not JSON, another schema, a key or a signature that is
    /// not lower-case hexadecimal of its length.
    pub fn read(file: &[u8]) -> Result<Signature, SigError> {
        let bad = |why: &str| SigError::NotASignature(why.to_owned());
        if file.len() > SIG_MAX {
            return Err(bad("more than 4 KiB"));
        }
        let f: File = serde_json::from_slice(file).map_err(|_| bad("not JSON with `schema`, `key` and `signature`"))?;
        if f.schema != SCHEMA {
            return Err(SigError::NotASignature(format!("its schema is `{}`", f.schema)));
        }
        let key = PublicKey::parse(&f.key).map_err(|_| bad("its `key` is not 64 lower-case hexadecimal digits"))?;
        let s = f.signature.trim();
        let bytes = unhex_lower::<64>(s).ok_or_else(|| {
            bad(if lower_shaped(s, 128) {
                "its `signature` is not hexadecimal"
            } else {
                "its `signature` is not 128 lower-case hexadecimal digits"
            })
        })?;
        Ok(Signature { key, bytes })
    }

    /// The signature file's text: fields in the order above, a trailing newline.
    #[must_use]
    pub fn to_json(&self) -> String {
        let f = File {
            schema: SCHEMA.to_owned(),
            key: self.key.hex(),
            signature: Hex(&self.bytes).to_string(),
        };
        let mut s = serde_json::to_string_pretty(&f).unwrap_or_default();
        s.push('\n');
        s
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Signature {
    /// Checks the signature over `message` (the signed file's exact bytes) against the keys the reader trusts; the key
    /// that signed it.
    ///
    /// # Errors
    /// [`SigError::NoKeys`] when `trusted` is empty, [`SigError::Untrusted`] for a key not among them,
    /// [`SigError::Mismatch`] when Ed25519 refuses.
    pub fn verify(&self, message: &[u8], trusted: &[PublicKey]) -> Result<PublicKey, SigError> {
        if trusted.is_empty() {
            return Err(SigError::NoKeys);
        }
        if !trusted.contains(&self.key) {
            return Err(SigError::Untrusted(self.key.fingerprint()));
        }
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, self.key.bytes())
            .verify(message, &self.bytes)
            .map(|()| self.key)
            .map_err(|_| SigError::Mismatch(self.key.fingerprint()))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// RFC 8032 §7.1, TEST 1: the seed, its public key, the signature of the empty message.
    const SEED: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    const PUBLIC: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    const EMPTY_SIG: &str = "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b";

    #[test]
    fn rfc_8032_test_1() {
        let seed = Seed::parse(SEED).unwrap();
        assert_eq!(seed.public().hex(), PUBLIC);
        let s = seed.sign(b"");
        assert_eq!(Hex(&s.bytes).to_string(), EMPTY_SIG);
        assert_eq!(s.verify(b"", &[seed.public()]).unwrap(), seed.public());
    }

    #[test]
    fn a_signature_file_round_trips_and_checks() {
        let seed = Seed::parse(SEED).unwrap();
        let msg = b"{\"schema\": \"ngfxe.registry/1\"}\n";
        let sig = seed.sign(msg);
        let text = sig.to_json();
        assert!(
            text.starts_with("{\n  \"schema\": \"ngfxe.sig/1\",\n  \"key\": \"d75a98"),
            "{text}"
        );
        let back = Signature::read(text.as_bytes()).unwrap();
        assert_eq!(back, sig);
        let trusted = [PublicKey::parse(PUBLIC).unwrap()];
        assert!(back.verify(msg, &trusted).is_ok());
        // one byte changed
        let mut other = msg.to_vec();
        other[3] ^= 1;
        assert!(matches!(back.verify(&other, &trusted), Err(SigError::Mismatch(_))));
        // another key trusted
        let stranger = Seed::from_bytes([7; 32]).public();
        assert!(matches!(back.verify(msg, &[stranger]), Err(SigError::Untrusted(_))));
        assert_eq!(back.verify(msg, &[]), Err(SigError::NoKeys));
        // the signature's bytes under its own named key, but changed
        let mut forged = back.clone();
        forged.bytes[0] ^= 1;
        assert!(matches!(forged.verify(msg, &trusted), Err(SigError::Mismatch(_))));
    }

    #[test]
    fn what_is_not_a_signature_is_refused() {
        let ok = Seed::from_bytes([1; 32]).sign(b"x").to_json();
        assert!(Signature::read(b"not json").is_err());
        assert!(Signature::read(ok.replace("ngfxe.sig/1", "ngfxe.sig/2").as_bytes()).is_err());
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        let key = v["key"].as_str().unwrap().to_ascii_uppercase();
        let shouted = ok.replace(v["key"].as_str().unwrap(), &key);
        assert!(Signature::read(shouted.as_bytes()).is_err());
        let short = ok.replace(v["signature"].as_str().unwrap(), "00");
        assert!(Signature::read(short.as_bytes()).is_err());
        let why = |text: String| match Signature::read(text.as_bytes()) {
            Err(SigError::NotASignature(why)) => why,
            other => panic!("{other:?}"),
        };
        let sig = v["signature"].as_str().unwrap();
        assert_eq!(
            why(short.clone()),
            "its `signature` is not 128 lower-case hexadecimal digits"
        );
        assert_eq!(
            why(ok.replace(sig, &sig.to_ascii_uppercase())),
            "its `signature` is not 128 lower-case hexadecimal digits"
        );
        assert_eq!(
            why(ok.replace(sig, &"g".repeat(128))),
            "its `signature` is not hexadecimal"
        );
        assert!(Signature::read(&vec![b' '; SIG_MAX + 1]).is_err());
    }

    #[test]
    fn keys_and_seeds_read_strictly() {
        assert!(PublicKey::parse(PUBLIC).is_ok());
        assert!(PublicKey::parse(&PUBLIC.to_ascii_uppercase()).is_err());
        assert!(PublicKey::parse(&PUBLIC[..62]).is_err());
        assert!(Seed::parse("zz").is_err());
        let not_a_key = |t: &str| match PublicKey::parse(t) {
            Err(SigError::NotAKey(why)) => why,
            other => panic!("{t}: {other:?}"),
        };
        let due = "64 lower-case hexadecimal digits are due";
        assert_eq!(not_a_key(&PUBLIC[..62]), due);
        assert_eq!(not_a_key(&PUBLIC.to_ascii_uppercase()), due);
        assert_eq!(
            not_a_key(&PUBLIC.replace('d', "+")),
            "a character that is not a hexadecimal digit"
        );
        assert!(
            PublicKey::parse(&format!(" {PUBLIC}\n")).is_ok(),
            "white space around it is not the key's"
        );
        let fp = PublicKey::parse(PUBLIC).unwrap().fingerprint();
        assert_eq!(fp.len(), 19);
        assert_eq!(fp.split(' ').count(), 4);
        assert_eq!(format!("{:?}", Seed::parse(SEED).unwrap()), "Seed(…)");
    }

    #[test]
    fn the_built_in_keys_are_keys_or_unset() {
        for k in [keys::CURRENT, keys::BACKUP] {
            assert!(k.is_empty() || PublicKey::parse(k).is_ok(), "{k}");
        }
        assert!(keys::CURRENT.is_empty() || keys::CURRENT != keys::BACKUP);
        let n = built_in().len();
        assert!(n == 0 || n == 2, "both keys or neither");
    }

    #[test]
    fn generated_seeds_differ_and_sign() {
        let a = Seed::generate().unwrap();
        let b = Seed::generate().unwrap();
        assert_ne!(a.public(), b.public());
        let s = a.sign(b"m");
        assert!(s.verify(b"m", &[b.public(), a.public()]).is_ok());
    }
}
