// SPDX-License-Identifier: MPL-2.0

//! The drivers of the decode, row and program differentials and the mode matrices (the parent module says what each
//! covers). Each takes the machine under test, the configurations to run (a page model and its knobs each), a seed and
//! a budget, and returns a [`Report`].

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use crate::decode::{Decoder, SoftForm};
use crate::diff::rng::{Rng, case_seed};
use crate::diff::synth::{self, put_code};
use crate::diff::{Boundary, C55xUnderTest, Mismatch, RefUnderTest, Report, memory_diff, same_outcome, state_diff};
use crate::encode;
use crate::model::Config;
use crate::model::machine::{LATER_FORMS, WRITTEN_TWICE, reserved_bits};
use crate::model::sem;
use crate::model::status::{Flag, flag, place, set_flag};
use crate::shared::{Lines, MachineState, Memory, Outcome, PageModel, RawDecode, Stop};
use crate::table::ROWS;

/// A model's number in a case seed.
fn model_tag(m: PageModel) -> u64 {
    match m {
        PageModel::Rev2 => 2,
        PageModel::Lead3Mdp => 3,
    }
}

/// How many cases a soft-dual class gets for each case a row gets (the decode differential, the row differential, the
/// mode matrices' second matrix): one class stands for every pair of its member rows \[S\].
pub const SOFT_DUAL_WEIGHT: u32 = 8;

/// The soft-dual classes a decoder takes (with the `soft_dual` knob, the default: the delta register's
/// `L3-SD-FAMILY`, `R2-SOFT-DUAL`), each with the rows its packets draw their members from ([`synth::soft_mem_rows`], a
/// memory second's; [`synth::soft_mar_firsts`], a MAR second's first).
fn soft_forms(dec: &Decoder) -> Vec<(SoftForm, Vec<u16>)> {
    if !dec.soft_dual_head(0x8A) {
        return Vec::new();
    }
    let pool = rows_of(dec);
    vec![
        (SoftForm::Mem, synth::soft_mem_rows(dec, &pool)),
        (SoftForm::Mar, synth::soft_mar_firsts(dec, &pool)),
    ]
}

/// The decode differential — the decode differential. For each configuration, every row (Table 6-1's and the page
/// model's delta rows) encoded `per_row` times with random fields (the generators' addressing bytes and extensions),
/// followed by random bytes; each soft-dual class [`SOFT_DUAL_WEIGHT`] times as often, three packets
/// in four the decoder takes ([`synth::soft_dual`]: random member rows and fields) and one in four a form it may refuse
/// ([`synth::soft_dual_any`]), reported under the class's number ([`SoftForm::row`]); then `random` strings of 8
/// uniform bytes. The machine under test must return exactly the reference's [`RawDecode`].
pub fn decode_differential<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    cfgs: &[Config],
    seed: u64,
    per_row: u32,
    random: u32,
) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        let tag = model_tag(cfg.model);
        let mut check = |rep: &mut Report, bytes: &[u8], row: u16, cs: u64| {
            let want = reference.decode(cfg.model, cfg.decode, bytes);
            let got = ut.decode(cfg.model, cfg.decode, bytes);
            rep.cases += 1;
            rep.steps += 1;
            if matches!(want, RawDecode::Insn(_) | RawDecode::SoftDual { .. }) {
                rep.ran += 1;
            }
            if got != want {
                rep.mismatch(Mismatch {
                    driver: "decode",
                    model: cfg.model,
                    seed: cs,
                    row,
                    step: 0,
                    what: vec![alloc::format!("{bytes:02x?}: {got:?} vs {want:?}")],
                    at: Boundary::Decode,
                    twice: false,
                });
            }
        };
        for id in rows_of(&dec) {
            for k in 0..per_row {
                let cs = case_seed(seed, &[0xA3, tag, u64::from(id), u64::from(k)]);
                let mut rng = Rng::new(cs);
                let e = rng_e(&mut rng, &dec, id);
                let mut bytes = synth::insn(&mut rng, &dec, id, e);
                bytes.extend((0..4).map(|_| rng.bits(8) as u8));
                check(&mut rep, &bytes, id, cs);
                let e = rep.rows.entry(id).or_insert((0, 0));
                e.0 += 1;
            }
        }
        let pool = rows_of(&dec);
        for (form, members) in soft_forms(&dec) {
            let id = form.row().0;
            for k in 0..per_row * SOFT_DUAL_WEIGHT {
                let cs = case_seed(seed, &[0xA3, tag, u64::from(id), u64::from(k)]);
                let mut rng = Rng::new(cs);
                let mut bytes = if rng.chance(1, 4) {
                    synth::soft_dual_any(&mut rng, &dec, form, &pool)
                } else {
                    synth::soft_dual(&mut rng, &dec, form, &members, synth::RAW_DRAW)
                };
                bytes.extend((0..4).map(|_| rng.bits(8) as u8));
                check(&mut rep, &bytes, id, cs);
                let e = rep.rows.entry(id).or_insert((0, 0));
                e.0 += 1;
            }
        }
        for k in 0..random {
            let cs = case_seed(seed, &[0xA3, tag, 0, u64::from(k)]);
            let mut rng = Rng::new(cs);
            let bytes: Vec<u8> = (0..8).map(|_| rng.bits(8) as u8).collect();
            check(&mut rep, &bytes, 0, cs);
        }
    }
    rep
}

