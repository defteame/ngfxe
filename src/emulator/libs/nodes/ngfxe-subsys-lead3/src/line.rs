// SPDX-License-Identifier: MPL-2.0

//! The line between the machine's node and a second one ([`crate::ahead`]) that the host runs on a processor core of its
//! own, in memory of its own: a browser's second worker. The host lends both ends ([`NearLine`], [`FarLine`]); bytes and
//! words cross, nothing else: a [`Wired`] node says how its parts go as bytes, each block by its own visit, as a save has
//! it. Records, fronts and epochs come down one ring in the order they are made ([`crate::wire`]); orders go up one at a
//! time. Which side runs when moves only the moment an item arrives; the machine's node waits for the one it needs.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::line::{FarLine, NearLine, Until};
use ngfxe_emu_state::{Loader, Saver, Visitor};

use crate::ahead::{Place, Rec, Runner, STILL, Second, bunch};
use crate::gain::{Gain, Meter};
use crate::wire::{Item, WORDS, pack, unpack};

/// A node whose DSP may go out over a line.
pub trait Wired: Runner<Ears: Default> {
    /// The node's blocks: what comes is loaded over copies of its own.
    type Side;
    /// What one end needs for it.
    type Wire;

    /// The node's blocks.
    fn side(&self) -> &Self::Side;
    /// What the DSP goes out with, as bytes or from them.
    fn start_bytes(w: &mut Self::Wire, v: &mut dyn Visitor, s: &mut Self::Start);
    /// One to load into.
    fn blank_start(w: &Self::Wire, side: &Self::Side) -> Box<Self::Start>;
    /// The machine's blocks, as bytes or from them.
    fn truth_bytes(w: &mut Self::Wire, v: &mut dyn Visitor, t: &mut Self::Truth);
    /// Some to load into.
    fn blank_truth(w: &Self::Wire, side: &Self::Side) -> Box<Self::Truth>;
    /// The DSP as it comes home, as bytes or from them.
    fn body_bytes(w: &mut Self::Wire, v: &mut dyn Visitor, b: &mut Self::Body);
    /// One to load into.
    fn blank_body(w: &Self::Wire, side: &Self::Side) -> Self::Body;
    /// What the phone hears from now on, as bytes or from them.
    fn ears_bytes(v: &mut dyn Visitor, e: &mut Self::Ears);
}

/// A vector's length and its bytes.
pub fn vec_bytes(v: &mut dyn Visitor, b: &mut Vec<u8>) {
    let mut n = b.len() as u32;
    v.u32(&mut n);
    if v.loading() {
        b.clear();
        b.resize(if v.ok() { n as usize } else { 0 }, 0);
    }
    v.raw(b);
}

const START: u8 = 1;
const BACK: u8 = 2;
const HOME: u8 = 3;
const END: u8 = 5;
const HEAR: u8 = 6;
/// The first byte of the order that has a second node made, for a WD2 node; what follows is the node's own.
pub const MAKE: u8 = 7;
/// ... for a UPP node.
pub const MAKE_UPP: u8 = 8;
/// The section's name in a refusal.
const NAME: &str = "two-cores";

/// What the machine's node asks, but for the node to be made.
enum Order<N: Runner> {
    /// The DSP goes out, with how far ahead it may run.
    Start(Box<N::Start>, u64),
    /// Back to record `at` in the given step, `last` after it, on from `place` with the machine's blocks.
    Back(u64, Option<Rec>, Place, u64, Box<N::Truth>),
    /// Home at record `at` and step `step`.
    Home(u64, u64),
    /// What the phone hears from now on.
    Hear(N::Ears),
    /// The service ends.
    End,
}

