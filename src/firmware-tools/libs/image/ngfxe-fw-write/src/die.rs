// SPDX-License-Identifier: MPL-2.0

//! The static die: what a Phoenix flash leaves in the NOR, built as a pure function of its inputs: 16 MiB of `0xFF`
//! (the firmware branches on unprogrammed bytes), the decrypted MCU at its container's run addresses (the 56-byte hole
//! at `0x0100002C` left `0xFF`: FAID and the PM-208 copy are per unit and in no `.fls`), the PPM or UCP window verbatim
//! at its base (`0x01800000`), the PMM pages the writer laid ([`crate::pmm`]), unit data only when supplied and
//! allowed, extra blobs only into erased bytes.
//!
//! Inputs are neutral: the MCU's plaintext (index 0 = the flash base), the address ranges its container writes (the run
//! map) and its `C8` erase areas; the window's bytes, base and erase areas; the writer's [`Written`] PMM. The caller
//! takes them out of the containers (`ngfxe-fmt-phoenix`, `ngfxe-fw-crypt`), so this crate depends on no format crate.
//!
//! The checks, in order ([`checks`]); a failed required check builds nothing:
//!
//! | name | check | required |
//! |---|---|---|
//! | `size` | the size and its basis: the PMM page table (the highest page end, where the flashes the image names all end there), else the containers' erase areas (the smallest power of two from the base that holds them), or an explicit size covering every placed byte; never an assumed 16 MiB | yes |
//! | `erase-areas` | an erase-area source exists, and the MCU's runs and the window lie inside their own container's erase areas | yes |
//! | `hole` | the hole at `+0x2C`, measured from the run map, is `0xFF` unless unit data were supplied and allowed | yes |
//! | `plaintext-guard` | the MCU passes the plaintext guard: `PeaK` at `+0x28`, `0xEA` at `+0x100`, the `FFFF` anchors at `+0x84` | yes |
//! | `checksum` | the MCU checksum over the span on the die: stored = computed (`FFFF` stored: not applicable) | yes |
//! | `entry` | the entry decodes (`0xEA` at `0x01000100`), its target reported | yes |
//! | `window` | the window starts `PPM\0` or `PPMV`, lies at its base, and the base is the MCU's `+0x8C` | yes |
//! | `overlap` | no two components overlap in non-`0xFF` bytes; blobs only into erased bytes | yes |
//! | `pmm-pages` | PMM pages only at device 0's page-table addresses; pages and records counted | yes |
//! | `unit-data` | unit data only with an explicit source and the allow flag | yes |
//! | `pairing` | pairing: the MCU's identity (version, date, type) and the PPM banner's | advisory |
//! | `span` | the MCU span is shorter than the die | info |

pub mod checks;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_digest::sha256;
use ngfxe_fw_core::Verdict;
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_mcu::entry::{EntryRule, entry_decode};
use ngfxe_fw_mcu::header::{FAID_LEN, HOLE_LEN, HOLE_OFFSET, McuHeader, PM208_LEN, PM208_OFFSET};
use ngfxe_fw_mcu::ident::identify;
use ngfxe_fw_mcu::pmdir::PmmGeometry;
use ngfxe_fw_mcu::span::mcu_span;

use self::checks::Check;
use crate::layout::{die_bytes, joined};
use crate::pmm::Written;

/// The die's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DieSize {
    /// From the PMM page table (`size`).
    Auto,
    /// This many bytes.
    Explicit(u32),
}

/// Where the size came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeBasis {
    /// The highest page end, one address for all the flashes the image names, minus the base.
    PmmPageTable,
    /// No page table, or flashes in it that end at different addresses: the smallest power of two from the base that
    /// holds the containers' erase areas (the MCU's and the window's; [`die_bytes`]'s rule) \[D\].
    Areas,
    /// Given.
    Explicit,
}

impl SizeBasis {
    /// Its name, as the tools print it (`PmmPageTable`, `Areas`, `Explicit`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            SizeBasis::PmmPageTable => "PmmPageTable",
            SizeBasis::Areas => "Areas",
            SizeBasis::Explicit => "Explicit",
        }
    }
}

