// SPDX-License-Identifier: MPL-2.0

//! The MCU's quiet device accesses (`docs/architecture/machine.md#the-rule`): an MCU load or store that reaches a
//! device and changes nothing a step's end looks at leaves the step as touched as it was and marks neither the MCU's
//! lines nor the DSPs' inputs stale, so the step's end takes no device phase and the MCU's next stretch starts at once.
//! The DSPs' quiet ports (`crate::quiet`) on the MCU's side.
//!
//! Each row is a block whose access acts on its own data alone ([`Row`]):
//!
//! | Row | Accesses | What one can move besides the block's own data |
//! |---|---|---|
//! | `nor` | the NOR die's windows, read and written | what another master's read of the die answers from: its mode, its operation and that operation's place, windows and fault, and its array by a program or an erase; the windows' kind and wait states |
//! | `osmo` | the trace window, either way | its lines |
//! | `tc` | TC, the memory controller's words, either way | a line, for a copy start it refuses |
//! | `icv` | the IRQ and FIQ controllers, read | nothing: every register reads as it stands |
//! | `ctsi` | the CTSI's rows the UPP's block holds (its timer's and its sleep clock's counts, the masks, the `IIDR`s, the latches), read | the CTSI's outputs (`crate::quiet::Marks`: the pending words, the DSP's requests, the MCU's lines and clock, the system select, the window bits, the engine's strobes) and its due: a read brings the timer, the sleep clock and the timing engine to the access first |
//! | `cbus` | the UIF's `CBAR`, read: whether the serial bus's transfer is under way | nothing: a transfer ends at its due, in a device phase; the read counts itself |
//! | `icv-nest` | the IRQ and FIQ controllers' `FORBID`, `PERMIT` and `NESTCOUNT`, written | the controller's line, which bank 0's depth gates (`ngfxe_ip_wd2::icv::Icv::line`) |
//!
//! The node's dispatch declares an access of a row quiet (`Devs`'s `DeviceSet` impl) when the effects' mark after it is
//! the one before it (`ngfxe_emu_core::Effects::mark`: no net raised or lowered, no post, no view changed); for the
//! NOR, the die's reads key too (`ngfxe_part_mem::nor::Nor::reads_key`): an unlock cycle, a command's first word, a
//! read of the die's status or its identifier, a configuration word that keeps the burst as it was; for the CTSI, its
//! outputs too, and the fabric then has its due at or past the quiet window's end (its next acting tick, or its next
//! input edge with `ctsi-edges` off: `crate::quiet::due`), as the DSPs' quiet ports have theirs; for a controller's
//! depth, the MCU's lines as the node takes them (`crate::marks::mcu_of`): a depth moved while no bank's `ATTN` is set,
//! or above zero, leaves the line where it was. The fabric takes an MCU load or store whose device accesses were all
//! declared quiet, and which left nothing pending (`Fab::nothing_pending`: no line, record or abort, no store's watch
//! hit, no block refused, no stop), as one that touched nothing: it puts the step's touched mark back as it found it
//! and marks nothing stale. The step's end then needs nothing it would not have needed without it: none of these blocks
//! is due before the window's end (`Fab::tick_due`; a tick before a due changes nothing), no net moved, so the lines
//! are as they were, and nothing a DSP reads changed, so neither did the DSPs' inputs.
//!
//! The switch [`crate::levers::MCU_QUIET`], each row apart by its name for the tests ([`ROWS`]). Not state.

use ngfxe_emu_bus::DevId;
use ngfxe_emu_core::{Effects, EffectsMark};
use ngfxe_part_mem::nor::ReadsKey;

use crate::devs::{Devs, id};
use crate::fabric::Fab;
use crate::map::{Answer, BLOCKS};

/// A block whose MCU accesses may be quiet, by its row of the table (the module doc).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// The NOR die's windows.
    Nor,
    /// The trace window.
    Osmo,
    /// TC.
    Tc,
    /// The IRQ and FIQ controllers, read.
    Icv,
    /// The CTSI's rows the UPP's block holds, read.
    Ctsi,
    /// The IRQ and FIQ controllers' depths, written.
    IcvNest,
    /// The serial bus's address and status register, read.
    Cbus,
}

