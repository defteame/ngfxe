// SPDX-License-Identifier: MPL-2.0

//! A second node ([`crate::ahead`]) on a thread the host lends, and the line between it and the machine's: a ring of
//! records one way, orders the other way. The ring holds what the second node has made; `front` says up to which step it
//! is whole. A set-back changes the epoch: what the ring holds of an older one is void. Which thread runs when moves only
//! the moment a record arrives; the machine's node waits for the one it needs.

// the times are for the report alone: how long each side works and waits
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

extern crate std;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use ngfxe_emu_core::build::Spawner;

use crate::ahead::{Place, Rec, Runner, STILL, Second, Work, bunch};
use crate::gain::{Gain, Meter};
use crate::wire::{pack, unpack};

/// Records the ring holds.
const CAP: u64 = 1 << 14;
/// `front`'s step, its halted bit, its epoch above them.
const STEP: u64 = (1 << 47) - 1;
const HALTED: u64 = 1 << 47;
/// Looks at the line before the second node's thread sleeps, and before the machine's does.
const LOOKS: u32 = 20_000;
const LOOKS_HERE: u32 = 4_000;

/// The host's time from where it is made.
pub struct Since(Instant);

impl Since {
    /// From now.
    #[must_use]
    pub fn now() -> Since {
        Since(Instant::now())
    }

    /// In nanoseconds.
    #[must_use]
    pub fn ns(&self) -> u64 {
        self.0.elapsed().as_nanos() as u64
    }
}

/// What the machine's node asks.
enum Order<N: Runner> {
    Start(Box<N::Start>),
    Back {
        at: u64,
        last: Option<Rec>,
        place: Place,
        step: u64,
        truth: Box<N::Truth>,
    },
    Home {
        at: u64,
        step: u64,
    },
    Hear(N::Ears),
    End,
}

struct Line<N: Runner> {
    ring: Box<[AtomicU64]>,
    tail: AtomicU64,
    front: AtomicU64,
    /// The records the machine's node has taken, and the step it has passed.
    taken: AtomicU64,
    passed: AtomicU64,
    /// The records it has off the ring, taken or not: their places are free.
    read: AtomicU64,
    lead: AtomicU64,
    orders: Mutex<VecDeque<Order<N>>>,
    asked: AtomicU64,
    body: Mutex<Option<Box<N::Body>>>,
    came: AtomicU64,
    asleep: AtomicBool,
    /// The second node is made.
    made: AtomicBool,
    /// The second node's thread, once it runs, and whether it is gone.
    there: Mutex<Option<Thread>>,
    gone: AtomicBool,
    /// The front the machine's thread sleeps for (`u64::MAX`: awake), and that thread.
    wanted: AtomicU64,
    here: Mutex<Option<Thread>>,
    /// The second node's time at its runs, its set-backs and its starts, in nanoseconds, and its kept points and steps
    /// run again: for the report.
    busy: [AtomicU64; 3],
    work: [AtomicU64; 2],
    /// The time the core's work is worth on the machine's thread ([`Meter`]).
    worth: AtomicU64,
}

impl<N: Runner> Line<N> {
    fn cell(&self, i: u64) -> &[AtomicU64] {
        let at = (i % CAP) as usize * 3;
        &self.ring[at..at + 3]
    }

    /// Record `i`, which is on the ring.
    fn record(&self, i: u64) -> Rec {
        let c = self.cell(i);
        unpack([0, 1, 2].map(|k: usize| c[k].load(Ordering::Relaxed)))
    }

