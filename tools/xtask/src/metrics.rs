// SPDX-License-Identifier: MPL-2.0

//! `metrics`: the metric checker — the program of `tools/measure/ngfxe-metrics`, started with the arguments as given,
//! its exit code passed through (0 `PASS`, 1 `FAIL`, 2 `NO VERDICT`, 3 a rule that cannot fail or pass).
//!
//! A program of its own and no module of xtask: its probes link the tools track's image reader, which the gate's own
//! build does not hold. The two steps of the gate read its report back: the fast tier's `--self-test` and the default
//! tier's `--gate`.

use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;

use crate::util::{process::pass_through, process::program, process::program_report, report::Report};

/// The checker's package.
const PACKAGE: &str = "ngfxe-metrics";

/// `cargo xtask metrics …`: the program's own exit code.
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    pass_through(root, PACKAGE, rest, "metrics")
}

/// The fast tier's step: `metrics --self-test` — every shipped rule proved, its mutants and the negative fixtures
/// refused; hermetic.
pub(crate) fn self_test(root: &Path) -> Result<Report> {
    program_report(program(root, PACKAGE).arg("--self-test"), "metrics --self-test")
}

/// The default tier's step: `metrics --gate` — the probe metrics measured over the corpus, the falsifiers
/// re-measured; a loud skip without the corpus.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    program_report(program(root, PACKAGE).arg("--gate"), "metrics")
}
