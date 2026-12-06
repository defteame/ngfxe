// SPDX-License-Identifier: MPL-2.0

#![allow(clippy::arithmetic_side_effects)]

use alloc::borrow::Cow;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::{Cost, DriveCtx, Extent, IoError, Memory, NoDrive, ReadAt, Source, Window, read_whole};

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

#[test]
fn memory_reads_and_short_reads_only_at_the_end() {
    let m = Memory::new(bytes(10));
    let mut buf = [0u8; 4];
    assert_eq!(m.read_at(0, &mut buf).unwrap(), 4);
    assert_eq!(buf, [0, 7, 14, 21]);
    assert_eq!(m.read_at(8, &mut buf).unwrap(), 2);
    assert_eq!(m.read_at(10, &mut buf).unwrap(), 0);
    assert_eq!(m.read_at(u64::MAX, &mut buf).unwrap(), 0);
    assert_eq!(m.len(), 10);
    assert!(!m.is_empty());
    assert_eq!(m.as_slice().unwrap().len(), 10);
    assert_eq!(m.cost(), Cost::Memory);
    assert_eq!(m.extent_at(3), Extent::Data { end: 10 });
}

#[test]
fn read_exact_fails_with_the_requested_range() {
    let m = Memory::new(b"abcdef".to_vec());
    let mut buf = [0u8; 4];
    m.read_exact_at(2, &mut buf).unwrap();
    assert_eq!(&buf, b"cdef");
    let err = m.read_exact_at(4, &mut buf).unwrap_err();
    assert_eq!(
        err,
        IoError::UnexpectedEof {
            offset: 4,
            wanted: 4,
            len: 6
        }
    );
}

#[test]
fn window_bounds_are_checked_and_windows_collapse() {
    let parent: Source = Memory::source(bytes(100));
    assert!(Window::new(parent.clone(), 90, 11).is_err());
    assert!(Window::new(parent.clone(), u64::MAX, 2).is_err());
    let w = Window::new(parent.clone(), 10, 50).unwrap();
    let sub = w.sub(5, 10).unwrap();
    assert_eq!(sub.start(), 15, "a window of a window starts in the innermost parent");
    assert!(Arc::ptr_eq(sub.parent(), &parent));
    assert!(w.sub(45, 6).is_err());
    let mut buf = [0u8; 20];
    assert_eq!(sub.read_at(0, &mut buf).unwrap(), 10, "reads stop at the window end");
    assert_eq!(&buf[..10], &bytes(100)[15..25]);
    assert_eq!(sub.as_slice().unwrap(), &bytes(100)[15..25]);
}

/// A source with a hole in the middle, recording how far it was driven.
struct Holey {
    driven: AtomicU64,
}

impl ReadAt for Holey {
    fn len(&self) -> u64 {
        30
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let n = (30u64.saturating_sub(off) as usize).min(buf.len());
        buf[..n].fill(if (10..20).contains(&off) { 0xFF } else { 1 });
        Ok(n)
    }
    fn cost(&self) -> Cost {
        Cost::Decode
    }
    fn extent_at(&self, off: u64) -> Extent {
        match off {
            0..10 => Extent::Data { end: 10 },
            10..20 => Extent::Hole { end: 20, fill: 0xFF },
            _ => Extent::Data { end: 30 },
        }
    }
    fn drive(&self, upto: u64, _cx: &dyn DriveCtx) -> Result<(), IoError> {
        self.driven.fetch_max(upto, Ordering::Relaxed);
        Ok(())
    }
}

#[test]
fn window_forwards_extents_cost_and_drive() {
    let parent = Arc::new(Holey {
        driven: AtomicU64::new(0),
    });
    let w = Window::new(parent.clone(), 5, 20).unwrap(); // parent [5, 25)
    assert_eq!(w.cost(), Cost::Decode);
    assert_eq!(w.extent_at(0), Extent::Data { end: 5 });
    assert_eq!(w.extent_at(5), Extent::Hole { end: 15, fill: 0xFF });
    assert_eq!(w.extent_at(15), Extent::Data { end: 20 }, "clipped to the window");
    assert_eq!(w.extent_at(20), Extent::Data { end: 20 });
    assert!(w.as_slice().is_none());
    w.drive(100, &NoDrive).unwrap();
    assert_eq!(
        parent.driven.load(Ordering::Relaxed),
        25,
        "drive is clipped to the window end"
    );
}

#[test]
fn no_drive_charges_nothing() {
    let d = NoDrive;
    assert!(!d.cancelled());
    d.charge("x", u64::MAX).unwrap();
    d.release("x", 1);
    d.progress("x.y", 0, 0);
}

#[test]
fn extent_end() {
    assert_eq!(Extent::Hole { end: 7, fill: 0 }.end(), 7);
    assert_eq!(Extent::Data { end: 9 }.end(), 9);
}

#[test]
fn a_source_read_whole_is_borrowed_from_memory_and_copied_otherwise() {
    let m = Memory::new(bytes(40));
    assert!(matches!(read_whole(&m), Ok(Cow::Borrowed(b)) if b == bytes(40).as_slice()));
    let w = Window::new(Arc::new(Memory::new(bytes(40))), 5, 10).unwrap();
    assert!(matches!(read_whole(&w), Ok(Cow::Borrowed(b)) if b == &bytes(40)[5..15]));
    let h = Holey {
        driven: AtomicU64::new(0),
    };
    // one read from 0, which `Holey` answers with the byte of where it starts
    assert!(matches!(read_whole(&h), Ok(Cow::Owned(b)) if b == [1u8; 30]));
    /// A source that says it is longer than it is: the copy's read fails as the source's read does.
    struct Short;
    impl ReadAt for Short {
        fn len(&self) -> u64 {
            8
        }
        fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
            let n = 4u64.saturating_sub(off).min(buf.len() as u64) as usize;
            buf[..n].fill(7);
            Ok(n)
        }
    }
    assert_eq!(
        read_whole(&Short),
        Err(IoError::UnexpectedEof {
            offset: 0,
            wanted: 8,
            len: 8
        })
    );
    assert_eq!(
        read_whole(&Memory::new(Vec::new())).map(Cow::into_owned),
        Ok(Vec::new())
    );
}

#[test]
fn memory_from_arc_shares() {
    let a: Arc<[u8]> = Arc::from(vec![1u8, 2, 3]);
    let m = Memory::from_arc(a.clone());
    assert_eq!(m.bytes(), &[1, 2, 3]);
    assert_eq!(Arc::strong_count(&a), 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sources_are_send_and_sync_natively() {
    fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<dyn ReadAt>();
    assert_send_sync::<Source>();
}
