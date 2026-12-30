// SPDX-License-Identifier: MPL-2.0

//! Recognising a waiting loop (the rule in `crate::mcu_wait`), and setting the MCU again after its virtual steps.

use super::pass::{replay, stretches, transients};
use super::*;

impl McuWait {
    /// Whether the batch about to run looks for waiting loops: not in the `2^n − 1` batches after `n` (≤ 3) in a row
    /// that confirmed none. A batch that does not look runs as with the skip off.
    pub(crate) fn batch(&mut self) -> bool {
        if self.skip_batches != 0 {
            self.skip_batches -= 1;
            self.stats.passed += 1;
            return false;
        }
        self.stats.looked += 1;
        self.batch_confirmed = self.stats.confirmed + self.stats.counted + self.stats.resumed;
        true
    }

    /// Ends a batch that looked, noting whether it confirmed or resumed a loop.
    pub(crate) fn batch_done(&mut self) {
        if self.stats.confirmed + self.stats.counted + self.stats.resumed != self.batch_confirmed {
            self.idle_batches = 0;
        } else {
            self.idle_batches = (self.idle_batches + 1).min(MAX_IDLE_BATCHES);
            self.skip_batches = (1 << self.idle_batches) - 1;
        }
    }

    /// Remembers a confirmed head `key` (`pc | Thumb`), replacing the oldest when every slot is taken.
    fn know(&mut self, key: u32) {
        if self.known_gen == 0 {
            self.known = [u32::MAX; KNOWN];
        }
        if self.known.contains(&key) {
            return;
        }
        self.known[self.known_next] = key;
        self.known_next = (self.known_next + 1) % KNOWN;
        self.known_gen += 1;
    }

    /// Forgets the head and its recording (a batch's start and end, the MCU not virtual). Failing heads are kept; they
    /// only delay a recording.
    pub(crate) fn reset(&mut self, f: &mut Fab) {
        self.head = None;
        self.drop_record(f);
    }

    /// Drops the recording, keeping the head.
    pub(super) fn drop_record(&mut self, f: &mut Fab) {
        self.phases.clear();
        self.fixed = None;
        self.cells.clear();
        self.window = None;
        self.count = None;
        self.log.clear();
        self.dlog.clear();
        self.passes = 0;
        self.polled = 0;
        self.parked = None;
        self.counted = 0;
        self.parked_moved = false;
        self.moved = false;
        self.trans.clear();
        self.rows.clear();
        self.shown = false;
        f.watch.restart(false);
    }

    /// The head's slot among the failing heads.
    fn slot(&self, head: u32) -> Option<usize> {
        self.failing.iter().position(|e| e.fails != 0 && e.head == head)
    }

    /// The recording failed: drops it and passes the head over for `2^n` visits after its `n`-th failure (`n` ≤
    /// [`MAX_FAILS`]); a new head takes the least recently used slot.
    fn fail(&mut self, f: &mut Fab) {
        self.drop_record(f);
        let Some(head) = self.head else { return };
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let i = self.slot(head).unwrap_or_else(|| {
            (0..HEADS)
                .max_by_key(|&i| {
                    let e = &self.failing[i];
                    if e.fails == 0 {
                        u64::MAX
                    } else {
                        u64::from(tick.wrapping_sub(e.used))
                    }
                })
                .unwrap_or(0)
        });
        let e = &mut self.failing[i];
        let again = e.head == head && e.fails != 0;
        let n = if again { (e.fails + 1).min(MAX_FAILS) } else { 1 };
        *e = Failing {
            head,
            fails: n,
            pass: 1 << n,
            used: tick,
            from: None,
            endless: again && e.endless,
        };
    }

    /// The recording has as many steps as it may ([`McuWait::reach`]) and has not come back to `head`: fails it. The
    /// head's slot keeps the state it started from, or, after a long look, that there is no end; a head where a long
    /// loop was confirmed before only loses that first.
    fn no_end(&mut self, f: &mut Fab, head: u32) {
        let from = self.phases.first().map(|p| sans_cycles(&p.core));
        let confirmed = self.long.iter().position(|&h| h == head);
        self.fail(f);
        if let Some(i) = self.slot(head) {
            let e = &mut self.failing[i];
            e.endless |= self.reach == MAX_PERIOD && confirmed.is_none();
            e.from = from.filter(|_| !e.endless);
        }
        if let Some(i) = confirmed {
            self.long.remove(i);
        }
    }

