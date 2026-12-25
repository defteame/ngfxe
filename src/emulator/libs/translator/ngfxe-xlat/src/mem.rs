// SPDX-License-Identifier: MPL-2.0

//! **A guest's memory on a block's fast path**: how an [`Inst::Read`](crate::ir::Inst::Read) or
//! [`Inst::Write`](crate::ir::Inst::Write) reaches the run's memory (`exec::Ctx::mem`), the same in every executor.
//!
//! - [`Mem::Flat`], **a window**: the address masked and shifted is the offset of the first byte (the C55x's internal
//!   RAM: data word `w` at bytes `2w` and `2w + 1`, `mask` 0xFFFF, `shift` 1). The front end guards every such access
//!   beforehand (an MMR, a page of code, another master's memory are the interpreter's), so it never misses.
//! - [`Mem::Tlb`], **a software TLB as data**, read inline (no call per access): a table of [`TlbEntry`]s in the
//!   guest's register file, indexed by the virtual page. An entry whose tag matches the access's page (the read tag for
//!   a read, the write tag for a write; the misaligned bits are folded into the compare, so a misaligned access misses,
//!   as in QEMU's softmmu) gives the page's place in the run's memory (its addend). Any other access leaves the block
//!   at its miss's exit site ([`Acc::miss`](crate::ir::Acc::miss)) for the guest's slow path: a page walk, a fault, an
//!   I/O window, a write to a page of code. An access with no such exit (0) asks no entry: its address is the offset in
//!   the run's memory ([`Mem::own`]), where a block keeps what is no part of the guest's address space.
//!
//! **What an access may touch** (the native executors' safety argument rests on it): a window's offset is at most
//! `mask << shift`, and the guest's layout promises `(mask << shift) + width <= bytes` for every width it reads
//! ([`Mem::fits`], checked by each executor as it lowers the access); a TLB's offset is masked to the memory's size (a
//! power of two) and aligned to the access, so it lies inside `bytes` whatever the entry holds. The table lies inside
//! the register file ([`Mem::Tlb::offset`], checked by the executors against its size).

use crate::field::W;
use crate::ir::{Acc, Order};

/// A soft TLB's entry ([`Mem::Tlb`]): 24 bytes, `#[repr(C)]` — what an executor's code reads at
/// `regs + offset + 24 · index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct TlbEntry {
    /// The page a read may take here: its virtual page's address (the page's low bits zero), or [`TlbEntry::NONE`].
    pub read: u64,
    /// The page a write may take here (a page of code, or one not writable, holds [`TlbEntry::NONE`] here: its writes
    /// are the slow path's).
    pub write: u64,
    /// The page's place in the run's memory: the offset of the virtual page's first byte less its virtual address (an
    /// access's offset is `(va + addend) mod bytes`).
    pub addend: u64,
}

impl TlbEntry {
    /// The tag no access matches (an access's compare value is below 2^32).
    pub const NONE: u64 = u64::MAX;

    /// An entry that maps nothing.
    pub const EMPTY: TlbEntry = TlbEntry {
        read: TlbEntry::NONE,
        write: TlbEntry::NONE,
        addend: 0,
    };
}

/// The bytes of a [`TlbEntry`].
pub const TLB_ENTRY: u32 = 24;

const _: () = assert!(size_of::<TlbEntry>() == TLB_ENTRY as usize);

/// The offset of [`TlbEntry::read`] in an entry: where an executor's code loads a read's tag.
pub const TLB_READ: u32 = core::mem::offset_of!(TlbEntry, read) as u32;

/// The offset of [`TlbEntry::write`] in an entry: where an executor's code loads a write's tag.
pub const TLB_WRITE: u32 = core::mem::offset_of!(TlbEntry, write) as u32;

/// The offset of [`TlbEntry::addend`] in an entry: where an executor's code loads the page's place in the run's memory.
pub const TLB_ADDEND: u32 = core::mem::offset_of!(TlbEntry, addend) as u32;

