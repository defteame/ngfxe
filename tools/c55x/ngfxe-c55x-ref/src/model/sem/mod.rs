// SPDX-License-Identifier: MPL-2.0

//! The semantics of every Table 6-1 row, written from SPRU375G chapter 5's operation texts (each function cites its
//! page) and SPRU371F. Deliberately naive: every row reads its operands, computes on exact integers, and records
//! its writes; nothing is shared with a decoder but the row number and the raw fields.
//!
//! - [`plan`] says which operands the address stage resolves for a row (its addressing byte as a word, long word,
//!   bit, bit pair or bare address; the dual `Xmem`/`Ymem`; `Cmem`).
//! - [`stage`] says whether a row's whole effect belongs to the address phase (SPRU375G's pipeline column `AD`).
//! - [`run`] executes one row.

mod arith;
mod ctl;
mod logic;
mod mac;
mod mov;

pub use ctl::cond;
pub use logic::lshift;

use crate::fault::Fault;
use crate::model::addr::Access;
use crate::model::alu::{self, DRes, Modes};
use crate::model::ctx::{Ctx, R};
use crate::model::regs::{Reg, fcode};
use crate::model::status::Flag;
use crate::shared::Sym;

/// What the address stage resolves for a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The addressing-byte operand and its access.
    pub smem: Option<Access>,
    /// The dual operands: `Xmem` and `Ymem` access (both the same size).
    pub dual: Option<Access>,
    /// The coefficient operand's access.
    pub cmem: Option<Access>,
}

/// The rows whose addressing byte is a long word (`Lmem`, `dbl(Lmem)`, `pair(...)` with Lmem).
const LMEM_ROWS: [u16; 29] = [
    234, 235, 342, 343, 344, 345, 346, 347, 348, 355, 356, 357, 358, 359, 360, 361, 362, 363, 364, 365, 366, 367, 368,
    369, 370, 371, 372, 375, 376,
];

/// The operand plan of row `row` (1..=393).
#[must_use]
pub fn plan(row: u16) -> Plan {
    let smem = match row {
        1000.. => match delta_id(row) {
            Some("L3-MDP-LOAD" | "L3-MDP-STORE") => Some(Access::Word),
            Some("R2-XA-STORE") => Some(Access::Long),
            _ => None,
        },
        229..=393 => Some(match row {
            r if LMEM_ROWS.contains(&r) => Access::Long,
            349 | 350 | 352 | 353 => Access::Bit,
            351 => Access::BitPair,
            231 | 354 | 393 => Access::Addr,
            _ => Access::Word,
        }),
        _ => None,
    };
    let dual = match row {
        174 => Some(Access::Long),
        175..=211 => Some(Access::Word),
        _ => None,
    };
    let cmem = match row {
        180..=196 | 239..=242 | 373 | 374 => Some(Access::Word),
        375 | 376 => Some(Access::Long),
        _ => None,
    };
    Plan { smem, dual, cmem }
}

/// The delta register row a delta row number stands for: an adopted encoding's
/// ([`crate::decode::DELTA_FORMS`]), or a soft-dual class's (`L3-SD-MEM`, `L3-SD-MAR`: the numbers the drivers report
/// soft-dual packets under, [`crate::decode::SoftForm::row`]).
#[must_use]
pub fn delta_id(row: u16) -> Option<&'static str> {
    let r = crate::shared::RowId(row);
    crate::decode::delta_form(r)
        .map(|f| f.id)
        .or_else(|| crate::decode::SoftForm::of_row(r).map(crate::decode::SoftForm::id))
}

/// The pipeline stage a row's own effect runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The address phase: runs against the state before the packet.
    Ad,
    /// The execute phase.
    X,
}

/// Row `row`'s stage (SPRU375G chapter 5's pipeline column: `AD` rows are the `mar` forms, the CPU-register loads
/// with an immediate, `SP = SP + K8`, the A-unit swaps, the repeat and block-repeat instructions, `goto L7/L16`,
/// `call L16`, `if (ARn_mod != #0) goto`, `XAdst = mar(Smem)` and `if (cond) execute(AD_unit)`). `swap_code` is row
/// 132's `k6` field.
#[must_use]
pub fn stage(row: u16, swap_code: u32) -> Stage {
    match row {
        // `MDP05 = k7`, `MDP67 = k7`: the DPH = k7 family's stage
        1000.. if delta_id(row) == Some("L3-MDP-K7") => Stage::Ad,
        1 | 4 | 5 | 6 | 7 | 30..=49 | 90 | 96 | 97 | 98 | 99 | 150..=159 | 218 | 225 | 227 | 231 | 354 | 393 => {
            Stage::Ad
        }
        // the accumulator swaps are execute-phase, the others address-phase (pp. 5-492..5-503)
        132 if !matches!(swap_code, 0x00 | 0x01 | 0x10) => Stage::Ad,
        _ => Stage::X,
    }
}

