// SPDX-License-Identifier: MPL-2.0

//! The register file (reads and writes through the table, the peek) and the accessors that [`REGS`] and LLE mode's
//! `dsp::REGS_LLE` dispatch to.

use super::*;

impl Ctsi {
    // --- the register file -------------------------------------------------------------------------------------------

    /// A register read through the table, inside the caller's bracket: the arrivals its sync found go to
    /// [`RegEventPort::regevent`] before it returns. In LLE mode the table is [`dsp::REGS_LLE`], for either master.
    pub fn read_with<P: CtsiPorts + ?Sized>(&mut self, a: &Access, fx: &mut Effects, ports: &mut P) -> u32 {
        if self.lle.is_some() {
            self.lle_note(a, false, fx);
        }
        let v = self.table().read(self, a, fx);
        core::mem::take(&mut self.regev).deliver(ports);
        v
    }

    /// A register write through the table, inside the caller's bracket. The arrivals its sync found go to `ports`, then
    /// the handler's last-act call (the acknowledge, the SIM clock or the reset path). In LLE mode the table is
    /// [`dsp::REGS_LLE`], for either master.
    pub fn write_with<P: CtsiPorts + ?Sized>(&mut self, a: &Access, v: u32, fx: &mut Effects, ports: &mut P) {
        self.call = None;
        if self.lle.is_some() {
            self.lle_note(a, true, fx);
        }
        self.table().write(self, a, v, fx);
        core::mem::take(&mut self.regev).deliver(ports);
        match self.call.take() {
            Some(Call::Ack { group, bits }) => ports.ack(group, bits),
            Some(Call::Clock { now, sfs, cc1 }) => ports.sim_clock(fx, now, sfs, cc1),
            Some(Call::Arr { pc, value }) => ports.arr_write(pc, value),
            None => {}
        }
    }

    /// A peek at tick `now`, changing nothing: every register decoded here, projected to `now`; in LLE mode the DSP
    /// half's registers too ([`dsp::DspHalf::peek`], with the timing engine's counters projected); 0 for anything else.
    #[must_use]
    pub fn peek_at(&self, off: u32, now: u64) -> u32 {
        if let Some(v) = self.lle.as_deref().and_then(|h| h.peek_engine(off, now)) {
            return v;
        }
        match off {
            ARR => u32::from(self.arr & ARR_READ_MASK),
            IMMCVR => u32::from(self.immcvr),
            FMMCVR => u32::from(self.fmmcvr),
            MTPLR => u32::from(self.mtplr),
            MTITR => u32::from(self.mtitr),
            MTPCR => u32::from(self.timer_peek(now).0),
            MTCR => u32::from(self.timer_peek(now).1),
            SCCHR => (self.scc_peek(now) >> 4) & 0xFFFF,
            SCCLR => self.scc_peek(now) & 0xF,
            RETHR => (self.ret >> 4) & 0xFFFF,
            RETLR => self.ret & 0xF,
            DSPGPTR => u32::from(self.dspgptr),
            CTCWCR => u32::from(self.ctcwcr),
            _ => (0..GROUPS as u32)
                .find_map(|g| {
                    if off == imsr(g) {
                        Some(u32::from(self.mask[g as usize]))
                    } else if off == imcr(g) {
                        Some(u32::from(!self.mask[g as usize]))
                    } else if off == iidr_off(g) {
                        // what the read answers: the latch with group 2's software interrupts
                        Some(u32::from(self.pending_of(g as usize)))
                    } else {
                        None
                    }
                })
                .or_else(|| self.lle.as_deref().and_then(|h| h.peek(off)))
                .unwrap_or(0),
        }
    }

    /// What a read of `CTSIIIDR<g+1>` or `CTSIMCUIMCR<g+1>` at byte offset `off` answers, changing nothing: the
    /// pending latch with group 2's software interrupts, or the enable mask; `None` for any other register. The MCU's
    /// waiting loop over the busy die's poll asks it whether the answers its pass read still hold.
    #[must_use]
    pub fn quiet_read(&self, off: u32) -> Option<u16> {
        (0..GROUPS).find_map(|g| {
            if off == iidr_off(g as u32) {
                Some(self.pending_of(g))
            } else if off == imcr(g as u32) {
                Some(!self.mask[g])
            } else {
                None
            }
        })
    }

    // --- register accessors ------------------------------------------------------------------------------------------

