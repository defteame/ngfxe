// SPDX-License-Identifier: MPL-2.0

//! The length engine and the syntax, on instructions built in code (never cut from firmware): the memory operand's
//! extensions (the 7-byte `k23` forms), the qualifier bytes, the parallel-enable bit, truncation, the unknowns; and
//! TI's mnemonic spelling of the manuals' own operand forms.

use ngfxe_isa_c55x::decode::{Form, Unknown, decode};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{
    CMEM, Modifier, ar_indirect, ar_modifier, cdp_modifier, cmem_modifier, dual_indirect, dual_modifier,
};
use ngfxe_isa_c55x::table::Qual;
use ngfxe_isa_c55x::{Disasm, Flow, Modes, ROWS};

/// Encodes the row with pattern `bits` and prints it at `addr`.
fn text(bits: &str, fields: &[(u8, u32)], ext: Option<u32>, quals: &[Qual], addr: u32) -> (Vec<u8>, String) {
    let e = encode_bits(bits, fields, false, ext, quals).unwrap();
    let bytes = e.bytes().to_vec();
    let d = decode(&bytes);
    assert_eq!(d.len as usize, bytes.len(), "{bits}: the decoder's length");
    (bytes, Disasm::new(&d, addr, Modes::default()).to_string())
}

#[test]
fn constants_and_registers() {
    let (b, t) = text("01111000 kkkkkkkk kkkkkkkk xxx1000x", &[(b'k', 0x2D00)], None, &[], 0);
    assert_eq!(
        (b.as_slice(), t.as_str()),
        (&[0x78, 0x2D, 0x00, 0x10][..], "MOV #2D00h, SP")
    );
    let (_, t) = text("0001011E xxxxxkkk kkkk0000", &[(b'k', 0x40)], None, &[], 0);
    assert_eq!(t, "MOV #40h, DPH");
    let (_, t) = text("0001011E xxxxxkkk kkkk0010", &[(b'k', 0x40)], None, &[], 0);
    assert_eq!(t, "MOV #40h, MDP67");
    let (_, t) = text("0011110E kkkkDDDD", &[(b'k', 0), (b'D', 8)], None, &[], 0);
    assert_eq!(t, "MOV #0, AR0");
    let (_, t) = text("0011111E kkkkDDDD", &[(b'k', 3), (b'D', 4)], None, &[], 0);
    assert_eq!(t, "MOV #-3, T0");
    let (_, t) = text(
        "01110110 KKKKKKKK KKKKKKKK DDDD10xx",
        &[(b'K', 0xFFFF), (b'D', 14)],
        None,
        &[],
        0,
    );
    assert_eq!(t, "MOV #-1, AR6");
    let (_, t) = text(
        "0001000E ddss0111 xxhhhhhh",
        &[(b'd', 0), (b's', 0), (b'h', 0x30)],
        None,
        &[],
        0,
    );
    assert_eq!(t, "SFTL AC0, #-10h, AC0");
    // AMOV D16, TAx loads the address, reading no memory: the manual's constant (`AMOV #FFFFh, T1`, SPRU374G p. 5-71),
    // not a memory operand (radare2 reads the field so, and the manual sides with it)
    let (b, t) = text(
        "01110111 AAAAAAAA AAAAAAAA DDDDxxxx",
        &[(b'A', 0xFFFF), (b'D', 5)],
        None,
        &[],
        0,
    );
    assert_eq!(
        (b.as_slice(), t.as_str()),
        (&[0x77, 0xFF, 0xFF, 0x50][..], "AMOV #0FFFFh, T1")
    );
    // a status bit the Lead3 firmware names by its use prints its name as a comment; the others by number only
    let (_, t) = text("0100011E kkkk0011", &[(b'k', 10)], None, &[], 0);
    assert_eq!(t, "BSET #0Ah, ST1_55 ; INTM");
    let (_, t) = text("0100011E kkkk0110", &[(b'k', 1)], None, &[], 0);
    assert_eq!(t, "BCLR #1, ST3_55 ; IDLE_REQ1");
    // the names are the delta register's: SXMD, CPL and ARMS in ST1_55, TC1 and TC2 in ST0_55
    let (_, t) = text("0100011E kkkk0010", &[(b'k', 0)], None, &[], 0);
    assert_eq!(t, "BCLR #0, ST1_55 ; SXMD");
    let (_, t) = text("0100011E kkkk0011", &[(b'k', 9)], None, &[], 0);
    assert_eq!(t, "BSET #9, ST1_55 ; ARMS");
    let (_, t) = text("0100011E kkkk0001", &[(b'k', 10)], None, &[], 0);
    assert_eq!(t, "BSET #0Ah, ST0_55 ; TC2");
    let (_, t) = text("0100011E kkkk0011", &[(b'k', 11)], None, &[], 0);
    assert_eq!(t, "BSET #0Bh, ST1_55");
    let (_, t) = text("0101111E 00zzzzzz", &[(b'z', 0b11_1000)], None, &[], 0);
    assert_eq!(t, "SWAP AR0, AR1");
    let (_, t) = text("0101111E 10000000", &[], None, &[], 0);
    assert_eq!(t, "NOP_16");
}

