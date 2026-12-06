// SPDX-License-Identifier: MPL-2.0

//! The status registers bit by bit, read from the delta register's per-bit table (`ngfxe_c55x_deltas::STATUS_BITS`):
//! the Lead3's positions, revision 2's layout, the reset values, the aliases and the firmware's own bit sequences.

mod support;

use ngfxe_c55x_deltas::{ST_MMRS, STATUS_BITS, entry, lead3_bit, status_bit, status_index};
use ngfxe_cpu_c55x::status::{
    self, IDLE_REQUESTS, LEAD3_UNPLACED, Place, Role, Tag, asm_field, place, protected, read_only, reset_value, row,
    unplaced,
};
use ngfxe_cpu_c55x::{Config, Mode, StatusLayout};
use ngfxe_isa_c55x::table::Qual;
use support::{Asm, core_with, run};

const BSET: [&str; 4] = [
    "0100011E kkkk0001",
    "0100011E kkkk0011",
    "0100011E kkkk0101",
    "0100011E kkkk0111",
];
const BCLR: [&str; 4] = [
    "0100011E kkkk0000",
    "0100011E kkkk0010",
    "0100011E kkkk0100",
    "0100011E kkkk0110",
];

/// `MOV K16, Smem`: with `mmap()`, a whole status word through its address.
const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
/// `MOV Smem, dst`: with `mmap()`, a status word read through its address.
const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";

const fn at(reg: u8, bit: u8) -> Place {
    Place::At { reg, bit }
}

/// The frame's register index of a register row.
fn index(r: &status::StatusBit) -> u8 {
    status_index(r.mmr).unwrap()
}

#[test]
fn the_frame_reads_the_registers_table() {
    // every row the frame reads is the delta register's, and the register covers the 64 bits once each
    assert_eq!(STATUS_BITS.len(), 64);
    for reg in 0..4u8 {
        for bit in 0..16u8 {
            let theirs = status_bit(ST_MMRS[usize::from(reg)], bit).unwrap();
            assert_eq!(row(reg, bit), theirs, "ST{reg}_55 bit {bit}");
            assert_eq!((index(theirs), theirs.bit), (reg, bit));
        }
    }
    // SPRU371F Figure 2-16's names, a few positions of each register
    let names = |reg: u8| (0..16u8).map(|b| row(reg, b).rev2).collect::<Vec<_>>();
    assert_eq!(
        &names(0)[9..16],
        ["ACOV1", "ACOV0", "CARRY", "TC2", "TC1", "ACOV3", "ACOV2"]
    );
    assert_eq!(
        &names(1)[5..16],
        [
            "C54CM", "FRCT", "C16", "SXMD", "SATD", "M40", "INTM", "HM", "XF", "CPL", "BRAF"
        ]
    );
    assert_eq!((names(2)[8], names(2)[10], names(2)[15]), ("CDPLC", "RDM", "ARMS"));
    assert_eq!(
        (names(3)[0], names(3)[1], names(3)[7], names(3)[13], names(3)[14]),
        ("SST", "SMUL", "CBERR", "CACLR", "CAEN")
    );
    // every mode names one row, and its revision-2 position is that row's
    for m in Mode::ALL {
        let rows: Vec<_> = STATUS_BITS.iter().filter(|s| s.rev2 == m.name()).collect();
        assert_eq!(rows.len(), 1, "{m:?}");
        assert_eq!(m.rev2(), (index(rows[0]), rows[0].bit), "{m:?}");
    }
}

