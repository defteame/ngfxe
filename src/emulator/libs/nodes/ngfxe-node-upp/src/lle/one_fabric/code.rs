// SPDX-License-Identifier: MPL-2.0

//! The code the node owes: the stores' watch hits as the DSP's and the MCU's program ranges (`CodeWrites`), handed to
//! each processor.

use alloc::vec::Vec;

use super::*;

impl Fab {
    /// Turns the stores' watch hits into the code the node owes: the DSP's program ranges (fetchable regions) and the
    /// MCU's (executable regions) that show each written store range. Nothing without the one fabric.
    ///
    /// The regions for a store are found once per run of hits to it (a DMA transfer writes thousands of words one at a
    /// time); the ranges and their order are as if every region were checked.
    pub(crate) fn route_code_writes(&mut self) {
        let Some(d) = self.dsp.as_deref_mut() else { return };
        if !self.stores.has_hits() {
            return;
        }
        let Lead3Instance {
            views,
            roles,
            dsp_code,
            arm_code,
            ..
        } = d;
        let (mem, mcu) = (&views[MEM], &self.view);
        // the store the last hit wrote, and the code regions backed by it
        let mut cur: Option<StoreId> = None;
        let (mut mem_at, mut mcu_at): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        self.stores.take_hits(|(store, off, len)| {
            if cur != Some(store) {
                cur = Some(store);
                mem_at.clear();
                mcu_at.clear();
                let backed = |r: &Region| r.backing.is_some_and(|b| b.store == store);
                mem_at.extend(
                    mem.regions()
                        .iter()
                        .zip(roles.iter())
                        .enumerate()
                        .filter(|(_, (r, role))| role.fetchable() && backed(r))
                        .map(|(i, _)| i),
                );
                mcu_at.extend(
                    mcu.regions()
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.exec_ok && backed(r))
                        .map(|(i, _)| i),
                );
            }
            let (lo, hi) = (u64::from(off), u64::from(off) + u64::from(len));
            for &i in &mem_at {
                if let Some((s, e)) = mem.regions().get(i).and_then(|r| shows(r, store, lo, hi)) {
                    dsp_code.push(s, e);
                }
            }
            for &i in &mcu_at {
                if let Some((s, e)) = mcu.regions().get(i).and_then(|r| shows(r, store, lo, hi)) {
                    arm_code.push(s, e);
                }
            }
        });
    }

    /// Owes the DSP the program ranges that show store `store`'s bytes `[off, off + len)`, as if they were written: a
    /// translated run may have written there without a word to the stores.
    #[cfg(mcu_xlat)]
    pub(crate) fn owe_dsp_code(&mut self, store: StoreId, off: u32, len: u32) {
        let Some(d) = self.dsp.as_deref_mut() else { return };
        let (lo, hi) = (u64::from(off), u64::from(off) + u64::from(len));
        for (r, role) in d.views[MEM].regions().iter().zip(d.roles.iter()) {
            if role.fetchable()
                && let Some((s, e)) = shows(r, store, lo, hi)
            {
                d.dsp_code.push(s, e);
            }
        }
    }

    /// Hands `f` the program bytes at which the DSP may fetch store `store`'s bytes `[lo, hi)`.
    pub(crate) fn dsp_sees(&self, store: StoreId, (lo, hi): (u32, u32), mut f: impl FnMut(AddrRange)) {
        let Some(d) = self.dsp.as_deref() else { return };
        for (r, role) in d.views[MEM].regions().iter().zip(d.roles.iter()) {
            if role.fetchable()
                && let Some((s, e)) = shows(r, store, u64::from(lo), u64::from(hi))
            {
                f(AddrRange::at(u64::from(s), u64::from(e - s)));
            }
        }
    }

    /// Owes the ARM the code its view shows of store `store`'s bytes `[lo, hi)`, where it executes from there.
    pub(crate) fn owe_arm_code(&mut self, store: StoreId, (lo, hi): (u32, u32)) {
        let Some(d) = self.dsp.as_deref_mut() else { return };
        for r in self.view.regions().iter().filter(|r| r.exec_ok) {
            if let Some((s, e)) = shows(r, store, u64::from(lo), u64::from(hi)) {
                d.arm_code.push(s, e);
            }
        }
    }

    /// Hands the ARM the code the node owes it (the one fabric only). The ARM's `invalidate_code` drops nothing (mGBA's
    /// fetch reads the backing each time); the call keeps any decode cache there correct.
    pub(crate) fn hand_arm_code(&mut self, cpu: &mut dyn Processor) {
        self.route_code_writes();
        if let Some(d) = self.dsp.as_deref_mut()
            && d.arm_code.owed()
        {
            d.arm_code.take(MCU_SPACE, |r| cpu.invalidate_code(r));
        }
    }

    /// Hands the ARM only the code already owed (`arm_code`), without routing new hits. The MCU's code pages take it
    /// before the plain batch's next step (`Fab::hand_code_writes`): a run of agent 1 that ends at its horizon or its
    /// `IDLE` leaves its writes owed until its next run, and the MCU may run first.
    pub(crate) fn hand_owed_arm_code(&mut self, cpu: &mut dyn Processor) {
        if let Some(d) = self.dsp.as_deref_mut()
            && d.arm_code.owed()
        {
            d.arm_code.take(MCU_SPACE, |r| cpu.invalidate_code(r));
        }
    }

    /// Everything owed to both processors from here (a load, a power-on): the pre-decoded code goes whole.
    pub(crate) fn owe_all_code(&mut self) {
        if let Some(d) = self.dsp.as_deref_mut() {
            d.dsp_code.flush();
            d.arm_code.flush();
        }
    }
}

/// The addresses region `r` shows store `store`'s bytes `[lo, hi)` at, when it is backed there.
fn shows(r: &Region, store: StoreId, lo: u64, hi: u64) -> Option<(u32, u32)> {
    let b = r.backing?;
    if b.store != store {
        return None;
    }
    let (rlo, rhi) = (u64::from(b.offset), u64::from(b.offset) + u64::from(r.size));
    (lo < rhi && rlo < hi).then(|| {
        let s = lo.max(rlo) - rlo + u64::from(r.base);
        let e = hi.min(rhi) - rlo + u64::from(r.base);
        (s as u32, e.min(u64::from(u32::MAX)) as u32)
    })
}

impl UppNode {
    /// Hands each program range another master or a device wrote since the last call to `f` (the core's
    /// [`Processor::invalidate_code`]), and forgets it. Called before agent 1 runs and when its run yields
    /// ([`ngfxe_emu_core::StepCrossing::yield_after_step`]). Nothing without the one fabric.
    pub fn dsp_code(&mut self, mut f: impl FnMut(AddrRange)) {
        let (cpu, fab) = (&mut self.cpu, &mut self.fab);
        fab.hand_arm_code(cpu);
        if let Some(d) = fab.dsp.as_deref_mut() {
            d.dsp_code.take(PROGRAM_SPACE, &mut f);
        }
    }
}
