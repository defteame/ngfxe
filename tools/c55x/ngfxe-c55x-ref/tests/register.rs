// SPDX-License-Identifier: MPL-2.0

//! The reference held to the Lead3 delta register (`ngfxe-c55x-deltas`), the only artefact both sides receive:
//! the per-bit status table in both its columns (revision 2's, against this crate's own transcription of SPRU371F
//! Figure 2-16, and the Lead3's), the adopted encodings, the rows' behaviours (the MMRs, the idle handshake, `IDLE`
//! with ICR = 0, the stacks, `HI(ACx) = TAx`'s cleared low word, `uns(Tx * Smem)`'s unsigned multiply), and the
//! soft-dual rows (`L3-SD-*`: their kinds, the heads' lengths, the patterns' fields, the refusals by name, the numbers
//! the drivers report the packets under).

mod support;

use ngfxe_c55x_deltas::{Access as RegAccess, ENTRIES, Kind, Role, STATUS_BITS, Standing, Tag, entry};
use ngfxe_c55x_ref::decode::{DELTA_FORMS, Decoder, delta_row};
use ngfxe_c55x_ref::model::status::{Flag, fixed_read, hw_reset, place, protected_mask, writable};
use ngfxe_c55x_ref::model::{Config, Reference};
use ngfxe_c55x_ref::shared::{Lines, Memory, Outcome, PageModel, RawDecode, RowId, Stop};
use support::*;

const R: PageModel = PageModel::Rev2;
const L3: PageModel = PageModel::Lead3Mdp;

/// A status name (the register's spelling) as this crate's flag.
fn flag_of(name: &str) -> Option<Flag> {
    let n = |s: &str| s.parse::<u8>().ok();
    Some(match name {
        "CARRY" => Flag::Carry,
        "TC1" => Flag::Tc1,
        "TC2" => Flag::Tc2,
        "BRAF" => Flag::Braf,
        "CPL" => Flag::Cpl,
        "XF" => Flag::Xf,
        "HM" => Flag::Hm,
        "INTM" => Flag::Intm,
        "M40" => Flag::M40,
        "SATD" => Flag::Satd,
        "SXMD" => Flag::Sxmd,
        "C16" => Flag::C16,
        "FRCT" => Flag::Frct,
        "C54CM" => Flag::C54cm,
        "ARMS" => Flag::Arms,
        "DBGM" => Flag::Dbgm,
        "EALLOW" => Flag::Eallow,
        "RDM" => Flag::Rdm,
        "CDPLC" => Flag::Cdplc,
        "CAFRZ" => Flag::Cafrz,
        "CAEN" => Flag::Caen,
        "CACLR" => Flag::Caclr,
        "HINT" => Flag::Hint,
        "CBERR" => Flag::Cberr,
        "MPNMC" => Flag::Mpnmc,
        "SATA" => Flag::Sata,
        "CLKOFF" => Flag::Clkoff,
        "SMUL" => Flag::Smul,
        "SST" => Flag::Sst,
        s if s.starts_with("ACOV") => Flag::Acov(n(&s[4..])?),
        s if s.starts_with("AR") && s.ends_with("LC") => Flag::Arlc(n(&s[2..s.len() - 2])?),
        s if s.starts_with("IDLE_REQ") => Flag::IdleReq(n(&s[8..])?),
        _ => return None,
    })
}

fn reg_index(name: &str) -> usize {
    match name {
        "ST0_55" => 0,
        "ST1_55" => 1,
        "ST2_55" => 2,
        "ST3_55" => 3,
        _ => panic!("no status register {name}"),
    }
}

const MODES: [Flag; 6] = [Flag::Satd, Flag::M40, Flag::Frct, Flag::Rdm, Flag::Smul, Flag::Sata];

/// Every flag this crate knows, to find what a position holds.
fn all_flags() -> Vec<Flag> {
    let mut v = vec![
        Flag::Carry,
        Flag::Tc1,
        Flag::Tc2,
        Flag::Braf,
        Flag::Cpl,
        Flag::Xf,
        Flag::Hm,
        Flag::Intm,
        Flag::M40,
        Flag::Satd,
        Flag::Sxmd,
        Flag::C16,
        Flag::Frct,
        Flag::C54cm,
        Flag::Arms,
        Flag::Dbgm,
        Flag::Eallow,
        Flag::Rdm,
        Flag::Cdplc,
        Flag::Cafrz,
        Flag::Caen,
        Flag::Caclr,
        Flag::Hint,
        Flag::Cberr,
        Flag::Mpnmc,
        Flag::Sata,
        Flag::Clkoff,
        Flag::Smul,
        Flag::Sst,
    ];
    v.extend((0..4).map(Flag::Acov));
    v.extend((0..8).map(Flag::Arlc));
    v.extend((0..2).map(Flag::IdleReq));
    v
}

fn holder(model: PageModel, reg: usize, bit: u8) -> Option<Flag> {
    all_flags().into_iter().find(|f| place(model, *f) == Some((reg, bit)))
}

/// Revision 2's columns: the register's transcription of SPRU371F Figure 2-16 and this crate's agree bit for bit —
/// the name at each position, the value after reset, the read-only bits and the alias protection.
#[test]
fn revision_2s_columns_agree_with_this_transcription() {
    let reset = hw_reset(R, false);
    for b in &STATUS_BITS {
        let r = reg_index(b.register);
        let what = format!("{} bit {} ({})", b.register, b.bit, b.rev2);
        if let Some(f) = flag_of(b.rev2) {
            assert_eq!(place(R, f), Some((r, b.bit)), "{what}");
        }
        assert_eq!(reset[r] >> b.bit & 1 == 1, b.rev2_reset, "{what}: the reset value");
        assert_eq!(
            protected_mask(R, r) >> b.bit & 1 == 1,
            b.rev2_protected,
            "{what}: the alias protection"
        );
        let (fixed, _) = fixed_read(R, r);
        if fixed >> b.bit & 1 == 1 {
            assert_eq!(b.rev2_access, RegAccess::ReadOnly, "{what}: read-only here");
        }
    }
}

/// The Lead3's column: every position the register names holds that flag here; a vacated or latched position holds
/// none; the idle requests sit at bits 0-1 of ST3. The arithmetic modes of ST1 bits 1-6 are the register's
/// (US 6,658,578's order, `L3-ST1-LAYOUT` [S]), so RDM's and SATA's revision-2 positions are vacated there.
#[test]
fn the_lead3_column_is_the_registers() {
    let mut modes_seen = Vec::new();
    for b in &STATUS_BITS {
        let r = reg_index(b.register);
        let what = format!("{} bit {} ({:?})", b.register, b.bit, b.role);
        let here = holder(L3, r, b.bit);
        match b.role {
            Role::Moved => {
                assert_eq!(here, flag_of(b.lead3), "{what}");
                if let Some(f) = here.filter(|f| MODES.contains(f)) {
                    assert_eq!((r, b.tag), (1, Tag::S), "{what}: a mode by the patent's order");
                    modes_seen.push(f);
                }
            }
            Role::Rev2 => {
                let name = if b.lead3.is_empty() { b.rev2 } else { b.lead3 };
                assert_eq!(here, flag_of(name), "{what}");
            }
            Role::IdleRequest(n) => assert_eq!(here, Some(Flag::IdleReq(n)), "{what}"),
            Role::Mode => panic!("{what}: the register names every mode position"),
            Role::Latched | Role::Vacated => assert_eq!(here, None, "{what}"),
        }
    }
    modes_seen.sort_by_key(|f| format!("{f:?}"));
    modes_seen.dedup();
    assert_eq!(modes_seen.len(), 6, "each mode once");
    // the positions the firmware fixes, by name
    for name in ["SXMD", "CPL", "ARMS", "INTM", "TC1", "TC2", "ACOV0", "ACOV1"] {
        let b = ngfxe_c55x_deltas::lead3_bit(name).expect("the register places it");
        assert_eq!(
            place(L3, flag_of(name).unwrap()),
            Some((reg_index(b.register), b.bit)),
            "{name}"
        );
    }
    // no C54CM on the Lead3 (L3-ST1-BIT5), and INTM and DBGM are not written by data moves in either model
    assert_eq!(place(L3, Flag::C54cm), None);
    for model in [R, L3] {
        let (r, b) = place(model, Flag::Intm).unwrap();
        assert_eq!(writable(model, r) >> b & 1, 0);
    }
}

