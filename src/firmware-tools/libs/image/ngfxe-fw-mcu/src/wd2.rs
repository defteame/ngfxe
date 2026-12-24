// SPDX-License-Identifier: MPL-2.0

//! WD2 cores (UPP_WD2, Symbian OS on EKA1): the ROM as the boot reads it, from the plaintext boot block below the
//! cipher window: the boot memory maps, the ROM's virtual space each lays out, and Nokia's ROM digests, which the boot
//! checks before it starts the kernel. One reading for a decrypt's oracle ([`crate::verify::rom_digest`]) and for a
//! laid core.
//!
//! | Fact | Where | Evidence |
//! |---|---|---|
//! | the boot memory maps | in the boot code: one at `0x64C` on the 7610's, 3230's and 6260's cores, two from `0x64C` on the 6600's, three from `0x42C` on the 3650's and from `0x638` on the N-Gage QD's; each a count, an id and that many rows of four little-endian words `(physical base, size, attributes, 0)`, then a zero word | \[C:fw\] |
//! | a row's kind | the attribute word's low five bits: 1 flash, 2 RAM, 3 a device | \[C:fw\] the rows; \[D\] the kinds, by what lies at each row's base (the NOR dies, SDRAM, the register pages) |
//! | the ROM's virtual space | a map's flash rows laid end to end in table order from `0x50000000`, the EKA1 header's `iRomBase`: the boot turns a ROM offset into a flash address by walking them so. The 7610's map is the identity onto its two dies (`0x50000000` on die 0, `0x51000000` on die 1); the 6600's and the 3650's lay their dies out of order | \[C:fw\] the boot code's walk; \[D\] every ROM file address, extension base and digest range agrees |
//! | the digest table | `0x8F00`: entry 0 (the variant's extension ROM; all ones in a core alone), entry 1 at `0x8F18` (the core ROM, from `0x50009000`); each the first and the last virtual address of its range (`u32le`), then 16 bytes of MD5 | \[C:fw\] |
//! | the digest | the MD5 of the range as the CPU reads it: through the map, the window deciphered, flash no record writes reading `FF`. The boot skips an entry whose two words are all ones and hangs on a mismatch, before the kernel or the cellular software runs | \[C:fw\] the boot code; \[C:run\] `ngfxe-fw census` over the library's WD2 shelves: the core entry matches on 110 of 124 distinct cores, every one but the 7650's 14, which hold zeros at `0x8F00` (no table) |
//!
//! Which map the boot takes is the board's: it selects by an id a helper returns (1 on these boards); how it tells
//! apart two maps of one id, as the 6600's and the 3650's cores carry, is \[U\]. So an entry is read under each map
//! that places it within the core, and it matches when one reading gives its digest; a false map read from the code
//! can only add a reading that does not match.
//!
//! The maps are found by their form, at every word offset of the boot block from `0x200` to the digest table: a count
//! of [`MIN_ROWS`] to [`MAX_ROWS`], an id, then that many rows whose base and size are whole 4 KiB pages, the size not
//! zero, the kind 1, 2 or 3, the attributes' top byte not zero and the fourth word zero; a map holds a flash row. The
//! first map of a run is taken and the scan goes on past its rows.
//!
//! A listing of the ROM (not a proof) reads it under one map ([`rom_map`]): the first that places the core entry within
//! the flash it is given, else the first. Its pieces ([`BootMap::rom_pieces`]) carry each flash range's virtual start,
//! so a walk of the ROM's directories reads die 1 where the CPU does: the 7610's virtual `0x51000000` at flash
//! `0x02000000` \[C:fw: the boot map's rows\].
//!
//! The DSP program a core carries, and how its DSP boots it, is [`dsp`]'s.

pub mod dsp;

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;
use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_digest::{CodeId, Md5, sha256};

