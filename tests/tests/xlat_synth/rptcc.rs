// SPDX-License-Identifier: MPL-2.0

//! **Conditional single repeats** (`RPTCC k8, cond`): programs that repeat a bundle while a condition holds, the
//! condition one the bundle moves (an AR or a T register counted down, an accumulator stepped) or one it leaves alone
//! (TC1, CARRY), the count running out first in some and the condition failing first, at any iteration, the first
//! among them, in others; over plain rows, a soft-dual packet that reads an MMR through a pointer and a parallel pair;
//! in straight runs and local block repeats, in lockstep against the interpreter. A block takes `RPTCC` and runs the
//! iterations while the condition holds, leaving where it fails, so most bundles run in blocks; before, every
//! iteration was the interpreter's.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::soft_dual;

/// `RPTCC k8, cond`.
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
/// `SUB #k4, dst`.
const SUB_K4: &str = "0100001E kkkkDDDD";
/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `MOV [rnd(]Smem << Tx[)], ACx`, a packet's load.
const LOAD: &str = "11011101 MMMMMMMM xrddtt11";
/// `MOV src, Smem`, a packet's store.
const STORE: &str = "1100SSSS MMMMMMMM";
/// `MOV K16, dst` (an AR's code 8 + n, a T register's 4 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `BRC0 = #k12`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
/// `RPTBLOCAL pmad` (the offset of the body's last bundle from its start).
const RPTBLOCAL: &str = "0100101E 1lllllll";
/// The RAM the pointers move through (AR2, AR3).
const DATA: [u32; 2] = [0x9000, 0xA400];

/// A condition's code (`unit::cond`): `src RELOP #0` (group 0-5, the register's code), or one of TC1, CARRY (group 6,
/// low 4 and 6) and their negations (group 7).
fn relop(group: u32, reg: u32) -> u32 {
    group << 4 | reg
}

/// A program under construction.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    repeats: u32,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)], e: bool) {
        let enc = encode_bits(bits, fields, e, None, &[]).unwrap_or_else(|err| panic!("{bits}: {err:?}"));
        self.bytes.extend_from_slice(enc.bytes());
    }

    /// `RPTCC` over one bundle, its condition and the bundle drawn together: a register counted down while it is not
    /// 0 (or above 0), an accumulator stepped while it is below a bound, a packet reading an MMR while TC1 holds, a
    /// pair while CARRY does not.
    fn repeat(&mut self, rng: &mut Rng) {
        let k = rng.below(40) as u32;
        match rng.below(5) {
            0 => {
                // AR4 or T2 counted down: the condition fails when it reaches 0, unless the count runs out first
                let (reg, code) = if rng.chance(1, 2) { (12, 12) } else { (6, 6) };
                let group = if rng.chance(1, 2) { 1 } else { 4 };
                self.ins(RPTCC, &[(b'k', k), (b'C', relop(group, code))], false);
                self.ins(SUB_K4, &[(b'k', 1 + rng.below(3) as u32), (b'D', reg)], false);
            }
            1 => {
                // AC0 stepped up from below 0: fails at or past 0 (AC0 < 0)
                self.ins(RPTCC, &[(b'k', k), (b'C', relop(2, 0))], false);
                self.ins(ADD_K4, &[(b'k', 1 + rng.below(8) as u32), (b'D', 0)], false);
            }
            2 => {
                // a soft-dual packet reading an MMR through AR0 while TC1 (or its negation) holds: the bundle leaves
                // the condition alone, so the count ends the repeat, or the first test fails
                let neg = rng.chance(1, 2);
                self.ins(RPTCC, &[(b'k', k), (b'C', if neg { 0x74 } else { 0x64 })], false);
                let fields = [(b'r', bit(rng)), (b'd', bit(rng)), (b't', bit(rng))];
                let load = encode_bits(LOAD, &fields, false, None, &[]).unwrap();
                let src = [6, 7, 13, 14, 15][rng.below(5) as usize];
                let store = encode_bits(STORE, &[(b'S', src)], false, None, &[]).unwrap();
                let y = dual_indirect(2 + rng.below(2) as u32, 1) as u8;
                let p = soft_dual::encode_memory(&load, &store, dual_indirect(0, 0) as u8, y).unwrap();
                self.bytes.extend_from_slice(p.bytes());
            }
            3 => {
                // a parallel pair: AR4 counted down beside AC1 stepped, while AR4 is not 0
                self.ins(RPTCC, &[(b'k', k), (b'C', relop(1, 12))], false);
                self.ins(SUB_K4, &[(b'k', 1), (b'D', 12)], false);
                self.ins(ADD_K4, &[(b'k', 1 + rng.below(4) as u32), (b'D', 1)], true);
            }
            _ => {
                // CARRY (or not): left alone by the bundle
                let neg = rng.chance(1, 2);
                self.ins(RPTCC, &[(b'k', k), (b'C', if neg { 0x76 } else { 0x66 })], false);
                self.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', 7)], false);
            }
        }
        self.repeats += 1;
    }
}

