// SPDX-License-Identifier: MPL-2.0

//! Wise installers (`installer.wise`, for the DCT-3 corpus): a PE stub whose overlay holds a fixed header, three
//! NUL-terminated strings (the dialog font, the title, the start-up message) and then the installer's files as raw
//! DEFLATE streams, each followed by the CRC-32 of its output (on some streams after one zero byte), back to back to
//! the end of the file. Read as data, never executed.
//!
//! ```text
//! overlay   header[0x5C] ‖ font\0 ‖ title\0 ‖ message\0 ‖ { raw DEFLATE ‖ [00] ‖ u32le CRC-32 } … to EOF
//! ```
//!
//! The file names live in the installer's compiled script (one of the first streams) and are not decoded: the entries
//! are the streams in order (`stream-000`, …), each checked against its CRC-32 at open (`WiseCrc`). The whole chain is
//! inflated once to find where each stream ends, so the walk's `ChainToEof` and every stream's CRC are known when the
//! container opens.
//!
//! Measured on the DCT-3 corpus: 20 installers (19 of one family's CDMA packages and one DCT-3 GSM MCU package), the
//! overlay at `0x3800`/`0x3A00`, 15–37 streams, every chain ending exactly at EOF and every CRC-32 good; 16 streams of
//! 6 installers (one product's) carry the zero byte before their CRC-32, which a walk that expects the CRC right after
//! the stream misreads from there on. The flash files are among the streams as FIASCO streams, the product's market INI
//! as text.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::Window;
use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_codec::CodecLimits;
use ngfxe_fw_codec::deflate::{End, InflateFactory, Inflater, SourceEnd};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, StreamSpec};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{
    Check, CheckKind, CodecId, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Source, Span, Stage, Verdict,
};

use crate::read::cstr;

/// `installer.wise`.
pub const WISE: FormatId = FormatId::new("installer.wise");
/// The fixed header's length before the strings \[C\] (20/20 installers).
pub const HEADER_LEN: u64 = 0x5C;
/// The longest string read.
const STRING_MAX: usize = 512;

/// The overlay's head as read: the fixed header and its three strings at their longest.
const HEAD_READ: u64 = HEADER_LEN + 3 * STRING_MAX as u64;
/// The most streams walked.
const STREAMS_MAX: usize = 1 << 16;

/// The overlay's head: the three strings and where the first stream starts (relative to the overlay).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// The dialog font.
    pub font: String,
    /// The title.
    pub title: String,
    /// The start-up message.
    pub message: String,
    /// Where the first stream starts.
    pub streams_at: u64,
}

/// Parses the overlay's head: three printable NUL-terminated strings after the fixed header, the third naming the
/// installer (`… Wise Installation …`).
#[must_use]
pub fn head(overlay: &[u8]) -> Option<Head> {
    let mut p = usize::try_from(HEADER_LEN).ok()?;
    let mut s = Vec::new();
    for _ in 0..3 {
        let (t, next) = cstr(overlay, p, STRING_MAX)?;
        if t.iter().any(|&c| c < 0x20 || c == 0x7F) {
            return None;
        }
        s.push(t.iter().map(|&c| char::from(c)).collect::<String>());
        p = next;
    }
    let message = s.pop()?;
    let title = s.pop()?;
    let font = s.pop()?;
    message.contains("Wise").then_some(Head {
        font,
        title,
        message,
        streams_at: p as u64,
    })
}

/// One stream of the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// The DEFLATE stream's bytes in the file.
    pub deflate: Range<u64>,
    /// Its output length.
    pub len: u64,
    /// The CRC-32 after it.
    pub crc32: u32,
    /// Whether one zero byte sits between the stream and its CRC-32.
    pub padded: bool,
    /// Whether the output's CRC-32 equals it.
    pub ok: bool,
}

/// Walks the stream chain of the file in `src` from `at`, inflating each stream once. A stream that does not decode
/// ends the walk there (the returned end is its start); the caller reports the chain short of the end of the file.
///
/// # Errors
/// Cancellation; `Error::Limit` past the stream count; I/O errors.
pub fn walk(src: &Source, at: u64, ctx: &OpCtx<'_>) -> Result<(Vec<Stream>, u64), Error> {
    let limits = CodecLimits::from_limits(ctx.limits);
    let total = src.len();
    let mut out = Vec::new();
    let mut pos = at;
    while pos < total {
        if out.len() >= STREAMS_MAX {
            return Err(Error::Limit {
                what: "Wise streams",
                limit: STREAMS_MAX as u64,
                needed: (STREAMS_MAX + 1) as u64,
            });
        }
        let start = pos;
        let mut inf = Inflater::new(&limits).map_err(|e| e.into_format_error(WISE, start))?;
        let mut crc = crc32fast::Hasher::new();
        let SourceEnd::At(end) = inf.read_from(src, start, ctx, Stage("wise.walk"), &mut |b| crc.update(b))? else {
            // not a DEFLATE stream, or one the file cuts: the chain ends here
            return Ok((out, start));
        };
        pos = end;
        // the CRC-32 follows the stream, or one zero byte and then the CRC-32 (16 streams of 6 installers)
        let got = crc.finalize();
        let t = read_upto(src, pos, 5)?;
        let Some(want) = le_u32(&t, 0) else {
            return Ok((out, start));
        };
        let padded = want != got && t.first() == Some(&0) && le_u32(&t, 1) == Some(got);
        out.push(Stream {
            deflate: start..pos,
            len: inf.produced(),
            crc32: if padded { got } else { want },
            padded,
            ok: padded || want == got,
        });
        pos = pos.saturating_add(if padded { 5 } else { 4 });
    }
    Ok((out, pos))
}

