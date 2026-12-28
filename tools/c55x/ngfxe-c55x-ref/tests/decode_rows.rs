// SPDX-License-Identifier: MPL-2.0

//! The reference decoder against its own table: every SPRU375G Table 6-1 row reads, cites its pages, encodes and
//! decodes back to itself on edge-biased samples; the unassigned heads and the two overlapping pairs are exactly the
//! ones the table has; the unknown-form and truncation stops fire.

use ngfxe_c55x_ref::decode::{DecodeKnobs, Decoder, EXTENDED_REGISTER_ROWS, Join, Packet, SoftClass};
use ngfxe_c55x_ref::encode::{encode, reencode};
use ngfxe_c55x_ref::pattern::{layout, smem_ext_len};
use ngfxe_c55x_ref::shared::{PageModel, RawDecode, RawInsn, RowId, Sym};
use ngfxe_c55x_ref::table::{ROW_COUNT, ROWS};
use ngfxe_testkit::Rng;

/// The heads Table 6-1 leaves unassigned.
const UNASSIGNED: [u8; 19] = [
    0x0A, 0x0B, 0x6B, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x93, 0x97, 0x9B, 0xB9, 0xBA, 0xFD, 0xFE, 0xFF,
];

#[test]
fn the_table_has_393_rows_in_order_each_cited() {
    assert_eq!(ROWS.len(), ROW_COUNT);
    for (i, r) in ROWS.iter().enumerate() {
        assert_eq!(usize::from(r.id), i + 1, "row order");
        let p: u32 = r
            .t61
            .strip_prefix("6-")
            .and_then(|s| s.parse().ok())
            .expect("a Table 6-1 page");
        assert!((2..=15).contains(&p), "row {}: Table 6-1 page {}", r.id, r.t61);
        assert!(r.ch5.starts_with("5-"), "row {}: chapter-5 page {}", r.id, r.ch5);
        assert!(!r.syn.is_empty());
        let l = layout(r.pat);
        assert!((1..=5).contains(&l.len), "row {}: length", r.id);
    }
}

#[test]
fn the_heads_are_the_tables() {
    let d = Decoder::new(PageModel::Rev2);
    assert_eq!(d.unassigned_heads(), UNASSIGNED.to_vec());
    let assigned = (0..=255u8).filter(|h| !d.rows_for_head(*h).is_empty()).count();
    assert_eq!(assigned, 237);
}

#[test]
fn the_e_bit_is_always_bit_0_of_byte_0() {
    for r in &ROWS {
        let l = layout(r.pat);
        if let Some(e) = l.field(Sym::E, 0) {
            assert_eq!((e.pos, e.width), (7, 1), "row {}", r.id);
        }
    }
    assert_eq!(ROWS.iter().filter(|r| layout(r.pat).has_e()).count(), 132);
}

/// Two rows overlap when some byte string matches both (on their common length).
fn overlaps(a: u16, b: u16, d: &Decoder) -> bool {
    let (la, lb) = (d.layout(a), d.layout(b));
    let n = la.len.min(lb.len);
    let (sa, sb) = (u32::from(la.len - n) * 8, u32::from(lb.len - n) * 8);
    let (ma, va) = (la.mask >> sa, la.value >> sa);
    let (mb, vb) = (lb.mask >> sb, lb.value >> sb);
    let common = ma & mb;
    va & common == vb & common
}

#[test]
fn only_the_two_listed_pairs_overlap() {
    let d = Decoder::new(PageModel::Rev2);
    let mut found = Vec::new();
    for a in 1..=393u16 {
        for b in a + 1..=393u16 {
            if overlaps(a, b, &d) {
                found.push((a, b));
            }
        }
    }
    // SPRU375G p. 6-13: `SSDD010x` (357) with `XSSS0101` (364); `FDDD111x` (362) with `XDDD1111` (363)
    assert_eq!(found, vec![(357, 364), (362, 363)]);
}

