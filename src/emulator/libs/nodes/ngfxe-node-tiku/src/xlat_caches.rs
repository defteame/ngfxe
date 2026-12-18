// SPDX-License-Identifier: MPL-2.0

//! The translators' caches ([`XlatCaches`]): the MCU's translator and each DSP's, with their executors and the code
//! they compiled, given up for another machine of this process or worker and taken from one
//! (`PhoneIo::take_xlat_caches`, `PhoneIo::put_xlat_caches`); and their store kept between runs (`PhoneIo::xlat_store`,
//! `PhoneIo::put_xlat_store`): each
//! translator's records of its blocks, the MCU's in slot 0, the C-DSP's in 1 and the A-DSP's in 2. Taken in, each block
//! is checked by content at its next entry (the MCU's `ngfxe_xlat_arm::dispatch::Dispatcher::enter`, a DSP's content
//! check after its rebind) and runs from there. Not state: a machine runs the same with them, without them or with
//! another phone's.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::XlatCaches;
use ngfxe_emu_core::xlat::store;
use ngfxe_subsys_lead3::run::DspXlat;

use crate::fabric::Fab;
use crate::mcu_xlat::McuXlat;
use crate::node::TikuNode;

/// What a TIKU node gives up: the MCU's translator, the C-DSP's and the A-DSP's.
struct TikuCaches {
    mcu: Option<Box<McuXlat>>,
    dsp: [Option<DspXlat<Fab>>; 2],
}

/// This node's kind in a translators' store (`ngfxe_emu_core::xlat::store`'s kind byte): another kind's store is
/// refused whole.
const STORE_KIND: u8 = 2;

impl TikuNode {
    /// Gives up its translators; it interprets after. `None` without any.
    pub fn take_xlat_caches(&mut self) -> Option<XlatCaches> {
        let mcu = self.mcu_xlat_take();
        let mut dsp: [Option<DspXlat<Fab>>; 2] = [None, None];
        if let Some(ag) = self.dsps.as_deref_mut() {
            for (d, a) in dsp.iter_mut().zip(ag.iter_mut()) {
                *d = a.xlat.take();
            }
        }
        if mcu.is_none() && dsp.iter().all(Option::is_none) {
            return None;
        }
        let blocks = mcu.as_deref().map_or(0, TikuNode::mcu_xlat_blocks)
            + dsp.iter().flatten().map(|x| x.blocks()).sum::<usize>();
        Some(XlatCaches::new(TikuCaches { mcu, dsp }, blocks))
    }

    /// Takes another TIKU machine's translators in place of its own where it has its own (one off here stays off),
    /// each set as its own was and its blocks checked at their next entry; given back where it takes none.
    ///
    /// # Errors
    ///
    /// The caches, where another kind of node gave them up or none of their translators is taken here.
    pub fn put_xlat_caches(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        let TikuCaches { mcu, mut dsp } = caches.open::<TikuCaches>()?;
        let mut taken = false;
        if let Some(x) = mcu {
            taken |= self.mcu_xlat_put(x);
        }
        if let Some(ag) = self.dsps.as_deref_mut() {
            for (d, a) in dsp.iter_mut().zip(ag.iter_mut()) {
                if a.xlat.is_some()
                    && let Some(mut x) = d.take()
                {
                    x.rebind();
                    a.xlat = Some(x);
                    taken = true;
                }
            }
        }
        if taken {
            Ok(())
        } else {
            Err(XlatCaches::new(TikuCaches { mcu: None, dsp }, 0))
        }
    }

    /// Its translators' makings and compiles in flight.
    #[must_use]
    pub fn xlat_queued(&self) -> usize {
        self.mcu_xlat_queued()
            + self.dsps.as_deref().map_or(0, |ag| {
                ag.iter().filter_map(|a| a.xlat.as_deref()).map(|x| x.in_flight()).sum()
            })
    }

