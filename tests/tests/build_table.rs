// SPDX-License-Identifier: MPL-2.0

//! The tests' build table, `ngfxe_tests::builds()`, and the builds each capability filter gives, held to
//! `tests/golden/build-table.tsv`: a new build shows in each capability list it has and is visibly missing from the
//! others. The golden moves with the catalogue or a family's row (`tests/src/builds/<family>.rs`). A failure prints the
//! current table; `NGFXE_TRIAL_RECORD` (a directory outside the tree) receives it as `build-table.tsv`. No firmware.

use std::fmt::Write as _;

use ngfxe_desc::{BuildStatus, RadioSystem};
use ngfxe_tests::builds::upp::ProgramFamily;
use ngfxe_tests::{Builds, builds};

const GOLDEN: &str = include_str!("../golden/build-table.tsv");

/// The capabilities the trials name, each with the builds that have it.
fn capabilities() -> Vec<(&'static str, Builds)> {
    vec![
        ("family upp", builds().family("upp")),
        ("verified", builds().verified()),
        ("trialled (verified or being brought up)", builds().trialled()),
        ("lle (the DSP program runs on the emulated Lead3)", builds().lle()),
        ("camera (a camera module on the board)", builds().camera()),
        ("fm (an FM receiver on the board)", builds().fm()),
        ("radio GPRS", builds().radio(RadioSystem::Gprs)),
        ("radio EGPRS", builds().radio(RadioSystem::Egprs)),
        ("menus rh20 (the 6220's)", builds().menus("rh20")),
        ("menus rm37 (the 6610i's)", builds().menus("rm37")),
        (
            "the first build of each DSP program (upp)",
            builds().first_per_program(),
        ),
        (
            "the first DSP generation (the MDI's first layout, every DSP program the build records)",
            builds().first_dsp_generation(),
        ),
        (
            "DSP program A (upp)",
            builds().upp_where(|f| f.program == Some(ProgramFamily::A)),
        ),
        (
            "DSP program B (upp)",
            builds().upp_where(|f| f.program == Some(ProgramFamily::B)),
        ),
    ]
}

/// The table as the golden holds it.
fn table() -> String {
    let mut o = String::new();
    o.push_str("# The tests' one build table, pinned by tests/tests/build_table.rs: the catalogue's\n");
    o.push_str("# builds as the trials see them, and the builds each capability filter gives. The test prints the\n");
    o.push_str("# table as it is now when this file is not it, and writes it under NGFXE_TRIAL_RECORD.\n");
    o.push_str("#\n# build\tid\tfamily\tproduct\tmenus\tstatus\n");
    for b in builds() {
        let status = match b.build.status {
            BuildStatus::Verified { .. } => "verified",
            BuildStatus::Bringup { .. } => "bringup",
            BuildStatus::Unverified => "unverified",
        };
        let _ = writeln!(
            o,
            "build\t{}\t{}\t{}\t{}\t{status}",
            b.id, b.family, b.product.designator, b.menus
        );
    }
    o.push_str("#\n# need\tthe capability\tthe builds that have it\n");
    for (what, bs) in capabilities() {
        let ids = bs.ids();
        let _ = writeln!(
            o,
            "need\t{what}\t{}",
            if ids.is_empty() {
                String::from("-")
            } else {
                ids.join(" ")
            }
        );
    }
    o
}

#[test]
fn the_table_and_every_capabilitys_builds_are_the_pinned_ones() {
    let now = table();
    for line in now.lines() {
        ngfxe_testkit::golden::record_line("build-table.tsv", line).unwrap();
    }
    assert!(
        now == GOLDEN.replace("\r\n", "\n"),
        "tests/golden/build-table.tsv is not the table; it is now:\n{now}"
    );
}

#[test]
fn the_table_is_the_builds_of_the_catalogue_in_its_order() {
    let catalogue: Vec<&str> = ngfxe_catalogue::CATALOGUE.builds().map(|(_, b)| b.id).collect();
    assert_eq!(builds().ids(), catalogue);
    for b in builds() {
        let (p, d) = ngfxe_catalogue::CATALOGUE.build(b.id).unwrap();
        assert_eq!((b.product.designator, b.build.id), (p.designator, d.id));
        assert!(b.board().is_some(), "{}: a board its die is laid on", b.id);
    }
}

#[test]
fn a_filter_keeps_the_order_and_composes() {
    let all = builds();
    let rh20 = builds().family("upp").menus("rh20");
    assert!(rh20.ids().iter().all(|id| all.has(id)));
    assert!(
        rh20.iter().all(|b| b.product.designator == "RH-20"),
        "the 6220's menus are RH-20's builds'"
    );
    assert!(builds().menus("NO-SUCH").is_empty());
    assert_eq!(builds().family("upp").lle().len(), builds().lle().family("upp").len());
    let first = builds().first_per_program();
    assert!(first.len() <= all.len() && first.iter().all(|b| all.get(b.id).is_some()));
}

#[test]
fn the_environment_narrows_a_selection_by_id() {
    // `named_by` reads a variable of the caller's choice: one no run sets
    let var = "NGFXE_TESTS_BUILD_TABLE_NO_SUCH_VARIABLE";
    assert!(std::env::var_os(var).is_none());
    assert_eq!(builds().named_by(var).ids(), builds().ids(), "unset: every build");
}
