// SPDX-License-Identifier: MPL-2.0

//! RAR archives (`archive.rar`): the 1.5–4.x format ("RAR 4", the marker `Rar!` `1A 07 00`) and RAR 5 (`Rar!`
//! `1A 07 01 00`), read-only: the archives a phone's flash files circulate in.
//!
//! Listing walks the archive's header blocks (`headers4`, `headers5`): each file header a member, with its name
//! (folders by `/`), its size, its CRC-32, how it is stored. A directory is listed as one; a member a password
//! protects, one split across volumes, one stored by a coder this reader does not have (RAR 1.5 and 2.x's, RAR 7's) or
//! a link is listed and its reading refused in words (`RAR0001`–`RAR0003`); encrypted headers refuse the archive.
//!
//! Members: a stored member is a window of the archive. A compressed member is read as its run's shared stream
//! (a non-solid member and the solid members after it, decoded in order, each member's bytes a window of the run's
//! output), so a solid archive is decoded once, by `ngfxe-fw-codec`'s RAR coders (`ngfxe_fw_codec::rar`: RAR 2.9's LZ77
//! coder, its PPMd blocks and the RarVM's standard filters; RAR 5's coder and its filters). Every member decoded is
//! held to its header's CRC-32 (`RarCrc`): a member that decodes to other bytes is an error, never other bytes (a RAR 5
//! member that states a BLAKE2sp hash in place of a CRC-32, WinRAR's option, is read unchecked: no BLAKE2sp here).
//!
//! Where it comes from: the RAR 5 container is read as RARLAB's published technical note describes it, the RAR 4
//! container as libarchive's RAR reader reads it; the decoders are ports of libarchive's two RAR readers and of the
//! public-domain PPMd var.H (`ngfxe_fw_codec::rar`). RARLAB's UnRAR source is not read, not ported and not linked
//! (the licensing note; `LICENSING.md`). No encoder is here, and none is in the tests: they build store-mode archives
//! and literal-only streams by hand.

mod headers4;
mod headers5;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::{DriveCtx, IoError, Memory, Window};
use ngfxe_fw_codec::rar::{unpack5, unpack29};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{
    Entry, EntryOrigin, EntrySource, Name, PRODUCE_MAX, Produced, Producer, ProducerFactory, StreamSpec,
};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::read_upto;
use ngfxe_fw_core::{CodecId, Diagnostic, Error, FormatId, Gap, Limits, OpCtx, Outcome, Source};

/// `archive.rar`.
pub const RAR: FormatId = FormatId::new("archive.rar");

/// The codec id of a RAR member's decode.
pub const CODEC: CodecId = CodecId("rar");

/// The archive's format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// RAR 1.5–4.x.
    Rar4,
    /// RAR 5.
    Rar5,
}

/// How a member is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// No data: a directory.
    None,
    /// Stored as it is.
    Stored,
    /// RAR 2.9's coder (RAR 4's methods `0x31`–`0x35`, coder version 29 or 36); `solid`: it continues the previous
    /// member's stream.
    Rar29 {
        /// It continues the run.
        solid: bool,
    },
    /// RAR 5's coder; `solid`: it continues the previous member's stream; `window`: its dictionary.
    Rar5 {
        /// It continues the run.
        solid: bool,
        /// The dictionary, in bytes.
        window: usize,
    },
    /// A password's: listed, not read.
    Encrypted,
    /// Split across volumes: listed, not read (this reader reads one volume).
    Split,
    /// Not read, and why.
    Refused(&'static str),
}

impl Method {
    /// Whether the member is compressed (read through its run).
    #[must_use]
    pub fn compressed(self) -> bool {
        matches!(self, Method::Rar29 { .. } | Method::Rar5 { .. })
    }

    /// Whether it continues the previous member's stream.
    #[must_use]
    pub fn solid(self) -> bool {
        matches!(self, Method::Rar29 { solid: true } | Method::Rar5 { solid: true, .. })
    }

    /// Why it is not read, when it is not.
    #[must_use]
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Method::Encrypted => Some("a member a password protects"),
            Method::Split => Some("a member split across volumes (this reader reads one volume)"),
            Method::Refused(why) => Some(why),
            _ => None,
        }
    }
}

