// SPDX-License-Identifier: MPL-2.0

//! **Soft-dual packets whose first member is an address-phase row**: `AMAR Xmem` paired with a load or a store through
//! `Ymem` (`run_pair`'s address-phase first: the first modifies its pointer on the registers before the packet; the
//! second forms its address from them too, and its execute phase reads what the first left), in straight runs and in
//! block repeats among plain instructions, in lockstep against the interpreter, with steps the interpreter alone makes
//! at random so blocks also start at a packet. Among them stores first whose source is the pointer the second moves
//! (their execute phase reads the second's update, computed ahead), and `AMAR Xmem || AMAR Ymem`. Both members on one
//! AR: one write where the two updates leave one value (`L3-DUAL-ONE-MOD`), the interpreter's stop where they do not
//! (the one-write rule), and alike in blocks.
//!
//! Then `AMAR Smem` with a MAR second (`AMOV #k, T0`, `AMOV #k, T1`, `AADD`/`ASUB #k, ARy`, `AMOV ARx, ARy`): the
//! second runs first, and the first's update is formed from the registers before the packet (the `T0` or `T1` it
//! reads, the pointer the second copies). The packets run in blocks.

use super::*;

use ngfxe_isa_c55x::encode::{Encoded, encode_bits};
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_isa_c55x::soft_dual;

/// `AMAR Smem`: a packet's first.
const AMAR: &str = "10110100 MMMMMMMM";
/// `MOV src, Smem` and `MOV Smem, dst`.
const STORE: &str = "1100SSSS MMMMMMMM";
const LOAD: &str = "1010DDDD MMMMMMMM";
/// `AMOV #k8, TAx`, `AADD #k8, TAx`, `ASUB #k8, TAx`, `AMOV TAx, TAy`: a MAR second.
const AMOV_K8: &str = "0001010E PPPPPPPP DDDD0101";
const AADD_K8: &str = "0001010E PPPPPPPP DDDD0100";
const ASUB_K8: &str = "0001010E PPPPPPPP DDDD0110";
const AMOV_TA: &str = "0001010E SSSSxxxx DDDD0001";
/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `MOV K16, dst` (an AR's code 8 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `BRC0 = #k12`; `RPTB pmad` (the offset of the body's last bundle from its start); `B L16`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const RPTB: &str = "0000111E llllllll llllllll";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// The RAM the pointers move through (AR2 to AR5).
const DATA: [u32; 4] = [0x9000, 0x9800, 0xA000, 0xA800];
/// A load's destination: an accumulator, or T0's neighbours (T2, T3), which no pointer moves by.
const LOADED: [u32; 6] = [0, 1, 2, 3, 6, 7];
/// An `AMAR Smem`'s AR modifier codes with no extension word (Table 6-2: not `0110`, `0111`, nor `1000`).
const CODES: [u32; 13] = [0, 1, 2, 3, 4, 5, 9, 10, 11, 12, 13, 14, 15];

/// The packets a program holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum World {
    /// `AMAR Xmem` with a memory second; stores first whose source the second moves; `AMAR Xmem || AMAR Ymem`.
    Memory,
    /// `AMAR Smem` with a MAR second.
    Mar,
}

