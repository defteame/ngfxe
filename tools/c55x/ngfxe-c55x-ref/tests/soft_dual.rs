// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets, from the delta register's rows `L3-SD-FAMILY`, `L3-SD-LAYOUT`, `L3-SD-MEM`, `L3-SD-MAR`,
//! `L3-SD-8A`, `L3-SD-8D`, `L3-SD-8F`, `L3-SD-UNDECIDED`, `L3-SD-88` and `L3-DUAL-ONE-MOD`: the layout by hand-derived
//! bytes (each vector's derivation in its comment: the bytes are synthesised from the encoding rules, no firmware's),
//! every refusal, and the execution of both classes by hand-derived values.
//!
//! A packet is `1000 1ooo` (the first opcode's bits 6-4), byte 1, byte 2 (its low nibble the first opcode's bits 3-0),
//! the second's opcode byte, the first's bytes after its operand byte, the second's. With a memory second (A0h..FFh)
//! bytes 1-2 are `XXXMMMYY YMMM....`, the Xmem the first's operand and the Ymem the second's; with a MAR second
//! (`0001 cccc`) byte 1 is the first's own operand byte, byte 2's high nibble the MAR's FDDD, and the MAR's byte 1
//! comes last.

mod support;

use ngfxe_c55x_ref::decode::{
    Decoder, Packet, SOFT_DUAL_MAR_EXCLUDED, SOFT_DUAL_MEM_EXCLUDED, SoftClass, SoftForm, delta_row, soft_dual_mar_row,
};
use ngfxe_c55x_ref::diff::rng::Rng;
use ngfxe_c55x_ref::diff::synth;
use ngfxe_c55x_ref::encode::soft_dual as pack;
use ngfxe_c55x_ref::model::machine::WRITTEN_TWICE;
use ngfxe_c55x_ref::model::status::Flag;
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Fields, Lines, Memory, Outcome, PageModel, RawDecode, RawInsn, RowId, Stop, Sym};
use support::*;

const L3: PageModel = PageModel::Lead3Mdp;
const R: PageModel = PageModel::Rev2;

fn l3() -> Decoder {
    Decoder::new(L3)
}

fn insn(row: u16, len: u8, fields: &[(Sym, u32)]) -> RawInsn {
    let mut f = Fields::new();
    for (s, v) in fields {
        f.push(*s, *v);
    }
    RawInsn {
        row: RowId(row),
        len,
        fields: f,
    }
}

fn packet(first: RawInsn, second: RawInsn) -> RawDecode {
    RawDecode::SoftDual {
        first,
        second,
        len: first.len + second.len,
    }
}

/// The head's unknown form: what every refusal reports.
fn refused(bytes: &[u8]) -> RawDecode {
    RawDecode::Unknown {
        head: bytes[0],
        first16: u16::from(bytes[0]) << 8 | u16::from(bytes.get(1).copied().unwrap_or(0)),
    }
}

/// `bytes` with random bytes after them, as a fetch sees them.
fn tail(bytes: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.extend((0..6).map(|_| rng.bits(8) as u8));
    v
}

// ---- the layout ----------------------------------------------------------------------------------------------------

/// The memory second's layout (`L3-SD-MEM`, `L3-SD-LAYOUT`), by hand:
///
/// 1. `T0 = *AR2+ || T1 = *AR3`: A4h (`dst = Smem`, FDDD = T0) and A5h; X = AR2 `+` (010 001), Y = AR3 `*ARn` (011
///    000): `1000 1010`, `010 001 01`, `1 000 0100`, A5h = `8A 45 84 A5`.
/// 2. `AC1 = AC0 + *(AR4 + T0) || T2 = *AR5+`: D6h (`dst = src + Smem`) with FDDDFSSS = 0001 0000, then A6h; X = AR4
///    `(+ T0)` (100 011), Y = AR5 `+` (101 001): `1000 1101`, `100 011 10`, `1 001 0110`, A6h, then the first's 10h --
///    the second opcode before the first's byte = `8D 8E 96 A6 10`.
/// 3. `AC2 = AC2 - *AR0 || T3 = T3 & *(AR7 - T1)`: D7h with 22h, D9h with 77h; X = AR0 `*ARn` (000 000), Y = AR7
///    `(- T1)` (111 110): `8D`, `000 000 11`, `1 110 0111`, D9h, 22h, 77h = `8D 03 E7 D9 22 77`.
/// 4. `*AR1+ = #1234h || *(AR6 + T1) = AR1`: FBh (`Smem = K16`, four bytes) and C9h (`Smem = src`, FSSS = AR1); X =
///    AR1 `+` (001 001), Y = AR6 `(+ T1)` (110 100): `1000 1111`, `001 001 11`, `0 100 1011`, C9h, 12h, 34h =
///    `8F 27 4B C9 12 34`.
/// 5. `MDP05 = *AR1 || T0 = *AR2`: the adopted `L3-MDP-LOAD` (DCh, then `1101 xx10`) and A4h; X = AR1, Y = AR2, both
///    `*ARn`: `8D`, `001 000 01`, `0 000 1100`, A4h, D2h = `8D 21 0C A4 D2`.
#[test]
fn the_memory_second_by_hand() {
    let d = l3();
    let mut rng = Rng::new(1);
    let load = delta_row("L3-MDP-LOAD", 0).0;
    let cases: [(&[u8], RawDecode); 5] = [
        (
            &[0x8A, 0x45, 0x84, 0xA5],
            packet(
                insn(229, 2, &[(Sym::Fddd, 4), (Sym::XAr, 2), (Sym::XMod, 1)]),
                insn(229, 2, &[(Sym::Fddd, 5), (Sym::YAr, 3), (Sym::YMod, 0)]),
            ),
        ),
        (
            &[0x8D, 0x8E, 0x96, 0xA6, 0x10],
            packet(
                insn(252, 3, &[(Sym::XAr, 4), (Sym::XMod, 3), (Sym::Fddd, 1), (Sym::Fsss, 0)]),
                insn(229, 2, &[(Sym::Fddd, 6), (Sym::YAr, 5), (Sym::YMod, 1)]),
            ),
        ),
        (
            &[0x8D, 0x03, 0xE7, 0xD9, 0x22, 0x77],
            packet(
                insn(253, 3, &[(Sym::XAr, 0), (Sym::XMod, 0), (Sym::Fddd, 2), (Sym::Fsss, 2)]),
                insn(255, 3, &[(Sym::YAr, 7), (Sym::YMod, 6), (Sym::Fddd, 7), (Sym::Fsss, 7)]),
            ),
        ),
        (
            &[0x8F, 0x27, 0x4B, 0xC9, 0x12, 0x34],
            packet(
                insn(392, 4, &[(Sym::XAr, 1), (Sym::XMod, 1), (Sym::KSig, 0x1234)]),
                insn(238, 2, &[(Sym::Fsss, 9), (Sym::YAr, 6), (Sym::YMod, 4)]),
            ),
        ),
        (
            &[0x8D, 0x21, 0x0C, 0xA4, 0xD2],
            packet(
                insn(load, 3, &[(Sym::XAr, 1), (Sym::XMod, 0)]),
                insn(229, 2, &[(Sym::Fddd, 4), (Sym::YAr, 2), (Sym::YMod, 0)]),
            ),
        ),
    ];
    for (bytes, want) in cases {
        let got = d.decode(&tail(bytes, &mut rng));
        assert_eq!(got, want, "{bytes:02x?}");
        let RawDecode::SoftDual { first, second, len } = got else {
            unreachable!()
        };
        assert_eq!(usize::from(len), bytes.len());
        // the packet decoder carries the Xmem and the Ymem for execution
        let x = (bytes[1] >> 5, (bytes[1] >> 2) & 7);
        let y = ((bytes[1] & 3) << 1 | bytes[2] >> 7, (bytes[2] >> 4) & 7);
        assert_eq!(
            d.decode_packet(&tail(bytes, &mut rng)),
            Packet::SoftDual(first, second, SoftClass::Mem { x, y })
        );
    }
}

