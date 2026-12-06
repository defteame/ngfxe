// SPDX-License-Identifier: MPL-2.0

//! The registry handlers: `ppm.window` (big-endian, `PPM\0` or `PPMV`) and `ppm.window.le` (`\0MPP`). A data package
//! ships a window inside a Phoenix container whose `@flash:cpu` view is the window, so a `.fls` language pack reads as
//! `…!/rh2040_04.08g!/@flash:cpu` → `ppm.window`. A die holds the window at its MCU header's `+0x8C`; the caller slices
//! it and parses the slice ([`Ppm::parse`] counts the erased tail after the terminator).
//!
//! A UCP lists its content as entries (files at their paths, folders as directories); a language pack lists nothing,
//! its chunks are checks. Every chunk sum is a `PpmChunkSum` check (a stored 0: not applicable), every file's CRC an
//! `FmanCrc` check.

#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::{Source, Window};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::outcome::Gap;
use ngfxe_fw_core::read::{bad_magic, read_all};
use ngfxe_fw_core::{
    Check, CheckKind, Endian, Entry as FsEntry, EntryOrigin, EntrySource, Error, FormatId, Name, OpCtx, Outcome, Span,
    Verdict,
};

use crate::fman;
use crate::model::{Magic, Ppm, magic};

/// A big-endian window.
pub const PPM_WINDOW: FormatId = FormatId::new("ppm.window");
/// A little-endian window.
pub const PPM_WINDOW_LE: FormatId = FormatId::new("ppm.window.le");

/// The largest window read whole: the DCT-4 window is 2 MiB (`0x01800000..0x019FFFFF`), a TIKU one larger.
pub const WINDOW_MAX: u64 = 64 << 20;

/// A handler: big-endian or little-endian.
#[derive(Clone, Copy, Debug)]
pub struct PpmFormat(pub Endian);

fn id_of(order: Endian) -> FormatId {
    match order {
        Endian::Big => PPM_WINDOW,
        Endian::Little => PPM_WINDOW_LE,
    }
}

impl Format for PpmFormat {
    fn id(&self) -> FormatId {
        id_of(self.0)
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some(m) = magic(p.head) else { return };
        let order = if m == Magic::PpmLe { Endian::Little } else { Endian::Big };
        if order != self.0 {
            return;
        }
        let cand = match Ppm::parse(p.head) {
            Ok(ppm) if ppm.complete() => Candidate::new(self.id(), 95, ProbeFit::Exact).because(
                "the PPM magic and a chunk walk to DUMFILE",
                Some(0..p.head.len() as u64),
            ),
            Ok(ppm) if !ppm.chunks.is_empty() => Candidate::new(self.id(), 85, ProbeFit::Exact)
                .because("the PPM magic and whole chunks as far as the probe reads", Some(0..4)),
            _ => Candidate::new(self.id(), 50, ProbeFit::Plausible).because("the PPM magic", Some(0..4)),
        };
        out.push(cand);
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let data = read_all(src, ctx.limits.node_bytes.min(WINDOW_MAX), "PPM window")?;
        let ppm = Ppm::parse(&data).map_err(|_| bad_magic(self.id(), 0))?;
        Ok(Box::new(PpmContainer::new(src.clone(), &data, ppm)))
    }
}

/// An opened window.
struct PpmContainer {
    src: Source,
    ppm: Ppm,
    entries: Vec<FsEntry>,
    /// Per entry: the data range (files) or `None` (folders).
    ranges: Vec<Option<core::ops::Range<usize>>>,
    checks: Vec<Check>,
}

impl core::fmt::Debug for PpmContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PpmContainer")
            .field("chunks", &self.ppm.chunks.len())
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

fn name_of(path: &str) -> Name {
    Name::utf8(path.trim_start_matches('/'))
}

impl PpmContainer {
    /// Wraps a parsed window over its source (`data` = its bytes).
    #[must_use]
    fn new(src: Source, data: &[u8], ppm: Ppm) -> PpmContainer {
        let mut checks = Vec::new();
        for c in &ppm.chunks {
            checks.push(Check {
                kind: CheckKind::PpmChunkSum,
                verdict: match c.sum.verdict() {
                    Some(true) => Verdict::Pass,
                    Some(false) => Verdict::Fail,
                    None => Verdict::NotApplicable,
                },
                span: Some(Span::here(c.at as u64..c.range().end as u64)),
            });
        }
        let mut entries = Vec::new();
        let mut ranges = Vec::new();
        for e in fman::entries(&ppm, data) {
            let path = e.full_path();
            if e.is_folder() {
                entries.push(FsEntry::dir(name_of(&path)));
                ranges.push(None);
            } else {
                checks.push(Check {
                    kind: CheckKind::FmanCrc,
                    verdict: if e.crc_ok(data) == Some(true) {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    },
                    span: Some(Span::here(e.at as u64..e.data.end as u64)),
                });
                entries.push(FsEntry::file(name_of(&path), e.data.len() as u64));
                ranges.push(Some(e.data));
            }
        }
        PpmContainer {
            src,
            ppm,
            entries,
            ranges,
            checks,
        }
    }
}

impl Container for PpmContainer {
    fn entries(&self) -> &[FsEntry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let r = self.ranges.get(i).cloned().flatten().ok_or(Error::NotFound)?;
        let w: Source = Arc::new(Window::new(
            self.src.clone(),
            r.start as u64,
            r.end.saturating_sub(r.start) as u64,
        )?);
        Ok((EntrySource::Bytes(w), EntryOrigin::Window { offset: r.start as u64 }))
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        if self.ppm.complete() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: alloc::vec![Gap {
                    what: "the chunk walk does not reach DUMFILE".into(),
                }],
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_fw_core::format::{Format, NoSiblings, Probe};

    use super::{PPM_WINDOW, PpmFormat};
    use ngfxe_fw_core::Endian;

    #[test]
    fn the_magic_chooses_the_handler() {
        let head = b"PPM\0 and more bytes than a header needs to hold, forty-four at least".to_vec();
        for (order, want) in [(Endian::Big, 1usize), (Endian::Little, 0)] {
            let mut out = Vec::new();
            PpmFormat(order).probe(
                &Probe {
                    head: &head,
                    tail: &head,
                    len: head.len() as u64,
                    name: None,
                    parent: None,
                    siblings: &NoSiblings,
                },
                &mut out,
            );
            assert_eq!(out.len(), want);
            if let Some(c) = out.first() {
                assert_eq!(c.format, PPM_WINDOW);
            }
        }
    }
}
