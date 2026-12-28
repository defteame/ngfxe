// SPDX-License-Identifier: MPL-2.0

//! TI's hardware extensions' instructions (`copr()`, the delta register's `L3-COPR-*`), on instructions built in code
//! (never cut from firmware): each data flow's code, the member that computes and the member that stores; every other
//! arrangement a no-operation; the disassembly; revision 2's reading, which has all three.

use ngfxe_isa_c55x::copr::{self, Copr, Shape};
use ngfxe_isa_c55x::decode::{Form, Insn, Rows, Unknown, decode, decode_with};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::soft_dual::encode_memory;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_isa_c55x::{Disasm, Modes};

/// The `MACM[R][40] … >> #16` row.
const MACM: &str = "10000110 mmmmmmnn nnnnssdd 010guwUr";
/// The dual MAC `MAS::MAC >> #16`.
const DUAL_84: &str = "10000100 mmmmmmnn nnnn00cc uwddbbgr";
/// The dual MAC `MAS::MAS`.
const DUAL_85: &str = "10000101 mmmmmmnn nnnn01cc uwddbbgr";
/// The 24-bit store.
const STORE: &str = "11101011 MMMMMMMM kkss00kk";
/// `copr(k6)`.
const K6: &str = "0101111E 01kkkkkk";
/// `ADD dbl(Lmem), ACx, ACy`.
const ADD_DBL: &str = "11101101 MMMMMMMM ssdd000x";
/// `SQA[R] ACx, ACy` and `SQS[R] ACx, ACy` (the `0x54` family).
const SQA: &str = "0101010E ddss001r";
const SQS: &str = "0101010E ddss010r";

/// The instruction of `bits` with `fields`, its parallel bit and qualifiers, decoded.
fn insn(bits: &str, fields: &[(u8, u32)], parallel: bool, quals: &[Qual]) -> Insn {
    let e = encode_bits(bits, fields, parallel, None, quals).unwrap();
    let mut bytes = e.bytes().to_vec();
    bytes.extend_from_slice(&[0x20, 0x20]);
    let d = decode(&bytes);
    assert!(d.known().is_some(), "{bits}: {:?}", d.form);
    d
}

/// An operation of `shape` with `code`, computed by member `computes`, stored beside by `stores`.
fn op(code: u8, shape: Shape, computes: u8, stores: Option<u8>) -> Option<Copr> {
    Some(Copr {
        code,
        shape: Some(shape),
        computes,
        stores,
    })
}

/// The no-operation of an arrangement outside the data flows.
fn nop() -> Option<Copr> {
    Some(Copr {
        code: 0,
        shape: None,
        computes: 0,
        stores: None,
    })
}

#[test]
fn the_qualifier_makes_the_macm_row_a_two_word_load_with_code_001_g_u_w_u_r() {
    // HWE_IDCT_8x8's first cycle: AC0 = copr(#0x2d, AC0, *(AR2+T0), *(AR1+T0)), its bits uns() uns() rnd
    let fields = [(b'g', 0), (b'u', 1), (b'w', 1), (b'U', 0), (b'r', 1)];
    let q = insn(MACM, &fields, false, &[Qual::Copr]);
    assert!(q.quals().has(Qual::Copr) && copr::holds(&q));
    assert_eq!(copr::qualified_code(&q), Some(0x2D));
    assert_eq!(copr::of(&q, None, false), op(0x2D, Shape::Xy, 0, None));
    // every one of the five bits is the code's
    for bit in 0..5 {
        let v = |i: u32| u32::from(bit == i);
        let f = [(b'g', v(4)), (b'u', v(3)), (b'w', v(2)), (b'U', v(1)), (b'r', v(0))];
        let q = insn(MACM, &f, false, &[Qual::Copr]);
        assert_eq!(copr::qualified_code(&q), Some(0x20 | 1 << bit));
    }
    // without the qualifier it is the MAC it reads as
    let plain = insn(MACM, &fields, false, &[]);
    assert!(!copr::holds(&plain));
    assert_eq!(copr::of(&plain, None, false), None);
}

