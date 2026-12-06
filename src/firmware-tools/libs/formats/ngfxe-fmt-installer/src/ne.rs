// SPDX-License-Identifier: MPL-2.0

//! 16-bit NE executables and their overlays (`installer.ne`): the stubs of the WinZip 16-bit self-extractors, the other
//! 16-bit zip self-extractors and the Freeman installers of the DCT-3 era (1997–2003), read as data and never executed.
//!
//! The image end is where the NE image's own bytes stop: the maximum over the segments' data (sector offset shifted
//! by the alignment count, length 0 meaning 64 KiB, the relocation records when the segment's flag `0x0100` says so),
//! the resources' data (the resource table's own shift) and the non-resident name table. The overlay is everything
//! after it, the `@overlay` view (a window, like a PE's). Measured on the DCT-3 corpus's 64 NE files: four stub builds,
//! image ends `0x37D0` (the Freeman stub), `0x59E8` (WinZip SE), `0x4004` and `0x7DC0` (two other zip stubs), each
//! followed by the installer's own data.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{Diagnostic, Error, FacetSet, FormatId, OpCtx, Source};

/// `installer.ne`.
pub const NE: FormatId = FormatId::new("installer.ne");

/// The largest header region read to parse the tables (the segment, resource and name tables sit near the start).
const HEADER_MAX: u64 = 1 << 20;
/// The most segments or resources walked.
const TABLE_MAX: usize = 4096;
/// Segment flag: relocation records follow the segment's data.
const RELOCINFO: u16 = 0x0100;

/// A parsed NE image: where its own bytes end and what follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeImage {
    /// `e_lfanew`.
    pub e_lfanew: u32,
    /// The segment count.
    pub segments: u16,
    /// The alignment shift of the segment table.
    pub align_shift: u16,
    /// The target OS byte (2 = Windows).
    pub target_os: u8,
    /// Where the image's own bytes end (segments, relocations, resources, the non-resident names).
    pub image_end: u64,
    /// The overlay: `[image_end, EOF)`, empty when the image fills the file.
    pub overlay: Range<u64>,
}

/// Parses the NE headers from `head` (the file's first bytes, holding the header and its tables) of a file of
/// `len` bytes.
///
/// # Errors
/// `Error::Format` for a missing `MZ`/`NE`, or tables outside `head`.
pub fn parse(head: &[u8], len: u64) -> Result<NeImage, Error> {
    if head.get(..2) != Some(b"MZ") {
        return Err(bad(NE, 0, "MZ signature"));
    }
    let e = le_u32(head, 0x3C).ok_or_else(|| bad(NE, 0x3C, "e_lfanew"))?;
    let eu = usize::try_from(e).map_err(|_| bad(NE, 0x3C, "e_lfanew"))?;
    if head.get(eu..eu.saturating_add(2)) != Some(b"NE") {
        return Err(bad(NE, u64::from(e), "NE signature"));
    }
    let h16 = |o: usize, what: &'static str| {
        let at = eu.saturating_add(o);
        le_u16(head, at).ok_or_else(|| bad(NE, at as u64, what))
    };
    let segments = h16(0x1C, "segment count")?;
    let nonres_size = h16(0x20, "non-resident name table size")?;
    let seg_tab = eu.saturating_add(usize::from(h16(0x22, "segment table offset")?));
    let res_tab = eu.saturating_add(usize::from(h16(0x24, "resource table offset")?));
    let resname_tab = eu.saturating_add(usize::from(h16(0x26, "resident name table offset")?));
    let nonres_at = eu.saturating_add(0x2C);
    let nonres_off = le_u32(head, nonres_at).ok_or_else(|| bad(NE, nonres_at as u64, "non-resident name table"))?;
    let align_shift = h16(0x32, "alignment shift")?;
    let target_os = head.get(eu.saturating_add(0x36)).copied().unwrap_or(0);
    if align_shift > 15 || usize::from(segments) > TABLE_MAX {
        return Err(bad(
            NE,
            eu.saturating_add(0x32) as u64,
            "alignment shift or segment count",
        ));
    }
    let mut end = 0u64;
    for i in 0..usize::from(segments) {
        let at = seg_tab.saturating_add(i.saturating_mul(8));
        let (Some(sector), Some(length), Some(flags)) = (
            le_u16(head, at),
            le_u16(head, at.saturating_add(2)),
            le_u16(head, at.saturating_add(4)),
        ) else {
            return Err(bad(NE, at as u64, "segment table"));
        };
        if sector == 0 {
            continue;
        }
        let start = u64::from(sector) << align_shift;
        let mut seg_end = start.saturating_add(if length == 0 { 0x1_0000 } else { u64::from(length) });
        if flags & RELOCINFO != 0 {
            // the relocation count sits right after the segment's data
            if let Some(b) = usize::try_from(seg_end).ok().and_then(|p| read_count(head, p)) {
                seg_end = seg_end.saturating_add(u64::from(b).saturating_mul(8).saturating_add(2));
            }
        }
        end = end.max(seg_end);
    }
    if res_tab != resname_tab {
        let shift = le_u16(head, res_tab).ok_or_else(|| bad(NE, res_tab as u64, "resource alignment shift"))?;
        if shift > 15 {
            return Err(bad(NE, res_tab as u64, "resource alignment shift"));
        }
        let mut p = res_tab.saturating_add(2);
        let mut seen = 0usize;
        loop {
            let ty = le_u16(head, p).ok_or_else(|| bad(NE, p as u64, "resource type"))?;
            if ty == 0 {
                break;
            }
            let count =
                usize::from(le_u16(head, p.saturating_add(2)).ok_or_else(|| bad(NE, p as u64, "resource count"))?);
            p = p.saturating_add(8);
            for _ in 0..count {
                let (Some(off), Some(n)) = (le_u16(head, p), le_u16(head, p.saturating_add(2))) else {
                    return Err(bad(NE, p as u64, "resource entry"));
                };
                end = end.max((u64::from(off) << shift).saturating_add(u64::from(n) << shift));
                p = p.saturating_add(12);
                seen = seen.saturating_add(1);
                if seen > TABLE_MAX {
                    return Err(bad(NE, p as u64, "resource table (too many resources)"));
                }
            }
        }
    }
    if nonres_off != 0 {
        end = end.max(u64::from(nonres_off).saturating_add(u64::from(nonres_size)));
    }
    let image_end = end.min(len);
    Ok(NeImage {
        e_lfanew: e,
        segments,
        align_shift,
        target_os,
        image_end,
        overlay: image_end..len,
    })
}