impl Row {
    /// Its bit in a set of rows (`Devs`'s `mcu_quiet`).
    #[must_use]
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Every row, by its name (`mcu-quiet.ROW`).
pub const ROWS: [(&str, Row); 7] = [
    ("nor", Row::Nor),
    ("osmo", Row::Osmo),
    ("tc", Row::Tc),
    ("icv", Row::Icv),
    ("ctsi", Row::Ctsi),
    ("icv-nest", Row::IcvNest),
    ("cbus", Row::Cbus),
];

/// Every row on.
pub const ALL_ROWS: u8 = Row::Nor.bit()
    | Row::Osmo.bit()
    | Row::Tc.bit()
    | Row::Icv.bit()
    | Row::Ctsi.bit()
    | Row::IcvNest.bit()
    | Row::Cbus.bit();

/// The row of an access to device `dev` at byte offset `off`, a write where `write`; `None` for an access the rule
/// leaves out.
#[must_use]
pub fn row(dev: DevId, off: u32, write: bool) -> Option<Row> {
    match dev {
        id::NOR => Some(Row::Nor),
        id::OSMO => Some(Row::Osmo),
        _ => match BLOCKS.get(usize::from(dev.0))?.answer {
            Answer::Tc => Some(Row::Tc),
            Answer::Icv | Answer::Ficv if !write => Some(Row::Icv),
            Answer::Ctsi if !write && ctsi_shared(off) => Some(Row::Ctsi),
            Answer::Icv | Answer::Ficv if write && depth(off) => Some(Row::IcvNest),
            Answer::Uif if !write && off == ngfxe_ip_upp::uif::cbus::CBAR => Some(Row::Cbus),
            _ => None,
        },
    }
}

/// Whether the UPP's block holds the CTSI's row at `off` (its table has a register there), which TIKU's block answers
/// through it (`ngfxe_ip_upp::ctsi::tiku::TikuCtsi::read_with`); TIKU's own rows are not in the rule.
fn ctsi_shared(off: u32) -> bool {
    matches!(ngfxe_ip_upp::ctsi::REGS.slot(off), Some(ngfxe_emu_bus::Slot::Reg(_)))
}

/// Whether a controller's register at `off` is a bank's depth: `FORBID`, `PERMIT` or `NESTCOUNT`
/// (`ngfxe_ip_wd2::icv::reg`).
fn depth(off: u32) -> bool {
    use ngfxe_ip_wd2::icv::{BANK, reg};
    matches!(off % BANK, reg::FORBID | reg::PERMIT | reg::NESTCOUNT)
}

/// What an access of a row found before it: the effects' mark and, for the NOR, the die's reads key; for the CTSI, its
/// outputs; for a controller's depth, the MCU's lines.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Before {
    row: Row,
    mark: EffectsMark,
    key: Option<ReadsKey>,
    ctsi: Option<crate::quiet::Marks>,
    lines: Option<crate::marks::McuMarks>,
}

/// What an MCU load or store found before it (`Fab::cpu_read`, `Fab::cpu_write`): the step's touched mark and the
/// dispatch's counts (the accesses, those declared quiet, the CTSI's among them).
#[derive(Copy, Clone, Debug)]
pub(crate) struct Load {
    touched: bool,
    counts: (u32, u32, u32),
}

impl Devs {
    /// With the rule on, counts an access to `dev` and, where it falls in a row that is on and is the MCU's, what it
    /// found before it.
    #[inline]
    pub(crate) fn quiet_before(&mut self, dev: DevId, a: &ngfxe_emu_core::Access, fx: &Effects) -> Option<Before> {
        if self.mcu_quiet == 0 {
            return None;
        }
        self.quiet_counts.0 = self.quiet_counts.0.wrapping_add(1);
        if a.master != crate::masters::MCU {
            return None;
        }
        let row = row(dev, a.off, a.is_write()).filter(|r| self.mcu_quiet & r.bit() != 0)?;
        Some(Before {
            row,
            mark: fx.mark(),
            key: (row == Row::Nor).then(|| self.nor.nor.reads_key()),
            ctsi: (row == Row::Ctsi).then(|| crate::quiet::marks(crate::quiet::Moves::Ctsi, self)),
            lines: (row == Row::IcvNest).then(|| crate::marks::mcu_of(self)),
        })
    }

    /// Declares the access that found `b` quiet where it queued nothing and, for the NOR, left the die's reads key as
    /// it was; for the CTSI, its outputs (the fabric judges its due, `Fab::quiet_since`); for a controller's depth, the
    /// MCU's lines.
    #[inline]
    pub(crate) fn quiet_after(&mut self, b: Before, fx: &Effects) {
        if fx.mark() == b.mark
            && b.key.is_none_or(|k| k == self.nor.nor.reads_key())
            && b.ctsi
                .is_none_or(|m| m == crate::quiet::marks(crate::quiet::Moves::Ctsi, self))
            && b.lines.is_none_or(|m| m == crate::marks::mcu_of(self))
        {
            self.quiet_counts.1 = self.quiet_counts.1.wrapping_add(1);
            if b.row == Row::Ctsi {
                self.quiet_counts.2 = self.quiet_counts.2.wrapping_add(1);
            }
            self.quiet_row = b.row;
        }
    }
}

impl Fab {
    /// What an MCU load or store finds before it.
    #[inline(always)]
    pub(crate) fn quiet_load(&self) -> Load {
        Load {
            touched: self.cx.fx.touched(),
            counts: self.d.quiet_counts,
        }
    }

    /// Whether the MCU's load or store since `l` was quiet: it reached devices, the dispatch declared each of those
    /// accesses quiet, a CTSI read among them left the CTSI due no sooner than the quiet window's end, and nothing waits
    /// for the step's end. Then the step's touched mark is as `l` found it.
    #[inline]
    pub(crate) fn quiet_since(&mut self, l: Load) -> bool {
        let (n, q, c) = self.d.quiet_counts;
        let reached = n.wrapping_sub(l.counts.0);
        if reached == 0 || q.wrapping_sub(l.counts.1) != reached || !self.nothing_pending() {
            return false;
        }
        if c != l.counts.2
            && crate::quiet::due(crate::quiet::Moves::Ctsi, &self.d, self.levers.ctsi_edges) < self.window()
        {
            return false;
        }
        if !l.touched {
            let _ = self.cx.fx.take_touched();
        }
        self.ends.mcu_quiet[self.d.quiet_row as usize] += 1;
        true
    }
}
