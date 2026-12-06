// SPDX-License-Identifier: MPL-2.0

//! **The fields a block reads and writes**: a [`Field`] is an index into its guest's table
//! ([`crate::guest::Guest::FIELDS`]) of [`FieldInfo`]s (name, width, place in the register file or the frame, offset).
//! The safe executor reaches a field through the guest's `get` and `set`, a native one at its offset from the base
//! (`core::mem::offset_of!`, valid because the translator and the code it makes run in one binary).
//!
//! A field's value is zero-extended from its width on a load and truncated to it on a store; a flag ([`W::B1`]) is 0 or
//! 1 and the builder only ever stores 0 or 1 there. What each field is (the C55x's 88) is its guest's
//! (`ngfxe-xlat-c55x`'s field table).

/// A field: an index into its guest's table ([`crate::guest::Guest::FIELDS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Field(u8);

impl Field {
    /// The field with index `i` (a guest's table names its own).
    #[must_use]
    pub const fn new(i: u8) -> Field {
        Field(i)
    }

    /// Its index in its guest's table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A field's width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum W {
    /// A flag, 0 or 1 (a `bool` of the register file).
    B1,
    /// 8 bits.
    B8,
    /// 16 bits.
    B16,
    /// 32 bits.
    B32,
    /// 64 bits.
    B64,
}

impl W {
    /// The bytes it takes in its base.
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            W::B1 | W::B8 => 1,
            W::B16 => 2,
            W::B32 => 4,
            W::B64 => 8,
        }
    }

    /// The bits its values hold.
    #[must_use]
    pub const fn bits(self) -> u8 {
        match self {
            W::B1 => 1,
            W::B8 => 8,
            W::B16 => 16,
            W::B32 => 32,
            W::B64 => 64,
        }
    }
}

/// A field's entry in its guest's table: what every executor reads of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldInfo {
    /// Its name (diagnostics).
    pub name: &'static str,
    /// Its width.
    pub w: W,
    /// It is a slot of the frame ([`crate::frame::Frame`], its offset from the frame's start), else of the register
    /// file.
    pub frame: bool,
    /// A block may write it (a guest's configuration register only read is not).
    pub writable: bool,
    /// Its byte offset in its base: what a native executor's loads and stores add to the base's address. Its bytes
    /// (its width's) lie inside the base — each executor checks it against the base's size.
    pub offset: usize,
}

impl FieldInfo {
    /// A register of the register file, `w` wide at `offset`, a block may write.
    #[must_use]
    pub const fn reg(name: &'static str, offset: usize, w: W) -> FieldInfo {
        FieldInfo {
            name,
            w,
            frame: false,
            writable: true,
            offset,
        }
    }

    /// A 64-bit slot of the frame at `offset` (from the frame's start), a block may write.
    #[must_use]
    pub const fn slot(name: &'static str, offset: usize) -> FieldInfo {
        FieldInfo {
            name,
            w: W::B64,
            frame: true,
            writable: true,
            offset,
        }
    }

    /// The same field, which a block only ever reads.
    #[must_use]
    pub const fn read_only(self) -> FieldInfo {
        FieldInfo {
            writable: false,
            ..self
        }
    }
}
