// SPDX-License-Identifier: MPL-2.0

//! **MMRs through a pointer in soft-dual packets**: programs whose packets' first member reads a memory-mapped
//! register through an AR that does not move (an accumulator's or a T register's word, `L3-SD-XMEM-MMR`), in straight
//! runs and local block repeats, run in lockstep against the interpreter. A block that holds such a packet takes the
//! pointer at its entry value (checked there) and maps the read to its register, so the packets run in the blocks; on
//! the old guarded path every one of them left its block. A word read through the second member's `Ymem` is a bus error
//! the packet goes on from (`L3-SD-YMEM-MMR`): such a packet leaves its block, and both sides raise it alike, its
//! interrupt taken or masked. The accesses the interpreter stops at (a write through either operand) stop alike.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::soft_dual;

/// `MOV [rnd(]Smem << Tx[)], ACx`: a packet's load.
const LOAD: &str = "11011101 MMMMMMMM xrddtt11";
/// `MOV src, Smem`: a packet's store.
const STORE: &str = "1100SSSS MMMMMMMM";
/// `MOV K16, dst` (an AR's code 8 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `ADD #k4, dst`, a plain instruction between the packets.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `BRC0 = #k12`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
/// `RPTBLOCAL pmad` (the offset of the body's last bundle from its start).
const RPTBLOCAL: &str = "0100101E 1lllllll";
/// `RETI`.
const RETI: &str = "0100100E xxxxx101";
/// The bus error's vector and its bit in IER1 and IFR1.
const BERR: (u32, u16) = (24, 1 << 8);

/// The MMRs read through AR0: T0-T3, AC2's and AC3's low and high words.
const READ: [u32; 8] = [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x28, 0x29];
/// Those AR1 points at, for the bus errors and the accesses the interpreter stops at: T2, T3, AC3's low and high words,
/// AR5.
const OTHER: [u32; 5] = [0x22, 0x23, 0x28, 0x29, 0x15];
/// The RAM the other members move through (AR2, AR3), past the program and its stack.
const DATA: [u32; 2] = [0x9000, 0xA400];

/// A packet's access to an MMR.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The first member's `Xmem` read: the block's.
    XmemRead,
    /// The second member's `Ymem` read: a bus error.
    YmemRead,
    /// The second member's `Ymem` write: the interpreter stops.
    YmemWrite,
    /// The first member's `Xmem` write: the interpreter stops.
    XmemWrite,
}

/// A program under construction.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    /// The packets that reach an MMR.
    mmr: u32,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)]) {
        let enc = encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        self.bytes.extend_from_slice(enc.bytes());
    }

    /// A soft-dual packet of `kind`: a load and a store, the one reaching an MMR through AR0 (a read) or AR1, the
    /// other through AR2 or AR3 moving in the RAM.
    fn packet(&mut self, rng: &mut Rng, kind: Kind) {
        let ram = dual_indirect(2 + rng.below(2) as u32, 1) as u8;
        let fields = [(b'r', bit(rng)), (b'd', bit(rng)), (b't', bit(rng))];
        let load = encode_bits(LOAD, &fields, false, None, &[]).unwrap();
        // a source register the other member does not write: T2, T3 or AR4-AR7
        let src = [6, 7, 12, 13, 14, 15][rng.below(6) as usize];
        let store = encode_bits(STORE, &[(b'S', src)], false, None, &[]).unwrap();
        let (x0, x1) = (dual_indirect(0, 0) as u8, dual_indirect(1, 0) as u8);
        let p = match kind {
            Kind::XmemRead => soft_dual::encode_memory(&load, &store, x0, ram),
            Kind::YmemRead => soft_dual::encode_memory(&store, &load, ram, x1),
            Kind::YmemWrite => soft_dual::encode_memory(&load, &store, ram, x1),
            Kind::XmemWrite => soft_dual::encode_memory(&store, &load, x1, ram),
        };
        self.bytes.extend_from_slice(p.unwrap().bytes());
        self.mmr += 1;
    }
}

fn bit(rng: &mut Rng) -> u32 {
    rng.below(2) as u32
}