/// Each adopted encoding the decoder carries is a register row adopted as an encoding, with the register's own bit
/// pattern for that form.
#[test]
fn the_delta_forms_are_the_registers() {
    for f in &DELTA_FORMS {
        let e = entry(f.id).unwrap_or_else(|| panic!("{} is not a register row", f.id));
        assert_eq!((e.kind, e.standing), (Kind::Encoding, Standing::Adopted), "{}", f.id);
        let forms: Vec<String> = e
            .pattern
            .split(';')
            .map(|p| {
                p.split('(')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect()
            })
            .collect();
        let mine: String = f.pat.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(forms[usize::from(f.form)], mine, "{} form {}", f.id, f.form);
    }
}

/// The shared numbering, one home (`shared::RowId`): a Table 6-1 row's ordinal is its index + 1, an adopted form's
/// number 1000 + 16 x its register row's index + the form, and only the latter is a delta.
#[test]
fn the_shared_row_numbers() {
    assert_eq!((RowId::table(0), RowId::table(392)), (RowId(1), RowId(393)));
    assert!(!RowId::table(392).is_delta());
    for f in &DELTA_FORMS {
        let i = ENTRIES.iter().position(|e| e.id == f.id).unwrap();
        let row = delta_row(f.id, f.form);
        assert_eq!(
            row,
            RowId(1000 + 16 * i as u16 + u16::from(f.form)),
            "{} form {}",
            f.id,
            f.form
        );
        assert!(row.is_delta());
    }
}

/// `MDP05 = #40h` (16 04 01) decodes under the Lead3 only; each of the register's adopted forms under its own page
/// model: the Lead3's, the tools' form under revision 2, `nop_16` under both.
#[test]
fn the_delta_forms_decode_under_their_own_model() {
    let (l3, r2) = (Decoder::new(L3), Decoder::new(R));
    let k7 = [0x16, 0x04, 0x01];
    assert!(matches!(l3.decode(&k7), RawDecode::Insn(i) if i.row == delta_row("L3-MDP-K7", 0) && i.len == 3));
    assert!(matches!(r2.decode(&k7), RawDecode::Unknown { head: 0x16, .. }));
    for f in &DELTA_FORMS {
        let row = delta_row(f.id, f.form).0;
        assert!(f.is_in(L3) || f.is_in(R), "{}", f.syn);
        for (model, d) in [(L3, &l3), (R, &r2)] {
            assert_eq!(d.has_row(row), f.is_in(model), "{}", f.syn);
            if !f.is_in(model) {
                continue;
            }
            let vals: Vec<u32> = d.layout(row).fields.iter().map(|_| 0).collect();
            let bytes = enc(model, row, &vals);
            assert!(
                matches!(d.decode(&bytes), RawDecode::Insn(i) if i.row.0 == row),
                "{}",
                f.syn
            );
        }
    }
}

/// The adopted encodings execute: `MDP05 = #1` then `T0 = *AR1` reads page 1; `MDP67 = *AR0` pages AR6;
/// `*AR2 = MDP05` stores it; `nop_16` is two bytes of nothing.
#[test]
fn the_delta_forms_execute() {
    let mut st = state(L3);
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.ar[2] = 0x0400;
    st.ar[6] = 0x0500;
    let mut mm = Memory::new(7);
    mm.set_data(0x01_0300, 0x1234);
    mm.set_data(0x01_0200, 0x0002); // AR0 pages through MDP05 = 1 by then
    mm.set_data(0x02_0500, 0x5678);
    let row = |id: &str, form: u8| delta_row(id, form).0;
    let code = [
        enc(L3, row("L3-MDP-K7", 0), &[0, 1]),
        enc(L3, 229, &[tr(0), ar(1)]),
        enc(L3, row("L3-MDP-LOAD", 1), &[ar(0)]),
        enc(L3, 229, &[tr(1), ar(6)]),
        enc(L3, row("L3-NOP16", 0), &[0]),
        enc(L3, row("L3-MDP-STORE", 0), &[ar(2)]),
    ]
    .concat();
    let mut m = machine(L3, st, mm, &code);
    steps(&mut m, 6);
    assert_eq!((m.st.mdp05, m.st.mdp67, m.st.t[0], m.st.t[1]), (1, 2, 0x1234, 0x5678));
    assert_eq!(m.mem.data_word(0x01_0400), 1);
    assert_eq!(m.st.pc, CODE + code.len() as u32);
}

/// Revision 2 has the page registers' loads with an effect of their own (`R2-MDP-LOAD`): `MDP67 = *AR0` sets AR6H and
/// AR7H and leaves the low halves, so `AR7 = *AR1` behind it makes XAR7 whole; `MDP05 = *AR0` sets AR0H to AR5H, the
/// operand's own pointer's page among them. The constant and the store are no encodings there.
#[test]
fn the_page_loads_set_the_pointers_page_parts_on_revision_2() {
    let load = |form: u8| enc(R, delta_row("L3-MDP-LOAD", form).0, &[ar(0)]);
    let mut st = state(R);
    st.arh = [1, 1, 2, 3, 4, 5, 0x7F, 0x7F];
    (st.ar[0], st.ar[1], st.ar[6], st.ar[7]) = (0x0200, 0x0300, 0x1111, 0x7777);
    let mut mm = Memory::new(7);
    mm.set_data(0x01_0200, 0xFF92); // the page's 7 bits: 12h
    mm.set_data(0x01_0300, 0x3456);
    let code = [load(1), enc(R, 229, &[8 + 7, ar(1)]), load(0)].concat();
    let mut m = machine(R, st, mm, &code);
    steps(&mut m, 2);
    assert_eq!(m.st.arh, [1, 1, 2, 3, 4, 5, 0x12, 0x12]);
    assert_eq!((m.st.ar[6], m.st.ar[7]), (0x1111, 0x3456));
    steps(&mut m, 1);
    assert_eq!(m.st.arh, [0x12; 8]);
    assert_eq!((m.st.mdp05, m.st.mdp67, m.st.ar[0]), (0, 0, 0x0200));
    let r2 = Decoder::new(R);
    for (id, form) in [
        ("L3-MDP-K7", 0),
        ("L3-MDP-K7", 1),
        ("L3-MDP-STORE", 0),
        ("L3-MDP-STORE", 1),
    ] {
        assert!(!r2.has_row(delta_row(id, form).0), "{id}");
    }
}