/// The `u16` relocation count at `p` of `head`, when `head` holds it (a relocation block past the probe window is
/// simply not counted: the image end is then the segment's end).
fn read_count(head: &[u8], p: usize) -> Option<u16> {
    le_u16(head, p)
}

/// Parses the NE image of `src`.
///
/// # Errors
/// As [`parse`].
pub fn parse_source(src: &Source) -> Result<NeImage, Error> {
    let head = read_upto(src, 0, HEADER_MAX)?;
    parse(&head, src.len())
}

/// The `installer.ne` format: `MZ` with `NE` at `e_lfanew`; opens to the `@overlay` view.
#[derive(Clone, Copy, Debug, Default)]
pub struct NeFormat;

impl Format for NeFormat {
    fn id(&self) -> FormatId {
        NE
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some(e) = (p.head.get(..2) == Some(b"MZ")).then(|| le_u32(p.head, 0x3C)).flatten() else {
            return;
        };
        let Ok(at) = usize::try_from(e) else { return };
        if p.head.get(at..at.saturating_add(2)) == Some(b"NE") {
            out.push(Candidate::new(NE, 60, ProbeFit::Exact).because("MZ + NE at e_lfanew", Some(0..2)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        Ok(Box::new(NeContainer::new(src.clone(), parse_source(src)?)))
    }
}

/// An opened NE executable: views only (`@overlay`).
struct NeContainer {
    src: Source,
    image: NeImage,
    views: Vec<ViewDesc>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for NeContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NeContainer")
            .field("overlay", &self.image.overlay)
            .finish_non_exhaustive()
    }
}

impl NeContainer {
    fn new(src: Source, image: NeImage) -> Self {
        let mut diags = Vec::new();
        let views = if image.overlay.is_empty() {
            diags.push(codes::PE0002.diag(format!("the NE image ends at {:#x}, the file too", image.image_end)));
            Vec::new()
        } else {
            alloc::vec![ViewDesc {
                name: "overlay",
                arg: None,
                facets: FacetSet::EMPTY,
            }]
        };
        NeContainer {
            src,
            image,
            views,
            diags,
        }
    }
}

impl Container for NeContainer {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        if i != 0 || self.views.is_empty() {
            return Err(Error::NotFound);
        }
        crate::pe::window_view(&self.src, &self.image.overlay)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }
}