/// The rows a decoder has: Table 6-1's 393, then its page model's delta rows (the register's adopted encodings).
fn rows_of(dec: &Decoder) -> Vec<u16> {
    ROWS.iter().map(|r| r.id).chain(dec.delta_rows()).collect()
}

/// A random enable bit for rows that have one (the decode differential only: the bit is a decoded field like any
/// other).
fn rng_e(rng: &mut Rng, dec: &Decoder, row: u16) -> u32 {
    u32::from(dec.layout(row).has_e() && rng.chance(1, 2))
}

/// Runs one case on both machines for up to `steps` boundaries (`lines` gives each boundary's inputs from the
/// reference's state), comparing after each; ends at the first mismatch or when the reference stops.
#[allow(clippy::too_many_arguments)] // a case's coordinates, kept explicit for the report
fn run_case<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    reference: &mut RefUnderTest,
    rep: &mut Report,
    cfg: &Config,
    st: &MachineState,
    mem: &Memory,
    steps: u32,
    lines: &mut dyn FnMut(u32, &MachineState) -> Lines,
    at: (&'static str, u16, u64),
) {
    let (driver, row, cs) = at;
    ut.load(cfg, st, mem);
    reference.load(cfg, st, mem);
    rep.cases += 1;
    let mut ran = 0u64;
    for i in 0..steps {
        let l = lines(i, &reference.machine().st);
        let pc = reference.machine().st.pc;
        let want = reference.step(&l);
        let got = ut.step(&l);
        rep.steps += 1;
        let stopped = matches!(want, Outcome::Stop(_));
        if !stopped {
            rep.ran += 1;
            ran += 1;
        }
        let mut what = Vec::new();
        if !same_outcome(&got, &want) {
            what.push(alloc::format!("outcome: {got:?} vs {want:?}"));
        }
        what.extend(state_diff(&ut.state(), &reference.state()));
        what.extend(memory_diff(ut, reference));
        if !what.is_empty() {
            let at = if matches!(want, Outcome::Interrupt { .. } | Outcome::Idle) {
                Boundary::Interrupt
            } else {
                Boundary::at(reference.machine(), pc)
            };
            let twice = matches!(want, Outcome::Stop(Stop::Unspecified { what, .. }) if what == WRITTEN_TWICE)
                && !matches!(got, Outcome::Stop(_));
            rep.mismatch(Mismatch {
                driver,
                model: cfg.model,
                seed: cs,
                row,
                step: i,
                what,
                at,
                twice,
            });
            break;
        }
        if stopped {
            break;
        }
    }
    if row != 0 {
        let e = rep.rows.entry(row).or_insert((0, 0));
        e.0 += 1;
        e.1 += ran;
    }
}

/// The quiet inputs: no request, no NMI, no reset.
fn quiet(_: u32, _: &MachineState) -> Lines {
    Lines::default()
}

/// A random program address with room after it, clear of the MMR block.
fn code_address(rng: &mut Rng) -> u32 {
    0x00_0200 + rng.below(0xFF_FC00) as u32
}

/// The row differential — for each configuration, each row (the finest instruction class; the delta rows too) `per_row`
/// times: a random edge-biased state and memory, the row with random fields at a random address, one boundary compared.
/// Each soft-dual class [`SOFT_DUAL_WEIGHT`] times as often: one random packet of the class a case
/// ([`synth::soft_dual`]), reported under the class's number ([`SoftForm::row`]).
pub fn row_differential<U: C55xUnderTest + ?Sized>(ut: &mut U, cfgs: &[Config], seed: u64, per_row: u32) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        let tag = model_tag(cfg.model);
        for id in rows_of(&dec) {
            for k in 0..per_row {
                let cs = case_seed(seed, &[0xB2, tag, u64::from(id), u64::from(k)]);
                drawn_case(
                    ut,
                    &mut reference,
                    &mut rep,
                    cfg,
                    ("rows", id, cs),
                    |_, _| {},
                    |rng| synth::insn(rng, &dec, id, 0),
                );
            }
        }
        for (form, members) in soft_forms(&dec) {
            let id = form.row().0;
            for k in 0..per_row * SOFT_DUAL_WEIGHT {
                let cs = case_seed(seed, &[0xB2, tag, u64::from(id), u64::from(k)]);
                drawn_case(
                    ut,
                    &mut reference,
                    &mut rep,
                    cfg,
                    ("rows", id, cs),
                    |_, _| {},
                    |rng| synth::soft_dual(rng, &dec, form, &members, synth::RAW_DRAW),
                );
            }
        }
    }
    rep
}

