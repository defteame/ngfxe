// SPDX-License-Identifier: MPL-2.0

//! The fixed-offset reads, in a byte order fixed or chosen at run time, and the cursor: every read bounds-checked.

use ngfxe_bytes::endian::{
    Cursor, Order, Words, be_u16, be_u24, be_u32, be_u64, bytes_at, le_u16, le_u24, le_u32, le_u64,
};

#[test]
fn endian_reads_are_bounded() {
    let d = [0x12u8, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0];
    assert_eq!(be_u16(&d, 0), Some(0x1234));
    assert_eq!(le_u16(&d, 0), Some(0x3412));
    assert_eq!(be_u32(&d, 4), Some(0x9ABC_DEF0));
    assert_eq!(le_u32(&d, 4), Some(0xF0DE_BC9A));
    assert_eq!(be_u64(&d, 0), Some(0x1234_5678_9ABC_DEF0));
    assert_eq!(le_u64(&d, 0), Some(0xF0DE_BC9A_7856_3412));
    assert_eq!(be_u24(&d, 1), Some(0x34_5678));
    assert_eq!(le_u24(&d, 1), Some(0x78_5634));
    assert_eq!(bytes_at::<3>(&d, 5), Some([0xBC, 0xDE, 0xF0]));
    assert_eq!(be_u24(&d, 6), None, "a 24-bit field past the end");
    assert_eq!(be_u32(&d, 5), None, "a field past the end");
    assert_eq!(be_u16(&d, usize::MAX), None, "an offset that overflows");
}

#[test]
fn an_order_chosen_at_run_time_reads_as_the_fixed_forms() {
    let d = [0x12u8, 0x34, 0x56, 0x78, 0x9A];
    for at in 0..=d.len() {
        assert_eq!(Order::Big.u16(&d, at), be_u16(&d, at), "{at}");
        assert_eq!(Order::Little.u16(&d, at), le_u16(&d, at), "{at}");
        assert_eq!(Order::Big.u32(&d, at), be_u32(&d, at), "{at}");
        assert_eq!(Order::Little.u32(&d, at), le_u32(&d, at), "{at}");
    }
    assert_eq!(Order::Big.u32_from_bytes([1, 2, 3, 4]), 0x0102_0304);
    assert_eq!(Order::Little.u32_from_bytes([1, 2, 3, 4]), 0x0403_0201);
    assert_eq!(Order::Big.u16_from_bytes([1, 2]), 0x0102);
    assert_eq!(Order::Little.u16_from_bytes([1, 2]), 0x0201);
    assert_eq!(Order::Big.u32(&d, usize::MAX), None, "an offset that overflows");
    let w = Words::new(&d, Order::Little);
    assert_eq!(
        (w.u16(3), w.u32(1), w.u32(2), w.len(), w.is_empty()),
        (Some(0x9A78), Some(0x9A78_5634), None, 5, false)
    );
}

#[test]
fn a_cursor_moves_past_what_it_reads_and_stays_on_a_short_read() {
    let d = [1u8, 0x34, 0x12, 0x78, 0x56, 0x34, 0x12, 8, 7, 6, 5, 4, 3, 2, 1, 0xEE];
    let mut c = Cursor::new(&d);
    assert_eq!(c.u8(), Some(1));
    assert_eq!(c.le_u16(), Some(0x1234));
    assert_eq!(c.le_u32(), Some(0x1234_5678));
    assert_eq!(c.le_u64(), Some(0x0102_0304_0506_0708));
    assert_eq!((c.pos(), c.remaining()), (15, 1));
    assert_eq!(c.le_u16(), None, "one byte left");
    assert_eq!(c.take(2), None);
    assert_eq!(c.pos(), 15, "a short read moves nothing");
    assert_eq!(c.array::<1>(), Some([0xEE]));
    assert_eq!((c.remaining(), c.u8(), c.take(0)), (0, None, Some(&[][..])));
    let mut c = Cursor::at(&d, 7);
    assert_eq!(c.take(3), Some(&[8u8, 7, 6][..]));
    assert_eq!(c.take(usize::MAX), None, "a length that overflows");
    assert_eq!(Cursor::at(&d, 20).remaining(), 0, "a start past the end");
}
