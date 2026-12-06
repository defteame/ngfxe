// SPDX-License-Identifier: MPL-2.0

//! Which unit a row falls to when no unit implements it: this suite's reading of the ownership table in `src/unit.rs`
//! \[S\], to name the unit in a `not implemented` failure (none is expected: `tests/processor.rs` pins every
//! instruction row's semantics) and to count by unit. A row with semantics counts under its owner
//! ([`ngfxe_cpu_c55x::unit::Table::owner`]).
//!
//! The reading, in order: the P unit takes the flow (every non-sequential row), the repeats, `XCC`/`XCCPART`, `IDLE`,
//! `NOP`/`NOP_16` and the status-bit rows (`BSET`/`BCLR k4, STx_55`); the D unit takes every row with an accumulator
//! field, the MACs and dual MACs, the GSM operations and the computations on generic registers and memory
//! ([`COMPUTE`]); the A unit takes the rest (address arithmetic, moves, bit manipulation, the stack, `DELAY`, the
//! swaps). An operand form the address engine lacks counts under the A unit ([`ADDRESS`]); the decoder's own refusal
//! under [`DECODER`].

use ngfxe_cpu_c55x::unit::UNITS;
use ngfxe_isa_c55x::field::{Kind, kind_of, letters};
use ngfxe_isa_c55x::table::{Flow, ROWS};

/// The D unit's name in [`UNITS`].
pub const D: &str = UNITS[0];
/// The A unit's.
pub const A: &str = UNITS[1];
/// The P unit's.
pub const P: &str = UNITS[2];
/// An operand form of the address engine.
pub const ADDRESS: &str = UNITS[1];
/// The decoder (`ngfxe-isa-c55x`), when it refuses a revision-2 row as a Lead3 stop row.
pub const DECODER: &str = "the decoder";

/// The mnemonics whose rows compute (the D unit's), generic registers and memory alike.
const COMPUTE: &[&str] = &[
    "ADD",
    "SUB",
    "AND",
    "OR",
    "XOR",
    "MAX",
    "MIN",
    "ABS",
    "NEG",
    "NOT",
    "SFTS",
    "SFTSC",
    "SFTL",
    "SFTCC",
    "ROL",
    "ROR",
    "CMP",
    "CMPU",
    "CMPAND",
    "CMPANDU",
    "CMPOR",
    "CMPORU",
    "BFXTR",
    "BFXPA",
    "EXP",
    "MANT",
    "SAT",
    "SATR",
    "ROUND",
    "BCNT",
    "SUBC",
    "ADDSUB",
    "SUBADD",
    "ADDSUBCC",
    "ADDSUB2CC",
    "ADDV",
    "ADDRV",
];

/// The mnemonics of the repeats (the P unit's).
const REPEATS: &[&str] = &["RPT", "RPTB", "RPTBLOCAL", "RPTCC", "RPTADD", "RPTSUB"];

/// The first word of a row's syntax, its optional mnemonic flags dropped (`MPY[r:R][g:40]` is `MPY`).
fn mnemonic(syntax: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in syntax.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ' ' if depth == 0 => break,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The unit package row `row` (index in [`ROWS`]) falls to.
#[must_use]
pub fn prospective(row: usize) -> &'static str {
    let r = &ROWS[row];
    let m = mnemonic(r.syntax);
    if r.flow != Flow::Seq || REPEATS.contains(&m.as_str()) || m == "NOP" || m == "NOP_16" || r.syntax.contains(", ST")
    {
        return P;
    }
    let (ls, n) = letters(r);
    if ls[..n].iter().any(|&l| kind_of(l) == Some(Kind::Acc)) {
        return D;
    }
    if COMPUTE.contains(&m.as_str()) || m.starts_with("MPY") || m.starts_with("MAC") || m.starts_with("MAS") {
        return D;
    }
    if m.starts_with("SQ") || m == "LMS" || m.starts_with("FIRS") || m.ends_with("DIFF") || m == "ABDST" {
        return D;
    }
    A
}
