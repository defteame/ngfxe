// SPDX-License-Identifier: MPL-2.0

//! Reading a Table 6-1 pattern into fixed bits and fields — this crate's own rule over SPRU375G Table 6-2's
//! symbols (pp. 6-16..6-24).
//!
//! The rule, left to right over the pattern with the spaces removed (every field is contiguous there):
//!
//! 1. `0`/`1` are fixed bits; `x` and `n` ("reserved bit", Table 6-2) are don't-care bits: they decode to the same
//!    row whatever their value, and the encoder writes 0 [S: the table marks them reserved, not fixed].
//! 2. The multi-letter symbols come first: `SHIFTW` (6), `SHFT` (4), `AAAAAAAI` (the addressing byte, 8),
//!    `XXXMMMYYYMMM` (Xmem register and modifier, Ymem register and modifier), `F`+`SSS`/`DDD` (4) and
//!    `X`+`SSS`/`DDD` (4).
//! 3. Any other run of one letter is one field, except that a run of `S` stops where `SHIFTW` or `SHFT` begins, and
//!    `DDDD` is two `DD` fields (the dual-destination rows, e.g. `uuDDDDg%`, where the syntax names ACx then ACy)
//!    while sixteen `D`s are one absolute data address.
//!
//! Field positions count from the most significant bit of the first byte (position 0).

use alloc::vec::Vec;

use crate::shared::Sym;

/// One field: its symbol, its first bit (0 = the first byte's most significant bit) and its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    /// The symbol.
    pub sym: Sym,
    /// The first bit.
    pub pos: u8,
    /// The width in bits.
    pub width: u8,
}

/// A pattern read: its length, its fixed bits and its fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The opcode's length in bytes (the addressing extension excluded).
    pub len: u8,
    /// The fixed-bit mask, right-aligned over `len * 8` bits.
    pub mask: u64,
    /// The fixed bits' values under `mask`.
    pub value: u64,
    /// The fields, in pattern order.
    pub fields: Vec<FieldSpec>,
}

impl Layout {
    /// The number of fixed bits (a row with more is more specific).
    #[must_use]
    pub fn fixed_bits(&self) -> u32 {
        self.mask.count_ones()
    }

    /// The field with symbol `sym`, the `nth` of them (0-based).
    #[must_use]
    pub fn field(&self, sym: Sym, nth: usize) -> Option<FieldSpec> {
        self.fields.iter().filter(|f| f.sym == sym).nth(nth).copied()
    }

    /// The addressing byte's field, when the row has one.
    #[must_use]
    pub fn smem(&self) -> Option<FieldSpec> {
        self.field(Sym::Smem, 0)
    }

    /// Does the row carry a parallel enable bit?
    #[must_use]
    pub fn has_e(&self) -> bool {
        self.field(Sym::E, 0).is_some()
    }
}

