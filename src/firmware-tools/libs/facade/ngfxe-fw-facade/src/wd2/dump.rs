// SPDX-License-Identifier: MPL-2.0

//! A WD2 ROM dump ([`super::is_dump`]: the core ROM's virtual space as a running phone reads it) compared with the
//! flash its build lays ([`super::lay`]), read as the laid core's boot memory map reads it ([`compare`]). Each run where
//! the two differ is of one kind ([`Kind`]):
//!
//! - [`Kind::Alias`]: a page of the span from the window's start to the ROM's root directory list that holds the flash
//!   the map lays `alias` bytes further on: the running phone's view of that span ([`ALIAS`]);
//! - [`Kind::FaidArea`]: the boot block's FAID area ([`FAID_AREA`]), which no file writes and a laid flash leaves blank;
//! - [`Kind::Unerased`]: flash no record writes and no erase area clears, which keeps what it held before;
//! - [`Kind::Differs`]: the rest, which neither the dump nor the build explains.
//!
//! | Fact | Evidence |
//! |---|---|
//! | A running 7610 reads its ROM from `iRomBase + 0xA000` to the Symbian ROM's start at the flash `0x500000` on | \[C:hw: the page tables of a 7610 on 4.0421.4, to `0x50308000`, report 2026-12-11; R: two dumps of the 7610 on 6.0522.0 and 7.0642.0ch, each equal to its build laid `0x500000` on as far as its root directory list, `0x50309000`\] |
//! | Eight dumps of six WD2 phones hold the same view: `[0x5000A000, 0x50100000)` equal to their own bytes `0x500000` on | \[R: the dumps; D: the 7610's view, read on its siblings\] |
//! | The boot block's `0x12C`–`0x163` holds bytes no file writes, though the core's first erase area covers it | \[R: nine dumps, each holding data there; C:fw: no core's or variant's record writes it\] |
//! | Those 56 bytes are the FAID area of DCT-4's MCU header at `0x0100002C` moved to flash 0: the FAID, its check and count bytes, a 40-byte block (DCT-4's PM-208 mirror) and 2 spare bytes. A laid flash leaves it `0xFF`, as a DCT-4 die does | \[R: TriX names `0x12C` the FAID's base on phones whose flash starts at 0; D: the fields' boundaries, read across nine WD2 dumps, are DCT-4's\] |
//! | Flash outside every erase area keeps its older bytes: a 7610 dumped on 6.0522.0 holds data at flash `0x2880000`–`0x28FFFFF`, where its build lays nothing and erases nothing | \[R: one dump; C:fw: the build's erase areas\] |

use std::ops::Range;

use ngfxe_bytes::{Extent, ReadAt};
use ngfxe_fmt_symbian::format::LAYOUT_HEAD;
use ngfxe_fmt_symbian::rom::RomHeader;
use ngfxe_fw_core::Error;
use ngfxe_fw_mcu::wd2::{self, BootMap};

use super::{BOOT, FILL, Laid, bytes_at, is_dump};

/// How far on a running WD2 phone reads the span from its window's start to its root directory list: the flash
/// `0x500000` on from what its boot memory map lays there \[C:hw; R: see the module's facts\].
pub const ALIAS: u32 = 0x50_0000;

/// The boot block's FAID area, in flash: the bytes no core or variant writes, which a phone holds its own data in and a
/// laid flash leaves blank (`0xFF`).
pub const FAID_AREA: Range<u64> = 0x12C..0x164;

/// The unit a dump is compared in: a page of the phone's MMU, which an alias maps whole.
const PAGE: u32 = 0x1000;

/// What a run of a dump that differs from its build laid is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The span below the root directory list, as the running phone reads it: the flash `alias` bytes further on.
    Alias,
    /// The boot block's FAID area, which a laid flash leaves blank: the phone's own bytes, no mismatch.
    FaidArea,
    /// Flash the build neither writes nor erases.
    Unerased,
    /// Unexplained.
    Differs,
}

impl core::fmt::Display for Kind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Alias => "the window's span as the phone reads it",
            Self::FaidArea => "FAID area, left blank",
            Self::Unerased => "flash the build leaves alone",
            Self::Differs => "unexplained",
        })
    }
}

/// A run of a dump that differs from its build laid, all of one kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Its virtual addresses.
    pub virt: Range<u32>,
    /// The flash the boot memory map reads them from.
    pub flash: Range<u64>,
    /// What it is.
    pub kind: Kind,
}

