// SPDX-License-Identifier: MPL-2.0

//! `slot`: the machine's one heavy-gate slot as a command (`crate::util::slot`, which `validate` and `parity ab`
//! take too) — a `parity ab` it runs checked before the line, as the A/B checks itself.

use std::path::Path;
use std::process::ExitCode;

/// `cargo xtask slot [-- <command> [args…]]`: [`crate::util::slot::serve`], a `parity ab` it runs checked before the
/// line ([`crate::parity::ab::before_the_line`]).
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    crate::util::slot::serve(root, rest, &crate::parity::ab::before_the_line)
}
