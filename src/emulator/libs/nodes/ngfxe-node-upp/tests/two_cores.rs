// SPDX-License-Identifier: MPL-2.0

//! The DSP on a processor core of its own (`ngfxe_node_upp`'s `beside`) against the machine's own steps, on programs made
//! here ([`support::two`]): every section's bytes are the same at each of several points, wherever the second node is set
//! back and however far it runs ahead. What the UPP node shares with the WD2 one is tested there in every way; here are
//! the places the two meet at on this node: the API RAM both ways, a register both write, mail, a frame of the codec, a
//! bank the DSP holds that the MCU reaches for, the flash it runs from.

mod support;

use support::two::*;

use ngfxe_emu_core::build::Accel;
use ngfxe_emu_core::inspect::{Inspect as _, Inspection, names};
use ngfxe_emu_core::surface::Switch;
use ngfxe_emu_core::{Node, PhoneIo};
use ngfxe_ip_upp::ctsi::{dsp, iidr_off, tdma};
use ngfxe_ip_upp::{coder, mfi};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::surface::speed::TWO_CORES;
use ngfxe_node_upp::{TwoCoresStats, UppNode};

/// The blocks' first ports: the CTSI, the coder and the MFI.
const CTSI0: u32 = 0x8000;
const CODER: u32 = 0x8180;
const MFI: u32 = 0x8480;
/// A CTSI register both processors have (`CTSIGUBRSR`), its byte offset.
const BOTH: u32 = 0x44;
/// The API RAM's word the MCU writes and the one the DSP writes, from its first.
const FROM_MCU: u32 = 0x380;
const FROM_DSP: u32 = 0x384;
/// The word of the bank the DSP counts in.
const IN_BANK: u32 = 0x80;

/// Its processor core not free or not worth it, and gone, in [`TwoCoresStats::homes`].
const BUSY: usize = 10;
const LOST: usize = 11;

/// It is out wherever it can be, idle or not; by turns on the machine's own thread; on a core of its own, whatever that
/// costs here.
const OUT: &str = "two-cores.idle";
const TURNS: &str = "two-cores.turns";
const STAY: &str = "two-cores.stay";
/// A reach and kept points so short that a set-back costs little.
const SHORT: [&str; 2] = ["two-cores.lead.100", "two-cores.every.30"];
const NEAR: [&str; 2] = ["two-cores.lead.3000", "two-cores.every.500"];

/// The ways, each a test of its own ([`in_every_way`]).
const WAYS: [&[&str]; 8] = [
    &[TWO_CORES, OUT, TURNS],
    &[TWO_CORES, OUT, TURNS, "two-cores.back.1", SHORT[0], SHORT[1]],
    &[TWO_CORES, OUT, TURNS, "two-cores.random.7", NEAR[0], NEAR[1]],
    &[TWO_CORES, OUT, TURNS, "two-cores.home.5", NEAR[0], NEAR[1]],
    &[TWO_CORES, OUT, STAY],
    &[TWO_CORES, OUT, STAY, "two-cores.random.5", NEAR[0], NEAR[1]],
    &[LINE, TWO_CORES, OUT, STAY],
    &[LINE, TWO_CORES, OUT, STAY, "two-cores.home.29", NEAR[0], NEAR[1]],
];

/// `$test` in each of [`WAYS`], in a module of its name.
macro_rules! in_every_way {
    ($($test:ident)*) => { $(
        mod $test {
            #[test]
            fn by_turns() {
                super::$test(super::WAYS[0]);
            }
            #[test]
            fn set_back_at_every_place() {
                super::$test(super::WAYS[1]);
            }
            #[test]
            fn set_back_now_and_then() {
                super::$test(super::WAYS[2]);
            }
            #[test]
            fn taken_home_now_and_then() {
                super::$test(super::WAYS[3]);
            }
            #[test]
            fn on_a_thread() {
                super::$test(super::WAYS[4]);
            }
            #[test]
            fn on_a_thread_and_set_back() {
                super::$test(super::WAYS[5]);
            }
            #[test]
            fn on_a_line() {
                super::$test(super::WAYS[6]);
            }
            #[test]
            fn on_a_line_and_taken_home() {
                super::$test(super::WAYS[7]);
            }
        }
    )* };
}

