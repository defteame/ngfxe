// SPDX-License-Identifier: MPL-2.0

//! Byte orders: how a master assembles a halfword or a word from the bytes at its view's addresses, and lays one back.
//!
//! A store holds bytes, never values. A view's order is its master's, [`Be32`] or [`Le`]. A byte access is the same in
//! both, and neither order swizzles an address: views of both orders over one store see the same bytes, each
//! assembling them in its own order.
//!
//! The order is a view's type ([`crate::View`]`<B>`, [`crate::Bus`]`<…, B>`), never a field read per access: every
//! access path is compiled once per order.
//!
//! A region's backing may be laid in the other order's 32-bit cells ([`crate::Region::layout`]): a little-endian
//! processor's window onto a memory of big-endian 16-bit words, read as big-endian cells with the even word high (a
//! C55x's long-word order). An access of `n` bytes at `A` then reads the backing at [`Order::crossed`]`(A, n)` in the
//! backing's order, so the halfword at `A` is the 16-bit word `(A ^ 2) / 2`, intact. A port that converts each halfword
//! by itself has cells of 16 bits ([`Order::Be16`]): the halfword at `A` is the word `A / 2`, a word its two halfwords
//! in the view's order. Only a view whose order [`ByteOrder::CROSSES`] holds such a crossed window.

/// A byte order as a value: a view's, in a report or its wiring, and a region's backing's ([`crate::Region::layout`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Order {
    /// Big-endian: byte 0 of a word its most significant ([`Be32`]).
    Be32,
    /// Little-endian: byte 0 of a word its least significant ([`Le`]).
    Le,
    /// Big-endian halfwords, the lower one a word's less significant half: a region's backing's alone, no view's.
    Be16,
}

mod sealed {
    /// The two orders, and no third: the access paths are written for them.
    pub trait Sealed {}
    impl Sealed for super::Be32 {}
    impl Sealed for super::Le {}
}

/// A byte order as a type: what a view's accesses are compiled for.
pub trait ByteOrder: sealed::Sealed + Copy + Clone + Default + core::fmt::Debug + 'static {
    /// The order as a value.
    const ORDER: Order;
    /// Whether this order's views may hold a crossed window ([`crate::Region::layout`]). Other views refuse one
    /// ([`crate::AddError::Layout`]), so every test for it is `CROSSES && …` and compiles away for them.
    const CROSSES: bool;
    /// The page a refused fetch parks on: `B .` (`0xEAFFFFFE`, a branch to itself) laid in this order, so the fetch
    /// spins at a defined pc instead of running whatever was in memory.
    const SENTINEL: [u8; 256];

    /// A value from the bytes of one access (1, 2 or 4) in memory order.
    fn load(bytes: &[u8]) -> u32;

    /// A value's four bytes in memory order; [`ByteOrder::lanes`] picks an access's from them.
    fn lay(value: u32) -> [u8; 4];

    /// The bytes an access of `n` bytes (1, 2 or 4) stores, from [`ByteOrder::lay`]'s four: the value's low `n` bytes
    /// in memory order.
    fn lanes(laid: &[u8; 4], n: usize) -> &[u8];
}

/// Big-endian: byte 0 of a word the most significant (the ARM7TDMI's BE-32 word-invariant, and every word master's
/// words). A big-endian view holds no crossed window: no phone has a big-endian master over little-endian cells.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Be32;

/// Little-endian: byte 0 of a word its least significant. A little-endian view may hold a window onto big-endian
/// 32-bit cells (a crossed window, [`crate::Region::layout`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Le;

/// `B .`'s four bytes, most significant first.
const BRANCH_TO_SELF: u32 = 0xEAFF_FFFE;

/// A sentinel page: `word`'s four bytes, repeated.
const fn page(word: [u8; 4]) -> [u8; 256] {
    let mut s = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        s[i] = word[0];
        s[i + 1] = word[1];
        s[i + 2] = word[2];
        s[i + 3] = word[3];
        i += 4;
    }
    s
}

