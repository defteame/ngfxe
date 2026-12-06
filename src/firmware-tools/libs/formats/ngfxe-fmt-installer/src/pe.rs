// SPDX-License-Identifier: MPL-2.0

//! PE images and their overlays (`installer.pe`). The 16-bit NE executables are [`crate::ne`]'s.
//!
//! The overlay rule \[C\] (1,915/1,915 archive PEs): the image ends at
//! `max(PointerToRawData + SizeOfRawData)` over the sections whose `SizeOfRawData > 0`; the overlay runs from there to
//! the Authenticode certificate when the Security directory (a *file* offset, not an RVA) lies at or after that end,
//! else to EOF. The offset is never hard-coded (0x44000, 0x47000, 0x28000, 0x1BA00, 0x6E000, 0xC3E00 … measured).
//! Zero-size sections at EOF with 7-bit-garbled names (`.oli\x07`, `.uro\x07`) are ignored by the rule and flagged
//! `PeAnomaly` (a modified launcher, never fatal: all such launchers still extract with MD5 OK); the prior tools took
//! the overlay from the last section header.
//!
//! The container is views-only: `@overlay` is a `Window` over the overlay, descended with `!/` into the launcher
//! family (`installer.pftw4`, `installer.is-plain`, `installer.is-plainw`). PE files are data only.

use alloc::boxed::Box;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::Window;
use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{Check, CheckKind, Diagnostic, Error, FacetSet, FormatId, OpCtx, Source, Span, Verdict};

/// `installer.pe`.
pub const PE: FormatId = FormatId::new("installer.pe");

/// The largest header region read to parse the section table (DOS stub + headers + 96 sections).
const HEADER_MAX: u64 = 1 << 20;
/// The PE limit on sections.
const MAX_SECTIONS: u16 = 96;

/// One section header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// The 8-byte name as stored.
    pub name: [u8; 8],
    /// `VirtualSize`.
    pub virtual_size: u32,
    /// `VirtualAddress`.
    pub rva: u32,
    /// `SizeOfRawData`.
    pub raw_size: u32,
    /// `PointerToRawData`.
    pub raw_ptr: u32,
}

/// Why a PE looks modified (`CheckKind::PeAnomaly`, a flag that never lowers integrity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anomaly {
    /// A zero-size section whose raw pointer lies at or after the image's end.
    ZeroSizeSectionAtEof {
        /// The section's index.
        index: usize,
    },
    /// A section name with control characters (`.oli\x07`).
    GarbledName {
        /// The section's index.
        index: usize,
    },
    /// A section whose raw data runs past the end of the file.
    SectionPastEof {
        /// The section's index.
        index: usize,
    },
    /// The Security directory points before the image's end or past EOF.
    CertificateMisplaced,
}

/// A parsed PE image: the section table, the certificate and the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeImage {
    /// `e_lfanew`.
    pub e_lfanew: u32,
    /// `Machine` (0x14C on every measured launcher).
    pub machine: u16,
    /// `TimeDateStamp`.
    pub timestamp: u32,
    /// The optional header's magic (0x10B PE32, 0x20B PE32+).
    pub opt_magic: u16,
    /// The sections, in table order.
    pub sections: Vec<Section>,
    /// `max(PointerToRawData + SizeOfRawData)` over sections with `SizeOfRawData > 0`.
    pub image_end: u64,
    /// The Security directory `(file offset, size)`, when present and non-empty.
    pub certificate: Option<(u64, u64)>,
    /// The overlay: `[image_end, certificate or EOF)`; empty when the image fills the file.
    pub overlay: Range<u64>,
    /// What looks modified.
    pub anomalies: Vec<Anomaly>,
}

