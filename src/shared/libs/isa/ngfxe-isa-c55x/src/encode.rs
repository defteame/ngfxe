// SPDX-License-Identifier: MPL-2.0

//! The encoder: bytes from a row and its field values, for the table's round trips and for synthetic fixtures
//! (tests build their instruction streams with it, never from firmware bytes).

use crate::field;
use crate::operand::mem_ext;
use crate::table::{Qual, ROWS};

/// The most bytes an encoding takes (as [`crate::decode::MAX_LEN`]).
pub const MAX_BYTES: usize = crate::decode::MAX_LEN;

/// An encoded instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoded {
    bytes: [u8; MAX_BYTES],
    len: u8,
}

impl Encoded {
    /// The bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }

    /// An encoding of `bytes` (at most [`MAX_BYTES`]; the rest dropped): a soft-dual packet's
    /// ([`crate::soft_dual`]).
    #[must_use]
    pub(crate) fn from_bytes(bytes: &[u8]) -> Encoded {
        let n = bytes.len().min(MAX_BYTES);
        let mut out = Encoded {
            bytes: [0; MAX_BYTES],
            len: n as u8,
        };
        out.bytes[..n].copy_from_slice(&bytes[..n]);
        out
    }
}

/// Why a row and its fields do not encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// No such row.
    NoRow(usize),
    /// No row has this pattern ([`encode_bits`]).
    NoPattern,
    /// The row has no field with this letter.
    NoField(u8),
    /// The value does not fit the field's width.
    TooWide(u8),
    /// The memory operand needs an extension of this many bytes and none (or one of another size) was given.
    Extension(u8),
    /// A qualifier twice, or more than [`crate::decode::MAX_QUALS`].
    Qualifiers,
}

/// Encodes row `row` with `fields` (letter, value; letters absent from the list are 0, `x` bits are 0), the parallel
/// bit `parallel`, the memory operand's extension `ext` (its value, if the operand needs one) and the qualifiers
/// `quals`, in that order.
///
/// # Errors
/// [`EncodeError`] when the row, a field, a width, the extension or the qualifiers do not fit.
pub fn encode(
    row: usize,
    fields: &[(u8, u32)],
    parallel: bool,
    ext: Option<u32>,
    quals: &[Qual],
) -> Result<Encoded, EncodeError> {
    let r = ROWS.get(row).ok_or(EncodeError::NoRow(row))?;
    let mut word = r.value;
    for &(letter, v) in fields {
        let (pos, n) = field::positions(r, letter);
        if n == 0 {
            return Err(EncodeError::NoField(letter));
        }
        if n < 32 && v >> n != 0 {
            return Err(EncodeError::TooWide(letter));
        }
        for i in 0..n {
            let bit = (v >> (n - 1 - i)) & 1;
            let at = 63 - u32::from(pos[i as usize]);
            word |= u64::from(bit) << at;
        }
    }
    if parallel {
        match r.e_bit {
            Some(b) => word |= 1 << (63 - u32::from(b)),
            None => return Err(EncodeError::NoField(b'E')),
        }
    }
    let mut out = Encoded {
        bytes: [0; MAX_BYTES],
        len: r.len,
    };
    out.bytes[..8].copy_from_slice(&word.to_be_bytes());
    for b in &mut out.bytes[r.len as usize..] {
        *b = 0;
    }
    let need = r.mem.map_or(0, |m| mem_ext(out.bytes[m as usize]));
    match (need, ext) {
        (0, None) => {}
        (2, Some(v)) if v <= 0xFFFF => {
            let at = out.len as usize;
            out.bytes[at..at + 2].copy_from_slice(&(v as u16).to_be_bytes());
            out.len += 2;
        }
        (3, Some(v)) if v <= 0x7F_FFFF => {
            let at = out.len as usize;
            out.bytes[at..at + 3].copy_from_slice(&v.to_be_bytes()[1..]);
            out.len += 3;
        }
        _ => return Err(EncodeError::Extension(need)),
    }
    if quals.len() > crate::decode::MAX_QUALS {
        return Err(EncodeError::Qualifiers);
    }
    for (i, q) in quals.iter().enumerate() {
        if quals[..i].contains(q) {
            return Err(EncodeError::Qualifiers);
        }
        let at = out.len as usize;
        out.bytes[at] = q.byte();
        out.len += 1;
    }
    Ok(out)
}

/// The index in [`ROWS`] of the first row with this pattern (tests name rows by their bits).
#[must_use]
pub fn row_of(bits: &str) -> Option<usize> {
    ROWS.iter().position(|r| r.bits == bits)
}

/// [`encode`] of the row with pattern `bits` ([`row_of`]): how tests and fixtures name a row.
///
/// # Errors
/// [`EncodeError::NoPattern`] when no row has the pattern, else [`encode`]'s.
pub fn encode_bits(
    bits: &str,
    fields: &[(u8, u32)],
    parallel: bool,
    ext: Option<u32>,
    quals: &[Qual],
) -> Result<Encoded, EncodeError> {
    encode(
        row_of(bits).ok_or(EncodeError::NoPattern)?,
        fields,
        parallel,
        ext,
        quals,
    )
}
