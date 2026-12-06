// SPDX-License-Identifier: MPL-2.0

//! The metric checker: every published number with its rule, the rule proved able to fail, the number measured and
//! judged. `cargo xtask metrics` runs it.
//!
//! A metric is a name, a basis (an evidence tag and where the rule comes from), how its number is obtained, a rule (a
//! condition on the measurement `v` and the metric's parameters in [`rule`]'s language), and at least one falsifier (a
//! value that must break the rule) and one witness (a value that must satisfy it). At load every falsifier must make the
//! rule false and every witness make it true; only `v` varies between those evaluations, so the rule is shown to be a
//! non-constant function of what is measured. A rule that fails this is a defect of the metric, reported before
//! anything is measured.
//!
//! Verdicts and exit codes: `PASS` 0 (every selected metric measured and satisfied), `FAIL` 1, `NO VERDICT` 2
//! (something selected was not measured, or nothing was selected; also a usage error), `VACUOUS` 3 (a metric is
//! malformed, cannot fail or cannot pass). The worst wins, so an incomplete run is never a failure of the thing
//! measured, and never a pass.
//!
//! **Definitions are code**: ngfxe's metrics are `const` items in [`defs`], and the fixtures that must be refused are in
//! [`negative`]. What a run produces (the values measured, the verdicts) is a record: `--json` prints it, and the gate
//! keeps it in `target/validate/metrics.json`, never in git. A number is an integer, measured in process by a [`probes`]
//! function over a corpus image, or published by another instrument and given with `--value` (`cli`). The evidence tags
//! are ngfxe's: `[C] [D] [S] [U]` and `[R]`.
//!
//! **A program, not a module of xtask**: its probes link the firmware tools' image reader, which xtask's build does not
//! hold. `cargo xtask metrics …` starts it with its arguments and passes its exit code through; the fast tier's
//! `metrics --self-test` and the default tier's `metrics --gate` read its report back.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a program: it prints its reports and its usage"
)]

mod cli;
mod defs;
mod gate;
mod judge;
mod metric;
mod negative;
mod probes;
mod rule;
mod self_test;

use std::process::ExitCode;

use cli::{USAGE, cli};

/// Between the load-time defects of one metric.
const PROBLEM_SEP: &str = " || ";
/// Where the definitions live, for reports.
const DEFS_SOURCE: &str = "tools/measure/ngfxe-metrics/src/defs.rs";
const NEGATIVE_SOURCE: &str = "tools/measure/ngfxe-metrics/src/negative.rs";
const SELF_TEST_SOURCE: &str = "tools/measure/ngfxe-metrics/src/self_test.rs";

/// A value as a report shows it: a non-negative one with its hex.
fn show(v: i128) -> String {
    if v >= 0 {
        format!("{v} (0x{v:X})")
    } else {
        v.to_string()
    }
}

/// `cargo xtask metrics …`: the exit codes of the verdicts (2 for a usage error).
fn main() -> ExitCode {
    let rest: Vec<String> = std::env::args().skip(1).collect();
    match cli(&ngfxe_testkit::corpus::repo_root(), &rest) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("xtask: metrics: {e}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
