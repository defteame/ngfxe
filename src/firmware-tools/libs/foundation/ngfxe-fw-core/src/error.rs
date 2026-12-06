// SPDX-License-Identifier: MPL-2.0

//! [`Error`]: why one call did not produce what was asked.
//!
//! Byte-related variants carry `(node, offset)`, the offset relative to that node's bytes. Every variant's status
//! class is [`Error::status`] (what `ngfxe-fw-cli` reads its exit code from).

use alloc::boxed::Box;

use crate::format_id::FormatId;
use crate::integrity::CheckKind;
use crate::node::NodeId;
use crate::outcome::{Guard, KeyState};
use crate::vocab::{CipherId, CodecId};
use ngfxe_bytes::IoError;

/// Why a byte structure did not parse (`Error::Format`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatErrorKind {
    /// The magic or signature is wrong.
    BadMagic,
    /// The structure needs `needed` more bytes than exist.
    Truncated {
        /// Bytes missing.
        needed: u64,
    },
    /// A field holds a value the format does not allow.
    BadField {
        /// The field (public name).
        field: &'static str,
    },
    /// An unknown record or section type: an error with its offset, never a byte scan.
    UnknownRecord {
        /// The type tag.
        tag: u32,
    },
    /// Two parts of the structure disagree.
    Inconsistent {
        /// What (public text).
        what: &'static str,
    },
    /// A check that the format requires to pass failed.
    Check {
        /// The check.
        check: CheckKind,
    },
    /// A codec failed on the bytes.
    Decode {
        /// The codec.
        codec: CodecId,
    },
}

/// The status class a Rust error maps to ([`Error::status`]): one per kind of failure a caller can act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusCode {
    /// A caller mistake ([`Error::InvalidArg`]).
    InvalidArg,
    /// An allocation was refused.
    NoMem,
    /// A byte source failed.
    Io,
    /// The bytes do not parse, or end too soon.
    Format,
    /// Recognised, but no handler exists.
    Unsupported,
    /// Recognised, and its handler is compiled out (a Cargo feature is off).
    FeatureDisabled,
    /// A structural guard refused.
    Rejected,
    /// A checksum, hash or identity disagreement.
    Mismatch,
    /// Ciphertext that cannot be decoded here.
    Encrypted,
    /// A decryptor exists and needs a key.
    KeyRequired,
    /// No such node, path segment or member.
    NotFound,
    /// A limit refused.
    Limit,
    /// The operation was cancelled.
    Cancelled,
    /// A call at the wrong time.
    State,
    /// A bug: a broken invariant, never from input data.
    Internal,
}

/// Why this call did not produce what was asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A caller mistake (a stale node id, a malformed path, an option out of range).
    #[error("invalid argument: {what}")]
    InvalidArg {
        /// What was wrong (public).
        what: &'static str,
    },
    /// A fallible allocation was refused.
    #[error("allocation of {wanted} bytes refused")]
    NoMem {
        /// The refused size.
        wanted: u64,
    },
    /// A byte source failed.
    #[error("{0}")]
    Io(IoError),
    /// The bytes do not parse as `format`.
    #[error("{format}: {kind:?} at offset {offset}")]
    Format {
        /// The node, when known.
        node: Option<NodeId>,
        /// The format.
        format: FormatId,
        /// Relative to the node's bytes.
        offset: u64,
        /// Why.
        kind: FormatErrorKind,
    },
    /// Recognised, but the handler is missing (`missing_feature: None`) or compiled out (`Some(feature)`). `format` is
    /// `None` for an operation that has no format.
    #[error("unsupported: {what}{}", .missing_feature.map_or_else(alloc::string::String::new, |f| alloc::format!(" (feature `{f}` is off)")))]
    Unsupported {
        /// The format, when one applies.
        format: Option<FormatId>,
        /// What (public).
        what: Box<str>,
        /// The Cargo feature that would enable it.
        missing_feature: Option<&'static str>,
    },
    /// A structural guard refused.
    #[error("refused by the {guard:?} guard")]
    Rejected {
        /// The node, when known.
        node: Option<NodeId>,
        /// The guard.
        guard: Guard,
    },
    /// A checksum, hash or identity disagreement.
    #[error("mismatch: {what}")]
    Mismatch {
        /// The node, when known.
        node: Option<NodeId>,
        /// What (public).
        what: Box<str>,
    },
    /// Ciphertext that cannot be decoded here (an unknown cipher, a key not recovered).
    #[error("encrypted ({})", .cipher.map_or("unknown cipher", |c| c.0))]
    Encrypted {
        /// The node, when known.
        node: Option<NodeId>,
        /// The cipher.
        cipher: Option<CipherId>,
        /// The key state (never `Required` or `Invalid`: those are `KeyRequired`).
        key: KeyState,
    },
    /// A decryptor exists and needs a key.
    #[error("a `{cipher}` key is required")]
    KeyRequired {
        /// The node, when known.
        node: Option<NodeId>,
        /// The cipher.
        cipher: CipherId,
    },
    /// No such node, path segment or member.
    #[error("not found")]
    NotFound,
    /// A limit refused (limits refuse, never truncate).
    #[error("limit `{what}` exceeded: {needed} > {limit}")]
    Limit {
        /// The limit (public name).
        what: &'static str,
        /// Its value.
        limit: u64,
        /// What was needed.
        needed: u64,
    },
    /// The operation was cancelled.
    #[error("cancelled")]
    Cancelled,
    /// A call at the wrong time (re-entry, a close with live dependants).
    #[error("invalid state")]
    State,
    /// A bug (a broken invariant); never from input data.
    #[error("internal error")]
    Internal,
}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        match e {
            IoError::Cancelled => Error::Cancelled,
            IoError::NoMem { wanted } => Error::NoMem { wanted },
            other => Error::Io(other),
        }
    }
}

