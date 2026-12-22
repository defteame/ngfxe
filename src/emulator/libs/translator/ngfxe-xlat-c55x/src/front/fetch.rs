// SPDX-License-Identifier: MPL-2.0

//! **The fetch through the instruction cache**: a bundle's cache blocks guarded or relied on, the misses a block fills
//! itself, a repeat's set-up fetches and the local loop queue.

use super::*;

impl Tx {
    /// **A plain fetch**: the bundle's, with the instruction cache off, from the range the bus declares
    /// (`C55xBus::PLAIN_FETCH`), its wait charged at the commit in the cycles the frame holds for its length
    /// ([`crate::frame::Part::fetch_cycles`]). The wait is rounded once a bundle, so a bundle with another wait (a port's,
    /// a repeat's set-up fetches) is the interpreter's. Outside a loop (`main`) the budget is checked again after it
    /// ([`FetchState::plain_cycles`]); in one, whose budget is checked an iteration at a time, the wait must be within
    /// a bound the check reserves.
    pub(super) fn plain_fetch<B: C55xBus>(&mut self, bd: &Bundle<B>, main: bool) -> Translated<()> {
        let refuse = no("a bundle whose fetch costs time (memory that waits, not through the instruction cache)");
        if !self.opts.bus.has(BusRules::PLAIN_FETCH) {
            return Err(refuse);
        }
        let Some((start, end, ticks)) = B::PLAIN_FETCH else {
            return Err(refuse);
        };
        let lo = bd.a.pc;
        let hi = bd.next;
        let words = hi.saturating_sub(lo).div_ceil(2);
        if !self.opts.icache
            || self.mode(Mode::Caen)?
            || lo < start
            || hi > end
            || !(1..=4).contains(&words)
            || ticks.checked_mul(words) != Some(bd.fetch_wait)
        {
            return Err(refuse);
        }
        let packed = self.b.ld(Field::FETCH_CYCLES);
        let part = self.b.shru(packed, i64::from((words - 1) * 16));
        let cycles = self.b.and(part, Val::C(0xffff));
        let ok = if main && self.setup_here && self.b.top_pos().1 {
            self.b.ne(cycles, Val::C(0))
        } else {
            // the bound: four cycles a word (45 ticks a word at 14 ticks a cycle fit); a wait past it (a faster clock)
            // or one that does not fit the frame's 16 bits (0) leaves the bundle to the interpreter
            let bound = match self.opts.unit {
                Unit::Cycles => i64::from(words) * 4,
                Unit::Bundles => i64::from(u16::MAX),
            };
            self.bundle.fetch.plain_bound = bound;
            let less_one = self.b.sub(cycles, Val::C(1));
            self.b.ltu(less_one, Val::C(bound))
        };
        self.guard(ok)?;
        self.bundle.fetch.plain_cycles = Some(cycles);
        Ok(())
    }

    /// The bundle's fetch through the instruction cache (its own, and the set-up fetches it owes,
    /// [`Tx::setup_guards`]): each cache block it takes is checked with the bundle's guards before it commits
    /// ([`ngfxe_xlat::ir::Inst::Fetched`]; a line not held leaves the bundle to the interpreter).
    pub(super) fn fetch_guards(&mut self, blocks: &[CacheBlock]) -> Translated<()> {
        let (here, top) = self.b.top_pos();
        for &(i, tag, lines) in blocks {
            if self.relied(i, tag, lines, here) {
                continue;
            }
            let ok = self.b.fetched(i, tag, lines);
            self.guard(ok)?;
            if top {
                self.b.fetch_checked.push((i, tag, lines, here, here, true));
            }
        }
        Ok(())
    }

