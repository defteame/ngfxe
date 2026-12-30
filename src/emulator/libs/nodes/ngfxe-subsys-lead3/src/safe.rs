// SPDX-License-Identifier: MPL-2.0

//! The way back where a second node over a line ([`crate::line`]) is lost with its processor core, the DSP with it: a
//! browser may end a worker at any time. The phone goes on from the running moment. The machine's node holds what makes
//! the DSP again: what it went out with, which the second node brings up to a later point now and then ([`PutBy`]), and
//! every record taken since that point, each with its true value. From those a second node made here goes the same way
//! once more ([`Safe::again`]) and gives the DSP home.
//!
//! The point put by is the oldest one the second node keeps: the machine's node has passed it, so no later set-back
//! goes below it. Of its memory only the pages that changed since the one before cross the line.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_emu_core::line::FarLine;
use ngfxe_emu_state::{Loader, Saver, Visitor};

use crate::ahead::{Place, Rec, Second};
use crate::beside::parts::PAGE;
use crate::line::{NAME, Wired};

/// The leads between two points put by: a fifth of a second of the phone's time. More often costs the second node more,
/// less often makes the records held longer, and the way back.
const LEADS: u64 = 40;

/// What makes a second node here, once.
pub type Again<N> = Box<dyn FnOnce() -> Option<Second<N>> + Send>;

/// The pages of `new` that differ from `was`, as bytes, or `was` with those of the bytes: `was` is `new` after it.
fn pages(v: &mut dyn Visitor, was: &mut [Vec<u8>], new: &[Vec<u8>]) {
    for (k, m) in was.iter_mut().enumerate() {
        let new = new.get(k).map_or(&[][..], Vec::as_slice);
        let mut len = new.len() as u32;
        v.u32(&mut len);
        // a part's size stays while the DSP is out
        m.resize(if v.ok() { len as usize } else { 0 }, 0);
        let mut list: Vec<u32> = if v.loading() {
            Vec::new()
        } else {
            let both = m.chunks(PAGE as usize).zip(new.chunks(PAGE as usize));
            (0..).zip(both).filter(|(_, (o, n))| o != n).map(|(i, _)| i).collect()
        };
        let mut n = list.len() as u32;
        v.u32(&mut n);
        list.resize(if v.ok() { n as usize } else { 0 }, 0);
        for i in &mut list {
            v.u32(i);
            let from = (*i * PAGE) as usize;
            let to = (from + PAGE as usize).min(m.len());
            if !v.loading() {
                m[from..to].copy_from_slice(&new[from..to]);
            }
            v.raw(&mut m[from..to]);
        }
    }
}

/// The second node's part: what it puts by, and when.
#[derive(Default)]
pub struct PutBy {
    /// The starts so far: which of them a point is of.
    starts: u64,
    /// The DSP's memory as the machine's node holds it.
    memory: Vec<Vec<u8>>,
    /// The step from which the oldest point is put by, and the steps between two.
    next: u64,
    every: u64,
    bytes: Vec<u8>,
}

impl PutBy {
    /// The DSP goes out as `s` has it, `lead` steps ahead at most.
    pub fn start<N: Wired>(&mut self, s: &mut N::Start, lead: u64) {
        self.starts += 1;
        self.memory.clone_from(&N::start_body(s).memory);
        self.every = LEADS * lead;
        self.next = 0;
    }

    /// Puts the oldest point of `s` by on `l`, where it is time to and the one before is taken.
    pub fn look<N: Wired>(&mut self, w: &mut N::Wire, s: &Second<N>, l: &mut dyn FarLine) {
        let step = s.oldest();
        if self.next == 0 {
            // the first after a start is of the start's own step, and held there already
            self.next = step + self.every;
        }
        if step < self.next || !l.saves() {
            return;
        }
        let (mut at, mut body) = s.oldest_body();
        self.bytes.clear();
        let mut v = Saver::appending(NAME, core::mem::take(&mut self.bytes));
        v.u64(&mut { self.starts });
        v.u64(&mut { step });
        v.u64(&mut at);
        pages(&mut v, &mut self.memory, &body.memory);
        N::light_bytes(w, &mut v, &mut body);
        self.bytes = v.finish().expect("the DSP as bytes");
        l.save(&self.bytes);
        self.next = step + self.every;
    }
}

/// A set-back the second node was asked for ([`Second::back`]).
pub struct Back<N: Wired> {
    /// The records before it.
    pub at: u64,
    /// The record that comes after them.
    pub last: Option<Rec>,
    /// Where it goes on.
    pub place: Place,
    /// The step.
    pub step: u64,
    /// The machine's blocks there.
    pub truth: Box<N::Truth>,
}