    /// Whether this visit of `head` is passed over after a failure; counts it, and notes a core that comes back in
    /// another state.
    fn passes_over(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, head: u32) -> bool {
        let Some(i) = self.slot(head) else { return false };
        let e = &mut self.failing[i];
        if e.pass == 0 {
            return false;
        }
        e.pass -= 1;
        if e.from.as_ref().is_some_and(|c| *c != sans_cycles(cpu.core())) {
            e.from = None;
        }
        true
    }

    /// A device phase fell inside the recording, which goes on; rule 3 checks the pass whole.
    pub(crate) fn external(&mut self) {
        if !self.phases.is_empty() && self.virt.is_none() {
            self.moved = true;
            // a parked loop will not resume
            self.parked_moved |= self.parked.is_some();
        }
    }

    /// The MCU's instruction touched a model (a device access, a shared store's write): fails the recording.
    pub(crate) fn touched(&mut self, f: &mut Fab) {
        if !self.phases.is_empty() {
            self.stats.fouled += 1;
            self.fail(f);
        }
    }

    /// After the MCU's instruction at `pc`: a short move back to `now` makes `now` the candidate head, unless a
    /// recording is under way.
    #[inline(always)]
    pub(crate) fn after(&mut self, pc: u32, now: u32) {
        if now < pc && pc - now <= MAX_BACK && self.phases.is_empty() && !self.blind {
            self.head = Some(now);
        }
    }

    /// Whether the MCU is virtual.
    #[inline(always)]
    pub(crate) const fn is_virtual(&self) -> bool {
        self.virt.is_some()
    }

    /// Whether an iteration is being recorded (not a parked record).
    #[inline(always)]
    pub(crate) fn recording(&self) -> bool {
        !self.phases.is_empty() && self.parked.is_none()
    }

    /// Whether a confirmed loop is parked.
    #[inline(always)]
    pub(crate) const fn is_parked(&self) -> bool {
        self.parked.is_some()
    }

    /// Whether the MCU lead (`crate::mcu_lead`) stops before `pc`, leaving the step to the batch: where that step
    /// would take a counting loop or start a recording. A head passed over counts the visit, as in [`McuWait::top`].
    pub(crate) fn lead_stop(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, pc: u32) -> bool {
        if self.head != Some(pc) || !self.phases.is_empty() {
            return false;
        }
        if !self.count_off && cpu.count_loop(f).is_some() {
            return true;
        }
        !self.passes_over(cpu, pc)
    }

    /// At a step's top, before the MCU's instruction at `pc`: records the step or compares at the head; `true` at the
    /// head of a confirmed waiting loop. Inlined for the common step: no recording, not at the head.
    #[inline(always)]
    pub(crate) fn top(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, pc: u32) -> bool {
        match self.head {
            Some(head) if head == pc || !self.phases.is_empty() => self.top_slow(cpu, f, head, pc),
            _ => false,
        }
    }

