// SPDX-License-Identifier: MPL-2.0

//! Raw DEFLATE held in a [`Source`]: inflated whole at open, to find where a stream ends ([`Inflater::read_from`]),
//! and replayed in steps as an entry's progressive stream ([`InflateFactory`]). Both read the input 64 KiB at a time.
//!
//! The format readers differ only in where a stream's output must end and how one that does not fails ([`End`]);
//! each keeps its own rule, its own stage ids and its own mapping of the decoder's errors.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::DriveCtx;
use ngfxe_fw_core::entry::{PRODUCE_MAX, Produced, Producer, ProducerFactory};
use ngfxe_fw_core::{CodecId, Error, IoError, OpCtx, Source, Stage};

use super::{INPUT_CHUNK, Inflater, RING};
use crate::{CodecError, CodecLimits};

/// How a stream read by [`Inflater::read_from`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceEnd {
    /// The stream ended; its last byte is just before this offset of the source.
    At(u64),
    /// The input stopped before the stream ended without the decoder's word on it (a source cut inside the stream is
    /// the decoder's truncation, [`SourceEnd::Failed`]).
    Short,
    /// The decoder refused the input read from `at`.
    Failed {
        /// Where the refused read started in the source.
        at: u64,
        /// Why.
        error: CodecError,
    },
}

impl Inflater {
    /// Inflates the stream that starts at `start` of `src`, delivering its output to `out`: up to 64 KiB of input a
    /// read, `ctx` checked before each (at `stage`, with the offset reached).
    ///
    /// # Errors
    /// Cancellation; I/O errors. A stream the decoder refuses is [`SourceEnd::Failed`], for the caller to map.
    pub fn read_from(
        &mut self,
        src: &Source,
        start: u64,
        ctx: &OpCtx<'_>,
        stage: Stage,
        out: &mut dyn FnMut(&[u8]),
    ) -> Result<SourceEnd, Error> {
        let total = src.len();
        let mut at = start;
        let mut buf = alloc::vec![0u8; INPUT_CHUNK];
        loop {
            ctx.checkpoint(stage, at, Some(total))?;
            let n = usize::try_from(total.saturating_sub(at).min(INPUT_CHUNK as u64)).unwrap_or(INPUT_CHUNK);
            let piece = buf.get_mut(..n).ok_or(Error::Internal)?;
            src.read_exact_at(at, piece)?;
            let more = at.saturating_add(n as u64) < total;
            let fed = match self.feed(piece, more, &mut |p| {
                out(p);
                Ok(())
            }) {
                Ok(fed) => fed,
                Err(error) => return Ok(SourceEnd::Failed { at, error }),
            };
            at = at.saturating_add(fed.consumed as u64);
            if fed.done {
                return Ok(SourceEnd::At(at));
            }
            if !more || fed.consumed == 0 {
                return Ok(SourceEnd::Short);
            }
        }
    }
}

/// Where a progressive stream's output must end, and how a stream that does not end there fails: with
/// [`IoError::Decode`] at the input offset reached and a count of output (`produced`), unless the decoder fails first
/// with its own error. Each rule says which count: the output before the failing step, or with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Exactly the stated length, the input's end left to the decoder: a step that would pass the length fails before
    /// its output is given (counting the output before it), a stream that ends short fails after giving it (counting
    /// it), and an input that ends before the stream is the decoder's error. Zip's members, gzip's chain.
    Exact,
    /// Exactly the stated length, the input's end the producer's: a step stops where the input ends. A step that would
    /// pass the length fails before its output is given, and a stream that ends short fails after giving it, each
    /// counting the output before the step; an input cut inside the stream is the decoder's error, an empty one the
    /// producer's, after its step. The installers' streams (Wise, Freeman).
    ExactToInput,
    /// The stated length cut from the stream and its first `skip` bytes dropped: the input is fed as if more followed,
    /// so an input that ends before the stream fails where it ends, before the step's output is given (counting the
    /// output before it), and a stream that ends short of the length fails after giving it (counting it). A BB5
    /// partition compressed in place.
    Cut {
        /// The output bytes dropped from the start.
        skip: u64,
    },
}

/// Builds the producer of raw DEFLATE held in a source: one stream, or several whose outputs concatenate (gzip's
/// members), inflated to a stated length under an [`End`] rule. A step reads until it holds 1 MiB of output, so it
/// gives that and what its last read decoded past it.
pub struct InflateFactory {
    data: Source,
    ranges: Vec<Range<u64>>,
    len: u64,
    end: End,
    stage: &'static str,
}

impl core::fmt::Debug for InflateFactory {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("InflateFactory")
            .field("streams", &self.ranges.len())
            .field("len", &self.len)
            .field("end", &self.end)
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

impl InflateFactory {
    /// The stream that fills `data`, `len` bytes of output under `end`; `stage` is its progress stage id
    /// (`"zip.inflate"`).
    #[must_use]
    pub fn new(data: Source, len: u64, end: End, stage: &'static str) -> InflateFactory {
        let ranges = alloc::vec![0..data.len()];
        InflateFactory {
            data,
            ranges,
            len,
            end,
            stage,
        }
    }