/// A stack instruction's move of SP, in words, and whether it moves SSP by as much whatever the stack configuration
/// (`xdst = popboth()`, `pshboth(xsrc)`; otherwise SSP moves with SP in the 32-bit configuration only). The address
/// stage makes the move: SPRU371F Figure 1-7 lists "SP during pushes and pops" (and "SSP, same as for SP if in the
/// 32-bit stack mode") among the registers the address phase reads and modifies \[C\], and the execute stage then
/// accesses the words beside the moved pointer. Both exceptions are revision 2's: under `Lead3Mdp` the two rows stop as
/// delta rows and no reset selects the 32-bit configuration, so every push and pop moves SP alone, a dual push's two
/// words both on the data stack (the delta register's `L3-STACK`; US 6,658,578 §4.15 \[R\]).
#[must_use]
pub fn stack_step(row: u16) -> Option<(i16, bool)> {
    Some(match row {
        102 | 236 => (1, false),
        68 | 103 | 235 | 312 => (2, false),
        104 | 232 => (-1, false),
        67 | 105 | 234 | 311 => (-2, false),
        106 => (1, true),
        107 => (-1, true),
        _ => return None,
    })
}

/// Is `row` a control row (branches, calls, returns, the repeats, the software interrupts, `idle`, `reset`, execute
/// conditionally, the qualifiers): the `ctl` class?
#[must_use]
pub fn is_control(row: u16) -> bool {
    matches!(row, 1..=7 | 90..=98 | 133..=140 | 168 | 213..=228 | 393)
}

/// The semantic class of `row`: `ctl`, `logic`, `mac`, `arith` or `mov` (the loads, stores, moves and the rest;
/// `nop` and the Lead3's delta rows are `mov`). The two numbers the drivers report soft-dual packets under
/// ([`crate::decode::SoftForm::row`]) answer `mov` too: a packet's two members may be of any class, and no row runs
/// under those numbers \[S\].
#[must_use]
pub fn class(row: u16) -> &'static str {
    match row {
        // the adopted Lead3 encodings, and the soft-dual classes' report numbers (1000 and above, `delta_row`)
        1000.. => "mov",
        r if is_control(r) => "ctl",
        8..=10
        | 15..=18
        | 23..=29
        | 50..=52
        | 59..=61
        | 66
        | 82..=89
        | 100
        | 101
        | 128
        | 129
        | 143..=145
        | 147
        | 148
        | 164..=166
        | 171..=173
        | 255..=259
        | 299
        | 302..=310
        | 349..=353
        | 377..=383 => "logic",
        53 | 54 | 115..=125 | 160 | 161 | 180..=208 | 239..=251 | 385 | 386 => "mac",
        11..=14
        | 19..=22
        | 57
        | 58
        | 62..=65
        | 71
        | 72
        | 74
        | 75
        | 126
        | 127
        | 130
        | 131
        | 141
        | 142
        | 162
        | 163
        | 169
        | 170
        | 177
        | 178
        | 209
        | 210
        | 252..=254
        | 279..=281
        | 283..=291
        | 295..=298
        | 355..=357
        | 365..=372
        | 384
        | 387
        | 388 => "arith",
        _ => "mov",
    }
}

/// Is `code` one of the swap codes Table 6-2 defines (p. 6-20)?
#[must_use]
pub fn swap_code_defined(code: u32) -> bool {
    mov::swap_pairs(code).is_some()
}

/// Executes row `c.row()`.
///
/// # Errors
/// A stop the row raises (an undefined case, an unknown MMR).
pub fn run(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    if row == 55 {
        return Ok(());
    }
    operand_classes(c)?;
    c54_modes(c)?;
    match class(row) {
        "ctl" => ctl::run(c),
        "logic" => logic::run(c),
        "mac" => mac::run(c),
        "arith" => arith::run(c),
        _ => mov::run(c),
    }
}

/// Does `row`'s syntax name A-unit registers only in its FSSS/FDDD fields (`TAx`, `TAy`: the auxiliary and temporary
/// registers, SPRU375G's operand lists), so that the fields' accumulator codes (0-3) are no operand of it? The `mar`
/// forms and every syntax that names `TA` but no `src`/`dst` (which take accumulators too).
#[must_use]
pub fn ta_only(row: u16) -> bool {
    let Some(r) = crate::table::ROWS.get(usize::from(row).wrapping_sub(1)) else {
        return false;
    };
    let syn = r.syn;
    (syn.contains("TA") && !syn.contains("src") && !syn.contains("dst")) || syn.contains("mar(")
}