/// Edge-biased values for a `width`-bit field: 0, 1, all ones, the sign bit, the sign bit less one, then random.
fn sample(rng: &mut Rng, width: u8, k: usize) -> u32 {
    let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
    let edges = [0, 1, mask, 1 << (width - 1), (1 << (width - 1)) - 1, mask - 1];
    if k < edges.len() {
        edges[k] & mask
    } else {
        rng.u32() & mask
    }
}

/// The row a decode of row `id`'s encoding must give: itself, or under `Rev2` the more specific member of an
/// overlapping pair when the sample fell in the overlap.
fn expected_row(id: u16, bytes: &[u8], d: &Decoder) -> u16 {
    let partner = match id {
        357 => 364,
        362 => 363,
        _ => return id,
    };
    let l = d.layout(partner);
    let w = ngfxe_c55x_ref::decode::be(&bytes[..usize::from(l.len)]);
    if w & l.mask == l.value { partner } else { id }
}

#[test]
fn every_row_round_trips_on_edge_biased_samples() {
    let d = Decoder::new(PageModel::Rev2);
    let mut rng = Rng::from_env(0xC55_0001);
    let mut decoded = 0usize;
    for r in &ROWS {
        let l = d.layout(r.id);
        for k in 0..96 {
            let mut values: Vec<u32> = l.fields.iter().map(|f| sample(&mut rng, f.width, k)).collect();
            if let Some(sm) = l.smem() {
                let a = values[l.fields.iter().position(|f| f.sym == sm.sym).unwrap_or(0)] as u8;
                match smem_ext_len(a) {
                    2 => values.push(rng.u32() & 0xFFFF),
                    3 => values.push(rng.u32() & 0xFF_FFFF),
                    _ => {}
                }
            }
            let bytes = encode(&d, r.id, &values).unwrap_or_else(|e| panic!("row {}: {e:?}", r.id));
            let want = expected_row(r.id, &bytes, &d);
            match d.decode(&bytes) {
                RawDecode::Insn(insn) => {
                    assert_eq!(insn.row, RowId(want), "row {} bytes {bytes:02x?}", r.id);
                    assert_eq!(usize::from(insn.len), bytes.len(), "row {} length", r.id);
                    if want == r.id {
                        let got: Vec<u32> = insn.fields.as_slice().iter().map(|(_, v)| *v).collect();
                        assert_eq!(got, values, "row {} fields", r.id);
                    }
                    assert_eq!(
                        reencode(&d, &insn).expect("re-encodes"),
                        bytes,
                        "row {} re-encoding",
                        r.id
                    );
                    decoded += 1;
                }
                other => panic!("row {} bytes {bytes:02x?}: {other:?}", r.id),
            }
        }
    }
    assert_eq!(decoded, 393 * 96);
}

#[test]
fn the_unassigned_heads_stop_and_report() {
    for model in [PageModel::Rev2, PageModel::Lead3Mdp] {
        let d = Decoder::new(model);
        for &h in &UNASSIGNED {
            // under the Lead3 9Bh is the hardware extensions' qualifier copr() (`L3-COPR-QUAL`): a qualifier alone
            if model == PageModel::Lead3Mdp && h == 0x9B {
                let bytes = [h, 0x5A, 0, 0, 0, 0, 0];
                assert!(matches!(d.decode(&bytes), RawDecode::Insn(i) if i.row.is_delta() && i.len == 1));
                assert!(matches!(d.decode_packet(&bytes), Packet::Illegal(_)));
                continue;
            }
            // under the Lead3 the soft-dual heads 8Ah..8Fh refuse these bytes as their unknown form: byte 3 (0) is no
            // second opcode (`L3-SD-UNDECIDED` (1)); 88h and 89h stop whatever follows (`L3-SD-88`)
            let bytes = [h, 0x5A, 0, 0, 0, 0, 0];
            assert_eq!(
                d.decode(&bytes),
                RawDecode::Unknown {
                    head: h,
                    first16: u16::from(h) << 8 | 0x5A
                }
            );
            assert!(matches!(
                d.decode_packet(&bytes),
                Packet::Stop(RawDecode::Unknown { .. })
            ));
        }
    }
}