impl ByteOrder for Be32 {
    const ORDER: Order = Order::Be32;
    const CROSSES: bool = false;
    const SENTINEL: [u8; 256] = page(BRANCH_TO_SELF.to_be_bytes());

    #[inline(always)]
    fn load(bytes: &[u8]) -> u32 {
        bytes.iter().fold(0u32, |acc, &x| (acc << 8) | u32::from(x))
    }

    #[inline(always)]
    fn lay(value: u32) -> [u8; 4] {
        value.to_be_bytes()
    }

    #[inline(always)]
    fn lanes(laid: &[u8; 4], n: usize) -> &[u8] {
        &laid[4 - n..]
    }
}

impl ByteOrder for Le {
    const ORDER: Order = Order::Le;
    const CROSSES: bool = true;
    const SENTINEL: [u8; 256] = page(BRANCH_TO_SELF.to_le_bytes());

    #[inline(always)]
    fn load(bytes: &[u8]) -> u32 {
        bytes.iter().rev().fold(0u32, |acc, &x| (acc << 8) | u32::from(x))
    }

    #[inline(always)]
    fn lay(value: u32) -> [u8; 4] {
        value.to_le_bytes()
    }

    #[inline(always)]
    fn lanes(laid: &[u8; 4], n: usize) -> &[u8] {
        &laid[..n]
    }
}

impl Order {
    /// A value from the bytes of one access in this order.
    #[must_use]
    pub fn load(self, bytes: &[u8]) -> u32 {
        match self {
            Order::Be32 => Be32::load(bytes),
            Order::Le => Le::load(bytes),
            Order::Be16 => Be32::load(bytes).rotate_left(if bytes.len() == 4 { 16 } else { 0 }),
        }
    }

    /// A value's four bytes in this order.
    #[must_use]
    pub fn lay(self, value: u32) -> [u8; 4] {
        match self {
            Order::Be32 => Be32::lay(value),
            Order::Le => Le::lay(value),
            Order::Be16 => Be32::lay(value.rotate_left(16)),
        }
    }

    /// The bytes an access of `n` bytes stores, from [`Order::lay`]'s four.
    #[must_use]
    pub fn lanes(self, laid: &[u8; 4], n: usize) -> &[u8] {
        match self {
            Order::Be32 => Be32::lanes(laid, n),
            Order::Le => Le::lanes(laid, n),
            // the value's low halfword lies first
            Order::Be16 if n == 2 => &laid[..2],
            Order::Be16 if n == 1 => &laid[1..2],
            Order::Be16 => laid,
        }
    }

