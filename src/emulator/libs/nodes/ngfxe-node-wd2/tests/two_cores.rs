// SPDX-License-Identifier: MPL-2.0

//! The DSP on a processor core of its own (`ngfxe_node_wd2`'s `beside`) against the machine's own steps, on programs made
//! here ([`support::two`]): every section's bytes are the same at each of several points, wherever the second node is set
//! back and however far it runs ahead. The programs do what a first guess gets wrong: words of the API RAM and of the
//! SDRAM the MCU moves under the DSP, a register both write, mail, an interrupt.

mod support;

use std::cell::Cell;

use support::mcu;
use support::two::*;

use ngfxe_emu_core::surface::Switch;
use ngfxe_emu_core::{Node, PhoneIo};
use ngfxe_ip_lead3::pcm;
use ngfxe_ip_upp::ctsi::{self, dsp, iidr_off, tdma};
use ngfxe_ip_upp::{coder, mfi};
use ngfxe_ip_wd2::{sdma, sysctl};
use ngfxe_node_wd2::dsp_views::{LARGE_RAM, MCU_WINDOW_AT};
use ngfxe_node_wd2::levers::{APP, TWO_CORES};
use ngfxe_node_wd2::map::SDMA_BASE;
use ngfxe_node_wd2::{TwoCoresStats, Wd2Node, Wd2Options, wiring};
use ngfxe_pmic_uem::uemek;
use ngfxe_xlat_c55x::cache::{ProfileEntry, parse_profiles, profile_bytes};
use ngfxe_xlat_c55x::phone_profile::{entries_of, phone_profile_bytes, phone_profile_parts};

/// The blocks' first ports: the 2G body's CTSI, coder and MFI.
const CTSI0: u32 = 0x8000;
const CODER: u32 = 0x8180;
const MFI: u32 = 0x8480;
/// The codec interface's microphone words (`UIFCTDB`), as the DSP's port.
const MIC: u32 = 0x821B;
/// A CTSI register both cores have (`CTSIGUBRSR`), its byte offset.
const BOTH: u32 = 0x44;
/// The API RAM's words the MCU writes and the DSP writes: as the MCU's bytes and as the DSP's words.
const API_MCU: u32 = 0x0C10_0700;
const API: u32 = 0x6380;
const API_DSP: u32 = API + 4;
/// Two words of the SDRAM: the MCU's, which the DSP reads, and the DSP's.
const SDRAM: u32 = 0x0A10_0100;

/// Its processor core gone, in [`TwoCoresStats::homes`].
const LOST: usize = 11;

/// It is out wherever it can be, idle or not; by turns on the machine's own thread; on a core of its own, whatever that
/// costs here.
const OUT: &str = "two-cores.idle";
const TURNS: &str = "two-cores.turns";
const STAY: &str = "two-cores.stay";
/// Set back wherever it can be: after each read, at each step's top and after its run there.
const EVERY_PLACE: &str = "two-cores.back.1";

/// A reach and kept points so short that a set-back costs little: what the second node ran ahead is run again.
const SHORT: [&str; 2] = ["two-cores.lead.100", "two-cores.every.30"];
const NEAR: [&str; 2] = ["two-cores.lead.3000", "two-cores.every.500"];
const NEARER: [&str; 2] = ["two-cores.lead.3000", "two-cores.every.300"];

/// The ways in groups, each a test of its own ([`in_every_group`]), for a way is two nodes with a die each: by turns; the
/// second node set back at every place; at places chosen by chance, taken home again and again, and with a short reach;
/// on a thread of its own; there with memory of its own, over a line; and with its translator begun anew at each kept
/// point that finds a block made, by turns and on a core of its own. The first by turns, on a thread and over a line runs
/// as far ahead as the apps let it; where the DSP runs in blocks, which it makes again after each set-back, fewer.
const GROUPS: [&[&[&str]]; 7] = [
    &[&[TWO_CORES, OUT, TURNS]],
    &[&[TWO_CORES, OUT, TURNS, EVERY_PLACE, SHORT[0], SHORT[1]]],
    &[
        &[TWO_CORES, OUT, TURNS, "two-cores.random.7", NEAR[0], NEAR[1]],
        &[TWO_CORES, OUT, TURNS, "two-cores.home.5", NEAR[0], NEAR[1]],
        &[TWO_CORES, OUT, TURNS, SHORT[0], SHORT[1]],
        &[TWO_CORES, OUT, TURNS, "two-cores.random.41", NEAR[0], NEAR[1], BLOCKS],
    ],
    &[
        &[TWO_CORES, OUT, STAY],
        &[TWO_CORES, OUT, STAY, "two-cores.random.5", NEAR[0], NEAR[1]],
        &[TWO_CORES, OUT, STAY, "two-cores.home.29", NEAR[0], NEAR[1], BLOCKS],
        &[TWO_CORES, OUT, STAY, "two-cores.back.31", NEAR[0], NEAR[1], BLOCKS],
    ],
    &[
        &[LINE, TWO_CORES, OUT, STAY],
        &[LINE, TWO_CORES, OUT, STAY, "two-cores.random.5", NEAR[0], NEAR[1]],
        &[
            LINE,
            TWO_CORES,
            OUT,
            STAY,
            "two-cores.home.29",
            NEAR[0],
            NEAR[1],
            BLOCKS,
        ],
    ],
    &[&[
        TWO_CORES,
        OUT,
        TURNS,
        "two-cores.places.1",
        "two-cores.every.3000",
        BLOCKS,
    ]],
    &[
        &[
            TWO_CORES,
            OUT,
            STAY,
            "two-cores.places.1",
            "two-cores.back.31",
            NEAR[0],
            NEAR[1],
            BLOCKS,
        ],
        &[
            LINE,
            TWO_CORES,
            OUT,
            STAY,
            "two-cores.places.1",
            "two-cores.random.41",
            NEAR[0],
            NEAR[1],
            BLOCKS,
        ],
    ],
];

