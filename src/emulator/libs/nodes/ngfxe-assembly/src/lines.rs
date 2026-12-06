// SPDX-License-Identifier: MPL-2.0

//! What the runner prints about the machine it built, as data the session places among its own lines: the `entry` line,
//! the `nor` line and the nodes' own lines. Lines come without their newline; `--quiet` is the caller's. A node's build
//! and end lines are its report (`PhoneIo::report`), which the session asks by part.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{Diag, DiagEvent, Node, Stream};

use crate::assemble::Assembled;
use crate::runner::Line;

impl Assembled {
    /// The lines the nodes' models printed since the last drain (a light's change, a NOR tripwire), in the machine's
    /// node order, with their streams.
    pub fn drain_lines(&mut self) -> Vec<Line> {
        let mut d: Vec<DiagEvent> = Vec::new();
        for n in self.machine.nodes_mut() {
            n.take_diags(&mut d);
        }
        d.into_iter()
            .filter_map(|e| match &e.diag {
                Diag::Line { stream, text } => Some(Line {
                    stream: *stream,
                    text: text.clone(),
                }),
                // a rewind trigger is the runner's to act on, never a line
                Diag::Rewind { .. } => None,
                _ => Some(Line {
                    stream: Stream::Stderr,
                    text: format!("{e}"),
                }),
            })
            .collect()
    }

    /// `entry`: where the step node started (the reset branch's target decoded from the NOR), with the branch's address
    /// and word.
    #[must_use]
    pub fn entry_line(&self) -> String {
        format!(
            "entry     0x{:08X}   (decoded from 0x{:08X} = 0x{:08X})",
            self.entry, self.facts.entry_branch_at, self.entry_word
        )
    }

    /// `nor`: the JEDEC triple the die answers (`jedec`, the 32-bit values `--flash-id` stored), its window and its raw
    /// alias.
    #[must_use]
    pub fn nor_line(&self, jedec: (u32, u32, u32)) -> String {
        format!(
            "nor       {:04X}/{:04X}/{:04X} at 0x{:08X} + raw alias 0x{:08X}",
            jedec.0, jedec.1, jedec.2, self.facts.flash_base, self.facts.flash_raw_alias
        )
    }
}
