// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets (`ngfxe_isa_c55x::soft_dual`; the delta register's `L3-SD-*` rows): the layout's facts about
//! Table 6-1, both classes round-tripping through the encoder and the decoder on seeded samples, every refusal
//! `L3-SD-UNDECIDED` names, revision 2's reading, and the disassembly. Every packet is synthesised here from the
//! table's rows; no firmware byte.

use ngfxe_isa_c55x::decode::{Form, Rows, Unknown, decode, decode_with};
use ngfxe_isa_c55x::encode::{Encoded, encode, encode_bits, row_of};
use ngfxe_isa_c55x::field;
use ngfxe_isa_c55x::operand::{MemMode, ar_modifier, dual_modifier, mem_ext, mem_mode};
use ngfxe_isa_c55x::soft_dual::{
    Class, MAR_FIRST_EXCLUDED, MAX_PACKET, MEMORY_EXCLUDED, encode_mar, encode_memory, placeholder,
};
use ngfxe_isa_c55x::table::{Cite, Flow, ROWS, Role, SOFT_DUAL_ROW};
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_testkit::Rng;

/// The rows a head decodes to in the Lead3's reading: its instruction rows.
fn insn_rows_of(head: u8) -> Vec<usize> {
    ROWS.iter()
        .enumerate()
        .filter(|(_, r)| r.role == Role::Insn)
        .filter(|(_, r)| head & ((r.mask >> 56) as u8) == (r.value >> 56) as u8)
        .map(|(i, _)| i)
        .collect()
}

/// A row's encoding with random fields (`M` a random byte with no extension unless `mem` names one) that decodes to the
/// row itself (a reserved bit can make a more specific row take the bytes: `L3-OVERLAP-MOV`, `L3-OVERLAP-SUB`).
fn random_encoding(rng: &mut Rng, id: usize, mem: Option<u8>) -> Encoded {
    for _ in 0..1000 {
        let e = random_fields(rng, id, mem);
        if decode(e.bytes()).known().map(|k| k.row as usize) == Some(id) {
            return e;
        }
    }
    let e = random_fields(rng, id, mem);
    panic!(
        "row {id} ({}): {:02X?} decodes as {:?}",
        ROWS[id].bits,
        e.bytes(),
        decode(e.bytes()).form
    );
}

fn random_fields(rng: &mut Rng, id: usize, mem: Option<u8>) -> Encoded {
    let r = &ROWS[id];
    let (letters, n) = field::letters(r);
    let mut fields = Vec::new();
    for &l in &letters[..n] {
        let (_, w) = field::positions(r, l);
        let v = if l == b'M' {
            u32::from(mem.unwrap_or_else(|| {
                loop {
                    let b = rng.u64() as u8;
                    if mem_ext(b) == 0 {
                        break b;
                    }
                }
            }))
        } else if w >= 32 {
            rng.u64() as u32
        } else {
            (rng.u64() as u32) & ((1u32 << w) - 1)
        };
        fields.push((l, v));
    }
    encode(id, &fields, false, None, &[]).unwrap_or_else(|e| panic!("row {id} ({}): {e:?}", r.bits))
}

/// The memory-class member rows: Table 6-1's and the Lead3's instruction rows with an A0h-FFh head, not excluded, not
/// branching.
fn memory_members() -> Vec<usize> {
    // a Table 6-1 row a Lead3 stop row lists (the extended-register rows, L3-XAR) is no row in the Lead3's reading
    let shadowed = |r: &ngfxe_isa_c55x::table::Row| {
        ROWS.iter()
            .any(|s| s.role == Role::Stop && s.len == r.len && s.mask == r.mask && s.value == r.value)
    };
    ROWS.iter()
        .enumerate()
        .filter(|(_, r)| r.role == Role::Insn && (r.value >> 56) as u8 >= 0xA0 && !shadowed(r))
        // the tools' store of a 23-bit register is a row of revision 2's reading alone, and no packet's member
        .filter(|(_, r)| !matches!(r.cite, Cite::Tools(_)))
        .filter(|(_, r)| r.flow == Flow::Seq && !MEMORY_EXCLUDED.contains(&r.bits))
        .map(|(i, _)| i)
        .collect()
}

