// SPDX-License-Identifier: MPL-2.0

//! The mutation tests' domain mutants: a test-only fault table.
//!
//! cargo-mutants never changes an integer literal or a `const` table, so it never seeds the likeliest ISS bugs (a wrong
//! mask, an off-by-one bit index or saturation bound, a missing sign extension). Each row plants such a defect at one
//! site of the semantics, and the suites must fail with it on. The switch exists only in the crate's tests and under
//! the `faults` feature (the external fault driver); elsewhere [`crate::Lead3`] has no fault field,
//! [`crate::Core::fault`] answers `false`, and every site compiles to its correct arm.
//!
//! A new defect needs a variant, a `FAULTS` row naming its site and killing test, and a `fault(Fault::…)` test at the
//! site. `FAULTS`, `FaultRow`, `N_FAULTS` and `Faults` exist only in the switch's builds.

/// A planted defect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Fault {
    /// A mask: a page register keeps 6 bits instead of 7 (`MOV k7, MDP05` and the page registers' MMR writes).
    PageMask = 0,
    /// A bit index: the Lead3's INTM one bit up, at revision 2's position (`ST1_55` bit 11 for 10).
    IntmBit = 1,
    /// A sign extension: a relative branch's offset zero-extended (a backward branch goes forward).
    BranchSign = 2,
    /// A saturation: an accumulator's positive saturation bound one less (`00 7FFF FFFEh` for `00 7FFF FFFFh`).
    SatBound = 3,
    /// A sign extension: a word that SXMD = 1 extends is zero-extended instead.
    SignExtend = 4,
    /// An overflow flag: an accumulator's overflow sets its neighbour's ACOV (ACOV1 for AC0).
    AcovIndex = 5,
    /// A carry position: the 32-bit mode's carry taken one bit up (out of bit 32).
    CarryBit = 6,
    /// A shift count: a temporary register's count outside −32…+31 wraps to its six low bits instead of saturating.
    ShiftCount = 7,
    /// A rounding constant: rounding adds `7FFFh` for `8000h`.
    RoundConst = 8,
    /// A repeat count: a single repeat ends one iteration early (at RPTC = 1 for 0).
    RepeatCount = 9,
    /// A repeat count: a block repeat goes back only while BRCx > 1 (one iteration fewer).
    BlockCount = 10,
    /// A stack order: an interrupt's context save swaps ST1_55 and ST2_55 on the data stack.
    ContextOrder = 11,
    /// A flag: taking a maskable interrupt leaves its IFR bit set.
    IfrNotCleared = 12,
    /// A pointer: vectors 16–23 fetched through IVPD, not IVPH.
    VectorPointer = 13,
    /// A context: a call or an interrupt does not clear the loop context for its handler.
    CallKeepsLoop = 14,
    // ---- the address engine and the A unit ----
    /// A circular wrap off by one: the index wraps only after it passes BK, so it reaches BK itself.
    CircWrap = 15,
    /// A bit-reversal width: the reverse carry of `*(ARn ± T0B)` over bits 14–0, its carry out of bit 0 landing in
    /// bit 15 instead of leaving the register.
    BitRevWidth = 16,
    /// A page register chosen wrong: on the Lead3, AR5 paged by MDP67 (the MDP05/MDP67 boundary one register low).
    PageChoice = 17,
    /// A sign-extended offset: the unsigned `P8` of `AADD`/`ASUB`/`AMOV P8, TAx` sign-extended.
    OffsetSign = 18,
    /// A missing addition: circular addressing without the buffer start (BSAxx) added.
    CircBsa = 19,
    /// An order: a dual operand's address formed after the other operand's pointer update (the address stage's
    /// read-before-write inside one instruction lost).
    DualOrder = 20,
    /// A mode: with C54CM = 1, AR4–AR7 keep BK47 as their buffer size (BK03 serves every AR, SPRU371F §6.11.3).
    C54cmBk = 21,
    /// A step: a long operand's pointer stepping by 1, not 2.
    LongStep = 22,
    // ---- the P unit's conditional execution ----
    /// A placement: a `0x9F` `XCC`/`XCCPART` decides for the instruction paired before it (as a `0x9E` does), not for
    /// the bundle after the pair.
    Xcc9fPartner = 23,
    /// A time: a `0x9F` `XCC`/`XCCPART`'s condition read after its pair ran (its partner's writes seen), not on the
    /// registers the pair starts from.
    Xcc9fLate = 24,
}

/// How many faults.
#[cfg(any(test, feature = "faults"))]
pub const N_FAULTS: usize = 25;