    /// [`McuWait::top`]'s slow path.
    #[inline(never)]
    fn top_slow(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, head: u32, pc: u32) -> bool {
        if self.phases.is_empty() {
            if pc != head {
                return false;
            }
            // a counting loop is taken at once
            if !self.count_off
                && let Some(l) = cpu.count_loop(f)
            {
                return self.count_take(cpu, f, l);
            }
            if !self.passes_over(cpu, head) {
                self.start(cpu, f, head);
            }
            return false;
        }
        if f.watch.foul || in_rom(pc) {
            self.stats.fouled += 1;
            self.fail(f);
            return false;
        }
        if pc == head {
            self.stats.compared += 1;
            let same = sans_cycles(cpu.core()) == sans_cycles(&self.phases[0].core)
                && cpu.fetch_region() == self.phases[0].fetch;
            // back at the head in another state after a device read (a register may hold the die's toggled DQ6 and
            // DQ2): one more pass, an iteration of two
            if !same && self.passes == 0 && !f.watch.dev_log.is_empty() && self.phases.len() < self.reach {
                self.passes = 1;
                self.push(cpu, f);
                return false;
            }
            core::mem::swap(&mut self.log, &mut f.watch.log);
            core::mem::swap(&mut self.dlog, &mut f.watch.dev_log);
            let ok = same
                && self.fixed.as_ref() == Some(&Fixed::of(cpu, f))
                && self.monotone(cpu)
                && self.pass_ok(f)
                && self.fetched_ok(f)
                && self.take_cells(f)
                && self.devices_ok(f);
            if !ok {
                self.fail(f);
                return false;
            }
            self.stats.confirmed += 1;
            self.know(head | u32::from(cpu.is_thumb()));
            if self.phases.len() > FIRST_PERIOD && !self.long.contains(&head) {
                if self.long.len() == LONG {
                    self.long.remove(0);
                }
                self.long.push(head);
            }
            self.stats.moved += u64::from(self.moved);
            self.stats.changed += u64::from(!self.trans.is_empty());
            if let Some(i) = self.slot(head) {
                self.failing[i] = Failing::default();
            }
            let all = |bit: u32| self.phases.iter().all(|p| p.core.cpsr & bit != 0);
            self.masks = (all(ngfxe_cpu_arm::psr::I), all(ngfxe_cpu_arm::psr::F));
            self.at = Counts::of(cpu);
            self.at_ibit = Ibit::of(f);
            self.at_nor = NorMarks::of(f);
            self.window = window_of(cpu, f);
            self.generation = f.view.generation();
            self.room = self.cycles_room().min(self.devices_room(f));
            self.polled = 0;
            self.counted = 0;
            self.at_steps = f.cx.steps;
            f.watch.on = false;
            return true;
        }
        if cpu.fetch_region() != self.phases[0].fetch {
            self.fail(f);
            return false;
        }
        if self.phases.len() >= self.reach {
            self.no_end(f, head);
            return false;
        }
        self.push(cpu, f);
        false
    }

    /// Takes a counting loop at its head, when the window is memory no other master writes and the pc is outside the
    /// boot ROM.
    fn count_take(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, l: CountLoop) -> bool {
        let own = window_of(cpu, f).is_some_and(|w| w.0 != kind::MMIO && !w.1);
        // the I-bit observer is up to date (the loop keeps the I bit)
        let seen = !f.sw.irq_deliver || f.run.i_prev == i32::from(cpu.cpsr() & ngfxe_cpu_arm::psr::I != 0);
        if !own || !seen || f.rom_due(l.head) || l.max_insns() == 0 {
            return false;
        }
        let w: u32 = if cpu.is_thumb() { 2 } else { 4 };
        self.cells.clear();
        let head = u64::from(l.head);
        if !self.cells.take(f, head, head + 4 * u64::from(w)) {
            self.cells.clear();
            return false;
        }
        if let Some(i) = self.slot(l.head) {
            self.failing[i] = Failing::default();
        }
        self.window = window_of(cpu, f);
        self.generation = f.view.generation();
        self.room = l.max_insns();
        let cpsr = cpu.cpsr();
        self.masks = (cpsr & ngfxe_cpu_arm::psr::I != 0, cpsr & ngfxe_cpu_arm::psr::F != 0);
        self.know(l.head | u32::from(cpu.is_thumb()));
        self.count = Some(l);
        self.stats.counted += 1;
        f.watch.on = false;
        true
    }