/// One member of the archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its name, its folders by `/`.
    pub name: String,
    /// A directory.
    pub dir: bool,
    /// Its size.
    pub size: u64,
    /// Its data's CRC-32, when the header gives one.
    pub crc: Option<u32>,
    /// How it is stored.
    pub method: Method,
    /// Its packed bytes' place in the archive.
    pub data: Range<u64>,
}

/// The archive's members, in archive order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The format.
    pub version: Version,
    /// The members.
    pub members: Vec<Member>,
}

/// Reads the listing of the RAR archive in `src` (module docs).
///
/// # Errors
/// [`Error::Format`] for a header that does not parse or whose CRC disagrees, or for encrypted headers; a limit.
pub fn read_listing(src: &Source, limits: &Limits) -> Result<Listing, Error> {
    let head = read_upto(src, 0, 8)?;
    if head.starts_with(&headers5::SIGNATURE) {
        Ok(Listing {
            version: Version::Rar5,
            members: headers5::members(src, limits)?,
        })
    } else if head.starts_with(&headers4::SIGNATURE) {
        Ok(Listing {
            version: Version::Rar4,
            members: headers4::members(src, limits)?,
        })
    } else {
        Err(ngfxe_fw_core::read::bad(RAR, 0, "signature"))
    }
}

/// A run: the members a shared stream decodes, in order (a non-solid member and the solid members after it).
#[derive(Clone, Debug)]
struct Run {
    /// The listing's indexes of its compressed members.
    members: Vec<usize>,
    /// Its output's length.
    len: u64,
}

/// The runs of a listing, and each compressed member's run and offset in it.
fn runs(listing: &Listing) -> (Vec<Run>, Vec<Option<(u32, u64)>>) {
    let mut runs: Vec<Run> = Vec::new();
    let mut at = alloc::vec![None; listing.members.len()];
    for (i, m) in listing.members.iter().enumerate() {
        if !m.method.compressed() {
            continue;
        }
        let continues = m.method.solid() && !runs.is_empty();
        if !continues {
            runs.push(Run {
                members: Vec::new(),
                len: 0,
            });
        }
        let Ok(index) = u32::try_from(runs.len().saturating_sub(1)) else {
            continue;
        };
        let Some(run) = runs.last_mut() else { continue };
        if let Some(slot) = at.get_mut(i) {
            *slot = Some((index, run.len));
        }
        run.members.push(i);
        run.len = run.len.saturating_add(m.size);
    }
    (runs, at)
}

/// The decoder of one run.
enum Decoder {
    Rar29(Box<unpack29::Decoder>),
    Rar5(Box<unpack5::Decoder>),
}

/// What a run's decode may take: a PPMd model's memory, a member's bytes, a member's expansion.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    ppmd_max: u64,
    member_max: u64,
    expansion: u64,
}

impl Bounds {
    fn of(l: &Limits) -> Bounds {
        Bounds {
            ppmd_max: l.decoder_working_set,
            member_max: l.node_bytes,
            expansion: u64::from(l.expansion_error),
        }
    }
}

/// Builds the producer of one run.
struct RunFactory {
    src: Source,
    members: Vec<Member>,
    len: u64,
    bounds: Bounds,
}

impl ProducerFactory for RunFactory {
    fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
        Ok(Box::new(RunProducer {
            src: self.src.clone(),
            members: self.members.clone(),
            len: self.len,
            bounds: self.bounds,
            next: 0,
            decoder: None,
            pending: Vec::new(),
            sent: 0,
            produced: 0,
        }))
    }
}

/// Decodes a run member by member, at most [`PRODUCE_MAX`] bytes of output per step.
struct RunProducer {
    src: Source,
    members: Vec<Member>,
    len: u64,
    bounds: Bounds,
    /// The next member to decode.
    next: usize,
    decoder: Option<Decoder>,
    /// The member decoded and not yet all sent.
    pending: Vec<u8>,
    sent: usize,
    produced: u64,
}

impl RunProducer {
    /// The error of member `m`'s decode.
    fn error(&self, m: &Member) -> IoError {
        IoError::Decode {
            codec: CODEC.0,
            input_offset: m.data.start,
            produced: self.produced,
        }
    }

