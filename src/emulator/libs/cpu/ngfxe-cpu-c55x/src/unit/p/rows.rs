// SPDX-License-Identifier: MPL-2.0

//! The P unit's flags for every row of `ngfxe-isa-c55x`'s table, built at compile time from the rows' flow classes,
//! patterns and syntax, so the hot path reads an array, never a string.
//!
//! | Flag | Rows | Source |
//! |---|---|---|
//! | [`CONTROL`] | every row whose flow class is not `Seq`, and the repeats (`RPT…`) | the instructions `XCC` cannot control, SPRU374G p. 5-507 \[C:doc\] |
//! | [`NO_REPEAT`] | the control rows, `BSET`/`BCLR k4, STx_55`, `MOV Smem, DP`, `MOV k16, DP`, `MOV RPTC, TAx`, `MOV dbl(Lmem), RETA`, `MOV RETA, dbl(Lmem)`, `ROUND` | SPRU374G Table 1-4 \[C:doc\]; its daggered rows are in [`nonrepeatable`] |
//! | [`AD_PHASE`] | `AADD`, `AMOV`, `ASUB`, `AMAR Smem`, the `SWAP` family, `MOV k, CPU register` (k7, k9, k12, k16 into DPH, the MDPs, PDP, BKxx, CSR, BRCx, DP, SSP, CDP, BSAxx, SP) | their pages' Pipeline column, AD (pp. 5-2, 5-6, 5-54, 5-68, 5-81, 5-268, 5-494 to 5-503) \[C:doc\]: a false `XCCPART` does not stop them; the `SWAP` row's accumulator codes run in X ([`address_phase_only`]) |
//! | [`NO_PAIR`] | `BCC P24`, `CALLCC P24`, `IDLE`, `INTR`, `RESET`, `TRAP` | SPRU374G §2.2 \[C:doc\] |
//! | [`LONG`] | a row whose single memory operand is a long word (`dbl(Lmem)`, `dual(Lmem)`) | the pointer steps by 2 (SPRU371F Table 6-4 note) \[C:doc\] |
//! | [`REPEATS_NEXT`] | `RPT`, `RPTADD`, `RPTSUB`, `RPTCC` | they cannot end a block-repeat loop (SPRU374G p. 5-399) \[C:doc\] |
//! | [`STACK`] | `PSH`, `POP` (their `BOTH` forms too), the calls, the returns, `INTR`, `TRAP` | SPRU374G §2.2's list of what an SP or SSP update may not pair with \[C:doc\] |
//! | [`SP_WRITE`] | `AADD K8, SP` and the loads of SP and SSP (`MOV src/k16/Smem, SP/SSP`); the extended-register rows' loads of XSP and XSSP go by their operand ([`loads_xsp`]) | the SP and SSP updates of the same rule \[C:doc\] |

use ngfxe_isa_c55x::decode::{Insn, RowId};
use ngfxe_isa_c55x::operand::{MemMode, mem_mode};
use ngfxe_isa_c55x::table::{Flow, ROWS, Role, Row};

use crate::const_str::{contains, eq, starts};

/// A program-control instruction: `XCC` cannot control it.
pub(crate) const CONTROL: u8 = 1;
/// It cannot be repeated.
pub(crate) const NO_REPEAT: u8 = 2;
/// It executes wholly in the address phase.
pub(crate) const AD_PHASE: u8 = 4;
/// It cannot be in a parallel pair.
pub(crate) const NO_PAIR: u8 = 8;
/// Its single memory operand is a long word.
pub(crate) const LONG: u8 = 16;
/// A single-repeat instruction, which repeats the bundle after it (a running repeat's bit is
/// [`crate::regs::loop_ctx::SINGLE`]).
pub(crate) const REPEATS_NEXT: u8 = 32;
/// A push, a pop, a call, a return or a software interrupt: it moves SP (and SSP).
pub(crate) const STACK: u8 = 64;
/// An explicit write of SP or SSP (`AADD K8, SP`, the loads of SP and SSP).
pub(crate) const SP_WRITE: u8 = 128;

/// The rows of SPRU374G Table 1-4 that are no control rows and carry no dagger (never repeatable).
const PLAIN_NO_REPEAT: [&str; 13] = [
    "0100011E kkkk0000",
    "0100011E kkkk0001",
    "0100011E kkkk0010",
    "0100011E kkkk0011",
    "0100011E kkkk0100",
    "0100011E kkkk0101",
    "0100011E kkkk0110",
    "0100011E kkkk0111",
    "11011100 MMMMMMMM 0000xx10",
    "01111000 kkkkkkkk kkkkkkkk xxx0000x",
    "0100010E 1110DDDD", // not-a-model-name: opcode bit patterns
    "11101101 MMMMMMMM xxxx011x",
    "11101011 MMMMMMMM xxxx01xx",
];

