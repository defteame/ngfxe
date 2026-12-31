// SPDX-License-Identifier: MPL-2.0

//! A line ([`crate::line`]) between two threads of one process that share nothing else, as a page's two workers do: one
//! order at a time and a ring of so many items. The native tests and tools run a second node over it as a browser does.
//!
//! An end that waits sleeps at once ([`line()`]), or looks again and again for a while first ([`line_that_looks`]): where
//! the two have to do with each other every few microseconds, most waits are shorter than the system's way to wake a
//! thread.

// the times are for the split's account and the report alone
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

extern crate std;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::time::Duration;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::{FarLine, Look, NearLine, Until};

use crate::line::ITEM_WORDS;
use crate::link::Since;

/// How long the last order of a service waits for the one before it to be taken, in nanoseconds: a far end that lives is
/// less busy between two looks at the line, and a wrong guess loses nothing but the line.
const LAST_NS: u64 = 1_000_000_000;

/// What is on the line.
struct Held {
    order: Option<Vec<u8>>,
    words: VecDeque<u32>,
    /// Words there is room for.
    room: usize,
    body: Option<Vec<u8>>,
    saved: Option<Vec<u8>>,
    taken: u32,
    step: u32,
    waits: bool,
    /// How many ends sleep.
    sleep: u32,
    /// The near end, or the far end's thread, has gone.
    closed: bool,
    gone: bool,
}

/// Looks before an end of [`line_that_looks`] sleeps, some tens of microseconds in all, and the pause between two.
const LOOKS: u32 = 400;
const PAUSE: u32 = 24;

/// One end, and how often it looks before it sleeps.
struct End(Arc<(Mutex<Held>, Condvar)>, Since, u32);

impl End {
    /// `f` on what is held, again and again until it gives something.
    fn until<R>(&self, mut f: impl FnMut(&mut Held) -> Option<R>) -> R {
        let (m, bell) = &*self.0;
        let mut looks = 0;
        loop {
            let mut h = m.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(r) = f(&mut h) {
                if h.sleep != 0 {
                    bell.notify_all();
                }
                return r;
            }
            looks += 1;
            if looks < self.2 {
                drop(h);
                (0..PAUSE).for_each(|_| core::hint::spin_loop());
            } else {
                self.sleeps(h, 100);
            }
        }
    }

    /// Sleeps until the other end does something, `ms` milliseconds at most.
    fn sleeps(&self, mut h: MutexGuard<'_, Held>, ms: u64) {
        h.sleep += 1;
        let mut h = self
            .0
            .1
            .wait_timeout(h, Duration::from_millis(ms))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        h.sleep -= 1;
    }

    fn with(&self, f: impl FnOnce(&mut Held)) {
        let mut f = Some(f);
        self.until(|h| f.take().map(|f| f(h)));
    }
}

/// The machine's end, and who says whether the host has time to spare.
struct Near(End, Option<Spawner>);

impl Drop for Near {
    fn drop(&mut self) {
        self.0.with(|h| h.closed = true);
    }
}

impl NearLine for Near {
    fn order(&mut self, order: &[u8]) {
        self.0
            .until(|h| (h.gone || h.order.is_none()).then(|| h.order = Some(order.to_vec())));
    }
    fn last(&mut self, order: &[u8]) -> bool {
        let from = self.clock();
        let End(_, since, _) = &self.0;
        self.0.until(|h| {
            if h.gone || h.order.is_none() {
                h.order = Some(order.to_vec());
                return Some(true);
            }
            (since.ns() - from > LAST_NS).then_some(false)
        })
    }
    fn passed(&mut self, taken: u32, step: u32) {
        self.0.with(|h| (h.taken, h.step) = (taken, step));
    }
    fn take(&mut self, out: &mut [u32], wait: bool) -> usize {
        self.0.until(|h| {
            let n = h.words.len().min(out.len());
            h.waits = n == 0 && wait && !h.gone;
            for (o, w) in out.iter_mut().zip(h.words.drain(..n)) {
                *o = w;
            }
            (!h.waits).then_some(n)
        })
    }
    fn body(&mut self, out: &mut Vec<u8>) {
        *out = self.0.until(|h| h.body.take().or_else(|| h.gone.then(Vec::new)));
    }
    fn saved(&mut self, out: &mut Vec<u8>) -> bool {
        let new = self.0.until(|h| Some(h.saved.take()));
        let there = new.is_some();
        if let Some(s) = new {
            *out = s;
        }
        there
    }
    fn room(&mut self) -> Option<bool> {
        self.1.as_ref().map_or(Some(true), Spawner::room)
    }
    fn clock(&mut self) -> u64 {
        self.0.1.ns()
    }
}

