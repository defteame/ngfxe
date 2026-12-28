// SPDX-License-Identifier: MPL-2.0

//! TI's hardware extensions (`copr()`, `ngfxe_cpu_c55x::copr`), on programs built in code (never cut from firmware): each
//! data flow hands the coprocessor its code, its accumulators and the words the qualified instruction reads, its
//! pointers moving as that instruction's would, and writes back what the coprocessor returns; the 24-bit form's store
//! writes its accumulator as the pair began; an arrangement outside the data flows, and a code the coprocessor does not
//! take, change nothing; a bus without a coprocessor stops; revision 2 runs all of it the same.

mod support;

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult, Shape};
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, CoreFacts, Lead3, Step, Stop};
use ngfxe_emu_core::{IrqInputs, Origin};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_isa_c55x::soft_dual;
use ngfxe_isa_c55x::table::Qual;
use support::{Asm, CODE, core_with};

/// A coprocessor on the bare bus: it records each operation and answers with [`answer`], or with nothing (`mute`: a
/// code it does not take).
struct Coproc {
    inner: BareBus,
    ops: Vec<CoprOp>,
    mute: bool,
}

/// What the test coprocessor writes: ACy a mix of everything it was given, ACx (the dual flow's) another.
fn answer(op: &CoprOp) -> CoprResult {
    let acy = u64::from(op.code) << 32
        ^ u64::from(op.mem[0]) << 16
        ^ u64::from(op.mem[1])
        ^ u64::from(op.mem[2]) << 8
        ^ op.acx.rotate_left(3)
        ^ op.acy.rotate_left(7);
    CoprResult {
        acx: (op.shape == Some(Shape::Dual)).then_some((acy ^ 0x55_5555_5555) & 0xFF_FFFF_FFFF),
        acy: Some(acy & 0xFF_FFFF_FFFF),
    }
}

impl C55xBus for Coproc {
    const CORE: CoreFacts = BareBus::CORE;

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        self.inner.irq_inputs()
    }
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        self.ops.push(*op);
        Some(if self.mute || op.shape.is_none() {
            CoprResult::default()
        } else {
            answer(op)
        })
    }
}

impl ngfxe_emu_core::StepCrossing for Coproc {}

/// The data words the operands point at.
const X: u32 = 0x4000;
const Y: u32 = 0x4100;
const C: u32 = 0x4200;
/// Where the long stores go.
const S: u32 = 0x4300;

/// A Lead3 core running `code` beside a coprocessor, AR2 at [`X`], AR1 at [`Y`], CDP at [`C`], AR3 at [`S`], the
/// accumulators and the words there seeded.
fn machine(code: &[u8]) -> (Lead3<Coproc>, Coproc) {
    machine_of(Config::lead3(), code)
}

/// The same with a core of `cfg`.
fn machine_of(cfg: Config, code: &[u8]) -> (Lead3<Coproc>, Coproc) {
    let (_, inner) = core_with(cfg, code);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    let mut bus = Coproc {
        inner,
        ops: Vec::new(),
        mute: false,
    };
    for (base, seed) in [(X, 0x1100u16), (Y, 0x2200), (C, 0x3300)] {
        let words: Vec<u16> = (0..8).map(|i| seed + i * 0x0101).collect();
        bus.inner.put_words(base, &words);
    }
    let r = c.regs_mut();
    r.ar[2] = X as u16;
    r.ar[1] = Y as u16;
    r.ar[3] = S as u16;
    r.cdp = C as u16;
    r.ac = [0x01_2345_6789, 0x02_468A_CE00, 0x7F_0000_0001, 0x80_1234_5678];
    (c, bus)
}

/// Runs one bundle, which must run.
fn step(c: &mut Lead3<Coproc>, bus: &mut Coproc) {
    assert_eq!(c.step(bus), Step::Ran, "{:?}", c.stopped());
}

/// The status registers, which no extension instruction touches.
fn status(c: &Lead3<Coproc>) -> [u16; 4] {
    c.regs().st
}