/// The ROM's first virtual address: the EKA1 header's `iRomBase` on every WD2 core read \[C:fw\].
pub const ROM_BASE: u32 = 0x5000_0000;
/// The digest table's flash address: entry 0 here, entry 1 [`ENTRY_LEN`] above \[C:fw\].
pub const DIGESTS_AT: usize = 0x8F00;
/// One entry: the first and the last virtual address of its range, then its MD5.
pub const ENTRY_LEN: usize = 0x18;
/// The table's entries.
const ENTRIES: u8 = 2;
/// Entry 0: the variant's extension ROM, exactly its written range; all ones in a core alone \[C:run: 119 of 119
/// distinct variants\].
pub const EXTENSION_ENTRY: u8 = 0;
/// Entry 1: the core ROM, from `0x50009000` \[C:run: 18 of 18 7610 cores\].
pub const CORE_ENTRY: u8 = 1;
/// The boot block read for the maps and the table: through the table's end.
const BOOT_LEN: u64 = 0x8F30;
/// Where the scan for the maps starts: the ROM header and Nokia's header lie below.
const SCAN_FROM: usize = 0x200;
/// The fewest rows a map has: the maps read have 14 to 19 \[C:fw\]; the census's probe asks 8 too.
pub const MIN_ROWS: u32 = 8;
/// The most rows a map is read with.
pub const MAX_ROWS: u32 = 64;
/// The most maps read: the cores read carry one to three \[C:fw\].
pub const MAX_MAPS: usize = 8;
/// The most bytes an entry's range is read over: 256 MiB, eight times the most flash a WD2 board's ROM is laid in (the
/// 7610's two 16 MiB dies, the 6600's four 8 MiB ones) \[S\].
pub const MAX_RANGE: u64 = 0x1000_0000;
/// A row: four words.
const ROW_LEN: usize = 16;
/// The bytes hashed at a time.
const CHUNK: usize = 1 << 20;

/// What a map row maps, by its attribute word's low five bits \[C:fw: the values; D: their meanings\].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    /// Flash (1): the rows the ROM's virtual space is laid from.
    Flash,
    /// RAM (2): SDRAM.
    Ram,
    /// A device (3): the register pages and the device windows.
    Device,
}

/// One row of a boot memory map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    /// The physical base.
    pub base: u32,
    /// The size in bytes, whole 4 KiB pages.
    pub size: u32,
    /// What it maps.
    pub kind: RowKind,
    /// The attribute word whole: the kind in its low five bits, flags above them \[S\].
    pub attributes: u32,
}

/// A boot memory map: the physical regions the boot maps, the ROM among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootMap {
    /// The flash address of its count.
    pub at: u32,
    /// Its id, which the boot selects a map by.
    pub id: u32,
    /// Its rows, in table order.
    pub rows: Vec<Row>,
}

impl BootMap {
    /// The flash ranges the ROM's virtual range `first..=last` reads under this map, in the order the CPU reads them
    /// (the flash rows laid end to end from [`ROM_BASE`]; neighbours joined). `None` for a range that starts below
    /// [`ROM_BASE`], is reversed, or runs past the flash rows.
    #[must_use]
    pub fn rom_flash(&self, first: u32, last: u32) -> Option<Vec<Range<u64>>> {
        let (first, end) = (u64::from(first), u64::from(last).checked_add(1)?);
        if first < u64::from(ROM_BASE) || end <= first {
            return None;
        }
        let mut out: Vec<Range<u64>> = Vec::new();
        let mut row_virt = u64::from(ROM_BASE);
        for r in self.rows.iter().filter(|r| r.kind == RowKind::Flash) {
            let next = row_virt.checked_add(u64::from(r.size))?;
            let (a, z) = (first.max(row_virt), end.min(next));
            if a < z {
                let from = u64::from(r.base).checked_add(a.checked_sub(row_virt)?)?;
                let to = u64::from(r.base).checked_add(z.checked_sub(row_virt)?)?;
                match out.last_mut() {
                    Some(prev) if prev.end == from => prev.end = to,
                    _ => out.push(from..to),
                }
            }
            row_virt = next;
            if row_virt >= end {
                return Some(out);
            }
        }
        None
    }

    /// [`BootMap::rom_flash`] with each flash range's virtual start: `(virtual address, flash range)`, in the order the
    /// CPU reads them. `None` as [`BootMap::rom_flash`].
    #[must_use]
    pub fn rom_pieces(&self, first: u32, last: u32) -> Option<Vec<(u32, Range<u64>)>> {
        let mut virt = u64::from(first);
        let mut out = Vec::new();
        for r in self.rom_flash(first, last)? {
            let n = r.end.checked_sub(r.start)?;
            out.push((u32::try_from(virt).ok()?, r));
            virt = virt.checked_add(n)?;
        }
        Some(out)
    }