struct Far(End);

impl Drop for Far {
    fn drop(&mut self) {
        self.0.with(|h| h.gone = true);
    }
}

impl FarLine for Far {
    fn look(&mut self) -> Look {
        self.0.until(|h| {
            Some(Look {
                taken: h.taken,
                step: h.step,
                waits: h.waits,
                order: h.order.is_some() || h.closed,
            })
        })
    }
    fn order(&mut self, out: &mut Vec<u8>) {
        *out = self.0.until(|h| h.order.take().or_else(|| h.closed.then(Vec::new)));
    }
    fn put(&mut self, words: &[u32]) -> usize {
        self.0.until(|h| {
            let n = words.len().min(h.room - h.words.len());
            h.words.extend(&words[..n]);
            Some(n)
        })
    }
    fn body(&mut self, body: &[u8]) {
        self.0.with(|h| h.body = Some(body.to_vec()));
    }
    fn saves(&mut self) -> bool {
        self.0.until(|h| Some(h.saved.is_none()))
    }
    fn save(&mut self, state: &[u8]) {
        self.0.with(|h| h.saved = Some(state.to_vec()));
    }
    fn rest(&mut self, until: Until) {
        for look in 0..=self.0.2 {
            let h = self.0.0.0.lock().unwrap_or_else(PoisonError::into_inner);
            let there = match until {
                Until::Step(s) => h.step.wrapping_sub(s) as i32 >= 0,
                Until::Room => h.words.len() < h.room,
                Until::Order => false,
            };
            if h.order.is_some() || h.closed || there {
                return;
            }
            if look == self.0.2 {
                self.0.sleeps(h, 20);
            } else {
                drop(h);
                (0..PAUSE).for_each(|_| core::hint::spin_loop());
            }
        }
    }
    fn clock(&mut self) -> u64 {
        self.0.1.ns()
    }
}

/// A far end whose processor core goes at the call that takes `left` to nothing, with all it holds: of the words it puts
/// then only a part arrives, and nothing of what it does after.
struct Goes<'l> {
    l: &'l mut dyn FarLine,
    left: &'l mut u32,
}

impl Goes<'_> {
    /// Whether it is there for one more call.
    fn there(&mut self) -> bool {
        *self.left = self.left.saturating_sub(1);
        *self.left != 0
    }
}

impl FarLine for Goes<'_> {
    fn look(&mut self) -> Look {
        let k = self.l.look();
        let gone = !self.there();
        // the service ends at an order of nothing
        Look {
            order: k.order || gone,
            ..k
        }
    }
    fn order(&mut self, out: &mut Vec<u8>) {
        out.clear();
        if self.there() {
            self.l.order(out);
        }
    }
    fn put(&mut self, words: &[u32]) -> usize {
        let was = *self.left;
        if self.there() {
            return self.l.put(words);
        }
        if was != 0 {
            let half = words.len() / ITEM_WORDS / 2 * ITEM_WORDS;
            let _ = self.l.put(&words[..half]);
        }
        words.len()
    }
    fn body(&mut self, body: &[u8]) {
        if self.there() {
            self.l.body(body);
        }
    }
    fn saves(&mut self) -> bool {
        self.there() && self.l.saves()
    }
    fn save(&mut self, state: &[u8]) {
        if self.there() {
            self.l.save(state);
        }
    }
    fn rest(&mut self, until: Until) {
        if self.there() {
            self.l.rest(until);
        }
    }
    fn clock(&mut self) -> u64 {
        self.l.clock()
    }
}

/// [`line()`] to a far end whose processor core goes after `calls` calls on it.
#[must_use]
pub fn line_that_goes(
    core: &Spawner,
    items: usize,
    calls: u32,
    mut serve: impl FnMut(&mut dyn FarLine) -> bool + Send + 'static,
) -> Box<dyn NearLine> {
    let mut left = calls;
    line(core, items, move |l| {
        serve(&mut Goes { l, left: &mut left }) && left != 0
    })
}