/// The `MACM[R][40] … >> #16` row, the dual MACs, the 24-bit store, copr(k6), `ADD dbl(Lmem)`, `SQA`/`SQS`.
const MACM: &str = "10000110 mmmmmmnn nnnnssdd 010guwUr";
const DUAL_85: &str = "10000101 mmmmmmnn nnnn01cc uwddbbgr";
const STORE: &str = "11101011 MMMMMMMM kkss00kk";
const K6: &str = "0101111E 01kkkkkk";
const ADD_DBL: &str = "11101101 MMMMMMMM ssdd000x";
const SQA: &str = "0101010E ddss001r";
const SQS: &str = "0101010E ddss010r";

#[test]
fn the_qualified_macm_hands_over_two_words_and_its_code_and_writes_acy() {
    // AC1 = copr(#0x2d, AC0, *AR2+, *AR1+): the bits u w r are the code's, not a MAC's
    let mut a = Asm::default();
    a.ins(
        MACM,
        &[
            (b'm', dual_indirect(2, 1)),
            (b'n', dual_indirect(1, 1)),
            (b's', 0),
            (b'd', 1),
            (b'u', 1),
            (b'w', 1),
            (b'r', 1),
        ],
        None,
        &[Qual::Copr],
    );
    let (mut c, mut bus) = machine(&a.bytes);
    let (st, ac0) = (status(&c), c.regs().ac[0]);
    step(&mut c, &mut bus);
    let op = CoprOp {
        code: 0x2D,
        shape: Some(Shape::Xy),
        acx: 0x01_2345_6789,
        acy: 0x02_468A_CE00,
        mem: [0x1100, 0x2200, 0],
    };
    assert_eq!(bus.ops, [op]);
    let r = c.regs();
    assert_eq!(r.ac[1], answer(&op).acy.unwrap());
    assert_eq!((r.ac[0], r.ar[2], r.ar[1], r.st), (ac0, X as u16 + 1, Y as u16 + 1, st));
    assert_eq!(r.pc, CODE + 5);
}

#[test]
fn the_qualified_dual_mac_hands_over_three_words_and_writes_both_accumulators() {
    // AC0, AC1 = copr(#0x52, AC0, AC1, *AR2+, *AR1, coef(*CDP+)), on MAS::MAS
    let mut a = Asm::default();
    a.ins(
        DUAL_85,
        &[
            (b'm', dual_indirect(2, 1)),
            (b'n', dual_indirect(1, 0)),
            (b'c', 1),
            (b'd', 0),
            (b'b', 1),
            (b'g', 1),
        ],
        None,
        &[Qual::Copr],
    );
    let (mut c, mut bus) = machine(&a.bytes);
    step(&mut c, &mut bus);
    let op = CoprOp {
        code: 0x52,
        shape: Some(Shape::Dual),
        acx: 0x01_2345_6789,
        acy: 0x02_468A_CE00,
        mem: [0x1100, 0x2200, 0x3300],
    };
    assert_eq!(bus.ops, [op]);
    let (want, r) = (answer(&op), c.regs());
    assert_eq!((Some(r.ac[0]), Some(r.ac[1])), (want.acx, want.acy));
    assert_eq!((r.ar[2], r.ar[1], r.cdp), (X as u16 + 1, Y as u16, C as u16 + 1));
}

#[test]
fn the_store_and_a_0x54_family_second_store_acz_as_the_pair_began() {
    // AC1 = copr(#0x2f, AC0, AC1), dbl(*AR3+) = AC1: the store writes AC1 before the operation's result
    let mut a = Asm::default();
    a.ins(STORE, &[(b'M', ar_indirect(3, 1)), (b'k', 0xF), (b's', 1)], None, &[])
        .par(SQA, &[(b'd', 1), (b's', 0)]);
    let (mut c, mut bus) = machine(&a.bytes);
    step(&mut c, &mut bus);
    let op = CoprOp {
        code: 0x2F,
        shape: Some(Shape::Acc),
        acx: 0x01_2345_6789,
        acy: 0x02_468A_CE00,
        mem: [0; 3],
    };
    assert_eq!(bus.ops, [op]);
    assert_eq!(c.regs().ac[1], answer(&op).acy.unwrap());
    assert_eq!((bus.inner.word(S), bus.inner.word(S + 1)), (Some(0x468A), Some(0xCE00)));
    assert_eq!(c.regs().ar[3], S as u16 + 2);
}

