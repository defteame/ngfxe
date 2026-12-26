// SPDX-License-Identifier: MPL-2.0

//! Tests that translated blocks run exactly as interpreted, by kind of program, budget and executor.
//! `NGFXE_XLAT_SYNTH_CASE=k` runs case `k` alone (see `case` for the knobs).

use super::*;

#[test]
fn programs_translate_as_the_interpreter_runs_them() {
    let t = run(0x7810_5EED, 400, Shape::default());
    check(&t);
    assert!(t.translated_steps > 10_000, "too little ran translated: {t:?}");
}

#[test]
fn critical_sections_and_interrupts_translate_exactly() {
    let t = run(
        0x7810_1A7E,
        300,
        Shape {
            soft_dual: false,
            nesting: true,
            intm_sections: true,
            coverage: false,
            xcc_after: false,
        },
    );
    check(&t);
}

#[test]
fn soft_dual_packets_translate_exactly() {
    let t = run(
        0x7810_50F7,
        300,
        Shape {
            soft_dual: true,
            nesting: false,
            intm_sections: false,
            coverage: false,
            xcc_after: false,
        },
    );
    check(&t);
}

/// The other paired execute-conditionally head (0x9F, the delta register's `L3-XCC-9F`) among the items
/// (`Shape::xcc_after`): the front end leaves its bundles to the interpreter (`ngfxe_xlat_c55x::front::XCC_9F`), whose
/// verdict then enters the next block as a standalone `XCC`'s does.
#[test]
fn the_9f_execute_conditionally_translates_exactly_around_its_pairs() {
    let t = run(
        0x7810_9F25,
        300,
        Shape {
            soft_dual: false,
            nesting: false,
            intm_sections: false,
            coverage: false,
            xcc_after: true,
        },
    );
    check(&t);
    assert!(t.blocks > 0, "{t:?}");
}

/// The shape of the bundle kinds' programs: the generator's kinds with the coverage's (`Shape::coverage`).
const KINDS_SHAPE: Shape = Shape {
    soft_dual: false,
    nesting: true,
    intm_sections: false,
    coverage: true,
    xcc_after: false,
};

/// The bundle kinds' cases: plain, through the instruction cache (in memory that waits, so a return's loop context
/// matters to the next bundle's fetch), and with ports in cycles.
fn kinds_cases() -> [Tally; 3] {
    WAITS.set(true);
    let cached = run_away_wire(0x7812_C0FD, 300, KINDS_SHAPE, Extra::None, true, None, 600, false, true);
    WAITS.set(false);
    let t = [
        run(0x7812_C0FE, 400, KINDS_SHAPE),
        cached,
        run_with(0x7812_C0FF, 200, KINDS_SHAPE, Extra::Ports, true),
    ];
    for x in &t {
        check(x);
    }
    t
}

/// The bundle kinds the front end takes: single repeats from CSR (`RPTADD`, `RPTSUB`), a standalone `XCC` before a
/// block repeat's last bundle, `PSH src, Smem || mmap()` of an MMR, and the generator's bit-reversed circular pointers,
/// shifts past 23, `MPYMK`/`MACMK` and returns. The listed rows must be among the blocks'.
#[test]
fn the_frontends_kinds_translate_exactly() {
    let with = kinds_cases();
    let rows: std::collections::BTreeSet<&str> = with
        .iter()
        .flat_map(|t| t.rows.iter())
        .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
        .collect();
    for want in [
        "MPYMK",
        "MACMK",
        "RPTADD CSR, {S}",
        "RPTADD CSR, {k}",
        "RPTSUB",
        "BSET {S}, {M}",
        "BCLR {S}, {M}",
        "BNOT {S}, {M}",
    ] {
        assert!(
            rows.iter().any(|r| r.starts_with(want)),
            "no block held {want}: {rows:?}"
        );
    }
}

