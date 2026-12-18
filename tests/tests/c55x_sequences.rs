// SPDX-License-Identifier: MPL-2.0

//! The differential over programs: the core (through [`CoreUnderTest`]) against the independent reference on random
//! short programs (nested block repeats, local loops, single and conditional repeats, parallel pairs, calls,
//! execute-conditionally in its three placements, the three stack configurations, a quarter of the programs in the
//! C54x-compatible mode) with maskable interrupts and NMI requested at random boundaries, in both page models, compared
//! at every boundary.
//!
//! The default programs cover the differential's list, as the drivers' [`Census`] counts it (nested repeats, the three
//! stack configurations, legal parallel and soft-dual pairs, the Lead3's under the delta register's `L3-SD-FAMILY`,
//! interrupts at random boundaries); they take interrupts where INTM and IER allow, never in the pre-2.2 INTM window
//! (no program sets INTM). Three shapes add the rest: interrupts everywhere (INTM open and every line enabled from the
//! start, a request one boundary in four, critical sections that set and clear INTM, a service routine that opens INTM
//! so interrupts nest), soft-dual packets in every pair slot (pairs under the Lead3; under revision 2, which has no
//! such form, both machines must refuse them alike), and the other paired execute-conditionally head (0x9F, the delta
//! register's `L3-XCC-9F`, a reading adopted from the firmware: both machines take it, so they agree by construction
//! and the firmware is its evidence).
//!
//! Seeded: the same programs on every host. The heavy runs are the long tier's (`--ignored`, sized by
//! [`ngfxe_c55x_kit::scale`]).
//!
//! [`Census`]: ngfxe_c55x_ref::diff::drivers::Census

#![allow(clippy::print_stdout)]

use ngfxe_c55x_kit::smoke::{self, Suite};
use ngfxe_c55x_kit::{CoreUnderTest, check, scale};
use ngfxe_c55x_ref::diff::drivers::{
    Census, Sequences, both_models, program_census, program_differential, program_differential_with,
};

#[test]
fn programs_smoke() {
    Suite::Programs.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn programs_heavy() {
    let rep = program_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_SEED ^ smoke::HEAVY,
        100_000 * scale(),
        8,
        200,
    );
    check("programs heavy", &rep);
}

#[test]
fn programs_interrupts_everywhere_smoke() {
    Suite::ProgramsInterrupts.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn programs_interrupts_everywhere_heavy() {
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_IRQ_SEED ^ smoke::HEAVY,
        20_000 * scale(),
        8,
        200,
        &Sequences::INTERRUPTS,
    );
    check("programs interrupts everywhere heavy", &rep);
}

#[test]
fn programs_soft_dual_smoke() {
    Suite::ProgramsSoftDual.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn programs_soft_dual_heavy() {
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_SOFT_DUAL_SEED ^ smoke::HEAVY,
        20_000 * scale(),
        8,
        200,
        &Sequences::SOFT_DUAL,
    );
    check("programs soft-dual heavy", &rep);
}

#[test]
fn programs_xcc_after_smoke() {
    Suite::ProgramsXccAfter.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn programs_xcc_after_heavy() {
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_XCC_AFTER_SEED ^ smoke::HEAVY,
        20_000 * scale(),
        8,
        200,
        &Sequences::XCC_AFTER,
    );
    check("programs xcc after heavy", &rep);
}

/// Prints a census.
fn print(what: &str, c: &Census) {
    println!(
        "{what}: {} programs (stack configurations {:?}, C54CM = 1 in {}), {} boundaries, {} with a request",
        c.programs, c.stack_modes, c.c54, c.boundaries, c.requested
    );
    println!("{what}: packets retired {:?}", c.packets);
    println!("{what}: flow rows retired {:?}", c.flow_rows);
    println!("{what}: boundaries inside {:?}", c.inside);
    println!(
        "{what}: taken {} maskable, {} NMI; by stack configuration {:?}; where {:?}",
        c.taken[0], c.taken[1], c.taken_by_stack, c.taken_in
    );
    println!("{what}: programs ended by a stop {:?}", c.stops);
}

