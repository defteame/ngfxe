// SPDX-License-Identifier: MPL-2.0

//! A record written again on the older store (`pmmcat`), on stores made here as the phones format them: the new copy at
//! the free end of the old copy's page, the old one retired, nothing else touched, and never a byte outside the area
//! (a unit area's page above it holds the same record and stays as it was); a payload already there writes nothing;
//! pages of 64 KiB, whose records cross the 8 KiB granule; the 8310's form, whose headers are 12 bytes; and every
//! refusal, each writing nothing, an area that reaches into a phone's unit area among them.

use ngfxe_fw_write::again::Again;
use ngfxe_fw_write::pmmcat::{PmmcatRefusal, write_again};

/// The flash base.
const BASE: u32 = 0x0100_0000;
/// The 2300's permanent memory's area, as its containers give it, in two pages of 8 KiB here.
const AREA: (u32, u32) = (0x011F_0000, 0x011F_3FFF);
/// A page above the area, as the unit area lies above the 2300's.
const UNIT: u32 = 0x011F_4000;

fn at(addr: u32) -> usize {
    (addr - BASE) as usize
}

/// A page in use: its header, category 1, records of `form`.
fn active(die: &mut [u8], page: u32, form: u16) {
    let p = at(page);
    die[p..p + 4].copy_from_slice(&[0xF0, 0xF0, 0xFF, 0xF8]);
    die[p + 4..p + 12].copy_from_slice(b"\x00\x02PMMCAT");
    die[p + 12..p + 16].copy_from_slice(&2u32.to_be_bytes());
    die[p + 16..p + 20].copy_from_slice(&[0, 1, 0, 0]);
    die[p + 24..p + 26].copy_from_slice(&form.to_be_bytes());
}

/// A spare page: formatted, nothing in it.
fn spare(die: &mut [u8], page: u32) {
    let p = at(page);
    die[p..p + 4].copy_from_slice(&[0xF0, 0xF0, 0xFF, 0xFE]);
    die[p + 12..p + 16].copy_from_slice(&3u32.to_be_bytes());
}

/// Records laid in `page` from `+0x20`, each `(status, id, sub, payload)`; where they end.
fn records(die: &mut [u8], page: u32, recs: &[(u8, u8, u8, &[u8])]) -> u32 {
    let mut off = 0x20u32;
    for (st, id, sub, body) in recs {
        let next = off + 8 + body.len() as u32;
        let a = at(page + off);
        let len = body.len() as u16;
        die[a..a + 8].copy_from_slice(&[
            *st,
            *id,
            *sub,
            0xFF,
            (len >> 8) as u8,
            len as u8,
            (next >> 8) as u8,
            next as u8,
        ]);
        die[a + 8..a + 8 + body.len()].copy_from_slice(body);
        off = next;
    }
    page + off
}

/// Records of form 2 laid in `page` from `+0x20`, each `(status, id, sub, payload)`; where they end.
fn records2(die: &mut [u8], page: u32, recs: &[(u8, u8, u16, &[u8])]) -> u32 {
    let mut off = 0x20u32;
    for (st, id, sub, body) in recs {
        let next = off + 12 + body.len() as u32;
        let a = at(page + off);
        let len = body.len() as u16;
        die[a..a + 12].copy_from_slice(&[
            *st,
            *id,
            (sub >> 8) as u8,
            *sub as u8,
            0x55,
            0xFF,
            0xFF,
            0xFF,
            (len >> 8) as u8,
            len as u8,
            (next >> 8) as u8,
            next as u8,
        ]);
        die[a + 12..a + 12 + body.len()].copy_from_slice(body);
        off = next;
    }
    page + off
}

