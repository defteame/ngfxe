// SPDX-License-Identifier: MPL-2.0

//! The lay, a variant's extension ROM and the ROM's layout on a synthetic WD2 core and its variant
//! (`ngfxe-testkit`'s `synth::wd2`: the window enciphered under a seeded key, the ROM running into die 1, the variant's
//! first 64 KiB the core's ciphertext re-stamped and its extension ROM in die 1's row).

use std::sync::Arc;

use ngfxe_bytes::{Extent, Memory, ReadAt, Source, Sparse, SparseExtent};
use ngfxe_fmt_symbian::romdir::VMem;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, Limits, Outcome};
use ngfxe_fw_mcu::ident::IdentError;
use ngfxe_fw_mcu::wd2::{Reading, check};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::phoenix::{Token, container, records_from_image};
use ngfxe_testkit::synth::wd2::{self as syn, DIE1_AT, DIE1_FILE, EXT_AT, EXT_VIRT, SW_TXT, UNWRITTEN};

use super::{
    Drive, Laid, RomFile, RomTree, VariantFacts, drive, extension, identity, is_dump, is_flash_file, isa_links, lay,
    rom_layout, variant_facts, window,
};
use crate::decrypt::{DecryptOpts, checksum_closes};
use crate::phoenix::FlashFile;
use crate::{Config, HostServices, Session};

fn seed() -> u64 {
    Rng::seed_from_env(0x5EED_7D02)
}

fn file(b: &[u8]) -> FlashFile {
    FlashFile::parse(b.to_vec(), &Limits::default()).unwrap()
}

fn read(src: &dyn ReadAt, at: u64, n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    src.read_exact_at(at, &mut v).unwrap();
    v
}

fn laid(core: &[u8], variant: Option<&[u8]>) -> Laid {
    let v = variant.map(file);
    lay(&file(core), v.as_ref(), &DecryptOpts::default()).unwrap()
}

fn readings(flash: &dyn ReadAt) -> Vec<(u8, Reading)> {
    check(flash)
        .unwrap()
        .into_iter()
        .map(|c| (c.digest.entry, c.reading))
        .collect()
}

#[test]
fn the_pair_laid_passes_both_digests() {
    let mut r = Rng::seeded(seed());
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1, 2]);
    let l = laid(&c.file, Some(&v.file));
    assert!(checksum_closes(&l.report), "the core's key proven by its digest");
    let got = readings(&*l.flash);
    assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [0, 1], "{got:?}");
    assert!(got.iter().all(|g| matches!(g.1, Reading::Matches(_))), "{got:?}");
    // the window holds the core's plaintext, the variant's records in it deciphered with the core's key
    assert_eq!(read(&*l.flash, 0xA000, 0x6000), c.rom[0xA000..0x1_0000]);
    assert_eq!(
        read(&*l.flash, 0x1_0000, 0x100),
        c.rom[0x1_0000..0x1_0100],
        "the core's own above them"
    );
    // the variant's four re-stamped places, and its extension ROM at its place
    for at in [0x84usize, 0xA8, 0x180, 0x8F00] {
        assert_eq!(read(&*l.flash, at as u64, 8), v.boot[at..at + 8], "{at:#x}");
    }
    assert_eq!(l.extension_at, Some(u64::from(EXT_AT)));
    assert_eq!(read(&*l.flash, u64::from(EXT_AT), v.extension.len()), v.extension);
    // die 1's file where the map lays it, and the area no file writes: a hole reading FF
    let at = u64::from(DIE1_AT);
    assert_eq!(read(&*l.flash, at, DIE1_FILE.1.len()), DIE1_FILE.1);
    assert_eq!(read(&*l.flash, u64::from(UNWRITTEN.start), 0x38), vec![0xFF; 0x38]);
    assert!(matches!(
        l.flash.extent_at(u64::from(UNWRITTEN.start)),
        Extent::Hole { .. }
    ));
    assert!(
        matches!(l.flash.extent_at(0x0100_0000), Extent::Hole { .. }),
        "no die between the chip selects"
    );
}

