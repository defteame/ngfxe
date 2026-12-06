// SPDX-License-Identifier: MPL-2.0

//! The deterministic event queue.
//!
//! Two rules keep it deterministic:
//!
//! 1. **Ties break by insertion order.** Events stay sorted by `(deadline, seq)`, `seq` a monotonic counter, so events
//!    at one deadline fire in post order on every host and build. The store is a sorted array of [`SCHED_CAP`]
//!    entries, not a heap: the fire order is the array order, and a snapshot saves it as is.
//! 2. **A pending event names a stable callback id, never a function.** Ids (1..[`CALLBACK_MAX`]) are bound once at
//!    machine build; a snapshot stores `(deadline, seq, id, ctx_id, arg)`, and a restored event resumes into whatever
//!    handler the build registered under its id. The queue's holder maps `ctx_id` to the instance, and its `match` on
//!    the id is the callback. Re-binding a live id to another handler is refused.
//!
//! Deadlines count in the holder's ticks (the UPP node: 26 MHz, its context's `now`); the machine converts them to
//! master [`Time`](crate::Time) at the node boundary.

use alloc::boxed::Box;

use crate::result::ResultCode;

/// Pending events the queue holds.
pub const SCHED_CAP: usize = 128;
/// Callback ids are `1..CALLBACK_MAX`; 0 is "none".
pub const CALLBACK_MAX: u16 = 64;
/// Events one [`run_due`](crate::Ctx::run_due) fires before it cuts a callback that re-posts at its own deadline
/// ([`SCHED_CAP`] × 16).
pub const RUN_DUE_CUT: u32 = SCHED_CAP as u32 * 16;

/// A stable callback id.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct CallbackId(pub u16);

impl CallbackId {
    /// No callback; never registrable.
    pub const NONE: CallbackId = CallbackId(0);
}

/// A pending event.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Event {
    /// When it fires, in its owner's ticks.
    pub deadline: u64,
    /// Its insertion number: ties at one deadline fire in `seq` order.
    pub seq: u64,
    /// Which callback.
    pub cb: CallbackId,
    /// Which instance: its owner maps it.
    pub ctx_id: u16,
    /// The callback's argument.
    pub arg: u32,
}

/// Why the queue refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum SchedError {
    /// Id 0, an id past [`CALLBACK_MAX`], or an id nothing registered ([`ResultCode::ErrInval`]).
    Inval,
    /// Re-binding a live id to another handler ([`ResultCode::ErrState`]).
    State,
    /// The queue is full ([`ResultCode::ErrNomem`]): never a silent drop.
    Nomem,
}

impl SchedError {
    /// The result code.
    #[must_use]
    pub const fn code(self) -> ResultCode {
        match self {
            SchedError::Inval => ResultCode::ErrInval,
            SchedError::State => ResultCode::ErrState,
            SchedError::Nomem => ResultCode::ErrNomem,
        }
    }
}

/// The event queue: pending events sorted by `(deadline, seq)`, and the registered ids.
#[derive(Clone)]
pub struct EventQueue {
    pub(crate) ev: Box<[Event; SCHED_CAP]>,
    pub(crate) n: u32,
    pub(crate) seq: u64,
    names: [Option<&'static str>; CALLBACK_MAX as usize],
}

impl Default for EventQueue {
    fn default() -> Self {
        EventQueue::new()
    }
}

impl core::fmt::Debug for EventQueue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("EventQueue")
            .field("seq", &self.seq)
            .field("pending", &self.events())
            .finish()
    }
}

impl EventQueue {
    /// An empty queue with nothing registered.
    #[must_use]
    pub fn new() -> EventQueue {
        EventQueue {
            ev: Box::new([Event::default(); SCHED_CAP]),
            n: 0,
            seq: 0,
            names: [None; CALLBACK_MAX as usize],
        }
    }

    /// Binds `id` to the handler `name`, once, at machine build time.
    ///
    /// Re-registering the same handler is idempotent. Another handler under a live id is [`SchedError::State`]: it
    /// would change what a loaded snapshot resumes into.
    ///
    /// # Errors
    ///
    /// [`SchedError::Inval`] for id 0 or an id past [`CALLBACK_MAX`]; [`SchedError::State`] as above.
    pub fn register(&mut self, id: CallbackId, name: &'static str) -> Result<(), SchedError> {
        if id == CallbackId::NONE || id.0 >= CALLBACK_MAX {
            return Err(SchedError::Inval);
        }
        let slot = &mut self.names[usize::from(id.0)];
        match slot {
            Some(have) if *have != name => Err(SchedError::State),
            _ => {
                *slot = Some(name);
                Ok(())
            }
        }
    }