    /// Puts what `s` has made on the ring from record `made`, then its front; false where the ring is full.
    fn publish(&self, s: &Second<N>, made: &mut u64, epoch: u64) -> bool {
        let read = self.read.load(Ordering::Acquire);
        while let Some(r) = s.get(*made) {
            if *made - read.min(*made) >= CAP {
                // the records there are whole; the front waits for the rest, and a machine that waits for it makes room
                self.tail.store(*made, Ordering::Release);
                self.rouse();
                return false;
            }
            for (c, w) in self.cell(*made).iter().zip(pack(&r)) {
                c.store(w, Ordering::Relaxed);
            }
            *made += 1;
        }
        self.tail.store(*made, Ordering::Release);
        let halted = if s.halted() { HALTED } else { 0 };
        self.front.store(epoch << 48 | halted | s.front(), Ordering::SeqCst);
        if s.front() >= self.wanted.load(Ordering::SeqCst) || s.halted() {
            self.rouse();
        }
        true
    }

    /// Wakes the second node's thread where it sleeps.
    fn rouse_there(&self) {
        if self.asleep.load(Ordering::SeqCst)
            && let Some(t) = &*self.there.lock().unwrap_or_else(PoisonError::into_inner)
        {
            t.unpark();
        }
    }

    /// Wakes the machine's thread where it sleeps.
    fn rouse(&self) {
        if self.wanted.swap(u64::MAX, Ordering::SeqCst) != u64::MAX
            && let Some(t) = &*self.here.lock().unwrap_or_else(PoisonError::into_inner)
        {
            t.unpark();
        }
    }
}

/// Sleeps of a millisecond at least in which the machine's node waits and nothing moves on either side, before the
/// second node gives the DSP home. Sleeps are counted, not time: a phone that is paused waits for nothing.
const RESTS: u32 = 300;

/// The second node's thread.
fn serve<N: Runner>(mut s: Second<N>, l: &Line<N>) {
    let spent = |k: usize, from: Instant, s: &Second<N>| {
        l.busy[k].fetch_add(from.elapsed().as_nanos() as u64, Ordering::Relaxed);
        l.work[0].store(s.work.kept, Ordering::Relaxed);
        l.work[1].store(s.work.rerun_steps, Ordering::Relaxed);
    };
    let (mut seen, mut epoch, mut made, mut out) = (0u64, 0u64, 0u64, false);
    let mut looks = 0u32;
    // the step passed at the last sleep, and the sleeps since in which the machine's node waited for more than there is
    let (mut at, mut still) = (u64::MAX, 0u32);
    // the ring had no room for all it made: the front is not told yet, and the machine's node may wait for it
    let mut full = false;
    loop {
        if l.asked.load(Ordering::Acquire) != seen {
            (looks, still) = (0, 0);
            seen += 1;
            let from = Instant::now();
            let order = l.orders.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
            match order {
                Some(Order::Start(b)) => {
                    s.start(b);
                    (epoch, made, out) = ((epoch + 1) & 0xFFFF, 0, true);
                    full = !l.publish(&s, &mut made, epoch);
                    spent(2, from, &s);
                }
                Some(Order::Back {
                    at,
                    last,
                    place,
                    step,
                    truth,
                }) => {
                    s.back(at, last, place, step, truth);
                    (epoch, made) = ((epoch + 1) & 0xFFFF, at);
                    full = !l.publish(&s, &mut made, epoch);
                    spent(1, from, &s);
                }
                Some(Order::Home { at, step }) => {
                    let b = s.home(at, step);
                    (out, full) = (false, false);
                    *l.body.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(b));
                    l.came.fetch_add(1, Ordering::SeqCst);
                    l.rouse();
                }
                // no other epoch: what it made ahead stands until it is set back
                Some(Order::Hear(e)) => s.node.hear(e),
                Some(Order::End) | None => return,
            }
            continue;
        }
        // also with nothing more to run
        full = full && !l.publish(&s, &mut made, epoch);
        if out && !full && !s.halted() {
            // a quarter of the lead at a time: a run cut short at every step the machine passes is a slow one
            let lead = l.lead.load(Ordering::Relaxed);
            let limit = l.passed.load(Ordering::Acquire) + lead;
            if s.front() + lead / 4 < limit {
                (looks, still) = (0, 0);
                let from = Instant::now();
                let ns = || from.elapsed().as_nanos() as u64;
                let mut meter = Meter::new(s.front(), 0);
                s.run(limit, |s| {
                    if meter.due(s.front()) {
                        meter.look(s.front(), ns());
                    }
                    let (taken, passed) = (l.taken.load(Ordering::Acquire), l.passed.load(Ordering::Acquire));
                    // looked at after them: a set-back asked for goes below what was passed since
                    if l.asked.load(Ordering::Acquire) != seen {
                        return true;
                    }
                    s.passed(taken, passed);
                    !l.publish(s, &mut made, epoch)
                });
                full = !l.publish(&s, &mut made, epoch);
                spent(0, from, &s);
                l.worth.fetch_add(meter.look(s.front(), ns()), Ordering::Relaxed);
                continue;
            }
        }
        looks += 1;
        if looks < LOOKS {
            core::hint::spin_loop();
            continue;
        }
        l.asleep.store(true, Ordering::SeqCst);
        if l.asked.load(Ordering::SeqCst) == seen {
            // an order wakes it, and only while it is out does it wait for anything else
            thread::park_timeout(Duration::from_millis(if out { 1 } else { 1_000 }));
        }
        l.asleep.store(false, Ordering::SeqCst);
        looks = LOOKS / 2;
        let (passed, wanted) = (l.passed.load(Ordering::Acquire), l.wanted.load(Ordering::SeqCst));
        if at != passed {
            (at, still) = (passed, 0);
        } else if out && !s.halted() && wanted != u64::MAX && wanted > s.front() {
            still += 1;
            if still == RESTS {
                s.give_up(STILL);
                full = !l.publish(&s, &mut made, epoch);
            }
        }
    }
}

