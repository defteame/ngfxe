// SPDX-License-Identifier: MPL-2.0

//! A WD2 core and its variants, made in code: the layout the tools read on the WD2 phones' flash files
//! (`ngfxe-fw-mcu`'s `wd2`), at a small scale. Every byte is synthetic.
//!
//! - **The core** ([`core()`]): its ROM's virtual space from `0x50000000` ([`ROM_BASE`]) is a boot block (`B` vectors,
//!   an EKA1 `TRomHeader`, the window descriptor at `+0x174`, one boot memory map at [`MAP_AT`], the digest table at
//!   `0x8F00`), the window `[0xA000, WINDOW_END)`, and above it plaintext: the ROM's root directory list at
//!   [`ROOT_AT`], its tree, a file laid past die 0 ([`DIE1_FILE`]). The map lays die 0's flash row (`[0, DIE0)`) and
//!   then die 1's (from [`DIE1_AT`]) end to end, so virtual `0x50000000 + DIE0` reads flash `DIE1_AT`. Digest entry 1
//!   holds the MD5 of the ROM from `0x50009000` to its last byte as the CPU reads it (the window deciphered), entry 0
//!   all ones. `0x12C`–`0x163` is never written. Its file holds the window enciphered under a seeded key by the slow
//!   reference ([`super::tiku`]). [`core_named()`] adds `System/Versions/sw.txt`, the version file a phone names its
//!   software by, in die 1 as on the phones: lines a test chooses, spelled as the phones spell them
//!   ([`super::symbian::version_text`]).
//! - **A variant** ([`variant()`]): the core's first 64 KiB as the core's file holds them (the window's part
//!   enciphered), re-stamped in four places (`iTime`, `iCheckSum`, the two words at `0x180`, digest entry 0), and an
//!   EKA1 extension ROM at flash [`EXT_AT`] (virtual [`EXT_VIRT`], within die 1's row) with its root list at its
//!   base + `0x80`; its `iKernelTime` and `iKernelCheckSum` are the stamps, and entry 0 is its range and MD5. Its
//!   tree holds `System/Versions/lang.txt` (the variant's id, UTF-16 without a byte-order mark) and resources named
//!   by the languages' `.rNN` suffixes.
//! - Both as Phoenix `A2` files (`C2` `WD2 BT2`, `C3` `WD2 ALGORITHM`, their erase areas), 8 KiB records.

use crate::rng::Rng;
use crate::synth::phoenix::{Token, container, records_from_image};
use crate::synth::symbian::{ext_rom_eka1, lay_tree, tree_data_start, version_text};
use crate::synth::tiku::{en_table, encrypt, wd2_core};

/// The ROM's first virtual address.
pub const ROM_BASE: u32 = 0x5000_0000;
/// The window's end; it starts at `0xA000`.
pub const WINDOW_END: u32 = 0x2_8000;
/// Where the boot memory map lies.
pub const MAP_AT: usize = 0x64C;
/// Die 0's flash row: `[0, DIE0)`.
pub const DIE0: u32 = 0x4_0000;
/// Die 1's flash row's base.
pub const DIE1_AT: u32 = 0x0200_0000;
/// Die 1's flash row's size.
pub const DIE1: u32 = 0x3_0000;
/// The ROM's root directory list, as an offset from [`ROM_BASE`] (and a flash address in die 0).
pub const ROOT_AT: usize = 0x3_0000;
/// A variant's extension ROM: its flash address, within die 1's row.
pub const EXT_AT: u32 = DIE1_AT + 0x2_0000;
/// Its virtual base: die 0's row, then the extension's offset in die 1's.
pub const EXT_VIRT: u32 = ROM_BASE + DIE0 + (EXT_AT - DIE1_AT);
/// The ROM's file whose data lies in die 1, and its bytes.
pub const DIE1_FILE: (&str, &[u8]) = ("System/Data/die1.txt", b"a file whose bytes lie in the second die\r\n");
/// The version file [`core_named`] lays, in die 1.
pub const SW_TXT: &str = "System/Versions/sw.txt";
/// Never written by a file: the per-unit area.
pub const UNWRITTEN: core::ops::Range<u32> = 0x12C..0x164;

/// The core's `iTime`, before a variant re-stamps it (a Symbian `TTime` in 2003).
const CORE_TIME: u64 = 63_230_000_000_000_000;
/// The core's `iCheckSum`.
const CORE_CHECKSUM: u32 = 0x1357_9BDF;