/// The rows that cannot be in parallel (SPRU374G §2.2).
const NOT_PARALLEL: [&str; 6] = [
    "01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
    "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
    "01111010 xxxxxxxx xxxxxxxx xxxx110x",
    "10010101 0xxkkkkk",
    "10010100 xxxxxxxx",
    "10010101 1xxkkkkk",
];

const fn listed(bits: &str, list: &[&str]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if eq(bits, list[i]) {
            return true;
        }
        i += 1;
    }
    false
}

const fn classify(r: &Row) -> u8 {
    if !matches!(r.role, Role::Insn) {
        return 0;
    }
    let s = r.syntax;
    let mut f = 0u8;
    let repeat = starts(s, "RPT");
    if !matches!(r.flow, Flow::Seq) || repeat {
        f |= CONTROL | NO_REPEAT;
    }
    if listed(r.bits, &PLAIN_NO_REPEAT) || eq(s, "ROUND {s}, {d}") {
        f |= NO_REPEAT;
    }
    let whole = !contains(s, "::");
    if whole
        && (starts(s, "AADD")
            || starts(s, "AMOV")
            || starts(s, "ASUB")
            || starts(s, "AMAR")
            || eq(s, "{z}")
            || starts(r.bits, "0001011E")
            || starts(r.bits, "01111000 "))
    {
        f |= AD_PHASE;
    }
    if listed(r.bits, &NOT_PARALLEL) {
        f |= NO_PAIR;
    }
    if contains(s, "dbl({M})") || contains(s, "dual({M})") {
        f |= LONG;
    }
    if repeat && !starts(s, "RPTB") {
        f |= REPEATS_NEXT;
    }
    if starts(s, "PSH")
        || starts(s, "POP")
        || matches!(
            r.flow,
            Flow::Call | Flow::CondCall | Flow::Ret | Flow::CondRet | Flow::Reti | Flow::CallInd | Flow::Trap
        )
    {
        f |= STACK;
    }
    if eq(s, "AADD {K}, SP")
        || eq(s, "MOV {S}, SP")
        || eq(s, "MOV {S}, SSP")
        || eq(s, "MOV {k}, SP")
        || eq(s, "MOV {k}, SSP")
        || eq(s, "MOV {M}, SP")
        || eq(s, "MOV {M}, SSP")
    {
        f |= SP_WRITE;
    }
    f
}

const N: usize = ROWS.len();

static FLAGS: [u8; N] = {
    let mut f = [0u8; N];
    let mut i = 0;
    while i < N {
        f[i] = classify(&ROWS[i]);
        i += 1;
    }
    f
};

/// What a row's address phase does alone, beside its pointers' steps ([`crate::unit::p::xcc::address_only`]): a push.
pub(crate) const PUSH: u8 = 1;
/// A pop.
pub(crate) const POP: u8 = 2;
/// The push or pop moves two words: a pair of operands or a long word.
pub(crate) const TWO_WORDS: u8 = 4;
/// `PSHBOTH`, `POPBOTH`: one word on or off each stack.
pub(crate) const BOTH: u8 = 8;
/// A register-bit operand (`Baddr`), one bit.
pub(crate) const BIT: u8 = 16;
/// `BTSTP`'s bit pair.
pub(crate) const BIT_PAIR: u8 = 32;
/// Its dual operands are long words.
pub(crate) const LONG_DUAL: u8 = 64;

const fn address_step(s: &str) -> u8 {
    let mut f = 0u8;
    let (push, pop) = (starts(s, "PSH "), starts(s, "POP "));
    if push || pop {
        f |= if push { PUSH } else { POP };
        if contains(s, "dbl(") || contains(s, ", ") {
            f |= TWO_WORDS;
        }
    } else if starts(s, "PSHBOTH") {
        f |= PUSH | BOTH;
    } else if starts(s, "POPBOTH") {
        f |= POP | BOTH;
    }
    if starts(s, "BSET {M}") || starts(s, "BCLR {M}") || starts(s, "BNOT {M}") || starts(s, "BTST {M}") {
        f |= BIT;
    }
    if starts(s, "BTSTP {M}") {
        f |= BIT_PAIR;
    }
    if contains(s, "dbl({m})") {
        f |= LONG_DUAL;
    }
    f
}

static STEPS: [u8; N] = {
    let mut f = [0u8; N];
    let mut i = 0;
    while i < N {
        f[i] = address_step(ROWS[i].syntax);
        i += 1;
    }
    f
};

