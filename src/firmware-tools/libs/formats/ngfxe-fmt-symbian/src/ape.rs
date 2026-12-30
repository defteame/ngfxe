// SPDX-License-Identifier: MPL-2.0

//! The image header of the DCT-4 communicators' application processor (`symbian.ape-image`): what the partitions
//! `disk28-01` to `-04`, `-10` and `-21` to `-2F` of an `A2` file start with. 56 little-endian bytes, then the image,
//! stored or as raw DEFLATE, then `0xFF` up to a whole 16 KiB:
//!
//! ```text
//! +0x00 u32 0x99123456 · +0x04 u32 Adler-32 of these 56 bytes, this field 0 · +0x08 u32 Adler-32 of the image
//! +0x0C u32 the image's size · +0x10 u32 1: DEFLATE, 0: stored · +0x14 u32 Adler-32 of the stored bytes
//! +0x18 u32 the stored bytes · +0x1C u32 load address · +0x20 u32 entry · +0x24 char[20] version, NUL-padded
//! ```
//!
//! Measured on every such partition of the 7710's and the 9500's packages; the names of the fields are those of the
//! loader's own messages. The one entry is the image, which a core ROM, an extension ROM or a loader reads as itself.

#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::Window;
use ngfxe_bytes::endian::le_u32;
use ngfxe_digest::sum::{Adler32, adler32};
use ngfxe_fw_codec::deflate::{End, InflateFactory, Inflater};
use ngfxe_fw_codec::{CodecError, CodecLimits};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::integrity::{Check, CheckKind, Verdict};
use ngfxe_fw_core::read::{bad_magic, read_upto};
use ngfxe_fw_core::{CodecId, Error, FormatId, OpCtx, Outcome, Source, Stage};

/// `symbian.ape-image`.
pub const APE_IMAGE: FormatId = FormatId::new("symbian.ape-image");
/// The header's first word.
pub const MAGIC: u32 = 0x9912_3456;
/// The header's bytes.
pub const HEADER_LEN: usize = 56;
/// The version's bytes.
const VERSION: core::ops::Range<usize> = 0x24..0x38;
/// Bytes read at a time for the stored bytes' sum.
const PIECE: usize = 64 << 10;

/// The header, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApeHeader {
    /// The Adler-32 of the header with this field 0.
    pub header_sum: u32,
    /// Whether [`header_sum`](Self::header_sum) is right.
    pub header_good: bool,
    /// The Adler-32 of the image.
    pub image_sum: u32,
    /// The image's bytes.
    pub size: u32,
    /// Whether the image is stored as raw DEFLATE.
    pub deflated: bool,
    /// The Adler-32 of the stored bytes.
    pub stored_sum: u32,
    /// The stored bytes, from [`HEADER_LEN`] on.
    pub stored: u32,
    /// Where the image is loaded.
    pub load: u32,
    /// Where it is entered.
    pub entry: u32,
    /// Its version.
    pub version: String,
}

impl ApeHeader {
    /// Reads a header at the start of `b`: the magic and a compression word of 0 or 1.
    #[must_use]
    pub fn parse(b: &[u8]) -> Option<ApeHeader> {
        let b = b.get(..HEADER_LEN)?;
        if le_u32(b, 0)? != MAGIC {
            return None;
        }
        let deflated = match le_u32(b, 0x10)? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let mut zeroed: [u8; HEADER_LEN] = b.try_into().ok()?;
        zeroed.get_mut(4..8)?.fill(0);
        let header_sum = le_u32(b, 4)?;
        let version = b.get(VERSION)?.iter().take_while(|&&c| c != 0);
        Some(ApeHeader {
            header_sum,
            header_good: adler32(&zeroed) == header_sum,
            image_sum: le_u32(b, 8)?,
            size: le_u32(b, 0x0C)?,
            deflated,
            stored_sum: le_u32(b, 0x14)?,
            stored: le_u32(b, 0x18)?,
            load: le_u32(b, 0x1C)?,
            entry: le_u32(b, 0x20)?,
            version: version
                .map(|&c| {
                    if c.is_ascii_graphic() || c == b' ' {
                        char::from(c)
                    } else {
                        '?'
                    }
                })
                .collect(),
        })
    }

    /// Where the stored bytes lie in the node.
    #[must_use]
    pub fn window(&self) -> core::ops::Range<u64> {
        let from = HEADER_LEN as u64;
        from..from.saturating_add(u64::from(self.stored))
    }

