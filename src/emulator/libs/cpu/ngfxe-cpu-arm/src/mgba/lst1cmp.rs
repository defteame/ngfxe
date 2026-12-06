// SPDX-License-Identifier: MPL-2.0

//! Two LST1 traces compared to where they part (`ngfxe trace diff`): the headers (each region's description and
//! bytes), then the records, streamed through [`Lst1Reader`]. The first record that differs is placed by its index, the
//! `S` records before it and the last one's pc; a trace carries no step count (a step whose MCU clock is gated writes
//! no record).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bytes::ByteStream;

use crate::mgba::lst1::{Lst1Error, Lst1Reader, Lst1Record, Lst1Region, word};

/// A state record's 19 words, as `ngfxe trace diff` names them.
const STATE_WORDS: [&str; 19] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc", "cpsr", "spsr",
    "r15",
];

/// One LST1 record, decoded ([`Lst1Record::decode`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lst1Rec {
    /// `S`: an instruction about to execute.
    Step {
        /// Its address, bit 0 = Thumb.
        pc_t: u32,
        /// The register fold.
        fold: u32,
    },
    /// `R`, `W` or `H`: a data access (or a byte the harness wrote).
    Data {
        /// `R`, `W` or `H`.
        tag: char,
        /// Its size.
        size: u8,
        /// The address.
        addr: u32,
        /// The value.
        value: u32,
    },
    /// `Z`, `I`, `F`, `Q`, `A`, `P`: the registers after an event.
    State {
        /// The event.
        tag: char,
        /// r0–r14, the next pc with bit 0 = Thumb, CPSR, SPSR, the raw r15.
        words: [u32; 19],
    },
    /// `B`: the banked registers (6 × 7), the banked SPSRs (6), the privilege mode.
    Banked {
        /// The 49 words.
        words: Vec<u32>,
    },
}

impl Lst1Rec {
    /// The record in one line.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Lst1Rec::Step { pc_t, fold } => format!(
                "S pc=0x{:08X}{} fold=0x{fold:08X}",
                pc_t & !1,
                if pc_t & 1 != 0 { " (Thumb)" } else { "" }
            ),
            Lst1Rec::Data { tag, size, addr, value } => {
                format!("{tag} size={size} [0x{addr:08X}] = 0x{value:08X}")
            }
            Lst1Rec::State { tag, words } => {
                format!("{tag} pc=0x{:08X} cpsr=0x{:08X}", words[15] & !1, words[16])
            }
            Lst1Rec::Banked { .. } => String::from("B (banked registers)"),
        }
    }

    /// What differs from `o`: the named words of a state record, the banked words by index, else the whole record.
    #[must_use]
    pub fn differing(&self, o: &Lst1Rec) -> Vec<String> {
        match (self, o) {
            (Lst1Rec::State { words: a, .. }, Lst1Rec::State { words: b, .. }) => STATE_WORDS
                .iter()
                .zip(a.iter().zip(b))
                .filter(|(_, (x, y))| x != y)
                .map(|(n, (x, y))| format!("{n} 0x{x:08X} vs 0x{y:08X}"))
                .collect(),
            (Lst1Rec::Banked { words: a }, Lst1Rec::Banked { words: b }) => a
                .iter()
                .zip(b)
                .enumerate()
                .filter(|(_, (x, y))| x != y)
                .map(|(k, (x, y))| format!("banked word {k} 0x{x:08X} vs 0x{y:08X}"))
                .collect(),
            _ => vec![format!("{} vs {}", self.describe(), o.describe())],
        }
    }
}

/// Where two LST1 traces part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lst1Diff {
    /// The headers differ: a region's description or its bytes at the trace's start.
    Header {
        /// What differs.
        what: String,
    },
    /// Record `index` differs, or one trace ends there.
    Record {
        /// Its index (0: the first after the header).
        index: u64,
        /// `S` records before it: the instruction it belongs to (1 is the trace's first).
        instruction: u64,
        /// The pc of the last `S` record at or before it.
        pc: Option<u32>,
        /// A's record (`None`: A ended).
        a: Option<Lst1Rec>,
        /// B's.
        b: Option<Lst1Rec>,
    },
}

/// Two LST1 traces compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lst1Compare {
    /// Records read from A (to the first difference, or all).
    pub records_a: u64,
    /// From B.
    pub records_b: u64,
    /// `S` records read from A.
    pub steps_a: u64,
    /// The regions of A's header.
    pub regions: Vec<Lst1Region>,
    /// Where they part; `None` when they are the same.
    pub first: Option<Lst1Diff>,
}

