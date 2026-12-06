// SPDX-License-Identifier: MPL-2.0

//! [`Outcome`]: how much of a node's format is understood and decodable for its role.
//!
//! Every node has exactly one outcome. "Plausible success" is the worst outcome: a partial result is never
//! [`Outcome::Supported`], and a statistical decrypt with no plaintext oracle is `Partial{DecryptOracle}`.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use crate::vocab::CipherId;

/// A named gap in a partial result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// What is missing (public text), e.g. `"DecryptOracle"`, `"container unreadable: truncated"`.
    pub what: Box<str>,
}

/// How a key was recovered, or which methods were tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyMethod {
    /// The 4-fold anchor.
    Anchor4,
    /// The statistical method (never `Supported` without an oracle).
    Statistical,
    /// Supplied by the user.
    User,
    /// TIKU/WD2: the image's own stored window checksum.
    WindowSum,
}

impl KeyMethod {
    /// Its id, as the tools print it (`anchor4`, `window-sum`, …): spelled here, so that renaming the variant leaves
    /// the output alone.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            KeyMethod::Anchor4 => "anchor4",
            KeyMethod::Statistical => "statistical",
            KeyMethod::User => "user",
            KeyMethod::WindowSum => "window-sum",
        }
    }
}

/// The key state of an encrypted node; never a key value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// No key applies (unknown cipher, or plaintext).
    NotApplicable,
    /// A decryptor exists and needs a key the caller has not supplied.
    Required,
    /// The supplied key failed its acceptance test.
    Invalid,
    /// Every recovery method failed.
    NotRecovered {
        /// The methods tried, in ladder order.
        tried: Vec<KeyMethod>,
    },
    /// Recovered by this method.
    Recovered(KeyMethod),
}

impl KeyState {
    /// The state's id, as the tools print it (`required`, `not-recovered`, …), without its method or methods.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        match self {
            KeyState::NotApplicable => "not-applicable",
            KeyState::Required => "required",
            KeyState::Invalid => "invalid",
            KeyState::NotRecovered { .. } => "not-recovered",
            KeyState::Recovered(_) => "recovered",
        }
    }
}

/// A structural guard that refused an interpretation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Guard {
    /// The plaintext guard refused a decrypt.
    PlaintextGuard,
    /// A container that contains itself (ancestor content id).
    AncestorLoop,
    /// The nesting depth limit.
    DepthLimit,
    /// An output inside a git working tree.
    OutputInGitTree,
    /// An output that already exists (never overwrite).
    OutputExists,
    /// A unit data read without a reveal grant, or any secret read.
    Privacy,
}

impl Guard {
    /// Its name, as the tools print it (`PlaintextGuard`, `DepthLimit`, …).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Guard::PlaintextGuard => "PlaintextGuard",
            Guard::AncestorLoop => "AncestorLoop",
            Guard::DepthLimit => "DepthLimit",
            Guard::OutputInGitTree => "OutputInGitTree",
            Guard::OutputExists => "OutputExists",
            Guard::Privacy => "Privacy",
        }
    }
}

/// How much of a node's format is understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Fully understood for the node's role.
    Supported,
    /// Usable, with named gaps.
    Partial {
        /// The gaps.
        missing: Vec<Gap>,
    },
    /// Ciphertext; see [`KeyState`].
    Encrypted {
        /// The cipher, `None` = unknown.
        cipher: Option<CipherId>,
        /// The key state.
        key: KeyState,
        /// The encrypted ranges of the node's bytes.
        ranges: Vec<Range<u64>>,
    },
    /// Recognised, handler missing (`missing_feature: None`) or compiled out (`Some(feature)`).
    Unsupported {
        /// What (public text).
        what: Box<str>,
        /// The Cargo feature that would enable it.
        missing_feature: Option<&'static str>,
    },
    /// No rule identified the bytes.
    Unknown {
        /// The first eight bytes (zero-padded).
        magic: [u8; 8],
    },
    /// A structural guard refused an interpretation.
    Rejected {
        /// The guard.
        guard: Guard,
    },
}

/// Lists every [`Outcome`] variant into `$m!`: [`Outcome::name`]'s match is made from it, so it names every variant,
/// and the facade's protocol mapping holds its DTO to it.
#[macro_export]
macro_rules! outcome_variants {
    ($m:ident) => {
        $m! { Supported, Partial, Encrypted, Unsupported, Unknown, Rejected }
    };
}

impl Outcome {
    /// `Unknown` from a node's first bytes (zero-padded to eight).
    #[must_use]
    pub fn unknown_from(head: &[u8]) -> Outcome {
        let mut magic = [0u8; 8];
        for (d, s) in magic.iter_mut().zip(head) {
            *d = *s;
        }
        Outcome::Unknown { magic }
    }

    /// A one-gap partial result.
    #[must_use]
    pub fn partial(what: &str) -> Outcome {
        Outcome::Partial {
            missing: alloc::vec![Gap { what: what.into() }],
        }
    }

    /// Whether the node is fully understood.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        matches!(self, Outcome::Supported)
    }

    /// The variant name, for reports and diagnostics.
    #[must_use]
    pub fn name(&self) -> &'static str {
        macro_rules! names {
            ($($v:ident),*) => {
                match self { $(Outcome::$v { .. } => stringify!($v)),* }
            };
        }
        outcome_variants!(names)
    }
}

#[cfg(test)]
mod tests {
    use super::Outcome;

    #[test]
    fn unknown_pads_and_truncates_the_magic() {
        assert_eq!(
            Outcome::unknown_from(b"MZ"),
            Outcome::Unknown {
                magic: *b"MZ\0\0\0\0\0\0"
            }
        );
        assert_eq!(
            Outcome::unknown_from(b"0123456789"),
            Outcome::Unknown { magic: *b"01234567" }
        );
    }

    #[test]
    fn names() {
        assert_eq!(Outcome::Supported.name(), "Supported");
        assert_eq!(Outcome::partial("x").name(), "Partial");
        assert!(!Outcome::partial("x").is_supported());
    }

    /// The spellings the tools print, pinned: the studio's `recovered:anchor4` and a guard's name.
    #[test]
    fn spellings() {
        use super::{Guard, KeyMethod, KeyState};
        let methods = [
            KeyMethod::Anchor4,
            KeyMethod::Statistical,
            KeyMethod::User,
            KeyMethod::WindowSum,
        ];
        let ids: alloc::vec::Vec<&str> = methods.iter().map(|m| m.id()).collect();
        assert_eq!(ids, ["anchor4", "statistical", "user", "window-sum"]);
        let states = [
            KeyState::NotApplicable,
            KeyState::Required,
            KeyState::Invalid,
            KeyState::NotRecovered { tried: alloc::vec![] },
            KeyState::Recovered(KeyMethod::User),
        ];
        let ids: alloc::vec::Vec<&str> = states.iter().map(KeyState::id).collect();
        assert_eq!(
            ids,
            ["not-applicable", "required", "invalid", "not-recovered", "recovered"]
        );
        assert_eq!(Guard::PlaintextGuard.name(), "PlaintextGuard");
        assert_eq!(Guard::OutputInGitTree.name(), "OutputInGitTree");
    }
}
