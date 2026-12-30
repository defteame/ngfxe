// SPDX-License-Identifier: MPL-2.0

//! The edge schedule and the timer arithmetic, LLE mode's timing engine kept in step, and the tick, the due and the
//! quiet ticks.

use super::*;

impl Ctsi {
    // --- the edge schedule and the timer arithmetic --------------------------------------------------

    fn schedule(&self) -> CeilEdgeSchedule {
        CeilEdgeSchedule {
            t0: self.t0,
            clk_m: nz(self.clk_m),
            clk_in: nz(u64::from(self.clk_in)),
        }
    }

    fn edges_by(&self, now: u64) -> u64 {
        self.schedule().edges_by(now)
    }

    pub(super) fn edge_at(&self, e: u64) -> u64 {
        self.schedule().edge_at(e)
    }

    /// The timer at `now`, closed form, changing nothing.
    fn project(&self, now: u64) -> Proj {
        let mut o = Proj {
            mtpcr: self.mtpcr,
            mtcr: self.mtcr,
            ..Proj::default()
        };
        if now < self.next_edge {
            return o;
        }
        let k = self.edges_by(now).wrapping_sub(self.edges_done);
        if k == 0 {
            return o;
        }
        o.edges = k;
        let first = u64::from(self.mtpcr) + 1;
        if k < first {
            // k <= mtpcr, so it fits and does not underflow
            o.mtpcr = self.mtpcr.wrapping_sub(k as u16);
            return o;
        }
        let per = u64::from(self.mtplr) + 1;
        let rest = k - first;
        o.incs = 1 + rest / per;
        o.mtpcr = (u64::from(self.mtplr) - rest % per) as u16;
        if self.mt_start.0 == Some(false) {
            o.incs = 0;
            return o;
        }
        o.mtcr = ((u32::from(self.mtcr) + (o.incs % 0x10000) as u32) & 0xFFFF) as u16;
        let mut dist = u64::from(self.mtitr.wrapping_sub(self.mtcr));
        if dist == 0 {
            dist = 0x10000;
        }
        if o.incs >= dist {
            o.matches = 1 + (o.incs - dist) / 0x10000;
        }
        o
    }

    /// MTPCR and MTCR as they would read at `now`, changing nothing.
    #[must_use]
    pub fn timer_peek(&self, now: u64) -> (u16, u16) {
        let p = self.project(now);
        (p.mtpcr, p.mtcr)
    }

    /// SCC as it would read at `now`, changing nothing. In LLE mode the projection follows the restart after each
    /// arrival ([`tdma`]).
    #[must_use]
    pub fn scc_peek(&self, now: u64) -> u32 {
        let p = self.project(now);
        match self.lle.as_deref() {
            None => ((u64::from(self.scc).wrapping_add(p.edges)) & u64::from(SCC_MASK)) as u32,
            Some(h) => scc_after(self.scc, self.ret, h.tdma.scc_restart, p.edges),
        }
    }

    /// HLE mode's SCC on by `edges`, latching 0x407 at each arrival at RET and calling the DSP's port
    /// ([`RegEventPort::regevent`]) after it. An arrival is SCC stepping onto RET, so a RET equal to SCC is a lap away.
    /// LLE mode's is [`Ctsi::scc_advance_lle`].
    fn scc_advance<P: CtsiPorts + ?Sized>(&mut self, mut edges: u64, fx: &mut Effects, ports: &mut P) {
        while edges != 0 {
            let mut dist = self.ret.wrapping_sub(self.scc) & SCC_MASK;
            if dist == 0 {
                dist = SCC_MOD;
            }
            if edges < u64::from(dist) {
                self.scc = ((u64::from(self.scc).wrapping_add(edges)) & u64::from(SCC_MASK)) as u32;
                return;
            }
            edges -= u64::from(dist);
            self.scc = self.ret;
            self.n_regev = self.n_regev.wrapping_add(1);
            fx.raise(NetId(IRQ_REG_TIME_EVENT as u16));
            ports.regevent(self.ret);
        }
    }

