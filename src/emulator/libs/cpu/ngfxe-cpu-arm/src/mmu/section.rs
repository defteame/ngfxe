// SPDX-License-Identifier: MPL-2.0

//! The section MMU: ARMv4's first-level translation as the TI925T runs it and the 6230's software uses it.
//!
//! - The table: 4,096 first-level entries at the table base (c2, bits 31:14), one per megabyte of the modified virtual
//!   address. An entry is a section (bits 1:0 = `10`: its base in bits 31:20, its access bits in 11:10, its domain in
//!   8:5) or a fault (`00`). A coarse (`01`) or fine (`11`) entry (a second-level table) is answered as a translation
//!   fault and counted ([`SectionMmu::second_level`]). The 6230's software builds sections only: its table's builder
//!   writes ten ranges of sections, every megabyte onto itself, and no build read makes a second-level table. Pages
//!   are Symbian's need, WD2's: the page MMU ([`PageMmu`](crate::mmu::PageMmu)) walks both levels.
//! - The checks, in the architecture's order: alignment (with c1's A bit: a halfword at an odd address, a word at an
//!   address not a multiple of four, whether or not the MMU is on), the walk (an external abort on it), the entry's
//!   kind, the domain (c3: "no access" and the reserved value fault, "client" checks the access bits, "manager" does
//!   not), and the access bits with c1's S and R bits. `AP = 00` is "no access" unless S (privileged read-only) or R
//!   (read-only) says otherwise; the software marks its code read-only this way ("ROM protection").
//! - The fault registers: a data access's fault writes the fault status (c5) and the fault address (c6); a fetch's
//!   writes neither. Both are writable.
//! - FCSE (c13): a virtual address in the low 32 MiB is modified by the process id (bits 31:25) before translation.
//! - The TLB caches first-level entries by modified megabyte. A miss fills it through the bus's
//!   [`ArmBus::table_read`]; a table base write or an "invalidate the TLB" empties it whole, a single-entry
//!   invalidation one entry. It never evicts, so a run sees the table as it stood when an entry was last invalidated.
//!   That matches the part, whose software invalidates every entry it rewrites (the 6230's entry writer cleans its
//!   line and invalidates that one entry on both sides). It is not state: a load empties it.
//!
//! Every change that can move a translation a core keeps moves [`Mmu::generation`].

use alloc::boxed::Box;
use alloc::vec;

use crate::bus::ArmBus;
use crate::mmu::{Access, Fault, Mmu, MmuRegisters, Page};

/// c1's MMU enable.
pub const C1_M: u32 = 1 << 0;
/// c1's alignment-fault enable.
pub const C1_A: u32 = 1 << 1;
/// c1's system protection bit.
pub const C1_S: u32 = 1 << 8;
/// c1's ROM protection bit.
pub const C1_R: u32 = 1 << 9;
/// The bits of c1 a translation obeys.
pub const C1_MMU_BITS: u32 = C1_M | C1_A | C1_S | C1_R;

/// The FCSE process id's bits (c13).
pub(super) const FCSE_PID: u32 = 0xFE00_0000;
/// A section's base.
const SECTION_BASE: u32 = 0xFFF0_0000;
/// A section's size less one.
const SECTION_MASK: u32 = 0x000F_FFFF;
/// The TLB's "nothing cached" (a section entry always has bit 1 set).
const NONE: u32 = 0;

/// The section MMU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionMmu {
    /// c1's [`C1_MMU_BITS`] as last written.
    control: u32,
    /// c2 as written (the walk reads bits 31:14).
    ttb: u32,
    /// c3: sixteen domains, two bits each.
    dacr: u32,
    /// c5: the fault status.
    fsr: u32,
    /// c6: the fault address.
    far: u32,
    /// c13: the FCSE process id, bits 31:25.
    fcse: u32,
    /// The TLB, by modified megabyte; [`NONE`] where nothing is cached. Not state.
    tlb: Box<[u32]>,
    /// Moves whenever a translation given may be stale. Not state.
    generation: u32,
    /// Second-level entries met (answered as translation faults). Not state.
    second_level: u64,
}

