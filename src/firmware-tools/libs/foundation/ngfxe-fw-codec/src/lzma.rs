// SPDX-License-Identifier: MPL-2.0

//! LZMA-alone for `.dpc` streams.
//!
//! A DPcompactor `.dpc` holds 5 bytes of LZMA1 properties (`lc/lp/pb` + a `u32le` dictionary size), a directory, and
//! one raw LZMA1 stream with no end marker whose output is the members concatenated. The decoder must be given
//! the exact output size (the directory's Σ size): with an unknown size `lzma-rust2` errors at the end and drops
//! the last partially filled buffer (165,120 to 772,487 bytes on 24 probes). So nothing in this module accepts an
//! unknown size. The dictionary (8/16/32/64 MiB in the archive) is charged against the working-set limit before
//! anything is allocated. Decoder only, through `lzma-rust2`.

use lzma_rust2::{Action, Status};
use ngfxe_fw_core::CodecId;

use crate::{CodecError, CodecLimits};

/// Bytes of LZMA1 properties in front of a `.dpc` directory.
pub const PROPS_LEN: usize = 5;

const CODEC: CodecId = CodecId::LZMA_ALONE;

/// The largest properties byte (`lc ≤ 8`, `lp ≤ 4`, `pb ≤ 4`).
const PROPS_MAX: u8 = (4 * 5 + 4) * 9 + 8;

/// LZMA1 properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LzmaProps {
    /// The `lc/lp/pb` byte (`0x5D` = lc 3, lp 0, pb 2 on every measured `.dpc`).
    pub props: u8,
    /// The dictionary size.
    pub dict_size: u32,
}

impl LzmaProps {
    /// Reads the 5-byte properties at the start of `bytes`.
    ///
    /// # Errors
    /// [`CodecError::Truncated`] when fewer than 5 bytes; [`CodecError::BadParams`] for a properties byte above 224.
    pub fn parse(bytes: &[u8]) -> Result<Self, CodecError> {
        let Some(&[props, a, b, c, d]) = bytes.get(..PROPS_LEN) else {
            return Err(CodecError::Truncated {
                codec: CODEC,
                produced: 0,
                expected: u64::MAX,
            });
        };
        if props > PROPS_MAX {
            return Err(CodecError::BadParams {
                codec: CODEC,
                what: "properties byte above 224",
            });
        }
        Ok(LzmaProps {
            props,
            dict_size: u32::from_le_bytes([a, b, c, d]),
        })
    }

    /// `(lc, lp, pb)`.
    #[must_use]
    pub const fn lc_lp_pb(self) -> (u32, u32, u32) {
        let pb = self.props / 45;
        let rest = self.props % 45;
        let lp = rest / 9;
        let lc = rest % 9;
        (lc as u32, lp as u32, pb as u32)
    }

    /// The working set a decode of `exact_size` bytes needs: the dictionary (never larger than the output, and at
    /// least 4 KiB) plus the probability model, in bytes.
    #[must_use]
    pub fn working_set(self, exact_size: u64) -> u64 {
        let dict = u64::from(self.dict_size).min(exact_size).max(4096);
        let dict = dict.next_multiple_of(16);
        let (lc, lp, _) = self.lc_lp_pb();
        let probs = (2u64 * 0x300) << lc.saturating_add(lp).min(12);
        dict.saturating_add(probs).saturating_add(10 * 1024)
    }

    fn check(self, exact_size: u64, limits: &CodecLimits) -> Result<(), CodecError> {
        if exact_size > limits.output {
            return Err(CodecError::OutputLimit {
                codec: CODEC,
                limit: limits.output,
            });
        }
        let needed = self.working_set(exact_size);
        if needed > limits.working_set {
            return Err(CodecError::WorkingSet {
                codec: CODEC,
                needed,
                limit: limits.working_set,
            });
        }
        Ok(())
    }
}

/// What one [`LzmaDecoder::decode`] call did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Input bytes consumed.
    pub consumed: usize,
    /// Output bytes written.
    pub produced: usize,
    /// Whether all `exact_size` bytes have been produced.
    pub done: bool,
}

/// A streaming decoder of exactly `exact_size` bytes, for progressive producers.
pub struct LzmaDecoder {
    stream: alloc::boxed::Box<lzma_rust2::LzmaStream>,
    expected: u64,
    produced: u64,
    consumed: u64,
    done: bool,
}