/// The reserved bits a later manual uses, which the other drivers' generators leave 0: for each configuration, each row
/// of [`LATER_FORMS`] and each of its reserved bits `per_bit` cases with that bit set and the others drawn. The row
/// stands alone, or, where it may, as a pair's second or as a soft-dual packet's MAR second, a third of the cases each.
/// One boundary compared, as in [`row_differential`]; the reference runs none of them.
pub fn later_differential<U: C55xUnderTest + ?Sized>(ut: &mut U, cfgs: &[Config], seed: u64, per_bit: u32) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        let tag = model_tag(cfg.model);
        for &row in LATER_FORMS {
            let masks: Vec<(usize, u8)> = (1..usize::from(dec.layout(row).len))
                .map(|i| (i, reserved_bits(row, i)))
                .filter(|(_, m)| *m != 0)
                .collect();
            for &(at, mask) in &masks {
                for bit in (0..8).map(|b| 1u8 << b).filter(|b| mask & b != 0) {
                    for k in 0..per_bit {
                        let path = [0x1A7E, tag, u64::from(row), u64::from(bit), u64::from(k)];
                        let bytes = |rng: &mut Rng| {
                            // the `mar()` rows alone have an enable bit, and are a MAR second's
                            let mar = dec.layout(row).has_e();
                            let e = u32::from(mar && k % 3 == 1);
                            let mut b = synth::insn(rng, &dec, row, e);
                            b[at] |= bit | (rng.bits(8) as u8 & mask);
                            match k % 3 {
                                1 if mar => [&[synth::NOP][..], &b].concat(),
                                // `T0 = *AR1` before it
                                2 if mar => encode::soft_dual(&[0xA4, 0x21], &b, None),
                                _ => b,
                            }
                        };
                        let case = ("later", row, case_seed(seed, &path));
                        // no interrupt enabled: one taken at the boundary would come before the instruction
                        let quiet = |_: &mut Rng, st: &mut MachineState| (st.ier, st.nmi_pending) = ([0; 2], false);
                        drawn_case(ut, &mut reference, &mut rep, cfg, case, quiet, bytes);
                    }
                }
            }
        }
    }
    rep
}

/// The program differential's shape: what the programs hold and how often interrupts are requested.
/// [`Sequences::DEFAULT`] is the program differential's first shape — the same programs, states and requests from the
/// same seeds; the others add nested repeats, the three stack configurations, legal parallel and soft-dual pairs, and
/// interrupts injected at random boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sequences {
    /// A maskable request at a boundary, one of the lines IER enables, with probability 1 / `irq_one_in` (0: none).
    pub irq_one_in: u64,
    /// An NMI request at a boundary with probability 1 / `nmi_one_in` (0: none).
    pub nmi_one_in: u64,
    /// Every program starts with interrupts open: INTM clear and every IER bit set (otherwise the random state's).
    pub open: bool,
    /// The programs' additions ([`synth::Shape`]): soft-dual pairs, a service routine that opens INTM.
    pub shape: synth::Shape,
}

impl Sequences {
    /// The program differential's first shape: a request one boundary in 12 and an NMI one in 200, from the random
    /// state's INTM and IER.
    pub const DEFAULT: Sequences = Sequences {
        irq_one_in: 12,
        nmi_one_in: 200,
        open: false,
        shape: synth::Shape {
            soft_dual: false,
            nesting: false,
            intm_sections: false,
            coverage: false,
            xcc_after: false,
        },
    };

    /// Interrupts everywhere: INTM clear and every line enabled at the start, a request one boundary in 4 and an NMI
    /// one in 50, critical sections among the items (INTM set and cleared, the pre-2.2 window between), and a service
    /// routine that opens INTM, so interrupts are taken inside repeats, loops, the subroutine, the INTM window and each
    /// other, in each stack configuration.
    pub const INTERRUPTS: Sequences = Sequences {
        irq_one_in: 4,
        nmi_one_in: 50,
        open: true,
        shape: synth::Shape {
            soft_dual: false,
            nesting: true,
            intm_sections: true,
            coverage: false,
            xcc_after: false,
        },
    };

