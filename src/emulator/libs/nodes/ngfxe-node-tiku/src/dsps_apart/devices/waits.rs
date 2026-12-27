// SPDX-License-Identifier: MPL-2.0

//! The bus's side of the C-DSP's waits on the timing engine's counter (`ngfxe_cpu_c55x::pollwait`, the switch
//! [`crate::levers::DSP_WAITS`]). The firmware times the radio by reading FTC in a loop of a read and a branch until a
//! count comes; the counter steps once in many of the loop's rounds, so the core passes the rounds between two of its
//! edges as time.
//!
//! [`Fab::counter_steady`] answers what a read gives now and until when: up to the engine's next edge or the CTSI's next
//! act, whichever comes first, and only where the read is known quiet before it is made (`crate::quiet`): the CTSI acts
//! on nothing by now nor before the quiet window's end. Nothing else moves the counter in a run: a write of the engine,
//! either DSP's or the MCU's, is an event or lies in another run.
//!
//! [`Fab::counter_reads`] leaves what the passed reads leave: the last is made on the devices at its own step, so the
//! engine and the copies of a private run stand as after the loop's own last read; the others, which found the engine
//! where the last does, add their counts and, in a first run, their entries for a run again, each at its own step. None
//! of them can stall, known quiet as they are, so none begins a bundle; and none counts in the CTSI, whose DSP half
//! counts a DSP's reads of the UPP's registers alone.

use ngfxe_emu_bus::{kind, words};
use ngfxe_emu_core::{Time, Width};
use ngfxe_ip_upp::ctsi::tdma;
use ngfxe_subsys_lead3::instance::{IO, Lead3Instance};

use super::{Played, counts_of};
use crate::dsp_views::CDSP;
use crate::fabric::{Fab, TPS, ticks};
use crate::map::{Answer, BLOCKS};
use crate::quiet::Moves;

/// The port at which DSP `d` reads the timing engine's counter.
#[cfg_attr(not(dsp_xlat), allow(dead_code, reason = "the translator's"))]
pub(crate) fn counter_port(d: &Lead3Instance) -> Option<u16> {
    d.views[IO].regions().iter().find_map(|r| {
        let ctsi = matches!(BLOCKS.get(usize::from(r.dev?.0))?.answer, Answer::Ctsi);
        let port = u16::try_from((r.base + tdma::FTC) / 2).ok()?;
        ctsi.then_some(port)
    })
}

impl Fab {
    /// The counter's word at the C-DSP's port `port` now and the core's local time until which a read gives it; `None`
    /// for every other port and where the read is not known quiet (the module doc).
    pub(crate) fn counter_steady(&mut self, port: u16) -> Option<(u16, u64)> {
        if !self.levers.dsp_waits || self.dsp_index() != CDSP || self.second.is_some() {
            return None;
        }
        // a run again that takes the accesses played, or something the read would leave
        if self.apart.copies.replay.is_some() || self.cx.fx.tracing() || !self.nothing_pending() {
            return None;
        }
        let b = words::byte_of(u32::from(port));
        let d = &mut self.dsps[CDSP];
        let ri = d.io_region(b)?;
        let r = d.views[IO].region(ri)?;
        let (dev, off) = (r.dev?, b.wrapping_sub(r.base));
        if r.kind != kind::MMIO || !r.accepts(Width::W16) || off != tdma::FTC {
            return None;
        }
        let (row, moves) = crate::quiet::port(dev, off, false)?;
        if moves != Moves::Ctsi || self.levers.quiet_rows & row.bit() == 0 {
            return None;
        }
        let now = ngfxe_ip_upp::clock::ticks(Time(ticks(self.cx.now)));
        let end = self.window();
        let due = self.d.ctsi.ctsi.read_quiet_until(self.levers.ctsi_edges, now, end)?;
        let (v, next) = self.d.ctsi.ctsi.dsp_half()?.counter_until(off, now)?;
        let until = next.min(due);
        Some((v, if until > u64::MAX / TPS { u64::MAX } else { ticks(until) }))
    }

    /// The `n` reads of `port` the bundle at `pc` made in a pass, the `i`th from the core's local time `at(i)`.
    pub(crate) fn counter_reads(&mut self, port: u16, pc: u32, n: u64, at: &dyn Fn(u64) -> u64) {
        let Some(before) = n.checked_sub(1) else { return };
        let step = |i: u64| at(i) / TPS;
        let (now, apart) = (self.cx.now, self.apart.on);
        let was = cfg!(debug_assertions).then(|| counts_of(&self.d.ctsi));
        self.cx.now = step(before);
        let v = if apart {
            self.apart_device(port, None, pc, true).and_then(Result::ok)
        } else {
            self.dsp_port(port, None, pc)
        };
        self.cx.now = now;
        debug_assert!(v.is_some(), "a passed read of port {port:#06x} that was not quiet");
        debug_assert!(
            was.is_none_or(|w| w == counts_of(&self.d.ctsi)),
            "a read of port {port:#06x} counted"
        );
        let s = &mut self.apart_w.stats.waited;
        *s = [s[0] + n, s[1] + 1];
        if before == 0 {
            return;
        }
        let c = self.dsps[CDSP].views[IO].counters_mut();
        c.n_reads = c.n_reads.wrapping_add(before);
        self.quiet_accesses = self.quiet_accesses.wrapping_add(before);
        self.ends.quiet_ports(CDSP, crate::run_ends::class(port, false), before);
        // the others' entries before the last one's: one for each read, for a run again takes them one by one. Their
        // steps say how many it finds; one of a later step among them would be left over, for the run again ends with
        // the step of the A-DSP's access
        let played = &mut self.apart.copies.played;
        if apart
            && self.apart.keep
            && let Some(last) = played.pop()
        {
            played.extend((0..before).map(|i| Played { step: step(i), ..last }));
            played.push(last);
        }
    }
}
