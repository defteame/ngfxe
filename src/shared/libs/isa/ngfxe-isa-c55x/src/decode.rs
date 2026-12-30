// SPDX-License-Identifier: MPL-2.0

//! The length engine and decoder: one instruction from a byte string.
//!
//! An instruction is its opcode (1 to 5 bytes, a [`Row`]), then the extension of its single memory operand (0, 2 or 3
//! bytes: [`crate::operand::mem_ext`]), then any qualifier bytes (`0x98 0x99 0x9A 0x9C 0x9D`, and in the Lead3's
//! reading `0x9B`, the hardware extensions' `copr()`: [`crate::copr`]) that follow it. A qualifier is never an
//! instruction of its own and always belongs to the instruction before it (SPRU374G pp. 5-149, 5-161, 5-237, 5-363)
//! \[C\]. The longest is seven bytes before qualifiers: a four-byte opcode with a `*(#k23)` operand (SPRU374G §3.2.2).
//! A parallel pair is two instructions: the second has its parallel-enable bit set ([`Insn::parallel`]) and executes
//! with the one before it. Read so, none of the firmware's reached pairs breaks the pairing rules, and a relative label
//! counts from the pair's end (the delta register's `L3-PAIR-SECOND`, `L3-PAIR-LABELS`). The `0x9E` and `0x9F`
//! `XCC`/`XCCPART` have no enable bit and are seconds all the same: the opcode marks the position
//! ([`Insn::pairs_with_previous`], the register's `L3-XCC-9E` and `L3-XCC-9F`). The decoder returns each instruction on
//! its own, as the processor's decoder takes them one after the other from its window (SPRU374G §2.2: the pair is at
//! most six bytes).
//!
//! Two readings of the rows ([`Rows`], [`decode_with`]): the Lead3's (the default, [`decode`]) takes Table 6-1's rows
//! and the Lead3 rows (the MDP moves and `NOP_16` decode, the six extended-register rows are listed stops); the
//! revision-2 reading takes Table 6-1's rows, the form TI's tools write otherwise ([`Cite::Tools`]) and the Lead3 rows
//! a revision-2 core's code has too ([`Row::is_in`]; the extended-register rows decode). The core's page model picks
//! one (`PageModel::Lead3Mdp`, `PageModel::Rev2`); the manuals' conformance suites run on the revision-2 reading.
//!
//! Unknown is never silent: a first byte no row starts with, a following bit pattern no row of that head assigns, a
//! listed Lead3 form whose decode is unknown ([`crate::table::Role::Stop`]), a qualifier byte where an instruction
//! should start, and bytes that end inside an instruction each decode to an explicit [`Unknown`] carrying the head
//! byte and one byte of length, never a no-op.
//!
//! When two rows match (SPRU374G's reserved `x` bits make three pairs overlap, `crate::table`), the row with more fixed
//! bits wins, and on a tie a Lead3 delta wins over the manual's row \[S\].

use crate::field;
use crate::operand::mem_ext;
use crate::table::{Cite, Qual, ROWS, Role, Row, SOFT_DUAL_ROW};

/// The most bytes one decoded instruction takes: a 7-byte opcode and extension and two qualifiers.
pub const MAX_LEN: usize = 9;

/// How many qualifier bytes one instruction takes at most (distinct ones: `.CR` with `port()`, for example).
pub const MAX_QUALS: usize = 2;

/// The index of a row in [`ROWS`].
pub type RowId = u16;

/// Why no row decodes the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unknown {
    /// No row starts with this byte: SPRU374G leaves it unassigned and no delta assigns it.
    Head(u8),
    /// Rows start with this byte but none matches the bits that follow (an unassigned sub-code).
    Code(u8),
    /// A qualifier byte where an instruction should start.
    StrayQualifier(u8),
    /// The bytes end inside the instruction this head starts.
    Truncated(u8),
    /// A listed Lead3 form whose decode is unknown ([`crate::table::Role::Stop`]): the head and the row.
    Listed(u8, RowId),
}

impl Unknown {
    /// The head byte.
    #[must_use]
    pub const fn head(self) -> u8 {
        match self {
            Unknown::Head(b)
            | Unknown::Code(b)
            | Unknown::StrayQualifier(b)
            | Unknown::Truncated(b)
            | Unknown::Listed(b, _) => b,
        }
    }
}