    /// A soft-dual packet in every pair slot ([`synth`]'s `soft_pair`, the delta register's `L3-SD-LAYOUT`) whatever
    /// the decoder takes: twice as many as the default programs hold, run as pairs.
    pub const SOFT_DUAL: Sequences = Sequences {
        shape: synth::Shape {
            soft_dual: true,
            nesting: false,
            intm_sections: false,
            coverage: false,
            xcc_after: false,
        },
        ..Sequences::DEFAULT
    };

    /// The other paired head of execute-conditionally (0x9F, the delta register's `L3-XCC-9F`) in half the
    /// execute-conditionally items, which are about a fifth of the items: the instruction before it runs whatever the
    /// condition, the verdict, read as the pair starts, decides for the packet after the pair, and a request waits
    /// between the two.
    pub const XCC_AFTER: Sequences = Sequences {
        shape: synth::Shape {
            soft_dual: false,
            nesting: false,
            intm_sections: false,
            coverage: false,
            xcc_after: true,
        },
        ..Sequences::DEFAULT
    };
}

/// The program differential's case `k` under `cfg`: its seed, its start state and memory, and the random source of its
/// requests.
fn program_case(
    cfg: &Config,
    dec: &Decoder,
    seed: u64,
    k: u32,
    items: usize,
    sq: &Sequences,
) -> (u64, MachineState, Memory, Rng) {
    let cs = case_seed(seed, &[0xB25, model_tag(cfg.model), u64::from(k)]);
    let mut rng = Rng::new(cs);
    let c54 = rng.chance(1, 4);
    let prog = synth::program_shaped(&mut rng, dec, cfg.model, items, !c54, sq.shape);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, !c54);
    set_flag(cfg.model, &mut st, Flag::C54cm, c54);
    st.stack_mode = (k % 3) as u8;
    if sq.open {
        set_flag(cfg.model, &mut st, Flag::Intm, false);
        st.ier = [0xFFFC, 0x07FF];
    }
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    synth::place(&mut mem, &prog);
    let irq = Rng::new(rng.next_u64());
    (cs, st, mem, irq)
}

/// A boundary's requests under `sq`, drawn from `irq` against the state `s` before it.
fn program_lines(irq: &mut Rng, s: &MachineState, sq: &Sequences) -> Lines {
    let mut l = Lines::default();
    if sq.irq_one_in > 0 && irq.chance(1, sq.irq_one_in) {
        let enabled: Vec<(usize, u16)> = (0..2)
            .flat_map(|r| (0..16).map(move |b| (r, 1u16 << b)))
            .filter(|(r, b)| s.ier[*r] & b != 0)
            .collect();
        if !enabled.is_empty() {
            let (r, b) = irq.pick(&enabled);
            l.request[r] = b;
        }
    }
    l.nmi = sq.nmi_one_in > 0 && irq.chance(1, sq.nmi_one_in);
    l
}

/// The program differential — for each configuration, `programs` random programs of `items` top-level items (nested
/// block repeats, single and conditional repeats, legal pairs, calls, execute conditionally), run for up to `steps`
/// boundaries. The stack configuration cycles through the three; a quarter of the programs run with C54CM = 1 (and no
/// nesting). At each boundary an enabled maskable interrupt is requested with probability 1/12 and NMI with 1/200
/// ([`Sequences::DEFAULT`]; [`program_differential_with`] for the others).
pub fn program_differential<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    cfgs: &[Config],
    seed: u64,
    programs: u32,
    items: usize,
    steps: u32,
) -> Report {
    program_differential_with(ut, cfgs, seed, programs, items, steps, &Sequences::DEFAULT)
}

/// [`program_differential`] in the shape `sq`.
pub fn program_differential_with<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    cfgs: &[Config],
    seed: u64,
    programs: u32,
    items: usize,
    steps: u32,
    sq: &Sequences,
) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        for k in 0..programs {
            let (cs, st, mem, mut irq) = program_case(cfg, &dec, seed, k, items, sq);
            let mut lines = |_: u32, s: &MachineState| program_lines(&mut irq, s, sq);
            run_case(
                ut,
                &mut reference,
                &mut rep,
                cfg,
                &st,
                &mem,
                steps,
                &mut lines,
                ("programs", 0, cs),
            );
        }
    }
    rep
}

