// SPDX-License-Identifier: MPL-2.0

//! The maker's loader found among the images in the board's DiskOnChip, and the chip's start with it. The chips here
//! hold what the 9500's flash loader writes, with a loader of the test's own, as it runs or packed as the 7710's is.

mod support;

use miniz_oxide::deflate::compress_to_vec;
use ngfxe_digest::sum::adler32;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::{LinkItem, Node as _, NodeRun as _, RunExit, Time};
use ngfxe_node_omap1::images::{self, Image, SECTORS};
use ngfxe_node_omap1::links::port;
use ngfxe_node_omap1::{DOC_SLOT, Omap1Node, SDRAM_BASE, boot};
use ngfxe_part_mem::docg3::array::{Array, CELL, ERASED, PAGE, PAGES};
use support::{chip_node, ms};

/// The volume's first unit and its last.
const VOLUME: (usize, usize) = (100, 130);
/// Where the loader lies in the volume: 32 sectors before its second unit.
const AT: u32 = (96 * PAGE) as u32;
/// No unit before this one.
const FIRST: u16 = 0xFFFF;

/// Programs `data` into cell `n` of unit `u`, `beside` after it.
fn put(chip: &mut Array, u: usize, n: usize, data: &[u8], beside: &[u8]) {
    let mut c = [ERASED; CELL];
    c[..data.len()].copy_from_slice(data);
    c[PAGE..][..beside.len()].copy_from_slice(beside);
    assert!(chip.program((2 * u + n % 2) * PAGES + n / 2, &c));
}

/// Writes `data` from sector `from` on into the volume's unit `u`, which holds its unit `number` and goes on from the
/// unit `before`.
fn write(chip: &mut Array, u: u16, (number, before): (u16, u16), from: usize, data: &[u8]) {
    let at = VOLUME.0 + usize::from(u);
    let mut beside = vec![0, images::IN_USE];
    beside.extend(number.to_le_bytes());
    beside.extend(before.to_le_bytes());
    if from != 0 {
        put(chip, at, 0, &[], &beside);
    }
    for (n, d) in (from..).zip(data.chunks(PAGE)) {
        if n == 0 {
            put(chip, at, n, d, &beside);
        } else {
            put(chip, at, n, d, &[n as u8, images::IN_USE, n as u8 % 32, 0xC0]);
        }
    }
}

/// `words` at the byte `at` of `out`.
fn lay(out: &mut [u8], at: usize, words: &[u32]) {
    for (to, w) in out[at..].chunks_exact_mut(4).zip(words) {
        to.copy_from_slice(&w.to_le_bytes());
    }
}

/// A chip whose only table names [`VOLUME`].
fn formatted(floors: u8) -> Array {
    let mut chip = Array::new(floors);
    let mut table = [0; PAGE];
    table[..images::VOLUMES.len()].copy_from_slice(images::VOLUMES);
    let row = images::VOLUME_ROWS[1];
    lay(&mut table, row, &[31, 29, 0, 0, 0, VOLUME.0 as u32, VOLUME.1 as u32]);
    put(&mut chip, 5, 0, &table, &[]);
    chip
}

/// `i` as it lies in the chip, behind a header: as it runs.
fn image(i: &Image) -> Vec<u8> {
    headed(i, images::STORED, &i.bytes)
}

/// `i` packed, behind a header.
fn packed(i: &Image) -> Vec<u8> {
    headed(i, images::PACKED, &compress_to_vec(&i.bytes, 6))
}

/// `laid` behind the header of `i`, which lies there in the way `how`.
fn headed(i: &Image, how: u32, laid: &[u8]) -> Vec<u8> {
    let mut out = vec![0; images::HEADER];
    let of = |b: &[u8]| (adler32(b), b.len() as u32);
    let ((sum, len), (laid_sum, laid_len)) = (of(&i.bytes), of(laid));
    let words = [images::IMAGE, 0, sum, len, how, laid_sum, laid_len, i.load, i.entry];
    lay(&mut out, 0, &words);
    out[0x24..][..4].copy_from_slice(b"002L");
    sign(&mut out);
    out.extend(laid);
    out
}