in_every_way! {
    both_find_what_the_steps_give_them
    the_mcu_s_dma_requests_leave_it_there
    a_frame_wakes_it_there
    its_mail_finds_the_mcu
    a_bank_it_holds_brings_it_home
    the_flash_it_runs_from_brings_it_home
    its_bus_errors_are_said_in_their_step
    a_later_core_s_form_is_said_in_its_step
}

/// The nodes `make` gives, one step by step and one with the switches `way`: the same at each of `points`, in every section
/// and in every line printed. The second, and what its DSP did on its own core, where it went.
fn same(way: &[&str], make: &dyn Fn() -> UppNode, points: &[u64]) -> (UppNode, TwoCoresStats) {
    let (n, s) = alike(way, make, points);
    assert!(s.outs > 0, "{way:?}: {:?}", n.two_cores_lines());
    (n, s)
}

/// The same, wherever the DSP ran.
fn alike(way: &[&str], make: &dyn Fn() -> UppNode, points: &[u64]) -> (UppNode, TwoCoresStats) {
    let mut fast = switched(make(), way);
    beside(way, &mut Box::new(make()), &mut fast, points);
    let s = fast.two_cores_stats();
    assert_eq!(s.late, 0, "{way:?}: {:?}", fast.two_cores_lines());
    (fast, s)
}

/// `slow` and `fast` are the same at each of `points`.
fn beside(way: &[&str], slow: &mut UppNode, fast: &mut UppNode, points: &[u64]) {
    for &p in points {
        assert_eq!(walk(slow, p), run(fast, p), "{way:?}: the lines at step {p}");
        for (w, g) in state(slow).iter().zip(state(fast)) {
            assert!(
                *w == g,
                "{way:?}: section {} differs at step {p}: {:?}",
                w.0,
                fast.two_cores_lines()
            );
        }
    }
}

/// The DSP was out for a quarter of the first `steps` steps at least.
fn out(s: &TwoCoresStats, steps: u64) {
    assert!(s.steps_out * 4 > steps, "{s:?}");
}

/// The MCU counts in a word of its own for `turns` rounds, then `last`, for good. `r2` has its own words, `r10` the word
/// of the API RAM it writes, `r11` the CTSI, `r5` its turns.
fn mcu(m: &mut Asm, at: Places, turns: u32, last: &dyn Fn(&mut Asm)) {
    m.lit(2, at.scratch)
        .lit(10, at.api + 2 * FROM_MCU)
        .lit(11, CTSI)
        .label("turn")
        .op(0xE3A0_3000 | turns) // MOV r3, #turns
        .label("round")
        .op(0xE592_6000) // LDR r6, [r2]
        .op(0xE286_6001) // ADD r6, r6, #1
        .op(0xE582_6000) // STR r6, [r2]
        .op(0xE253_3001) // SUBS r3, r3, #1
        .b(0x1A, "round")
        .op(0xE285_5001); // ADD r5, r5, #1
    last(m);
    m.b(0xEA, "turn");
}

/// The MCU's part in the meeting: a word for the DSP, and the DSP's added up.
fn meets(m: &mut Asm) {
    m.op(0xE1CA_50B0) // STRH r5, [r10]
        .op(0xE1DA_60B8) // LDRH r6, [r10, #8]
        .op(0xE088_8006) // ADD r8, r8, r6
        .op(0xE582_8008); // STR r8, [r2, #8]
}

/// A turn of the DSP's: its own work, the word the MCU writes copied, one the MCU reads counted, and quiet ports.
fn turn(p: &mut Vec<u8>) {
    work(p, 21);
    add_one(p, 0x2000);
    copy(p, API + FROM_MCU, 0x2020);
    add_one(p, API + FROM_DSP);
    work(p, 3);
    from_port(p, CTSI0 + BOTH / 2, 0x2022);
    for (k, port) in (0u32..).zip([
        MFI + mfi::RXSR / 2,
        CODER + coder::CR / 2,
        CTSI0 + dsp::dsp_imcr(4) / 2,
        CTSI0 + iidr_off(4) / 2,
        CTSI0 + tdma::FTC / 2,
    ]) {
        from_port(p, port, 0x2030 + k);
        work(p, 1);
    }
    port16(p, MFI + mfi::tx::TXSR / 2, 0x1234);
    port16(p, CTSI0 + dsp::DSTR / 2, 0x0055);
}

