// SPDX-License-Identifier: MPL-2.0

//! DPcompactor `.dpc` archives (`dp.dpc`).
//!
//! Layout \[C\] (435 archive files, 0 exceptions): 5 bytes of LZMA1 properties (`lc/lp/pb` + a `u32le` dictionary: 8
//! MiB on 424 files, 16/32/64 MiB on 11), a `u32le` record count, the directory (per member `u32le namelen`, the name:
//! printable ASCII, no NUL, `&` and spaces occur; `u32le 0`, `u32le size`, `u32le 0`), then one raw LZMA1 stream with
//! no end marker whose output is the members concatenated in directory order.
//!
//! Recognition is the directory itself: a properties byte ≤ 224, a plausible dictionary, a count ≥ 1 and records
//! that validate (length 1–260, printable, both reserved words zero). The properties are read from the header, never
//! assumed: the prior `.dpc` extractor refuses anything but `5D 00 00 80 00` and so rejects the 11 archives with larger
//! dictionaries (the defect `dpc-properties-refused` of the repository's `tests/golden/python-defects.md`). A
//! 7z-format `.dpc` (`37 7A BC AF 27 1C`, 148 archives) is `archive.7z`; the `.dpc` name is only a hint.
//!
//! Members are windows of one shared stream (the solid decode, [`ngfxe_fw_core::format::Container::shared_stream`]):
//! the stream is produced progressively, at most 1 MiB per step, and always to the directory's exact Σ size. The
//! decoder is never given an unknown size, which loses the tail in `lzma-rust2` and adds a spurious byte in Python's
//! `FORMAT_ALONE`. A stream that ends early is a decode error, never a short success. The dictionary is charged against
//! the working-set limit before anything is allocated, and a declared total above the expansion limit is refused at
//! open (`Error::Limit`; above the warning threshold, `LIM0004`).
//!
//! Integrity: `DpcDirectory` (count, reserved words, printable names) at open; there is no CRC, so the
//! InstallShield MD5 of the `.dpc` file itself is the integrity proof.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;
use ngfxe_bytes::{DriveCtx, IoError};
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps, PROPS_LEN};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{
    Entry, EntryOrigin, EntrySource, Name, NameEnc, PRODUCE_MAX, Produced, Producer, ProducerFactory, StreamSpec,
};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Limits, OpCtx, Privacy, Source, Span, Verdict,
};

/// `dp.dpc`.
pub const DPC: FormatId = FormatId::new("dp.dpc");

/// Properties, then the record count.
const HEADER_LEN: usize = PROPS_LEN + 4;
/// The longest member name accepted (60 measured; `MAX_PATH`).
const NAME_MAX: u32 = 260;
/// The fixed bytes of a record around its name.
const RECORD_FIXED: u64 = 16;
/// The largest directory read (116,800 bytes measured).
const DIRECTORY_MAX: u64 = 16 << 20;
/// The first read of a directory.
const DIRECTORY_FIRST: u64 = 256 << 10;
/// Compressed input read per refill.
const INPUT_CHUNK: usize = 256 << 10;
/// The smallest and largest dictionary accepted (4 KiB is LZMA's floor; 64 MiB is the largest measured).
const DICT_RANGE: Range<u32> = 4096..(1 << 30) + 1;

/// One member of the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The name.
    pub name: Name,
    /// Where it starts in the decoded stream.
    pub offset: u64,
    /// Its size.
    pub size: u64,
    /// Its record in the file.
    pub record: Range<u64>,
}

/// A parsed `.dpc` directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    /// The LZMA1 properties.
    pub props: LzmaProps,
    /// The members, in directory (and stream) order.
    pub members: Vec<Member>,
    /// Where the LZMA stream starts.
    pub stream_offset: u64,
    /// Σ member sizes: the stream's exact output size.
    pub total: u64,
}

/// Why a directory walk stopped.
#[derive(Debug)]
enum Walk {
    /// The bytes given end inside the directory.
    NeedMore,
    /// It does not validate.
    Bad(Error),
}