/// The smoke programs exercise each item of the differential's list at least once, so a generator change that loses one
/// fails here. The interrupts-everywhere shape takes interrupts in every place, the pre-2.2 INTM window included, in
/// every stack configuration; the soft-dual shape retires packets under the Lead3 and ends its revision-2 programs as
/// an unknown head.
#[test]
fn programs_cover_the_differentials_list() {
    let d = program_census(
        &both_models(),
        smoke::PROGRAMS_SEED,
        smoke::PROGRAMS_COUNT,
        smoke::PROGRAMS_ITEMS,
        smoke::PROGRAMS_STEPS,
        &Sequences::DEFAULT,
    );
    print("default", &d);
    let n = |m: &std::collections::BTreeMap<&'static str, u64>, k: &str| m.get(k).copied().unwrap_or(0);
    // nested repeats: both loop levels, single and conditional repeats, the counters' loads
    for k in [
        "blockrepeat",
        "localrepeat",
        "repeat(k)",
        "while (cond && (RPTC < k8)) repeat",
        "BRC0 = k12",
        "BRC1 = k12",
    ] {
        assert!(n(&d.flow_rows, k) > 0, "default: no {k}");
    }
    assert!(
        n(&d.inside, "two block-repeat levels") > 0,
        "default: no nested loop ran"
    );
    // the three stack configurations, with interrupts taken in each
    assert!(d.stack_modes.iter().all(|p| *p > 0), "{:?}", d.stack_modes);
    assert!(d.taken_by_stack.iter().all(|t| *t > 0), "{:?}", d.taken_by_stack);
    // legal parallel pairs, the paired execute-conditionally and the Lead3's soft-dual packets
    assert!(
        n(&d.packets, "pair") > 0 && n(&d.packets, "xcc pair") > 0 && n(&d.packets, "soft-dual") > 0,
        "{:?}",
        d.packets
    );
    // interrupts at random boundaries, maskable and NMI
    assert!(d.taken[0] > 0 && d.taken[1] > 0, "{:?}", d.taken);

    let i = program_census(
        &both_models(),
        smoke::PROGRAMS_IRQ_SEED,
        smoke::PROGRAMS_COUNT,
        smoke::PROGRAMS_ITEMS,
        smoke::PROGRAMS_STEPS,
        &Sequences::INTERRUPTS,
    );
    print("interrupts everywhere", &i);
    for k in [
        "a single repeat",
        "one block-repeat level",
        "two block-repeat levels",
        "the subroutine",
        "the service routine (nested)",
        "the pre-2.2 INTM window",
        "the main code, outside loops",
    ] {
        assert!(n(&i.taken_in, k) > 0, "interrupts everywhere: none taken in {k}");
    }
    assert!(i.taken_by_stack.iter().all(|t| *t > 0), "{:?}", i.taken_by_stack);

    let s = program_census(
        &both_models(),
        smoke::PROGRAMS_SOFT_DUAL_SEED,
        smoke::PROGRAMS_COUNT,
        smoke::PROGRAMS_ITEMS,
        smoke::PROGRAMS_STEPS,
        &Sequences::SOFT_DUAL,
    );
    print("soft-dual", &s);
    // under the Lead3 the packets run (L3-SD-FAMILY); revision 2 has no such form: each placed packet ends its
    // program as an unknown head, on both machines alike
    assert!(n(&s.packets, "soft-dual") > 0, "soft-dual: no packet retired");
    assert!(n(&s.stops, "unknown") > 0, "soft-dual: no packet met under revision 2");

    let x = program_census(
        &both_models(),
        smoke::PROGRAMS_XCC_AFTER_SEED,
        smoke::PROGRAMS_COUNT,
        smoke::PROGRAMS_ITEMS,
        smoke::PROGRAMS_STEPS,
        &Sequences::XCC_AFTER,
    );
    print("xcc after", &x);
    // the other paired head's packets retire (L3-XCC-9F), beside the other two placements
    assert!(
        n(&x.packets, "xcc after") > 0 && n(&x.packets, "xcc pair") > 0,
        "xcc after: {:?}",
        x.packets
    );
}
