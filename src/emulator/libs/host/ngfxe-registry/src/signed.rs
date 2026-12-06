// SPDX-License-Identifier: MPL-2.0

//! An index's signature checked (native only): `<the index's URL>.sig` beside it, `ngfxe.sig/1` (`ngfxe-signing`),
//! Ed25519 over the index's bytes exactly as received.
//!
//! ngfxe's registry must be signed by one of the two keys built into the programs ([`ngfxe_signing::built_in`]).
//! Another registry is checked against the key the reader pinned when the person added it, or, when none was given,
//! the `signing.key` the index names the first time ([`first_key`]); one without a key is read as unsigned. A signed
//! index whose `sequence` is lower than the last one accepted from that registry is refused (an older index served
//! again); an equal sequence is the same index fetched again.

use std::fmt;

use ngfxe_signing::{PublicKey, SigError, Signature};

use crate::Index;

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Signed by this key, one the reader trusts, and not older than the last it accepted.
    Signed(PublicKey),
    /// No signature, and none required.
    Unsigned,
}

/// Why an index's signature was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignedError {
    /// A signature is required and there is none.
    Missing,
    /// The signature file or the signature itself.
    Signature(SigError),
    /// Older than the last index accepted: its sequence, and the last.
    Older(u64, u64),
}

impl fmt::Display for SignedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignedError::Missing => f.write_str("the index is not signed, and this registry's must be"),
            SignedError::Signature(e) => write!(f, "the index's signature: {e}"),
            SignedError::Older(got, last) => write!(
                f,
                "the index is older than the last one taken from this registry (sequence {got}, then {last}): kept \
                 the last"
            ),
        }
    }
}

impl std::error::Error for SignedError {}

/// What to check an index against.
#[derive(Clone, Copy, Debug)]
pub struct Trust<'a> {
    /// The keys trusted.
    pub keys: &'a [PublicKey],
    /// A signature is required (ngfxe's registry; a registry whose key is pinned).
    pub required: bool,
    /// The sequence of the last index accepted from this registry, if any.
    pub last: Option<u64>,
}

/// Checks an index (`bytes` as they came, `index` read from them) and its signature file's bytes (`sig`, when the
/// server had one).
///
/// # Errors
/// [`SignedError`].
pub fn check(bytes: &[u8], index: &Index, sig: Option<&[u8]>, trust: Trust<'_>) -> Result<Verdict, SignedError> {
    let verdict = match sig {
        None if trust.required => return Err(SignedError::Missing),
        None => Verdict::Unsigned,
        Some(s) => {
            let s = Signature::read(s).map_err(SignedError::Signature)?;
            Verdict::Signed(s.verify(bytes, trust.keys).map_err(SignedError::Signature)?)
        }
    };
    if let (Verdict::Signed(_), Some(last)) = (verdict, trust.last)
        && index.sequence < last
    {
        return Err(SignedError::Older(index.sequence, last));
    }
    Ok(verdict)
}

/// The key an index says it is signed with (`signing.key`): what a reader pins the first time, when the person gave
/// none, once the signature has been checked against it.
#[must_use]
pub fn first_key(index: &Index) -> Option<PublicKey> {
    index
        .signing
        .as_ref()
        .filter(|s| s.scheme == "ed25519")
        .and_then(|s| PublicKey::parse(&s.key).ok())
}
