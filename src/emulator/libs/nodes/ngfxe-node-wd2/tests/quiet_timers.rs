// SPDX-License-Identifier: MPL-2.0

//! The MCU's stores to the timers that move no request of theirs (`ngfxe_node_wd2`'s switch `quiet-timers`) against the
//! machine's own steps, on programs made here ([`support::mcu`]): the busy-wait of the phones' kernels, and stores of
//! any register, width and value at any place.

mod support;

use support::mcu::*;
use support::two::{self, Meets};

use ngfxe_ip_wd2::sysicv::{IRQ_BASE, reg};
use ngfxe_ip_wd2::systimer::{self, COUNT, DELTA, ID, MODE, ONCE, PERIOD, PRESCALER, RELOAD, STATE, STRIDE, TIMERS};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::{MCU_STRETCH, QUIET_TIMERS, TWO_CORES};
use ngfxe_node_wd2::wiring::ACCPLL;

/// The stretch by itself, with the translator's lockstep, and with the translator, each without the switch and with it.
const WAYS: [&[&str]; 6] = [
    &[MCU_STRETCH],
    &[MCU_STRETCH, QUIET_TIMERS],
    &["mcu-xlat.here", "mcu-xlat.hot-4", "mcu-xlat.check", QUIET_TIMERS],
    ON,
    &["mcu-xlat.here", "mcu-xlat.hot-4", "mcu-xlat", QUIET_TIMERS],
    &[QUIET_TIMERS],
];

/// The program step by step and each of [`WAYS`], every section, the poll detector and the bus's counts the same at each
/// of `points`. The nodes, the one step by step first.
#[track_caller]
fn compared(p: &Program, points: impl Iterator<Item = u64>, what: &str) -> Vec<Wd2Node> {
    let mut slow = p.build();
    let mut others = WAYS.map(|w| fast(p, w));
    for at in points {
        run(&mut slow, at);
        let (want, looked) = (state(&mut slow), seen(&slow));
        for (i, n) in others.iter_mut().enumerate() {
            run(n, at);
            if let Some((_, differ)) = n.mcu_xlat_checks() {
                assert_eq!(differ, 0, "{}", n.mcu_xlat_report().unwrap());
            }
            alike(&want, n, &format!("{what}, step {at}, way {i}"));
            assert_eq!(seen(n), looked, "{what}, step {at}, way {i}");
        }
    }
    std::iter::once(slow).chain(others).collect()
}

/// `STR r1, [r12, #at]`, and of `r9`, which holds 0.
const fn store(at: u32) -> u32 {
    0xE58C_1000 | at
}
const fn clear(at: u32) -> u32 {
    0xE58C_9000 | at
}

/// The kernel's busy-wait for `count` counts of Timer1, time and again: `MODE` written six times over, `COUNT`, `STATE`
/// polled, and then taken back.
fn busy_wait(count: u32) -> Program {
    let mut m = head(CLIENTS);
    m.lit(12, systimer::BASE).op(0xE3A0_9000).label("turn"); // MOV r9, #0
    m.op(0xE3A0_1000 | ONCE);
    for _ in 0..6 {
        m.op(store(STRIDE + MODE));
    }
    m.lit(1, count)
        .op(store(STRIDE + COUNT))
        .label("poll")
        .op(0xE59C_6000 | (STRIDE + STATE)) // LDR r6, [r12, #STATE1]
        .op(0xE288_8001) // ADD r8, r8, #1
        .op(0xE356_0000) // CMP r6, #0
        .b(0x0A, "poll")
        .op(clear(STRIDE + STATE))
        .op(0xE582_8008) // STR r8, [r2, #8]
        .b(0xEA, "turn");
    Program::new(m.done())
}

/// A wait's stores end one stretch and no more, where its count brings the zero nearer; the zero and the store that takes
/// it back end one each, as before. A wait too short to look past its own step ends as before.
#[test]
fn a_busy_wait_ends_few_stretches() {
    for count in [0, 1, 2, 3, 40, 119, 1_201] {
        let p = busy_wait(count);
        let all = compared(&p, [901, 2_003, 9_973, 40_009].into_iter(), &format!("{count} counts"));
        let waits = all[0].fab().d.timers.t[1].zeros;
        assert!(waits > 20, "{count} counts: {waits} waits");
        if count < 40 {
            continue;
        }
        let runs = |i: usize| all[i].mcu_stretches().0;
        assert!(
            runs(2) < runs(1),
            "{count} counts: {} stretches, {} with the switch",
            runs(1),
            runs(2)
        );
        let (without, with) = (runs(4), runs(5));
        assert!(
            2 * without > 9 * waits && with < 3 * waits + 100,
            "{count} counts, {waits} waits: {without} stretches in blocks, {with} with the switch"
        );
    }
}

