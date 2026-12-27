// SPDX-License-Identifier: MPL-2.0

//! A record written again on a kept store (`again`), on synthetic images (`ngfxe-testkit`'s builders): the new copy at
//! its page's free end, the old one retired, nothing else touched; a payload already there writes nothing; a record
//! with no copy yet goes to the active page with the most room; and every refusal. The reader re-reads a store written
//! again in `ngfxe-fw-facade`'s tests (the two share no code).

use std::collections::BTreeMap;

use ngfxe_bytes::endian::Order;
use ngfxe_fw_mcu::pmdir::{PmmGeometry, link_base};
use ngfxe_fw_write::again::{Again, AgainRefusal, write_again};
use ngfxe_fw_write::pmm::{self, Options, PmAreas};
use ngfxe_testkit::reference::mcu_checksum;
use ngfxe_testkit::synth::little;
use ngfxe_testkit::synth::mcu::{McuSpec, image};
use ngfxe_testkit::synth::phone::PhoneSpec;
use ngfxe_testkit::synth::pmm::{RecSpec, TablesSpec, lay_tables};

/// The flash base.
const BASE: u32 = 0x0100_0000;

/// A synthetic image with one device's tables (ids `3`, `7`: category 0, pages 0 and 1 at `0x01FFC000` and
/// `0x01FFE000`; `2`: category 1, from page 2), and a die of 16 MiB holding it with `recs` laid as a store.
fn die_with(recs: &[(u32, u32, &[u8])]) -> (PmmGeometry, Vec<u8>) {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(11)
    });
    let _ = lay_tables(&mut img, 0x8000, &TablesSpec::one_device(80));
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    let geom = PmmGeometry::from_image(&img).unwrap();
    let mut areas: PmAreas<'_> = BTreeMap::new();
    for (a, s, b) in recs {
        areas.entry(*a).or_default().insert(*s, *b);
    }
    let w = pmm::import_pm(&img, &areas, &Options::default()).unwrap();
    let mut die = vec![0xFF; 0x0100_0000];
    die[..img.len()].copy_from_slice(&img);
    let at = (w.base - BASE) as usize;
    die[at..at + w.flat.len()].copy_from_slice(&w.flat);
    (geom, die)
}

const STORE: [(u32, u32, &[u8]); 3] = [(3, 0, b"abc"), (3, 1, b""), (2, 0, &[0x22; 10])];

fn at(addr: u32) -> usize {
    (addr - BASE) as usize
}

/// The byte ranges where `a` and `b` differ.
fn changed(a: &[u8], b: &[u8]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x != y {
            match out.last_mut() {
                Some((_, end)) if *end == i => *end = i + 1,
                _ => out.push((i, i + 1)),
            }
        }
    }
    out
}

/// The new copy goes after the page's last record (3/0 at `+0x0C`, 20 B; 3/1, 16 B), `FF30` with its header, the odd
/// pad erased; the old copy's status is cleared to `CC30`; nothing else moves (erased bytes that stay `FF` included). The same payload again writes nothing.
#[test]
fn a_record_is_written_again_at_its_page_s_end() {
    let (geom, before) = die_with(&STORE);
    let mut die = before.clone();
    let got = write_again(&mut die, BASE, &geom, (3, 0), b"wxyz1").unwrap();
    let (old, new) = (0x01FF_C00C, 0x01FF_C030);
    assert_eq!(
        got,
        Again::Written {
            page: 0,
            addr: new,
            old: Some(old),
            total: 22
        }
    );
    let n = at(new);
    assert_eq!(
        &die[n..n + 16],
        &[0xFF, 0x30, 0, 3, 0, 0, 0xFF, 0xFF, 0, 0, 0, 5, 0, 0, 0, 22]
    );
    assert_eq!(&die[n + 16..n + 21], b"wxyz1");
    assert_eq!(die[n + 21], 0xFF, "the odd pad byte stays erased");
    assert_eq!(&die[at(old)..at(old) + 2], &[0xCC, 0x30]);
    assert_eq!(
        changed(&before, &die),
        [(at(old), at(old) + 1), (n + 1, n + 6), (n + 8, n + 21)]
    );
    // the same payload: nothing written
    let again = die.clone();
    assert_eq!(
        write_again(&mut die, BASE, &geom, (3, 0), b"wxyz1").unwrap(),
        Again::Same { addr: new }
    );
    assert_eq!(die, again);
}

