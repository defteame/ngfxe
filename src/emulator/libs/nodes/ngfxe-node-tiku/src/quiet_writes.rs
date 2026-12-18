// SPDX-License-Identifier: MPL-2.0

//! A DSP's quiet writes: with the switch `quiet-writes` on (`crate::levers`), a DSP's write into memory another master
//! sees leaves the step as touched as it was. It moves no line, no due and no DSP's input: a block reads memory at its
//! own due, the mail lines are raised after the run from the cursors (`crate::mail`), and decoded code is owed and
//! handed over before the next run whatever the step (`crate::code`, `crate::dsp_bus`'s peer writes). The write stays
//! an event, which ends a run across steps (`crate::dsp_batch`), the DSP's part of the MCU's lead (`crate::mcu_lead`)
//! and a run beside a window (`crate::dsps_apart`) in its step, so the MCU and the other DSP read it in the steps'
//! order.
//!
//! | Row | The memory | Who else reads it |
//! |---|---|---|
//! | `sdram` | the SDRAM window | the MCU, plainly, in its lead too: a lead whose DSP idles after such a write keeps none of the MCU's steps past it (`crate::mcu_lead`); the other DSP, in its own steps |
//! | `api` | the DSP's API RAM | the MCU, through its window, which its lead refuses |
//! | `block` | the DSP's block, where the MCU's window shows it | the MCU, likewise |
//! | `shared` | the RAM the two DSPs share | the other DSP, in its own steps |
//!
//! The `sdram` row is the node's own write path (`Fab::sdram_write`); the others follow the subsystem's
//! (`ngfxe_subsys_lead3::bus::write`), whose touch the node puts back afterwards (`Fab::quiet_write`), as for a quiet
//! port (`crate::quiet`). Each row has its own name, `quiet-writes.ROW` ([`ROWS`]), for the tests. Not state.

use ngfxe_emu_bus::words;
use ngfxe_subsys_lead3::instance::Role;

use crate::dsp_views::{BLOCK_BANK, SDRAM_BANK, SHARED_BANK};
use crate::fabric::Fab;
use crate::run_ends::End;

/// A row of the rule: the memory a write goes to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// The SDRAM window.
    Sdram,
    /// The DSP's API RAM.
    Api,
    /// The DSP's block, where the MCU's window shows it.
    Block,
    /// The RAM the two DSPs share.
    Shared,
}

impl Row {
    /// The row's bit in [`crate::levers::Levers::quiet_writes`].
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Every row, by its name (`quiet-writes.ROW`), in the run report's order.
pub const ROWS: [(&str, Row); 4] = [
    ("sdram", Row::Sdram),
    ("api", Row::Api),
    ("block", Row::Block),
    ("shared", Row::Shared),
];

/// Every row on.
pub const ALL_ROWS: u8 = Row::Sdram.bit() | Row::Api.bit() | Row::Block.bit() | Row::Shared.bit();

/// The row of a write to memory of role `role`; `None` for memory no other master sees.
#[must_use]
pub const fn row_of(role: Role) -> Option<Row> {
    match role {
        Role::Api => Some(Row::Api),
        Role::Bank(BLOCK_BANK) => Some(Row::Block),
        Role::Bank(SHARED_BANK) => Some(Row::Shared),
        Role::Bank(SDRAM_BANK) => Some(Row::Sdram),
        _ => None,
    }
}

impl Fab {
    /// After the running DSP `k`'s write of data word `word` through the subsystem, the step untouched before it and
    /// the DSP's event count `before` it, the write an event that touched the step (a write another master sees): where
    /// its row is on, the step's touched mark put back, the write counted, and a run that ends at it classed as ended
    /// at a shared write.
    pub(crate) fn quiet_write(&mut self, k: usize, word: u32, before: u64) {
        let d = &self.dsps[k];
        let Some(row) = d
            .mem_region_peek(words::byte_of(word))
            .and_then(|i| d.role(i))
            .and_then(row_of)
        else {
            return;
        };
        if self.levers.quiet_writes & row.bit() == 0 {
            return;
        }
        let _ = self.cx.fx.take_touched();
        self.ends.quiet_writes[k & 1][row as usize] += 1;
        self.ends.first.get_or_insert((End::Shared, before));
    }
}