/// Says the thread is gone, however it ends.
struct Gone<N: Runner>(Arc<Line<N>>);

impl<N: Runner> Drop for Gone<N> {
    fn drop(&mut self) {
        self.0.gone.store(true, Ordering::SeqCst);
        self.0.rouse();
    }
}

/// The machine's node's end of the line.
pub struct Threaded<N: Runner> {
    line: Arc<Line<N>>,
    epoch: u64,
    asked: u64,
    came: u64,
    lead: u64,
    /// The records off the ring that are not taken yet, and the number of the one after them.
    kept: VecDeque<Rec>,
    read: u64,
    /// Times the machine's thread slept for it.
    pub sleeps: u64,
    /// Waits for the second node.
    pub waits: u64,
    /// ... and the time in them.
    pub waited: Duration,
    /// ... of it with no front in this epoch yet.
    pub waited_back: Duration,
    gain: Gain,
    began: Instant,
}

impl<N> Threaded<N>
where
    N: Runner + 'static,
    N::Start: Send,
    N::Truth: Send,
    N::Body: Send,
    N::Ears: Send,
{
    /// A thread of `core`'s, which first has `make` make the second node. The machine makes `mhz` steps a microsecond.
    pub fn new(make: impl FnOnce() -> Option<Second<N>> + Send + 'static, core: &Spawner, mhz: u64) -> Threaded<N> {
        let line = Arc::new(Line {
            ring: (0..CAP * 3)
                .map(|_| AtomicU64::new(0))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            tail: AtomicU64::new(0),
            front: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            passed: AtomicU64::new(0),
            read: AtomicU64::new(0),
            lead: AtomicU64::new(0),
            orders: Mutex::new(VecDeque::new()),
            asked: AtomicU64::new(0),
            body: Mutex::new(None),
            came: AtomicU64::new(0),
            asleep: AtomicBool::new(false),
            made: AtomicBool::new(false),
            there: Mutex::new(None),
            gone: AtomicBool::new(false),
            wanted: AtomicU64::new(u64::MAX),
            here: Mutex::new(None),
            busy: Default::default(),
            work: Default::default(),
            worth: AtomicU64::new(0),
        });
        let theirs = Gone(Arc::clone(&line));
        core.spawn(Box::new(move || {
            *theirs.0.there.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread::current());
            let Some(s) = make() else { return };
            theirs.0.made.store(true, Ordering::Release);
            serve(s, &theirs.0);
        }));
        Threaded {
            line,
            epoch: 0,
            asked: 0,
            came: 0,
            lead: 0,
            kept: VecDeque::new(),
            read: 0,
            sleeps: 0,
            waits: 0,
            waited: Duration::ZERO,
            waited_back: Duration::ZERO,
            gain: Gain::new(mhz),
            began: Instant::now(),
        }
    }

    /// Whether the second node is made; `None` where its thread is gone.
    pub fn made(&self) -> Option<bool> {
        (!self.line.gone.load(Ordering::Acquire)).then(|| self.line.made.load(Ordering::Acquire))
    }

    fn wake(&self) {
        self.line.rouse_there();
    }

    fn ask(&mut self, o: Order<N>) {
        self.line
            .orders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(o);
        self.asked += 1;
        self.line.asked.store(self.asked, Ordering::SeqCst);
        self.wake();
    }

    /// A start is being made from now on ([`Threaded::start`]).
    pub fn begin(&mut self) {
        self.began = Instant::now();
    }

    /// The DSP goes out as `s` has it, at the top of step `step`, `lead` steps ahead at most.
    pub fn start(&mut self, s: Box<N::Start>, step: u64, lead: u64) {
        self.gain.waited(self.began.elapsed().as_nanos() as u64);
        self.line.taken.store(0, Ordering::Release);
        self.kept.clear();
        self.reads(0);
        self.line.passed.store(step, Ordering::Release);
        self.line.lead.store(lead, Ordering::Relaxed);
        self.lead = lead;
        self.epoch = (self.epoch + 1) & 0xFFFF;
        self.ask(Order::Start(s));
    }

    /// The second node set back ([`Second::back`]).
    pub fn back(&mut self, at: u64, last: Option<Rec>, place: Place, step: u64, truth: Box<N::Truth>) {
        // the ring is empty for what comes, but for records from `at` on, which come again
        self.empty();
        let first = self.read - self.kept.len() as u64;
        self.kept.truncate(at.saturating_sub(first) as usize);
        self.reads(at.min(self.read));
        self.epoch = (self.epoch + 1) & 0xFFFF;
        self.ask(Order::Back {
            at,
            last,
            place,
            step,
            truth,
        });
    }

    /// The phone hears `ears` from now on ([`Runner::hear`]).
    pub fn hear(&mut self, ears: N::Ears) {
        self.ask(Order::Hear(ears));
    }

    /// The steps the DSP stays home where the split does not pay ([`Gain::lost`]).
    pub fn lost(&mut self, step: u64) -> Option<u64> {
        self.gain.worth(self.line.worth.swap(0, Ordering::Relaxed));
        self.gain.lost(step)
    }

    /// What it saved and lost by its own count, in seconds.
    pub fn sums(&self) -> (f64, f64) {
        self.gain.sums()
    }

    fn waited(&mut self, from: Instant) {
        self.waited += from.elapsed();
        self.gain.waited(from.elapsed().as_nanos() as u64);
    }

    /// The DSP taken home ([`Second::home`]).
    pub fn home(&mut self, at: u64, step: u64) -> N::Body {
        let from = Instant::now();
        self.ask(Order::Home { at, step });
        self.came += 1;
        let came = self.came;
        self.until(0, |t| t.line.came.load(Ordering::SeqCst) == came);
        self.waited(from);
        let b = self.line.body.lock().unwrap_or_else(PoisonError::into_inner).take();
        *b.expect("the DSP came home")
    }

    /// The second node's time in seconds at its runs (0), its set-backs (1), its starts (2).
    pub fn busy(&self, k: usize) -> f64 {
        self.line.busy[k].load(Ordering::Relaxed) as f64 / 1e9
    }

    /// What the second node did.
    pub fn work(&self) -> Work {
        Work {
            kept: self.line.work[0].load(Ordering::Relaxed),
            rerun_steps: self.line.work[1].load(Ordering::Relaxed),
            ..Work::default()
        }
    }

    /// Waits until `done`: a while awake, then asleep until the second node's front comes to `step`. A second node
    /// that is gone stops the run.
    fn until(&mut self, step: u64, done: impl Fn(&Threaded<N>) -> bool) {
        let mut looks = 0;
        while !done(self) {
            // a second node that finds the ring full tells no front, and what is on it may wait for a step not made yet
            if self.line.tail.load(Ordering::Acquire).saturating_sub(self.read) >= CAP / 2 {
                self.empty();
            }
            looks += 1;
            if looks < LOOKS_HERE {
                core::hint::spin_loop();
                continue;
            }
            looks = 0;
            self.sleeps += 1;
            *self.line.here.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread::current());
            self.line.wanted.store(step, Ordering::SeqCst);
            if !done(self) {
                thread::park_timeout(Duration::from_millis(5));
            }
            self.line.wanted.store(u64::MAX, Ordering::SeqCst);
            assert!(!self.line.gone.load(Ordering::SeqCst), "the DSP's thread is gone");
        }
    }

    /// The front it has reached in this epoch, and whether it halted there.
    pub fn front(&self) -> Option<(u64, bool)> {
        let w = self.line.front.load(Ordering::SeqCst);
        (w >> 48 == self.epoch).then_some((w & STEP, w & HALTED != 0))
    }

    /// Its records up to `read` are off the ring.
    fn reads(&mut self, read: u64) {
        self.read = read;
        self.line.read.store(read, Ordering::Release);
    }

    /// Takes what is on the ring off it.
    fn empty(&mut self) {
        if self.front().is_none() {
            return;
        }
        let tail = self.line.tail.load(Ordering::Acquire);
        for i in self.read..tail {
            self.kept.push_back(self.line.record(i));
        }
        self.reads(tail.max(self.read));
        // it may sleep for room
        self.line.rouse_there();
    }

    /// Says which records are taken and which step is passed.
    pub fn passed(&mut self, taken: u64, step: u64) {
        self.line.taken.store(taken, Ordering::Release);
        if taken > self.read {
            self.kept.clear();
            self.reads(taken);
        }
        while self.read - (self.kept.len() as u64) < taken {
            self.kept.pop_front();
        }
        self.line.passed.store(step, Ordering::Release);
        // it sleeps until a quarter of the lead is to do (`serve`)
        let owed = |(f, halted): (u64, bool)| !halted && f + self.lead / 4 < step + self.lead;
        if self.line.asleep.load(Ordering::Relaxed) && self.front().is_some_and(owed) {
            self.wake();
        }
    }

    /// Waits until every step below `step` is done there, and where they are not, some more (`bunch`).
    pub fn wait(&mut self, step: u64) {
        let there = |t: &Threaded<N>, step: u64| t.front().is_some_and(|(f, halted)| f >= step || halted);
        if there(self, step) {
            return;
        }
        let step = step + bunch(self.lead);
        let from = Instant::now();
        let back = self.front().is_none();
        self.waits += 1;
        self.until(step, |t| there(t, step));
        self.waited(from);
        if back {
            self.waited_back += from.elapsed();
        }
    }

    /// Record `i`, where it is made: after [`Threaded::front`] in this epoch.
    pub fn get(&self, i: u64) -> Option<Rec> {
        self.front()?;
        if i < self.read {
            let first = self.read - self.kept.len() as u64;
            return self.kept.get(i.checked_sub(first)? as usize).copied();
        }
        (i < self.line.tail.load(Ordering::Acquire)).then(|| self.line.record(i))
    }
}

impl<N: Runner> Drop for Threaded<N> {
    fn drop(&mut self) {
        // the host's thread ends by itself
        self.line
            .orders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(Order::End);
        self.line.asked.store(self.asked + 1, Ordering::SeqCst);
        self.line.rouse_there();
    }
}