#[test]
fn each_lead3_position_against_the_register() {
    // the rule, mode by mode: where the firmware's use names the mode; else revision 2's position when the register
    // leaves it revision 2's; else no place, a tagged reading
    for m in Mode::ALL {
        let rev2 = STATUS_BITS.iter().find(|s| s.rev2 == m.name()).unwrap();
        let want = match lead3_bit(m.name()) {
            Some(r) => at(index(r), r.bit),
            None if rev2.role == Role::Rev2 => at(index(rev2), rev2.bit),
            None => {
                let u = unplaced(m).unwrap_or_else(|| panic!("{m:?}: no place and no reading"));
                Place::Fixed(u.value)
            }
        };
        assert_eq!(place(StatusLayout::Lead3, m), want, "{m:?}");
        if let Place::At { reg, bit } = want {
            assert!(unplaced(m).is_none(), "{m:?} is placed");
            let r = row(reg, bit);
            // a placed mode's row is revision 2's bit, or one the firmware's use moved there and names so
            assert!(r.role == Role::Rev2 || r.lead3 == m.name(), "{m:?}: {r:?}");
        }
    }
    // the positions the firmware's code derives (L3-ST1-LAYOUT, L3-ST0-LAYOUT, L3-INTM-BIT10) [D]
    for (m, reg, bit) in [
        (Mode::Sxmd, 1, 0),
        (Mode::Cpl, 1, 8),
        (Mode::Arms, 1, 9),
        (Mode::Intm, 1, 10),
        (Mode::Tc1, 0, 9),
        (Mode::Tc2, 0, 10),
        (Mode::Acov0, 0, 12),
        (Mode::Acov1, 0, 13),
    ] {
        assert_eq!(place(StatusLayout::Lead3, m), at(reg, bit), "{m:?}");
        let r = row(reg, bit);
        assert_eq!((r.role, r.lead3, r.tag), (Role::Moved, m.name(), Tag::D), "{m:?}");
    }
    // the arithmetic modes of ST1_55 bits 1-6 by US 6,658,578's order, the register's [S] reading (L3-ST1-LAYOUT): RDM
    // and SATA leave revision 2's positions (ST2_55 bit 10, ST3_55 bit 5) for them
    for (m, reg, bit) in [
        (Mode::Satd, 1, 1),
        (Mode::M40, 1, 2),
        (Mode::Frct, 1, 3),
        (Mode::Rdm, 1, 4),
        (Mode::Smul, 1, 5),
        (Mode::Sata, 1, 6),
    ] {
        assert_eq!(place(StatusLayout::Lead3, m), at(reg, bit), "{m:?}");
        let r = row(reg, bit);
        assert_eq!((r.role, r.lead3, r.tag), (Role::Moved, m.name(), Tag::S), "{m:?}");
    }
    for (reg, bit) in [(2, 10), (3, 5)] {
        assert_eq!(row(reg, bit).role, Role::Vacated, "{reg}:{bit}");
    }
    // the rest of the Lead3's placed modes: the overflow flags of AC2 and AC3 [S], the circular bits [D/R], the cache
    // bits, and revision 2's positions the firmware has not contradicted [U]
    for (m, reg, bit) in [
        (Mode::Acov2, 0, 15),
        (Mode::Acov3, 0, 14),
        (Mode::Carry, 0, 11),
        (Mode::C16, 1, 7),
        (Mode::Hm, 1, 12),
        (Mode::Xf, 1, 13),
        (Mode::Braf, 1, 15),
        (Mode::Cdplc, 2, 8),
        (Mode::Eallow, 2, 11),
        (Mode::Dbgm, 2, 12),
        (Mode::Clkoff, 3, 2),
        (Mode::Mpnmc, 3, 6),
        (Mode::Hint, 3, 12),
        (Mode::Caclr, 3, 13),
        (Mode::Caen, 3, 14),
        (Mode::Cafrz, 3, 15),
    ] {
        assert_eq!(place(StatusLayout::Lead3, m), at(reg, bit), "{m:?}");
    }
    for n in 0..8u8 {
        assert_eq!(place(StatusLayout::Lead3, Mode::arlc(n)), at(2, n));
    }
    // no two modes share a position; every moved bit of the register is a mode's
    let mut taken = std::collections::BTreeMap::new();
    for m in Mode::ALL {
        if let Place::At { reg, bit } = place(StatusLayout::Lead3, m) {
            assert_eq!(taken.insert((reg, bit), m), None, "{m:?}");
        }
    }
    for r in STATUS_BITS.iter().filter(|r| r.role == Role::Moved) {
        assert_eq!(taken.get(&(index(r), r.bit)).map(|m| m.name()), Some(r.lead3), "{r:?}");
    }
}