/// Side exits followed (`dispatch::DispatchOptions::follow_sides`): with every case chained ([`CHAINS`]), a guard that
/// fails at a bundle's start (a page register's, a loop's budget check, the step's crossing in a single repeat's I/O)
/// goes on to the variant the entry record holds for the state there. Some side exits must be followed; without the
/// option none are.
#[test]
fn side_exits_followed_translate_exactly() {
    CHAINS.with(|c| c.set(true));
    let mut all = Tally::default();
    for (seed, cases, io, cyc, shape) in [
        (0x7822_5100u64, 200u32, Extra::Pages, false, Shape::default()),
        (0x7822_5101, 200, Extra::Pages, true, Shape::default()),
        (0x7822_5102, 160, Extra::Loops, false, Shape::default()),
        (0x7822_5103, 160, Extra::Loops, true, Shape::default()),
        (0x7822_5104, 160, Extra::Ports, true, KINDS_SHAPE),
    ] {
        let t = run_away_wire(seed, cases, shape, io, cyc, None, 1_500, false, false);
        check(&t);
        all.translated_steps += t.translated_steps;
        all.side_follows += t.side_follows;
        all.cases += t.cases;
    }
    CHAINS.with(|c| c.set(false));
    println!(
        "xlat_synth side exits followed: {} cases, {} steps run translated, {} side exits followed",
        all.cases, all.translated_steps, all.side_follows
    );
    assert!(all.translated_steps > 100_000, "too little ran translated: {all:?}");
    assert!(all.side_follows > 40, "too few side exits followed: {all:?}");
}

#[test]
fn port_accesses_translate_exactly() {
    let t = run_io(0x7810_10A5, 400, Shape::default(), Extra::Ports);
    check(&t);
    assert!(
        t.ports > 1_000 && t.ports_translated > 300,
        "too few port accesses: {t:?}"
    );
}

#[test]
fn budgets_in_cycles_translate_exactly() {
    // run-ahead's budget unit: every bundle a block runs must start before its budget's cycle, as in the interpreter
    let t = run_with(0x7810_C1C5, 400, Shape::default(), Extra::None, true);
    check(&t);
    let p = run_with(0x7810_C1C6, 200, Shape::default(), Extra::Ports, true);
    check(&p);
    assert!(t.translated_steps > 10_000, "too little ran translated: {t:?}");
}

/// The page registers' loads and stores (DPH, MDP05, MDP67) and SP's: the stores of MDP05 and MDP67 among the blocks'
/// rows.
#[test]
fn page_registers_and_sp_translate_exactly() {
    let t = run_io(0x7810_9A6E, 400, Shape::default(), Extra::Pages);
    check(&t);
    assert!(t.translated_steps > 5_000, "too little ran translated: {t:?}");
    let rows: std::collections::BTreeSet<&str> = t
        .rows
        .iter()
        .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
        .collect();
    for want in ["MOV MDP05, {M}", "MOV MDP67, {M}"] {
        assert!(rows.contains(want), "no block held {want}: {rows:?}");
    }
}

/// Loops and flags over the safe executor: loops of many iterations over pointers near the MMRs, a slow range and the
/// code; flags written and read in runs under every D-unit mode; the bundle kinds with I/O in single repeats.
#[test]
fn loops_and_flags_translate_exactly() {
    let mut all = Tally::default();
    for (seed, cases, io, cyc, cache, shape) in [
        (0x7810_D130u64, 200u32, Extra::None, false, false, Shape::default()),
        (0x7810_D131, 160, Extra::Loops, false, false, Shape::default()),
        (0x7810_D132, 160, Extra::Loops, true, false, Shape::default()),
        (0x7810_D133, 160, Extra::Flags, false, false, Shape::default()),
        (0x7810_D134, 120, Extra::Flags, true, true, Shape::default()),
        (0x7810_D135, 120, Extra::Loops, true, true, Shape::default()),
        // the bundle kinds with ports: I/O in single repeats (`Inst::Cross` in every iteration)
        (0x7810_D136, 160, Extra::Ports, true, false, KINDS_SHAPE),
    ] {
        let steps = if cache { 600 } else { 1_500 };
        let t = run_away_wire(seed, cases, shape, io, cyc, None, steps, false, cache);
        check(&t);
        all.translated_steps += t.translated_steps;
        all.cases += t.cases;
    }
    assert!(all.translated_steps > 100_000, "too little ran translated: {all:?}");
}

