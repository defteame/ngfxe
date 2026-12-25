// SPDX-License-Identifier: MPL-2.0

//! A line ([`crate::line`]) between two threads of one process that share nothing else, as a page's two workers do: one
//! order at a time and a ring of so many items. The native tests and tools run a second node over it as a browser does.

// the times are for the split's account and the report alone
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

extern crate std;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::time::Duration;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::{FarLine, Look, NearLine, Until};

use crate::line::ITEM_WORDS;
use crate::link::Since;

/// What is on the line.
struct Held {
    order: Option<Vec<u8>>,
    words: VecDeque<u32>,
    /// Words there is room for.
    room: usize,
    body: Option<Vec<u8>>,
    taken: u32,
    step: u32,
    waits: bool,
    /// The near end, or the far end's thread, has gone.
    closed: bool,
    gone: bool,
}

/// One end.
struct End(Arc<(Mutex<Held>, Condvar)>, Since);

impl End {
    /// `f` on what is held, again and again until it gives something.
    fn until<R>(&self, mut f: impl FnMut(&mut Held) -> Option<R>) -> R {
        let (m, bell) = &*self.0;
        let mut h = m.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(r) = f(&mut h) {
                bell.notify_all();
                return r;
            }
            h = bell
                .wait_timeout(h, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn with(&self, f: impl FnOnce(&mut Held)) {
        let mut f = Some(f);
        self.until(|h| f.take().map(|f| f(h)));
    }
}

struct Near(End);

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
    fn rest(&mut self, until: Until) {
        let (m, bell) = &*self.0.0;
        let h = m.lock().unwrap_or_else(PoisonError::into_inner);
        let there = match until {
            Until::Step(s) => h.step.wrapping_sub(s) as i32 >= 0,
            Until::Room => h.words.len() < h.room,
            Until::Order => false,
        };
        if h.order.is_none() && !h.closed && !there {
            drop(bell.wait_timeout(h, Duration::from_millis(20)));
        }
    }
    fn clock(&mut self) -> u64 {
        self.0.1.ns()
    }
}

/// The near end of a line with room for `items`; its far end is served by `serve` on a thread of `core`'s, service after
/// service until that says it cannot.
#[must_use]
pub fn line(
    core: &Spawner,
    items: usize,
    mut serve: impl FnMut(&mut dyn FarLine) -> bool + Send + 'static,
) -> Box<dyn NearLine> {
    let held = Held {
        order: None,
        words: VecDeque::new(),
        room: items * ITEM_WORDS,
        body: None,
        taken: 0,
        step: 0,
        waits: false,
        closed: false,
        gone: false,
    };
    let held = Arc::new((Mutex::new(held), Condvar::new()));
    let mut far = Far(End(Arc::clone(&held), Since::now()));
    core.spawn(Box::new(move || while serve(&mut far) {}));
    Box::new(Near(End(held, Since::now())))
}
