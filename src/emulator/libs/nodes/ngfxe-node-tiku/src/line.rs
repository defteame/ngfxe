// SPDX-License-Identifier: MPL-2.0

//! The line between the machine's node (`crate::beside`) and a second one (`crate::second`) that the host runs on a
//! processor core of its own, in memory of its own: a browser's second worker. The host lends both ends
//! ([`NearLine`], [`FarLine`]); bytes and words cross, nothing else (`crate::wire`). Records, fronts and epochs come
//! down one ring in the order they are made; orders go up one at a time. Which side runs when moves only the moment an
//! item arrives; the machine's node waits for the one it needs.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::Config;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::NodeBuildOptions;
use ngfxe_emu_core::line::{FarLine, NearLine, Until};

use crate::beside::XlatAsk;
use crate::config::TikuOptions;
use crate::ears::Ears;
use crate::gain::{Gain, Meter};
use crate::node::TikuNode;
use crate::second::{Body, How, Place, Rec, Second, Start, Truth, Why};
use crate::wire::{Item, Make, Order, WORDS, Wire};

/// Words the ring holds, at least: whole items.
pub const RING_WORDS: usize = WORDS << 14;
/// Words taken from it at a time.
const TAKE: usize = WORDS << 10;
/// Steps the second node runs between two looks at the line, while nobody waits for it.
const LOOK: u64 = 256;
/// Rests one after another in which the machine's node waits and nothing moves, before the second node gives the A-DSP
/// home; at each it says again how far it is. Rests are counted, not time: a phone that is paused waits for nothing,
/// and a page that is held stops both.
const STILL: u32 = 3;

/// Words an item takes on the ring.
pub const ITEM_WORDS: usize = WORDS;

/// The number nearest to `near` whose low word is `low`.
fn whole(near: u64, low: u32) -> u64 {
    near.wrapping_add_signed(i64::from(low.wrapping_sub(near as u32) as i32))
}

/// The time the second node's work takes on the machine's own thread, for the report: by the clock of a line the host
/// lends, and of the host itself where threads are.
pub(crate) struct Watch {
    pub(crate) line: Option<Box<dyn NearLine>>,
    /// The host's own clock, where no line has one.
    #[cfg(not(target_arch = "wasm32"))]
    from: crate::link::Since,
    /// In nanoseconds.
    pub(crate) ran: u64,
}

impl Watch {
    pub(crate) fn new(line: Option<Box<dyn NearLine>>) -> Watch {
        Watch {
            line,
            #[cfg(not(target_arch = "wasm32"))]
            from: crate::link::Since::now(),
            ran: 0,
        }
    }

    pub(crate) fn clock(&mut self) -> u64 {
        match self.line.as_deref_mut() {
            Some(l) => l.clock(),
            #[cfg(not(target_arch = "wasm32"))]
            None => self.from.ns(),
            #[cfg(target_arch = "wasm32")]
            None => 0,
        }
    }
}

/// No epoch: the second node is not made yet.
const MAKING: u64 = u64::MAX;

/// The machine's node's side.
pub(crate) struct Lined {
    /// The line, until it is given back.
    line: Option<Box<dyn NearLine>>,
    wire: Wire,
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
    /// Times it waited, and how long, in nanoseconds: in all, making starts, and for the first word after a start or a
    /// set-back.
    pub(crate) waits: u64,
    pub(crate) waited: u64,
    pub(crate) starting: u64,
    pub(crate) after_back: u64,
    /// The time the second node ran, in nanoseconds.
    pub(crate) ran: u64,
    gain: Gain,
    began: u64,
}