impl<N: Wired> Order<N> {
    /// It as bytes in `out`.
    fn put(&mut self, w: &mut N::Wire, out: &mut Vec<u8>) {
        out.clear();
        let mut v = Saver::appending(NAME, core::mem::take(out));
        match self {
            Order::Start(s, lead) => {
                v.u8(&mut { START });
                v.u64(lead);
                N::start_bytes(w, &mut v, s);
            }
            Order::Back(at, last, place, step, t) => {
                v.u8(&mut { BACK });
                v.u64(at);
                v.u64(step);
                let mut some = last.is_some();
                v.bool(&mut some);
                if let Some(r) = last {
                    for mut w in pack(r) {
                        v.u64(&mut w);
                    }
                }
                let (mut k, mut s) = match place {
                    Place::Access => (0, 0),
                    Place::Top(s) => (1, *s),
                    Place::Tail(s) => (2, *s),
                };
                v.u8(&mut k);
                v.u64(&mut s);
                N::truth_bytes(w, &mut v, t);
            }
            Order::Home(at, step) => {
                v.u8(&mut { HOME });
                v.u64(at);
                v.u64(step);
            }
            Order::Hear(e) => {
                v.u8(&mut { HEAR });
                N::ears_bytes(&mut v, e);
            }
            Order::End => v.u8(&mut { END }),
        }
        *out = v.finish().expect("an order as bytes");
    }

    /// The order of `b`, its blocks made over `side`'s own.
    fn of(w: &mut N::Wire, side: &N::Side, b: &[u8]) -> Order<N> {
        let mut v = Loader::new(NAME, b);
        let mut kind = 0u8;
        v.u8(&mut kind);
        let o = match kind {
            START => {
                let mut lead = 0;
                v.u64(&mut lead);
                let mut s = N::blank_start(w, side);
                N::start_bytes(w, &mut v, &mut s);
                Order::Start(s, lead)
            }
            BACK => {
                let (mut at, mut step) = (0, 0);
                v.u64(&mut at);
                v.u64(&mut step);
                let mut some = false;
                v.bool(&mut some);
                let last = some.then(|| {
                    let mut w = [0; 3];
                    for w in &mut w {
                        v.u64(w);
                    }
                    unpack(w)
                });
                let (mut k, mut s) = (0u8, 0u64);
                v.u8(&mut k);
                v.u64(&mut s);
                let place = match k {
                    0 => Place::Access,
                    1 => Place::Top(s),
                    _ => Place::Tail(s),
                };
                let mut t = N::blank_truth(w, side);
                N::truth_bytes(w, &mut v, &mut t);
                Order::Back(at, last, place, step, t)
            }
            HOME => {
                let (mut at, mut step) = (0, 0);
                v.u64(&mut at);
                v.u64(&mut step);
                Order::Home(at, step)
            }
            HEAR => {
                let mut e = N::Ears::default();
                N::ears_bytes(&mut v, &mut e);
                Order::Hear(e)
            }
            // no other is asked for in a service
            _ => return Order::End,
        };
        assert_eq!(v.remaining(), 0, "an order's bytes");
        assert!(v.into_error().is_none(), "an order's bytes");
        o
    }
}

/// Words the ring holds, at least: whole items.
pub const RING_WORDS: usize = WORDS << 14;
/// Words taken from it at a time.
const TAKE: usize = WORDS << 10;
/// Steps the second node runs between two looks at the line, while nobody waits for it.
const LOOK: u64 = 256;
/// Rests one after another in which the machine's node waits and nothing moves, before the second node gives the DSP
/// home; at each it says again how far it is. Rests are counted, not time: a phone that is paused waits for nothing,
/// and a page that is held stops both.
const RESTS: u32 = 3;

/// Words an item takes on the ring.
pub const ITEM_WORDS: usize = WORDS;

/// The number nearest to `near` whose low word is `low`.
fn whole(near: u64, low: u32) -> u64 {
    near.wrapping_add_signed(i64::from(low.wrapping_sub(near as u32) as i32))
}

/// No epoch: the second node is not made yet.
const MAKING: u64 = u64::MAX;

/// The machine's node's side.
pub struct Lined<N: Wired> {
    /// The line, until it is given back.
    line: Option<Box<dyn NearLine>>,
    wire: N::Wire,
    /// Starts and set-backs asked for, and those the items that come now are after: [`MAKING`] until the second node is
    /// made, then none.
    epoch: u64,
    came: u64,
    /// The records come and not yet let go, from number `base`.
    recs: VecDeque<Rec>,
    base: u64,
    /// The front that has come since the last start or set-back: on a full line it comes after the epoch's word.
    front: Option<u64>,
    halted: bool,
    lead: u64,
    told: u64,
    words: Vec<u32>,
    bytes: Vec<u8>,
    /// Times it waited.
    pub waits: u64,
    /// ... and how long in all, in nanoseconds.
    pub waited: u64,
    /// ... of it making starts.
    pub starting: u64,
    /// ... of it for the first word after a start or a set-back.
    pub after_back: u64,
    /// The time the second node ran, in nanoseconds.
    pub ran: u64,
    /// Orders handed over, their bytes, and the largest's.
    pub sent: (u64, u64, u64),
    gain: Gain,
    began: u64,
}

