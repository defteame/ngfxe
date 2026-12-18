// SPDX-License-Identifier: MPL-2.0

//! The TI925T's system control coprocessor (CP15) over its [`SectionMmu`]: the operations the 6230's software makes
//! (27 of them, at 48 sites, behind an accessor library in its boot block) and what its crash record reads.
//!
//! | Register | Read | Write |
//! |---|---|---|
//! | c0 | the main id (`opc2` 0, and any other of `c0, c0`), the cache type (`opc2` 1) | ignored |
//! | c1 | the control register | the control register (bits 6:4 read as one); the MMU takes M, A, S, R |
//! | c2, c3 | the table base, the domains | the MMU's (a regime change) |
//! | c5, c6 | the fault status, the fault address (`c6, c0, 2`: a second address register, `c6, c0, 1`: zero) | written |
//! | c7 | undefined | the cache operations, whole and by line: legal no-ops; an instruction-cache invalidation is a code hint; `c7, c0, 4` waits for an interrupt |
//! | c8 | undefined | the TLB invalidated, whole (`opc2` 0) or one entry (`opc2` 1) |
//! | c9 | zero | ignored (the cache lockdown) |
//! | c10 (`crm` 0, 1, 4, 8) | zero | ignored (the TLB lockdown) |
//! | c13 | the FCSE process id (`opc2` 0), the context id (`opc2` 1) | written |
//! | c15 | TI's: the configuration (`c1`), the dirty-index bounds `I_max` (`c2`) and `I_min` (`c3`), the thread id (`c4`), the status (`c8`, zero) | the same; `c15, c8, 2` and `c15, c8, 0` wait for an interrupt |
//!
//! Every access is privileged: one made in User mode is undefined, as is every register not in the table.
//!
//! The waits for an interrupt: TI's MPU subsystems guide (SPRU671, its tables 10 and 13) names `c7, c0, 4` the wait and
//! keeps `c15, c8, 2` as the wait older code makes \[C:doc\]; QEMU's TI925T waits on a write of `c15, c8, 0`, the status
//! register TI's table only reads \[S\]. All three wait here. The 6230's 05.50 makes none of them: it stops its MCU's
//! clock through its clock controller, and its crash record alone reads the status \[C:fw\] \[C:run\].
//!
//! The values — the main id `0x54029252` (`0x54029152` when the configuration's bit 5 is set: the TI915T), the
//! cache type `0x05109149`, the control register's reset value `0x00000070`, `I_max` and `I_min` reset to 0 and `0xFF0`
//! and set back to those by every c7 operation (so TI's clean loop, which reads the two until the cache is clean, ends
//! at once), the configuration's writable bits `0xE7`, the thread id's `0xFFFF` — are QEMU's TI925T model's (QEMU's
//! `target/arm`: `ti925t_initfn` and `omap_cp_reginfo`, which Unicorn 2 carries) \[S\], until TI's documents
//! confirm them. That the control register's bits 6:4 read as one is the ARM9 family's rule \[S\]; QEMU keeps what is
//! written.

use crate::cp::{Coprocessor, CpReg, CpWrite};
use crate::mmu::SectionMmu;

/// The main id register: implementer TI (`0x54`), architecture ARMv4T, part `0x925`, revision 2 — QEMU's
/// `ARM_CPUID_TI925T` \[S\].
pub const MIDR: u32 = 0x5402_9252;
/// The main id with the configuration's OS-type bit set — QEMU's `ARM_CPUID_TI915T` \[S\].
pub const MIDR_TI915T: u32 = 0x5402_9152;
/// The cache type register — QEMU's TI925T \[S\].
pub const CTR: u32 = 0x0510_9149;
/// The control register's reset value — QEMU's TI925T `reset_sctlr` \[S\] (bits 6:4, which read as one).
pub const C1_RESET: u32 = 0x0000_0070;
/// The control register's bits that read as one.
const C1_SBO: u32 = 0x0000_0070;
/// c1's high-vectors bit.
pub const C1_V: u32 = 1 << 13;
/// `I_min`'s reset value (and after every c7 operation) — QEMU's \[S\].
pub const I_MIN_CLEAN: u32 = 0x0FF0;
/// `I_max`'s (QEMU's \[S\]).
pub const I_MAX_CLEAN: u32 = 0x0000;
/// The configuration's writable bits (QEMU's \[S\]).
const TICONFIG_BITS: u32 = 0xE7;
/// The configuration's OS-type bit, which makes the main id the TI915T's (QEMU's \[S\]).
const TICONFIG_OS_TYPE: u32 = 1 << 5;
/// The instruction cache's line (the 6230's by-range cache operations step 16 bytes).
const LINE: u32 = 16;