    /// The streams at `ranges` of `data`, in order, whose outputs concatenate to `len` bytes, held to it as
    /// [`End::Exact`] holds one stream.
    #[must_use]
    pub fn chain(data: Source, ranges: Vec<Range<u64>>, len: u64, stage: &'static str) -> InflateFactory {
        InflateFactory {
            data,
            ranges,
            len,
            end: End::Exact,
            stage,
        }
    }
}

impl ProducerFactory for InflateFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(InflateProducer {
            data: self.data.clone(),
            ranges: self.ranges.clone(),
            len: self.len,
            end: self.end,
            stage: self.stage,
            member: 0,
            read: self.ranges.first().map_or(0, |r| r.start),
            produced: 0,
            inflater: Inflater::new(&CodecLimits::default())?,
            input: Vec::new(),
            output: Vec::new(),
        }))
    }
}

/// The streams of an [`InflateFactory`], replayed.
struct InflateProducer {
    data: Source,
    ranges: Vec<Range<u64>>,
    len: u64,
    end: End,
    stage: &'static str,
    /// The stream being inflated.
    member: usize,
    /// The input offset reached in `data`.
    read: u64,
    /// The output counted so far (for [`End::Cut`], the dropped bytes included).
    produced: u64,
    inflater: Inflater,
    input: Vec<u8>,
    output: Vec<u8>,
}

impl InflateProducer {
    fn decode_error(&self) -> IoError {
        IoError::Decode {
            codec: CodecId::DEFLATE.0,
            input_offset: self.read,
            produced: self.produced,
        }
    }

    /// Whether the last stream has ended.
    fn finished(&self) -> bool {
        self.member >= self.ranges.len()
            || (self.member.saturating_add(1) == self.ranges.len() && self.inflater.is_done())
    }

    /// Inflates into `output` until it holds [`PRODUCE_MAX`] bytes or the streams end, from the input the rule lets
    /// it read.
    fn fill(&mut self) -> Result<(), IoError> {
        self.output.clear();
        while self.output.len() < PRODUCE_MAX {
            let Some(r) = self.ranges.get(self.member).cloned() else {
                break;
            };
            if self.inflater.is_done() {
                self.member = self.member.saturating_add(1);
                if let Some(next) = self.ranges.get(self.member) {
                    self.read = next.start;
                    self.inflater = Inflater::new(&CodecLimits::default())?;
                }
                continue;
            }
            let left = r.end.saturating_sub(self.read);
            if left == 0 {
                match self.end {
                    // fed empty and final: the decoder reports the input's end
                    End::Exact => {}
                    End::ExactToInput => break,
                    End::Cut { .. } => return Err(self.decode_error()),
                }
            }
            let n = usize::try_from(left.min(INPUT_CHUNK as u64)).unwrap_or(INPUT_CHUNK);
            self.input.clear();
            self.input.resize(n, 0);
            self.data.read_exact_at(self.read, &mut self.input)?;
            let more = matches!(self.end, End::Cut { .. }) || self.read.saturating_add(n as u64) < r.end;
            let sink = &mut self.output;
            let fed = self
                .inflater
                .feed(&self.input, more, &mut |p| {
                    sink.extend_from_slice(p);
                    Ok(())
                })
                .map_err(IoError::from)?;
            self.read = self.read.saturating_add(fed.consumed as u64);
            // never taken: a decoder fed input with more to come takes some, and one fed its last either ends or
            // fails; a stream that stopped advancing anyway fails here rather than spinning
            if fed.consumed == 0 && !fed.done {
                return Err(self.decode_error());
            }
        }
        Ok(())
    }
}

impl Producer for InflateProducer {
    fn stage(&self) -> &'static str {
        self.stage
    }

    fn final_len(&self) -> u64 {
        match self.end {
            End::Cut { skip } => self.len.saturating_sub(skip),
            End::Exact | End::ExactToInput => self.len,
        }
    }

    fn working_set(&self) -> u64 {
        (RING + INPUT_CHUNK + PRODUCE_MAX) as u64
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        self.fill()?;
        if let End::Cut { skip } = self.end {
            // the stated length is what counts: anything past it is not the stream's, and the bytes before `skip`
            // are dropped
            let left = usize::try_from(self.len.saturating_sub(self.produced)).unwrap_or(usize::MAX);
            let piece = self.output.get(..self.output.len().min(left)).unwrap_or_default();
            let drop = usize::try_from(skip.saturating_sub(self.produced))
                .unwrap_or(usize::MAX)
                .min(piece.len());
            let shown = piece.get(drop..).unwrap_or_default();
            if !shown.is_empty() {
                out(shown)?;
            }
            self.produced = self.produced.saturating_add(piece.len() as u64);
            cx.progress(self.stage, self.produced, self.len);
            return if self.produced >= self.len {
                Ok(Produced::Done)
            } else if self.finished() {
                Err(self.decode_error())
            } else {
                Ok(Produced::More)
            };
        }
        let n = self.output.len() as u64;
        let before = self.decode_error();
        if self.produced.saturating_add(n) > self.len {
            return Err(before);
        }
        if !self.output.is_empty() {
            out(&self.output)?;
        }
        self.produced = self.produced.saturating_add(n);
        cx.progress(self.stage, self.produced, self.len);
        let input_left = self.ranges.get(self.member).is_some_and(|r| self.read < r.end);
        match (self.end, self.finished()) {
            (End::ExactToInput, true) if self.produced != self.len => Err(before),
            (_, true) if self.produced != self.len => Err(self.decode_error()),
            (_, true) => Ok(Produced::Done),
            (End::ExactToInput, false) if !input_left => Err(before),
            _ => Ok(Produced::More),
        }
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.member = 0;
        self.read = self.ranges.first().map_or(0, |r| r.start);
        self.produced = 0;
        self.inflater = Inflater::new(&CodecLimits::default())?;
        Ok(())
    }
}
