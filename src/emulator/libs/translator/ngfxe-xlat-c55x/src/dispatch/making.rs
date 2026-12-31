// SPDX-License-Identifier: MPL-2.0

//! **The makings**: a block translated and compiled on the machine's thread, or handed off with copies of what it
//! needs and taken back when done; a warm start's makings ahead.

use super::*;

use ngfxe_cpu_c55x::xlat::{Bundle, FETCH};

use crate::cache::Bytes;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Translates and compiles the block the registers `snap` stand at, or takes its compiled code back from the park.
    pub(super) fn make<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        snap: &ngfxe_cpu_c55x::Regs,
    ) -> Result<Ref, Miss> {
        let (pc, key) = (snap.pc, Key::of(snap));
        // the content key: a variant made from these very bytes before comes back whole, untranslated (its pages are
        // marked as code again, as a flush may have cleared them)
        if let Some(r) = self.cache.unpark(pc, key, snap, self.epoch.writes, |span| {
            quiet_hash(bus, span).unwrap_or(0)
        }) {
            if let Some(v) = self.cache.get(r) {
                mark_block(core, &v.span);
            }
            self.sync(core);
            self.warm_pcs(r);
            return Ok(r);
        }
        // a warm start's making may be the first look at the core: the block is made by its model
        self.models(core);
        let mut copies = Vec::new();
        let res = front::translate(self.opts.front, snap, |at| copied(core, bus, &mut copies, at));
        // the pages marked as code, a failure's too (it stands while its bytes do): sync the frame before the block can
        // run
        match &res {
            Ok(b) => mark_block(core, &b.span),
            Err(e) if e.0 != front::LOUD => core.mark_code(pc, pc + FETCH as u32),
            Err(_) => {}
        }
        self.sync(core);
        match res {
            Ok(b) => {
                let hash = span_hash(&mut Copies(&copies), &b.span);
                self.stats.translated += 1;
                self.stats.ir += b.func.size() as u64;
                let code = self.exec.compile(&b.func);
                let r = self.insert_made(b, key, code, hash, self.epoch.writes);
                self.warm_pcs(r);
                Ok(r)
            }
            Err(e) => {
                self.stats.failed += 1;
                self.cache.note_failure(pc, e.0);
                Err(Miss::of(e.0))
            }
        }
    }

    /// The makings away at once at most ([`DispatchOptions::makings`]), if any count is kept.
    fn most_away(&self) -> Option<usize> {
        (self.soon && self.opts.makings != 0).then_some(self.opts.makings as usize)
    }

    /// **Hands off a warm start's makings ahead** ([`DispatchOptions::warm_ahead`]): the profile's next entries, each
    /// from the state its entry names, while fewer than the option's makings are in flight, and one at a time where they
    /// are to come apart ([`DispatchOptions::warm_every`]). Entries the cache holds, gave up on or has no room for are
    /// skipped. Where none may be, the offers' poll ends with the last making in flight (`Dispatcher::first`) until the
    /// run hands off its next.
    pub(super) fn warm_ahead<B: C55xBus + Ram + 'static>(&mut self, core: &mut Lead3<B>, bus: &mut B) {
        // no profile, or one that is through: the executor isn't asked
        if self.warm_next >= self.warm_profile.len() {
            self.warm_go = false;
            return;
        }
        let caps = self.exec.caps();
        self.soon = caps.answers_soon;
        let mut cap = caps.warm_ahead.unwrap_or(self.opts.warm_ahead) as usize;
        if let Some(most) = self.most_away() {
            // room left for the run's own
            cap = cap.min(most / 2);
        }
        if cap == 0 || !(self.exec_away && self.opts.away && caps.makes_away) {
            self.warm_go = false;
            return;
        }
        let (now, every) = (core.clock().local, self.opts.warm_every);
        // a clock set back (a restored machine) is past any time
        if every != 0 && now.wrapping_sub(self.warm_at) < every {
            return;
        }
        while self.warm_next < self.warm_profile.len() && self.jobs.len() < cap {
            let (pc, key, snap) = {
                let e = &self.warm_profile[self.warm_next];
                (e.pc, e.key, front::state_of(e.pc, e.key, &e.checks, &e.hints))
            };
            self.warm_next += 1;
            if self.cache.given_up(pc)
                || self.cache.find(pc, key, &snap).is_some()
                || self.cache.variants_at(pc) >= self.opts.limits.variants
            {
                continue;
            }
            self.stats.warm_ahead += 1;
            let _ = self.make_away(core, bus, &snap);
            if every != 0 {
                self.warm_at = now;
                return;
            }
        }
    }

    /// **Makes a warm start's next blocks with nothing run**
    /// ([`Blocks::make_named`](ngfxe_cpu_c55x::xlat::Blocks::make_named)), one at a time, so that a computer with little
    /// to spare has it for what runs meanwhile. Whether there are more, or one in flight.
    pub(super) fn names_made<B: C55xBus + Ram + 'static>(&mut self, core: &mut Lead3<B>, bus: &mut B) -> bool {
        self.models(core);
        self.receive(core, bus);
        let caps = self.exec.caps();
        self.soon = caps.answers_soon;
        let away = caps.warm_ahead != Some(0) && self.exec_away && self.opts.away && caps.makes_away;
        while self.jobs.is_empty()
            && let Some(e) = self.warm_profile.get(self.warm_next)
        {
            let (pc, key, snap) = (e.pc, e.key, front::state_of(e.pc, e.key, &e.checks, &e.hints));
            self.warm_next += 1;
            if self.cache.given_up(pc)
                || self.cache.find(pc, key, &snap).is_some()
                || self.cache.variants_at(pc) >= self.opts.limits.variants
            {
                continue;
            }
            self.stats.warm_ahead += 1;
            if away {
                let _ = self.make_away(core, bus, &snap);
            } else {
                let _ = self.make(core, bus, &snap);
                return true;
            }
        }
        if !self.jobs.is_empty() {
            self.exec.settle(200);
        }
        self.warm_next < self.warm_profile.len() || !self.jobs.is_empty()
    }

    /// Restores the cold filter's counters a making held, where they still hold [`MAKING_PC`].
    pub(super) fn put_back(&mut self, held: &[(usize, u16)]) {
        for &(i, was) in held {
            if let Some(c) = self.filter.cold.get_mut(i)
                && *c == MAKING_PC
            {
                *c = was;
            }
        }
    }

    /// **The block the registers `snap` stand at, made off the machine's thread** ([`DispatchOptions::away`]): its
    /// compiled code taken back from the park, else its making handed to the executor ([`Dispatcher::submit`]) and
    /// refused meanwhile ([`Miss::Making`]); one making per (pc, key) at a time.
    pub(super) fn make_away<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        snap: &ngfxe_cpu_c55x::Regs,
    ) -> Result<Ref, Miss> {
        let (pc, key) = (snap.pc, Key::of(snap));
        if self.making.contains_key(&(pc, key.hash())) {
            return Err(Miss::Making);
        }
        // the run hands off a making: its code is there, so a warm start's entries may follow
        self.warm_go = true;
        if let Some(r) = self.cache.unpark(pc, key, snap, self.epoch.writes, |span| {
            quiet_hash(bus, span).unwrap_or(0)
        }) {
            if let Some(v) = self.cache.get(r) {
                mark_block(core, &v.span);
            }
            self.sync(core);
            self.warm_pcs(r);
            return Ok(r);
        }
        if self.most_away().is_some_and(|most| self.jobs.len() >= most) {
            return Err(self.put_off(pc, key));
        }
        let m = Making {
            pc,
            key,
            snap: *snap,
            starts: alloc::vec![pc],
            round: 0,
            epoch: core.code_epoch(),
            first: Vec::new(),
            held: Vec::new(),
        };
        self.submit(core, bus, m)
    }

    /// Hands making `m` to the executor: on the machine's thread, copies from each of its starts a run of program bytes
    /// and decodes the bundles there from the copy ([`copied`]: the pre-decode cache untouched, the bus's fetch free of
    /// side effects); the frontend and the compile run in the executor
    /// ([`Executor::make_away`]). A run reads on past the block's end, into data too, so nothing of it is marked as
    /// code here: the block's own bytes are once it is back ([`Dispatcher::receive`]). [`Miss::Making`] while it is
    /// away; made here when the executor refuses it.
    pub(super) fn submit<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        mut m: Making,
    ) -> Result<Ref, Miss> {
        // asked at each making, once: a worker making blocks may stop, and then the machine's thread makes them
        let caps = self.exec.caps();
        self.soon = caps.answers_soon;
        if !caps.makes_away {
            self.put_back(&m.held);
            return self.make(core, bus, &m.snap);
        }
        // a warm start's making may be the first look at the core: the block is made by its model
        self.models(core);
        let mut bundles: Vec<(u32, Bundle<B>)> = Vec::with_capacity(RUN as usize);
        let mut copies: Vec<(u32, Vec<u8>)> = Vec::with_capacity(m.starts.len());
        for &start in &m.starts {
            let mut at = start;
            // a run's own go up: only one before it may hold the next
            let before = bundles.len();
            for _ in 0..RUN {
                if bundles[..before].iter().any(|(p, _)| *p == at) {
                    break;
                }
                let Some(bd) = copied(core, bus, &mut copies, at) else {
                    break;
                };
                let (next, stop) = (bd.next, bd.stop().is_some());
                bundles.push((at, bd));
                if stop || next <= at {
                    break;
                }
                at = next;
            }
        }
        bundles.sort_unstable_by_key(|e| e.0);
        // the interpreter runs these bundles until the block is back, and none of them starts a block meanwhile (the
        // cold filter's counters are held, except where a block lies already)
        if self.opts.hot > 1 && self.opts.cold {
            for (pc, _) in &bundles {
                let i = cold_slot(*pc);
                if let Some(c) = self.filter.cold.get_mut(i)
                    && *c != BLOCK_PC
                    && *c != MAKING_PC
                {
                    m.held.push((i, *c));
                    *c = MAKING_PC;
                }
            }
        }
        // the code epoch the copies stand at, and what lies at the pc
        m.epoch = core.code_epoch();
        m.first.clear();
        if let Some((at, bytes)) = copies.first()
            && *at == m.pc
        {
            m.first.extend(bytes.iter().take(FETCH));
        }
        // one round only where the executor says another costs more than it brings
        let last = m.round + 1 >= ROUNDS || !caps.rounds_away;
        let (opts, snap) = (self.opts.front, m.snap);
        let id = self.next_job;
        self.next_job += 1;
        let taken = if caps.makes_from_copies {
            // the copies as data, for an executor that makes blocks in another worker: each bundle as the bytes its
            // decode had and the bus's two answers it holds
            let fetched = bundles.iter().map(|(pc, bd)| {
                let mut buf = [0u8; FETCH];
                let n = Copies(&copies).bytes(*pc, &mut buf);
                crate::wire::BundleCopy {
                    pc: *pc,
                    bytes: buf[..n].to_vec(),
                    fetch_wait: bd.fetch_wait,
                    cacheable: bd.cacheable,
                }
            });
            let copied = crate::wire::Copied {
                page: core.config().page,
                opts,
                snap,
                bundles: fetched.collect(),
                copies,
                last,
            };
            let job = || make_job(opts, &snap, &bundles, &copied.copies, last);
            self.exec.make_copied(id, &copied, &job)
        } else {
            let job: Job = Box::new(move || make_job(opts, &snap, &bundles, &copies, last));
            self.exec.make_away(id, job)
        };
        if !taken {
            // the executor's thread or worker is gone: make the block here, on the machine's thread
            self.put_back(&m.held);
            return self.make(core, bus, &snap);
        }
        self.stats.jobs += 1;
        self.making.insert((m.pc, m.key.hash()), id);
        self.jobs.insert(id, m);
        Err(Miss::Making)
    }

    /// Takes back the makings that came back ([`Executor::made`]): a block goes into the cache unchecked, its pages
    /// marked as code from here on, and its entry record is set; its bytes may have changed since they were copied, so
    /// they are hashed at its first entry, across a flush of the core's code too (a restore, the translator taken to
    /// another core). A making that wants more bundles is handed off again with them; a failure is recorded as on the
    /// machine's thread where the same bytes still lie at its pc, and those are marked, so that other code laid there
    /// is tried; either is dropped when made before a flush.
    pub(super) fn receive<B: C55xBus + Ram + 'static>(&mut self, core: &mut Lead3<B>, bus: &mut B) {
        let mut back = core::mem::take(&mut self.back);
        // a record's wire bytes and a report's dump need the blocks' code here
        self.exec.whole(self.recorder.is_some() || self.opts.keep_ir);
        self.exec.made(&mut back);
        if back.is_empty() {
            self.back = back;
            return;
        }
        self.sync(core);
        let mut marked = false;
        for (id, made, code) in back.drain(..) {
            let Some(mut m) = self.jobs.remove(&id) else { continue };
            self.making.remove(&(m.pc, m.key.hash()));
            let held = core::mem::take(&mut m.held);
            self.put_back(&held);
            let (pc, key) = (m.pc, m.key);
            let across = m.epoch.flushes != self.epoch.flushes;
            let seen = if across && !matches!((&made, &code), (Made::Block(..), Some(_))) {
                self.stats.stale_jobs += 1;
                Seen::Empty
            } else {
                match made {
                    Made::Block(b, hash) => match code {
                        Some(code) => {
                            self.stats.translated += 1;
                            self.stats.made_away += 1;
                            self.stats.ir += b.func.size() as u64;
                            mark_block(core, &b.span);
                            marked = true;
                            let r = self.insert_made(*b, m.key, code, hash, crate::cache::UNVERIFIED);
                            self.warm_pcs(r);
                            Seen::Block(r, 0)
                        }
                        None => Seen::Empty,
                    },
                    Made::More(pcs) => {
                        self.stats.rounds += 1;
                        m.round += 1;
                        for p in pcs {
                            if !m.starts.contains(&p) {
                                m.starts.push(p);
                            }
                        }
                        match self.submit(core, bus, m) {
                            Ok(r) => Seen::Block(r, 0),
                            Err(Miss::Making) => Seen::Making,
                            Err(miss) => self.failed(miss.why()),
                        }
                    }
                    // a making the executor lost (its worker stopped) is made again later
                    Made::Lost => Seen::Empty,
                    Made::Failed(why) => {
                        self.stats.failed += 1;
                        if Miss::of(why) == Miss::Loud || changed(bus, pc, &m.first) {
                            Seen::Empty
                        } else {
                            core.mark_code(pc, pc + FETCH as u32);
                            marked = true;
                            self.cache.note_failure(pc, why);
                            self.failed(why)
                        }
                    }
                }
            };
            self.put_entry(pc, key, seen);
        }
        self.back = back;
        // the frame given the marks before a block runs
        if marked {
            self.sync(core);
        }
    }

    /// Translates the profile's variants ahead of running (the warm start): each (pc, key, sizes) made now from the
    /// code as it stands. Returns the blocks made.
    pub fn warm<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        profile: &[crate::cache::ProfileEntry],
    ) -> u64 {
        let mut n = 0;
        for e in profile {
            let snap = front::state_of(e.pc, e.key, &e.checks, &e.hints);
            if self.cache.given_up(e.pc) || self.cache.find(e.pc, e.key, &snap).is_some() {
                continue;
            }
            if self.make(core, bus, &snap).is_ok() {
                n += 1;
            }
        }
        n
    }
}