/// The header's own sum, over the header with that word 0.
fn sign(image: &mut [u8]) {
    lay(image, 4, &[0]);
    let own = adler32(&image[..images::HEADER]);
    lay(image, 4, &[own]);
}

/// A directory that names `stored` at [`AT`], under `id`, behind another image.
fn directory(id: u32, stored: &[u8]) -> Vec<u8> {
    let mut out = vec![ERASED; 1024];
    let head = [
        images::DIRECTORY,
        0,
        0x2_0000,
        1024,
        512,
        0,
        0x4000,
        0x8000,
        0,
        24,
        2,
        0,
        0,
    ];
    lay(&mut out, 0, &head);
    let sectors = stored.len().div_ceil(PAGE) as u32;
    lay(&mut out, images::ROWS.0, &[2, 0x8000, 1, 512, 0]);
    let row = [id, AT, sectors, stored.len() as u32, images::sum(stored)];
    lay(&mut out, images::ROWS.0 + images::ROWS.1, &row);
    let sum = images::sum(&out[8..]);
    lay(&mut out, 4, &[sum]);
    out
}

/// A loader of 40 sectors, each unlike the others.
fn loader(seed: u8) -> Image {
    Image {
        load: SDRAM_BASE + 0x3B0_0000,
        entry: SDRAM_BASE + 0x3B0_0004,
        bytes: (0..40 * PAGE).map(|n| (n / PAGE * 5 + n) as u8 ^ seed).collect(),
    }
}

/// A loader that packs to little more than half: 40 sectors that repeat and 40 that do not.
fn half_noise() -> Image {
    let mut i = loader(0);
    let mut bytes = i.bytes.into_vec();
    let mut seed = 1u32;
    bytes.extend((0..40 * PAGE).map(|_| {
        seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        (seed >> 16) as u8
    }));
    i.bytes = bytes.into();
    i
}

/// The directory and its copy, `first` and `copy`, as the volume's first sectors.
fn both(first: &[u8], copy: &[u8]) -> Vec<u8> {
    let mut out = first.to_vec();
    out.resize(0x4000, ERASED);
    out.extend(copy);
    out
}

/// A chip that holds `i` as it runs.
fn laid(floors: u8, i: &Image) -> Array {
    laid_as(floors, &image(i))
}

/// A chip that holds the image `stored`: its volume's first unit was written with the images and then again with the
/// directory alone.
fn laid_as(floors: u8, stored: &[u8]) -> Array {
    let mut chip = formatted(floors);
    let d = directory(images::LOADER, stored);
    let (here, next) = stored.split_at(32 * PAGE);
    let old = directory(images::LOADER, &image(&loader(0xFF)));
    write(&mut chip, 3, (0, FIRST), 0, &both(&old, &old));
    for (n, s) in (96..).zip(here.chunks(PAGE)) {
        put(&mut chip, VOLUME.0 + 3, n, s, &[n as u8, images::IN_USE]);
    }
    write(&mut chip, 9, (1, FIRST), 0, next);
    // written twice in the newest unit, the older first
    write(&mut chip, 1, (0, 3), 0, &both(&old, &old));
    for (n, s) in (64..).zip(both(&d, &d).chunks(PAGE)) {
        put(&mut chip, VOLUME.0 + 1, n, s, &[(n - 64) as u8, images::IN_USE]);
    }
    chip
}

/// The newest directory's loader, whose sectors lie in three units, one of them an older one of the volume's first.
#[test]
fn the_loader_is_the_newest_directory_s() {
    assert_eq!(SECTORS, 128);
    for floors in [1, 2] {
        assert_eq!(images::loader(&laid(floors, &loader(0))), Ok(loader(0)));
    }
}