/// What `row`'s address phase does alone ([`PUSH`] and the flags after it).
#[inline]
#[must_use]
pub(crate) fn address_steps(row: RowId) -> u8 {
    STEPS.get(usize::from(row)).copied().unwrap_or(0)
}

/// Whether `o` runs wholly in the address phase: an [`AD_PHASE`] row, except the `SWAP` codes that exchange
/// accumulators (`SWAP AC0, AC2` and `SWAP AC1, AC3`, p. 5-493; `SWAPP AC0, AC2`, p. 5-498; codes 00h, 01h, 10h). Those
/// run in the execute phase on the D unit's swap operator (Table 4-1's Pipe column: X, DU_SWAP, where the others read
/// AD, AU_SWAP) \[C:doc\], so a false `XCCPART` leaves the accumulators unswapped.
#[must_use]
pub(crate) fn address_phase_only<B: crate::bus::C55xBus>(o: &crate::predecode::Op<B>) -> bool {
    has(o.row, AD_PHASE) && !(eq(o.row().syntax, "{z}") && matches!(o.f(b'z') & 0x3F, 0x00 | 0x01 | 0x10))
}

/// A push's or pop's move of SP in the address phase, as (words, SSP moving too in every stack configuration); `None`
/// for other rows, calls and returns included. SPRU371F Figure 1-7 lists "SP during pushes and pops" (and SSP, "same
/// as for SP if in the 32-bit stack mode") among the registers the address phase reads and modifies \[C:doc\].
#[must_use]
pub(crate) fn stack_step(row: RowId) -> Option<(i16, bool)> {
    let f = address_steps(row);
    let sign = match f & (PUSH | POP) {
        0 => return None,
        PUSH => -1,
        _ => 1,
    };
    if f & BOTH != 0 {
        return Some((sign, true));
    }
    Some((if f & TWO_WORDS != 0 { 2 * sign } else { sign }, false))
}

/// Whether `o` loads XSP (SPH:SP) or XSSP (SPH:SSP), an SP or SSP update for §2.2's pairing rule known by operand,
/// not row. Revision 2's extended-register rows (`MOV xsrc, xdst`, `AMAR Smem, XAdst`, `MOV dbl(Lmem), XAdst`,
/// `POPBOTH xdst`) name their destination in field `Y`, codes 4 and 5 being XSP and XSSP (SPRU374G's XDDD field)
/// \[C:doc\].
#[must_use]
pub(crate) fn loads_xsp<B: crate::bus::C55xBus>(o: &crate::predecode::Op<B>) -> bool {
    o.has(b'Y') && matches!(o.f(b'Y') & 15, 4 | 5)
}

/// The flags of row `row`.
#[must_use]
pub(crate) fn flags(row: RowId) -> u8 {
    FLAGS.get(usize::from(row)).copied().unwrap_or(0)
}

/// Whether `row` has flag `f`.
#[must_use]
pub(crate) fn has(row: RowId, f: u8) -> bool {
    flags(row) & f != 0
}

/// Whether the instruction cannot be repeated: a [`NO_REPEAT`] row, or a four-byte opcode whose memory operand is
/// `*(#k23)`. These are the seven-byte forms of SPRU371F Table 1-1, which carry Table 1-4's dagger (BAND p. 5-89, CMP
/// p. 5-135, MOV K16 p. 5-271, and the other daggered rows) \[C:doc\].
#[must_use]
pub(crate) fn nonrepeatable(row: RowId, insn: &Insn) -> bool {
    if has(row, NO_REPEAT) {
        return true;
    }
    let long_opcode = ROWS.get(usize::from(row)).is_some_and(|r| r.len == 4);
    long_opcode && insn.mem_byte().is_some_and(|m| matches!(mem_mode(m), MemMode::Abs23))
}

#[cfg(test)]
mod tests {
    use ngfxe_isa_c55x::encode::row_of;

    use super::{
        AD_PHASE, BIT, BIT_PAIR, BOTH, CONTROL, LONG, LONG_DUAL, NO_PAIR, NO_REPEAT, POP, PUSH, REPEATS_NEXT, ROWS,
        TWO_WORDS, address_steps, flags, stack_step,
    };

    fn f(bits: &str) -> u8 {
        flags(row_of(bits).unwrap_or_else(|| panic!("{bits}")) as u16)
    }

