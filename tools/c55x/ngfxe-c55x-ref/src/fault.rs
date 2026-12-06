// SPDX-License-Identifier: MPL-2.0

//! **The mutation tests' domain mutants on the reference's side** (mutation testing on both sides): a test-only fault
//! table.
//!
//! cargo-mutants never changes an integer literal, a mask or a bit position, so the defects an executable
//! specification is likeliest to carry — a mask one bit short, a flag one bit up, a sign extension dropped, a
//! saturation bound or a wrap off by one, a repeat count one short, a context word misplaced — would never be seeded
//! by it. Each row here is one such defect planted at one site of this reference, chosen from this crate's own code;
//! with it switched on, the N-version differential against the core (the core's `tests/faults.rs`) must fail, and this
//! crate's negative control (`tests/fault_controls.rs`) shows the site is live.
//!
//! The switch is [`crate::model::Config`]'s `faults` field, present only under the `faults` feature (the core's tests
//! turn it on): in any other build [`crate::model::Config::fault`] is `false` and every site compiles to its correct
//! arm. The table is data about the reference, not part of it: nothing here decides what an instruction does.

/// A planted defect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Fault {
    /// **A mask**: `MDP05 = k7` and `MDP67 = k7` keep 6 bits of the page.
    PageMask = 0,
    /// **A bit index**: interrupt acceptance reads INTM one bit up (the Lead3's `ST1` bit 11, revision 2's bit 12).
    IntmBit = 1,
    /// **A sign extension**: the relative label of `goto L7`, `goto L16` and `call L16` zero-extended.
    BranchSign = 2,
    /// **A saturation bound**: a D-unit result saturated to the positive 32-bit bound is stored as `00 7FFF FFFEh`.
    SatBound = 3,
    /// **A sign extension**: an A-unit register read as a D-unit operand zero-extended whatever SXMD.
    SignExtend = 4,
    /// **An overflow flag**: an accumulator's overflow sets its neighbour's ACOV (ACOV1 for AC0).
    AcovIndex = 5,
    /// **A carry position**: the D-unit addition's and subtraction's CARRY taken out of bit 32 in the 32-bit mode.
    CarryBit = 6,
    /// **A shift count**: a temporary register's count in the native mode read from its six low bits (the
    /// C54x-compatible reading) instead of saturating.
    ShiftCount = 7,
    /// **A rounding constant**: a MAC's rounding adds `7FFFh` for `8000h`.
    RoundConst = 8,
    /// **A repeat count**: a single repeat ends one iteration early.
    RepeatCount = 9,
    /// **A repeat count**: a block repeat goes back only while BRCx is above 1.
    BlockCount = 10,
    /// **A stack order**: an interrupt's context save puts ST1_55 where ST2_55 goes and ST2_55 where ST1_55 goes.
    ContextOrder = 11,
    /// **A flag**: a maskable interrupt taken leaves its IFR bit set.
    IfrNotCleared = 12,
    /// **A pointer**: vectors 16–23 through IVPD instead of IVPH.
    VectorPointer = 13,
    /// **A context**: a call keeps the loop context for the callee.
    CallKeepsLoop = 14,
    /// **A circular wrap**: an index wraps only once it passes BK, so the index BK is reached.
    CircWrap = 15,
    /// **A bit-reversal width**: the reverse carry of `*(ARn ± T0B)` over bits 15–1 only, bit 0 kept.
    BitRevWidth = 16,
    /// **A page register**: under the Lead3, AR5 paged by MDP67.
    PageChoice = 17,
    /// **A missing addition**: circular addressing without the buffer start (BSAxx) added.
    CircBsa = 18,
    /// **An order**: a dual instruction's Ymem address formed after the Xmem operand's pointer modification.
    DualOrder = 19,
    /// **A mode**: with C54CM = 1, AR4–AR7 keep BK47 as their buffer size.
    C54cmBk = 20,
    /// **A step**: a long-word operand's pointer steps by 1.
    LongStep = 21,
    /// **A scaling**: a MAC's product not doubled under FRCT.
    FrctProduct = 22,
}

/// How many faults.
pub const N_FAULTS: usize = 23;