impl Error {
    /// An `Unsupported` for a missing handler (`missing_feature: None`).
    #[must_use]
    pub fn unsupported(format: Option<FormatId>, what: &str) -> Self {
        Error::Unsupported {
            format,
            what: what.into(),
            missing_feature: None,
        }
    }

    /// An `Unsupported` for functionality compiled out (`missing_feature: Some(feature)`).
    #[must_use]
    pub fn feature_disabled(format: Option<FormatId>, what: &str, feature: &'static str) -> Self {
        Error::Unsupported {
            format,
            what: what.into(),
            missing_feature: Some(feature),
        }
    }

    /// The status class; `Io` maps per sub-variant because truncated input is a fact about the data.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Error::InvalidArg { .. } => StatusCode::InvalidArg,
            Error::NoMem { .. } => StatusCode::NoMem,
            Error::Io(io) => match io {
                IoError::UnexpectedEof { .. } | IoError::Decode { .. } => StatusCode::Format,
                IoError::Cancelled => StatusCode::Cancelled,
                IoError::LimitExceeded { .. } => StatusCode::Limit,
                IoError::NoMem { .. } => StatusCode::NoMem,
                IoError::KeyRequired { .. } => StatusCode::KeyRequired,
                _ => StatusCode::Io,
            },
            Error::Format { .. } => StatusCode::Format,
            Error::Unsupported {
                missing_feature: None, ..
            } => StatusCode::Unsupported,
            Error::Unsupported {
                missing_feature: Some(_),
                ..
            } => StatusCode::FeatureDisabled,
            Error::Rejected { .. } => StatusCode::Rejected,
            Error::Mismatch { .. } => StatusCode::Mismatch,
            Error::Encrypted { .. } => StatusCode::Encrypted,
            Error::KeyRequired { .. } => StatusCode::KeyRequired,
            Error::NotFound => StatusCode::NotFound,
            Error::Limit { .. } => StatusCode::Limit,
            Error::Cancelled => StatusCode::Cancelled,
            Error::State => StatusCode::State,
            Error::Internal => StatusCode::Internal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, FormatErrorKind, StatusCode};
    use crate::outcome::{Guard, KeyState};
    use crate::vocab::CipherId;
    use crate::{FormatId, NodeId};
    use ngfxe_bytes::IoError;

    #[test]
    fn errors_map_to_their_status() {
        let node = Some(NodeId(4));
        let cipher = CipherId::ZIPCRYPTO;
        for (e, want) in [
            (Error::KeyRequired { node, cipher }, StatusCode::KeyRequired),
            (
                Error::Encrypted {
                    node,
                    cipher: Some(cipher),
                    key: KeyState::NotApplicable,
                },
                StatusCode::Encrypted,
            ),
            (Error::unsupported(None, "no decoder"), StatusCode::Unsupported),
            (
                Error::feature_disabled(None, "7z", "sevenz"),
                StatusCode::FeatureDisabled,
            ),
            (
                Error::Format {
                    node,
                    format: FormatId::new("archive.zip"),
                    offset: 0,
                    kind: FormatErrorKind::BadMagic,
                },
                StatusCode::Format,
            ),
            (
                Error::Rejected {
                    node,
                    guard: Guard::PlaintextGuard,
                },
                StatusCode::Rejected,
            ),
        ] {
            assert_eq!(e.status(), want, "{e}");
        }
    }

    #[test]
    fn io_errors_map_per_sub_variant() {
        let eof = Error::from(IoError::UnexpectedEof {
            offset: 0,
            wanted: 1,
            len: 0,
        });
        assert_eq!(eof.status(), StatusCode::Format);
        assert_eq!(Error::from(IoError::Cancelled), Error::Cancelled);
        assert_eq!(Error::from(IoError::NoMem { wanted: 5 }), Error::NoMem { wanted: 5 });
        let backend = Error::from(IoError::Backend {
            code: -1,
            message: "x".into(),
        });
        assert_eq!(backend.status(), StatusCode::Io);
        let limit = Error::from(IoError::LimitExceeded { what: "w", limit: 1 });
        assert_eq!(limit.status(), StatusCode::Limit);
    }

    #[test]
    fn display_is_p0_text() {
        let e = Error::feature_disabled(None, "7z archives", "sevenz");
        assert_eq!(
            alloc::format!("{e}"),
            "unsupported: 7z archives (feature `sevenz` is off)"
        );
    }
}