fn bit(rng: &mut Rng) -> u32 {
    rng.below(2) as u32
}

/// A main program: the counted registers and pointers set (AR0 at an MMR, AR2, AR3 in the RAM, AR4 and T2 small, AC0
/// below 0 through T-register arithmetic left to the state), then conditional repeats straight and inside local block
/// repeats, among plain instructions; then a branch back to the start.
fn rptcc_main(rng: &mut Rng) -> (Vec<u8>, u32) {
    let mut p = Prog::default();
    p.ins(
        MOV_K16,
        &[(b'K', [0x22, 0x23, 0x24, 0x25][rng.below(4) as usize]), (b'D', 8)],
        false,
    );
    for (i, d) in DATA.iter().enumerate() {
        p.ins(
            MOV_K16,
            &[(b'K', d + rng.below(0x100) as u32), (b'D', 10 + i as u32)],
            false,
        );
    }
    p.ins(MOV_K16, &[(b'K', rng.below(30) as u32), (b'D', 12)], false);
    p.ins(MOV_K16, &[(b'K', rng.below(30) as u32), (b'D', 6)], false);
    for _ in 0..5 {
        match rng.below(4) {
            0 | 1 => p.repeat(rng),
            2 => {
                let mut body = Prog::default();
                body.ins(MOV_K16, &[(b'K', rng.below(12) as u32), (b'D', 12)], false);
                body.repeat(rng);
                // the body's last bundle a plain one (a repeat set up there stops the core: `rpt`)
                let l = body.bytes.len() as u32;
                body.ins(ADD_K4, &[(b'k', 1), (b'D', 13)], false);
                p.ins(BRC0_K12, &[(b'k', 2 + rng.below(10) as u32)], false);
                p.ins(RPTBLOCAL, &[(b'l', l)], false);
                p.bytes.extend_from_slice(&body.bytes);
                p.repeats += body.repeats;
            }
            _ => p.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', bit(rng))], false),
        }
    }
    let back = -(p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)], false);
    p.bytes.extend_from_slice(&[0x20, 0x20]);
    (p.bytes, p.repeats)
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct Tally {
    cases: u64,
    steps: u64,
    translated: u64,
    stopped: u64,
    repeats: u64,
    stops: std::collections::BTreeMap<String, u64>,
    mismatches: Vec<String>,
}