/// The MAR second's layout (`L3-SD-MAR`), by hand:
///
/// 1. `*AR5(T0) = AC2 || mar(T2 + #3)`: C2h (`Smem = src`, FSSS = AC2) keeps its operand byte `*AR5(T0)` = `101 0 101 1`
///    = ABh; the MAR row of code 0100, `mar(TAx + P8)`, has FDDD = T2 (0110) and P8 = 3: `1000 1100`, ABh, `0110 0010`,
///    `0001 0100`, 03h = `8C AB 62 14 03`.
/// 2. `T0 = T1 + *(AR3 + T1) || mar(AR2 - AR0)`: D6h with FDDDFSSS = 0100 0101 keeps `*(AR3 + T1)` = `011 1 001 1` =
///    73h; the MAR of code 1010 (`mar(TAy - TAx)`, the position bit set) has FDDD = AR2 (1010) and FSSS = AR0: `8D`,
///    73h, `1010 0110`, `0001 1010`, the first's 45h, then the MAR's `1000 0000` = `8D 73 A6 1A 45 80`.
/// 3. `T0 = high_byte(*AR2) || mar(T2 + #3)`, a byte load, which a MAR second allows (not a memory second, `L3-SD-UNDECIDED`
///    (5) against (6)): DFh with `FDDD 000u` = `0100 0000` (T0, `u` clear) keeps `*AR2` = `010 0 000 1` = 41h:
///    `8D 41 6F 14 40 03`; and `bit(T0, *AR2) = #1`, a register-bit row (its operand byte a `Baddr`): ECh with `FSSS 000x`
///    = 40h: `8E 41 6C 14 40 03`.
#[test]
fn the_mar_second_by_hand() {
    let d = l3();
    let mut rng = Rng::new(2);
    let mar = |row, fields: &[(Sym, u32)]| insn(row, 3, fields);
    let cases: [(&[u8], RawDecode); 4] = [
        (
            &[0x8C, 0xAB, 0x62, 0x14, 0x03],
            packet(
                insn(238, 2, &[(Sym::Fsss, 2), (Sym::Smem, 0xAB)]),
                mar(33, &[(Sym::E, 0), (Sym::PAbs, 3), (Sym::Fddd, 6)]),
            ),
        ),
        (
            &[0x8D, 0x73, 0xA6, 0x1A, 0x45, 0x80],
            packet(
                insn(252, 3, &[(Sym::Smem, 0x73), (Sym::Fddd, 4), (Sym::Fsss, 5)]),
                mar(38, &[(Sym::E, 0), (Sym::Fsss, 8), (Sym::Fddd, 10)]),
            ),
        ),
        (
            &[0x8D, 0x41, 0x6F, 0x14, 0x40, 0x03],
            packet(
                insn(292, 3, &[(Sym::Smem, 0x41), (Sym::Fddd, 4), (Sym::Uns, 0)]),
                mar(33, &[(Sym::E, 0), (Sym::PAbs, 3), (Sym::Fddd, 6)]),
            ),
        ),
        (
            &[0x8E, 0x41, 0x6C, 0x14, 0x40, 0x03],
            packet(
                insn(349, 3, &[(Sym::Smem, 0x41), (Sym::Fsss, 4)]),
                mar(33, &[(Sym::E, 0), (Sym::PAbs, 3), (Sym::Fddd, 6)]),
            ),
        ),
    ];
    for (bytes, want) in cases {
        assert_eq!(d.decode(&tail(bytes, &mut rng)), want, "{bytes:02x?}");
        assert!(matches!(
            d.decode_packet(&tail(bytes, &mut rng)),
            Packet::SoftDual(_, _, SoftClass::Mar)
        ));
    }
    // the twelve codes are Table 6-1's twelve `mar()` rows
    let rows: Vec<Option<u16>> = (0..16u8).map(soft_dual_mar_row).collect();
    let want: Vec<Option<u16>> = [30, 31, 32, 0, 33, 34, 35, 0, 36, 37, 38, 0, 39, 40, 41, 0]
        .iter()
        .map(|r| (*r != 0).then_some(*r))
        .collect();
    assert_eq!(rows, want);
    for (code, row) in rows.iter().enumerate() {
        if let Some(r) = row {
            let pat = ngfxe_c55x_ref::table::ROWS[usize::from(*r) - 1].pat;
            assert!(
                pat.starts_with("0001010E") && pat.ends_with(&format!("{code:04b}")),
                "{pat}"
            );
        }
    }
}

