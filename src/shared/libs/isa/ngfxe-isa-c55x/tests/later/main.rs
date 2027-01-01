// SPDX-License-Identifier: MPL-2.0

//! The table against the two manuals' printed Table 6-1: SPRU374G's, which the rows are, and SWPU067E's, the later
//! core's ([`printed`]). Whatever the later manual prints is a row of ours with the same bits and name, or bytes no row
//! of ours takes, or an instruction in the reserved bits of a row of ours, which `ngfxe_isa_c55x::later` then has and
//! `Insn::later_bits` tells; five lines of it are none of these, and [`APART`] says why.

mod printed;

use ngfxe_isa_c55x::decode::{Form, Insn, Rows, Unknown, decode_with};
use ngfxe_isa_c55x::later::{LATER, reserved};
use ngfxe_isa_c55x::table::{N_TABLE61, ROWS, Role};
use ngfxe_testkit::Rng;
use printed::PRINTED;

/// A row's bits with its fields' letters dropped, as [`PRINTED`] has them.
fn plain(bits: &str) -> String {
    let field = |c| if matches!(c, '0' | '1' | 'x' | ' ') { c } else { '.' };
    bits.chars().map(field).collect()
}

/// The bits of `bits` that are `c`, placed as in `Insn::word`.
fn place(bits: &str, c: char) -> u64 {
    let all = bits.chars().filter(|b| *b != ' ').enumerate();
    all.filter(|(_, b)| *b == c).fold(0, |w, (i, _)| w | 1 << (63 - i))
}

/// The instruction's name as the later table gives it: the template's first word, and the second's of a pair.
fn name(syntax: &str) -> String {
    let mut plain = String::new();
    let mut inside = false;
    for c in syntax.chars() {
        match c {
            '[' => inside = true,
            ']' => inside = false,
            _ if !inside => plain.push(c),
            _ => {}
        }
    }
    let first = |part: &str| part.trim().split([' ', '(']).next().unwrap_or("").to_owned();
    plain.split("::").map(first).collect::<Vec<_>>().join("::")
}

/// The printed lines that are no row of ours and that a row of ours takes with no reserved bit of `LATER`'s set, and why
/// that is no other instruction: all five are slips of the later table, and the instruction's own page prints ours.
const APART: [(&str, &str, &str); 5] = [
    (
        "01001000 xxxxx100",
        "RETI",
        "RET's bits; its page 5-522 has x101, as ours",
    ),
    (
        "11101101 ........ 00..1110",
        "MOV",
        "the store of pair(HI(ACx)); its page 5-415 has the head EB, as ours",
    ),
    (
        "11101101 ........ 00..1111",
        "MOV",
        "the store of pair(LO(ACx)); its page 5-416 has the head EB, as ours",
    ),
    (
        "11101101 ........ 00..1010",
        "MOV",
        "the load of pair(HI(ACx)); its page 5-351 has its reserved bits open, as ours",
    ),
    (
        "11101101 ........ 00..1100",
        "MOV",
        "the load of pair(LO(ACx)); its page 5-352 has its reserved bits open, as ours",
    ),
];

/// What our rows make of a printed line that none of them is.
#[derive(Default, Debug, PartialEq, Eq)]
struct Takes {
    /// Bytes that are no instruction.
    none: u32,
    /// An instruction with a reserved bit set that the later manual gives a meaning.
    told: u32,
    /// The same instruction's row, those bits 0.
    older: u32,
    /// Any other.
    other: u32,
}

fn takes(bits: &str, rows: Rows, rng: &mut Rng) -> Takes {
    let (one, zero) = (place(bits, '1'), place(bits, '0') | place(bits, 'x'));
    let mut t = Takes::default();
    for k in 0..512 {
        // the fields at random, and all 0 and all 1
        let any = match k {
            0 => 0,
            1 => u64::MAX,
            _ => rng.u64(),
        };
        let bytes = ((any | one) & !zero).to_be_bytes();
        let i: Insn = decode_with(&bytes, rows);
        match i.form {
            Form::Unknown(u) => {
                // the Lead3 stops at the extended registers' rows, which the store of pair(LO(ACx)) falls among
                let lead3s = matches!((rows, u), (Rows::Lead3, Unknown::Listed(..)));
                assert!(
                    lead3s || matches!(u, Unknown::Head(_) | Unknown::Code(_)),
                    "{bits}: {u:?}"
                );
                t.none += 1;
            }
            Form::Known(_) if i.later_bits() != 0 => t.told += 1,
            Form::Known(r) if reserved(r.row) != 0 => t.older += 1,
            Form::Known(_) => t.other += 1,
        }
    }
    t
}