#[test]
fn a_mode_with_no_lead3_place_reads_as_the_register_says() {
    let unplaced_modes: Vec<Mode> = LEAD3_UNPLACED.iter().map(|u| u.mode).collect();
    // FRCT, SATD, M40 and SMUL have places by US 6,658,578's mode order
    assert_eq!(unplaced_modes, [Mode::C54cm, Mode::Sst, Mode::Cberr]);
    for u in &LEAD3_UNPLACED {
        let m = u.mode;
        assert_eq!(unplaced(m), Some(u));
        assert_eq!(place(StatusLayout::Lead3, m), Place::Fixed(u.value), "{m:?}");
        // the register gives it no position: no row names it, and its revision-2 bit is another role on the Lead3
        assert!(lead3_bit(m.name()).is_none(), "{m:?}");
        let (reg, bit) = m.rev2();
        assert_ne!(row(reg, bit).role, Role::Rev2, "{m:?}");
        // tagged and citing register rows that exist; a value other than revision 2's reset value is derived from a
        // cited row
        assert!(matches!(u.tag, Tag::D | Tag::S | Tag::U), "{m:?}");
        assert!(!u.why.is_empty(), "{m:?}");
        for id in u.rows {
            assert!(entry(id).is_some(), "{m:?}: no register row {id}");
        }
        if u.value != row(reg, bit).rev2_reset {
            assert!(u.tag == Tag::D && !u.rows.is_empty(), "{m:?}");
        }
    }
    // C54CM: revision 2 resets it to 1; the firmware's compiled code runs as with 0 (L3-ST1-BIT5) [D]
    let c54cm = unplaced(Mode::C54cm).unwrap();
    assert_eq!(
        (c54cm.value, c54cm.tag, c54cm.rows),
        (false, Tag::D, &["L3-ST1-BIT5"][..])
    );
    assert!(row(1, 5).rev2_reset);
    // a write to an unplaced mode is dropped
    let mut r = ngfxe_cpu_c55x::Regs::hardware_reset(StatusLayout::Lead3);
    let before = r;
    for u in &LEAD3_UNPLACED {
        assert!(!status::set(StatusLayout::Lead3, &mut r, u.mode, !u.value));
        assert_eq!(status::get(StatusLayout::Lead3, &r, u.mode), u.value);
    }
    assert_eq!(r, before);
}

#[test]
fn revision_2_is_unchanged() {
    // SPRU371F Figure 2-16 [C:doc]: revision 2's places, written here apart from the delta register's table
    let rev2: [(Mode, u8, u8); 41] = [
        (Mode::Acov1, 0, 9),
        (Mode::Acov0, 0, 10),
        (Mode::Carry, 0, 11),
        (Mode::Tc2, 0, 12),
        (Mode::Tc1, 0, 13),
        (Mode::Acov3, 0, 14),
        (Mode::Acov2, 0, 15),
        (Mode::C54cm, 1, 5),
        (Mode::Frct, 1, 6),
        (Mode::C16, 1, 7),
        (Mode::Sxmd, 1, 8),
        (Mode::Satd, 1, 9),
        (Mode::M40, 1, 10),
        (Mode::Intm, 1, 11),
        (Mode::Hm, 1, 12),
        (Mode::Xf, 1, 13),
        (Mode::Cpl, 1, 14),
        (Mode::Braf, 1, 15),
        (Mode::Ar0lc, 2, 0),
        (Mode::Ar1lc, 2, 1),
        (Mode::Ar2lc, 2, 2),
        (Mode::Ar3lc, 2, 3),
        (Mode::Ar4lc, 2, 4),
        (Mode::Ar5lc, 2, 5),
        (Mode::Ar6lc, 2, 6),
        (Mode::Ar7lc, 2, 7),
        (Mode::Cdplc, 2, 8),
        (Mode::Rdm, 2, 10),
        (Mode::Eallow, 2, 11),
        (Mode::Dbgm, 2, 12),
        (Mode::Arms, 2, 15),
        (Mode::Sst, 3, 0),
        (Mode::Smul, 3, 1),
        (Mode::Clkoff, 3, 2),
        (Mode::Sata, 3, 5),
        (Mode::Mpnmc, 3, 6),
        (Mode::Cberr, 3, 7),
        (Mode::Hint, 3, 12),
        (Mode::Caclr, 3, 13),
        (Mode::Caen, 3, 14),
        (Mode::Cafrz, 3, 15),
    ];
    for (m, reg, bit) in rev2 {
        assert_eq!(place(StatusLayout::Rev2, m), at(reg, bit), "{m:?}");
        assert_eq!(m.rev2(), (reg, bit), "{m:?}");
    }
    // Table 5-6's reset values, the aliases' protected bits, the read-only bits, the ASM field, no idle handshake
    assert_eq!(
        (0..4).map(|r| reset_value(StatusLayout::Rev2, r)).collect::<Vec<_>>(),
        [0x3800, 0x2920, 0x7000, 0x1C00]
    );
    assert_eq!(
        (0..4).map(|r| protected(StatusLayout::Rev2, r)).collect::<Vec<_>>(),
        [0xE000, 1 << 10 | 1 << 5, 0, 0xF0A0]
    );
    assert_eq!((0..4).map(read_only).collect::<Vec<_>>(), [0, 0, 0x6200, 0x0008]);
    assert_eq!(asm_field(StatusLayout::Rev2), Some((1, 0)));
    assert_eq!(
        IDLE_REQUESTS, 0b11,
        "the Lead3's requests, which revision 2 reads as SST and SMUL"
    );
}

