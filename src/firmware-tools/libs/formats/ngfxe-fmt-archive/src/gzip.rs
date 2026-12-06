// SPDX-License-Identifier: MPL-2.0

//! gzip files (`archive.gzip`, RFC 1952): one or more members back to back whose outputs concatenate into one file (the
//! Freeman installers of the DCT-3 corpus carry exactly such a chain). A member's framing, its header and its trailer,
//! is `ngfxe_fw_codec::gzip`'s.
//!
//! Opening walks every member once (the DEFLATE stream's end is where its trailer starts, and nothing else says
//! where it is): each member's header, its compressed range, its trailer, and the `GzipCrc` verdict (CRC-32 and ISIZE
//! of the inflated member against the trailer), without keeping the output. Zero padding after the last member (a
//! tar-style pad, a pre-allocated download) is measured ([`Walk::padding`]) and tolerated; anything else after a
//! member is an error at its offset, never a scan for the next magic. A member cut short by the end of the file
//! makes the container `Partial` (a truncated download, `IO0001`, `ChainToEof` failed) and its bytes unreadable past
//! the cut.
//!
//! The entry is the members' concatenated output, a progressive stream of known length: its name is the first
//! member's `FNAME` when it has one (Latin-1, RFC 1952), else `payload`. Reserved flag bits are refused.
//!
//! Measured on the DCT-3 corpus: six gzip files, in a service software's zip, every member's CRC good \[C\]. A Freeman
//! installer's gzip members are not this container's: they are files of their own, which its file table names
//! (`ngfxe-fmt-installer`'s `freeman`), and a reader that merges them into one loses the table.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_codec::deflate::{InflateFactory, Inflater, SourceEnd};
use ngfxe_fw_codec::gzip::{
    HEADER_LEN, HeaderError, MAGIC, MemberHeader, STRING_MAX, TRAILER_LEN, member_header, trailer_ok,
};
use ngfxe_fw_codec::{CodecError, CodecLimits};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, NameEnc, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto, short};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Source, Span, Stage, Verdict,
};

/// `archive.gzip`.
pub const GZIP: FormatId = FormatId::new("archive.gzip");

/// The most members walked.
const MEMBERS_MAX: usize = 1 << 20;
/// The bytes per read of the zero padding's check.
const INPUT_CHUNK: usize = 64 << 10;

/// One member as the walk found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Where the member starts in the file.
    pub at: u64,
    /// Its header.
    pub header: MemberHeader,
    /// The DEFLATE stream's range in the file.
    pub deflate: Range<u64>,
    /// The trailer's CRC-32 (`None` when the member is cut short).
    pub crc32: Option<u32>,
    /// The trailer's ISIZE (`None` when cut short).
    pub isize: Option<u32>,
    /// Where the member's output starts in the concatenation.
    pub out_offset: u64,
    /// Its output length (what the walk inflated).
    pub out_len: u64,
    /// `GzipCrc`: CRC-32 and ISIZE against the trailer (`Fail` for a member cut short).
    pub verdict: Verdict,
}

/// What a walk found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Walk {
    /// The members, in file order.
    pub members: Vec<Member>,
    /// Zero bytes after the last member.
    pub padding: u64,
    /// Whether the last member is cut short by the end of the file.
    pub truncated: bool,
}

impl Walk {
    /// The concatenated output's length (what the members inflated to).
    #[must_use]
    pub fn out_len(&self) -> u64 {
        self.members
            .last()
            .map_or(0, |m| m.out_offset.saturating_add(m.out_len))
    }
}