/// A near end whose far end's processor core others take, now and then.
struct Shared {
    near: Box<dyn NearLine>,
    every: u32,
    asked: u32,
}

impl NearLine for Shared {
    fn order(&mut self, order: &[u8]) {
        self.near.order(order);
    }
    fn last(&mut self, order: &[u8]) -> bool {
        self.near.last(order)
    }
    fn passed(&mut self, taken: u32, step: u32) {
        self.near.passed(taken, step);
    }
    fn take(&mut self, out: &mut [u32], wait: bool) -> usize {
        self.near.take(out, wait)
    }
    fn body(&mut self, out: &mut Vec<u8>) {
        self.near.body(out);
    }
    fn saved(&mut self, out: &mut Vec<u8>) -> bool {
        self.near.saved(out)
    }
    fn free(&mut self) -> bool {
        self.asked += 1;
        !self.asked.is_multiple_of(self.every)
    }
    fn room(&mut self) -> Option<bool> {
        self.near.room()
    }
    fn clock(&mut self) -> u64 {
        self.near.clock()
    }
}

/// `near`, whose far end's processor core is not free at every `every`th question for it.
#[must_use]
pub fn shared(near: Box<dyn NearLine>, every: u32) -> Box<dyn NearLine> {
    Box::new(Shared { near, every, asked: 0 })
}

/// The near end of a line with room for `items`; its far end is served by `serve` on a thread of `core`'s, service after
/// service until that says it cannot.
#[must_use]
pub fn line(
    core: &Spawner,
    items: usize,
    serve: impl FnMut(&mut dyn FarLine) -> bool + Send + 'static,
) -> Box<dyn NearLine> {
    laid(core, items, 0, serve)
}

/// [`line()`], each end of which looks for some tens of microseconds before it sleeps, and whose host may say that
/// its processors have no time to spare ([`Spawner::room`]).
#[must_use]
pub fn line_that_looks(
    core: &Spawner,
    items: usize,
    serve: impl FnMut(&mut dyn FarLine) -> bool + Send + 'static,
) -> Box<dyn NearLine> {
    laid(core, items, LOOKS, serve)
}

fn laid(
    core: &Spawner,
    items: usize,
    looks: u32,
    mut serve: impl FnMut(&mut dyn FarLine) -> bool + Send + 'static,
) -> Box<dyn NearLine> {
    let held = Held {
        order: None,
        words: VecDeque::new(),
        room: items * ITEM_WORDS,
        body: None,
        saved: None,
        taken: 0,
        step: 0,
        waits: false,
        sleep: 0,
        closed: false,
        gone: false,
    };
    let held = Arc::new((Mutex::new(held), Condvar::new()));
    let mut far = Far(End(Arc::clone(&held), Since::now(), looks));
    core.spawn(Box::new(move || while serve(&mut far) {}));
    Box::new(Near(End(held, Since::now(), looks), (looks != 0).then(|| core.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn core() -> Spawner {
        Spawner::new(|job| drop(std::thread::spawn(job)))
    }

    /// The service ends though its far end never takes the order it has.
    #[test]
    fn the_last_order_waits_for_no_far_end_that_stands_still() {
        let mut near = line(&core(), 4, |_| {
            loop {
                std::thread::park();
            }
        });
        near.order(&[1]);
        let from = std::time::Instant::now();
        assert!(!near.last(&[2]), "it was given up");
        assert!(from.elapsed() >= Duration::from_nanos(LAST_NS), "not at once");
    }

    /// One that takes its orders is there for another service.
    #[test]
    fn the_last_order_is_taken_by_one_that_lives() {
        let (put, got) = std::sync::mpsc::channel();
        let mut near = line(&core(), 4, move |l| {
            let mut o = Vec::new();
            l.order(&mut o);
            put.send(o).is_ok()
        });
        near.order(&[1]);
        assert!(near.last(&[2]));
        near.order(&[3]);
        let all: Vec<Vec<u8>> = got.iter().take(3).collect();
        assert_eq!(all, [vec![1], vec![2], vec![3]]);
    }
}