/// The Lead3's MMRs (`L3-MMR-*`, `L3-ALIAS-OPEN`): ST2 at 4Bh, SSP at 4Ch; 37h returns the idle requests and the cache
/// clear once acted on, and a write changes nothing (the firmware's handlers write it back when they restore their
/// context: the trace replay); a write to 5Ch stops in both models; the alias 06h is a plain view of ST0 under the
/// Lead3 (its ACOV bits, which revision 2 protects there, read and write).
#[test]
fn the_lead3_mmrs() {
    let mut st = state(L3);
    st.st[2] = 0x7111;
    st.ssp = 0x3800;
    st.st[3] |= 0x0003;
    st.idle_ack = 0x3;
    let code = [
        enc(L3, 229, &[tr(0), 0x4B << 1]),
        enc(L3, 229, &[tr(1), 0x4C << 1]),
        enc(L3, 229, &[tr(2), 0x37 << 1]),
    ]
    .concat();
    let mut m = machine(L3, st.clone(), Memory::new(1), &code);
    steps(&mut m, 3);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.t[2]), (0x7111, 0x3800, 0x0003));
    let mut m = machine(L3, st.clone(), Memory::new(1), &enc(L3, 238, &[tr(0), 0x37 << 1]));
    let before = m.st.clone();
    assert_eq!(m.step(&Lines::default()), Outcome::Retired);
    assert_eq!(
        (m.st.st, m.st.idle_ack),
        (before.st, before.idle_ack),
        "a write to 37h changes nothing"
    );
    // 5Ch: a reserved word reads 0 and a write stops (`L3-MMR-5C`, `L3-MMR-RSVD`; `R2-MMR-RSVD`)
    for model in [R, L3] {
        let mut st = state(model);
        st.t[0] = 0xBEEF;
        let mut m = machine(model, st, Memory::new(1), &enc(model, 229, &[tr(0), 0x5C << 1]));
        assert_eq!(m.step(&Lines::default()), Outcome::Retired);
        assert_eq!(m.st.t[0], 0, "T0 = @5Ch, {model:?}");
        let mut m = machine(
            model,
            state(model),
            Memory::new(1),
            &enc(model, 238, &[tr(0), 0x5C << 1]),
        );
        assert!(matches!(
            m.step(&Lines::default()),
            Outcome::Stop(Stop::UnknownMmr { .. })
        ));
    }
    // ACOV2 (ST0 bit 15) through the alias: revision 2 hides it, the Lead3 shows it
    for (model, want) in [(R, 0u16), (L3, 0x8000)] {
        let mut s = state(model);
        setf(model, &mut s, Flag::Acov(2), true);
        let mut m = machine(model, s, Memory::new(1), &enc(model, 229, &[tr(0), 0x06 << 1]));
        step_ok(&mut m);
        assert_eq!(m.st.t[0] & 0x8000, want, "{model:?}");
    }
}

/// `L3-MMR-05` [S]: under the Lead3 a read of MMR 05h, a word reserved for test (US 6,658,578 Table 13 [R]; SPRU371F
/// Table 2-2 [C]), returns 0 and a write stops as an unknown MMR; revision 2 does the same (`R2-MMR-RSVD`). The reads:
/// `T0 = @05h`, and the register's firmware evidence with this test's own values -- a reset copying ten words through a
/// pointer still 0, `repeat(#9)` over `*AR4+ = *AR5+` (pp. 5-361, 5-254) from AR5 = 0 in page 1 (the MMRs are in every
/// main data page under the Lead3), which copies MMRs 00h-09h and goes on. The writes, each a stop that changes
/// nothing: `@05h = T0`, `*AR5 = T0` in page 1, and `*AR5 = *AR5 | #0F000h` (p. 5-56), whose read finds 0 and whose
/// write stops.
#[test]
fn mmr_05_reads_0_and_a_write_stops() {
    let e = entry("L3-MMR-05").expect("L3-MMR-05");
    assert_eq!(
        (e.kind, e.standing, e.tag, e.knob),
        (Kind::Mmr, Standing::Adopted, Tag::S, "")
    );
    let unknown_05 =
        |o: &Outcome| matches!(o, Outcome::Stop(Stop::UnknownMmr { pc: CODE, addr }) if addr & 0xFFFF == 0x05);
    let mut st = state(L3);
    st.t[0] = 0xBEEF;
    let mut m = machine(L3, st, Memory::new(1), &enc(L3, 229, &[tr(0), 0x05 << 1]));
    assert_eq!(m.step(&Lines::default()), Outcome::Retired, "T0 = @05h");
    assert_eq!(m.st.t[0], 0, "T0 = @05h");
    // the copy: IER0 (00h) and AC0 (08h, 09h) hold values of their own, the ten words it lands in FFFFh
    let mut st = state(L3);
    (st.mdp05, st.ar[5], st.ar[4]) = (1, 0x0000, 0x0300);
    (st.ier[0], st.ac[0]) = (0x1234, 0x00_5678_9ABC);
    let mut mm = Memory::new(1);
    for a in 0x01_0300..0x01_030A {
        mm.set_data(a, 0xFFFF);
    }
    let code = [enc(L3, 98, &[0, 9]), enc(L3, 175, &[5, 1, 4, 1])].concat();
    let mut m = machine(L3, st, mm, &code);
    steps(&mut m, 11);
    let copied: Vec<u16> = (0x01_0300..0x01_030A).map(|a| m.mem.data_word(a)).collect();
    assert_eq!(
        (copied[0], copied[5], copied[8], copied[9]),
        (0x1234, 0, 0x9ABC, 0x5678),
        "{copied:04X?}"
    );
    assert_eq!(
        (m.st.ar[5], m.st.ar[4], m.st.pc),
        (0x000A, 0x030A, CODE + code.len() as u32)
    );
    // the writes
    let mut st = state(L3);
    (st.mdp05, st.ar[5], st.t[0]) = (1, 0x0005, 0x1234);
    for (what, insn) in [
        ("@05h = T0", enc(L3, 238, &[tr(0), 0x05 << 1])),
        ("*AR5 = T0", enc(L3, 238, &[tr(0), ar(5)])),
        ("*AR5 = *AR5 | #0F000h", enc(L3, 382, &[ar(5), 0xF000])),
    ] {
        let mut m = machine(L3, st.clone(), Memory::new(1), &insn);
        let before = m.st.clone();
        let o = m.step(&Lines::default());
        assert!(unknown_05(&o), "{what}: {o:?}");
        assert_eq!(m.st, before, "{what}: a stop changes nothing");
    }
    // revision 2, whose firmware reads it through a pointer: AC0 = *AR0 * *(CDP + T0) (p. 5-343) with AR0 = 5 moves CDP
    let mut st = state(R);
    st.t[0] = 0xBEEF;
    let mut m = machine(R, st, Memory::new(1), &enc(R, 229, &[tr(0), 0x05 << 1]));
    assert_eq!(m.step(&Lines::default()), Outcome::Retired, "Rev2 T0 = @05h");
    assert_eq!(m.st.t[0], 0, "Rev2 T0 = @05h");
    let mut st = state(R);
    (st.ar[0], st.cdp, st.t[0]) = (0x0005, 0x0400, 12);
    let mut m = machine(R, st, Memory::new(1), &[0xD1, 0x01, 0x03]);
    assert_eq!(m.step(&Lines::default()), Outcome::Retired, "Rev2 the multiply");
    assert_eq!((m.st.cdp, m.st.ac[0]), (0x040C, 0), "Rev2 the multiply");
    let mut m = machine(R, state(R), Memory::new(1), &enc(R, 238, &[tr(0), 0x05 << 1]));
    let o = m.step(&Lines::default());
    assert!(unknown_05(&o), "Rev2 @05h = T0: {o:?}");
}

/// `L3-MMR-1F` [S]: under the Lead3 a read of MMR 1Fh, a reserved word (SPRU371F Table 2-2 [C]), returns 0 and a write
/// stops as an unknown MMR, changing nothing (the firmware's read, the enhanced full rate's pointer update whose
/// product it never uses, is the register's evidence); revision 2 does the same (`R2-MMR-RSVD`).
#[test]
fn mmr_1f_reads_0_and_a_write_stops() {
    let e = entry("L3-MMR-1F").expect("L3-MMR-1F");
    assert_eq!(
        (e.kind, e.standing, e.tag, e.knob),
        (Kind::Mmr, Standing::Adopted, Tag::S, "")
    );
    let unknown_1f =
        |o: &Outcome| matches!(o, Outcome::Stop(Stop::UnknownMmr { pc: CODE, addr }) if addr & 0xFFFF == 0x1F);
    for model in [L3, R] {
        let mut st = state(model);
        st.t[0] = 0xBEEF;
        let mut m = machine(model, st, Memory::new(1), &enc(model, 229, &[tr(0), 0x1F << 1]));
        assert_eq!(m.step(&Lines::default()), Outcome::Retired, "{model:?} T0 = @1Fh");
        assert_eq!(m.st.t[0], 0, "{model:?} T0 = @1Fh");
        let mut st = state(model);
        st.t[0] = 0x1234;
        let mut m = machine(model, st, Memory::new(1), &enc(model, 238, &[tr(0), 0x1F << 1]));
        let before = m.st.clone();
        let o = m.step(&Lines::default());
        assert!(unknown_1f(&o), "{model:?} @1Fh = T0: {o:?}");
        assert_eq!(m.st, before, "{model:?} @1Fh = T0: a stop changes nothing");
    }
}

