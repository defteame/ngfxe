// SPDX-License-Identifier: MPL-2.0

//! The translators' caches ([`XlatCaches`]): the MCU's translator and LLE mode's DSP translator, with their executors
//! and the code they compiled, given up for another machine of this process or worker and taken from one
//! (`PhoneIo::take_xlat_caches`, `PhoneIo::put_xlat_caches`); and their store kept between runs (`PhoneIo::xlat_store`,
//! `PhoneIo::put_xlat_store`): each
//! translator's records of its blocks, the MCU's in slot 0 and the DSP's in 1. Taken in, each block is checked by
//! content at its next entry (the MCU's also by its windows and its instructions seen since the poll detector's reset)
//! and runs from there, before the MCU translator's start too. Not state: a machine runs the same with them, without
//! them or with another phone's.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::XlatCaches;
use ngfxe_emu_core::xlat::store;
use ngfxe_subsys_lead3::run::DspXlat;

use crate::fabric::Fab;
use crate::mcu_xlat::McuXlat;
use crate::node::UppNode;

/// What a UPP node gives up: the MCU's translator and the DSP's.
struct UppCaches {
    mcu: Option<Box<McuXlat>>,
    dsp: Option<DspXlat<Fab>>,
}

/// This node's kind in a translators' store (`ngfxe_emu_core::xlat::store`'s kind byte): another kind's store is
/// refused whole.
const STORE_KIND: u8 = 1;

impl UppNode {
    /// Gives up its translators; it interprets after. `None` without any.
    pub fn take_xlat_caches(&mut self) -> Option<XlatCaches> {
        let mcu = self.mcu_xlat_take();
        let dsp = self.lle.as_deref_mut().and_then(|a| a.xlat.take());
        if mcu.is_none() && dsp.is_none() {
            return None;
        }
        let blocks = mcu.as_deref().map_or(0, UppNode::mcu_xlat_blocks) + dsp.as_deref().map_or(0, |x| x.blocks());
        Some(XlatCaches::new(UppCaches { mcu, dsp }, blocks))
    }

    /// Takes another UPP machine's translators in place of its own where it has its own (one off here stays off), each
    /// set as its own was and its blocks checked at their next entry; given back where it takes none.
    ///
    /// # Errors
    ///
    /// The caches, where another kind of node gave them up or none of their translators is taken here.
    pub fn put_xlat_caches(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        let UppCaches { mcu, mut dsp } = caches.open::<UppCaches>()?;
        let mut taken = false;
        if let Some(x) = mcu {
            taken |= self.mcu_xlat_put(x);
        }
        if let Some(a) = self.lle.as_deref_mut()
            && a.xlat.is_some()
            && let Some(mut x) = dsp.take()
        {
            x.rebind();
            // the poll rule follows this machine's reads, as after a load
            x.poll_port(None, 0);
            a.xlat = Some(x);
            taken = true;
        }
        if taken {
            Ok(())
        } else {
            Err(XlatCaches::new(UppCaches { mcu: None, dsp }, 0))
        }
    }

    /// Its translators' makings and compiles in flight.
    #[must_use]
    pub fn xlat_queued(&self) -> usize {
        self.mcu_xlat_queued()
            + self
                .lle
                .as_deref()
                .and_then(|a| a.xlat.as_deref())
                .map_or(0, |x| x.in_flight())
    }

    /// Waits up to `budget_us` for each translator's makings in flight, takes in what is done; the makings still in
    /// flight.
    pub fn xlat_settle(&mut self, budget_us: u64) -> usize {
        let mut left = self.mcu_xlat_settle(budget_us);
        if let Some(x) = self.lle.as_deref_mut().and_then(|a| a.xlat.as_deref_mut()) {
            left += x.settle(budget_us);
        }
        left
    }

    /// Every translator keeps a record of each block it makes from now on, for a store kept between runs (or stops).
    pub fn set_xlat_recording(&mut self, on: bool) {
        self.mcu_xlat_record(on);
        if let Some(x) = self.lle.as_deref_mut().and_then(|a| a.xlat.as_deref_mut()) {
            x.keep_records(on);
        }
    }

    /// Has each translator's blocks made a few at a time, the places met most first (as built), or as many at once as
    /// are hot. Not state.
    pub fn set_xlat_makings(&mut self, on: bool) {
        self.mcu_xlat_makings(on);
        if let Some(x) = self.lle.as_deref_mut().and_then(|a| a.xlat.as_deref_mut()) {
            x.few_makings(on);
        }
    }

    /// How many records its translators hold for a store, counted without making them.
    #[must_use]
    pub fn xlat_records(&self) -> usize {
        let dsp = self
            .lle
            .as_deref()
            .and_then(|a| a.xlat.as_deref())
            .map_or(0, |x| x.store_records());
        self.mcu_xlat_records() + dsp
    }

    /// The store of its translators' blocks ([`store`]) under `key` (the build writing it, the firmware, the target):
    /// each translator's records of the blocks it holds and kept records of; `None` without translators.
    #[must_use]
    pub fn xlat_store(&self, key: &store::Key) -> Option<Vec<u8>> {
        let mut parts = Vec::new();
        if let Some(b) = self.mcu_xlat_store() {
            parts.push((0, b));
        }
        if let Some(x) = self.lle.as_deref().and_then(|a| a.xlat.as_deref()) {
            parts.push((1, x.store_bytes()));
        }
        (!parts.is_empty()).then(|| store::bytes(STORE_KIND, key, &parts))
    }

    /// Takes a store a UPP node wrote under `key` ([`UppNode::xlat_store`]): each translator here its part, its
    /// records compiled as its processor meets code and checked by content at their first entry.
    ///
    /// # Errors
    ///
    /// Why it was not taken, in words ([`store::parts`]' reasons; a part no translator here reads: damaged; none taken:
    /// no translator here): nothing is taken then, and the translators start cold.
    pub fn put_xlat_store(&mut self, bytes: &[u8], key: &store::Key) -> Result<(), &'static str> {
        let parts = store::parts(bytes, STORE_KIND, key)?;
        // every part read before any is taken: a store is taken whole or not at all
        let dsp = self.lle.as_deref().and_then(|a| a.xlat.as_deref());
        let reads = parts.iter().all(|&(slot, b)| match slot {
            0 => self.mcu_xlat_reads(b),
            1 => dsp.is_none_or(|x| x.reads_store(b)),
            _ => true,
        });
        if !reads {
            return Err(store::DAMAGED);
        }
        let mut taken = false;
        for (slot, b) in parts {
            match slot {
                0 => taken |= self.mcu_xlat_take_store(b),
                1 => {
                    if let Some(x) = self.lle.as_deref_mut().and_then(|a| a.xlat.as_deref_mut()) {
                        taken |= x.take_store(b);
                    }
                }
                _ => {}
            }
        }
        if taken { Ok(()) } else { Err(store::NO_TRANSLATOR) }
    }
}