    #[test]
    fn a_row_s_address_phase_follows_its_syntax() {
        let mut met = 0;
        for (i, r) in ROWS.iter().enumerate() {
            let (s, f) = (r.syntax, address_steps(i as u16));
            let both = s.starts_with("PSHBOTH") || s.starts_with("POPBOTH");
            let stack = s.starts_with("PSH ") || s.starts_with("POP ") || both;
            assert_eq!(f & PUSH != 0, stack && s.starts_with("PSH"), "{s}");
            assert_eq!(f & POP != 0, stack && s.starts_with("POP"), "{s}");
            assert_eq!(f & BOTH != 0, both, "{s}");
            let two = stack && !both && (s.contains("dbl(") || s.contains(", "));
            assert_eq!(f & TWO_WORDS != 0, two, "{s}");
            let bit = ["BSET {M}", "BCLR {M}", "BNOT {M}", "BTST {M}"];
            assert_eq!(f & BIT != 0, bit.iter().any(|p| s.starts_with(p)), "{s}");
            assert_eq!(f & BIT_PAIR != 0, s.starts_with("BTSTP {M}"), "{s}");
            assert_eq!(f & LONG_DUAL != 0, s.contains("dbl({m})"), "{s}");
            let sign = if s.starts_with("PSH") { -1 } else { 1 };
            let step = match (s.starts_with("PSH") || s.starts_with("POP"), both) {
                (false, _) => None,
                (true, true) => Some((sign, true)),
                (true, false) => Some((if two { 2 * sign } else { sign }, false)),
            };
            assert_eq!(stack_step(i as u16), step, "{s}");
            met |= f;
        }
        assert_eq!(
            met,
            PUSH | POP | TWO_WORDS | BOTH | BIT | BIT_PAIR | LONG_DUAL,
            "each met"
        );
    }

    #[test]
    fn the_flags_follow_the_manual() {
        // XCC cannot control these (p. 5-507); none of them repeats (Table 1-4)
        for bits in [
            "0100101E 0LLLLLLL",                   // B L7
            "10010001 xxxxxxss",                   // B ACx
            "01100lll lCCCCCCC",                   // BCC l4
            "11111100 MMMMMMMM LLLLLLLL LLLLLLLL", // BCC L16, ARn != 0
            "01101111 SSSSRRxu KKKKKKKK LLLLLLLL", // BCC L8, src RELOP K8
            "0000100E LLLLLLLL LLLLLLLL",          // CALL L16
            "0100100E xxxxx100",                   // RET
            "0100100E xxxxx101",                   // RETI
            "0100110E kkkkkkkk",                   // RPT k8
            "0000111E llllllll llllllll",          // RPTB
            "10010110 0CCCCCCC",                   // XCC
            "01111010 xxxxxxxx xxxxxxxx xxxx110x", // IDLE
        ] {
            assert_eq!(f(bits) & (CONTROL | NO_REPEAT), CONTROL | NO_REPEAT, "{bits}");
        }
        // Table 1-4's plain rows never repeat and are not control rows
        for bits in [
            "0100011E kkkk0011",
            "0101010E ddss101r",
            "0100010E 1110DDDD", // not-a-model-name: opcode bit patterns
        ] {
            assert_eq!(f(bits) & (CONTROL | NO_REPEAT), NO_REPEAT, "{bits}");
        }
        // a MOV of a register, a NOP: plain
        assert_eq!(f("0010001E SSSSDDDD"), 0);
        assert_eq!(f("0010000E"), 0);
        // the address-phase rows
        for bits in [
            "0001010E SSSSxxxx DDDD0000",          // AADD TAx, TAy
            "0100111E KKKKKKKK",                   // AADD K8, SP
            "10110100 MMMMMMMM",                   // AMAR Smem
            "0001011E kkkkkkkk kkkk1001",          // MOV k12, BRC0
            "01111000 kkkkkkkk kkkkkkkk xxx1000x", // MOV k16, SP
            "0101111E 00zzzzzz",                   // SWAP
        ] {
            assert_ne!(f(bits) & AD_PHASE, 0, "{bits}");
        }
        assert_eq!(f("0011110E kkkkDDDD") & AD_PHASE, 0, "MOV k4, dst runs in X");
        // the rows that cannot be paired
        assert_ne!(f("10010101 0xxkkkkk") & NO_PAIR, 0);
        assert_eq!(f("0000010E xCCCCCCC LLLLLLLL") & NO_PAIR, 0);
        // long-word operands
        assert_ne!(f("11101101 MMMMMMMM xxdd100g") & LONG, 0);
        assert_eq!(f("1010DDDD MMMMMMMM") & LONG, 0);
        // the single repeats, not the block repeats
        assert_ne!(f("0100100E xxxxx000") & REPEATS_NEXT, 0);
        assert_ne!(f("0000000E xCCCCCCC kkkkkkkk") & REPEATS_NEXT, 0);
        assert_eq!(f("0100101E 1lllllll") & REPEATS_NEXT, 0);
    }
}