    /// Whether the cache block `i` with tag `tag` and `lines` can be relied on as held: an earlier top-level check in
    /// the block holds it and no fill since may have replaced it (nothing else a block runs changes the cache). The
    /// reliance is noted at `here`, so a resume point between the two checks it at its entry (`ResumeSite::fetched`).
    fn relied(&mut self, i: u8, tag: u16, lines: u8, here: usize) -> bool {
        match self
            .b
            .fetch_checked
            .iter_mut()
            .find(|e| e.5 && e.0 == i && e.1 == tag && e.2 & lines == lines)
        {
            Some(e) => {
                e.4 = e.4.max(here);
                true
            }
            None => false,
        }
    }

    /// **The bundle's own fetch, misses filled** (`fill_here`): whether `blocks`, the cache blocks of its program bytes
    /// `[lo, hi)`, are all held is kept for the commit, which fills them if not ([`Tx::fill_at_commit`]). From then on
    /// they are held, and a block of another tag at one of their places may be gone: no later bundle relies on it.
    pub(super) fn fetch_fill(&mut self, blocks: &[CacheBlock], (lo, hi): (u32, u32), frozen: bool) {
        let (here, _) = self.b.top_pos();
        let mut all = Val::C(1);
        for &(i, tag, lines) in blocks {
            if self.relied(i, tag, lines, here) {
                continue;
            }
            let ok = self.b.fetched(i, tag, lines);
            all = if all == Val::C(1) { ok } else { self.b.and(all, ok) };
            // a frozen cache keeps nothing a fill brings: no later bundle relies on it, nothing replaced
            if !frozen {
                for e in self.b.fetch_checked.iter_mut().filter(|e| e.0 == i && e.1 != tag) {
                    e.5 = false;
                }
                self.b.fetch_checked.push((i, tag, lines, here, here, true));
            }
        }
        if all != Val::C(1) {
            self.bundle.fetch.fill_check = Some(all);
            self.bundle.fetch.fill_range = (lo, hi);
            self.bundle.fetch.fill_frozen = frozen;
        }
    }

    /// The bundle's fill check made a guard: the bundle reaches the I/O space (its waits are its accesses' too, and a
    /// guard may not follow a port read), so a line not held leaves it to the interpreter.
    pub(super) fn fill_to_guard(&mut self) -> Translated<()> {
        if self.bundle.fetch.plain_cycles.is_some() {
            return Err(no("a plain fetch with a possible bus wait"));
        }
        match self.bundle.fetch.fill_check.take() {
            Some(ok) => self.guard(ok),
            None => Ok(()),
        }
    }

    /// At the bundle's commit, past its guards and before it writes anything: a line its fetch did not find is filled
    /// ([`ngfxe_xlat::ir::Inst::Fill`]) and its cycles counted; a refused fill leaves the bundle to the interpreter.
    /// The miss is kept for the budget's check after the bundle ([`Tx::filled_exit`]).
    pub(super) fn fill_at_commit(&mut self) {
        let Some(ok) = self.bundle.fetch.fill_check.take() else {
            return;
        };
        let ((lo, hi), frozen) = (self.bundle.fetch.fill_range, self.bundle.fetch.fill_frozen);
        let c = self.b.var();
        let miss = self.b.eqz(ok);
        let pc = i64::from(self.bundle.bpc);
        self.b.if_(
            miss,
            |b| {
                b.emit(ngfxe_xlat::ir::Inst::Fill { dst: c, lo, hi, frozen });
                let refused = b.bin(Bin::LtS, Val::V(c), Val::C(0));
                b.if_(
                    refused,
                    |b| {
                        b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
                    },
                    |_| {},
                );
                b.count_val(CYCLES, Val::V(c));
            },
            |_| {},
        );
        self.bundle.fetch.fill_cycles = Some(miss);
    }