/// Numbers from a seed.
struct Any(u64);

impl Any {
    fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(below)) as u32
    }
}

/// Stores to the timers' registers and reads of them, with short loops between, again and again. `taken`: Timer1's
/// interrupt is taken, at once or where its source is let through again, which a store to a timer may follow in the same
/// step; without, its request stands at the controller's masked source.
fn any_stores(seed: u64, taken: bool) -> Program {
    let mut any = Any(seed);
    let mut m = head(CLIENTS);
    m.lit(11, IRQ_BASE).lit(12, systimer::BASE).op(0xE3A0_9000); // MOV r9, #0
    if taken {
        m.op(0xE3A0_1002).op(0xE58B_1000 | reg::ENABLE).op(0xE321_F013); // Timer1's source, bit 1; MSR CPSR_c, #0x13
    }
    m.label("turn");
    const LOOPS: [&str; 24] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v",
        "w", "x",
    ];
    for name in LOOPS {
        for _ in 0..1 + any.next(5) {
            // two timers in three stores, so that the stores meet
            let t = [1, 1, 0, 3, 5, any.next(TIMERS as u32)][any.next(6) as usize] * STRIDE;
            let (r, v) = match any.next(16) {
                0..=4 => (MODE, [ONCE, ONCE, RELOAD, 0, 3][any.next(5) as usize]),
                5..=9 => (COUNT, [any.next(6), any.next(60), any.next(250)][any.next(3) as usize]),
                10 | 11 => (STATE, any.next(4) / 3),
                12 => (PERIOD, any.next(250)),
                13 => (PRESCALER, any.next(4)),
                14 => (DELTA, any.next(30)),
                _ => (ID, any.next(250)),
            };
            let at = t + r;
            if taken && any.next(6) == 0 {
                m.op(0xE3A0_A002).op(0xE58B_A000 | reg::DISABLE); // MOV r10, #2; STR r10, [r11, #DISABLE]
            }
            let through = taken && any.next(3) == 0;
            if through {
                m.op(0xE3A0_A002); // MOV r10, #2
            }
            m.op(0xE3A0_1000 | v); // MOV r1, #v
            if through {
                m.op(0xE58B_A000 | reg::ENABLE); // STR r10, [r11, #ENABLE]
            }
            m.op(match any.next(12) {
                0 => 0xE5CC_1000 | at,                          // STRB r1, [r12, #at]
                1 => 0xE1CC_10B0 | (at & 0xF0) << 4 | at & 0xF, // STRH
                _ => store(at),
            });
            if any.next(4) == 0 {
                // the same and the next two of its registers by one instruction: a store that moves a request, then one
                // that moves none
                let first = t + [ID, MODE, STATE, STATE, COUNT][any.next(5) as usize];
                m.op(0xE28C_A000 | first) // ADD r10, r12, #first
                    .op(0xE3A0_4000 | any.next(2)) // MOV r4, #n
                    .op(0xE3A0_5001 + any.next(200)) // MOV r5, #n
                    .op(0xE88A_0032); // STMIA r10, {r1, r4, r5}
            }
            if any.next(3) == 0 {
                m.op(0xE59C_6000 | at) // LDR r6, [r12, #at]
                    .op(0xE088_81A6); // ADD r8, r8, r6, LSR #3
            }
        }
        if any.next(2) == 0 {
            m.op(0xE3A0_3001 + any.next(90)) // MOV r3, #n
                .label(name)
                .op(0xE253_3001) // SUBS r3, r3, #1
                .b(0x1A, name);
        }
    }
    m.op(0xE582_8008).b(0xEA, "turn"); // STR r8, [r2, #8]
    Program::new(m.done())
}

/// Any register, by itself and with others, at any time: a store that raises or lowers a request, one whose zero falls in
/// its own step or the next, one that moves a zero away, one of a part of a word. A few of the long tier's programs,
/// spread over all of them.
#[test]
fn any_store_leaves_what_the_steps_do() {
    any_store_in_the_programs_of((1..=40).step_by(15));
}

