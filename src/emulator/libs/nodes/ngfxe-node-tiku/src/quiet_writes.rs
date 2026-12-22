// SPDX-License-Identifier: MPL-2.0

//! A DSP's quiet writes: with the switch `quiet-writes` on (`crate::levers`), a DSP's write into memory another master
//! sees leaves the step as touched as it was. It moves no line, no due and no DSP's input: a block reads memory at its
//! own due, the mail lines are raised after the run from the cursors (`crate::mail`), and decoded code is owed and
//! handed over before the next run whatever the step (`crate::code`, `crate::dsp_bus`'s peer writes). The write stays
//! an event, which ends a run across steps (`crate::dsp_batch`), the DSP's part of the MCU's lead (`crate::mcu_lead`)
//! and a run beside a window (`crate::dsps_apart`) in its step, so the MCU and the other DSP read it in the steps'
//! order; but with `mcu-lead.pair-writes`, where both DSPs run in a lead, or `mcu-lead.lone-writes`, where one does, a
//! DSP's write to its own block is none ([`Fab::lead_block_write`]): a leading MCU's access to the DSPs' windows is
//! refused before it acts, and the other DSP has a block of its own.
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
use ngfxe_subsys_lead3::instance::{MEM, Role};

use crate::dsp_views::{BLOCK_BANK, BLOCK_BASE, BLOCK_BYTES, RESET_BYTES, RESET_IN_BLOCK, SDRAM_BANK, SHARED_BANK};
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
    /// Whether DSP `k`'s write to data word `word`, its event count `before` it, runs on in its window beside a leading MCU
    /// (`mcu-lead.pair-writes`), or in its run alone beside one (`mcu-lead.lone-writes`): a plain word of its own block,
    /// one the reset vector's page does not show too. The MCU reads the block only through a window, which neither a lead
    /// nor its rerun reaches, and the devices wait for the lead's end. The write counts, waits and drops decoded code as
    /// ever, and a first run journals the word before it.
    ///
    /// Asked before the write (the journal) and after it, its touch put back: an event, a cut or anything else pending
    /// says no.
    pub(crate) fn lead_block_write(&self, k: usize, word: u32, before: u64) -> bool {
        // in a window: the first run's word is journaled and its run again asks the same; the second run stands, and its
        // block is not the first's. Alone, the DSP's part of a lead is never set back
        let window = self.apart.on || self.apart.second;
        let on = if window {
            self.levers.pair_writes
        } else {
            self.levers.lone_writes
        };
        if !on || !self.dsp_writes_kept || self.levers.quiet_writes & Row::Block.bit() == 0 {
            return false;
        }
        let b = words::byte_of(word);
        let off = b.wrapping_sub(BLOCK_BASE);
        if off >= BLOCK_BYTES[k] || off.wrapping_sub(RESET_IN_BLOCK) < RESET_BYTES {
            return false;
        }
        let d = &self.dsps[k];
        let Some(i) = d.mem_region_peek(b) else { return false };
        let Some(r) = d.views[MEM].region(i) else { return false };
        let Some(back) = r.backing else { return false };
        let own = if k == 0 { self.ids.cdsp } else { self.ids.adsp };
        let at = off as usize;
        matches!(d.role(i), Some(Role::Bank(BLOCK_BANK)))
            && r.writable
            && r.dev.is_none()
            && back.store == own
            && back.offset.wrapping_add(b - r.base) == off
            && self.stores.bytes(own).get(at..at + 2).is_some()
            && d.ahead.as_ref().is_some_and(|a| !a.cut && a.events == before)
            && !self.cx.fx.tracing()
            && !self.cx.fx.has_diags()
            && !self.cx.fx.touched()
            && self.cx.fx.pending_abort().is_none()
            && self.stop.is_none()
            && self.dr4t.is_none()
            && d.steps.is_none()
            && d.reg_log.is_none()
            && self.code.place(own).is_none()
            && d.arm_of(i, b).is_none()
            && !d.arm_code.owed()
            && self.stores.watches(own).is_empty()
            && !self.stores.has_hits()
    }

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
        // the one event the subsystem counted for this write is taken back
        if row == Row::Block && self.dsps[k].events == before.wrapping_add(1) && self.lead_block_write(k, word, before)
        {
            self.dsps[k].events = before;
            self.apart_w.stats.block_writes[k] += 1;
            return;
        }
        self.ends.first.get_or_insert((End::Shared, before));
    }
}