/// The map's rows `(base, size, kind)`: die 0's flash, a device, die 1's flash, SDRAM, four devices.
const ROWS: [(u32, u32, u32); 8] = [
    (0x0000_0000, DIE0, 1),
    (0x0C00_0000, 0x0020_0000, 3),
    (DIE1_AT, DIE1, 1),
    (0x0A00_0000, 0x0100_0000, 2),
    (0x0400_0000, 0x0080_0000, 3),
    (0x0800_0000, 0x0000_1000, 3),
    (0x0C12_0000, 0x0000_1000, 3),
    (0x0D00_0000, 0x0100_0000, 3),
];

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Digest entry `entry` (0 or 1): its first and last virtual address and its MD5.
fn put_entry(b: &mut [u8], entry: usize, first: u32, last: u32, md5: [u8; 16]) {
    let at = 0x8F00 + 0x18 * entry;
    put(b, at, first);
    put(b, at + 4, last);
    b[at + 8..at + 0x18].copy_from_slice(&md5);
}

/// The flash address the CPU reads the ROM's virtual offset `off` at, under the map.
#[must_use]
pub fn flash_of(off: usize) -> u32 {
    let off = off as u32;
    if off < DIE0 { off } else { DIE1_AT + (off - DIE0) }
}

/// The erase areas of data from `start` to `end`: whole 64 KiB blocks, inclusive.
fn erased(start: u32, end: u32) -> (u32, u32) {
    (start & !0xFFFF, ((end + 0xFFFF) & !0xFFFF) - 1)
}

fn tokens(erase: &[(u32, u32)]) -> Vec<Token> {
    vec![
        Token::asciiz(0xC2, "WD2 BT2"),
        Token::asciiz(0xC3, "WD2 ALGORITHM"),
        Token::erase_areas(erase),
    ]
}

/// A synthetic WD2 core.
#[derive(Clone, Debug)]
pub struct Core {
    /// The ROM as the CPU reads it from [`ROM_BASE`]: the window deciphered (flash: [`flash_of`]).
    pub rom: Vec<u8>,
    /// The ROM as the core's file writes it: the window enciphered under [`Core::key`].
    pub written: Vec<u8>,
    /// The key.
    pub key: u16,
    /// The core's Phoenix file.
    pub file: Vec<u8>,
}

/// A core whose bytes come from `seed`.
///
/// # Panics
/// Never for the layout here (the die-0 file fits its row, the die-1 file lies inside its).
#[must_use]
pub fn core(seed: u64) -> Core {
    core_with(seed, None)
}

/// [`core()`] whose ROM also holds `System/Versions/sw.txt` ([`SW_TXT`]) of `lines`, in die 1 after the program: the
/// lines as a phone's version file spells them (UTF-16 with a byte-order mark, each line break the two characters
/// `\n`), its version, date and type designator first.
///
/// # Panics
/// As [`core()`].
#[must_use]
pub fn core_named(seed: u64, lines: &[&str]) -> Core {
    core_with(seed, Some(&version_text(lines)))
}

