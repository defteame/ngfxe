// SPDX-License-Identifier: MPL-2.0

//! The node's two translators between machines and between runs: their blocks given up for another machine of this
//! process or worker ([`XlatCaches`]), and their records in a store ([`store`]), the MPU's by side in the first slots and
//! the DSP's in the one after ([`DSP_SLOT`]). Each block is checked by content at its first entry, so a machine runs the
//! same with them, without them or with another phone's.
//!
//! Both are off as built, and a session hands these over before it sets the switches: until then they wait
//! ([`crate::mpu_xlat::Ahead`], [`DspAhead`]).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::XlatCaches;
use ngfxe_emu_core::xlat::store::{self, Key};

use crate::dsp_xlat::DspXlat;
use crate::mpu_xlat::{MpuXlat, SIDES};
use crate::node::Omap1Node;

/// This node's kind in a translators' store.
const STORE_KIND: u8 = 3;
/// The DSP's slot in it, after the MPU's sides.
const DSP_SLOT: u8 = SIDES as u8;

/// What the node gives up.
struct Caches {
    mpu: Option<Box<MpuXlat>>,
    dsp: Option<DspXlat>,
}

impl Caches {
    fn of(mpu: Option<Box<MpuXlat>>, dsp: Option<DspXlat>) -> XlatCaches {
        let blocks = mpu.as_deref().map_or(0, MpuXlat::blocks) + dsp.as_deref().map_or(0, |x| x.blocks());
        XlatCaches::new(Caches { mpu, dsp }, blocks)
    }
}

/// What is there for the DSP's translator before the switch makes it. Not state.
#[derive(Default)]
pub(crate) struct DspAhead {
    /// Another machine's.
    carried: Option<DspXlat>,
    /// A store's records.
    records: Vec<u8>,
    /// It keeps a record of each block it makes.
    recording: bool,
    /// The profile of the blocks earlier sessions made ([`crate::xlat_profile`]).
    pub(crate) profile: Vec<u8>,
}

impl DspAhead {
    /// Another machine's translator, if one waits.
    pub(crate) fn carried(&mut self) -> Option<DspXlat> {
        self.carried.take()
    }

    /// `x`, now this machine's, takes the rest.
    pub(crate) fn give(&mut self, x: &mut DspXlat) {
        let records = core::mem::take(&mut self.records);
        if !records.is_empty() {
            // another build's are refused whole
            let _ = x.take_store(&records);
        }
        x.keep_records(self.recording);
        let profile = core::mem::take(&mut self.profile);
        if !profile.is_empty() {
            let _ = x.warm_from(&profile);
        }
    }
}

impl Omap1Node {
    /// [`PhoneIo::take_xlat_caches`](ngfxe_emu_core::PhoneIo::take_xlat_caches).
    pub(crate) fn xlat_give(&mut self) -> Option<XlatCaches> {
        self.fab.late.unwatched();
        self.fab.rows_forget();
        let (mpu, dsp) = (self.mpu_give(), self.fab.dsp_xlat.take());
        let dsp = dsp.or_else(|| self.dsp_ahead.carried());
        (mpu.is_some() || dsp.is_some()).then(|| Caches::of(mpu, dsp))
    }

    /// [`PhoneIo::put_xlat_caches`](ngfxe_emu_core::PhoneIo::put_xlat_caches): each kept for its translator while that is
    /// off; given back where neither is taken.
    pub(crate) fn xlat_put(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        let Caches { mpu, dsp } = caches.open::<Caches>()?;
        let mpu = mpu.and_then(|x| self.mpu_put(x).err());
        let taken = dsp.is_some() || mpu.is_none();
        if let Some(mut x) = dsp {
            if self.fab.dsp_xlat.is_some() {
                x.rebind();
                x.keep_records(self.dsp_ahead.recording);
                self.fab.late.unwatched();
                self.fab.rows_forget();
                self.fab.dsp_xlat = Some(x);
            } else {
                self.dsp_ahead.carried = Some(x);
            }
        }
        if taken { Ok(()) } else { Err(Caches::of(mpu, None)) }
    }

    /// The makings and compiles in flight.
    pub(crate) fn xlat_in_flight(&self) -> usize {
        self.mpu_in_flight() + self.fab.dsp_xlat.as_deref().map_or(0, |x| x.in_flight())
    }

    /// Waits up to `budget_us` for each translator's makings in flight and takes in what is done; those still in flight.
    pub(crate) fn xlat_wait(&mut self, budget_us: u64) -> usize {
        self.mpu_wait(budget_us) + self.fab.dsp_xlat.as_deref_mut().map_or(0, |x| x.settle(budget_us))
    }

    /// Records kept of the blocks made from now on, or no more.
    pub(crate) fn xlat_record(&mut self, on: bool) {
        self.mpu_record(on);
        self.dsp_ahead.recording = on;
        if let Some(x) = self.fab.dsp_xlat.as_deref_mut() {
            x.keep_records(on);
        }
    }

    /// How many records a store would hold.
    pub(crate) fn xlat_recorded(&self) -> usize {
        self.mpu_recorded() + self.fab.dsp_xlat.as_deref().map_or(0, |x| x.store_records())
    }

    /// [`PhoneIo::xlat_store`](ngfxe_emu_core::PhoneIo::xlat_store): `None` where neither translator keeps any.
    pub(crate) fn xlat_store_out(&self, key: &Key) -> Option<Vec<u8>> {
        let mpu = self.mpu_store();
        let dsp = self.fab.dsp_xlat.as_deref().map(|x| (DSP_SLOT, x.store_bytes()));
        if mpu.is_none() && dsp.is_none() {
            return None;
        }
        let parts: Vec<(u8, Vec<u8>)> = mpu.into_iter().flatten().chain(dsp).collect();
        Some(store::bytes(STORE_KIND, key, &parts))
    }

    /// [`PhoneIo::put_xlat_store`](ngfxe_emu_core::PhoneIo::put_xlat_store): every part read before any is taken, and
    /// kept for its translator while that is off.
    pub(crate) fn xlat_store_in(&mut self, bytes: &[u8], key: &Key) -> Result<(), &'static str> {
        let parts = store::parts(bytes, STORE_KIND, key)?;
        let (dsp, mpu): (Vec<_>, Vec<_>) = parts.into_iter().partition(|(slot, _)| *slot == DSP_SLOT);
        if let Some(x) = self.fab.dsp_xlat.as_deref()
            && !dsp.iter().all(|(_, b)| x.reads_store(b))
        {
            return Err(store::DAMAGED);
        }
        self.mpu_store_in(&mpu)?;
        if let Some((_, b)) = dsp.first() {
            match self.fab.dsp_xlat.as_deref_mut() {
                Some(x) => {
                    let _ = x.take_store(b);
                }
                None => self.dsp_ahead.records = b.to_vec(),
            }
        }
        Ok(())
    }
}
