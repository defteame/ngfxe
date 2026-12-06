// SPDX-License-Identifier: MPL-2.0

//! Why an open refuses ([`OpenError`]): the options' parsers return it for a spelling they do not take, and the
//! session for every later check of its open. The session's `api` re-exports it.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_proto::payload::{ExitKind, Line, OpenStage};

/// Why `open` refused: the first check that fails, in [`OpenStage`] order, with the run's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenError {
    /// Where in the build.
    pub stage: OpenStage,
    /// The exit it leads to.
    pub exit: ExitKind,
    /// The run's stderr lines, without the `ngfxe: ` prefix of the first.
    pub lines: Vec<String>,
    /// What was printed before the refusal, in order (the build's header lines on stdout up to the refusal, a note on
    /// stderr); a frontend prints them, then the refusal.
    pub printed: Vec<Line>,
}

impl OpenError {
    /// A one-line refusal.
    #[must_use]
    pub fn new(stage: OpenStage, exit: ExitKind, line: impl Into<String>) -> OpenError {
        OpenError {
            stage,
            exit,
            lines: alloc::vec![line.into()],
            printed: Vec::new(),
        }
    }
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            f.write_str(l)?;
        }
        Ok(())
    }
}

impl core::error::Error for OpenError {}
