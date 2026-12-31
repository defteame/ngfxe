// SPDX-License-Identifier: MPL-2.0

//! **The entry**: the variant a chain begins with (the core checked, the cold filter and the heat counted, the entry
//! records read, then the cache's lookups or a making), and the frame synced to the core's code and instruction cache
//! before it.

use super::*;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Lets `r`'s pc and its resume points' pcs past the cold filter.
    pub(super) fn warm_pcs(&mut self, r: Ref) {
        if let Some(v) = self.cache.get(r) {
            for pc in core::iter::once(v.pc).chain(v.resumes.iter().flatten().map(|p| p.pc)) {
                let c = &mut self.filter.cold[cold_slot(pc)];
                if *c != HOT_PC {
                    *c = BLOCK_PC;
                }
            }
        }
    }

    /// Counts a meeting with (`pc`, `key`), no block there: whether it is hot now ([`DispatchOptions::hot`]).
    #[inline]
    pub(super) fn heated(&mut self, pc: u32, key: Key) -> bool {
        if self.opts.hot <= 1 {
            return true;
        }
        let h = &mut self.heat[Self::heat_slot(pc, key)];
        *h = h.saturating_add(1);
        u32::from(*h) >= self.opts.hot
    }

    /// The heat counter of (`pc`, `key`).
    #[inline]
    pub(super) fn heat_slot(pc: u32, key: Key) -> usize {
        ((u64::from(pc).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ key.hash()) >> 48) as usize & (HEAT - 1)
    }

    /// Makes (`pc`, `key`) hot from now (a warm start's): its block is made at its next meeting.
    pub(super) fn preheat(&mut self, pc: u32, key: Key) {
        let h = &mut self.heat[Self::heat_slot(pc, key)];
        *h = (*h).max(u16::try_from(self.opts.hot).unwrap_or(u16::MAX));
        // past the cold filter too: every key there is made at its first meeting; a making in flight keeps its hold
        let c = &mut self.filter.cold[cold_slot(pc)];
        if *c != MAKING_PC {
            *c = HOT_PC;
        }
    }

    /// Puts off the making of (`pc`, `key`), just hot: hot again after [`LATER`] meetings more.
    pub(super) fn put_off(&mut self, pc: u32, key: Key) -> Miss {
        self.stats.put_off += 1;
        let back = u16::try_from(self.opts.hot.saturating_sub(LATER)).unwrap_or(u16::MAX);
        self.heat[Self::heat_slot(pc, key)] = back;
        let c = &mut self.filter.cold[cold_slot(pc)];
        if *c == HOT_PC {
            *c = back.min(COUNTS_BELOW - 1);
        }
        Miss::Later
    }

    /// Sets the entry record of (`pc`, `key`) to `seen`, with the variant's entry-check and I/O flags and no handle yet.
    /// Where it names a different block-start variant than the pair's record did, the old one is kept as [`Rec::alt`].
    pub(super) fn put_entry(&mut self, pc: u32, key: Key, seen: Seen) {
        let Some(tag) = key.tag(pc) else { return };
        let i = rec_slot(pc, key);
        let old = self.recs[i];
        let (kind, target, alt, at, flags) = match seen {
            Seen::Empty => (K_EMPTY, 0, 0, 0, 0),
            Seen::Block(r, e) => {
                let v = self.cache.get(r);
                let flags = v.map_or(0, |v| {
                    (if e == 0 && !v.checks.is_empty() { R_CHECKS } else { 0 }) | (if v.io { R_IO } else { 0 })
                });
                // the pair's previous block-start variant becomes the other
                let alt = if e == 0 && old.is(pc, &key) && old.kind == K_BLOCK && old.at == 0 && old.target != r.bits()
                {
                    old.target
                } else {
                    0
                };
                (K_BLOCK, r.bits(), alt, e, flags)
            }
            Seen::Cold => (K_COLD, 0, 0, 0, 0),
            Seen::Direct => (K_DIRECT, 0, 0, 0, 0),
            Seen::Failed(w, at) => (K_FAILED, u64::from(w) | u64::from(at) << 16, 0, 0, 0),
            Seen::Making => (K_MAKING, 0, 0, 0, 0),
        };
        self.recs[i] = Rec {
            tag,
            target,
            alt,
            handle: 0,
            at,
            kind,
            flags,
        };
    }

    /// Forgets every entry record (the cache dropped or changed what they named).
    pub(super) fn forget_entries(&mut self) {
        self.recs.fill(Rec::EMPTY);
    }

    /// Syncs the frame's mirror of the core's instruction cache ([`crate::frame::Part::ctag`]): the block a single fill
    /// changed, or the whole cache after anything else (a clear, a restore, several fills).
    pub(super) fn sync_icache<B: C55xBus>(&mut self, core: &Lead3<B>) {
        let ic = core.icache();
        if ic.changes == self.cache_seen {
            return;
        }
        let (tags, valid) = ic.blocks();
        let one = usize::from(ic.last);
        if self.cache_seen != u64::MAX && ic.changes == self.cache_seen.wrapping_add(1) && one < tags.len() {
            self.frame.guest.ctag[one] = tags[one];
            self.frame.guest.cvalid[one] = valid[one];
            self.frame.guest.line_word(one);
        } else {
            self.frame.guest.ctag.copy_from_slice(tags);
            self.frame.guest.cvalid.copy_from_slice(valid);
            self.frame.guest.line_words();
        }
        self.cache_seen = ic.changes;
    }

    /// Syncs the frame's code pages and the cache with the core's code, where something of it moved since the last time:
    /// the pages copied when they grew; where the core's cache was flushed (a restore, a reset, the translator taken to
    /// another core: [`Dispatcher::rebind`]), every block kept, checked by content at its next entry, its pages marked in
    /// the core again (a flush cleared them).
    pub(super) fn sync<B: C55xBus>(&mut self, core: &mut Lead3<B>) {
        let e = core.code_epoch();
        if e == self.epoch && core.code_marks() == self.marks {
            debug_assert!(
                core.code_pages()
                    .iter()
                    .zip(self.code_bits.cells())
                    .all(|(p, w)| p == w),
                "the pages moved and neither count did"
            );
            return;
        }
        if e.flushes != self.epoch.flushes {
            self.cache.unverify_all();
            self.stats.flushes += 1;
            self.code_bits.cells_mut().fill(0);
            for a in self.frame.guest.attr.cells_mut().iter_mut() {
                *a &= !CODE;
            }
            self.mark_watched();
            for v in self.cache.variants() {
                mark_block(core, &v.span);
            }
            // the blocks dropped as useless stay refused, from this core's code epoch on (another core counts its own)
            for w in self.useless.values_mut() {
                *w = e.writes as u32;
            }
            // a restore loads the instruction cache too: mirror it whole again
            self.cache_seen = u64::MAX;
            self.forget_entries();
        }
        if e != self.epoch {
            // code may have changed: the dispatcher must hash a linked block's bytes before it runs again, so every
            // link in the code is dropped
            self.drop_links();
        }
        self.epoch = e;
        // after the marks a flush had set again above
        self.marks = core.code_marks();
        let pages = core.code_pages();
        for (i, w) in self.code_bits.cells_mut().iter_mut().enumerate() {
            let now = pages.get(i).copied().unwrap_or(0);
            if now != *w {
                let new = now & !*w;
                *w = now;
                for b in 0..64 {
                    if new & (1 << b) != 0 {
                        self.frame.guest.mark_page(i * 64 + b, CODE);
                    }
                }
            }
        }
        // looked at for the marked pages alone: a debug build comes here at every change of the code pages
        debug_assert!(
            marked(self.code_bits.cells()).all(|p| self.frame.guest.attr.cells()[p * PAGE_GRANULES] & CODE != 0)
        );
        // the far pages' slots too, for blocks' far writes (under that rule alone)
        if self.opts.front.bus.has(front::BusRules::FAR_WRITES) {
            self.frame.guest.far_sync(pages);
        }
    }

    /// The variant to enter first, the state checked: found in the entry table (a block met here before, a pc not hot
    /// yet or one whose translation failed), else by the cache's lookups, else made.
    ///
    /// `pre`: what the offer's checks made ([`Dispatcher::offer`]: the cold filter's counter, the poll not due, the
    /// core ready and in the steady state, its key), taken as given.
    pub(super) fn first<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        pre: Option<&Pre>,
    ) -> Result<Found, &'static str> {
        self.fill_handle = usize::MAX;
        // every few offers: take back the blocks made off the machine's thread, hand off a warm start's makings ahead,
        // take in a store's next records
        if !self.jobs.is_empty()
            || (self.warm_go && self.warm_next < self.warm_profile.len())
            || !self.pending.is_empty()
        {
            self.filter.poll -= 1;
            if self.filter.poll == 0 {
                self.filter.poll = POLL;
                // the core's model before any block is made for it or taken from a store
                self.models(core);
                self.receive(core, bus);
                self.warm_ahead(core, bus);
                if !self.pending.is_empty() {
                    self.feed(core);
                }
            }
        }
        // the cold filter first: a pc with no block met fewer than `hot` times is refused at once
        let mut fresh = false;
        if let Some(p) = pre {
            fresh = p.fresh;
        } else if self.opts.hot > 1 && self.opts.cold {
            let c = &mut self.filter.cold[cold_slot(core.regs().pc)];
            match *c {
                HOT_PC => fresh = true,
                BLOCK_PC => {}
                MAKING_PC => return Err(MAKING),
                n => {
                    *c = n + 1;
                    let met = u32::from(*c);
                    if met < self.opts.hot.min(u32::from(COUNTS_BELOW)) {
                        return Err(NOT_HOT);
                    } else {
                        // hot now: every key there is translated at first sight
                        *c = HOT_PC;
                        fresh = true;
                    }
                }
            }
        }
        self.sync(core);
        self.sync_icache(core);
        if let Some(p) = pre {
            return self.first_found(core, bus, &p.key, p.slot, fresh);
        }
        if !self.models(core) {
            return Err(
                "not enterable: a core the translator does not model (page model, status layout, INTM window, costs, \
                 cache)",
            );
        }
        if !core.block_ready() {
            return Err(NOT_READY);
        }
        let lines = core.boundary_lines(bus);
        entry_state(self.opts.front.model, core.regs(), lines)?;
        let key = Key::of(core.regs());
        let slot = rec_slot(core.regs().pc, key);
        self.first_found(core, bus, &key, slot, fresh)
    }

    /// **Whether the translator models the core** (its page model, status layout and interrupt window one set of
    /// [`front::CoreModel`]'s, the costs and the cache the options'), decided once a core: its model is then the one
    /// blocks are made and entered by ([`front::FrontOptions::model`]). A core of another model than the blocks made
    /// here already is not.
    #[inline]
    pub(super) fn models<B: C55xBus>(&mut self, core: &Lead3<B>) -> bool {
        match self.cfg_ok {
            Some(ok) => ok,
            None => self.take_model(core.config()),
        }
    }

    /// [`Dispatcher::models`] at a core's first look.
    #[cold]
    fn take_model(&mut self, cfg: &ngfxe_cpu_c55x::Config) -> bool {
        let front = &mut self.opts.front;
        let none_made = self.cache.made == 0 && self.jobs.is_empty();
        let ok = match front::CoreModel::of(cfg) {
            Some(m) if m == front.model || none_made => {
                front.model = m;
                if m == front::CoreModel::REV2 {
                    self.frame.guest.mmrs_on_page_0();
                }
                cfg.cost == front.cost && (!front.icache || cfg.icache == ngfxe_cpu_c55x::ICacheModel::Lead3)
            }
            _ => false,
        };
        self.cfg_ok = Some(ok);
        ok
    }

    /// Whether the variant `r` at entry `e` (its start or a resume point), named by the entry record for `key`, runs
    /// the state `regs`: its own key matches on its mask, a resume point's cache blocks are held, and its entry checks
    /// pass.
    fn rec_holds(&self, r: Ref, e: u16, key: &Key, regs: &ngfxe_cpu_c55x::Regs) -> bool {
        self.cache.get(r).is_some_and(|v| {
            let checks = match e {
                0 if v.key.matches(*key, v.mask) => &v.checks,
                0 => return false,
                _ => match v.resumes.get(usize::from(e) - 1) {
                    Some(Some(p)) if p.key.matches(*key, p.mask) && holds(&self.frame, &p.fetched) => &p.checks,
                    _ => return false,
                },
            };
            checks
                .iter()
                .all(|&(f, x)| crate::field::get(regs, &self.frame, f) == x)
        })
    }

    /// **The entry record's variant** at (`pc`, `key`) for the state `regs` ([`DispatchOptions::follow_sides`]), as
    /// [`Dispatcher::first_found`]'s record path finds it: a block's start with no entry checks of its own, or a block
    /// or resume point of this key whose entry checks the state passes; else `None`. Changes nothing (no handle, swap
    /// or count).
    pub(super) fn rec_target(&self, pc: u32, key: Key, regs: &ngfxe_cpu_c55x::Regs) -> Option<Entry> {
        let s = *self.recs.get(rec_slot(pc, key))?;
        if !s.is(pc, &key) {
            return None;
        }
        match s.seen() {
            Seen::Block(r, 0) if s.flags & R_CHECKS == 0 && self.cache.get(r).is_some() => Some((r, 0)),
            Seen::Block(r, e) if self.rec_holds(r, e, &key, regs) => Some((r, e)),
            _ => None,
        }
    }

    /// [`Dispatcher::first`] past its checks of the core: the variant for the state's `key`, from the entry table, else
    /// the cache's lookups, else made (`slot`: the pair's record, [`rec_slot`]; `fresh`: every key at the pc hot).
    pub(super) fn first_found<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        key: &Key,
        slot: usize,
        fresh: bool,
    ) -> Result<Found, &'static str> {
        // a store's record for the pair, not taken in yet: taken in now, ahead of the others (its entry record set)
        let pc = core.regs().pc;
        debug_assert_eq!(slot, rec_slot(pc, *key), "another pair's record");
        if self.pending_at(pc) {
            let _ = self.take_pending(core, pc, *key);
        }
        let regs = core.regs();
        let (mine, seen, flags, alt) = {
            let s = &self.recs[slot];
            if s.handle == 0 {
                self.fill_handle = slot;
            }
            (s.is(pc, key), s.seen(), s.flags, s.alt)
        };
        if mine {
            match seen {
                // the record matches the pair whole and names a block's start with no entry checks of its own: the
                // block found for this very key, entered while it lives
                Seen::Block(r, 0) if flags & R_CHECKS == 0 && self.cache.get(r).is_some() => {
                    self.stats.firsts[0] += 1;
                    return Ok(Found::of((r, 0)));
                }
                Seen::Block(r, e) if self.rec_holds(r, e, key, regs) => {
                    self.stats.firsts[0] += 1;
                    return Ok(Found::of((r, e)));
                }
                // the pair's other variant (`Rec::alt`), found for this very key, whose entry checks pass: the two
                // swap in the record and its handle is filled as it runs
                Seen::Block(r, 0)
                    if alt != 0
                        && self.cache.get(Ref::from_bits(alt)).is_some_and(|v| {
                            v.checks
                                .iter()
                                .all(|&(f, x)| crate::field::get(regs, &self.frame, f) == x)
                        }) =>
                {
                    if let Some(s) = self.recs.get_mut(slot) {
                        (s.target, s.alt, s.handle) = (alt, r.bits(), 0);
                    }
                    self.fill_handle = slot;
                    self.stats.firsts[0] += 1;
                    return Ok(Found { block: alt, at: 0 });
                }
                Seen::Cold if !fresh && !self.heated(pc, *key) => {
                    return Err("not hot yet (a key's own heat)");
                }
                Seen::Failed(w, at) if at == self.epoch.writes as u32 => {
                    return Err(self.whys.get(usize::from(w)).copied().unwrap_or("given up"));
                }
                Seen::Making if self.making.contains_key(&(pc, key.hash())) => return Err(MAKING),
                _ => {}
            }
        }
        // the slow path: the cache's lookups, then a translation
        let key = *key;
        self.stats.slow[usize::from(mine)] += 1;
        if let Some(r) = self.cache.find(pc, key, regs) {
            self.put_entry(pc, key, Seen::Block(r, 0));
            self.fill_handle = slot;
            self.stats.firsts[1] += 1;
            return Ok(Found::of((r, 0)));
        }

        // a block that holds this bundle, entered there (unless one refused this state before)
        if self.opts.front.resumes && !(mine && seen == Seen::Direct) {
            let frame = &*self.frame;
            if let Some(e) = self.cache.find_resume(
                pc,
                key,
                None,
                |f| Some(crate::field::get(regs, frame, f)),
                |b| holds(frame, b),
            ) {
                self.put_entry(pc, key, Seen::Block(e.0, e.1));
                self.stats.firsts[2] += 1;
                return Ok(Found::of(e));
            }
        }
        if self.cache.given_up(pc) {
            let why = self
                .cache
                .failure(pc)
                .unwrap_or("given up: its blocks left at their first bundle");
            let seen = self.failed(why);
            self.put_entry(pc, key, seen);
            return Err(why);
        }
        if self.useless.get(&(pc, key.hash())) == Some(&(self.epoch.writes as u32)) {
            let why = USELESS;
            let seen = self.failed(why);
            self.put_entry(pc, key, seen);
            return Err(why);
        }
        if !(mine && seen == Seen::Cold) && !fresh && !self.heated(pc, key) {
            self.put_entry(pc, key, Seen::Cold);
            return Err("not hot yet (a key's own heat)");
        }
        if self.cache.variants_at(pc) >= self.opts.limits.variants {
            let seen = self.failed("the variants spent");
            self.put_entry(pc, key, seen);
            return Err("the variants spent");
        }
        let snap = *regs;
        let made = if self.exec_away && self.opts.away {
            self.make_away(core, bus, &snap)
        } else {
            self.make(core, bus, &snap)
        };
        let seen = match made {
            Ok(r) => Seen::Block(r, 0),
            // a fetch that would leave a trace now may not later: try again
            Err(Miss::Loud) => Seen::Empty,
            Err(Miss::Making) => Seen::Making,
            Err(Miss::Later) => Seen::Cold,
            Err(Miss::Failed(why)) => self.failed(why),
        };
        self.put_entry(pc, key, seen);
        if made.is_ok() {
            self.stats.firsts[3] += 1;
        }
        made.map(|r| Found::of((r, 0))).map_err(Miss::why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_cpu_c55x::Regs;
    use ngfxe_xlat::exec::Safe;

    /// A place put off is hot again after [`LATER`] meetings, by its own count where a block of another key lies at its
    /// pc, and by its pc's count in the cold filter where none does.
    #[test]
    fn a_place_put_off_is_hot_again_after_its_meetings() {
        const PC: u32 = 0x2_0000;
        let options = DispatchOptions {
            hot: 128,
            ..DispatchOptions::default()
        };
        let mut d = Dispatcher::new(Safe::new(), options);
        let key = Key::of(&Regs::zero());
        for (mark, after) in [(HOT_PC, 128 - LATER as u16), (BLOCK_PC, BLOCK_PC)] {
            d.preheat(PC, key);
            d.filter.cold[cold_slot(PC)] = mark;
            assert!(matches!(d.put_off(PC, key), Miss::Later));
            assert_eq!(d.filter.cold[cold_slot(PC)], after, "the pc's count");
            assert_eq!((1..1_000).find(|_| d.heated(PC, key)), Some(LATER), "its own count");
        }
        assert_eq!(d.stats.put_off, 2);
    }
}