/// Inflates the stream of `src` from `start`, feeding `out`; returns where the stream ended (`None` when the file ends
/// first) and the output length.
fn inflate_range(
    src: &Source,
    start: u64,
    limits: &CodecLimits,
    out: &mut dyn FnMut(&[u8]),
    ctx: &OpCtx<'_>,
) -> Result<(Option<u64>, u64), Error> {
    let mut inf = Inflater::new(limits).map_err(|e| e.into_format_error(GZIP, start))?;
    let end = match inf.read_from(src, start, ctx, Stage("gzip.walk"), out)? {
        SourceEnd::At(end) => Some(end),
        // the file ends inside the stream: a member cut short, not a corrupt one
        SourceEnd::Short
        | SourceEnd::Failed {
            error: CodecError::Truncated { .. },
            ..
        } => None,
        SourceEnd::Failed { at, error } => return Err(error.into_format_error(GZIP, at)),
    };
    Ok((end, inf.produced()))
}

/// Walks the members of the gzip file in `src`, inflating each once to find where it ends and to check it.
///
/// # Errors
/// `Error::Format` (`archive.gzip`) for a bad first header, bytes after a member that are neither a member nor zero
/// padding, or a corrupt DEFLATE stream; `Error::Limit` for more members than a million.
pub fn walk(src: &Source, ctx: &OpCtx<'_>) -> Result<Walk, Error> {
    let limits = CodecLimits::from_limits(ctx.limits);
    let total = src.len();
    let mut members: Vec<Member> = Vec::new();
    let mut at = 0u64;
    let mut out_offset = 0u64;
    loop {
        if at >= total {
            return Ok(Walk {
                members,
                padding: 0,
                truncated: false,
            });
        }
        let head = read_upto(src, at, (HEADER_LEN + 2 * STRING_MAX + 2048) as u64)?;
        if head.first() != Some(&0x1F) && !members.is_empty() {
            // zero padding to the end, or an error at its offset
            return match head.iter().position(|&c| c != 0) {
                None if zero_to_end(src, at)? => Ok(Walk {
                    members,
                    padding: total.saturating_sub(at),
                    truncated: false,
                }),
                _ => Err(bad(
                    GZIP,
                    at,
                    "bytes after a member that are neither a member nor zero padding",
                )),
            };
        }
        let header = member_header(&head).map_err(|e| match e {
            HeaderError::Short => short(GZIP, at, HEADER_LEN as u64),
            HeaderError::Magic => bad(GZIP, at, "member magic"),
            HeaderError::Reserved => bad(GZIP, at.saturating_add(3), "reserved flag bits"),
            HeaderError::HeaderCrc => bad(GZIP, at, "FHCRC"),
        })?;
        if members.len() >= MEMBERS_MAX {
            return Err(Error::Limit {
                what: "gzip members",
                limit: MEMBERS_MAX as u64,
                needed: (MEMBERS_MAX + 1) as u64,
            });
        }
        let start = at.saturating_add(header.len as u64);
        let mut crc = crc32fast::Hasher::new();
        let (end, produced) = inflate_range(src, start, &limits, &mut |p| crc.update(p), ctx)?;
        let computed = crc.finalize();
        let Some(end) = end.filter(|e| e.saturating_add(TRAILER_LEN) <= total) else {
            members.push(Member {
                at,
                header,
                deflate: start..end.unwrap_or(total),
                crc32: None,
                isize: None,
                out_offset,
                out_len: produced,
                verdict: Verdict::Fail,
            });
            return Ok(Walk {
                members,
                padding: 0,
                truncated: true,
            });
        };
        let t = read_upto(src, end, TRAILER_LEN)?;
        let (want_crc, want_len) = (le_u32(&t, 0).unwrap_or(0), le_u32(&t, 4).unwrap_or(0));
        let ok = trailer_ok(want_crc, want_len, computed, produced);
        members.push(Member {
            at,
            header,
            deflate: start..end,
            crc32: Some(want_crc),
            isize: Some(want_len),
            out_offset,
            out_len: produced,
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
        });
        out_offset = out_offset.saturating_add(produced);
        at = end.saturating_add(TRAILER_LEN);
    }
}

