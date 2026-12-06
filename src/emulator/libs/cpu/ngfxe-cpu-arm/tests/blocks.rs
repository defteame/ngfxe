// SPDX-License-Identifier: MPL-2.0

//! The decoded block cache (`ngfxe_cpu_arm::mgba::blocks`) in lockstep with the interpreter. Two cores start from one
//! state over two copies of one memory: one steps as the node's general step does (the tripwire's look, then
//! `Arm7tdmi::step`), the other through `Arm7tdmi::trip_step` with the cache on. The core, its binding and the tripwire
//! are compared after every step, the memories every 256 steps and at the end.

mod support;

use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_cpu_arm::{Arm7tdmiBe32, IRQ_LINE, StepResult};
use ngfxe_emu_core::{AddrRange, IrqInputs, Processor};
use support::FlatBus;

const RAM: u32 = 0x1_0000;

/// BE-32 `ram` at 0, accesses past it refused (a fetch parks on the sentinel), code writes reported when `cacheable`,
/// no tap records.
fn bus(ram: Vec<u8>, cacheable: bool) -> FlatBus {
    let mut b = FlatBus::new(ram.len());
    b.ram = ram;
    b.refuse_undecoded = true;
    b.code_writes = cacheable;
    b.record_taps = false;
    b
}

/// xorshift64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A random ARM word: data processing on r0–r7, a store into the code through r8 (at every distance from the store),
/// a load, a short branch (into the middle of blocks), `BX r9` into Thumb, an `MSR` mode switch, an `SWI`, or random
/// bits.
fn arm_word(r: &mut Rng, at: u32) -> u32 {
    let rd = r.below(8) as u32;
    let rn = r.below(8) as u32;
    match r.below(20) {
        0..=7 => {
            0xE000_0000
                | ((r.below(16) as u32) << 21)
                | ((r.below(2) as u32) << 20)
                | 0x0200_0000
                | (rn << 16)
                | (rd << 12)
                | r.below(256) as u32
        }
        8 | 9 => {
            // STR rd, [r8, #k]: r8 the code area's base, k up to 1 KiB
            0xE588_0000 | (rd << 12) | ((r.below(256) as u32) << 2)
        }
        10 => 0xE590_0000 | (rn << 16) | (rd << 12) | ((r.below(64) as u32) << 2),
        11 | 12 => {
            // B to within ±32 instructions
            let off = (r.below(64) as i32 - 32) as u32 & 0x00FF_FFFF;
            0xEA00_0000 | off
        }
        13 => 0x1A00_0000 | ((r.below(16) as u32).wrapping_sub(8) & 0x00FF_FFFF),
        14 => 0xE12F_FF19,                                                          // BX r9
        15 => 0xE321_F000 | [0x13u32, 0x12, 0x1F, 0x11, 0xD3][r.below(5) as usize], // MSR CPSR_c, #mode
        16 => 0xEF00_0000 | (r.below(0x100) as u32),
        17 => 0xE580_0000 | (rn << 16) | (rd << 12), // STR to wherever rn points (data aborts past RAM)
        _ => {
            let _ = at;
            r.next() as u32
        }
    }
}

/// A random Thumb halfword: ALU, a store into the code through r0 (set to it), a branch, `BX r10` back to ARM, or
/// random bits.
fn thumb_half(r: &mut Rng) -> u16 {
    match r.below(16) {
        0..=6 => {
            [0x2000u16, 0x3000, 0x1800, 0x1C00, 0x0000, 0x4040, 0x4000][r.below(7) as usize]
                | (r.below(0x100) as u16 & 0x7FF)
        }
        7 | 8 => 0x6000 | ((r.below(32) as u16) << 6) | ((r.below(8) as u16) & 7), // STR rX, [r0, #k]
        9 | 10 => 0xE000 | (((r.below(64) as i16) - 32) as u16 & 0x7FF),           // B
        11 => 0xD100 | (((r.below(16) as i16) - 8) as u16 & 0xFF),                 // BNE
        12 => 0x4750,                                                              // BX r10
        _ => r.next() as u16,
    }
}

fn lay(rng: &mut Rng, ram: &mut [u8]) {
    // vectors and the ARM area [0, 0x4000), the Thumb area [0x4000, 0x6000), the rest data
    for a in (0..0x4000u32).step_by(4) {
        let w = arm_word(rng, a);
        ram[a as usize..a as usize + 4].copy_from_slice(&w.to_be_bytes());
    }
    for a in (0x4000..0x6000u32).step_by(2) {
        let h = thumb_half(rng);
        ram[a as usize..a as usize + 2].copy_from_slice(&h.to_be_bytes());
    }
    for b in ram[0x6000..].iter_mut() {
        *b = rng.next() as u8;
    }
}

fn start(cpu: &mut Arm7tdmi<Arm7tdmiBe32, FlatBus>, bus: &mut FlatBus, rng: &mut Rng) {
    cpu.reset(bus, 0x100);
    for i in 0..8 {
        cpu.set_gpr(i, rng.next() as u32 & 0xFFFC);
    }
    cpu.set_gpr(8, 0x1000);
    cpu.set_gpr(9, 0x4001);
    cpu.set_gpr(10, 0x0200);
    cpu.set_gpr(13, 0x8000);
}

