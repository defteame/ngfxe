// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets of the Lead3 and of a revision-2 core: two instructions in one encoding under the heads
//! `0x8A`–`0x8F`, run as a parallel pair (the delta register's `L3-SD-FAMILY`, `R2-SOFT-DUAL`, `L3-SD-LAYOUT`,
//! `L3-SD-MEM`, `L3-SD-MAR`, `L3-SD-UNDECIDED`).
//!
//! SPRU374G §2.4 pairs two instructions with memory operands, which have no parallel-enable bit, by "soft-dual
//! parallelism" when both operands are dual AR indirect (Xmem, Ymem), and §2.4.1 pairs the MAR instructions (`AADD`,
//! `AMOV`, `ASUB` of `TAx, TAy` and `k8, TAx`) with any memory instruction, not limited to Xmem/Ymem; Table 6-1 gives
//! neither an opcode \[C\]. US 6,658,578 FIG. 47 lays the soft-dual class out as a 5-bit tag `10001`, the first opcode's
//! bits 6-4, the merged Xmem/Ymem field where a dual instruction keeps it, the first opcode's bits 3-0 (the first
//! opcode's most significant bit dropped, memory instructions lying in `80h`–`FFh`) \[R\]. The firmware decides the
//! rest \[D\]:
//!
//! | Byte | Holds |
//! |---|---|
//! | 0 | `1000 1` and the first opcode's bits 6-4 (`8A`–`8C` a two-byte first instruction, `A0h`–`CFh`; `8D`–`8E` a three-byte one, `D0h`–`EFh`; `8F` a four-byte one, `F0h`–`FFh`) |
//! | 1 | a memory second: `XXXMMMYY`, the Xmem and the Ymem's register's high bits; a MAR second: the first instruction's own operand byte, whole |
//! | 2 | bits 7-4: the Ymem's register's low bit and its `MMM` (a memory second), or the MAR's `FDDD` (a MAR second); bits 3-0: the first opcode's bits 3-0 |
//! | 3 | the second's opcode byte: `A0h`–`FFh` a memory instruction, `0001 cccc` a MAR one (`cccc` its code nibble in Table 6-1) |
//! | 4… | the first instruction's bytes after its operand byte, then the second's (a MAR's byte 1) |
//!
//! The packet is the two instructions' own lengths summed and never more than six bytes (SPRU374G §2.2). The drawing
//! puts the first's bytes before the second opcode; the firmware puts the second opcode first (`L3-SD-LAYOUT`: read in
//! the drawing's order most 8D and every 8F packet of the six builds would have no memory instruction as its second).
//!
//! A packet decodes to its two [`Member`]s, each its row's revision-2 encoding: a memory member's operand byte is a
//! placeholder ([`placeholder`]), the AR-indirect `AAAA AAAI` byte that reads as the dual operand in DSP mode, with the
//! dual code alongside ([`Member::dual`]), which the core reads instead (a dual operand's modifiers do not
//! change with ARMS); a MAR second is `0001 0100`, its byte 1, `FDDD cccc`. What the register leaves undecided
//! (`L3-SD-UNDECIDED`: a second opcode outside the two classes, a MAR code no row has, a member with no row, a listed
//! stop, an excluded or branching member, a packet over six bytes) is no packet: the head decodes as
//! [`Unknown::Head`], as do `0x88`/`0x89` (`L3-SD-88`).

use crate::decode::{Form, Insn, Rows, Unknown, decode_with};
use crate::encode::Encoded;
use crate::operand::mem_ext;
use crate::table::{Cite, Flow, Role};

/// The most bytes a packet takes (SPRU374G §2.2: a parallel pair is at most six bytes) \[C\].
pub const MAX_PACKET: usize = 6;

/// Which instruction the packet's second is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// A memory instruction (`A0h`–`FFh`): the first's operand an Xmem, the second's a Ymem (`L3-SD-MEM`).
    Memory,
    /// A MAR instruction (`10h`–`1Fh`): the first keeps its operand byte whole (`L3-SD-MAR`).
    Mar,
}

/// One instruction of a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Member {
    /// Its row's encoding as revision 2 writes it (a memory member's operand byte the [`placeholder`] of its dual
    /// operand), decoded; its length is the row's.
    pub insn: Insn,
    /// Its dual AR operand (`XXXMMM` or `YYYMMM`), which stands for its operand byte, if it has one.
    pub dual: Option<u8>,
}