/// How a guest's memory is reached on the fast path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mem {
    /// A window: an access at address `a` takes the bytes from `(a & mask) << shift` on.
    Flat {
        /// The address's mask.
        mask: u64,
        /// The shift of the masked address (a word-addressed guest's unit: 1 for 16-bit words).
        shift: u8,
        /// The bytes the run's memory holds (an executor's run is handed at least these).
        bytes: usize,
    },
    /// A software TLB in the register file.
    Tlb {
        /// The table's offset in the guest's register file (its entries [`TlbEntry`]s, `1 << bits` of them).
        offset: u32,
        /// The table's entries, as a power of two.
        bits: u8,
        /// The page's size, as a power of two (at most 31).
        page: u8,
        /// The bytes the run's memory holds: a power of two, every access's offset masked to it.
        bytes: usize,
    },
}

impl Mem {
    /// The bytes the run's memory must hold.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Mem::Flat { bytes, .. } | Mem::Tlb { bytes, .. } => bytes,
        }
    }

    /// Whether an access of `width` bytes stays inside the run's memory by the layout alone (a window's last unit, a
    /// TLB's memory a power of two of at least 8 bytes): what each executor checks before it lowers an access.
    #[must_use]
    pub const fn fits(self, width: u32) -> bool {
        match self {
            Mem::Flat { mask, shift, bytes } => {
                shift < 64 && mask.leading_zeros() >= shift as u32 && (mask << shift) + width as u64 <= bytes as u64
            }
            Mem::Tlb { bits, page, bytes, .. } => bytes.is_power_of_two() && bytes >= 8 && bits < 24 && page < 32,
        }
    }

    /// A window's offset of address `a` (`(a & mask) << shift`), or a TLB's for a `va` that hits with `addend`
    /// (`(va + addend) & (bytes - 1)`, aligned to the access's width) — the safe executor's; the native ones form the
    /// same.
    #[must_use]
    pub const fn offset(self, a: i64, addend: u64, width: u32) -> usize {
        match self {
            Mem::Flat { mask, shift, .. } => ((a as u64 & mask) << shift) as usize,
            Mem::Tlb { bytes, .. } => {
                ((a as u64 & 0xFFFF_FFFF).wrapping_add(addend) & (bytes as u64 - 1) & !(width as u64 - 1)) as usize
            }
        }
    }

    /// The window an access of `width` bytes with no miss takes ([`Acc::miss`](crate::ir::Acc::miss) 0): its address's mask
    /// and shift, a TLB's guest's over the run's memory itself, aligned to the access.
    #[must_use]
    pub const fn own(self, width: u32) -> (u64, u8) {
        match self {
            Mem::Flat { mask, shift, .. } => (mask, shift),
            Mem::Tlb { bytes, .. } => ((bytes as u64 - 1) & !(width as u64 - 1), 0),
        }
    }

    /// A TLB's index of `va` and the tag an access of `width` bytes compares with the entry's: the virtual page's
    /// address and the access's misaligned bits (an aligned access's are 0, so only it can match).
    #[must_use]
    pub const fn tlb_key(self, va: i64, width: u32) -> (usize, u64) {
        match self {
            Mem::Tlb { bits, page, .. } => {
                let va = va as u64 & 0xFFFF_FFFF;
                let index = ((va >> page) & ((1u64 << bits) - 1)) as usize;
                let key = va & (!((1u64 << page) - 1) | (width as u64 - 1));
                (index, key)
            }
            Mem::Flat { .. } => (0, 0),
        }
    }
}

/// The access `acc`'s unit at `off` of `mem`, zero-extended (its width's bytes in its byte order) — the safe
/// executor's read; 0 where `mem` does not hold them (never, for a guest whose layout [`Mem::fits`]).
#[must_use]
pub fn load(mem: &[u8], off: usize, acc: Acc) -> i64 {
    fn get<const N: usize>(mem: &[u8], off: usize) -> Option<[u8; N]> {
        mem.get(off..off.checked_add(N)?)?.try_into().ok()
    }
    let be = acc.order == Order::Be;
    match acc.w {
        W::B1 | W::B8 => get::<1>(mem, off).map_or(0, |b| i64::from(b[0])),
        W::B16 => get::<2>(mem, off).map_or(0, |b| {
            i64::from(if be {
                u16::from_be_bytes(b)
            } else {
                u16::from_le_bytes(b)
            })
        }),
        W::B32 => get::<4>(mem, off).map_or(0, |b| {
            i64::from(if be {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            })
        }),
        W::B64 => get::<8>(mem, off).map_or(0, |b| {
            (if be {
                u64::from_be_bytes(b)
            } else {
                u64::from_le_bytes(b)
            }) as i64
        }),
    }
}