/// One fault's row: the defect, the site, the negative control that shows the site live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultRow {
    /// The fault.
    pub fault: Fault,
    /// The site.
    pub site: &'static str,
    /// The negative control in `tests/fault_controls.rs`: it passes clean and fails with the fault on.
    pub control: &'static str,
}

/// The table.
pub const FAULTS: [FaultRow; N_FAULTS] = [
    FaultRow {
        fault: Fault::PageMask,
        site: "model::sem::mov: delta, L3-MDP-K7's page",
        control: "page_mask",
    },
    FaultRow {
        fault: Fault::IntmBit,
        site: "model::machine: Reference::intm_seen, INTM as acceptance reads it",
        control: "intm_bit",
    },
    FaultRow {
        fault: Fault::BranchSign,
        site: "model::sem::ctl: goto L7, goto L16, call L16",
        control: "branch_sign",
    },
    FaultRow {
        fault: Fault::SatBound,
        site: "model::ctx: Ctx::put_d, the D-unit result stored",
        control: "sat_bound",
    },
    FaultRow {
        fault: Fault::SignExtend,
        site: "model::sem: Ctx::d_operand, an A-unit register as a D-unit operand",
        control: "sign_extend",
    },
    FaultRow {
        fault: Fault::AcovIndex,
        site: "model::ctx: Ctx::acov",
        control: "acov_index",
    },
    FaultRow {
        fault: Fault::CarryBit,
        site: "model::sem::arith: d_addsub's CARRY",
        control: "carry_bit",
    },
    FaultRow {
        fault: Fault::ShiftCount,
        site: "model::sem: Ctx::tx_shift",
        control: "shift_count",
    },
    FaultRow {
        fault: Fault::RoundConst,
        site: "model::sem::mac: mac, the rounded MAC result",
        control: "round_const",
    },
    FaultRow {
        fault: Fault::RepeatCount,
        site: "model::machine: Reference::packet, the single repeat's count",
        control: "repeat_count",
    },
    FaultRow {
        fault: Fault::BlockCount,
        site: "model::machine: Reference::block_end, a level's decision",
        control: "block_count",
    },
    FaultRow {
        fault: Fault::ContextOrder,
        site: "model::machine: Reference::take, the data stack's first two words",
        control: "context_order",
    },
    FaultRow {
        fault: Fault::IfrNotCleared,
        site: "model::machine: Reference::step_in, the taken request's flag",
        control: "ifr_not_cleared",
    },
    FaultRow {
        fault: Fault::VectorPointer,
        site: "model::machine: Reference::take, the vector's pointer",
        control: "vector_pointer",
    },
    FaultRow {
        fault: Fault::CallKeepsLoop,
        site: "model::machine: Reference::call, the loop context",
        control: "call_keeps_loop",
    },
    FaultRow {
        fault: Fault::CircWrap,
        site: "model::addr: generate's circular step (circ_at)",
        control: "circ_wrap",
    },
    FaultRow {
        fault: Fault::BitRevWidth,
        site: "model::addr: generate's bit-reversed step",
        control: "bit_rev_width",
    },
    FaultRow {
        fault: Fault::PageChoice,
        site: "model::addr: Ctx::page, the Lead3's MDP05/MDP67 boundary",
        control: "page_choice",
    },
    FaultRow {
        fault: Fault::CircBsa,
        site: "model::addr: generate, the buffer start's addition",
        control: "circ_bsa",
    },
    FaultRow {
        fault: Fault::DualOrder,
        site: "model::machine: Reference::resolve, the Ymem operand's state",
        control: "dual_order",
    },
    FaultRow {
        fault: Fault::C54cmBk,
        site: "model::addr: Ctx::buffer, BK03 for every AR under C54CM",
        control: "c54cm_bk",
    },
    FaultRow {
        fault: Fault::LongStep,
        site: "model::addr: resolve, the AR modifiers' step",
        control: "long_step",
    },
    FaultRow {
        fault: Fault::FrctProduct,
        site: "model::sem::mac: mac, the product",
        control: "frct_product",
    },
];

/// A set of faults.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Faults(pub u32);

impl Faults {
    /// None.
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