impl Run {
    /// Its length in bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.flash.end.saturating_sub(self.flash.start)
    }

    /// Whether it is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A dump compared with its build laid ([`compare`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The dump's bytes: its `iRomSize`.
    pub len: u64,
    /// The bytes it holds as the laid flash does through the boot memory map.
    pub same: u64,
    /// The runs that differ, in virtual order, neighbours of one kind joined.
    pub runs: Vec<Run>,
}

impl Comparison {
    /// The bytes of the runs of `kind`.
    #[must_use]
    pub fn bytes(&self, kind: Kind) -> u64 {
        self.runs
            .iter()
            .filter(|r| r.kind == kind)
            .map(Run::len)
            .fold(0, u64::saturating_add)
    }

    /// Whether every byte is explained: the same, or in a run of a kind other than [`Kind::Differs`].
    #[must_use]
    pub fn explained(&self) -> bool {
        self.runs.iter().all(|r| r.kind != Kind::Differs)
    }
}

/// `dump`, a WD2 ROM dump ([`is_dump`]), compared with `laid`, the build it was dumped from (its core and variant laid):
/// every byte from `iRomBase` read from the flash the laid core's boot memory map lays it in, every differing run named
/// ([`Kind`]). `alias` is how far on the running phone reads the span from the window's start to the root directory list
/// ([`ALIAS`]); a page of it that holds the flash that far on is that view.
///
/// # Errors
/// [`Error::InvalidArg`]: `dump` is no WD2 ROM dump, `laid` carries no one boot memory map, or its map places no flash
/// under part of the dump. What reading either fails with; a buffer the host cannot hold ([`Error::NoMem`]).
pub fn compare(laid: &Laid, dump: &dyn ReadAt, alias: u32) -> Result<Comparison, Error> {
    let len = dump.len();
    let head = bytes_at(dump, 0, len.min(LAYOUT_HEAD as u64))?;
    let h = RomHeader::parse(&head)
        .filter(|_| is_dump(&head, len))
        .ok_or(Error::InvalidArg {
            what: "a WD2 ROM dump: a core ROM's virtual space from iRomBase, iRomSize bytes",
        })?;
    let flash: &dyn ReadAt = &*laid.flash;
    let boot = bytes_at(flash, 0, BOOT.min(flash.len()))?;
    let mut maps = wd2::boot_maps(&boot);
    let map = match (maps.pop(), maps.is_empty()) {
        (Some(m), true) => m,
        _ => {
            return Err(Error::InvalidArg {
                what: "a WD2 core laid with one boot memory map",
            });
        }
    };
    let placed = u32::try_from(len.saturating_sub(1))
        .ok()
        .and_then(|n| h.base.checked_add(n))
        .and_then(|last| map.rom_pieces(h.base, last))
        .ok_or(Error::InvalidArg {
            what: "a dump whose every byte the laid core's boot memory map places in flash",
        })?;
    let span = h.base.saturating_add(laid.window.start)..h.root_list;
    let mut out = Comparison {
        len,
        ..Comparison::default()
    };
    let mut at = Extents::default();
    for (virt, range) in placed {
        let (mut v, mut f) = (virt, range.start);
        while f < range.end {
            let to_page = PAGE.saturating_sub(v % PAGE);
            let n = u64::from(to_page).min(range.end.saturating_sub(f));
            let size = u32::try_from(n).map_err(|_| Error::Internal)?;
            let d = bytes_at(dump, u64::from(v.saturating_sub(h.base)), n)?;
            let l = flash_at(flash, f, n)?;
            if d == l {
                out.same = out.same.saturating_add(n);
            } else if v >= span.start
                && v.saturating_add(size) <= span.end
                && aliased(&map, flash, v, n, alias)?.is_some_and(|a| a == d)
            {
                push(&mut out.runs, v, f, n, Kind::Alias);
            } else {
                differing(&mut out, laid, &mut at, (v, f), &d, &l);
            }
            v = v.saturating_add(size);
            f = f.saturating_add(n);
        }
    }
    Ok(out)
}