    /// LLE mode's sleep clock over `edges` input edges after edge `done`, with the registered events [`tdma`] describes.
    /// SCC restarts after each arrival at RET, so arrivals come `RET + 1` edges apart; the first counts from where SCC
    /// stands, a RET equal to SCC a lap away, as in HLE mode. An arrival raises the MCU's `0x407` and the DSP's
    /// `HW_DSPRegEventTimeInt` (`0x41F`) \[D: the DSP's v9 handles IIDR5 bits 8–11 and writes RET\], captures the timing
    /// engine's counters, raises `HW_LatchTimingInt`, and schedules a load the DSP armed, `SETR + 1` edges later. The
    /// engine is brought to each event's tick first, so its compares before the event act before it.
    fn scc_advance_lle<P: CtsiPorts + ?Sized>(
        &mut self,
        mut done: u64,
        mut edges: u64,
        fx: &mut Effects,
        ports: &mut P,
    ) {
        while edges != 0 {
            let Some(h) = self.lle.as_deref() else { return };
            let (restart, load_in) = (h.tdma.scc_restart, u64::from(h.tdma.load_in));
            let (to_arrival, to_load) = self.scc_distances(&h.tdma);
            let d = to_arrival.min(to_load);
            let n = d.min(edges);
            self.scc = if restart {
                ((n - 1) & u64::from(SCC_MASK)) as u32
            } else {
                ((u64::from(self.scc) + n) & u64::from(SCC_MASK)) as u32
            };
            if let Some(h) = self.lle.as_deref_mut() {
                h.tdma.scc_restart = false;
                if load_in != 0 {
                    h.tdma.load_in = u32::try_from(load_in - n).unwrap_or(0);
                }
            }
            done = done.wrapping_add(n);
            edges -= n;
            if n < d {
                return;
            }
            let t = self.edge_at(done);
            self.tdma_sync(t, fx);
            let mut out = tdma::Raised::default();
            if d == to_load
                && let Some(h) = self.lle.as_deref_mut()
            {
                h.tdma.load(&h.latch, t, &mut out);
            }
            if d == to_arrival {
                self.scc = self.ret;
                self.n_regev = self.n_regev.wrapping_add(1);
                fx.raise(NetId(IRQ_REG_TIME_EVENT as u16));
                fx.raise(NetId(dsp::IRQ_DSP_REG_EVENT as u16));
                if let Some(h) = self.lle.as_deref_mut() {
                    h.tdma.event(&h.latch, t, &mut out);
                }
                ports.regevent(self.ret);
            }
            self.tdma_raise(out, fx);
        }
    }

    /// Brings the timer and the sleep clock to `now`: 0x408 once per sync with a match, then 0x407 per arrival
    /// (deferred inside an access, applied at once from a tick). In LLE mode the sleep clock is
    /// [`Ctsi::scc_advance_lle`]'s and the timing engine comes to `now` too.
    pub(super) fn sync_to<P: CtsiPorts + ?Sized>(&mut self, now: u64, fx: &mut Effects, ports: &mut P) {
        self.sync_with(now, fx, ports, false);
    }

    /// [`Ctsi::sync_to`]. Between input edges an access always brings the timing engine along (it reads or moves it);
    /// a tick (`tick`) brings it only when one of its events is due by `now`. So an idle tick changes nothing (the
    /// audit's rule 2, checked by `lle_machine` under `Audit::Full`): the engine's counters advance lazily, and a tick
    /// the audit forces where the node skipped one would otherwise move them. At an input edge the tick is due and the
    /// engine comes along.
    fn sync_with<P: CtsiPorts + ?Sized>(&mut self, now: u64, fx: &mut Effects, ports: &mut P, tick: bool) {
        if now < self.next_edge {
            self.tdma_sync_at(now, fx, tick);
            return;
        }
        let p = self.project(now);
        if p.edges == 0 {
            self.tdma_sync_at(now, fx, tick);
            return;
        }
        self.edges_done = self.edges_done.wrapping_add(p.edges);
        self.next_edge = self.edge_at(self.edges_done.wrapping_add(1));
        self.mtpcr = p.mtpcr;
        self.mtcr = p.mtcr;
        self.n_input_edges = self.n_input_edges.wrapping_add(p.edges);
        self.n_mtcr_incs = self.n_mtcr_incs.wrapping_add(p.incs);
        if p.matches != 0 {
            self.n_match = self.n_match.wrapping_add(p.matches);
            fx.raise(NetId(IRQ_MCU_TIMER as u16));
        }
        if self.lle.is_some() {
            let done = self.edges_done.wrapping_sub(p.edges);
            self.meter_advance(done, p.edges, fx);
            self.scc_advance_lle(done, p.edges, fx, ports);
            self.tdma_sync(now, fx);
        } else {
            self.scc_advance(p.edges, fx, ports);
        }
    }

    // --- LLE mode: the timing engine (the module `tdma`) -----------------------------------