/// `L3-IDLE-HANDSHAKE`: setting ST3 bits 0-1 is acknowledged at once in 37h (`Lead3Acks::Immediate`), and clearing
/// them withdraws it.
#[test]
fn the_idle_handshake() {
    let st = state(L3);
    let code = [
        enc(L3, 89, &[0, 1]),
        enc(L3, 89, &[0, 0]),
        enc(L3, 229, &[tr(0), 0x37 << 1]),
        enc(L3, 88, &[0, 1]),
        enc(L3, 88, &[0, 0]),
        enc(L3, 229, &[tr(1), 0x37 << 1]),
    ]
    .concat();
    let mut m = machine(L3, st, Memory::new(1), &code);
    steps(&mut m, 6);
    assert_eq!((m.st.t[0], m.st.t[1]), (0x0003, 0x0000));
}

/// `L3-IDLE-HANDSHAKE` across a hardware reset: the reset's ST3 (1C00h in both layouts, `status::hw_reset`) has the
/// idle requests, bits 1-0, clear, and the acknowledgement in 37h follows them -- a handshake pending before the reset
/// is not acknowledged after it. The mutation tests' survivors in the reset's acknowledgement.
#[test]
fn a_hardware_reset_withdraws_the_idle_acknowledgement() {
    let mut st = state(L3);
    st.st[3] |= 0x0003;
    st.idle_ack = 0x3;
    let mut mm = Memory::new(1);
    // the reset vector at FFFF00h: the 32-bit stack (10b), the ISR at 009000h, which reads 37h first
    mm.put_prog(0xFF_FF00, &[0x20, 0x00, 0x90, 0x00]);
    mm.put_prog(0x9000, &[enc(L3, 229, &[tr(0), 0x37 << 1]), vec![NOP; 8]].concat());
    let mut m = machine(L3, st, mm, &[]);
    let reset = Lines {
        reset: true,
        ..Lines::default()
    };
    assert_eq!(m.step(&reset), Outcome::Interrupt { vector: 0 });
    step_ok(&mut m);
    assert_eq!((m.st.st[3] & 0x0003, m.st.idle_ack, m.st.t[0]), (0, 0, 0));
}

/// `L3-IDLE-ICR0` and the firmware's other IDLEs: under the Lead3 an `idle` goes on to the next instruction unless
/// ICR (I/O 0001h) selects the CPU domain, bit 0; under revision 2 it waits.
#[test]
fn idle_by_icr_cpu_bit() {
    for (model, icr, waits) in [
        (L3, 0u16, false),
        (L3, 0x0020, false),
        (L3, 0x000E, false),
        (L3, 0x0001, true),
        (L3, 0x001F, true),
        (R, 0, true),
    ] {
        let mut mm = Memory::new(1);
        mm.set_io(0x0001, icr);
        let code = [enc(model, 168, &[]), enc(model, 71, &[0, 1, tr(0)])].concat();
        let mut m = machine(model, state(model), mm, &code);
        step_ok(&mut m);
        assert_eq!(m.st.idle, waits, "{model:?} ICR {icr:#x}");
        let o = m.step(&Lines::default());
        if waits {
            assert_eq!(o, Outcome::Idle);
        } else {
            assert_eq!((o, m.st.t[0]), (Outcome::Retired, 1));
        }
    }
    let cfg = Config::new(L3);
    assert!(cfg.knobs.idle_icr_cpu_bit && !Config::new(R).knobs.idle_icr_cpu_bit);
    let _ = Reference::new(cfg, state(L3), Memory::new(1));
}

/// `SP = SP + K8` (SPRU375G p. 5-237): revision 2 moves SSP with SP in the 32-bit stack configuration; the Lead3 moves
/// SP alone in any configuration, as every write of SP outside the context switches does (`L3-STACK`; the firmware's
/// vector-10 handler and main's large frame, found by the ISR runs and the trace replay; the core's delta, the same
/// evidence). The 32-bit configuration is set here by hand: no Lead3 reset selects it (`L3-STACK`, the next tests), and
/// a push after the addition moves both pointers there as revision 2's 32-bit stack does -- a state only the
/// differential's generators make under the Lead3.
#[test]
fn aadd_k8_sp_in_the_32_bit_stack() {
    for (model, ssp) in [(PageModel::Rev2, 0x1FFD_u16), (PageModel::Lead3Mdp, 0x2000)] {
        let mut st = state(model);
        (st.sp, st.ssp, st.stack_mode) = (0x1000, 0x2000, 2);
        let code = [enc(model, 99, &[0, 0xFD]), enc(model, 104, &[0, tr(0)])].concat();
        let mut m = machine(model, st, Memory::new(1), &code);
        assert_eq!(m.step(&Lines::default()), Outcome::Retired);
        assert_eq!((m.st.sp, m.st.ssp), (0x0FFD, ssp), "{model:?}");
        assert_eq!(m.step(&Lines::default()), Outcome::Retired);
        assert_eq!((m.st.sp, m.st.ssp), (0x0FFC, ssp - 1), "a push, {model:?}");
    }
}

/// A vector record at `at`: its first byte `b0` -- in vector 0 its bits 5-4 are the reset vector's bits 29-28, the stack
/// configuration (SPRU371F §4.2) -- then the ISR's 24-bit address (§5.2).
fn vector_record(mm: &mut Memory, at: u32, b0: u8, isr: u32) {
    mm.put_prog(at, &[b0, (isr >> 16) as u8, (isr >> 8) as u8, isr as u8]);
}

/// `L3-STACK` [D]: the configuration vector 0's bits 29-28 -- its record's first byte's bits 5-4 -- select, at a
/// hardware reset and at the `reset` instruction alike (SPRU371F §5.5.2: the software reset reads them again [C]):
/// revision 2's three (Table 4-2 [C]: 00b the dual stack with fast return, 01b the dual stack with slow return, 10b the
/// 32-bit stack); under the Lead3 10b -- 6Ah, the byte every build's vector records begin with [C] -- the dual stack
/// with slow return, and 00b and 01b as revision 2 reads them [S]. 11b stops in both.
#[test]
fn the_stack_configuration_vector_0_selects() {
    let e = entry("L3-STACK").expect("L3-STACK");
    assert_eq!((e.kind, e.standing, e.knob), (Kind::Behaviour, Standing::Adopted, ""));
    let reset = Lines {
        reset: true,
        ..Lines::default()
    };
    for (model, b0, want) in [
        (R, 0x0Au8, Some(0u8)),
        (R, 0x1A, Some(1)),
        (R, 0x6A, Some(2)),
        (R, 0x7A, None),
        (L3, 0x0A, Some(0)),
        (L3, 0x1A, Some(1)),
        (L3, 0x6A, Some(1)),
        (L3, 0x7A, None),
    ] {
        let what = format!("{model:?}, vector 0 {b0:02X}h");
        // the hardware reset: vector 0 at FFFF00h (IVPD resets to FFFFh), its ISR at 009000h
        let mut mm = Memory::new(1);
        vector_record(&mut mm, 0xFF_FF00, b0, 0x9000);
        let mut m = Reference::new(Config::new(model), state(model), mm);
        let o = m.step(&reset);
        if let Some(mode) = want {
            assert_eq!(o, Outcome::Interrupt { vector: 0 }, "{what}");
            assert_eq!((m.st.stack_mode, m.st.pc), (mode, 0x9000), "{what}");
        } else {
            assert!(matches!(o, Outcome::Stop(Stop::Unspecified { .. })), "{what}: {o:?}");
        }
        // `reset`: vector 0 at IVPD:00h read again, over a configuration it replaces
        let mut st = state(model);
        st.ivpd = 0x0100;
        st.stack_mode = if want == Some(1) { 0 } else { 1 };
        let mut mm = Memory::new(1);
        vector_record(&mut mm, 0x01_0000, b0, 0x9000);
        let mut m = machine(model, st, mm, &enc(model, 215, &[]));
        let o = m.step(&Lines::default());
        if let Some(mode) = want {
            assert_eq!(o, Outcome::Retired, "reset, {what}");
            assert_eq!((m.st.stack_mode, m.st.pc), (mode, 0x9000), "reset, {what}");
        } else {
            assert!(
                matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })),
                "reset, {what}: {o:?}"
            );
        }
    }
}