    /// After a bundle whose fetch may have filled, the block going on at `pc`: a budget in cycles is checked again for
    /// the bundles to the next check (it was checked without the fill's cycles), and the block ends at `pc` if it no
    /// longer holds them. Without a fill the segment's check holds already, so this check runs only under a miss.
    pub(super) fn filled_exit(&mut self, pc: u32) {
        let Some(miss) = self.bundle.fetch.fill_cycles.take() else {
            return;
        };
        if self.opts.unit != Unit::Cycles {
            return;
        }
        let id = i64::try_from(self.budget_checks.len()).unwrap_or(i64::MAX);
        self.budget_checks.push(self.bundles);
        let pc = i64::from(pc);
        let check = |b: &mut Builder| {
            let s = b.cycles_now();
            let need = b.bin(Bin::Add, s, Val::C(ngfxe_xlat::build::BUDGET_MARK + id));
            let budget = Val::V(b.budget);
            let short = b.bin(Bin::GtU, need, budget);
            b.if_(
                short,
                |b| {
                    b.exit_with(ExitKind::End, Val::C(pc), |_| {});
                },
                |_| {},
            );
        };
        // `miss` is this bundle's, at the top level, before any resume point after it
        self.b.if_(miss, check, |_| {});
    }

    /// The lines fetching bundle `bd` (at `lo`) takes: none from memory with no wait and no cache; through the cache,
    /// its lines (each a hit, [`Tx::fetch_guards`]), added to `blocks`. Memory that waits with no cache is refused.
    pub(super) fn fetch_of<B: C55xBus>(
        &mut self,
        bd: &Bundle<B>,
        lo: u32,
        blocks: &mut Vec<CacheBlock>,
    ) -> Translated<i64> {
        if bd.fetch_wait == 0 && !bd.cacheable {
            return Ok(0);
        }
        if !(bd.cacheable && self.cache_on) {
            return Err(no(
                "a bundle whose fetch costs time (memory that waits, not through the instruction cache)",
            ));
        }
        let hi = lo.wrapping_add(bd.next.wrapping_sub(lo) & 0xFF_FFFF);
        Ok(line_blocks(lo, hi, blocks))
    }

    /// `Lead3::setup_due` after the bundle just committed: it set a single repeat up, or moved the queue a local loop
    /// occupies to a running loop's (the loop context and the queue known before and after it; a context known to set
    /// no single repeat up, `BundleState::no_setup`, may be a value of the run).
    pub(super) fn setup_due(&self) -> Translated<bool> {
        let lc = match self.b.known(Field::LOOP_CTX) {
            Some(lc) => lc,
            None if self.bundle.no_setup => 0,
            None => return Err(no("the loop context unknown after a bundle")),
        };
        let q = [
            self.b
                .known(Field::IBQ0)
                .ok_or(no("the queue unknown after a bundle"))? as u32,
            self.b
                .known(Field::IBQ1)
                .ok_or(no("the queue unknown after a bundle"))? as u32,
        ];
        Ok((!self.bundle.fetch.single_before && lc & i64::from(SINGLE) != 0)
            || (q[0] < q[1] && q != self.bundle.fetch.ibq_before))
    }
}

/// The program bytes `[lo, hi)` fetched through the instruction cache (`ICache::fetch`: each 32-bit line from `lo`'s
/// to `hi`), as the cache blocks they take (index: address bits 11–4; tag: bits 23–12; lines: bit `n` for line `n`),
/// added to `blocks`. Returns the line count.
fn line_blocks(lo: u32, hi: u32, blocks: &mut Vec<CacheBlock>) -> i64 {
    let mut a = lo & !3;
    let mut n = 0;
    while a < hi {
        let line = a & 0xFF_FFFF;
        let (i, tag, bit) = (
            ((line >> 4) & 0xFF) as u8,
            ((line >> 12) & 0xFFF) as u16,
            1u8 << ((line >> 2) & 3),
        );
        match blocks.iter_mut().find(|e| e.0 == i && e.1 == tag) {
            Some(e) => e.2 |= bit,
            None => blocks.push((i, tag, bit)),
        }
        a = a.wrapping_add(4);
        n += 1;
    }
    n
}

