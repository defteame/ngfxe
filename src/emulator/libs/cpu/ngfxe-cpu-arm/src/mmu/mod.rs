// SPDX-License-Identifier: MPL-2.0

//! The memory-management unit a core variant carries: a virtual address to a physical one, or the fault.
//!
//! The architecture core calls [`Mmu`] on every fetch window it derives and every data access. The registers a
//! translation obeys (c1's MMU bits, the table base, the domains, the fault registers, the TLB) are the MMU type's
//! state; the coprocessor writes them through [`MmuRegisters`], which ARMv4's two MMUs here have: [`SectionMmu`], the
//! first level alone (the 6230's), and [`PageMmu`], both levels (the 7610's). The mGBA core translates nothing and
//! refuses a variant whose MMU would (`mgba::Arm7tdmi::new`).

use crate::bus::ArmBus;

pub mod page;
pub mod section;

pub use self::page::{HeldPage, PageMmu, TablePage, TlbCounts};
pub use self::section::SectionMmu;

/// What a data access is, for the checks a translation makes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Access {
    /// A write (else a read).
    pub write: bool,
    /// Made with privilege (any mode but User; `LDRT`/`STRT` and the user-bank transfers are not).
    pub privileged: bool,
    /// 1, 2 or 4 bytes (the alignment check's).
    pub size: u8,
}

/// A page's two bits for the caches and the write buffer, as its table entry has them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct PageBits {
    /// C: reads load lines.
    pub cacheable: bool,
    /// B: writes take the buffer, and with C stay in their lines.
    pub bufferable: bool,
}

impl PageBits {
    /// The bits of a section's or a page's entry: C is bit 3, B bit 2.
    #[must_use]
    #[inline(always)]
    pub const fn of(entry: u32) -> Self {
        Self {
            cacheable: entry & 1 << 3 != 0,
            bufferable: entry & 1 << 2 != 0,
        }
    }
}

/// A translation's fault as the fault status register reports it: the status (FSR bits 3:0) and the domain (bits
/// 7:4). The fault address is the access's virtual address.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The status, one of the constants below.
    pub status: u8,
    /// The domain the faulting entry names (0 where none does).
    pub domain: u8,
}

impl Fault {
    /// An alignment fault (ARMv4 and ARMv5 also report `0b0011`; the model reports this one).
    pub const ALIGNMENT: u8 = 0b0001;
    /// An external abort on a first-level table walk.
    pub const WALK_FIRST: u8 = 0b1100;
    /// An external abort on a second-level table walk.
    pub const WALK_SECOND: u8 = 0b1110;
    /// A translation fault: a section's first-level entry is a fault entry.
    pub const TRANSLATION_SECTION: u8 = 0b0101;
    /// A translation fault: a page's second-level entry is a fault entry.
    pub const TRANSLATION_PAGE: u8 = 0b0111;
    /// A domain fault on a section: its domain is "no access".
    pub const DOMAIN_SECTION: u8 = 0b1001;
    /// A domain fault on a page.
    pub const DOMAIN_PAGE: u8 = 0b1011;
    /// A permission fault on a section: its access bits refuse the access.
    pub const PERMISSION_SECTION: u8 = 0b1101;
    /// A permission fault on a page.
    pub const PERMISSION_PAGE: u8 = 0b1111;
    /// An external abort on a section's access (not a line fetch).
    pub const EXTERNAL_SECTION: u8 = 0b1000;
    /// An external abort on a page's access (not a line fetch).
    pub const EXTERNAL_PAGE: u8 = 0b1010;

    /// The fault status register's value.
    #[must_use]
    pub const fn fsr(self) -> u32 {
        ((self.domain as u32 & 0xF) << 4) | (self.status as u32 & 0xF)
    }
}

/// A fetch's translation, one page. It holds for every address of the page until [`Mmu::generation`] moves.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The virtual page's base.
    pub va: u32,
    /// The physical page's base.
    pub pa: u32,
    /// The page's size (a power of two) less one.
    pub mask: u32,
}

impl Page {
    /// The whole address space mapped onto itself: what no translation gives.
    pub const FLAT: Self = Self {
        va: 0,
        pa: 0,
        mask: u32::MAX,
    };

    /// The physical address of `va`, an address of the page.
    #[must_use]
    #[inline(always)]
    pub const fn pa_of(&self, va: u32) -> u32 {
        self.pa | (va & self.mask)
    }
}

/// What a table walk reads, and what its entry covers.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Walk {
    /// The first-level entry's physical address.
    pub first: u32,
    /// The second-level entry's, for a page.
    pub second: Option<u32>,
    /// The section's or the page's size less one.
    pub mask: u32,
}