#[test]
fn a_soft_dual_add_dbl_and_the_store_read_one_long_word_and_store_another() {
    // AC1 = copr(#0x13, AC0, dbl(*AR2+)), dbl(*AR3+) = AC1
    let add = encode_bits(ADD_DBL, &[(b's', 0), (b'd', 1), (b'x', 1)], false, None, &[]).unwrap();
    let store = encode_bits(STORE, &[(b'k', 3), (b's', 1)], false, None, &[]).unwrap();
    let p = soft_dual::encode_memory(&add, &store, dual_indirect(2, 1) as u8, dual_indirect(3, 1) as u8).unwrap();
    let (mut c, mut bus) = machine(p.bytes());
    step(&mut c, &mut bus);
    let op = CoprOp {
        code: 0x13,
        shape: Some(Shape::Long),
        acx: 0x01_2345_6789,
        acy: 0x02_468A_CE00,
        mem: [0x1100, 0x1201, 0],
    };
    assert_eq!(bus.ops, [op]);
    assert_eq!(c.regs().ac[1], answer(&op).acy.unwrap());
    assert_eq!((bus.inner.word(S), bus.inner.word(S + 1)), (Some(0x468A), Some(0xCE00)));
    assert_eq!((c.regs().ar[2], c.regs().ar[3]), (X as u16 + 2, S as u16 + 2));
}

#[test]
fn copr_k6_carries_the_code_for_add_dbl_and_for_a_0x54_family_row() {
    // AC1 = copr(#0x13, AC0, dbl(*AR2+)); then AC1 = copr(#0x2b, AC0, AC1)
    let mut a = Asm::default();
    a.ins(ADD_DBL, &[(b'M', ar_indirect(2, 1)), (b's', 0), (b'd', 1)], None, &[])
        .par(K6, &[(b'k', 0x13)])
        .ins(SQS, &[(b'd', 1), (b's', 0)], None, &[])
        .par(K6, &[(b'k', 0x2B)]);
    let (mut c, mut bus) = machine(&a.bytes);
    step(&mut c, &mut bus);
    let long = CoprOp {
        code: 0x13,
        shape: Some(Shape::Long),
        acx: 0x01_2345_6789,
        acy: 0x02_468A_CE00,
        mem: [0x1100, 0x1201, 0],
    };
    let acy = answer(&long).acy.unwrap();
    assert_eq!(
        (bus.ops.as_slice(), c.regs().ac[1], c.regs().ar[2]),
        (&[long][..], acy, X as u16 + 2)
    );
    step(&mut c, &mut bus);
    let acc = CoprOp {
        code: 0x2B,
        shape: Some(Shape::Acc),
        acx: 0x01_2345_6789,
        acy,
        mem: [0; 3],
    };
    assert_eq!(bus.ops[1], acc);
    assert_eq!(c.regs().ac[1], answer(&acc).acy.unwrap());
}

#[test]
fn a_code_the_coprocessor_does_not_take_writes_nothing_but_the_operands_move() {
    let mut a = Asm::default();
    a.ins(
        MACM,
        &[(b'm', dual_indirect(2, 1)), (b'n', dual_indirect(1, 1)), (b'd', 1)],
        None,
        &[Qual::Copr],
    );
    let (mut c, mut bus) = machine(&a.bytes);
    bus.mute = true;
    let before = c.regs().ac;
    step(&mut c, &mut bus);
    assert_eq!(bus.ops.len(), 1);
    assert_eq!(c.regs().ac, before);
    assert_eq!((c.regs().ar[2], c.regs().ar[1]), (X as u16 + 1, Y as u16 + 1));
}

#[test]
fn an_arrangement_outside_the_data_flows_is_a_no_operation() {
    // copr() on a long load, the store alone, copr(k6) after a MAC: no address, no access, no write
    let mut a = Asm::default();
    a.ins(
        "11101101 MMMMMMMM xxdd100g",
        &[(b'M', ar_indirect(2, 1)), (b'd', 2)],
        None,
        &[Qual::Copr],
    )
    .ins(STORE, &[(b'M', ar_indirect(3, 1)), (b's', 1)], None, &[])
    .ins("0101011E ddsstt0r", &[(b'd', 3)], None, &[])
    .par(K6, &[(b'k', 0x11)]);
    let (mut c, mut bus) = machine(&a.bytes);
    let regs = *c.regs();
    for _ in 0..3 {
        step(&mut c, &mut bus);
    }
    assert_eq!(bus.ops.len(), 3);
    assert!(bus.ops.iter().all(|op| op.shape.is_none()));
    let r = c.regs();
    assert_eq!((r.ac, r.ar, r.st), (regs.ac, regs.ar, regs.st));
    assert_eq!((bus.inner.word(S), r.pc), (Some(0), CODE + a.bytes.len() as u32));
}

