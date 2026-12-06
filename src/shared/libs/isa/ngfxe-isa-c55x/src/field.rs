// SPDX-License-Identifier: MPL-2.0

//! This crate's field alphabet: one letter per operand-field kind, so that a row's pattern names each field without
//! the manual's ambiguities, and the extraction of a field from an opcode.
//!
//! The kinds and their encodings are SPRU374G Table 6-2's ("Instruction Set Opcode Symbols and Abbreviations",
//! pp. 6-15 to 6-23); where one of the manual's letters stands for two fields in one row (`SS … SS`, `DD … DD`,
//! `uu`), the second field has a letter of its own here, and a two-bit field the manual defines bit by bit (`tt`,
//! `vv`) is two one-bit fields.

use crate::table::Row;

/// What a field holds, and so how the disassembler prints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A condition, seven bits (`CCC CCCC`, Table 6-2).
    Cond,
    /// A relational operator, two bits (`cc`: `==`, `<`, `>=`, `!=`).
    Relop,
    /// An unsigned constant (`k…k`).
    Unsigned,
    /// A signed constant (`K…K`).
    Signed,
    /// A signed program offset relative to the next instruction (`L…L`).
    RelSigned,
    /// An unsigned program offset relative to the next instruction (`l…l`).
    RelUnsigned,
    /// An absolute program (or, for `P8`, data) address (`P…P`).
    AbsProgram,
    /// An absolute 16-bit data address (`D16` of `AMOV D16, TAx`), printed as the manual writes it, a constant
    /// (`AMOV #FFFFh, T1`, SPRU374G p. 5-71).
    AbsData,
    /// An accumulator, auxiliary or temporary register, four bits (`FSSS`/`FDDD`).
    Reg,
    /// An accumulator or extended register, four bits (`XSSS`/`XDDD`).
    XReg,
    /// An accumulator, two bits (`SS`/`DD`).
    Acc,
    /// A temporary register, two bits (`ss`/`dd`).
    Temp,
    /// A single memory operand: Smem, Lmem or Baddr, eight bits (`AAAA AAAI`), perhaps with an extension.
    Mem,
    /// A dual-AR operand, six bits (`XXX MMM` or `YYY MMM`).
    DualMem,
    /// A coefficient operand, two bits (`mm`).
    CoefMem,
    /// A test-control bit: 0 = TC1, 1 = TC2 (`t`, and each bit of `tt`).
    Tc,
    /// A rotate's bit: 0 = CARRY, 1 = TC2 (each bit of `vv`).
    BitSel,
    /// A transition register: 0 = TRN0, 1 = TRN1 (`r`).
    Trn,
    /// A one-bit option: `uns`/`U` (`u`), T3 update (`U`), rounding (`%`), `40` (`g`).
    Flag,
    /// A six-bit signed shift, -32 to +31 (`SHIFTW`).
    ShiftW,
    /// A four-bit unsigned shift count, 0 to 15 (Table 6-2's four-bit shift field).
    ShiftCount,
    /// A swap code, six bits (`kk kkkk` of `SWAP`).
    Swap,
    /// Bits the decoder ignores (`x`, `n`).
    Ignored,
}

/// One letter of the alphabet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Letter {
    /// The letter.
    pub ch: u8,
    /// Its kind.
    pub kind: Kind,
    /// What it is, and the manual's letters for it.
    pub what: &'static str,
}