/// The MAR rows (the `0x14` family) by their code nibble.
fn mar_rows() -> Vec<(u8, usize)> {
    (0..16u8)
        .filter(|c| c & 3 != 3)
        .map(|c| {
            let d = decode(&[0x14, 0x01, 0x40 | c]);
            (c, d.known().map(|k| k.row as usize).expect("a MAR row"))
        })
        .collect()
}

#[test]
fn every_memory_head_keeps_its_operand_in_byte_1_and_its_length_by_the_head() {
    // L3-SD-FAMILY: the head's low three bits give the first opcode's bits 6-4, and its length is the head's
    for h in 0xA0..=0xFFu8 {
        for id in insn_rows_of(h) {
            let r = &ROWS[id];
            assert_eq!(r.mem, Some(1), "{h:02X}: {}", r.bits);
            let want = match h >> 4 {
                0xA..=0xC => 2,
                0xD | 0xE => 3,
                _ => 4,
            };
            assert_eq!(r.len, want, "{h:02X}: {}", r.bits);
            assert!(
                r.e_bit.is_none(),
                "{h:02X}: a memory row has no parallel-enable bit (SPRU374G section 2.4)"
            );
        }
    }
    // 80h-9Fh carry no such row: 88h/89h have no first instruction (L3-SD-88)
    for h in 0x80..=0x9Fu8 {
        assert!(insn_rows_of(h).iter().all(|&id| ROWS[id].mem != Some(1)), "{h:02X}");
    }
}

#[test]
fn the_excluded_rows_are_named_once_each() {
    let (memory, mar) = (MEMORY_EXCLUDED, MAR_FIRST_EXCLUDED);
    for p in memory.iter().chain(mar) {
        let n = ROWS.iter().filter(|r| r.bits == *p).count();
        assert_eq!(n, 1, "{p}");
        let r = &ROWS[row_of(p).unwrap()];
        assert!(matches!(r.cite, Cite::Table61 { .. }) && r.mem == Some(1), "{p}");
    }
    assert_eq!(memory.len(), 32);
    assert!(mar.iter().all(|p| memory.contains(p)));
}

#[test]
fn the_packet_row_is_the_last_and_outside_the_index() {
    let r = &ROWS[usize::from(SOFT_DUAL_ROW)];
    assert_eq!((r.role, r.flow, r.len), (Role::SoftDual, Flow::Seq, 3));
    assert!(matches!(r.cite, Cite::Delta("L3-SD-FAMILY")));
    for h in 0x88..=0x8Fu8 {
        assert!(ngfxe_isa_c55x::decode::rows_for(h).is_empty(), "{h:02X}");
    }
}