/// A `localrepeat`'s last packet may end on the instruction buffer queue's 64th byte only as a paralleled instruction
/// (SPRU374G p. 5-399: "The 64th byte of the IBQ can only occur in a paralleled instruction" \[C\]), and a soft-dual
/// packet is one, spanning its two members' lengths summed (`L3-SD-FAMILY` \[D\]). The row differential meets the rule
/// at `NGFXE_DIFF_SCALE=2`, and the mutation tests' survivor of the sum -- two 2-byte members' lengths multiply to what
/// they add to, so a 2 + 3 packet is taken here.
#[test]
fn a_localrepeat_s_last_packet_may_end_on_the_queue_s_64th_byte_as_a_soft_dual_packet() {
    // a nop at the aligned CODE, then localrepeat{} (its first instruction at misalignment 3, REA `nops` bytes on),
    // `nops` nops and T0 = *AR2+ || *AR3 = #5Ah (2 + 3 bytes): with 56 nops the packet ends on the 64th byte and the
    // loop is set up; with 57 on the 65th, and the localrepeat stops
    let e = |row, vals: &[u32]| enc(L3, row, vals);
    let p = pack(&e(229, &[tr(0), 0x01]), &e(334, &[0x01, 0x5A]), Some(((2, 1), (3, 0))));
    assert_eq!(p.len(), 5);
    for (nops, fits) in [(56u32, true), (57, false)] {
        let mut code = vec![synth::NOP];
        code.extend(e(97, &[0, nops]));
        code.extend(std::iter::repeat_n(synth::NOP, nops as usize));
        code.extend_from_slice(&p);
        let mut m = machine(L3, state(L3), Memory::new(0x5EED), &code);
        step_ok(&mut m);
        match m.step(&Lines::default()) {
            Outcome::Retired => {
                assert!(fits, "{nops} nops: the loop was set up");
                assert_eq!((m.st.rsa[0], m.st.rea[0]), (CODE + 3, CODE + 3 + nops));
            }
            Outcome::Stop(Stop::Unspecified { what, .. }) => {
                assert!(!fits && what.contains("64-byte"), "{nops} nops: {what}");
            }
            o => panic!("{nops} nops: {o:?}"),
        }
    }
}

/// The encoder the generators use lays packets out as the hand-derived vectors are laid out.
#[test]
fn the_encoder_lays_packets_out_so() {
    let e = |row, vals: &[u32]| enc(L3, row, vals);
    // 1. T0 = *AR2+ || T1 = *AR3
    assert_eq!(
        pack(&e(229, &[tr(0), 0x01]), &e(229, &[tr(1), 0x01]), Some(((2, 1), (3, 0)))),
        [0x8A, 0x45, 0x84, 0xA5]
    );
    // 2. AC1 = AC0 + *(AR4 + T0) || T2 = *AR5+
    assert_eq!(
        pack(
            &e(252, &[0x01, acr(1), acr(0)]),
            &e(229, &[tr(2), 0x01]),
            Some(((4, 3), (5, 1)))
        ),
        [0x8D, 0x8E, 0x96, 0xA6, 0x10]
    );
    // 4. *AR1+ = #1234h || *(AR6 + T1) = AR1
    assert_eq!(
        pack(
            &e(392, &[0x01, 0x1234]),
            &e(238, &[arr(1), 0x01]),
            Some(((1, 1), (6, 4)))
        ),
        [0x8F, 0x27, 0x4B, 0xC9, 0x12, 0x34]
    );
    // the MAR seconds
    assert_eq!(
        pack(&e(238, &[acr(2), 0xAB]), &e(33, &[0, 3, tr(2)]), None),
        [0x8C, 0xAB, 0x62, 0x14, 0x03]
    );
    assert_eq!(
        pack(&e(252, &[0x73, tr(0), tr(1)]), &e(38, &[0, arr(0), arr(2)]), None),
        [0x8D, 0x73, 0xA6, 0x1A, 0x45, 0x80]
    );
}

/// Random packets of both classes decode to their members, each the row its revision-2 bytes decode to, with the
/// fields as `RawDecode::SoftDual` promises them.
#[test]
fn random_packets_decode_to_their_members() {
    let d = l3();
    let pool: Vec<u16> = (1..=393u16).chain(d.delta_rows()).collect();
    let mem = synth::soft_mem_rows(&d, &pool);
    let mar = synth::soft_mar_firsts(&d, &pool);
    let mut rng = Rng::new(0x5D);
    for k in 0..2000 {
        let form = SoftForm::ALL[k % 2];
        let members = if form == SoftForm::Mem { &mem } else { &mar };
        let bytes = synth::soft_dual(&mut rng, &d, form, members, synth::RAW_DRAW);
        let RawDecode::SoftDual { first, second, len } = d.decode(&tail(&bytes, &mut rng)) else {
            panic!("{bytes:02x?} does not decode");
        };
        assert_eq!(usize::from(len), bytes.len());
        assert!((4..=6).contains(&len));
        let syms = |i: &RawInsn| -> Vec<Sym> { i.fields.as_slice().iter().map(|(s, _)| *s).collect() };
        match form {
            SoftForm::Mem => {
                assert!(syms(&first).contains(&Sym::XAr) && !syms(&first).contains(&Sym::Smem));
                assert!(syms(&second).contains(&Sym::YAr) && !syms(&second).contains(&Sym::Smem));
            }
            SoftForm::Mar => {
                assert!(syms(&first).contains(&Sym::Smem));
                assert!((30..=41).contains(&second.row.0) && second.len == 3);
                assert_eq!(second.fields.as_slice()[0], (Sym::E, 0));
            }
        }
        // each member is the row its opcode byte and bytes after its operand byte make, at that row's length
        assert_eq!(first.len, d.layout(first.row.0).len);
        assert_eq!(second.len, d.layout(second.row.0).len);
    }
}

