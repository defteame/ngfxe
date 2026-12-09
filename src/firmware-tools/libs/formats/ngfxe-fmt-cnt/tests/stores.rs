// SPDX-License-Identifier: MPL-2.0

//! Made sector stores read: the live copy of each sector, the dead ones apart, two live ones told by the stated rule.

use ngfxe_fmt_cnt::{BLOCK, SECTOR, Store, is_block};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::cnt::{
    CLEANED, DEAD, FILLING, GIVEN_UP, REPLACED, SET_ASIDE, SLOTS, SlotSpec, WRITING, block, slots_of, store,
};

fn sector(b: u8) -> Vec<u8> {
    vec![b; SECTOR]
}

#[test]
fn the_live_copies_make_the_volume() {
    let dead = |status, n, b| SlotSpec {
        status,
        ..SlotSpec::live(n, &sector(b))
    };
    let mut area = block(
        0xFF00,
        0,
        &[
            SlotSpec::live(0, &sector(1)),
            dead(DEAD, 1, 2),
            dead(GIVEN_UP, 4, 9),
            SlotSpec::live(3, &sector(4)),
        ],
    );
    // an erased block and something else between the store's
    area.extend(vec![0xFF; BLOCK]);
    area.extend(vec![0x5A; BLOCK]);
    area.extend(block(0xFFC0, 7, &[SlotSpec::live(1, &sector(3))]));
    let s = Store::read(&area).unwrap();
    let volume = s.volume();
    assert_eq!(volume.len(), 4 * SECTOR);
    assert_eq!(volume.chunks(SECTOR).map(|s| s[0]).collect::<Vec<_>>(), [1, 3, 0, 4]);
    assert!(s.twice().is_empty());
    let b = s.blocks();
    assert_eq!(b.len(), 2);
    assert_eq!((b[0].live, b[0].dead, b[0].free, b[0].erased), (2, 2, 122, 0));
    assert_eq!((b[1].at, b[1].status, b[1].erased), (3 * BLOCK, 0xFFC0, 7));
    let gone: Vec<(u32, u16, u8)> = s
        .dead()
        .map(|d| (d.sector, d.status, s.bytes(&d).unwrap()[0]))
        .collect();
    assert_eq!(gone, [(1, DEAD, 2), (4, GIVEN_UP, 9)]);
    let at = s.slot(1).unwrap().range();
    assert_eq!(at.len(), SECTOR + 8);
    assert!(area[at].ends_with(&sector(3)));
    assert_eq!(s.slot(4), None, "given up");
}

/// A sector replaced, at each of its steps: the old copy is the sector until the new one is live, wherever the two lie.
#[test]
fn a_sector_being_replaced_is_never_gone() {
    let slot = |status, b| SlotSpec {
        status,
        ..SlotSpec::live(1, &sector(b))
    };
    let other = SlotSpec::live(0, &sector(9));
    // what is there, the sector's bytes, whether the store is at rest, and the copies no longer in use
    let begun = SlotSpec {
        sector: u32::MAX,
        ..slot(WRITING, 0xFF)
    };
    for (old, new, want, changing, gone) in [
        (slot(REPLACED, 1), None, 1, 1, 0),
        (slot(REPLACED, 1), Some(begun), 1, 2, 0),
        (slot(REPLACED, 1), Some(slot(WRITING, 2)), 1, 2, 0),
        (slot(REPLACED, 1), Some(SlotSpec::live(1, &sector(2))), 2, 1, 1),
        (slot(DEAD, 1), Some(SlotSpec::live(1, &sector(2))), 2, 0, 1),
    ] {
        let first = block(0xFFC0, 1, &[other.clone(), old]);
        let second = block(0xFFC0, 1, &new.into_iter().collect::<Vec<_>>());
        for area in [[first.clone(), second.clone()].concat(), [second, first].concat()] {
            let s = Store::read(&area).unwrap();
            let volume = s.volume();
            assert_eq!((volume.len(), volume[0], volume[SECTOR]), (2 * SECTOR, 9, want));
            assert_eq!((s.changing(), s.dead().count(), s.twice().len()), (changing, gone, 0));
            assert_eq!(s.blocks().iter().map(|b| b.live).sum::<u16>(), 2);
        }
    }
}