impl Default for SectionMmu {
    fn default() -> Self {
        Self {
            control: 0,
            ttb: 0,
            dacr: 0,
            fsr: 0,
            far: 0,
            fcse: 0,
            tlb: vec![NONE; 4096].into_boxed_slice(),
            generation: 0,
            second_level: 0,
        }
    }
}

/// Whether access bits `ap` with c1's S and R allow the access.
#[inline]
pub(super) const fn allowed(ap: u32, control: u32, write: bool, privileged: bool) -> bool {
    match ap {
        0 => match (control & C1_S != 0, control & C1_R != 0) {
            // S: privileged read-only; R: read-only for all; neither, or both (reserved): no access
            (true, false) => privileged && !write,
            (false, true) => !write,
            _ => false,
        },
        1 => privileged,
        2 => privileged || !write,
        _ => true,
    }
}

impl SectionMmu {
    /// A reset MMU: off, every register 0, the TLB empty.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// c1's bits the translation obeys ([`C1_MMU_BITS`]).
    #[must_use]
    pub fn control(&self) -> u32 {
        self.control
    }

    /// Takes c1's [`C1_MMU_BITS`] from a write of the control register. The regime changes when M, S or R move.
    pub fn set_control(&mut self, c1: u32) {
        let v = c1 & C1_MMU_BITS;
        if (v ^ self.control) & (C1_M | C1_S | C1_R) != 0 {
            self.bump();
        }
        self.control = v;
    }

    /// Whether the MMU is on.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.control & C1_M != 0
    }

    /// c2, as written.
    #[must_use]
    pub fn ttb(&self) -> u32 {
        self.ttb
    }

    /// Writes c2: the TLB empties.
    pub fn set_ttb(&mut self, v: u32) {
        self.ttb = v;
        self.flush();
    }

    /// c3.
    #[must_use]
    pub fn dacr(&self) -> u32 {
        self.dacr
    }

    /// Writes c3: the regime changes (the TLB keeps its entries: they are the table's, not the permissions').
    pub fn set_dacr(&mut self, v: u32) {
        self.dacr = v;
        self.bump();
    }

    /// c5.
    #[must_use]
    pub fn fsr(&self) -> u32 {
        self.fsr
    }

    /// Writes c5.
    pub fn set_fsr(&mut self, v: u32) {
        self.fsr = v;
    }

    /// c6.
    #[must_use]
    pub fn far(&self) -> u32 {
        self.far
    }

    /// Writes c6.
    pub fn set_far(&mut self, v: u32) {
        self.far = v;
    }

    /// c13: the FCSE process id (bits 31:25).
    #[must_use]
    pub fn fcse(&self) -> u32 {
        self.fcse
    }

    /// Writes c13: the virtual addresses of the low 32 MiB move, so the regime changes.
    pub fn set_fcse(&mut self, v: u32) {
        self.fcse = v & FCSE_PID;
        self.bump();
    }

    /// Invalidates the whole TLB.
    pub fn flush(&mut self) {
        self.tlb.fill(NONE);
        self.bump();
    }

    /// Invalidates the TLB's entry for virtual address `va` (the single-entry invalidations: c8, c5, 1 and c8, c6, 1).
    pub fn invalidate(&mut self, va: u32) {
        let i = (self.modify(va) >> 20) as usize;
        if let Some(e) = self.tlb.get_mut(i) {
            *e = NONE;
        }
        self.bump();
    }

    /// Second-level entries met since the MMU was made.
    #[must_use]
    pub fn second_level(&self) -> u64 {
        self.second_level
    }

    /// The physical address of `va` for an instrument: `read` reads the first-level entry (its physical address in,
    /// the entry or `None` out), never the TLB, and nothing is cached, counted or checked. With the MMU off it answers
    /// `va`; anything but a section entry answers `None`.
    #[must_use]
    pub fn peek_pa(&self, va: u32, read: impl FnOnce(u32) -> Option<u32>) -> Option<u32> {
        if !self.enabled() {
            return Some(va);
        }
        let mva = self.modify(va);
        let e = read((self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2))?;
        (e & 3 == 0b10).then_some((e & 0xFFF0_0000) | (mva & 0x000F_FFFF))
    }

    /// Every register at once, as a state load sets them: the TLB empties.
    pub fn load(&mut self, control: u32, ttb: u32, dacr: u32, fsr: u32, far: u32, fcse: u32) {
        self.control = control & C1_MMU_BITS;
        self.ttb = ttb;
        self.dacr = dacr;
        self.fsr = fsr;
        self.far = far;
        self.fcse = fcse & FCSE_PID;
        self.flush();
    }

    #[inline]
    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// The modified virtual address: FCSE's process id added below 32 MiB.
    #[inline(always)]
    fn modify(&self, va: u32) -> u32 {
        if va < 0x0200_0000 { va | self.fcse } else { va }
    }

    /// The first-level entry for modified address `mva`, from the TLB or walked.
    #[inline]
    fn entry<B: ArmBus>(&mut self, bus: &mut B, mva: u32) -> Result<u32, Fault> {
        let i = (mva >> 20) as usize;
        let cached = self.tlb.get(i).copied().unwrap_or(NONE);
        if cached != NONE {
            return Ok(cached);
        }
        let at = (self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2);
        let d = bus.table_read(at);
        if d.abort {
            return Err(Fault {
                status: Fault::WALK_FIRST,
                domain: 0,
            });
        }
        if d.value & 3 == 0b10
            && let Some(e) = self.tlb.get_mut(i)
        {
            *e = d.value;
        }
        Ok(d.value)
    }

    /// The section entry's checks for an access: the physical section's base, or the fault.
    #[inline]
    fn check(&mut self, e: u32, write: bool, privileged: bool) -> Result<u32, Fault> {
        match e & 3 {
            0b10 => {}
            0b00 => {
                return Err(Fault {
                    status: Fault::TRANSLATION_SECTION,
                    domain: 0,
                });
            }
            _ => {
                self.second_level += 1;
                return Err(Fault {
                    status: Fault::TRANSLATION_SECTION,
                    domain: ((e >> 5) & 0xF) as u8,
                });
            }
        }
        let domain = (e >> 5) & 0xF;
        match (self.dacr >> (2 * domain)) & 3 {
            // manager: no permission check
            3 => {}
            // client: the access bits
            1 => {
                if !allowed((e >> 10) & 3, self.control, write, privileged) {
                    return Err(Fault {
                        status: Fault::PERMISSION_SECTION,
                        domain: domain as u8,
                    });
                }
            }
            // no access, and the reserved value
            _ => {
                return Err(Fault {
                    status: Fault::DOMAIN_SECTION,
                    domain: domain as u8,
                });
            }
        }
        Ok(e & SECTION_BASE)
    }
}