// ---- the refusals (`L3-SD-UNDECIDED` (1)-(7), `L3-SD-88`)
// ------------------------------------------------------------

fn assert_refused(d: &Decoder, bytes: &[u8], what: &str) {
    let mut rng = Rng::new(u64::from(bytes[0]));
    let b = tail(bytes, &mut rng);
    assert_eq!(d.decode(&b), refused(bytes), "{what}: {bytes:02x?}");
    assert_eq!(
        d.decode_packet(&b),
        Packet::Stop(refused(bytes)),
        "{what}: {bytes:02x?}"
    );
}

/// (1) a second opcode byte outside 10h-1Fh and A0h-FFh; (2) a MAR code `xx11`.
#[test]
fn refusals_1_and_2_the_second_opcode() {
    let d = l3();
    for op2 in [0x00u8, 0x0F, 0x20, 0x5E, 0x80, 0x87, 0x9F] {
        assert_refused(&d, &[0x8A, 0x45, 0x84, op2], "(1)");
    }
    for op2 in [0x13u8, 0x17, 0x1B, 0x1F] {
        assert_refused(&d, &[0x8C, 0xAB, 0x62, op2, 0x03], "(2)");
    }
}

/// (3) a member with no row: the first opcodes B9h, BAh, FDh-FFh; a second opcode or sub-code with none (B9h; DCh's
/// `x101 xx11`); the extended-register rows (`L3-XAR`: `XAdst = mar(Smem)` ECh `1001 1110`; `XAdst = dbl(Lmem)` EDh
/// `1001 1111`, where row 362 overlaps it; `dbl(Lmem) = XAsrc` over row 357 at EDh `0000 0101`). Row 357 outside the
/// overlap (`0000 0100`) and the adopted `MDP05 = Smem` (DCh `1101 0010`) are members.
#[test]
fn refusal_3_members_with_no_row() {
    let d = l3();
    assert_refused(&d, &[0x8B, 0x45, 0x89, 0xA5], "(3) B9h");
    assert_refused(&d, &[0x8B, 0x45, 0x8A, 0xA5], "(3) BAh");
    for low in [0x8Du8, 0x8E, 0x8F] {
        assert_refused(&d, &[0x8F, 0x45, low, 0xA5, 0, 0], "(3) FDh-FFh");
    }
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xB9], "(3) a second B9h");
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xDC, 0x53], "(3) DCh x101xx11");
    assert_refused(&d, &[0x8E, 0x45, 0x8C, 0xA5, 0x9E], "(3) XAdst = mar(Smem) first");
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xEC, 0x9E], "(3) XAdst = mar(Smem) second");
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xED, 0x9F], "(3) XAdst = dbl(Lmem)");
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xED, 0x05], "(3) dbl(Lmem) = XAsrc");
    // ECh keeps `*AR2` (41h); `0110 1100`: the MAR's FDDD and ECh's low nibble; ECh's 9Eh, then the MAR's byte 1
    assert_refused(
        &d,
        &[0x8E, 0x41, 0x6C, 0x14, 0x9E, 0x03],
        "(3) XAdst = mar(Smem) before a MAR",
    );
    for ok in [
        &[0x8A, 0x45, 0x84, 0xED, 0x04][..],
        &[0x8A, 0x45, 0x84, 0xDC, 0xD2],
        &[0x8A, 0x45, 0x84, 0xDC, 0xE2],
    ] {
        assert!(matches!(d.decode(ok), RawDecode::SoftDual { .. }), "{ok:02x?}");
    }
}

/// (4) more than six bytes: 3 + 4, 4 + 3, 4 + 4, and a four-byte first with a MAR second (4 + 3).
#[test]
fn refusal_4_more_than_six_bytes() {
    let d = l3();
    assert_refused(&d, &[0x8D, 0x45, 0x86, 0xFB, 0, 0, 0], "(4) 3 + 4");
    assert_refused(&d, &[0x8F, 0x45, 0x8B, 0xD6, 0, 0, 0], "(4) 4 + 3");
    assert_refused(&d, &[0x8F, 0x45, 0x8B, 0xFB, 0, 0, 0, 0], "(4) 4 + 4");
    assert_refused(&d, &[0x8F, 0xAB, 0x6B, 0x14, 0, 0, 0], "(4) 4 + MAR");
}

/// (5) with a memory second, each excluded row as either member; the bit tests that do not write (`TC1 = bit(Smem,
/// k4)`, `TCx = bit(Smem, src)`) and `mar(Smem)` ("the same properties as any memory reference instruction",
/// SPRU375G §2.4) are members.
#[test]
fn refusal_5_excluded_members() {
    let d = l3();
    let a4 = enc(L3, 229, &[tr(0), 0x01]);
    let member = |row: u16| {
        let l = d.layout(row);
        let vals: Vec<u32> = l
            .fields
            .iter()
            .map(|f| if f.sym == Sym::Smem { 0x01 } else { 0 })
            .collect();
        enc(L3, row, &vals)
    };
    for row in SOFT_DUAL_MEM_EXCLUDED {
        let m = member(row);
        assert_refused(&d, &pack(&m, &a4, Some(((1, 1), (2, 1)))), "(5) as the first");
        assert_refused(&d, &pack(&a4, &m, Some(((1, 1), (2, 1)))), "(5) as the second");
    }
    for row in [258u16, 299, 231] {
        let m = member(row);
        let p = pack(&m, &a4, Some(((1, 1), (2, 1))));
        assert!(
            matches!(d.decode(&p), RawDecode::SoftDual { first, .. } if first.row.0 == row),
            "{row}"
        );
    }
}