#[test]
fn the_core_alone_passes_entry_1_only() {
    let mut r = Rng::seeded(seed() ^ 1);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    let l = laid(&c.file, None);
    let got = readings(&*l.flash);
    assert_eq!(got.len(), 1, "entry 0 all ones: no extension to check");
    assert!(matches!(got[0], (1, Reading::Matches(_))), "{got:?}");
    assert_eq!(l.extension_at, None);
    // the variant's boot block laid without its extension ROM: entry 0 names what is not there
    let records = records_from_image(0, &v.boot, 0x2000, &[UNWRITTEN]);
    let tokens = [
        Token::asciiz(0xC2, "WD2 BT2"),
        Token::asciiz(0xC3, "WD2 ALGORITHM"),
        Token::erase_areas(&[(0, 0xFFFF)]),
    ];
    let boot_only = container(0xA2, &tokens, &records);
    let l = laid(&c.file, Some(&boot_only));
    let got = readings(&*l.flash);
    assert!(matches!(got[1], (1, Reading::Matches(_))), "{got:?}");
    assert!(!matches!(got[0], (0, Reading::Matches(_))), "{got:?}");
}

#[test]
fn a_prefix_left_enciphered_fails() {
    let mut r = Rng::seeded(seed() ^ 2);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    let l = laid(&c.file, Some(&v.file));
    // the same lay but for the variant's records in the window, left as its file holds them
    let len = l.flash.len();
    let cipher: Source = Arc::new(Memory::new(v.boot[0xA000..0x1_0000].to_vec()));
    let extent = |range: std::ops::Range<u64>, src: &Source, src_off: u64| SparseExtent {
        range,
        src: src.clone(),
        src_off,
        seg: 0,
    };
    let wrong: Source = Arc::new(
        Sparse::new(
            vec![
                extent(0..0xA000, &l.flash, 0),
                extent(0xA000..0x1_0000, &cipher, 0),
                extent(0x1_0000..len, &l.flash, 0x1_0000),
            ],
            0xFF,
            len,
        )
        .unwrap(),
    );
    assert_ne!(read(&*wrong, 0xA000, 0x100), read(&*l.flash, 0xA000, 0x100));
    let got = readings(&*wrong);
    assert_eq!(
        got[1],
        (1, Reading::Differs),
        "the core entry covers the window: {got:?}"
    );
    assert!(
        matches!(got[0], (0, Reading::Matches(_))),
        "the extension is untouched: {got:?}"
    );
}

#[test]
fn a_variant_of_another_window_and_files_of_other_roles_are_refused() {
    let mut r = Rng::seeded(seed() ^ 3);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    let mut boot = v.boot.clone();
    boot[0x178..0x17C].copy_from_slice(&0x3_0000u32.to_le_bytes());
    let tokens = [Token::asciiz(0xC2, "WD2 BT2"), Token::asciiz(0xC3, "WD2 ALGORITHM")];
    let other = container(0xA2, &tokens, &records_from_image(0, &boot, 0x2000, &[UNWRITTEN]));
    let e = lay(&file(&c.file), Some(&file(&other)), &DecryptOpts::default()).unwrap_err();
    assert!(matches!(e, Error::Mismatch { .. }), "{e}");
    let dct4 = container(
        0xA2,
        &[Token::asciiz(0xC2, "DCT4"), Token::asciiz(0xC3, "DCT4 ALGORITHM")],
        &records_from_image(0x0100_0000, &[0xA5; 0x400], 0x200, &[]),
    );
    let e = lay(&file(&dct4), None, &DecryptOpts::default()).unwrap_err();
    assert!(matches!(e, Error::InvalidArg { .. }), "{e}");
}

#[test]
fn a_variant_is_read_as_its_extension_rom() {
    let mut r = Rng::seeded(seed() ^ 4);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1, 3, 157]);
    let x = extension(&file(&v.file)).unwrap().unwrap();
    assert_eq!((x.base, x.flash, &x.bytes), (EXT_VIRT, u64::from(EXT_AT), &v.extension));
    assert_eq!(
        variant_facts(&file(&v.file)).unwrap(),
        Some(VariantFacts {
            id: Some(String::from("26")),
            languages: vec![1, 3, 157],
            product: None,
        })
    );
    let named = syn::variant_named(&c, 7, ("26", &[1]), &["V 1.0001.1", "01-02-09", "XW-01"]);
    let facts = variant_facts(&file(&named.file)).unwrap().unwrap();
    assert_eq!(facts.product.as_deref(), Some("XW-01"));
    assert_eq!(
        variant_facts(&file(&c.file)).unwrap(),
        None,
        "a core holds no extension ROM"
    );
}