    /// Starts a recording at the visit of `head`, when the MCU's state allows: of [`MAX_PERIOD`] steps at most where a
    /// longer loop was confirmed before or the core has come back in one state since a look ended at [`FIRST_PERIOD`],
    /// else of that many.
    fn start(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, head: u32) {
        // the fetch window: the MCU's RAM or the NOR read as its array, which no other master writes (a write there
        // fouls the recording)
        let own = window_of(cpu, f).is_some_and(|w| w.0 != kind::MMIO && !w.1);
        let b = cpu.binding();
        if !own || b.pending_pabt || b.inject_dabt_at != 0 || b.inject_pabt_at != 0 || in_rom(cpu.exec_pc()) {
            self.fail(f);
            return;
        }
        self.stats.recorded += 1;
        let from = self.slot(head).and_then(|i| self.failing[i].from.as_ref());
        let long = self.long.contains(&head) || from.is_some_and(|c| *c == sans_cycles(cpu.core()));
        self.reach = if long { MAX_PERIOD } else { FIRST_PERIOD };
        self.stats.long += u64::from(long);
        self.fixed = Some(Fixed::of(cpu, f));
        self.moved = false;
        self.passes = 0;
        f.watch.restart(true);
        self.push(cpu, f);
    }

    /// One step's top recorded.
    fn push(&mut self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &Fab) {
        let t = &cpu.binding().trip;
        self.phases.push(Phase {
            core: cpu.core().clone(),
            counts: Counts::of(cpu),
            taint: (t.c_taint, t.c_taint_pc),
            fetch: cpu.fetch_region(),
            ibit: Ibit::of(f),
            log: f.watch.log.len(),
            dlog: f.watch.dev_log.len(),
            nor: NorMarks::of(f),
        });
    }

    /// Whether the pass's device reads hold: each CTSI read answers as recorded
    /// ([`ngfxe_ip_upp::ctsi::Ctsi::quiet_read`]) and the die's toggle bits are back at the iteration's start, so later
    /// passes read the recorded answers while the die's operation lasts ([`McuWait::devices_room`]).
    fn devices_ok(&self, f: &Fab) -> bool {
        if self.dlog.is_empty() {
            return true;
        }
        let n = NorMarks::of(f);
        let first = self.phases[0].nor;
        self.devices_hold(f) && (!self.dlog.iter().any(|r| r.nor) || (n.dq6, n.dq2) == (first.dq6, first.dq2))
    }

    /// Whether each of the pass's CTSI reads answers as recorded.
    fn devices_hold(&self, f: &Fab) -> bool {
        self.dlog.iter().filter(|r| !r.nor).all(|r| {
            let off = f
                .view
                .region_at(r.a)
                .and_then(|i| f.view.region(i))
                .map(|g| r.a.wrapping_sub(g.base) & !1);
            off.and_then(|o| f.d.ctsi.quiet_read(o)).map(u32::from) == Some(r.v)
        })
    }

    /// The steps from the confirming visit that the device reads leave room for: every skipped status read falls before
    /// the die's next edge ([`ngfxe_part_mem::nor::Nor::next_edge`]), and no poll-detector site the pass reads reaches
    /// its threshold unreported (the MCU must run the step that prints its `POLL` line).
    fn devices_room(&self, f: &Fab) -> u64 {
        if self.dlog.is_empty() {
            return u64::MAX;
        }
        let p = self.phases.len() as u64;
        let now = f.cx.now;
        let mut room = u64::MAX;
        if self.dlog.iter().any(|r| r.nor)
            && let Some(edge) = f.d.nor.nor.next_edge(now)
        {
            room = room.min(edge.saturating_sub(now).saturating_sub(1));
        }
        let det = &f.obs.poll;
        if det.enabled && !det.quiet {
            for (i, r) in self.dlog.iter().enumerate() {
                if self.dlog[..i].iter().any(|x| (x.pc, x.a) == (r.pc, r.a)) {
                    continue;
                }
                let c = self.dlog.iter().filter(|x| (x.pc, x.a) == (r.pc, r.a)).count() as u64;
                match det.site(r.pc, r.a) {
                    None => return 0,
                    Some(s) if s.level < PollLevel::D1 as u8 && !s.reported => {
                        let left = u64::from(det.k).saturating_sub(u64::from(s.reads) + 1);
                        room = room.min((left / c).saturating_mul(p));
                    }
                    Some(_) => {}
                }
            }
        }
        room
    }