#[test]
fn the_lead3_forms_the_table_lacks_stop_unless_the_register_adopts_them() {
    // 0x5E with byte-1 bits 7:6 = 10, and the 0x78 sub-code 1001, have no row in Table 6-1. The delta register adopts
    // 5E 80 as `nop_16` (`L3-NOP16`, `R2-NOP16`) and 5E/5F 01kk kkkk under the Lead3 as the hardware extensions'
    // copr(k6) (`L3-COPR-K6`), keeps every other 5E/5F second byte outside SWAP's a stop (`L3-5E-FREE`) and retires the
    // 0x78 form (`X-78-1001`: a decode error).
    let lead3 = Decoder::new(PageModel::Lead3Mdp);
    let rev2 = Decoder::new(PageModel::Rev2);
    assert!(matches!(lead3.decode(&[0x5E, 0x80]), RawDecode::Insn(i) if i.row.is_delta() && i.len == 2));
    assert_eq!(rev2.decode(&[0x5E, 0x80]), lead3.decode(&[0x5E, 0x80]));
    assert!(matches!(
        rev2.decode(&[0x5E, 0x40]),
        RawDecode::Unknown { head: 0x5E, .. }
    ));
    for b in [0x81u8, 0xC0, 0xFF] {
        assert!(
            matches!(lead3.decode(&[0x5E, b]), RawDecode::Unknown { head: 0x5E, .. }),
            "5E {b:02X}"
        );
    }
    for b in [0x40u8, 0x7F] {
        assert!(
            matches!(lead3.decode(&[0x5E, b]), RawDecode::Insn(i) if i.row.is_delta() && i.len == 2),
            "5E {b:02X}"
        );
        assert!(matches!(rev2.decode(&[0x5E, b]), RawDecode::Unknown { head: 0x5E, .. }));
    }
    assert!(matches!(
        lead3.decode(&[0x78, 0x12, 0x34, 0x12]),
        RawDecode::Unknown { head: 0x78, .. }
    ));
}

#[test]
fn short_input_is_truncated_not_guessed() {
    let d = Decoder::new(PageModel::Rev2);
    assert_eq!(d.decode(&[]), RawDecode::Truncated);
    assert_eq!(d.decode(&[0x6A, 0x12]), RawDecode::Truncated); // goto P24 needs 4 bytes
    // an Smem row whose addressing byte asks for a k23 extension: `dst = Smem` with *(#k23) needs 5 bytes
    assert_eq!(d.decode(&[0xA0, 0x31, 0x00, 0x10]), RawDecode::Truncated);
    assert!(matches!(d.decode(&[0xA0, 0x31, 0x00, 0x10, 0x00]), RawDecode::Insn(i) if i.len == 5));
}

#[test]
fn the_extended_register_rows_are_deltas_under_lead3() {
    // the six rows are exactly those whose pattern names an extended register (`XSSS`/`XDDD`)
    let from_patterns: Vec<u16> = ROWS
        .iter()
        .filter(|r| {
            layout(r.pat)
                .fields
                .iter()
                .any(|f| matches!(f.sym, Sym::Xsss | Sym::Xddd))
        })
        .map(|r| r.id)
        .collect();
    assert_eq!(from_patterns, EXTENDED_REGISTER_ROWS.to_vec());
    let rev2 = Decoder::new(PageModel::Rev2);
    let lead3 = Decoder::new(PageModel::Lead3Mdp);
    for id in EXTENDED_REGISTER_ROWS {
        let l = rev2.layout(id);
        let mut values: Vec<u32> = l.fields.iter().map(|_| 0).collect();
        // an addressing byte of *AR0 (no extension) where the row has one
        if let Some(i) = l.fields.iter().position(|f| f.sym == Sym::Smem) {
            values[i] = 0x01;
        }
        let bytes = encode(&rev2, id, &values).expect("encodes");
        assert!(
            matches!(rev2.decode(&bytes), RawDecode::Insn(i) if i.row == RowId(id)),
            "row {id} under Rev2"
        );
        assert_eq!(
            lead3.decode(&bytes),
            RawDecode::Delta { row: RowId(id) },
            "row {id} under Lead3Mdp"
        );
    }
}