    /// The timing engine brought to `now` ([`Ctsi::tdma_sync`]); from a tick (`tick`), only when one of its events is
    /// due by then ([`tdma::Tdma::due`]; never before its start, which an access makes).
    fn tdma_sync_at(&mut self, now: u64, fx: &mut Effects, tick: bool) {
        if tick && !self.lle.as_deref().is_some_and(|h| h.tdma.due(&h.latch) <= now) {
            return;
        }
        self.tdma_sync(now, fx);
    }

    /// The timing engine brought to `now` (LLE mode; nothing in HLE mode), started at the CTSI's epoch on its clocks on
    /// first use; its raises through `fx`, the DSP-only one set in the pending latch.
    fn tdma_sync(&mut self, now: u64, fx: &mut Effects) {
        let (t0, machine_hz, sys_hz) = (self.t0, self.machine_hz, self.sys_hz);
        let Some(h) = self.lle.as_deref_mut() else { return };
        if !h.tdma.started() {
            h.tdma.start(&h.latch, t0, machine_hz, sys_hz);
        }
        let mut out = tdma::Raised::default();
        h.tdma.sync(&h.latch, now, &mut out);
        self.tdma_raise(out, fx);
    }

    /// The timing engine's raises: through `fx` for the sources the fabric knows (as the block's own raises), and the
    /// DSP-only SCSBFTCR source (IIDR6 bit 1, no id) set in the pending latch here, with the lines marked stale.
    fn tdma_raise(&mut self, out: tdma::Raised, fx: &mut Effects) {
        if out.is_empty() {
            return;
        }
        for id in out.ids() {
            fx.raise(NetId(id as u16));
        }
        if out.scsb() {
            self.pending[tdma::SCSB_GROUP] |= tdma::SCSB_BIT;
            self.ever_raised[tdma::SCSB_GROUP] |= tdma::SCSB_BIT;
            self.scsb_owed = self.scsb_owed.saturating_add(1);
            fx.touch();
        }
    }

    /// The `SCSBFTCR` matches since the last call (LLE mode), each owing the SCU's scheduled frame
    /// (`crate::scu::Scu::scheduled`). The UPP node takes them in the step of the match, before the DSP's handler of
    /// IIDR6 bit 1 can load the next frame \[D: the handler runs at the DSP's next instruction at the earliest, the
    /// node's device phase ending the step\]: the touch above makes that phase run.
    pub fn take_scsb_matches(&mut self) -> u32 {
        core::mem::take(&mut self.scsb_owed)
    }

    /// The sync a register handler makes: its arrivals kept for the access to deliver (the handler cannot take the
    /// port; nothing happens between them and the access's end).
    pub(super) fn sync(&mut self, now: u64, fx: &mut Effects) {
        let mut found = RegEvents::default();
        self.sync_to(now, fx, &mut found);
        self.regev.count = self.regev.count.wrapping_add(found.count);
        if found.count != 0 {
            self.regev.ret = found.ret;
        }
    }

    // --- the timed half ----------------------------------------------------------------------------------------------

    /// A tick at `now`, outside any access: the timer and the sleep clock synced (each `SCC == RET` arrival to
    /// [`RegEventPort::regevent`]), then one 0x40F when the call timer's period is up. The holder applies the raises at
    /// once. In LLE mode the timing engine comes along only when one of its events is due, so an idle tick changes
    /// nothing.
    pub fn tick<P: CtsiPorts + ?Sized>(&mut self, now: u64, fx: &mut Effects, ports: &mut P) {
        self.sync_with(now, fx, ports, true);
        if self.ct_running && now >= self.ct_next {
            let p = self.call_timer_period();
            self.ct_next = self.ct_next.wrapping_add(p);
            if self.ct_next <= now {
                self.ct_next = now.wrapping_add(p);
            }
            self.n_ct_ticks = self.n_ct_ticks.wrapping_add(1);
            fx.raise(NetId(IRQ_CALL_TIMER as u16));
        }
    }

    /// The next input edge, or the call timer's next period if sooner while it runs. In LLE mode also the timing
    /// engine's next event ([`tdma::Tdma::due`]).
    #[must_use]
    pub fn tick_due(&self) -> u64 {
        let mut due = self.next_edge;
        if self.ct_running && self.ct_next < due {
            due = self.ct_next;
        }
        if let Some(h) = self.lle.as_deref() {
            due = due.min(h.tdma.due(&h.latch));
        }
        due
    }

