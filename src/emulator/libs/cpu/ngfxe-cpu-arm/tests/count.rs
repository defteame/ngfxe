// SPDX-License-Identifier: MPL-2.0

//! The counting loop's closed form (`Arm7tdmi::count_loop`, `Arm7tdmi::count_loop_run`) against the interpreter: from
//! the loop's head, every instruction count `m` up to the exit (a spread of them for long loops) leaves the core and
//! the tripwire's counts exactly where `m` interpreter steps leave them. A loop that would reach the cycles' rebase
//! stops short of it.

mod support;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, CYCLE_REBASE_AT, CountLoop};
use ngfxe_cpu_arm::{Arm7tdmiBe32, WaitStates};
use support::FlatBus;

const RAM: u32 = 0x1_0000;
const ENTRY: u32 = 0x100;

/// 64 KiB of BE-32 RAM at 0 with the test's wait states; every data access refused (the loops make none).
fn bus(waits: WaitStates) -> FlatBus {
    let mut b = FlatBus::new(RAM as usize);
    b.waits = waits;
    b.refuse_data = true;
    b
}

type Cpu = Arm7tdmi<Arm7tdmiBe32, FlatBus>;

/// One step as the node runs it: the tripwire's check, the instruction.
fn step(cpu: &mut Cpu, bus: &mut FlatBus, n: &mut u64) {
    cpu.trip_insn(bus, *n);
    cpu.step(bus, *n);
    *n += 1;
}

/// The core and the tripwire's counts.
fn seen(cpu: &Cpu) -> (ngfxe_cpu_arm::mgba::MgbaCore, u64, u64, bool) {
    let t = cpu.trip();
    (cpu.core().clone(), t.n_arm, t.n_thumb, t.c_taint)
}

/// A loop: ARM `subs rD, rD, #k` or Thumb `sub rD, #k`, then `b<cond>` back; `x0` in the counter, the flags (bits
/// 31:28) from `flags`, the window's wait states.
#[derive(Copy, Clone, Debug)]
struct Case {
    thumb: bool,
    rd: u32,
    k: u32,
    cond: u32,
    x0: u32,
    flags: u32,
    waits: WaitStates,
}

/// The core at the loop's head, one instruction in (its cycles as a step leaves them).
fn at_head(c: Case) -> (Cpu, FlatBus, u64) {
    let Case {
        thumb,
        rd,
        k,
        cond,
        x0,
        flags,
        waits,
    } = c;
    let mut bus = bus(waits);
    let mut cpu: Cpu = Arm7tdmi::new();
    let mut n = 0u64;
    if thumb {
        // add r6, pc, #1; bx r6; then Thumb: mov r8, r8; sub rD, #k; b<cond> back; two more
        bus.lay_arm(ENTRY, &[0xE28F_6001, 0xE12F_FF16]);
        bus.lay_thumb(
            ENTRY + 8,
            &[
                0x46C0,
                0x3800 | (rd << 8) as u16 | k as u16,
                0xD0FD | (cond << 8) as u16,
                0x46C0,
                0x46C0,
            ],
        );
        cpu.reset(&mut bus, ENTRY);
        for _ in 0..3 {
            step(&mut cpu, &mut bus, &mut n);
        }
    } else {
        bus.lay_arm(
            ENTRY,
            &[
                0xE1A0_7007,
                0xE250_0000 | (rd << 16) | (rd << 12) | k,
                (cond << 28) | 0x0AFF_FFFD,
                0xE1A0_7007,
                0xE1A0_7007,
            ],
        );
        cpu.reset(&mut bus, ENTRY);
        step(&mut cpu, &mut bus, &mut n);
    }
    let c = cpu.core_mut();
    c.gprs[rd as usize] = x0;
    c.cpsr = (c.cpsr & 0x0FFF_FFFF) | (flags & 0xF000_0000);
    (cpu, bus, n)
}

