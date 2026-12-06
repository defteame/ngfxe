// SPDX-License-Identifier: MPL-2.0

//! `dsp r2-compare` (the radare2 comparison): the Lead3 decoder against a stock radare2 — the program of
//! `tools/c55x/ngfxe-c55x-radare`, started with the arguments as given, its report and its exit code passed through.
//!
//! A program of its own and no module of xtask: the comparison is built on the product's
//! decoder and the tools track's analysis, which the gate's own build does not hold; and it is never a binary of the
//! N-version reference, which must not reach that decoder. Its crate's header says what it compares, how radare2 is
//! found and what a skip is.

use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;

use crate::util::{process::pass_through, process::program, process::program_report, report::Report};

/// The comparison's package.
const PACKAGE: &str = "ngfxe-c55x-radare";

/// `cargo xtask dsp r2-compare …`: the program's own exit code (0 the comparison holds or was skipped, 1 a finding,
/// 2 usage or what stopped it).
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    pass_through(root, PACKAGE, rest, "dsp")
}

/// The long tier's step: `r2-compare --gate`, its report read back — a loud skip without radare2 or without any die.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    program_report(program(root, PACKAGE).args(["r2-compare", "--gate"]), "dsp r2-compare")
}