#[test]
fn memory_operands_extensions_and_qualifiers() {
    // mmap on a direct operand prints the MMR's name (SPRU374G p. 5-237: MOV AR1, mmap(@BSAC))
    let (b, t) = text(
        "1100SSSS MMMMMMMM",
        &[(b'S', 8), (b'M', 0x49 << 1)],
        None,
        &[Qual::Mmap],
        0,
    );
    assert_eq!(
        (b.as_slice(), t.as_str()),
        (&[0xC8, 0x92, 0x98][..], "MOV AR0, mmap(@IVPD)")
    );
    let (_, t) = text(
        "1100SSSS MMMMMMMM",
        &[(b'S', 9), (b'M', 0x36 << 1)],
        None,
        &[Qual::Mmap],
        0,
    );
    assert_eq!(t, "MOV AR1, mmap(@BSAC)");
    // a reserved MMR prints its address
    let (_, t) = text(
        "1010DDDD MMMMMMMM",
        &[(b'D', 5), (b'M', 0x37 << 1)],
        None,
        &[Qual::Mmap],
        0,
    );
    assert_eq!(t, "MOV mmap(@37h), T1");
    // port(): the port(#k16) mode and the qualifier on an indirect operand (p. 5-363: MOV *CDP, port(#456h))
    let (_, t) = text("1100SSSS MMMMMMMM", &[(b'S', 5), (b'M', 0x51)], Some(0x0001), &[], 0);
    assert_eq!(t, "MOV T1, port(#1)");
    let (b, t) = text(
        "11100110 MMMMMMMM KKKKKKKK",
        &[(b'M', 0x01), (b'K', 0)],
        None,
        &[Qual::PortWrite],
        0,
    );
    assert_eq!(
        (b.as_slice(), t.as_str()),
        (&[0xE6, 0x01, 0x00, 0x9A][..], "MOV #0, port(*AR0)")
    );
    // *ARn(#K16) with a negative offset, under dbl()
    let (b, t) = text(
        "11101101 MMMMMMMM xxdd100g",
        &[(b'M', 0xCD), (b'd', 0)],
        Some(0xFBF0),
        &[],
        0,
    );
    assert_eq!((b.len(), t.as_str()), (5, "MOV dbl(*AR6(#-410h)), AC0"));
    // the 7-byte form: a four-byte opcode with *(#k23), whose extension's top bit is dropped (SPRU374G §3.2.2)
    let (b, t) = text(
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', 0x31), (b'K', 1)],
        Some(0x00_4884),
        &[],
        0,
    );
    assert_eq!((b.len(), t.as_str()), (7, "ADD #1, *(#4884h)"));
    let d = decode(&[0xF7, 0x31, 0x00, 0x01, 0x80, 0x48, 0x84, 0x20]);
    assert_eq!((d.len, d.known().unwrap().ext), (7, 0x4884));
    // *abs16(#k16)
    let (_, t) = text("1010DDDD MMMMMMMM", &[(b'D', 11), (b'M', 0x11)], Some(0xA2F9), &[], 0);
    assert_eq!(t, "MOV *abs16(#0A2F9h), AR3");
    // .CR suffixes the mnemonic (p. 2-6: "just add .CR to the end of the instruction mnemonic")
    let (_, t) = text("1010DDDD MMMMMMMM", &[(b'D', 0), (b'M', 0x63)], None, &[Qual::Cr], 0);
    assert_eq!(t, "MOV.CR *AR3+, AC0");
    // the AR modifiers of Table 6-2, with C54CM and ARMS at 0 and at 1
    let d = decode(&[0xA0, 0x67]); // PPP=011, code 0011: *(AR3 + T0) / *(AR3 + AR0)
    assert_eq!(Disasm::new(&d, 0, Modes::default()).to_string(), "MOV *(AR3 + T0), AC0");
    let c54 = Modes {
        c54cm: true,
        ..Modes::default()
    };
    assert_eq!(Disasm::new(&d, 0, c54).to_string(), "MOV *(AR3 + AR0), AC0");
    let d = decode(&[0xA0, 0x79]); // code 1100: *+AR3 / *AR3(short(#4))
    assert_eq!(Disasm::new(&d, 0, Modes::default()).to_string(), "MOV *+AR3, AC0");
    let arms = Modes {
        arms: true,
        ..Modes::default()
    };
    assert_eq!(Disasm::new(&d, 0, arms).to_string(), "MOV *AR3(short(#4)), AC0");
}