impl Mmu for SectionMmu {
    const TRANSLATES: bool = true;

    #[inline]
    fn data<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault> {
        let r = self.data_unrecorded(bus, va, acc);
        if let Err(f) = r {
            self.record(f, va);
        }
        r
    }

    fn fetch<B: ArmBus>(&mut self, bus: &mut B, va: u32, privileged: bool) -> Result<Page, Fault> {
        if self.control & C1_M == 0 {
            return Ok(Page::FLAT);
        }
        let mva = self.modify(va);
        let e = self.entry(bus, mva)?;
        let base = self.check(e, false, privileged)?;
        Ok(Page {
            va: va & SECTION_BASE,
            pa: base,
            mask: SECTION_MASK,
        })
    }

    #[inline]
    fn record(&mut self, fault: Fault, far: u32) {
        self.fsr = fault.fsr();
        self.far = far;
    }

    #[inline(always)]
    fn generation(&self) -> u32 {
        self.generation
    }
}

impl SectionMmu {
    /// Where an access of `va`'s byte goes, or `None` where it would fault: nothing recorded. The TLB takes the entry as
    /// an access's does.
    pub fn ask<B: ArmBus>(&mut self, bus: &mut B, va: u32, write: bool, privileged: bool) -> Option<u32> {
        let acc = Access {
            write,
            privileged,
            size: 1,
        };
        self.data_unrecorded(bus, va, acc).ok()
    }