    /// Brings the poll detector to `n` steps from the confirming visit: hands it, in order, the iteration's device
    /// reads it has not seen, as the bus observer would (within [`McuWait::devices_room`]).
    fn poll_to(&mut self, f: &mut Fab, n: u64) {
        let m = self.dlog.len() as u64;
        if m == 0 {
            return;
        }
        let p = self.phases.len() as u64;
        let due = (n / p) * m + self.phases[(n % p) as usize].dlog as u64;
        for i in self.polled..due {
            let r = self.dlog[(i % m) as usize];
            let _ = f.obs.poll.read(&mut f.cx.fx, r.pc, r.a, r.v, r.w.bytes(), 0);
        }
        self.polled = self.polled.max(due);
    }

    /// Checks the pass whole at its head (rule 3): [`replay`], then [`transients`].
    fn pass_ok(&mut self, f: &Fab) -> bool {
        let ok = replay(&self.log, f, &mut self.keys, &mut self.vals);
        if ok {
            let starts = self.phases.iter().map(|p| p.log);
            transients(
                &self.log,
                starts,
                f,
                &self.keys,
                &mut self.vals,
                &mut self.trans,
                &mut self.rows,
            );
            stretches(&self.log, &mut self.trans_at);
        }
        ok
    }

    /// Whether each step's prefetch (the pending instruction and the word after it) still matches memory. The replay
    /// checks data only, and a device phase or the pass may have rewritten the code. mGBA's few prefetches that are not
    /// memory's (an `MSR` into Thumb state's `NOP`) refuse the pass.
    fn fetched_ok(&self, f: &Fab) -> bool {
        self.phases.iter().all(|p| {
            let w: u32 = if p.core.thumb { 2 } else { 4 };
            let exec = p.core.gprs[ngfxe_cpu_arm::PC].wrapping_sub(w);
            (0..2u32).all(|k| {
                Cell::at(f, exec.wrapping_add(k * w), w as u8).is_some_and(|c| {
                    let b = c.bytes;
                    let v = if w == 2 {
                        u32::from(<Arm7tdmiBe32 as CoreVariant>::ENDIAN.half([b[0], b[1]]))
                    } else {
                        <Arm7tdmiBe32 as CoreVariant>::ENDIAN.word(b)
                    };
                    v == p.core.prefetch[k as usize]
                })
            })
        })
    }

    /// Whether the recorded cycles grow up to the visit, each with `nextEvent` one past it (no event between).
    fn monotone(&self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>) -> bool {
        let now = Counts::of(cpu);
        let mut last = None;
        for (core, cycles) in self
            .phases
            .iter()
            .map(|p| (&p.core, p.counts.cycles))
            .chain(core::iter::once((cpu.core(), now.cycles)))
        {
            if i64::from(core.next_event) != cycles + 1 || last.is_some_and(|l| cycles <= l) {
                return false;
            }
            last = Some(cycles);
        }
        true
    }

    /// Takes the memory the iteration depends on with its values now: the addresses in its log and each step's three
    /// instruction words (pending, next, prefetched), those that touch or overlap as one stretch. `false` when there
    /// are too many stretches or one is not plain memory.
    fn take_cells(&mut self, f: &Fab) -> bool {
        let mut at = core::mem::take(&mut self.at_buf);
        at.clear();
        at.extend(self.log.iter().map(|e| (e.a, u32::from(e.n))));
        for p in &self.phases {
            let w: u32 = if p.core.thumb { 2 } else { 4 };
            at.push((p.core.gprs[ngfxe_cpu_arm::PC].wrapping_sub(w), 3 * w));
        }
        at.sort_unstable();
        self.cells.clear();
        let mut ok = true;
        let mut run: Option<(u64, u64)> = None;
        for &(a, n) in &at {
            let (a, end) = (u64::from(a), u64::from(a) + u64::from(n));
            if let Some((_, to)) = &mut run
                && a <= *to
            {
                *to = end.max(*to);
                continue;
            }
            if let Some((from, to)) = run.replace((a, end))
                && !self.cells.take(f, from, to)
            {
                ok = false;
                break;
            }
        }
        self.at_buf = at;
        ok && run.is_none_or(|(from, to)| self.cells.take(f, from, to))
    }