/// (6) with a MAR second, a first whose operand byte asks for an extension (`*abs16(#k16)`, `*(#k23)`,
/// `*port(#k16)`, `*CDP(#K16)`, `*+CDP(#K16)`, `*AR0(#K16)`, `*+AR0(#K16)`), or `delay(Smem)` or the MAC with a
/// parallel delay; (7) `if (ARn_mod != #0) goto L16` as either member of a memory second's packet.
#[test]
fn refusals_6_and_7() {
    let d = l3();
    for operand in [0x11u8, 0x31, 0x51, 0xD1, 0xF1, 0x0D, 0x0F] {
        assert_refused(&d, &[0x8C, operand, 0x62, 0x14, 0x03, 0, 0, 0], "(6) an extension");
    }
    let mar = enc(L3, 33, &[0, 3, tr(2)]);
    for row in SOFT_DUAL_MAR_EXCLUDED {
        let l = d.layout(row);
        let vals: Vec<u32> = l
            .fields
            .iter()
            .map(|f| if f.sym == Sym::Smem { 0x41 } else { 0 })
            .collect();
        assert_refused(&d, &pack(&enc(L3, row, &vals), &mar, None), "(6) delay");
    }
    assert_refused(&d, &[0x8F, 0x45, 0x8C, 0xA5, 0x00, 0x10], "(7) first");
    assert_refused(&d, &[0x8A, 0x45, 0x84, 0xFC, 0x00, 0x10], "(7) second");
}

/// `L3-SD-88`: the heads 88h and 89h stay unknown whatever follows; the knob off leaves every soft-dual head unknown;
/// bytes that end inside a packet are truncated (the length is known from bytes 0-3).
#[test]
fn heads_88_89_knob_off_and_truncation() {
    let d = l3();
    for h in [0x88u8, 0x89] {
        assert_refused(&d, &[h, 0x45, 0x84, 0xA5], "L3-SD-88");
        assert_eq!(d.decode(&[h]), refused(&[h]));
    }
    let bytes = [0x8A, 0x45, 0x84, 0xA5, 0x20, 0x20];
    let off = Decoder::with_knobs(
        L3,
        ngfxe_c55x_ref::decode::DecodeKnobs {
            soft_dual: false,
            ..ngfxe_c55x_ref::decode::DecodeKnobs::default()
        },
    );
    assert_eq!(off.decode(&bytes), refused(&bytes));
    assert!(Decoder::new(L3).knobs().soft_dual);
    for short in [
        &[0x8A][..],
        &[0x8A, 0x45, 0x84],
        &[0x8D, 0x8E, 0x96, 0xA6],
        &[0x8C, 0xAB, 0x62, 0x14],
        &[0x8F, 0x27, 0x4B, 0xC9, 0x12],
    ] {
        assert_eq!(d.decode(short), RawDecode::Truncated, "{short:02x?}");
    }
}

/// A soft-dual packet pairs with nothing before or after it (`L3-SD-FAMILY`): an instruction with its enable bit set
/// after it is a packet of its own, and an instruction before it does not take it as a partner.
#[test]
fn a_packet_pairs_with_nothing() {
    let d = l3();
    let sd = [0x8A, 0x45, 0x84, 0xA5];
    // AC2 = AC3 with E = 1 (0010001E FSSSFDDD) after the packet
    let after = [&sd[..], &[0x23, 0x32, NOP, NOP]].concat();
    assert!(matches!(d.decode_packet(&after), Packet::SoftDual(..)));
    assert!(matches!(d.decode_packet(&after[4..]), Packet::One(_)));
    // AC0 = AC1 (E clear) before it
    let before = [&[0x22, 0x10][..], &sd, &[NOP, NOP]].concat();
    assert!(matches!(d.decode_packet(&before), Packet::One(a) if a.row.0 == 56));
}

// ---- execution -----------------------------------------------------------------------------------------------------

fn run(st: ngfxe_c55x_ref::shared::MachineState, mm: Memory, code: &[u8]) -> Reference {
    let mut m = machine(L3, st, mm, code);
    step_ok(&mut m);
    m
}

/// A stop at the packet's address that changes nothing.
fn stops(st: ngfxe_c55x_ref::shared::MachineState, mm: Memory, code: &[u8]) -> Stop {
    let mut m = machine(L3, st, mm, code);
    let before = (m.st.clone(), m.mem.clone());
    let Outcome::Stop(s) = m.step(&Lines::default()) else {
        panic!("{code:02x?} ran");
    };
    assert_eq!((m.st.clone(), m.mem.clone()), before, "a stop changes nothing");
    s
}

fn unspecified(s: Stop) -> &'static str {
    match s {
        Stop::Unspecified { pc, what } => {
            assert_eq!(pc, CODE, "{what}");
            what
        }
        other => panic!("{other:?}"),
    }
}

/// `*AR0+ = T0 || *AR3+ = T1` twice, into two eight-word circular buffers (BK03 = 8, BSA01 = 0200h, BSA23 = 0300h;
/// AR0LC and AR3LC set): C4h and C5h (`Smem = src`), X = AR0 `+`, Y = AR3 `+`: `8C 05 94 C5`. From AR0 = 7 and AR3 = 2
/// the first packet stores T0 at 0207h and T1 at 0302h and wraps AR0 to 0; the second stores at 0200h and 0303h
/// (SPRU371F §6.11 circular addressing \[C\]; the operands' pages MDP05's \[R\]).
#[test]
fn stores_into_circular_buffers() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.bk[0] = 8;
    st.bsa[0] = 0x0200;
    st.bsa[1] = 0x0300;
    st.ar[0] = 7;
    st.ar[3] = 2;
    st.t[0] = 0x1111;
    st.t[1] = 0x2222;
    setf(L3, &mut st, Flag::Arlc(0), true);
    setf(L3, &mut st, Flag::Arlc(3), true);
    let p = [0x8C, 0x05, 0x94, 0xC5];
    let mut m = machine(L3, st, Memory::new(3), &[p, p].concat());
    steps(&mut m, 2);
    assert_eq!((m.st.ar[0], m.st.ar[3], m.st.pc), (1, 4, CODE + 8));
    for (a, v) in [
        (0x01_0207, 0x1111),
        (0x01_0302, 0x2222),
        (0x01_0200, 0x1111),
        (0x01_0303, 0x2222),
    ] {
        assert_eq!(m.mem.data_word(a), v, "{a:06x}");
    }
}