    /// Whether `va`'s megabyte lies at its own address and its instructions may be fetched: by the entry the TLB holds,
    /// else by the one in the table, which `read` reads (its physical address in, the entry or `None` out). Nothing is
    /// cached or counted. With the MMU off, always.
    #[must_use]
    pub fn flat(&self, va: u32, privileged: bool, read: impl FnOnce(u32) -> Option<u32>) -> bool {
        if self.control & C1_M == 0 {
            return true;
        }
        let mva = self.modify(va);
        let held = self.tlb.get((mva >> 20) as usize).copied().unwrap_or(NONE);
        let e = match held {
            NONE => read((self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2)).unwrap_or(0),
            e => e,
        };
        let domain = (self.dacr >> (2 * ((e >> 5) & 0xF))) & 3;
        mva == va
            && e & 3 == 0b10
            && e & SECTION_BASE == va & SECTION_BASE
            && (domain == 3 || (domain == 1 && allowed((e >> 10) & 3, self.control, false, privileged)))
    }

    /// Where the first-level table lies: its 16 KiB's physical address, with the MMU on.
    #[must_use]
    pub fn table(&self) -> Option<u32> {
        self.enabled().then_some(self.ttb & 0xFFFF_C000)
    }

    /// [`Mmu::data`] without the recording.
    #[inline]
    fn data_unrecorded<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault> {
        if self.control & C1_A != 0 && va & u32::from(acc.size.max(1) - 1) != 0 {
            return Err(Fault {
                status: Fault::ALIGNMENT,
                domain: 0,
            });
        }
        if self.control & C1_M == 0 {
            return Ok(va);
        }
        let mva = self.modify(va);
        let e = self.entry(bus, mva)?;
        let base = self.check(e, acc.write, acc.privileged)?;
        Ok(base | (mva & SECTION_MASK))
    }
}

