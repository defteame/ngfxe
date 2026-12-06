// SPDX-License-Identifier: MPL-2.0

//! `pmdir::find` against a literal transcription of the reference tools' directory search (below, test-only: the loops
//! as written, quadratic retry included): the two agree on synthetic tables laid into noise (with duplicates,
//! out-of-range ids, short runs, several candidate tables) and on noise alone, for small and the default parameters.
//! Hostile input never panics.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fw_mcu::pmdir::{self, PmDirectory, PmRecordType};
use proptest::prelude::*;

#[path = "support/pmjoin.rs"]
mod pmjoin;

use pmjoin::{PmAreaSizes, Violation, join};

/// `find_pm_directory(data, minrun, max_id)` as the Python reference tool writes it: `(desc_off, ids_off, count)`.
fn python_find(data: &[u8], minrun: usize, max_id: u16) -> Option<(usize, usize, usize)> {
    let n = data.len();
    let valid = |j: usize| data[j + 9] == 0 && data[j + 10] == 0 && data[j + 11] == 0 && data[j + 8] <= 2;
    let desc_run = |off: usize| {
        let mut ok = 0;
        let mut j = off;
        while j + 12 <= n && valid(j) {
            ok += 1;
            j += 12;
        }
        ok
    };
    let mut best: Option<(usize, usize, usize)> = None;
    let mut i = 4usize;
    while i + 12 * minrun < n {
        if data[i - 2..i] == [0, 0] && valid(i) {
            let r = desc_run(i);
            if r >= minrun {
                for cnt in (minrun..=r).rev() {
                    let Some(s) = i.checked_sub(2 * (cnt + 1)) else {
                        continue;
                    };
                    let ids: Vec<u16> = (0..cnt)
                        .map(|k| u16::from_be_bytes([data[s + 2 * k], data[s + 2 * k + 1]]))
                        .collect();
                    if ids[0] != 0 {
                        continue;
                    }
                    let core = &ids[1..];
                    if core.iter().any(|&v| v == 0 || v > max_id) {
                        continue;
                    }
                    if core.iter().collect::<BTreeSet<_>>().len() != core.len() {
                        continue;
                    }
                    if best.is_none_or(|b| cnt > b.2) {
                        best = Some((i, s, cnt));
                    }
                    break;
                }
                i += 12 * r;
                continue;
            }
        }
        i += 4;
    }
    best
}

fn ours(data: &[u8], minrun: usize, max_id: u16) -> Option<(usize, usize, usize)> {
    pmdir::find_with(data, minrun, max_id).map(|d| (d.descriptors_at, d.ids_at, d.len()))
}

/// A table: the id list (`0`, `ids`, the `0` terminator) and `descs` descriptors, word-aligned at `at`.
fn lay(data: &mut Vec<u8>, at: usize, ids: &[u16], descs: usize, cat: u8) {
    let mut t = vec![0u8, 0];
    for id in ids {
        t.extend_from_slice(&id.to_be_bytes());
    }
    t.extend_from_slice(&[0, 0]);
    // the descriptors must start word-aligned: pad the front of the id area
    let pad = (4 - (at + t.len()) % 4) % 4;
    let start = at + pad;
    for k in 0..descs {
        let mut d = [0u8; 12];
        d[..4].copy_from_slice(&(k as u32 * 3).to_be_bytes());
        d[4..6].copy_from_slice(&(k as u16 % 5).to_be_bytes());
        d[8] = cat.min(3);
        t.extend_from_slice(&d);
    }
    if data.len() < start + t.len() {
        data.resize(start + t.len(), 0xA5);
    }
    data[start..start + t.len()].copy_from_slice(&t);
}

