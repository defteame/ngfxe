// SPDX-License-Identifier: MPL-2.0

//! **Chaining**: the dispatcher's links and those set in the blocks' code, dropped when a target goes or refuses the
//! state.

use super::*;
use crate::field::C55xFields as _;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Drops every link in the blocks' code by moving to the next generation.
    pub(super) fn drop_links(&mut self) {
        if self.in_code() {
            self.link_gen += 1;
            self.frame.head.link_gen = self.link_gen;
            self.tokens.clear();
            self.incoming.clear();
        }
    }

    /// Drops the links in the code into every entry of variant `r` (its start and its resume points), a block about to
    /// be dropped, and keeps the others: every other link leads to a live block verified at this code epoch, as when it
    /// was set. Dropping the whole generation at each useless block left the media rows' links (~40-220 K a run) for
    /// the dispatcher to follow and set again.
    pub(super) fn unlink_variant(&mut self, r: Ref) {
        if !self.in_code() {
            return;
        }
        let entries = self.cache.get(r).map_or(0, |v| v.resumes.len());
        for e in 0..=entries {
            if let Ok(e) = u16::try_from(e) {
                self.unlink_into((r, e));
            }
        }
    }

    /// Drops the links in the code into entry `to` (a closed resume point, an entry of a block being dropped) and keeps
    /// the others: dropping the whole generation at every close left ~1.2 M links of a call for the dispatcher to follow
    /// again.
    pub(super) fn unlink_into(&mut self, to: Entry) {
        let Some(ks) = self.incoming.remove(&to) else {
            return;
        };
        for k in ks {
            let Some(&(from, site, _)) = self.tokens.get(k as usize) else {
                continue;
            };
            let Some(f) = self.cache.get(from) else { continue };
            let Ok(point) = f.chains.binary_search(&site) else {
                continue;
            };
            // still set at this generation into `to` (else another replaced it)
            self.unset_ways(from, point, to);
        }
    }

    /// Unsets the ways of `from`'s chain point `point` that lead to `to` at this generation.
    pub(super) fn unset_ways(&mut self, from: Ref, point: usize, to: Entry) {
        let (generation, ways) = (self.link_gen, self.ways());
        let Some(f) = self.cache.get(from) else { return };
        let Some(c) = f.code_links.get(point).copied() else {
            return;
        };
        for w in 0..ways {
            if c.ways[w] == (generation, Some(to)) {
                self.exec.set_link(&f.code, point, w, None);
            }
        }
        if let Some(c) = self.cache.get_mut(from).and_then(|f| f.code_links.get_mut(point)) {
            for w in &mut c.ways[..ways] {
                if *w == (generation, Some(to)) {
                    *w = (0, None);
                }
            }
        }
    }

    /// Sets the dispatcher's link from `from`'s exit `site` to `to` in `from`'s code too, where it may be: a chain point
    /// there, no I/O at either end (unless only first bundles are held to the edge), at most [`LINK_CHECKS`] checks of
    /// registers no wider than 32 bits. `to` has just run (verified at this code epoch, its code ready).
    pub(super) fn link_in_code(&mut self, from: Ref, site: u16, to: Entry) {
        if !self.in_code() {
            return;
        }
        // the tokens outlive a generation (closes unlink their own), so cap them
        if self.tokens.len() >= TOKENS {
            self.drop_links();
        }
        let Some(f) = self.cache.get(from) else { return };
        let Ok(point) = f.chains.binary_search(&site) else {
            return;
        };
        let (generation, ways) = (self.link_gen, self.ways());
        let Some(c) = f.code_links.get(point).copied() else {
            return;
        };
        // already held, or tried and not held, at this generation
        if c.ways[..ways].contains(&(generation, Some(to)))
            || c.tried == (generation, Some(to))
            || f.exits.get(usize::from(site)).and_then(|e| e.link) != Some(to)
        {
            return;
        }
        // a link the code cannot hold is not tried again at this generation (retries cost ~1 % of a call)
        let tried = |s: &mut Self| {
            if let Some(c) = s.cache.get_mut(from).and_then(|f| f.code_links.get_mut(point)) {
                c.tried = (s.link_gen, Some(to));
            }
        };
        let Some(t) = self.cache.get(to.0) else { return };
        // every pass of a block on trial is the dispatcher's to count
        if t.trial && to.1 == 0 {
            return;
        }
        // a block that reaches the I/O space is linked in the code only when the dispatcher holds just its first
        // bundle to the step's edge (the link then checks the edge); else the dispatcher follows the link itself
        if (t.io || f.io) && !self.first_only() {
            return tried(self);
        }
        let edge_target = t.io && to.1 == 0;
        let mut checks = [front::KeyCheck::NONE; LINK_CHECKS];
        let most = LINK_CHECKS;
        let mut n = 0;
        // no check of a frame field such as a tripwire's age: the register file holds the last run's, the run's own
        // is in the frame; a link checks the age at the chain point (`exec::Link::instr`)
        let mut add = |c: front::KeyCheck| {
            let ok = n < most && !c.field.in_frame() && c.field.width().bits() <= 32;
            if ok {
                checks[n] = c;
                n += 1;
            }
            ok
        };
        let mut ok = f
            .link_checks
            .get(usize::from(site))
            .is_none_or(|cs| cs.iter().all(|&c| add(c)));
        // a resume point whose code relies on cache blocks checked before it: the link checks them too, against the
        // frame's mirror
        let mut fetched: &[(u8, u16, u8)] = &[];
        let (owed, need) = match to.1 {
            0 => ([0i64; ngfxe_xlat::frame::NCTR], t.need),
            e => match t.resumes.get(usize::from(e) - 1) {
                Some(Some(p)) if p.fetched.len() > LINK_FETCHED => return tried(self),
                Some(Some(p)) => {
                    fetched = &p.fetched;
                    for &(field, v) in &p.checks {
                        ok = ok
                            && u32::try_from(v).is_ok()
                            && add(front::KeyCheck {
                                field,
                                mask: if field.width().bits() >= 32 {
                                    u32::MAX
                                } else {
                                    (1u32 << field.width().bits()) - 1
                                },
                                value: v as u32,
                                ne: false,
                            });
                    }
                    (p.counts, p.need)
                }
                _ => return tried(self),
            },
        };
        if !ok {
            return tried(self);
        }
        let Some(ex) = f.exits.get(usize::from(site)) else {
            return;
        };
        let unit = match self.opts.front.unit {
            front::Unit::Bundles => ngfxe_xlat::frame::STEPS,
            front::Unit::Cycles => ngfxe_xlat::frame::CYCLES,
        };
        let token = self.tokens.len() as u64;
        let link = Link {
            to: &t.code,
            entry: to.1,
            need: u64::from(ex.counts[unit]) + u64::from(need),
            delta: core::array::from_fn(|i| i64::from(ex.counts[i]) - owed[i]),
            generation: self.link_gen,
            // entered while the run's spent budget is below the edge: the counter plus the exit's part, plus one
            edge_need: if edge_target { u64::from(ex.counts[unit]) + 1 } else { 0 },
            token,
            target: to.0.bits(),
            checks: &checks[..n],
            fetched,
            instr: u64::from(ex.counts[ngfxe_xlat::frame::INSTR]),
        };
        // the way: one not set at this generation, else the older
        let way = (0..ways)
            .find(|&w| c.ways[w].0 != generation)
            .unwrap_or(usize::from(c.next) % ways);
        self.exec.set_link(&f.code, point, way, Some(link));
        self.tokens.push((from, site, to));
        self.incoming.entry(to).or_default().push(token as u32);
        self.stats.links_set += 1;
        if let Some(c) = self.cache.get_mut(from).and_then(|f| f.code_links.get_mut(point)) {
            c.ways[way] = (generation, Some(to));
            c.next = ((way + 1) % ways) as u8;
        }
    }

    /// Drops `from`'s link from exit `site` to `to`, in the dispatcher and in the code.
    pub(super) fn unlink(&mut self, from: Ref, site: u16, to: Entry) {
        self.set_link_of(from, site, None, Vec::new());
        // the code's ways into it (one way: `set_link_of` unset it)
        if self.ways() > 1
            && let Some(point) = self.cache.get(from).and_then(|f| f.chains.binary_search(&site).ok())
        {
            self.unset_ways(from, point, to);
        }
    }

    /// The successor linked to `r`'s exit `site`, linking it now if it exists; `None` when the exit is not an end with
    /// a static pc, no variant waits there for the state, or the budget is short.
    ///
    /// **A link checked at run time**: a successor whose key depends on bits the exit leaves open is found by the
    /// state's own key and linked with checks of those bits ([`front::key_checks`]); a link whose checks fail is made
    /// again. An end at a computed pc is linked the same way, with a check of the pc; an end after a bundle that
    /// changed the entry's checks (`ExitKind::Recheck`), only once the state passes them again ([`entry_state`]).
    pub(super) fn next_linked<B: C55xBus>(
        &mut self,
        r: Ref,
        site: u16,
        left: u64,
        core: &Lead3<B>,
        bus: &mut B,
    ) -> Option<Entry> {
        let v = self.cache.get(r)?;
        let ex = *v.exits.get(usize::from(site))?;
        if left == 0 {
            return None;
        }
        match ex.kind {
            ExitKind::End => {}
            ExitKind::Recheck if self.opts.dynamic_links => {
                entry_state(core.regs(), core.boundary_lines(bus)).ok()?;
            }
            // a side exit at a known pc: to the entry record's variant for the state there, held to the budget as a
            // link is
            ExitKind::Side if self.opts.follow_sides => {
                let pc = ex.pc?;
                let regs = core.regs();
                let t = self.rec_target(pc, Key::of(regs), regs)?;
                let need = self.cache.get(t.0)?.need_at(t.1)?;
                if u64::from(need) > left {
                    return None;
                }
                self.stats.side_follows += 1;
                return Some(t);
            }
            _ => return None,
        }
        let computed = ex.pc.is_none() || ex.kind == ExitKind::Recheck;
        if computed && !self.opts.dynamic_links {
            return None;
        }
        let regs = core.regs();
        let pc = ex.pc.unwrap_or(regs.pc);
        let link = ex.link;
        let held = |checks: &[front::KeyCheck]| {
            checks
                .iter()
                .all(|c| c.holds(crate::field::get(regs, &self.frame, c.field) as u64))
        };
        // a target is alive when its variant is and (with `relink_closed`) its resume point is open
        let closed = self.opts.relink_closed;
        let alive = |t: &Entry| {
            self.cache
                .get(t.0)
                .is_some_and(|v| !closed || t.1 == 0 || v.need_at(t.1).is_some())
        };
        if closed && link.is_some_and(|t| t.1 != 0 && self.cache.get(t.0).is_some() && !alive(&t)) {
            self.stats.relinks_closed += 1;
        }
        let target = match link.filter(|t| alive(t)) {
            Some(t) if !ex.checked || v.link_checks.get(usize::from(site)).is_none_or(|c| held(c)) => t,
            // the exit's other successor, its checks holding: swap the two, no lookup
            Some(_) if v.alt_links.iter().any(|(s, t, c)| *s == site && alive(t) && held(c)) => {
                let v = self.cache.get_mut(r)?;
                let i = v.alt_links.iter().position(|a| a.0 == site)?;
                let (_, t, c) = v.alt_links.swap_remove(i);
                let s = usize::from(site);
                if let Some(old) = v.exits.get(s).and_then(|e| e.link) {
                    let oc = v.link_checks.get_mut(s).map(core::mem::take).unwrap_or_default();
                    v.alt_links.push((site, old, oc));
                }
                self.stats.swapped += 1;
                self.set_link_of(r, site, Some(t), c);
                t
            }
            _ => {
                // nothing found here before for this key at this pc, with nothing placed at the pc and the code epoch the
                // same since: nothing again (an end into the interpreter's code looks up once; a block made at another pc
                // leaves it be)
                let key = Key::of(regs);
                let mark = miss_mark(self.cache.placed_at(pc), self.epoch, key, pc);
                if ex.miss == mark {
                    self.stats.misses[1] += 1;
                    return None;
                }
                let exit_key = v
                    .exit_keys
                    .get(usize::from(site))
                    .copied()
                    .flatten()
                    .filter(|_| !computed);
                let Some((t, checks)) = self.lookup_link(pc, key, exit_key, ex.pc.is_none(), regs) else {
                    if let Some(e) = self.cache.get_mut(r).and_then(|v| v.exits.get_mut(usize::from(site))) {
                        e.miss = mark;
                    }
                    self.stats.misses[0] += 1;
                    return None;
                };
                self.stats.dynamic += u64::from(!checks.is_empty());
                // the replaced link, checked at run time, stays as the exit's other successor
                if let Some(old) = link
                    && old != t
                    && (!closed || old.1 == 0 || self.cache.get(old.0).is_some_and(|v| v.need_at(old.1).is_some()))
                    && let Some(v) = self.cache.get_mut(r)
                {
                    let s = usize::from(site);
                    if v.link_checks.get(s).is_some_and(|c| !c.is_empty()) {
                        let oc = v.link_checks.get_mut(s).map(core::mem::take).unwrap_or_default();
                        match v.alt_links.iter_mut().find(|a| a.0 == site) {
                            Some(a) => *a = (site, old, oc),
                            None => v.alt_links.push((site, old, oc)),
                        }
                    }
                }
                self.set_link_of(r, site, Some(t), checks);
                t
            }
        };
        let need = self.cache.get(target.0)?.need_at(target.1)?;
        // record the target so the run loop's next lookup finds it: a block's start; with `look_far` a resume point too,
        // where the pair's record names no block (a start made since goes first, as in the cache's own lookups)
        let key = Key::of(core.regs());
        let i = rec_slot(pc, key);
        let (mine, seen) = (self.recs[i].is(key.tag(pc)), self.recs[i].seen());
        let to = Seen::Block(target.0, target.1);
        if target.1 == 0 {
            if !(mine && seen == to) {
                self.put_entry(pc, key, to);
            }
            if self.recs[i].handle == 0 {
                self.fill_handle = i;
            }
        } else if self.opts.look_far {
            let kept = mine && matches!(seen, Seen::Block(r, _) if self.cache.get(r).is_some());
            if !kept {
                self.put_entry(pc, key, to);
            }
            if self.recs[i].handle == 0 {
                self.fill_handle = i;
            }
        }
        (u64::from(need) <= left).then_some(target)
    }

    /// The successor after a refusal: `from`'s exit `site` led to `refused`, whose entry checks refused the state. When
    /// the bus does not want the core back, the exit's successor is found again ([`Dispatcher::next_linked`]), if it is
    /// a different one; at most twice a chain (`relinks`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn relink<B: C55xBus>(
        &mut self,
        from: Ref,
        site: u16,
        refused: Entry,
        relinks: &mut u8,
        left: u64,
        core: &Lead3<B>,
        bus: &mut B,
    ) -> Option<Entry> {
        if self.opts.diag_ends {
            // the refused block's first entry check (a diagnostic)
            let f = self
                .cache
                .get(refused.0)
                .and_then(|v| v.checks.first())
                .map_or("no entry check", |c| c.0.name());
            *self.census.refused_fields.entry(f).or_insert(0) += 1;
        }
        self.census.relink_why = "twice already, or the bus wants the core back";
        if *relinks >= 2 || bus.yield_after_step() {
            return None;
        }
        *relinks += 1;
        self.census.relink_why = "no successor found for the state";
        let n = self.next_linked(from, site, left, core, bus)?;
        if n == refused {
            self.census.relink_why = match (refused.1 != 0, self.census.relink_code) {
                (true, true) => "the same target found again (a resume point, a link in the code)",
                (true, false) => "the same target found again (a resume point, the dispatcher's link)",
                (false, true) => "the same target found again (a block's start, a link in the code)",
                (false, false) => "the same target found again (a block's start, the dispatcher's link)",
            };
            return None;
        }
        self.stats.relinked += 1;
        Some(n)
    }

    /// The successor at `pc` for the state `regs` after an exit that determines `exit_key` (`None` for a computed pc):
    /// a block or resume point within the exit's key; else, with links checked at run time, the one the state's key
    /// finds, with the checks the link needs.
    pub(super) fn lookup_link(
        &self,
        pc: u32,
        key: Key,
        exit_key: Option<(Key, Key)>,
        computed_pc: bool,
        regs: &ngfxe_cpu_c55x::Regs,
    ) -> Option<(Entry, Vec<front::KeyCheck>)> {
        let frame = &*self.frame;
        // the variant whose entry checks the state passes (they become the link's)
        let state = |f| Some(crate::field::get(regs, frame, f));
        let fixed = exit_key.and_then(|(key, fixed)| {
            match self.cache.find_within(pc, key, Some(fixed), state) {
                Some(t) => Some((t, 0)),
                // a resume point the state passes and whose cache blocks are held
                None if self.opts.front.resumes => {
                    self.cache.find_resume(pc, key, Some(fixed), state, |b| holds(frame, b))
                }
                None => None,
            }
        });
        if let Some(t) = fixed {
            let mut checks = Vec::new();
            self.entry_checks_into(t, &mut checks);
            return Some((t, checks));
        }
        if !self.opts.dynamic_links {
            return None;
        }
        // by the state's key, checked on the bits the exit leaves open
        let t = match self.cache.find(pc, key, regs) {
            Some(t) => (t, 0),
            None if self.opts.front.resumes => self.cache.find_resume(
                pc,
                key,
                None,
                |f| Some(crate::field::get(regs, frame, f)),
                |b| holds(frame, b),
            )?,
            None => return None,
        };
        let (tk, tm) = match t.1 {
            0 => self.cache.get(t.0).map(|v| (v.key, v.mask))?,
            e => self
                .cache
                .get(t.0)
                .and_then(|v| v.resumes.get(usize::from(e) - 1)?.as_ref())
                .map(|p| (p.key, p.mask))?,
        };
        let need = match exit_key {
            Some((k, fixed)) if tk.matches(k, tm.and(fixed)) => tm.without(fixed),
            _ => tm,
        };
        let mut checks = front::key_checks(tk, need);
        self.entry_checks_into(t, &mut checks);
        if computed_pc {
            // a computed pc: the link holds only while the block computes this one
            checks.push(front::KeyCheck {
                field: ngfxe_xlat::field::Field::PC,
                mask: 0xFF_FFFF,
                value: pc,
                ne: false,
            });
        }
        Some((t, checks))
    }

    /// Adds to `out` a block start's entry checks of registers no wider than 32 bits, as a link's (a resume point's
    /// are its links' already).
    pub(super) fn entry_checks_into(&self, t: Entry, out: &mut Vec<front::KeyCheck>) {
        if t.1 != 0 {
            return;
        }
        let Some(v) = self.cache.get(t.0) else { return };
        for &(field, x) in &v.checks {
            let bits = field.width().bits();
            if bits > 32 || field.in_frame() || out.iter().any(|c| c.field == field) {
                continue;
            }
            let Ok(value) = u32::try_from(x) else { continue };
            out.push(front::KeyCheck {
                field,
                mask: if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 },
                value,
                ne: false,
            });
        }
    }

    /// Sets `r`'s link from exit `site` to `to` with `checks` (`None`: unlinked). With one way per chain point, a link
    /// in the code to another target is cleared.
    pub(super) fn set_link_of(&mut self, r: Ref, site: u16, to: Option<Entry>, checks: Vec<front::KeyCheck>) {
        let ways = self.ways();
        let Some(v) = self.cache.get_mut(r) else { return };
        let s = usize::from(site);
        if v.exits.get(s).and_then(|e| e.link) == to && v.link_checks.get(s).is_some_and(|c| *c == checks) {
            return;
        }
        if let Some(e) = v.exits.get_mut(s) {
            e.link = to;
            e.checked = !checks.is_empty();
        }
        if let Some(c) = v.link_checks.get_mut(s) {
            *c = checks;
        }
        // two ways per chain point: the code's links stay, each exact on its own; the new one is set beside them
        if ways > 1 {
            return;
        }
        let Ok(point) = v.chains.binary_search(&site) else {
            return;
        };
        if let Some(c) = v.code_links.get_mut(point) {
            if c.ways[0].0 == 0 && c.tried.0 == 0 {
                return;
            }
            *c = crate::cache::CodeLinks::default();
        }
        if let Some(v) = self.cache.get(r) {
            self.exec.set_link(&v.code, point, 0, None);
        }
    }
}