/// The memory-management unit a variant carries.
pub trait Mmu: Clone + Default + 'static {
    /// Whether addresses are translated: `false` lets a core leave every call out at compile time.
    const TRANSLATES: bool;

    /// A data access's physical address, or its fault: alignment, translation, domain, permission, or an external
    /// abort on a table walk read through `bus` ([`ArmBus::table_read`]). A translating MMU records the fault's status
    /// and address itself (ARMv4 and ARMv5 record data aborts only).
    fn data<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault>;

    /// An instruction fetch's page, or its fault (recorded nowhere: the prefetch abort is taken if the instruction
    /// executes).
    fn fetch<B: ArmBus>(&mut self, bus: &mut B, va: u32, privileged: bool) -> Result<Page, Fault>;

    /// Records an external abort the bus answered at `far` in the fault status and address registers.
    fn record(&mut self, fault: Fault, far: u32);

    /// The bits of the page the last data access was translated through, for a core with caches: none set where the MMU
    /// is off, or keeps none (the default).
    #[inline(always)]
    fn page_bits(&self) -> PageBits {
        PageBits::default()
    }

    /// The modified virtual address of `va`, which the caches go by: `va` itself but for an MMU with a process id.
    #[inline(always)]
    fn modified(&self, va: u32) -> u32 {
        va
    }

    /// What a walk for `va` reads, where the last access or fetch there was translated: `None` where the MMU is off, or
    /// says nothing of its walks (the default).
    #[inline(always)]
    fn walk_of(&self, va: u32) -> Option<Walk> {
        let _ = va;
        None
    }

    /// Moves whenever a page this MMU gave may be stale (the MMU on or off, the table base or the domains written, a
    /// TLB entry invalidated). A core that keeps a fetch window derives it again when this moves.
    fn generation(&self) -> u32;
}

/// An ARMv4 MMU's registers as a system control coprocessor reads and writes them: c1's MMU bits, the table base (c2),
/// the domains (c3), the fault status and address (c5, c6), the FCSE process id (c13) and c8's TLB invalidations. Each
/// MMU type answers as its own methods of the same names do.
pub trait MmuRegisters: Mmu {
    /// c1's bits the translation obeys.
    fn control(&self) -> u32;
    /// Takes those bits from a write of the control register.
    fn set_control(&mut self, c1: u32);
    /// Whether the MMU is on.
    fn enabled(&self) -> bool {
        self.control() & 1 != 0
    }
    /// c2.
    fn ttb(&self) -> u32;
    /// Writes c2.
    fn set_ttb(&mut self, v: u32);
    /// c3.
    fn dacr(&self) -> u32;
    /// Writes c3.
    fn set_dacr(&mut self, v: u32);
    /// c5.
    fn fsr(&self) -> u32;
    /// Writes c5.
    fn set_fsr(&mut self, v: u32);
    /// c6.
    fn far(&self) -> u32;
    /// Writes c6.
    fn set_far(&mut self, v: u32);
    /// c13: the FCSE process id.
    fn fcse(&self) -> u32;
    /// Writes c13.
    fn set_fcse(&mut self, v: u32);
    /// Invalidates the whole TLB.
    fn flush(&mut self);
    /// Invalidates the TLB's entry for virtual address `va`.
    fn invalidate(&mut self, va: u32);
}

/// No MMU: physical = virtual, nothing checked, nothing recorded, at no cost (the ARM7TDMI's).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoMmu;

impl Mmu for NoMmu {
    const TRANSLATES: bool = false;

    #[inline(always)]
    fn data<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault> {
        let _ = (bus, acc);
        Ok(va)
    }

    #[inline(always)]
    fn fetch<B: ArmBus>(&mut self, bus: &mut B, va: u32, privileged: bool) -> Result<Page, Fault> {
        let _ = (bus, va, privileged);
        Ok(Page::FLAT)
    }

    #[inline(always)]
    fn record(&mut self, fault: Fault, far: u32) {
        let _ = (fault, far);
    }

    #[inline(always)]
    fn generation(&self) -> u32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::Origin;

    use crate::bus::{Ack, Data, FetchRegion};

    /// A bus that panics on any call: `NoMmu` must not touch it.
    struct Never;

    impl ArmBus for Never {
        fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
            unreachable!()
        }
        fn fetch32(&mut self, _id: u32, _off: u32) -> [u8; 4] {
            unreachable!()
        }
        fn fetch16(&mut self, _id: u32, _off: u32) -> [u8; 2] {
            unreachable!()
        }
        fn read32(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            unreachable!()
        }
        fn read16(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            unreachable!()
        }
        fn read8(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            unreachable!()
        }
        fn write32(&mut self, _pa: u32, _value: u32, _ctx: &Origin) -> Ack {
            unreachable!()
        }
        fn write16(&mut self, _pa: u32, _value: u16, _ctx: &Origin) -> Ack {
            unreachable!()
        }
        fn write8(&mut self, _pa: u32, _value: u8, _ctx: &Origin) -> Ack {
            unreachable!()
        }
    }

    impl ngfxe_emu_core::StepCrossing for Never {}

    #[test]
    fn no_mmu_is_the_identity_and_zero_sized() {
        let mut m = NoMmu;
        let acc = Access {
            write: true,
            privileged: false,
            size: 4,
        };
        assert_eq!(m.data(&mut Never, 0x0A00_1236, acc), Ok(0x0A00_1236));
        let p = m.fetch(&mut Never, 0xFFFF_0000, false).unwrap();
        assert_eq!((p, p.pa_of(0xFFFF_0004)), (Page::FLAT, 0xFFFF_0004));
        m.record(
            Fault {
                status: Fault::EXTERNAL_SECTION,
                domain: 0,
            },
            4,
        );
        assert_eq!(m.generation(), 0);
        assert_eq!(size_of::<NoMmu>(), 0);
        const { assert!(!NoMmu::TRANSLATES) };
    }

    #[test]
    fn a_fault_reads_as_its_status_register() {
        let f = Fault {
            status: Fault::DOMAIN_SECTION,
            domain: 0xC,
        };
        assert_eq!(f.fsr(), 0xC9);
        let p = Page {
            va: 0x0010_0000,
            pa: 0x0A00_0000,
            mask: 0x000F_FFFF,
        };
        assert_eq!(p.pa_of(0x0012_3456), 0x0A02_3456);
    }
}
