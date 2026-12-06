// SPDX-License-Identifier: MPL-2.0

//! `Concat`, `Sparse` and `Unreadable`, including the rule that a hole stays a hole.

use std::ops::Range;
use std::sync::Arc;

use ngfxe_bytes::{Concat, Cost, Extent, IoError, Memory, NoDrive, ReadAt, Source, Sparse, SparseExtent, Unreadable};

fn bytes(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed)).collect()
}

fn read_all(s: &dyn ReadAt) -> Vec<u8> {
    let mut v = vec![0u8; s.len() as usize];
    s.read_exact_at(0, &mut v).unwrap();
    v
}

#[test]
fn concat_reads_across_parts_and_skips_empty_ones() {
    let a: Source = Memory::source(bytes(10, 1));
    let b: Source = Memory::source(bytes(6, 50));
    let c = Concat::new(vec![(a.clone(), 2..8), (b.clone(), 0..0), (b.clone(), 1..6)]).unwrap();
    assert_eq!(c.len(), 11);
    let mut want = bytes(10, 1)[2..8].to_vec();
    want.extend_from_slice(&bytes(6, 50)[1..6]);
    assert_eq!(read_all(&c), want);
    let mut mid = [0u8; 4];
    assert_eq!(c.read_at(4, &mut mid).unwrap(), 4, "a read that spans the boundary");
    assert_eq!(&mid, &want[4..8]);
    let mut tail = [0u8; 8];
    assert_eq!(c.read_at(9, &mut tail).unwrap(), 2, "short only at the end");
    assert_eq!(c.read_at(11, &mut tail).unwrap(), 0);
    assert_eq!(c.extent_at(3), Extent::Data { end: 6 });
    assert_eq!(c.extent_at(6), Extent::Data { end: 11 });
    assert!(
        Concat::new(vec![(a.clone(), 5..11)]).is_err(),
        "a range outside its source"
    );
    #[allow(clippy::reversed_empty_ranges)] // the point of the check
    let reversed = 5..4;
    assert!(Concat::new(vec![(a, reversed)]).is_err(), "a reversed range");
    c.drive(100, &NoDrive).unwrap();
}

/// A file split across volumes, as the InstallShield reader builds it: one source twice and out of order, an empty
/// part between.
#[test]
fn concat_reads_a_split_files_parts_in_their_order() {
    let a: Source = Memory::source(b"0123456789".to_vec());
    let b: Source = Memory::source(b"abcdef".to_vec());
    let c = Concat::new(vec![(a.clone(), 8..10), (b.clone(), 0..0), (b, 1..5), (a, 0..1)]).unwrap();
    assert_eq!(c.len(), 7);
    let mut buf = [0u8; 7];
    c.read_exact_at(0, &mut buf).unwrap();
    assert_eq!(&buf, b"89bcde0");
    let mut mid = [0u8; 3];
    c.read_exact_at(1, &mut mid).unwrap();
    assert_eq!(&mid, b"9bc");
    assert_eq!(c.read_at(7, &mut mid).unwrap(), 0);
    let two: Source = Memory::source(vec![1, 2]);
    assert_eq!(
        Concat::new(vec![(two, 1..6)]).err(),
        Some(IoError::UnexpectedEof {
            offset: 1,
            wanted: 5,
            len: 2
        })
    );
}

#[test]
fn concat_forwards_holes_clipped_to_the_part() {
    let holey: Source = Arc::new(
        Sparse::new(
            vec![SparseExtent {
                range: 0..4,
                src: Memory::source(vec![1; 4]),
                src_off: 0,
                seg: 0,
            }],
            0xFF,
            10,
        )
        .unwrap(),
    );
    let c = Concat::new(vec![(holey, 2..10), (Memory::source(vec![9; 3]), 0..3)]).unwrap();
    assert_eq!(c.extent_at(0), Extent::Data { end: 2 });
    assert_eq!(c.extent_at(2), Extent::Hole { end: 8, fill: 0xFF });
    assert_eq!(c.extent_at(8), Extent::Data { end: 11 });
    assert_eq!(read_all(&c), vec![1, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 9, 9, 9]);
}