    /// The bytes its flash rows hold, laid end to end: the ROM's virtual space under this map.
    #[must_use]
    pub fn rom_len(&self) -> u64 {
        self.rows
            .iter()
            .filter(|r| r.kind == RowKind::Flash)
            .map(|r| u64::from(r.size))
            .fold(0, u64::saturating_add)
    }
}

/// The map the ROM is listed under, for flash of `len` bytes from address 0 whose first bytes are `boot`: the first of
/// [`boot_maps`] that places the digest table's core entry within it, else the first map; `None` without one.
#[must_use]
pub fn rom_map(boot: &[u8], len: u64) -> Option<BootMap> {
    let maps = boot_maps(boot);
    let core = digests(boot)
        .unwrap_or_default()
        .into_iter()
        .find(|d| d.entry == CORE_ENTRY);
    let placed = core.and_then(|d| {
        maps.iter().position(|m| {
            m.rom_flash(d.first, d.last)
                .is_some_and(|r| r.iter().all(|x| x.end <= len))
        })
    });
    let at = placed.unwrap_or(0);
    maps.into_iter().nth(at)
}

fn row(boot: &[u8], at: usize) -> Option<Row> {
    let word = |i: usize| le_u32(boot, at.checked_add(i.checked_mul(4)?)?);
    let (base, size, attributes, zero) = (word(0)?, word(1)?, word(2)?, word(3)?);
    let kind = match attributes & 0x1F {
        1 => RowKind::Flash,
        2 => RowKind::Ram,
        3 => RowKind::Device,
        _ => return None,
    };
    let ok = base & 0xFFF == 0 && size & 0xFFF == 0 && size != 0 && attributes >> 24 != 0 && zero == 0;
    ok.then_some(Row {
        base,
        size,
        kind,
        attributes,
    })
}

/// The map whose count lies at `at`, and the offset past its rows; its rows end by `end`.
fn map_at(boot: &[u8], at: usize, end: usize) -> Option<(BootMap, usize)> {
    let count = le_u32(boot, at)?;
    if !(MIN_ROWS..=MAX_ROWS).contains(&count) {
        return None;
    }
    let id = le_u32(boot, at.checked_add(4)?)?;
    let mut rows = Vec::new();
    let mut o = at.checked_add(8)?;
    for _ in 0..count {
        if o.checked_add(ROW_LEN)? > end {
            return None;
        }
        rows.push(row(boot, o)?);
        o = o.checked_add(ROW_LEN)?;
    }
    if !rows.iter().any(|r| r.kind == RowKind::Flash) {
        return None;
    }
    let at = u32::try_from(at).ok()?;
    Some((BootMap { at, id, rows }, o))
}

/// The boot memory maps in `boot` (a core's first bytes, at flash address 0), in the order they lie: the first
/// [`MAX_MAPS`].
#[must_use]
pub fn boot_maps(boot: &[u8]) -> Vec<BootMap> {
    let end = boot.len().min(DIGESTS_AT);
    let mut out = Vec::new();
    let mut at = SCAN_FROM;
    while at.saturating_add(8) <= end && out.len() < MAX_MAPS {
        match map_at(boot, at, end) {
            Some((m, past)) => {
                out.push(m);
                at = past;
            }
            None => at = at.saturating_add(4),
        }
    }
    out
}

/// One entry of the ROM digest table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Digest {
    /// Which: 0, the variant's extension ROM; 1, the core ROM.
    pub entry: u8,
    /// The range's first virtual address.
    pub first: u32,
    /// Its last virtual address (inclusive).
    pub last: u32,
    /// The MD5 of the range as the CPU reads it.
    pub md5: [u8; 16],
}

/// The entries of the digest table in `boot` (a core's first bytes, at flash address 0) that the boot checks: those
/// whose two words are not all ones. `None` when the words are no table: an entry that is not a range from
/// [`ROM_BASE`], or a boot block too short to hold the table.
#[must_use]
pub fn digests(boot: &[u8]) -> Option<Vec<Digest>> {
    let mut out = Vec::new();
    for entry in 0..ENTRIES {
        let at = DIGESTS_AT.checked_add(usize::from(entry).checked_mul(ENTRY_LEN)?)?;
        let (first, last) = (le_u32(boot, at)?, le_u32(boot, at.checked_add(4)?)?);
        if first == u32::MAX && last == u32::MAX {
            continue;
        }
        if first < ROM_BASE || last < first {
            return None;
        }
        let md5 = boot
            .get(at.checked_add(8)?..at.checked_add(ENTRY_LEN)?)?
            .try_into()
            .ok()?;
        out.push(Digest {
            entry,
            first,
            last,
            md5,
        });
    }
    Some(out)
}