#[test]
fn the_layout_places_die_1_and_the_extension() {
    let mut r = Rng::seeded(seed() ^ 5);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    let l = rom_layout(&c.rom, u64::from(DIE1_AT) + 0x1_0000).unwrap();
    let rom: Vec<(u32, u64, u64)> = l.rom.iter().map(|p| (p.virt, p.at, p.len)).collect();
    assert_eq!(
        rom,
        [
            (syn::ROM_BASE, 0, u64::from(syn::DIE0)),
            (
                syn::ROM_BASE + syn::DIE0,
                u64::from(DIE1_AT),
                c.rom.len() as u64 - u64::from(syn::DIE0)
            )
        ],
        "die 0, then die 1 from the ROM's virtual 0x50000000 + DIE0"
    );
    assert!(l.extension.is_empty(), "a core alone places none");
    let vl = rom_layout(&v.boot, u64::from(EXT_AT) + v.extension.len() as u64).unwrap();
    assert_eq!(
        vl.extension.iter().map(|p| (p.virt, p.at, p.len)).collect::<Vec<_>>(),
        [(EXT_VIRT, u64::from(EXT_AT), v.extension.len() as u64)]
    );
    assert_eq!(
        rom_layout(&c.rom[..0x8000], 1 << 26),
        None,
        "no digest table in the head"
    );
    let mut no_table = c.rom.clone();
    no_table[0x8F00..0x8F30].fill(0);
    assert_eq!(rom_layout(&no_table, 1 << 26), None, "a table of zeros is none");
}

/// `name`'s `@flash:cpu` in a session over its bytes `b`: the node, its format and its outcome.
fn flash_cpu(s: &Session, b: &[u8], name: &str) -> (ngfxe_fw_core::NodeId, Option<String>, Outcome) {
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let n = s.open_source(Memory::source(b.to_vec()), name, &ctx).unwrap();
    let path = format!("{}!/@flash:cpu", s.path_of(n).unwrap().as_str());
    let cpu = s.resolve(&path, &ctx).unwrap();
    let format = s
        .interpretation(cpu, &ctx)
        .unwrap()
        .map(|c| c.format.as_str().to_owned());
    (cpu, format, s.outcome(cpu, &ctx).unwrap())
}

#[test]
fn flash_cpu_lists_die_1_and_reads_a_variant_as_its_extension() {
    let mut r = Rng::seeded(seed() ^ 6);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1, 2]);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    // the core: its ROM listed through the map, die 1's file read where the CPU reads it
    let (cpu, format, outcome) = flash_cpu(&s, &c.file, "core.c1");
    assert_eq!(format.as_deref(), Some("symbian.rom.eka1"));
    assert_eq!(outcome, Outcome::Supported);
    let path = format!("{}!/{}", s.path_of(cpu).unwrap().as_str(), DIE1_FILE.0);
    let die1 = s.resolve(&path, &ctx).unwrap();
    assert_eq!(crate::package::bytes(&s, die1).unwrap(), DIE1_FILE.1);
    // the variant: its extension ROM, not a core whose tree is missing
    let (xcpu, format, outcome) = flash_cpu(&s, &v.file, "variant.26");
    assert_eq!(format.as_deref(), Some("symbian.ext-rom.eka1"), "{outcome:?}");
    assert_eq!(outcome, Outcome::Supported, "its tree holds its own files alone");
    let path = format!("{}!/System/Versions/lang.txt", s.path_of(xcpu).unwrap().as_str());
    let lang = s.resolve(&path, &ctx).unwrap();
    assert_eq!(crate::package::bytes(&s, lang).unwrap(), [b'2', 0, b'6', 0]);
}