impl<N: Wired> Lined<N> {
    /// The line to a second node made of `make`, the bytes the node's own service reads ([`MAKE`] first); `wire` is this
    /// end's means. The machine makes `mhz` steps a microsecond.
    #[must_use]
    pub fn new(mut line: Box<dyn NearLine>, wire: N::Wire, make: &[u8], mhz: u64) -> Lined<N> {
        // handed over once the order before it is taken, the last of a service ended: nothing of that one's comes after,
        // and what is on the ring yet is its, but for the word that this one's node is made
        line.order(make);
        let mut words = vec![0; TAKE];
        let mut came = MAKING;
        loop {
            let n = line.take(&mut words, false);
            if n == 0 {
                break;
            }
            for w in words[..n].chunks_exact(WORDS) {
                if let Item::Epoch(e) = Item::of(w) {
                    came = if e == 0 { 0 } else { MAKING };
                }
            }
        }
        Lined {
            line: Some(line),
            wire,
            epoch: 0,
            came,
            recs: VecDeque::new(),
            base: 0,
            front: None,
            halted: false,
            lead: 0,
            told: 0,
            words,
            bytes: Vec::new(),
            waits: 0,
            waited: 0,
            starting: 0,
            after_back: 0,
            ran: 0,
            sent: (0, 0, 0),
            gain: Gain::new(mhz),
            began: 0,
        }
    }

    /// Whether the second node is made. One that is gone never is.
    pub fn made(&mut self) -> bool {
        if self.came == MAKING {
            self.pull(false);
        }
        self.came != MAKING
    }

    /// The service ended: the line back.
    pub fn end(&mut self) -> Option<Box<dyn NearLine>> {
        self.ask(Order::End);
        self.line.take()
    }

    fn ask(&mut self, mut o: Order<N>) {
        if let Some(l) = self.line.as_deref_mut() {
            o.put(&mut self.wire, &mut self.bytes);
            let n = self.bytes.len() as u64;
            self.sent = (self.sent.0 + 1, self.sent.1 + n, self.sent.2.max(n));
            l.order(&self.bytes);
        }
    }

    fn anew(&mut self, at: u64) {
        self.epoch += 1;
        self.recs.clear();
        self.base = at;
        self.front = None;
        self.halted = false;
    }

    /// A start is being made from now on ([`Lined::start`]).
    pub fn begin(&mut self) {
        self.began = self.clock();
    }

    /// The DSP goes out as `s` has it, at the top of step `step`, `lead` steps ahead at most.
    pub fn start(&mut self, s: Box<N::Start>, step: u64, lead: u64) {
        self.anew(0);
        self.lead = lead;
        self.passed(0, step);
        self.ask(Order::Start(s, lead));
        self.starting += self.waited_from(self.began);
    }

    /// The second node set back ([`Second::back`]).
    pub fn back(&mut self, at: u64, last: Option<Rec>, place: Place, step: u64, truth: Box<N::Truth>) {
        self.anew(at);
        self.ask(Order::Back(at, last, place, step, truth));
    }

    /// The DSP taken home ([`Second::home`]); `side`, the machine's node's blocks.
    ///
    /// # Panics
    ///
    /// Where the far end is gone: the DSP is lost with it.
    pub fn home(&mut self, side: &N::Side, at: u64, step: u64) -> N::Body {
        // what is on the ring has no taker any more, and a full one would hold the second node up
        self.anew(at);
        let from = self.clock();
        self.ask(Order::Home(at, step));
        if let Some(l) = self.line.as_deref_mut() {
            l.body(&mut self.bytes);
        }
        assert!(!self.bytes.is_empty(), "the DSP's processor core is gone");
        self.waited_from(from);
        let mut b = N::blank_body(&self.wire, side);
        let mut v = Loader::new(NAME, &self.bytes);
        N::body_bytes(&mut self.wire, &mut v, &mut b);
        assert_eq!(v.remaining(), 0, "the DSP's bytes");
        assert!(v.into_error().is_none(), "the DSP's bytes");
        b
    }