impl MmuRegisters for SectionMmu {
    fn control(&self) -> u32 {
        SectionMmu::control(self)
    }
    fn set_control(&mut self, c1: u32) {
        SectionMmu::set_control(self, c1);
    }
    fn ttb(&self) -> u32 {
        SectionMmu::ttb(self)
    }
    fn set_ttb(&mut self, v: u32) {
        SectionMmu::set_ttb(self, v);
    }
    fn dacr(&self) -> u32 {
        SectionMmu::dacr(self)
    }
    fn set_dacr(&mut self, v: u32) {
        SectionMmu::set_dacr(self, v);
    }
    fn fsr(&self) -> u32 {
        SectionMmu::fsr(self)
    }
    fn set_fsr(&mut self, v: u32) {
        SectionMmu::set_fsr(self, v);
    }
    fn far(&self) -> u32 {
        SectionMmu::far(self)
    }
    fn set_far(&mut self, v: u32) {
        SectionMmu::set_far(self, v);
    }
    fn fcse(&self) -> u32 {
        SectionMmu::fcse(self)
    }
    fn set_fcse(&mut self, v: u32) {
        SectionMmu::set_fcse(self, v);
    }
    fn flush(&mut self) {
        SectionMmu::flush(self);
    }
    fn invalidate(&mut self, va: u32) {
        SectionMmu::invalidate(self, va);
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use ngfxe_emu_core::Origin;

    use crate::bus::{Ack, Data, FetchRegion};

    /// A translation table in 64 KiB of RAM at 0x0A00_0000, reads counted; everything else refused.
    struct Table {
        ram: Vec<u8>,
        walks: u32,
    }

    const TABLE: u32 = 0x0A00_0000;

    impl Table {
        fn new() -> Self {
            Self {
                ram: vec![0; 0x1_0000],
                walks: 0,
            }
        }
        fn set(&mut self, mb: u32, entry: u32) {
            let at = (mb * 4) as usize;
            self.ram[at..at + 4].copy_from_slice(&entry.to_le_bytes());
        }
    }

    impl ArmBus for Table {
        fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
            None
        }
        fn fetch32(&mut self, _id: u32, _off: u32) -> [u8; 4] {
            [0; 4]
        }
        fn fetch16(&mut self, _id: u32, _off: u32) -> [u8; 2] {
            [0; 2]
        }
        fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
            self.walks += 1;
            let at = pa.wrapping_sub(TABLE) as usize;
            match self.ram.get(at..at + 4) {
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

    impl ngfxe_emu_core::StepCrossing for Table {}

    /// A section entry: base `mb` MiB, access bits `ap`, domain `d`.
    const fn section(mb: u32, ap: u32, d: u32) -> u32 {
        (mb << 20) | (ap << 10) | (d << 5) | 0b10
    }

    const R: Access = Access {
        write: false,
        privileged: true,
        size: 4,
    };
    const W: Access = Access {
        write: true,
        privileged: true,
        size: 4,
    };
    const UR: Access = Access {
        write: false,
        privileged: false,
        size: 4,
    };
    const UW: Access = Access {
        write: true,
        privileged: false,
        size: 4,
    };

    fn on(t: &mut Table, c1: u32) -> SectionMmu {
        let mut m = SectionMmu::new();
        m.set_ttb(TABLE);
        m.set_dacr(0x5555_5555); // every domain "client"
        m.set_control(c1 | C1_M);
        let _ = t;
        m
    }

    #[test]
    fn a_peek_reads_the_table_as_it_stands_and_leaves_the_tlb() {
        let mut t = Table::new();
        t.set(0x001, section(0x123, 0, 0));
        t.set(0x002, 0b01 | (5 << 5)); // a coarse table's entry
        let entry = |t: &Table, at: u32| {
            let i = at.wrapping_sub(TABLE) as usize;
            t.ram
                .get(i..i + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let off = SectionMmu::new();
        assert_eq!(
            off.peek_pa(0x0012_3456, |_| None),
            Some(0x0012_3456),
            "off: the address itself"
        );
        let mut m = on(&mut t, 0);
        // a section, whatever its access bits; a second-level entry and an unreadable table answer nothing
        assert_eq!(m.peek_pa(0x001F_FFFC, |at| entry(&t, at)), Some(0x123F_FFFC));
        assert_eq!(m.peek_pa(0x0020_0000, |at| entry(&t, at)), None);
        assert_eq!(m.peek_pa(0x0010_0000, |_| None), None);
        // FCSE moves the low 32 MiB: process 1's 0x0010_0000 is 0x0210_0000, megabyte 0x021
        m.set_fcse(1 << 25);
        t.set(0x021, section(0x456, 3, 0));
        assert_eq!(m.peek_pa(0x0010_0004, |at| entry(&t, at)), Some(0x4560_0004));
        assert_eq!(
            (t.walks, m.second_level()),
            (0, 0),
            "nothing walked through the bus, nothing counted"
        );
        // the TLB untouched: the access walks the table once
        assert_eq!(m.data(&mut t, 0x0010_0004, R), Ok(0x4560_0004));
        assert_eq!(t.walks, 1);
    }

    #[test]
    fn flat_is_a_fetchable_megabyte_at_its_own_address_by_the_tlb_then_the_table() {
        let entry = |t: &Table, at: u32| {
            let i = at.wrapping_sub(TABLE) as usize;
            t.ram
                .get(i..i + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let mut t = Table::new();
        t.set(0x001, section(0x001, 3, 0));
        t.set(0x002, section(0x123, 3, 0)); // elsewhere
        t.set(0x003, section(0x003, 1, 0)); // privileged alone
        t.set(0x004, 0b01); // a coarse table's entry
        assert!(SectionMmu::new().flat(0x0020_0000, true, |_| None), "the MMU off");
        let mut m = on(&mut t, 0);
        let flat = |m: &SectionMmu, t: &Table, va, privileged| m.flat(va, privileged, |at| entry(t, at));
        assert!(flat(&m, &t, 0x0012_3456, true) && flat(&m, &t, 0x0012_3456, false));
        assert!(!flat(&m, &t, 0x0020_0000, true) && !flat(&m, &t, 0x0040_0000, true));
        assert!(flat(&m, &t, 0x0030_0000, true) && !flat(&m, &t, 0x0030_0000, false));
        assert!(!m.flat(0x0010_0000, true, |_| None), "a table that does not read");
        // the TLB's entry stands over the table's until it is invalidated
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x0010_0000));
        t.set(0x001, section(0x456, 3, 0));
        assert!(flat(&m, &t, 0x0010_0000, true));
        m.invalidate(0x0010_0000);
        assert!(!flat(&m, &t, 0x0010_0000, true));
        // a domain with no access, and the process id over the low 32 MiB
        m.set_dacr(0);
        assert!(!flat(&m, &t, 0x0030_0000, true));
        m.set_dacr(3);
        assert!(flat(&m, &t, 0x0030_0000, true));
        m.set_fcse(1 << 25);
        t.set(0x023, section(0x003, 3, 0));
        assert!(
            !flat(&m, &t, 0x0030_0000, true),
            "a modified address is another megabyte's"
        );
    }

    #[test]
    fn a_question_records_no_fault_and_fills_the_tlb_as_an_access() {
        let mut t = Table::new();
        t.set(0x001, section(0x123, 0, 0));
        let mut m = on(&mut t, C1_R);
        assert_eq!(m.table(), Some(TABLE));
        assert_eq!(m.ask(&mut t, 0x0010_0004, false, true), Some(0x1230_0004));
        assert_eq!(m.ask(&mut t, 0x0010_0004, true, true), None, "read-only");
        assert_eq!(m.ask(&mut t, 0x0050_0000, false, true), None, "no entry");
        assert_eq!(
            (m.fsr(), m.far(), t.walks),
            (0, 0, 2),
            "nothing recorded; one walk a megabyte held"
        );
    }

    #[test]
    fn off_is_the_identity_and_walks_nothing() {
        let mut t = Table::new();
        let mut m = SectionMmu::new();
        assert_eq!(m.data(&mut t, 0x0123_4567, R), Ok(0x0123_4567));
        assert_eq!(m.fetch(&mut t, 0x0123_4566, true), Ok(Page::FLAT));
        assert_eq!(t.walks, 0);
    }

    #[test]
    fn a_section_maps_its_megabyte_and_the_tlb_keeps_it() {
        let mut t = Table::new();
        t.set(0x0A0, section(0x0A0, 3, 0));
        t.set(0x001, section(0x123, 3, 0));
        let mut m = on(&mut t, 0);
        assert_eq!(m.data(&mut t, 0x0A00_1234, W), Ok(0x0A00_1234));
        assert_eq!(m.data(&mut t, 0x001F_FFFC, R), Ok(0x123F_FFFC));
        let p = m.fetch(&mut t, 0x0012_3456, true).unwrap();
        assert_eq!(
            (p.va, p.pa, p.mask, p.pa_of(0x0012_3456)),
            (0x0010_0000, 0x1230_0000, 0xF_FFFF, 0x1232_3456)
        );
        assert_eq!(t.walks, 2, "one walk per megabyte, then the TLB");
        // the table rewritten: the TLB keeps the old entry until that entry is invalidated
        t.set(0x001, section(0x456, 3, 0));
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x1230_0000));
        let g = m.generation();
        m.invalidate(0x0010_0000);
        assert_ne!(m.generation(), g);
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x4560_0000));
    }