    /// The steps from the confirming visit before the core's cycles reach the binding's rebase (each instruction adds
    /// at least one cycle).
    fn cycles_room(&self) -> u64 {
        let p = self.phases.len() as u64;
        let d = self.at.cycles - self.phases[0].counts.cycles;
        let room = i64::from(CYCLE_REBASE_AT) - 1 - self.at.cycles;
        if d <= 0 || room <= d {
            return 0;
        }
        // whole iterations that keep the end below the rebase, the last one's steps included
        ((room / d) as u64).saturating_sub(1).saturating_mul(p)
    }

    /// Whether the interrupt lines leave the loop alone: each low or masked at every step, or delivery off
    /// (`--no-irq-deliver`).
    pub(super) fn lines_ok(&self, f: &mut Fab) -> bool {
        let (irq, fiq) = f.lines();
        !f.sw.irq_deliver || ((!irq || self.masks.0) && (!fiq || self.masks.1))
    }

    /// Whether the loop's world is as confirmed: the lines, the MCU's clock, the regions, the window, the cells and the
    /// CTSI's answers. The die needs no test: a loop runs only in plain memory, the die leaves its array only on an MCU
    /// command (which the virtual MCU never makes) and the window's kind flips with it, and its quiet reads stay within
    /// `McuWait::devices_room`. So a loop in PDRAM runs on while the die erases (the 3220 flash driver's delay loop).
    pub(super) fn world_ok(&self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab) -> bool {
        self.lines_ok(f)
            && f.d.ctsi.mcu_clock_on()
            && f.view.generation() == self.generation
            && window_of(cpu, f) == self.window
            && self.cells.same(f)
            && self.devices_hold(f)
    }

    /// Whether a device phase that moved `moved` leaves what [`McuWait::world_ok`] reads as it was: it is looked at
    /// after every other phase, and agent 1, gated since, changed no memory. A screen refresh's unit moves neither the
    /// CTSI nor memory. The CTSI's quiet input edges move none of its outputs, but a register the iteration reads may
    /// hold their count.
    #[inline]
    pub(super) fn untouched_by(&self, moved: Moved) -> bool {
        self.seen
            && match moved {
                Moved::Unit => true,
                Moved::Edges => self.dlog.is_empty(),
                Moved::Any => false,
            }
    }

    /// Sets the bytes the iteration changes and puts back to row `r`.
    fn lay(&self, f: &mut Fab, r: usize) {
        let m = self.trans.len();
        // these writes bypass the core's stores: tell the MCU's code pages
        if m != 0 {
            for &(lo, hi) in &self.trans_at {
                f.code_wrote(lo, hi);
            }
        }
        for (&(s, off), &b) in self.trans.iter().zip(self.rows.get(r * m..(r + 1) * m).unwrap_or(&[])) {
            if let Some(x) = f.stores.bytes_mut(s).get_mut(off as usize) {
                *x = b;
            }
        }
    }

    /// Before a device phase while the MCU is virtual: lays the bytes the iteration changes and puts back as the steps
    /// passed leave them, and brings the poll detector to those steps, so the phase's DMA reads of MMIO reach it in
    /// order. Inlined: a no-op for an iteration that changes no byte and reads no device.
    #[inline]
    pub(crate) fn show(&mut self, f: &mut Fab) {
        if !self.trans.is_empty() || !self.dlog.is_empty() {
            self.show_slow(f);
        }
    }

    /// [`McuWait::show`]'s slow path.
    #[inline(never)]
    fn show_slow(&mut self, f: &mut Fab) {
        if let Some(v) = self.virt {
            if !self.trans.is_empty() {
                self.lay(f, (v % self.phases.len() as u64) as usize);
                self.stats.shown += 1;
            }
            self.poll_to(f, v);
        }
    }

    /// After the device phase: `false` if it changed one of those bytes (memory stays and the MCU must wake,
    /// [`McuWait::shown`]); else puts them back to the head's values, which the cells expect.
    #[inline]
    pub(crate) fn unshow(&mut self, f: &mut Fab) -> bool {
        self.trans.is_empty() || self.unshow_slow(f)
    }