/// A set of qualifiers, as [`Qual::bit`]s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Quals(pub u8);

impl Quals {
    /// Whether `q` is in the set.
    #[must_use]
    pub const fn has(self, q: Qual) -> bool {
        self.0 & q.bit() != 0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// A decoded instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Known {
    /// Its row.
    pub row: RowId,
    /// The extension of its memory operand, if it has one: 2 bytes (`k16`/`K16`) or 3 (`k23`).
    pub ext_len: u8,
    /// The extension's value (the 3-byte one with its top bit dropped, SPRU374G §3.2.2). Of a soft-dual packet, which
    /// has none, the reading its members have ([`Insn::soft_dual`]): 0 the Lead3's, 1 revision 2's.
    pub ext: u32,
    /// The qualifiers that follow it.
    pub quals: Quals,
    /// How many qualifier bytes (0 to [`MAX_QUALS`]).
    pub nquals: u8,
    /// Whether a second row matched with as many fixed bits (never, `tests/table.rs`).
    pub ambiguous: bool,
}

/// What the bytes decode to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// A row.
    Known(Known),
    /// None.
    Unknown(Unknown),
}

/// One instruction: its length and form, and its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Insn {
    /// Bytes taken: opcode, extension and qualifiers (1 for an unknown).
    pub len: u8,
    /// The form.
    pub form: Form,
    /// The first eight bytes, big-endian (the opcode's first byte in bits 63..56), zero past the input.
    pub word: u64,
}

impl Insn {
    /// The row, if known.
    #[must_use]
    pub fn row(&self) -> Option<&'static Row> {
        match self.form {
            Form::Known(k) => ROWS.get(k.row as usize),
            Form::Unknown(_) => None,
        }
    }

    /// The known form, if any.
    #[must_use]
    pub const fn known(&self) -> Option<Known> {
        match self.form {
            Form::Known(k) => Some(k),
            Form::Unknown(_) => None,
        }
    }

    /// The first byte.
    #[must_use]
    pub const fn head(&self) -> u8 {
        (self.word >> 56) as u8
    }

    /// Field `letter` of the opcode (the alphabet of [`crate::field`]): value and width.
    #[must_use]
    pub fn field(&self, letter: u8) -> Option<(u32, u8)> {
        field::extract(self.row()?, self.word, letter)
    }

    /// Whether the parallel-enable bit is set: this instruction is the second of a parallel pair and executes with
    /// the instruction before it (the delta register's `L3-PAIR-SECOND`).
    #[must_use]
    pub fn parallel(&self) -> bool {
        match self.row().and_then(|r| r.e_bit) {
            Some(bit) => (self.word >> (63 - u32::from(bit))) & 1 == 1,
            None => false,
        }
    }

    /// Whether this instruction is the second of a pair and executes with the instruction before it: its
    /// parallel-enable bit is set ([`Insn::parallel`]), or its opcode marks the position ([`Row::second`]: the `0x9E`
    /// `XCC`/`XCCPART`, which makes that instruction conditional, the delta register's `L3-XCC-9E` \[D\]; the `0x9F`
    /// one, which decides for the bundle after the pair, `L3-XCC-9F` \[D\]).
    #[must_use]
    pub fn pairs_with_previous(&self) -> bool {
        self.parallel() || self.row().is_some_and(|r| r.second)
    }

    /// The soft-dual packet this is, its two instructions decoded ([`crate::soft_dual`], the delta register's
    /// `L3-SD-FAMILY`, `R2-SOFT-DUAL`), if it is one, in the reading it was decoded in.
    #[must_use]
    pub fn soft_dual(&self) -> Option<crate::soft_dual::SoftDual> {
        match self.form {
            Form::Known(k) if k.row == SOFT_DUAL_ROW => {
                let rows = if k.ext == 0 { Rows::Lead3 } else { Rows::Rev2 };
                crate::soft_dual::decode(&self.word.to_be_bytes(), rows).ok()
            }
            _ => None,
        }
    }

    /// The memory operand byte (`AAAA AAAI`), if the row has one.
    #[must_use]
    pub fn mem_byte(&self) -> Option<u8> {
        let m = self.row()?.mem?;
        Some((self.word >> (56 - 8 * u32::from(m))) as u8)
    }

    /// The qualifiers (empty for an unknown).
    #[must_use]
    pub const fn quals(&self) -> Quals {
        match self.form {
            Form::Known(k) => k.quals,
            Form::Unknown(_) => Quals(0),
        }
    }

    /// The static program address this instruction names, if its row has a label field: a signed offset `L`
    /// or an unsigned offset `l` from `next` (the address the offset counts from), or an absolute `P` (24 bits).
    /// For a branch or a call this is its target; for `RPTB`/`RPTBLOCAL`, the end of the loop body.
    #[must_use]
    pub fn label(&self, next: u32) -> Option<u32> {
        let row = self.row()?;
        if let Some((v, w)) = field::extract(row, self.word, b'L') {
            return Some(next.wrapping_add(field::sext(v, w) as u32) & 0x00FF_FFFF);
        }
        if let Some((v, _)) = field::extract(row, self.word, b'l') {
            return Some(next.wrapping_add(v) & 0x00FF_FFFF);
        }
        if row.flow.has_target()
            && let Some((v, _)) = field::extract(row, self.word, b'P')
        {
            return Some(v & 0x00FF_FFFF);
        }
        None
    }
}