/// Both classes round-trip on seeded samples: encode the two instructions as revision 2 writes them, the packet from
/// them, then decode: the packet row, the length, each member's row and fields, the dual operands.
#[test]
fn both_classes_round_trip_on_seeded_samples() {
    let mut rng = Rng::seeded(0x5D_D112);
    let members = memory_members();
    let (mut mem_n, mut mar_n) = (0usize, 0usize);
    // the memory class: every member row first, eight random seconds each, then every member row second
    for (pass, &id) in members.iter().chain(members.iter()).enumerate() {
        for _ in 0..8 {
            let other = members[rng.below(members.len() as u64) as usize];
            let (a, b) = if pass < members.len() { (id, other) } else { (other, id) };
            if usize::from(ROWS[a].len + ROWS[b].len) > MAX_PACKET {
                continue;
            }
            let (x, y) = ((rng.u64() & 63) as u8, (rng.u64() & 63) as u8);
            let (ea, eb) = (random_encoding(&mut rng, a, None), random_encoding(&mut rng, b, None));
            let p = encode_memory(&ea, &eb, x, y).expect("the shape fits");
            let mut bytes = p.bytes().to_vec();
            bytes.extend_from_slice(&[0x20, 0x20]);
            let d = decode(&bytes);
            assert_eq!(d.len as usize, p.bytes().len(), "{a} {b}: {bytes:02X?}");
            assert_eq!(d.known().map(|k| k.row), Some(SOFT_DUAL_ROW), "{a} {b}");
            let sd = d.soft_dual().unwrap();
            assert_eq!(sd.class, Class::Memory);
            assert_eq!((sd.first.dual, sd.second.dual), (Some(x), Some(y)));
            for (m, e, id) in [(&sd.first, &ea, a), (&sd.second, &eb, b)] {
                assert_eq!(m.insn.known().map(|k| k.row as usize), Some(id), "{bytes:02X?}");
                let (letters, n) = field::letters(&ROWS[id]);
                let want = decode(e.bytes());
                for &l in letters[..n].iter().filter(|&&l| l != b'M') {
                    assert_eq!(m.insn.field(l), want.field(l), "row {id} field {}", l as char);
                }
                assert_eq!(m.insn.mem_byte(), Some(placeholder(m.dual.unwrap())));
            }
            mem_n += 1;
        }
    }
    // the MAR class: every member row with every MAR code, its operand byte random in every mode but the extended
    let mars = mar_rows();
    assert_eq!(mars.len(), 12);
    for &id in &members {
        if MAR_FIRST_EXCLUDED.contains(&ROWS[id].bits) || ROWS[id].len + 3 > MAX_PACKET as u8 {
            continue;
        }
        for &(code, mar) in &mars {
            let ea = random_encoding(&mut rng, id, None);
            let em = random_encoding(&mut rng, mar, None);
            let p = encode_mar(&ea, &em).expect("the shape fits");
            let mut bytes = p.bytes().to_vec();
            bytes.extend_from_slice(&[0x20, 0x20]);
            let d = decode(&bytes);
            assert_eq!(d.len as usize, p.bytes().len(), "{id} {code:X}: {bytes:02X?}");
            let sd = d
                .soft_dual()
                .unwrap_or_else(|| panic!("{id} {code:X}: {bytes:02X?} {:?}", d.form));
            assert_eq!((sd.class, sd.first.dual, sd.second.dual), (Class::Mar, None, None));
            assert_eq!(
                sd.first.insn.word >> 64u32.saturating_sub(8 * u32::from(ROWS[id].len)),
                {
                    let w = decode(ea.bytes()).word;
                    w >> 64u32.saturating_sub(8 * u32::from(ROWS[id].len))
                }
            );
            assert_eq!(sd.second.insn.known().map(|k| k.row as usize), Some(mar));
            let (letters, n) = field::letters(&ROWS[mar]);
            let want = decode(em.bytes());
            for &l in letters[..n].iter().filter(|&&l| l != b'E') {
                assert_eq!(
                    sd.second.insn.field(l),
                    want.field(l),
                    "MAR {code:X} field {}",
                    l as char
                );
            }
            mar_n += 1;
        }
    }
    assert!(mem_n > 1000 && mar_n > 1000, "{mem_n} {mar_n}");
}

/// The discard path's form (v2): `MOV T0, *AR0+ || MOV T1, *AR3+`, and a MAR second's
/// `MOV AC1, *AR6(T0) || AADD #1, T1` (A 04.08 0x826430's shape), printed as pairs.
#[test]
fn packets_disassemble_as_pairs() {
    let store = |s: u32| encode_bits("1100SSSS MMMMMMMM", &[(b'S', s)], false, None, &[]).unwrap();
    let p = encode_memory(&store(4), &store(5), 0b000_001, 0b011_001).unwrap();
    assert_eq!(p.bytes().len(), 4);
    let d = decode(p.bytes());
    assert_eq!(
        Disasm::new(&d, 0x01CD8F, Modes::default()).to_string(),
        "MOV T0, *AR0+ || MOV T1, *AR3+"
    );
    // ARMS changes the single operand's reading, never a dual operand's
    let arms = Modes {
        arms: true,
        ..Modes::default()
    };
    let p2 = encode_memory(&store(1), &store(2), 0b010_100, 0b101_110).unwrap();
    let d2 = decode(p2.bytes());
    assert_eq!(
        Disasm::new(&d2, 0, arms).to_string(),
        "MOV AC1, *(AR2 + T1) || MOV AC2, *(AR5 - T1)"
    );
    let first = encode_bits(
        "1100SSSS MMMMMMMM",
        &[(b'S', 1), (b'M', 0b1100_1011)], // AR6 (110), *ARn(T0) (0101), indirect (1)
        false,
        None,
        &[],
    )
    .unwrap();
    let aadd = encode_bits("0001010E PPPPPPPP DDDD0100", &[(b'P', 1), (b'D', 5)], false, None, &[]).unwrap();
    let p3 = encode_mar(&first, &aadd).unwrap();
    assert_eq!(p3.bytes().len(), 5);
    let d3 = decode(p3.bytes());
    assert_eq!(
        Disasm::new(&d3, 0, Modes::default()).to_string(),
        "MOV AC1, *AR6(T0) || AADD #1, T1"
    );
}