fn printable(b: &[u8]) -> bool {
    b.iter().all(|&c| (0x20..=0x7E).contains(&c))
}

/// Walks the directory in `b` (the file's first bytes; the file is `file_len` bytes).
fn walk(b: &[u8], file_len: u64, limits: &Limits) -> Result<Directory, Walk> {
    let props = LzmaProps::parse(b).map_err(|_| {
        if b.len() < PROPS_LEN {
            Walk::NeedMore
        } else {
            Walk::Bad(bad(DPC, 0, "LZMA properties"))
        }
    })?;
    if !DICT_RANGE.contains(&props.dict_size) {
        return Err(Walk::Bad(bad(DPC, 1, "LZMA dictionary size")));
    }
    let count = le_u32(b, PROPS_LEN).ok_or(Walk::NeedMore)?;
    if count == 0 {
        return Err(Walk::Bad(bad(DPC, PROPS_LEN as u64, "record count")));
    }
    if u64::from(count) > limits.max_entries {
        return Err(Walk::Bad(Error::Limit {
            what: "entries per container",
            limit: limits.max_entries,
            needed: u64::from(count),
        }));
    }
    if u64::from(count).saturating_mul(RECORD_FIXED + 1) > file_len {
        return Err(Walk::Bad(bad(
            DPC,
            PROPS_LEN as u64,
            "record count (more records than bytes)",
        )));
    }
    let mut members = Vec::new();
    members.try_reserve(count as usize).map_err(|_| {
        Walk::Bad(Error::NoMem {
            wanted: u64::from(count),
        })
    })?;
    let mut p = HEADER_LEN;
    let mut total = 0u64;
    for _ in 0..count {
        let nl = le_u32(b, p).ok_or(Walk::NeedMore)?;
        if nl == 0 || nl > NAME_MAX {
            return Err(Walk::Bad(bad(DPC, p as u64, "member name length")));
        }
        let nl = nl as usize;
        // the record: the name's length, the name, then three words (reserved, the member's size, reserved)
        let name_at = p.saturating_add(4);
        let end = name_at.saturating_add(nl).saturating_add(12);
        let rec = b.get(p..end).ok_or(Walk::NeedMore)?;
        let (name, words) = rec
            .get(4..)
            .unwrap_or_default()
            .split_at_checked(nl)
            .ok_or(Walk::NeedMore)?;
        if !printable(name) {
            return Err(Walk::Bad(bad(DPC, name_at as u64, "member name (not printable ASCII)")));
        }
        let (a, size, c) = (
            le_u32(words, 0).ok_or(Walk::NeedMore)?,
            le_u32(words, 4).ok_or(Walk::NeedMore)?,
            le_u32(words, 8).ok_or(Walk::NeedMore)?,
        );
        if a != 0 || c != 0 {
            return Err(Walk::Bad(bad(DPC, name_at.saturating_add(nl) as u64, "reserved words")));
        }
        members.push(Member {
            name: Name::decode(name, NameEnc::Cp1252),
            offset: total,
            size: u64::from(size),
            record: p as u64..end as u64,
        });
        total = total.saturating_add(u64::from(size));
        p = end;
    }
    let stream_offset = p as u64;
    if stream_offset > file_len {
        return Err(Walk::Bad(short(DPC, file_len, stream_offset.saturating_sub(file_len))));
    }
    Ok(Directory {
        props,
        members,
        stream_offset,
        total,
    })
}

/// Parses a directory from the first bytes of a `.dpc` of `file_len` bytes; `None` when `b` ends inside it.
///
/// # Errors
/// `Error::Format` (`dp.dpc`) when it does not validate; `Error::Limit` for more records than `limits` allow.
pub fn parse_directory(b: &[u8], file_len: u64, limits: &Limits) -> Result<Option<Directory>, Error> {
    match walk(b, file_len, limits) {
        Ok(d) => Ok(Some(d)),
        Err(Walk::NeedMore) => Ok(None),
        Err(Walk::Bad(e)) => Err(e),
    }
}