#[test]
fn the_overlap_resolves_by_specificity_under_rev2_or_stops() {
    // 11101101 AAAAAAAI SSDD0101: rows 357 (x = 1) and 364 (XSSS0101)
    let bytes = [0xED, 0x01, 0x05];
    assert!(matches!(Decoder::new(PageModel::Rev2).decode(&bytes), RawDecode::Insn(i) if i.row == RowId(364)));
    let strict = Decoder::with_knobs(
        PageModel::Rev2,
        DecodeKnobs {
            rev2_most_specific: false,
            ..DecodeKnobs::default()
        },
    );
    assert_eq!(
        strict.decode(&bytes),
        RawDecode::Ambiguous {
            rows: [RowId(357), RowId(364)]
        }
    );
    assert_eq!(
        Decoder::new(PageModel::Lead3Mdp).decode(&bytes),
        RawDecode::Delta { row: RowId(364) }
    );
    // with x = 0 only row 357 matches, in both models
    for m in [PageModel::Rev2, PageModel::Lead3Mdp] {
        assert!(matches!(Decoder::new(m).decode(&[0xED, 0x01, 0x04]), RawDecode::Insn(i) if i.row == RowId(357)));
    }
}

#[test]
fn packets_pair_on_the_second_members_enable_bit_and_on_qualifiers() {
    let d = Decoder::new(PageModel::Rev2);
    // AC0 = AC1 (0010001E FSSSFDDD, E = 0) then AC2 = AC3 with E = 1: one pair
    let pair = [0x22, 0x10, 0x23, 0x32];
    assert!(matches!(d.decode_packet(&pair), Packet::Two(_, _, Join::EnableBit)));
    // the same with the second's E = 0: two packets
    assert!(matches!(d.decode_packet(&[0x22, 0x10, 0x22, 0x32]), Packet::One(_)));
    // the first member's E alone does not pair it with what follows
    assert!(matches!(d.decode_packet(&[0x23, 0x10, 0x22, 0x32]), Packet::One(_)));
    // T2 = *AR3 (1010FDDD AAAAAAAI) || readport()
    assert!(matches!(
        d.decode_packet(&[0xA6, 0x61, 0x99]),
        Packet::Two(_, _, Join::Qualifier)
    ));
    // a qualifier alone
    assert!(matches!(d.decode_packet(&[0x98, 0x20, 0x00]), Packet::Illegal(_)));
    // a qualifier right after an enable-bit pair would qualify an instruction already paired; after a qualified
    // instruction it is the next packet's
    assert!(matches!(
        d.decode_packet(&[0x22, 0x10, 0x23, 0x32, 0x99]),
        Packet::Illegal("a qualifier after a parallel pair")
    ));
    assert!(matches!(
        d.decode_packet(&[0xA6, 0x61, 0x99, 0x99]),
        Packet::Two(_, _, Join::Qualifier)
    ));
    // more than 6 bytes in a pair: a 4-byte ACy = ACx + (K16 << #SHFT) then a 3-byte E-bit instruction
    assert!(matches!(
        d.decode_packet(&[0x70, 0x12, 0x34, 0x01, 0x11, 0x00, 0x00]),
        Packet::Illegal(_)
    ));
}