/// Words of the API RAM both ways, and the register both have, which the MCU writes each turn.
fn both_find_what_the_steps_give_them(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| {
        mcu(m, at, 200, &|m| {
            meets(m);
            m.op(0xE1CB_54B4); // STRH r5, [r11, #0x44]
        });
    };
    let make = || build(&code, &looped(&turn));
    let (n, s) = same(way, &make, &[2_001, 20_003, 60_009]);
    out(&s, 60_009);
    assert!(own(&n, 0x2020) > 20 && own(&n, 0x2022) > 20, "it met both");
    let by_turns = way.contains(&TURNS);
    assert!(!by_turns || s.backs[1] + s.backs[10] > 0, "it had been ahead: {s:?}");
    assert!(s.batches > 10 && s.accesses > s.eager.iter().sum::<u64>(), "{s:?}");
}

/// The MCU routes its DMA's requests each turn, by two words this CTSI has and two it has not: the DSP is not set back for
/// them. One that reads the first word still finds in it what the steps give it.
fn the_mcu_s_dma_requests_leave_it_there(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| {
        m.lit(12, CTSI + 0x100);
        mcu(m, at, 200, &|m| {
            meets(m);
            m.op(0xE1CC_50BA) // STRH r5, [r12, #0x0A]
                .op(0xE1CC_50BC) // STRH r5, [r12, #0x0C]
                .op(0xE1CC_52BA) // STRH r5, [r12, #0x2A]
                .op(0xE1CC_52BC); // STRH r5, [r12, #0x2C]
        });
    };
    let (_, s) = same(way, &|| build(&code, &looped(&turn)), &[2_001, 40_009]);
    out(&s, 40_009);
    assert_eq!(s.backs[10], 0, "{s:?}");
    let reads = looped(&|p| {
        turn(p);
        from_port(p, CTSI0 + dsp::MCUDMAIRSR1 / 2, 0x2024);
    });
    let (n, s) = same(way, &|| build(&code, &reads), &[2_001, 40_009]);
    assert!(own(&n, 0x2024) > 20, "it met the word: {}", own(&n, 0x2024));
    assert!(way != WAYS[0] || s.backs[0] > 0, "it had been ahead: {s:?}");
}

/// The DSP waiting for the codec's frames in its `IDLE`.
fn a_frame_wakes_it_there(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| mcu(m, at, 57, &meets);
    let make = || sounding(build(&code, &at_the_codec(&turn)));
    let until = 40 * FRAME_STEPS + 7;
    let (n, s) = same(way, &make, &[2_001, until]);
    out(&s, until);
    assert!(own(&n, FRAMES) > 30, "{} frames", own(&n, FRAMES));
    // the request its handler acknowledged is gone there too: no frame comes twice, so neither a port nor its lines are
    // other than the machine's
    let differed = s.backs[0] + s.backs[3] + s.backs[4];
    assert!(way != WAYS[0] || differed < 3, "{:?}", n.two_cores_lines());
}

/// The DSP posts records without a body to the MCU, half the ring at a time; the MCU looks for its interrupt's request,
/// which it takes away, and moves the ring's tail to the head.
fn its_mail_finds_the_mcu(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| {
        m.lit(9, 1 << 10) // the mail, in the third group
            .lit(12, CTSI + 0x100)
            .lit(4, at.api + 2 * (D2M_HEAD - API));
        mcu(m, at, 40, &|m| {
            m.op(0xE1DC_60B0) // LDRH r6, [r12]
                .op(0xE116_0009) // TST r6, r9
                .b(0x0A, "turn")
                .op(0xE1CC_90B0) // STRH r9, [r12]
                .op(0xE1D4_60B0) // LDRH r6, [r4]
                .op(0xE1C4_60B2) // STRH r6, [r4, #2]
                .op(0xE287_7001) // ADD r7, r7, #1
                .op(0xE582_700C); // STR r7, [r2, #12]
        });
    };
    let mut p = Vec::new();
    // 42 records with nothing behind their headers (3 words each), then one with 2 bytes and 40 such: the ring's 250
    put(&mut p, D2M + 126 + 2, 2);
    let top = CODE + p.len() as u32;
    for head in [126, 0] {
        work(&mut p, 90);
        add_one(&mut p, 0x2000);
        put(&mut p, D2M_HEAD, head);
    }
    p.extend_from_slice(&far(top));
    let (n, s) = same(way, &|| build(&code, &p), &[5_003, 60_009]);
    let at = places(&n).scratch;
    let met = support::ram(&n, at + 12, 4);
    assert!(met[3] > 8 && own(&n, 0x2000) > 8, "{met:?} of {}", own(&n, 0x2000));
    out(&s, 60_009);
}

