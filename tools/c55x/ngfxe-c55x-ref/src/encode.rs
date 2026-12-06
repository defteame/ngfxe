// SPDX-License-Identifier: MPL-2.0

//! An encoder for tests and generators: a row and its field values to bytes. Don't-care bits (`x`, `n`) are written
//! as 0; the addressing extension follows the opcode when the addressing byte asks for one.

use alloc::vec::Vec;

use crate::decode::Decoder;
use crate::pattern::smem_ext_len;
use crate::shared::{RawInsn, Sym};

/// Why a row and values do not encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// Not a Table 6-1 row, nor a delta row of the decoder's page model.
    NoSuchRow(u16),
    /// The wrong number of values for the row's fields.
    FieldCount {
        /// Expected (the layout's fields, plus one when the addressing byte implies an extension).
        want: usize,
        /// Given.
        got: usize,
    },
    /// A value does not fit its field.
    TooWide {
        /// The field.
        sym: Sym,
        /// The value.
        value: u32,
    },
}

/// Encodes row `id` with `values` (one per field in pattern order, then the extension's value when the addressing
/// byte implies one).
///
/// # Errors
/// When the row does not exist, the count of values is wrong, or a value is wider than its field.
pub fn encode(dec: &Decoder, id: u16, values: &[u32]) -> Result<Vec<u8>, EncodeError> {
    if !dec.has_row(id) {
        return Err(EncodeError::NoSuchRow(id));
    }
    let l = dec.layout(id);
    let mut word = l.value;
    let total = u32::from(l.len) * 8;
    let mut ext_len = 0u8;
    for (i, f) in l.fields.iter().enumerate() {
        let Some(&v) = values.get(i) else {
            return Err(EncodeError::FieldCount {
                want: l.fields.len(),
                got: values.len(),
            });
        };
        if u64::from(v) >> f.width != 0 {
            return Err(EncodeError::TooWide { sym: f.sym, value: v });
        }
        let shift = total - u32::from(f.pos) - u32::from(f.width);
        word |= u64::from(v) << shift;
        if f.sym == Sym::Smem {
            ext_len = smem_ext_len(v as u8);
        }
    }
    let want = l.fields.len() + usize::from(ext_len > 0);
    if values.len() != want {
        return Err(EncodeError::FieldCount {
            want,
            got: values.len(),
        });
    }
    let mut out: Vec<u8> = (0..l.len).rev().map(|i| (word >> (u32::from(i) * 8)) as u8).collect();
    if ext_len > 0 {
        let v = values[l.fields.len()];
        if u64::from(v) >> (u32::from(ext_len) * 8) != 0 {
            let sym = if ext_len == 2 { Sym::Ext16 } else { Sym::Ext24 };
            return Err(EncodeError::TooWide { sym, value: v });
        }
        out.extend((0..ext_len).rev().map(|i| (v >> (u32::from(i) * 8)) as u8));
    }
    Ok(out)
}

/// Re-encodes a decoded instruction from its row and raw fields.
///
/// # Errors
/// As [`encode`]; a decoded instruction always re-encodes.
pub fn reencode(dec: &Decoder, insn: &RawInsn) -> Result<Vec<u8>, EncodeError> {
    let values: Vec<u32> = insn.fields.as_slice().iter().map(|(_, v)| *v).collect();
    encode(dec, insn.row.0, &values)
}

/// A soft-dual packet in the delta register's layout (`L3-SD-LAYOUT`) from its members as revision 2 writes them
/// (each an opcode byte `1ooo oooo`, an operand byte of no extension, and the bytes after it):
///
/// - a memory second (`L3-SD-MEM`): `xy` the Xmem's and the Ymem's (AR, MMM), which stand for both operand bytes:
///   `1000 1ooo`, `XXXMMMYY`, `YMMM oooo` (the first opcode's bits 6-4 and 3-0), the second's opcode byte, the first's
///   bytes after its operand byte, the second's;
/// - a MAR second (`L3-SD-MAR`, `xy` = `None`): `second` is a `mar()` row, `0001 010E`, its byte 1, `FDDD cccc`: `1000
///   1ooo`, the first's operand byte, `FDDD oooo`, `0001 cccc`, the first's bytes after its operand byte, the MAR's byte
///   1.
///
/// Neither member's validity is checked: the bytes are what the layout makes of them.
///
/// # Panics
/// When a member is shorter than its opcode and operand bytes (a MAR second: than three bytes).
#[must_use]
pub fn soft_dual(first: &[u8], second: &[u8], xy: Option<((u8, u8), (u8, u8))>) -> Vec<u8> {
    let op1 = first[0];
    let head = 0x88 | ((op1 >> 4) & 7);
    let mut out = match xy {
        Some(((xa, xm), (ya, ym))) => alloc::vec![
            head,
            (xa & 7) << 5 | (xm & 7) << 2 | (ya & 7) >> 1,
            (ya & 1) << 7 | (ym & 7) << 4 | (op1 & 0x0F),
            second[0],
        ],
        None => alloc::vec![
            head,
            first[1],
            (second[2] & 0xF0) | (op1 & 0x0F),
            0x10 | (second[2] & 0x0F)
        ],
    };
    out.extend_from_slice(&first[2..]);
    match xy {
        Some(_) => out.extend_from_slice(&second[2..]),
        None => out.push(second[1]),
    }
    out
}