    /// Whether `id` is registered.
    #[must_use]
    pub fn is_registered(&self, id: CallbackId) -> bool {
        self.names.get(usize::from(id.0)).is_some_and(Option::is_some) && id != CallbackId::NONE
    }

    /// The handler name registered under `id`.
    #[must_use]
    pub fn handler(&self, id: CallbackId) -> Option<&'static str> {
        self.names.get(usize::from(id.0)).copied().flatten()
    }

    /// Posts an event `delta` ticks after `now` (the deadline wraps at 2^64).
    ///
    /// # Errors
    ///
    /// [`SchedError::Inval`] for an id that is not registered; [`SchedError::Nomem`] when full (the queue never drops
    /// a timer silently).
    pub fn post(&mut self, now: u64, delta: u64, id: CallbackId, ctx_id: u16, arg: u32) -> Result<(), SchedError> {
        if !self.is_registered(id) {
            return Err(SchedError::Inval);
        }
        let n = self.n as usize;
        if n >= SCHED_CAP {
            return Err(SchedError::Nomem);
        }
        let e = Event {
            deadline: now.wrapping_add(delta),
            seq: self.seq,
            cb: id,
            ctx_id,
            arg,
        };
        self.seq = self.seq.wrapping_add(1);
        // Keep (deadline, seq) ascending: scan from the end to the first element that is not later. Correct because
        // seq is monotonic; O(1) for the common append.
        let mut i = n;
        while i > 0 {
            let p = self.ev[i - 1];
            if p.deadline < e.deadline || (p.deadline == e.deadline && p.seq < e.seq) {
                break;
            }
            self.ev[i] = p;
            i -= 1;
        }
        self.ev[i] = e;
        self.n += 1;
        Ok(())
    }

    /// Cancels every pending event matching `(id, ctx_id)`, keeping the rest in order; returns how many.
    pub fn cancel(&mut self, id: CallbackId, ctx_id: u16) -> u32 {
        let n = self.n as usize;
        let mut out = 0u32;
        let mut w = 0usize;
        for i in 0..n {
            let e = self.ev[i];
            if e.cb == id && e.ctx_id == ctx_id {
                out += 1;
                continue;
            }
            self.ev[w] = e;
            w += 1;
        }
        self.n = w as u32;
        out
    }

    /// The earliest pending deadline, or `u64::MAX` when idle.
    #[must_use]
    pub fn next(&self) -> u64 {
        if self.n > 0 { self.ev[0].deadline } else { u64::MAX }
    }

    /// How many events are pending.
    #[must_use]
    pub fn pending(&self) -> u32 {
        self.n
    }

    /// The next insertion number.
    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The pending events, in fire order.
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.ev[..self.n as usize]
    }

    /// Removes and returns the first event if it is due at `now` (`deadline <= now`). A loop over this must re-read
    /// the head each pass: a callback may post or cancel.
    pub fn pop_due(&mut self, now: u64) -> Option<Event> {
        let n = self.n as usize;
        if n == 0 || self.ev[0].deadline > now {
            return None;
        }
        let e = self.ev[0];
        self.ev.copy_within(1..n, 0);
        self.n -= 1;
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    const CB_RECORD: CallbackId = CallbackId(1);
    const CB_REPOST: CallbackId = CallbackId(2);

    /// Drains due events, running `f` for each; `f` may post (its owner's callback). Mirrors `Ctx::run_due`.
    fn run_due(q: &mut EventQueue, now: u64, mut f: impl FnMut(&mut EventQueue, Event)) -> u32 {
        let mut fired = 0;
        while let Some(e) = q.pop_due(now) {
            f(q, e);
            fired += 1;
            if fired >= RUN_DUE_CUT {
                break;
            }
        }
        fired
    }

    /// The queue's reference cases, one by one.
    #[test]
    fn sched_reference_cases() {
        let mut q = EventQueue::new();
        assert_eq!(q.register(CB_RECORD, "record"), Ok(()));
        assert_eq!(q.register(CB_REPOST, "repost"), Ok(()));
        // re-registering the same handler is idempotent; another one is a state error
        assert_eq!(q.register(CB_RECORD, "record"), Ok(()));
        assert_eq!(q.register(CB_RECORD, "other"), Err(SchedError::State));
        // an unregistered id, and id 0, are both invalid
        assert_eq!(q.post(0, 1, CallbackId::NONE, 0, 0), Err(SchedError::Inval));
        assert_eq!(q.post(0, 1, CallbackId(63), 0, 0), Err(SchedError::Inval));
        assert_eq!(q.next(), u64::MAX);

        // out-of-order posts sort by deadline
        let mut log = Vec::new();
        q.post(0, 30, CB_RECORD, 0, 0x30).unwrap();
        q.post(0, 10, CB_RECORD, 0, 0x10).unwrap();
        q.post(0, 20, CB_RECORD, 0, 0x20).unwrap();
        assert_eq!(q.pending(), 3);
        assert_eq!(q.next(), 10);
        assert_eq!(run_due(&mut q, 25, |_, e| log.push(e.arg)), 2);
        assert_eq!(log, [0x10, 0x20]);
        assert_eq!(q.pending(), 1);

        // THE determinism property: equal deadlines fire in POST order
        let mut q = EventQueue::new();
        q.register(CB_RECORD, "record").unwrap();
        for i in 0..5 {
            q.post(0, 100, CB_RECORD, 0, i).unwrap();
        }
        let mut log = Vec::new();
        assert_eq!(run_due(&mut q, 100, |_, e| log.push(e.arg)), 5);
        assert_eq!(log, [0, 1, 2, 3, 4]);

        // cancel is keyed on (id, ctx_id) and leaves the rest ordered
        let mut q = EventQueue::new();
        q.register(CB_RECORD, "record").unwrap();
        q.post(0, 10, CB_RECORD, 7, 0xA).unwrap();
        q.post(0, 20, CB_RECORD, 9, 0xB).unwrap();
        q.post(0, 30, CB_RECORD, 7, 0xC).unwrap();
        assert_eq!(q.cancel(CB_RECORD, 7), 2);
        assert_eq!(q.pending(), 1);
        let mut log = Vec::new();
        assert_eq!(run_due(&mut q, 100, |_, e| log.push(e.arg)), 1);
        assert_eq!(log, [0xB]);

        // a callback posting FORWARD does not fire in the same drain
        let mut q = EventQueue::new();
        q.register(CB_REPOST, "repost").unwrap();
        q.post(0, 10, CB_REPOST, 0, 1).unwrap();
        let mut log = Vec::new();
        let fired = run_due(&mut q, 10, |q, e| {
            log.push(e.arg);
            if e.arg < 3 {
                let _ = q.post(10, 10, CB_REPOST, e.ctx_id, e.arg + 1);
            }
        });
        assert_eq!(fired, 1);
        assert_eq!(log.len(), 1);
        assert_eq!(q.pending(), 1);
        assert_eq!(q.next(), 20);

        // a full queue reports; it never silently drops a timer
        let mut q = EventQueue::new();
        q.register(CB_RECORD, "record").unwrap();
        let mut last = Ok(());
        for i in 0..(SCHED_CAP as u32 + 4) {
            let r = q.post(0, u64::from(1000 - i), CB_RECORD, 0, i);
            if r.is_err() {
                last = r;
                break;
            }
        }
        assert_eq!(last, Err(SchedError::Nomem));
        assert_eq!(q.pending(), SCHED_CAP as u32);
        // and what it holds is sorted: descending posts reversed
        let d: Vec<u64> = q.events().iter().map(|e| e.deadline).collect();
        assert!(d.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn deadlines_wrap_at_2_pow_64() {
        let mut q = EventQueue::new();
        q.register(CB_RECORD, "record").unwrap();
        q.post(u64::MAX - 1, 3, CB_RECORD, 0, 0).unwrap();
        assert_eq!(q.next(), 1, "the u64 sum wraps; the event is due at once");
        assert!(q.register(CallbackId(64), "x").is_err());
        assert!(!q.is_registered(CallbackId(64)));
        assert!(!q.is_registered(CallbackId::NONE));
        assert_eq!(q.handler(CB_RECORD), Some("record"));
    }
}