/// The closed form against the interpreter at `ms` (each ≤ the loop's instructions).
fn check(case: Case, ms: &[u64]) -> CountLoop {
    let (mut cpu, mut bus, mut n) = at_head(case);
    let l = cpu
        .count_loop(&mut bus)
        .unwrap_or_else(|| panic!("a counting loop: {case:?}"));
    if l.insns() < 1_000_000 {
        assert_eq!(l.max_insns(), l.insns(), "far from the rebase: the whole loop");
    }
    let mut ms: Vec<u64> = ms.iter().copied().filter(|&m| m <= l.insns()).collect();
    ms.sort_unstable();
    ms.dedup();
    let mut done = 0u64;
    for m in ms {
        while done < m {
            step(&mut cpu, &mut bus, &mut n);
            done += 1;
        }
        // a second core at the head, set by the closed form
        let (mut c2, mut b2, _) = at_head(case);
        let l2 = c2.count_loop(&mut b2).expect("the same loop");
        assert_eq!(l2, l);
        c2.count_loop_run(&l2, m);
        assert_eq!(seen(&c2), seen(&cpu), "{case:?} m {m} of {}", l.insns());
    }
    l
}

/// A case with no flags and no wait states.
fn simple(thumb: bool, rd: u32, k: u32, cond: u32, x0: u32) -> Case {
    Case {
        thumb,
        rd,
        k,
        cond,
        x0,
        flags: 0,
        waits: WaitStates::ZERO,
    }
}

const CONDS: [u32; 6] = [0x2, 0x8, 0x1, 0xA, 0xC, 0x5];

