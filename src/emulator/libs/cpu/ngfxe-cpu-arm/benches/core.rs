// SPDX-License-Identifier: MPL-2.0

//! The core alone on a synthetic big-endian loop over a flat RAM bus: steps per second, the upper bound the machine's
//! bus and devices then take from (the machine's budget is ≥ 39 M steps/s busy).
//!
//! `cargo bench -p ngfxe-cpu-arm` (the `bench` profile: release, fat LTO) prints each case's median of 15 runs.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::disallowed_macros,
    clippy::print_stdout,
    reason = "a bench reads the host's clock and prints"
)]

use std::hint::black_box;
use std::time::Instant;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, MgbaBus};
use ngfxe_cpu_arm::{Ack, Arm7tdmiBe32, ArmBus, Data, FetchRegion, WaitStates};
use ngfxe_emu_core::Origin;

/// 64 KiB of RAM at 0, bytes in guest order, BE-32 lanes; a plain slice access per fetch and per datum.
struct RamBus {
    ram: Vec<u8>,
}

impl RamBus {
    fn word(&self, a: usize) -> u32 {
        match self.ram.get(a..a + 4) {
            Some(b) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            None => 0,
        }
    }
}

impl ArmBus for RamBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        ((pa as usize) < self.ram.len()).then(|| FetchRegion {
            base: 0,
            mask: self.ram.len() as u32 - 1,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }

    #[inline]
    fn fetch32(&mut self, _id: u32, off: u32) -> [u8; 4] {
        let o = off as usize;
        match self.ram.get(o..o + 4) {
            Some(b) => [b[0], b[1], b[2], b[3]],
            None => [0; 4],
        }
    }

    #[inline]
    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        let o = off as usize;
        match self.ram.get(o..o + 2) {
            Some(b) => [b[0], b[1]],
            None => [0; 2],
        }
    }

    #[inline]
    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(self.word((pa & 0xFFFC) as usize))
    }

    #[inline]
    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        let a = (pa & 0xFFFE) as usize;
        Data::ok(u32::from(u16::from_be_bytes([self.ram[a], self.ram[a + 1]])))
    }

    #[inline]
    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        Data::ok(u32::from(self.ram[(pa & 0xFFFF) as usize]))
    }

    #[inline]
    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        let a = (pa & 0xFFFC) as usize;
        self.ram[a..a + 4].copy_from_slice(&value.to_be_bytes());
        Ack::OK
    }

    #[inline]
    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        let a = (pa & 0xFFFE) as usize;
        self.ram[a..a + 2].copy_from_slice(&value.to_be_bytes());
        Ack::OK
    }

    #[inline]
    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.ram[(pa & 0xFFFF) as usize] = value;
        Ack::OK
    }
}

impl ngfxe_emu_core::StepCrossing for RamBus {}

impl MgbaBus for RamBus {}

/// An ARM loop: ALU, a shifted operand, a load and a store, a flag-setting compare, a taken branch (8 per turn).
const ARM_LOOP: [u32; 10] = [
    0xE3A0_0000, // mov   r0, #0
    0xE3A0_1902, // mov   r1, #0x8000
    0xE280_0001, // loop: add r0, r0, #1
    0xE591_2000, //       ldr r2, [r1]
    0xE082_2000, //       add r2, r2, r0
    0xE581_2004, //       str r2, [r1, #4]
    0xE022_3180, //       eor r3, r2, r0, lsl #3
    0xE1B0_4003, //       movs r4, r3
    0xE350_0000, //       cmp r0, #0
    0x1AFF_FFF7, //       bne loop
];

/// A Thumb loop of the same shape (8 per turn), entered from ARM.
const THUMB_ENTRY: [u32; 3] = [
    0xE3A0_1902, // mov r1, #0x8000
    0xE28F_2001, // add r2, pc, #1
    0xE12F_FF12, // bx  r2
];
const THUMB_LOOP: [u16; 8] = [
    0x3001, // loop: adds r0, #1
    0x680A, //       ldr  r2, [r1]
    0x1812, //       adds r2, r2, r0
    0x604A, //       str  r2, [r1, #4]
    0x00C3, //       lsls r3, r0, #3
    0x4053, //       eors r3, r2
    0x2800, //       cmp  r0, #0
    0xD1F7, //       bne  loop
];

fn bus_with(arm: &[u32], thumb: &[u16]) -> RamBus {
    let mut bus = RamBus { ram: vec![0; 0x1_0000] };
    for (i, w) in arm.iter().enumerate() {
        let a = 0x1000 + 4 * i;
        bus.ram[a..a + 4].copy_from_slice(&w.to_be_bytes());
    }
    for (i, h) in thumb.iter().enumerate() {
        let a = 0x1000 + 4 * arm.len() + 2 * i;
        bus.ram[a..a + 2].copy_from_slice(&h.to_be_bytes());
    }
    bus
}

const STEPS: u64 = 1_000_000;

/// The loops loop: after the entry and ten turns, r0 = 10 and the stored word followed it.
fn check_loops() {
    for (arm, thumb, entry) in [(&ARM_LOOP[..], &[][..], 2u64), (&THUMB_ENTRY[..], &THUMB_LOOP[..], 3)] {
        let mut bus = bus_with(arm, thumb);
        let mut cpu: Arm7tdmi<Arm7tdmiBe32, RamBus> = Arm7tdmi::new();
        cpu.reset(&mut bus, 0x1000);
        for s in 0..entry + 8 * 10 {
            cpu.step(&mut bus, s);
        }
        assert_eq!(cpu.gpr(0), 10, "the benchmark loop does not loop");
        assert_eq!(bus.word(0x8004), 10, "the store of the last turn: [0x8000] + r0");
    }
}

/// Warm-up runs, then timed runs, of [`STEPS`] steps each.
const WARM: usize = 3;
const RUNS: usize = 15;

/// One case: the loop at 0x1000 run [`STEPS`] steps at a time, `trip` checking the tripwire before each step; its
/// median steps per second.
fn case(arm: &[u32], thumb: &[u16], trip: bool) -> f64 {
    let mut bus = bus_with(arm, thumb);
    let mut cpu: Arm7tdmi<Arm7tdmiBe32, RamBus> = Arm7tdmi::new();
    cpu.reset(&mut bus, 0x1000);
    let mut s = 0u64;
    let mut rates: Vec<f64> = (0..WARM + RUNS)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..STEPS {
                if trip {
                    cpu.trip_insn(&mut bus, s);
                }
                cpu.step(&mut bus, s);
                s += 1;
            }
            black_box(cpu.gpr(0));
            STEPS as f64 / t.elapsed().as_secs_f64()
        })
        .skip(WARM)
        .collect();
    rates.sort_by(f64::total_cmp);
    rates[RUNS / 2]
}

fn main() {
    check_loops();
    for (name, arm, thumb, trip) in [
        ("arm-loop", &ARM_LOOP[..], &[][..], false),
        ("thumb-loop", &THUMB_ENTRY[..], &THUMB_LOOP[..], false),
        ("arm-loop+tripwire", &ARM_LOOP[..], &[][..], true),
    ] {
        println!("core/{name}: {:.1} M steps/s", case(arm, thumb, trip) / 1e6);
    }
}