/// The directory's copy serves where its first fails its sum. Without a table, a directory, a loader's row or a loader
/// whose sums are right the chip starts nothing.
#[test]
fn what_fails_a_sum_starts_nothing() {
    let stored = image(&loader(0));
    let good = directory(images::LOADER, &stored);
    let mut torn = good.clone();
    torn[0x60] ^= 1;
    let of = |d: &[u8], stored: &[u8]| {
        let mut chip = formatted(1);
        write(&mut chip, 0, (0, FIRST), 0, d);
        for (n, s) in (96..).zip(stored[..32 * PAGE].chunks(PAGE)) {
            put(&mut chip, VOLUME.0, n, s, &[n as u8, images::IN_USE]);
        }
        write(&mut chip, 1, (1, FIRST), 0, &stored[32 * PAGE..]);
        images::loader(&chip)
    };
    assert_eq!(of(&both(&torn, &good), &stored), Ok(loader(0)));
    assert_eq!(of(&both(&torn, &torn), &stored), Err("it holds no directory of images"));
    let other = directory(4, &stored);
    assert_eq!(of(&both(&other, &other), &stored), Err("its directory names no loader"));
    let mut changed = stored.clone();
    changed[35 * PAGE] ^= 1;
    assert_eq!(of(&both(&good, &good), &changed), Err("its loader's sum is wrong"));
    // the directory's own sum right, the header's not
    let mut header = stored.clone();
    header[0x30] ^= 1;
    let d = directory(images::LOADER, &header);
    assert_eq!(
        of(&both(&d, &d), &header),
        Err("its loader has no header to start it by")
    );
    assert_eq!(images::loader(&Array::new(2)), Err("it is not formatted"));
    assert_eq!(images::loader(&formatted(2)), Err("it holds no directory of images"));
}

/// A loader that lies in the chip packed is started as it runs. One whose packed bytes, bytes as it runs or length are
/// not what its header says starts nothing, nor does one that lies there in a way not known.
#[test]
fn a_packed_loader_is_unpacked_as_its_header_says() {
    let i = half_noise();
    let stored = packed(&i);
    assert!((32 * PAGE..48 * PAGE).contains(&stored.len()), "{}", stored.len());
    assert_eq!(images::loader(&laid_as(2, &stored)), Ok(i.clone()));

    let len = i.bytes.len() as u32;
    let refused = |s: &[u8]| {
        let why = images::loader(&laid_as(1, s));
        assert_eq!(why, Err("its loader has no header to start it by"));
    };
    let words = [
        (0x08, adler32(&i.bytes) ^ 1),
        (0x0C, len - 1),
        (0x0C, len + 1),
        (0x10, images::STORED),
        (0x10, 2),
        (0x14, adler32(&stored[images::HEADER..]) ^ 1),
    ];
    for (at, with) in words {
        let mut s = stored.clone();
        lay(&mut s, at, &[with]);
        sign(&mut s);
        refused(&s);
    }
    let mut torn = stored;
    torn[20 * PAGE] ^= 1;
    refused(&torn);
}

/// The directory's sum is an Adler-32 without the 1 it begins at, also past a multiple of its modulus.
#[test]
fn the_directory_s_sum_begins_at_nothing() {
    for bytes in [vec![], vec![1, 2], vec![0xFF; 70_000]] {
        let (mut a, mut b) = (0u32, 0u32);
        for x in &bytes {
            a = (a + u32::from(*x)) % 65_521;
            b = (b + a) % 65_521;
        }
        assert_eq!(images::sum(&bytes), b << 16 | a, "{} bytes", bytes.len());
    }
}

/// Runs `n` to `h`.
fn run(n: &mut Omap1Node, h: Time) {
    while n.now() < h {
        let exit = n.run_to(h);
        n.take_sends(&mut Vec::new());
        assert!(
            matches!(exit, RunExit::Limit | RunExit::Yield),
            "{exit:?}: {:?}",
            n.take_halt()
        );
    }
}