/// `Lead3::setup_fetches` for the bundle just committed (`next` its next pc): a single repeat's instruction unless the
/// queue holds it, and a local loop's body (`rpt::local_body`), each through the instruction cache. Returns the lines
/// and the cache blocks they take, for the set-up bundle's guards when it is made again ([`Tx::setup_guards`]).
///
/// # Errors
/// What the interpreter's fetch would charge another way (memory that waits, not through the cache).
pub(super) fn setup_fetches<B: C55xBus>(
    t: &mut Tx,
    decode: &mut impl FnMut(u32) -> Option<Bundle<B>>,
    next: u32,
) -> Translated<(i64, Vec<CacheBlock>)> {
    let lc =
        t.b.known(Field::LOOP_CTX)
            .ok_or(no("the loop context unknown after a bundle"))?;
    let q = [
        t.b.known(Field::IBQ0).ok_or(no("the queue unknown after a bundle"))? as u32,
        t.b.known(Field::IBQ1).ok_or(no("the queue unknown after a bundle"))? as u32,
    ];
    let mut n = 0;
    let mut blocks = Vec::new();
    if !t.bundle.fetch.single_before && lc & i64::from(SINGLE) != 0 && !(q[0] <= next && next < q[1]) {
        let rb = decode(next).ok_or(no(LOUD))?;
        n += t.fetch_of(&rb, next, &mut blocks)?;
    }
    if q[0] < q[1]
        && q != t.bundle.fetch.ibq_before
        && lc & i64::from(BLOCK) != 0
        && !t.mode(Mode::C54cm)?
        && let Some(l) = Levels::of(lc as u8).ok().and_then(Levels::local)
    {
        let rsa = t.b.known(Field::RSA[l]).ok_or(no("RSA unknown"))? as u32;
        let rea = t.b.known(Field::REA[l]).ok_or(no("REA unknown"))? as u32;
        let len = decode(rea).ok_or(no(LOUD))?.next.wrapping_sub(rsa) & 0xFF_FFFF;
        let first = decode(rsa).ok_or(no(LOUD))?;
        if first.cacheable && t.cache_on {
            n += line_blocks(rsa, rsa.wrapping_add(len), &mut blocks);
        } else if first.fetch_wait != 0 {
            return Err(no(
                "a local loop's body in memory that waits, not through the instruction cache",
            ));
        }
    }
    Ok((n, blocks))
}

/// `rpt::local_fits`: from `start`'s aligned address, the packet at the loop's end (`last`) ends within the 64-byte
/// instruction buffer queue, on the 64th byte only as a parallel pair.
pub(super) fn local_fits<B: C55xBus>(start: u32, last: &Bundle<B>) -> bool {
    if last.stop().is_some() {
        return false;
    }
    let end = last.a.pc;
    let (len, pair) = if last.b().is_some() {
        (last.next.wrapping_sub(end) & 0xFF_FFFF, true)
    } else {
        (last.a.size(), false)
    };
    let span = end.wrapping_sub(start & !3).wrapping_add(len) & 0xFF_FFFF;
    !(span > 64 || (span == 64 && !pair))
}

/// Whether the bundle being translated fills its own fetch's misses ([`ngfxe_xlat::ir::Inst::Fill`]: the cache's rule
/// over the frame's mirror, through the executor's ports), and if so whether the cache is frozen (CAFRZ). Only in the
/// frontend's own loop (`main`), at the top level, with the freeze known and `[lo, hi)` in at most four cache blocks.
pub(super) fn fill_here(t: &mut Tx, main: bool, (lo, hi): (u32, u32)) -> Option<bool> {
    if !(main && t.setup_here && t.cache_on && t.b.top_pos().1 && hi > lo) {
        return None;
    }
    if ((hi - 1) >> 4) - (lo >> 4) >= 4 {
        return None;
    }
    t.mode(Mode::Cafrz).ok()
}