/// What a the program differential run exercises, counted on this reference alone over the same cases
/// [`program_differential_with`] compares: the programs by stack configuration and mode, the packets retired by kind,
/// the repeat, loop, call and interrupt rows retired, the boundaries run with two loop levels active, the interrupts
/// taken and where, and what ended the programs that stopped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Census {
    /// Programs run.
    pub programs: u64,
    /// Programs per stack configuration (0 dual fast, 1 dual slow, 2 the 32-bit stack).
    pub stack_modes: [u64; 3],
    /// Programs run with C54CM = 1.
    pub c54: u64,
    /// Boundaries run.
    pub boundaries: u64,
    /// Packets retired, by kind: `one`, `pair` (an enable bit), `soft-dual`, `xcc pair`, `xcc after`, `qualified`.
    pub packets: BTreeMap<&'static str, u64>,
    /// Rows retired that shape the flow: the repeats, the loops and their counters, calls, returns, execute
    /// conditionally, INTM's clear.
    pub flow_rows: BTreeMap<&'static str, u64>,
    /// Boundaries run inside a single repeat, one block-repeat level, two levels.
    pub inside: BTreeMap<&'static str, u64>,
    /// Boundaries with a request raised (a maskable line or NMI).
    pub requested: u64,
    /// Interrupts taken: maskable, and NMI.
    pub taken: [u64; 2],
    /// Interrupts taken per stack configuration.
    pub taken_by_stack: [u64; 3],
    /// Where the interrupts were taken (a boundary may count in several): inside a single repeat, a block-repeat
    /// level, two levels, the subroutine, the service routine (nested), the pre-2.2 INTM window, the main code.
    pub taken_in: BTreeMap<&'static str, u64>,
    /// What ended the programs that stopped, by the reference's stop kind.
    pub stops: BTreeMap<&'static str, u64>,
    /// The rows retired: an instruction's, a pair's two, a qualified instruction's and its qualifier's, a soft-dual
    /// packet's two and its class's number (`SoftForm::row`) -- the coverage table's the program differential column.
    pub rows: BTreeSet<u16>,
}

/// A packet's flow rows for the census.
fn flow_row(row: u16) -> Option<&'static str> {
    Some(match row {
        98 | 6 => "repeat(k)",
        1 => "while (cond && (RPTC < k8)) repeat",
        90..=93 => "repeat(CSR)",
        7 => "blockrepeat",
        97 => "localrepeat",
        48 => "BRC0 = k12",
        49 => "BRC1 = k12",
        5 => "call L16",
        94 => "return",
        95 => "return_int",
        218 | 219 => "execute (alone)",
        225..=228 => "execute (paired)",
        84 => "bit(ST1, k4) = #0",
        85 => "bit(ST1, k4) = #1",
        _ => return None,
    })
}

/// A stop's kind for the census.
fn stop_kind(s: &Stop) -> &'static str {
    match s {
        Stop::Unknown { .. } => "unknown",
        Stop::Ambiguous { .. } => "ambiguous",
        Stop::Delta { .. } => "delta",
        Stop::Unimplemented { .. } => "unimplemented",
        Stop::Unspecified { .. } => "unspecified",
        Stop::Illegal { .. } => "illegal",
        Stop::UnknownMmr { .. } => "unknown MMR",
    }
}

/// The census of [`program_differential_with`]'s cases (the same seeds, programs and requests) on this reference alone.
#[must_use]
pub fn program_census(cfgs: &[Config], seed: u64, programs: u32, items: usize, steps: u32, sq: &Sequences) -> Census {
    let mut c = Census::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        for k in 0..programs {
            let (_, st, mem, mut irq) = program_case(cfg, &dec, seed, k, items, sq);
            let mode = usize::from(st.stack_mode % 3);
            c.programs += 1;
            c.stack_modes[mode] += 1;
            c.c54 += u64::from(flag(cfg.model, &st, Flag::C54cm));
            reference.load(cfg, &st, &mem);
            for _ in 0..steps {
                let s = reference.machine().st.clone();
                let l = program_lines(&mut irq, &s, sq);
                c.boundaries += 1;
                c.requested += u64::from(l.nmi || l.request != [0, 0]);
                let code = s.loop_ctx & 0x0F;
                let mut here: Vec<&'static str> = Vec::new();
                if s.loop_ctx & 0x80 != 0 {
                    here.push("a single repeat");
                }
                match code {
                    7..=9 => here.push("two block-repeat levels"),
                    2 | 3 => here.push("one block-repeat level"),
                    _ => {}
                }
                for h in &here {
                    *c.inside.entry(h).or_default() += 1;
                }
                let pc = s.pc & 0xFF_FFFF;
                let bytes: Vec<u8> = (0..16)
                    .map(|i| reference.machine().mem.prog_byte((pc + i) & 0xFF_FFFF))
                    .collect();
                let o = reference.step(&l);
                match o {
                    Outcome::Retired => {
                        let (kind, rows): (&'static str, Vec<u16>) = match dec.decode_packet(&bytes) {
                            crate::decode::Packet::One(a) => ("one", vec![a.row.0]),
                            crate::decode::Packet::Two(a, b, crate::decode::Join::EnableBit) => {
                                ("pair", vec![a.row.0, b.row.0])
                            }
                            crate::decode::Packet::Two(a, b, crate::decode::Join::XccSecond) => {
                                ("xcc pair", vec![a.row.0, b.row.0])
                            }
                            crate::decode::Packet::Two(a, b, crate::decode::Join::XccAfter) => {
                                ("xcc after", vec![a.row.0, b.row.0])
                            }
                            crate::decode::Packet::Two(a, q, crate::decode::Join::Qualifier) => {
                                ("qualified", vec![a.row.0, q.row.0])
                            }
                            // a soft-dual packet: its members' rows and its class's number (`SoftForm::row`)
                            crate::decode::Packet::SoftDual(a, b, class) => {
                                ("soft-dual", vec![a.row.0, b.row.0, class.form().row().0])
                            }
                            _ => ("other", vec![]),
                        };
                        *c.packets.entry(kind).or_default() += 1;
                        for r in rows {
                            c.rows.insert(r);
                            if let Some(n) = flow_row(r) {
                                *c.flow_rows.entry(n).or_default() += 1;
                            }
                        }
                    }
                    Outcome::Interrupt { vector } => {
                        c.taken[usize::from(vector == 1)] += 1;
                        c.taken_by_stack[mode] += 1;
                        if (synth::ISR..synth::ISR + 0x100).contains(&pc) {
                            here.push("the service routine (nested)");
                        } else if (synth::SUB..synth::SUB + 0x100).contains(&pc) {
                            here.push("the subroutine");
                        }
                        if s.intm_lag != 0 {
                            here.push("the pre-2.2 INTM window");
                        }
                        if here.is_empty() {
                            here.push("the main code, outside loops");
                        }
                        for h in here {
                            *c.taken_in.entry(h).or_default() += 1;
                        }
                    }
                    Outcome::Idle => {}
                    Outcome::Stop(s) => {
                        *c.stops.entry(stop_kind(&s)).or_default() += 1;
                        break;
                    }
                }
            }
        }
    }
    c
}