/// The text of modification `m` on pointer `p` (T0 spelled `T0`), `short` when a constant offset is ARMS's
/// `short(#k)`.
fn spelled(p: &str, m: Modifier, short: bool) -> String {
    match m {
        Modifier::None => format!("*{p}"),
        Modifier::PostInc => format!("*{p}+"),
        Modifier::PostDec => format!("*{p}-"),
        Modifier::PostAddT0 => format!("*({p} + T0)"),
        Modifier::PostSubT0 => format!("*({p} - T0)"),
        Modifier::PostAddT1 => format!("*({p} + T1)"),
        Modifier::PostSubT1 => format!("*({p} - T1)"),
        Modifier::PostAddT0B => format!("*({p} + T0B)"),
        Modifier::PostSubT0B => format!("*({p} - T0B)"),
        Modifier::IndexT0 => format!("*{p}(T0)"),
        Modifier::IndexT1 => format!("*{p}(T1)"),
        Modifier::Index(k) if short => format!("*{p}(short(#{k}))"),
        Modifier::Index(k) => format!("*{p}(#{k})"),
        Modifier::PreInc => format!("*+{p}"),
        Modifier::PreDec => format!("*-{p}"),
        Modifier::PreAdd(k) => format!("*+{p}(#{k})"),
    }
}

/// `MOV Smem, AC0` with operand byte `m` (and its extension), printed under `modes`.
fn smem_text(m: u32, ext: Option<u32>, modes: Modes) -> String {
    let e = encode_bits("1010DDDD MMMMMMMM", &[(b'M', m), (b'D', 0)], false, ext, &[]).unwrap();
    Disasm::new(&decode(e.bytes()), 0, modes).to_string()
}

/// The disassembler spells each operand code as the modification the operand tables give it
/// (`ngfxe_isa_c55x::operand`): the AR codes under ARMS 0 and 1 ([`ar_modifier`], code `1000` the special group's),
/// the CDP forms ([`cdp_modifier`]), the dual operand's `MMM` ([`dual_modifier`]) and the coefficient's `mm`
/// ([`cmem_modifier`]) -- the text, which is keyed on the code (an index is `*ARn(#K16)` or `*ARn(short(#k))`), and
/// the core's modifiers say the same.
#[test]
fn the_operand_spellings_are_the_modifiers() {
    for arms in [false, true] {
        let modes = Modes {
            arms,
            ..Modes::default()
        };
        for code in (0..16u8).filter(|&c| c != 8) {
            let m = ar_modifier(code, arms, 5).unwrap();
            let ext = matches!(code, 6 | 7).then_some(5);
            let t = smem_text(ar_indirect(3, u32::from(code)), ext, modes);
            assert_eq!(
                t,
                format!("MOV {}, AC0", spelled("AR3", m, code >= 8)),
                "{code:04b}, ARMS {arms}"
            );
        }
        assert_eq!(ar_modifier(8, arms, 5), None);
    }
    for i in 0..5u8 {
        let ext = (i >= 3).then_some(5);
        let t = smem_text(u32::from(0x71 + 0x20 * i), ext, Modes::default());
        assert_eq!(
            t,
            format!("MOV {}, AC0", spelled("CDP", cdp_modifier(i, 5), false)),
            "CDP {i}"
        );
    }
    for mmm in 0..8u32 {
        let e = encode_bits(
            "10000000 mmmmmmnn nnnn01xx",
            &[(b'm', dual_indirect(3, mmm)), (b'n', dual_indirect(2, 0))],
            false,
            None,
            &[],
        )
        .unwrap();
        let t = Disasm::new(&decode(e.bytes()), 0, Modes::default()).to_string();
        assert_eq!(
            t,
            format!("MOV {}, *AR2", spelled("AR3", dual_modifier(mmm), false)),
            "{mmm:03b}"
        );
    }
    for mm in 0..4u32 {
        assert_eq!(
            CMEM[mm as usize][0],
            spelled("CDP", cmem_modifier(mm), false),
            "{mm:02b}"
        );
    }
}