/// **A block's making from copies** ([`Job`]): the frontend over the bundles the core decoded (`bundles`, by address)
/// and the registers `snap`, and the hash of its bytes from their copies (`copies`, runs of program bytes by address);
/// nothing of the machine is reached. A bundle it wants that the copies lack makes it [`Made::More`], unless this is the
/// `last` round (the block then ends before it, as before a bundle not decoded).
pub(crate) fn make_job<B: C55xBus>(
    opts: front::FrontOptions,
    snap: &ngfxe_cpu_c55x::Regs,
    bundles: &[(u32, Bundle<B>)],
    copies: &[(u32, Vec<u8>)],
    last: bool,
) -> Made {
    let mut missing: Vec<u32> = Vec::new();
    let res = front::translate(opts, snap, |at| match bundles.binary_search_by_key(&at, |e| e.0) {
        Ok(i) => bundles.get(i).map(|e| e.1.clone()),
        Err(_) => {
            if !missing.contains(&at) {
                missing.push(at);
            }
            None
        }
    });
    if !missing.is_empty() && !last {
        return Made::More(missing);
    }
    match res {
        Ok(b) => {
            let hash = span_hash(&mut Copies(copies), &b.span);
            Made::Block(Box::new(b), hash)
        }
        Err(e) => Made::Failed(e.0),
    }
}