/// The alphabet. Besides these, a pattern holds `0`, `1`, `E` (the parallel-enable bit) and spaces between bytes.
pub const ALPHABET: &[Letter] = &[
    letter(b'x', Kind::Ignored, "reserved, ignored (x, n)"),
    letter(b'C', Kind::Cond, "condition (CCCCCCC)"),
    letter(b'R', Kind::Relop, "relational operator (cc)"),
    letter(b'k', Kind::Unsigned, "unsigned constant (k4, k5, k7, k8, k9, k12, k16)"),
    letter(b'K', Kind::Signed, "signed constant (K8, K16)"),
    letter(b'L', Kind::RelSigned, "signed program offset (L7, L8, L16)"),
    letter(b'l', Kind::RelUnsigned, "unsigned program offset (l4, pmad)"),
    letter(b'P', Kind::AbsProgram, "absolute address (P24, P8)"),
    letter(b'A', Kind::AbsData, "absolute data address (D16)"),
    letter(b'S', Kind::Reg, "source register (FSSS)"),
    letter(b'D', Kind::Reg, "destination register (FDDD)"),
    letter(b'X', Kind::XReg, "extended source register (XSSS)"),
    letter(b'Y', Kind::XReg, "extended destination register (XDDD)"),
    letter(b's', Kind::Acc, "source accumulator (SS, the first)"),
    letter(b'd', Kind::Acc, "destination accumulator (DD, the first)"),
    letter(b'a', Kind::Acc, "source accumulator (SS, the second)"),
    letter(b'b', Kind::Acc, "destination accumulator (DD, the second)"),
    letter(b't', Kind::Temp, "source temporary register (ss)"),
    letter(b'T', Kind::Temp, "destination temporary register (dd)"),
    letter(b'M', Kind::Mem, "Smem, Lmem or Baddr (AAAAAAAI)"),
    letter(b'm', Kind::DualMem, "Xmem (XXXMMM)"),
    letter(b'n', Kind::DualMem, "Ymem (YYYMMM)"),
    letter(b'c', Kind::CoefMem, "Cmem (mm)"),
    letter(b'q', Kind::Tc, "TCx (t; bit 0 of tt)"),
    letter(b'p', Kind::Tc, "TCy (bit 1 of tt)"),
    letter(b'o', Kind::BitSel, "BitOut (bit 0 of vv)"),
    letter(b'i', Kind::BitSel, "BitIn (bit 1 of vv)"),
    letter(b'u', Kind::Flag, "uns / U (u, the first)"),
    letter(b'w', Kind::Flag, "uns (u, the second)"),
    letter(b'U', Kind::Flag, "T3 = (U)"),
    letter(b'r', Kind::Flag, "rounding (%)"),
    letter(b'g', Kind::Flag, "40 (g)"),
    letter(b'j', Kind::Trn, "TRNx (r)"),
    letter(b'h', Kind::ShiftW, "SHIFTW"),
    letter(b'f', Kind::ShiftCount, "the four-bit shift count"),
    letter(b'z', Kind::Swap, "swap code (kkkkkk of SWAP)"),
];

const fn letter(ch: u8, kind: Kind, what: &'static str) -> Letter {
    Letter { ch, kind, what }
}

/// Whether `c` is a letter of [`ALPHABET`] (usable in a `const` context).
#[must_use]
pub const fn is_field_letter(c: u8) -> bool {
    let mut i = 0;
    while i < ALPHABET.len() {
        if ALPHABET[i].ch == c {
            return true;
        }
        i += 1;
    }
    false
}

/// The kind of letter `c`, if it is one.
#[must_use]
pub fn kind_of(c: u8) -> Option<Kind> {
    ALPHABET.iter().find(|l| l.ch == c).map(|l| l.kind)
}

/// Field `letter` of `row` in the opcode word `word` (the opcode's first byte in bits 63..56): its value and its
/// width in bits, the letter's bits concatenated most significant first; `None` if the row has no such field.
#[must_use]
pub fn extract(row: &Row, word: u64, letter: u8) -> Option<(u32, u8)> {
    let mut v: u32 = 0;
    let mut width: u8 = 0;
    let mut bit: u32 = 0;
    for c in row.bits.bytes() {
        if c == b' ' {
            continue;
        }
        if c == letter {
            let b = (word >> (63 - bit)) & 1;
            v = (v << 1) | b as u32;
            width += 1;
        }
        bit += 1;
    }
    (width > 0).then_some((v, width))
}

/// The bit positions (counted from bit 63 down) of field `letter` in `row`, most significant first (usable in a
/// `const` context: the core builds its per-row field table from it when it is built).
#[must_use]
pub const fn positions(row: &Row, letter: u8) -> ([u8; 32], u8) {
    let bits = row.bits.as_bytes();
    let mut out = [0u8; 32];
    let mut n = 0u8;
    let mut bit: u8 = 0;
    let mut i = 0;
    while i < bits.len() {
        let c = bits[i];
        i += 1;
        if c == b' ' {
            continue;
        }
        if c == letter && (n as usize) < out.len() {
            out[n as usize] = bit;
            n += 1;
        }
        bit += 1;
    }
    (out, n)
}

/// Whether `c` in a row's pattern names a field: not a fixed bit, the parallel-enable bit, an ignored bit or a space.
const fn names_a_field(c: u8) -> bool {
    !matches!(c, b' ' | b'0' | b'1' | b'E' | b'x')
}

/// The field letters a row has, each once, in the order they first appear (usable in a `const` context, as
/// [`positions`]).
#[must_use]
pub const fn letters(row: &Row) -> ([u8; 16], usize) {
    let bits = row.bits.as_bytes();
    let mut out = [0u8; 16];
    let mut n = 0;
    let mut i = 0;
    while i < bits.len() {
        let c = bits[i];
        i += 1;
        if !names_a_field(c) {
            continue;
        }
        let mut seen = false;
        let mut j = 0;
        while j < n {
            seen |= out[j] == c;
            j += 1;
        }
        if !seen && n < out.len() {
            out[n] = c;
            n += 1;
        }
    }
    (out, n)
}

/// Sign-extends the low `width` bits of `v`.
#[must_use]
pub const fn sext(v: u32, width: u8) -> i32 {
    if width == 0 || width >= 32 {
        return v as i32;
    }
    let shift = 32 - width as u32;
    ((v << shift) as i32) >> shift
}
