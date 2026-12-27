// SPDX-License-Identifier: MPL-2.0

//! The MCU's quiet device accesses kept in a lead (`mcu-lead.quiet-devices`): instead of refusing them, the lead makes
//! those the rule of `crate::mcu_quiet` finds quiet by their own block alone, where nothing the DSPs do before the
//! lead's end can read them or move them:
//!
//! - a read of an interrupt controller: every register reads as it stands. What it stands at moves by an access of the
//!   MCU's or by a net, and a DSP's step that raises or lowers a net ends the lead there (`crate::mcu_lead`), so in the
//!   lead's kept steps the controller stands as the MCU's own accesses left it.
//! - a write of a controller's depth (`FORBID`, `PERMIT`, `NESTCOUNT`) that leaves its line as it was: made at once, and
//!   its bank's depth and the count of stray `PERMIT`s kept, to be put back at a set-back past it. A source may have
//!   risen since, in the DSPs' last step: it moves neither. A write that would move the line is refused, for the core
//!   must look.
//! - a write into the trace window: held back with its step and made at the lead's end, stamped with the time of that
//!   step, or forgotten at a set-back past it. No DSP reaches the window, and nothing reads it back before the lead's end
//!   (its reads are refused). Where the window prints, a message's close is refused, as it leaves a line for the step's
//!   end.
//! - a read of the CTSI's MCU timer (its prescaler's count, its load, its count): answered as it stands at the step's
//!   time, with nothing moved (`TikuCtsi::peek_at`), and made again at the lead's end, for a read brings the block's
//!   clocks to its time, which a snapshot shows. The DSPs' accesses that a lead's step may hold bring them on too, to
//!   whichever time is the later, and load no register of the timer's; no edge that acts falls in a lead's kept steps,
//!   as those end at the quiet window's.
//! - a read of the serial bus's status: a transfer starts by a write of the MCU's, refused, and ends in a device phase.
//!   The read's own counts are put back at a set-back past it.
//!
//! - a read of the NOR die while it is busy (`mcu-lead.busy-chip`; a lead that starts while the die answers its array
//!   reads that as plain memory): until the die's next edge, at which the lead ends, it moves the toggle bits and the
//!   reads' counts alone (`ngfxe_part_mem::nor::NorAttach::read_mark`), and those are put back at a set-back past it. A
//!   DSP reads the array beside the device and never the status, so it moves none of them and sees none. The poll
//!   detector is told of the read at the lead's end; one it may have a line to say of is refused, for the line belongs
//!   to the read's own step.
//!
//! None of them touches the step or marks a line stale, as outside a lead with the rule on; each row of
//! `crate::mcu_quiet` that is off leaves its accesses refused here. Each access that is put back, held back or made
//! again takes a place of its own in the lead's journal, an entry with nothing to put back, so the journal's length says
//! which of them a mark holds. Translated blocks leave at a device access, so every access here is an interpreted
//! step's, whose step is known ([`Fab::lead_now`]), and no run made again (`TikuNode::lead_rerun`) meets one. Not state:
//! empty at every lead's end.

use alloc::vec::Vec;

use ngfxe_emu_bus::DevId;
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, MasterId, Origin, Time, Width};
use ngfxe_emu_instruments::polldet::PollRead;
use ngfxe_emu_instruments::probe::Probe;
use ngfxe_ip_upp::ctsi::{MTCR, MTPCR, MTPLR};
use ngfxe_ip_wd2::icv::{BANK, Icv, MAX_BANKS, reg};
use ngfxe_part_mem::nor::ReadMark;
use ngfxe_part_trace::osmo::CMD_PORT;

use crate::devs::{Devs, id};
use crate::fabric::{Fab, ticks};
use crate::map::{Answer, BLOCKS};
use crate::mcu_lead::Undo;
use crate::mcu_quiet::Row;
use crate::watch::WatchMode;