#[test]
fn reset_values_by_layout() {
    // the Lead3: each moved mode carries its revision-2 reset value [S]. ST0_55: TC1 (9), TC2 (10), CARRY (11);
    // ST1_55: SXMD (0), INTM (10), revision 2's vacated INTM bit (11), XF (13); the arithmetic modes of bits 1-6 reset
    // to revision 2's 0 (bit 5 is SMUL, not C54CM)
    assert_eq!(
        (0..4).map(|r| reset_value(StatusLayout::Lead3, r)).collect::<Vec<_>>(),
        [0x0E00, 0x2C01, 0x7000, 0x1C00]
    );
    // so every mode placed in both layouts reads after a reset what it reads in revision 2, and the unplaced their
    // fixed values
    let (lead3, rev2) = (
        ngfxe_cpu_c55x::Regs::hardware_reset(StatusLayout::Lead3),
        ngfxe_cpu_c55x::Regs::hardware_reset(StatusLayout::Rev2),
    );
    for m in Mode::ALL {
        let got = status::get(StatusLayout::Lead3, &lead3, m);
        match unplaced(m) {
            Some(u) => assert_eq!(got, u.value, "{m:?}"),
            None => assert_eq!(got, status::get(StatusLayout::Rev2, &rev2, m), "{m:?}"),
        }
    }
    // read through `status::get`: INTM set and ACOV0 clear in both layouts
    for (layout, r) in [(StatusLayout::Lead3, &lead3), (StatusLayout::Rev2, &rev2)] {
        assert!(status::get(layout, r, Mode::Intm), "{layout:?}");
        assert!(!status::get(layout, r, Mode::Acov0), "{layout:?}");
    }
    let (c, _) = core_with(Config::lead3(), &[]);
    assert!(c.intm(), "interrupts are off after the reset");
    assert!(c.mode(Mode::Sxmd) && !c.mode(Mode::Cpl) && !c.mode(Mode::Arms));
    assert!(c.mode(Mode::Tc1) && c.mode(Mode::Tc2) && !c.mode(Mode::Acov0));
    assert!(!c.mode(Mode::C54cm) && !c.mode(Mode::M40));
    let (c, _) = core_with(Config::rev2(), &[]);
    assert!(c.intm() && !c.mode(Mode::M40) && c.mode(Mode::C54cm));
}