#[test]
fn the_closed_form_is_the_interpreter_instruction_for_instruction() {
    let waits = [
        WaitStates::ZERO,
        WaitStates {
            seq16: 1,
            nonseq16: 2,
            seq32: 2,
            nonseq32: 3,
        },
    ];
    for thumb in [false, true] {
        for &cond in &CONDS {
            for k in [1u32, 2, 3, 7] {
                for x0 in [0u32, 1, 2, 5, 8, 13, 0x7FFF_FFFE, 0x8000_0002, 0xFFFF_FFFE] {
                    for flags in [0u32, 0x2000_0000, 0xF000_0000] {
                        for &w in &waits {
                            let case = Case {
                                thumb,
                                rd: 0,
                                k,
                                cond,
                                x0,
                                flags,
                                waits: w,
                            };
                            let (c, mut b, _) = at_head(case);
                            let Some(l) = c.count_loop(&mut b) else {
                                // NE that never ends
                                assert_eq!(cond, 0x1, "thumb {thumb} k {k} cond {cond:#x} x0 {x0:#x}");
                                continue;
                            };
                            let ins = l.insns();
                            let ms: Vec<u64> = if ins <= 64 {
                                (0..=ins).collect()
                            } else {
                                vec![0, 1, 2, 3, 4, 5, 63, 64, 65, ins / 2, ins - 3, ins - 2, ins - 1, ins]
                                    .into_iter()
                                    .filter(|&m| ins < 2_000_000 || m < 70)
                                    .collect()
                            };
                            check(case, &ms);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn other_registers_and_the_thumb_three_bit_form() {
    // ARM r9 with GE; Thumb r5 with the `sub r5, r5, #imm3` form
    check(
        simple(false, 9, 3, 0xA, 1000),
        &(0..=40).chain([600, 667, 668]).collect::<Vec<_>>(),
    );
    let (mut cpu, mut bus, _) = at_head(simple(true, 5, 4, 0x1, 40));
    // rewrite the decrement as SUB r5, r5, #4 (format 2) in place, the pipeline with it
    let head = cpu.exec_pc();
    bus.lay_thumb(head, &[0x1E00 | (4 << 6) | (5 << 3) | 5]);
    cpu.core_mut().prefetch[0] = 0x1E00 | (4 << 6) | (5 << 3) | 5;
    let l = cpu.count_loop(&mut bus).expect("the three-bit form");
    assert_eq!(l.iterations(), 10);
    let mut n = 0;
    let mut slow = cpu;
    let (mut fast, mut b2, _) = at_head(simple(true, 5, 4, 0x1, 40));
    b2.lay_thumb(head, &[0x1E00 | (4 << 6) | (5 << 3) | 5]);
    fast.core_mut().prefetch[0] = 0x1E00 | (4 << 6) | (5 << 3) | 5;
    let l2 = fast.count_loop(&mut b2).expect("again");
    for _ in 0..13 {
        step(&mut slow, &mut bus, &mut n);
    }
    fast.count_loop_run(&l2, 13);
    assert_eq!(seen(&fast), seen(&slow));
}

#[test]
fn the_cycles_rebase_bounds_the_run() {
    let (mut cpu, mut bus, mut n) = at_head(simple(false, 0, 1, 0x2, 1000));
    // the cycles a few iterations short of the rebase
    let c = cpu.core_mut();
    c.cycles = CYCLE_REBASE_AT - 20;
    c.next_event = c.cycles + 1;
    let l = cpu.count_loop(&mut bus).expect("a loop");
    assert!(l.max_insns() < l.insns(), "stops short of the rebase");
    let mut fast = cpu.clone_for_test();
    fast.count_loop_run(&l, l.max_insns());
    for _ in 0..l.max_insns() {
        step(&mut cpu, &mut bus, &mut n);
    }
    assert_eq!(seen(&fast), seen(&cpu));
    assert!(cpu.core().cycles < CYCLE_REBASE_AT);
    // the next instruction rebases: the interpreter's to run
    step(&mut cpu, &mut bus, &mut n);
    assert!(cpu.core().cycles < 20, "rebased");
}

#[test]
fn what_is_not_a_counting_loop_is_not_recognised() {
    // a branch elsewhere, a decrement with no flags, an add, a register operand, the PC as the counter, LT, AL, a
    // rotated immediate
    for (dec, br) in [
        (0xE250_0001u32, 0x2AFF_FFFC),
        (0xE240_0001, 0x2AFF_FFFD),
        (0xE290_0001, 0x2AFF_FFFD),
        (0xE050_0001, 0x2AFF_FFFD),
        (0xE25F_F001, 0x2AFF_FFFD),
        (0xE250_0001, 0xBAFF_FFFD),
        (0xE250_0001, 0xEAFF_FFFD),
        (0xE250_0101, 0x2AFF_FFFD),
    ] {
        let (mut cpu, mut bus, _) = at_head(simple(false, 0, 1, 0x2, 10));
        let head = cpu.exec_pc();
        bus.lay_arm(head, &[dec, br]);
        cpu.core_mut().prefetch = [dec, br];
        assert!(cpu.count_loop(&mut bus).is_none(), "{dec:#010x} {br:#010x}");
    }
    // the pipeline not what memory holds (code changed under it)
    let (cpu, mut bus, _) = at_head(simple(false, 0, 1, 0x2, 10));
    let head = cpu.exec_pc();
    bus.lay_arm(head, &[0xE250_0002]);
    assert!(cpu.count_loop(&mut bus).is_none());
    // not at a boundary the steps leave (nextEvent not cycles + 1)
    let (mut cpu, mut bus, _) = at_head(simple(false, 0, 1, 0x2, 10));
    cpu.core_mut().next_event = cpu.core().cycles;
    assert!(cpu.count_loop(&mut bus).is_none());
    // the pc at the branch, not the decrement
    let (mut cpu, mut bus, mut n) = at_head(simple(false, 0, 1, 0x2, 10));
    step(&mut cpu, &mut bus, &mut n);
    assert!(cpu.count_loop(&mut bus).is_none());
}

/// A copy of a core: the state copied, the dispatch tables rebuilt.
trait CloneForTest {
    fn clone_for_test(&self) -> Self;
}

impl CloneForTest for Cpu {
    fn clone_for_test(&self) -> Self {
        let mut c: Cpu = Arm7tdmi::new();
        *c.core_mut() = self.core().clone();
        *c.binding_mut() = self.binding().clone();
        c.set_fetch_window(self.fetch_region(), self.active_mask());
        c
    }
}