/// Runs both cores `steps` steps from `seed`, compared after every step; returns the aborts and the cache's counts.
fn lockstep(seed: u64, steps: u64) -> (u64, ngfxe_cpu_arm::mgba::blocks::BlockStats) {
    let mut rng = Rng(seed);
    let mut ram = vec![0u8; RAM as usize];
    lay(&mut rng, &mut ram);
    let (mut ba, mut bb) = (bus(ram.clone(), false), bus(ram, true));
    let mut a: Arm7tdmi<Arm7tdmiBe32, FlatBus> = Arm7tdmi::new();
    let mut b: Arm7tdmi<Arm7tdmiBe32, FlatBus> = Arm7tdmi::new();
    let mut r2 = Rng(seed ^ 0x5555);
    start(&mut a, &mut ba, &mut r2);
    let mut r2 = Rng(seed ^ 0x5555);
    start(&mut b, &mut bb, &mut r2);
    b.set_blocks(true);
    let mut aborts = 0u64;
    for s in 0..steps {
        // another master's write into the code now and then: the cache hears of it through invalidate_code
        if rng.below(700) == 0 {
            let at = (rng.below(0x4000) as u32) & !3;
            let w = arm_word(&mut rng, at);
            ba.be32(at, w);
            bb.be32(at, w);
            b.invalidate_code(AddrRange {
                start: u64::from(at),
                end: u64::from(at) + 4,
            });
        }
        let (ra, rb) = if a.pabt_due(s) {
            (a.step(&mut ba, s), b.step(&mut bb, s))
        } else {
            a.trip_insn(&mut ba, s);
            (a.step(&mut ba, s), b.trip_step(&mut bb, s))
        };
        assert_eq!(ra, rb, "seed {seed} step {s}: the step's result");
        aborts += u64::from(ra != StepResult::Ran);
        a.set_steps(s + 1);
        b.set_steps(s + 1);
        // an interrupt at a random boundary
        if rng.below(300) == 0 {
            let mut l = IrqInputs::NONE;
            l.set(IRQ_LINE, true);
            a.deliver(&mut ba, l);
            b.deliver(&mut bb, l);
        }
        assert_eq!(a.core(), b.core(), "seed {seed} step {s}: the core");
        assert_eq!(
            a.binding(),
            b.binding(),
            "seed {seed} step {s}: the binding and the tripwire"
        );
        if s % 256 == 0 {
            assert!(ba.ram == bb.ram, "seed {seed} step {s}: the memory");
        }
    }
    assert!(ba.ram == bb.ram, "seed {seed}: the memory at the end");
    (aborts, b.block_stats())
}

/// The cache steps as the interpreter over random code that writes itself, switches state and mode, takes exceptions
/// and interrupts, and is written by another master; and it does run from its blocks.
#[test]
fn the_cache_steps_as_the_interpreter() {
    let mut cached = 0u64;
    let mut drops = 0u64;
    for seed in 1..=12u64 {
        let (aborts, st) = lockstep(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0x1234_5678_9ABC), 200_000);
        cached += st.steps;
        drops += st.drops;
        let _ = aborts;
    }
    assert!(cached > 1_000_000, "{cached} steps from the cache");
    assert!(drops > 100, "{drops} drops for a code write");
}

/// mGBA's prefetch: a store to the instruction after next (already in the pipeline) runs as fetched, one further as
/// stored; a loop rewrites its own body, in lockstep.
#[test]
fn a_store_ahead_runs_as_the_pipeline_has_it() {
    for d in 1..=5u32 {
        // 0x100: LDR r5, [r11]; STR r5, [pc, #k] (k so the store reaches d instructions after it); five ADDs; EOR r11,
        // r11, #4 (the other word next time); SUBS r12, r12, #1; BNE 0x100; B .
        let k = (d as i32 - 2) * 4;
        let str_pc = if k >= 0 {
            0xE58F_5000 | k as u32
        } else {
            0xE50F_5000 | (-k) as u32
        };
        let prog = [
            0xE59B_5000u32,
            str_pc,
            0xE286_6001,
            0xE286_6002,
            0xE286_6004,
            0xE286_6008,
            0xE286_6010,
            0xE22B_B004,
            0xE25C_C001,
            0x1AFF_FFF5,
            0xEAFF_FFFE,
        ];
        let mut ram = vec![0u8; RAM as usize];
        for (i, w) in prog.iter().enumerate() {
            ram[0x100 + 4 * i..0x104 + 4 * i].copy_from_slice(&w.to_be_bytes());
        }
        // the two words stored in turn: ADD r7, r7, #1 and ADD r7, r7, #0x40
        ram[0x2000..0x2004].copy_from_slice(&0xE287_7001u32.to_be_bytes());
        ram[0x2004..0x2008].copy_from_slice(&0xE287_7040u32.to_be_bytes());
        let (mut ba, mut bb) = (bus(ram.clone(), false), bus(ram, true));
        let mut a: Arm7tdmi<Arm7tdmiBe32, FlatBus> = Arm7tdmi::new();
        let mut b: Arm7tdmi<Arm7tdmiBe32, FlatBus> = Arm7tdmi::new();
        for (c, bus) in [(&mut a, &mut ba), (&mut b, &mut bb)] {
            c.reset(bus, 0x100);
            c.set_gpr(11, 0x2000);
            c.set_gpr(12, 40);
        }
        b.set_blocks(true);
        for s in 0..600 {
            a.trip_insn(&mut ba, s);
            a.step(&mut ba, s);
            b.trip_step(&mut bb, s);
            assert_eq!(a.core(), b.core(), "distance {d} step {s}");
            assert_eq!(a.binding(), b.binding(), "distance {d} step {s}");
        }
        assert!(ba.ram == bb.ram, "distance {d}");
        assert!(b.block_stats().steps > 400, "distance {d}: {:?}", b.block_stats());
        // the loop ran its rewritten body: r7 counts what the stores put in
        assert_ne!(a.gpr(7), 0, "distance {d}");
    }
}