    #[test]
    fn a_fault_entry_and_a_second_level_entry_are_translation_faults() {
        let mut t = Table::new();
        t.set(0x002, 0b01 | (5 << 5)); // a coarse table's entry
        let mut m = on(&mut t, 0);
        let f = m.data(&mut t, 0x0030_0000, W).unwrap_err();
        assert_eq!(f.status, Fault::TRANSLATION_SECTION);
        assert_eq!((m.fsr(), m.far()), (0x05, 0x0030_0000));
        let f = m.data(&mut t, 0x0020_0010, R).unwrap_err();
        assert_eq!(
            (f.status, f.domain, m.second_level()),
            (Fault::TRANSLATION_SECTION, 5, 1)
        );
        // a fetch's fault records nothing
        m.set_fsr(0);
        m.set_far(0);
        assert!(m.fetch(&mut t, 0x0030_0000, true).is_err());
        assert_eq!((m.fsr(), m.far()), (0, 0));
    }

    #[test]
    fn the_domains() {
        let mut t = Table::new();
        t.set(0x000, section(0, 0, 3)); // AP 00: no access for a client
        let mut m = on(&mut t, 0);
        // client: the access bits refuse
        let f = m.data(&mut t, 0x10, R).unwrap_err();
        assert_eq!((f.status, f.domain, m.fsr()), (Fault::PERMISSION_SECTION, 3, 0x3D));
        // manager: no check
        m.set_dacr(3 << 6);
        assert_eq!(m.data(&mut t, 0x10, UW), Ok(0x10));
        // no access, and the reserved value
        for d in [0, 2] {
            m.set_dacr(d << 6);
            let f = m.data(&mut t, 0x10, R).unwrap_err();
            assert_eq!((f.status, f.domain, m.fsr()), (Fault::DOMAIN_SECTION, 3, 0x39));
        }
    }