    /// The phone hears `ears` from now on ([`Runner::hear`]).
    pub fn hear(&mut self, ears: N::Ears) {
        self.ask(Order::Hear(ears));
    }

    fn clock(&mut self) -> u64 {
        self.line.as_deref_mut().map_or(0, NearLine::clock)
    }

    fn waited_from(&mut self, from: u64) -> u64 {
        let ns = self.clock().saturating_sub(from);
        self.waited += ns;
        self.gain.waited(ns);
        ns
    }

    /// What it saved and lost by its own count, in seconds.
    pub fn sums(&self) -> (f64, f64) {
        self.gain.sums()
    }

    /// The steps the DSP stays home where the split does not pay ([`Gain::lost`]).
    pub fn lost(&mut self, step: u64) -> Option<u64> {
        self.gain.lost(step)
    }

    /// Takes what has come; with `wait`, something.
    fn pull(&mut self, mut wait: bool) {
        while let Some(l) = self.line.as_deref_mut() {
            let n = l.take(&mut self.words, wait);
            assert!(n != 0 || !wait, "the DSP's processor core is gone");
            // what came may be all there is until this node goes on, also where it filled `words`
            wait = false;
            for w in self.words[..n].chunks_exact(WORDS) {
                let item = Item::of(w);
                if let Item::Front(_, _, worth, took) = item {
                    self.gain.worth(worth);
                    self.ran += took;
                }
                match item {
                    Item::Epoch(e) => self.came = e,
                    _ if self.came != self.epoch => {}
                    Item::Rec(r) => self.recs.push_back(r),
                    Item::Front(step, halted, ..) => (self.front, self.halted) = (Some(step), halted),
                }
            }
            if n < self.words.len() {
                return;
            }
        }
    }

    /// The front that has come in this epoch.
    pub fn front(&self) -> Option<u64> {
        self.front
    }

    /// Waits until every step below `step` is done there, and where they are not, some more (`bunch`); the records below
    /// `taken` are taken and step `passed` is passed here.
    pub fn wait(&mut self, taken: u64, passed: u64, step: u64) {
        let there = |t: &Lined<N>, step: u64| t.front().is_some_and(|f| f >= step || t.halted);
        if passed >= self.told + self.lead / 8 {
            self.tell(taken, passed);
        }
        if there(self, step) {
            return;
        }
        self.pull(false);
        if there(self, step) {
            return;
        }
        self.tell(taken, passed);
        self.waits += 1;
        let (from, back) = (self.clock(), self.front().is_none());
        let step = step + bunch(self.lead);
        while !there(self, step) {
            self.pull(true);
        }
        let ns = self.waited_from(from);
        self.after_back += if back { ns } else { 0 };
    }

    fn tell(&mut self, taken: u64, passed: u64) {
        let gone = taken.saturating_sub(self.base).min(self.recs.len() as u64);
        self.recs.drain(..gone as usize);
        self.base += gone;
        self.passed(taken, passed);
    }

    fn passed(&mut self, taken: u64, step: u64) {
        self.told = step;
        if let Some(l) = self.line.as_deref_mut() {
            l.passed(taken as u32, step as u32);
        }
    }

    /// Record `i`, where it has come and its step is done.
    pub fn get(&self, i: u64) -> Option<Rec> {
        self.front()?;
        self.recs.get(usize::try_from(i.checked_sub(self.base)?).ok()?).copied()
    }
}

impl<N: Wired> Drop for Lined<N> {
    fn drop(&mut self) {
        let _ = self.end();
    }
}