    /// A crossed window's address: where an access of `n` bytes (1, 2 or 4) at aligned address `a` lies in a backing
    /// of this order's cells. The same cell, its lanes taken from the other end: in a cell of 32 bits `a ^ 3` for a
    /// byte, `a ^ 2` for a halfword, `a` for a word; in one of 16 bits `a ^ 1` for a byte, `a` for the others.
    #[inline]
    #[must_use]
    pub const fn crossed(self, a: u32, n: u32) -> u32 {
        a ^ match self {
            Order::Be16 => n & 1,
            Order::Be32 | Order::Le => 4u32.wrapping_sub(n) & 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_order_assembles_and_lays_its_own_lanes() {
        let b = [0x11, 0x22, 0x33, 0x44];
        assert_eq!((Be32::load(&b), Le::load(&b)), (0x1122_3344, 0x4433_2211));
        assert_eq!((Be32::load(&b[2..]), Le::load(&b[2..])), (0x3344, 0x4433));
        assert_eq!((Be32::load(&b[..1]), Le::load(&b[..1])), (0x11, 0x11));
        let (be, le) = (Be32::lay(0xAABB_CCDD), Le::lay(0xAABB_CCDD));
        assert_eq!(Be32::lanes(&be, 4), [0xAA, 0xBB, 0xCC, 0xDD]);
        assert_eq!(Be32::lanes(&be, 2), [0xCC, 0xDD]);
        assert_eq!(Be32::lanes(&be, 1), [0xDD]);
        assert_eq!(Le::lanes(&le, 4), [0xDD, 0xCC, 0xBB, 0xAA]);
        assert_eq!(Le::lanes(&le, 2), [0xDD, 0xCC]);
        assert_eq!(Le::lanes(&le, 1), [0xDD]);
        for o in [Order::Be32, Order::Le, Order::Be16] {
            let laid = o.lay(0x0102_0304);
            assert_eq!(o.load(o.lanes(&laid, 4)), 0x0102_0304);
            assert_eq!(o.load(o.lanes(&laid, 2)), 0x0304);
            assert_eq!(o.load(o.lanes(&laid, 1)), 0x04);
        }
    }

    #[test]
    fn the_sentinel_is_a_branch_to_itself_in_each_order() {
        assert_eq!(&Be32::SENTINEL[..4], &[0xEA, 0xFF, 0xFF, 0xFE]);
        assert_eq!(&Le::SENTINEL[..4], &[0xFE, 0xFF, 0xFF, 0xEA]);
        for (i, (&b, &l)) in Be32::SENTINEL.iter().zip(Le::SENTINEL.iter()).enumerate() {
            assert_eq!((b, l), (Be32::SENTINEL[i & 3], Le::SENTINEL[i & 3]));
        }
        assert_eq!(Be32::load(&Be32::SENTINEL[..4]), Le::load(&Le::SENTINEL[..4]));
    }

    #[test]
    fn a_crossed_access_takes_its_lanes_from_the_cell_s_other_end() {
        let crossed = |a, n| Order::Be32.crossed(a, n);
        assert_eq!(
            [crossed(0, 1), crossed(1, 1), crossed(2, 1), crossed(3, 1)],
            [3, 2, 1, 0]
        );
        assert_eq!([crossed(0x10, 2), crossed(0x12, 2)], [0x12, 0x10]);
        assert_eq!(crossed(0x14, 4), 0x14);
        // a halfword read across: the big-endian cell's other half, assembled big-endian, is its 16-bit word
        let cell = [0x12, 0x34, 0x56, 0x78];
        let at = |a: u32, n: u32| {
            let x = crossed(a, n) as usize;
            Be32::load(&cell[x..x + n as usize])
        };
        assert_eq!((at(0, 2), at(2, 2), at(0, 4)), (0x5678, 0x1234, 0x1234_5678));
        assert_eq!([at(0, 1), at(1, 1), at(2, 1), at(3, 1)], [0x78, 0x56, 0x34, 0x12]);
        assert_eq!(
            Le::load(&[0x78, 0x56, 0x34, 0x12]),
            at(0, 4),
            "the little-endian view of the cell's value"
        );
    }

    #[test]
    fn a_cell_of_16_bits_exchanges_a_halfword_s_bytes_alone() {
        let cells = [0x12, 0x34, 0x56, 0x78];
        let at = |a: u32, n: u32| {
            let x = Order::Be16.crossed(a, n) as usize;
            Order::Be16.load(&cells[x..x + n as usize])
        };
        assert_eq!((at(0, 2), at(2, 2), at(0, 4)), (0x1234, 0x5678, 0x5678_1234));
        assert_eq!([at(0, 1), at(1, 1), at(2, 1), at(3, 1)], [0x34, 0x12, 0x78, 0x56]);
        // each store puts back what its load gave
        for (a, n) in [(0, 1), (1, 1), (2, 1), (3, 1), (0, 2), (2, 2), (0, 4)] {
            let (x, laid) = (Order::Be16.crossed(a, n) as usize, Order::Be16.lay(at(a, n)));
            assert_eq!(
                Order::Be16.lanes(&laid, n as usize),
                &cells[x..x + n as usize],
                "{n} at {a}"
            );
        }
    }
}