/// The TI925T's CP15.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ti925tCp15 {
    r: Ti925tRegs,
}

impl Default for Ti925tCp15 {
    fn default() -> Self {
        Self {
            r: Ti925tRegs {
                control: C1_RESET,
                ifar: 0,
                context: 0,
                ticonfig: 0,
                i_max: I_MAX_CLEAN,
                i_min: I_MIN_CLEAN,
                thread: 0,
            },
        }
    }
}

/// The coprocessor's registers, in the state section's order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Ti925tRegs {
    /// c1 as it reads.
    pub control: u32,
    /// c6, c0, 2.
    pub ifar: u32,
    /// c13, c0, 1.
    pub context: u32,
    /// c15, c1, 0.
    pub ticonfig: u32,
    /// c15, c2, 0: `I_max`.
    pub i_max: u32,
    /// c15, c3, 0: `I_min`.
    pub i_min: u32,
    /// c15, c4, 0.
    pub thread: u32,
}

impl Ti925tCp15 {
    /// c1 as it reads.
    #[must_use]
    pub fn control(&self) -> u32 {
        self.r.control
    }

    /// Every register, for a state section.
    #[must_use]
    pub fn regs(&self) -> Ti925tRegs {
        self.r
    }

    /// Every register from a state section, masked as a write masks them.
    pub fn set_regs(&mut self, r: Ti925tRegs) {
        self.r = Ti925tRegs {
            control: r.control | C1_SBO,
            ticonfig: r.ticonfig & TICONFIG_BITS,
            thread: r.thread & 0xFFFF,
            ..r
        };
    }

    /// The main id as it reads now.
    #[must_use]
    pub fn midr(&self) -> u32 {
        if self.r.ticonfig & TICONFIG_OS_TYPE != 0 {
            MIDR_TI915T
        } else {
            MIDR
        }
    }
}

impl Coprocessor<SectionMmu> for Ti925tCp15 {
    fn read(&mut self, mmu: &SectionMmu, reg: CpReg, privileged: bool) -> Option<u32> {
        if reg.cp != 15 || !privileged {
            return None;
        }
        let CpReg {
            opc1, crn, crm, opc2, ..
        } = reg;
        match (crn, opc1, crm, opc2) {
            (0, 0, 0, 1) => Some(CTR),
            (0, 0, 0, _) => Some(self.midr()),
            (1, 0, 0, 0) => Some(self.r.control),
            (2, 0, 0, 0) => Some(mmu.ttb()),
            (3, _, _, _) => Some(mmu.dacr()),
            (5, _, _, _) => Some(mmu.fsr()),
            (6, 0, 0, 0) => Some(mmu.far()),
            (6, 0, 0, 1) => Some(0),
            (6, 0, 0, 2) => Some(self.r.ifar),
            (9, _, _, _) => Some(0),
            (10, _, 0 | 1 | 4 | 8, _) => Some(0),
            (13, 0, 0, 0) => Some(mmu.fcse()),
            (13, 0, 0, 1) => Some(self.r.context),
            (15, 0, 0, 0) => Some(0),
            (15, 0, 1, 0) => Some(self.r.ticonfig),
            (15, 0, 2, 0) => Some(self.r.i_max),
            (15, 0, 3, 0) => Some(self.r.i_min),
            (15, 0, 4, 0) => Some(self.r.thread),
            (15, 0, 8, 0) => Some(0),
            _ => None,
        }
    }