    /// Decodes the next member into `pending`, held to its CRC-32.
    fn decode_next(&mut self) -> Result<(), IoError> {
        let m = self.members.get(self.next).cloned().ok_or(IoError::Decode {
            codec: CODEC.0,
            input_offset: 0,
            produced: self.produced,
        })?;
        self.next = self.next.saturating_add(1);
        let packed_len = m.data.end.saturating_sub(m.data.start);
        if m.size > self.bounds.member_max {
            return Err(IoError::LimitExceeded {
                what: "a RAR member's size",
                limit: self.bounds.member_max,
            });
        }
        if m.size > packed_len.saturating_add(1).saturating_mul(self.bounds.expansion) {
            return Err(IoError::LimitExceeded {
                what: "a RAR member's expansion ratio",
                limit: self.bounds.expansion,
            });
        }
        let packed = read_upto(&self.src, m.data.start, packed_len).map_err(|e| match e {
            Error::Io(io) => io,
            _ => self.error(&m),
        })?;
        if (packed.len() as u64) != packed_len {
            return Err(self.error(&m));
        }
        let size = usize::try_from(m.size).map_err(|_| IoError::LimitExceeded {
            what: "a RAR member's size",
            limit: usize::MAX as u64,
        })?;
        // the method's decoder: the one kept from the run's last member when it is the same kind, else a new one
        match m.method {
            Method::Rar29 { .. } if !matches!(self.decoder, Some(Decoder::Rar29(_))) => {
                self.decoder = Some(Decoder::Rar29(Box::new(unpack29::Decoder::new(self.bounds.ppmd_max))));
            }
            Method::Rar5 { .. } if !matches!(self.decoder, Some(Decoder::Rar5(_))) => {
                self.decoder = Some(Decoder::Rar5(Box::new(unpack5::Decoder::new())));
            }
            _ => {}
        }
        let out = match (&mut self.decoder, m.method) {
            (Some(Decoder::Rar29(d)), Method::Rar29 { solid }) => d.member(&packed, m.size, solid),
            (Some(Decoder::Rar5(d)), Method::Rar5 { solid, window }) => d.member(&packed, size, solid, window),
            _ => return Err(self.error(&m)),
        };
        let out = out.map_err(|_| self.error(&m))?;
        if m.crc.is_some_and(|c| crc32fast::hash(&out) != c) {
            return Err(self.error(&m));
        }
        self.pending = out;
        self.sent = 0;
        Ok(())
    }
}

impl Producer for RunProducer {
    fn stage(&self) -> &'static str {
        "rar.decode"
    }

    fn final_len(&self) -> u64 {
        self.len
    }

    fn working_set(&self) -> u64 {
        let largest = self
            .members
            .iter()
            .map(|m| m.size.saturating_add(m.data.end.saturating_sub(m.data.start)))
            .max()
            .unwrap_or(0);
        let window = self
            .members
            .iter()
            .map(|m| match m.method {
                Method::Rar5 { window, .. } => window as u64,
                _ => 4 << 20,
            })
            .max()
            .unwrap_or(0);
        largest.saturating_add(window).saturating_add(PRODUCE_MAX as u64)
    }

    fn produce(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
        cx: &dyn DriveCtx,
    ) -> Result<Produced, IoError> {
        if cx.cancelled() {
            return Err(IoError::Cancelled);
        }
        while self.sent >= self.pending.len() && self.next < self.members.len() {
            self.decode_next()?;
        }
        let n = self.pending.len().saturating_sub(self.sent).min(PRODUCE_MAX);
        if let Some(piece) = self.pending.get(self.sent..self.sent.saturating_add(n))
            && !piece.is_empty()
        {
            out(piece)?;
        }
        self.sent = self.sent.saturating_add(n);
        self.produced = self.produced.saturating_add(n as u64);
        cx.progress("rar.decode", self.produced, self.len);
        if self.sent >= self.pending.len() && self.next >= self.members.len() {
            if self.produced != self.len {
                return Err(IoError::Decode {
                    codec: CODEC.0,
                    input_offset: 0,
                    produced: self.produced,
                });
            }
            return Ok(Produced::Done);
        }
        Ok(Produced::More)
    }

    fn restart(&mut self) -> Result<(), IoError> {
        self.next = 0;
        self.decoder = None;
        self.pending = Vec::new();
        self.sent = 0;
        self.produced = 0;
        Ok(())
    }
}

/// An opened RAR archive.
pub struct RarContainer {
    src: Source,
    listing: Listing,
    runs: Vec<Run>,
    at: Vec<Option<(u32, u64)>>,
    entries: Vec<Entry>,
    diags: Vec<Diagnostic>,
    bounds: Bounds,
}

