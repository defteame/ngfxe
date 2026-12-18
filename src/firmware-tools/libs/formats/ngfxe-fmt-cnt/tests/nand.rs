// SPDX-License-Identifier: MPL-2.0

//! Made NANDs read: the last live copy of each sector, one given up gone, and no sector gone at any step of a write or of a
//! unit's copy.

use ngfxe_fmt_cnt::SECTOR;
use ngfxe_fmt_cnt::nand::{BLOCK, PAGE, Store};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::nand::{GIVEN_UP, LIVE, PageSpec, WRITING, store, unit};

fn data(b: u8) -> Vec<u8> {
    vec![b; SECTOR]
}

fn live(sector: u32, b: u8) -> PageSpec {
    PageSpec::live(sector, &data(b))
}

/// Each sector's first byte.
fn bytes(s: &Store<'_>) -> Vec<u8> {
    s.volume().chunks(SECTOR).map(|s| s[0]).collect()
}

#[test]
fn a_volume_reads_back() {
    let mut rng = Rng::seeded(6230);
    let volume = rng.bytes(700 * SECTOR);
    let nand = store(&volume, 50);
    let s = Store::read(&nand).unwrap();
    assert_eq!(s.volume(), volume);
    assert!(s.twice().is_empty() && s.changing() == 0);
    let p = s.page(123).unwrap();
    assert_eq!(
        (p.len(), &nand[p.start..p.start + SECTOR]),
        (PAGE, &volume[123 * SECTOR..124 * SECTOR])
    );
}

/// Two units: the sectors with an even number are the first's.
#[test]
fn the_last_copy_of_a_sector_is_the_one() {
    let given_up = PageSpec {
        state: GIVEN_UP,
        ..live(4, 9)
    };
    // sector 5 is none of the first unit's
    let first = unit(
        0,
        1,
        LIVE,
        &[live(0, 1), live(2, 2), live(0, 3), live(4, 4), given_up, live(5, 8)],
    );
    let second = unit(1, 1, LIVE, &[live(1, 5), live(5, 6)]);
    let s = [first, second].concat();
    let s = Store::read(&s).unwrap();
    assert_eq!(bytes(&s), [3, 5, 2, 0xFF, 0xFF, 6], "one never written, one given up");
    assert_eq!((s.page(4), s.page(3)), (None, None));
}

/// A sector written again, at each of its steps: the old copy is the sector until the new one is live.
#[test]
fn a_sector_being_written_is_never_gone() {
    let other = unit(1, 1, LIVE, &[live(1, 5)]);
    let writing = |b: u8, len: usize| PageSpec {
        state: WRITING,
        sector: 0,
        data: vec![b; len],
    };
    for (new, want, changing) in [
        (None, 1, 0),
        (Some(writing(2, 100)), 1, 1),
        (Some(writing(2, SECTOR)), 1, 1),
        (Some(live(0, 2)), 2, 0),
    ] {
        let pages: Vec<PageSpec> = [live(0, 1)].into_iter().chain(new).collect();
        let nand = [other.clone(), unit(0, 1, LIVE, &pages)].concat();
        let s = Store::read(&nand).unwrap();
        assert_eq!((bytes(&s), s.changing()), (vec![want, 5], changing));
    }
}

/// A full unit written anew with a sector's new copy, at each of its steps: its sectors are copied to the free block, the
/// header comes last, then the old one is given up. Whichever of the two blocks comes first.
#[test]
fn a_unit_being_copied_is_never_gone() {
    let old = |state| unit(0, 7, state, &[live(0, 1), live(2, 2), live(0, 3)]);
    let new = |state| unit(0, 8, state, &[live(0, 3), live(2, 4)]);
    let begun = |pages: usize| {
        let mut b = vec![0xFF; BLOCK];
        let to = (pages + 1) * PAGE;
        b[PAGE..to].copy_from_slice(&new(LIVE)[PAGE..to]);
        b
    };
    let other = unit(1, 1, LIVE, &[live(1, 5)]);
    for (a, b, want, twice, changing) in [
        (old(LIVE), vec![0xFF; BLOCK], 2, 0, 0),
        (old(LIVE), begun(1), 2, 0, 1),
        (old(LIVE), begun(2), 2, 0, 1),
        (old(LIVE), new(WRITING), 2, 0, 0),
        (old(LIVE), new(LIVE), 4, 2, 0),
        (old(GIVEN_UP), new(LIVE), 4, 0, 0),
        (vec![0xFF; BLOCK], new(LIVE), 4, 0, 0),
    ] {
        for nand in [
            [a.clone(), other.clone(), b.clone()].concat(),
            [b, other.clone(), a].concat(),
        ] {
            let s = Store::read(&nand).unwrap();
            assert_eq!(bytes(&s), [3, 5, want]);
            assert_eq!((s.twice().len(), s.changing()), (twice, changing));
        }
    }
}

#[test]
fn hostile_bytes_make_no_store_or_a_bounded_one() {
    assert!(Store::read(&[]).is_none());
    assert!(Store::read(&vec![0xFF; 3 * BLOCK]).is_none());
    assert!(Store::read(&unit(0, 1, LIVE, &[])[..BLOCK - 1]).is_none(), "cut short");
    // a unit's number past the blocks there are
    assert!(Store::read(&unit(5, 1, LIVE, &[live(5, 1)])).is_none());
    // sectors past what the units hold
    let far = unit(0, 1, LIVE, &[live(0, 1), live(0x00FF_FFFF, 2), live(16, 3)]);
    assert_eq!(Store::read(&far).unwrap().volume().len(), SECTOR);
    let mut rng = Rng::from_env(1);
    for _ in 0..200 {
        let mut nand = store(&rng.bytes(40 * SECTOR), 5);
        for _ in 0..rng.below(60) {
            let at = rng.below(nand.len() as u64) as usize;
            nand[at] = rng.below(256) as u8;
        }
        if let Some(s) = Store::read(&nand) {
            assert!(s.volume().len() <= nand.len());
        }
    }
}