/// What a kept access needs at the lead's end, or at a set-back past it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    /// A controller's depth, made: the controller (`fiq`: the FIQ's), the bank, its depth and the stray `PERMIT`s before.
    Depth {
        fiq: bool,
        bank: usize,
        depth: u32,
        stray: u64,
    },
    /// A write into the trace window, held back.
    Trace {
        /// The step it was made in.
        step: u64,
        /// Its byte offset in the window.
        off: u32,
        w: Width,
        value: u32,
        origin: Origin,
    },
    /// A read of the MCU timer, answered, to be made again.
    Timer {
        dev: DevId,
        /// The step it was made in.
        step: u64,
        /// Its byte offset in the CTSI.
        off: u32,
        w: Width,
        origin: Origin,
    },
    /// A read of the serial bus's status, made: the busy reads counted before it, all and this transfer's.
    Bus { polls: u64, txn: u32 },
    /// A read of the busy NOR die, made: what it moved, as it was before it, and the read as the poll detector is told
    /// of it.
    Chip { before: ReadMark, read: PollRead },
}

/// The device accesses a lead kept, and those kept so far.
#[derive(Clone, Debug, Default)]
pub(crate) struct LeadDevices {
    /// The lead keeps them ([`crate::levers::MCU_LEAD_QUIET_DEVICES`]): set at its start, down at its end.
    on: bool,
    /// Each with its index in the lead's journal, in order.
    pub(crate) kept: Vec<(u32, Kept)>,
    /// The controllers' reads answered in leads, those of dropped steps included; the depths written, the trace
    /// window's writes, the MCU timer's reads, the serial bus's status reads and the busy NOR die's reads in steps kept
    /// (this process's work, not state).
    pub(crate) counts: [u64; 6],
}

/// The controller of device `dev`, whether it is the FIQ's.
fn controller(dev: DevId) -> Option<bool> {
    match BLOCKS.get(usize::from(dev.0))?.answer {
        Answer::Icv => Some(false),
        Answer::Ficv => Some(true),
        _ => None,
    }
}

/// The IRQ controller, or the FIQ's.
fn icv(d: &mut Devs, fiq: bool) -> &mut Icv {
    if fiq { &mut d.ficv } else { &mut d.icv }
}

impl Fab {
    /// A lead begins: nothing kept yet, `on` whether it keeps any.
    pub(crate) fn lead_devices_start(&mut self, on: bool) {
        self.lead_devices.kept.clear();
        self.lead_devices.on = on;
    }

    /// No access kept from here (a set-back's run, which meets none): what it was, for [`Fab::lead_devices_resume`].
    pub(crate) fn lead_devices_pause(&mut self) -> bool {
        core::mem::take(&mut self.lead_devices.on)
    }

    /// As [`Fab::lead_devices_pause`] found it.
    pub(crate) fn lead_devices_resume(&mut self, on: bool) {
        self.lead_devices.on = on;
    }

    /// The device an access of `w` at `pa` in the running lead reaches, with its byte offset there: `None` where the lead
    /// keeps none, was refused one already, or the map gives the access no device of that width.
    fn lead_device(&self, pa: u32, w: Width) -> Option<(DevId, u32)> {
        if !self.lead_devices.on || self.watch.mode != WatchMode::Lead || self.watch.foul {
            return None;
        }
        if pa & (u32::from(w.bytes()) - 1) != 0 {
            return None;
        }
        let r = self.view.region(self.view.region_at(pa)?)?;
        Some((r.dev.filter(|_| r.accepts(w))?, pa.wrapping_sub(r.base)))
    }

    /// The access of `w` at byte offset `off` of a device, made in step `step`, as the bus tells the device.
    fn lead_access(&self, off: u32, w: Width, kind: AccessKind, origin: Origin, step: u64) -> Access {
        let ac = AccessCtx {
            master: MasterId::MCU,
            origin,
            attrs: AccessAttrs::CPU,
            time: Time(ticks(step)),
        };
        Access::new(&ac, self.view.space(), off, w, kind)
    }

    /// `k` kept, with a place of its own in the journal.
    fn lead_keep(&mut self, k: Kept) {
        let at = self.watch.journal.len() as u32;
        self.watch.journal.push(Undo::nothing(self.ids.sdram));
        self.lead_devices.kept.push((at, k));
    }