/// The bundle at `at` for a block, decoded from a copy of its bytes that joins `copies`, so that the block's hash, taken
/// from them ([`Copies`]), is of the very code it runs ([`Lead3::decode_copy`]). `None` where a fetch now would leave a
/// trace (a busy die, a bank the MCU holds): the interpreter fetches it when it runs it.
fn copied<B: C55xBus + Ram>(
    core: &Lead3<B>,
    bus: &mut B,
    copies: &mut Vec<(u32, Vec<u8>)>,
    at: u32,
) -> Option<Bundle<B>> {
    if !bus.fetch_quiet(at, at.wrapping_add(FETCH as u32)) {
        return None;
    }
    // a run goes on while the bundles do
    let on = |(lo, b): &(u32, Vec<u8>)| at.checked_sub(*lo).is_some_and(|d| d as usize <= b.len());
    let i = copies.iter().position(on).unwrap_or_else(|| {
        copies.push((at, Vec::new()));
        copies.len() - 1
    });
    let (lo, bytes) = &mut copies[i];
    let (from, had) = ((at - *lo) as usize, bytes.len());
    if had < from + FETCH {
        bytes.resize(from + FETCH, 0);
        let got = bus.fetch(lo.wrapping_add(had as u32) & 0xFF_FFFF, &mut bytes[had..]);
        bytes.truncate(had + got);
    }
    let to = bytes.len().min(from + FETCH);
    Some(core.decode_copy(bus, at, &bytes[from..to]))
}

/// Program bytes from copies (`(address, bytes)` runs), for a block's content hash: what the bus's fetch gave when
/// copied; a read past their end comes back short.
struct Copies<'a>(&'a [(u32, Vec<u8>)]);

impl Bytes for Copies<'_> {
    fn bytes(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let mut n = 0;
        while n < buf.len() {
            let a = addr.wrapping_add(n as u32) & 0xFF_FFFF;
            let Some((lo, bytes)) = self
                .0
                .iter()
                .find(|(lo, b)| (a.wrapping_sub(*lo) & 0xFF_FFFF) < b.len() as u32)
            else {
                break;
            };
            let off = (a.wrapping_sub(*lo) & 0xFF_FFFF) as usize;
            let take = (bytes.len() - off).min(buf.len() - n);
            buf[n..n + take].copy_from_slice(&bytes[off..off + take]);
            n += take;
        }
        n
    }
}