/// The pair differential — parallel pairs, and the same pairs run again. For each configuration and each pairable row
/// ([`synth::pairable_rows`]) with a parallel-enable bit, `per_row` pairs with it as the second member -- one in four
/// the row paired with itself, with the first's very fields, one in four a first of its opcode family (the same head
/// byte), the others a random pairable first -- each from a random edge-biased state at a random address, compared at
/// one boundary; and, where this reference retires the pair, compared again from the state it left and from a state
/// between the two ([`synth::mix`]), the same pair at the same address. Run again, the pair's writes repeat the values
/// the registers already hold -- all of them, or some -- and a pair with itself repeats its first member's writes, so
/// only a machine's bookkeeping of the writes themselves -- not of the values they change -- tells one register written
/// twice in a phase from two registers written once (SPRU375G §2.2: "a particular register or memory location can only
/// be written once per pipeline phase"). The soft-dual packets too (the delta register's
/// `L3-SD-FAMILY`: a pair by the pipeline's phases, whose pointer writes both members may leave at one value,
/// `L3-DUAL-ONE-MOD`): each class [`SOFT_DUAL_WEIGHT`] times as often as a row, one packet a case drawn as a program
/// draws them ([`synth::PROGRAM_DRAW`]), run and run again alike, reported under the class's number
/// ([`SoftForm::row`]).
pub fn pair_differential<U: C55xUnderTest + ?Sized>(ut: &mut U, cfgs: &[Config], seed: u64, per_row: u32) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    for cfg in cfgs {
        let dec = Decoder::with_knobs(cfg.model, cfg.decode);
        let tag = model_tag(cfg.model);
        let rows = synth::pairable_rows(cfg.model);
        let paired: Vec<u16> = rows.iter().copied().filter(|r| dec.layout(*r).has_e()).collect();
        // a row's head byte, its enable bit cleared: the rows of one opcode family (the loads of BRC0 and BRC1, of BK03
        // and BKC, of an accumulator and an auxiliary register)
        let head = |r: u16| {
            let l = dec.layout(r);
            (l.value >> (u32::from(l.len - 1) * 8)) as u8 & 0xFE
        };
        for &b in &paired {
            let siblings: Vec<u16> = rows.iter().copied().filter(|r| head(*r) == head(b)).collect();
            for k in 0..per_row {
                let cs = case_seed(seed, &[0xB2F, tag, u64::from(b), u64::from(k)]);
                let mut rng = Rng::new(cs);
                let same = k % 4 == 0;
                let a = match k % 4 {
                    0 => b,
                    1 => rng.pick(&siblings),
                    _ => rng.pick(&rows),
                };
                let Some(bytes) = synth::pair_of(&mut rng, &dec, a, b, same) else {
                    continue;
                };
                pair_case(ut, &mut reference, &mut rep, cfg, &mut rng, &bytes, ("pairs", b, cs));
            }
        }
        for (form, members) in soft_forms(&dec) {
            let id = form.row().0;
            for k in 0..per_row * SOFT_DUAL_WEIGHT {
                let cs = case_seed(seed, &[0xB2F, tag, u64::from(id), u64::from(k)]);
                let mut rng = Rng::new(cs);
                let bytes = synth::soft_dual(&mut rng, &dec, form, &members, synth::PROGRAM_DRAW);
                pair_case(ut, &mut reference, &mut rep, cfg, &mut rng, &bytes, ("pairs", id, cs));
            }
        }
    }
    rep
}