/// Parses the PE headers from `head` (the file's first bytes, at least the section table) of a file of `len` bytes.
///
/// # Errors
/// `Error::Format` for a missing `MZ`/`PE\0\0` or a section table that does not fit `head`.
pub fn parse(head: &[u8], len: u64) -> Result<PeImage, Error> {
    if head.get(..2) != Some(b"MZ") {
        return Err(bad(PE, 0, "MZ signature"));
    }
    let e = le_u32(head, 0x3C).ok_or_else(|| bad(PE, 0x3C, "e_lfanew"))?;
    let eu = usize::try_from(e).map_err(|_| bad(PE, 0x3C, "e_lfanew"))?;
    if head.get(eu..eu.saturating_add(4)) != Some(b"PE\0\0") {
        return Err(bad(PE, u64::from(e), "PE signature"));
    }
    let coff = eu.checked_add(4).ok_or_else(|| bad(PE, 0x3C, "e_lfanew"))?;
    let machine = le_u16(head, coff).ok_or_else(|| bad(PE, coff as u64, "Machine"))?;
    // a COFF header field's offset in the file
    let field = |o: usize| coff.saturating_add(o);
    let nsec = le_u16(head, field(2)).ok_or_else(|| bad(PE, field(2) as u64, "NumberOfSections"))?;
    if nsec > MAX_SECTIONS {
        return Err(bad(PE, field(2) as u64, "NumberOfSections"));
    }
    let timestamp = le_u32(head, field(4)).ok_or_else(|| bad(PE, field(4) as u64, "TimeDateStamp"))?;
    let optsz = le_u16(head, field(16)).ok_or_else(|| bad(PE, field(16) as u64, "SizeOfOptionalHeader"))?;
    let opt = field(20);
    let opt_magic = le_u16(head, opt).unwrap_or(0);
    // data directories start at +96 (PE32) or +112 (PE32+); the count precedes them
    let ddir = opt.saturating_add(if opt_magic == 0x20B { 112 } else { 96 });
    let ndd = le_u32(head, ddir.wrapping_sub(4)).unwrap_or(0);
    let dd_fits = ddir.saturating_add(5 * 8) <= opt.saturating_add(usize::from(optsz));
    let certificate = if ndd > 4 && dd_fits {
        match (
            le_u32(head, ddir.saturating_add(32)),
            le_u32(head, ddir.saturating_add(36)),
        ) {
            (Some(off), Some(size)) if off != 0 && size != 0 => Some((u64::from(off), u64::from(size))),
            _ => None,
        }
    } else {
        None
    };
    let table = opt.saturating_add(usize::from(optsz));
    let mut sections = Vec::new();
    sections
        .try_reserve_exact(usize::from(nsec))
        .map_err(|_| Error::NoMem {
            wanted: u64::from(nsec) * 40,
        })?;
    for i in 0..usize::from(nsec) {
        let h = table.saturating_add(i.saturating_mul(40));
        let raw = head
            .get(h..h.saturating_add(40))
            .ok_or_else(|| bad(PE, h as u64, "section table"))?;
        let mut name = [0u8; 8];
        name.copy_from_slice(raw.get(..8).unwrap_or(&[0; 8]));
        sections.push(Section {
            name,
            virtual_size: le_u32(raw, 8).unwrap_or(0),
            rva: le_u32(raw, 12).unwrap_or(0),
            raw_size: le_u32(raw, 16).unwrap_or(0),
            raw_ptr: le_u32(raw, 20).unwrap_or(0),
        });
    }
    let image_end = sections
        .iter()
        .filter(|s| s.raw_size > 0)
        .map(|s| u64::from(s.raw_ptr).saturating_add(u64::from(s.raw_size)))
        .max()
        .unwrap_or(0);
    let mut anomalies = Vec::new();
    for (index, s) in sections.iter().enumerate() {
        let trimmed = s.name.iter().rposition(|&c| c != 0).map_or(0, |p| p.saturating_add(1));
        if s.name
            .get(..trimmed)
            .is_some_and(|n| n.iter().any(|&c| !(0x20..=0x7E).contains(&c)))
        {
            anomalies.push(Anomaly::GarbledName { index });
        }
        if s.raw_size == 0 && u64::from(s.raw_ptr) >= image_end && s.raw_ptr != 0 {
            anomalies.push(Anomaly::ZeroSizeSectionAtEof { index });
        }
        if u64::from(s.raw_ptr).saturating_add(u64::from(s.raw_size)) > len {
            anomalies.push(Anomaly::SectionPastEof { index });
        }
    }
    let start = image_end.min(len);
    let stop = match certificate {
        Some((off, _)) if off >= image_end && off <= len => off,
        Some(_) => {
            anomalies.push(Anomaly::CertificateMisplaced);
            len
        }
        None => len,
    };
    Ok(PeImage {
        e_lfanew: e,
        machine,
        timestamp,
        opt_magic,
        sections,
        image_end,
        certificate,
        overlay: start..stop.max(start),
        anomalies,
    })
}

/// The `installer.pe` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct PeFormat;

/// Where the PE or NE signature sits, from the probe window.
fn signature(head: &[u8]) -> Option<(u32, [u8; 2])> {
    if head.get(..2) != Some(b"MZ") {
        return None;
    }
    let e = le_u32(head, 0x3C)?;
    let at = usize::try_from(e).ok()?;
    let sig = head.get(at..at.checked_add(2)?)?;
    Some((e, [*sig.first()?, *sig.get(1)?]))
}

impl Format for PeFormat {
    fn id(&self) -> FormatId {
        PE
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        match signature(p.head) {
            Some((e, [b'P', b'E'])) => {
                let full = le_u32(p.head, e as usize).is_some_and(|w| w == 0x0000_4550);
                if full {
                    out.push(Candidate::new(PE, 60, ProbeFit::Exact).because("MZ + PE\\0\\0 at e_lfanew", Some(0..2)));
                }
            }
            None if p.head.get(..2) == Some(b"MZ") && p.len > p.head.len() as u64 => {
                // e_lfanew beyond the probe window: cannot see the signature
                out.push(Candidate::new(PE, 40, ProbeFit::Truncated).because("MZ", Some(0..2)));
            }
            _ => {}
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_upto(src, 0, HEADER_MAX)?;
        let image = parse(&head, src.len())?;
        Ok(Box::new(PeContainer::new(src.clone(), image)))
    }
}

/// A view that is a range of the container's own bytes (an executable's overlay, a self-extractor's zip) as a window of
/// `src` at `range`.
///
/// # Errors
/// What the window refuses a range outside `src` with.
pub(crate) fn window_view(src: &Source, range: &Range<u64>) -> Result<ViewContent, Error> {
    let w = Window::new(src.clone(), range.start, range.end.saturating_sub(range.start))?;
    Ok(ViewContent {
        source: Some(EntrySource::Bytes(Arc::new(w))),
        origin: EntryOrigin::Window { offset: range.start },
        container: None,
    })
}

/// An opened PE: views only (`@overlay`).
struct PeContainer {
    src: Source,
    image: PeImage,
    views: Vec<ViewDesc>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
}

impl core::fmt::Debug for PeContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PeContainer")
            .field("overlay", &self.image.overlay)
            .field("anomalies", &self.image.anomalies)
            .finish_non_exhaustive()
    }
}