fn small_bytes() -> impl Strategy<Value = u8> {
    prop_oneof![4 => Just(0u8), 2 => 0u8..4, 1 => any::<u8>()]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn find_is_the_python_on_laid_tables(
        noise in prop::collection::vec(small_bytes(), 16..1_500),
        tables in prop::collection::vec(
            (0usize..1_500, prop::collection::vec(0u16..24, 0..40), 0usize..48, 0u8..4),
            1..4,
        ),
        minrun in 1usize..8,
        max_id in 1u16..24,
    ) {
        let mut data = noise;
        for (at, ids, descs, cat) in &tables {
            lay(&mut data, *at, ids, *descs, *cat);
        }
        prop_assert_eq!(ours(&data, minrun, max_id), python_find(&data, minrun, max_id));
    }

    #[test]
    fn find_is_the_python_on_noise(
        data in prop::collection::vec(small_bytes(), 0..3_000),
        minrun in 1usize..6,
        max_id in 1u16..8,
    ) {
        prop_assert_eq!(ours(&data, minrun, max_id), python_find(&data, minrun, max_id));
        prop_assert_eq!(ours(&data, 60, 400), python_find(&data, 60, 400));
    }

    #[test]
    fn hostile_input_never_panics(
        data in prop::collection::vec(any::<u8>(), 0..4_096),
        minrun in any::<usize>(),
        max_id in any::<u16>(),
        areas in prop::collection::btree_map(any::<u32>(), prop::collection::btree_map(any::<u32>(), any::<usize>(), 0..6), 0..6),
    ) {
        let _ = pmdir::find_with(&data, minrun, max_id);
        if let Some(d) = pmdir::find(&data).or_else(|| pmdir::find_with(&data, 1, u16::MAX)) {
            let _ = join(&d, &areas);
        }
    }
}

#[test]
fn a_full_size_table_is_found_as_the_python_finds_it() {
    let ids: Vec<u16> = (1..=134).map(|k| (k * 7) % 400 + 1).collect();
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), 134);
    let mut data = vec![0xA5u8; 0x2_0000];
    lay(&mut data, 0x1_0002, &ids, 135, 2);
    let got = ours(&data, 60, 400);
    assert_eq!(got, python_find(&data, 60, 400));
    assert_eq!(got.map(|g| g.2), Some(135));
    // a shorter table later in the image does not win; a longer one does
    let mut two = data.clone();
    lay(&mut two, 0x1_8000, &ids[..100], 101, 1);
    assert_eq!(ours(&two, 60, 400), got);
    let longer: Vec<u16> = (1..=200).collect();
    lay(&mut two, 0x1_9000, &longer, 201, 0);
    assert_eq!(ours(&two, 60, 400).map(|g| g.2), Some(201));
    assert_eq!(ours(&two, 60, 400), python_find(&two, 60, 400));
}

#[test]
fn join_on_a_found_table() {
    let ids: Vec<u16> = (1..=70).collect();
    let mut data = vec![0xA5u8; 0x4000];
    lay(&mut data, 0x100, &ids, 71, 2);
    let d = pmdir::find(&data).expect("found");
    // descriptor k: count A = k % 5, quota = 3k; id k is entry k
    let mut areas = PmAreaSizes::new();
    areas.insert(4, BTreeMap::from([(0, 3), (1, 3), (2, 3), (3, 3)])); // capacity 4, quota 12: exact
    areas.insert(6, BTreeMap::from([(0, 19)])); // capacity 1, quota 18: 19 bytes
    let j = join(&d, &areas);
    assert_eq!(j.exact, vec![(4, 4)]);
    assert_eq!(
        j.violations,
        vec![Violation::Quota {
            area: 6,
            quota: 18,
            bytes: 19
        }]
    );
}

#[test]
fn join_follows_the_identity_map() {
    // ids 0..=80, each descriptor derived from its id: quota 10 × id, count A id % 7, count B 3 where count A is 0
    let entries = (0..=80u16)
        .map(|id| PmRecordType {
            id,
            quota: u32::from(id) * 10,
            count_a: id % 7,
            count_b: if id % 7 == 0 { 3 } else { 0 },
            category: (id % 3) as u8,
        })
        .collect();
    let d = PmDirectory {
        ids_at: 0,
        descriptors_at: 0,
        entries,
    };
    let mut areas = PmAreaSizes::new();
    // id 7: count A 0, count B 3 (capacity 3), quota 70 -- three records of 10 bytes, exactly
    areas.insert(7, [(0, 10), (1, 10), (2, 10)].into_iter().collect());
    // id 9: capacity 2, quota 90 -- index 5 needs 6
    areas.insert(9, [(5, 1)].into_iter().collect());
    // id 10: capacity 3, quota 100 -- 101 bytes
    areas.insert(10, [(0, 101)].into_iter().collect());
    // id 11 (capacity 4): an empty area demands nothing
    areas.insert(11, BTreeMap::new());
    areas.insert(500, [(0, 1)].into_iter().collect());
    let j = join(&d, &areas);
    assert_eq!(j.exact, vec![(7, 3)]);
    assert_eq!(
        j.violations,
        vec![
            Violation::Capacity {
                area: 9,
                capacity: 2,
                need: 6
            },
            Violation::Quota {
                area: 10,
                quota: 100,
                bytes: 101
            },
            Violation::NoSuchId { area: 500 },
        ]
    );
}