/// The same in all of them.
#[test]
#[ignore = "the full size: the long tier's timer-stores-heavy step (cargo xtask validate --tier long)"]
fn any_store_in_each_program_leaves_what_the_steps_do() {
    any_store_in_the_programs_of(1..=40);
}

fn any_store_in_the_programs_of(seeds: impl Iterator<Item = u64>) {
    let (mut programs, mut fewer, mut interrupts) = (0, 0, 0);
    for seed in seeds {
        for taken in [false, true] {
            let p = any_stores(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), taken);
            let mut any = Any(seed);
            let mut at = 0;
            let points = std::iter::from_fn(|| {
                at += 1 + u64::from(any.next(1_700));
                (at < 9_000).then_some(at)
            });
            let all = compared(&p, points, &format!("seed {seed}, taken {taken}"));
            let zeros: u64 = all[0].fab().d.timers.t.iter().map(|t| t.zeros).sum();
            assert!(zeros > 5, "seed {seed}: {zeros} zeros");
            programs += 1;
            fewer += u64::from(all[2].mcu_stretches().0 < all[1].mcu_stretches().0);
            interrupts += u64::from(word(&all[0], COUNTS + 0x20) > 0);
        }
    }
    assert!(
        4 * fewer > 3 * programs && 3 * interrupts > programs,
        "of {programs} programs {fewer} had fewer stretches, {interrupts} took interrupts"
    );
}

/// Beside a DSP on a core of its own, whose next event may end the window before the blocks do: a zero brought nearer or
/// put off then leaves the blocks' own end right for the time after.
#[test]
fn beside_the_dsp_the_blocks_end_stays_right() {
    const OUT: [&str; 2] = [TWO_CORES, "two-cores.idle"];
    let mut zeros = 0;
    for (period, further, locks) in [
        (9_001, 3, false),
        (4_001, 0, false),
        (30_011, 1, false),
        (30_011, 6, true),
    ] {
        let code = two::at_the_timer_and(period, 160, Meets::Taken, |m| {
            // whether Timer2 came to its zero since the last turn and the PLL locked, read ahead of the stores: such a
            // read has the window worked out anew
            m.op(0xE59C_6000 | (2 * STRIDE + STATE)) // LDR r6, [r12, #STATE2]
                .op(0xE088_8006) // ADD r8, r8, r6
                .op(clear(2 * STRIDE + STATE))
                .lit(5, ACCPLL.base)
                .op(0xE1D5_60B0) // LDRH r6, [r5]: PLLCR
                .op(0xE088_8806) // ADD r8, r8, r6, LSL #16
                .op(0xE582_8008); // STR r8, [r2, #8]
            if locks {
                // the PLL set again: it locks some steps from here, well before the timers' zeros
                m.lit(1, 0x2111).op(0xE1C5_10B0); // STRH r1, [r5]
            }
            // its next, 5 to 260 counts from here or as many times `further`'s power of two
            m.op(0xE3A0_1000 | ONCE)
                .op(store(2 * STRIDE + MODE))
                .op(0xE284_4025) // ADD r4, r4, #37
                .op(0xE204_10FF) // AND r1, r4, #0xFF
                .op(0xE281_1005) // ADD r1, r1, #5
                .op(0xE1A0_1001 | further << 7) // MOV r1, r1, LSL #further
                .op(store(2 * STRIDE + COUNT));
        });
        let make = || two::interrupted_beside(&code, 0x1000, 0x1100);
        let ways: [&[&str]; 3] = [
            &[OUT[0], OUT[1], "two-cores.turns"],
            &[
                OUT[0],
                OUT[1],
                "two-cores.turns",
                "two-cores.home.5",
                "two-cores.lead.3000",
                "two-cores.every.500",
            ],
            // the DSP's next event some 25 steps ahead at most
            &[OUT[0], OUT[1], "two-cores.stay", "two-cores.lead.100"],
        ];
        for n in two::same(&make, ways, &[2_001, 20_003, 60_009]) {
            let s = n.two_cores_stats();
            assert!(s.late == 0 && s.steps_out * 4 > 60_009, "{period}: {s:?}");
            zeros += n.fab().d.timers.t[2].zeros;
        }
    }
    assert!(zeros > 30, "{zeros} zeros of Timer2");
}