/// The differing page `d` (the dump's, from `v`) against `l` (the laid flash's, from `f`): the FAID area's part and
/// the flash the build leaves alone each a run where any of its bytes differs, every other byte compared alone.
fn differing(out: &mut Comparison, laid: &Laid, at: &mut Extents, (v, f): (u32, u64), d: &[u8], l: &[u8]) {
    let mut i = 0usize;
    while i < d.len() {
        let here = f.saturating_add(i as u64);
        let kind = class(laid, at, here);
        let mut j = i.saturating_add(1);
        while j < d.len() && class(laid, at, f.saturating_add(j as u64)) == kind {
            j = j.saturating_add(1);
        }
        let (dd, ll) = (d.get(i..j).unwrap_or_default(), l.get(i..j).unwrap_or_default());
        let vi = v.saturating_add(u32::try_from(i).unwrap_or(u32::MAX));
        match kind {
            Kind::FaidArea | Kind::Unerased if dd != ll => {
                push(&mut out.runs, vi, here, j.saturating_sub(i) as u64, kind)
            }
            Kind::FaidArea | Kind::Unerased => out.same = out.same.saturating_add(j.saturating_sub(i) as u64),
            _ => {
                for (k, (a, b)) in dd.iter().zip(ll).enumerate() {
                    if a == b {
                        out.same = out.same.saturating_add(1);
                    } else {
                        let vk = vi.saturating_add(u32::try_from(k).unwrap_or(u32::MAX));
                        push(&mut out.runs, vk, here.saturating_add(k as u64), 1, Kind::Differs);
                    }
                }
            }
        }
        i = j;
    }
}

/// What a differing byte at flash `f` may be: the FAID area's, flash the build leaves alone ([`Kind::Unerased`]),
/// or neither ([`Kind::Differs`]).
fn class(laid: &Laid, at: &mut Extents, f: u64) -> Kind {
    if FAID_AREA.contains(&f) {
        Kind::FaidArea
    } else if at.hole(&*laid.flash, f) && !laid.erased.iter().any(|r| r.contains(&f)) {
        Kind::Unerased
    } else {
        Kind::Differs
    }
}

/// The laid flash's last extent asked of: whether flash `f` is a hole, asked once a run.
#[derive(Default)]
struct Extents {
    /// The run, and whether it is a hole.
    last: Option<(Range<u64>, bool)>,
}

impl Extents {
    /// Whether no record writes `f`: a hole, or past the laid flash's end.
    fn hole(&mut self, flash: &dyn ReadAt, f: u64) -> bool {
        if let Some((r, hole)) = &self.last
            && r.contains(&f)
        {
            return *hole;
        }
        let (end, hole) = if f >= flash.len() {
            (u64::MAX, true)
        } else {
            match flash.extent_at(f) {
                Extent::Hole { end, .. } => (end, true),
                Extent::Data { end } => (end, false),
            }
        };
        self.last = Some((f..end.max(f.saturating_add(1)), hole));
        hole
    }
}

/// `n` bytes of the laid flash from `f`, erased past its end (where neither file writes or erases).
fn flash_at(flash: &dyn ReadAt, f: u64, n: u64) -> Result<Vec<u8>, Error> {
    let within = flash.len().saturating_sub(f).min(n);
    let mut v = bytes_at(flash, f, within)?;
    v.resize(usize::try_from(n).map_err(|_| Error::NoMem { wanted: n })?, FILL);
    Ok(v)
}

/// The `n` bytes the map lays at virtual `v + alias`, from the laid flash; `None` where the map lays nothing there.
fn aliased(map: &BootMap, flash: &dyn ReadAt, v: u32, n: u64, alias: u32) -> Result<Option<Vec<u8>>, Error> {
    let Some(first) = v.checked_add(alias) else {
        return Ok(None);
    };
    let last = u32::try_from(n.saturating_sub(1))
        .ok()
        .and_then(|k| first.checked_add(k));
    let Some(ranges) = last.and_then(|last| map.rom_flash(first, last)) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for r in ranges {
        out.extend(flash_at(flash, r.start, r.end.saturating_sub(r.start))?);
    }
    Ok(Some(out))
}

/// `runs` with `n` bytes of `kind` at virtual `v`, flash `f`: joined to the last run where both follow on from it.
fn push(runs: &mut Vec<Run>, v: u32, f: u64, n: u64, kind: Kind) {
    let size = u32::try_from(n).unwrap_or(u32::MAX);
    if let Some(last) = runs.last_mut()
        && last.kind == kind
        && last.virt.end == v
        && last.flash.end == f
    {
        last.virt.end = v.saturating_add(size);
        last.flash.end = f.saturating_add(n);
        return;
    }
    runs.push(Run {
        virt: v..v.saturating_add(size),
        flash: f..f.saturating_add(n),
        kind,
    });
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests;
