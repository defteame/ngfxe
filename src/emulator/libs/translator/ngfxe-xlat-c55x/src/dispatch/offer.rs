// SPDX-License-Identifier: MPL-2.0

//! **The offers**: the run-ahead loop's offers answered before the dispatcher's own look, where that suffices: the cold
//! filter's quick refusal, the core's readiness and steady state, and the entry record's refusal.

use super::*;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// **An offer's checks, made once**: at a pc whose cold filter counter `first` leaves as it is ([`HOT_PC`],
    /// [`BLOCK_PC`]), with the makings' poll not due, checks the core's readiness and steady state and makes its key,
    /// once for both the entry record's look ([`Dispatcher::offer_refused`]) and [`Dispatcher::first`]. `None` when the
    /// offer needs the dispatcher's own look (a core not enterable among them: `first` refuses it).
    #[inline]
    pub(super) fn offer<B: C55xBus>(&self, core: &Lead3<B>, bus: &mut B) -> Option<Pre> {
        if !(self.opts.hot > 1 && self.opts.cold) || self.cfg_ok != Some(true) {
            return None;
        }
        let regs = core.regs();
        let pc = regs.pc;
        let fresh = match self.filter.cold.get(cold_slot(pc)).copied() {
            Some(HOT_PC) => true,
            Some(BLOCK_PC) => false,
            _ => return None,
        };
        // the poll as `first` counts it: when due, the dispatcher takes the makings back
        if self.filter.poll <= 1 && self.away() {
            return None;
        }
        // the core not enterable: the dispatcher's own look (`first` refuses it with its reason after its syncs)
        if !core.block_ready() || entry_state(self.opts.front.model, regs, core.boundary_lines(bus)).is_err() {
            return None;
        }
        let key = Key::of(regs);
        let slot = rec_slot(pc, key);
        Some(Pre { key, slot, fresh })
    }

    /// The entry record's refusal of the offer whose checks made `pre`, at this code epoch. The key is lent from where
    /// the chain reads it too: a copy of what was just written word by word would wait for the words.
    #[inline]
    pub(super) fn offer_refused<B: C55xBus>(&mut self, core: &Lead3<B>, pre: &Pre) -> Option<&'static str> {
        let e = core.code_epoch();
        if e.flushes != self.epoch.flushes {
            return None;
        }
        let why = self.rec_refusal(core.regs().pc, &pre.key, pre.slot, pre.fresh, e.writes)?;
        if self.away() {
            self.filter.poll -= 1;
        }
        Some(why)
    }

    /// Makings are in flight or still to be asked for: the dispatcher polls them.
    #[inline]
    fn away(&self) -> bool {
        !self.jobs.is_empty() || (self.warm_go && self.warm_next < self.warm_profile.len())
    }

    /// Syncs the cold filter with the options and the makings in flight ([`OfferFilter::refuse`]), before it refuses an
    /// offer here and before it is lent to the core's run.
    #[inline]
    pub(super) fn sync_filter(&mut self) {
        let o = &self.opts;
        self.filter
            .set(o.hot, o.cold, o.front.unit == front::Unit::Cycles, o.min_start);
        // makings in flight or a store's records to take in: the translator polls every few offers
        self.filter.away = !self.jobs.is_empty() || !self.pending.is_empty();
    }

    /// **The entry record's refusal** of the offer at (`pc`, `key`), its record at `slot`, as [`Dispatcher::first_found`] would answer from
    /// the record's line alone: a key's heat counted (where no key at the pc is `fresh`), a failure at the code epoch's
    /// writes `writes`, a making in flight. `None` (nothing changed) when the offer needs the dispatcher.
    #[inline]
    pub(super) fn rec_refusal(
        &mut self,
        pc: u32,
        key: &Key,
        slot: usize,
        fresh: bool,
        writes: u64,
    ) -> Option<&'static str> {
        let s = *self.recs.get(slot)?;
        if !s.is(pc, key) {
            return None;
        }
        match s.kind {
            K_COLD => {
                // a key's own heat (where no key there is fresh); the offer that makes it hot goes to the dispatcher
                if fresh {
                    return None;
                }
                let hot = self.opts.hot;
                let h = self.heat.get_mut(Self::heat_slot(pc, *key))?;
                if u32::from(h.saturating_add(1)) >= hot {
                    return None;
                }
                *h += 1;
                Some("not hot yet (a key's own heat)")
            }
            K_FAILED => {
                let (w, at) = (s.target as u16, (s.target >> 16) as u32);
                (at == writes as u32).then(|| self.whys.get(usize::from(w)).copied().unwrap_or("given up"))
            }
            K_MAKING => self.making.contains_key(&(pc, key.hash())).then_some(MAKING),
            _ => None,
        }
    }
}