    #[test]
    fn the_access_bits_with_s_and_r() {
        let mut t = Table::new();
        for ap in 0..4 {
            t.set(ap, section(ap, ap, 0));
        }
        // (ap, S, R) -> (privileged read, privileged write, user read, user write)
        let rows: [(u32, u32, [bool; 4]); 7] = [
            (0, 0, [false, false, false, false]),
            (0, C1_S, [true, false, false, false]),
            (0, C1_R, [true, false, true, false]),
            (0, C1_S | C1_R, [false, false, false, false]),
            (1, 0, [true, true, false, false]),
            (2, 0, [true, true, true, false]),
            (3, 0, [true, true, true, true]),
        ];
        for (ap, sr, want) in rows {
            let mut m = on(&mut t, sr);
            let va = ap << 20;
            let got = [R, W, UR, UW].map(|a| m.data(&mut t, va, a).is_ok());
            assert_eq!(got, want, "AP {ap}, c1 {sr:#x}");
        }
    }

    #[test]
    fn rom_protection_reads_no_access_as_read_only() {
        // the 6230's code sections: AP 00 with R set — read and fetched, never written
        let mut t = Table::new();
        t.set(0x003, section(0x003, 0, 0));
        let mut m = on(&mut t, C1_R);
        assert_eq!(m.data(&mut t, 0x0030_0100, R), Ok(0x0030_0100));
        assert!(m.fetch(&mut t, 0x0030_0100, false).is_ok());
        let f = m.data(&mut t, 0x0030_0100, W).unwrap_err();
        assert_eq!(f.status, Fault::PERMISSION_SECTION);
    }

    #[test]
    fn alignment_faults_with_a_on_or_off() {
        let mut t = Table::new();
        let mut m = SectionMmu::new();
        let half = Access {
            write: false,
            privileged: true,
            size: 2,
        };
        assert_eq!(m.data(&mut t, 0x1001, half), Ok(0x1001), "A clear: no check");
        m.set_control(C1_A);
        let f = m.data(&mut t, 0x1001, half).unwrap_err();
        assert_eq!((f.status, m.fsr(), m.far()), (Fault::ALIGNMENT, 0x01, 0x1001));
        assert!(m.data(&mut t, 0x1002, W).is_err(), "a word at a halfword");
        assert_eq!(
            m.data(&mut t, 0x1003, Access { size: 1, ..R }),
            Ok(0x1003),
            "a byte anywhere"
        );
        assert_eq!(t.walks, 0, "the MMU off: alignment alone");
    }

    #[test]
    fn a_walk_refused_is_an_external_abort_on_it() {
        let mut t = Table::new();
        let mut m = on(&mut t, 0);
        m.set_ttb(0x2000_0000); // outside the table's RAM
        let f = m.data(&mut t, 0x10, R).unwrap_err();
        assert_eq!((f.status, m.fsr()), (Fault::WALK_FIRST, 0x0C));
    }

    #[test]
    fn fcse_moves_the_low_32_mib() {
        let mut t = Table::new();
        t.set(0x040, section(0x0A0, 3, 0)); // modified megabyte 0x040 = 64 MiB
        let mut m = on(&mut t, 0);
        m.set_fcse(0x0400_0000 | 0x1234); // process 2; the low bits are not the id
        assert_eq!(m.fcse(), 0x0400_0000);
        assert_eq!(m.data(&mut t, 0x0000_0010, R), Ok(0x0A00_0010));
        let g = m.generation();
        m.set_fcse(0);
        assert_ne!(m.generation(), g);
    }

    #[test]
    fn regime_changes_move_the_generation() {
        let mut t = Table::new();
        let mut m = SectionMmu::new();
        let g = m.generation();
        m.set_control(C1_A); // A alone: no fetch moves
        assert_eq!(m.generation(), g);
        m.set_control(C1_A | C1_M);
        assert_ne!(m.generation(), g);
        let g = m.generation();
        m.set_ttb(TABLE);
        assert_ne!(m.generation(), g);
        let g = m.generation();
        m.set_dacr(1);
        assert_ne!(m.generation(), g);
        let g = m.generation();
        m.flush();
        assert_ne!(m.generation(), g);
        let _ = &mut t;
    }
}