/// The dispatcher of case `k` over `exec`.
fn translator<E: Executor<C55x>>(k: u32, exec: E) -> Dispatcher<E> {
    let o = DispatchOptions {
        hot: 1,
        chain: k.is_multiple_of(2),
        front: FrontOptions {
            segment: [8, 2, 1, 0][(k / 4 % 4) as usize],
            unit: if k % 3 == 2 { Unit::Cycles } else { Unit::Bundles },
            resumes: !k.is_multiple_of(5),
            link_rechecks: k / 3 % 2 == 1,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    Dispatcher::of(exec, o)
}

/// Case `k` of `seed` over `exec`, `steps` bundles in lockstep.
fn rptcc_case<E: Executor<C55x>>(seed: u64, k: u32, steps: u32, exec: E, t: &mut Tally) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let cs = case_seed(seed, &[0x2C2C, u64::from(k)]);
    let mut rng = Rng::new(cs);
    let (main, repeats) = rptcc_main(&mut rng);
    t.repeats += u64::from(repeats);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    st.mdp05 = 0;
    st.mdp67 = 0;
    st.dph = 0;
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(synth::CODE, &main);
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let mut regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    regs.mdp05 = 0;
    regs.mdp67 = 0;
    regs.dph = 0;
    regs.st[2] &= !0x1FF;
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for core in [&mut a, &mut b] {
        core.force_pc(synth::CODE);
        *core.regs_mut() = regs;
        core.regs_mut().pc = synth::CODE;
        core.set_irq_inputs(IrqInputs(0));
    }
    let mut ba = SynthBus::new(&mem);
    let mut bb = ba.clone();
    let mut xl = translator(k, exec);
    t.cases += 1;
    let mut i = 0u32;
    while i < steps {
        let ran = xl.try_run(&mut b, &mut bb, u64::from(steps - i), None).unwrap_or(0);
        let n = if ran > 0 {
            t.translated += ran;
            for _ in 0..ran {
                let _ = a.step(&mut ba);
            }
            ran as u32
        } else {
            let (sa, sb) = (a.step(&mut ba), b.step(&mut bb));
            if sa != sb {
                t.mismatches
                    .push(format!("case {k} seed {cs:#x} step {i}: outcomes {sa:?} / {sb:?}"));
                return;
            }
            if sa == Step::Stopped {
                if a.stopped() != b.stopped() {
                    t.mismatches.push(format!(
                        "case {k} seed {cs:#x} step {i}: stops {:?} / {:?}",
                        a.stopped(),
                        b.stopped()
                    ));
                }
                t.stopped += 1;
                let why = a
                    .stopped()
                    .map_or_else(String::new, |r| r.stop.to_string().chars().take(90).collect());
                *t.stops.entry(why).or_default() += 1;
                t.steps += u64::from(i) + 1;
                return;
            }
            1
        };
        if a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || ba.ram != bb.ram
            || (ba.reads, ba.writes) != (bb.reads, bb.writes)
        {
            t.mismatches.push(format!(
                "case {k} seed {cs:#x} step {i} ({}): {:?}; instret {}/{} cycles {}/{}; memory the same {}",
                if ran > 0 { "after a block" } else { "after a step" },
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                ba.ram == bb.ram,
            ));
            return;
        }
        i += n;
    }
    t.steps += u64::from(steps);
}

fn said(what: &str, t: &Tally) -> String {
    format!(
        "xlat_synth rptcc {what}: {} cases ({} stopped), {} conditional repeats, {} steps, {} run translated; stops \
         {:?}; {} mismatches",
        t.cases,
        t.stopped,
        t.repeats,
        t.steps,
        t.translated,
        t.stops,
        t.mismatches.len()
    )
}

/// Exact; few stopped; most bundles in blocks (every iteration the interpreter's would leave half or more to it).
fn held(what: &str, t: &Tally) {
    let said = said(what, t);
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(t.stopped * 10 <= t.cases, "too many cases stopped: {said}");
    assert!(t.translated * 100 >= t.steps * 80, "too few bundles in blocks: {said}");
}

/// Over the safe executor.
#[test]
fn conditional_repeats_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        rptcc_case(0x2C2C_0001, k, 1_500, Safe::new(), &mut t);
    }
    held("the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn conditional_repeats_run_in_blocks_on_the_desktop_executor() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let mut t = Tally::default();
    for k in 0..100 {
        let exec = Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap();
        rptcc_case(0x2C2C_0002, k, 1_500, exec, &mut t);
    }
    held("the desktop executor", &t);
}