    /// The lead's full read of `w` at `pa`, answered where the lead keeps it (the module doc).
    pub(crate) fn lead_device_read(&mut self, pa: u32, w: Width, origin: &Origin) -> Option<u32> {
        let (dev, off) = self.lead_device(pa, w)?;
        let row = crate::mcu_quiet::row(dev, off, false).filter(|r| self.d.mcu_quiet & r.bit() != 0)?;
        let step = self.lead_now;
        match row {
            Row::Nor => return self.lead_chip(pa, dev, off, w, origin),
            Row::Icv => {
                if !matches!(
                    off % BANK,
                    reg::ID | reg::MASK | reg::ATTN | reg::REQUEST | reg::TEST | reg::INPUT | reg::NESTCOUNT
                ) {
                    return None;
                }
                self.lead_devices.counts[0] += 1;
            }
            Row::Ctsi if matches!(off, MTPCR | MTPLR | MTCR) => {
                let value = self.d.ctsi.peek_at(off, step) & w.value_mask();
                self.lead_keep(Kept::Timer {
                    dev,
                    step,
                    off,
                    w,
                    origin: *origin,
                });
                return Some(value);
            }
            Row::Cbus => {
                let c = &self.d.uif.cbus;
                let k = Kept::Bus {
                    polls: c.n_busy_polls,
                    txn: c.txn_polls,
                };
                self.lead_keep(k);
            }
            _ => return None,
        }
        Some(self.lead_read_now(dev, off, w, *origin, step))
    }

    /// The lead's read of `w` at `pa`, offset `off` of the NOR die, where the die is busy past this step: made, and kept.
    /// `None` with the switch off, where a probe looks at each such access, or the poll detector may have a line to say.
    #[inline(never)]
    fn lead_chip(&mut self, pa: u32, dev: DevId, off: u32, w: Width, origin: &Origin) -> Option<u32> {
        let (step, die) = (self.lead_now, &self.d.nor.nor);
        let n = u32::try_from(self.lead_devices.kept.len()).ok()?.saturating_add(1);
        if !self.levers.lead_busy_chip
            || die.poll_key().is_none()
            || die.next_edge(step).is_some_and(|e| e <= step)
            || self.obs.probe.get().is_some_and(Probe::wants_mmio)
            || !self.obs.poll.read_may_wait(origin.pc, pa, n)
        {
            return None;
        }
        let before = self.d.nor.read_mark();
        let value = self.lead_read_now(dev, off, w, *origin, step);
        let read = PollRead {
            pc: origin.pc,
            addr: pa,
            value,
            size: w.bytes(),
        };
        self.lead_keep(Kept::Chip { before, read });
        Some(value)
    }

    /// The read of `w` at byte offset `off` of device `dev`, made as step `step`'s.
    fn lead_read_now(&mut self, dev: DevId, off: u32, w: Width, origin: Origin, step: u64) -> u32 {
        let a = self.lead_access(off, w, AccessKind::Read, origin, step);
        self.d.due_moved |= crate::dues::of(dev, false);
        self.view.counters_mut().n_reads += 1;
        self.d.read_dev(dev, &a, &mut self.stores, &mut self.cx.fx) & w.value_mask()
    }

    /// The lead's full write of `value` (`w`) at `pa`: whether the lead kept it (the module doc).
    pub(crate) fn lead_device_write(&mut self, pa: u32, w: Width, value: u32, origin: &Origin) -> bool {
        let Some((dev, off)) = self.lead_device(pa, w) else {
            return false;
        };
        let kept = if dev == id::OSMO {
            self.lead_trace(off, w, value, origin)
        } else {
            controller(dev).and_then(|fiq| self.lead_depth(dev, fiq, off, w, value, origin))
        };
        let Some(kept) = kept else { return false };
        self.lead_keep(kept);
        true
    }

