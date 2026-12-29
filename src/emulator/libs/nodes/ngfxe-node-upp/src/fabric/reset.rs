// SPDX-License-Identifier: MPL-2.0

//! The UPP's and the DSP's reset, and the RAMs zeroed.

use super::*;

impl Fab {
    /// The UPP's reset with CTSIARR's cause `arr_cause`: every block to its power-on state, in order.
    pub(crate) fn upp_reset(&mut self, arr_cause: u16) {
        let kind = ResetKind::PowerOn;
        let arr = arr_cause & ctsi::ARR_RESET_CMDS;
        self.upp.n_resets = self.upp.n_resets.wrapping_add(1);
        if arr != 0 {
            self.upp.n_sw_resets = self.upp.n_sw_resets.wrapping_add(1);
        }
        Device::reset(&mut self.d.ctsi, kind, &mut self.cx);
        self.drain();
        for i in 0..3 {
            Device::reset(&mut self.d.pll[i], kind, &mut self.cx);
            self.drain();
        }
        self.d.uif.reset_with(&mut self.cx);
        if let Some(w) = self.d.wave.as_deref_mut() {
            w.reset();
        }
        self.drain();
        Device::reset(&mut self.d.pup, kind, &mut self.cx);
        // the board's lights on pins as the reset left the latches (it fires no observer)
        self.d.outputs.resample(&self.d.pup, &self.d.uem, self.cx.now);
        self.drain();
        Device::reset(&mut self.d.simif, kind, &mut self.cx);
        self.drain();
        Device::reset(&mut self.brain, kind, &mut self.cx);
        self.drain();
        self.d.resetpath.reset_state();
        Device::reset(&mut self.d.accif, kind, &mut self.cx);
        if let Some(x) = self.d.xbus.as_deref_mut() {
            x.telephone = crate::telephone::Telephone::new();
        }
        self.drain();
        Device::reset(&mut self.d.ebusc, kind, &mut self.cx);
        Device::reset(&mut self.d.mmi, kind, &mut self.cx);
        Device::reset(&mut self.d.dspmif, kind, &mut self.cx);
        if let Some(w) = self.d.stwire.as_mut() {
            Device::reset(&mut w.testif, kind, &mut self.cx);
        }
        self.drain();
        for s in &mut self.d.scratch {
            s.store.fill(0);
        }
        // LLE mode's RHEA latch is cleared like the scratch blocks (crate::lle::rhea)
        if let Some(r) = self.d.rhea.as_deref_mut() {
            r.latch.reset();
        }
        // LLE mode's own blocks (crate::lle)
        if let Some(l) = self.d.lle.as_deref_mut() {
            l.upp_reset(&mut self.cx, self.stores.bytes(self.ids.mdi));
            // the RF die's reset line as PUP's reset left it (its observer hears no reset)
            l.rf.resample(&self.d.pup);
        }
        {
            let d = &mut self.d;
            let (sfs, cc1) = (d.ctsi.sfs, d.ctsi.cc1);
            let mut k = d.card.as_deref_mut().map(Contacts);
            let mut c = SimifCx::of(&mut self.cx);
            d.simif.clock(&mut c, sfs, cc1 & ctsi::CC1_SIM_CLOCK != 0, k.as_mut());
        }
        self.drain();
        {
            let d = &mut self.d;
            let (sugr, cbcreg) = (
                d.uem.reg[ngfxe_pmic_uem::reg::SUGR],
                d.uem.reg[ngfxe_pmic_uem::reg::CBCREG],
            );
            let mut k = d.card.as_deref_mut().map(Contacts);
            d.simif.supply(&mut self.cx, sugr, cbcreg, k.as_mut());
        }
        self.drain();
        self.d.ctsi.set_reset_cause(arr);
        self.place_vectors();
    }

    /// Lays the boot ROM's eight vectors at `0x00–0x1F` (checked in `tests/tests/assembled_firmware.rs`).
    pub(crate) fn place_vectors(&mut self) {
        let off = 0u32.wrapping_sub(self.pdram_base) as usize;
        if let Some(b) = self
            .stores
            .bytes_mut(self.ids.pdram)
            .get_mut(off..off + bootrom::VECTORS.len())
        {
            b.copy_from_slice(&bootrom::VECTORS);
        }
    }

    /// The DSP's reset with the UPP's: silence, then a fresh model keeping its wiring.
    pub(crate) fn dsp_reset(&mut self) {
        let now = self.cx.now;
        self.with_dsp_ports(now, |dsp, p| dsp.reset(now, p));
    }

    /// The DSP falls silent (power off).
    pub(crate) fn dsp_silence(&mut self) {
        let now = self.cx.now;
        self.with_dsp_ports(now, |dsp, p| dsp.silence(now, p));
    }

    /// Lends `f` the DSP slot with every port it holds at machine tick `now` (the API-RAM, bank-peek, SSSR-latch and
    /// sleep-port back doors), then drains. DSPMIF's hook lends the same ports but the bank (`crate::ports::DspHook`).
    pub(super) fn with_dsp_ports(
        &mut self,
        now: u64,
        f: impl FnOnce(&mut crate::slot::DspSlot, &mut DspPorts<'_, UppWiring<'_>>),
    ) {
        let d = &mut self.d;
        let sys = d.ctsi.sssr;
        let Some((ram, others)) = self.stores.split_mut(d.mdi_store) else {
            return;
        };
        let mut mdi = MdiRam { win: &mut d.mdi, ram };
        let peek = ViewPeek {
            view: &self.view,
            stores: others,
        };
        let mut sleep = CtsiSleep(&mut d.ctsi);
        let mut voices = Voices(&mut d.audio);
        let mic = MicIn { mic: &d.mic, now };
        let air = if d.net_on { Some(&mut *d.net) } else { None };
        let mut p = DspPorts::<UppWiring<'_>> {
            mdi: &mut mdi,
            sys_select: Some(sys),
            sleep: Some(&mut sleep),
            air,
            voices: Some(&mut voices),
            mcu_peek: Some(&peek),
            mic: Some(&mic),
            fx: &mut self.cx.fx,
        };
        f(&mut d.dsp, &mut p);
        self.drain();
    }

    /// Zeroes every volatile memory at power-on ([`StoreIds::volatile`]). In the one fabric the DSP window is the small
    /// banks' store, and the DSP's internal RAM is zeroed too \[S\], for a deterministic power-on.
    pub(crate) fn zero_rams(&mut self) {
        let iram = self.dsp.as_deref().map(|d| d.iram);
        for id in self.ids.volatile().into_iter().chain(iram) {
            self.stores.bytes_mut(id).fill(0);
            let n = self.stores.bytes(id).len() as u32;
            self.stores.mark_dirty(id, 0, n);
        }
        self.owe_all_code();
    }

    /// A line to stdout or stderr, in order with the models'.
    pub(crate) fn line(&mut self, stream: Stream, args: core::fmt::Arguments<'_>) {
        self.cx.fx.print(stream, args);
    }
}