/// The lines it printed.
fn printed(n: &mut Omap1Node) -> Vec<String> {
    let mut diags = Vec::new();
    n.take_diags(&mut diags);
    diags.iter().map(ToString::to_string).collect()
}

/// `chip` as the medium of the board's slot.
fn medium(chip: &Array) -> LaidMedia {
    let mut medium = vec![0; chip.pages() * CELL];
    for (page, cell) in medium.chunks_exact_mut(CELL).enumerate() {
        chip.read(page, cell);
    }
    LaidMedia::one(DOC_SLOT, medium.into())
}

/// Whether `i` lies in the memory, the start in the boot code's place about to run.
fn starts(n: &Omap1Node, i: &Image) -> bool {
    n.core().regs().r[15] == boot::AT && n.fab().peek(i.load, i.bytes.len() as u32) == Some(&*i.bytes)
}

/// With nothing in its DiskOnChip the MPU waits and nothing resets it. Each reset of the chip starts the loader the
/// DiskOnChip holds then.
#[test]
fn a_reset_starts_the_loader_the_disk_on_chip_then_holds() {
    let mut n = chip_node(LaidMedia::default());
    n.deliver(port::PURX, LinkItem::Level(true));
    let said = printed(&mut n);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("the DiskOnChip starts nothing: it is not formatted"));
    run(&mut n, ms(30_000));
    assert!(n.core().counts().steps < 100, "{:?}", n.core().counts());
    assert_eq!(printed(&mut n), [""; 0]);

    let (as_it_runs, pressed) = (loader(0x55), half_noise());
    let chips = [
        (laid(2, &as_it_runs), as_it_runs),
        (laid_as(2, &packed(&pressed)), pressed),
    ];
    for (chip, i) in chips {
        n.fab_mut().d.doc.as_mut().unwrap().array = chip;
        assert!(!starts(&n, &i));
        n.deliver(port::PURX, LinkItem::Level(false));
        n.deliver(port::PURX, LinkItem::Level(true));
        assert!(starts(&n, &i));
    }
    assert_eq!(printed(&mut n), [""; 0]);
}

/// The build starts the loader of the medium it lays.
#[test]
fn a_laid_disk_on_chip_starts_its_loader() {
    let mut n = chip_node(medium(&laid(2, &loader(0))));
    assert!(starts(&n, &loader(0)));
    assert_eq!(printed(&mut n), [""; 0]);
}

/// The loader finds the versions of the images, each under its id and in the directory's order; an image without a
/// header has none.
#[test]
fn the_start_leaves_the_loader_the_images_versions() {
    let mut chip = laid(2, &loader(0));
    let table = |chip: &Array, rows: &[(u32, &[u8])]| {
        let mut out = vec![0; 8 + boot::VERSION_ROW * rows.len()];
        lay(&mut out, 4, &[rows.len() as u32]);
        for (to, (id, text)) in out[8..].chunks_exact_mut(boot::VERSION_ROW).zip(rows) {
            lay(to, 0, &[*id]);
            to[4..][..text.len()].copy_from_slice(text);
        }
        let n = chip_node(medium(chip));
        assert_eq!(n.fab().peek(boot::VERSIONS, out.len() as u32), Some(&*out));
    };
    table(&chip, &[(images::LOADER, b"002L")]);

    // the directory's other image, at sector 64 of the volume's first unit
    let text = b"001C01020304.05(06)";
    let mut other = image(&loader(0))[..images::HEADER].to_vec();
    other[images::VERSION..][..text.len()].copy_from_slice(text);
    sign(&mut other);
    put(&mut chip, VOLUME.0 + 3, 64, &other, &[64, images::IN_USE]);
    table(&chip, &[(2, text), (images::LOADER, b"002L")]);
}