fn head_stop(bytes: &[u8]) {
    let d = decode(bytes);
    assert_eq!(
        (d.form, d.len),
        (Form::Unknown(Unknown::Head(bytes[0])), 1),
        "{bytes:02X?}"
    );
    assert!(d.soft_dual().is_none());
}

/// `L3-SD-UNDECIDED` (1)-(7) and `L3-SD-88`: no packet, the head's unknown form; bytes that end inside a packet:
/// truncated.
#[test]
fn the_undecided_forms_stop() {
    let mov = |s: u32| encode_bits("1010DDDD MMMMMMMM", &[(b'D', s)], false, None, &[]).unwrap();
    let ok = encode_memory(&mov(0), &mov(1), 1, 2).unwrap();
    let good = ok.bytes().to_vec();
    assert!(decode(&good).soft_dual().is_some());
    // (1) a second opcode outside 10h-1Fh and A0h-FFh
    for op2 in [0x00u8, 0x0F, 0x20, 0x7F, 0x80, 0x9F] {
        let mut b = good.clone();
        b[3] = op2;
        head_stop(&b);
    }
    // (2) the MAR codes no row has
    for code in [3u8, 7, 11, 15] {
        let mut b = good.clone();
        b[3] = 0x10 | code;
        b.push(0x01);
        head_stop(&b);
    }
    // (3) a first opcode with no row (BAh, FDh), a listed stop (the extended-register rows EDh ...0101/1111, ECh
    // ...1110)
    head_stop(&[0x8B, 0x05, 0x0A, 0xA0]); // BAh
    head_stop(&[0x8F, 0x05, 0x0D, 0xA0, 0x00, 0x00]); // FDh
    let xar = encode_bits("11101101 MMMMMMMM XXXX0101", &[(b'X', 8)], false, None, &[]).unwrap();
    head_stop(encode_memory(&xar, &mov(0), 1, 2).unwrap().bytes());
    head_stop(encode_memory(&mov(0), &xar, 1, 2).unwrap().bytes());
    // (4) over six bytes: a four-byte first with a three-byte second
    let f4 = encode_bits("11111011 MMMMMMMM KKKKKKKK KKKKKKKK", &[], false, None, &[]).unwrap();
    let d3 = encode_bits("11010110 MMMMMMMM DDDDSSSS", &[], false, None, &[]).unwrap();
    assert!(encode_memory(&f4, &d3, 0, 0).is_err());
    let mut seven = vec![0x8F, 0x00, 0x0B, 0xD6, 0, 0, 0];
    seven.extend_from_slice(&[0x20; 4]);
    head_stop(&seven);
    // (5) the excluded rows as either memory member
    for p in MEMORY_EXCLUDED {
        let e = encode_bits(p, &[], false, None, &[]).unwrap();
        head_stop(encode_memory(&e, &mov(0), 1, 2).unwrap().bytes());
        if e.bytes().len() <= 4 {
            head_stop(encode_memory(&mov(0), &e, 1, 2).unwrap().bytes());
        }
    }
    // (6) a MAR-class first with an extension, or DELAY / MACM[R]Z
    let aadd = encode_bits("0001010E PPPPPPPP DDDD0100", &[(b'P', 1), (b'D', 5)], false, None, &[]).unwrap();
    for ext in [0x11u8, 0x31, 0x51, 0xD1, 0xF1, 0x0D, 0x0F, 0xED] {
        let first = encode_bits("1010DDDD MMMMMMMM", &[(b'M', u32::from(ext))], false, None, &[]);
        // the encoder wants the extension; the packet carries none
        assert!(first.is_err());
        let mut b = encode_mar(&mov(0), &aadd).unwrap().bytes().to_vec();
        b[1] = ext;
        head_stop(&b);
    }
    for p in MAR_FIRST_EXCLUDED {
        let e = encode_bits(p, &[], false, None, &[]).unwrap();
        head_stop(encode_mar(&e, &aadd).unwrap().bytes());
    }
    // (7) a branching member: BCC L16, ARn_mod != #0
    let bcc = encode_bits("11111100 MMMMMMMM LLLLLLLL LLLLLLLL", &[], false, None, &[]).unwrap();
    head_stop(encode_memory(&bcc, &mov(0), 1, 2).unwrap().bytes());
    // L3-SD-88: 88h, 89h
    head_stop(&[0x88, 0x21, 0x00, 0xA0, 0x20, 0x20]);
    head_stop(&[0x89, 0x21, 0x00, 0xA0, 0x20, 0x20]);
    // truncated: the packet's bytes end early
    for n in 1..good.len() {
        assert_eq!(
            decode(&good[..n]).form,
            Form::Unknown(Unknown::Truncated(good[0])),
            "{n}"
        );
    }
}

