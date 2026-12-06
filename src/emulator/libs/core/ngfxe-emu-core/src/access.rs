// SPDX-License-Identifier: MPL-2.0

//! Who accesses what: masters, address spaces, widths, kinds, attributes, the origin, the access itself, and reset
//! kinds.
//!
//! [`AccessCtx`] is the requester without the address: its master, origin (`pc`, `lr`, mode), attributes (a DMA
//! transfer, the processor's own access) and time. An [`Access`] adds the address space, device offset, width and
//! kind. MMIO models key on `(pc, addr, size)`, never on the address alone (Fuzzware's result), so the origin travels
//! with every access.

use core::fmt;

use crate::time::Time;

/// A bus master of one node: an index into the node's master table (`"mcu"`, `"cdsp"`, `"adsp"`, `"brain.dma0"`, …).
/// The node owns the table (`docs/architecture/overview.md#chip-names-rule`). The UPP node's is the MCU (0), BRAIN's
/// DMA (1) and the DSP agent (2, `"cdsp"`: agent 1, the Lead3 in LLE mode, gated in HLE mode); see
/// `ngfxe_node_upp::masters`. The harness's accesses are [`MasterId::HARNESS`].
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct MasterId(pub u8);

impl MasterId {
    /// The node's first master (the MCU on a UPP node).
    pub const MCU: MasterId = MasterId(0);
    /// Not a master of the silicon: the runner's and the tests' own accesses.
    pub const HARNESS: MasterId = MasterId(0xFF);
}

/// An address space, physical (after the core's MMU): a C55x has three; an ARM uses [`AddrSpace::Data`] for loads
/// and stores and [`AddrSpace::Program`] for fetches.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum AddrSpace {
    /// Instruction space.
    Program = 0,
    /// Data space.
    #[default]
    Data = 1,
    /// I/O space.
    Io = 2,
}

/// An access width.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Width {
    /// A byte.
    W8 = 1,
    /// A halfword.
    W16 = 2,
    /// A word.
    W32 = 4,
}

impl Width {
    /// The width in bytes: 1, 2 or 4.
    #[must_use]
    pub const fn bytes(self) -> u8 {
        self as u8
    }

    /// The width of `size` bytes; `None` for anything but 1, 2 and 4.
    #[must_use]
    pub const fn from_bytes(size: u8) -> Option<Width> {
        match size {
            1 => Some(Width::W8),
            2 => Some(Width::W16),
            4 => Some(Width::W32),
            _ => None,
        }
    }

    /// The width's bit in a region's accepted-widths mask.
    #[must_use]
    pub const fn mask_bit(self) -> u8 {
        match self {
            Width::W8 => 1 << 0,
            Width::W16 => 1 << 1,
            Width::W32 => 1 << 2,
        }
    }

    /// The value mask of the width (`0xFF`, `0xFFFF`, `0xFFFF_FFFF`).
    #[must_use]
    pub const fn value_mask(self) -> u32 {
        match self {
            Width::W8 => 0xFF,
            Width::W16 => 0xFFFF,
            Width::W32 => 0xFFFF_FFFF,
        }
    }
}

/// What an access does.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum AccessKind {
    /// A load.
    Read = 0,
    /// A store.
    Write = 1,
}

/// Access attributes, a bit set.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Default)]
pub struct AccessAttrs(pub u8);

impl AccessAttrs {
    /// None.
    pub const NONE: AccessAttrs = AccessAttrs(0);
    /// A DMA engine's transfer.
    pub const DMA: AccessAttrs = AccessAttrs(1 << 2);
    /// The processor's own load or store: only such an access can be aborted onto the processor (the bus-fault hook is
    /// asked for it alone).
    pub const CPU: AccessAttrs = AccessAttrs(1 << 3);

    /// Whether every bit of `a` is set.
    #[must_use]
    pub const fn has(self, a: AccessAttrs) -> bool {
        self.0 & a.0 == a.0
    }

    /// The union.
    #[must_use]
    pub const fn with(self, a: AccessAttrs) -> AccessAttrs {
        AccessAttrs(self.0 | a.0)
    }
}

impl fmt::Debug for AccessAttrs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccessAttrs({:#06b})", self.0)
    }
}

/// Where an access comes from, as the accessor's architecture sees it: for the ARM the program counter, the link
/// register and the mode. A DSP fills `pc` and leaves the rest zero; the DR4T writer maps these onto its columns.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Origin {
    /// The accessor's program counter.
    pub pc: u32,
    /// The ARM's link register (a DSP: 0).
    pub lr: u32,
    /// The ARM's mode bits (a DSP: 0).
    pub mode: u8,
}

/// The requester of an access.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct AccessCtx {
    /// Which master.
    pub master: MasterId,
    /// From where.
    pub origin: Origin,
    /// With what attributes.
    pub attrs: AccessAttrs,
    /// When, in master ticks.
    pub time: Time,
}