#[test]
fn branches_print_their_targets() {
    // B L7 to itself: the offset counts from the next instruction
    let d = decode(&[0x4A, 0x7E]);
    assert_eq!(Disasm::new(&d, 0x82_FFB1, Modes::default()).to_string(), "B 082FFB1h");
    assert_eq!(d.label(0x82_FFB3), Some(0x82_FFB1));
    // BCC l4, cond: l4 is lll:l (four bits, unsigned)
    let d = decode(&[0x64, 0x80]);
    assert_eq!(
        Disasm::new(&d, 0x100, Modes::default()).to_string(),
        "BCC 000010Bh, AC0 == #0"
    );
    // CALL P24 and BCC P24, cond (five bytes)
    let d = decode(&[0x6C, 0x84, 0xB7, 0xC0]);
    assert_eq!(Disasm::new(&d, 0, Modes::default()).to_string(), "CALL 084B7C0h");
    assert_eq!(d.row().map(|r| r.flow), Some(Flow::Call));
    let d = decode(&[0x68, 0x64, 0x01, 0xCC, 0xEE]);
    assert_eq!(
        (d.len, Disasm::new(&d, 0, Modes::default()).to_string()),
        (5, "BCC 001CCEEh, TC1".into())
    );
    // RETCC is three bytes (SPRU374G p. 5-379)
    assert_eq!(decode(&[0x02, 0x64, 0x00]).len, 3);
    // conditions: registers, overflow, TC combinations
    let d = decode(&[0x04, 0x0A, 0x2A]);
    assert_eq!(
        Disasm::new(&d, 0, Modes::default()).to_string(),
        "BCC 000002Dh, AR2 == #0"
    );
    let d = decode(&[0x04, 0x7C, 0x00]);
    assert_eq!(
        Disasm::new(&d, 0, Modes::default()).to_string(),
        "BCC 0000003h, TC1 ^ TC2"
    );
    let d = decode(&[0x04, 0x61, 0x00]);
    assert_eq!(
        Disasm::new(&d, 0, Modes::default()).to_string(),
        "BCC 0000003h, overflow(AC1)"
    );
}

#[test]
fn the_parallel_bit_and_the_qualifier_rules() {
    // E set: the next instruction is the pair's second
    let d = decode(&[0x23, 0x9E]);
    assert!(d.parallel() && d.pairs_with_previous());
    assert!(!decode(&[0x22, 0x9E]).parallel());
    // the 0x9E and 0x9F XCC/XCCPART are seconds by their opcode, without an enable bit (L3-XCC-9E, L3-XCC-9F); 0x96 is
    // not
    for (bytes, second) in [
        ([0x9E, 0x64], true),
        ([0x9E, 0xE4], true),
        ([0x96, 0x64], false),
        ([0x96, 0xE4], false),
        ([0x9F, 0x64], true),
        ([0x9F, 0xE4], true),
    ] {
        let d = decode(&bytes);
        assert!(!d.parallel(), "{bytes:02X?}");
        assert_eq!(d.pairs_with_previous(), second, "{bytes:02X?}");
    }
    let marked: Vec<&str> = ROWS.iter().filter(|r| r.second).map(|r| r.bits).collect();
    assert_eq!(
        marked,
        [
            "10011110 0CCCCCCC", // not-a-model-name: opcode bit patterns
            "10011110 1CCCCCCC", // not-a-model-name: opcode bit patterns
            "10011111 0CCCCCCC", // not-a-model-name: opcode bit patterns
            "10011111 1CCCCCCC", // not-a-model-name: opcode bit patterns
        ]
    );
    // a qualifier belongs to the instruction before it; two distinct ones at most; a repeat is a stray
    let d = decode(&[0xA0, 0x61, 0x9D, 0x99, 0x20]);
    let k = d.known().unwrap();
    assert_eq!((d.len, k.nquals), (4, 2));
    assert!(k.quals.has(Qual::Cr) && k.quals.has(Qual::PortRead));
    let d = decode(&[0xA0, 0x92, 0x98, 0x98]);
    assert_eq!((d.len, d.known().unwrap().nquals), (3, 1));
    assert_eq!(decode(&[0x98]).form, Form::Unknown(Unknown::StrayQualifier(0x98)));
}

#[test]
fn unknown_is_explicit_and_one_byte_long() {
    // an unassigned sub-code of an assigned head: MOV k16 with code 1001 (SPRU374G assigns 0000..1000)
    let d = decode(&[0x78, 0x00, 0x00, 0x12]);
    assert_eq!((d.form, d.len), (Form::Unknown(Unknown::Code(0x78)), 1));
    assert_eq!(
        Disasm::new(&d, 0, Modes::default()).to_string(),
        ".byte 78h ; unassigned code"
    );
    // an unassigned head (a soft-dual head whose fourth byte is no second opcode: L3-SD-UNDECIDED)
    let d = decode(&[0x8A, 0x00, 0x00, 0x00]);
    assert_eq!(
        Disasm::new(&d, 0, Modes::default()).to_string(),
        ".byte 8Ah ; unassigned head"
    );
    // bytes that end inside the instruction
    assert_eq!(decode(&[0x6A, 0x01]).form, Form::Unknown(Unknown::Truncated(0x6A)));
    assert_eq!(
        decode(&[0xF7, 0x31, 0x00, 0x01, 0x00]).form,
        Form::Unknown(Unknown::Truncated(0xF7))
    );
    assert_eq!(decode(&[]).len, 1);
}