/// One the pair differential case: `bytes` at a random address from a random edge-biased state, compared at one
/// boundary; where this reference retires the packet, compared again from the state it left and from a state between
/// the two ([`synth::mix`]), the same packet at the same address.
fn pair_case<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    reference: &mut RefUnderTest,
    rep: &mut Report,
    cfg: &Config,
    rng: &mut Rng,
    bytes: &[u8],
    tag: (&'static str, u16, u64),
) {
    let pc = code_address(rng);
    let st = synth::state(rng, cfg.model, pc);
    let mut mem = synth::memory(rng, cfg.model, &st);
    put_code(&mut mem, pc, bytes);
    run_case(ut, reference, rep, cfg, &st, &mem, 1, &mut quiet, tag);
    // again, from the state this reference's run of the packet left
    reference.load(cfg, &st, &mem);
    if reference.step(&Lines::default()) == Outcome::Retired {
        let mut again = reference.machine().st.clone();
        again.pc = pc;
        let mem = reference.machine().mem.clone();
        let between = synth::mix(rng, cfg.model, &st, &again);
        run_case(ut, reference, rep, cfg, &again, &mem, 1, &mut quiet, tag);
        run_case(ut, reference, rep, cfg, &between, &mem, 1, &mut quiet, tag);
    }
}

/// One case drawn from its seed (`tag`'s third part), in this order: a random program address, a random edge-biased
/// state, which `setup` then adjusts (the mode matrices' forced modes), the memory, and the instruction's bytes
/// (`bytes`), put at the address and compared at one boundary. The order is the seed's: a case replays alone only while
/// it holds.
fn drawn_case<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    reference: &mut RefUnderTest,
    rep: &mut Report,
    cfg: &Config,
    tag: (&'static str, u16, u64),
    setup: impl FnOnce(&mut Rng, &mut MachineState),
    bytes: impl FnOnce(&mut Rng) -> Vec<u8>,
) {
    let mut rng = Rng::new(tag.2);
    let pc = code_address(&mut rng);
    let mut st = synth::state(&mut rng, cfg.model, pc);
    setup(&mut rng, &mut st);
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    put_code(&mut mem, pc, &bytes(&mut rng));
    run_case(ut, reference, rep, cfg, &st, &mem, 1, &mut quiet, tag);
}

/// The mode bits of the mode matrices' first matrix (SPRU371F §2.10: the D unit's arithmetic modes).
pub const MODE_BITS: [Flag; 8] = [
    Flag::M40,
    Flag::Sxmd,
    Flag::Satd,
    Flag::Frct,
    Flag::Rdm,
    Flag::Smul,
    Flag::C16,
    Flag::C54cm,
];

/// The rows of the mode matrices' first matrix: the D-unit classes (`arith`, `logic`, `mac`).
#[must_use]
pub fn d_unit_rows() -> Vec<u16> {
    ROWS.iter()
        .map(|r| r.id)
        .filter(|r| matches!(sem::class(*r), "arith" | "logic" | "mac"))
        .collect()
}

/// The rows of the mode matrices' second matrix: those with a memory operand.
#[must_use]
pub fn memory_rows() -> Vec<u16> {
    ROWS.iter()
        .map(|r| r.id)
        .filter(|r| {
            let p = sem::plan(*r);
            p.smem.is_some() || p.dual.is_some() || p.cmem.is_some()
        })
        .collect()
}

