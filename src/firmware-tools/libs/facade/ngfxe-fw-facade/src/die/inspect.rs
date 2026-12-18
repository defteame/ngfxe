// SPDX-License-Identifier: MPL-2.0

//! A finished die, inspected (the studio's die explorer): what a die splitter reports of a flat die without a layout
//! manifest (the MCU span by the end-pointer rule, the per-unit hole, the window at the header's `+0x8C`, the PMM's
//! pages by the geometry in the die's own MCU, a sector store before them, and what lies between them) and the die checks
//! as they apply to a finished die ([`verify`]).
//!
//! The checks are the builder's (`ngfxe_fw_write::die::checks`), taken where a flat die can answer them; where it
//! cannot, the check says why and is `NotApplicable`:
//!
//! | name | on a finished die |
//! |---|---|
//! | `size` | the die's length against device 0's highest page end in the PMM page table |
//! | `erase-areas` | not applicable: the erase areas are the containers' `C8` tokens, which a flat die does not carry |
//! | `hole` | the 56 bytes at `+0x2C` are `0xFF` (its fixed place: a flat die has no run map to measure it from) |
//! | `plaintext-guard` | the plaintext guard: `PeaK` at `+0x28`, a `B` at `+0x100`, the `FFFF` anchors at `+0x84` |
//! | `checksum` | the MCU checksum over the span on the die |
//! | `entry` | the entry decodes |
//! | `window` | the window at `+0x8C` starts `PPM\0` or `PPMV` |
//! | `overlap` | not applicable: a finished die has no separate components to overlap |
//! | `pmm-pages` | device 0's page-table addresses walked: each a PMM2 page (magic, version, end marker, no overrun); pages and records counted; the reader's other findings (the reference reader's strict rules, which a phone's own store trips: a generation of 0, a quota) listed, not failed |
//! | `unit-data` | not applicable: unit data are a build input; a finished die's show in the `hole` check |
//! | `pairing` | advisory: the MCU's identity against the PPM banner |
//! | `span` | info: the MCU span is shorter than the die |
//!
//! A die's provenance is unknown (a factory die holds a virgin PMM, a phone's dump its owner's data), so the hole, the PMM
//! and a sector store (the 3220's Gallery) are classed as unit data, which is a label. The FileManager is counted here, and
//! listed by [`crate::phone`].
//!
//! A little-endian NOR (the 6230's, linked at 0) has its software, its pack in the first block past it and its permanent
//! memory's pages mapped the same way; of the checks only the size and the pages apply, its header being another's.

use std::collections::BTreeMap;
use std::ops::Range;

use ngfxe_fmt_pm::store::Code;
use ngfxe_fmt_pm::{FileManager, Geometry, Space, scan};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_mcu::header::{HOLE_LEN, HOLE_OFFSET, McuHeader};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, ImageFacts, image_facts};
use ngfxe_fw_proto::die::{DieCheckDto, DieRegion, DieReport, FmSummary, PmmSummary, RegionKind, WindowSummary};
use ngfxe_fw_proto::{ByteRange, PrivacyDto};
use ngfxe_fw_write::die::DieCheck;
use ngfxe_fw_write::die::checks::{self, Check};

/// The walk's findings that say a page-table address holds no PMM2 page (`pmm-pages` on a finished die).
const STRUCTURAL: [Code; 5] = [
    Code::EMagic,
    Code::EVersion,
    Code::EEndmark,
    Code::EOverrun,
    Code::EScan,
];

/// The window at the header's `+0x8C`, when it lies inside the image and parses.
struct Window {
    at: u64,
    len: u64,
    ppm: Ppm,
}

fn offset_of(addr: u32) -> Option<u64> {
    addr.checked_sub(DCT4_LINK_BASE).map(u64::from)
}

fn window(die: &[u8], f: &ImageFacts) -> Option<Window> {
    let at = offset_of(f.ppm_base?)?;
    let tail = die.get(usize::try_from(at).ok()?..)?;
    let ppm = Ppm::parse(tail).ok()?;
    let len = ppm.len().map_or(tail.len() as u64, |l| l as u64);
    Some(Window { at, len, ppm })
}

