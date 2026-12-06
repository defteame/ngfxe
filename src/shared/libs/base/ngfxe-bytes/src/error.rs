// SPDX-License-Identifier: MPL-2.0

//! [`IoError`]: what a byte source can fail with.

use alloc::boxed::Box;

/// What a byte source can fail with. It maps one-to-one into the tools' `Error::Io`, with the node and absolute offset
/// attached by the VFS.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum IoError {
    /// The source is shorter than the structure says: a fact about the data (the tools' `Format` status), not a host
    /// failure.
    #[error("unexpected end of data: wanted {wanted} bytes at offset {offset} of {len}")]
    UnexpectedEof {
        /// Where the read started.
        offset: u64,
        /// How many bytes were wanted.
        wanted: u64,
        /// The source's length.
        len: u64,
    },
    /// The operation was cancelled while a source was producing bytes.
    #[error("cancelled")]
    Cancelled,
    /// A source refused a read or a charge beyond a limit (limits refuse, never truncate).
    #[error("limit `{what}` exceeded ({limit} bytes)")]
    LimitExceeded {
        /// The budget that refused.
        what: &'static str,
        /// Its limit.
        limit: u64,
    },
    /// A fallible allocation was refused.
    #[error("allocation of {wanted} bytes refused")]
    NoMem {
        /// The size that was refused.
        wanted: u64,
    },
    /// The host's read failed (the tools' `Io` status). `message` is the host adapter's text and must be public: no
    /// firmware byte, no host path, nothing of a unit.
    #[error("host read failed ({code}): {message}")]
    Backend {
        /// A host-defined code.
        code: i32,
        /// The description, of the public privacy class.
        message: Box<str>,
    },
    /// A key-gated producer needs a key the session does not hold.
    #[error("a `{cipher}` key is required")]
    KeyRequired {
        /// The stable cipher id.
        cipher: &'static str,
    },
    /// A progressive source's decoder failed on corrupt input: a fact about the data (the tools' `Format` status),
    /// not a host failure.
    #[error("`{codec}` decode failed at input offset {input_offset} after {produced} bytes of output")]
    Decode {
        /// The stable codec id (`"mszip"`, `"lzma-alone"`).
        codec: &'static str,
        /// Where in the compressed input.
        input_offset: u64,
        /// Output bytes produced before the failure.
        produced: u64,
    },
}