#[test]
fn the_firmware_s_c_context_sets_sxmd_cpl_arms_and_intm() {
    // the ST1 word the firmware writes for C code sets bits 0, 8, 9 and 10 (0x0701 at every ISR entry,
    // L3-ST1-LAYOUT): bit by bit with BCLR/BSET k4 on the Lead3 they are SXMD, CPL, ARMS and INTM
    let c_modes = [Mode::Sxmd, Mode::Cpl, Mode::Arms, Mode::Intm];
    let mut a = Asm::default();
    for bit in [0, 8, 9, 10] {
        a.ins(BCLR[1], &[(b'k', bit)], None, &[]);
    }
    for bit in [0, 8, 9, 10] {
        a.ins(BSET[1], &[(b'k', bit)], None, &[]);
    }
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 4);
    for m in c_modes {
        assert!(!c.mode(m), "BCLR clears {m:?}");
    }
    for (i, m) in c_modes.into_iter().enumerate() {
        run(&mut c, &mut bus, 1);
        assert!(c.mode(m), "BSET #{}, ST1_55 sets {m:?}", [0, 8, 9, 10][i]);
    }
    // and nothing else: no revision-2 reading of the same bits
    assert!(!c.mode(Mode::Satd) && !c.mode(Mode::M40) && !c.mode(Mode::C54cm));
    assert_eq!(
        c.regs().intm_window,
        0b1_1110,
        "INTM's values in flight: the next boundary reads the 1 before the BCLR four packets back, the four after it the clear's 0 -- the set's pre-2.2 window over the clear's latency"
    );
    // the whole word through the alias 0x07, as the ISR entries write it: three modes set, bits 11-15 clear, INTM
    // untouched (SPRU371F §2.10.2.8: only BSET/BCLR, INTR, RESET, an interrupt's entry and RETI change it; the ISR
    // entries write the word with INTM already set by the entry)
    let mut a = Asm::default();
    a.ins(MOV_K16_SMEM, &[(b'M', 0x07 << 1), (b'K', 0x0701)], None, &[Qual::Mmap]);
    for (cfg, want) in [
        (Config::lead3(), [true, true, true, false]),
        // revision 2 reads the same word as ASM = 1, SXMD, SATD and INTM (bit 11) clear, M40 left as it was (the
        // alias protects it)
        (Config::rev2(), [true, false, false, false]),
    ] {
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        let lay = cfg.status;
        for m in c_modes {
            status::set(lay, c.regs_mut(), m, false);
        }
        run(&mut c, &mut bus, 1);
        let got = c_modes.map(|m| c.mode(m));
        assert_eq!(got, want, "{lay:?}");
        if lay == StatusLayout::Lead3 {
            assert_eq!(c.regs().st[1], 0x0301);
        } else {
            assert!(c.mode(Mode::Satd) && !c.mode(Mode::M40));
        }
    }
    // ST0_55: the codec library's flags. BSET #9 and #10 set TC1 and TC2, BCLR #12 and #13 clear the overflow flags
    // of AC0 and AC1 (L3-ST0-LAYOUT)
    let mut a = Asm::default();
    a.ins(BSET[0], &[(b'k', 9)], None, &[]);
    a.ins(BSET[0], &[(b'k', 10)], None, &[]);
    a.ins(BCLR[0], &[(b'k', 12)], None, &[]);
    a.ins(BCLR[0], &[(b'k', 13)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    for m in [Mode::Tc1, Mode::Tc2] {
        c.set_mode(m, false);
    }
    for m in [Mode::Acov0, Mode::Acov1] {
        c.set_mode(m, true);
    }
    run(&mut c, &mut bus, 4);
    assert!(c.mode(Mode::Tc1) && c.mode(Mode::Tc2));
    assert!(!c.mode(Mode::Acov0) && !c.mode(Mode::Acov1));
}

#[test]
fn the_st0_alias_hides_nothing_on_the_lead3() {
    // the any-overflow test reads ST0_55 bits 12-15 through the alias 0x06 and the routine after it clears them there
    // (L3-ALIAS-OPEN) [D]: on the Lead3 the alias shows and clears all four overflow flags; revision 2's alias shows 0
    // for its protected bits 13-15 and keeps them
    let acov = [Mode::Acov0, Mode::Acov1, Mode::Acov2, Mode::Acov3];
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', 0x06 << 1), (b'D', 9)], None, &[Qual::Mmap]); // MOV mmap(@ST0), AR1
    a.ins(MOV_K16_SMEM, &[(b'M', 0x06 << 1), (b'K', 0)], None, &[Qual::Mmap]); // MOV #0, mmap(@ST0)
    for (cfg, shown, kept) in [(Config::lead3(), 0xF000, 0), (Config::rev2(), 0x1000, 0xE000)] {
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        for m in acov {
            c.set_mode(m, true);
        }
        let flags = c.regs().status(0) & 0xF000;
        run(&mut c, &mut bus, 2);
        assert_eq!(c.regs().ar[1] & 0xF000, flags & shown, "{:?}: read", cfg.status);
        assert_eq!(c.regs().status(0) & 0xF000, flags & kept, "{:?}: cleared", cfg.status);
    }
    // on the Lead3 the four flags are bits 12-15
    let (mut c, _) = core_with(Config::lead3(), &[]);
    for m in acov {
        c.set_mode(m, true);
    }
    assert_eq!(c.regs().status(0) & 0xF000, 0xF000);
}

#[test]
fn bset_and_bclr_go_through_the_layout() {
    for (cfg, intm_bit) in [(Config::lead3(), 10), (Config::rev2(), 11)] {
        let mut a = Asm::default();
        a.ins(BCLR[1], &[(b'k', intm_bit)], None, &[]);
        a.ins(BSET[1], &[(b'k', 10)], None, &[]);
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        run(&mut c, &mut bus, 1);
        assert!(!c.intm(), "{:?}: BCLR #{intm_bit} clears INTM", cfg.status);
        run(&mut c, &mut bus, 1);
        // bit 10: the Lead3's INTM, revision 2's M40
        assert_eq!(c.intm(), cfg.status == StatusLayout::Lead3);
        assert_eq!(c.mode(Mode::M40), cfg.status == StatusLayout::Rev2);
    }
    // every register, every bit: BSET sets exactly it and BCLR clears exactly it, except the read-only bits; CACLR,
    // whose flush completes at once in both layouts (revision 2's protocol, L3-CACLR-ACK); revision 2's ASM field while
    // C54CM = 1, its reset value (SPRU371F §2.10.2.1: the bit instructions "do not affect this bit field"); and CBERR
    // where the layout places it, which a write never sets (§2.10.4.4: "Writing a 1 to the CBERR bit has no effect")
    for cfg in [Config::lead3(), Config::rev2()] {
        let cberr = match place(cfg.status, Mode::Cberr) {
            Place::At { reg, bit } => Some((reg, u32::from(bit))),
            _ => None,
        };
        let Place::At {
            reg: caclr_reg,
            bit: caclr_bit,
        } = place(cfg.status, Mode::Caclr)
        else {
            panic!("CACLR has a place in both layouts");
        };
        for reg in 0..4u8 {
            for bit in 0..16u32 {
                let mut a = Asm::default();
                a.ins(BSET[usize::from(reg)], &[(b'k', bit)], None, &[]);
                a.ins(BCLR[usize::from(reg)], &[(b'k', bit)], None, &[]);
                let (mut c, mut bus) = core_with(cfg, &a.bytes);
                let v0 = c.regs().status(reg);
                run(&mut c, &mut bus, 1);
                let v1 = c.regs().status(reg);
                run(&mut c, &mut bus, 1);
                let v2 = c.regs().status(reg);
                let asm = asm_field(cfg.status)
                    .is_some_and(|(r, lsb)| r == reg && (u32::from(lsb)..u32::from(lsb) + 5).contains(&bit))
                    && c.mode(Mode::C54cm);
                let held = read_only(reg) & (1 << bit) != 0
                    || (reg, bit) == (caclr_reg, u32::from(caclr_bit))
                    || asm
                    || cberr == Some((reg, bit));
                let what = format!("{:?}: ST{reg}_55 bit {bit}", cfg.status);
                assert_eq!(v1, if held { v0 } else { v0 | 1 << bit }, "BSET, {what}");
                assert_eq!(v2, if held { v0 } else { v0 & !(1 << bit) }, "BCLR, {what}");
            }
        }
    }
}

#[test]
fn st0_s_dp_field_is_dp() {
    let mut a = Asm::default();
    a.ins("01111000 kkkkkkkk kkkkkkkk xxx0000x", &[(b'k', 0xAB80)], None, &[]); // MOV #0AB80h, DP
    a.ins(BSET[0], &[(b'k', 0)], None, &[]); // BSET #0, ST0_55: DP(7)
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().status(0) & 0x1FF, 0xAB80 >> 7);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().dp, 0xAB80 | 0x80);
    // the view is the register's reading too: ST0_55 bits 8-0 are DP(15-7), revision 2's position on the Lead3 [U]
    for bit in 0..9u8 {
        let r = row(0, bit);
        assert_eq!((r.rev2, r.role), (format!("DP bit {}", bit + 7).as_str(), Role::Rev2));
    }
}

