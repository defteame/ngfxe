// SPDX-License-Identifier: MPL-2.0

//! Parity, Rust against Rust (the usage's section of that name): `parity ab`, the A/B against a base (`ab`), with
//! its cache of bases (`ab_cache`) and the worktrees it builds them in (`worktree`); what a branch's range touches
//! (`inputs`); and the two closures that say whether it touches the machine (`parity-path`, `path`) or the
//! end-to-end suites (`gui-path`).

pub(crate) mod ab;
pub(crate) mod ab_cache;
pub(crate) mod gui_path;
pub(crate) mod inputs;
pub(crate) mod path;
pub(crate) mod worktree;