/// One fault's row: the defect, the site, the test that kills it.
#[cfg(any(test, feature = "faults"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultRow {
    /// The fault.
    pub fault: Fault,
    /// The site.
    pub site: &'static str,
    /// The test that must fail with it on.
    pub killed_by: &'static str,
}

/// The table, one row per [`Fault`] in its order.
#[cfg(any(test, feature = "faults"))]
pub const FAULTS: [FaultRow; N_FAULTS] = [
    FaultRow {
        fault: Fault::PageMask,
        site: "exec: the page registers' writes (MOV k7, the MMR writes of DPH, MDP05, MDP67)",
        killed_by: "fault::tests::page_mask_is_killed",
    },
    FaultRow {
        fault: Fault::IntmBit,
        site: "exec: Exec::place, the Lead3 layout's INTM",
        killed_by: "fault::tests::intm_bit_is_killed",
    },
    FaultRow {
        fault: Fault::BranchSign,
        site: "unit::p: the relative label of B, BCC, CALL",
        killed_by: "fault::tests::branch_sign_is_killed",
    },
    FaultRow {
        fault: Fault::SatBound,
        site: "unit::d::dp: sat_bound, the 32-bit positive saturation bound of every D-unit result (acc_move's too)",
        killed_by: "fault::tests::sat_bound_is_killed",
    },
    FaultRow {
        fault: Fault::SignExtend,
        site: "unit::d::dp: sx16 and sx32, SXMD's sign extension (extend16, extend32 and every D-unit word input)",
        killed_by: "fault::tests::sign_extend_is_killed",
    },
    FaultRow {
        fault: Fault::AcovIndex,
        site: "unit::d::dp: flag_overflow, the ACOVx an overflow sets",
        killed_by: "fault::tests::acov_index_is_killed",
    },
    FaultRow {
        fault: Fault::CarryBit,
        site: "unit::d::dp: carry_add, the 32-bit mode's carry position",
        killed_by: "fault::tests::carry_bit_is_killed",
    },
    FaultRow {
        fault: Fault::ShiftCount,
        site: "unit::d::dp: tx_count, a temporary register's shift count outside -32..+31",
        killed_by: "fault::tests::shift_count_is_killed",
    },
    FaultRow {
        fault: Fault::RoundConst,
        site: "unit::d::dp: round_add, the rounding constant 8000h",
        killed_by: "fault::tests::round_const_is_killed",
    },
    FaultRow {
        fault: Fault::RepeatCount,
        site: "unit::p::rpt: iteration and next_iteration, the single repeat's last iteration",
        killed_by: "fault::tests::repeat_count_is_killed",
    },
    FaultRow {
        fault: Fault::BlockCount,
        site: "unit::p::rpt: decrement, a block repeat's end at its last instruction",
        killed_by: "fault::tests::block_count_is_killed",
    },
    FaultRow {
        fault: Fault::ContextOrder,
        site: "unit::p::intr: enter, the order of the context save's first two stack words",
        killed_by: "fault::tests::context_order_is_killed",
    },
    FaultRow {
        fault: Fault::IfrNotCleared,
        site: "unit::p::intr: accept, the acknowledged request's IFR bit",
        killed_by: "fault::tests::ifr_not_cleared_is_killed",
    },
    FaultRow {
        fault: Fault::VectorPointer,
        site: "unit::p::intr: handler, IVPH for vectors 16-23",
        killed_by: "fault::tests::vector_pointer_is_killed",
    },
    FaultRow {
        fault: Fault::CallKeepsLoop,
        site: "unit::p::flow: save_return, the loop context cleared for the callee",
        killed_by: "fault::tests::call_keeps_loop_is_killed",
    },
    FaultRow {
        fault: Fault::CircWrap,
        site: "unit::ea: circ_step_at, the wrap comparison",
        killed_by: "fault::tests::circ_wrap_is_killed",
    },
    FaultRow {
        fault: Fault::BitRevWidth,
        site: "unit::ea: rev_move, the reverse-carry width",
        killed_by: "fault::tests::bit_rev_width_is_killed",
    },
    FaultRow {
        fault: Fault::PageChoice,
        site: "unit::ea: page, the Lead3's MDP05/MDP67 boundary",
        killed_by: "fault::tests::page_choice_is_killed",
    },
    FaultRow {
        fault: Fault::OffsetSign,
        site: "unit::a::alu: the P8 of AADD/ASUB/AMOV",
        killed_by: "fault::tests::offset_sign_is_killed",
    },
    FaultRow {
        fault: Fault::CircBsa,
        site: "unit::ea: stage, the buffer start's addition",
        killed_by: "fault::tests::circ_bsa_is_killed",
    },
    FaultRow {
        fault: Fault::DualOrder,
        site: "unit::ea: dual_stages, both addresses from the state before either update",
        killed_by: "fault::tests::dual_order_is_killed",
    },
    FaultRow {
        fault: Fault::C54cmBk,
        site: "unit::ea: stage, BK03 for every AR under C54CM (buffer)",
        killed_by: "fault::tests::c54cm_bk_is_killed",
    },
    FaultRow {
        fault: Fault::LongStep,
        site: "unit::ea: stage, a long operand's step",
        killed_by: "fault::tests::long_step_is_killed",
    },
    FaultRow {
        fault: Fault::Xcc9fPartner,
        site: "unit::p::xcc: gate, what a 0x9F XCC/XCCPART decides for",
        killed_by: "fault::tests::xcc_9f_partner_is_killed",
    },
    FaultRow {
        fault: Fault::Xcc9fLate,
        site: "unit::p::xcc: gate and unit::p: after, when a 0x9F XCC/XCCPART reads its condition",
        killed_by: "fault::tests::xcc_9f_late_is_killed",
    },
];