fn enc(bits: &str, fields: &[(u8, u32)]) -> Encoded {
    encode_bits(bits, fields, false, None, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"))
}

/// A program under construction: its bytes and the packets' addresses.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    marked: Vec<u32>,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)]) {
        self.bytes.extend_from_slice(enc(bits, fields).bytes());
    }

    /// A packet, marked; each pointer one of AR2-AR5. [`World::Memory`]: the pointers moving in the RAM by a modifier
    /// that keeps them there (none, +, -, +T0 with T0 small); mostly `AMAR Xmem` with a store or a load through `Ymem`,
    /// often both on one AR (mostly by one modifier), the store's source now and then the AR the first moves; else a
    /// store first whose source is the AR a load second moves, or two AMARs (now and then on one AR).
    /// [`World::Mar`]: `AMAR Smem` by any modifier with no extension word (or on CDP) with a MAR second on another
    /// register (T0, T1, an AR, one copied from the first's).
    fn packet(&mut self, rng: &mut Rng, world: World) {
        // the same four codes in a dual operand's MMM and a single operand's Table 6-2 field: none, +, -, +T0
        let mmm = |rng: &mut Rng| rng.below(4) as u32;
        let xa = 2 + rng.below(4) as u32;
        let other = |rng: &mut Rng| 2 + (xa - 2 + 1 + rng.below(3) as u32) % 4;
        let p = match world {
            World::Mar => {
                let m = if rng.chance(1, 8) {
                    // *CDP, *CDP+, *CDP-
                    ar_indirect(3 + rng.below(3) as u32, 8)
                } else {
                    ar_indirect(xa, rng.pick(&CODES))
                };
                let first = enc(AMAR, &[(b'M', m)]);
                let k = rng.below(4) as u32;
                let mar = match rng.below(5) {
                    // T0 and T1, which an AMAR by them reads as they were before the packet
                    0 => enc(AMOV_K8, &[(b'P', k), (b'D', 4)]),
                    1 => enc(AMOV_K8, &[(b'P', k), (b'D', 5)]),
                    2 => enc(AADD_K8, &[(b'P', k), (b'D', 8 + other(rng))]),
                    3 => enc(ASUB_K8, &[(b'P', k), (b'D', 8 + other(rng))]),
                    // the first's pointer as it was before the packet
                    _ => enc(AMOV_TA, &[(b'S', 8 + xa), (b'D', 8 + other(rng))]),
                };
                soft_dual::encode_mar(&first, &mar).unwrap()
            }
            World::Memory if rng.chance(1, 8) => {
                // two AMARs, now and then on one AR (one write at one value)
                let ya = if rng.chance(1, 8) { xa } else { other(rng) };
                let xm = mmm(rng);
                let ym = if ya == xa && rng.chance(7, 8) { xm } else { mmm(rng) };
                let (x, y) = (dual_indirect(xa, xm), dual_indirect(ya, ym));
                soft_dual::encode_memory(&enc(AMAR, &[]), &enc(AMAR, &[]), x as u8, y as u8).unwrap()
            }
            World::Memory if rng.chance(2, 7) => {
                // the second moves its pointer (+, -, +T0), which the store first reads
                let ya = other(rng);
                let (x, y) = (dual_indirect(xa, mmm(rng)), dual_indirect(ya, 1 + rng.below(3) as u32));
                let first = enc(STORE, &[(b'S', 8 + ya)]);
                let second = enc(LOAD, &[(b'D', rng.pick(&LOADED))]);
                soft_dual::encode_memory(&first, &second, x as u8, y as u8).unwrap()
            }
            World::Memory => {
                let (xm, mut ym) = (mmm(rng), mmm(rng));
                let ya = if rng.chance(1, 4) {
                    // one AR: mostly one update (one write), now and then two (the interpreter stops)
                    if rng.chance(15, 16) {
                        ym = xm;
                    }
                    xa
                } else {
                    other(rng)
                };
                let (x, y) = (dual_indirect(xa, xm), dual_indirect(ya, ym));
                let second = if rng.chance(1, 2) {
                    // a source the packet does not write, or the AR the first moves (read as the first left it)
                    let src = if rng.chance(1, 3) {
                        8 + xa
                    } else {
                        rng.pick(&[0, 1, 6, 7])
                    };
                    enc(STORE, &[(b'S', src)])
                } else {
                    enc(LOAD, &[(b'D', rng.pick(&LOADED))])
                };
                soft_dual::encode_memory(&enc(AMAR, &[]), &second, x as u8, y as u8).unwrap()
            }
        };
        self.marked.push(self.bytes.len() as u32);
        self.bytes.extend_from_slice(p.bytes());
    }

    fn plain(&mut self, rng: &mut Rng) {
        self.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)]);
    }
}