/// Reads `pat` (the manual's letters, spaces between bytes). Panics on a letter the rule does not know: the table
/// is `const` data, and its test reads every row.
#[must_use]
pub fn layout(pat: &str) -> Layout {
    let s: Vec<u8> = pat.bytes().filter(|b| *b != b' ').collect();
    assert!(
        s.len().is_multiple_of(8) && !s.is_empty() && s.len() <= 40,
        "pattern length: {pat}"
    );
    let mut mask = 0u64;
    let mut value = 0u64;
    let mut fields = Vec::new();
    let mut i = 0usize;
    let push = |fields: &mut Vec<FieldSpec>, sym: Sym, pos: usize, width: usize| {
        fields.push(FieldSpec {
            sym,
            pos: pos as u8,
            width: width as u8,
        });
    };
    while i < s.len() {
        let rest = &s[i..];
        match rest[0] {
            b'0' | b'1' => {
                mask |= 1 << (s.len() - 1 - i);
                if rest[0] == b'1' {
                    value |= 1 << (s.len() - 1 - i);
                }
                i += 1;
                continue;
            }
            b'x' | b'n' => {
                i += 1;
                continue;
            }
            _ => {}
        }
        if rest.starts_with(b"SHIFTW") {
            push(&mut fields, Sym::ShiftW, i, 6);
            i += 6;
            continue;
        }
        if rest.starts_with(b"SHFT") {
            push(&mut fields, Sym::Shift4, i, 4);
            i += 4;
            continue;
        }
        if rest.starts_with(b"AAAAAAAI") {
            push(&mut fields, Sym::Smem, i, 8);
            i += 8;
            continue;
        }
        if rest.starts_with(b"XXXMMMYYYMMM") {
            push(&mut fields, Sym::XAr, i, 3);
            push(&mut fields, Sym::XMod, i + 3, 3);
            push(&mut fields, Sym::YAr, i + 6, 3);
            push(&mut fields, Sym::YMod, i + 9, 3);
            i += 12;
            continue;
        }
        if rest.len() >= 4 && (rest[0] == b'F' || rest[0] == b'X') {
            let tail = &rest[1..4];
            let sym = match (rest[0], tail) {
                (b'F', b"SSS") => Some(Sym::Fsss),
                (b'F', b"DDD") => Some(Sym::Fddd),
                (b'X', b"SSS") => Some(Sym::Xsss),
                (b'X', b"DDD") => Some(Sym::Xddd),
                _ => None,
            };
            if let Some(sym) = sym {
                push(&mut fields, sym, i, 4);
                i += 4;
                continue;
            }
        }
        let c = rest[0];
        let mut n = 1;
        while n < rest.len()
            && rest[n] == c
            && !(c == b'S' && (rest[n..].starts_with(b"SHIFTW") || rest[n..].starts_with(b"SHFT")))
        {
            n += 1;
        }
        match (c, n) {
            (b'D', 16) => push(&mut fields, Sym::DAbs, i, 16),
            (b'D', 4) => {
                push(&mut fields, Sym::AccDst, i, 2);
                push(&mut fields, Sym::AccDst, i + 2, 2);
            }
            (b'D', 2) => push(&mut fields, Sym::AccDst, i, 2),
            (b'S', 2) => push(&mut fields, Sym::AccSrc, i, 2),
            (b'd', 2) => push(&mut fields, Sym::TDst, i, 2),
            (b's', 2) => push(&mut fields, Sym::TSrc, i, 2),
            (b'C', 7) => push(&mut fields, Sym::Cond, i, 7),
            (b'c', 2) => push(&mut fields, Sym::Relop, i, 2),
            (b'm', 2) => push(&mut fields, Sym::Cmem, i, 2),
            (b'v', 2) => push(&mut fields, Sym::Vv, i, 2),
            (b'k', _) => push(&mut fields, Sym::KUns, i, n),
            (b'K', _) => push(&mut fields, Sym::KSig, i, n),
            (b'l', _) => push(&mut fields, Sym::LUns, i, n),
            (b'L', _) => push(&mut fields, Sym::LSig, i, n),
            (b'P', _) => push(&mut fields, Sym::PAbs, i, n),
            (b'E', 1) => push(&mut fields, Sym::E, i, 1),
            (b'%', 1) => push(&mut fields, Sym::Rnd, i, 1),
            (b'g', 1) => push(&mut fields, Sym::M40, i, 1),
            (b'U', 1) => push(&mut fields, Sym::T3, i, 1),
            (b'r', 1) => push(&mut fields, Sym::Trn, i, 1),
            (b'u', 1 | 2) => push(&mut fields, Sym::Uns, i, n),
            (b't', 1 | 2) => push(&mut fields, Sym::Tc, i, n),
            _ => panic!("pattern {pat}: no rule for {n} x '{}'", char::from(c)),
        }
        i += n;
    }
    Layout {
        len: (s.len() / 8) as u8,
        mask,
        value,
        fields,
    }
}

/// The length of the addressing-mode extension an addressing byte (`AAAA AAAI`) implies, in bytes (Table 6-2
/// p. 6-16; SPRU375G §3.2, §3.4: `*abs16(#k16)`, `*port(#k16)`, `*ARn(#K16)`, `*+ARn(#K16)`, `*CDP(#K16)` and
/// `*+CDP(#K16)` carry 2 bytes, `*(#k23)` carries 3). The status bit ARMS never changes it: its short-offset forms
/// replace codes that carry no extension.
#[must_use]
pub const fn smem_ext_len(a: u8) -> u8 {
    if a & 1 == 0 {
        return 0; // @dma
    }
    let group = a >> 5; // PPP
    let b4 = (a >> 4) & 1;
    let mmm = (a >> 1) & 7;
    if b4 == 0 {
        // *ARn modes: 110 *ARn(#K16), 111 *+ARn(#K16)
        if mmm >= 6 { 2 } else { 0 }
    } else if mmm == 0 {
        // the absolute and CDP group, PPP selects
        match group {
            0b000 => 2,         // *abs16(#k16)
            0b001 => 3,         // *(#k23)
            0b010 => 2,         // *port(#k16)
            0b110 | 0b111 => 2, // *CDP(#K16), *+CDP(#K16)
            _ => 0,             // *CDP, *CDP+, *CDP-
        }
    } else {
        0
    }
}