/// `L3-STACK` [D]: booted through a vector 0 whose record begins 6Ah, the Lead3 moves SSP in the automatic context
/// switches only -- a call and `return`, a call and `if (cond) return`, `intr()`, `trap()` and a maskable interrupt
/// with `return_int` -- one word each way for a call, three for an interrupt's context, the return address split with
/// bits 15-0 at SP and bits 23-16 at SSP (US 6,658,578 §4.15 [R]); everything else moves SP alone: a load of SP, a push,
/// a dual push (its two words both on the data stack), a pop, `SP = SP + K8`, a memory-mapped write of SP (SPRU371F
/// §4.1: in a dual configuration SSP "will be modified only during automatic context switching" [C]). Revision 2 over the
/// same record runs its 32-bit stack: its pushes, pops and `SP = SP + K8` move SSP with SP (Table 4-2 [C]); a load of SP
/// and a memory-mapped write of it move SP alone in both (Table 4-2's note [C] for the latter).
#[test]
fn the_lead3_moves_ssp_in_the_context_switches_only() {
    const MAIN: u32 = 0x01_9000;
    const SUB: [u32; 2] = [0x01_A000, 0x01_A100];
    const ISR: u32 = 0x01_B000;
    for model in [R, L3] {
        let mut code = [
            enc(model, 159, &[0x3000]),   // SP = #3000h
            enc(model, 152, &[0x3800]),   // SSP = #3800h
            enc(model, 104, &[0, tr(0)]), // push(T0)
            enc(model, 105, &[0, 0]),     // dbl(push(AC0))
            enc(model, 102, &[0, tr(1)]), // T1 = pop()
            enc(model, 99, &[0, 0xFF]),   // SP = SP + #-1
        ]
        .concat();
        // the return addresses the context saves stack, in order
        let mut rets = Vec::new();
        for sub in SUB {
            let next = MAIN + code.len() as u32 + 3;
            code.extend(enc(model, 5, &[0, (sub - next) & 0xFFFF])); // call L16
            rets.push(next);
        }
        for insn in [enc(model, 216, &[3]), enc(model, 217, &[4])] {
            code.extend(insn); // intr(#3), trap(#4)
            rets.push(MAIN + code.len() as u32);
        }
        rets.push(MAIN + code.len() as u32); // interrupt 5, taken before the next packet
        code.extend(enc(model, 238, &[tr(2), 0x4D << 1])); // @SP = T2 (MMR 4Dh, DP 0)
        code.extend([NOP; 8]);
        let mut mm = Memory::new(1);
        vector_record(&mut mm, 0xFF_FF00, 0x6A, MAIN);
        for v in [3u32, 4, 5] {
            vector_record(&mut mm, 0xFF_FF00 | v << 3, 0x00, ISR);
        }
        mm.put_prog(MAIN, &code);
        mm.put_prog(SUB[0], &[enc(model, 94, &[0]), vec![NOP; 8]].concat()); // return
        mm.put_prog(SUB[1], &[enc(model, 2, &[0, 0x07]), vec![NOP; 8]].concat()); // if (T3 == #0) return
        mm.put_prog(ISR, &[enc(model, 95, &[0]), vec![NOP; 8]].concat()); // return_int
        let mut m = Reference::new(Config::new(model), state(model), mm);
        let reset = Lines {
            reset: true,
            ..Lines::default()
        };
        assert_eq!(m.step(&reset), Outcome::Interrupt { vector: 0 }, "{model:?}");
        assert_eq!(m.st.stack_mode, if model == L3 { 1 } else { 2 }, "{model:?}");
        (m.st.t[0], m.st.ac[0], m.st.t[2]) = (0x1111, 0x00_2222_3333, 0x2F00);
        // each boundary, and SP and SSP after it: the Lead3's dual stack, revision 2's 32-bit stack
        let table: [(&str, [u16; 2], [u16; 2]); 17] = [
            ("SP = #3000h", [0x3000, 0x0000], [0x3000, 0x0000]),
            ("SSP = #3800h", [0x3000, 0x3800], [0x3000, 0x3800]),
            ("push(T0)", [0x2FFF, 0x3800], [0x2FFF, 0x37FF]),
            ("dbl(push(AC0))", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("T1 = pop()", [0x2FFE, 0x3800], [0x2FFE, 0x37FE]),
            ("SP = SP + #-1", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("call", [0x2FFC, 0x37FF], [0x2FFC, 0x37FC]),
            ("return", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("call", [0x2FFC, 0x37FF], [0x2FFC, 0x37FC]),
            ("if (T3 == #0) return", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("intr(#3)", [0x2FFA, 0x37FD], [0x2FFA, 0x37FA]),
            ("return_int", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("trap(#4)", [0x2FFA, 0x37FD], [0x2FFA, 0x37FA]),
            ("return_int", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("interrupt 5", [0x2FFA, 0x37FD], [0x2FFA, 0x37FA]),
            ("return_int", [0x2FFD, 0x3800], [0x2FFD, 0x37FD]),
            ("@SP = T2", [0x2F00, 0x3800], [0x2F00, 0x37FD]),
        ];
        let (mut rets, mut targets) = (rets.into_iter(), SUB.into_iter().chain([ISR; 3]));
        let mut back = 0;
        for (what, l3, r2) in table {
            if what == "interrupt 5" {
                // enabled, INTM cleared by hand; the loads of SP and SSP opened the reset's gate
                m.st.ier[0] = 1 << 5;
                setf(model, &mut m.st, Flag::Intm, false);
                let req = Lines {
                    request: [1 << 5, 0],
                    ..Lines::default()
                };
                assert_eq!(m.step(&req), Outcome::Interrupt { vector: 5 }, "{model:?}");
            } else {
                assert_eq!(m.step(&Lines::default()), Outcome::Retired, "{model:?} {what}");
            }
            let want = if model == L3 { l3 } else { r2 };
            assert_eq!([m.st.sp, m.st.ssp], want, "{model:?} {what}");
            let (sp, ssp) = (u32::from(m.st.sp), u32::from(m.st.ssp));
            match what {
                "push(T0)" => assert_eq!(m.mem.data_word(sp), 0x1111, "{model:?}"),
                "dbl(push(AC0))" => {
                    assert_eq!(
                        [m.mem.data_word(sp), m.mem.data_word(sp + 1)],
                        [0x2222, 0x3333],
                        "{model:?}"
                    );
                }
                "call" | "intr(#3)" | "trap(#4)" | "interrupt 5" => {
                    back = rets.next().expect("a return address");
                    let saved = [m.mem.data_word(sp), m.mem.data_word(ssp)];
                    assert_eq!(saved, [back as u16, (back >> 16) as u16], "{model:?} {what}");
                    assert_eq!(Some(m.st.pc), targets.next(), "{model:?} {what}");
                }
                "return" | "if (T3 == #0) return" | "return_int" => assert_eq!(m.st.pc, back, "{model:?} {what}"),
                _ => {}
            }
        }
    }
}

/// `L3-MOV-HI-TA` [D]: `HI(ACx) = TAx` (SPRU375G p. 5-242) loads the whole accumulator -- TAx extended by SXMD into
/// bits 39-16, bits 15-0 cleared -- with the overflow detected per M40 into ACOVx and saturated per SATD, in both page
/// models. Every case starts from an accumulator whose low word is not zero, the stale word the firmware's idioms meet,
/// so every case but the saturated one fails a model that keeps it. An accumulator code in FSSS is no TAx and still
/// stops, as the row leaves it.
#[test]
fn hi_acx_equals_tax_clears_the_low_word() {
    let e = entry("L3-MOV-HI-TA").expect("L3-MOV-HI-TA");
    assert_eq!(
        (e.kind, e.standing, e.tag),
        (Kind::Clarification, Standing::Adopted, Tag::D)
    );
    // (TAx's code, its value, SXMD, M40, SATD) -> (ACx after, ACOVx set)
    let cases: [(u32, u16, bool, bool, bool, u64, bool); 8] = [
        (tr(0), 0x1234, true, false, false, 0x00_1234_0000, false),
        (tr(0), 0x1234, false, false, false, 0x00_1234_0000, false),
        (arr(3), 0x8001, true, false, false, 0xFF_8001_0000, false),
        // zero-extended past the 32-bit range: ACOVx, the value wrapped (SATD = 0) or saturated (SATD = 1); inside the
        // 40-bit range under M40 = 1
        (arr(3), 0x8001, false, false, false, 0x00_8001_0000, true),
        (arr(3), 0x8001, false, false, true, 0x00_7FFF_FFFF, true),
        (arr(3), 0x8001, false, true, false, 0x00_8001_0000, false),
        (tr(3), 0x0000, true, false, false, 0x00_0000_0000, false),
        (arr(7), 0xFFFF, true, false, false, 0xFF_FFFF_0000, false),
    ];
    for model in [R, L3] {
        for (i, (src, v, sxmd, m40, satd, want, ovf)) in cases.into_iter().enumerate() {
            let dx = (i % 4) as u32;
            for old in [0x5A_A5A5_C33C_u64, 0x00_0000_0001] {
                let what =
                    format!("{model:?}: HI(AC{dx}) = {v:04X}h (SXMD {sxmd}, M40 {m40}, SATD {satd}) over {old:010X}h");
                let mut st = state(model);
                st.ac[dx as usize] = old;
                match src {
                    4..=7 => st.t[(src - 4) as usize] = v,
                    _ => st.ar[(src - 8) as usize] = v,
                }
                for (f, on) in [
                    (Flag::Sxmd, sxmd),
                    (Flag::M40, m40),
                    (Flag::Satd, satd),
                    (Flag::Acov(dx as u8), false),
                ] {
                    setf(model, &mut st, f, on);
                }
                let mut m = machine(model, st, Memory::new(1), &enc(model, 108, &[0, src, dx]));
                step_ok(&mut m);
                assert_eq!(m.st.ac[dx as usize], want, "{what}");
                assert_eq!(getf(model, &m.st, Flag::Acov(dx as u8)), ovf, "{what}: ACOV{dx}");
            }
        }
        let mut m = machine(model, state(model), Memory::new(1), &enc(model, 108, &[0, acr(1), 0]));
        assert!(
            matches!(
                m.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
            ),
            "{model:?}: an accumulator code in FSSS"
        );
    }
}

/// `L3-MOV-HI-TA`'s two compiled idioms (the register's firmware evidence), with this test's own values, each over a
/// stale accumulator: a 32-bit value built from its halves, `HI(AC0) = T0` then `AC0 = AC0 + uns(*AR1)` (p. 5-22),
/// is the two words, 0012h and 3456h, and nothing of the stale 004Ch; a fractional division, `HI(AC0) = T0`,
/// `repeat(#14)`, `subc(*AR1, AC0, AC0)` (pp. 5-361, 5-463), 1000h by 6000h, leaves the Q15 quotient 1555h in bits
/// 15-0 and the remainder 2000h in bits 31-16 -- a kept low word 0001h would be shifted up into bit 15 (9555h).
#[test]
fn hi_acx_equals_tax_in_the_compiled_idioms() {
    for model in [R, L3] {
        let mut st = state(model);
        (st.ac[0], st.t[0], st.ar[1]) = (0x00_0000_004C, 0x0012, 0x0300);
        let mut mm = Memory::new(1);
        mm.set_data(0x0300, 0x3456);
        let code = [enc(model, 108, &[0, tr(0), 0]), enc(model, 297, &[ar(1), 0, 0, 1])].concat();
        let mut m = machine(model, st, mm, &code);
        steps(&mut m, 2);
        assert_eq!(m.st.ac[0], 0x00_0012_3456, "{model:?}: from the halves");
        let mut st = state(model);
        (st.ac[0], st.t[0], st.ar[1]) = (0x00_0000_0001, 0x1000, 0x0300);
        let mut mm = Memory::new(1);
        mm.set_data(0x0300, 0x6000);
        let code = [
            enc(model, 108, &[0, tr(0), 0]),
            enc(model, 98, &[0, 14]),
            enc(model, 286, &[ar(1), 0, 0]),
        ]
        .concat();
        let mut m = machine(model, st, mm, &code);
        steps(&mut m, 17);
        assert_eq!(m.st.ac[0], 0x00_2000_1555, "{model:?}: the division");
        assert_eq!(m.st.pc, CODE + code.len() as u32, "{model:?}: the repeat done");
    }
}

/// `L3-MPYMU` [D]: `ACx = rnd(uns(Tx * Smem)) [, T3 = Smem]` (SPRU375G p. 5-266) with `uns` multiplies unsigned -- Tx
/// and Smem zero-extended to 17 bits, the product (doubled under FRCT) taken to 32 bits and zero-extended to 40 -- then
/// rounds per RDM, detects the overflow per M40 and saturates per SATD as the page says; without `uns` both operands
/// stay signed and the product exact. SMUL's saturation of -8000h x -8000h cannot arise with `uns`, and SXMD plays no
/// part (each case runs in both settings). Every `uns` case but the one of two positive operands fails a model that
/// multiplies signed and zero-extends only the 32-bit result. The odd cases also load T3 with the memory operand.
#[test]
fn uns_tx_times_smem_multiplies_unsigned() {
    let e = entry("L3-MPYMU").expect("L3-MPYMU");
    assert_eq!(
        (e.kind, e.standing, e.tag),
        (Kind::Clarification, Standing::Adopted, Tag::D)
    );
    // (Tx, Smem, uns, the modes set -- FRCT, SMUL, SATD, M40 and RDM otherwise clear --, rnd) -> (ACx, ACOVx set)
    type Case = (u16, u16, bool, &'static [Flag], bool, u64, bool);
    #[rustfmt::skip]
    let cases: [Case; 11] = [
        // FFFFh x FFFFh = FFFE 0001h, past the signed 32-bit range: ACOVx under M40 = 0, the value wrapped or
        // saturated; FRCT's doubling taken to 32 bits
        (0xFFFF, 0xFFFF, true,  &[Flag::M40],                                     false, 0x00_FFFE_0001, false),
        (0xFFFF, 0xFFFF, true,  &[],                                              false, 0x00_FFFE_0001, true),
        (0xFFFF, 0xFFFF, true,  &[Flag::Satd],                                    false, 0x00_7FFF_FFFF, true),
        (0xFFFF, 0xFFFF, true,  &[Flag::Frct, Flag::M40],                         false, 0x00_FFFC_0002, false),
        (0x8000, 0x0003, true,  &[Flag::Frct, Flag::M40],                         false, 0x00_0003_0000, false),
        // 8000h x 8000h under SMUL, FRCT and SATD: 2^31, not saturated -- both inputs are positive
        (0x8000, 0x8000, true,  &[Flag::Frct, Flag::Smul, Flag::Satd, Flag::M40], false, 0x00_8000_0000, false),
        // rounded: 1233 EDCCh + 8000h, bits 15-0 cleared
        (0x1234, 0xFFFF, true,  &[Flag::M40],                                     true,  0x00_1234_0000, false),
        (0x1234, 0x5678, true,  &[],                                              false, 0x00_0626_0060, false),
        // without uns: signed
        (0xFFFF, 0xFFFF, false, &[],                                              false, 0x00_0000_0001, false),
        (0x8000, 0x0003, false, &[Flag::Frct, Flag::M40],                         false, 0xFF_FFFD_0000, false),
        (0x8000, 0x8000, false, &[Flag::Frct, Flag::Smul, Flag::Satd, Flag::M40], false, 0x00_7FFF_FFFF, false),
    ];
    for model in [R, L3] {
        for (i, (t, w, uns, modes, rnd, want, ovf)) in cases.into_iter().enumerate() {
            let (dx, tn, t3) = ((i % 4) as u32, (i % 3) as u32, i % 2 == 1);
            for sxmd in [false, true] {
                let what = format!("{model:?} case {i}: uns {uns}, T{tn} = {t:04X}h times {w:04X}h, SXMD {sxmd}");
                let mut st = state(model);
                (st.ac[dx as usize], st.t[tn as usize], st.t[3], st.ar[1]) = (0x5A_A5A5_C33C, t, 0x7777, 0x0300);
                for f in [
                    Flag::Frct,
                    Flag::Smul,
                    Flag::Satd,
                    Flag::M40,
                    Flag::Rdm,
                    Flag::Acov(dx as u8),
                ] {
                    setf(model, &mut st, f, false);
                }
                for f in modes {
                    setf(model, &mut st, *f, true);
                }
                setf(model, &mut st, Flag::Sxmd, sxmd);
                let mut mm = Memory::new(1);
                mm.set_data(0x0300, w);
                let fields = [ar(1), u32::from(t3), u32::from(rnd), dx, u32::from(uns), tn];
                let mut m = machine(model, st, mm, &enc(model, 249, &fields));
                step_ok(&mut m);
                assert_eq!(m.st.ac[dx as usize], want, "{what}");
                assert_eq!(getf(model, &m.st, Flag::Acov(dx as u8)), ovf, "{what}: ACOV{dx}");
                assert_eq!(m.st.t[3], if t3 { w } else { 0x7777 }, "{what}: T3");
            }
        }
    }
}

/// `L3-MPYMU`'s 32-by-16 multiply (the register's firmware evidence), with this test's own values: the low word's
/// partial product unsigned, `AC2 = uns(T0 * *AR1+)`, the high word's signed, `AC0 = T0 * *AR1` (both p. 5-266), then
/// `AC0 = AC0 + (AC2 << #-16)` (p. 5-15), with SXMD = 1 and M40 = 0: 0001 8000h times 4000h, shifted right by 16, is
/// 6000h. The low word 8000h multiplied signed would leave E000 0000h in AC2, a negative 32-bit value to the shift, and
/// 2000h at the end.
#[test]
fn uns_tx_times_smem_in_a_32_by_16_multiply() {
    for model in [R, L3] {
        let mut st = state(model);
        (st.t[0], st.ar[1]) = (0x4000, 0x0300);
        for f in [Flag::Frct, Flag::Smul, Flag::Satd, Flag::M40] {
            setf(model, &mut st, f, false);
        }
        setf(model, &mut st, Flag::Sxmd, true);
        let mut mm = Memory::new(1);
        mm.set_data(0x0300, 0x8000); // the low word
        mm.set_data(0x0301, 0x0001); // the high word
        let code = [
            enc(model, 249, &[ar_inc(1), 0, 0, 2, 1, 0]),
            enc(model, 249, &[ar(1), 0, 0, 0, 0, 0]),
            enc(model, 11, &[0, 0, 2, 0x30]),
        ]
        .concat();
        let mut m = machine(model, st, mm, &code);
        steps(&mut m, 3);
        assert_eq!(m.st.ac[0], 0x00_0000_6000, "{model:?}");
    }
}

// ---- the soft-dual packets ----------------------------------------------------------------------------------

/// The soft-dual rows as the reference implements them: the encodings adopted (with no knob: the decode knob is on by
/// default), the refusals and 0x88/0x89 stops, `L3-DUAL-ONE-MOD` adopted; each head's first-instruction length is its
/// row's (`L3-SD-8A`: 2, `L3-SD-8D`: 3, `L3-SD-8F`: 4).
#[test]
fn the_soft_dual_rows_are_the_registers() {
    use ngfxe_c55x_ref::decode::memory_row_len;
    for id in [
        "L3-SD-FAMILY",
        "L3-SD-LAYOUT",
        "L3-SD-MEM",
        "L3-SD-MAR",
        "L3-SD-8A",
        "L3-SD-8D",
        "L3-SD-8F",
    ] {
        let e = entry(id).unwrap_or_else(|| panic!("{id} is not a register row"));
        assert_eq!((e.kind, e.standing), (Kind::Encoding, Standing::Adopted), "{id}");
    }
    let e = entry("L3-SD-CONFLICTS").expect("L3-SD-CONFLICTS");
    assert_eq!((e.kind, e.standing), (Kind::Hypothesis, Standing::Adopted));
    for id in ["L3-SD-UNDECIDED", "L3-SD-88"] {
        let e = entry(id).unwrap_or_else(|| panic!("{id} is not a register row"));
        assert_eq!((e.kind, e.standing), (Kind::Stop, Standing::Stop), "{id}");
    }
    for id in ["L3-DUAL-ONE-MOD", "R2-DUAL-ONE-MOD"] {
        let e = entry(id).unwrap_or_else(|| panic!("{id} is not a register row"));
        assert_eq!((e.kind, e.standing), (Kind::Behaviour, Standing::Adopted), "{id}");
    }
    assert!(entry("L3-SD-FAMILY").is_some_and(|e| e.knob.is_empty()));
    assert!(Config::new(L3).decode.soft_dual);
    let heads = |id: &str| -> Vec<u8> {
        entry(id)
            .expect("a row")
            .pattern
            .split(';')
            .map(|p| {
                let bits: String = p.chars().filter(|c| !c.is_whitespace()).collect();
                u8::from_str_radix(&bits, 2).expect("a head")
            })
            .collect()
    };
    for (id, len) in [("L3-SD-8A", 2u8), ("L3-SD-8D", 3), ("L3-SD-8F", 4)] {
        for h in heads(id) {
            assert_eq!(memory_row_len(0x80 | (h & 7) << 4), len, "{id} {h:02x}");
        }
    }
    let l3 = Decoder::new(L3);
    for h in heads("L3-SD-88") {
        // a tail that would decode under another head changes nothing: the head stops
        assert!(matches!(l3.decode(&[h, 0x45, 0x84, 0xA5, 0, 0]), RawDecode::Unknown { head, .. } if head == h));
    }
}

/// The bit positions a register pattern's letters take (0 = the first byte's most significant bit).
fn letter_bits(pattern: &str, letters: &[char]) -> Vec<usize> {
    pattern
        .chars()
        .filter(|c| !c.is_whitespace())
        .enumerate()
        .filter(|(_, c)| letters.contains(c))
        .map(|(i, _)| i)
        .collect()
}

/// The value of the bits at `bits` (positions over `bytes`), most significant first.
fn bits_of(bytes: &[u8], bits: &[usize]) -> u32 {
    bits.iter()
        .fold(0, |acc, &i| acc << 1 | u32::from(bytes[i / 8] >> (7 - i % 8) & 1))
}

/// The fixed bits of a register pattern: (position, value).
fn fixed_bits(pattern: &str) -> Vec<(usize, u8)> {
    pattern
        .chars()
        .filter(|c| !c.is_whitespace())
        .enumerate()
        .filter_map(|(i, c)| c.to_digit(2).map(|d| (i, d as u8)))
        .collect()
}

/// The register's patterns read the reference's way, on random packets of both classes: in `L3-SD-MEM`'s `1000 1ooo
/// XXXM MMYY YMMM oooo` the `o`s are the first opcode's seven low bits, `XXX` and the first `MMM` the Xmem's register
/// and modifier, `YYY` and the second `MMM` the Ymem's; in `L3-SD-MAR`'s `1000 1ooo AAAA AAAI DDDD oooo; 0001 cccc` byte
/// 1 is the first's operand byte, `DDDD` the MAR's FDDD and `cccc` its code.
#[test]
fn the_soft_dual_patterns_are_the_registers() {
    use ngfxe_c55x_ref::decode::{SoftForm, memory_row_len, soft_dual_mar_row};
    use ngfxe_c55x_ref::diff::rng::Rng;
    use ngfxe_c55x_ref::diff::synth;
    use ngfxe_c55x_ref::shared::{RawInsn, Sym};
    let mem_pat = entry("L3-SD-MEM").expect("L3-SD-MEM").pattern;
    let mar_pats: Vec<&str> = entry("L3-SD-MAR").expect("L3-SD-MAR").pattern.split(';').collect();
    let d = Decoder::new(L3);
    let pool: Vec<u16> = (1..=393u16).chain(d.delta_rows()).collect();
    let field = |i: &RawInsn, s: Sym| -> u32 {
        i.fields
            .as_slice()
            .iter()
            .find(|(x, _)| *x == s)
            .map(|(_, v)| *v)
            .expect("the field")
    };
    // the row that an opcode byte, a `*AR0` operand byte and the bytes after it make
    let row_of = |e: &[u8]| match d.decode(e) {
        RawDecode::Insn(i) => i.row,
        other => panic!("{e:02x?}: {other:?}"),
    };
    let mut rng = Rng::new(0x5D5D);
    for k in 0..400 {
        let form = SoftForm::ALL[k % 2];
        let members = match form {
            SoftForm::Mem => synth::soft_mem_rows(&d, &pool),
            SoftForm::Mar => synth::soft_mar_firsts(&d, &pool),
        };
        let bytes = synth::soft_dual(&mut rng, &d, form, &members, synth::RAW_DRAW);
        let RawDecode::SoftDual { first, second, .. } = d.decode(&bytes) else {
            panic!("{bytes:02x?}");
        };
        let pat = if form == SoftForm::Mem { mem_pat } else { mar_pats[0] };
        for (i, v) in fixed_bits(pat) {
            assert_eq!(bytes[i / 8] >> (7 - i % 8) & 1, v, "{pat}: bit {i} of {bytes:02x?}");
        }
        // the first: its opcode byte from the `o`s, its bytes after its operand byte after byte 3
        let op1 = (0x80 | bits_of(&bytes, &letter_bits(pat, &['o']))) as u8;
        let n1 = usize::from(memory_row_len(op1));
        let mut e1 = vec![op1, 0x01];
        e1.extend_from_slice(&bytes[4..4 + n1 - 2]);
        assert_eq!(first.row, row_of(&e1), "{bytes:02x?}");
        match form {
            SoftForm::Mem => {
                let m = letter_bits(pat, &['M']);
                assert_eq!(field(&first, Sym::XAr), bits_of(&bytes, &letter_bits(pat, &['X'])));
                assert_eq!(field(&first, Sym::XMod), bits_of(&bytes, &m[..3]));
                assert_eq!(field(&second, Sym::YAr), bits_of(&bytes, &letter_bits(pat, &['Y'])));
                assert_eq!(field(&second, Sym::YMod), bits_of(&bytes, &m[3..]));
                let n2 = usize::from(memory_row_len(bytes[3]));
                let mut e2 = vec![bytes[3], 0x01];
                e2.extend_from_slice(&bytes[4 + n1 - 2..4 + n1 - 2 + n2 - 2]);
                assert_eq!(second.row, row_of(&e2), "{bytes:02x?}");
            }
            SoftForm::Mar => {
                assert_eq!(
                    field(&first, Sym::Smem),
                    bits_of(&bytes, &letter_bits(pat, &['A', 'I']))
                );
                assert_eq!(field(&second, Sym::Fddd), bits_of(&bytes, &letter_bits(pat, &['D'])));
                let code_pat = mar_pats[1];
                for (i, v) in fixed_bits(code_pat) {
                    assert_eq!(bytes[3] >> (7 - i) & 1, v, "{code_pat}");
                }
                let code = bits_of(&bytes[3..], &letter_bits(code_pat, &['c']));
                assert_eq!(Some(second.row.0), soft_dual_mar_row(code as u8));
            }
        }
    }
}

/// `L3-SD-UNDECIDED` (5)-(7)'s rows, identified from this crate's own Table 6-1 syntaxes by the register's names: the
/// six byte loads and stores (`high_byte`, `low_byte`), the bit changes of an Smem (`bit(Smem, src) = #`, `bit(Smem, k4)
/// = #`, `cbit(Smem`), `delay(Smem)` (with the MAC that carries it), the register-bit rows (`Baddr`), the stack rows
/// with an operand byte (`push(`, `pop()`), the moves through `coef(Cmem)` that multiply nothing; (6)'s the two
/// `delay`s; (7)'s the one that branches. The register's text still names each group, and (8).
#[test]
fn the_soft_dual_refusals_are_the_registers() {
    use ngfxe_c55x_ref::decode::{SOFT_DUAL_FLOW, SOFT_DUAL_MAR_EXCLUDED, SOFT_DUAL_MEM_EXCLUDED};
    use ngfxe_c55x_ref::table::{ROWS, Row};
    let second = |r: &&Row| {
        ngfxe_c55x_ref::pattern::layout(r.pat)
            .smem()
            .is_some_and(|f| f.pos == 8)
    };
    let derived: Vec<u16> = ROWS
        .iter()
        .filter(second)
        .filter(|r| {
            let s = r.syn;
            s.contains("high_byte")
                || s.contains("low_byte")
                || s.contains("bit(Smem, src) = #")
                || s.contains("bit(Smem, k4) = #")
                || s.contains("cbit(Smem")
                || s.contains("delay(Smem)")
                || s.contains("Baddr")
                || s.contains("push(")
                || s.contains("pop()")
                || (s.contains("coef(Cmem)") && !s.contains('*'))
        })
        .map(|r| r.id)
        .collect();
    let mut mine = SOFT_DUAL_MEM_EXCLUDED.to_vec();
    mine.sort_unstable();
    assert_eq!(derived, mine);
    let delays: Vec<u16> = ROWS
        .iter()
        .filter(second)
        .filter(|r| r.syn.contains("delay(Smem)"))
        .map(|r| r.id)
        .collect();
    assert_eq!(delays, SOFT_DUAL_MAR_EXCLUDED.to_vec());
    let branches: Vec<u16> = ROWS
        .iter()
        .filter(second)
        .filter(|r| r.syn.contains("goto"))
        .map(|r| r.id)
        .collect();
    assert_eq!(branches, vec![SOFT_DUAL_FLOW]);
    let h: String = entry("L3-SD-UNDECIDED")
        .expect("L3-SD-UNDECIDED")
        .hypothesis
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for words in [
        "(1) a second opcode byte outside 10h-1Fh and A0h-FFh",
        "(2) a MAR code 0011, 0111, 1011 or 1111",
        "(3) a first opcode with no row, or a listed Lead3 stop row (L3-XAR) as either instruction",
        "(4) a packet over six bytes",
        "high_byte()/low_byte() loads and stores",
        "BSET/BCLR/BNOT src, Smem",
        "BTSTSET/BTSTCLR/BTSTNOT k4, Smem, TCx",
        "DELAY Smem, MACM[R]Z",
        "a register-bit row (a Baddr operand)",
        "a stack row (PSH/POP Smem or dbl(Lmem), PSH src, Smem, POP dst, Smem)",
        "a memory-to-memory Cmem move (MOV Cmem, Smem and its three kin)",
        "(6) with a MAR second, a first whose operand byte has an extension, or DELAY or MACM[R]Z",
        "(7) a member that changes the flow",
        "(8) an MMR reached through a memory-class operand",
        "The decoder reports (1)-(7) as the head's unknown form",
    ] {
        assert!(h.contains(words), "L3-SD-UNDECIDED no longer says {words:?}");
    }
}

/// The two numbers the drivers report soft-dual packets under are the register rows' form 0, and the model answers
/// for them (the delta row, the class, no operand).
#[test]
fn the_soft_dual_report_numbers() {
    use ngfxe_c55x_ref::decode::SoftForm;
    use ngfxe_c55x_ref::model::sem;
    for f in SoftForm::ALL {
        assert_eq!(f.row(), delta_row(f.id(), 0));
        assert_eq!(SoftForm::of_row(f.row()), Some(f));
        assert_eq!(sem::delta_id(f.row().0), Some(f.id()));
        assert_eq!(sem::class(f.row().0), "mov");
        assert!(sem::plan(f.row().0).smem.is_none());
    }
    assert_ne!(SoftForm::Mem.row(), SoftForm::Mar.row());
}