/// Reads and parses the directory of the `.dpc` in `src`, reading more of it as the walk needs.
///
/// # Errors
/// As [`parse_directory`]; a truncation error when the file ends inside the directory.
pub fn read_directory(src: &Source, limits: &Limits) -> Result<Directory, Error> {
    let mut want = DIRECTORY_FIRST;
    loop {
        let b = read_upto(src, 0, want)?;
        match walk(&b, src.len(), limits) {
            Ok(d) => return Ok(d),
            Err(Walk::Bad(e)) => return Err(e),
            Err(Walk::NeedMore) => {
                if (b.len() as u64) >= src.len() || want >= DIRECTORY_MAX {
                    return Err(short(DPC, b.len() as u64, 1));
                }
                want = want.saturating_mul(4).min(DIRECTORY_MAX);
            }
        }
    }
}

// ---- the stream ----------------------------------------------------------------------------------------------------

/// Builds the producer of the solid stream.
struct StreamFactory {
    src: Source,
    at: u64,
    props: LzmaProps,
    total: u64,
    limits: CodecLimits,
}

impl ProducerFactory for StreamFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(StreamProducer::new(
            self.src.clone(),
            self.at,
            self.props,
            self.total,
            self.limits,
        )?))
    }
}

/// Decodes the solid stream to exactly its total, at most [`PRODUCE_MAX`] bytes per step.
struct StreamProducer {
    src: Source,
    at: u64,
    props: LzmaProps,
    total: u64,
    limits: CodecLimits,
    decoder: LzmaDecoder,
    /// Compressed bytes read into `input` so far (relative to `at`).
    read: u64,
    input: Vec<u8>,
    /// Unconsumed bytes start here in `input`.
    pos: usize,
    produced: u64,
    output: Vec<u8>,
}

impl StreamProducer {
    fn new(src: Source, at: u64, props: LzmaProps, total: u64, limits: CodecLimits) -> Result<Self, IoError> {
        Ok(StreamProducer {
            decoder: LzmaDecoder::new(props, total, &limits)?,
            src,
            at,
            props,
            total,
            limits,
            read: 0,
            input: Vec::new(),
            pos: 0,
            produced: 0,
            output: Vec::new(),
        })
    }

    fn compressed_len(&self) -> u64 {
        self.src.len().saturating_sub(self.at)
    }

    /// Where the next compressed byte is read in the file: never past its end, as `read` is never past
    /// [`compressed_len`](Self::compressed_len).
    fn input_offset(&self) -> u64 {
        self.at.saturating_add(self.read)
    }

    /// Appends the next chunk of compressed input; `false` at the end of the stream's bytes.
    fn refill(&mut self) -> Result<bool, IoError> {
        let left = self.compressed_len().saturating_sub(self.read);
        if left == 0 {
            return Ok(false);
        }
        // drop what was consumed, keep the rest
        self.input.drain(..self.pos.min(self.input.len()));
        self.pos = 0;
        let n = (INPUT_CHUNK as u64).min(left) as usize;
        let start = self.input.len();
        self.input
            .try_reserve(n)
            .map_err(|_| IoError::NoMem { wanted: n as u64 })?;
        self.input.resize(start.saturating_add(n), 0);
        let from = self.input_offset();
        let dst = self.input.get_mut(start..).unwrap_or_default();
        self.src.read_exact_at(from, dst)?;
        self.read = self.read.saturating_add(n as u64);
        Ok(true)
    }
}

