// SPDX-License-Identifier: MPL-2.0

//! Fixed-offset big- and little-endian reads from a byte slice: `None` when the field does not lie inside it, never a
//! panic. The DCT-4 guest is big-endian (BE-32 word-invariant), so its header fields, scatter records and PMM
//! structures read with the `be_*` forms; TIKU and WD2 headers with the `le_*` forms.
//!
//! A byte order known only at run time (a TIFF's, a PPM window's, an image family's) is an [`Order`], and bytes read
//! in one are [`Words`]. A record read front to back, field after field, is a little-endian [`Cursor`]'s.

fn field<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// The big-endian `u16` at `at`.
#[must_use]
pub fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    field(data, at).map(u16::from_be_bytes)
}

/// The big-endian 24-bit number at `at`.
#[must_use]
pub fn be_u24(data: &[u8], at: usize) -> Option<u32> {
    field(data, at).map(|[a, b, c]| u32::from_be_bytes([0, a, b, c]))
}

/// The big-endian `u32` at `at`.
#[must_use]
pub fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    field(data, at).map(u32::from_be_bytes)
}

/// The big-endian `u64` at `at`.
#[must_use]
pub fn be_u64(data: &[u8], at: usize) -> Option<u64> {
    field(data, at).map(u64::from_be_bytes)
}

/// The little-endian `u16` at `at`.
#[must_use]
pub fn le_u16(data: &[u8], at: usize) -> Option<u16> {
    field(data, at).map(u16::from_le_bytes)
}

/// The little-endian 24-bit number at `at`.
#[must_use]
pub fn le_u24(data: &[u8], at: usize) -> Option<u32> {
    field(data, at).map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]))
}

/// The little-endian `u32` at `at`.
#[must_use]
pub fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    field(data, at).map(u32::from_le_bytes)
}

/// The little-endian `u64` at `at`.
#[must_use]
pub fn le_u64(data: &[u8], at: usize) -> Option<u64> {
    field(data, at).map(u64::from_le_bytes)
}

/// The `N` bytes at `at`.
#[must_use]
pub fn bytes_at<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    field(data, at)
}

/// A byte order chosen at run time: a field's, a segment's, a file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Order {
    /// Big-endian, the most significant byte first (DCT-4 MCU images, every Phoenix container field).
    Big,
    /// Little-endian, the least significant byte first (TIKU and WD2 headers, LE PPM placements).
    Little,
}

impl Order {
    /// The `u16` at `at`, in this order.
    #[must_use]
    pub fn u16(self, data: &[u8], at: usize) -> Option<u16> {
        field(data, at).map(|b| self.u16_from_bytes(b))
    }

    /// The `u32` at `at`, in this order.
    #[must_use]
    pub fn u32(self, data: &[u8], at: usize) -> Option<u32> {
        field(data, at).map(|b| self.u32_from_bytes(b))
    }

    /// The `u16` of `b`, in this order.
    #[must_use]
    pub const fn u16_from_bytes(self, b: [u8; 2]) -> u16 {
        match self {
            Order::Big => u16::from_be_bytes(b),
            Order::Little => u16::from_le_bytes(b),
        }
    }

    /// The `u32` of `b`, in this order.
    #[must_use]
    pub const fn u32_from_bytes(self, b: [u8; 4]) -> u32 {
        match self {
            Order::Big => u32::from_be_bytes(b),
            Order::Little => u32::from_le_bytes(b),
        }
    }
}

/// Bytes read as halfwords and words of one byte order.
#[derive(Clone, Copy, Debug)]
pub struct Words<'a> {
    /// The bytes.
    pub bytes: &'a [u8],
    /// Their order.
    pub order: Order,
}

impl<'a> Words<'a> {
    /// `bytes` in `order`.
    #[must_use]
    pub const fn new(bytes: &'a [u8], order: Order) -> Self {
        Words { bytes, order }
    }

    /// The halfword at byte offset `at`.
    #[must_use]
    pub fn u16(&self, at: usize) -> Option<u16> {
        self.order.u16(self.bytes, at)
    }

    /// The word at byte offset `at`.
    #[must_use]
    pub fn u32(&self, at: usize) -> Option<u32> {
        self.order.u32(self.bytes, at)
    }

    /// The length in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether there are no bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// A slice read front to back, little-endian: each read takes the next bytes and moves past them, or answers `None`
/// and stays where it was when fewer are left. What a short read means is the caller's (its error, at [`Cursor::pos`]).
#[derive(Clone, Copy, Debug)]
pub struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// A cursor at the start of `data`.
    #[must_use]
    pub const fn new(data: &'a [u8]) -> Self {
        Cursor { data, pos: 0 }
    }

    /// A cursor at byte `pos` of `data`.
    #[must_use]
    pub const fn at(data: &'a [u8], pos: usize) -> Self {
        Cursor { data, pos }
    }

    /// Where the next read starts.
    #[must_use]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    /// The bytes not yet read.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    /// The next `N` bytes, as an array.
    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let a = field(self.data, self.pos)?;
        self.pos = self.pos.checked_add(N)?;
        Some(a)
    }

    /// The next byte.
    pub fn u8(&mut self) -> Option<u8> {
        self.array().map(|[b]| b)
    }

    /// The next little-endian `u16`.
    pub fn le_u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    /// The next little-endian `u32`.
    pub fn le_u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    /// The next little-endian `u64`.
    pub fn le_u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }
}