/// A set of faults.
#[cfg(any(test, feature = "faults"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Faults(pub u32);

#[cfg(any(test, feature = "faults"))]
impl Faults {
    /// The empty set.
    pub const NONE: Faults = Faults(0);

    /// The set with `f` added.
    #[must_use]
    pub const fn with(self, f: Fault) -> Faults {
        Faults(self.0 | 1 << f as u32)
    }

    /// Whether `f` is in the set.
    #[must_use]
    pub const fn has(self, f: Fault) -> bool {
        self.0 & (1 << f as u32) != 0
    }
}

#[cfg(test)]
mod tests {
    //! Each fault flips a check that passes without it: the table's negative control.

    use alloc::vec::Vec;

    use ngfxe_isa_c55x::encode::encode_bits;
    use ngfxe_isa_c55x::operand::ar_indirect as ar;

    use super::{FAULTS, Fault, Faults};
    use crate::config::Config;
    use crate::exec::Exec;
    use crate::harness::BareBus;
    use crate::status::{Mode, Place, place};
    use crate::{Lead3, Step};
    use ngfxe_emu_core::Processor;

    fn asm(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)]) {
        let e = encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        out.extend_from_slice(e.bytes());
    }

    /// A core at program byte 0x1000 of a 64K-word RAM holding `code`.
    fn core(code: &[u8], faults: Faults) -> (Lead3<BareBus>, BareBus) {
        let mut bus = BareBus::new();
        bus.map_ram("ram", 0, 0x2_0000);
        bus.load(0x1000, code);
        let mut c = Lead3::new(Config::lead3());
        c.set_faults(faults);
        c.force_pc(0x1000);
        (c, bus)
    }

    fn run(c: &mut Lead3<BareBus>, bus: &mut BareBus, n: usize) {
        for _ in 0..n {
            assert!(matches!(c.step(bus), Step::Ran), "{:?}", c.take_stop());
        }
    }

    #[test]
    fn the_table_lists_each_fault_once() {
        for (i, r) in FAULTS.iter().enumerate() {
            assert_eq!(r.fault as usize, i);
            assert!(!r.site.is_empty() && r.killed_by.starts_with("fault::tests::"));
        }
    }

    #[test]
    fn page_mask_is_killed() {
        let mut code = Vec::new();
        asm(&mut code, "0001011E xxxxxkkk kkkk0001", &[(b'k', 0x40)]); // MOV #40h, MDP05
        for (faults, want) in [(Faults::NONE, 0x40), (Faults::NONE.with(Fault::PageMask), 0x00)] {
            let (mut c, mut bus) = core(&code, faults);
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().mdp05, want, "{faults:?}");
        }
    }

    #[test]
    fn intm_bit_is_killed() {
        let mut code = Vec::new();
        asm(&mut code, "0100011E kkkk0010", &[(b'k', 10)]); // BCLR #10, ST1_55: the Lead3's INTM
        for (faults, want) in [(Faults::NONE, false), (Faults::NONE.with(Fault::IntmBit), true)] {
            let (mut c, mut bus) = core(&code, faults);
            run(&mut c, &mut bus, 1);
            assert_eq!(c.intm(), want, "{faults:?}");
        }
    }

    #[test]
    fn branch_sign_is_killed() {
        let mut code = Vec::new();
        asm(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x7E)]); // B -2: to itself
        for (faults, want) in [(Faults::NONE, 0x1000), (Faults::NONE.with(Fault::BranchSign), 0x1080)] {
            let (mut c, mut bus) = core(&code, faults);
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().pc, want, "{faults:?}");
        }
    }

    #[test]
    fn sat_bound_is_killed() {
        // MOV AC1, AC0 with AC1 = 01 0000 0000h overflows under M40 = 0 and saturates under SATD = 1 (SPRU374G
        // p. 5-273). SATD has no known place on the Lead3 (revision 2's bit 9 is ARMS there, L3-ST1-LAYOUT); the site,
        // acc_move, is the same in both layouts, so the test runs revision 2's layout
        use crate::config::StatusLayout;
        use crate::status::{Mode, set};
        let mut code = Vec::new();
        asm(&mut code, "0010001E SSSSDDDD", &[(b'S', 1), (b'D', 0)]); // MOV AC1, AC0
        for (faults, want) in [
            (Faults::NONE, 0x00_7FFF_FFFF),
            (Faults::NONE.with(Fault::SatBound), 0x00_7FFF_FFFE),
        ] {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, &code);
            let mut c = Lead3::new(Config {
                status: StatusLayout::Rev2,
                ..Config::lead3()
            });
            c.set_faults(faults);
            c.force_pc(0x1000);
            c.regs_mut().ac[1] = 0x01_0000_0000;
            assert!(set(StatusLayout::Rev2, c.regs_mut(), Mode::Satd, true));
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().ac[0], want, "{faults:?}");
        }
    }

    // ---- the D unit's: each runs on the revision-2 machine, its modes set through the frame's accessor ----

    /// A revision-2 core running `code` with `faults`, in the native mode (C54CM = 0), SXMD = 1, M40 = 0.
    fn d_core(code: &[u8], faults: Faults) -> (Lead3<BareBus>, BareBus) {
        let mut bus = BareBus::new();
        bus.map_ram("ram", 0, 0x2_0000);
        bus.load(0x1000, code);
        let mut c = Lead3::new(Config::rev2());
        c.set_faults(faults);
        c.force_pc(0x1000);
        for (m, v) in [(Mode::C54cm, false), (Mode::Sxmd, true), (Mode::M40, false)] {
            Exec::new(&mut c.core, &mut bus, 0x1000, 0x1000).set_mode(m, v);
        }
        (c, bus)
    }

    #[test]
    fn sign_extend_is_killed() {
        // ADD T0, AC0 with T0 = 8000h and SXMD = 1: -8000h (SPRU374G p. 5-14)
        let mut code = Vec::new();
        asm(&mut code, "0010010E SSSSDDDD", &[(b'S', 4), (b'D', 0)]);
        for (faults, want) in [
            (Faults::NONE, 0xFF_FFFF_8000),
            (Faults::NONE.with(Fault::SignExtend), 0x00_0000_8000),
        ] {
            let (mut c, mut bus) = d_core(&code, faults);
            c.regs_mut().t[0] = 0x8000;
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().ac[0], want, "{faults:?}");
        }
    }

    #[test]
    fn acov_index_is_killed() {
        // ADD AC1, AC0 overflowing bit 31 sets ACOV0 (SPRU374G p. 5-14)
        let mut code = Vec::new();
        asm(&mut code, "0010010E SSSSDDDD", &[(b'S', 1), (b'D', 0)]);
        for (faults, want) in [
            (Faults::NONE, (true, false)),
            (Faults::NONE.with(Fault::AcovIndex), (false, true)),
        ] {
            let (mut c, mut bus) = d_core(&code, faults);
            c.regs_mut().ac[0] = 0x00_7FFF_FFFF;
            c.regs_mut().ac[1] = 1;
            run(&mut c, &mut bus, 1);
            assert_eq!((c.mode(Mode::Acov0), c.mode(Mode::Acov1)), want, "{faults:?}");
        }
    }

    #[test]
    fn carry_bit_is_killed() {
        // ADD AC1, AC0: -1 + 1 carries out of bit 31 (SPRU371F §2.10.1.2)
        let mut code = Vec::new();
        asm(&mut code, "0010010E SSSSDDDD", &[(b'S', 1), (b'D', 0)]);
        for (faults, want) in [(Faults::NONE, true), (Faults::NONE.with(Fault::CarryBit), false)] {
            let (mut c, mut bus) = d_core(&code, faults);
            c.regs_mut().ac[0] = 0xFF_FFFF_FFFF;
            c.regs_mut().ac[1] = 1;
            run(&mut c, &mut bus, 1);
            assert_eq!(c.mode(Mode::Carry), want, "{faults:?}");
        }
    }

    #[test]
    fn shift_count_is_killed() {
        // SFTS AC0, T1, AC1 with T1 = 40: the count saturates to 31 (SPRU374G p. 5-424); six low bits would be -24
        let mut code = Vec::new();
        asm(&mut code, "0101110E ddsstt01", &[(b'd', 1), (b's', 0), (b't', 1)]);
        for (faults, want) in [
            (Faults::NONE, 0x00_8000_0000),
            (Faults::NONE.with(Fault::ShiftCount), 0),
        ] {
            let (mut c, mut bus) = d_core(&code, faults);
            c.regs_mut().ac[0] = 1;
            c.regs_mut().t[1] = 40;
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().ac[1], want, "{faults:?}");
        }
    }

    #[test]
    fn round_const_is_killed() {
        // ROUND AC1, AC0 with RDM = 0 adds 8000h (SPRU374G p. 5-387)
        let mut code = Vec::new();
        asm(&mut code, "0101010E ddss101r", &[(b's', 1), (b'd', 0), (b'r', 1)]);
        for (faults, want) in [
            (Faults::NONE, 0x00_1235_0000),
            (Faults::NONE.with(Fault::RoundConst), 0x00_1234_0000),
        ] {
            let (mut c, mut bus) = d_core(&code, faults);
            c.regs_mut().ac[1] = 0x00_1234_8000;
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().ac[0], want, "{faults:?}");
        }
    }

    // ---- the P unit's rows (modes set through the frame's accessor, Lead3::set_mode) --------------------------------

    /// Interrupts takeable: stack pointers written, vectors at IVPD = 0100h (IVPH = 0180h) pointing at `RETI`s at
    /// 11000h + 40h n (IVPH's at +20h), INTM clear, all enabled.
    fn armed(c: &mut Lead3<BareBus>, bus: &mut BareBus) {
        for n in 0..32u32 {
            for (page, off) in [(0x0100u32, 0u32), (0x0180, 0x20)] {
                let t = 0x1_1000 + n * 0x40 + off;
                bus.load(page << 8 | n << 3, &[0x6A, (t >> 16) as u8, (t >> 8) as u8, t as u8]);
                bus.load(t, &[0x20, 0x48, 0x05]); // NOP; RETI
            }
        }
        let r = c.regs_mut();
        r.sp = 0x3000;
        r.ssp = 0x3800;
        r.sp_init = true;
        r.ssp_init = true;
        r.ivpd = 0x0100;
        r.ivph = 0x0180;
        r.ier = [0xFFFC, 0x07FF];
        assert!(c.set_mode(Mode::Intm, false));
    }

    #[test]
    fn repeat_count_is_killed() {
        // RPT #3; AADD #-1, SP: four runs (SPRU374G p. 5-390)
        let mut code = Vec::new();
        asm(&mut code, "0100110E kkkkkkkk", &[(b'k', 3)]);
        asm(&mut code, "0100111E KKKKKKKK", &[(b'K', 0xFF)]);
        for (faults, want) in [
            (Faults::NONE, 0x3000 - 4),
            (Faults::NONE.with(Fault::RepeatCount), 0x3000 - 3),
        ] {
            let (mut c, mut bus) = core(&code, faults);
            c.regs_mut().sp = 0x3000;
            while c.regs().pc != 0x1004 {
                run(&mut c, &mut bus, 1);
            }
            assert_eq!(c.regs().sp, want, "{faults:?}");
        }
    }

    #[test]
    fn block_count_is_killed() {
        // MOV #2, BRC0; RPTB end; AADD #-1, SP; end: AADD #-1, SP -- three iterations (SPRU374G p. 5-405)
        let mut code = Vec::new();
        asm(&mut code, "0001011E kkkkkkkk kkkk1001", &[(b'k', 2)]);
        asm(&mut code, "0000111E llllllll llllllll", &[(b'l', 2)]);
        asm(&mut code, "0100111E KKKKKKKK", &[(b'K', 0xFF)]);
        asm(&mut code, "0100111E KKKKKKKK", &[(b'K', 0xFF)]);
        // the C54x-compatible level 0 in revision 2's layout, where C54CM has a place (the Lead3's may give it none)
        for (layout, c54) in [(crate::StatusLayout::Lead3, false), (crate::StatusLayout::Rev2, true)] {
            for (faults, want) in [
                (Faults::NONE, 0x3000 - 6),
                (Faults::NONE.with(Fault::BlockCount), 0x3000 - 4),
            ] {
                let mut bus = BareBus::new();
                bus.map_ram("ram", 0, 0x2_0000);
                bus.load(0x1000, &code);
                let mut c = Lead3::new(Config {
                    status: layout,
                    ..Config::lead3()
                });
                c.set_faults(faults);
                c.force_pc(0x1000);
                c.set_mode(Mode::C54cm, c54);
                assert_eq!(c.mode(Mode::C54cm), c54);
                c.regs_mut().sp = 0x3000;
                while c.regs().pc != 0x100A {
                    run(&mut c, &mut bus, 1);
                }
                assert_eq!(c.regs().sp, want, "C54CM {c54}, {faults:?}");
            }
        }
    }

    #[test]
    fn context_order_is_killed() {
        // an interrupt's first save: ST2_55 at SP - 1, ST1_55 at SP - 2 (SPRU371F §4.4.4)
        let mut code = Vec::new();
        asm(&mut code, "0010000E", &[]);
        for (faults, swapped) in [(Faults::NONE, false), (Faults::NONE.with(Fault::ContextOrder), true)] {
            let (mut c, mut bus) = core(&code, faults);
            armed(&mut c, &mut bus);
            c.regs_mut().st[2] = 0x7000 | 0x0011;
            let (st1, st2) = (c.regs().st[1], c.regs().st[2]);
            c.set_irq_inputs(crate::int_line(5).unwrap());
            run(&mut c, &mut bus, 1);
            let got = (bus.word(0x2FFF).unwrap(), bus.word(0x2FFE).unwrap());
            assert_eq!(got, if swapped { (st1, st2) } else { (st2, st1) }, "{faults:?}");
        }
    }

    #[test]
    fn ifr_not_cleared_is_killed() {
        // the acknowledged request's flag is cleared (SPRU371F Table 5-3)
        let mut code = Vec::new();
        asm(&mut code, "0010000E", &[]);
        for (faults, left) in [(Faults::NONE, 0), (Faults::NONE.with(Fault::IfrNotCleared), 1 << 5)] {
            let (mut c, mut bus) = core(&code, faults);
            armed(&mut c, &mut bus);
            c.set_irq_inputs(crate::int_line(5).unwrap());
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().ifr[0] & 1 << 5, left, "{faults:?}");
        }
    }

    #[test]
    fn vector_pointer_is_killed() {
        // vectors 16-23 through IVPH (SPRU371F Table 2-12)
        let mut code = Vec::new();
        asm(&mut code, "0010000E", &[]);
        for (faults, off) in [(Faults::NONE, 0x20), (Faults::NONE.with(Fault::VectorPointer), 0)] {
            let (mut c, mut bus) = core(&code, faults);
            armed(&mut c, &mut bus);
            c.set_irq_inputs(crate::int_line(20).unwrap());
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().pc, 0x1_1000 + 20 * 0x40 + off + 1, "{faults:?}");
        }
    }

    #[test]
    fn call_keeps_loop_is_killed() {
        // a call clears the loop context for the callee (SPRU371F §4.3; SPRU374G p. 5-127)
        let mut code = Vec::new();
        asm(&mut code, "0000100E LLLLLLLL LLLLLLLL", &[(b'L', 0)]);
        for (faults, ctx) in [(Faults::NONE, 0), (Faults::NONE.with(Fault::CallKeepsLoop), 0x02)] {
            let (mut c, mut bus) = core(&code, faults);
            c.set_mode(Mode::C54cm, false);
            let r = c.regs_mut();
            r.sp = 0x3000;
            r.ssp = 0x3800;
            r.loop_ctx = 0x02;
            r.rsa[0] = 0x1000;
            r.rea[0] = 0x1100;
            run(&mut c, &mut bus, 1);
            assert_eq!(c.regs().loop_ctx, ctx, "{faults:?}");
        }
    }

    #[test]
    fn intm_bit_is_killed_by_a_critical_section() {
        // BSET #10, ST1_55; four NOPs; NOP; BCLR #10, ST1_55: an interrupt raised after the pre-2.2 window (five
        // boundaries after the set: the pad's four NOPs and the fifth) waits for the clear, unless INTM is read at
        // revision 2's bit 11
        let mut code = Vec::new();
        asm(&mut code, "0100011E kkkk0011", &[(b'k', 10)]);
        for _ in 0..5 {
            asm(&mut code, "0010000E", &[]);
        }
        asm(&mut code, "0100011E kkkk0010", &[(b'k', 10)]);
        for (faults, held) in [(Faults::NONE, true), (Faults::NONE.with(Fault::IntmBit), false)] {
            let (mut c, mut bus) = core(&code, faults);
            armed(&mut c, &mut bus);
            c.regs_mut().st[1] &= !(3 << 10); // INTM clear wherever it is looked for: bit 10 or the fault's 11
            run(&mut c, &mut bus, 6);
            c.set_irq_inputs(crate::int_line(5).unwrap());
            run(&mut c, &mut bus, 1);
            let inside_handler = c.regs().pc >= 0x1_1000;
            assert_eq!(!inside_handler, held, "{faults:?}");
        }
    }

    // ---- the address engine's and the A unit's ----

    /// `MOV Smem, dst`.
    const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";

    /// Sets mode `m` where the core's layout places it; a mode the layout does not place fails the test.
    fn set(c: &mut Lead3<BareBus>, m: Mode, v: bool) {
        let layout = c.config().status;
        assert!(c.set_mode(m, v), "{m:?} has no place in the {layout:?} layout");
    }

    /// What `probe` reads after `code` runs on a `cfg` core without and with `f`, after `setup` (C54CM clear where
    /// placed).
    fn both_in(
        cfg: Config,
        code: &[u8],
        f: Fault,
        setup: impl Fn(&mut Lead3<BareBus>, &mut BareBus),
        probe: impl Fn(&mut Lead3<BareBus>, &mut BareBus) -> u32,
    ) -> [u32; 2] {
        [Faults::NONE, Faults::NONE.with(f)].map(|faults| {
            let mut bus = BareBus::new();
            bus.map_ram("ram", 0, 0x2_0000);
            bus.load(0x1000, code);
            let mut c = Lead3::new(cfg);
            c.set_faults(faults);
            c.force_pc(0x1000);
            if matches!(place(cfg.status, Mode::C54cm), Place::At { .. }) {
                set(&mut c, Mode::C54cm, false);
            }
            setup(&mut c, &mut bus);
            run(&mut c, &mut bus, 1);
            probe(&mut c, &mut bus)
        })
    }

    /// [`both_in`] on the Lead3.
    fn both(
        code: &[u8],
        f: Fault,
        setup: impl Fn(&mut Lead3<BareBus>, &mut BareBus),
        probe: impl Fn(&mut Lead3<BareBus>, &mut BareBus) -> u32,
    ) -> [u32; 2] {
        both_in(Config::lead3(), code, f, setup, probe)
    }

    #[test]
    fn circ_wrap_is_killed() {
        // MOV *AR1+, T0 in a 3-word circular buffer: index 2 wraps to 0, never reaching 3 (SPRU371F §6.11.2)
        let mut code = Vec::new();
        asm(&mut code, MOV_SMEM_DST, &[(b'M', ar(1, 0b0001)), (b'D', 4)]);
        let got = both(
            &code,
            Fault::CircWrap,
            |c, _| {
                set(c, Mode::Ar1lc, true);
                let r = c.regs_mut();
                (r.bk[0], r.bsa[0], r.ar[1]) = (3, 0x0400, 2);
            },
            |c, _| u32::from(c.regs().ar[1]),
        );
        assert_eq!(got, [0, 3]);
    }

    #[test]
    fn bit_rev_width_is_killed() {
        // MOV *(AR1 + T0B), T2 with T0 = 4 (an 8-point sequence): 7 -> 0, the reverse carry leaving bit 0
        let mut code = Vec::new();
        asm(&mut code, MOV_SMEM_DST, &[(b'M', ar(1, 0b1110)), (b'D', 6)]);
        let got = both(
            &code,
            Fault::BitRevWidth,
            |c, _| {
                let r = c.regs_mut();
                (r.ar[1], r.t[0]) = (0x0007, 4);
            },
            |c, _| u32::from(c.regs().ar[1]),
        );
        assert_eq!(got, [0, 0x8000]);
    }

    #[test]
    fn page_choice_is_killed() {
        // MOV *AR5, T0 on the Lead3: page MDP05 (0), not MDP67 (1)
        let mut code = Vec::new();
        asm(&mut code, MOV_SMEM_DST, &[(b'M', ar(5, 0)), (b'D', 4)]);
        let got = both(
            &code,
            Fault::PageChoice,
            |c, bus| {
                bus.map_ram("page 1", 0x2_0000, 0x2_0000);
                let r = c.regs_mut();
                (r.ar[5], r.mdp05, r.mdp67) = (0x1234, 0, 1);
                c.poke(bus, 0x00_1234, 0xAAAA).unwrap();
                c.poke(bus, 0x01_1234, 0x5555).unwrap();
            },
            |c, _| u32::from(c.regs().t[0]),
        );
        assert_eq!(got, [0xAAAA, 0x5555]);
    }

    #[test]
    fn offset_sign_is_killed() {
        // AADD #255, T0: P8 is unsigned (SPRU374G p. 5-5)
        let mut code = Vec::new();
        asm(&mut code, "0001010E PPPPPPPP DDDD0100", &[(b'P', 0xFF), (b'D', 4)]);
        let got = both(&code, Fault::OffsetSign, |_, _| {}, |c, _| u32::from(c.regs().t[0]));
        assert_eq!(got, [0x00FF, 0xFFFF]);
    }

    #[test]
    fn circ_bsa_is_killed() {
        // MOV *AR1, T0 with AR1 circular (index F1h in a 100h-word buffer): BSA01 + AR1 = 02F1h, not AR1 alone
        let mut code = Vec::new();
        asm(&mut code, MOV_SMEM_DST, &[(b'M', ar(1, 0)), (b'D', 4)]);
        let got = both(
            &code,
            Fault::CircBsa,
            |c, bus| {
                set(c, Mode::Ar1lc, true);
                let r = c.regs_mut();
                (r.bk[0], r.bsa[0], r.ar[1]) = (0x100, 0x0200, 0x00F1);
                c.poke(bus, 0x02F1, 0x1111).unwrap();
                c.poke(bus, 0x00F1, 0x2222).unwrap();
            },
            |c, _| u32::from(c.regs().t[0]),
        );
        assert_eq!(got, [0x1111, 0x2222]);
    }

    #[test]
    fn dual_order_is_killed() {
        // MOV *AR1+, *AR1: both addresses from AR1 before the instruction, so the word is copied onto itself
        let mut code = Vec::new();
        asm(
            &mut code,
            "10000000 mmmmmmnn nnnn01xx",
            &[(b'm', 1 << 3 | 1), (b'n', 1 << 3)],
        );
        let got = both(
            &code,
            Fault::DualOrder,
            |c, bus| {
                c.regs_mut().ar[1] = 0x0300;
                c.poke(bus, 0x0300, 0xBEEF).unwrap();
            },
            |c, bus| u32::from(c.peek(bus, 0x0301).unwrap()),
        );
        assert_eq!(got, [0, 0xBEEF]);
    }

    #[test]
    fn c54cm_bk_is_killed() {
        // MOV *AR4+, T0 with C54CM = 1: AR4 in BK03's 4-word buffer (SPRU371F §6.11.3), not BK47's 16. Revision 2's
        // layout places C54CM; the site reads the mode in either layout
        let mut code = Vec::new();
        asm(&mut code, MOV_SMEM_DST, &[(b'M', ar(4, 0b0001)), (b'D', 4)]);
        let got = both_in(
            Config {
                status: crate::config::StatusLayout::Rev2,
                ..Config::lead3()
            },
            &code,
            Fault::C54cmBk,
            |c, _| {
                set(c, Mode::C54cm, true);
                set(c, Mode::Ar4lc, true);
                let r = c.regs_mut();
                (r.bk[0], r.bk[1], r.ar[4]) = (4, 16, 3);
            },
            |c, _| u32::from(c.regs().ar[4]),
        );
        assert_eq!(got, [0, 4]);
    }

    #[test]
    fn long_step_is_killed() {
        // MOV dbl(*AR1+), pair(T0): a long operand steps by 2
        let mut code = Vec::new();
        asm(
            &mut code,
            "11101101 MMMMMMMM DDDD111x",
            &[(b'M', ar(1, 0b0001)), (b'D', 4)],
        );
        let got = both(
            &code,
            Fault::LongStep,
            |c, _| c.regs_mut().ar[1] = 0x0200,
            |c, _| u32::from(c.regs().ar[1]),
        );
        assert_eq!(got, [0x0202, 0x0201]);
    }

    /// `MOV #k4, T1 || XCC/XCCPART cond` (a 9Fh after its partner), then `MOV #3, AR4`: AR4 after two bundles.
    fn xcc_9f(code_k: u32, cond: u32, setup: impl Fn(&mut Lead3<BareBus>), f: Fault) -> [u32; 2] {
        let mut code = Vec::new();
        asm(&mut code, "0011110E kkkkDDDD", &[(b'k', code_k), (b'D', 5)]); // MOV #k, T1
        asm(&mut code, "10011111 0CCCCCCC", &[(b'C', cond)]); // XCC cond (9Fh)
        asm(&mut code, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 12)]); // MOV #3, AR4
        [Faults::NONE, Faults::NONE.with(f)].map(|faults| {
            let (mut c, mut bus) = core(&code, faults);
            setup(&mut c);
            run(&mut c, &mut bus, 2);
            u32::from(c.regs().ar[4])
        })
    }

    #[test]
    fn xcc_9f_partner_is_killed() {
        // MOV #0, T1 || XCC TC1 with TC1 clear: the move runs and the next bundle does not; planted, the 9Fh decides
        // for the move and the next bundle runs
        let got = xcc_9f(0, 0x64, |c| set(c, Mode::Tc1, false), Fault::Xcc9fPartner);
        assert_eq!(got, [0, 3]);
    }

    #[test]
    fn xcc_9f_late_is_killed() {
        // MOV #0, T1 || XCC T1 != #0 with T1 = 5: the test reads the 5 the pair starts from; planted, it reads the 0
        // the move wrote
        let got = xcc_9f(0, 0x15, |c| c.regs_mut().t[1] = 5, Fault::Xcc9fLate);
        assert_eq!(got, [3, 0]);
    }
}