/// The desktop executor, its code arena off, packed or sealed by case, over plain programs, loops, flags and the bundle
/// kinds with ports.
#[test]
fn the_desktop_executors_levers_translate_exactly() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let only: Option<u32> = std::env::var("NGFXE_XLAT_SYNTH_CASE").ok().and_then(|v| v.parse().ok());
    let mut t = Tally::default();
    for (seed, cases, io, cyc, cache, shape) in [
        (0x7810_D140u64, 120u32, Extra::None, false, false, Shape::default()),
        (0x7810_D141, 120, Extra::Loops, true, false, Shape::default()),
        (0x7810_D142, 100, Extra::Flags, false, false, Shape::default()),
        (0x7810_D143, 80, Extra::Loops, true, true, Shape::default()),
        (0x7810_D144, 80, Extra::None, true, true, Shape::default()),
        // the bundle kinds with ports: I/O in single repeats, the crossing's trampoline among the block's calls
        (0x7810_D145, 100, Extra::Ports, true, false, KINDS_SHAPE),
    ] {
        for k in 0..cases {
            if only.is_some_and(|o| o != k) {
                continue;
            }
            let exec = Native::new(NativeOptions {
                log_writes: true,
                arena: match (k >> 5) & 3 {
                    0 => ngfxe_xlat_native::CodeArena::Off,
                    2 => ngfxe_xlat_native::CodeArena::Sealed,
                    _ => ngfxe_xlat_native::CodeArena::Packed,
                },
                ..NativeOptions::default()
            })
            .unwrap();
            let steps = if cache { 600 } else { 1_500 };
            one_case_over::<Ram64K, _>(
                seed, k, shape, true, steps, io, cyc, None, false, None, cache, exec, &mut t,
            );
        }
    }
    println!(
        "xlat_synth the desktop executor's levers: {} cases, {} steps, {} run translated in {} block runs; {} mismatches",
        t.cases,
        t.steps,
        t.translated_steps,
        t.blocks,
        t.mismatches.len()
    );
    check(&t);
    assert!(t.translated_steps > 50_000, "too little ran translated: {t:?}");
}

/// Chains through a subroutine's returns on the desktop executor, blocks linked in every case ([`CHAINS`]): the loops
/// of [`call_main`] take chains into and out of every block, the first one made among them. These cases fail if the
/// cache's first variant is referenced by the bits 0, the frame's "none".
#[test]
fn chains_through_a_subroutines_returns_translate_exactly() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    CHAINS.with(|c| c.set(true));
    let only: Option<u32> = std::env::var("NGFXE_XLAT_SYNTH_CASE").ok().and_then(|v| v.parse().ok());
    let mut t = Tally::default();
    for (seed, cases, cyc, cache) in [
        (0x7820_C150u64, 160u32, false, false),
        (0x7820_C151, 160, true, false),
        (0x7820_C152, 80, true, true),
    ] {
        for k in 0..cases {
            if only.is_some_and(|o| o != k) {
                continue;
            }
            let exec = Native::new(NativeOptions {
                log_writes: true,
                ..NativeOptions::default()
            })
            .unwrap();
            let steps = if cache { 1_000 } else { 2_000 };
            one_case_over::<Ram64K, _>(
                seed,
                k,
                Shape::default(),
                k % 2 == 0,
                steps,
                Extra::Calls,
                cyc,
                None,
                false,
                None,
                cache,
                exec,
                &mut t,
            );
        }
    }
    CHAINS.with(|c| c.set(false));
    println!(
        "xlat_synth chains through a subroutine's returns: {} cases, {} steps, {} run translated in {} block runs, {} blocks gone on to in the blocks' code ({} by the run loop's lookup); {} mismatches",
        t.cases,
        t.steps,
        t.translated_steps,
        t.blocks,
        t.hops,
        t.lookups,
        t.mismatches.len()
    );
    check(&t);
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
    assert!(t.lookups > 1_000, "too few of the run loop's lookups: {t:?}");
}

/// A block dropped as useless (it left at its first bundle in most of its runs) takes with it only the links in the
/// code into it: on the desktop executor, blocks linked in every case ([`CHAINS`]), the cases' loops drop such blocks
/// among linked ones, and the links' generation moves far less often than blocks are dropped (each drop moved it once,
/// and the dispatcher followed and set every link again).
#[test]
fn a_useless_blocks_drop_keeps_the_other_links_in_the_code() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    CHAINS.with(|c| c.set(true));
    let mut t = Tally::default();
    for (seed, cases, io, cyc) in [
        (0x7823_D000u64, 120u32, Extra::Pages, true),
        (0x7823_D001, 120, Extra::Loops, true),
        (0x7823_D002, 120, Extra::Calls, false),
    ] {
        for k in 0..cases {
            let exec = Native::new(NativeOptions {
                log_writes: true,
                ..NativeOptions::default()
            })
            .unwrap();
            one_case_over::<Ram64K, _>(
                seed,
                k,
                Shape::default(),
                k % 2 == 0,
                2_000,
                io,
                cyc,
                None,
                false,
                None,
                false,
                exec,
                &mut t,
            );
        }
    }
    CHAINS.with(|c| c.set(false));
    println!(
        "xlat_synth a useless block's drop: {} cases, {} steps run translated, {} blocks gone on to in the blocks' code; \
         {} blocks dropped as useless, the links' generation moved {} times; {} mismatches",
        t.cases,
        t.translated_steps,
        t.hops,
        t.useless,
        t.generations,
        t.mismatches.len()
    );
    check(&t);
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
    assert!(t.useless > 0, "no block dropped as useless: {t:?}");
    assert!(
        t.generations < t.useless,
        "the links' generation moved at each useless block's drop: {t:?}"
    );
}