/// The MCU.
#[derive(Clone, Copy, Debug)]
pub struct McuInput<'a> {
    /// The plaintext, index 0 = the flash base (the holes `0xFF`).
    pub plain: &'a [u8],
    /// The address ranges its container writes (the run map), when known.
    pub runs: Option<&'a [Range<u32>]>,
    /// Its container's `C8` erase areas, inclusive ends.
    pub erase_areas: Option<&'a [(u32, u32)]>,
}

/// Which window is laid: the language pack (the die the emulator boots) or the content package (the die the factory
/// boots to extract the content).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowMode {
    /// The PPM.
    Ppm,
    /// The UCP.
    Ucp,
}

/// The window.
#[derive(Clone, Copy, Debug)]
pub struct WindowInput<'a> {
    /// Its bytes (a flattened container, starting `PPM\0`).
    pub bytes: &'a [u8],
    /// Its base: the container's lowest record address.
    pub base: u32,
    /// Its container's erase areas, inclusive ends.
    pub erase_areas: Option<&'a [(u32, u32)]>,
    /// Which window it is.
    pub mode: WindowMode,
}

/// Per-unit data for the hole (unit data).
#[derive(Clone, Copy, Debug, Default)]
pub struct UnitData<'a> {
    /// The 14-byte FAID for `+0x2C`.
    pub faid: Option<&'a [u8]>,
    /// The 40-byte PM-208 mirror for `+0x3A`.
    pub pm208: Option<&'a [u8]>,
    /// The explicit allow: supplied unit data is written only with it, never for being supplied.
    pub allow: bool,
}

/// What a die is built from.
#[derive(Clone, Copy, Debug)]
pub struct DieSpec<'a> {
    /// The flash base.
    pub base: u32,
    /// The size.
    pub size: DieSize,
    /// The MCU.
    pub mcu: McuInput<'a>,
    /// The window.
    pub window: Option<WindowInput<'a>>,
    /// The PMM the writer laid.
    pub pmm: Option<&'a Written>,
    /// Unit data.
    pub unit: UnitData<'a>,
    /// Extra blobs, laid into erased bytes only.
    pub blobs: &'a [(u32, &'a [u8])],
}

/// One die check.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DieCheck {
    /// Its name (the table above).
    pub id: &'static str,
    /// Whether a failure builds nothing.
    pub required: bool,
    /// The verdict: it holds, fails or does not apply (a die check is never `Unverifiable`).
    pub verdict: Verdict,
    /// What was measured (public).
    pub detail: String,
}

/// A built die (its `Debug` shows the size and the digest, never the bytes: a die is firmware, private).
#[derive(Clone, PartialEq, Eq)]
pub struct Die {
    /// The image, `base` at index 0.
    pub image: Vec<u8>,
    /// The flash base.
    pub base: u32,
    /// Where the size came from.
    pub size_basis: SizeBasis,
    /// The checks.
    pub checks: Vec<DieCheck>,
    /// The image's SHA-256.
    pub sha256: [u8; 32],
}

impl core::fmt::Debug for Die {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Die")
            .field("len", &self.image.len())
            .field("base", &format_args!("{:#010x}", self.base))
            .field("size_basis", &self.size_basis)
            .field("sha256", &ngfxe_digest::Hex(&self.sha256))
            .field("checks", &self.checks)
            .finish()
    }
}

/// A die that was not built: the checks, with at least one required failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssemblyRefused {
    /// Every check run.
    pub checks: Vec<DieCheck>,
}

impl AssemblyRefused {
    /// The failed required checks.
    pub fn failures(&self) -> impl Iterator<Item = &DieCheck> + '_ {
        self.checks.iter().filter(|c| c.required && c.verdict == Verdict::Fail)
    }
}

impl core::fmt::Display for AssemblyRefused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let ids: Vec<String> = self.failures().map(|c| format!("{}: {}", c.id, c.detail)).collect();
        write!(f, "the die fails its checks: {}", ids.join("; "))
    }
}

impl core::error::Error for AssemblyRefused {}

struct Checks(Vec<DieCheck>);

impl Checks {
    fn add(&mut self, check: Check, ok: Option<bool>, detail: String) {
        self.0.push(check.verdict(ok, detail));
    }
}