#[test]
fn a_rom_dump_reads_as_the_rom_it_holds() {
    let mut r = Rng::seeded(seed() ^ 0x11);
    let c = syn::core(r.u64());
    // a dump: the ROM's virtual space as a running phone reads it from iRomBase, iRomSize bytes, die 1's part in it
    let len = c.rom.len() as u64;
    assert!(is_dump(&c.rom, len));
    assert_eq!(
        rom_layout(&c.rom, len),
        None,
        "read as one run from iRomBase, not as a flash space"
    );
    assert!(!is_dump(&c.rom, len + 0x1000), "a flash space is longer than its ROM");
    assert!(!is_dump(&c.file, c.file.len() as u64) && !is_dump(&vec![0xFF; 0x9000], 0x9000));
    let l = laid(&c.file, None);
    let head = read(&*l.flash, 0, 0x9000);
    assert!(!is_dump(&head, l.flash.len()), "a core laid");
    assert!(rom_layout(&head, l.flash.len()).is_some());
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let n = s.open_source(Memory::source(c.rom.clone()), "SYM.ROM", &ctx).unwrap();
    let format = s.interpretation(n, &ctx).unwrap().map(|i| i.format.as_str().to_owned());
    let outcome = s.outcome(n, &ctx).unwrap();
    assert_eq!(format.as_deref(), Some("symbian.rom.eka1"));
    assert_eq!(outcome, Outcome::Supported, "every file of its tree inside it");
    let path = format!("{}!/{}", s.path_of(n).unwrap().as_str(), DIE1_FILE.0);
    let die1 = s.resolve(&path, &ctx).unwrap();
    assert_eq!(
        crate::package::bytes(&s, die1).unwrap(),
        DIE1_FILE.1,
        "where the dump holds it"
    );
}

/// The version file's lines a synthetic core is named by.
const SW: [&str; 4] = ["V 1.0001.1", "01-02-09", "XW-01", "(c)NMP"];

#[test]
fn a_core_s_drive_reaches_die_1_through_its_map() {
    let mut r = Rng::seeded(seed() ^ 7);
    let c = syn::core_named(r.u64(), &SW);
    let l = laid(&c.file, None);
    let d = drive(&*l.flash).unwrap().expect("a WD2 core's drive");
    assert_eq!(
        (d.map.at, d.map.rows.len()),
        (syn::MAP_AT as u32, 8),
        "the core's one map"
    );
    let paths: Vec<&str> = d.core.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        ["System/Data/pad.bin", DIE1_FILE.0, "System/Programs/ekern.exe", SW_TXT]
    );
    assert_eq!((d.core.base, d.core.dirs, &d.core.stop), (syn::ROM_BASE, 4, &None));
    // the padding in die 0 to its end; the next file where the map lays die 1, at flash 0x02000000
    let pad = d.file("system/data/PAD.BIN").expect("found without case");
    assert_eq!(pad.flash.last().map(|r| r.end), Some(u64::from(syn::DIE0)));
    let die1 = d.file(DIE1_FILE.0).unwrap();
    let at = u64::from(DIE1_AT);
    let one: Vec<_> = core::iter::once(at..at + DIE1_FILE.1.len() as u64).collect();
    assert_eq!(die1.flash, one);
    assert_eq!(die1.address, syn::ROM_BASE + syn::DIE0);
    assert!(d.file(SW_TXT).is_some_and(|f| f.flash.iter().all(|r| r.start >= at)));
    // the version file, its line breaks read
    assert_eq!(d.version("SW.TXT"), Some(SW.join("\n").as_str()));
    let id = identity(&d).expect("the phone it names");
    assert_eq!(
        (id.version.as_str(), id.date.as_str(), id.product.as_str()),
        ("1.0001.1", "01-02-09", "XW-01")
    );
    let file = d.file(SW_TXT).expect("its version file");
    assert_eq!(id.va, file.address + 2, "its V, after the byte-order mark");
    assert!(d.extension.is_none());
    assert_eq!(d.files().len(), 4);
}

#[test]
fn a_variant_s_extension_tree_lies_over_the_core_s() {
    let mut r = Rng::seeded(seed() ^ 8);
    let c = syn::core_named(r.u64(), &SW);
    let v = syn::variant(&c, r.u64(), "26", &[1, 2]);
    let l = laid(&c.file, Some(&v.file));
    let d = drive(&*l.flash).unwrap().unwrap();
    let x = d.extension.as_ref().expect("the variant's extension ROM");
    assert_eq!(x.base, EXT_VIRT);
    // lang.txt, the language-independent resource and two resources in each of two languages
    assert_eq!(x.files.len(), 6, "{:?}", x.files);
    assert!(
        x.files
            .iter()
            .all(|f| f.flash.first().is_some_and(|r| r.start >= u64::from(EXT_AT))),
        "in die 1, where the map lays the extension"
    );
    assert_eq!(d.files().len(), 4 + 6);
    assert_eq!(d.version("lang.txt"), Some("26"));
    assert_eq!(d.version("sw.txt"), Some(SW.join("\n").as_str()), "the core's");
    // a core whose head is no WD2 boot block, and erased flash, have none
    assert!(drive(&Memory::new(vec![0xFF; 0x2_0000])).unwrap().is_none());
    let mut no_map = c.rom.clone();
    no_map[syn::MAP_AT..syn::MAP_AT + 4].fill(0);
    assert!(drive(&Memory::new(no_map)).unwrap().is_none());
}