/// A subroutine that calls another twice, under each stack configuration: blocks take the calls and returns of the two with two
/// stacks (the fast return's through RETA and CFCT, with the ones its calls saved), and leave the 32-bit stack's to the
/// interpreter. Then with the inner routine writing another return address over the saved one, which a block that followed the
/// call must notice.
#[test]
fn nested_calls_return_under_every_stack_configuration() {
    use ngfxe_cpu_c55x::StackMode::{DualFast, DualSlow, Single32};
    let code = synth::CODE;
    // the outer routine at +20h, the inner one at +40h
    let call = |at: u32, to: u32| {
        let l = to.wrapping_sub(at + 3) as u16;
        [0x08, (l >> 8) as u8, l as u8]
    };
    for stack in [DualFast, DualSlow, Single32] {
        let mut whole = 0;
        for spoiled in [false, true] {
            let (mut a, mut b, mut ba, mut bb) = loop_case(1);
            let mut put = |at: u32, bytes: &[u8]| {
                for bus in [&mut ba, &mut bb] {
                    let p = (code + at) as usize;
                    bus.ram[p..p + bytes.len()].copy_from_slice(bytes);
                }
            };
            // main: ADD #1, AC0; CALL outer; ADD #2, AC0; NOP; B main
            put(0, &[0x40, 0x10]);
            put(2, &call(2, 0x20));
            put(5, &[0x40, 0x20, 0x20, 0x4A, 0x76]);
            // outer: ADD #1, AC0; CALL inner; CALL inner; ADD #4, AC0; RET
            put(0x20, &[0x40, 0x10]);
            put(0x22, &call(0x22, 0x40));
            put(0x25, &call(0x25, 0x40));
            put(0x28, &[0x40, 0x40, 0x48, 0x04]);
            // inner: ADD #8, AC0, or MOV #k16, *SP(0) (the return address saved last, main's +7 or outer's +28h); RET
            let other = (code + if stack == DualFast { 7 } else { 0x28 }) as u16;
            let store = [0xFB, 0, (other >> 8) as u8, other as u8];
            put(0x40, if spoiled { &store } else { &[0x40, 0x80, 0x20, 0x20] });
            put(0x44, &[0x48, 0x04]);
            for c in [&mut a, &mut b] {
                let r = c.regs_mut();
                (r.stack, r.sph, r.sp, r.ssp) = (stack, 0, 0x7000, 0x7400);
                assert!(c.set_mode(ngfxe_cpu_c55x::Mode::Cpl, true));
            }
            let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
                Safe::new(),
                DispatchOptions {
                    hot: 1,
                    ..DispatchOptions::default()
                },
            );
            let translated = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 600).unwrap();
            println!("{stack:?}, spoiled {spoiled}: {translated} of 600 bundles in blocks");
            whole += u64::from(!spoiled) * translated;
        }
        // 14 bundles a round, 6 of them calls and returns
        if stack == Single32 {
            assert!(whole < 450, "{stack:?}: {whole} bundles in blocks");
        } else {
            assert!(whole > 560, "{stack:?}: {whole} bundles in blocks");
        }
    }
}