/// Revision 2's packets are laid out as the Lead3's and hold its own reading's rows (`R2-SOFT-DUAL`): the same members
/// where the two readings have one row for the bytes, revision 2's row where they differ, and none where it has none (a
/// row of the Lead3's own).
#[test]
fn revision_2_has_the_packets_of_its_own_rows() {
    let mar = |k: u32| encode_bits("0001010E PPPPPPPP DDDD0100", &[(b'P', k), (b'D', 11)], false, None, &[]).unwrap();
    // MOV AC0, dbl(*AR3) || AADD #16, AR3
    let store = encode_bits(
        "11101011 MMMMMMMM xxss10x0",
        &[(b'M', 0x61), (b's', 0)],
        false,
        None,
        &[],
    )
    .unwrap();
    let p = encode_mar(&store, &mar(16)).unwrap();
    assert_eq!(p.bytes(), [0x8E, 0x61, 0xBB, 0x14, 0x08, 0x10]);
    let mut rng = Rng::seeded(0x5D_0002);
    let members = memory_members();
    for &a in &members {
        let (b, x, y) = (
            members[rng.below(members.len() as u64) as usize],
            (rng.u64() & 63) as u8,
            (rng.u64() & 63) as u8,
        );
        let (ea, eb) = (random_encoding(&mut rng, a, None), random_encoding(&mut rng, b, None));
        if ea.bytes().len() + eb.bytes().len() > MAX_PACKET {
            continue;
        }
        let bytes = encode_memory(&ea, &eb, x, y).unwrap().bytes().to_vec();
        let own = |e: &Encoded| decode_with(e.bytes(), Rows::Rev2).known().map(|k| k.row);
        let (l3, r2) = (decode(&bytes), decode_with(&bytes, Rows::Rev2));
        let (Some(ra), Some(rb)) = (own(&ea), own(&eb)) else {
            assert_eq!(r2.form, Form::Unknown(Unknown::Head(bytes[0])), "{bytes:02X?}");
            continue;
        };
        assert_eq!(r2.len, l3.len, "{bytes:02X?}");
        let p = r2.soft_dual().expect("a packet of revision 2's rows");
        let row = |i: &ngfxe_isa_c55x::decode::Insn| i.known().map(|k| k.row);
        assert_eq!(
            (row(&p.first.insn), row(&p.second.insn)),
            (Some(ra), Some(rb)),
            "{bytes:02X?}"
        );
        if (usize::from(ra), usize::from(rb)) == (a, b) {
            assert_eq!(r2.soft_dual(), l3.soft_dual(), "{bytes:02X?}");
        }
    }
    let xa = encode_bits(
        "11101011 MMMMMMMM XXXX0101",
        &[(b'M', 0x61), (b'X', 11)],
        false,
        None,
        &[],
    )
    .unwrap();
    // MOV XAR3, dbl(*AR3) || AADD #16, AR3: revision 2's reading alone names the register
    let packet = encode_mar(&xa, &mar(16)).unwrap();
    let r2 = decode_with(packet.bytes(), Rows::Rev2);
    let p = r2.soft_dual().expect("the tools' store before a MAR");
    assert_eq!((r2.len, p.class), (6, Class::Mar));
    assert_eq!(p.first.insn.row().map(|r| r.bits), Some("11101011 MMMMMMMM XXXX0101")); // not-a-model-name: an opcode bit pattern
    let l3 = decode(packet.bytes())
        .soft_dual()
        .expect("the Lead3 reads MOV RETA there");
    assert_eq!(l3.first.insn.row().map(|r| r.bits), Some("11101011 MMMMMMMM xxxx01xx")); // not-a-model-name: an opcode bit pattern
}