/// A main program: AR0 at an MMR to read, AR1 at another, AR2 and AR3 in the RAM; then straight runs of packets that
/// read through AR0 and local block repeats over one to three of them, among plain instructions, and with `last` one
/// packet of that kind (a bus error's in one of four of the others' places too); then a branch back to the start.
fn mmr_main(rng: &mut Rng, last: Option<Kind>) -> (Vec<u8>, u32) {
    let kind = |rng: &mut Rng| match last {
        Some(Kind::YmemRead) if rng.chance(1, 4) => Kind::YmemRead,
        _ => Kind::XmemRead,
    };
    let mut p = Prog::default();
    p.ins(
        MOV_K16,
        &[(b'K', READ[rng.below(READ.len() as u64) as usize]), (b'D', 8)],
    );
    p.ins(
        MOV_K16,
        &[(b'K', OTHER[rng.below(OTHER.len() as u64) as usize]), (b'D', 9)],
    );
    for (i, d) in DATA.iter().enumerate() {
        p.ins(MOV_K16, &[(b'K', d + rng.below(0x100) as u32), (b'D', 10 + i as u32)]);
    }
    for _ in 0..5 {
        match rng.below(4) {
            0 => {
                for _ in 0..1 + rng.below(3) {
                    let k = kind(rng);
                    p.packet(rng, k);
                }
            }
            1 | 2 => {
                let mut body = Prog::default();
                for _ in 0..rng.below(3) {
                    let k = kind(rng);
                    body.packet(rng, k);
                }
                let l = body.bytes.len() as u32;
                let k = kind(rng);
                body.packet(rng, k);
                p.ins(BRC0_K12, &[(b'k', 4 + rng.below(28) as u32)]);
                p.ins(RPTBLOCAL, &[(b'l', l)]);
                p.bytes.extend_from_slice(&body.bytes);
                p.mmr += body.mmr;
            }
            _ => p.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', bit(rng))]),
        }
    }
    if let Some(k) = last {
        p.packet(rng, k);
    }
    // back to the start, then NOPs so that the memory's random bytes after it are never read as its parallel second
    let back = -(p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)]);
    p.bytes.extend_from_slice(&[0x20, 0x20]);
    (p.bytes, p.mmr)
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct MmrTally {
    cases: u64,
    steps: u64,
    translated: u64,
    stopped: u64,
    packets: u64,
    /// The bus errors raised, and their interrupts taken.
    bus_errors: u64,
    taken: u64,
    stops: std::collections::BTreeMap<String, u64>,
    mismatches: Vec<String>,
}

/// The dispatcher of case `k` over `exec`, its options varied by case as the other suites vary them.
fn mmr_translator<E: Executor<C55x>>(k: u32, exec: E) -> Dispatcher<E> {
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

/// Case `k` of `seed` over `exec`, `steps` bundles in lockstep; `last` a packet whose access is a bus error, its
/// interrupt let through in one case of two, or one the interpreter stops at.
fn mmr_case<E: Executor<C55x>>(seed: u64, k: u32, steps: u32, last: Option<Kind>, exec: E, t: &mut MmrTally) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let cs = case_seed(seed, &[0x3A3B, u64::from(k)]);
    let mut rng = Rng::new(cs);
    let (main, packets) = mmr_main(&mut rng, last);
    t.packets += u64::from(packets);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    st.mdp05 = 0;
    st.mdp67 = 0;
    st.dph = 0;
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(synth::CODE, &main);
    if last == Some(Kind::YmemRead) {
        let [_, a, b, c] = synth::ISR.to_be_bytes();
        let at = (u32::from(synth::VEC_PTR) << 8) + BERR.0 * 8;
        mem.put_prog(at, &[0x00, a, b, c, synth::NOP, synth::NOP, synth::NOP, synth::NOP]);
        let reti = encode_bits(RETI, &[], false, None, &[]).unwrap();
        mem.put_prog(synth::ISR, &[reti.bytes(), &[synth::NOP; 8]].concat());
    }
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let mut regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    regs.mdp05 = 0;
    regs.mdp67 = 0;
    regs.dph = 0;
    // every pointer linear
    regs.st[2] &= !0x1FF;
    if last == Some(Kind::YmemRead) {
        // the interrupt let through, or masked by INTM or by IER1
        let lead3 = ngfxe_cpu_c55x::StatusLayout::Lead3;
        ngfxe_cpu_c55x::status::set(lead3, &mut regs, ngfxe_cpu_c55x::Mode::Intm, k % 4 == 1);
        regs.ier = [0, if k % 4 == 3 { 0 } else { BERR.1 }];
    }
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
    let mut xl = mmr_translator(k, exec);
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
            t.taken += u64::from(b.last().entry.is_some_and(|e| u32::from(e.0) == BERR.0));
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
        let [ea, eb] = [&mut ba, &mut bb].map(|x| core::mem::take(&mut x.bus_errors));
        t.bus_errors += eb.len() as u64;
        if ea != eb
            || a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || ba.ram != bb.ram
            || (ba.reads, ba.writes) != (bb.reads, bb.writes)
        {
            t.mismatches.push(format!(
                "case {k} seed {cs:#x} step {i} ({}): {:?}; bus errors {eb:?}/{ea:?}; instret {}/{} cycles {}/{}; \
                 memory the same {}; data reads {}/{} writes {}/{}",
                if ran > 0 { "after a block" } else { "after a step" },
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                ba.ram == bb.ram,
                bb.reads,
                ba.reads,
                bb.writes,
                ba.writes,
            ));
            return;
        }
        i += n;
    }
    t.steps += u64::from(steps);
}