/// Does `row`'s syntax name a 23-bit register in its XSSS/XDDD field (`XAdst`, `XAsrc`: XARn, XSP, XSSP, XDP, XCDP),
/// so that the field's accumulator codes (0-3) are no operand of it (`xdst`/`xsrc` take accumulators)? The tools' form
/// of the store (`R2-XA-STORE`) names what the table's own does.
#[must_use]
pub fn xa_only(row: u16) -> bool {
    crate::table::ROWS
        .get(usize::from(row).wrapping_sub(1))
        .is_some_and(|r| r.syn.contains("XAdst") || r.syn.contains("XAsrc"))
        || crate::decode::is_tools_store(crate::shared::RowId(row))
}

/// An accumulator code where the syntax names an A-unit register ([`ta_only`]) or a 23-bit register ([`xa_only`]) is no
/// operand of the row: the manuals give it no meaning, and the reference stops \[C: the operand lists\]. The N-version
/// differential met this reference executing such codes on the `mar(TAy ± TAx)`, `TAx = SP`..., `SP = TAx`...,
/// `repeat(CSR), CSR += TAx` and `XAdst` rows (reading an accumulator's low word or writing one) while its own
/// generator treated them as undefined ([`crate::diff::synth::sane`]); the core stops on them.
fn operand_classes(c: &Ctx<'_>) -> R {
    let row = c.row();
    let (ta, xa) = (ta_only(row), xa_only(row));
    if !(ta || xa) {
        return Ok(());
    }
    for (s, v) in c.insn.fields.as_slice() {
        match s {
            Sym::Fsss | Sym::Fddd if ta && *v < 4 => {
                return Err(c.undef("an accumulator where the syntax names an auxiliary or temporary register (TAx)"));
            }
            Sym::Xsss | Sym::Xddd if xa && *v < 4 => {
                return Err(c.undef("an accumulator where the syntax names a 23-bit register (XAdst, XAsrc)"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The accumulator stores through the D-unit shifter: `Smem = LO/HI(ACx << Tx)`, `HI(rnd(...))`, `HI(saturate(...))`
/// with and without `#SHIFTW`, `dbl(Lmem) = saturate(uns(ACx))`, `HI(Lmem) = HI(ACx) >> #1, LO(Lmem) = LO(ACx) >> #1`,
/// and the parallel stores `Ymem = HI(ACx << T2)` (SPRU375G's pages: "shifted in the D-unit shifter"). The stores by
/// the dedicated path (`dbl(Lmem) = ACx`, the `pair()` stores, `Xmem = LO(ACx), Ymem = HI(ACx)`) are not among them.
pub const SHIFTER_STORES: [u16; 17] = [
    206, 207, 208, 209, 210, 211, 335, 336, 337, 338, 339, 340, 341, 344, 346, 390, 391,
];

/// The `dbl(Lmem)` additions and subtractions, `ACy = ACx + dbl(Lmem)`, `ACy = ACx - dbl(Lmem)`, `ACy = dbl(Lmem) -
/// ACx`: the translations of the C54x's `DADD`, `DSUB`, `DRSUB`, which the C54x's C16 governs.
pub const DBL_ARITH: [u16; 3] = [355, 356, 357];

/// The C54x-compatible mode's SST and C16 (SPRU371F §2.10.4.10, §2.10.2.3 \[C\]): with C54CM = 1, "the execution of
/// some accumulator-store instructions is affected by SST" and "the execution of some instructions is affected by C16",
/// and no page names them (SPRU375G lists neither bit in any "Affected by"). Which instructions they are is \[U\]: with
/// the bit set, the ones that could be -- the shifter's accumulator stores ([`SHIFTER_STORES`]) for SST, the
/// `dbl(Lmem)` arithmetic ([`DBL_ARITH`]) for C16 -- stop, the same sets the core stops on \[S\].
fn c54_modes(c: &Ctx<'_>) -> R {
    if !c.flag(Flag::C54cm) {
        return Ok(());
    }
    let row = c.row();
    if c.flag(Flag::Sst) && SHIFTER_STORES.contains(&row) {
        return Err(c.undef("SST = 1 under C54CM = 1: which accumulator stores saturate is unknown"));
    }
    if c.flag(Flag::C16) && DBL_ARITH.contains(&row) {
        return Err(
            c.undef("C16 = 1 under C54CM = 1: whether dbl(Lmem) arithmetic runs as two 16-bit halves is unknown")
        );
    }
    Ok(())
}

// ---- shared helpers ------------------------------------------------------------------------------------------

impl Ctx<'_> {
    /// A register as a D-unit operand: an accumulator's 40-bit value, or an A-unit register's 16 bits extended by
    /// SXMD (SPRU375G p. 5-9: "the 16 LSBs of the auxiliary or temporary register are sign extended according to
    /// SXMD").
    #[must_use]
    pub fn d_operand(&self, r: Reg) -> i128 {
        match r {
            Reg::Ac(n) => alu::acv(self.ac(u32::from(n))),
            // The mutation tests' SignExtend (the `faults` feature only): zero-extended whatever SXMD
            _ => alu::ext16(
                self.r16(r),
                self.flag(Flag::Sxmd) && !self.cfg.fault(Fault::SignExtend),
                false,
            ),
        }
    }

    /// Writes a D-unit result into ACn and reports its overflow.
    pub fn put_d(&mut self, n: u32, r: DRes) {
        // The mutation tests' SatBound (the `faults` feature only): the positive 32-bit saturation bound one less
        let v = if r.ovf && r.value == 0x00_7FFF_FFFF && self.cfg.fault(Fault::SatBound) {
            0x00_7FFF_FFFE
        } else {
            r.value
        };
        self.set_ac(n, v);
        self.acov(n, r.ovf);
    }

    /// An exact D-unit result checked with the current M40 and SATD, stored in ACn.
    pub fn d_store(&mut self, n: u32, exact: i128) {
        let m = self.modes();
        let r = alu::d_result(exact, m.m40, m.satd);
        self.put_d(n, r);
    }

    /// Writes CARRY.
    pub fn carry(&mut self, on: bool) {
        self.set_flag(Flag::Carry, on);
    }

    /// Reads a register field by its code.
    #[must_use]
    pub fn freg(&self, sym: Sym, nth: usize) -> Reg {
        fcode(self.f(sym, nth))
    }

    /// A signed shift of a 40-bit operand pattern for the add/subtract/load forms (SPRU375G p. 5-14: "the shift
    /// operation is equivalent to the signed shift instruction"; with C54CM = 1 "an intermediary shift operation is
    /// performed as if M40 is locally set to 1 and no overflow detection, report, and saturation is done after the
    /// shifting operation"). Returns the shifted exact value and whether the shift itself overflowed (and, with
    /// SATD, saturated): `(value, ovf)`.
    #[must_use]
    pub fn pre_shift(&self, v: i128, n: i32, count_clamped: bool) -> (i128, bool) {
        let m = self.modes();
        let pattern = alu::wrap40(v);
        let (exact, _) = shift_exact(pattern, n, &m);
        if m.c54cm {
            return (alu::acv(alu::wrap40(exact)), false);
        }
        let ovf = alu::overflows(exact, m.m40) || count_clamped;
        if alu::overflows(exact, m.m40) && m.satd {
            let s = alu::sat_value(exact < 0, m.m40);
            return (alu::acv(s), true);
        }
        (exact, ovf)
    }

    /// The shift count of a `Tx` field (clamped per C54CM, with the clamp reported).
    #[must_use]
    pub fn tx_shift(&self, t: u32) -> (i32, bool) {
        // The mutation tests' ShiftCount (the `faults` feature only): the C54x-compatible reading in the native mode
        // too
        alu::tx_count(self.t(t), self.flag(Flag::C54cm) || self.cfg.fault(Fault::ShiftCount))
    }

    /// The 6-bit SHIFTW field, -32..=31.
    #[must_use]
    pub fn shiftw(&self) -> i32 {
        i32::from(alu::sx(u64::from(self.f(Sym::ShiftW, 0)), 6) as i8)
    }
}

/// The signed shift of a 40-bit pattern as the D-unit shifter performs it: the exact shifted value (for the
/// overflow test) and the last bit shifted out. The input modification by M40/SXMD is the instruction's (SPRU375G
/// p. 5-398); a C54CM = 1 shift acts as M40 = 1.
#[must_use]
pub fn shift_exact(pattern: u64, n: i32, m: &Modes) -> (i128, bool) {
    let m40 = m.m40 || m.c54cm;
    let input: u64 = if m40 {
        pattern & alu::MASK40
    } else if m.sxmd {
        (alu::sx(pattern, 32) as u64) & alu::MASK40
    } else {
        pattern & 0xFFFF_FFFF
    };
    let signed = i128::from(alu::sx(input, 40));
    if n >= 0 {
        let top = if m40 { 39 } else { 31 };
        let out = n > 0 && (input >> (top + 1 - n as u32).min(63)) & 1 == 1;
        (signed << n, out)
    } else {
        let k = (-n) as u32;
        let out = (input >> (k - 1)) & 1 == 1;
        let v = if m.sxmd {
            signed >> k
        } else {
            i128::from(input >> k.min(63))
        };
        (v, out)
    }
}