/// A soft-dual packet decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoftDual {
    /// The class.
    pub class: Class,
    /// The first instruction: the Xmem's (a memory second) or the whole operand byte's (a MAR second).
    pub first: Member,
    /// The second instruction: the Ymem's, or the MAR.
    pub second: Member,
    /// The packet's length in bytes (4 to [`MAX_PACKET`]).
    pub len: u8,
}

/// The dual operand's modifier `MMM` as the single operand's modifier code (bits 4-1 of `PPP m mmm1`) that reads alike
/// in DSP mode (ARMS = 0): `*ARn`, `*ARn+`, `*ARn-`, `*(ARn + T0)`, `*(ARn + T1)`, `*(ARn - T0)`, `*(ARn - T1)`,
/// `*ARn(T0)` (SPRU374G Table 6-2) \[C\].
const SINGLE_CODE: [u8; 8] = [0b0000, 0b0001, 0b0010, 0b0011, 0b1001, 0b0100, 0b1010, 0b0101];

/// The operand byte that stands for dual operand `code` (`XXXMMM`/`YYYMMM`) in a member's revision-2 encoding: the
/// AR-indirect single operand with the same register and the modifier that reads alike in DSP mode. The core forms the
/// address from the dual code itself ([`Member::dual`]); the byte serves the row's decode and the disassembly.
#[must_use]
pub const fn placeholder(code: u8) -> u8 {
    let ar = (code >> 3) & 7;
    (ar << 5) | (SINGLE_CODE[(code & 7) as usize] << 1) | 1
}

/// The patterns (a row's `bits`) of the rows a memory-class member may not be (`L3-SD-UNDECIDED` (5)): SPRU374G §2.4's
/// byte loads and stores and read-modify-write bit instructions, `DELAY` (p. 5-150) and `MACM[R]Z` (p. 5-177) \[C\];
/// the register-bit (Baddr) rows, the stack rows with a memory operand and the memory-to-memory Cmem moves \[S: US
/// 6,658,578 Tables 43-44 put their address-generator classes outside the soft-dual subset, and no build pairs them\].
/// The decoder refuses them as members; the table's tests hold each to one row.
pub const MEMORY_EXCLUDED: &[&str] = &[
    // the byte loads and stores
    "11011111 MMMMMMMM DDDD000u",
    "11011111 MMMMMMMM DDDD001u",
    "11100001 MMMMMMMM ddhhhhhh",
    "11100010 MMMMMMMM ddhhhhhh",
    "11100101 MMMMMMMM SSSS01x0",
    "11100101 MMMMMMMM SSSS01x1",
    // the bit instructions that read and write their word
    "11100011 MMMMMMMM kkkk000x",
    "11100011 MMMMMMMM kkkk001x",
    "11100011 MMMMMMMM kkkk010x",
    "11100011 MMMMMMMM kkkk011x",
    "11100011 MMMMMMMM kkkk100x",
    "11100011 MMMMMMMM kkkk101x",
    "11100011 MMMMMMMM SSSS1100", // not-a-model-name: an opcode bit pattern
    "11100011 MMMMMMMM SSSS1101", // not-a-model-name: an opcode bit pattern
    "11100011 MMMMMMMM SSSS111x",
    // DELAY, MACM[R]Z
    "10110110 MMMMMMMM",
    "11010000 MMMMMMMM Urddxxcc",
    // the register-bit rows
    "11101100 MMMMMMMM SSSS000x",
    "11101100 MMMMMMMM SSSS001x",
    "11101100 MMMMMMMM SSSS010x",
    "11101100 MMMMMMMM SSSS011x",
    "11101100 MMMMMMMM SSSS100q",
    // the stack rows
    "10110101 MMMMMMMM",
    "10110111 MMMMMMMM",
    "10111000 MMMMMMMM",
    "10111011 MMMMMMMM",
    "11100100 MMMMMMMM SSSSx0xx",
    "11100100 MMMMMMMM DDDDx1xx",
    // the memory-to-memory Cmem moves
    "11101111 MMMMMMMM xxxx00cc",
    "11101111 MMMMMMMM xxxx01cc",
    "11101111 MMMMMMMM xxxx10cc",
    "11101111 MMMMMMMM xxxx11cc",
];