/// `L3-DUAL-ONE-MOD` across the members: `AC0 = *AR4+ << #16 || T1 = *AR4+` (B0h, A5h; X = Y = AR4 `+`: `8B 86 10 A5`)
/// reads one word into both and moves AR4 once; `*(AR4 + T0)` with T0 = 1 beside `*AR4+` meets the same value, one
/// write too \[S, the register's "two modifications that happen to meet"\]; `*AR4+` beside `*AR4-` leaves AR4 at two
/// values: a register written twice in the address phase, which stops.
#[test]
fn one_pointer_in_both_members_moves_once() {
    let mut st = state(L3);
    st.mdp05 = 2;
    st.ar[4] = 0x0400;
    st.t[0] = 1;
    let mut mm = Memory::new(4);
    mm.set_data(0x02_0400, 0x1234);
    mm.set_data(0x02_0401, 0x5678);
    let m = run(st.clone(), mm.clone(), &[0x8B, 0x86, 0x10, 0xA5]);
    assert_eq!((m.st.ac[0], m.st.t[1], m.st.ar[4]), (0x00_1234_0000, 0x1234, 0x0401));
    // X = AR4 (+ T0): `100 011 10`, Y = AR4 +: `0 001 0000`
    let m = run(st.clone(), mm.clone(), &[0x8B, 0x8E, 0x10, 0xA5]);
    assert_eq!((m.st.t[1], m.st.ar[4]), (0x1234, 0x0401));
    // X = AR4 +, Y = AR4 -: `100 001 10`, `0 010 0000`
    assert_eq!(unspecified(stops(st, mm, &[0x8B, 0x86, 0x20, 0xA5])), WRITTEN_TWICE);
}

/// A long-word member's pointer steps by 2 (`L3-SD-MEM`: "a dbl() or dual() member accesses a long word"): `AC1 =
/// M40(dbl(*AR4+)) || T2 = *AR5+` -- EDh with `xxDD 100g` = 18h, then A6h; X = AR4 `+`, Y = AR5 `+`: `8E 86 9D A6 18`.
#[test]
fn a_long_word_member_steps_by_two() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.ar[4] = 0x0800;
    st.ar[5] = 0x0900;
    let mut mm = Memory::new(5);
    mm.set_data(0x01_0800, 0x0001);
    mm.set_data(0x01_0801, 0x2345);
    mm.set_data(0x01_0900, 0x7777);
    let m = run(st, mm, &[0x8E, 0x86, 0x9D, 0xA6, 0x18]);
    assert_eq!((m.st.ac[1], m.st.t[2]), (0x00_0001_2345, 0x7777));
    assert_eq!((m.st.ar[4], m.st.ar[5], m.st.pc), (0x0802, 0x0901, CODE + 5));
}

/// A MAR second runs in the address phase on the registers before the packet, and the first's execute phase reads
/// what it wrote (`L3-SD-MAR`): `*AR2 = T1 || mar(T1 + #1)` (C5h keeps `*AR2` = 41h; code 0100 with FDDD = T1:
/// `8C 41 55 14 01`) stores T1 + 1. `T0 = *(AR1 + T1) || mar(T1 + #1)` (A4h keeps `*(AR1 + T1)` = 33h: `8A 33 54 14
/// 01`) reads at AR1 and moves AR1 by the old T1 (both address stages on the state before the packet); with ARMS set
/// the same byte is `*AR1(short(#1))` (the row read alone, ARMS included). The code's position bit changes nothing
/// (`1C` for `14`) \[S, the register's\]. The MAR and the first's `*AR1+` both writing AR1 stop (one write a phase):
/// `8A 23 94 14 01`.
#[test]
fn a_mar_second_in_the_address_phase() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.ar[1] = 0x0600;
    st.ar[2] = 0x0500;
    st.t[1] = 0x0010;
    let mut mm = Memory::new(6);
    mm.set_data(0x01_0600, 0xBEEF);
    mm.set_data(0x01_0601, 0xCAFE);
    let m = run(st.clone(), mm.clone(), &[0x8C, 0x41, 0x55, 0x14, 0x01]);
    assert_eq!(
        (m.st.t[1], m.mem.data_word(0x01_0500), m.st.pc),
        (0x0011, 0x0011, CODE + 5)
    );
    for op2 in [0x14, 0x1C] {
        let m = run(st.clone(), mm.clone(), &[0x8A, 0x33, 0x54, op2, 0x01]);
        assert_eq!(
            (m.st.t[0], m.st.ar[1], m.st.t[1]),
            (0xBEEF, 0x0610, 0x0011),
            "{op2:02x}"
        );
    }
    let mut arms = st.clone();
    setf(L3, &mut arms, Flag::Arms, true);
    let m = run(arms, mm.clone(), &[0x8A, 0x33, 0x54, 0x14, 0x01]);
    assert_eq!((m.st.t[0], m.st.ar[1], m.st.t[1]), (0xCAFE, 0x0600, 0x0011));
    assert_eq!(
        unspecified(stops(st, mm, &[0x8A, 0x23, 0x94, 0x14, 0x01])),
        WRITTEN_TWICE
    );
}