    /// The next tick at which a tick acts, for a node that skips the ticks between (the TIKU node; the UPP's ticks
    /// every input edge, [`Ctsi::tick_due`]): the input edge at which the MCU timer matches (`project`'s count) or the
    /// sleep clock arrives at RET or loads, the call timer's period while it runs, the timing engine's next event and
    /// the sleep clock meter's end (LLE mode). A tick before it only takes input edges, which raise nothing another
    /// model or a processor sees at once; such a node takes them as their own ticks would have ([`Ctsi::settle`])
    /// before each tick and each save.
    #[must_use]
    pub fn acting_due(&self) -> u64 {
        // the edges, counted from the last taken, to the timer's next match: its first increment after MTPCR + 1, each
        // next MTPLR + 1 later, the match at the increment that brings MTCR to MTITR
        let first = u64::from(self.mtpcr) + 1;
        let per = u64::from(self.mtplr) + 1;
        let dist = match self.mtitr.wrapping_sub(self.mtcr) {
            0 => 0x10000,
            d => u64::from(d),
        };
        let r_match = first.saturating_add(clock::mul_sat(dist - 1, per));
        // the sleep clock's next arrival (HLE mode: SCC stepping onto RET, a RET equal to SCC a lap away) or load
        let (to_arrival, to_load) = match self.lle.as_deref() {
            Some(h) => self.scc_distances(&h.tdma),
            None => match self.ret.wrapping_sub(self.scc) & SCC_MASK {
                0 => (u64::from(SCC_MOD), u64::MAX),
                d => (u64::from(d), u64::MAX),
            },
        };
        let acts = r_match.min(to_arrival).min(to_load).min(self.meter_left());
        let mut due = self.edge_at(self.edges_done.saturating_add(acts));
        if self.ct_running {
            due = due.min(self.ct_next);
        }
        if let Some(h) = self.lle.as_deref() {
            due = due.min(h.tdma.due(&h.latch));
        }
        due
    }

    /// The next tick at which the timing engine acts, the part of [`Ctsi::acting_due`] a write of the DSP's can move:
    /// `u64::MAX` for none, and in HLE mode.
    #[must_use]
    pub fn engine_due(&self) -> u64 {
        self.lle.as_deref().map_or(u64::MAX, |h| h.tdma.due(&h.latch))
    }

    /// The block's next acting tick where a read of a timing register at tick `now` is known quiet before it is made,
    /// for a node whose quiet window ends at tick `end`: the timing engine runs (the block's first access starts it; never in
    /// HLE mode), and nothing acts by `now` nor before `end`, by the due the node goes by (`acting`:
    /// [`Ctsi::acting_due`], else [`Ctsi::tick_due`]). The read's sync then takes edges that raise nothing and move no
    /// output, and the due stays.
    #[must_use]
    pub fn read_quiet_until(&self, acting: bool, now: u64, end: u64) -> Option<u64> {
        let due = if acting { self.acting_due() } else { self.tick_due() };
        let runs = self.lle.as_deref().is_some_and(|h| h.tdma.started());
        (runs && due > now && due >= end).then_some(due)
    }

    /// The first input edge after tick `now`, whether or not the edges by then are taken: where the sleep of a machine
    /// ends that takes a tick at every edge, for a node whose quiet window passes over them ([`Ctsi::acting_due`]).
    #[must_use]
    pub fn edge_after(&self, now: u64) -> u64 {
        if now < self.next_edge {
            return self.next_edge;
        }
        self.edge_at(self.edges_by(now).wrapping_add(1))
    }

    /// The input edges by tick `now` that a node's skipped ticks left ([`Ctsi::acting_due`]), taken as their own ticks
    /// would have taken them: a tick at the last of them, so the timer and the sleep clock in closed form and the
    /// timing engine synced to that edge's tick, not to `now`. With none left, nothing. Between the edges and `now`
    /// nothing acts, so a node calls it before its tick at `now` and before a save, which then holds the bytes a tick at
    /// every edge leaves.
    pub fn settle<P: CtsiPorts + ?Sized>(&mut self, now: u64, fx: &mut Effects, ports: &mut P) {
        if now < self.next_edge {
            return;
        }
        let by = self.edges_by(now);
        if by > self.edges_done {
            self.sync_with(self.edge_at(by), fx, ports, true);
        }
    }