/// The MCU reads and writes a bank while the DSP holds it, and the DSP counts there: it comes home for each.
fn a_bank_it_holds_brings_it_home(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| {
        m.lit(9, at.bank.0 + 2 * IN_BANK);
        mcu(m, at, 250, &|m| {
            m.op(0xE1D9_60B0) // LDRH r6, [r9]
                .op(0xE088_8006) // ADD r8, r8, r6
                .op(0xE582_8008) // STR r8, [r2, #8]
                .op(0xE1C9_50B2); // STRH r5, [r9, #2]
        });
    };
    let bank = places(&build(&|m, at| mcu(m, at, 1, &|_| {}), &looped(&|p| work(p, 1))))
        .bank
        .1
        + IN_BANK;
    let p = looped(&|p| {
        work(p, 21);
        add_one(p, bank);
        copy(p, bank + 1, 0x2020);
    });
    let (n, s) = same(way, &|| build(&code, &p), &[2_001, 40_009]);
    assert!(own(&n, bank) > 8, "it counted in the bank: {}", own(&n, bank));
    assert!(s.homes[6] > 1, "the MCU at its memory: {s:?}");
}

/// The MCU puts the die the DSP runs from into its identifier mode and back.
fn the_flash_it_runs_from_brings_it_home(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| {
        m.lit(9, support::facts("rh20-0901").flash_base)
            .op(0xE3A0_70FF) // MOV r7, #0xFF: read the array
            .op(0xE3A0_4070); // MOV r4, #0x70: read the status
        mcu(m, at, 250, &|m| {
            m.op(0xE1C9_40B0) // STRH r4, [r9]
                .op(0xE1C9_70B0); // STRH r7, [r9]
        });
    };
    let (n, s) = same(way, &|| build(&code, &looped(&turn)), &[2_001, 40_009]);
    assert!(own(&n, 0x2000) > 4, "it ran: {}", own(&n, 0x2000));
    assert!(s.homes[6] > 1, "the MCU at its flash: {s:?}");
}

/// Each bus error its core goes on from is said by the machine in its step: where the DSP was out, it came home before.
fn its_bus_errors_are_said_in_their_step(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| mcu(m, at, 57, &meets);
    let p = looped(&|p| {
        work(p, 90);
        bus_error(p);
        turn(p);
    });
    let (n, s) = same(way, &|| build(&code, &p), &[60_009]);
    let met = &n.fab().dsp_fabric().expect("the one fabric").bus_errors;
    assert!(met.len() == 1 && met[0].1 > 4, "{met:?}");
    assert!(s.homes[4] > 0, "{s:?}");
}

/// An instruction a later core's manual has another for, which its core was told to go on at (`Switch::DspReadsOn`): the
/// machine says so once, in its step, and the DSP comes home for it each turn.
fn a_later_core_s_form_is_said_in_its_step(way: &[&str]) {
    let code = |m: &mut Asm, at: Places| mcu(m, at, 57, &meets);
    let p = looped(&|p| {
        work(p, 90);
        later_form(p);
        turn(p);
    });
    let make = || {
        let mut n = build(&code, &p);
        assert!(n.set_switch(Switch::DspReadsOn(true)));
        n
    };
    let (n, s) = same(way, &make, &[60_009]);
    assert_eq!(n.fab().dsp_fabric().expect("the one fabric").read_on.len(), 1);
    assert!(s.homes[4] > 1, "{s:?}");
}