    fn write(&mut self, mmu: &mut SectionMmu, reg: CpReg, value: u32, privileged: bool) -> Option<CpWrite> {
        if reg.cp != 15 || !privileged {
            return None;
        }
        let CpReg {
            opc1, crn, crm, opc2, ..
        } = reg;
        Some(match (crn, opc1, crm, opc2) {
            (0, _, _, _) => CpWrite::Done,
            (1, 0, 0, 0) => {
                self.r.control = value | C1_SBO;
                mmu.set_control(value);
                CpWrite::Regime
            }
            (2, 0, 0, 0) => {
                mmu.set_ttb(value);
                CpWrite::Regime
            }
            (3, _, _, _) => {
                mmu.set_dacr(value);
                CpWrite::Regime
            }
            (5, _, _, _) => {
                mmu.set_fsr(value);
                CpWrite::Done
            }
            (6, 0, 0, 0) => {
                mmu.set_far(value);
                CpWrite::Done
            }
            (6, 0, 0, 1) => CpWrite::Done,
            (6, 0, 0, 2) => {
                self.r.ifar = value;
                CpWrite::Done
            }
            // TI's wait for an interrupt (SPRU671's table 10), no cache operation
            (7, 0, 0, 4) => CpWrite::Wait,
            (7, 0, _, _) => {
                // every cache operation: a legal no-op; the dirty-index bounds read "clean" after it
                self.r.i_max = I_MAX_CLEAN;
                self.r.i_min = I_MIN_CLEAN;
                match (crm, opc2) {
                    (5, 0) | (7, 0) => CpWrite::Code { va: 0, len: 0 },
                    (5, 1) => CpWrite::Code {
                        va: value & !(LINE - 1),
                        len: LINE,
                    },
                    _ => CpWrite::Done,
                }
            }
            (8, 0, _, 0) => {
                mmu.flush();
                CpWrite::Regime
            }
            (8, 0, _, 1) => {
                mmu.invalidate(value);
                CpWrite::Regime
            }
            (9, _, _, _) | (10, _, 0 | 1 | 4 | 8, _) => CpWrite::Done,
            (13, 0, 0, 0) => {
                mmu.set_fcse(value);
                CpWrite::Regime
            }
            (13, 0, 0, 1) => {
                self.r.context = value;
                CpWrite::Done
            }
            (15, 0, 0, 0) => CpWrite::Done,
            (15, 0, 1, 0) => {
                self.r.ticonfig = value & TICONFIG_BITS;
                CpWrite::Done
            }
            (15, 0, 2, 0) => {
                self.r.i_max = value;
                CpWrite::Done
            }
            (15, 0, 3, 0) => {
                self.r.i_min = value;
                CpWrite::Done
            }
            (15, 0, 4, 0) => {
                self.r.thread = value & 0xFFFF;
                CpWrite::Done
            }
            // TI's wait kept for older code (SPRU671's table 13), and QEMU's on the status register
            (15, 0, 8, 2 | 0) => CpWrite::Wait,
            _ => return None,
        })
    }

    fn vectors(&self) -> u32 {
        if self.r.control & C1_V != 0 { 0xFFFF_0000 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mmu::Mmu;
    use crate::mmu::section::{C1_A, C1_M, C1_R};

    fn rd(c: &mut Ti925tCp15, m: &SectionMmu, crn: u8, crm: u8, opc2: u8) -> Option<u32> {
        c.read(m, CpReg::p15(0, crn, crm, opc2), true)
    }

    fn wr(c: &mut Ti925tCp15, m: &mut SectionMmu, crn: u8, crm: u8, opc2: u8, v: u32) -> Option<CpWrite> {
        c.write(m, CpReg::p15(0, crn, crm, opc2), v, true)
    }

    #[test]
    fn the_identity_and_the_cache_type() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        assert_eq!(rd(&mut c, &m, 0, 0, 0), Some(MIDR));
        assert_eq!(rd(&mut c, &m, 0, 0, 1), Some(CTR));
        assert_eq!(rd(&mut c, &m, 0, 0, 3), Some(MIDR), "another c0, c0 reads the main id");
        assert_eq!(
            wr(&mut c, &mut m, 0, 0, 0, 0),
            Some(CpWrite::Done),
            "a write is ignored"
        );
        assert_eq!(rd(&mut c, &m, 0, 0, 0), Some(MIDR));
        // the configuration's OS-type bit makes it a TI915T
        assert_eq!(wr(&mut c, &mut m, 15, 1, 0, 0xFF), Some(CpWrite::Done));
        assert_eq!(rd(&mut c, &m, 15, 1, 0), Some(0xE7));
        assert_eq!(rd(&mut c, &m, 0, 0, 0), Some(MIDR_TI915T));
    }

    #[test]
    fn the_control_register_reaches_the_mmu() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        assert_eq!(rd(&mut c, &m, 1, 0, 0), Some(C1_RESET));
        // the 6230's: MMU, alignment faults, D-cache, write buffer, ROM protection, I-cache
        let v = C1_M | C1_A | (1 << 2) | (1 << 3) | C1_R | (1 << 12);
        assert_eq!(wr(&mut c, &mut m, 1, 0, 0, v), Some(CpWrite::Regime));
        assert_eq!(rd(&mut c, &m, 1, 0, 0), Some(v | 0x70));
        assert_eq!(m.control(), C1_M | C1_A | C1_R);
        assert_eq!(c.vectors(), 0);
        wr(&mut c, &mut m, 1, 0, 0, C1_V);
        assert_eq!(c.vectors(), 0xFFFF_0000);
        assert!(!m.enabled());
    }