#[test]
fn every_line_of_the_later_table_is_ours_or_stops_or_is_told() {
    let mut rng = Rng::seeded(0x5357_5055_0067_000E);
    let (mut same, mut none, mut told, mut apart) = (0, 0, Vec::new(), Vec::new());
    for (page, bits, what) in PRINTED.iter().copied() {
        let mine: Vec<usize> = (0..N_TABLE61).filter(|&i| plain(ROWS[i].bits) == bits).collect();
        if let [i] = mine[..] {
            let ours = match ROWS[i].syntax {
                // the two whose template is not the name's word: ADD[R]V, and SWAP, whose name is in its code
                "ADD[r:R]V {s}, {d}" => "ADD".to_owned(),
                "{z}" => "SWAP".to_owned(),
                // MACM[R]Z
                s if s.starts_with("MACM[r:R]Z") => "MACM".to_owned(),
                s => name(s),
            };
            assert_eq!(ours, what, "row {i}, 6-{page}");
            same += 1;
            continue;
        }
        assert!(mine.is_empty(), "{bits}: {mine:?}");
        for rows in [Rows::Lead3, Rows::Rev2] {
            let t = takes(bits, rows, &mut rng);
            if let Some(why) = APART.iter().find(|a| (a.0, a.1) == (bits, what)) {
                assert!(t.none == 0 || matches!(rows, Rows::Lead3), "{bits} {what}: {}", why.2);
                assert_eq!((t.told, t.older), (0, 0), "{bits} {what}: {}", why.2);
                apart.push(bits);
            } else if t.none == 512 {
                none += 1;
            } else {
                // the older instruction itself only where every reserved bit of it is 0
                assert!(t.told > 0 && t.none == 0 && t.other == 0, "{bits} {what}: {t:?}");
                told.push((page, bits, what));
            }
        }
    }
    assert_eq!(
        (same, none / 2, told.len() / 2, apart.len() / 2),
        (388, 32, 15, APART.len())
    );
    // what is told is the list, and the list is printed: INTR and TRAP share a later instruction
    for l in LATER {
        let printed = told.iter().any(|t| *t == (l.page, plain(l.bits).as_str(), l.name));
        assert!(printed, "{l:?}");
    }
    for t in &told {
        let listed = LATER.iter().any(|l| *t == (l.page, plain(l.bits).as_str(), l.name));
        assert!(listed, "{t:?}");
    }
}

#[test]
fn the_reserved_bits_are_the_rows_own() {
    for (id, r) in ROWS.iter().enumerate() {
        let later: Vec<_> = LATER.iter().filter(|l| usize::from(l.row) == id).collect();
        let want = if later.is_empty() { 0 } else { place(r.bits, 'x') };
        assert_eq!(reserved(id as u16), want, "row {id} ({})", r.bits);
        for l in later {
            assert_eq!(r.role, Role::Insn);
            // the later instruction fixes nothing the older row has otherwise, and something it reserves or has as a
            // field
            let (one, zero) = (place(l.bits, '1'), place(l.bits, '0'));
            assert_eq!((one & r.mask & !r.value, zero & r.value), (0, 0), "row {id}: {l:?}");
            assert_ne!((one | zero) & !r.mask, 0, "row {id}: {l:?}");
        }
    }
    let rows: std::collections::BTreeSet<u16> = LATER.iter().map(|l| l.row).collect();
    assert_eq!(rows.len(), 11);
}

#[test]
fn a_set_bit_is_told_and_only_there() {
    let told = |bytes: &[u8]| {
        let (a, b) = (decode_with(bytes, Rows::Lead3), decode_with(bytes, Rows::Rev2));
        assert_eq!(a, b, "{bytes:02X?}");
        assert!(a.known().is_some(), "{bytes:02X?}");
        a.later_bits() != 0
    };
    // MOV and ADD of auxiliary registers in the address phase, each reserved bit alone; the parallel-enable bit and the
    // registers are none
    for code in [0x00, 0x01, 0x02, 0x08, 0x09, 0x0A] {
        assert!(!told(&[0x14, 0x90, 0xA0 | code]) && !told(&[0x15, 0xF0, 0xF0 | code]));
        for bit in 0..4 {
            assert!(told(&[0x14, 0x90 | 1 << bit, 0xA0 | code]));
        }
        // with a constant, the same bits are its own
        assert!(!told(&[0x14, 0xFF, 0xA4 | code]));
    }
    // CALL AC3, RESET, INTR #31, TRAP #31
    for (head, field) in [(0x92, 0x03), (0x94, 0x00), (0x95, 0x1F), (0x95, 0x9F)] {
        assert!(!told(&[head, field]));
        let own: u8 = if head == 0x95 { 0x80 } else { 0 };
        for bit in (0..8).map(|b| 1 << b).filter(|b| (field | own) & b == 0) {
            assert!(told(&[head, field | bit]), "{head:02X} {bit:02X}");
        }
    }
    // B AC0 has the same bits, and the later manual nothing in them
    assert!(!told(&[0x91, 0xFC]));
    // MACM[R]Z: both manuals leave open what its two bits do with U set, which is no reason to ignore them
    for (third, want) in [
        (0x42, false),
        (0xC2, false),
        (0x46, true),
        (0x4A, true),
        (0x4E, true),
        (0xCA, true),
    ] {
        assert_eq!(told(&[0xD0, 0x01, third]), want, "{third:02X}");
    }
    assert_eq!(decode_with(&[0xFF; 8], Rows::Lead3).later_bits(), 0, "no instruction");
}