    pub(super) fn arr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.arr & ARR_READ_MASK)
    }

    pub(super) fn arr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_arr_writes = self.n_arr_writes.wrapping_add(1);
        self.call = Some(Call::Arr {
            pc: a.origin.pc,
            value: v,
        });
    }

    pub(super) fn sssr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.sssr)
    }

    pub(super) fn sssr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.sssr |= v as u16;
    }

    pub(super) fn sscr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.sssr &= !(v as u16);
    }

    pub(super) fn swdcr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.swdcr)
    }

    pub(super) fn swdcr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.swdcr = v as u16;
    }

    // the per-group registers: one handler per kind, generic over the group `G`

    /// `CTSIMCUIMSR<G+1>`'s read: the group's mask (1 = masked).
    pub(super) fn imsr_rd<const G: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.mask[G])
    }

    /// `CTSIMCUIMSR<G+1>`'s write: its ones mask.
    pub(super) fn imsr_wr<const G: usize>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.mask[G] |= v as u16;
    }

    /// `CTSIMCUIMCR<G+1>`'s read: the enable mask (the mask's complement).
    pub(super) fn imcr_rd<const G: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(!self.mask[G])
    }

    /// `CTSIMCUIMCR<G+1>`'s write: its ones unmask, and are remembered in the source audit.
    pub(super) fn imcr_wr<const G: usize>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.mask[G] &= !(v as u16);
        self.ever_unmasked[G] |= v as u16;
    }

    /// `CTSIIIDR<G+1>`'s read: the pending latch, with group 2's software interrupts.
    pub(super) fn iidr_rd<const G: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.pending_of(G))
    }

    /// `CTSIIIDR<G+1>`'s write: its ones acknowledged, and the acknowledgement owed to the ports. The DSP's leaves the
    /// sources that are the MCU's alone ([`Ctsi::mcu_alone`]).
    pub(super) fn iidr_wr<const G: usize>(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let bits = v as u16 & !self.mcu_alone(a, G);
        self.pending[G] &= !bits;
        self.call = Some(Call::Ack { group: G as u32, bits });
    }

    pub(super) fn immr_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let now = clock::ticks(a.time);
        self.last_immr_cmd = v as u16;
        let i = (v & 0xF) as usize;
        self.n_immr_cmd[i] = self.n_immr_cmd[i].wrapping_add(1);
        if v as u16 == 0x0004 && self.immcvr > 1 {
            self.n_immr_reset_absorbed = self.n_immr_reset_absorbed.wrapping_add(1);
        }
        mm_cmd(&mut self.immcvr, &mut self.n_immr_stray_pop, v);
        if self.immcvr > self.immcvr_max {
            self.immcvr_max = self.immcvr;
        }
        match v as u16 {
            0x0010 => {
                self.immr_off_pc = a.origin.pc;
                self.immr_off_at = now;
                self.n_immr_off = self.n_immr_off.wrapping_add(1);
            }
            0x0008 | 0x0004 => {
                self.immr_on_pc = a.origin.pc;
                self.immr_on_at = now;
                self.n_immr_on = self.n_immr_on.wrapping_add(1);
            }
            _ => {}
        }
        self.irq_enabled = self.immcvr == 0;
    }

    pub(super) fn fmmr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.last_fmmr_cmd = v as u16;
        let i = (v & 0xF) as usize;
        self.n_fmmr_cmd[i] = self.n_fmmr_cmd[i].wrapping_add(1);
        mm_cmd(&mut self.fmmcvr, &mut self.n_fmmr_stray_pop, v);
        self.fiq_enabled = self.fmmcvr == 0;
    }

    pub(super) fn immcvr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.immcvr)
    }

    pub(super) fn fmmcvr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.fmmcvr)
    }

    pub(super) fn mtpcr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.sync(clock::ticks(a.time), fx);
        u32::from(self.mtpcr)
    }

    pub(super) fn mtcr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.sync(clock::ticks(a.time), fx);
        u32::from(self.mtcr)
    }

    pub(super) fn mtplr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.mtplr)
    }

    pub(super) fn mtplr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        // Sync first, so the old divider applies to the time already elapsed.
        self.sync(clock::ticks(a.time), fx);
        self.mtplr = v as u16;
        if let Some(started) = &mut self.mt_start.0 {
            *started = true;
            self.mtpcr = self.mtplr;
        }
    }

    pub(super) fn mtitr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.mtitr)
    }

    pub(super) fn mtitr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.sync(clock::ticks(a.time), fx);
        self.mtitr = v as u16;
    }

    pub(super) fn scchr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.sync(clock::ticks(a.time), fx);
        (self.scc >> 4) & 0xFFFF
    }

    pub(super) fn scclr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.sync(clock::ticks(a.time), fx);
        self.scc & 0xF
    }

    pub(super) fn rethr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        (self.ret >> 4) & 0xFFFF
    }

    pub(super) fn retlr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.ret & 0xF
    }

    pub(super) fn rethr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.sync(clock::ticks(a.time), fx);
        self.ret = ((v & 0xFFFF) << 4) | (self.ret & 0xF);
        self.n_ret_mcu_writes = self.n_ret_mcu_writes.wrapping_add(1);
    }

    pub(super) fn retlr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.sync(clock::ticks(a.time), fx);
        self.ret = (self.ret & !0xF) | (v & 0xF);
        self.n_ret_mcu_writes = self.n_ret_mcu_writes.wrapping_add(1);
    }

    pub(super) fn dspgptr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.dspgptr)
    }

    pub(super) fn dspgptr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.dspgptr = v as u16;
        self.n_gptr_mcu_writes = self.n_gptr_mcu_writes.wrapping_add(1);
    }

    pub(super) fn ctcwcr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.ctcwcr)
    }

    pub(super) fn ctcwcr_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        // A new word takes effect from the next tick [S].
        self.ctcwcr = v as u16;
    }

    pub(super) fn sfs_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.sfs)
    }

    pub(super) fn sfs_set(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.sfs |= v as u16;
        self.clock_changed(clock::ticks(a.time));
    }

    pub(super) fn sfs_clr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.sfs &= !(v as u16);
        self.clock_changed(clock::ticks(a.time));
    }

    pub(super) fn cc1_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cc1)
    }

    pub(super) fn cc1_set(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.cc1_write(clock::ticks(a.time), self.cc1 | v as u16);
    }

    pub(super) fn cc1_clr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.cc1_write(clock::ticks(a.time), self.cc1 & !(v as u16));
    }

    pub(super) fn cc2_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cc2)
    }

    pub(super) fn cc2_set(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cc2 |= v as u16;
    }

    pub(super) fn cc2_clr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cc2 &= !(v as u16);
    }
}
