// SPDX-License-Identifier: MPL-2.0

//! A dump compared with its build laid, on a synthetic WD2 core and its variant (`ngfxe-testkit`'s `synth::wd2`): the
//! dump made from the laid flash as the map reads it, then given the phone's own runs one by one.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Sparse, SparseExtent};
use ngfxe_fw_core::{Error, Limits};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::wd2::{self as syn, DIE0, DIE1_AT, DIE1_FILE, ROM_BASE, ROOT_AT};

use super::{ALIAS, Comparison, FAID_AREA, Kind, Run, compare};
use crate::decrypt::DecryptOpts;
use crate::phoenix::FlashFile;
use crate::wd2::{Laid, lay};

/// How far on the synthetic phone reads its window's span: inside die 0, where the small map lays the ROM.
const NEAR: u32 = 0x1_0000;

fn seed() -> u64 {
    Rng::seed_from_env(0x5EED_D0D0)
}

fn file(b: &[u8]) -> FlashFile {
    FlashFile::parse(b.to_vec(), &Limits::default()).unwrap()
}

/// The pair laid, and its ROM as the CPU reads it from `0x50000000` for `iRomSize` (`len`) bytes: a dump of a phone
/// that holds nothing of its own.
fn pair(seed: u64) -> (Laid, Vec<u8>) {
    let mut r = Rng::seeded(seed);
    let c = syn::core(r.u64());
    let v = syn::variant(&c, r.u64(), "26", &[1]);
    let l = lay(&file(&c.file), Some(&file(&v.file)), &DecryptOpts::default()).unwrap();
    let len = c.rom.len();
    let mut dump = vec![0u8; len];
    let die0 = DIE0 as usize;
    l.flash.read_exact_at(0, &mut dump[..die0]).unwrap();
    l.flash.read_exact_at(u64::from(DIE1_AT), &mut dump[die0..]).unwrap();
    (l, dump)
}

fn run(virt: std::ops::Range<u32>, flash: std::ops::Range<u64>, kind: Kind) -> Run {
    Run { virt, flash, kind }
}

fn source(b: &[u8]) -> Memory {
    Memory::new(b.to_vec())
}

#[test]
fn a_dump_of_the_build_laid_is_its_flash() {
    let (l, dump) = pair(seed());
    let got = compare(&l, &source(&dump), NEAR).unwrap();
    assert_eq!(
        got,
        Comparison {
            len: dump.len() as u64,
            same: dump.len() as u64,
            runs: vec![],
        }
    );
    assert!(got.explained());
    assert_eq!(
        l.erased.first(),
        Some(&(0..0x1_0000)),
        "the core's erase areas, then the variant's"
    );
}

#[test]
fn each_of_the_phone_s_runs_is_named() {
    let (l, mut dump) = pair(seed() ^ 1);
    let len = dump.len() as u64;
    // the phone's own bytes in the FAID area, half of them
    for (i, b) in dump[FAID_AREA.start as usize..FAID_AREA.end as usize]
        .iter_mut()
        .enumerate()
    {
        if i % 2 == 0 {
            *b = i as u8;
        }
    }
    // the window's span as the running phone reads it: the flash NEAR bytes on, page by page
    let span = 0xA000..ROOT_AT;
    let far: Vec<u8> = dump[span.start + NEAR as usize..span.end + NEAR as usize].to_vec();
    dump[span.clone()].copy_from_slice(&far);
    // one byte of die 1's file the build does not explain
    let at = dump.windows(DIE1_FILE.1.len()).position(|w| w == DIE1_FILE.1).unwrap();
    dump[at] ^= 0x20;
    let got = compare(&l, &source(&dump), NEAR).unwrap();
    let f = |v: usize| u64::from(DIE1_AT) + (v - DIE0 as usize) as u64;
    assert_eq!(
        got.runs,
        [
            run(ROM_BASE + 0x12C..ROM_BASE + 0x164, FAID_AREA, Kind::FaidArea),
            run(
                ROM_BASE + 0xA000..ROM_BASE + ROOT_AT as u32,
                0xA000..ROOT_AT as u64,
                Kind::Alias
            ),
            run(
                ROM_BASE + at as u32..ROM_BASE + at as u32 + 1,
                f(at)..f(at) + 1,
                Kind::Differs
            ),
        ]
    );
    assert_eq!(got.bytes(Kind::Alias), (ROOT_AT - 0xA000) as u64);
    assert_eq!(
        got.same + got.runs.iter().map(Run::len).sum::<u64>(),
        len,
        "every byte the same or in a run"
    );
    assert!(!got.explained(), "the flipped byte");
    // the alias is looked for at its distance alone, and only below the root directory list
    let other = compare(&l, &source(&dump), ALIAS).unwrap();
    assert_eq!(other.bytes(Kind::Alias), 0);
    assert_eq!(
        other.bytes(Kind::Differs),
        (ROOT_AT - 0xA000) as u64 - shared(&dump, &l) + 1,
        "the span byte by byte, and the flipped byte"
    );
}