/// Its processor core goes, and all it held with it, after any number of its calls on the line: while it is made, before
/// anything of a start or of a set-back has come, between two points put by, as it comes home. The phone goes on as its
/// steps alone would, the DSP at home for good.
#[test]
fn its_core_may_go_at_any_time() {
    let meet = |m: &mut Asm, at: Places| {
        mcu(m, at, 57, &|m| {
            meets(m);
            m.op(0xE1CB_54B4); // STRH r5, [r11, #0x44]
        });
    };
    let at_frames = || sounding(build(&meet, &at_the_codec(&turn)));
    let at_all_times = || build(&meet, &looped(&turn));
    let makes: [&dyn Fn() -> UppNode; 2] = [&at_all_times, &at_frames];
    let ways: [&[&str]; 3] = [
        &[TWO_CORES, OUT, STAY, SHORT[0], SHORT[1]],
        &[TWO_CORES, OUT, STAY, SHORT[0], SHORT[1], "two-cores.random.5"],
        &[TWO_CORES, OUT, STAY, NEAR[0], NEAR[1], "two-cores.home.29"],
    ];
    const POINTS: [u64; 2] = [20_003, 60_009];
    // the runs in which it went while the DSP was out, and those that went on from a point put by
    let (mut lost, mut held, mut runs) = (0, 0, 0);
    for make in makes {
        let mut slow = make();
        let want = POINTS.map(|p| (walk(&mut slow, p), state(&mut slow)));
        // each of the first calls, then ever further apart
        let mut calls = 1;
        while calls < 60_000 {
            let goes = format!("{GOES}{calls}");
            let way = [&[goes.as_str()], ways[runs % ways.len()]].concat();
            let mut n = switched(make(), &way);
            for (p, (lines, sections)) in POINTS.iter().zip(&want) {
                assert_eq!(*lines, run(&mut n, *p), "{way:?}: the lines at step {p}");
                for (w, g) in sections.iter().zip(state(&mut n)) {
                    let did = n.two_cores_lines();
                    assert!(*w == g, "{way:?}: section {} differs at step {p}: {did:?}", w.0);
                }
            }
            let s = n.two_cores_stats();
            assert!(s.late == 0 && s.homes[LOST] < 2, "{way:?}: {:?}", n.two_cores_lines());
            lost += s.homes[LOST];
            held += u64::from(s.held > 0);
            runs += 1;
            calls += 1 + calls / 7;
        }
    }
    assert!(lost > 40 && held > 10, "{runs} runs, {lost} lost, {held} held");
}

/// Others take its processor core while it is out: it comes home, and stays there for a while; where they have it from the
/// first it never goes.
#[test]
#[allow(clippy::disallowed_methods, reason = "the test is the host here")]
fn it_comes_home_from_a_core_others_take() {
    let code = |m: &mut Asm, at: Places| mcu(m, at, 57, &meets);
    let make = || build(&code, &looped(&turn));
    let points = |from: u64| (from..from + 16).map(|i| i * 26_003).collect::<Vec<u64>>();
    // it asks for the second node now and then, which is made on a thread: as long as that takes on a busy host
    let way = ["line.shared.3", TWO_CORES, OUT, SHORT[0], SHORT[1]];
    let (mut slow, mut fast, mut at) = (Box::new(make()), switched(make(), &way), 1);
    while fast.two_cores_stats().outs == 0 {
        assert!(at < 20_000, "{:?}", fast.two_cores_lines());
        beside(&way, &mut slow, &mut fast, &[at * 26_003]);
        std::thread::sleep(std::time::Duration::from_millis(1));
        at += 1;
    }
    beside(&way, &mut slow, &mut fast, &points(at));
    let s = fast.two_cores_stats();
    assert!(s.homes[BUSY] == 1 && s.outs == 1, "{:?}", fast.two_cores_lines());
    assert_eq!(s.late, 0, "{:?}", fast.two_cores_lines());
    let (_, s) = alike(
        &["line.shared.1", TWO_CORES, OUT, SHORT[0], SHORT[1]],
        &make,
        &points(1),
    );
    assert_eq!(s.outs, 0, "{s:?}");
}

/// The MCU at work and the DSP too, for the tests below.
fn at_work() -> UppNode {
    build(&|m, at| mcu(m, at, 57, &meets), &looped(&turn))
}