/// Whether every byte of `src` from `at` is zero.
fn zero_to_end(src: &Source, mut at: u64) -> Result<bool, Error> {
    let mut buf = alloc::vec![0u8; INPUT_CHUNK];
    while at < src.len() {
        let n = usize::try_from(src.len().saturating_sub(at).min(INPUT_CHUNK as u64)).unwrap_or(INPUT_CHUNK);
        let piece = buf.get_mut(..n).ok_or(Error::Internal)?;
        src.read_exact_at(at, piece)?;
        if piece.iter().any(|&c| c != 0) {
            return Ok(false);
        }
        at = at.saturating_add(n as u64);
    }
    Ok(true)
}

// ---- the container and the format ---------------------------------------------------------------------------------

/// An opened gzip file: one entry, the members' concatenated output.
pub struct GzipContainer {
    src: Source,
    walk: Walk,
    entries: Vec<Entry>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for GzipContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("GzipContainer")
            .field("members", &self.walk.members.len())
            .field("truncated", &self.walk.truncated)
            .finish_non_exhaustive()
    }
}

impl GzipContainer {
    /// Opens the gzip file in `src` (walking every member).
    ///
    /// # Errors
    /// As [`walk`].
    pub fn open(src: &Source, ctx: &OpCtx<'_>) -> Result<GzipContainer, Error> {
        let walk = walk(src, ctx)?;
        let first = walk.members.first().ok_or_else(|| bad(GZIP, 0, "no member"))?;
        let name = match &first.header.name {
            Some(n) if !n.is_empty() => Name::decode(n, NameEnc::Cp1252),
            _ => Name::synthetic("payload"),
        };
        let mut entry = Entry::file(name, walk.out_len());
        let mut checks = Vec::with_capacity(walk.members.len());
        let mut diags = Vec::new();
        for m in &walk.members {
            let mut c = Check::new(CheckKind::GzipCrc, m.verdict);
            c.span = Some(Span::here(
                m.at..m.deflate.end.saturating_add(TRAILER_LEN).min(src.len()),
            ));
            checks.push(c.clone());
            entry.checks.push(c);
        }
        if walk.truncated {
            diags.push(codes::IO0001.diag(format!(
                "the last member (at {:#x}) is cut short by the end of the file",
                walk.members.last().map_or(0, |m| m.at)
            )));
            checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
        }
        Ok(GzipContainer {
            src: src.clone(),
            walk,
            entries: alloc::vec![entry],
            checks,
            diags,
        })
    }

    /// What the walk found.
    #[must_use]
    pub fn walk(&self) -> &Walk {
        &self.walk
    }
}

impl Container for GzipContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        let ranges: Vec<Range<u64>> = self.walk.members.iter().map(|m| m.deflate.clone()).collect();
        let input = match (ranges.first(), ranges.last()) {
            (Some(a), Some(b)) => a.start..b.end,
            _ => 0..0,
        };
        let len = self.walk.out_len();
        Ok((
            EntrySource::Stream(StreamSpec {
                len,
                codec: CodecId::DEFLATE,
                factory: Box::new(InflateFactory::chain(self.src.clone(), ranges, len, "gzip.inflate")),
            }),
            EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input,
            },
        ))
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        if self.walk.truncated {
            Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "the last member is cut short (a truncated file)".into(),
                }],
            }
        } else {
            Outcome::Supported
        }
    }
}

/// The `archive.gzip` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct GzipFormat;

impl Format for GzipFormat {
    fn id(&self) -> FormatId {
        GZIP
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        match member_header(p.head) {
            Ok(h) => out.push(
                Candidate::new(GZIP, 70, ProbeFit::Exact).because("gzip member header 1F 8B 08", Some(0..h.len as u64)),
            ),
            Err(HeaderError::Short) if p.head.starts_with(&MAGIC) && p.len > p.head.len() as u64 => {
                out.push(Candidate::new(GZIP, 50, ProbeFit::Truncated).because("gzip magic 1F 8B 08", Some(0..3)))
            }
            Err(_) => {}
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(GzipContainer::open(src, ctx)?))
    }
}

/// The display form of a member name (Latin-1, RFC 1952 §2.3.1).
#[must_use]
pub fn name_text(raw: &[u8]) -> String {
    raw.iter().map(|&b| char::from(b)).collect()
}
