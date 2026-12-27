// SPDX-License-Identifier: MPL-2.0

//! MD5, SHA-1 and SHA-256 facades over RustCrypto's `md-5`, `sha1` and `sha2` (MIT OR Apache-2.0, `no_std`), so
//! callers never name a RustCrypto trait; a SHA-256 in hex without an allocation ([`sha256_hex`]); `ngfxe-bytes`'
//! hexadecimal printers and parsers, re-exported under their names there.
//!
//! HMAC is written here (RFC 2104, a few lines) rather than taken from the `hmac` crate, which would add `ctutils` and
//! `cmov` to the web core.

use md5::Digest as _;

pub use ngfxe_bytes::hex::{Hex, HexDigits, HexSpaced, HexUpper, is_lower_hex, unhex, unhex_lower, unhex_vec};

/// The SHA-256 of `data`.
#[must_use]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

/// The SHA-256 of `data` in lower-case hexadecimal: 64 digits, held without an allocation (a `str` by `Deref`).
#[must_use]
pub fn sha256_hex(data: &[u8]) -> HexDigits<64> {
    HexDigits::of(&sha256(data))
}

/// The SHA-1 of `data`: what a format states of its bytes (a BB5 certificate's partitions), never a security claim.
#[must_use]
pub fn sha1(data: &[u8]) -> [u8; 20] {
    sha1::Sha1::digest(data).into()
}

/// The MD5 of `data`: an integrity fingerprint only (installer members), never a security claim.
#[must_use]
pub fn md5(data: &[u8]) -> [u8; 16] {
    md5::Md5::digest(data).into()
}

/// HMAC-SHA-256 of `msg` under `key` (RFC 2104 over SHA-256), held to RFC 4231's vectors (`tests/hmac_vectors.rs`).
#[must_use]
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    hmac::<Sha256>(key, msg)
}

/// HMAC-SHA1 of `msg` under `key` (RFC 2104 over SHA-1), as the provisioning bootstrap's `MAC` parameter takes it
/// (OMA-WAP-ProvBoot §5.3). Held to RFC 2202's vectors (`tests/hmac_vectors.rs`).
#[must_use]
pub fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    hmac::<Sha1>(key, msg)
}

/// A hash of 64-octet blocks, as HMAC takes it.
trait Block64: Default {
    /// Its digest.
    type Digest: AsRef<[u8]>;
    /// Feeds `data`.
    fn feed(&mut self, data: &[u8]);
    /// The digest of everything fed.
    fn digest(self) -> Self::Digest;
}

impl Block64 for Sha256 {
    type Digest = [u8; 32];
    fn feed(&mut self, data: &[u8]) {
        self.update(data);
    }
    fn digest(self) -> [u8; 32] {
        self.finalize()
    }
}

impl Block64 for Sha1 {
    type Digest = [u8; 20];
    fn feed(&mut self, data: &[u8]) {
        self.update(data);
    }
    fn digest(self) -> [u8; 20] {
        self.finalize()
    }
}

/// RFC 2104 §2 over `H`: a key longer than the block hashed first, then zero-padded to the block; the inner hash over
/// the key XOR `0x36` and `msg`, the outer over the key XOR `0x5C` and the inner digest.
fn hmac<H: Block64>(key: &[u8], msg: &[u8]) -> H::Digest {
    const BLOCK: usize = 64;
    let long;
    let key = if key.len() > BLOCK {
        let mut h = H::default();
        h.feed(key);
        long = h.digest();
        long.as_ref()
    } else {
        key
    };
    let mut k = [0u8; BLOCK];
    for (d, s) in k.iter_mut().zip(key) {
        *d = *s;
    }
    let mut inner = H::default();
    inner.feed(&k.map(|b| b ^ 0x36));
    inner.feed(msg);
    let digest = inner.digest();
    let mut outer = H::default();
    outer.feed(&k.map(|b| b ^ 0x5C));
    outer.feed(digest.as_ref());
    outer.digest()
}

/// The bytes [`Sha256::update`] gives the rounds at a time, whole blocks. A browser runs a WebAssembly function first
/// as its quick compiler made it, some fifteen times slower here, and takes the optimized code only at the function's
/// next call: megabytes in one call would all go the slow way.
const PIECE: usize = 16 * 1024;

/// An incremental SHA-256.
#[derive(Clone, Debug, Default)]
pub struct Sha256(sha2::Sha256);

impl Sha256 {
    /// An empty hash.
    #[must_use]
    pub fn new() -> Self {
        Sha256(sha2::Sha256::new())
    }

    /// Feeds `data`, however long.
    pub fn update(&mut self, data: &[u8]) {
        for piece in data.chunks(PIECE) {
            self.0.update(piece);
        }
    }

    /// The digest of everything fed.
    #[must_use]
    pub fn finalize(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// An incremental MD5.
#[derive(Clone, Debug, Default)]
pub struct Md5(md5::Md5);

impl Md5 {
    /// An empty hash.
    #[must_use]
    pub fn new() -> Self {
        Md5(md5::Md5::new())
    }

    /// Feeds `data`.
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /// The digest of everything fed.
    #[must_use]
    pub fn finalize(self) -> [u8; 16] {
        self.0.finalize().into()
    }
}

/// An incremental SHA-1.
#[derive(Clone, Debug, Default)]
pub struct Sha1(sha1::Sha1);

impl Sha1 {
    /// An empty hash.
    #[must_use]
    pub fn new() -> Self {
        Sha1(sha1::Sha1::new())
    }

    /// Feeds `data`.
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /// The digest of everything fed.
    #[must_use]
    pub fn finalize(self) -> [u8; 20] {
        self.0.finalize().into()
    }
}