    /// A write into the trace window held back: `None` where a close would print, or the row is off.
    fn lead_trace(&self, off: u32, w: Width, value: u32, origin: &Origin) -> Option<Kept> {
        let o = self.d.osmo.as_ref()?;
        let prints = o.print && o.config().port_of(off) == CMD_PORT;
        (self.d.mcu_quiet & Row::Osmo.bit() != 0 && !prints).then_some(Kept::Trace {
            step: self.lead_now,
            off,
            w,
            value: value & w.value_mask(),
            origin: *origin,
        })
    }

    /// A controller's depth written: made, and taken back at once where its line moved, which refuses it.
    fn lead_depth(&mut self, dev: DevId, fiq: bool, off: u32, w: Width, value: u32, origin: &Origin) -> Option<Kept> {
        let bank = (off / BANK) as usize;
        if self.d.mcu_quiet & Row::IcvNest.bit() == 0
            || bank >= MAX_BANKS
            || !matches!(off % BANK, reg::FORBID | reg::PERMIT | reg::NESTCOUNT)
        {
            return None;
        }
        let c = icv(&mut self.d, fiq);
        let (depth, stray, line) = (c.nest[bank], c.n_stray_permits, c.line());
        let a = self.lead_access(off, w, AccessKind::Write, *origin, self.lead_now);
        self.d.write_dev(dev, &a, value, &mut self.stores, &mut self.cx.fx);
        let c = icv(&mut self.d, fiq);
        if c.line() != line {
            (c.nest[bank], c.n_stray_permits) = (depth, stray);
            return None;
        }
        self.d.due_moved |= crate::dues::of(dev, true);
        self.view.counters_mut().n_writes += 1;
        Some(Kept::Depth {
            fiq,
            bank,
            depth,
            stray,
        })
    }

    /// The kept accesses whose place in the journal is `len` or past it undone, newest first: a depth or a count put
    /// back, one held back or to be made again forgotten (`Fab::lead_undo`).
    pub(crate) fn lead_devices_undo(&mut self, len: usize) {
        while let Some((_, k)) = self.lead_devices.kept.pop_if(|(at, _)| *at as usize >= len) {
            match k {
                Kept::Depth {
                    fiq,
                    bank,
                    depth,
                    stray,
                } => {
                    let c = icv(&mut self.d, fiq);
                    (c.nest[bank], c.n_stray_permits) = (depth, stray);
                }
                Kept::Bus { polls, txn } => {
                    let c = &mut self.d.uif.cbus;
                    (c.n_busy_polls, c.txn_polls) = (polls, txn);
                }
                Kept::Chip { before, .. } => self.d.nor.take_back(&before),
                Kept::Trace { .. } | Kept::Timer { .. } => {}
            }
        }
    }

    /// The lead's end: the writes held back and the reads to be made again made, oldest first, each at its step's time.
    pub(crate) fn lead_devices_end(&mut self) {
        self.lead_devices.on = false;
        for i in 0..self.lead_devices.kept.len() {
            let kind = match self.lead_devices.kept[i].1 {
                Kept::Depth { .. } => 1,
                Kept::Trace {
                    step,
                    off,
                    w,
                    value,
                    origin,
                } => {
                    let a = self.lead_access(off, w, AccessKind::Write, origin, step);
                    self.d.write_dev(id::OSMO, &a, value, &mut self.stores, &mut self.cx.fx);
                    self.view.counters_mut().n_writes += 1;
                    2
                }
                Kept::Timer {
                    dev,
                    step,
                    off,
                    w,
                    origin,
                } => {
                    // for the clocks and the counts alone: a DSP's access since may have brought the count further
                    self.lead_read_now(dev, off, w, origin, step);
                    3
                }
                Kept::Bus { .. } => 4,
                Kept::Chip { read: r, .. } => {
                    // it says nothing, by the check before the read was made
                    self.obs.poll.read(&mut self.cx.fx, r.pc, r.addr, r.value, r.size, 0);
                    5
                }
            };
            self.lead_devices.counts[kind] += 1;
        }
        self.lead_devices.kept.clear();
    }
}