impl PeContainer {
    fn new(src: Source, image: PeImage) -> Self {
        let mut diags = Vec::new();
        let views = if image.overlay.is_empty() {
            diags.push(codes::PE0002.diag(format!(
                "the image ends at {:#x}, the file at {:#x}",
                image.image_end,
                src.len()
            )));
            Vec::new()
        } else {
            alloc::vec![ViewDesc {
                name: "overlay",
                arg: None,
                facets: FacetSet::EMPTY,
            }]
        };
        for a in &image.anomalies {
            let d = match a {
                Anomaly::CertificateMisplaced => codes::PE0003.diag("the Security directory is ignored"),
                Anomaly::ZeroSizeSectionAtEof { index } => {
                    codes::PE0001.diag(format!("section {index}: zero size, pointer at or after the image end"))
                }
                Anomaly::GarbledName { index } => codes::PE0001.diag(format!("section {index}: garbled name")),
                Anomaly::SectionPastEof { index } => codes::PE0001.diag(format!("section {index}: runs past EOF")),
            };
            diags.push(d);
        }
        let verdict = if image.anomalies.is_empty() {
            Verdict::Pass
        } else {
            Verdict::Fail
        };
        let mut check = Check::new(CheckKind::PeAnomaly, verdict);
        check.span = Some(Span::here(0..image.image_end.min(src.len())));
        PeContainer {
            src,
            image,
            views,
            checks: alloc::vec![check],
            diags,
        }
    }
}

impl Container for PeContainer {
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
        window_view(&self.src, &self.image.overlay)
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::{Anomaly, parse};

    fn pe(sections: &[(u32, u32, &[u8])], cert: Option<(u32, u32)>, len: usize) -> alloc::vec::Vec<u8> {
        let mut b = alloc::vec![0u8; len.max(0x400)];
        b[0] = b'M';
        b[1] = b'Z';
        b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86..0x88].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        b[0x94..0x96].copy_from_slice(&0xE0u16.to_le_bytes());
        b[0x98..0x9A].copy_from_slice(&0x10Bu16.to_le_bytes());
        b[0x98 + 92..0x98 + 96].copy_from_slice(&16u32.to_le_bytes());
        if let Some((off, size)) = cert {
            b[0x98 + 96 + 32..0x98 + 96 + 36].copy_from_slice(&off.to_le_bytes());
            b[0x98 + 96 + 36..0x98 + 96 + 40].copy_from_slice(&size.to_le_bytes());
        }
        for (i, (ptr, size, name)) in sections.iter().enumerate() {
            let h = 0x98 + 0xE0 + 40 * i;
            b[h..h + name.len()].copy_from_slice(name);
            b[h + 16..h + 20].copy_from_slice(&size.to_le_bytes());
            b[h + 20..h + 24].copy_from_slice(&ptr.to_le_bytes());
        }
        b.truncate(len.max(0x400));
        b
    }

    #[test]
    fn the_overlay_ignores_zero_size_sections_and_stops_at_the_certificate() {
        let b = pe(
            &[
                (0x400, 0x200, b".text"),
                (0x600, 0x200, b".rsrc"),
                (0x900, 0, b".oli\x07"),
            ],
            Some((0x900, 0x40)),
            0x940,
        );
        let img = parse(&b, b.len() as u64).unwrap();
        assert_eq!(img.image_end, 0x800);
        assert_eq!(img.overlay, 0x800..0x900);
        assert!(img.anomalies.contains(&Anomaly::ZeroSizeSectionAtEof { index: 2 }));
        assert!(img.anomalies.contains(&Anomaly::GarbledName { index: 2 }));
    }

    #[test]
    fn a_misplaced_certificate_is_ignored_and_bad_headers_are_errors() {
        let b = pe(&[(0x400, 0x200, b".text")], Some((0x100, 8)), 0x700);
        let img = parse(&b, b.len() as u64).unwrap();
        assert_eq!(img.overlay, 0x600..0x700);
        assert!(img.anomalies.contains(&Anomaly::CertificateMisplaced));
        let mut nope = b.clone();
        nope[0x80] = b'X';
        assert!(parse(&nope, nope.len() as u64).is_err());
        assert!(parse(b"MZ", 2).is_err());
    }
}
