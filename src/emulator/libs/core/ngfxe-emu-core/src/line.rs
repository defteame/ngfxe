// SPDX-License-Identifier: MPL-2.0

//! A line between a node and a part of it that runs ahead on a processor core of its own, in memory of its own: a
//! browser's second worker. The host makes the line and lends the node its end ([`Lines`], in
//! [`Accel`](crate::build::Accel)); it serves the other end where that core is. Bytes and words cross, nothing else: what
//! they mean is the node's.
//!
//! Which end runs when moves only the moment something arrives, never what arrives: the node waits for what it needs.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

/// What a node may hold of a host's: `Send` natively, where a session moves to its thread.
#[cfg(not(target_arch = "wasm32"))]
pub trait LineSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> LineSend for T {}
/// What a node may hold of a host's: anything on wasm32, where the browser's handles stay in the worker's one thread.
#[cfg(target_arch = "wasm32")]
pub trait LineSend {}
#[cfg(target_arch = "wasm32")]
impl<T> LineSend for T {}

/// The machine's node's end. A far end that is gone answers with nothing.
pub trait NearLine: LineSend {
    /// Hands an order over, once the one before is taken.
    fn order(&mut self, order: &[u8]);
    /// Hands a service's last order over. A far end that does not take the one before in good time is given up, however
    /// that comes: nothing it could still do is wanted. Whether it is there for another service. Each line says for itself
    /// how long that is: a wait without an end here keeps a phone from closing.
    fn last(&mut self, order: &[u8]) -> bool;
    /// Says how many records are taken and which step is passed: their low words.
    fn passed(&mut self, taken: u32, step: u32);
    /// Moves the words that have come into `out`, as many as it holds, and says how many. Where there are none and
    /// `wait` is set, waits for some.
    fn take(&mut self, out: &mut [u32], wait: bool) -> usize;
    /// Waits for the part's own bytes, as it comes home: none from a far end that is gone.
    fn body(&mut self, out: &mut Vec<u8>);
    /// Moves what the far end has put by since the last time ([`FarLine::save`]) into `out`; false where nothing has come.
    fn saved(&mut self, out: &mut Vec<u8>) -> bool {
        let _ = out;
        false
    }
    /// Whether the host has a processor core for the far end now: asked before the part goes out, and now and then while it
    /// is out. The core is the part's from a yes on until its bytes are home ([`NearLine::body`]).
    fn free(&mut self) -> bool {
        true
    }
    /// Whether the host's processors have time to spare for the far end's work; none where that is not known yet and has
    /// to be asked again. Asked before the part goes out.
    fn room(&mut self) -> Option<bool> {
        Some(true)
    }
    /// The host's time in nanoseconds, from any start: whether the split pays is told by it, and nothing else.
    fn clock(&mut self) -> u64;
}

/// What the far end finds on the line. `order` is read last: what is passed after an order may lie past the point it
/// goes back to.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The records taken, their low word.
    pub taken: u32,
    /// The step passed, its low word.
    pub step: u32,
    /// The machine's node waits for words.
    pub waits: bool,
    /// An order waits.
    pub order: bool,
}

/// What the far end rests for besides an order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Until {
    /// The machine's node passes a step, its low word.
    Step(u32),
    /// There is room on the line for an item of the node's.
    Room,
    /// Nothing: it has nothing to do before an order.
    Order,
}

/// The far end, where the part runs.
pub trait FarLine {
    /// What is on the line.
    fn look(&mut self) -> Look;
    /// Takes the order handed over into `out`, or waits for one.
    fn order(&mut self, out: &mut Vec<u8>);
    /// Puts words on the line, as many of `words` as it has room for in whole items of the node's, and says how many.
    fn put(&mut self, words: &[u32]) -> usize;
    /// Hands the part's own bytes over.
    fn body(&mut self, body: &[u8]);
    /// Whether there is room to put something by: the near end has taken what was put by before.
    fn saves(&mut self) -> bool {
        false
    }
    /// Puts `state` by, for the near end to go on from where this one is lost. It is there as a whole or not at all.
    fn save(&mut self, state: &[u8]) {
        let _ = state;
    }
    /// Waits a while: for an order, for what `until` says, or for nothing else.
    fn rest(&mut self, until: Until);
    /// The host's time, as [`NearLine::clock`].
    fn clock(&mut self) -> u64;
}

/// The part of a phone that a line is asked for ([`Lines::lend`]): its one DSP's, or its modem's.
pub const FIRST: u32 = 0;
/// ... its application engine's.
pub const ENGINE: u32 = 1;

/// The host's way to lend a node a line: asked where a part may run ahead and there is no line yet.
#[derive(Clone)]
pub struct Lines(Arc<LendFn>);

/// What a [`Lines`] holds (one pointer wide, so the session's inputs travel by value).
type LendFn = Box<dyn Fn(u32) -> Option<Box<dyn NearLine>> + Send + Sync>;

impl Lines {
    /// Lines lent by calling `f`, for whatever part: `None` while the host has none to lend.
    pub fn new(f: impl Fn() -> Option<Box<dyn NearLine>> + Send + Sync + 'static) -> Lines {
        Lines::by_part(move |_| f())
    }

    /// ... by calling `f` with the part it is for ([`FIRST`], [`ENGINE`]).
    pub fn by_part(f: impl Fn(u32) -> Option<Box<dyn NearLine>> + Send + Sync + 'static) -> Lines {
        Lines(Arc::new(Box::new(f)))
    }

    /// The near end of a line for `part`, where the host has one to lend.
    #[must_use]
    pub fn lend(&self, part: u32) -> Option<Box<dyn NearLine>> {
        (self.0)(part)
    }
}

impl fmt::Debug for Lines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Lines")
    }
}

/// Two are equal when one is a clone of the other.
impl PartialEq for Lines {
    fn eq(&self, other: &Lines) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Lines {}