#[test]
fn the_qualifier_makes_the_two_dual_macs_the_motion_estimation_with_code_01_h_u_w_g_r() {
    // HWE_ME_half_1's init: AC0, AC1 = copr(#0x52, ...), on MAS::MAS (85h); its reset 0x40 on MAS::MAC (84h)
    let q = insn(DUAL_85, &[(b'g', 1), (b'd', 0), (b'b', 1)], false, &[Qual::Copr]);
    assert_eq!(copr::of(&q, None, false), op(0x52, Shape::Dual, 0, None));
    let q = insn(DUAL_84, &[(b'd', 0), (b'b', 1)], false, &[Qual::Copr]);
    assert_eq!(copr::of(&q, None, false), op(0x40, Shape::Dual, 0, None));
    let q = insn(
        DUAL_84,
        &[(b'u', 1), (b'w', 1), (b'g', 1), (b'r', 1)],
        false,
        &[Qual::Copr],
    );
    assert_eq!(copr::qualified_code(&q), Some(0x4F));
}

#[test]
fn the_store_with_a_0x54_family_second_is_a_two_accumulator_operation_beside_a_long_store() {
    // HWE_IDCT_8x8's second cycle: AC1 = copr(#0x2f, AC0, AC1), dbl(*AR3+) = AC0 (SQA's 001 0, the store's k 1111)
    let s = insn(STORE, &[(b'M', 0x63), (b'k', 0xF), (b's', 0)], false, &[]);
    let b = insn(SQA, &[(b'd', 1), (b's', 0)], true, &[]);
    assert!(copr::holds(&s) && !copr::holds(&b));
    assert_eq!(copr::of(&s, Some(&b), false), op(0x2F, Shape::Acc, 1, Some(0)));
    // the row's rounding bit is the code's bit 4
    let b = insn(SQA, &[(b'd', 1), (b's', 0), (b'r', 1)], true, &[]);
    assert_eq!(copr::of(&s, Some(&b), false).unwrap().code, 0x3F);
}

#[test]
fn a_soft_dual_add_dbl_beside_the_store_is_a_long_load_beside_a_long_store() {
    // the pixel interpolation: AC1 = copr(#0x13, AC0, dbl(*AR2+)), dbl(*AR1+) = AC1 (the ADD's 000 1, the k 0011)
    let a = insn(ADD_DBL, &[(b'M', 0x43), (b's', 0), (b'd', 1), (b'x', 1)], false, &[]);
    let s = insn(STORE, &[(b'M', 0x23), (b'k', 3), (b's', 1)], false, &[]);
    assert_eq!(copr::of(&a, Some(&s), true), op(0x13, Shape::Long, 0, Some(1)));
    // the same two as a parallel pair are no data flow (the store has no enable bit to pair by)
    assert_eq!(copr::of(&a, Some(&s), false), nop());
}

#[test]
fn copr_k6_after_add_dbl_or_a_0x54_family_row_carries_the_whole_code() {
    let k6 = |k: u32| insn(K6, &[(b'k', k)], true, &[]);
    let add = insn(ADD_DBL, &[(b'M', 0x43), (b's', 0), (b'd', 1)], false, &[]);
    assert_eq!(copr::of(&add, Some(&k6(0x13)), false), op(0x13, Shape::Long, 0, None));
    let sqs = insn(SQS, &[(b'd', 1), (b's', 0)], false, &[]);
    assert_eq!(copr::of(&sqs, Some(&k6(0x2B)), false), op(0x2B, Shape::Acc, 0, None));
    assert_eq!(copr::of(&sqs, Some(&k6(0x3F)), false).unwrap().code, 0x3F);
}

