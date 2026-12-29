// SPDX-License-Identifier: MPL-2.0

//! The translator between machines and between runs: its blocks given up for another machine of this process or worker
//! ([`XlatCaches`]), and their records in a store ([`store`]). Each block is checked by content at its first entry, so
//! a machine runs the same with them, without them or with another phone's.
//!
//! The translator is off as built, and a session hands these over before it sets the switches: until then they wait in
//! [`Ahead`].

use ngfxe_emu_core::XlatCaches;
use ngfxe_emu_core::xlat::store::{self, Key};
use ngfxe_xlat_arm::dispatch::{Record, records_bytes, records_of};

use super::look::NodeSrc;
use super::*;

/// This node's kind in a translators' store. Its slots are the sides.
const STORE_KIND: u8 = 3;

/// What is there for a translator before the switch makes it. Not state.
#[derive(Default)]
pub(crate) struct Ahead {
    /// Another machine's.
    carried: Option<Box<MpuXlat>>,
    /// A store's records, by side.
    records: [Vec<Record>; SIDES],
    /// It keeps a record of each block it makes.
    recording: bool,
}

impl MpuXlat {
    /// The blocks it holds.
    fn blocks(&self) -> usize {
        self.sides.iter().map(|s| s.dispatcher.len()).sum()
    }

    /// Takes the blocks of `x`, another machine's, in place of its own. Given back where they are not made alike: the
    /// lockstep's write a journal.
    fn take_blocks(&mut self, x: Box<MpuXlat>) -> Result<(), Box<MpuXlat>> {
        if x.mode != self.mode {
            return Err(x);
        }
        for (s, from) in self.sides.iter_mut().zip(x.sides) {
            let opts = s.dispatcher.opts;
            s.dispatcher = from.dispatcher;
            s.dispatcher.opts = opts;
            s.dispatcher.carried_in();
            // no page of the other machine's is known here, so none of them is found gone
            s.segs.clear();
            s.windows.clear();
        }
        self.brought = true;
        self.astray();
        Ok(())
    }

    /// Takes a store's records, by side: each is compiled between runs. Not for the lockstep, whose blocks differ.
    fn take_records(&mut self, records: [Vec<Record>; SIDES]) {
        if self.mode != MpuXlatMode::On || records.iter().all(Vec::is_empty) {
            return;
        }
        for (s, r) in self.sides.iter_mut().zip(records) {
            s.dispatcher.preload(r);
        }
        self.brought = true;
    }

    fn record(&mut self, on: bool) {
        for s in &mut self.sides {
            s.dispatcher.record(on);
        }
    }
}

impl Omap1Node {
    /// The translator just made takes what was there before it.
    pub(super) fn xlat_take_ahead(&mut self) {
        let Some(x) = self.mpu_xlat.as_deref_mut() else { return };
        let a = &mut self.mpu_ahead;
        if let Some(c) = a.carried.take() {
            // another mode's blocks are of no use here
            let _ = x.take_blocks(c);
        }
        x.take_records(core::mem::take(&mut a.records));
        x.record(a.recording);
    }

    /// [`PhoneIo::take_xlat_caches`](ngfxe_emu_core::PhoneIo::take_xlat_caches).
    pub(crate) fn xlat_give(&mut self) -> Option<XlatCaches> {
        let x = match self.mpu_xlat.take() {
            Some(x) => {
                let f = &mut *self.fab;
                f.code.off(&mut f.stores);
                x
            }
            None => self.mpu_ahead.carried.take()?,
        };
        let blocks = x.blocks();
        Some(XlatCaches::new(x, blocks))
    }

    /// [`PhoneIo::put_xlat_caches`](ngfxe_emu_core::PhoneIo::put_xlat_caches): kept for the translator while it is off.
    pub(crate) fn xlat_put(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        let x = caches.open::<Box<MpuXlat>>()?;
        let Some(own) = self.mpu_xlat.as_deref_mut() else {
            self.mpu_ahead.carried = Some(x);
            return Ok(());
        };
        own.take_blocks(x).map_err(|x| {
            let blocks = x.blocks();
            XlatCaches::new(x, blocks)
        })
    }

    /// Its makings and compiles in flight.
    pub(crate) fn xlat_in_flight(&self) -> usize {
        let x = self.mpu_xlat.as_deref();
        x.map_or(0, |x| x.sides.iter().map(|s| s.dispatcher.exec.in_flight()).sum())
    }

    /// Waits up to `budget_us` for each side's makings in flight and takes in what is done; those still in flight.
    pub(crate) fn xlat_wait(&mut self, budget_us: u64) -> usize {
        let Some(x) = self.mpu_xlat.as_deref_mut() else {
            return 0;
        };
        let f = &mut *self.fab;
        let mut left = 0;
        for s in &mut x.sides {
            left += s.dispatcher.exec.settle(budget_us);
            s.dispatcher.collect(&NodeSrc {
                arena: f.stores.arena(x.owner),
                segs: &s.segs,
                windows: &s.windows,
            });
            for (lo, hi) in s.dispatcher.take_fresh_spans() {
                run::mark(f, &s.segs, lo, hi);
            }
        }
        left
    }

    /// Records kept of the blocks made from now on, or no more.
    pub(crate) fn xlat_record(&mut self, on: bool) {
        self.mpu_ahead.recording = on;
        if let Some(x) = self.mpu_xlat.as_deref_mut() {
            x.record(on);
        }
    }

    /// How many records a store would hold.
    pub(crate) fn xlat_recorded(&self) -> usize {
        let x = self.mpu_xlat.as_deref();
        x.map_or(0, |x| x.sides.iter().map(|s| s.dispatcher.record_count()).sum())
    }

    /// [`PhoneIo::xlat_store`](ngfxe_emu_core::PhoneIo::xlat_store); none of the lockstep's.
    pub(crate) fn xlat_store_out(&self, key: &Key) -> Option<Vec<u8>> {
        let x = self.mpu_xlat.as_deref().filter(|x| x.mode == MpuXlatMode::On)?;
        let parts: Vec<(u8, Vec<u8>)> = (0..)
            .zip(&x.sides)
            .map(|(slot, s)| (slot, records_bytes::<Cached>(&s.dispatcher.records())))
            .collect();
        Some(store::bytes(STORE_KIND, key, &parts))
    }

    /// [`PhoneIo::put_xlat_store`](ngfxe_emu_core::PhoneIo::put_xlat_store): every part read before any is taken, and
    /// kept for the translator while it is off.
    pub(crate) fn xlat_store_in(&mut self, bytes: &[u8], key: &Key) -> Result<(), &'static str> {
        let mut records: [Vec<Record>; SIDES] = Default::default();
        for (slot, b) in store::parts(bytes, STORE_KIND, key)? {
            let side = records.get_mut(usize::from(slot)).ok_or(store::DAMAGED)?;
            *side = records_of::<Cached>(b).ok_or(store::DAMAGED)?;
        }
        match self.mpu_xlat.as_deref_mut() {
            Some(x) => x.take_records(records),
            None => self.mpu_ahead.records = records,
        }
        Ok(())
    }
}
