// SPDX-License-Identifier: MPL-2.0

//! `gen env`: the environment's table (`crate::util::env::VARS`) written into [`PAGE`]'s generated block, or held
//! to it (`--check`, the fast tier's step).

use std::path::Path;

use anyhow::{Context, Result};

use crate::util::env::{PAGE, VARS, markdown};
use crate::util::generated::{Block, FileState, write_or_check};
use crate::util::report::Report;

/// The page's generated block.
fn block() -> Block {
    Block::markdown("environment", "gen env")
}

/// `cargo xtask gen env [--check]`: [`PAGE`]'s block written from the table, or (`check`) held to it.
///
/// # Errors
/// The page cannot be read or written, or has no such block.
pub(crate) fn generate(root: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check { "gen env --check" } else { "gen env" });
    let path = root.join(PAGE);
    let doc = std::fs::read_to_string(&path).with_context(|| format!("cannot read {PAGE}"))?;
    let fresh = block()
        .splice(&doc, &markdown())
        .map_err(|e| anyhow::anyhow!("{PAGE}: {e}"))?;
    match write_or_check(&path, &fresh, check)? {
        FileState::Current => r.note(format!("{PAGE}: {} variables, up to date", VARS.len())),
        FileState::Stale | FileState::Missing => r.fail(format!(
            "{PAGE}: its environment block is not the table (`cargo xtask gen env` writes it)"
        )),
        FileState::Written => r.note(format!("{PAGE}: {} variables, written", VARS.len())),
    }
    Ok(r)
}