/// The service at the far end of `l`: `s`, the second node made as asked, run until the machine's node ends it; `wire` is
/// this end's means.
pub fn serve<N: Wired>(mut s: Second<N>, mut wire: N::Wire, l: &mut dyn FarLine) {
    let (mut epoch, mut made, mut lead, mut out) = (0u64, 0u64, 0u64, false);
    let (mut words, mut bytes) = (Vec::new(), Vec::new());
    // what the runs since the last front were worth and took
    let mut spent = (0u64, 0u64);
    // the last rest's look, and the rests since anything moved
    let (mut last, mut still) = (None, 0u32);
    // it is made
    Item::Epoch(epoch).put(&mut words);
    loop {
        let k = l.look();
        if k.order {
            l.order(&mut bytes);
            match Order::<N>::of(&mut wire, s.node.side(), &bytes) {
                Order::Start(b, n) => {
                    s.start(b);
                    (made, lead, out) = (0, n, true);
                }
                Order::Back(at, last, place, step, truth) => {
                    s.back(at, last, place, step, truth);
                    made = at;
                }
                Order::Home(at, step) => {
                    let mut b = s.home(at, step);
                    bytes.clear();
                    let mut v = Saver::appending(NAME, core::mem::take(&mut bytes));
                    N::body_bytes(&mut wire, &mut v, &mut b);
                    bytes = v.finish().expect("the DSP as bytes");
                    l.body(&bytes);
                    out = false;
                }
                Order::Hear(e) => {
                    s.node.hear(e);
                    // no other epoch: what it made ahead stands. The run it cut short is told, for the machine's node may
                    // wait for a step of it
                    if out {
                        gather(&s, &mut made, &mut words, core::mem::take(&mut spent));
                        put(&mut words, l);
                    }
                    continue;
                }
                Order::End => return,
            }
            spent = (0, 0);
            // an epoch at home too, as the machine's node counts them; what was left to put is of an older one
            epoch += 1;
            words.clear();
            Item::Epoch(epoch).put(&mut words);
            if out {
                gather(&s, &mut made, &mut words, (0, 0));
            }
            put(&mut words, l);
            continue;
        }
        put(&mut words, l);
        if out && !s.halted() && words.is_empty() {
            let limit = whole(s.front(), k.step) + lead;
            // a quarter of the lead at a time: a run cut short at every step the machine passes is a slow one
            if s.front() + lead / 4 < limit {
                let (mut next, mut order) = (0, false);
                let from = l.clock();
                let mut meter = Meter::new(s.front(), from);
                s.run(limit, |s| {
                    if meter.due(s.front()) {
                        meter.look(s.front(), l.clock());
                    }
                    if s.front() < next {
                        return false;
                    }
                    let k = l.look();
                    if k.order {
                        order = true;
                        return true;
                    }
                    let passed = whole(s.front(), k.step);
                    s.passed(whole(made, k.taken), passed);
                    // it waits for the step after the one it passed last and those with it (`Lined::wait`)
                    let enough = passed + 1 + bunch(lead);
                    next = s.front() + LOOK;
                    if k.waits && s.front() < enough {
                        next = next.min(enough);
                        return false;
                    }
                    gather(s, &mut made, &mut words, (0, 0));
                    put(&mut words, l);
                    !words.is_empty()
                });
                let now = l.clock();
                spent = (spent.0 + meter.look(s.front(), now), spent.1 + now.saturating_sub(from));
                if !order {
                    gather(&s, &mut made, &mut words, core::mem::take(&mut spent));
                }
                continue;
            }
        }
        still = if k.waits && out && words.is_empty() && last == Some(k) {
            still + 1
        } else {
            0
        };
        last = Some(k);
        if still != 0 {
            if still == RESTS && !s.halted() {
                s.give_up(STILL);
            }
            gather(&s, &mut made, &mut words, (0, 0));
            put(&mut words, l);
        }
        l.rest(if !words.is_empty() {
            Until::Room
        } else if out && !s.halted() {
            // the first step passed that leaves it a quarter of the lead to run
            Until::Step((s.front() + lead / 4 + 1).wrapping_sub(lead) as u32)
        } else {
            Until::Order
        });
    }
}

/// The records made since `made` and the front, with what the work before it was worth and took, as words.
fn gather<N: Runner>(s: &Second<N>, made: &mut u64, words: &mut Vec<u32>, (worth, took): (u64, u64)) {
    while let Some(r) = s.get(*made) {
        Item::Rec(r).put(words);
        *made += 1;
    }
    Item::Front(s.front(), s.halted(), worth, took).put(words);
}

fn put(words: &mut Vec<u32>, l: &mut dyn FarLine) {
    if !words.is_empty() {
        let n = l.put(words);
        words.drain(..n);
    }
}