#[test]
fn the_faid_area_is_named_left_blank() {
    let (l, mut dump) = pair(seed() ^ 4);
    let area = FAID_AREA.start as usize..FAID_AREA.end as usize;
    let mut laid = vec![0u8; area.len()];
    l.flash.read_exact_at(FAID_AREA.start, &mut laid).unwrap();
    assert!(laid.iter().all(|b| *b == 0xFF), "a laid flash leaves it blank");
    // a phone's own bytes in all of it
    for (i, b) in dump[area].iter_mut().enumerate() {
        *b = i as u8;
    }
    let got = compare(&l, &source(&dump), NEAR).unwrap();
    assert_eq!(
        got.runs,
        [run(ROM_BASE + 0x12C..ROM_BASE + 0x164, FAID_AREA, Kind::FaidArea)]
    );
    assert_eq!(got.bytes(Kind::Differs), 0, "no byte of it a mismatch");
    assert!(got.explained());
    assert_eq!(Kind::FaidArea.to_string(), "FAID area, left blank");
}

/// The bytes of the window's span that the dump, given the alias, still holds as the flash under it does.
fn shared(dump: &[u8], l: &Laid) -> u64 {
    let mut flash = vec![0u8; ROOT_AT - 0xA000];
    l.flash.read_exact_at(0xA000, &mut flash).unwrap();
    dump[0xA000..ROOT_AT].iter().zip(&flash).filter(|(a, b)| a == b).count() as u64
}

#[test]
fn flash_the_build_leaves_alone_keeps_its_older_bytes() {
    let (mut l, dump) = pair(seed() ^ 2);
    // a hole where the ROM runs into die 1, which the dump holds bytes in: the build laid with no record there
    let part_len = (dump.len() - DIE0 as usize).min(0x1000) as u32;
    let hole = u64::from(DIE1_AT)..u64::from(DIE1_AT + part_len);
    let len = l.flash.len();
    let part = |range: std::ops::Range<u64>| SparseExtent {
        range: range.clone(),
        src: l.flash.clone(),
        src_off: range.start,
        seg: 0,
    };
    let holed: Source = Arc::new(Sparse::new(vec![part(0..hole.start), part(hole.end..len)], 0xFF, len).unwrap());
    l.flash = holed;
    let virt = ROM_BASE + DIE0..ROM_BASE + DIE0 + part_len;
    // erased by the core's last area: what the dump holds there is unexplained, byte by byte
    let got = compare(&l, &source(&dump), NEAR).unwrap();
    assert!(!got.explained());
    assert!(
        got.runs
            .iter()
            .all(|r| r.kind == Kind::Differs && virt.contains(&r.virt.start))
    );
    // in no erase area: the flash's older bytes, one run
    l.erased.retain(|r| !r.contains(&hole.start));
    let got = compare(&l, &source(&dump), NEAR).unwrap();
    assert_eq!(got.runs, [run(virt, hole, Kind::Unerased)]);
    assert!(got.explained());
}

#[test]
fn what_is_no_dump_is_refused() {
    let (l, dump) = pair(seed() ^ 3);
    let what = |e: Error| matches!(e, Error::InvalidArg { .. });
    let mut longer = dump.clone();
    longer.extend([0xFF; 0x1000]);
    assert!(
        what(compare(&l, &source(&longer), NEAR).unwrap_err()),
        "a flash space is longer than its ROM"
    );
    assert!(what(compare(&l, &*l.flash, NEAR).unwrap_err()), "the laid flash");
    assert!(what(compare(&l, &source(&vec![0xFF; 0x9000]), NEAR).unwrap_err()));
}