impl Producer for StreamProducer {
    fn stage(&self) -> &'static str {
        "dpc.stream"
    }

    fn final_len(&self) -> u64 {
        self.total
    }

    fn working_set(&self) -> u64 {
        self.props
            .working_set(self.total)
            .saturating_add((INPUT_CHUNK * 2 + PRODUCE_MAX) as u64)
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        let room =
            usize::try_from(self.total.saturating_sub(self.produced)).map_or(PRODUCE_MAX, |r| r.min(PRODUCE_MAX));
        self.output.clear();
        self.output
            .try_reserve(room)
            .map_err(|_| IoError::NoMem { wanted: room as u64 })?;
        self.output.resize(room, 0);
        let mut filled = 0usize;
        while filled < room && !self.decoder.is_done() {
            if self.pos >= self.input.len() {
                self.refill()?;
            }
            let last = self.read >= self.compressed_len();
            let src = self.input.get(self.pos..).unwrap_or_default();
            let dst = self.output.get_mut(filled..).unwrap_or_default();
            let step = self
                .decoder
                .decode(src, dst, last)
                .map_err(|e| e.into_io_error(self.input_offset(), self.produced.saturating_add(filled as u64)))?;
            self.pos = self.pos.saturating_add(step.consumed);
            filled = filled.saturating_add(step.produced);
            if step.consumed == 0 && step.produced == 0 && !step.done {
                // the decoder wants more than the unconsumed bytes: read more, or the stream is cut short
                if !self.refill()? {
                    return Err(IoError::Decode {
                        codec: "lzma-alone",
                        input_offset: self.input_offset(),
                        produced: self.produced.saturating_add(filled as u64),
                    });
                }
            }
        }
        self.output.truncate(filled);
        if !self.output.is_empty() {
            out(&self.output)?;
        }
        self.produced = self.produced.saturating_add(filled as u64);
        cx.progress("dpc.stream", self.produced, self.total);
        if self.decoder.is_done() || self.produced >= self.total {
            if self.produced != self.total {
                return Err(IoError::Decode {
                    codec: "lzma-alone",
                    input_offset: self.input_offset(),
                    produced: self.produced,
                });
            }
            Ok(Produced::Done)
        } else {
            Ok(Produced::More)
        }
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.decoder = LzmaDecoder::new(self.props, self.total, &self.limits)?;
        self.read = 0;
        self.input.clear();
        self.pos = 0;
        self.produced = 0;
        Ok(())
    }
}

// ---- the container and the format ----------------------------------------------------------------------------------

/// An opened `.dpc`: its members are windows of the one solid stream (shared stream 0).
pub struct DpcContainer {
    src: Source,
    dir: Directory,
    entries: Vec<Entry>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
    limits: CodecLimits,
}

impl core::fmt::Debug for DpcContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DpcContainer")
            .field("members", &self.dir.members.len())
            .field("total", &self.dir.total)
            .finish_non_exhaustive()
    }
}

impl DpcContainer {
    /// Opens the `.dpc` in `src`.
    ///
    /// # Errors
    /// As [`read_directory`]; `Error::Limit` when the declared total exceeds the expansion or output limits.
    pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<DpcContainer, Error> {
        let dir = read_directory(src, ctx.limits)?;
        let compressed = src.len().saturating_sub(dir.stream_offset).max(1);
        let mut diags = Vec::new();
        let ratio = dir.total.checked_div(compressed).unwrap_or(dir.total);
        if ratio > u64::from(ctx.limits.expansion_error) {
            return Err(Error::Limit {
                what: "expansion ratio of a solid stream",
                limit: u64::from(ctx.limits.expansion_error),
                needed: ratio,
            });
        }
        if ratio > u64::from(ctx.limits.expansion_warn) {
            diags.push(codes::LIM0004.diag(format!("{ratio}:1 ({} bytes from {compressed})", dir.total)));
        }
        let limits = CodecLimits::from_limits(ctx.limits);
        if dir.total > limits.output {
            return Err(Error::Limit {
                what: "decoded output of a .dpc stream",
                limit: limits.output,
                needed: dir.total,
            });
        }
        let entries = dir
            .members
            .iter()
            .map(|m| {
                let mut e = Entry::file(m.name.clone(), m.size);
                e.privacy = Privacy::Private;
                e
            })
            .collect();
        let mut check = Check::new(CheckKind::DpcDirectory, Verdict::Pass);
        check.span = Some(Span::here(0..dir.stream_offset));
        Ok(DpcContainer {
            src: src.clone(),
            dir,
            entries,
            checks: alloc::vec![check],
            diags,
            limits,
        })
    }

    /// The directory.
    #[must_use]
    pub fn directory(&self) -> &Directory {
        &self.dir
    }
}