impl AccessCtx {
    /// The runner's or a test's own access at `time`: pc 0, not the CPU's, never aborted onto a processor.
    #[must_use]
    pub const fn harness(time: Time) -> AccessCtx {
        AccessCtx {
            master: MasterId::HARNESS,
            origin: Origin { pc: 0, lr: 0, mode: 0 },
            attrs: AccessAttrs::NONE,
            time,
        }
    }

    /// The processor's own load or store.
    #[must_use]
    pub const fn from_cpu(&self) -> bool {
        self.attrs.has(AccessAttrs::CPU)
    }
}

/// One transaction as a device sees it: the requester, and the address space, offset, width and kind. For a device
/// `off` is the offset from its region's base.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Access {
    /// Which master.
    pub master: MasterId,
    /// Which address space.
    pub space: AddrSpace,
    /// The offset (device-relative for a device; the address for the bus).
    pub off: u32,
    /// The width.
    pub width: Width,
    /// What it does.
    pub kind: AccessKind,
    /// Its attributes.
    pub attrs: AccessAttrs,
    /// From where.
    pub origin: Origin,
    /// When, in master ticks.
    pub time: Time,
}

impl Access {
    /// An access by `ctx`.
    #[must_use]
    pub const fn new(ctx: &AccessCtx, space: AddrSpace, off: u32, width: Width, kind: AccessKind) -> Access {
        Access {
            master: ctx.master,
            space,
            off,
            width,
            kind,
            attrs: ctx.attrs,
            origin: ctx.origin,
            time: ctx.time,
        }
    }

    /// Its requester.
    #[must_use]
    pub const fn ctx(&self) -> AccessCtx {
        AccessCtx {
            master: self.master,
            origin: self.origin,
            attrs: self.attrs,
            time: self.time,
        }
    }

    /// The width in bytes.
    #[must_use]
    pub const fn size(&self) -> u8 {
        self.width.bytes()
    }

    /// Whether a DMA engine made it (the UPP's UIF and ACCIF tell their DMA's accesses from the processor's).
    #[must_use]
    pub const fn is_dma(&self) -> bool {
        self.attrs.has(AccessAttrs::DMA)
    }

    /// Whether it writes.
    #[must_use]
    pub const fn is_write(&self) -> bool {
        matches!(self.kind, AccessKind::Write)
    }
}

/// A reset's kind. The first three values are fixed; [`ResetKind::Software`] is for processors whose hardware and
/// software resets differ (a C55x's `IVPD`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum ResetKind {
    /// Cold: all state to its reset value.
    #[default]
    PowerOn = 0,
    /// The companion-driven reset line.
    Purx = 1,
    /// One block only (a PLL re-lock).
    Block = 2,
    /// A software-requested reset.
    Software = 3,
}

/// A half-open physical address range `[start, end)` (code invalidation, watches).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct AddrRange {
    /// The first address.
    pub start: u64,
    /// One past the last address.
    pub end: u64,
}

impl AddrRange {
    /// `[start, start + len)`, saturating.
    #[must_use]
    pub const fn at(start: u64, len: u64) -> AddrRange {
        AddrRange {
            start,
            end: start.saturating_add(len),
        }
    }

    /// Whether `a` is inside.
    #[must_use]
    pub const fn contains(&self, a: u64) -> bool {
        a >= self.start && a < self.end
    }

    /// Whether the two overlap.
    #[must_use]
    pub const fn overlaps(&self, o: &AddrRange) -> bool {
        self.start < o.end && o.start < self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_and_ranges() {
        assert_eq!(Width::from_bytes(2), Some(Width::W16));
        assert_eq!(Width::from_bytes(3), None);
        assert_eq!(Width::W32.mask_bit(), 4);
        let r = AddrRange::at(0x1000, 0x100);
        assert!(r.contains(0x1000) && r.contains(0x10FF) && !r.contains(0x1100));
        assert!(r.overlaps(&AddrRange::at(0x10FF, 1)) && !r.overlaps(&AddrRange::at(0x1100, 4)));
        let h = AccessCtx::harness(Time(5));
        assert!(!h.from_cpu());
        let cpu = AccessCtx {
            attrs: AccessAttrs::CPU,
            ..h
        };
        let a = Access::new(&cpu, AddrSpace::Data, 0x0E, Width::W16, AccessKind::Read);
        assert!(a.ctx().from_cpu() && a.size() == 2 && !a.is_write() && !a.is_dma());
        let dma = AccessCtx {
            attrs: AccessAttrs::DMA,
            ..h
        };
        assert!(Access::new(&dma, AddrSpace::Data, 0x0E, Width::W16, AccessKind::Write).is_dma());
    }
}