    /// [`McuWait::unshow`]'s slow path.
    #[inline(never)]
    fn unshow_slow(&mut self, f: &mut Fab) -> bool {
        let Some(v) = self.virt else { return true };
        let m = self.trans.len();
        let r = (v % self.phases.len() as u64) as usize;
        let row = self.rows.get(r * m..(r + 1) * m).unwrap_or(&[]);
        let kept = self
            .trans
            .iter()
            .zip(row)
            .all(|(&(s, off), &b)| f.stores.bytes(s).get(off as usize) == Some(&b));
        if kept {
            self.lay(f, 0);
        } else {
            self.shown = true;
        }
        kept
    }

    /// Sets the MCU where `n` steps from the confirming visit leave it ([`McuWait::set_to`], or a counting loop's
    /// closed form) and drops the record: the MCU runs again.
    pub(super) fn materialise(&mut self, cpu: &mut Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, n: u64) {
        if self.count.is_none() {
            self.set_to(cpu, f, n);
            self.virt = None;
            self.drop_record(f);
            return;
        }
        if let Some(l) = self.count.take() {
            // a counting loop: the core's closed form; it reads and writes no memory
            cpu.count_loop_run(&l, n);
            let poll = &mut f.obs.poll;
            if poll.enabled {
                poll.asleep = false;
                poll.n_blocks_seen = poll.n_blocks_seen.wrapping_add(n);
            }
            self.stats.steps += n;
            self.stats.count_steps += n;
            self.virt = None;
            self.drop_record(f);
        }
    }

    /// Sets the MCU where `n` steps from the confirming visit leave a recorded iteration, keeping the record: step
    /// `n mod p` with its counts moved by the iterations passed, the I-bit observer and the changed bytes where the
    /// record leaves them, and the poll detector's blocks one a step.
    pub(super) fn set_to(&mut self, cpu: &mut Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, n: u64) {
        let p = self.phases.len() as u64;
        let (q, r) = (n / p, (n % p) as usize);
        let first = self.phases[0].counts;
        let ph = &self.phases[r];
        let c = ph.counts.shifted(q + 1, &first, &self.at);
        // the core keeps its `nextEvent` hook and the fetch mask's bit 1 (a loop parked in one state may resume in the
        // other)
        let (c_taint, c_taint_pc) = ph.taint;
        let counts = TripCounts {
            n_arm: c.arm,
            n_thumb: c.thumb,
            n_thumb_mul: c.mul,
            n: c.forms,
            c_taint,
            c_taint_pc,
        };
        cpu.set_iteration(&ph.core, c.cycles as i32, &counts);
        // the view's counts moved by the loop's accesses since `counted` (a DMA's count once, as the DMA's); its device
        // reads count as view reads and quiet reads, and the die's toggle bits and counts follow the record
        let (rn, wn, dn) = self.own_accesses(n);
        let (rc, wc, dc) = self.own_accesses(self.counted);
        let v = f.view.counters_mut();
        v.n_reads = v
            .n_reads
            .wrapping_add(rn.wrapping_sub(rc))
            .wrapping_add(dn.wrapping_sub(dc));
        v.n_writes = v.n_writes.wrapping_add(wn.wrapping_sub(wc));
        if !self.dlog.is_empty() {
            ph.nor.shifted(q + 1, &self.phases[0].nor, &self.at_nor).put(f);
            f.mcu_quiet_reads = f.mcu_quiet_reads.wrapping_add(dn.wrapping_sub(dc));
        }
        ph.ibit.shifted(q + 1, p, &self.phases[0].ibit, &self.at_ibit).put(f);
        // memory as the steps before r leave it, unless a device phase changed a shown byte
        if !self.shown {
            self.lay(f, r);
        }
        let poll = &mut f.obs.poll;
        if poll.enabled {
            poll.asleep = false;
            poll.n_blocks_seen = poll.n_blocks_seen.wrapping_add(n.wrapping_sub(self.counted));
        }
        self.poll_to(f, n);
        self.stats.steps += n.saturating_sub(self.counted);
        self.counted = n;
    }