/// `$test` over each of [`GROUPS`], in a module of its name.
macro_rules! in_every_group {
    ($($test:ident)*) => { $(
        mod $test {
            #[test]
            fn by_turns() {
                super::$test(super::GROUPS[0]);
            }
            #[test]
            fn set_back_at_every_place() {
                super::$test(super::GROUPS[1]);
            }
            #[test]
            fn set_back_now_and_then() {
                super::$test(super::GROUPS[2]);
            }
            #[test]
            fn on_a_thread() {
                super::$test(super::GROUPS[3]);
            }
            #[test]
            fn on_a_line() {
                super::$test(super::GROUPS[4]);
            }
            #[test]
            fn with_its_translator_begun_anew() {
                super::$test(super::GROUPS[5]);
            }
            #[test]
            fn with_its_translator_begun_anew_there() {
                super::$test(super::GROUPS[6]);
            }
        }
    )* };
}

in_every_group! {
    both_find_what_the_steps_give_them
    both_find_it_beside_a_waiting_mcu
    a_frame_wakes_it_there
    a_frame_ends_as_it_acknowledges_the_last
    a_sound_the_host_gives_late_is_heard
    a_live_microphone_is_heard
    a_copy_finds_what_the_dsp_wrote
    its_mail_finds_the_mcu
    its_mail_is_polled_for
    its_mail_is_waited_for
    its_mail_is_found_in_the_ring
    a_time_it_sets_is_met
    its_bus_errors_are_said_in_their_step
    a_later_core_s_form_is_said_in_its_step
    its_ports_wait_as_the_bridge_is_set
    its_serial_port_goes_along
}

/// The MCU with Timer1 every `period` counts, met as `how`; each turn it writes a word of the SDRAM and one of the API
/// RAM, reads and sums one the DSP writes, and where `both` it writes the register both have, some turns of the DSP's
/// later: that write has the second node take all as it stands.
fn mcu_meets(period: u32, turns: u32, how: Meets, both: bool) -> Vec<u32> {
    at_the_timer_and(period, turns, how, |m| {
        m.op(0xE285_5001) // ADD r5, r5, #1
            .lit(4, SDRAM)
            .op(0xE584_5000) // STR r5, [r4]
            .lit(4, API_MCU)
            .op(0xE1C4_50B0) // STRH r5, [r4]
            .op(0xE1D4_60B8) // LDRH r6, [r4, #8]
            .op(0xE088_8006) // ADD r8, r8, r6
            .op(0xE582_8008); // STR r8, [r2, #8]
        if both {
            m.op(0xE3A0_30FF) // MOV r3, #255
                .label("later")
                .op(0xE253_3001) // SUBS r3, r3, #1
                .b(0x1A, "later")
                .lit(4, CTSI + BOTH)
                .op(0xE1C4_50B0); // STRH r5, [r4]
        }
    })
}

/// A turn of the DSP's: its own work, then what the MCU writes copied into its memory from `0x3020` on, counts the MCU
/// reads, and quiet ports.
fn turn(p: &mut Vec<u8>) {
    work(p, 21);
    add_one(p, 0x3000);
    copy(p, API, 0x3020);
    add_one(p, API_DSP);
    work(p, 3);
    copy(p, dsp_word(SDRAM), 0x3021);
    add_one(p, dsp_word(SDRAM + 0x40));
    from_port(p, CTSI0 + BOTH / 2, 0x3022);
    for (k, port) in (0u32..).zip([
        MFI + mfi::RXSR / 2,
        CODER + coder::CR / 2,
        CTSI0 + dsp::dsp_imcr(4) / 2,
        CTSI0 + iidr_off(4) / 2,
        CTSI0 + tdma::FTC / 2,
    ]) {
        from_port(p, port, 0x3030 + k);
        work(p, 1);
    }
    port16(p, MFI + mfi::tx::TXSR / 2, 0x1234);
    port16(p, CTSI0 + dsp::DSTR / 2, 0x0055);
}