/// What a run did, as a line.
fn said(what: &str, t: &MmrTally) -> String {
    format!(
        "xlat_synth mmr {what}: {} cases ({} stopped), {} packets reaching an MMR, {} bus errors ({} interrupts), {} \
         steps, {} run translated; stops {:?}; {} mismatches",
        t.cases,
        t.stopped,
        t.packets,
        t.bus_errors,
        t.taken,
        t.steps,
        t.translated,
        t.stops,
        t.mismatches.len()
    )
}

/// Fails with the first mismatches, if any.
fn exact(t: &MmrTally) {
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// The cases' checks: exact; none stopped; nearly every bundle in blocks (a packet that left its block each time it
/// read its MMR would leave a fifth or more to the interpreter).
fn held(what: &str, t: &MmrTally) {
    let said = said(what, t);
    println!("{said}");
    exact(t);
    assert_eq!(t.stopped, 0, "a case stopped: {said}");
    assert!(t.translated * 100 >= t.steps * 95, "too few bundles in blocks: {said}");
}

/// Over the safe executor.
#[test]
fn mmr_pointers_in_soft_dual_packets_run_in_blocks_exactly() {
    let mut t = MmrTally::default();
    for k in 0..120 {
        mmr_case(0x3A3B_0001, k, 1_200, None, Safe::new(), &mut t);
    }
    held("the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn mmr_pointers_in_soft_dual_packets_run_in_blocks_on_the_desktop_executor() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let mut t = MmrTally::default();
    for k in 0..80 {
        let exec = Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap();
        mmr_case(0x3A3B_0002, k, 1_200, None, exec, &mut t);
    }
    held("the desktop executor", &t);
}

/// A packet whose second member reads an MMR through its `Ymem` raises the bus error where the interpreter does on its
/// own, the same flag and the same word, its interrupt taken at the same boundary or masked, over both executors.
#[test]
fn bus_errors_of_soft_dual_packets_are_raised_alike() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let (mut safe, mut native) = (MmrTally::default(), MmrTally::default());
    for k in 0..80 {
        mmr_case(0x3A3B_0004, k, 1_200, Some(Kind::YmemRead), Safe::new(), &mut safe);
        let exec = Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap();
        mmr_case(0x3A3B_0004, k, 1_200, Some(Kind::YmemRead), exec, &mut native);
    }
    for (what, t) in [
        ("the safe executor's bus errors", &safe),
        ("the desktop executor's", &native),
    ] {
        let said = said(what, t);
        println!("{said}");
        exact(t);
        assert_eq!(t.stopped, 0, "a case stopped: {said}");
        assert!(
            t.bus_errors > 1_000 && t.taken > 500 && t.bus_errors > t.taken,
            "{said}"
        );
        assert!(t.translated > t.steps / 4, "too few bundles in blocks: {said}");
    }
    assert_eq!((safe.bus_errors, safe.taken), (native.bus_errors, native.taken));
}

/// A packet that writes an MMR through its second member's `Ymem` or its first member's `Xmem` stops the core where the
/// interpreter stops on its own, with the same stop.
#[test]
fn mmr_accesses_the_interpreter_stops_at_stop_alike() {
    let mut t = MmrTally::default();
    for k in 0..60 {
        let last = if k % 2 == 0 { Kind::YmemWrite } else { Kind::XmemWrite };
        mmr_case(0x3A3B_0003, k, 1_200, Some(last), Safe::new(), &mut t);
    }
    println!("{}", said("the accesses the interpreter stops at", &t));
    exact(&t);
    assert_eq!(t.stopped, t.cases, "every case stops: {}", said("stops", &t));
}