/// A core of `seed`, with the version file `sw` where given.
fn core_with(seed: u64, sw: Option<&[u8]>) -> Core {
    let mut r = Rng::seeded(seed);
    let mut rom = wd2_core(DIE0 as usize, WINDOW_END, r.u64());
    for h in UNWRITTEN {
        rom[h as usize] = 0xFF;
    }
    // the tree: a padding file whose end is die 0's, so the file after it lies in die 1, then a program (and the
    // version file)
    let mut paths = vec!["System/Data/pad.bin", DIE1_FILE.0, "System/Programs/ekern.exe"];
    if sw.is_some() {
        paths.push(SW_TXT);
    }
    let pad = DIE0 as usize - tree_data_start(ROOT_AT, &paths);
    let (pad, program) = (r.bytes(pad), r.bytes(0x180));
    let mut files: Vec<(&str, &[u8])> = vec![(paths[0], &pad), DIE1_FILE, (paths[2], &program)];
    if let Some(sw) = sw {
        files.push((SW_TXT, sw));
    }
    rom[ROOT_AT..].fill(0);
    let end = lay_tree(&mut rom, ROM_BASE, ROOT_AT, &files);
    rom.resize((end + 0xFFF) & !0xFFF, 0);
    assert!(rom.len() <= (DIE0 + DIE1) as usize, "the ROM fits the map's rows");
    let len = rom.len() as u32;
    // the TRomHeader's fields (the vectors are wd2_core's `B`s)
    rom[0x7C..0x100].fill(0);
    rom[0x84..0x8C].copy_from_slice(&CORE_TIME.to_le_bytes());
    put(&mut rom, 0x8C, ROM_BASE);
    put(&mut rom, 0x90, len);
    put(&mut rom, 0x94, ROM_BASE + ROOT_AT as u32);
    put(&mut rom, 0x98, 0x8000_0000);
    put(&mut rom, 0xA0, ROM_BASE + ROOT_AT as u32 + 0x10);
    put(&mut rom, 0xA4, ROM_BASE + ROOT_AT as u32 + 0x10);
    put(&mut rom, 0xA8, CORE_CHECKSUM);
    // the boot memory map, its count and id, its rows, a zero word
    put(&mut rom, MAP_AT, ROWS.len() as u32);
    put(&mut rom, MAP_AT + 4, 1);
    let mut o = MAP_AT + 8;
    for (base, size, kind) in ROWS {
        for v in [base, size, 0x3200_0020 | kind, 0] {
            put(&mut rom, o, v);
            o += 4;
        }
    }
    put(&mut rom, o, 0);
    // the digest table: entry 0 all ones, entry 1 the core ROM as the CPU reads it
    rom[0x8F00..0x8F30].fill(0xFF);
    let md5 = ngfxe_digest::md5(&rom[0x9000..]);
    put_entry(&mut rom, 1, ROM_BASE + 0x9000, ROM_BASE + len - 1, md5);
    // the file
    let key = r.u16();
    let mut written = rom.clone();
    let unwritten = UNWRITTEN.start as usize..UNWRITTEN.end as usize;
    encrypt(
        &mut written,
        key,
        0xA000,
        WINDOW_END as usize,
        core::slice::from_ref(&unwritten),
        &en_table(),
    );
    let die1 = (DIE0 as usize)..written.len();
    let mut records = records_from_image(0, &written[..DIE0 as usize], 0x2000, &[UNWRITTEN]);
    records.extend(records_from_image(DIE1_AT, &written[die1.clone()], 0x2000, &[]));
    let erase = [
        (0, 0xFFFF),
        (0x1_0000, DIE0 - 1),
        erased(DIE1_AT, flash_of(die1.end - 1)),
    ];
    let file = container(0xA2, &tokens(&erase), &records);
    Core {
        rom,
        written,
        key,
        file,
    }
}

/// A synthetic variant of a WD2 core.
#[derive(Clone, Debug)]
pub struct Variant {
    /// Its first 64 KiB as its file writes them: the core's file's, re-stamped (`0x12C`–`0x163` unwritten).
    pub boot: Vec<u8>,
    /// Its extension ROM, at flash [`EXT_AT`].
    pub extension: Vec<u8>,
    /// Its Phoenix file.
    pub file: Vec<u8>,
}

/// The resource files of `languages`: an application's resource in each language (`.rNN`) and its
/// language-independent one (`.rsc`).
fn resources(languages: &[u16]) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![(String::from("System/Apps/Clock/Clock.rsc"), b"rsc".to_vec())];
    for l in languages {
        out.push((format!("System/Apps/Clock/Clock.r{l:02}"), vec![*l as u8; 12]));
        out.push((format!("System/Apps/Calc/Calc.r{l:02}"), vec![*l as u8; 20]));
    }
    out
}

/// A variant of `core` whose `lang.txt` holds `id` and whose resources are in `languages`, its other bytes from `seed`.
#[must_use]
pub fn variant(core: &Core, seed: u64, id: &str, languages: &[u16]) -> Variant {
    variant_with(core, seed, (id, languages), None)
}

/// [`variant`] whose extension ROM also holds a version file of `lines`, as [`core_named`]'s ROM does: a variant states
/// its phone's type there.
#[must_use]
pub fn variant_named(core: &Core, seed: u64, (id, languages): (&str, &[u16]), lines: &[&str]) -> Variant {
    variant_with(core, seed, (id, languages), Some(version_text(lines)))
}

