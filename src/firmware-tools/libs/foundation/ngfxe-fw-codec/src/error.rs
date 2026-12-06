// SPDX-License-Identifier: MPL-2.0

//! [`CodecError`]: why a decode stopped. Every variant says how far it got, so a caller can salvage what was
//! produced and label it (limits refuse, never truncate silently).

use ngfxe_fw_core::{CodecId, Error, FormatErrorKind, FormatId, IoError};

/// Why a decode stopped.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// The input is not valid for the codec.
    #[error("{codec}: corrupt data at input offset {input_offset} after {produced} bytes of output")]
    Corrupt {
        /// The codec.
        codec: CodecId,
        /// Where in the input the decoder stopped.
        input_offset: u64,
        /// Output bytes produced before it.
        produced: u64,
    },
    /// The input ended before the stream did (or before the declared size was reached).
    #[error("{codec}: input ended after {produced} of {expected} bytes of output")]
    Truncated {
        /// The codec.
        codec: CodecId,
        /// Output bytes produced.
        produced: u64,
        /// Output bytes expected (`u64::MAX` when unknown).
        expected: u64,
    },
    /// The stream decodes to a different length than declared.
    #[error("{codec}: stream length {actual} differs from the declared {expected}")]
    LengthMismatch {
        /// The codec.
        codec: CodecId,
        /// The declared length.
        expected: u64,
        /// What the stream gave (at least this much when it is longer).
        actual: u64,
    },
    /// The output would exceed its limit.
    #[error("{codec}: output would exceed the limit of {limit} bytes")]
    OutputLimit {
        /// The codec.
        codec: CodecId,
        /// The limit.
        limit: u64,
    },
    /// The working set (a dictionary, a whole folder) exceeds its limit; checked before allocating.
    #[error("{codec}: working set of {needed} bytes exceeds the limit of {limit}")]
    WorkingSet {
        /// The codec.
        codec: CodecId,
        /// What the decode needs.
        needed: u64,
        /// The limit.
        limit: u64,
    },
    /// An MSZIP block without its `CK` signature.
    #[error("{codec}: block without the CK signature")]
    BadSignature {
        /// The codec.
        codec: CodecId,
    },
    /// Invalid parameters (a properties byte, a window size).
    #[error("{codec}: invalid parameters ({what})")]
    BadParams {
        /// The codec.
        codec: CodecId,
        /// What (public).
        what: &'static str,
    },
    /// A fallible allocation was refused.
    #[error("allocation of {wanted} bytes refused")]
    NoMem {
        /// The refused size.
        wanted: u64,
    },
    /// The codec is compiled out (`missing_feature`) or not implemented.
    #[error("{codec}: unsupported")]
    Unsupported {
        /// The codec.
        codec: CodecId,
        /// The feature that would enable it.
        missing_feature: Option<&'static str>,
    },
}

impl CodecError {
    /// The error as the format that was being decoded reports it (`Error::Format` for data faults, `Limit`,
    /// `NoMem` and `Unsupported` as they are).
    #[must_use]
    pub fn into_format_error(self, format: FormatId, offset: u64) -> Error {
        match self {
            CodecError::Corrupt { codec, .. }
            | CodecError::BadSignature { codec }
            | CodecError::BadParams { codec, .. }
            | CodecError::LengthMismatch { codec, .. } => Error::Format {
                node: None,
                format,
                offset,
                kind: FormatErrorKind::Decode { codec },
            },
            CodecError::Truncated { produced, expected, .. } => Error::Format {
                node: None,
                format,
                offset,
                kind: FormatErrorKind::Truncated {
                    needed: expected.saturating_sub(produced),
                },
            },
            CodecError::OutputLimit { limit, .. } => Error::Limit {
                what: "decoded output",
                limit,
                needed: limit.saturating_add(1),
            },
            CodecError::WorkingSet { needed, limit, .. } => Error::Limit {
                what: "decoder_working_set",
                limit,
                needed,
            },
            CodecError::NoMem { wanted } => Error::NoMem { wanted },
            CodecError::Unsupported { codec, missing_feature } => Error::Unsupported {
                format: Some(format),
                what: alloc::format!("{codec} decoding").into(),
                missing_feature,
            },
        }
    }

    /// The error as a progressive producer reports it to the byte-source layer ([`IoError::from`]), a decode failure
    /// placed in the producer's own terms: at input offset `at`, after `produced` bytes of its output.
    #[must_use]
    pub fn into_io_error(self, at: u64, produced: u64) -> IoError {
        match IoError::from(self) {
            IoError::Decode { codec, .. } => IoError::Decode {
                codec,
                input_offset: at,
                produced,
            },
            other => other,
        }
    }
}

impl From<CodecError> for IoError {
    /// How a progressive producer reports a decode failure to the byte-source layer.
    fn from(e: CodecError) -> Self {
        match e {
            CodecError::Corrupt {
                codec,
                input_offset,
                produced,
            } => IoError::Decode {
                codec: codec.0,
                input_offset,
                produced,
            },
            CodecError::BadSignature { codec }
            | CodecError::BadParams { codec, .. }
            | CodecError::Unsupported { codec, .. } => IoError::Decode {
                codec: codec.0,
                input_offset: 0,
                produced: 0,
            },
            CodecError::LengthMismatch { codec, actual, .. } => IoError::Decode {
                codec: codec.0,
                input_offset: 0,
                produced: actual,
            },
            CodecError::Truncated { produced, expected, .. } => IoError::UnexpectedEof {
                offset: produced,
                wanted: expected.saturating_sub(produced),
                len: produced,
            },
            CodecError::OutputLimit { limit, .. } => IoError::LimitExceeded {
                what: "decoded output",
                limit,
            },
            CodecError::WorkingSet { limit, .. } => IoError::LimitExceeded {
                what: "decoder_working_set",
                limit,
            },
            CodecError::NoMem { wanted } => IoError::NoMem { wanted },
        }
    }
}