/// A component's placed ranges and their bytes, for the overlap check.
struct Placed<'a> {
    name: &'static str,
    ranges: Vec<(Range<u64>, &'a [u8])>,
}

/// Whether two placed ranges hold a non-`0xFF` byte at one address.
fn clash(a: &(Range<u64>, &[u8]), b: &(Range<u64>, &[u8])) -> Option<u64> {
    let lo = a.0.start.max(b.0.start);
    let hi = a.0.end.min(b.0.end);
    (lo..hi).find(|&x| {
        let at = |r: &(Range<u64>, &[u8])| {
            usize::try_from(x.saturating_sub(r.0.start))
                .ok()
                .and_then(|i| r.1.get(i))
                .copied()
                .unwrap_or(0xFF)
        };
        at(a) != 0xFF && at(b) != 0xFF
    })
}

/// Whether `r` lies inside the union of `areas` (inclusive ends; adjacent areas join: a run may cross from one erase
/// block range into the next).
fn inside(areas: &[(u32, u32)], r: &Range<u64>) -> bool {
    joined(areas)
        .iter()
        .any(|a| u64::from(a.base) <= r.start && r.end <= a.end())
}

fn off(base: u32, addr: u64) -> Option<usize> {
    usize::try_from(addr.checked_sub(u64::from(base))?).ok()
}

fn put(image: &mut [u8], base: u32, addr: u64, bytes: &[u8]) -> bool {
    let Some(o) = off(base, addr) else { return false };
    match image.get_mut(o..o.saturating_add(bytes.len())) {
        Some(dst) if dst.len() == bytes.len() => {
            dst.copy_from_slice(bytes);
            true
        }
        _ => false,
    }
}

/// The hole measured from the run map: the gap between the run that ends at or before `base + 0x2C` and the next.
fn measured_hole(base: u32, runs: &[Range<u32>]) -> Option<Range<u32>> {
    let at = base.checked_add(HOLE_OFFSET)?;
    let mut sorted: Vec<&Range<u32>> = runs.iter().collect();
    sorted.sort_by_key(|r| r.start);
    let before = sorted.iter().filter(|r| r.end <= at).map(|r| r.end).max()?;
    let after = sorted.iter().filter(|r| r.start >= at).map(|r| r.start).min()?;
    (before == at).then_some(at..after)
}

