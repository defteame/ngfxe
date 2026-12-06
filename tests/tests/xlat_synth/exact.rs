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
        },
    );
    check(&t);
}

/// The shape of the bundle kinds' programs: the generator's kinds with the coverage's (`Shape::coverage`).
const KINDS_SHAPE: Shape = Shape {
    soft_dual: false,
    nesting: true,
    intm_sections: false,
    coverage: true,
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

#[test]
fn page_registers_and_sp_translate_exactly() {
    let t = run_io(0x7810_9A6E, 400, Shape::default(), Extra::Pages);
    check(&t);
    assert!(t.translated_steps > 5_000, "too little ran translated: {t:?}");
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