/// A main program of `world`'s packets: AR2-AR5 in the RAM, T0 and T1 small; straight runs of packets and block repeats
/// over one to three bundles ending at a packet, among plain instructions; then a branch back to the start.
fn softad_main(world: World, rng: &mut Rng) -> (Vec<u8>, Vec<u32>) {
    let mut p = Prog::default();
    for (i, d) in DATA.iter().enumerate() {
        p.ins(MOV_K16, &[(b'K', d + rng.below(0x200) as u32), (b'D', 10 + i as u32)]);
    }
    p.ins(MOV_K16, &[(b'K', rng.below(4) as u32), (b'D', 4)]);
    p.ins(MOV_K16, &[(b'K', rng.below(4) as u32), (b'D', 5)]);
    for _ in 0..5 {
        match rng.below(3) {
            0 => {
                for _ in 0..1 + rng.below(3) {
                    p.packet(rng, world);
                }
            }
            1 => {
                let mut body = Prog::default();
                for _ in 0..rng.below(3) {
                    if rng.chance(1, 2) {
                        body.packet(rng, world);
                    } else {
                        body.plain(rng);
                    }
                }
                let l = body.bytes.len() as u32;
                body.packet(rng, world);
                p.ins(BRC0_K12, &[(b'k', 2 + rng.below(20) as u32)]);
                p.ins(RPTB, &[(b'l', l)]);
                let at = p.bytes.len() as u32;
                p.marked.extend(body.marked.iter().map(|m| m + at));
                p.bytes.extend_from_slice(&body.bytes);
            }
            _ => p.plain(rng),
        }
    }
    let back = -(p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)]);
    p.bytes.extend_from_slice(&[0x20, 0x20]);
    let marked = p.marked.iter().map(|m| synth::CODE + m).collect();
    (p.bytes, marked)
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct Tally {
    cases: u64,
    steps: u64,
    translated: u64,
    /// Steps both cores interpreted at random.
    forced: u64,
    stopped: u64,
    /// The packets' runs (but the random steps'), and those the interpreter made.
    marked: u64,
    marked_interp: u64,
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

/// The desktop executor.
fn native() -> impl Executor<C55x> {
    use ngfxe_xlat_native::{Native, NativeOptions};
    Native::new(NativeOptions {
        log_writes: true,
        ..NativeOptions::default()
    })
    .unwrap()
}

/// Case `k` of `world` and `seed` over `exec`, `steps` bundles in lockstep.
fn softad_case<E: Executor<C55x>>(world: World, seed: u64, k: u32, steps: u32, exec: E, t: &mut Tally) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let cs = case_seed(seed, &[0x50FA, u64::from(k)]);
    let mut rng = Rng::new(cs);
    let (main, marked) = softad_main(world, &mut rng);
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
    // every pointer linear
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
    let mut force = Rng::new(cs ^ 0x5EED_50FA);
    t.cases += 1;
    let mut i = 0u32;
    while i < steps {
        let at = format!("case {k} seed {cs:#x} step {i}");
        let forced = force.chance(1, 6);
        let ran = if forced {
            0
        } else {
            xl.try_run(&mut b, &mut bb, u64::from(steps - i), None).unwrap_or(0)
        };
        let n = if ran > 0 {
            t.translated += ran;
            for _ in 0..ran {
                t.marked += u64::from(marked.contains(&a.regs().pc));
                let _ = a.step(&mut ba);
            }
            ran as u32
        } else {
            if forced {
                t.forced += 1;
            } else if marked.contains(&a.regs().pc) {
                t.marked += 1;
                t.marked_interp += 1;
            }
            let (sa, sb) = (a.step(&mut ba), b.step(&mut bb));
            if sa != sb {
                t.mismatches.push(format!("{at}: outcomes {sa:?} / {sb:?}"));
                return;
            }
            if sa == Step::Stopped {
                if a.stopped() != b.stopped() {
                    t.mismatches
                        .push(format!("{at}: stops {:?} / {:?}", a.stopped(), b.stopped()));
                    return;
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
                "{at} ({}): {:?}; instret {}/{} cycles {}/{}; memory the same {}",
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

/// Exact, its sentence printed.
fn exact(what: &str, t: &Tally) -> String {
    let said = format!(
        "xlat_synth softad {what}: {} cases ({} stopped), {} steps, {} run translated, {} interpreted at random; the \
         packets {} times, {} of them interpreted; stops {:?}; {} mismatches",
        t.cases,
        t.stopped,
        t.steps,
        t.translated,
        t.forced,
        t.marked,
        t.marked_interp,
        t.stops,
        t.mismatches.len()
    );
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    said
}

/// Exact; the only stops the one-write rule's (both members' updates of one AR at two values); most bundles in
/// blocks, the packets too (where the interpreter ran every packet, a packet ended every block that met one).
fn in_blocks(what: &str, t: &Tally) {
    let said = exact(what, t);
    for why in t.stops.keys() {
        assert!(why.contains("written twice"), "a stop not expected, {why:?}: {said}");
    }
    assert!(
        t.translated * 100 >= (t.steps - t.forced) * 80,
        "too few bundles in blocks: {said}"
    );
    assert!(t.marked > 1000, "too few packets ran: {said}");
    assert!(
        t.marked_interp * 20 <= t.marked,
        "too many packets the interpreter's: {said}"
    );
}

/// Over the safe executor.
#[test]
fn address_phase_first_packets_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        softad_case(World::Memory, 0x50FA_0001, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn address_phase_first_packets_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        softad_case(World::Memory, 0x50FA_0002, k, 1_500, native(), &mut t);
    }
    in_blocks("the desktop executor", &t);
}

/// `AMAR Smem` with a MAR second, over both executors.
#[test]
fn address_phase_first_packets_with_a_mar_second_run_in_blocks() {
    let mut t = Tally::default();
    for k in 0..100 {
        softad_case(World::Mar, 0x50FA_0003, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("with a MAR second, the safe executor", &t);
    let mut t = Tally::default();
    for k in 0..60 {
        softad_case(World::Mar, 0x50FA_0004, k, 1_500, native(), &mut t);
    }
    in_blocks("with a MAR second, the desktop executor", &t);
}