/// Whether row `r`'s first byte can be `h`.
const fn head_matches(r: &Row, h: u8) -> bool {
    let m = (r.mask >> 56) as u8;
    let v = (r.value >> 56) as u8;
    h & m == v
}

/// Whether the first-byte index holds row `r`: an instruction or a stop row, never a qualifier (a qualifier is never an
/// instruction of its own) nor the soft-dual packet (its heads decode through [`crate::soft_dual`]).
const fn indexed(r: &Row) -> bool {
    !matches!(r.role, Role::Qualifier(_) | Role::SoftDual)
}

/// How many (head, row) pairs the index holds.
const fn count_index() -> usize {
    let mut n = 0;
    let mut h = 0;
    while h < 256 {
        let mut i = 0;
        while i < ROWS.len() {
            if indexed(&ROWS[i]) && head_matches(&ROWS[i], h as u8) {
                n += 1;
            }
            i += 1;
        }
        h += 1;
    }
    n
}

const INDEX_LEN: usize = count_index();

/// The first-byte index: for each head, the rows that can start with it (instruction and stop rows; never a
/// qualifier), as a range of [`INDEX`]'s second part.
const fn build_index() -> ([(u16, u16); 256], [RowId; INDEX_LEN]) {
    let mut ranges = [(0u16, 0u16); 256];
    let mut order = [0 as RowId; INDEX_LEN];
    let mut n = 0;
    let mut h = 0;
    while h < 256 {
        let start = n;
        let mut i = 0;
        while i < ROWS.len() {
            if indexed(&ROWS[i]) && head_matches(&ROWS[i], h as u8) {
                order[n] = i as RowId;
                n += 1;
            }
            i += 1;
        }
        ranges[h] = (start as u16, (n - start) as u16);
        h += 1;
    }
    (ranges, order)
}

const INDEX: ([(u16, u16); 256], [RowId; INDEX_LEN]) = build_index();

/// The rows whose first byte can be `head`.
#[must_use]
pub fn rows_for(head: u8) -> &'static [RowId] {
    let (start, count) = INDEX.0[head as usize];
    INDEX
        .1
        .get(start as usize..start as usize + count as usize)
        .unwrap_or(&[])
}

fn word_of(bytes: &[u8]) -> u64 {
    let mut w = [0u8; 8];
    let n = bytes.len().min(8);
    w[..n].copy_from_slice(&bytes[..n]);
    u64::from_be_bytes(w)
}

/// Which rows the decoder reads bytes against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rows {
    /// The Lead3's: Table 6-1's rows and the Lead3 rows ([`crate::table::Cite::Delta`]): the MDP moves and `NOP_16`
    /// decode, the six extended-register rows are listed stops ([`Unknown::Listed`]). The firmware's reading, and
    /// [`decode`]'s.
    #[default]
    Lead3,
    /// Revision 2's: Table 6-1's rows, the store of a 23-bit register as TI's tools write it ([`Cite::Tools`]),
    /// `NOP_16`, the loads of MDP05 and MDP67, the hardware extensions' encodings and the soft-dual packets
    /// ([`Row::is_in`]). The extended-register rows decode, and the Lead3's other rows are no rows (an MDP constant or
    /// store is an [`Unknown::Code`]). The reading of a revision-2 core's firmware, of the manuals' conformance suites
    /// and of the row differential in `PageModel::Rev2`.
    Rev2,
}