/// The start of a die its firmware is known by ([`firmware_id`]): the boot block with the ROM's digests, and code after it.
/// The phone writes far above it.
pub const FIRMWARE_HEAD: usize = 0x1_0000;

/// The identity what a host keeps of a WD2 phone's code goes by: its firmware's, the SHA-256 of the die's first
/// [`FIRMWARE_HEAD`] bytes, which hold the core ROM's digest. `None` for an image without one.
#[must_use]
pub fn firmware_id(image: &[u8]) -> Option<CodeId> {
    let head = image.get(..FIRMWARE_HEAD)?;
    digests(head)?
        .iter()
        .any(|d| d.entry == CORE_ENTRY)
        .then(|| CodeId(sha256(head)))
}

/// How an entry reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Its MD5 matches under a map: the flash ranges that reading covers, in order.
    Matches(Vec<Range<u64>>),
    /// No map that places it gives its MD5.
    Differs,
    /// No map places it within the core: its range runs past every map's flash rows or past the core's end, or is
    /// longer than [`MAX_RANGE`].
    Unplaced,
}

/// An entry and how it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The entry.
    pub digest: Digest,
    /// How it reads.
    pub reading: Reading,
}

/// The MD5 of `core`'s bytes over `ranges`, in order.
///
/// # Errors
/// What reading `core` fails with, a range past its end among them.
pub fn md5_of(core: &dyn ReadAt, ranges: &[Range<u64>]) -> Result<[u8; 16], IoError> {
    let mut h = Md5::new();
    let mut buf = vec![0u8; CHUNK];
    for r in ranges {
        let mut at = r.start;
        while at < r.end {
            let n = usize::try_from(r.end.saturating_sub(at)).map_or(CHUNK, |left| left.min(CHUNK));
            let Some(part) = buf.get_mut(..n) else {
                break;
            };
            core.read_exact_at(at, part)?;
            h.update(part);
            at = at.saturating_add(n as u64);
        }
    }
    Ok(h.finalize())
}

/// Each entry of the digest table of `core` (the core as the CPU reads it, from flash address 0: the window
/// deciphered, a hole reading as its fill), read under each boot memory map that places it within the core, the first
/// that gives its MD5 kept. Empty when the core holds no table.
///
/// # Errors
/// What reading `core` fails with.
pub fn check(core: &dyn ReadAt) -> Result<Vec<Checked>, IoError> {
    let len = core.len();
    let mut boot = vec![0u8; usize::try_from(len.min(BOOT_LEN)).unwrap_or(0)];
    core.read_exact_at(0, &mut boot)?;
    let Some(entries) = digests(&boot) else {
        return Ok(Vec::new());
    };
    let maps = boot_maps(&boot);
    let mut out = Vec::new();
    for digest in entries {
        let mut places: Vec<Vec<Range<u64>>> = Vec::new();
        // a range longer than MAX_RANGE is placed nowhere
        if u64::from(digest.last.saturating_sub(digest.first)) < MAX_RANGE {
            for m in &maps {
                if let Some(r) = m.rom_flash(digest.first, digest.last)
                    && r.iter().all(|x| x.end <= len)
                    && !places.contains(&r)
                {
                    places.push(r);
                }
            }
        }
        let mut reading = if places.is_empty() {
            Reading::Unplaced
        } else {
            Reading::Differs
        };
        for r in places {
            if md5_of(core, &r)? == digest.md5 {
                reading = Reading::Matches(r);
                break;
            }
        }
        out.push(Checked { digest, reading });
    }
    Ok(out)
}