    #[test]
    fn the_table_base_the_domains_and_the_fault_registers() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        let g = m.generation();
        assert_eq!(wr(&mut c, &mut m, 2, 0, 0, 0x0A00_0000), Some(CpWrite::Regime));
        assert_eq!(wr(&mut c, &mut m, 3, 0, 0, 0x5555_5555), Some(CpWrite::Regime));
        assert_ne!(m.generation(), g);
        assert_eq!(
            (rd(&mut c, &m, 2, 0, 0), rd(&mut c, &m, 3, 0, 0)),
            (Some(0x0A00_0000), Some(0x5555_5555))
        );
        wr(&mut c, &mut m, 5, 0, 0, 0xD5);
        wr(&mut c, &mut m, 6, 0, 0, 0x1234_5678);
        assert_eq!(
            (rd(&mut c, &m, 5, 0, 0), rd(&mut c, &m, 6, 0, 0)),
            (Some(0xD5), Some(0x1234_5678))
        );
        assert_eq!(
            rd(&mut c, &m, 5, 0, 1),
            Some(0xD5),
            "one status register, whatever crm and opc2"
        );
        assert_eq!(rd(&mut c, &m, 6, 0, 1), Some(0));
    }

    #[test]
    fn the_cache_operations_are_no_ops_and_ti_s_clean_loop_ends_at_once() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        // the bounds as some code left them, then the clean: they read "clean"
        wr(&mut c, &mut m, 15, 2, 0, 0x7F0);
        wr(&mut c, &mut m, 15, 3, 0, 0x010);
        assert_eq!(
            wr(&mut c, &mut m, 7, 10, 0, 0),
            Some(CpWrite::Done),
            "clean the D-cache"
        );
        assert_eq!(
            (rd(&mut c, &m, 15, 2, 0), rd(&mut c, &m, 15, 3, 0)),
            (Some(0), Some(0xFF0))
        );
        assert_eq!(
            wr(&mut c, &mut m, 7, 10, 4, 0),
            Some(CpWrite::Done),
            "drain the write buffer"
        );
        assert_eq!(
            wr(&mut c, &mut m, 7, 7, 0, 0),
            Some(CpWrite::Code { va: 0, len: 0 }),
            "both caches"
        );
        assert_eq!(
            wr(&mut c, &mut m, 7, 5, 0, 0),
            Some(CpWrite::Code { va: 0, len: 0 }),
            "the I-cache"
        );
        assert_eq!(
            wr(&mut c, &mut m, 7, 5, 1, 0x0123_4567),
            Some(CpWrite::Code {
                va: 0x0123_4560,
                len: 16
            }),
            "an I-cache line"
        );
        assert_eq!(
            wr(&mut c, &mut m, 7, 14, 1, 0x40),
            Some(CpWrite::Done),
            "clean and invalidate a D line"
        );
        assert_eq!(rd(&mut c, &m, 7, 10, 0), None, "c7 reads are undefined");
    }

    #[test]
    fn the_single_entry_tlb_invalidations_move_the_regime() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        for (crm, opc2) in [(5, 1), (6, 1), (7, 0)] {
            let g = m.generation();
            assert_eq!(wr(&mut c, &mut m, 8, crm, opc2, 0x0A00_0000), Some(CpWrite::Regime));
            assert_ne!(m.generation(), g);
        }
        assert_eq!(rd(&mut c, &m, 8, 7, 0), None);
    }

    #[test]
    fn the_crash_record_s_reads() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        for crm in [0, 1] {
            assert_eq!(rd(&mut c, &m, 10, crm, 0), Some(0), "the TLB lockdown");
        }
        assert_eq!(rd(&mut c, &m, 9, 0, 0), Some(0));
        wr(&mut c, &mut m, 15, 4, 0, 0x1_2345);
        assert_eq!(rd(&mut c, &m, 15, 4, 0), Some(0x2345));
        assert_eq!(rd(&mut c, &m, 15, 8, 0), Some(0));
        assert_eq!(rd(&mut c, &m, 15, 0, 0), Some(0));
    }

    #[test]
    fn fcse_and_the_context_id() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        assert_eq!(wr(&mut c, &mut m, 13, 0, 0, 0x0600_0001), Some(CpWrite::Regime));
        assert_eq!(rd(&mut c, &m, 13, 0, 0), Some(0x0600_0000));
        wr(&mut c, &mut m, 13, 0, 1, 7);
        assert_eq!(rd(&mut c, &m, 13, 0, 1), Some(7));
    }

    /// TI's wait (`c7, c0, 4`), the one TI keeps for older code (`c15, c8, 2`) and QEMU's on the status register
    /// (`c15, c8, 0`) all wait; TI's is no cache operation (the dirty-index bounds stay as they were); the status reads
    /// zero, and its other forms stay undefined.
    #[test]
    fn the_three_waits_for_an_interrupt() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        wr(&mut c, &mut m, 15, 2, 0, 0x40);
        for (crn, crm, opc2) in [(7, 0, 4), (15, 8, 2), (15, 8, 0)] {
            assert_eq!(
                wr(&mut c, &mut m, crn, crm, opc2, 0),
                Some(CpWrite::Wait),
                "c{crn}, c{crm}, {opc2}"
            );
        }
        assert_eq!(rd(&mut c, &m, 15, 2, 0), Some(0x40), "no cache operation");
        assert_eq!(rd(&mut c, &m, 15, 8, 0), Some(0));
        assert_eq!(rd(&mut c, &m, 15, 8, 2), None);
        assert_eq!(wr(&mut c, &mut m, 15, 8, 1, 0), None);
        // the cache operations beside TI's wait stay operations
        assert_eq!(wr(&mut c, &mut m, 7, 0, 0, 0), Some(CpWrite::Done));
        assert_eq!(rd(&mut c, &m, 15, 2, 0), Some(I_MAX_CLEAN));
    }

    #[test]
    fn user_mode_and_unknown_registers_are_undefined() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        assert_eq!(c.read(&m, CpReg::p15(0, 0, 0, 0), false), None);
        assert_eq!(c.write(&mut m, CpReg::p15(0, 1, 0, 0), 1, false), None);
        let other = CpReg {
            cp: 14,
            ..CpReg::p15(0, 0, 0, 0)
        };
        assert_eq!(c.read(&m, other, true), None);
        for (crn, crm, opc2) in [(4, 0, 0), (11, 0, 0), (12, 0, 0), (14, 0, 0), (1, 0, 1), (15, 5, 0)] {
            assert_eq!(rd(&mut c, &m, crn, crm, opc2), None, "c{crn}, c{crm}, {opc2}");
            assert_eq!(wr(&mut c, &mut m, crn, crm, opc2, 0), None, "c{crn}, c{crm}, {opc2}");
        }
    }

    #[test]
    fn a_reset_puts_every_register_back() {
        let (mut c, mut m) = (Ti925tCp15::default(), SectionMmu::new());
        wr(&mut c, &mut m, 1, 0, 0, C1_V);
        wr(&mut c, &mut m, 15, 4, 0, 9);
        Coprocessor::<SectionMmu>::reset(&mut c);
        assert_eq!(c, Ti925tCp15::default());
        assert_eq!(c.regs().control, C1_RESET);
    }
}