impl Lined {
    /// The line to a second node of `board`, `nor` bytes of flash, its translator on or off, driven as `how` says.
    pub(crate) fn new(
        mut line: Box<dyn NearLine>,
        cfg: Config,
        board: &str,
        nor: usize,
        xlat: XlatAsk,
        how: How,
    ) -> Lined {
        let mut wire = Wire::new(cfg);
        let mut bytes = Vec::new();
        wire.order(
            &mut Order::Make(Make {
                board: String::from(board),
                nor: nor as u64,
                xlat,
                how,
            }),
            &mut bytes,
        );
        // handed over once the order before it is taken, the last of a service ended: nothing of that one's comes after,
        // and what is on the ring yet is its, but for the word that this one's node is made
        line.order(&bytes);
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
            bytes,
            waits: 0,
            waited: 0,
            starting: 0,
            after_back: 0,
            ran: 0,
            gain: Gain::default(),
            began: 0,
        }
    }

    /// Whether the second node is made. One that is gone never is.
    pub(crate) fn made(&mut self) -> bool {
        if self.came == MAKING {
            self.pull(false);
        }
        self.came != MAKING
    }

    /// The service ended: the line back, for another; `None` where its far end is not there for one.
    pub(crate) fn end(&mut self) -> Option<Box<dyn NearLine>> {
        let mut l = self.line.take()?;
        self.wire.order(&mut Order::End, &mut self.bytes);
        l.last(&self.bytes).then_some(l)
    }

    fn ask(&mut self, mut o: Order) {
        if let Some(l) = self.line.as_deref_mut() {
            self.wire.order(&mut o, &mut self.bytes);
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

    pub(crate) fn begin(&mut self) {
        self.began = self.clock();
    }

    pub(crate) fn start(&mut self, s: Box<Start>, lead: u64) {
        self.anew(0);
        self.lead = lead;
        self.passed(0, s.truth.step);
        self.ask(Order::Start(s, lead));
        self.starting += self.waited_from(self.began);
    }

    pub(crate) fn back(&mut self, at: u64, last: Option<Rec>, place: Place, truth: Truth) {
        self.anew(at);
        self.ask(Order::Back(at, last, place, Box::new(truth)));
    }

    pub(crate) fn home(&mut self, f: &crate::fabric::Fab, at: u64, step: u64) -> Body {
        // what is on the ring has no taker any more, and a full one would hold the second node up
        self.anew(at);
        let from = self.clock();
        self.ask(Order::Home(at, step));
        if let Some(l) = self.line.as_deref_mut() {
            l.body(&mut self.bytes);
        }
        assert!(!self.bytes.is_empty(), "the A-DSP's processor core is gone");
        self.waited_from(from);
        self.wire.body_of(f, &self.bytes)
    }

    pub(crate) fn hear(&mut self, e: Ears) {
        self.ask(Order::Hear(e));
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
    pub(crate) fn sums(&self) -> (f64, f64) {
        self.gain.sums()
    }

    /// The steps the A-DSP stays home where the split does not pay ([`Gain::lost`]).
    pub(crate) fn lost(&mut self, step: u64) -> Option<u64> {
        self.gain.lost(step)
    }

    /// Takes what has come; with `wait`, something.
    fn pull(&mut self, mut wait: bool) {
        while let Some(l) = self.line.as_deref_mut() {
            let n = l.take(&mut self.words, wait);
            assert!(n != 0 || !wait, "the A-DSP's processor core is gone");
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
    pub(crate) fn front(&self) -> Option<u64> {
        self.front
    }

    /// Waits until every step below `step` is done there, the records below `taken` taken and step `passed` passed here.
    pub(crate) fn wait(&mut self, taken: u64, passed: u64, step: u64) {
        let there = |t: &Lined| t.front().is_some_and(|f| f >= step || t.halted);
        if passed >= self.told + self.lead / 8 {
            self.tell(taken, passed);
        }
        if there(self) {
            return;
        }
        self.pull(false);
        if there(self) {
            return;
        }
        self.tell(taken, passed);
        self.waits += 1;
        let (from, back) = (self.clock(), self.front().is_none());
        while !there(self) {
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

    pub(crate) fn get(&self, i: u64) -> Option<Rec> {
        self.front()?;
        self.recs.get(usize::try_from(i.checked_sub(self.base)?).ok()?).copied()
    }
}

impl Drop for Lined {
    fn drop(&mut self) {
        let _ = self.end();
    }
}

/// The memory a second node takes beside its flash, in bytes: the node, its translator's blocks up to its limit
/// ([`crate::second::PLACES`]), its kept points, an order and a state on their way. Over the 6230's day and twelve
/// calls after it a page's second worker held 178 MiB at most, its flash's 16 and 3 of its own among them, and 176
/// where its translator was full 34 times \[C:run\]; a tenth more of it all here.
const ROOM: usize = 176 << 20;

/// Whether the host has `bytes` bytes more, which this program then keeps: a page's worker gives none back, so what it
/// takes later comes out of these. A worker refused memory in the middle of a call would end the phone's run.
fn room(bytes: usize) -> bool {
    let mut v = Vec::<u8>::new();
    let there = v.try_reserve_exact(bytes).is_ok();
    core::hint::black_box(&v);
    there
}

/// One service at the far end of `l`: the second node made as asked, and run until the machine's node ends it. `find`
/// gives the board's node by the board's id. False where the board is not known, the node cannot be made or the host
/// has no memory for it: the A-DSP would wait for ever, so the host closes the line.
pub fn serve(l: &mut dyn FarLine, find: impl Fn(&str) -> Option<ResolvedNode>) -> bool {
    let mut bytes = Vec::new();
    l.order(&mut bytes);
    let Some(m) = Make::of(&bytes) else { return false };
    if !room((m.nor as usize).saturating_add(ROOM)) {
        return false;
    }
    let Some(r) = find(&m.board) else { return false };
    let made_of = (r, NodeBuildOptions::default(), TikuOptions::default());
    let Some(s) = TikuNode::twin(&made_of, m.nor as usize, m.xlat, None, m.how) else {
        return false;
    };
    let Some(cfg) = s.config() else { return false };
    run(s, cfg, l);
    true
}

fn run(mut s: Second, cfg: Config, l: &mut dyn FarLine) {
    let mut wire = Wire::new(cfg);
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
            match wire.order_of(&s.node.fab, &bytes) {
                Order::Start(b, n) => {
                    s.start(b);
                    (made, lead, out) = (0, n, true);
                }
                Order::Back(at, last, place, truth) => {
                    s.back(at, last, place, *truth);
                    made = at;
                }
                Order::Home(at, step) => {
                    let mut b = s.home(at, step);
                    wire.put_body(&mut b, &mut bytes);
                    l.body(&bytes);
                    out = false;
                }
                Order::Hear(e) => {
                    s.hear(e);
                    continue;
                }
                Order::End | Order::Make(_) => return,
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
                let mut meter = Meter::new(s.work(), from);
                s.run(limit, |s| {
                    if meter.due(s.front()) {
                        meter.look(s.work(), l.clock());
                    }
                    if s.front() < next {
                        return false;
                    }
                    let k = l.look();
                    if k.order {
                        order = true;
                        return true;
                    }
                    next = s.front() + if k.waits { 1 } else { LOOK };
                    s.passed(whole(made, k.taken), whole(s.front(), k.step));
                    gather(s, &mut made, &mut words, (0, 0));
                    put(&mut words, l);
                    !words.is_empty()
                });
                let now = l.clock();
                spent = (spent.0 + meter.look(s.work(), now), spent.1 + now.saturating_sub(from));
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
            if still == STILL && !s.halted() {
                s.give_up(Why::Still);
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
fn gather(s: &Second, made: &mut u64, words: &mut Vec<u32>, (worth, took): (u64, u64)) {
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

impl TikuNode {
    /// Lends the machine's node a line to a second one that serves it at the far end ([`serve`]): the switch [`crate::levers::TWO_CORES`] has the A-DSP run there.
    pub fn lend_line(&mut self, line: Box<dyn NearLine>) {
        self.beside_home();
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.part();
            b.line = Some(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use ngfxe_emu_core::line::Look;

    const HOW: How = How {
        every: 1,
        idle: false,
        transfers: true,
        moves_in: true,
        heavy: true,
        places: 1,
    };

    const NO_XLAT: XlatAsk = XlatAsk {
        on: false,
        plain_fetch: false,
        close_trial: false,
        failing_pass: false,
        wide_checks: false,
        look: false,
        moves: false,
        stands: 0,
        makings: 0,
    };

    /// A line whose far end hands over so many items at once and then sleeps until the machine's node goes on.
    struct Burst {
        items: usize,
        words: Vec<u32>,
    }

    /// A line of no use but for the orders on it: how many it was given, and whether its far end takes them.
    struct Orders(Arc<AtomicU32>, bool);

    impl NearLine for Orders {
        fn order(&mut self, _: &[u8]) {
            let had = self.0.fetch_add(1, Relaxed);
            assert!(self.1 || had == 0, "a second order waits for the first without an end");
        }
        fn last(&mut self, _: &[u8]) -> bool {
            self.1
        }
        fn passed(&mut self, _: u32, _: u32) {}
        fn take(&mut self, _: &mut [u32], _: bool) -> usize {
            0
        }
        fn body(&mut self, _: &mut Vec<u8>) {}
        fn clock(&mut self) -> u64 {
            0
        }
    }

    /// A service ends though its far end stands still, and its line is lent to no other then.
    #[test]
    fn the_end_waits_for_no_far_end_that_stands_still() {
        for takes in [true, false] {
            let n = Arc::new(AtomicU32::new(0));
            let line = Box::new(Orders(Arc::clone(&n), takes));
            let mut l = Lined::new(line, Config::default(), "", 0, NO_XLAT, HOW);
            assert_eq!(l.end().is_some(), takes);
            assert!(l.end().is_none(), "once");
            drop(l);
            assert_eq!(n.load(Relaxed), 1, "the order to make it alone");
        }
    }

    /// The step the far end comes to.
    const FRONT: u64 = 65_000;

    impl NearLine for Burst {
        fn order(&mut self, _: &[u8]) {}
        fn last(&mut self, _: &[u8]) -> bool {
            true
        }
        fn passed(&mut self, _: u32, _: u32) {}
        fn take(&mut self, out: &mut [u32], wait: bool) -> usize {
            if wait && self.words.is_empty() {
                // the machine's node waits: it all comes now, or nothing ever does
                assert_ne!(self.items, 0, "both ends wait");
                Item::Epoch(0).put(&mut self.words);
                for k in 2..=self.items as u64 {
                    Item::Front(FRONT - self.items as u64 + k, false, 0, 0).put(&mut self.words);
                }
                self.items = 0;
            }
            let n = self.words.len().min(out.len());
            for (o, w) in out.iter_mut().zip(self.words.drain(..n)) {
                *o = w;
            }
            n
        }
        fn body(&mut self, _: &mut Vec<u8>) {}
        fn clock(&mut self) -> u64 {
            0
        }
    }

    /// The second node's translator is asked for with every switch as the machine's node has it.
    #[test]
    fn the_second_node_s_translator_is_the_first_one_s() {
        let at = |i: usize| XlatAsk {
            on: i == 0,
            plain_fetch: i == 1,
            close_trial: i == 2,
            failing_pass: i == 3,
            wide_checks: i == 4,
            look: i == 5,
            moves: i == 6,
            stands: if i == 7 { 4_097 } else { 0 },
            makings: if i == 8 { 9 } else { 0 },
        };
        for i in 0..9 {
            let mut bytes = Vec::new();
            let make = Make {
                board: String::from("a board"),
                nor: 5,
                xlat: at(i),
                how: HOW,
            };
            Wire::new(Config::default()).order(&mut Order::Make(make), &mut bytes);
            let m = Make::of(&bytes).expect("an order for a second node");
            assert_eq!((m.board.as_str(), m.nor), ("a board", 5));
            assert_eq!(m.xlat, at(i));
        }
    }

    #[test]
    fn what_came_is_waited_for_once_however_much_it_is() {
        let batch = TAKE / WORDS;
        for items in [2, batch - 1, batch, batch + 1, 2 * batch, 2 * batch + 1] {
            let line = Burst {
                items,
                words: Vec::new(),
            };
            let mut l = Lined::new(Box::new(line), Config::default(), "", 0, NO_XLAT, HOW);
            l.wait(0, 0, FRONT - 1);
            assert_eq!(l.front(), Some(FRONT), "{items} items");
        }
    }

    /// A far end asked for a second node with a flash of `nor` bytes, and for nothing more.
    struct Asked {
        nor: u64,
    }

    impl FarLine for Asked {
        fn look(&mut self) -> Look {
            unreachable!("no node is made")
        }
        fn order(&mut self, out: &mut Vec<u8>) {
            let mut make = Order::Make(Make {
                board: String::new(),
                nor: self.nor,
                xlat: NO_XLAT,
                how: HOW,
            });
            Wire::new(Config::default()).order(&mut make, out);
        }
        fn put(&mut self, _: &[u32]) -> usize {
            unreachable!("no node is made")
        }
        fn body(&mut self, _: &[u8]) {}
        fn rest(&mut self, _: Until) {}
        fn clock(&mut self) -> u64 {
            0
        }
    }

    /// The memory is taken before anything is made: a host that has none ends the service there.
    #[test]
    fn a_host_without_the_memory_makes_no_node() {
        let asked = |nor| {
            let asked = core::cell::Cell::new(false);
            let find = |_: &str| {
                asked.set(true);
                None
            };
            assert!(!serve(&mut Asked { nor }, find));
            asked.get()
        };
        assert!(asked(1 << 20), "with the memory there the board is looked for");
        assert!(!asked(u64::MAX), "and without it not");
    }
}