/// A record with no copy yet goes to the active page of its category with the most room: id 2 sub 1 to page 2, after
/// 2/0, not to page 3, the formatted spare.
#[test]
fn a_new_record_goes_to_the_roomiest_active_page() {
    let (geom, before) = die_with(&STORE);
    let mut die = before.clone();
    let p2 = geom.page_addr(2).unwrap();
    let got = write_again(&mut die, BASE, &geom, (2, 1), &[7; 4]).unwrap();
    assert_eq!(
        got,
        Again::Written {
            page: 2,
            addr: p2 + 12 + 26,
            old: None,
            total: 20
        }
    );
    let n = at(p2 + 12 + 26);
    assert_eq!(changed(&before, &die), [(n + 1, n + 6), (n + 8, n + 20)]);
}

/// On a little-endian phone's flash (the 6230's shape: linked at 0, each number turned) the same record goes to the same
/// place, its header's numbers and the old copy's status in that order, the payload as given.
#[test]
fn a_little_endian_store_s_record_is_written_in_its_order() {
    let mut die = little::image(
        &PhoneSpec {
            records: vec![RecSpec::live(158, 0x0701, b"abc")],
            ..PhoneSpec::default()
        },
        &[],
    );
    let before = die.clone();
    let geom = PmmGeometry::from_image_in(Order::Little, &die[..0x2_0000]).unwrap();
    let got = write_again(&mut die, link_base(Order::Little), &geom, (158, 0x0701), b"wxyz1").unwrap();
    let Again::Written {
        addr,
        old: Some(old),
        total: 22,
        ..
    } = got
    else {
        panic!("{got:?}");
    };
    let (n, o) = (addr as usize, old as usize);
    assert_eq!(
        &die[n..n + 22],
        &[
            0x30, 0xFF, 158, 0, 0x01, 0x07, 0xFF, 0xFF, 5, 0, 0, 0, 22, 0, 0, 0, b'w', b'x', b'y', b'z', b'1', 0xFF
        ]
    );
    assert_eq!(
        (&before[o..o + 2], &die[o..o + 2]),
        (&[0x30, 0xFF][..], &[0x30, 0xCC][..])
    );
    let outside = |b: &[u8]| {
        let mut b = b.to_vec();
        b[n..n + 22].fill(0);
        b[o + 1] = 0;
        b
    };
    assert!(outside(&before) == outside(&die), "nothing else touched");
    assert_eq!(
        write_again(&mut die, 0, &geom, (158, 0x0701), b"wxyz1").unwrap(),
        Again::Same { addr }
    );
}

/// Each refusal: an id the directory does not declare; a copy half replaced (`FC30`); no page with room; bytes not
/// erased where the new copy goes. A refused write leaves the die as it was.
#[test]
fn refusals() {
    let (geom, die) = die_with(&STORE);
    let try_on = |mut d: Vec<u8>, rec: (u16, u16), payload: &[u8]| {
        let before = d.clone();
        let r = write_again(&mut d, BASE, &geom, rec, payload);
        if r.is_err() {
            assert_eq!(d, before, "a refusal writes nothing");
        }
        r
    };
    assert_eq!(
        try_on(die.clone(), (999, 0), b"x"),
        Err(AgainRefusal::NotInDirectory { id: 999 })
    );
    let mut half = die.clone();
    half[at(0x01FF_C00C)] = 0xFC;
    assert_eq!(
        try_on(half, (3, 0), b"x"),
        Err(AgainRefusal::NotSettled {
            id: 3,
            sub: 0,
            addr: 0x01FF_C00C,
            status: 0xFC30
        })
    );
    assert_eq!(
        try_on(die.clone(), (3, 0), &[1; 9000]),
        Err(AgainRefusal::NoRoom {
            id: 3,
            sub: 0,
            cat: 0,
            need: 9016
        })
    );
    let mut dirty = die.clone();
    dirty[at(0x01FF_C030) + 10] = 0;
    assert_eq!(
        try_on(dirty, (3, 0), b"x"),
        Err(AgainRefusal::NotErased { addr: 0x01FF_C030 })
    );
}