#[test]
fn every_other_arrangement_is_a_no_operation() {
    // the qualifier on a row outside the three, alone or in a pair
    let mov = insn("11101101 MMMMMMMM xxdd100g", &[(b'M', 0x43)], false, &[Qual::Copr]);
    assert_eq!(copr::of(&mov, None, false), nop());
    let q = insn(MACM, &[], false, &[Qual::Copr]);
    let second = insn(SQA, &[], true, &[]);
    assert_eq!(copr::of(&q, Some(&second), false), nop());
    // the store or copr(k6) alone, or beside another partner
    let s = insn(STORE, &[(b'M', 0x63)], false, &[]);
    let k6 = insn(K6, &[(b'k', 0x11)], true, &[]);
    assert_eq!(copr::of(&s, None, false), nop());
    assert_eq!(copr::of(&k6, None, false), nop());
    let other = insn("0101011E ddsstt0r", &[], true, &[]);
    assert_eq!(copr::of(&s, Some(&other), false), nop());
    let first = insn("0101011E ddsstt0r", &[], false, &[]);
    assert_eq!(copr::of(&first, Some(&k6), false), nop());
    // a pair with none of the three encodings is none of the extensions'
    assert_eq!(copr::of(&first, Some(&other), false), None);
}

#[test]
fn the_disassembly_names_the_code_the_qualifier_makes() {
    let q = insn(
        MACM,
        &[(b'm', 0x13), (b'n', 0x0B), (b'u', 1), (b'w', 1), (b'r', 1)],
        false,
        &[Qual::Copr],
    );
    let t = Disasm::new(&q, 0, Modes::default()).to_string();
    assert!(t.ends_with(" || copr(#2Dh)"), "{t}");
    let mov = insn("11101101 MMMMMMMM xxdd100g", &[(b'M', 0x43)], false, &[Qual::Copr]);
    let t = Disasm::new(&mov, 0, Modes::default()).to_string();
    assert!(t.ends_with(" || copr()"), "{t}");
    let k6 = insn(K6, &[(b'k', 0x13)], true, &[]);
    assert_eq!(Disasm::new(&k6, 0, Modes::default()).to_string(), "COPR #13h");
    let s = insn(STORE, &[(b'M', 0x63), (b'k', 3), (b's', 1)], false, &[]);
    assert_eq!(
        Disasm::new(&s, 0, Modes::default()).to_string(),
        "MOV AC1, dbl(*AR3+), copr(#3)"
    );
}

/// A revision-2 core's code writes the three as the A-DSP's does (`R2-COPR`): each decodes the same in both readings.
#[test]
fn revision_2_has_the_three() {
    let q = encode_bits(MACM, &[], false, None, &[Qual::Copr]).unwrap();
    let mut bytes = q.bytes().to_vec();
    bytes.push(0x20);
    let d = decode_with(&bytes, Rows::Rev2);
    assert_eq!((d.len, d.quals().has(Qual::Copr)), (5, true));
    assert_eq!(d, decode(&bytes));
    assert_eq!(
        decode_with(&bytes[4..], Rows::Rev2).form,
        Form::Unknown(Unknown::StrayQualifier(0x9B))
    );
    for bits in [STORE, K6] {
        let e = encode_bits(bits, &[], false, None, &[]).unwrap();
        let mut bytes = e.bytes().to_vec();
        bytes.push(0x20);
        assert!(decode(&bytes).known().is_some(), "{bits}");
        assert_eq!(decode_with(&bytes, Rows::Rev2), decode(&bytes), "{bits}");
    }
    // the store beside ADD dbl(Xmem) in a soft-dual packet: AC1 = copr(#0x13, AC0, dbl(*AR2+)), dbl(*AR3+) = AC1
    let add = encode_bits(ADD_DBL, &[(b'd', 1), (b'x', 1)], false, None, &[]).unwrap();
    let store = encode_bits(STORE, &[(b'k', 3), (b's', 1)], false, None, &[]).unwrap();
    let packet = encode_memory(&add, &store, 0b010_001, 0b011_001).unwrap();
    let r2 = decode_with(packet.bytes(), Rows::Rev2);
    let p = r2.soft_dual().expect("a packet of revision 2's");
    assert_eq!(Some(p), decode(packet.bytes()).soft_dual());
    let c = copr::of(&p.first.insn, Some(&p.second.insn), true).expect("an operation of the extensions");
    assert_eq!((c.code, c.shape, c.stores), (0x13, Some(Shape::Long), Some(1)));
}