/// The rows a MAR-class first may not be (`L3-SD-UNDECIDED` (6)): `DELAY` and `MACM[R]Z`, whose pages exclude the
/// soft-dual mechanism (SPRU374G pp. 5-150, 5-177) \[C\]. The decoder refuses them as a MAR second's first.
pub const MAR_FIRST_EXCLUDED: &[&str] = &["10110110 MMMMMMMM", "11010000 MMMMMMMM Urddxxcc"];

/// The length of the instruction a memory opcode byte starts (`A0h`–`CFh` 2, `D0h`–`EFh` 3, `F0h`–`FFh` 4), which every
/// Table 6-1 row with its operand in byte 1 keeps \[C: `tests/soft_dual.rs` holds it\].
const fn memory_len(op: u8) -> Option<u8> {
    match op >> 4 {
        0xA..=0xC => Some(2),
        0xD | 0xE => Some(3),
        0xF => Some(4),
        _ => None,
    }
}

/// Decodes one member's revision-2 bytes: its row, known and whole, or `None`. In revision 2's reading a member is a
/// row both readings have, and `store` lets the tools' store of an extended register in (`R2-XA-STORE`).
fn member(bytes: &[u8], len: u8, excluded: &[&str], rows: Rows, store: bool) -> Option<Insn> {
    let i = decode_with(bytes, rows);
    let r = i.row()?;
    let tools = store && matches!(r.cite, Cite::Tools(_));
    if rows == Rows::Rev2 && !tools && decode_with(bytes, Rows::Lead3).form != i.form {
        return None;
    }
    let Form::Known(k) = i.form else { return None };
    let ok = r.role == Role::Insn
        && r.len == len
        && i.len == len
        && k.nquals == 0
        && k.ext_len == 0
        && r.flow == Flow::Seq
        && !excluded.contains(&r.bits);
    ok.then_some(i)
}

/// Decodes the soft-dual packet at the start of `bytes` (a head `0x88`–`0x8F`) in the reading `rows`. Revision 2's
/// packets are laid out as the Lead3's (`R2-SOFT-DUAL`). A member is one there only if its bytes are the same row in
/// both readings, so a row of the Lead3's own is none; before a MAR the first may be the tools' store of an extended
/// register too (`R2-XA-STORE`), as the firmware writes it.
///
/// # Errors
/// The head's [`Unknown`]: [`Unknown::Head`] for a form `L3-SD-UNDECIDED` or `L3-SD-88` leaves undecided,
/// [`Unknown::Truncated`] when the bytes end inside the packet.
pub fn decode(bytes: &[u8], rows: Rows) -> Result<SoftDual, Unknown> {
    let Some(&h) = bytes.first() else {
        return Err(Unknown::Truncated(0));
    };
    let head = Unknown::Head(h);
    if h & 0xF8 != 0x88 {
        return Err(head);
    }
    let op1 = 0x80 | ((h & 7) << 4);
    let len1 = memory_len(op1).ok_or(head)?;
    if bytes.len() < 4 {
        return Err(Unknown::Truncated(h));
    }
    let (b1, b2, op2) = (bytes[1], bytes[2], bytes[3]);
    let op1 = op1 | (b2 & 0x0F);
    let (class, len2) = match op2 {
        0xA0..=0xFF => (Class::Memory, memory_len(op2).ok_or(head)?),
        0x10..=0x1F if op2 & 3 != 3 => (Class::Mar, 3),
        _ => return Err(head),
    };
    let len = len1 + len2;
    if usize::from(len) > MAX_PACKET {
        return Err(head);
    }
    if bytes.len() < usize::from(len) {
        return Err(Unknown::Truncated(h));
    }
    let df1 = &bytes[4..4 + usize::from(len1) - 2];
    let rest = &bytes[4 + usize::from(len1) - 2..usize::from(len)];
    let mut buf = [0u8; 8];
    let (first, second) = match class {
        Class::Memory => {
            let (x, y) = (b1 >> 2, ((b1 & 3) << 4) | (b2 >> 4));
            buf[0] = op1;
            buf[1] = placeholder(x);
            buf[2..usize::from(len1)].copy_from_slice(df1);
            let a = member(&buf[..usize::from(len1)], len1, MEMORY_EXCLUDED, rows, false).ok_or(head)?;
            buf = [0u8; 8];
            buf[0] = op2;
            buf[1] = placeholder(y);
            buf[2..usize::from(len2)].copy_from_slice(rest);
            let b = member(&buf[..usize::from(len2)], len2, MEMORY_EXCLUDED, rows, false).ok_or(head)?;
            (Member { insn: a, dual: Some(x) }, Member { insn: b, dual: Some(y) })
        }
        Class::Mar => {
            if mem_ext(b1) != 0 {
                return Err(head);
            }
            buf[0] = op1;
            buf[1] = b1;
            buf[2..usize::from(len1)].copy_from_slice(df1);
            let a = member(&buf[..usize::from(len1)], len1, MAR_FIRST_EXCLUDED, rows, true).ok_or(head)?;
            let mar = [0x14, rest[0], (b2 & 0xF0) | (op2 & 0x0F)];
            let b = member(&mar, 3, &[], rows, false).ok_or(head)?;
            (Member { insn: a, dual: None }, Member { insn: b, dual: None })
        }
    };
    Ok(SoftDual {
        class,
        first,
        second,
        len,
    })
}