/// A step back by the whole circular buffer leaves the pointer, in a block as in the core (L3-CIRC-STEP); one word less
/// moves it, one word more is beyond the rule and stops.
#[test]
fn a_step_of_the_whole_circular_buffer_runs_in_a_block() {
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    // ASUB T0, AR4; ADD T0, AC0; B back
    let at = synth::CODE as usize;
    let code = [0x14, 0x40, 0xC2, 0x24, 0x40, 0x4A, 0x79];
    for bus in [&mut ba, &mut bb] {
        bus.ram[at..at + code.len()].copy_from_slice(&code);
    }
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        (r.bk[1], r.ar[4], r.t[0]) = (41, 7, 41);
        assert!(c.set_mode(ngfxe_cpu_c55x::Mode::arlc(4), true));
    }
    let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
        Safe::new(),
        DispatchOptions {
            hot: 1,
            ..DispatchOptions::default()
        },
    );
    let translated = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(translated > 280, "{translated} of 300 bundles in blocks");
    assert_eq!(a.regs().ar[4], 7);
    for c in [&mut a, &mut b] {
        c.regs_mut().t[0] = 40;
    }
    let translated = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(translated > 280, "{translated} of 300 bundles in blocks");
}

/// Lead3 uses BSA plus an unmoved circular pointer even for an empty buffer or an index past its end (L3-CIRC-INDEX).
#[test]
fn an_unmoved_circular_pointer_ignores_the_buffer_size_but_checks_the_sum() {
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    // MOV *AR2, T0; ADD T0, AC0; B back
    let at = synth::CODE as usize;
    let code = [0xA4, 0x41, 0x24, 0x40, 0x4A, 0x7A];
    for bus in [&mut ba, &mut bb] {
        bus.ram[at..at + code.len()].copy_from_slice(&code);
    }
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        (r.bk[0], r.bsa[1], r.ar[2], r.mdp05) = (0, 0x3000, 0x120, 0);
        assert!(c.set_mode(ngfxe_cpu_c55x::Mode::arlc(2), true));
    }
    let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
        Safe::new(),
        DispatchOptions {
            hot: 1,
            ..DispatchOptions::default()
        },
    );
    let translated = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(translated > 280, "{translated} of 300 bundles in blocks");
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        (r.bk[0], r.ar[2]) = (8, 0x12F);
    }
    let translated = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(translated > 280, "{translated} of 300 bundles in blocks");
    // BSA + AR2 now exceeds FFFFh. Even an already translated loop must stop on this read.
    for c in [&mut a, &mut b] {
        c.regs_mut().ar[2] = 0xD000;
    }
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 1).unwrap();
    assert!(a.stopped().is_some() && b.stopped().is_some());
}

/// A control transfer with a local repeat still active must stop even when the routine lies outside that loop.
#[test]
fn calls_and_returns_stop_during_a_local_repeat() {
    use ngfxe_cpu_c55x::StackMode::{DualFast, DualSlow};
    for stack in [DualFast, DualSlow] {
        for instruction in [&[0x08, 0x00, 0x1D][..], &[0x48, 0x04][..], &[0x48, 0x05][..]] {
            let (mut a, mut b, mut ba, mut bb) = loop_case(1);
            let at = synth::CODE as usize;
            for bus in [&mut ba, &mut bb] {
                bus.ram[at..at + instruction.len()].copy_from_slice(instruction);
                // A clean return context on the stacks, so a bad RETI cannot be caught by the restore check.
                for sp in [0x7000, 0x7400] {
                    bus.ram[sp * 2..sp * 2 + 12].fill(0);
                }
            }
            for c in [&mut a, &mut b] {
                let r = c.regs_mut();
                (r.stack, r.sph, r.sp, r.ssp) = (stack, 0, 0x7000, 0x7400);
                (r.loop_ctx, r.rsa[0], r.rea[0], r.brc[0]) = (3, synth::CODE + 0x40, synth::CODE + 0x44, 2);
                r.flow.brc_seen = r.brc;
                (r.sp_init, r.ssp_init) = (true, true);
                (r.reta, r.cfct) = (synth::CODE + 0x20, 0);
            }
            let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
                Safe::new(),
                DispatchOptions {
                    hot: 1,
                    min_start: 1,
                    ..DispatchOptions::default()
                },
            );
            let offered = xl.try_run(&mut b, &mut bb, 64, None);
            assert!(offered.is_err(), "{stack:?} {instruction:?}: {offered:?}");
            assert_eq!(a.step(&mut ba), b.step(&mut bb));
            let stop = a.stopped().expect("the interpreter stops at the first instruction");
            assert_eq!(stop.pc, synth::CODE);
            assert!(matches!(stop.stop, ngfxe_cpu_c55x::Stop::Invalid(reason) if reason.contains("local repeat")));
            assert_eq!(b.stopped(), Some(stop));
            assert_eq!(a.regs(), b.regs());
            assert_eq!(a.cycles(), b.cycles());
            assert!(ba.ram == bb.ram);
        }
    }
}