/// A 2 MiB die: the area's first page in use with record 0x16/0 written twice (the first copy retired) and 0x26/1
/// between, its second page spare, and a page above the area holding a live 0x16/0 of its own.
fn store() -> Vec<u8> {
    let mut die = vec![0xFF; 0x20_0000];
    active(&mut die, AREA.0, 3);
    records(
        &mut die,
        AREA.0,
        &[
            (0xA4, 0x16, 0, &[1, 1, 1, 1]),
            (0xF4, 0x26, 1, &[5, 5]),
            (0xF4, 0x16, 0, &[1, 2, 3, 0]),
        ],
    );
    spare(&mut die, AREA.0 + 0x2000);
    active(&mut die, UNIT, 3);
    records(&mut die, UNIT, &[(0xF4, 0x16, 0, &[7, 7, 7, 7])]);
    die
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

/// The new copy goes after the page's last record, `F4` with its header (its next field the offset after it in the
/// page); the old copy's status is cleared to `A4`; nothing else moves, the page above the area included. The same
/// payload again writes nothing.
#[test]
fn a_record_is_written_again_at_its_page_s_end() {
    let before = store();
    let mut die = before.clone();
    let got = write_again(&mut die, BASE, AREA, (0x16, 0), &[1, 2, 3, 9]).unwrap();
    let (old, new) = (AREA.0 + 0x36, AREA.0 + 0x42);
    assert_eq!(
        got,
        Again::Written {
            page: 0,
            addr: new,
            old: Some(old),
            total: 12
        }
    );
    let n = at(new);
    assert_eq!(&die[n..n + 12], &[0xF4, 0x16, 0, 0xFF, 0, 4, 0, 0x4E, 1, 2, 3, 9]);
    assert_eq!(die[at(old)], 0xA4);
    assert_eq!(
        changed(&before, &die),
        [(at(old), at(old) + 1), (n, n + 3), (n + 4, n + 12)]
    );
    let again = die.clone();
    assert_eq!(
        write_again(&mut die, BASE, AREA, (0x16, 0), &[1, 2, 3, 9]).unwrap(),
        Again::Same { addr: new }
    );
    assert_eq!(die, again);
}

/// A record with no copy yet, in an area with one page in use: written at that page's free end, nothing retired.
#[test]
fn a_first_copy_in_the_only_page_in_use() {
    let before = store();
    let mut die = before.clone();
    let got = write_again(&mut die, BASE, AREA, (0x30, 0), &[1, 2]).unwrap();
    let new = AREA.0 + 0x42;
    assert_eq!(
        got,
        Again::Written {
            page: 0,
            addr: new,
            old: None,
            total: 10
        }
    );
    let n = at(new);
    assert_eq!(&die[n..n + 10], &[0xF4, 0x30, 0, 0xFF, 0, 2, 0, 0x4C, 1, 2]);
    assert_eq!(changed(&before, &die), [(n, n + 3), (n + 4, n + 10)]);
}

/// Pages of 64 KiB (the 1600's): the records run past the 8 KiB granule, a payload that happens to hold a page's
/// header on a granule is a payload, and the page ends at the next page's header.
#[test]
fn pages_of_64_kib() {
    let area = (0x013C_0000, 0x013E_FFFF);
    let mut die = vec![0xFF; 0x40_0000];
    active(&mut die, area.0, 3);
    let mut big = vec![0u8; 0x2100];
    // on the granule 0x013C2000: the record's header is 8 B from 0x013C0020, so its payload's byte 0x1FD8
    big[0x1FD8..0x1FE0].copy_from_slice(&[0xF0, 0xF0, 0xFF, 0xF8, 0, 2, b'P', b'M']);
    let end = records(&mut die, area.0, &[(0xF4, 0x40, 0, &big), (0xF4, 0x16, 0, &[0; 6])]);
    spare(&mut die, area.0 + 0x1_0000);
    spare(&mut die, area.0 + 0x2_0000);
    let before = die.clone();
    let got = write_again(&mut die, BASE, area, (0x16, 0), &[0, 0, 0, 0, 0, 2]).unwrap();
    assert_eq!(
        got,
        Again::Written {
            page: 0,
            addr: end,
            old: Some(end - 14),
            total: 14
        }
    );
    let next = end + 14 - area.0;
    assert_eq!(
        &die[at(end)..at(end) + 8],
        &[0xF4, 0x16, 0, 0xFF, 0, 6, (next >> 8) as u8, next as u8]
    );
    assert_eq!(changed(&before, &die).len(), 3);
}

/// The 8310's form: the new copy's header is 12 bytes, its sub-index 16 bits wide and `55 FF FF FF` after it; the old
/// copy is cleared to `A4`; a copy deleted (`B4`) of another record is passed over, and one of the record refused.
#[test]
fn form_2() {
    let area = (0x0167_0000, 0x017E_FFFF);
    let mut die = vec![0xFF; 0x80_0000];
    active(&mut die, area.0, 2);
    let end = records2(
        &mut die,
        area.0,
        &[
            (0xF4, 0x0B, 0x002A, &[0, 0]),
            (0xB4, 0x32, 0, &[0, 2]),
            (0xF4, 0x0B, 0x012B, &[0]),
            (0xA4, 0x27, 0x0001, &[7]),
        ],
    );
    spare(&mut die, area.0 + 0x1_0000);
    let mut g = area.0 + 0x2_0000;
    while g < area.1 {
        spare(&mut die, g);
        g += 0x1_0000;
    }
    let before = die.clone();
    let got = write_again(&mut die, BASE, area, (0x0B, 0x012B), &[1]).unwrap();
    let old = area.0 + 0x20 + 14 + 14;
    assert_eq!(
        got,
        Again::Written {
            page: 0,
            addr: end,
            old: Some(old),
            total: 13
        }
    );
    let next = end + 13 - area.0;
    assert_eq!(
        &die[at(end)..at(end) + 13],
        &[
            0xF4,
            0x0B,
            0x01,
            0x2B,
            0x55,
            0xFF,
            0xFF,
            0xFF,
            0,
            1,
            (next >> 8) as u8,
            next as u8,
            1
        ]
    );
    assert_eq!(die[at(old)], 0xA4);
    assert_eq!(changed(&before, &die).len(), 3);
    // the deleted copy is the record's own: refused
    let before = die.clone();
    assert_eq!(
        write_again(&mut die, BASE, area, (0x32, 0), &[0, 1]),
        Err(PmmcatRefusal::NotSettled {
            id: 0x32,
            sub: 0,
            addr: area.0 + 0x20 + 14,
            status: 0xB4,
            mark: 0x55FF_FFFF
        })
    );
    assert_eq!(die, before);
    // another mark than a whole record's
    let mut marked = die.clone();
    marked[at(end) + 5] = 0x00;
    assert_eq!(
        write_again(&mut marked, BASE, area, (0x0B, 0x012B), &[2]),
        Err(PmmcatRefusal::NotSettled {
            id: 0x0B,
            sub: 0x012B,
            addr: end,
            status: 0xF4,
            mark: 0x5500_FFFF
        })
    );
    // record 0x60/0, which the 8310 keeps from the first time its setting is changed: a first copy in the one page
    let free = end + 13;
    let before = die.clone();
    let words = [0u8, 0, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 5, 0, 5, 0, 1, 0, 0x1E];
    assert_eq!(
        write_again(&mut die, BASE, area, (0x60, 0), &words),
        Ok(Again::Written {
            page: 0,
            addr: free,
            old: None,
            total: 32
        })
    );
    let next = free + 32 - area.0;
    assert_eq!(
        &die[at(free)..at(free) + 12],
        &[
            0xF4,
            0x60,
            0,
            0,
            0x55,
            0xFF,
            0xFF,
            0xFF,
            0,
            20,
            (next >> 8) as u8,
            next as u8
        ]
    );
    assert_eq!(&die[at(free) + 12..at(free) + 32], &words);
    // the header up to its mark, then its length, next and payload: the mark's FF FF FF stay erased
    assert_eq!(
        changed(&before, &die),
        [(at(free), at(free) + 5), (at(free) + 8, at(free) + 32)]
    );
    // an area that reaches into the 8310's unit area, from 0x017F0000, is refused before anything is read
    let before = die.clone();
    for last in [0x017F_0000, 0x017F_FFFF] {
        assert_eq!(
            write_again(&mut die, BASE, (area.0, last), (0x0B, 0x012B), &[2]),
            Err(PmmcatRefusal::UnitArea { first: area.0, last })
        );
    }
    assert_eq!(die, before);
}

/// Each refusal, and a refused write leaves the die as it was.
#[test]
fn refusals() {
    let die = store();
    let try_on = |mut d: Vec<u8>, area: (u32, u32), rec: (u16, u16), payload: &[u8]| {
        let before = d.clone();
        let r = write_again(&mut d, BASE, area, rec, payload);
        assert!(r.is_err(), "{r:?}");
        assert_eq!(d, before, "a refusal writes nothing");
        r.unwrap_err()
    };
    let rec = (0x16, 0);
    let pay: &[u8] = &[9, 9, 9, 9];
    assert_eq!(
        try_on(die.clone(), AREA, (0x116, 0), pay),
        PmmcatRefusal::Wide {
            id: 0x116,
            sub: 0,
            len: 4
        }
    );
    for area in [(AREA.0 + 0x100, AREA.1), (0x013F_0000, 0x0140_1FFF)] {
        assert_eq!(
            try_on(die.clone(), area, rec, pay),
            PmmcatRefusal::Outside {
                first: area.0,
                last: area.1
            }
        );
    }
    assert_eq!(
        try_on(die.clone(), (0x011E_0000, 0x011E_3FFF), rec, pay),
        PmmcatRefusal::NotAPage { addr: 0x011E_0000 }
    );
    // the 2300's and the 1100's unit area, from 0x011FC000: an area that reaches into it is refused
    for area in [(AREA.0, 0x011F_FFFF), (0x011F_C000, 0x011F_FFFF), (AREA.0, 0x011F_C000)] {
        assert_eq!(
            try_on(die.clone(), area, rec, pay),
            PmmcatRefusal::UnitArea {
                first: area.0,
                last: area.1
            }
        );
    }
    let mut form4 = die.clone();
    form4[at(AREA.0) + 0x19] = 4;
    assert_eq!(
        try_on(form4, AREA, rec, pay),
        PmmcatRefusal::Form { addr: AREA.0, form: 4 }
    );
    let mut untagged = die.clone();
    untagged[at(AREA.0) + 6] = b'Q';
    assert_eq!(
        try_on(untagged, AREA, rec, pay),
        PmmcatRefusal::Form {
            addr: AREA.0,
            form: 0xFFFF
        }
    );
    let mut broken = die.clone();
    broken[at(AREA.0) + 0x2C + 7] = 0x40;
    assert_eq!(
        try_on(broken, AREA, rec, pay),
        PmmcatRefusal::Broken {
            addr: AREA.0 + 0x2C,
            next: 0x40
        }
    );
    let mut dirty = die.clone();
    dirty[at(AREA.0) + 0x100] = 0;
    assert_eq!(
        try_on(dirty, AREA, rec, pay),
        PmmcatRefusal::Dirty { addr: AREA.0 + 0x100 }
    );
    let mut half = die.clone();
    half[at(AREA.0) + 0x36] = 0xB4;
    assert_eq!(
        try_on(half, AREA, rec, pay),
        PmmcatRefusal::NotSettled {
            id: 0x16,
            sub: 0,
            addr: AREA.0 + 0x36,
            status: 0xB4,
            mark: 0xFF
        }
    );
    let mut twice = die.clone();
    twice[at(AREA.0) + 0x20] = 0xF4;
    assert_eq!(
        try_on(twice, AREA, rec, pay),
        PmmcatRefusal::NotSettled {
            id: 0x16,
            sub: 0,
            addr: AREA.0 + 0x36,
            status: 0xF4,
            mark: 0xFF
        }
    );
    // no copy, and two pages in use: which one the record belongs in is not known
    let mut two = die.clone();
    active(&mut two, AREA.0 + 0x2000, 3);
    assert_eq!(
        try_on(two, AREA, (0x30, 0), pay),
        PmmcatRefusal::NoCopy {
            id: 0x30,
            sub: 0,
            in_use: 2
        }
    );
    assert_eq!(
        try_on(die.clone(), AREA, rec, &[9; 5]),
        PmmcatRefusal::Length {
            id: 0x16,
            sub: 0,
            len: 5,
            live: 4
        }
    );
    // a page whose records end 18 B before the next page: the new copy (12 B) and one more header (8 B) do not fit
    let mut full = vec![0xFF; 0x20_0000];
    active(&mut full, AREA.0, 3);
    let filler = vec![0u8; 0x2000 - 0x20 - 8 - 12 - 18];
    let end = records(
        &mut full,
        AREA.0,
        &[(0xF4, 0x40, 0, &filler), (0xF4, 0x16, 0, &[1, 2, 3, 0])],
    );
    assert_eq!(end, AREA.0 + 0x2000 - 18);
    spare(&mut full, AREA.0 + 0x2000);
    assert_eq!(
        try_on(full, AREA, rec, pay),
        PmmcatRefusal::NoRoom {
            id: 0x16,
            sub: 0,
            page: AREA.0,
            need: 12
        }
    );
}