/// The rows of an extended register are members in revision 2's reading, before a memory second as before a MAR
/// (`R2-SOFT-DUAL`), and none in the Lead3's, which has no such row (`L3-XAR`).
#[test]
fn revision_2_s_members_name_extended_registers() {
    const AMAR: &str = "11101100 MMMMMMMM YYYY1110"; // not-a-model-name: an opcode bit pattern
    const LOAD: &str = "11101101 MMMMMMMM YYYY1111"; // not-a-model-name: an opcode bit pattern
    const STORE: &str = "11101101 MMMMMMMM XXXX0101"; // not-a-model-name: an opcode bit pattern
    const TOOLS_STORE: &str = "11101011 MMMMMMMM XXXX0101"; // not-a-model-name: an opcode bit pattern
    let e = |bits: &str, x: u32| {
        let letter = if bits.contains('Y') { b'Y' } else { b'X' };
        encode_bits(bits, &[(b'M', 0x61), (letter, x)], false, None, &[]).unwrap()
    };
    let two = |bytes: &[u8]| {
        let i = decode_with(bytes, Rows::Rev2);
        let p = i
            .soft_dual()
            .unwrap_or_else(|| panic!("{bytes:02X?} is no packet of revision 2's"));
        assert_eq!(usize::from(i.len), bytes.len());
        (
            p.first.insn.row().expect("a row").bits,
            p.first.dual,
            p.second.insn.row().expect("a row").bits,
            p.second.dual,
        )
    };
    // AMAR *AR2, XAR6 || AMAR *AR7, XAR0: two codebook pointers from two buffers' in one packet
    let marks = encode_memory(&e(AMAR, 14), &e(AMAR, 8), 0x10, 0x38).unwrap();
    assert_eq!(marks.bytes(), [0x8E, 0x43, 0x8C, 0xEC, 0xEE, 0x8E]);
    assert_eq!(two(marks.bytes()), (AMAR, Some(0x10), AMAR, Some(0x38)));
    assert_eq!(decode(marks.bytes()).form, Form::Unknown(Unknown::Head(0x8E)));
    // each of them beside a load of a word, on either side
    let word = encode_bits("1010DDDD MMMMMMMM", &[(b'D', 1), (b'M', 0x61)], false, None, &[]).unwrap();
    for bits in [AMAR, LOAD, STORE, TOOLS_STORE] {
        let x = e(bits, 11);
        assert_eq!(two(encode_memory(&x, &word, 0x18, 0x08).unwrap().bytes()).0, bits);
        assert_eq!(two(encode_memory(&word, &x, 0x18, 0x08).unwrap().bytes()).2, bits);
        // and before AADD #2, AR3
        let mar = encode_bits("0001010E PPPPPPPP DDDD0100", &[(b'P', 2), (b'D', 11)], false, None, &[]).unwrap();
        assert_eq!(two(encode_mar(&x, &mar).unwrap().bytes()).0, bits);
    }
}

/// Every member row the classes allow decodes as a member (the packet's shape permitting), and the placeholder byte
/// stands for its dual operand exactly: the same register, and in DSP mode (ARMS = 0) the modification the dual
/// operand's `MMM` means.
#[test]
fn placeholders_stand_for_the_dual_operands() {
    for code in 0..64u8 {
        let b = placeholder(code);
        // the one dual operand the byte stands for
        assert_eq!((0..64u8).filter(|&c| placeholder(c) == b).collect::<Vec<_>>(), [code]);
        assert_eq!(mem_ext(b), 0, "{code:06b}");
        assert_eq!(b >> 5, code >> 3);
        let MemMode::Ar { n, code: single } = mem_mode(b) else {
            panic!("{code:06b}: the placeholder is no AR operand");
        };
        assert_eq!(n, code >> 3, "{code:06b}");
        assert_eq!(
            ar_modifier(single, false, 0),
            Some(dual_modifier(u32::from(code))),
            "{code:06b}"
        );
    }
}