/// Writes `v`'s low bits as access `acc` at `off` of `mem` (the safe executor's write); nothing where `mem` does not
/// hold them.
pub fn store(mem: &mut [u8], off: usize, acc: Acc, v: i64) {
    fn put<const N: usize>(mem: &mut [u8], off: usize, b: [u8; N]) {
        if let Some(d) = off.checked_add(N).and_then(|end| mem.get_mut(off..end)) {
            d.copy_from_slice(&b);
        }
    }
    let be = acc.order == Order::Be;
    match acc.w {
        W::B1 | W::B8 => put(mem, off, [v as u8]),
        W::B16 => put(
            mem,
            off,
            if be {
                (v as u16).to_be_bytes()
            } else {
                (v as u16).to_le_bytes()
            },
        ),
        W::B32 => put(
            mem,
            off,
            if be {
                (v as u32).to_be_bytes()
            } else {
                (v as u32).to_le_bytes()
            },
        ),
        W::B64 => put(
            mem,
            off,
            if be {
                (v as u64).to_be_bytes()
            } else {
                (v as u64).to_le_bytes()
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Mem, TlbEntry, W, load, store};
    use crate::ir::{Acc, Order};

    /// A unit in either byte order, each width, read back as written.
    #[test]
    fn units_in_either_order() {
        let mut m = [0u8; 16];
        store(&mut m, 2, Acc::new(W::B32, Order::Le, 0), 0x1122_3344);
        assert_eq!(&m[2..6], &[0x44, 0x33, 0x22, 0x11]);
        assert_eq!(load(&m, 2, Acc::new(W::B32, Order::Be, 0)), 0x4433_2211);
        assert_eq!(load(&m, 2, Acc::new(W::B16, Order::Le, 0)), 0x3344);
        store(&mut m, 8, Acc::BE16, 0xABCD);
        assert_eq!(&m[8..10], &[0xAB, 0xCD]);
        assert_eq!(load(&m, 8, Acc::BE16), 0xABCD);
        store(&mut m, 0, Acc::new(W::B64, Order::Be, 0), -2);
        assert_eq!(
            load(&m, 0, Acc::new(W::B64, Order::Le, 0)),
            0xFEFF_FFFF_FFFF_FFFFu64 as i64
        );
        // past the end: nothing
        assert_eq!(load(&m, 15, Acc::BE16), 0);
    }

    /// The C55x's window: a data word's bytes at twice its index, the index masked to 64 K words; the layout fits a
    /// 16-bit access and not a wider one.
    #[test]
    fn a_window_of_words() {
        let w = Mem::Flat {
            mask: 0xFFFF,
            shift: 1,
            bytes: 0x2_0000,
        };
        assert_eq!(w.offset(0x1_0005, 0, 2), 10);
        assert!(w.fits(2));
        assert!(!w.fits(4));
    }

    /// A TLB's key: the page's address and the access's misaligned bits; its offset masked to the memory and aligned.
    #[test]
    fn a_tlb_key_folds_the_alignment_in() {
        let t = Mem::Tlb {
            offset: 0,
            bits: 4,
            page: 12,
            bytes: 0x1_0000,
        };
        assert_eq!(t.tlb_key(0x0001_2344, 4), (2, 0x0001_2000));
        assert_eq!(t.tlb_key(0x0001_2346, 4), (2, 0x0001_2002));
        assert_eq!(t.tlb_key(0xFFFF_FFFF_0001_2346u64 as i64, 2), (2, 0x0001_2000));
        assert_eq!(t.offset(0x0001_2344, 0u64.wrapping_sub(0x0001_0000), 4), 0x2344);
        assert_eq!(t.offset(0x0001_2346, 0u64.wrapping_sub(0x0001_0000), 4), 0x2344);
        assert!(t.fits(8));
        // the run's memory itself: its end's last word from an address of 32 ones, the alignment's bits dropped
        assert_eq!((t.own(4), t.own(1)), ((0xFFFC, 0), (0xFFFF, 0)));
        assert_ne!(TlbEntry::EMPTY.read, t.tlb_key(0xFFFF_F000, 1).1);
    }
}