/// `L3-PAIR-ONE-WORD`: `*AR1+ = AC0 || *AR3- = AC0` -- C0h (`Smem = src`, FSSS = AC0) twice; X = AR1 `+` (001 001), Y =
/// AR3 `-` (011 010): `1000 1100`, `001 001 01`, `1 010 0000`, C0h = `8C 25 A0 C0` -- with AR1 = AR3 writes the one
/// word once with AC0 and moves both pointers; with the second C1h (AC1, another value: `8C 25 A0 C1`) the one word
/// would take two values: undefined, a stop.
#[test]
fn one_word_both_members_write_with_one_value_is_written_once() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.ar[1] = 0x0140;
    st.ar[3] = 0x0140;
    st.ac[0] = 0x1234;
    st.ac[1] = 0x5678;
    let mm = Memory::new(7);
    let m = run(st.clone(), mm.clone(), &[0x8C, 0x25, 0xA0, 0xC0]);
    assert_eq!(
        (m.mem.data_word(0x01_0140), m.st.ar[1], m.st.ar[3], m.st.pc),
        (0x1234, 0x0141, 0x013F, CODE + 4)
    );
    let what = unspecified(stops(st, mm, &[0x8C, 0x25, 0xA0, 0xC1]));
    assert!(what.contains("written twice"), "{what}");
}

/// An MMR through a memory operand (`T0 = *AR2 || T1 = *AR3`, `8A 41 84 A5`; 0010h is the MMR of AR0 in every page
/// under the Lead3): the first member's word read reaches it (`L3-SD-XMEM-MMR`: AR2 = 0010h, T0 = AR0); the Ymem's read
/// (AR3 = 0010h) is a bus error, IFR1's bit 8 set and the word 0 (`L3-SD-YMEM-MMR`); the Xmem's and the Ymem's writes
/// (`*AR2 = T0 || *AR3 = T1`, `8C 41 84 C5`) stop (`L3-SD-UNDECIDED` (8)); a MAR second's first reads an MMR as its row
/// does alone (`T0 = *AR2 || mar(T1 + #1)`, `8A 41 54 14 01`: T0 = AR0).
#[test]
fn an_mmr_through_a_memory_operand() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.ar[0] = 0x4321;
    st.ar[2] = 0x0500;
    st.ar[3] = 0x0010;
    let mut mm = Memory::new(7);
    mm.set_data(0x01_0500, 0x0777);
    st.t[1] = 0x5555;
    let m = run(st.clone(), mm.clone(), &[0x8A, 0x41, 0x84, 0xA5]);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.ifr[1]), (0x0777, 0, 0x0100));
    let s = stops(st.clone(), mm.clone(), &[0x8C, 0x41, 0x84, 0xC5]);
    assert!(unspecified(s).contains("written through a soft-dual packet's Xmem or Ymem"));
    let mut x = st.clone();
    (x.ar[2], x.ar[3]) = (0x0010, 0x0500);
    let m = run(x.clone(), mm.clone(), &[0x8A, 0x41, 0x84, 0xA5]);
    assert_eq!((m.st.t[0], m.st.t[1]), (0x4321, 0x0777));
    let s = stops(x.clone(), mm.clone(), &[0x8C, 0x41, 0x84, 0xC5]);
    assert!(unspecified(s).contains("written through a soft-dual packet's Xmem"));
    let m = run(x, mm, &[0x8A, 0x41, 0x54, 0x14, 0x01]);
    assert_eq!((m.st.t[0], m.st.t[1]), (0x4321, st.t[1].wrapping_add(1)));
}

/// The members read the state before the packet's execute phase: `T0 = *AR2 || *AR3 = T0` (`8A 41 84 C4`) loads T0
/// and stores its old value; the adopted `MDP05 = *AR1 || T0 = *AR2` (`8D 21 0C A4 D2`) forms both addresses in the
/// page before the load. Two stores to one word stop (SPRU371F §1.6 \[C\]: `*AR2 = T0 || *AR3 = T1`, `8C 41 84 C5`,
/// AR2 = AR3).
#[test]
fn the_members_read_before_the_packet_writes() {
    let mut st = state(L3);
    st.mdp05 = 1;
    st.ar[1] = 0x0100;
    st.ar[2] = 0x0200;
    st.ar[3] = 0x0300;
    st.t[0] = 0x0AAA;
    let mut mm = Memory::new(8);
    mm.set_data(0x01_0100, 0x0005);
    mm.set_data(0x01_0200, 0x5555);
    let m = run(st.clone(), mm.clone(), &[0x8A, 0x41, 0x84, 0xC4]);
    assert_eq!((m.st.t[0], m.mem.data_word(0x01_0300)), (0x5555, 0x0AAA));
    let m = run(st.clone(), mm.clone(), &[0x8D, 0x21, 0x0C, 0xA4, 0xD2]);
    assert_eq!((m.st.mdp05, m.st.t[0]), (5, 0x5555));
    let mut same = st;
    same.ar[3] = 0x0200;
    let what = unspecified(stops(same, mm, &[0x8C, 0x41, 0x84, 0xC5]));
    assert!(what.contains("twice"), "{what}");
}

/// A refused form stops at its address as the head's unknown form; a packet followed by an instruction whose enable
/// bit is set runs alone, and the instruction after it too.
#[test]
fn refusals_stop_and_packets_run_alone() {
    let st = state(L3);
    for bytes in [&[0x88u8, 0x41, 0x84, 0xA5][..], &[0x8A, 0x41, 0x84, 0x20]] {
        assert_eq!(
            stops(st.clone(), Memory::new(9), bytes),
            Stop::Unknown {
                pc: CODE,
                head: bytes[0],
                first16: u16::from(bytes[0]) << 8 | u16::from(bytes[1]),
            }
        );
    }
    let mut s = st;
    s.ar[2] = 0x0200;
    s.ar[3] = 0x0300;
    s.ac[3] = 0x77;
    let mut m = machine(L3, s, Memory::new(9), &[0x8A, 0x41, 0x84, 0xA5, 0x23, 0x32]);
    steps(&mut m, 2);
    assert_eq!((m.st.pc, m.st.ac[2]), (CODE + 6, 0x77));
}