#[test]
fn without_a_coprocessor_the_core_stops_at_each_form() {
    let mut forms: Vec<Vec<u8>> = Vec::new();
    let mut a = Asm::default();
    a.ins(MACM, &[], None, &[Qual::Copr]);
    forms.push(a.bytes);
    let mut a = Asm::default();
    a.ins(STORE, &[(b'M', ar_indirect(3, 1))], None, &[]).par(SQA, &[]);
    forms.push(a.bytes);
    let mut a = Asm::default();
    a.ins(SQS, &[], None, &[]).par(K6, &[(b'k', 0x11)]);
    forms.push(a.bytes);
    let mut a = Asm::default();
    a.ins(STORE, &[(b'M', ar_indirect(3, 1))], None, &[]);
    forms.push(a.bytes);
    for (code, cfg) in forms.iter().flat_map(|f| [(f, Config::lead3()), (f, Config::rev2())]) {
        let (mut c, mut bus) = core_with(cfg, code);
        c.regs_mut().ar = [X as u16; 8];
        assert_eq!(c.step(&mut bus), Step::Stopped);
        let r = c.take_stop().unwrap();
        assert_eq!((r.pc, matches!(r.stop, Stop::Copr(_))), (CODE, true), "{r}");
        assert!(r.to_string().contains("copr()"), "{r}");
    }
}

/// Revision 2 runs the extensions as the Lead3 does (the delta register's `R2-COPR`): the same operations handed over,
/// the same registers and stores left, over every data flow and an arrangement outside them.
#[test]
fn revision_2_runs_them_as_the_lead3_does() {
    let mut a = Asm::default();
    let (x, y) = ((b'm', dual_indirect(2, 1)), (b'n', dual_indirect(1, 1)));
    let store = [(b'M', ar_indirect(3, 1)), (b'k', 0xF), (b's', 1)];
    a.ins(MACM, &[x, y, (b's', 0), (b'd', 1), (b'w', 1)], None, &[Qual::Copr])
        .ins(DUAL_85, &[x, y, (b'c', 1), (b'b', 1)], None, &[Qual::Copr])
        .ins(STORE, &store, None, &[])
        .par(SQA, &[(b'd', 1), (b's', 0)])
        .ins(ADD_DBL, &[(b'M', ar_indirect(2, 1)), (b'd', 1)], None, &[])
        .par(K6, &[(b'k', 0x13)])
        .ins(SQS, &[(b'd', 2), (b's', 1)], None, &[])
        .par(K6, &[(b'k', 0x2B)])
        .ins(STORE, &store, None, &[]);
    let add = encode_bits(ADD_DBL, &[(b'd', 3), (b'x', 1)], false, None, &[]).unwrap();
    let kept = encode_bits(STORE, &[(b'k', 3), (b's', 2)], false, None, &[]).unwrap();
    let packet = soft_dual::encode_memory(&add, &kept, dual_indirect(2, 1) as u8, dual_indirect(3, 1) as u8).unwrap();
    a.bytes.extend_from_slice(packet.bytes());
    let [lead3, rev2] = [Config::lead3(), Config::rev2()].map(|cfg| {
        let (mut c, mut bus) = machine_of(cfg, &a.bytes);
        for _ in 0..7 {
            step(&mut c, &mut bus);
        }
        let r = *c.regs();
        let stored: Vec<_> = (S..S + 6).map(|w| bus.inner.word(w)).collect();
        (bus.ops, stored, r.ac, r.ar, r.cdp, r.pc)
    });
    assert_eq!(lead3.0.len(), 7);
    assert_eq!(lead3.0.iter().filter(|op| op.shape.is_none()).count(), 1);
    assert_eq!(rev2, lead3);
}