#[test]
fn the_aliases_and_the_read_only_bits() {
    // revision 2: ST1 at 0x07 protects M40 and C54CM (Figure 2-16's highlighted bits); the Lead3: nothing [S]
    assert_eq!(protected(StatusLayout::Rev2, 1), 1 << 10 | 1 << 5);
    assert_eq!(protected(StatusLayout::Rev2, 0), 0xE000);
    assert_eq!(protected(StatusLayout::Rev2, 3), 0xF0A0);
    for r in 0..4 {
        assert_eq!(protected(StatusLayout::Lead3, r), 0);
    }
    assert_eq!((read_only(2), read_only(3)), (0x6200, 0x0008));
    // (bit 10: M40 under revision 2, protected at the alias; INTM on the Lead3, which no data write changes)
    for (cfg, want_bit10) in [(Config::rev2(), false), (Config::lead3(), false)] {
        let mut a = Asm::default();
        // MOV #0, mmap(@ST1): the alias; then MOV #-1, mmap(@ST1)
        a.ins(
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', 0x07 << 1), (b'K', 0)],
            None,
            &[Qual::Mmap],
        );
        a.ins(
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', 0x07 << 1), (b'K', 0xFF)],
            None,
            &[Qual::Mmap],
        );
        // ... and ST2_55 at its C55x address 0x4B: its reserved bits hold
        a.ins(
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', 0x4B << 1), (b'K', 0)],
            None,
            &[Qual::Mmap],
        );
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        let before = c.regs().st[1];
        run(&mut c, &mut bus, 1);
        let intm = match cfg.status {
            StatusLayout::Rev2 => 1 << 11,
            StatusLayout::Lead3 => 1 << 10,
        };
        let keep = protected(cfg.status, 1) | intm;
        assert_eq!(c.regs().st[1], before & keep, "{:?}", cfg.status);
        run(&mut c, &mut bus, 1);
        assert_eq!(c.regs().st[1] & (1 << 10) != 0, want_bit10 || before & (1 << 10) != 0);
        run(&mut c, &mut bus, 1);
        assert_eq!(
            c.regs().st[2],
            0x7000,
            "ST2_55 bits 14-13 read 11b, bit 9 0; DBGM (bit 12, 1 after the reset) kept"
        );
    }
}