// ---- the programs ---------------------------------------------------------------------------------------------------

/// The program differential's programs carry soft-dual packets of both classes under the Lead3 by default, and the
/// reference runs them.
#[test]
fn programs_run_soft_dual_packets() {
    let d = l3();
    let mut ran = [0u32; 2];
    for k in 0..64u64 {
        let mut rng = Rng::new(0x5D00 + k);
        let prog = synth::program(&mut rng, &d, L3, 12, true);
        let mut st = synth::state(&mut rng, L3, synth::CODE);
        synth::tame(&mut rng, L3, &mut st, true);
        let mut mem = synth::memory(&mut rng, L3, &st);
        synth::place(&mut mem, &prog);
        let mut m = Reference::new(Config::new(L3), st, mem);
        for _ in 0..150 {
            let bytes: Vec<u8> = (0..16).map(|i| m.mem.prog_byte(m.st.pc + i)).collect();
            let packet = d.decode_packet(&bytes);
            if m.step(&Lines::default()) != Outcome::Retired {
                break;
            }
            if let Packet::SoftDual(_, _, class) = packet {
                ran[usize::from(class.form() == SoftForm::Mar)] += 1;
            }
        }
    }
    assert!(
        ran[0] >= 20 && ran[1] >= 10,
        "soft-dual packets run (memory, MAR): {ran:?}"
    );
}

/// Revision 2 decodes the packets of the rows both readings have as the Lead3 does, and has the rows of an extended
/// register as members too, the tools' store among them (`R2-SOFT-DUAL`, `R2-XA-STORE`), which the Lead3 has not. The
/// loads of MDP05 and MDP67 are members in both (`R2-MDP-LOAD`), the Lead3's other encodings in its own alone.
#[test]
fn revision_2_has_the_packets_of_its_own_rows() {
    let (d, r2) = (l3(), Decoder::new(R));
    // `T0 = *AR2+ || T1 = *AR3`; `AC0's long word stored at *AR3 || mar(AR3 + #16)`
    for bytes in [&[0x8A, 0x45, 0x84, 0xA5][..], &[0x8E, 0x61, 0xBB, 0x14, 0x08, 0x10]] {
        let RawDecode::SoftDual { len, .. } = r2.decode(bytes) else {
            panic!("{bytes:02x?} is no packet under revision 2");
        };
        assert_eq!(usize::from(len), bytes.len());
        assert_eq!(r2.decode(bytes), d.decode(bytes));
    }
    let plain: Vec<u16> = (1..=393u16).collect();
    let extended = [354, 363, 364];
    let mut own = synth::soft_mem_rows(&r2, &plain);
    assert!(extended.iter().all(|r| own.contains(r)));
    own.retain(|r| !extended.contains(r));
    assert_eq!(
        own,
        synth::soft_mem_rows(&d, &plain),
        "but for the extended registers' the same members of Table 6-1's"
    );
    let mar = enc(R, 33, &[0, 16, arr(5)]);
    for (id, form, both) in [("L3-MDP-LOAD", 0, true), ("L3-MDP-STORE", 0, false)] {
        let row = delta_row(id, form).0;
        let vals: Vec<u32> = d.layout(row).fields.iter().map(|_| 1).collect();
        let bytes = pack(&enc(L3, row, &vals), &mar, None);
        assert!(matches!(d.decode(&bytes), RawDecode::SoftDual { .. }), "{id}");
        let want = if both { d.decode(&bytes) } else { refused(&bytes) };
        assert_eq!(r2.decode(&bytes), want, "{id}");
    }
    let word = enc(R, 229, &[tr(1), 0x01]);
    for row in extended {
        let x = enc(R, row, &[0x01, arr(3)]);
        for bytes in [
            pack(&x, &mar, None),
            pack(&x, &word, Some(((3, 0), (2, 0)))),
            pack(&word, &x, Some(((3, 0), (2, 0)))),
        ] {
            let RawDecode::SoftDual { first, second, len } = r2.decode(&bytes) else {
                panic!("{bytes:02x?} is no packet under revision 2");
            };
            assert!([first.row.0, second.row.0].contains(&row) && usize::from(len) == bytes.len());
            assert_eq!(d.decode(&bytes), refused(&bytes), "{row} under the Lead3");
        }
    }
    // `XAR3's long word stored at *SP(#14) || mar(AR3 + #2)`, a copy loop's
    let store = delta_row("R2-XA-STORE", 0);
    let bytes = [0x8E, 0x1C, 0xBB, 0x14, 0xB5, 0x02];
    let RawDecode::SoftDual { first, len, .. } = r2.decode(&bytes) else {
        panic!("{bytes:02x?} is no packet under revision 2");
    };
    assert_eq!((first.row, len), (store, 6));
    assert_eq!(synth::soft_mar_firsts(&r2, &[store.0]), [store.0]);
    assert_eq!(synth::soft_mem_rows(&r2, &[store.0]), [store.0]);
}

/// The adopted Lead3 rows that take an operand byte second are soft-dual members too (`L3-SD-FAMILY`: "Table 6-1's or
/// an adopted Lead3 row").
#[test]
fn the_adopted_rows_are_members() {
    let d = l3();
    let pool: Vec<u16> = d.delta_rows().collect();
    let mem = synth::soft_mem_rows(&d, &pool);
    let names: Vec<&str> = mem
        .iter()
        .filter_map(|r| ngfxe_c55x_ref::decode::delta_form(RowId(*r)).map(|f| f.id))
        .collect();
    assert_eq!(
        names,
        [
            "L3-MDP-LOAD",
            "L3-MDP-LOAD",
            "L3-MDP-STORE",
            "L3-MDP-STORE",
            "L3-COPR-STORE"
        ]
    );
    assert_eq!(synth::soft_mar_firsts(&d, &pool), mem);
}
