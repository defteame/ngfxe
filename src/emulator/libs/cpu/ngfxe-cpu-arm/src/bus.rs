// SPDX-License-Identifier: MPL-2.0

//! The bus a core runs on: physical addresses, values in and out, aborts as data.
//!
//! The memory interface is a trait the node implements. Each core is monomorphic in it (`mgba::Arm7tdmi<V, B>`,
//! `Arm<V, B>`), so every access is a direct call.

use ngfxe_emu_core::Origin;

use crate::abort::SourceBuf;
use crate::cache::{Cost, Outside};

/// A data read: the value the bus drove, and whether it refused the access. On an abort `value` is the part's fault
/// value; the core's abort model decides what, if anything, it writes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// The value.
    pub value: u32,
    /// The bus refused the access.
    pub abort: bool,
}

impl Data {
    /// A completed read.
    #[must_use]
    #[inline(always)]
    pub const fn ok(value: u32) -> Self {
        Self { value, abort: false }
    }

    /// A refused read returning `value`.
    #[must_use]
    #[inline(always)]
    pub const fn aborted(value: u32) -> Self {
        Self { value, abort: true }
    }
}

/// A write's acknowledgement: whether the bus refused it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Ack {
    /// The bus refused the access.
    pub abort: bool,
}

impl Ack {
    /// A completed write.
    pub const OK: Self = Self { abort: false };
    /// A refused write.
    pub const ABORT: Self = Self { abort: true };
}

/// A region's wait states (`ws[2][2]`: `[16-bit, 32-bit][sequential, non-sequential]`), as the address space's region
/// table holds them. The mGBA core charges them to its cycle count (`mgba::cpu`'s `Active`); the architecture core
/// reads none.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Hash)]
pub struct WaitStates {
    /// A sequential 16-bit access (`ws[0][0]`, `activeSeqCycles16`).
    pub seq16: u8,
    /// A non-sequential 16-bit access (`ws[0][1]`, `activeNonseqCycles16`).
    pub nonseq16: u8,
    /// A sequential 32-bit access (`ws[1][0]`, `activeSeqCycles32`).
    pub seq32: u8,
    /// A non-sequential 32-bit access (`ws[1][1]`, `activeNonseqCycles32`).
    pub nonseq32: u8,
}

impl WaitStates {
    /// No wait states.
    pub const ZERO: Self = Self {
        seq16: 0,
        nonseq16: 0,
        seq32: 0,
        nonseq32: 0,
    };

    /// From the region table's layout, `ws[width][kind]`.
    #[must_use]
    pub const fn from_ws(ws: [[u8; 2]; 2]) -> Self {
        Self {
            seq16: ws[0][0],
            nonseq16: ws[0][1],
            seq32: ws[1][0],
            nonseq32: ws[1][1],
        }
    }
}

/// An executable, backed region a core fetches from: its size a power of two, its base aligned to it (the address
/// space enforces both for `exec_ok` regions). The mGBA core fetches `backing[pc & mask]` until a PC write leaves it,
/// as mGBA's `activeRegion + (pc & activeMask)` does, so a sequential run past the end wraps (`arm.c` `ARMStep`). A
/// change to its wait states counts from the window's next derivation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FetchRegion {
    /// The first address.
    pub base: u32,
    /// Size − 1.
    pub mask: u32,
    /// The bus's handle for the backing, passed back to [`ArmBus::fetch32`] and [`ArmBus::fetch16`].
    pub id: u32,
    /// The region's wait states now.
    pub waits: WaitStates,
}

impl FetchRegion {
    /// Whether `addr` lies in the region.
    #[must_use]
    #[inline(always)]
    pub const fn contains(&self, addr: u32) -> bool {
        addr.wrapping_sub(self.base) <= self.mask
    }