/// An opened Wise installer.
pub struct WiseContainer {
    src: Source,
    head: Head,
    streams: Vec<Stream>,
    end: u64,
    entries: Vec<Entry>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for WiseContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WiseContainer")
            .field("streams", &self.streams.len())
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

impl WiseContainer {
    /// Opens the Wise installer whose overlay starts at `overlay_at` of `src`.
    ///
    /// # Errors
    /// `Error::Format` when the head does not parse; as [`walk`].
    pub fn open(src: &Source, overlay_at: u64, ctx: &OpCtx<'_>) -> Result<WiseContainer, Error> {
        let h = read_upto(src, overlay_at, HEAD_READ)?;
        let head = head(&h).ok_or_else(|| bad(WISE, overlay_at, "Wise header strings"))?;
        let (streams, end) = walk(src, overlay_at.saturating_add(head.streams_at), ctx)?;
        let mut checks = Vec::new();
        let mut diags = Vec::new();
        let mut entries = Vec::with_capacity(streams.len());
        let mut bad_crc = 0usize;
        for (i, s) in streams.iter().enumerate() {
            let mut e = Entry::file(Name::synthetic(&format!("stream-{i:03}")), s.len);
            let mut c = Check::new(CheckKind::WiseCrc, if s.ok { Verdict::Pass } else { Verdict::Fail });
            c.span = Some(Span::here(
                s.deflate.start..s.deflate.end.saturating_add(if s.padded { 5 } else { 4 }),
            ));
            e.checks.push(c.clone());
            checks.push(c);
            if !s.ok {
                bad_crc = bad_crc.saturating_add(1);
            }
            entries.push(e);
        }
        if bad_crc > 0 {
            diags.push(codes::PE1001.diag(format!("{bad_crc} streams fail their CRC-32")));
        }
        let to_eof = end == src.len();
        checks.push(Check::new(
            CheckKind::ChainToEof,
            if to_eof { Verdict::Pass } else { Verdict::Fail },
        ));
        if !to_eof {
            diags.push(codes::PE0201.diag(format!("at {end:#x} of {:#x}", src.len())));
        }
        Ok(WiseContainer {
            src: src.clone(),
            head,
            streams,
            end,
            entries,
            checks,
            diags,
        })
    }

    /// The overlay's head.
    #[must_use]
    pub fn head(&self) -> &Head {
        &self.head
    }

    /// The streams.
    #[must_use]
    pub fn streams(&self) -> &[Stream] {
        &self.streams
    }
}

impl Container for WiseContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let s = self.streams.get(i).ok_or(Error::NotFound)?;
        let data: Source = Arc::new(Window::new(
            self.src.clone(),
            s.deflate.start,
            s.deflate.end.saturating_sub(s.deflate.start),
        )?);
        Ok((
            EntrySource::Stream(StreamSpec {
                len: s.len,
                codec: CodecId::DEFLATE,
                factory: Box::new(InflateFactory::new(data, s.len, End::ExactToInput, "wise.inflate")),
            }),
            EntryOrigin::Decoded {
                codec: CodecId::DEFLATE,
                input: s.deflate.clone(),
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
        let mut missing = alloc::vec![Gap {
            what: "file names (the installer script is not decoded)".into(),
        }];
        if self.end != self.src.len() {
            missing.push(Gap {
                what: "the stream chain stops before the end of the file".into(),
            });
        }
        Outcome::Partial { missing }
    }
}

/// The `installer.wise` format: a PE whose overlay head is the Wise header and strings (inside the probe's head).
#[derive(Clone, Copy, Debug, Default)]
pub struct WiseFormat;

fn overlay_head_at(head: &[u8], len: u64) -> Option<u64> {
    let pe = crate::pe::parse(head, len).ok()?;
    let at = pe.overlay.start;
    let o = head.get(usize::try_from(at).ok()?..)?;
    head_of(o).map(|_| at)
}

fn head_of(overlay: &[u8]) -> Option<Head> {
    head(overlay)
}

impl Format for WiseFormat {
    fn id(&self) -> FormatId {
        WISE
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if let Some(at) = overlay_head_at(p.head, p.len) {
            out.push(Candidate::new(WISE, 75, ProbeFit::Exact).because(
                "the Wise header strings at the overlay",
                Some(at..at.saturating_add(HEADER_LEN)),
            ));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let h = read_upto(src, 0, 1 << 20)?;
        let at = overlay_head_at(&h, src.len()).ok_or_else(|| bad(WISE, 0, "Wise overlay head"))?;
        Ok(Box::new(WiseContainer::open(src, at, ctx)?))
    }
}

#[cfg(test)]
mod tests {
    use super::{HEADER_LEN, head};

    #[test]
    fn the_head_strings() {
        let mut o = alloc::vec![0u8; HEADER_LEN as usize];
        o.extend_from_slice(b"Font\0A title\0Initializing Wise Installation Wizard...\0");
        let h = head(&o).unwrap();
        assert_eq!((h.font.as_str(), h.title.as_str()), ("Font", "A title"));
        assert_eq!(h.streams_at, o.len() as u64);
        let mut not = o.clone();
        let n = not.len();
        not[n - 20] = b'x';
        assert!(head(&not).is_some());
        assert!(head(&o[..o.len() - 1]).is_none());
        let mut other = alloc::vec![0u8; HEADER_LEN as usize];
        other.extend_from_slice(b"a\0b\0c\0");
        assert!(head(&other).is_none());
    }
}