/// Why two instructions do not encode as a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketError {
    /// The first is not a memory instruction whose head the tag can carry (`A0h`–`FFh`).
    First,
    /// The second is neither a memory instruction nor a MAR one (a MAR: `0001 0100`, byte 1, `FDDD cccc`).
    Second,
    /// A dual operand code wider than six bits.
    Dual,
    /// The packet would be over six bytes.
    Length,
}

/// Encodes a packet with a memory second from the two instructions' revision-2 encodings (their operand bytes ignored)
/// and the dual operands `x` (the first's) and `y` (the second's). The decoder may still refuse the bytes (an excluded
/// row: `L3-SD-UNDECIDED`); tests check both ways.
///
/// # Errors
/// [`PacketError`] when the shape does not fit.
pub fn encode_memory(first: &Encoded, second: &Encoded, x: u8, y: u8) -> Result<Encoded, PacketError> {
    let (f, s) = (first.bytes(), second.bytes());
    let len1 = f.first().copied().and_then(memory_len).ok_or(PacketError::First)?;
    let len2 = s.first().copied().and_then(memory_len).ok_or(PacketError::Second)?;
    if x > 63 || y > 63 {
        return Err(PacketError::Dual);
    }
    if usize::from(len1) > f.len() || usize::from(len2) > s.len() {
        return Err(PacketError::Length);
    }
    let (op1, op2) = (f[0], s[0]);
    let head = 0x88 | ((op1 >> 4) & 7);
    let b1 = (x << 2) | (y >> 4);
    let b2 = ((y & 0x0F) << 4) | (op1 & 0x0F);
    packet(&[head, b1, b2, op2], &f[2..usize::from(len1)], &s[2..usize::from(len2)])
}

/// Encodes a packet with a MAR second from the first's revision-2 encoding (its operand byte kept) and the MAR's
/// (`0001 010E`, byte 1, `FDDD cccc`).
///
/// # Errors
/// [`PacketError`] when the shape does not fit.
pub fn encode_mar(first: &Encoded, mar: &Encoded) -> Result<Encoded, PacketError> {
    let (f, m) = (first.bytes(), mar.bytes());
    let len1 = f.first().copied().and_then(memory_len).ok_or(PacketError::First)?;
    if m.len() < 3 || m[0] & 0xFE != 0x14 {
        return Err(PacketError::Second);
    }
    if usize::from(len1) > f.len() {
        return Err(PacketError::Length);
    }
    let op1 = f[0];
    let head = 0x88 | ((op1 >> 4) & 7);
    let b2 = (m[2] & 0xF0) | (op1 & 0x0F);
    packet(
        &[head, f[1], b2, 0x10 | (m[2] & 0x0F)],
        &f[2..usize::from(len1)],
        &m[1..2],
    )
}

/// The packet `prefix`, then `a`, then `b`.
fn packet(prefix: &[u8; 4], a: &[u8], b: &[u8]) -> Result<Encoded, PacketError> {
    let n = prefix.len() + a.len() + b.len();
    if n > MAX_PACKET {
        return Err(PacketError::Length);
    }
    let mut out = [0u8; MAX_PACKET];
    out[..4].copy_from_slice(prefix);
    out[4..4 + a.len()].copy_from_slice(a);
    out[4 + a.len()..n].copy_from_slice(b);
    Ok(Encoded::from_bytes(&out[..n]))
}