/// A variant of `core`, with the version file `sw` where given.
fn variant_with(core: &Core, seed: u64, (id, languages): (&str, &[u16]), sw: Option<Vec<u8>>) -> Variant {
    let mut r = Rng::seeded(seed);
    let (time, checksum) = (CORE_TIME + 1 + u64::from(r.u16()), r.u64() as u32);
    let lang: Vec<u8> = id.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut files: Vec<(String, Vec<u8>)> = vec![(String::from("System/Versions/lang.txt"), lang)];
    files.extend(sw.map(|sw| (SW_TXT.to_owned(), sw)));
    files.extend(resources(languages));
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let extension = ext_rom_eka1(EXT_VIRT, time, checksum, &refs);
    // the core's first 64 KiB as its file holds them, re-stamped
    let mut boot = core.written[..0x1_0000].to_vec();
    boot[0x84..0x8C].copy_from_slice(&time.to_le_bytes());
    put(&mut boot, 0xA8, checksum);
    put(&mut boot, 0x180, r.u64() as u32);
    put(&mut boot, 0x184, r.u64() as u32);
    let last = EXT_VIRT + extension.len() as u32 - 1;
    put_entry(&mut boot, 0, EXT_VIRT, last, ngfxe_digest::md5(&extension));
    let mut records = records_from_image(0, &boot, 0x2000, &[UNWRITTEN]);
    records.extend(records_from_image(EXT_AT, &extension, 0x2000, &[]));
    let ext_end = EXT_AT + extension.len() as u32 - 1;
    let file = container(0xA2, &tokens(&[(0, 0xFFFF), erased(EXT_AT, ext_end)]), &records);
    Variant { boot, extension, file }
}

/// A phone's flash image, its dies end to end: `core`'s ROM, an extension ROM of `files` where there are any, whose range
/// digest entry 0 names, and after them the drive the phone keeps its files on (`super::lffs`).
///
/// # Panics
/// For files that don't fit die 1's row.
#[must_use]
pub fn phone(core: &Core, files: &[(&str, &[u8])], drive: &[u8]) -> Vec<u8> {
    let mut image = vec![0xFF; 2 * DIE0 as usize];
    image[..core.rom.len()].copy_from_slice(&core.rom);
    if !files.is_empty() {
        let extension = ext_rom_eka1(EXT_VIRT, CORE_TIME, CORE_CHECKSUM, files);
        let at = (EXT_VIRT - ROM_BASE) as usize;
        assert!(
            at + extension.len() <= (DIE0 + DIE1) as usize,
            "the extension fits its die's row"
        );
        image[at..at + extension.len()].copy_from_slice(&extension);
        let last = EXT_VIRT + extension.len() as u32 - 1;
        put_entry(&mut image, 0, EXT_VIRT, last, ngfxe_digest::md5(&extension));
    }
    image.extend_from_slice(drive);
    image
}

#[cfg(test)]
mod tests {
    use super::{DIE0, DIE1_AT, EXT_AT, EXT_VIRT, ROM_BASE, core, flash_of, variant};

    #[test]
    fn the_core_reaches_die_1_and_the_variant_restamps_four_places() {
        let c = core(7);
        assert!(c.rom.len() > DIE0 as usize, "the ROM runs into die 1");
        assert_eq!(flash_of(DIE0 as usize), DIE1_AT);
        assert_ne!(
            c.written[0xA000..0xA100],
            c.rom[0xA000..0xA100],
            "the window enciphered"
        );
        assert_eq!(c.written[0x9000..0xA000], c.rom[0x9000..0xA000], "plaintext below it");
        let v = variant(&c, 8, "26", &[1, 2]);
        let differ: Vec<usize> = (0..0x1_0000).filter(|&i| v.boot[i] != c.written[i]).collect();
        assert!(
            differ.iter().all(|&i| (0x84..0x8C).contains(&i)
                || (0xA8..0xAC).contains(&i)
                || (0x180..0x188).contains(&i)
                || (0x8F00..0x8F18).contains(&i)),
            "{differ:x?}"
        );
        assert_eq!(&v.boot[0x8F00..0x8F04], &EXT_VIRT.to_le_bytes());
        assert_eq!(EXT_VIRT - ROM_BASE - DIE0, EXT_AT - DIE1_AT);
        assert_eq!(
            &v.extension[0x14..0x18],
            &(EXT_VIRT + 0x80).to_le_bytes(),
            "the root list at base + 0x80"
        );
    }
}