/// A file of a hand-made tree.
fn rom_file(path: &str, address: u32) -> RomFile {
    RomFile {
        path: path.to_owned(),
        size: 4,
        address,
        flash: core::iter::once(u64::from(address - syn::ROM_BASE)..u64::from(address - syn::ROM_BASE) + 4).collect(),
    }
}

#[test]
fn a_path_both_trees_hold_is_the_extension_s() {
    let mut r = Rng::seeded(seed() ^ 9);
    let c = syn::core_named(r.u64(), &SW);
    let map = ngfxe_fw_mcu::wd2::boot_maps(&c.rom).remove(0);
    let tree = |files: Vec<RomFile>, versions: &[(&str, &str)]| RomTree {
        base: syn::ROM_BASE,
        files,
        dirs: 1,
        stop: None,
        versions: versions
            .iter()
            .map(|(n, t)| ((*n).to_owned(), (*t).to_owned()))
            .collect(),
    };
    let d = Drive {
        map,
        core: tree(
            vec![rom_file("A/one", 0x5000_1000), rom_file("A/two", 0x5000_2000)],
            &[("sw.txt", "core")],
        ),
        extension: Some(tree(
            vec![rom_file("a/TWO", 0x5003_0000), rom_file("B/three", 0x5003_1000)],
            &[("lang.txt", "26")],
        )),
    };
    let got: Vec<(&str, u32)> = d.files().iter().map(|f| (f.path.as_str(), f.address)).collect();
    assert_eq!(
        got,
        [("A/one", 0x5000_1000), ("a/TWO", 0x5003_0000), ("B/three", 0x5003_1000)]
    );
    assert_eq!(d.file("A/Two").map(|f| f.address), Some(0x5003_0000));
    assert_eq!((d.version("sw.txt"), d.version("lang.txt")), (Some("core"), Some("26")));
    assert_eq!(
        identity(&d),
        Err(IdentError::NotFound),
        "a tree that lists no version file"
    );
}

#[test]
fn a_wd2_flash_file_is_told_by_its_header() {
    let mut r = Rng::seeded(seed() ^ 10);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    assert!(is_flash_file(&c.file) && is_flash_file(&v.file));
    assert!(!is_flash_file(&c.rom), "a core's plaintext is no flash file");
    let dct4 = container(
        0xA2,
        &[Token::asciiz(0xC2, "DCT4"), Token::asciiz(0xC3, "DCT4 ALGORITHM")],
        &records_from_image(0x0100_0000, &[0xA5; 0x400], 0x200, &[]),
    );
    assert!(!is_flash_file(&dct4), "a DCT-4 file is of another role");
    assert!(!is_flash_file(&[]));
    // the window the core's header names, in its plaintext and in its file alike
    assert_eq!(window(&c.rom), Some(0xA000..syn::WINDOW_END));
    assert_eq!(window(&laid(&c.file, None).plain), Some(0xA000..syn::WINDOW_END));
    assert_eq!(window(&[0u8; 0x100]), None, "a head too short to hold it");
}

// --- the ISA boundary over a synthetic ROM memory --------------------------------------------------------------------

/// Where the synthetic memory lies, and the images in it: the driver, an image the directory lists, the unlisted one.
const ISA_BASE: u32 = 0x5040_0000;
const DRIVER: u32 = ISA_BASE + 0x100;
const LISTED: u32 = ISA_BASE + 0x400;
const UNLISTED: u32 = ISA_BASE + 0x500;
/// The unlisted image's export 1, outside the ROM.
const DOWN: u32 = 0x6000_1000;