/// A synthetic WD2 core, made in code (no firmware byte), for this module's tests and `verify`'s.
#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
pub(crate) mod tests {
    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};

    use super::{BootMap, Reading, Row, RowKind, boot_maps, check, digests, md5_of, rom_map};

    /// A filler word: ARM's `MOV R0, R0`, as code around the tables.
    const CODE: u32 = 0xE1A0_0000;

    pub(crate) fn put(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// A map of `rows` `(base, size, kind)` with its count and id at `at`, and the zero word after it; the offset past it.
    fn put_map(b: &mut [u8], at: usize, id: u32, rows: &[(u32, u32, u32)]) -> usize {
        put(b, at, rows.len() as u32);
        put(b, at + 4, id);
        let mut o = at + 8;
        for &(base, size, kind) in rows {
            for v in [base, size, 0x3200_0000 | 0x20 | kind, 0] {
                put(b, o, v);
                o += 4;
            }
        }
        put(b, o, 0);
        o + 4
    }

    pub(crate) fn put_entry(b: &mut [u8], entry: usize, first: u32, last: u32, md5: [u8; 16]) {
        let at = 0x8F00 + 0x18 * entry;
        put(b, at, first);
        put(b, at + 4, last);
        b[at + 8..at + 0x18].copy_from_slice(&md5);
    }

    /// A boot block of code words, both entries all ones.
    fn boot() -> Vec<u8> {
        let mut b = vec![0u8; 0x9000];
        for o in (0..0x9000).step_by(4) {
            put(&mut b, o, CODE);
        }
        b[0x8F00..0x8F30].fill(0xFF);
        b
    }

    /// Eight rows: three flash rows out of their flash order, SDRAM and four devices.
    const ROWS: [(u32, u32, u32); 8] = [
        (0x0000_0000, 0x0002_0000, 1),
        (0x0C00_0000, 0x0020_0000, 3),
        (0x0003_0000, 0x0001_0000, 1),
        (0x0A00_0000, 0x0100_0000, 2),
        (0x0002_0000, 0x0001_0000, 1),
        (0x0400_0000, 0x0080_0000, 3),
        (0x0800_0000, 0x0000_1000, 3),
        (0x0C12_0000, 0x0000_1000, 3),
    ];

    #[test]
    fn maps_are_found_by_their_form() {
        let mut b = boot();
        let past = put_map(&mut b, 0x42C, 1, &ROWS);
        put_map(
            &mut b,
            past,
            1,
            &ROWS[..7].iter().chain(&ROWS[4..5]).copied().collect::<Vec<_>>(),
        );
        // seven rows are no map, nor are rows with a fourth word or a kind of 4
        put_map(&mut b, 0x1000, 1, &ROWS[..7]);
        let mut bad = ROWS;
        bad[3].2 = 4;
        put_map(&mut b, 0x2000, 1, &bad);
        let maps = boot_maps(&b);
        assert_eq!(maps.len(), 2, "{maps:?}");
        assert_eq!((maps[0].at, maps[0].id, maps[0].rows.len()), (0x42C, 1, 8));
        assert_eq!((maps[1].at, maps[1].rows.len()), (past as u32, 8));
        assert_eq!(
            maps[0].rows[3],
            Row {
                base: 0x0A00_0000,
                size: 0x0100_0000,
                kind: RowKind::Ram,
                attributes: 0x3200_0022
            }
        );
        let mut four = boot();
        put_map(&mut four, 0x64C, 1, &ROWS);
        put(&mut four, 0x64C + 8 + 16 * 2 + 12, 1);
        assert!(boot_maps(&four).is_empty(), "a row's fourth word is zero");
        let mut ram_only = boot();
        let rows: Vec<_> = ROWS.iter().map(|&(b, s, _)| (b, s, 2)).collect();
        put_map(&mut ram_only, 0x64C, 1, &rows);
        assert!(boot_maps(&ram_only).is_empty(), "a map holds a flash row");
        // a run of nine maps: the first eight are read
        let mut nine = boot();
        let mut at = 0x400;
        for id in 0..9 {
            at = put_map(&mut nine, at, id, &ROWS);
        }
        let maps = boot_maps(&nine);
        assert_eq!(
            maps.iter().map(|m| m.id).collect::<Vec<_>>(),
            (0..super::MAX_MAPS as u32).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_rom_is_the_flash_rows_end_to_end() {
        let mut b = boot();
        put_map(&mut b, 0x64C, 1, &ROWS);
        let m: BootMap = boot_maps(&b).remove(0);
        // flash rows in table order: 0x0+0x20000, 0x30000+0x10000, 0x20000+0x10000
        assert_eq!(
            m.rom_flash(0x5000_9000, 0x5000_9FFF),
            Some(core::iter::once(0x9000..0xA000).collect())
        );
        assert_eq!(
            m.rom_flash(0x5000_9000, 0x5003_FFFF),
            Some(vec![0x9000..0x2_0000, 0x3_0000..0x4_0000, 0x2_0000..0x3_0000])
        );
        assert_eq!(
            m.rom_flash(0x5001_F000, 0x5002_0FFF),
            Some(vec![0x1_F000..0x2_0000, 0x3_0000..0x3_1000]),
            "across a row"
        );
        assert_eq!(m.rom_flash(0x5003_0000, 0x5004_0000), None, "past the flash rows");
        assert_eq!(m.rom_flash(0x4FFF_F000, 0x5000_0FFF), None, "below the ROM");
        assert_eq!(m.rom_flash(0x5000_2000, 0x5000_1000), None, "reversed");
        // neighbours in flash are one range
        let mut b = boot();
        let rows: Vec<_> = [(0, 0xA000, 1), (0xA000, 0xF6000, 1)]
            .into_iter()
            .chain(ROWS[1..7].iter().copied())
            .collect();
        put_map(&mut b, 0x64C, 1, &rows);
        let m = boot_maps(&b).remove(0);
        assert_eq!(
            m.rom_flash(0x5000_9000, 0x5001_FFFF),
            Some(core::iter::once(0x9000..0x2_0000).collect())
        );
    }

    #[test]
    fn pieces_carry_their_virtual_starts() {
        let mut b = boot();
        put_map(&mut b, 0x64C, 1, &ROWS);
        let m = boot_maps(&b).remove(0);
        assert_eq!(m.rom_len(), 0x4_0000, "the three flash rows");
        assert_eq!(
            m.rom_pieces(0x5000_0000, 0x5003_FFFF),
            Some(vec![
                (0x5000_0000, 0x0..0x2_0000),
                (0x5002_0000, 0x3_0000..0x4_0000),
                (0x5003_0000, 0x2_0000..0x3_0000)
            ])
        );
        assert_eq!(
            m.rom_pieces(0x5001_F000, 0x5002_0FFF),
            Some(vec![
                (0x5001_F000, 0x1_F000..0x2_0000),
                (0x5002_0000, 0x3_0000..0x3_1000)
            ])
        );
        assert_eq!(m.rom_pieces(0x5003_0000, 0x5004_0000), None, "past the flash rows");
    }

    #[test]
    fn the_rom_is_listed_under_the_map_that_places_the_core_entry() {
        // the first map's rows are too short for the core entry; the second's place it
        let mut b = boot();
        let mut short = ROWS;
        short[4].1 = 0x8000;
        let past = put_map(&mut b, 0x64C, 7, &short);
        put_map(&mut b, past, 9, &ROWS);
        put_entry(&mut b, 1, 0x5000_9000, 0x5003_FFFF, [0; 16]);
        assert_eq!(rom_map(&b, 0x4_0000).map(|m| m.id), Some(9));
        // flash too short for either map's placing: the first map
        assert_eq!(rom_map(&b, 0x3_0000).map(|m| m.id), Some(7));
        // no table: the first map
        b[0x8F00..0x8F30].fill(0xFF);
        assert_eq!(rom_map(&b, 0x4_0000).map(|m| m.id), Some(7));
        assert_eq!(rom_map(&boot(), 0x4_0000), None, "no map");
    }

    #[test]
    fn entries_of_all_ones_are_skipped_and_the_rest_are_ranges() {
        let mut b = boot();
        assert_eq!(digests(&b), Some(Vec::new()), "a core alone with no table");
        put_entry(&mut b, 1, 0x5000_9000, 0x5003_FFFF, [7; 16]);
        let d = digests(&b).unwrap();
        assert_eq!(
            (d.len(), d[0].entry, d[0].first, d[0].last, d[0].md5),
            (1, 1, 0x5000_9000, 0x5003_FFFF, [7; 16])
        );
        put_entry(&mut b, 0, 0x5004_0000, 0x5004_0FFF, [8; 16]);
        assert_eq!(digests(&b).map(|d| d.len()), Some(2));
        put_entry(&mut b, 0, 0x5004_0000, 0x5003_0000, [8; 16]);
        assert_eq!(digests(&b), None, "a reversed range is no table");
        put_entry(&mut b, 0, 0x1000, 0x2000, [8; 16]);
        assert_eq!(digests(&b), None, "nor is one below the ROM");
        assert_eq!(digests(&b[..0x8F20]), None, "nor a block that ends inside it");
    }

    /// What the CPU reads of [`core`]'s virtual `0x50009000..=0x5003FFFF` under its second map, written out by hand:
    /// flash `0x9000..0x20000`, then `0x30000..0x40000`, then `0x20000..0x30000`.
    pub(crate) fn reading(c: &[u8]) -> Vec<u8> {
        let mut read = Vec::new();
        read.extend_from_slice(&c[0x9000..0x2_0000]);
        read.extend_from_slice(&c[0x3_0000..0x4_0000]);
        read.extend_from_slice(&c[0x2_0000..0x3_0000]);
        read
    }

    /// A plaintext core of 0x40000 bytes: seeded bytes; the window `0xA000..0x28000` named at `+0x174`; two maps,
    /// the first too short for the range; entry 0 all ones; entry 1 over `0x50009000..=0x5003FFFF` with the MD5 of
    /// [`reading`].
    pub(crate) fn core() -> Vec<u8> {
        let mut c: Vec<u8> = (0..0x4_0000u32)
            .map(|i| (i.wrapping_mul(0x9E37_79B9) >> 13) as u8)
            .collect();
        c[..0x9000].copy_from_slice(&boot());
        put(&mut c, 0x174, 0xA000);
        put(&mut c, 0x178, 0x2_8000);
        let mut short = ROWS;
        short[4].1 = 0x8000;
        let past = put_map(&mut c, 0x64C, 1, &short);
        put_map(&mut c, past, 1, &ROWS);
        let md5 = ngfxe_digest::md5(&reading(&c));
        put_entry(&mut c, 1, 0x5000_9000, 0x5003_FFFF, md5);
        c
    }

    fn src(b: Vec<u8>) -> Source {
        Arc::new(Memory::new(b))
    }

    #[test]
    fn an_entry_matches_under_the_map_that_places_it() {
        let c = core();
        let checked = check(&*src(c.clone())).unwrap();
        assert_eq!(checked.len(), 1);
        assert_eq!(
            checked[0].reading,
            Reading::Matches(vec![0x9000..0x2_0000, 0x3_0000..0x4_0000, 0x2_0000..0x3_0000])
        );
        // a byte the range reads, changed
        let mut changed = c.clone();
        changed[0x3_8000] ^= 1;
        assert_eq!(check(&*src(changed)).unwrap()[0].reading, Reading::Differs);
        // a byte below the range (the boot block past the table), changed
        let mut outside = c.clone();
        outside[0x8FFF] ^= 1;
        assert!(matches!(check(&*src(outside)).unwrap()[0].reading, Reading::Matches(_)));
        // the core cut short: no map places the range within it
        assert_eq!(
            check(&*src(c[..0x3_8000].to_vec())).unwrap()[0].reading,
            Reading::Unplaced
        );
        // a range longer than MAX_RANGE is read under no map
        let mut long = c.clone();
        put_entry(&mut long, 1, 0x5000_0000, 0x6000_0000, [0; 16]);
        assert_eq!(check(&*src(long)).unwrap()[0].reading, Reading::Unplaced);
        // no table: nothing to check
        let mut none = c;
        none[0x8F18..0x8F30].fill(0xFF);
        assert!(check(&*src(none)).unwrap().is_empty());
    }

    #[test]
    fn a_hole_reads_as_its_fill() {
        // a hole in the range: the CPU reads FF there, whatever the bytes behind the hole
        let mut c = core();
        let hole = 0x3_8000..0x3_A000;
        assert!(c[hole.clone()].iter().any(|&b| b != 0xFF));
        let mut seen = c.clone();
        seen[hole.clone()].fill(0xFF);
        put_entry(&mut c, 1, 0x5000_9000, 0x5003_FFFF, ngfxe_digest::md5(&reading(&seen)));
        let len = c.len() as u64;
        let data = src(c);
        let ex = vec![
            SparseExtent {
                range: 0..hole.start as u64,
                src: data.clone(),
                src_off: 0,
                seg: 0,
            },
            SparseExtent {
                range: hole.end as u64..len,
                src: data,
                src_off: hole.end as u64,
                seg: 1,
            },
        ];
        let sparse: Source = Arc::new(Sparse::new(ex, 0xFF, len).unwrap());
        assert!(matches!(check(&*sparse).unwrap()[0].reading, Reading::Matches(_)));
        assert_eq!(
            md5_of(&*sparse, core::slice::from_ref(&(0x3_7FF0..0x3_8010))).unwrap(),
            ngfxe_digest::md5(&seen[0x3_7FF0..0x3_8010]),
            "across the hole's edge"
        );
    }
}