    /// The loop's plain reads, plain writes and device reads in the first `n` steps from the confirming visit.
    fn own_accesses(&self, n: u64) -> (u64, u64, u64) {
        let p = self.phases.len() as u64;
        let (q, r) = (n / p, (n % p) as usize);
        let own = |log: &[Access]| {
            let w = log.iter().filter(|e| e.write).count() as u64;
            (log.len() as u64 - w, w)
        };
        let (rp, wp) = own(&self.log);
        let (rr, wr) = own(self.log.get(..self.phases[r].log).unwrap_or(&[]));
        let d = q
            .wrapping_mul(self.dlog.len() as u64)
            .wrapping_add(self.phases[r].dlog as u64);
        (
            q.wrapping_mul(rp).wrapping_add(rr),
            q.wrapping_mul(wp).wrapping_add(wr),
            d,
        )
    }

    /// Whether the loop may be parked at a batch's end: a recorded iteration (not a counting loop) that changes no
    /// byte, so memory holds the head's values throughout.
    pub(super) fn parkable(&self) -> bool {
        self.virt.is_some() && self.count.is_none() && self.trans.is_empty()
    }

    /// Whether a parked loop may resume `m` steps from the confirming visit. The MCU must stand at recorded step
    /// `m mod p` (its core as recorded, cycles aside; its counts, tripwire carry, I-bit observer and die marks moved by
    /// the iterations passed), so the steps since the park ran only the loop. `Fixed` must be unchanged, the world as
    /// confirmed, `m` within the room, and no device phase marked.
    pub(super) fn resumable(&self, cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, m: u64) -> bool {
        let p = self.phases.len() as u64;
        if p == 0 || self.parked_moved || m >= self.room {
            return false;
        }
        let (q, r) = (m / p, (m % p) as usize);
        let first = &self.phases[0];
        let ph = &self.phases[r];
        let t = &cpu.binding().trip;
        sans_cycles(cpu.core()) == sans_cycles(&ph.core)
            && cpu.fetch_region() == ph.fetch
            && Counts::of(cpu) == ph.counts.shifted(q + 1, &first.counts, &self.at)
            && (t.c_taint, t.c_taint_pc) == ph.taint
            && Ibit::of(f) == ph.ibit.shifted(q + 1, p, &first.ibit, &self.at_ibit)
            && (self.dlog.is_empty() || NorMarks::of(f) == ph.nor.shifted(q + 1, &first.nor, &self.at_nor))
            && self.fixed.as_ref() == Some(&Fixed::of(cpu, f))
            && self.world_ok(cpu, f)
    }
}

// the MCU translator's side (`crate::mcu_xlat`), built only with the translator (`build.rs`)
#[cfg(mcu_xlat)]
impl McuWait {
    /// Writes the known heads' keys ([`McuWait::know`]) into `out`: the MCU translator's stops.
    pub(crate) fn stops(&self, out: &mut Vec<u32>) {
        out.clear();
        if self.known_gen != 0 {
            out.extend(self.known.iter().copied().filter(|&k| k != u32::MAX));
        }
    }

    /// Moves whenever the stops do ([`McuWait::stops`]).
    #[inline(always)]
    pub(crate) const fn stops_gen(&self) -> u64 {
        self.known_gen
    }

    /// A translated run ended at a known head `pc`: makes it the candidate head, as [`McuWait::after`] does, unless a
    /// recording is under way.
    pub(crate) fn note_head(&mut self, pc: u32) {
        if self.phases.is_empty() {
            self.head = Some(pc);
        }
    }

    /// Blind during the MCU translator's lockstep through chains: no head is taken, so the check's interpreter runs
    /// every step as the chained run did. Run-time state, not the machine's. No recording is under way when it goes
    /// blind (no translated run starts during one).
    pub(crate) fn set_blind(&mut self, blind: bool) {
        self.blind = blind;
        if blind && self.phases.is_empty() {
            self.head = None;
        }
    }
}