/// Builds the die of `spec`.
///
/// # Errors
/// [`AssemblyRefused`] when a required check fails.
pub fn assemble(spec: &DieSpec<'_>) -> Result<Die, AssemblyRefused> {
    let mut c = Checks(Vec::new());
    let base = spec.base;
    let plain = spec.mcu.plain;
    let geom = PmmGeometry::from_image(plain).ok();

    // `size`: the size
    let placed_end = {
        let mut end = u64::from(base).saturating_add(plain.len() as u64);
        if let Some(w) = &spec.window {
            end = end.max(u64::from(w.base).saturating_add(w.bytes.len() as u64));
        }
        if let Some(p) = spec.pmm {
            end = end.max(u64::from(p.base).saturating_add(p.flat.len() as u64));
        }
        for (a, b) in spec.blobs {
            end = end.max(u64::from(*a).saturating_add(b.len() as u64));
        }
        end
    };
    // an image names every flash it may be fitted with: the page table sizes the die where they all end at one address,
    // as in every image read of a phone without an application engine (one to four flashes each [C:run]). Such an
    // engine's modem names flashes of 8 and of 4 MiB [C:run], and the table does not say which is fitted
    let ends: Vec<u64> = geom
        .iter()
        .flat_map(|g| (0..g.devices.len()).filter_map(|d| g.end_of(d)))
        .collect();
    let differ = ends.iter().any(|e| Some(e) != ends.first());
    let auto = ends.first().copied().filter(|_| !differ);
    // no such size: the containers' erase areas, rounded up to a power of two from the base
    let by_areas = || {
        let areas: Vec<(u32, u32)> = spec
            .mcu
            .erase_areas
            .unwrap_or_default()
            .iter()
            .chain(spec.window.and_then(|w| w.erase_areas).unwrap_or_default())
            .copied()
            .collect();
        die_bytes(&joined(&areas), base)
    };
    let (size, basis) = match (spec.size, auto) {
        (DieSize::Explicit(n), _) => (Some(u64::from(n)), SizeBasis::Explicit),
        (DieSize::Auto, Some(end)) => (end.checked_sub(u64::from(base)), SizeBasis::PmmPageTable),
        (DieSize::Auto, None) => match by_areas() {
            Some(n) => (Some(n), SizeBasis::Areas),
            None => (None, SizeBasis::PmmPageTable),
        },
    };
    let covers = size.is_some_and(|s| u64::from(base).saturating_add(s) >= placed_end);
    let size_detail = match (size, basis) {
        (Some(s), SizeBasis::PmmPageTable) => {
            format!("{s} B at base 0x{base:08X}: device 0's highest page end in the PMM page table")
        }
        (Some(s), SizeBasis::Areas) => format!(
            "{s} B at base 0x{base:08X}: {}; the power of two that holds the containers' erase areas",
            if differ {
                "the image names flashes of different sizes"
            } else {
                "no PMM page table"
            }
        ),
        (Some(s), SizeBasis::Explicit) => format!(
            "{s} B at base 0x{base:08X}, explicit{}",
            auto.and_then(|e| e.checked_sub(u64::from(base)))
                .filter(|a| *a != s)
                .map(|a| format!(" (the PMM page table says {a} B)"))
                .unwrap_or_default()
        ),
        (None, _) if differ => String::from("the image names flashes of different sizes: give the size"),
        (None, _) => String::from("no PMM page table to size the die by: give the size"),
    };
    c.add(Check::Size, Some(size.is_some() && covers), size_detail);
    // an unsized die is still assembled over what is placed, so the other checks judge their own faults
    let size = if covers {
        size.and_then(|s| usize::try_from(s).ok()).unwrap_or(0)
    } else {
        usize::try_from(placed_end.saturating_sub(u64::from(base))).unwrap_or(0)
    };
    let mut image = alloc::vec![0xFFu8; size];
    let mut placed: Vec<Placed<'_>> = Vec::new();

    // the MCU: its runs, or the whole plaintext
    let mcu_ranges: Vec<Range<u64>> = match spec.mcu.runs {
        Some(runs) => runs.iter().map(|r| u64::from(r.start)..u64::from(r.end)).collect(),
        None => alloc::vec![u64::from(base)..u64::from(base).saturating_add(plain.len() as u64)],
    };
    let mut mcu_placed = Vec::new();
    for r in &mcu_ranges {
        let src = off(base, r.start)
            .zip(off(base, r.end))
            .and_then(|(s, e)| plain.get(s..e))
            .unwrap_or_default();
        let _ = put(&mut image, base, r.start, src);
        mcu_placed.push((r.clone(), src));
    }
    placed.push(Placed {
        name: "the MCU",
        ranges: mcu_placed,
    });

    // `erase-areas`: the erase areas
    let dc02 = match spec.mcu.erase_areas {
        None => (
            false,
            String::from("no erase-area source: the MCU's container (C8) or a layout is needed"),
        ),
        Some(areas) => {
            let mcu_out = mcu_ranges.iter().filter(|r| !inside(areas, r)).count();
            let win_out = spec.window.as_ref().map(|w| {
                let r = u64::from(w.base)..u64::from(w.base).saturating_add(w.bytes.len() as u64);
                w.erase_areas.is_some_and(|a| inside(a, &r))
            });
            let ok = mcu_out == 0 && win_out != Some(false);
            (
                ok,
                format!(
                    "{}; {} outside them; the window {}",
                    count(areas.len(), "MCU area"),
                    count(mcu_out, "MCU run"),
                    match win_out {
                        None => "absent",
                        Some(true) => "inside its container's areas",
                        Some(false) => "outside its container's areas (or they are unknown)",
                    }
                ),
            )
        }
    };
    c.add(Check::EraseAreas, Some(dc02.0), dc02.1);

    // `plaintext-guard`, `entry`: the plaintext guard and the entry
    let hdr = McuHeader::parse(plain);
    c.0.push(checks::guard(hdr.as_ref()));

    // the window
    let mut dc07: Option<(bool, String)> = None;
    if let Some(w) = &spec.window {
        let r = u64::from(w.base)..u64::from(w.base).saturating_add(w.bytes.len() as u64);
        let _ = put(&mut image, base, r.start, w.bytes);
        placed.push(Placed {
            name: "the window",
            ranges: alloc::vec![(r, w.bytes)],
        });
        let magic_ok = checks::window_magic(w.bytes);
        let at_ppm_base = hdr.is_some_and(|h| h.ppm_base() == w.base);
        dc07 = Some((
            magic_ok && at_ppm_base,
            format!(
                "{} window of {} B at 0x{:08X}{}{}",
                match w.mode {
                    WindowMode::Ppm => "a PPM",
                    WindowMode::Ucp => "a UCP",
                },
                w.bytes.len(),
                w.base,
                if magic_ok { "" } else { ", not starting PPM\\0/PPMV" },
                if at_ppm_base {
                    ", the MCU's +0x8C"
                } else {
                    ", not the MCU's +0x8C"
                }
            ),
        ));
    }

    // the PMM: its pages, at their page-table addresses
    let mut dc09 = (true, String::from("no PMM laid"));
    if let Some(p) = spec.pmm {
        let table: Vec<u32> = geom
            .as_ref()
            .and_then(|g| {
                g.devices
                    .first()
                    .map(|d| g.pages.iter().take(d.n_pages).copied().collect())
            })
            .unwrap_or_default();
        let mut ranges = Vec::new();
        let mut off_table = 0usize;
        for page in &p.pages {
            let r = u64::from(page.addr)..u64::from(page.addr).saturating_add(u64::from(page.sector));
            if !table.contains(&page.addr) {
                off_table = off_table.saturating_add(1);
            }
            let src = page
                .addr
                .checked_sub(p.base)
                .and_then(|o| usize::try_from(o).ok())
                .and_then(|o| p.flat.get(o..o.saturating_add(page.sector as usize)))
                .unwrap_or_default();
            let _ = put(&mut image, base, r.start, src);
            ranges.push((r, src));
        }
        placed.push(Placed {
            name: "the PMM",
            ranges,
        });
        dc09 = (
            off_table == 0 && !table.is_empty(),
            format!(
                "{}, {}; {} off device 0's page table",
                count(p.pages.len(), "page"),
                count(p.records.len(), "record"),
                count(off_table, "page")
            ),
        );
    }

    // `unit-data` and the hole's unit data
    let supplied = spec.unit.faid.is_some() || spec.unit.pm208.is_some();
    let unit_ok = !supplied || spec.unit.allow;
    let mut unit_ranges = Vec::new();
    if supplied && spec.unit.allow {
        for (at, len, v) in [
            (HOLE_OFFSET, FAID_LEN, spec.unit.faid),
            (PM208_OFFSET, PM208_LEN, spec.unit.pm208),
        ] {
            if let Some(v) = v {
                let a = u64::from(base).saturating_add(u64::from(at));
                let n = v.len().min(len as usize);
                let bytes = v.get(..n).unwrap_or_default();
                let _ = put(&mut image, base, a, bytes);
                unit_ranges.push((a..a.saturating_add(n as u64), bytes));
            }
        }
        placed.push(Placed {
            name: "the unit data",
            ranges: unit_ranges,
        });
    }

    // `overlap`: overlaps in non-FF bytes (each component against the bytes of the ones before it)
    let mut overlap: Option<String> = None;
    for (i, a) in placed.iter().enumerate() {
        for b in placed.iter().skip(i.saturating_add(1)) {
            for ra in &a.ranges {
                for rb in &b.ranges {
                    if overlap.is_none()
                        && let Some(x) = clash(ra, rb)
                    {
                        overlap = Some(format!("{} and {} both program 0x{x:08X}", a.name, b.name));
                    }
                }
            }
        }
    }
    // blobs: only into erased bytes
    for (a, bytes) in spec.blobs {
        let r = u64::from(*a)..u64::from(*a).saturating_add(bytes.len() as u64);
        let erased = off(base, r.start)
            .zip(off(base, r.end))
            .and_then(|(s, e)| image.get(s..e))
            .is_some_and(|d| d.iter().all(|b| *b == 0xFF));
        if !erased && overlap.is_none() {
            overlap = Some(format!("a blob at 0x{a:08X} over programmed bytes"));
        }
        if erased {
            let _ = put(&mut image, base, r.start, bytes);
        }
    }
    c.add(
        Check::Overlap,
        Some(overlap.is_none()),
        overlap.unwrap_or_else(|| format!("{}, no overlap", count(placed.len(), "component"))),
    );

    // `hole`: the hole, measured
    let hole = match spec.mcu.runs.and_then(|r| measured_hole(base, r)) {
        None => (
            false,
            String::from("the hole cannot be measured: no run map (a flat image loses it)"),
        ),
        Some(h) => {
            let bytes = off(base, u64::from(h.start))
                .zip(off(base, u64::from(h.end)))
                .and_then(|(s, e)| image.get(s..e));
            let blank = bytes.is_some_and(|b| b.iter().all(|x| *x == 0xFF));
            (
                blank || (supplied && spec.unit.allow),
                format!(
                    "measured 0x{:08X}+{} ({} the design's +0x2C+56){}",
                    h.start,
                    h.end.saturating_sub(h.start),
                    if h.start == base.saturating_add(HOLE_OFFSET) && h.end.saturating_sub(h.start) == HOLE_LEN {
                        "="
                    } else {
                        "!="
                    },
                    if blank { ", all 0xFF" } else { ", programmed" }
                ),
            )
        }
    };
    c.add(Check::Hole, Some(hole.0), hole.1);

    // `checksum`: the checksum over the span, on the die
    c.0.push(checks::checksum(image.get(..plain.len()).unwrap_or(plain), base));
    c.0.push(checks::entry(entry_decode(plain, base, EntryRule::DCT4)));
    match dc07 {
        Some((ok, d)) => c.add(Check::Window, Some(ok), d),
        None => c.add(Check::Window, None, String::from("no window")),
    }
    c.add(Check::Pages, Some(dc09.0), dc09.1);
    c.add(
        Check::UnitData,
        Some(unit_ok),
        String::from(match (supplied, spec.unit.allow) {
            (false, _) => "no unit data: the hole stays 0xFF",
            (true, true) => "unit data supplied and allowed",
            (true, false) => "unit data supplied without the allow flag",
        }),
    );

    // `pairing` (advisory): the MCU's identity against the PPM banner, its lines split at `\n` in `+0x04..+0x28`, each
    // cut at its first NUL or 0xFF
    let banner = spec.window.as_ref().filter(|w| w.mode == WindowMode::Ppm).map(|w| {
        let lines: Vec<&[u8]> = w
            .bytes
            .get(4..0x28)
            .unwrap_or_default()
            .split(|b| *b == b'\n')
            .collect();
        let field = |i: usize| -> String {
            lines
                .get(i)
                .map(|f| {
                    f.iter()
                        .take_while(|b| **b != 0 && **b != 0xFF)
                        .map(|b| char::from(*b))
                        .collect()
                })
                .unwrap_or_default()
        };
        [field(0), field(1), field(2)]
    });
    let span = mcu_span(plain, base);
    let mcu = banner.as_ref().and_then(|_| identify(span.slice(plain), base).ok());
    c.0.push(checks::pairing(banner.as_ref(), mcu.as_ref()));
    c.add(
        Check::Span,
        Some((span.bytes as usize) < size),
        format!("the MCU span is {} B of a {size} B die", span.bytes),
    );

    let checks = c.0;
    if checks.iter().any(|k| k.required && k.verdict == Verdict::Fail) {
        return Err(AssemblyRefused { checks });
    }
    let sha = sha256(&image);
    Ok(Die {
        image,
        base,
        size_basis: basis,
        checks,
        sha256: sha,
    })
}

#[cfg(test)]
mod tests {
    use super::measured_hole;

    #[test]
    fn the_hole_is_measured_from_the_runs() {
        let runs = [0x0100_0000..0x0100_002C, 0x0100_0064..0x0100_4000];
        assert_eq!(measured_hole(0x0100_0000, &runs), Some(0x0100_002C..0x0100_0064));
        let whole = [0x0100_0000..0x0100_4000, 0x0100_4000..0x0100_8000];
        assert_eq!(measured_hole(0x0100_0000, &whole), None);
    }
}