/// The node of `make` against its steps in each of `ways`, one after another: the same at each of `points`, the host doing
/// `deeds`. Nothing that had waited came out otherwise, and `see` takes the node and what the DSP did on its own core.
fn in_each_way(
    ways: &[&[&str]],
    make: &dyn Fn() -> Wd2Node,
    points: &[u64],
    deeds: &[Deed<'_>],
    see: &dyn Fn(&Wd2Node, &TwoCoresStats),
) {
    for &way in ways {
        let [n] = same_doing(make, [way], points, deeds);
        let s = n.two_cores_stats();
        assert_eq!(s.late, 0, "{way:?}: {:?}", n.two_cores_lines());
        see(&n, &s);
    }
}

/// The DSP was out for a quarter of the first `steps` steps at least, also where it is taken home again and again.
fn out(s: &TwoCoresStats, steps: u64) {
    assert!(s.steps_out * 4 > steps, "{s:?}");
}

/// The two meeting in every way, beside an MCU at work.
fn both_find_what_the_steps_give_them(ways: &[&[&str]]) {
    both_find(ways, &mcu_meets(4_001, 30, Meets::Taken, false), false);
}

/// ... and beside one that waits for its timer; here both write the register both have.
fn both_find_it_beside_a_waiting_mcu(ways: &[&[&str]]) {
    both_find(ways, &mcu_meets(3_001, 57, Meets::Waited, true), true);
}

fn both_find(ways: &[&[&str]], code: &[u32], both: bool) {
    let make = || interrupted_at(code, 0x1000, 0x1100, &turn);
    for way in ways {
        // hardly a turn of the DSP's without a set-back; on a core of its own that hangs on who is first
        let near = [&NEARER, *way].concat();
        let sure = way.contains(&TURNS);
        // set back at each step's top it takes the API RAM as it stands there: no write of the MCU's falls into a step it
        // has begun (0 of 23, where by turns each one does), so none sets it back; the forced ones are counted instead
        let each = way.contains(&EVERY_PLACE);
        in_each_way(&[&near], &make, &[2_001, 20_003, 60_009], &[], &|_, s| {
            out(s, 60_009);
            assert!(s.batches > 40 && s.accesses > s.eager.iter().sum::<u64>(), "{s:?}");
            assert!(!sure || s.backs[2] > 0, "the SDRAM: {s:?}");
            assert!(!sure || each || s.backs[1] > 0, "the API RAM: {s:?}");
            assert!(!each || s.backs[6] * 10 > s.steps_out * 9, "at every place: {s:?}");
            let met = s.backs[10] > 0;
            assert!(met == both || both && !sure, "the register both have: {s:?}");
        });
    }
}

/// Its processor core goes, and all it held with it, after any number of its calls on the line: while it is made, before
/// anything of a start or of a set-back has come, between two points put by, as it comes home. The phone goes on as its
/// steps alone would, the DSP at home for good.
#[test]
fn its_core_may_go_at_any_time() {
    let taken = mcu_meets(4_001, 30, Meets::Taken, false);
    let waited = mcu_meets(3_001, 57, Meets::Waited, true);
    let ways: [&[&str]; 4] = [
        &[TWO_CORES, OUT, STAY, SHORT[0], SHORT[1]],
        &[TWO_CORES, OUT, STAY, SHORT[0], SHORT[1], "two-cores.random.5"],
        &[TWO_CORES, OUT, STAY, NEAR[0], NEAR[1], "two-cores.home.29"],
        &[TWO_CORES, OUT, STAY, SHORT[0], SHORT[1], "two-cores.random.41", BLOCKS],
    ];
    // the runs in which it went while the DSP was out, and those that went on from a point put by
    let (mut lost, mut held, mut runs) = (0, 0, 0);
    for code in [&taken, &waited] {
        let make = || interrupted_at(code, 0x1000, 0x1100, &turn);
        // each of the first calls, then ever further apart
        let mut calls = 1;
        while calls < 60_000 {
            let goes: Vec<String> = (0..4)
                .map(|_| {
                    let name = format!("{GOES}{calls}");
                    calls += 1 + calls / 7;
                    name
                })
                .collect();
            let names: Vec<Vec<&str>> = (goes.iter().zip(ways))
                .map(|(g, way)| [&[g.as_str()], way].concat())
                .collect();
            let all: [&[&str]; 4] = std::array::from_fn(|i| &names[i][..]);
            for n in same_doing(&make, all, &[20_003, 60_009], &[]) {
                let s = n.two_cores_stats();
                assert!(s.late == 0 && s.homes[LOST] < 2, "{:?}", n.two_cores_lines());
                lost += s.homes[LOST];
                held += u64::from(s.held > 0);
                runs += 1;
            }
        }
    }
    assert!(lost > 40 && held > 10, "{runs} runs, {lost} lost, {held} held");
}

/// An instruction a later core's manual has another for, which its core was told to go on at (`Switch::DspReadsOn`): the
/// machine says so once, after its step, and the DSP comes home for it each turn. Told nothing, the core stops there.
fn a_later_core_s_form_is_said_in_its_step(ways: &[&[&str]]) {
    const UNTIL: u64 = 60_009;
    let mut p = Vec::new();
    work(&mut p, 90);
    let at = later_form(&mut p);
    turn(&mut p);
    p.extend_from_slice(&far(CODE));
    let build = || stacked(build(&mcu_meets(4_001, 30, Meets::Taken, false), &p), CODE);
    let make = || {
        let mut n = build();
        assert!(n.set_switch(Switch::DspReadsOn(true)));
        n
    };
    let told = |n: &mut Wd2Node| -> Vec<(u64, String)> {
        let lines = said(n, UNTIL);
        lines
            .into_iter()
            .filter(|(_, l)| l.contains("R2-LATER-FORMS"))
            .collect()
    };
    let mut slow = make();
    let want = told(&mut slow);
    assert!(own(&slow, 0x3000) > 40, "{}", own(&slow, 0x3000));
    let place = format!("lead3     dsp goes on at {at:06X}h after ");
    assert!(matches!(&want[..], [(_, l)] if l.starts_with(&place)), "{want:?}");
    let end = state(&mut slow);
    for &way in ways {
        let mut n = switched(make(), way);
        assert_eq!(told(&mut n), want, "{way:?}");
        assert!(state(&mut n) == end, "{way:?}");
        let s = n.two_cores_stats();
        assert!(s.outs > 0 && s.homes[4] > 1 && s.late == 0, "{way:?}: {s:?}");
    }
    let mut n = build();
    let stop = run_to_stop(&mut n, UNTIL).expect("it stops");
    assert!(own(&n, 0x3000) == 0 && stop.contains("R2-LATER-FORMS"), "{stop}");
}

/// Each bus error its core goes on from is counted once by the machine, the first eight a line after their step: where
/// the DSP was out, it came home before the step, which the machine takes.
fn its_bus_errors_are_said_in_their_step(ways: &[&[&str]]) {
    const UNTIL: u64 = 60_009;
    let mut p = Vec::new();
    work(&mut p, 90);
    let at = bus_error(&mut p);
    turn(&mut p);
    p.extend_from_slice(&far(CODE));
    let make = || stacked(build(&mcu_meets(4_001, 30, Meets::Taken, false), &p), CODE);
    let errors = |n: &mut Wd2Node| -> Vec<(u64, String)> {
        let lines = said(n, UNTIL);
        lines.into_iter().filter(|(_, l)| l.contains("bus error")).collect()
    };
    let mut slow = make();
    let want = errors(&mut slow);
    let met = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().bus_errors.clone();
    let (turns, counted) = (u64::from(own(&slow, 0x3000)), met(&slow));
    assert!(
        turns > 40 && matches!(counted[..], [(pc, n)] if pc == at && (turns..=turns + 1).contains(&n)),
        "{turns}: {counted:?}"
    );
    assert_eq!(want.len(), 8, "{want:?}");
    let place = format!("lead3     dsp bus error at {at:06X}h after ");
    assert!(
        want.iter().all(|(_, l)| l.starts_with(&place) && l.contains("MMR 03h")),
        "{want:?}"
    );
    let end = state(&mut slow);
    for &way in ways {
        let mut n = switched(make(), way);
        assert_eq!((errors(&mut n), met(&n)), (want.clone(), counted.clone()), "{way:?}");
        assert!(state(&mut n) == end, "{way:?}");
        let s = n.two_cores_stats();
        assert!(s.outs > 0 && s.homes[4] > 0 && s.late == 0, "{way:?}: {s:?}");
    }
}

/// The DSP waiting for the codec's frames in its `IDLE`.
fn a_frame_wakes_it_there(ways: &[&[&str]]) {
    let code = mcu_meets(4_001, 30, Meets::Waited, false);
    let make = || sounding(&code, &at_the_codec_with(CODE, 300, &turn));
    in_each_way(ways, &make, &[2_001, 40 * FRAME_STEPS + 7], &[], &|n, s| {
        out(s, 40 * FRAME_STEPS);
        assert!(own(n, FRAMES) > 30, "{}", own(n, FRAMES));
    });
}

/// ... its acknowledge of each moving a cycle a frame over the end of the next (`ngfxe_cpu_c55x::LineFall`).
fn a_frame_ends_as_it_acknowledges_the_last(ways: &[&[&str]]) {
    let (code, cycles) = (mcu_meets(4_001, 30, Meets::Waited, false), frame_cycles());
    let make = || sounding(&code, &at_the_codec_with(CODE, cycles as u32 - 90, &|_| {}));
    in_each_way(ways, &make, &[2_001, 120 * FRAME_STEPS + 7], &[], &|n, _| {
        let (frames, delay) = (own(n, FRAMES), csr(n));
        assert!(
            frames > 60 && delay > cycles,
            "{frames} frames of 120, CSR {delay} of {cycles}"
        );
    });
}

/// The word the DSP leaves the first of the microphone's words it reads in.
const HEARD: u32 = 0x3040;

/// A DSP that reads five of the microphone's words at each frame.
fn hears() -> Wd2Node {
    let code = mcu_meets(4_001, 30, Meets::Waited, false);
    let reads = |p: &mut Vec<u8>| {
        for k in 0..5 {
            from_port(p, MIC, HEARD + k);
            add_one(p, 0x3000);
        }
    };
    let mut n = sounding(&code, &at_the_codec_with(CODE, 300, &reads));
    n.fab_mut().d.uem.uemek_mut().unwrap().reg[uemek::CODEC_REG] |= uemek::CODEC_MIC;
    n
}

/// The host gives the microphone its sound.
fn gives(n: &mut Wd2Node) {
    let sound: Vec<i16> = (1..900).map(|k| k * 31).collect();
    n.fab_mut().d.mic.load_looped(&sound, 7);
}

const HEARD_AT: [u64; 2] = [2_001, 60 * FRAME_STEPS + 7];
const GIVEN: [Deed<'_>; 1] = [(20 * FRAME_STEPS + 1_234, &gives)];

/// ... while the DSP is out there: it hears that sound from the frame on in which the machine's steps do.
fn a_sound_the_host_gives_late_is_heard(ways: &[&[&str]]) {
    let met = Cell::new(0);
    for way in ways {
        // only one taken home again and again may be there when the sound is given
        let there = !way.iter().any(|x| x.starts_with("two-cores.home"));
        in_each_way(&[way], &hears, &HEARD_AT, &GIVEN, &|n, s| {
            out(s, HEARD_AT[1]);
            assert!(s.backs[11] > 0 || !there, "{way:?}: {s:?}");
            assert!(own(n, HEARD) != 0);
            met.set(met.get() + s.backs[11]);
        });
    }
    assert!(
        met.get() > 0,
        "the sound came while the DSP was out in none of the ways"
    );
}

/// Not told of it, it hears nothing, and the comparison sees that.
#[test]
#[should_panic(expected = "differs at step")]
fn a_sound_kept_from_it_is_seen() {
    let way: [&[&str]; 1] = [&[TWO_CORES, OUT, TURNS, "two-cores.deaf"]];
    let _ = same_doing(&hears, way, &HEARD_AT, &GIVEN);
}

/// Pushes `n` samples of a live microphone, from `from` on, each `64` more, where `target` are to be queued.
fn push(from: i16, n: i16, target: u64) -> impl Fn(&mut Wd2Node) {
    move |node| {
        let samples: Vec<i16> = (from..from + n).map(|s| s * 64).collect();
        assert!(node.mic_push(0, &samples, target));
    }
}

/// Turns a live microphone on or off.
fn live(on: bool) -> impl Fn(&mut Wd2Node) {
    move |node| assert!(node.set_mic_live(0, on))
}

const CALLED_AT: [u64; 4] = [
    2_001,
    18 * FRAME_STEPS + 1_513,
    33 * FRAME_STEPS + 2_757,
    60 * FRAME_STEPS + 7,
];

/// A live microphone in a call: allowed in the middle of it and taken away before its end, pushed unevenly and in the
/// middle of a frame, once so late that its queue ran dry, once so much that the oldest samples go; the host gives the
/// built-in sound meanwhile, which is heard once the live one is gone.
fn call(see: &dyn Fn(&[Deed<'_>])) {
    see(&[
        (15_000, &live(true)),
        (15_000, &push(300, 12, 12)),
        (24_111, &push(312, 3, 12)),
        (24_500, &push(315, 1, 12)),
        (37_003, &push(316, 9, 12)),
        // dry from about step 96,000 on
        (101_009, &gives),
        (126_007, &push(330, 5, 12)),
        (131_000, &push(335, 40, 12)),
        (166_001, &live(false)),
    ]);
}

/// ... is heard in every frame as the machine's steps hear it, and the DSP is out all the while.
fn a_live_microphone_is_heard(ways: &[&[&str]]) {
    call(&|deeds| {
        for way in ways {
            let taken_home = way.iter().any(|x| x.starts_with("two-cores.home"));
            in_each_way(&[way], &hears, &CALLED_AT, deeds, &|n, s| {
                assert!(own(n, HEARD) != 0);
                assert!(taken_home || s.ears == 8, "each change is told: {way:?}: {s:?}");
                // live for 151,001 of its 195,007 steps
                assert!(taken_home || s.steps_out > 180_000, "{way:?}: {s:?}");
                assert!(s.steps_out > 60_000, "{way:?}: {s:?}");
            });
        }
    });
}

/// A push that comes while more is queued than twice what the second node may have taken changes nothing for it: it is
/// told and not set back. Its lead is 130,000 steps, 40 samples; a host queues 480.
#[test]
fn a_push_in_time_sets_nothing_back() {
    let deeds: [Deed<'_>; 6] = [
        (15_000, &live(true)),
        (15_000, &push(300, 100, 100)),
        (24_111, &push(400, 3, 100)),
        (24_500, &push(403, 1, 100)),
        (57_003, &push(404, 9, 100)),
        (81_001, &push(413, 30, 100)),
    ];
    for way in [&[TWO_CORES, OUT, TURNS][..], &[LINE, TWO_CORES, OUT, STAY]] {
        in_each_way(&[way], &hears, &[2_001, 30 * FRAME_STEPS + 7], &deeds, &|_, s| {
            assert!(s.ears == 6 && s.backs[11] == 1, "{way:?}: {s:?}");
        });
    }
}

/// The DSP runs 40 samples ahead: a push that changes the sound 55 samples on is within twice that and sets it back,
/// and one that runs 20 ahead goes on.
#[test]
fn it_runs_forty_samples_ahead() {
    let deeds: [Deed<'_>; 3] = [
        (15_000, &live(true)),
        (15_000, &push(300, 60, 60)),
        (30_003, &push(360, 30, 90)),
    ];
    for (lead, backs) in [(None, 2), (Some("two-cores.lead.65000"), 1)] {
        let way: Vec<&str> = [TWO_CORES, OUT, TURNS].into_iter().chain(lead).collect();
        in_each_way(&[&way], &hears, &[2_001, 40 * FRAME_STEPS + 7], &deeds, &|_, s| {
            assert!(s.ears == 3 && s.backs[11] == backs, "{way:?}: {s:?}");
        });
    }
}

/// Not told of it, it goes on with the sound it had, and the comparison sees that.
#[test]
#[should_panic(expected = "differs at step")]
fn a_live_microphone_kept_from_it_is_seen() {
    call(&|deeds| {
        let way: [&[&str]; 1] = [&[TWO_CORES, OUT, TURNS, "two-cores.deaf"]];
        let _ = same_doing(&hears, way, &CALLED_AT, deeds);
    });
}

/// The counts of its instructions there and at home are its core's own: taken home now and then it does nearly all there,
/// and one then kept at home for nothing shows.
#[test]
fn one_kept_at_home_for_nothing_shows() {
    let code = mcu_meets(4_001, 30, Meets::Waited, false);
    let make = || sounding(&code, &at_the_codec_with(CODE, 300, &turn));
    let share = |way: &[&str]| {
        let [n] = same_doing(&make, [way], &[40 * FRAME_STEPS + 7], &[]);
        let s = n.two_cores_stats();
        assert!(s.outs > 4, "taken home and out again: {way:?}: {s:?}");
        let [there, here] = s.insns;
        100 * there / (there + here)
    };
    let free = share(&[TWO_CORES, OUT, TURNS, "two-cores.home.50"]);
    let kept = share(&[TWO_CORES, OUT, TURNS, "two-cores.home.50", "two-cores.park.9000"]);
    assert!(free >= 90 && kept < 80, "{free} % free, {kept} % kept");
}

/// The apps turn it on where nothing else is set. On a host that lends no processor core the DSP stays at home, though it
/// has work enough to go out, and the bytes are those with the switch off.
#[test]
fn the_apps_have_it_on() {
    let mut p = Vec::new();
    work(&mut p, 40);
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(CODE));
    let code = at_the_timer(4_001, 57, Meets::Taken);
    let ways = [(false, false), (true, false), (true, true)];
    let [off, on, turns] = ways.map(|(on, turns)| {
        let mut n = build_on(&code, &p, None, &Wd2Options::default(), None);
        assert!(APP.contains(&TWO_CORES));
        for name in APP {
            assert!(n.set_speed(name, on || name != TWO_CORES), "{name}");
        }
        assert!(!turns || n.set_speed(TURNS, true));
        run(&mut n, 60_007);
        (n.two_cores_stats().outs, state(&mut n))
    });
    assert!(off.0 == 0 && on.0 == 0 && turns.0 > 0, "{} {} {}", off.0, on.0, turns.0);
    assert!(off.1 == on.1 && on.1 == turns.1, "the bytes differ");
}

/// A save settles the node first: with the DSP out every section is refused. The machine's audit saves at each skip it
/// checks, without that: under it the DSP is home and stays there, and goes out again after it.
#[test]
fn a_save_finds_it_at_home() {
    let mut p = Vec::new();
    work(&mut p, 40);
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(CODE));
    let make = || build(&at_the_timer(4_001, 57, Meets::Taken), &p);
    let (mut one, mut two) = (make(), make());
    for name in [TWO_CORES, OUT, TURNS] {
        assert!(two.set_speed(name, true), "{name}");
    }
    let mut step = 0;
    while two.two_cores_stats().outs == two.two_cores_stats().homes.iter().sum::<u64>() {
        step += 500;
        assert!(step < 60_000, "it never went out: {:?}", two.two_cores_lines());
        run(&mut two, step);
    }
    let sections = two.sections().len();
    for k in 0..sections {
        let why = section(&mut two, k).unwrap_err();
        assert!(why.contains("the DSP is out"), "section {k}: {why}");
    }
    two.settle();
    assert!((0..sections).all(|k| section(&mut two, k).is_ok()));
    let mut outs = Vec::new();
    for whole in [false, true, false] {
        step += 20_000;
        two.keep_whole(whole);
        run(&mut one, step);
        run(&mut two, step);
        outs.push(two.two_cores_stats().outs);
        assert!(!whole || (0..sections).all(|k| section(&mut two, k).is_ok()));
        // the first stop leaves it out, for the audit to bring home
        assert!(outs.len() == 1 || state(&mut one) == state(&mut two), "at {step}");
    }
    assert!(outs[0] > 1 && outs[1] == outs[0] && outs[2] > outs[1], "{outs:?}");
}

/// How often the DSP slept and woke is for the report alone: a node loaded with another's state counts from nothing, and
/// from there on every section's bytes are the same.
#[test]
fn how_often_it_slept_is_nothing_to_the_phone() {
    let code = mcu_meets(4_001, 30, Meets::Waited, false);
    let make = || sounding(&code, &at_the_codec_with(CODE, 300, &turn));
    let (mut one, mut two) = (make(), make());
    run(&mut one, 20 * FRAME_STEPS + 7);
    mcu::restore(&mut two, &mcu::state(&mut one));
    let [before, none] = [&one, &two].map(slept);
    assert!(
        before[0] > 10 && before[1] > 10 && none == [0; 3],
        "{before:?} {none:?}"
    );
    for until in [21 * FRAME_STEPS, 60 * FRAME_STEPS + 7] {
        run(&mut one, until);
        run(&mut two, until);
        assert!(state(&mut one) == state(&mut two), "at {until}");
    }
    let [all, since] = [&one, &two].map(slept);
    assert!(since[0] > 30, "{since:?}");
    assert_eq!(all, [0, 1, 2].map(|k| before[k] + since[k]), "each counts what it saw");
}

/// The copy engine takes words the DSP counts in, of the API RAM and of its large RAM, into the SDRAM: each as it stands
/// in that step.
fn a_copy_finds_what_the_dsp_wrote(ways: &[&[&str]]) {
    /// Counted in, from the start of the large RAM's part the MCU has too.
    const COUNTED: u32 = 0x4000;
    const TAKEN: u32 = 0x0A00_3000;
    let code = at_the_timer_and(9_001, 57, Meets::Waited, |m| {
        m.lit(0, sysctl::BASE)
            .lit(1, wiring::SDMA_DIF_REQUEST) // the request that is always there
            .op(0xE580_1060) // STR r1, [r0, #MCR.OUTPUT]
            .lit(10, SDMA_BASE);
        for (from, to) in [(API_MCU, TAKEN), (0x0C03_0000 + COUNTED, TAKEN + 0x10)] {
            for (reg, v) in [
                (sdma::reg::SRCP, from + sdma::VIEW_OFFSET),
                (sdma::reg::SRCI, 2),
                (sdma::reg::SRCS, 0x10),
                (sdma::reg::DSTP, to),
                (sdma::reg::DSTI, 2),
                (sdma::reg::DSTS, 0x10),
                (sdma::reg::COUNT, 7),
                (sdma::reg::COMMAND, sdma::START),
            ] {
                m.lit(1, v).op(0xE58A_1000 | reg); // STR r1, [r10, #reg]
            }
        }
    });
    let counts = |p: &mut Vec<u8>| {
        work(p, 9);
        add_one(p, API_DSP);
        add_one(p, (LARGE_RAM + MCU_WINDOW_AT + COUNTED) / 2);
    };
    let make = || interrupted_at(&code, 0x1000, 0x1100, &counts);
    in_each_way(ways, &make, &[2_001, 40_003, 90_009], &[], &|n, s| {
        // each copy of the large RAM's has it home first, and there it stays for a pause
        assert!(s.homes[6] > 3 && s.outs > s.homes[6], "{s:?}");
        assert!(mcu::word(n, TAKEN + 8) != 0 && mcu::word(n, TAKEN + 0x10) != 0);
    });
}

/// A DSP that does nothing but read a port makes more records than the ring to its core holds while they wait for the
/// quiet window's end: the machine that waits for its next step makes room.
#[test]
fn more_reads_than_the_ring_holds() {
    let code = mcu_meets(10_001, 1, Meets::Waited, false);
    let mut p = Vec::new();
    over(&mut p, 4_000, |p| {
        for _ in 0..32 {
            port_read(p, CTSI0 + dsp::dsp_imcr(4) / 2);
        }
    });
    p.extend_from_slice(&far(CODE));
    let ways: [&[&str]; 2] = [&[TWO_CORES, OUT, STAY], &[LINE, TWO_CORES, OUT, STAY]];
    in_each_way(&ways, &|| build(&code, &p), &[2_001, 25_001], &[], &|_, s| {
        out(s, 25_001);
        assert!(s.accesses > 50_000, "{s:?}");
    });
}

/// Its accesses to ports hold it for the wait states its program set in the bridge, there as at home, in blocks too. It
/// sets them at home, some 30,000 steps apart, so it is out in between; an access made again there costs what it did.
fn its_ports_wait_as_the_bridge_is_set(ways: &[&[&str]]) {
    let code = mcu_meets(4_001, 30, Meets::Taken, false);
    let turns = |p: &mut Vec<u8>| {
        for cmr in [0xFF20, 0x01C0] {
            port16(p, 0, cmr);
            over(p, 4_000, |p| {
                from_port(p, MFI + mfi::RXSR / 2, 0x3020);
                port16(p, MFI + mfi::tx::TXSR / 2, 0x1234);
                copy(p, API, 0x3021);
                add_one(p, 0x3000);
            });
        }
    };
    let make = || interrupted_at(&code, 0x1000, 0x1100, &turns);
    in_each_way(ways, &make, &[2_001, 40_009, 150_001], &[], &|_, s| {
        assert!(s.homes[3] > 1 && s.steps_out > 20_000, "{s:?}");
    });
}

/// The second node's translator begins anew once it has taken its places, and so never holds many more: nothing of the
/// phone shows it, and the blocks are made again.
#[test]
fn a_full_translator_begins_anew() {
    let code = mcu_meets(9_001, 57, Meets::Waited, false);
    // loops one after the other: their blocks are made in turn
    let loops = |p: &mut Vec<u8>| {
        for k in 0..40 {
            work(p, 255);
            add_one(p, 0x3000 + k);
        }
    };
    let make = || interrupted_at(&code, 0x1000, 0x1100, &loops);
    let taken = |way: &[&str]| {
        let took = Cell::new([0; 2]);
        in_each_way(&[way], &make, &[100_003, 400_001], &[], &|_, s| took.set(s.places));
        took.get()
    };
    for way in [
        &[TWO_CORES, OUT, TURNS, "two-cores.every.500", BLOCKS][..],
        &[LINE, TWO_CORES, OUT, STAY, "two-cores.every.500", BLOCKS],
    ] {
        let [all, anew] = taken(way);
        assert!(
            all > 80 && anew == 0,
            "{way:?}: a block and its links for each loop: {all}, anew {anew}"
        );
        let half = format!("two-cores.places.{}", all / 2);
        let [most, anew] = taken(&[way, &[half.as_str()]].concat());
        assert!(anew > 1, "{way:?}: begun anew {anew} time(s) of {all} places");
        assert!(
            (all / 2..all * 3 / 4).contains(&most),
            "{way:?}: {most} of {all} places with room for {}",
            all / 2
        );
    }
}

/// The bytes the phone's firmware is known by in a file of blocks.
fn firmware(n: &Wd2Node) -> Vec<u8> {
    let m = &n.fab().mem;
    m.stores.bytes(m.banks[0].0)[..0x1_0000].to_vec()
}

/// The blocks the second node made are kept, and in the next session its translator makes them at their first meeting, where
/// a new one waits for 128. Whatever the list names, nothing of the phone shows it: the whole, a part of it, one of blocks
/// that are not there.
#[test]
fn it_is_told_of_the_blocks_it_made_before() {
    const SOON: u64 = 10_003;
    let code = mcu_meets(9_001, 57, Meets::Waited, false);
    // once through the loops is some 20,000 steps, and each turns less often than a new block waits for: by `SOON`, in the
    // first round, no block is made without a list
    let loops = |p: &mut Vec<u8>| {
        for k in 0..40 {
            work(p, 30);
            add_one(p, 0x3000 + k);
        }
    };
    let make = || interrupted_at(&code, 0x1000, 0x1100, &loops);
    for way in [
        &[TWO_CORES, OUT, TURNS, NEAR[0], NEAR[1], BLOCKS][..],
        &[TWO_CORES, OUT, STAY, NEAR[0], NEAR[1], BLOCKS],
        &[LINE, TWO_CORES, OUT, STAY, NEAR[0], NEAR[1], BLOCKS],
    ] {
        let session = |list: Option<&[u8]>, points: &[u64]| {
            let left = Cell::new(([0; 2], Vec::new()));
            let with = || {
                let mut n = make();
                assert!(list.is_none_or(|l| n.warm_xlat(l)));
                n
            };
            in_each_way(&[way], &with, points, &[], &|n, s| {
                left.set((s.blocks, n.xlat_profile().unwrap()));
            });
            left.take()
        };
        let parts = |file: &[u8]| phone_profile_parts::<3>(file, &firmware(&make())).unwrap();
        let ([told, made], kept) = session(None, &[SOON, 200_003]);
        let [dsp, mcu, second] = parts(&kept);
        assert!(told == 0 && made > 40, "{way:?}: told {told}, made {made}");
        assert_eq!(u64::from(entries_of(&second)), made, "{way:?}: each kept once");
        let ([told, soon], _) = session(None, &[SOON]);
        assert_eq!([told, soon], [0; 2], "{way:?}: none without the list");

        let ([told, again], after) = session(Some(&kept), &[SOON]);
        assert_eq!(told, made, "{way:?}: the whole list");
        assert!(again > 5, "{way:?}: {again} of {made} at the first meeting");
        let [_, _, after] = parts(&after);
        assert!(entries_of(&after) >= entries_of(&second), "{way:?}: none lost");

        let known = parse_profiles(&second).unwrap();
        let list = |blocks: &[ProfileEntry]| {
            let parts = [dsp.clone(), mcu.clone(), profile_bytes(blocks)];
            phone_profile_bytes(&firmware(&make()), &parts)
        };
        let half = &known[..known.len() / 2];
        let elsewhere = |by: u32| -> Vec<ProfileEntry> {
            let moved = |e: &ProfileEntry| ProfileEntry {
                pc: e.pc ^ by,
                ..e.clone()
            };
            known.iter().map(moved).collect()
        };
        // half; each a byte off, within a bundle; each far from the program
        for blocks in [half, &elsewhere(1), &elsewhere(0x4000)] {
            let ([told, _], _) = session(Some(&list(blocks)), &[SOON, 60_009]);
            assert_eq!(told, blocks.len() as u64, "{way:?}");
        }
        // a damaged file is none
        let mut bad = kept.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(!make().warm_xlat(&bad));
    }
}

/// Mail to the MCU, its interrupt taken in the step it comes in.
fn its_mail_finds_the_mcu(ways: &[&[&str]]) {
    mail(ways, Some(Meets::Taken));
}

/// ... masked, and its source read until it is there.
fn its_mail_is_polled_for(ways: &[&[&str]]) {
    mail(ways, Some(Meets::Polled));
}

/// ... waited for.
fn its_mail_is_waited_for(ways: &[&[&str]]) {
    mail(ways, Some(Meets::Waited));
}

/// ... and with no interrupt at all: the MCU reads the ring's head each turn.
fn its_mail_is_found_in_the_ring(ways: &[&[&str]]) {
    mail(ways, None);
}

fn mail(ways: &[&[&str]], how: Option<Meets>) {
    let code = at_the_mail(20, how);
    in_each_way(ways, &|| build(&code, &posts(30)), &[2_001, 30_001], &[], &|_, s| {
        out(s, 30_001);
        assert!(s.eager[3] > 16, "{how:?}: {s:?}");
    });
}

/// The MCU's own timer in the CTSI goes out with the DSP as it stands then. Each round the MCU sets its match near, gives
/// the DSP a word that sets it back, sets the match far off a while later and leaves the blocks alone until Timer1's next
/// zero. The DSP sets times in the timing engine, each a while from now, and looks whether they came. The machine's quiet
/// window must end at one of them, though a match long moved away is nearer on the DSP's own node.
fn a_time_it_sets_is_met(ways: &[&[&str]]) {
    /// Counts of the MCU's timer to its near match, and until it moves it: 12,000 and 6,000 steps.
    const NEAR: u32 = 15;
    const MOVED: u32 = 8;
    /// Quarter bits from now, 4,800 steps, and where the DSP leaves the sources it finds and counts its rounds.
    const AHEAD: u32 = 200;
    const CAME: u32 = 0x3050;
    const ROUNDS: u32 = 0x3060;
    let code = at_the_timer_and(20_001, 1, Meets::Waited, |m| {
        m.lit(4, CTSI + ctsi::MTCR)
            .lit(10, API_MCU)
            .op(0xE3A0_6000) // MOV r6, #0
            .op(0xE144_60B2) // STRH r6, [r4, #MTPLR - MTCR]
            .op(0xE1D4_50B0) // LDRH r5, [r4]
            .op(0xE285_6000 | NEAR) // ADD r6, r5, #NEAR
            .op(0xE1C4_60B2) // STRH r6, [r4, #MTITR - MTCR]
            .op(0xE1CA_60B0) // STRH r6, [r10]
            .label("near")
            .op(0xE1D4_60B0) // LDRH r6, [r4]
            .op(0xE046_6005) // SUB r6, r6, r5
            .op(0xE356_0000 | MOVED) // CMP r6, #MOVED
            .b(0xBA, "near") // BLT
            .op(0xE285_6901) // ADD r6, r5, #0x4000
            .op(0xE1C4_60B2)
            .op(0xE592_6024) // LDR r6, [r2, #0x24]
            .op(0xE286_6001) // ADD r6, r6, #1
            .op(0xE582_6024); // STR r6, [r2, #0x24]
    });
    let mut p = Vec::new();
    // no compare but the one, and frames of 5,000 quarter bits
    let compares = tdma::CHANNELS.iter().map(|c| u32::from(c.off));
    for off in compares.chain([tdma::FCITR, tdma::FC2ITR]) {
        port16(&mut p, CTSI0 + off / 2, 0xEA60);
    }
    port16(&mut p, CTSI0 + tdma::FTCLR / 2, 4_999);
    let top = CODE + p.len() as u32;
    copy(&mut p, API, 0x3020);
    time_from(&mut p, CTSI0 + tdma::FTC / 2, AHEAD, CTSI0 + tdma::FTCITR / 2);
    // 6,000 steps
    rest(&mut p, 36_000);
    from_port(&mut p, CTSI0 + iidr_off(6) / 2, CAME);
    port16(&mut p, CTSI0 + iidr_off(6) / 2, 1 << 10);
    add_one(&mut p, ROUNDS);
    p.extend_from_slice(&far(top));
    let make = || {
        let mut n = build(&code, &p);
        // the timer's first count comes with its first edge, not at the end of the divider's reset value
        let c = &mut n.fab_mut().d.ctsi;
        (c.mtplr, c.mtpcr) = (0, 0);
        n
    };
    in_each_way(ways, &make, &[2_001, 90_001], &[], &|n, s| {
        out(s, 90_001);
        // that time's source and no other, in more rounds than the MCU has matches to leave behind
        assert_eq!(own(n, CAME), 1 << 10);
        let (rounds, moved) = (own(n, ROUNDS), mcu::word(n, 0x0A00_1024));
        assert!(rounds > 10 && moved > 3, "{rounds} rounds, {moved} matches moved");
    });
}

/// A DSP that serves its own serial port as its program serves a Bluetooth headset's: at each frame of the codec
/// interface, whose clock it holds on, it reads the port's word that came and writes one to go out, the count of its
/// frames.
fn at_the_serial_port() -> Vec<u8> {
    let mut a = Vec::new();
    port16(&mut a, CTSI0 + dsp::DSPCCSR2 / 2, 0xC000);
    for v in [0x0029, 0x00E9, 0x00E8] {
        port16(&mut a, pcm::PORT + 2, v);
    }
    port16(&mut a, pcm::PORT + 1, 0);
    let rest = at_the_codec_with(CODE + a.len() as u32, 300, &|p| {
        from_port(p, pcm::PORT, HEARD);
        turn(p);
        to_port(p, FRAMES, pcm::PORT + 1);
    });
    a.extend(rest);
    a
}

/// Its own serial port runs on beside it, a frame for each of the codec interface's, and no access brings it home.
fn its_serial_port_goes_along(ways: &[&[&str]]) {
    let code = mcu_meets(4_001, 30, Meets::Waited, false);
    let make = || {
        let mut n = sounding(&code, &at_the_serial_port());
        n.fab_mut().d.ctsi.cc2 = 0; // the MCU gives the codec interface no clock meanwhile
        n
    };
    in_each_way(ways, &make, &[2_001, 40 * FRAME_STEPS + 7], &[], &|n, s| {
        out(s, 40 * FRAME_STEPS);
        assert_eq!(s.homes[3], 0, "for a port: {s:?}");
        let port = &n.fab().d.lle.as_deref().unwrap().pcm;
        let served = u64::from(own(n, FRAMES));
        assert!(
            port.frames > 38 && port.frames.abs_diff(served) < 2,
            "{} {served}",
            port.frames
        );
    });
}