#[test]
fn writes_to_st2_55_do_not_affect_dbgm() {
    // SPRU371F §2.10.3.4 (edition F): only BSET/BCLR DBGM, an interrupt's entry and RETI change it
    for cfg in [Config::rev2(), Config::lead3()] {
        let Place::At { reg: 2, bit } = place(cfg.status, Mode::Dbgm) else {
            panic!("DBGM is in ST2_55 in both layouts");
        };
        let mut a = Asm::default();
        a.ins(BCLR[2], &[(b'k', u32::from(bit))], None, &[]); // BCLR DBGM
        a.ins(MOV_K16_SMEM, &[(b'M', 0x4B << 1), (b'K', 0xFFFF)], None, &[Qual::Mmap]); // MOV #0FFFFh, mmap(@ST2_55): every writable bit but DBGM
        a.ins(BSET[2], &[(b'k', u32::from(bit))], None, &[]); // BSET DBGM
        a.ins(MOV_K16_SMEM, &[(b'M', 0x4B << 1), (b'K', 0)], None, &[Qual::Mmap]); // MOV #0, mmap(@ST2_55)
        let (mut c, mut bus) = core_with(cfg, &a.bytes);
        let dbgm = |c: &ngfxe_cpu_c55x::Lead3<ngfxe_cpu_c55x::BareBus>| c.regs().st[2] & (1 << bit) != 0;
        run(&mut c, &mut bus, 1);
        assert!(!dbgm(&c), "BCLR clears it");
        run(&mut c, &mut bus, 1);
        assert!(!dbgm(&c), "a write of 1 leaves it clear, {:?}", cfg.status);
        assert_eq!(c.regs().st[2] & 0x00FF, 0x00FF, "the other writable bits written");
        run(&mut c, &mut bus, 1);
        assert!(dbgm(&c), "BSET sets it");
        run(&mut c, &mut bus, 1);
        assert!(dbgm(&c), "a write of 0 leaves it set, {:?}", cfg.status);
    }
}

#[test]
fn mmr_37h_acknowledges_the_idle_handshake() {
    // BSET #0, ST3_55; BTST #0, mmap(@37h), TC1; BCLR #0, ST3_55; BTST #0, mmap(@37h), TC2
    let btst = "11011100 MMMMMMMM kkkkxx00";
    let btst2 = "11011100 MMMMMMMM kkkkxx01";
    let mut a = Asm::default();
    a.ins(BSET[3], &[(b'k', 0)], None, &[]);
    a.ins(btst, &[(b'M', 0x37 << 1), (b'k', 0)], None, &[Qual::Mmap]);
    a.ins(BCLR[3], &[(b'k', 0)], None, &[]);
    a.ins(btst2, &[(b'M', 0x37 << 1), (b'k', 0)], None, &[Qual::Mmap]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    c.set_mode(Mode::Tc1, false);
    c.set_mode(Mode::Tc2, false);
    run(&mut c, &mut bus, 4);
    assert!(c.mode(Mode::Tc1), "0x37 bit 0 reads 1 while ST3_55 bit 0 is set");
    assert!(!c.mode(Mode::Tc2), "and 0 once it is clear");
    assert!(!c.mode(Mode::Sst), "the Lead3 has no SST where the handshake sits");
    // revision 2: 0x37 is a plain register and ST3_55 bit 0 is SST
    let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
    c.set_mode(Mode::Tc1, false);
    c.set_mode(Mode::Tc2, false);
    run(&mut c, &mut bus, 2);
    assert!(!c.mode(Mode::Tc1) && c.mode(Mode::Sst));
}

#[test]
fn an_intm_set_opens_the_pre_2_2_window() {
    // BCLR INTM, five NOPs (the clear's latency), BSET INTM, six NOPs
    let mut a = Asm::default();
    a.ins(BCLR[1], &[(b'k', 10)], None, &[]);
    for _ in 0..5 {
        a.ins("0010000E", &[], None, &[]); // NOP
    }
    a.ins(BSET[1], &[(b'k', 10)], None, &[]);
    for _ in 0..6 {
        a.ins("0010000E", &[], None, &[]); // NOP
    }
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 1);
    // the clear reaches acceptance at the sixth boundary after its bundle: the five before it read INTM's 1
    assert_eq!(c.regs().intm_window, 0b1_1111);
    run(&mut c, &mut bus, 5);
    assert_eq!(c.regs().intm_window, 0);
    run(&mut c, &mut bus, 1);
    // five boundaries follow the set's bundle inside the window: the firmware's pad of four NOPs and the one before its
    // section's first instruction (SPRU371F §2.10.2.8), each reading INTM's 0 from before it
    assert_eq!(c.regs().intm_window, 0b1_1111);
    run(&mut c, &mut bus, 4);
    assert_eq!(c.regs().intm_window, 1);
    run(&mut c, &mut bus, 1);
    assert_eq!(c.regs().intm_window, 0);
    // revision 2.2 counts the window too, only to report what it would have let in (the P unit's tripwire)
    let (mut c, mut bus) = core_with(
        Config {
            intm: ngfxe_cpu_c55x::IntmWindow::Rev22,
            ..Config::lead3()
        },
        &a.bytes,
    );
    run(&mut c, &mut bus, 7);
    assert_eq!(c.regs().intm_window, 0b1_1111);
}