/// The machine's node's part: what makes the DSP again.
pub struct Safe<N: Wired> {
    make: Option<Again<N>>,
    starts: u64,
    /// What it went out with, its memory as at the point put by last; the rest of the DSP there, where one has come.
    start: Option<Box<N::Start>>,
    light: Vec<u8>,
    /// That point's step, and the number of the first record after it.
    step: u64,
    at: u64,
    /// The records taken since.
    recs: VecDeque<Rec>,
    /// The set-back asked for last, until something comes after it.
    pub back: Option<Back<N>>,
    /// The points that have come.
    pub came: u64,
}

impl<N: Wired> Safe<N> {
    /// The part of a machine's node that has its second node made here by `make`, if it comes to that.
    pub const fn new(make: Again<N>) -> Safe<N> {
        Safe {
            make: Some(make),
            starts: 0,
            start: None,
            light: Vec::new(),
            step: 0,
            at: 0,
            recs: VecDeque::new(),
            back: None,
            came: 0,
        }
    }

    /// The DSP went out as `s` has it, at the top of step `step`.
    pub fn start(&mut self, s: Box<N::Start>, step: u64) {
        self.home();
        self.starts += 1;
        self.start = Some(s);
        (self.step, self.at) = (step, 0);
    }

    /// The DSP is home: nothing is held.
    pub fn home(&mut self) {
        self.start = None;
        self.light.clear();
        self.recs.clear();
        self.back = None;
    }

    /// The step of the point held.
    pub const fn step(&self) -> u64 {
        self.step
    }

    /// The next records are taken.
    pub fn took(&mut self, recs: impl Iterator<Item = Rec>) {
        self.recs.extend(recs);
    }

    /// A point the second node put by has come: `bytes` of [`PutBy::look`].
    pub fn put_by(&mut self, bytes: &[u8]) {
        let mut v = Loader::new(NAME, bytes);
        let (mut starts, mut step, mut at) = (0, 0, 0);
        v.u64(&mut starts);
        v.u64(&mut step);
        v.u64(&mut at);
        let Some(s) = self.start.as_deref_mut().filter(|_| starts == self.starts) else {
            // of a start before this one
            return;
        };
        pages(&mut v, &mut N::start_body(s).memory, &[]);
        let left = v.remaining();
        assert!(v.into_error().is_none(), "the bytes of a point put by");
        self.light.clear();
        self.light.extend_from_slice(&bytes[bytes.len() - left..]);
        self.recs.drain(..(at - self.at) as usize);
        (self.step, self.at) = (step, at);
        self.came += 1;
    }

    /// A second node made here that holds the DSP at the point put by last and the records since: it can be set back or
    /// taken home anywhere after them, as the lost one could.
    ///
    /// # Panics
    ///
    /// Where none can be made: the DSP is lost.
    pub fn again(&mut self, w: &mut N::Wire, side: &N::Side) -> Box<Second<N>> {
        let made = self.make.take().and_then(|make| make()).zip(self.start.take());
        let Some((mut s, mut start)) = made else {
            panic!("the DSP's processor core is gone");
        };
        N::complete(side, &mut start);
        if !self.light.is_empty() {
            let mut v = Loader::new(NAME, &self.light);
            N::light_bytes(w, &mut v, N::start_body(&mut start));
            assert!(v.into_error().is_none(), "the bytes of a point put by");
        }
        s.again(start, self.step, self.at, core::mem::take(&mut self.recs));
        Box::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the pages that differ cross, and both ends hold the same after it.
    #[test]
    fn the_pages_that_changed_cross_alone() {
        let page = PAGE as usize;
        let mut here = alloc::vec![alloc::vec![1u8; 3 * page + 7], Vec::new(), alloc::vec![2; page]];
        let mut there = here.clone();
        let mut new = here.clone();
        new[0][page] = 9;
        new[0][3 * page + 6] = 8;
        new[2][0] = 7;
        let mut v = Saver::appending(NAME, Vec::new());
        pages(&mut v, &mut here, &new);
        let bytes = v.finish().unwrap();
        // three lengths, three counts, three numbers, and two pages and a short one
        assert_eq!(bytes.len(), 9 * 4 + 2 * page + 7);
        let mut v = Loader::new(NAME, &bytes);
        pages(&mut v, &mut there, &[]);
        assert_eq!((v.remaining(), v.into_error().is_none()), (0, true));
        assert!(here == new && there == new);
    }
}