impl core::fmt::Debug for RarContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RarContainer")
            .field("version", &self.listing.version)
            .field("members", &self.listing.members.len())
            .field("runs", &self.runs.len())
            .finish_non_exhaustive()
    }
}

impl RarContainer {
    /// Opens the archive in `src`.
    ///
    /// # Errors
    /// As [`read_listing`].
    pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<RarContainer, Error> {
        let listing = read_listing(src, ctx.limits)?;
        let mut diags = Vec::new();
        let mut entries = Vec::with_capacity(listing.members.len());
        for m in &listing.members {
            let name = Name::utf8(&m.name);
            if m.dir {
                entries.push(Entry::dir(name));
                continue;
            }
            match m.method {
                Method::Encrypted => diags.push(codes::RAR0001.diag(m.name.clone())),
                Method::Refused(why) => diags.push(codes::RAR0002.diag(format!("{}: {why}", m.name))),
                Method::Split => diags.push(codes::RAR0003.diag(m.name.clone())),
                _ => {}
            }
            entries.push(Entry::file(name, m.size));
        }
        let (runs, at) = runs(&listing);
        Ok(RarContainer {
            src: src.clone(),
            listing,
            runs,
            at,
            entries,
            diags,
            bounds: Bounds::of(ctx.limits),
        })
    }

    /// The listing.
    #[must_use]
    pub fn listing(&self) -> &Listing {
        &self.listing
    }
}

impl Container for RarContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let m = self.listing.members.get(i).ok_or(Error::NotFound)?;
        if m.dir {
            return Err(Error::NotFound);
        }
        if let Some(why) = m.method.refusal() {
            return Err(Error::unsupported(Some(RAR), why));
        }
        match m.method {
            Method::Stored => {
                if m.size != m.data.end.saturating_sub(m.data.start) {
                    return Err(ngfxe_fw_core::read::bad(RAR, m.data.start, "stored member sizes"));
                }
                if m.size == 0 {
                    return Ok((
                        EntrySource::Bytes(Arc::new(Memory::new(Vec::new()))),
                        EntryOrigin::Window { offset: m.data.start },
                    ));
                }
                let data: Source = Arc::new(Window::new(self.src.clone(), m.data.start, m.size)?);
                Ok((EntrySource::Bytes(data), EntryOrigin::Window { offset: m.data.start }))
            }
            _ => {
                let (stream, offset) = self.at.get(i).copied().flatten().ok_or(Error::Internal)?;
                Ok((
                    EntrySource::Shared {
                        stream,
                        offset,
                        len: m.size,
                    },
                    EntryOrigin::Decoded {
                        codec: CODEC,
                        input: m.data.clone(),
                    },
                ))
            }
        }
    }

    fn shared_stream(&self, stream: u32, _ctx: &OpCtx<'_>) -> Result<EntrySource, Error> {
        let run = self.runs.get(stream as usize).ok_or(Error::NotFound)?;
        let members: Vec<Member> = run
            .members
            .iter()
            .filter_map(|&i| self.listing.members.get(i).cloned())
            .collect();
        Ok(EntrySource::Stream(StreamSpec {
            len: run.len,
            codec: CODEC,
            factory: Box::new(RunFactory {
                src: self.src.clone(),
                members,
                len: run.len,
                bounds: self.bounds,
            }),
        }))
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn outcome(&self) -> Outcome {
        let gaps: Vec<Gap> = self
            .listing
            .members
            .iter()
            .filter_map(|m| m.method.refusal().map(|why| (m, why)))
            .map(|(m, why)| Gap {
                what: format!("RAR member {}: {why}", m.name).into(),
            })
            .collect();
        if gaps.is_empty() {
            Outcome::Supported
        } else {
            Outcome::Partial { missing: gaps }
        }
    }
}

/// The `archive.rar` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct RarFormat;

impl Format for RarFormat {
    fn id(&self) -> FormatId {
        RAR
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(&headers5::SIGNATURE) {
            out.push(Candidate::new(RAR, 90, ProbeFit::Exact).because("the RAR 5 signature at 0", Some(0..8)));
        } else if p.head.starts_with(&headers4::SIGNATURE) {
            out.push(Candidate::new(RAR, 90, ProbeFit::Exact).because("the RAR 4 marker block at 0", Some(0..7)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(RarContainer::open(src, ctx)?))
    }
}