impl core::fmt::Debug for LzmaDecoder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LzmaDecoder")
            .field("expected", &self.expected)
            .field("produced", &self.produced)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl LzmaDecoder {
    /// A decoder of exactly `exact_size` bytes; the dictionary is checked against `limits.working_set` first.
    ///
    /// # Errors
    /// [`CodecError::OutputLimit`], [`CodecError::WorkingSet`], [`CodecError::BadParams`].
    pub fn new(props: LzmaProps, exact_size: u64, limits: &CodecLimits) -> Result<Self, CodecError> {
        props.check(exact_size, limits)?;
        let stream = lzma_rust2::LzmaStream::new_with_props(exact_size, props.props, props.dict_size, None)
            .map(alloc::boxed::Box::new)
            .map_err(|_| CodecError::BadParams {
                codec: CODEC,
                what: "properties or dictionary size",
            })?;
        Ok(LzmaDecoder {
            stream,
            expected: exact_size,
            produced: 0,
            consumed: 0,
            done: exact_size == 0,
        })
    }

    /// Decodes from `input` into `out`; `last` says that no input follows this slice.
    ///
    /// The input is fed in "run" mode, where running out of input is never an error, so every error of that call
    /// is a data error. Only when the last input is used up and the decoder can make no more progress is it told
    /// that the input has ended; an error then, or still no progress, is a stream cut short. This classifies
    /// errors without depending on `lzma-rust2`'s error type, which differs between its `std` and `no_std` builds.
    ///
    /// # Errors
    /// [`CodecError::Corrupt`] on invalid data; [`CodecError::Truncated`] when the input ends (with `last` set)
    /// before `exact_size` bytes; [`CodecError::LengthMismatch`] when the stream ends early by itself.
    pub fn decode(&mut self, input: &[u8], out: &mut [u8], last: bool) -> Result<Step, CodecError> {
        if self.done {
            return Ok(Step {
                consumed: 0,
                produced: 0,
                done: true,
            });
        }
        // never ask for more than the declared size: the stream has no end marker
        let room = usize::try_from(self.expected.saturating_sub(self.produced)).map_or(out.len(), |r| r.min(out.len()));
        let dst = out.get_mut(..room).unwrap_or_default();
        let r = self
            .stream
            .process(input, dst, Action::Run)
            .map_err(|_| CodecError::Corrupt {
                codec: CODEC,
                input_offset: self.stream.total_in(),
                produced: self.produced,
            })?;
        let (mut consumed, mut produced, mut status) = (r.bytes_consumed, r.bytes_produced, r.status);
        let used_up = consumed >= input.len();
        if last && used_up && produced == 0 && !dst.is_empty() && status != Status::StreamEnd {
            // nothing more comes from what the decoder holds: tell it the input has ended
            let fin = self
                .stream
                .process(&[], dst, Action::Finish)
                .map_err(|_| self.truncated())?;
            if fin.bytes_produced == 0 && fin.status != Status::StreamEnd {
                return Err(self.truncated());
            }
            consumed = consumed.saturating_add(fin.bytes_consumed);
            produced = fin.bytes_produced;
            status = fin.status;
        }
        self.produced = self.produced.saturating_add(produced as u64);
        self.consumed = self.consumed.saturating_add(consumed as u64);
        self.done = self.produced >= self.expected || status == Status::StreamEnd;
        if self.done && self.produced != self.expected {
            return Err(CodecError::LengthMismatch {
                codec: CODEC,
                expected: self.expected,
                actual: self.produced,
            });
        }
        Ok(Step {
            consumed,
            produced,
            done: self.done,
        })
    }

    fn truncated(&self) -> CodecError {
        CodecError::Truncated {
            codec: CODEC,
            produced: self.produced,
            expected: self.expected,
        }
    }

    /// Output bytes so far.
    #[must_use]
    pub fn produced(&self) -> u64 {
        self.produced
    }

    /// Input bytes consumed so far (a producer's position in the compressed stream).
    #[must_use]
    pub fn consumed(&self) -> u64 {
        self.consumed
    }

    /// Whether all `exact_size` bytes have been produced.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::LzmaProps;

    #[test]
    fn props_parse_and_working_set() {
        let p = LzmaProps::parse(&[0x5D, 0, 0, 0x80, 0]).unwrap();
        assert_eq!(p.dict_size, 8 << 20);
        assert_eq!(p.lc_lp_pb(), (3, 0, 2));
        // an 8 MiB dictionary for a 1 KiB output costs the minimum dictionary only
        assert!(p.working_set(1024) < 64 * 1024);
        assert!(p.working_set(u64::MAX) > 8 << 20);
        assert!(LzmaProps::parse(&[225, 0, 0, 0, 0]).is_err());
        assert!(LzmaProps::parse(&[0x5D, 0]).is_err());
    }
}