/// Decodes the instruction at the start of `bytes` with the Lead3's rows ([`Rows::Lead3`]). An empty input decodes as
/// [`Unknown::Truncated`] of head 0 with length 1, so a caller always advances.
#[must_use]
pub fn decode(bytes: &[u8]) -> Insn {
    decode_with(bytes, Rows::Lead3)
}

/// Decodes the instruction at the start of `bytes` with the rows `rows` names. An empty input decodes as
/// [`Unknown::Truncated`] of head 0 with length 1, so a caller always advances.
#[must_use]
pub fn decode_with(bytes: &[u8], rows: Rows) -> Insn {
    let word = word_of(bytes);
    let Some(&head) = bytes.first() else {
        return Insn {
            len: 1,
            form: Form::Unknown(Unknown::Truncated(0)),
            word,
        };
    };
    let unknown = |u| Insn {
        len: 1,
        form: Form::Unknown(u),
        word,
    };
    if Qual::of(head).is_some() {
        return unknown(Unknown::StrayQualifier(head));
    }
    // the soft-dual packets (the delta register's L3-SD-FAMILY, R2-SOFT-DUAL): the whole packet, or the head's unknown
    // form
    if head & 0xF8 == 0x88 {
        return match crate::soft_dual::decode(bytes, rows) {
            Ok(p) => Insn {
                len: p.len,
                form: Form::Known(Known {
                    row: SOFT_DUAL_ROW,
                    ext_len: 0,
                    ext: u32::from(rows == Rows::Rev2),
                    quals: Quals(0),
                    nquals: 0,
                    ambiguous: false,
                }),
                word,
            },
            Err(u) => unknown(u),
        };
    }
    let cands = rows_for(head);
    if cands.is_empty() {
        return unknown(Unknown::Head(head));
    }
    // the most fixed bits win; on a tie a Lead3 delta beats a Table 6-1 row (a delta is the Lead3's own reading)
    let mut best: Option<(RowId, (u32, bool))> = None;
    let mut ambiguous = false;
    let mut truncated = false;
    for &id in cands {
        let Some(r) = ROWS.get(id as usize) else { continue };
        if word & r.mask != r.value {
            continue;
        }
        // each reading leaves the other's own rows out
        if !r.is_in(rows) {
            continue;
        }
        if bytes.len() < r.len as usize {
            truncated = true;
            continue;
        }
        let rank = (r.mask.count_ones(), matches!(r.cite, Cite::Delta(_)));
        match best {
            Some((_, b)) if b > rank => {}
            Some((_, b)) if b == rank => ambiguous = true,
            _ => {
                best = Some((id, rank));
                ambiguous = false;
            }
        }
    }
    let Some((id, _)) = best else {
        return unknown(if truncated {
            Unknown::Truncated(head)
        } else {
            Unknown::Code(head)
        });
    };
    let Some(r) = ROWS.get(id as usize) else {
        return unknown(Unknown::Code(head));
    };
    if r.role == Role::Stop {
        return unknown(Unknown::Listed(head, id));
    }
    let mut len = r.len as usize;
    let (mut ext_len, mut ext) = (0u8, 0u32);
    if let Some(m) = r.mem {
        let a = bytes.get(m as usize).copied().unwrap_or(0);
        ext_len = mem_ext(a);
        if ext_len > 0 {
            let Some(e) = bytes.get(len..len + ext_len as usize) else {
                return unknown(Unknown::Truncated(head));
            };
            ext = e.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b));
            if ext_len == 3 {
                ext &= 0x007F_FFFF;
            }
            len += ext_len as usize;
        }
    }
    let mut quals = Quals(0);
    let mut nquals = 0u8;
    while (nquals as usize) < MAX_QUALS {
        let Some(q) = bytes.get(len).and_then(|&b| Qual::of(b)) else {
            break;
        };
        if quals.has(q) {
            break;
        }
        quals.0 |= q.bit();
        nquals += 1;
        len += 1;
    }
    Insn {
        len: len as u8,
        form: Form::Known(Known {
            row: id,
            ext_len,
            ext,
            quals,
            nquals,
            ambiguous,
        }),
        word,
    }
}