fn is_window(die: &[u8], at: Option<u64>) -> bool {
    at.and_then(|a| usize::try_from(a).ok())
        .and_then(|a| die.get(a..))
        .is_some_and(crate::window::is_window)
}

/// Device 0's highest page end in `g`, as an address.
fn page_table_end(g: &Geometry) -> Option<u64> {
    g.device(0)
        .iter()
        .map(|s| u64::from(s.addr).saturating_add(u64::from(s.sector)))
        .max()
}

/// The die checks as they apply to the finished die (or MCU image) `die`, at `0x01000000`.
#[must_use]
pub fn verify(die: &[u8]) -> Vec<DieCheck> {
    let base = DCT4_LINK_BASE;
    let f = image_facts(die);
    let len = die.len() as u64;
    let geom = Geometry::locate(f.mcu(die)).ok();
    let mut out = Vec::with_capacity(12);

    // `size`: the size against the page table
    out.push(match geom.as_ref().and_then(page_table_end) {
        Some(end) => {
            let auto = end.saturating_sub(u64::from(base));
            Check::Size.verdict(
                Some(auto == len),
                format!(
                    "{len} B at base 0x{base:08X}; device 0's highest page end in the PMM page table is {auto} B{}",
                    if auto == len { "" } else { ": the die is not that size" }
                ),
            )
        }
        None => Check::Size.verdict(
            Some(false),
            String::from("no PMM page table in the die's MCU to size the die by"),
        ),
    });
    out.push(Check::EraseAreas.verdict(
        None,
        String::from("a finished die carries no erase areas: its containers' C8 tokens (or a layout) are needed"),
    ));

    // `hole`: the hole at its fixed place
    let hole = die.get(HOLE_OFFSET as usize..(HOLE_OFFSET + HOLE_LEN) as usize);
    out.push(match hole {
        None => Check::Hole.verdict(Some(false), String::from("the image ends before the hole")),
        Some(h) => {
            let blank = h.iter().all(|b| *b == 0xFF);
            Check::Hole.verdict(
                Some(blank),
                format!(
                    "0x{:08X}+{HOLE_LEN} (the design's place: a flat die has no run map){}",
                    base + HOLE_OFFSET,
                    if blank { ", all 0xFF" } else { ", programmed: unit data" }
                ),
            )
        }
    });

    // `plaintext-guard`, `checksum`, `entry`: the MCU
    out.push(checks::guard(McuHeader::parse(die).as_ref()));
    out.push(checks::checksum(die, base));
    out.push(checks::entry(f.entry));

    // `window`: the window at +0x8C
    let at = f.ppm_base.and_then(offset_of);
    out.push(match (f.ppm_base, at) {
        (Some(b), Some(a)) if a < len => {
            let ok = is_window(die, Some(a));
            Check::Window.verdict(
                Some(ok),
                format!(
                    "the window at 0x{b:08X}, the MCU's +0x8C, {}",
                    if ok {
                        "starts PPM\\0/PPMV"
                    } else {
                        "does not start PPM\\0/PPMV"
                    }
                ),
            )
        }
        (Some(b), _) => Check::Window.verdict(
            None,
            format!("the MCU's +0x8C, 0x{b:08X}, lies outside the image: no window in it"),
        ),
        (None, _) => Check::Window.verdict(None, String::from("no header to read +0x8C from")),
    });
    out.push(Check::Overlap.verdict(
        None,
        String::from("a finished die has no separate components to overlap"),
    ));

    // `pmm-pages`: the PMM's pages at the page table's addresses
    out.push(match &geom {
        None => Check::Pages.verdict(None, String::from("no PMM geometry in the die's MCU")),
        Some(g) => {
            let space = Space::flat(base, die);
            let s = scan(&space, g, 0);
            let slots = g.device(0);
            let inside = slots
                .iter()
                .filter(|p| offset_of(p.addr).is_some_and(|o| o.saturating_add(u64::from(p.sector)) <= len))
                .count();
            if inside == 0 {
                Check::Pages.verdict(
                    None,
                    format!(
                        "device 0's pages lie outside the image ({})",
                        count(slots.len(), "page")
                    ),
                )
            } else {
                // the page structure at the table's addresses decides; the reader's other findings (its strict rules: a
                // generation of 0, a quota, a duplicate, which a phone's own store shows) are counted
                let structural = s.problems.iter().filter(|p| STRUCTURAL.contains(&p.code)).count();
                let first = s
                    .problems
                    .iter()
                    .find(|p| STRUCTURAL.contains(&p.code))
                    .map(|p| format!("; {}", p.message))
                    .unwrap_or_default();
                let mut by: BTreeMap<&'static str, usize> = BTreeMap::new();
                for p in &s.problems {
                    let n = by.entry(p.code.as_str()).or_default();
                    *n = n.saturating_add(1);
                }
                let findings = if by.is_empty() {
                    String::from("none")
                } else {
                    by.iter()
                        .map(|(c, n)| format!("{c} {n}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                Check::Pages.verdict(
                    Some(structural == 0),
                    format!(
                        "{} of {} in use, with {}; {} without a PMM2 page at the table address{first}; the \
                         reader's findings: {findings}",
                        s.used_pages(),
                        count(slots.len(), "page slot"),
                        count(s.records.len(), "live record"),
                        count(structural, "slot"),
                    ),
                )
            }
        }
    });
    out.push(Check::UnitData.verdict(
        None,
        String::from("unit data are a build input; a finished die's show in the hole check"),
    ));

    // `pairing` (advisory): the MCU's identity against the PPM banner, its lines as the PPM reader splits it
    let banner = window(die, &f).filter(|w| !w.ppm.header.is_ucp()).map(|w| {
        let fields = w.ppm.header.banner_fields();
        let field = |i: usize| fields.get(i).cloned().unwrap_or_default();
        [field(0), field(1), field(2)]
    });
    out.push(checks::pairing(banner.as_ref(), f.identity.as_ref().ok()));
    let span = u64::from(f.span.bytes);
    out.push(Check::Span.verdict(Some(span < len), format!("the MCU span is {span} B of a {len} B image")));
    out
}

/// A die check as the protocol carries it.
#[must_use]
pub fn check_dto(c: &DieCheck) -> DieCheckDto {
    DieCheckDto {
        id: c.id.to_owned(),
        required: c.required,
        verdict: crate::convert::verdict(c.verdict),
        detail: c.detail.clone(),
    }
}

fn region(kind: RegionKind, label: String, range: Range<u64>, privacy: PrivacyDto, note: String) -> DieRegion {
    region_at(DCT4_LINK_BASE, kind, label, range, privacy, note)
}

/// A region of an image whose first byte is at `base`.
fn region_at(
    base: u32,
    kind: RegionKind,
    label: String,
    range: Range<u64>,
    privacy: PrivacyDto,
    note: String,
) -> DieRegion {
    DieRegion {
        kind,
        label,
        address: u32::try_from(u64::from(base).saturating_add(range.start)).unwrap_or(u32::MAX),
        range: ByteRange::new(range.start, range.end),
        privacy,
        note,
    }
}

/// Inspects `die`, a whole image at `0x01000000`: `None` when it is not a DCT-4 MCU image or die (no identity block
/// and no decodable entry in its MCU span, as `ngfxe-fw identify` decides).
#[must_use]
pub fn inspect(die: &[u8]) -> Option<DieReport> {
    if ngfxe_fw_media::Layout::little_endian(die) {
        return little(die);
    }
    let f = image_facts(die);
    if f.identity.is_err() && f.entry.is_err() {
        return None;
    }
    let base = DCT4_LINK_BASE;
    let len = die.len() as u64;
    let span = u64::from(f.span.bytes).min(len);
    let mut top: Vec<DieRegion> = Vec::new();
    top.push(region(
        RegionKind::Mcu,
        String::from("MCU"),
        0..span,
        PrivacyDto::Private,
        format!(
            "{span} B: {}",
            if u64::from(f.span.bytes) < len {
                "the span the end pointer at +0xFC gives"
            } else {
                "the whole image (no end pointer inside it)"
            }
        ),
    ));
    let hole_end = u64::from(HOLE_OFFSET + HOLE_LEN);
    let hole = (len >= hole_end).then(|| {
        let bytes = die.get(HOLE_OFFSET as usize..hole_end as usize).unwrap_or_default();
        let programmed = bytes.iter().any(|b| *b != 0xFF);
        region(
            RegionKind::Hole,
            String::from("hole"),
            u64::from(HOLE_OFFSET)..hole_end,
            PrivacyDto::UnitData,
            String::from(if programmed {
                "FAID and the PM-208 mirror, per unit: programmed"
            } else {
                "FAID and the PM-208 mirror, per unit: all 0xFF, never written"
            }),
        )
    });

    // the window
    let win = window(die, &f);
    let window_summary = win.as_ref().map(|w| {
        let ucp = w.ppm.header.is_ucp();
        top.push(region(
            if ucp { RegionKind::Ucp } else { RegionKind::Ppm },
            String::from(if ucp { "UCP window" } else { "PPM window" }),
            w.at..w.at.saturating_add(w.len).min(len),
            PrivacyDto::Private,
            format!(
                "at the MCU's +0x8C; {}{}",
                count(w.ppm.chunks.len(), "chunk"),
                if ucp {
                    String::new()
                } else {
                    format!(", letter {}", w.ppm.header.letter_text())
                }
            ),
        ));
        window_summary(w)
    });

    // the sector store: a person's files
    if let Some(area) = ngfxe_fw_media::Layout::of(die).ok().and_then(|l| l.sectors) {
        let blocks =
            ngfxe_fmt_cnt::Store::read(die.get(area.clone()).unwrap_or_default()).map_or(0, |s| s.blocks().len());
        let range = area.start as u64..area.end as u64;
        top.push(region(
            RegionKind::Sectors,
            String::from("sector store"),
            range,
            PrivacyDto::UnitData,
            format!("a FAT volume's sectors in {}: a person's files", count(blocks, "block")),
        ));
    }

    // the PMM
    let geom = Geometry::locate(f.mcu(die)).ok();
    let space = Space::flat(base, die);
    let mut pmm = None;
    let mut fm = None;
    if let Some(g) = &geom {
        let in_die = |addr: u32, size: u32| {
            offset_of(addr)
                .map(|o| o..o.saturating_add(u64::from(size)))
                .filter(|r| r.end <= len)
        };
        for (cat, lo, hi) in g.category_ranges(0) {
            if let Some(r) = in_die(lo, hi.saturating_sub(lo)) {
                let pages = g.device(0).iter().filter(|s| s.category == Some(cat)).count();
                top.push(region(
                    RegionKind::Pmm,
                    format!("PMM category {cat}"),
                    r,
                    PrivacyDto::UnitData,
                    format!("{} of device 0: the phone's records", count(pages, "page slot")),
                ));
            }
        }
        let s0 = scan(&space, g, 0);
        let slots = g.device(0).len();
        if slots > 0 && g.device(0).iter().any(|s| in_die(s.addr, s.sector).is_some()) {
            let files = FileManager::read(&space, &s0);
            let data = files.objects.values().filter(|o| !o.is_folder());
            let data: Vec<u64> = data
                .filter_map(|o| files.data.get(&(o.data_rec, o.data_sub)))
                .map(|d| d.len() as u64)
                .collect();
            fm = Some(FmSummary {
                objects: u32::try_from(files.objects.len()).unwrap_or(u32::MAX),
                folders: u32::try_from(files.objects.values().filter(|o| o.is_folder()).count()).unwrap_or(u32::MAX),
                files: u32::try_from(data.len()).unwrap_or(u32::MAX),
                bytes: data.iter().sum(),
            });
            pmm = Some(PmmSummary {
                devices: u32::try_from(g.devices.len()).unwrap_or(u32::MAX),
                slots: u32::try_from(slots).unwrap_or(u32::MAX),
                used_pages: u32::try_from(s0.used_pages()).unwrap_or(u32::MAX),
                records: u32::try_from(s0.records.len()).unwrap_or(u32::MAX),
                payload_bytes: s0.payload_bytes(),
                errors: u32::try_from(s0.errors().count()).unwrap_or(u32::MAX),
                warnings: u32::try_from(s0.warnings().count()).unwrap_or(u32::MAX),
                types: u32::try_from(g.n_types()).unwrap_or(u32::MAX),
            });
        }
    }

    let regions = between(die, top, hole, DCT4_LINK_BASE);
    let kind = if window_summary.is_some() || pmm.is_some() {
        "die"
    } else {
        "mcu-image"
    };
    Some(DieReport {
        kind: String::from(kind),
        base,
        size: len,
        regions,
        checks: verify(die).iter().map(check_dto).collect(),
        window: window_summary,
        pmm,
        fm,
    })
}

/// The window `w`'s summary.
fn window_summary(w: &Window) -> WindowSummary {
    WindowSummary {
        kind: String::from(if w.ppm.header.is_ucp() { "ucp" } else { "ppm" }),
        len: w.len,
        banner: w.ppm.header.banner_fields(),
        letter: w.ppm.header.letter_text(),
        chunks: u32::try_from(w.ppm.chunks.len()).unwrap_or(u32::MAX),
        bad_sums: u32::try_from(w.ppm.bad_sums()).unwrap_or(u32::MAX),
        languages: u32::try_from(w.ppm.languages().len()).unwrap_or(u32::MAX),
    }
}

/// A little-endian NOR's map: its software, its pack, its permanent memory's pages; the size and the pages checked.
fn little(die: &[u8]) -> Option<DieReport> {
    let layout = ngfxe_fw_media::Layout::find(die).ok()?;
    let len = die.len() as u64;
    let span = |r: &Range<usize>| r.start as u64..r.end as u64;
    let mut top = Vec::from([region_at(
        0,
        RegionKind::Mcu,
        String::from("MCU"),
        span(&layout.mcu),
        PrivacyDto::Private,
        format!(
            "{} B: the software, to the end of the window its header names",
            layout.mcu.len()
        ),
    )]);
    let win = layout.window.as_ref().and_then(|w| {
        let ppm = Ppm::parse(die.get(w.clone())?).ok()?;
        Some(Window {
            at: w.start as u64,
            len: w.len() as u64,
            ppm,
        })
    });
    if let Some(w) = &win {
        let ucp = w.ppm.header.is_ucp();
        top.push(region_at(
            0,
            if ucp { RegionKind::Ucp } else { RegionKind::Ppm },
            String::from(if ucp { "UCP window" } else { "PPM window" }),
            w.at..w.at.saturating_add(w.len).min(len),
            PrivacyDto::Private,
            format!(
                "in the first block past the software; {}",
                count(w.ppm.chunks.len(), "chunk")
            ),
        ));
    }
    let g = &layout.geometry;
    let space = layout.space(die);
    let s0 = scan(&space, g, 0);
    for (cat, lo, hi) in g.category_ranges(0) {
        let r = u64::from(lo)..u64::from(hi);
        if r.end <= len {
            let pages = g.device(0).iter().filter(|s| s.category == Some(cat)).count();
            top.push(region_at(
                0,
                RegionKind::Pmm,
                format!("PMM category {cat}"),
                r,
                PrivacyDto::UnitData,
                format!("{} of device 0: the phone's records", count(pages, "page slot")),
            ));
        }
    }
    let files = FileManager::read(&space, &s0);
    let data: Vec<u64> = files
        .objects
        .values()
        .filter(|o| !o.is_folder())
        .filter_map(|o| files.data.get(&(o.data_rec, o.data_sub)))
        .map(|d| d.len() as u64)
        .collect();
    let fm = FmSummary {
        objects: u32::try_from(files.objects.len()).unwrap_or(u32::MAX),
        folders: u32::try_from(files.objects.values().filter(|o| o.is_folder()).count()).unwrap_or(u32::MAX),
        files: u32::try_from(data.len()).unwrap_or(u32::MAX),
        bytes: data.iter().sum(),
    };
    let slots = g.device(0).len();
    let pmm = PmmSummary {
        devices: u32::try_from(g.devices.len()).unwrap_or(u32::MAX),
        slots: u32::try_from(slots).unwrap_or(u32::MAX),
        used_pages: u32::try_from(s0.used_pages()).unwrap_or(u32::MAX),
        records: u32::try_from(s0.records.len()).unwrap_or(u32::MAX),
        payload_bytes: s0.payload_bytes(),
        errors: u32::try_from(s0.errors().count()).unwrap_or(u32::MAX),
        warnings: u32::try_from(s0.warnings().count()).unwrap_or(u32::MAX),
        types: u32::try_from(g.n_types()).unwrap_or(u32::MAX),
    };
    let end = page_table_end(g);
    let structural = s0.problems.iter().filter(|p| STRUCTURAL.contains(&p.code)).count();
    let mut checks = Vec::from([
        Check::Size.verdict(
            end.map(|e| e == len),
            format!(
                "{len} B at 0; device 0's highest page end in the PMM page table is {}",
                end.map_or_else(|| String::from("not known"), |e| format!("{e} B"))
            ),
        ),
        Check::Pages.verdict(
            Some(structural == 0),
            format!(
                "{} of {} in use, with {}; {} without a PMM2 page at the table address",
                s0.used_pages(),
                count(slots, "page slot"),
                count(s0.records.len(), "live record"),
                count(structural, "slot"),
            ),
        ),
    ]);
    for c in [
        Check::EraseAreas,
        Check::Hole,
        Check::Guard,
        Check::Checksum,
        Check::Entry,
        Check::Window,
        Check::Overlap,
        Check::UnitData,
        Check::Pairing,
        Check::Span,
    ] {
        checks.push(c.verdict(
            None,
            String::from("a DCT-4 header's: a little-endian image's header is another's"),
        ));
    }
    Some(DieReport {
        kind: String::from("die"),
        base: 0,
        size: len,
        regions: between(die, top, None, 0),
        checks: checks.iter().map(check_dto).collect(),
        window: win.as_ref().map(window_summary),
        pmm: Some(pmm),
        fm: Some(fm),
    })
}

/// `top` in order, the hole after the software, and what lies between them: erased or programmed.
fn between(die: &[u8], mut top: Vec<DieRegion>, hole: Option<DieRegion>, base: u32) -> Vec<DieRegion> {
    let len = die.len() as u64;
    top.sort_by_key(|r| (r.range.start, r.range.end));
    let mut regions: Vec<DieRegion> = Vec::with_capacity(top.len().saturating_mul(2).saturating_add(2));
    let mut at = 0u64;
    let gap = |from: u64, to: u64| {
        let bytes = die
            .get(usize::try_from(from).unwrap_or(usize::MAX)..usize::try_from(to).unwrap_or(usize::MAX))
            .unwrap_or_default();
        let programmed = bytes.iter().filter(|b| **b != 0xFF).count();
        if programmed == 0 {
            region_at(
                base,
                RegionKind::Erased,
                String::from("erased"),
                from..to,
                PrivacyDto::Public,
                format!("{} B, all 0xFF", to.saturating_sub(from)),
            )
        } else {
            region_at(
                base,
                RegionKind::Data,
                String::from("data"),
                from..to,
                PrivacyDto::Private,
                format!("{} B, {programmed} programmed (not 0xFF)", to.saturating_sub(from)),
            )
        }
    };
    for r in top {
        if r.range.start > at {
            regions.push(gap(at, r.range.start));
        }
        at = at.max(r.range.end);
        let is_mcu = r.kind == RegionKind::Mcu;
        regions.push(r);
        if is_mcu && let Some(h) = hole.clone() {
            regions.push(h);
        }
    }
    if at < len {
        regions.push(gap(at, len));
    }
    regions
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_non_image_is_not_inspected() {
        assert!(super::inspect(&[0u8; 0x400]).is_none());
        assert_eq!(super::verify(&[0u8; 0x400]).len(), 12, "the checks still say why");
    }
}