#[test]
fn the_asm_field_is_a_signed_shift_count() {
    // revision 2: ST1_55 bits 4-0 (SPRU371F §2.10.2.1)
    let mut core = ngfxe_cpu_c55x::Core::new(Config::rev2());
    let mut bus = ngfxe_cpu_c55x::BareBus::new();
    for (field, want) in [(0x00, 0), (0x0F, 15), (0x10, -16), (0x1F, -1)] {
        core.regs.st[1] = (core.regs.st[1] & !0x1F) | field;
        let x = ngfxe_cpu_c55x::Exec::new(&mut core, &mut bus, 0, 0);
        assert_eq!(x.asm(), want, "ASM {field:05b}");
    }
    // the Lead3 holds SXMD and four arithmetic modes of unknown name there (L3-ST1-LAYOUT): the field has no place
    assert_eq!(asm_field(StatusLayout::Lead3), None);
    let mut core = ngfxe_cpu_c55x::Core::new(Config::lead3());
    for field in [0x00, 0x0F, 0x10, 0x1F] {
        core.regs.st[1] = (core.regs.st[1] & !0x1F) | field;
        let x = ngfxe_cpu_c55x::Exec::new(&mut core, &mut bus, 0, 0);
        assert_eq!(x.asm(), 0, "ST1_55 bits 4-0 = {field:05b}");
    }
}

#[test]
fn c54cm_ties_t2_to_asm() {
    // SPRU371F §2.10.2.1, with C54CM = 1: "whenever T2 is loaded, the five least significant bits are copied to ASM"; a
    // write of ST1 at its alias 0007h sign-extends ASM into T2; "clear/set status register bit instructions do not
    // affect this bit field". With C54CM = 0 none of it: T2 is a general register and BSET reaches the bits.
    for c54 in [true, false] {
        let mut a = Asm::default();
        a.ins("0011110E kkkkDDDD", &[(b'k', 0xB), (b'D', 6)], None, &[]); // MOV #11, T2
        a.ins(BSET[1], &[(b'k', 4)], None, &[]); // BSET #4, ST1_55
        let (mut c, mut bus) = core_with(Config::rev2(), &a.bytes);
        assert!(c.set_mode(Mode::C54cm, c54));
        c.regs_mut().st[1] &= !0x1F;
        run(&mut c, &mut bus, 1);
        let asm = c.regs().st[1] & 0x1F;
        assert_eq!(
            (c.regs().t[2], asm),
            (0xB, if c54 { 0xB } else { 0 }),
            "C54CM {c54}: T2 loaded"
        );
        run(&mut c, &mut bus, 1);
        let asm = c.regs().st[1] & 0x1F;
        assert_eq!(asm, if c54 { 0xB } else { 0x10 }, "C54CM {c54}: BSET #4, ST1_55");
        // ST1 through 0007h: ASM = 10011b, T2 its sign extension (C54CM = 1) or untouched
        let st1 = c.regs().st[1];
        c.poke(&mut bus, 0x0007, (st1 & !0x1F) | 0x13).unwrap();
        assert_eq!(c.regs().t[2], if c54 { 0xFFF3 } else { 0xB }, "C54CM {c54}: 0007h");
    }
    // the Lead3 has no ASM field: T2 is a general register there
    let mut a = Asm::default();
    a.ins("0011110E kkkkDDDD", &[(b'k', 0xB), (b'D', 6)], None, &[]);
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    let st1 = c.regs().st[1];
    run(&mut c, &mut bus, 1);
    assert_eq!((c.regs().t[2], c.regs().st[1]), (0xB, st1));
}