    /// The base and mask of the window around `pa` that lies in both the region and its page of `page_mask + 1` bytes:
    /// the smaller of the two, since aligned power-of-two windows nest. [`ArmBus::fetch32`] still takes offsets from
    /// the region's base.
    #[must_use]
    #[inline]
    pub const fn bounded(&self, pa: u32, page_mask: u32) -> (u32, u32) {
        let mask = if page_mask < self.mask { page_mask } else { self.mask };
        (pa & !mask, mask)
    }
}

/// The bus every ARM core runs on, in physical addresses. What only the mGBA core asks is on
/// [`MgbaBus`](crate::mgba::MgbaBus), which extends this trait.
///
/// Data accesses take the architectural address (unaligned when the instruction computed it so) and pass values: a
/// word read returns the bus word unrotated, and the core rotates an unaligned `LDR` itself (mGBA leaves it to its
/// bus). The bus owns the byte lanes.
///
/// With every full data access the core passes its [`Origin`]: `pc` is `r15` during the instruction (its address + 8
/// in ARM state, + 4 in Thumb), `lr` is `r14`, and `mode` is the access's privilege mode (User for `LDRT`/`STRT`,
/// System inside `LDM^`/`STM^`).
///
/// The core's dispatch tables are typed by its bus, so a node's bus has no borrowed lifetime: it is the node's fabric
/// (its stores, views, devices and context), beside the core, building a bus view per access. The supertrait
/// [`StepCrossing`](ngfxe_emu_core::StepCrossing) decides whether the run returns to the node after a step and whether
/// it crosses a machine step.
pub trait ArmBus: ngfxe_emu_core::StepCrossing {
    /// The executable, backed region `pa` decodes to (mGBA's `setActiveRegion` lookup), or `None`: the fetch is
    /// refused (the mGBA core parks on its `B .` sentinel and latches a prefetch abort). A core may fetch from any
    /// window inside the region ([`FetchRegion::bounded`]).
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion>;

