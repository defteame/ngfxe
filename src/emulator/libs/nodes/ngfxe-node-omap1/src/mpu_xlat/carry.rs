// SPDX-License-Identifier: MPL-2.0

//! The translator's part between machines and between runs ([`crate::xlat_carry`]): its blocks for another machine,
//! their records for a store, and the lists of them. While it is off, what is there for it waits in [`Ahead`].

use ngfxe_emu_core::xlat::store;
use ngfxe_xlat_arm::dispatch::listed::{lists_bytes, lists_of};
use ngfxe_xlat_arm::dispatch::{Record, records_bytes, records_of};

use super::look::NodeSrc;
use super::*;

/// What is there for a translator before the switch makes it. Not state.
#[derive(Default)]
pub(crate) struct Ahead {
    /// Another machine's.
    carried: Option<Box<MpuXlat>>,
    /// A store's records, by side.
    records: [Vec<Record>; SIDES],
    /// It keeps a record of each block it makes.
    recording: bool,
    /// The lists of the blocks earlier sessions made ([`MpuXlat::lists`]).
    lists: Vec<u8>,
}

impl MpuXlat {
    /// The blocks it holds.
    pub(crate) fn blocks(&self) -> usize {
        self.sides.iter().map(|s| s.dispatcher.len()).sum()
    }

    /// Takes the blocks of `x`, another machine's, in place of its own. Given back where they are not made alike: the
    /// lockstep's write a journal.
    fn take_blocks(&mut self, x: Box<MpuXlat>) -> Result<(), Box<MpuXlat>> {
        if x.mode != self.mode {
            return Err(x);
        }
        for (s, from) in self.sides.iter_mut().zip(x.sides) {
            let (opts, list) = (s.dispatcher.opts, s.dispatcher.list());
            s.dispatcher = from.dispatcher;
            s.dispatcher.opts = opts;
            s.dispatcher.keep_list(&list);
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

    /// The sides' lists of the blocks they made and of those on the lists they were given, as a profile's part
    /// (`ngfxe_xlat_arm::dispatch::listed`).
    fn lists(&self) -> Vec<u8> {
        let d: [_; SIDES] = core::array::from_fn(|i| &self.sides[i].dispatcher);
        lists_bytes(&d.map(Dispatcher::list), d.map(Dispatcher::listed_keys).iter().sum())
    }

    /// Keeps such lists from here on, those of `part` on them already.
    fn keep_lists(&mut self, part: &[u8]) {
        for (s, l) in self.sides.iter_mut().zip(lists_of::<SIDES>(part)) {
            s.dispatcher.keep_list(&l);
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
        // with none given too: the first session's blocks are a list's
        x.keep_lists(&core::mem::take(&mut a.lists));
    }

    /// The translator leaves its lists to the next one, or to a later session.
    pub(super) fn mpu_leave_lists(&mut self) {
        if let Some(x) = self.mpu_xlat.as_deref() {
            self.mpu_ahead.lists = x.lists();
        }
    }

    /// The translator's lists, or those that wait for one.
    pub(crate) fn mpu_lists(&self) -> Vec<u8> {
        match self.mpu_xlat.as_deref() {
            Some(x) => x.lists(),
            None => self.mpu_ahead.lists.clone(),
        }
    }

    /// Keeps earlier sessions' lists, for the translator while it is off.
    pub(crate) fn mpu_keep_lists(&mut self, part: &[u8]) {
        match self.mpu_xlat.as_deref_mut() {
            Some(x) => x.keep_lists(part),
            None => self.mpu_ahead.lists = part.to_vec(),
        }
    }

    /// The translator given up, or what another machine left for it.
    pub(crate) fn mpu_give(&mut self) -> Option<Box<MpuXlat>> {
        let Some(x) = self.mpu_xlat.take() else {
            return self.mpu_ahead.carried.take();
        };
        let f = &mut *self.fab;
        f.code.off(&mut f.stores);
        Some(x)
    }

    /// Another machine's: kept for the translator while it is off, given back where it does not take the blocks.
    pub(crate) fn mpu_put(&mut self, x: Box<MpuXlat>) -> Result<(), Box<MpuXlat>> {
        let Some(own) = self.mpu_xlat.as_deref_mut() else {
            self.mpu_ahead.carried = Some(x);
            return Ok(());
        };
        own.take_blocks(x)
    }

    /// Its makings and compiles in flight.
    pub(crate) fn mpu_in_flight(&self) -> usize {
        let x = self.mpu_xlat.as_deref();
        x.map_or(0, |x| x.sides.iter().map(|s| s.dispatcher.exec.in_flight()).sum())
    }

    /// Waits up to `budget_us` for each side's makings in flight and takes in what is done; those still in flight.
    pub(crate) fn mpu_wait(&mut self, budget_us: u64) -> usize {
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
                ran: &x.ran,
            });
            for (lo, hi) in s.dispatcher.take_fresh_spans() {
                run::mark(f, &s.segs, lo, hi);
            }
        }
        left
    }

    /// Records kept of the blocks made from now on, or no more.
    pub(crate) fn mpu_record(&mut self, on: bool) {
        self.mpu_ahead.recording = on;
        if let Some(x) = self.mpu_xlat.as_deref_mut() {
            x.record(on);
        }
    }

    /// How many records a store would hold.
    pub(crate) fn mpu_recorded(&self) -> usize {
        let x = self.mpu_xlat.as_deref();
        x.map_or(0, |x| x.sides.iter().map(|s| s.dispatcher.record_count()).sum())
    }

    /// Its records for a store, by side; none of the lockstep's.
    pub(crate) fn mpu_store(&self) -> Option<Vec<(u8, Vec<u8>)>> {
        let x = self.mpu_xlat.as_deref().filter(|x| x.mode == MpuXlatMode::On)?;
        let of = |s: &Side| records_bytes::<Cached>(&s.dispatcher.records());
        Some((0..).zip(x.sides.iter().map(of)).collect())
    }

    /// A store's, by side: every one read before any is taken, and kept for the translator while it is off.
    pub(crate) fn mpu_store_in(&mut self, parts: &[(u8, &[u8])]) -> Result<(), &'static str> {
        let mut records: [Vec<Record>; SIDES] = Default::default();
        for &(slot, b) in parts {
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