fn sparse() -> Sparse {
    let src = Memory::source(bytes(64, 3));
    Sparse::new(
        vec![
            SparseExtent {
                range: 4..8,
                src: src.clone(),
                src_off: 0,
                seg: 0,
            },
            SparseExtent {
                range: 8..12,
                src: src.clone(),
                src_off: 20,
                seg: 1,
            },
            SparseExtent {
                range: 20..24,
                src,
                src_off: 40,
                seg: 2,
            },
        ],
        0xFF,
        32,
    )
    .unwrap()
}

#[test]
fn sparse_fills_holes_and_reports_them() {
    let s = sparse();
    let all = read_all(&s);
    let src = bytes(64, 3);
    assert_eq!(&all[0..4], &[0xFF; 4]);
    assert_eq!(&all[4..8], &src[0..4]);
    assert_eq!(&all[8..12], &src[20..24]);
    assert_eq!(&all[12..20], &[0xFF; 8]);
    assert_eq!(&all[20..24], &src[40..44]);
    assert_eq!(&all[24..32], &[0xFF; 8]);
    assert_eq!(s.extent_at(0), Extent::Hole { end: 4, fill: 0xFF });
    assert_eq!(s.extent_at(5), Extent::Data { end: 12 }, "adjacent extents coalesce");
    assert_eq!(s.extent_at(12), Extent::Hole { end: 20, fill: 0xFF });
    assert_eq!(s.extent_at(23), Extent::Data { end: 24 });
    assert_eq!(s.extent_at(24), Extent::Hole { end: 32, fill: 0xFF });
    assert_eq!(s.extent_at(32), Extent::Data { end: 32 });
    assert_eq!(s.cost(), Cost::Memory);
    let mut b = [0u8; 6];
    assert_eq!(s.read_at(10, &mut b).unwrap(), 6);
    assert_eq!(&b, &[src[22], src[23], 0xFF, 0xFF, 0xFF, 0xFF]);
    s.drive(32, &NoDrive).unwrap();
}

#[test]
fn sparse_refuses_bad_extents() {
    let src = Memory::source(vec![0; 8]);
    let e = |range: Range<u64>, src_off| SparseExtent {
        range,
        src: src.clone(),
        src_off,
        seg: 0,
    };
    assert!(Sparse::new(vec![e(4..8, 0), e(6..10, 0)], 0xFF, 16).is_err(), "overlap");
    assert!(
        Sparse::new(vec![e(8..10, 0), e(0..2, 0)], 0xFF, 16).is_err(),
        "unsorted"
    );
    assert!(Sparse::new(vec![e(4..4, 0)], 0xFF, 16).is_err(), "empty");
    assert!(Sparse::new(vec![e(14..18, 0)], 0xFF, 16).is_err(), "past the space");
    assert!(Sparse::new(vec![e(0..4, 6)], 0xFF, 16).is_err(), "past its source");
    assert!(Sparse::new(vec![], 0x00, 16).is_ok(), "all hole");
}

#[test]
fn an_io_error_says_what_it_is() {
    let e = IoError::UnexpectedEof {
        offset: 0,
        wanted: 1,
        len: 0,
    };
    assert!(format!("{e}").contains("unexpected end"));
}

#[test]
fn unreadable_bytes_have_a_length_and_fail_every_read() {
    let u = Unreadable::new(8);
    assert_eq!(u.len(), 8);
    let mut buf = [0u8; 4];
    assert_eq!(
        u.read_at(2, &mut buf),
        Err(IoError::UnexpectedEof {
            offset: 2,
            wanted: 4,
            len: 0
        })
    );
    assert_eq!(u.read_at(8, &mut buf), Ok(0), "nothing at the end");
    assert_eq!(u.read_at(0, &mut []), Ok(0), "nothing read of nothing");
    assert!(u.read_exact_at(0, &mut buf).is_err());
    assert_eq!(u.as_slice(), None);
}