    /// The four backing bytes at byte offset `off` of fetch region `id`, in memory order (`off` may be unaligned;
    /// bytes past the backing read as 0).
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4];

    /// The two backing bytes at byte offset `off` of fetch region `id`, in memory order.
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2];

    /// A read of plain memory, which needs no origin and is never refused: `size` bytes (1, 2, 4) at `pa`, answered
    /// and counted as [`ArmBus::read32`] and its siblings would. `None` (the default) declines. Asked first so the
    /// core builds the origin only when used (reading its pc and lr on every access stalls loads on store forwarding).
    #[inline(always)]
    fn read_plain(&mut self, pa: u32, size: u8) -> Option<u32> {
        let _ = (pa, size);
        None
    }

    /// The store side of [`ArmBus::read_plain`]: `true` when the bus wrote `size` bytes of `value` at `pa` as the
    /// full write would have; `false` (the default) declines, having done nothing.
    #[inline(always)]
    fn write_plain(&mut self, pa: u32, size: u8, value: u32) -> bool {
        let _ = (pa, size, value);
        false
    }

    /// Before a full access and a refused fetch: the instruction being run ends at `end()` of the core's time. A node
    /// that lets the core run past its steps' ends ([`crate::arch::stretch`]) moves its clock to that instruction's step.
    /// Nothing by default.
    #[inline(always)]
    fn instruction_ends(&mut self, end: impl FnOnce() -> ngfxe_emu_core::Time)
    where
        Self: Sized,
    {
        let _ = end;
    }

    /// What an access outside the core's caches costs at `pa`, in eighths of the core's cycle
    /// ([`UNITS`](crate::arch::UNITS)): asked once for each, in their order, by a core whose variant has caches
    /// ([`crate::cache`]) alone. Nothing by default.
    #[inline(always)]
    fn outside(&mut self, pa: u32, access: Outside) -> Cost {
        let _ = (pa, access);
        Cost::NONE
    }

    /// A word read at `pa` (the bus word for an unaligned `pa`).
    fn read32(&mut self, pa: u32, origin: &Origin) -> Data;
    /// A halfword read at `pa`, zero-extended.
    fn read16(&mut self, pa: u32, origin: &Origin) -> Data;
    /// A byte read at `pa`, zero-extended.
    fn read8(&mut self, pa: u32, origin: &Origin) -> Data;
    /// A word write.
    fn write32(&mut self, pa: u32, value: u32, origin: &Origin) -> Ack;
    /// A halfword write.
    fn write16(&mut self, pa: u32, value: u16, origin: &Origin) -> Ack;
    /// A byte write.
    fn write8(&mut self, pa: u32, value: u8, origin: &Origin) -> Ack;

    /// A translation table word at `pa` for an MMU walk: [`ArmBus::read_plain`], else [`ArmBus::read32`] with an empty
    /// origin. A refusal is an external abort on the walk.
    fn table_read(&mut self, pa: u32) -> Data {
        match self.read_plain(pa, 4) {
            Some(v) => Data::ok(v),
            None => self.read32(pa, &Origin::default()),
        }
    }

    /// Why the most recent refused access was refused, as text for the abort record's `source`.
    fn abort_source(&mut self, out: &mut SourceBuf) {
        out.set("");
    }

    /// Why a fetch at `pa` cannot be served (asked when the prefetch abort is taken).
    fn fetch_fault_source(&mut self, pa: u32, size: u8, origin: &Origin, out: &mut SourceBuf) {
        let _ = (pa, size, origin);
        out.set("no executable region decodes it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 64 KiB of RAM at 0, reads answered by the full path only.
    struct Ram(alloc::vec::Vec<u8>);

    impl ArmBus for Ram {
        fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
            None
        }
        fn fetch32(&mut self, _id: u32, _off: u32) -> [u8; 4] {
            [0; 4]
        }
        fn fetch16(&mut self, _id: u32, _off: u32) -> [u8; 2] {
            [0; 2]
        }
        fn read32(&mut self, pa: u32, ctx: &Origin) -> Data {
            assert_eq!(*ctx, Origin::default(), "a walk carries no instruction's origin");
            match self.0.get(pa as usize..pa as usize + 4) {
                Some(b) => Data::ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                None => Data::aborted(0),
            }
        }
        fn read16(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            Data::aborted(0)
        }
        fn read8(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            Data::aborted(0)
        }
        fn write32(&mut self, _pa: u32, _value: u32, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
        fn write16(&mut self, _pa: u32, _value: u16, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
        fn write8(&mut self, _pa: u32, _value: u8, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
    }

    impl ngfxe_emu_core::StepCrossing for Ram {}

    #[test]
    fn a_window_is_the_smaller_of_the_region_and_the_page() {
        // a 32 MiB region at 0x0800_0000 and 1 MiB sections: the section around the address
        let r = FetchRegion {
            base: 0x0800_0000,
            mask: 0x01FF_FFFF,
            id: 3,
            waits: WaitStates::ZERO,
        };
        assert_eq!(r.bounded(0x0912_3456, 0x000F_FFFF), (0x0910_0000, 0x000F_FFFF));
        // a 64 KiB region inside one section: the region whole
        let r = FetchRegion {
            base: 0x0C12_0000,
            mask: 0xFFFF,
            id: 0,
            waits: WaitStates::ZERO,
        };
        assert_eq!(r.bounded(0x0C12_8000, 0x000F_FFFF), (0x0C12_0000, 0xFFFF));
        // no translation (the whole space as one page): the region whole
        assert_eq!(r.bounded(0x0C12_FFFE, u32::MAX), (0x0C12_0000, 0xFFFF));
    }

    #[test]
    fn a_table_read_takes_the_full_path_when_the_plain_one_declines() {
        let mut ram = Ram(alloc::vec![0; 0x1_0000]);
        ram.0[0x4000..0x4004].copy_from_slice(&0x0010_0C02u32.to_le_bytes());
        assert_eq!(ram.table_read(0x4000), Data::ok(0x0010_0C02));
        assert!(ram.table_read(0x1_0000).abort, "a walk past the RAM is refused");
    }
}