    /// Waits up to `budget_us` for each translator's makings in flight, takes in what is done; the makings still in
    /// flight.
    pub fn xlat_settle(&mut self, budget_us: u64) -> usize {
        let mut left = self.mcu_xlat_settle(budget_us);
        if let Some(ag) = self.dsps.as_deref_mut() {
            for x in ag.iter_mut().filter_map(|a| a.xlat.as_deref_mut()) {
                left += x.settle(budget_us);
            }
        }
        left
    }

    /// Every translator keeps a record of each block it makes from now on, for a store kept between runs (or stops).
    pub fn set_xlat_recording(&mut self, on: bool) {
        self.mcu_xlat_record(on);
        if let Some(ag) = self.dsps.as_deref_mut() {
            for x in ag.iter_mut().filter_map(|a| a.xlat.as_deref_mut()) {
                x.keep_records(on);
            }
        }
    }

    /// How many records its translators hold for a store, counted without making them.
    #[must_use]
    pub fn xlat_records(&self) -> usize {
        let dsps = self.dsps.as_deref().map_or(0, |ag| {
            ag.iter()
                .filter_map(|a| a.xlat.as_deref())
                .map(|x| x.store_records())
                .sum()
        });
        self.mcu_xlat_records() + dsps
    }

    /// The store of its translators' blocks ([`store`]) under `key` (the build writing it, the firmware, the target):
    /// each translator's records of the blocks it holds and kept records of; `None` without translators.
    #[must_use]
    pub fn xlat_store(&self, key: &store::Key) -> Option<Vec<u8>> {
        let mut parts = Vec::new();
        if let Some(b) = self.mcu_xlat_store() {
            parts.push((0, b));
        }
        if let Some(ag) = self.dsps.as_deref() {
            for (slot, a) in (1u8..).zip(ag.iter()) {
                if let Some(x) = a.xlat.as_deref() {
                    parts.push((slot, x.store_bytes()));
                }
            }
        }
        (!parts.is_empty()).then(|| store::bytes(STORE_KIND, key, &parts))
    }

    /// Takes a store a TIKU node wrote under `key` ([`TikuNode::xlat_store`]): each translator here its part,
    /// its records compiled as its processor meets code and checked by content at their first entry.
    ///
    /// # Errors
    ///
    /// Why it was not taken, in words ([`store::parts`]' reasons; a part no translator here reads: damaged; none taken:
    /// no translator here): nothing is taken then, and the translators start cold.
    pub fn put_xlat_store(&mut self, bytes: &[u8], key: &store::Key) -> Result<(), &'static str> {
        let parts = store::parts(bytes, STORE_KIND, key)?;
        // every part read before any is taken: a store is taken whole or not at all
        if !self.xlat_store_reads(&parts) {
            return Err(store::DAMAGED);
        }
        let mut taken = false;
        for (slot, b) in parts {
            if slot == 0 {
                taken |= self.mcu_xlat_take_store(b);
            } else if let Some(x) = self
                .dsps
                .as_deref_mut()
                .and_then(|ag| ag.get_mut(usize::from(slot) - 1))
                .and_then(|a| a.xlat.as_deref_mut())
            {
                taken |= x.take_store(b);
            }
        }
        if taken { Ok(()) } else { Err(store::NO_TRANSLATOR) }
    }

    /// Whether each part of a store is one its translator here reads (the wire's version and its guest's tag, records
    /// whole), the parts of translators it lacks passed over.
    fn xlat_store_reads(&self, parts: &[(u8, &[u8])]) -> bool {
        parts.iter().all(|&(slot, b)| match slot {
            0 => self.mcu_xlat_reads(b),
            s => self
                .dsps
                .as_deref()
                .and_then(|ag| ag.get(usize::from(s) - 1))
                .and_then(|a| a.xlat.as_deref())
                .is_none_or(|x| x.reads_store(b)),
        })
    }
}