/// Which trace a refusal is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    /// The first.
    A,
    /// The second.
    B,
}

/// Why two traces could not be compared: which one, and the reader's refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    /// Which.
    pub which: Which,
    /// Why.
    pub error: Lst1Error,
}

/// What differs between two headers' regions, if anything.
#[must_use]
pub fn header_difference(a: &[Lst1Region], b: &[Lst1Region]) -> Option<String> {
    if a.len() != b.len() {
        return Some(format!("{} regions vs {}", a.len(), b.len()));
    }
    for (x, y) in a.iter().zip(b) {
        let same_shape = x.base == y.base
            && x.size == y.size
            && x.kind == y.kind
            && x.exec_ok == y.exec_ok
            && x.alias_delta == y.alias_delta
            && x.writable == y.writable
            && x.name == y.name;
        if !same_shape {
            return Some(format!("region {x:?} vs {y:?}"));
        }
        if x.bytes != y.bytes {
            let at = match (&x.bytes, &y.bytes) {
                (Some(p), Some(q)) => p
                    .iter()
                    .zip(q)
                    .position(|(u, v)| u != v)
                    .unwrap_or(p.len().min(q.len())),
                _ => 0,
            };
            return Some(format!(
                "region {} (0x{:08X}): its bytes differ at 0x{:08X}",
                x.name(),
                x.base,
                x.base.wrapping_add(u32::try_from(at).unwrap_or(u32::MAX))
            ));
        }
    }
    None
}

/// The first record where two LST1 traces part (streamed record by record).
///
/// # Errors
///
/// [`Unreadable`]: a source that does not read, or is not an LST1 trace.
pub fn compare<S: ByteStream, T: ByteStream>(a: S, b: T) -> Result<Lst1Compare, Unreadable> {
    let (ga, mut ra) = Lst1Reader::open(a).map_err(|error| Unreadable { which: Which::A, error })?;
    let (gb, mut rb) = Lst1Reader::open(b).map_err(|error| Unreadable { which: Which::B, error })?;
    let first = header_difference(&ga, &gb).map(|what| Lst1Diff::Header { what });
    let mut out = Lst1Compare {
        records_a: 0,
        records_b: 0,
        steps_a: 0,
        regions: ga,
        first,
    };
    if out.first.is_some() {
        return Ok(out);
    }
    let mut pc = None;
    for index in 0u64.. {
        let x = ra
            .next_record()
            .map_err(|error| Unreadable { which: Which::A, error })?;
        let y = rb
            .next_record()
            .map_err(|error| Unreadable { which: Which::B, error })?;
        if x.is_some() {
            out.records_a += 1;
        }
        if y.is_some() {
            out.records_b += 1;
        }
        if let Some(Lst1Record::Step(s)) = &x {
            out.steps_a += 1;
            pc = Some(word(s, 1) & !1);
        }
        if x.is_none() && y.is_none() {
            break;
        }
        if x == y {
            continue;
        }
        out.first = Some(Lst1Diff::Record {
            index,
            instruction: out.steps_a,
            pc,
            a: x.as_ref().map(Lst1Record::decode),
            b: y.as_ref().map(Lst1Record::decode),
        });
        break;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header with no regions, then `S` records at `pcs` and one `R` record after the second.
    fn trace(pcs: &[u32], value: u32) -> Vec<u8> {
        let mut t = Vec::from(*b"LST1");
        t.extend_from_slice(&0u32.to_le_bytes());
        for (k, pc) in pcs.iter().enumerate() {
            t.push(b'S');
            t.extend_from_slice(&pc.to_le_bytes());
            t.extend_from_slice(&0u32.to_le_bytes());
            if k == 1 {
                t.push(b'R');
                t.push(4);
                t.extend_from_slice(&0x0010_0000u32.to_le_bytes());
                t.extend_from_slice(&value.to_le_bytes());
            }
        }
        t
    }

    #[test]
    fn the_first_difference_is_placed() {
        let a = trace(&[0x100, 0x104, 0x108], 7);
        let same = compare(a.as_slice(), a.as_slice()).unwrap();
        assert_eq!((same.first, same.records_a, same.steps_a), (None, 4, 3));
        let b = trace(&[0x100, 0x104, 0x108], 9);
        let r = compare(a.as_slice(), b.as_slice()).unwrap();
        match r.first {
            Some(Lst1Diff::Record {
                index, instruction, pc, ..
            }) => assert_eq!((index, instruction, pc), (2, 2, Some(0x104))),
            other => panic!("{other:?}"),
        }
    }
}