/// A block cleaned, at each of its steps: a sector's copy in the block set aside is live before its bytes are there, and the
/// old one is the sector until its block is erased.
#[test]
fn a_block_being_cleaned_keeps_its_sectors() {
    let full = |status| {
        let mut slots = vec![SlotSpec::live(0, &sector(1)), SlotSpec::live(1, &sector(2))];
        slots.extend((2..SLOTS as u32).map(|n| SlotSpec {
            status: DEAD,
            ..SlotSpec::live(n, &sector(9))
        }));
        block(status, 1, &slots)
    };
    let erased = vec![0xFF; BLOCK];
    let begun = SlotSpec::live(u32::MAX, &[]);
    let half = SlotSpec::live(1, &sector(2)[..100]);
    let copy = |n, b| SlotSpec::live(n, &sector(b));
    // the two blocks, and the sectors with two live copies
    let steps = [
        (full(CLEANED), block(SET_ASIDE, 1, &[]), 0),
        (full(CLEANED), block(SET_ASIDE, 1, &[copy(0, 1), begun]), 1),
        (full(CLEANED), block(SET_ASIDE, 1, &[copy(0, 1), half]), 2),
        (full(CLEANED), block(SET_ASIDE, 1, &[copy(0, 1), copy(1, 2)]), 2),
        (erased.clone(), block(SET_ASIDE, 1, &[copy(0, 1), copy(1, 2)]), 0),
        (erased, block(FILLING, 1, &[copy(0, 1), copy(1, 2)]), 0),
    ];
    for (k, (old, new, twice)) in steps.into_iter().enumerate() {
        for area in [[old.clone(), new.clone()].concat(), [new, old].concat()] {
            let s = Store::read(&area).unwrap();
            assert!(s.volume() == [sector(1), sector(2)].concat(), "step {k}");
            assert_eq!(s.twice().len(), twice, "step {k}");
        }
    }
}

#[test]
fn of_two_live_copies_the_one_written_last() {
    let full = |first: SlotSpec| {
        let mut slots = vec![first];
        slots.extend((1..SLOTS as u32).map(|n| SlotSpec::live(1000 + n, &sector(0))));
        block(0xFF00, 1, &slots)
    };
    let read = |area: &[u8]| {
        let s = Store::read(area).unwrap();
        assert_eq!(s.twice().iter().copied().collect::<Vec<_>>(), [5]);
        s.bytes(s.slot(5).unwrap()).unwrap()[0]
    };
    // in one block, the later slot
    let one = block(
        0xFFC0,
        1,
        &[SlotSpec::live(5, &sector(1)), SlotSpec::live(5, &sector(2))],
    );
    assert_eq!(read(&one), 2);
    // in two, the block still being filled, whichever comes first
    let filling = block(0xFFC0, 1, &[SlotSpec::live(5, &sector(2))]);
    let old = full(SlotSpec::live(5, &sector(1)));
    assert_eq!(read(&[old.clone(), filling.clone()].concat()), 2);
    assert_eq!(read(&[filling, old].concat()), 2);
}

#[test]
fn no_store_where_none_is() {
    assert!(Store::read(&[]).is_none());
    assert!(Store::read(&vec![0xFF; 3 * BLOCK]).is_none());
    assert!(Store::read(&store(&[])).is_none(), "formatted, nothing live");
    let one = store(&[SlotSpec::live(0, &sector(1))]);
    assert!(
        is_block(&one) && Store::read(&one[..BLOCK - 1]).is_none(),
        "half a block is none"
    );
}

/// A sector numbered past what the store could hold makes no larger a volume.
#[test]
fn a_hostile_number_is_left_out() {
    let mut slots = slots_of(&sector(7).repeat(3));
    slots.push(SlotSpec::live(u32::MAX, &sector(8)));
    slots.push(SlotSpec::live(0x00FF_FFFF, &sector(8)));
    let area = store(&slots);
    let s = Store::read(&area).unwrap();
    assert_eq!(s.volume(), sector(7).repeat(3));
    assert_eq!(s.live().count(), 4, "a number not written yet is none");
    let mut rng = Rng::from_env(0x0F47);
    for _ in 0..200 {
        let mut bad = area.clone();
        for _ in 0..50 {
            let at = rng.below(2000) as usize;
            bad[at] = rng.u8();
        }
        if let Some(s) = Store::read(&bad) {
            assert!(s.volume().len() <= bad.len());
            let _ = s.dead().count();
        }
    }
}