    /// The image out of `node`, which begins with this header; `None` where it is not all there, or is not what the header
    /// says.
    #[must_use]
    pub fn image<'a>(&self, node: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        let whole = self.first(node, self.size as usize)?;
        (whole.len() == self.size as usize && adler32(&whole) == self.image_sum).then_some(whole)
    }

    /// The first bytes of the image out of `node`, which begins with this header: `most` of them, or all there are. No more
    /// of it is unpacked than that takes.
    #[must_use]
    pub fn first<'a>(&self, node: &'a [u8], most: usize) -> Option<Cow<'a, [u8]>> {
        let most = most.min(self.size as usize);
        let stored = node.get(HEADER_LEN..)?.get(..self.stored as usize)?;
        if !self.deflated {
            return stored.get(..most).map(Cow::Borrowed);
        }
        let limits = CodecLimits {
            output: u64::from(self.size),
            ..CodecLimits::default()
        };
        let mut out: Vec<u8> = Vec::new();
        out.try_reserve_exact(most).ok()?;
        // the limit, met, ends the unpacking
        let enough = CodecError::OutputLimit {
            codec: CodecId::DEFLATE,
            limit: most as u64,
        };
        let read = Inflater::new(&limits).ok()?.feed(stored, false, &mut |piece| {
            let left = most.saturating_sub(out.len());
            out.extend_from_slice(piece.get(..left).unwrap_or(piece));
            if out.len() < most { Ok(()) } else { Err(enough.clone()) }
        });
        (out.len() == most || read.is_ok()).then_some(Cow::Owned(out))
    }
}

/// An opened image: its header and one entry.
struct ApeContainer {
    src: Source,
    header: ApeHeader,
    entries: Vec<Entry>,
    checks: Vec<Check>,
}

impl core::fmt::Debug for ApeContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ApeContainer")
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

impl Container for ApeContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        if i != 0 {
            return Err(Error::NotFound);
        }
        let input = self.header.window();
        let data: Source = Arc::new(Window::new(
            self.src.clone(),
            input.start,
            u64::from(self.header.stored),
        )?);
        if !self.header.deflated {
            return Ok((EntrySource::Bytes(data), EntryOrigin::Window { offset: input.start }));
        }
        let len = u64::from(self.header.size);
        Ok((
            EntrySource::Stream(StreamSpec {
                len,
                codec: CodecId::DEFLATE,
                factory: Box::new(InflateFactory::new(data, len, End::Exact, "ape.inflate")),
            }),
            EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input,
            },
        ))
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        Outcome::Supported
    }
}

/// The `symbian.ape-image` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct ApeImageFormat;

impl Format for ApeImageFormat {
    fn id(&self) -> FormatId {
        APE_IMAGE
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some(h) = ApeHeader::parse(p.head) else {
            return;
        };
        let (confidence, fit) = match (h.header_good, h.window().end <= p.len) {
            (true, true) => (95, ProbeFit::Exact),
            (true, false) => (90, ProbeFit::Truncated),
            (false, _) => (60, ProbeFit::Plausible),
        };
        out.push(
            Candidate::new(APE_IMAGE, confidence, fit)
                .because("the application processor's image header", Some(0..HEADER_LEN as u64)),
        );
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, HEADER_LEN as u64)?;
        let header = ApeHeader::parse(&head).ok_or_else(|| bad_magic(APE_IMAGE, 0))?;
        let stored = sum(src, header.window(), ctx)?;
        let verdict = |good| if good { Verdict::Pass } else { Verdict::Fail };
        let checks = alloc::vec![
            Check::new(CheckKind::ApeHeaderAdler, verdict(header.header_good)),
            Check::new(CheckKind::ApeDataAdler, verdict(stored == Some(header.stored_sum))),
        ];
        let len = u64::from(if header.deflated { header.size } else { header.stored });
        Ok(Box::new(ApeContainer {
            src: src.clone(),
            entries: alloc::vec![Entry::file(Name::utf8("image.bin"), len)],
            header,
            checks,
        }))
    }
}

/// The Adler-32 of `range` of `src`; `None` where the source ends inside it.
fn sum(src: &Source, range: core::ops::Range<u64>, ctx: &OpCtx<'_>) -> Result<Option<u32>, Error> {
    if range.end > src.len() {
        return Ok(None);
    }
    let mut a = Adler32::new();
    let mut at = range.start;
    while at < range.end {
        ctx.checkpoint(Stage("ape.sum"), at, Some(range.end))?;
        let b = read_upto(src, at, (PIECE as u64).min(range.end.saturating_sub(at)))?;
        if b.is_empty() {
            return Ok(None);
        }
        a.update(&b);
        at = at.saturating_add(b.len() as u64);
    }
    Ok(Some(a.finalize()))
}