fn put(b: &mut [u8], va: u32, v: u32) {
    let o = (va - ISA_BASE) as usize;
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// An image header at `at`, its code after it (`code` bytes), its entry its code's start.
fn image(b: &mut [u8], at: u32, code: u32, refs: u32, dir: u32, exports: &[u32]) {
    put(b, at, 0x1000_0079);
    put(b, at + 0x10, at + 0x64);
    put(b, at + 0x14, at + 0x64);
    put(b, at + 0x1C, code);
    put(b, at + 0x38, refs);
    put(b, at + 0x3C, exports.len() as u32);
    put(b, at + 0x40, dir);
    for (k, &e) in exports.iter().enumerate() {
        put(b, dir + 4 * k as u32, e);
    }
}

/// The memory: the driver (three exports in its code, its DLL reference table naming the listed image and the unlisted
/// one, its code holding the unlisted image's export slots 1, 2 and 4) and the two images.
fn isa_memory() -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    let code = DRIVER + 0x64;
    image(
        &mut b,
        DRIVER,
        0x100,
        ISA_BASE + 0x300,
        ISA_BASE + 0x280,
        &[code + 4, code + 0x10, code + 0x20],
    );
    put(&mut b, ISA_BASE + 0x300, 0x0002_0001);
    put(&mut b, ISA_BASE + 0x304, LISTED + 0x64);
    put(&mut b, ISA_BASE + 0x308, 0);
    put(&mut b, ISA_BASE + 0x30C, UNLISTED + 0x64);
    put(&mut b, ISA_BASE + 0x310, ISA_BASE + 0x700);
    image(&mut b, LISTED, 0x10, 0, ISA_BASE + 0x4F0, &[LISTED + 0x64]);
    let dir = ISA_BASE + 0x600;
    image(
        &mut b,
        UNLISTED,
        0x10,
        ISA_BASE + 0x700,
        dir,
        &[DOWN, 0x6000_2000, UNLISTED + 0x68, 0x6000_3000, UNLISTED + 0x6C],
    );
    put(&mut b, ISA_BASE + 0x700, 0x0000_0001);
    for (k, slot) in [dir, dir + 4, dir + 12].into_iter().enumerate() {
        put(&mut b, code + 0x40 + 4 * k as u32, slot);
    }
    b
}

/// The boundary as the tables name it: down the unlisted image's export 1, up the driver's export 2; refused in words
/// when no image or two are unlisted, when export 1 lies in the ROM, when the driver's code lacks a slot's word, and
/// when the driver has fewer than three exports.
#[test]
fn the_isa_boundary_is_the_images_own_tables() {
    // the ROM's images: 32 MiB from the memory's 16 MiB boundary
    let start = u64::from(ISA_BASE & 0xFF00_0000);
    let images = start..start + (32 << 20);
    let rom = core::slice::from_ref(&images);
    let b = isa_memory();
    let vm = VMem::one(ISA_BASE, &b);
    let only_listed = |h: u32| h == LISTED;
    let (d, m, down, up) = isa_links(&vm, DRIVER, &only_listed, rom).unwrap();
    assert_eq!((d.at, m.at, down, up), (DRIVER, UNLISTED, DOWN, DRIVER + 0x64 + 0x10));
    let both = |h: u32| h == LISTED || h == UNLISTED;
    assert!(
        isa_links(&vm, DRIVER, &both, rom)
            .unwrap_err()
            .contains("0 of the 2 images")
    );
    let none = |_: u32| false;
    assert!(
        isa_links(&vm, DRIVER, &none, rom)
            .unwrap_err()
            .contains("2 of the 2 images")
    );
    let mut inside = isa_memory();
    put(&mut inside, ISA_BASE + 0x600, ISA_BASE + 0x10);
    let vm = VMem::one(ISA_BASE, &inside);
    assert!(
        isa_links(&vm, DRIVER, &only_listed, rom)
            .unwrap_err()
            .contains("lies in the ROM's images")
    );
    let mut stubless = isa_memory();
    put(&mut stubless, DRIVER + 0x64 + 0x48, 0);
    let vm = VMem::one(ISA_BASE, &stubless);
    assert!(
        isa_links(&vm, DRIVER, &only_listed, rom)
            .unwrap_err()
            .ends_with("the unlisted image's export slot 4")
    );
    let mut two = isa_memory();
    put(&mut two, DRIVER + 0x3C, 2);
    let vm = VMem::one(ISA_BASE, &two);
    assert!(
        isa_links(&vm, DRIVER, &only_listed, rom)
            .unwrap_err()
            .contains("2 exports")
    );
}