    /// The sleep clock's distances, in its edges, to its next arrival at RET and to the timing engine's armed load
    /// (`u64::MAX` with none armed), as `tdma` stands (LLE mode): after a restart the arrival is RET + 1 edges away,
    /// else RET − SCC, 0 being a whole period ([`SCC_MOD`]).
    fn scc_distances(&self, tdma: &tdma::Tdma) -> (u64, u64) {
        let to_arrival = if tdma.scc_restart {
            1 + u64::from(self.ret)
        } else {
            match self.ret.wrapping_sub(self.scc) & SCC_MASK {
                0 => u64::from(SCC_MOD),
                d => u64::from(d),
            }
        };
        let to_load = if tdma.load_in != 0 {
            u64::from(tdma.load_in)
        } else {
            u64::MAX
        };
        (to_arrival, to_load)
    }

    /// What a tick may move that another model or a processor reads, as it stands ([`Outputs`]); no sync.
    #[inline]
    #[must_use]
    pub fn outputs(&self) -> Outputs {
        Outputs {
            pending: core::array::from_fn(|g| self.pending_of(g)),
            requests: self.dsp_requests(),
            mcu: (self.irq_active(), self.fiq_active(), self.mcu_clock_on()),
            sssr: self.system_select(),
            rtc: self.dsp_half().map_or(0, |h| h.rtc),
            engine: self.tdma_outputs().unwrap_or_default(),
        }
    }

    /// The part of [`Ctsi::outputs`] a tick can move, asked on both sides of one: the pending words and the timing
    /// engine's lines and pulses. The rest hangs on these and on registers only an access or the MCU's step writes.
    #[inline]
    #[must_use]
    pub fn ticked(&self) -> ([u16; GROUPS], Option<(u8, [u32; 2])>) {
        (self.pending, self.tdma_outputs())
    }

    /// The ticks that will move nothing (LLE mode; the node's quiet device phases), written into `out` up to its
    /// length. The first is `from`; each next is the block's due after the one before plus `late` (the audit's
    /// control), or `others` when sooner. A tick qualifies while it only takes input edges: no MCU timer match, no
    /// sleep clock arrival or armed load, no call timer period, and no event of the timing engine (compares, loads,
    /// lines, pulses). None is at or past `bound` or `others`. Returns the count and the first tick not written (at most
    /// `bound` and `others`); empty outside LLE mode or before the engine started.
    ///
    /// [`Ctsi::tick`]'s own steps decide it: `project` raises only on a match, the sleep clock acts only at an arrival
    /// or a load, and the call timer only at its period. The timing engine's next match stays at its machine tick while
    /// no access and no load moves its registers or its counters ([`tdma::Tdma::due`]), so every tick is weighed
    /// against the one due. The block itself does not move.
    #[must_use]
    pub fn quiet_ticks(&self, from: u64, others: u64, late: u64, bound: u64, out: &mut [u64]) -> (usize, u64) {
        let Some(h) = self.lle.as_deref() else {
            return (0, from);
        };
        if !h.tdma.started() {
            return (0, from);
        }
        // the edges, counted from the last taken, to the timer's next match: its first increment after MTPCR + 1, each
        // next MTPLR + 1 later, the match at the increment that brings MTCR to MTITR (`project`'s count)
        let first = u64::from(self.mtpcr) + 1;
        let per = u64::from(self.mtplr) + 1;
        let dist = match self.mtitr.wrapping_sub(self.mtcr) {
            0 => 0x10000,
            d => u64::from(d),
        };
        let r_match = if self.mt_start.0 == Some(false) {
            u64::MAX
        } else {
            first.saturating_add(clock::mul_sat(dist - 1, per))
        };
        // the sleep clock's next arrival or load
        let (to_arrival, to_load) = self.scc_distances(&h.tdma);
        // the first tick at which the timer, the sleep clock or its meter acts, or the call timer's period
        let edges = r_match.min(to_arrival).min(to_load).min(self.meter_left());
        let mut acts = self.edge_at(self.edges_done.saturating_add(edges));
        if self.ct_running {
            acts = acts.min(self.ct_next);
        }
        let matches = h.tdma.due(&h.latch);
        let mut taken = self.edges_done;
        let mut t = from;
        let mut n = 0;
        while n < out.len() && t < bound && t < others && t < acts && t < matches {
            // the tick at `t`: its input edges taken, if any came
            let edges = self.edges_by(t).max(taken);
            if edges == taken {
                // no edge by `t`: the tick would bring the engine along only at its later due, so nothing more
                break;
            }
            taken = edges;
            out[n] = t;
            n += 1;
            let mut due = self.edge_at(taken.saturating_add(1)).min(matches);
            if self.ct_running {
                due = due.min(self.ct_next);
            }
            t = others.min(due.saturating_add(late));
        }
        (n, t.min(bound).min(others))
    }
}