/// Sets every pointer's linear/circular bit and, for circular, puts every pointer inside a valid buffer; one state in
/// four anywhere its index's bits reach (the delta register's `L3-CIRC-INDEX` and `R2-CIRC-INDEX`). T0 and T1 are steps
/// of up to the whole buffer (`L3-CIRC-STEP`), under revision 2 in one state of four up to twice as long
/// (`R2-CIRC-STEP`: past the index's bits both models stop).
fn circular(rng: &mut Rng, model: PageModel, st: &mut MachineState, on: bool) {
    for n in 0..8 {
        set_flag(model, st, Flag::Arlc(n), on);
    }
    set_flag(model, st, Flag::Cdplc, on);
    if on {
        let bk = 2 + rng.below(15) as u16;
        st.bk = [bk; 3];
        let mask = (1u16 << (16 - bk.leading_zeros())) - 1;
        let outside = rng.chance(1, 4);
        let indices = if outside { u64::from(mask) + 1 } else { u64::from(bk) };
        for p in st.ar.iter_mut().chain(core::iter::once(&mut st.cdp)) {
            *p = (*p & !mask & 0x7FFF) | rng.below(indices) as u16;
        }
        for b in &mut st.bsa {
            *b &= 0x7FFF;
        }
        let longest = if model == PageModel::Rev2 && rng.chance(1, 4) {
            2 * bk
        } else {
            bk
        };
        for t in &mut st.t[0..2] {
            *t = (rng.below(u64::from(2 * longest + 1)) as i16 - longest as i16) as u16;
        }
    }
    synth::canonical(model, st);
}

/// The mode matrices' second matrix's cell `combo`: ARMS its bit 0, CPL its bit 1, every pointer circular when its bit
/// 2 is set.
fn arms_cpl_circular(rng: &mut Rng, model: PageModel, st: &mut MachineState, combo: u64) {
    set_flag(model, st, Flag::Arms, combo & 1 == 1);
    set_flag(model, st, Flag::Cpl, combo & 2 == 2);
    circular(rng, model, st, combo & 4 == 4);
}

/// The mode matrices — the mode matrices. Matrix 1: every combination of [`MODE_BITS`] the page model's layout has,
/// over every `stride`-th D-unit row, `per_cell` cases each. Matrix 2: ARMS × CPL × circular, over every `stride`-th
/// row with a memory operand, `per_cell` cases each, and over the soft-dual classes, `per_cell` ×
/// [`SOFT_DUAL_WEIGHT`] packets each (a MAR second's first reads its operand byte under ARMS and CPL as its row does
/// alone; a memory second's operands are dual, which ARMS leaves alone). One boundary per case.
pub fn mode_matrices<U: C55xUnderTest + ?Sized>(
    ut: &mut U,
    cfgs: &[Config],
    seed: u64,
    per_cell: u32,
    stride: usize,
) -> Report {
    let mut rep = Report::default();
    let mut reference = RefUnderTest::new();
    let stride = stride.max(1);
    let d_rows: Vec<u16> = d_unit_rows().into_iter().step_by(stride).collect();
    let m_rows: Vec<u16> = memory_rows().into_iter().step_by(stride).collect();
    for cfg in cfgs {
        let model = cfg.model;
        let dec = Decoder::with_knobs(model, cfg.decode);
        let tag = model_tag(model);
        let bits: Vec<Flag> = MODE_BITS
            .iter()
            .copied()
            .filter(|f| place(model, *f).is_some())
            .collect();
        for combo in 0..1u64 << bits.len() {
            for &row in &d_rows {
                for k in 0..per_cell {
                    let cs = case_seed(seed, &[0xB31, tag, combo, u64::from(row), u64::from(k)]);
                    drawn_case(
                        ut,
                        &mut reference,
                        &mut rep,
                        cfg,
                        ("modes", row, cs),
                        |_, st| {
                            for (i, f) in bits.iter().enumerate() {
                                set_flag(model, st, *f, combo >> i & 1 == 1);
                            }
                            synth::canonical(model, st);
                        },
                        |rng| synth::insn(rng, &dec, row, 0),
                    );
                }
            }
        }
        let soft = soft_forms(&dec);
        for combo in 0..8u64 {
            for (form, members) in &soft {
                let id = form.row().0;
                for k in 0..per_cell * SOFT_DUAL_WEIGHT {
                    let cs = case_seed(seed, &[0xB32, tag, combo, u64::from(id), u64::from(k)]);
                    drawn_case(
                        ut,
                        &mut reference,
                        &mut rep,
                        cfg,
                        ("modes", id, cs),
                        |rng, st| arms_cpl_circular(rng, model, st, combo),
                        |rng| synth::soft_dual(rng, &dec, *form, members, synth::RAW_DRAW),
                    );
                }
            }
            for &row in &m_rows {
                for k in 0..per_cell {
                    let cs = case_seed(seed, &[0xB32, tag, combo, u64::from(row), u64::from(k)]);
                    drawn_case(
                        ut,
                        &mut reference,
                        &mut rep,
                        cfg,
                        ("modes", row, cs),
                        |rng, st| arms_cpl_circular(rng, model, st, combo),
                        |rng| synth::insn(rng, &dec, row, 0),
                    );
                }
            }
        }
    }
    rep
}

/// Both page models with their default knobs.
#[must_use]
pub fn both_models() -> [Config; 2] {
    [Config::new(PageModel::Rev2), Config::new(PageModel::Lead3Mdp)]
}