impl Container for DpcContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let m = self.dir.members.get(i).ok_or(Error::NotFound)?;
        Ok((
            EntrySource::Shared {
                stream: 0,
                offset: m.offset,
                len: m.size,
            },
            EntryOrigin::Decoded {
                codec: CodecId::LZMA_ALONE,
                input: self.dir.stream_offset..self.src.len(),
            },
        ))
    }

    fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
        if stream != 0 {
            return Err(Error::NotFound);
        }
        Ok(EntrySource::Stream(StreamSpec {
            len: self.dir.total,
            codec: CodecId::LZMA_ALONE,
            factory: Box::new(StreamFactory {
                src: self.src.clone(),
                at: self.dir.stream_offset,
                props: self.dir.props,
                total: self.dir.total,
                limits: self.limits,
            }),
        }))
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }
}

/// The `dp.dpc` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct DpcFormat;

impl Format for DpcFormat {
    fn id(&self) -> FormatId {
        DPC
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        // the directory is the signature: every record inside the head must validate
        let limits = Limits::desktop();
        match walk(p.head, p.len, &limits) {
            Ok(d) => out.push(Candidate::new(DPC, 90, ProbeFit::Exact).because(
                "a DPcompactor directory that validates to its end",
                Some(0..d.stream_offset),
            )),
            Err(Walk::NeedMore) => {
                // the head ends inside the directory: accept when it holds at least one whole valid record
                let first_ok = le_u32(p.head, HEADER_LEN).is_some_and(|nl| {
                    (1..=NAME_MAX).contains(&nl) && p.head.len() >= (HEADER_LEN + 12).saturating_add(nl as usize)
                });
                if first_ok {
                    out.push(
                        Candidate::new(DPC, 80, ProbeFit::Exact)
                            .because("DPcompactor directory records validate as far as the probe reads", None),
                    );
                }
            }
            Err(Walk::Bad(_)) => {}
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(DpcContainer::open(src, ctx)?))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Walk, printable, walk};
    use ngfxe_fw_core::Limits;

    fn record(name: &[u8], size: u32, a: u32, c: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&(name.len() as u32).to_le_bytes());
        v.extend_from_slice(name);
        v.extend_from_slice(&a.to_le_bytes());
        v.extend_from_slice(&size.to_le_bytes());
        v.extend_from_slice(&c.to_le_bytes());
        v
    }

    fn head(records: &[Vec<u8>]) -> Vec<u8> {
        let mut v = alloc::vec![0x5D, 0, 0, 0x80, 0];
        v.extend_from_slice(&(records.len() as u32).to_le_bytes());
        for r in records {
            v.extend_from_slice(r);
        }
        v.extend_from_slice(&[0u8; 64]);
        v
    }

    #[test]
    fn the_directory_walks_and_validates() {
        let b = head(&[record(b"c&c_nodm.bin", 10, 0, 0), record(b"a b.ini", 5, 0, 0)]);
        let d = walk(&b, b.len() as u64, &Limits::desktop()).unwrap();
        assert_eq!(d.members.len(), 2);
        assert_eq!((d.members[1].offset, d.total), (10, 15));
        assert_eq!(d.props.dict_size, 8 << 20);
        // a reserved word, an unprintable name, a zero-length name
        let b = head(&[record(b"x", 1, 1, 0)]);
        assert!(matches!(walk(&b, 999, &Limits::desktop()), Err(Walk::Bad(_))));
        let b = head(&[record(b"x\x01", 1, 0, 0)]);
        assert!(matches!(walk(&b, 999, &Limits::desktop()), Err(Walk::Bad(_))));
        let b = head(&[record(b"", 1, 0, 0)]);
        assert!(matches!(walk(&b, 999, &Limits::desktop()), Err(Walk::Bad(_))));
        // cut inside the directory
        let b = head(&[record(b"abc", 1, 0, 0)]);
        assert!(matches!(walk(&b[..12], 999, &Limits::desktop()), Err(Walk::NeedMore)));
        assert!(printable(b"rm-3704.40c") && !printable(b"\x7f"));
    }
}