/// The delta register's soft-dual packet with a memory second, the default decode under `Lead3Mdp`: byte 0 = `10001` +
/// the first opcode's bits 6-4 and byte 2's low nibble its bits 3-0 (`L3-SD-FAMILY`); byte 1 = `XXXMMMYY` and byte 2's
/// high nibble `YMMM`, the Xmem and the Ymem that stand for the members' operand bytes (`L3-SD-MEM`); byte 3 the
/// second's opcode byte, then the first's bytes after its operand byte, then the second's (`L3-SD-LAYOUT`). Members of
/// each length -- `dst = Smem` (2 bytes), `Smem = K8` (3), `Smem = K16` (4) -- decode whole to their rows, their own
/// lengths and their fields with the operand byte's field replaced in place by the Xmem's or the Ymem's register and
/// modifier, where the two sum to six bytes at most; a packet over six bytes stops as the head's unknown form
/// (`L3-SD-UNDECIDED` (4)); and no string cut short of a packet decodes as one. The mutation tests found the form's
/// lengths unchecked past two 2-byte members; derived from the register's layout, which puts the second opcode before
/// the first's remaining bytes where US 6,658,578 FIG. 47 draws it after them.)
#[test]
fn soft_dual_forms_of_every_member_length() {
    let d = Decoder::new(PageModel::Lead3Mdp);
    // the operand byte 01h (*AR0), which the packet replaces by the XY field 458h: the Xmem *AR2+ (AR 2, MMM 001), the
    // Ymem *AR3 (AR 3, MMM 000)
    let members: [(u16, Vec<u32>); 3] = [(229, vec![4, 0x01]), (334, vec![0x01, 0x5A]), (392, vec![0x01, 0x1234])];
    let dual = |w: &RawInsn, (ar, md): (Sym, Sym), (a, m): (u32, u32)| -> Vec<(Sym, u32)> {
        let mut f = Vec::new();
        for &(sym, v) in w.fields.as_slice() {
            if sym == Sym::Smem {
                f.extend([(ar, a), (md, m)]);
            } else {
                f.push((sym, v));
            }
        }
        f
    };
    for (id1, v1) in &members {
        for (id2, v2) in &members {
            let n1 = encode(&d, *id1, v1).expect("encodes");
            let n2 = encode(&d, *id2, v2).expect("encodes");
            let (RawDecode::Insn(w1), RawDecode::Insn(w2)) = (d.decode(&n1), d.decode(&n2)) else {
                panic!("{id1} {id2}: the members decode alone");
            };
            let h1 = n1[0];
            let mut bytes = vec![0x88 | ((h1 >> 4) & 7), 0x45, 0x80 | (h1 & 0x0F), n2[0]];
            bytes.extend_from_slice(&n1[2..]);
            bytes.extend_from_slice(&n2[2..]);
            // the two instructions' own lengths summed: no code-size penalty (L3-SD-FAMILY)
            assert_eq!(bytes.len(), n1.len() + n2.len());
            if bytes.len() > 6 {
                assert!(
                    matches!(d.decode_packet(&bytes), Packet::Stop(RawDecode::Unknown { head, .. }) if head == bytes[0]),
                    "{id1} + {id2}: {} bytes",
                    bytes.len()
                );
                continue;
            }
            match d.decode_packet(&bytes) {
                Packet::SoftDual(a, b, class) => {
                    assert_eq!(
                        (a.row, b.row, usize::from(a.len), usize::from(b.len), class),
                        (
                            RowId(*id1),
                            RowId(*id2),
                            n1.len(),
                            n2.len(),
                            SoftClass::Mem { x: (2, 1), y: (3, 0) }
                        ),
                        "{id1} + {id2}"
                    );
                    assert_eq!(
                        (a.fields.as_slice().to_vec(), b.fields.as_slice().to_vec()),
                        (
                            dual(&w1, (Sym::XAr, Sym::XMod), (2, 1)),
                            dual(&w2, (Sym::YAr, Sym::YMod), (3, 0))
                        ),
                        "{id1} + {id2}: the fields"
                    );
                }
                other => panic!("{id1} + {id2}: {other:?}"),
            }
            for k in 1..bytes.len() {
                assert!(
                    !matches!(d.decode_packet(&bytes[..k]), Packet::SoftDual(..)),
                    "{id1} + {id2} cut at {k}"
                );
            }
        }
    }
}