/// A save settles the node first: with the DSP out every section is refused.
#[test]
fn a_save_finds_it_at_home() {
    let mut n = switched(at_work(), WAYS[0]);
    let mut step = 0;
    while n.two_cores_stats().outs == n.two_cores_stats().homes.iter().sum::<u64>() {
        step += 500;
        assert!(step < 60_000, "it never went out: {:?}", n.two_cores_lines());
        run(&mut n, step);
    }
    let all: Vec<String> = n.sections().iter().map(|d| d.name.to_string()).collect();
    for name in &all {
        assert!(support::try_section(&mut n, name).is_err(), "{name}");
    }
    n.settle();
    assert!(all.iter().all(|name| support::try_section(&mut n, name).is_ok()));
}

/// A host that lends no processor core, as a page without shared memory: the switch changes nothing.
#[test]
fn without_a_core_of_the_host_s_it_stays_home() {
    let accel = Accel::default();
    let make = || build_on(&accel, &|m, at| mcu(m, at, 57, &meets), &looped(&turn), &options(false));
    let (n, s) = alike(&[TWO_CORES, OUT, STAY], &make, &[5_003, 40_009]);
    assert_eq!(s.outs, 0, "{:?}", n.two_cores_lines());
    assert!(own(&n, 0x2000) > 4, "it ran: {}", own(&n, 0x2000));
    assert_eq!(away_ms(&n), (0, None));
}

/// The MCU at work, and the DSP with much to do.
fn busy() -> UppNode {
    build(
        &|m, at| mcu(m, at, 57, &meets),
        &looped(&|p| {
            turn(p);
            dense(p, 20_000);
        }),
    )
}

/// Work stays at home until it has lasted twice five milliseconds, where they are asked for, and goes out after them.
#[test]
fn it_goes_out_once_it_has_been_at_work_for_a_while() {
    let ways = [TWO_CORES, TURNS, "two-cores.after.5"];
    let ms = |n: u64| n * 26_000;
    let (n, s) = alike(&ways, &busy, &[ms(3), ms(9)]);
    assert_eq!(s.outs, 0, "{:?}", n.two_cores_lines());
    let (n, s) = alike(&ways, &busy, &[ms(9), ms(13)]);
    assert_eq!(s.outs, 1, "{:?}", n.two_cores_lines());
    let out = s.steps_out;
    assert!((ms(2)..ms(3)).contains(&out), "{out} steps out");
}

/// Work with a third of an instruction a step stays at home however long it lasts, and goes out where it needs to last
/// no time.
#[test]
fn it_stays_home_with_little_to_do() {
    let (n, s) = alike(&[TWO_CORES, TURNS, "two-cores.after.5"], &at_work, &[26_000 * 30]);
    assert_eq!(s.outs, 0, "{:?}", n.two_cores_lines());
    let (n, s) = alike(&[TWO_CORES, TURNS, "two-cores.after.0"], &at_work, &[26_000 * 30]);
    assert!(s.outs > 0, "{:?}", n.two_cores_lines());
}

/// How often the time on the second core is listed, and what it is.
fn away_ms(n: &UppNode) -> (usize, Option<Inspection>) {
    let mut all = Vec::new();
    n.inspectors(&mut all);
    let listed: Vec<_> = all.iter().filter(|i| i.name == names::SECOND_CORE).collect();
    (
        listed.len(),
        n.inspect(support::facts("rh20-0901").dsp_agent, names::SECOND_CORE),
    )
}

/// Once it went out the time it ran there is told, in the phone's milliseconds.
#[test]
fn the_time_on_the_second_core_is_listed_once_it_went_out() {
    let mut n = switched(at_work(), WAYS[0]);
    assert_eq!(away_ms(&n), (0, None));
    run(&mut n, 60_009);
    n.settle();
    let s = n.two_cores_stats();
    let ms = s.steps_out * 1000 / 26_000_000;
    assert!(ms > 0, "{s:?}");
    assert_eq!(
        away_ms(&n),
        (1, Some(Inspection::Counters(vec![(names::SECOND_CORE_MS, ms)])))
    );
}

/// A node alone on its board doesn't ask the apps for it, and one whose switch is off never lets the DSP out.
#[test]
fn a_phone_of_one_node_is_as_it_was() {
    let mut n = at_work();
    assert!(n.app_speed_switches().is_empty());
    run(&mut n, 20_009);
    assert_eq!(n.two_cores_stats().outs, 0);
    assert!(n.two_cores_lines().is_empty());
}
