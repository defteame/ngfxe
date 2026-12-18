// SPDX-License-Identifier: MPL-2.0

//! Effects: what a device may do to the rest of the machine, and when. The deferred-action rule
//! (`docs/architecture/machine.md#effects`) made structural.
//!
//! **The rule.** Inside a device callback (a bus read or write) a model may change its own state and *queue* work,
//! nothing more: it may not touch the address space, drive a bus, call another device, move an interrupt line or run
//! the scheduler. A device access gets only `&mut self` and `&mut Effects`, so the borrow checker proves it never
//! re-enters the machine.
//!
//! **Deferred and counted.** Raises, lowers and scheduler posts made inside a callback go on a 64-entry FIFO ring (63
//! usable), which [`Ctx::drain`](crate::Ctx::drain) applies after the access returns; [`Counters`] counts each post and
//! each applied item. A raise or lower into a full ring is dropped, uncounted. A scheduler item takes its deadline
//! (`now + delta`) and tie-break `seq` at the drain.
//!
//! **Raise and lower are commands, not levels.** The fabric ORs a pending bit on every raise and clears it on a lower.
//! Most sources are raised repeatedly and never lowered, so a sink that latched only rising levels would lose every
//! repeat: the sink applies every command.
//!
//! **Brackets** ([`Ctx::bracket`](crate::Ctx::bracket)) open for a CPU data access to a device, a DMA unit's access
//! from its tick, and the CBUS tick writing the UEM's registers. The rule holds inside each, even in the device phase.
//!
//! **Outside a callback** (ticks, scheduler callbacks, resets) code has the whole [`Ctx`](crate::Ctx) and acts at once,
//! uncounted. Its raises and lowers are applied right after the call, before the next model runs, or at the start of
//! the next drain, before any deferred item. Nothing observes the fabric in between, so the order is that of acting at
//! once.
//!
//! **Bus changes.** A model that changes its own region (the NOR flips its window between array and command kind)
//! posts a [`BusChange`]. The drain applies it before the ring, where the synchronous change would sit; nothing reads
//! the region in between.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::diag::Diag;
use crate::net::NetId;
use crate::result::{Abort, FaultPolicy, ResultCode};
use crate::sched::CallbackId;
use crate::trace::TraceRec;

/// The deferred-action ring's size; it holds `DEFER_CAP - 1` items (one slot stays empty).
pub const DEFER_CAP: usize = 64;

/// Broken invariants reported before only the count goes on.
pub const INVARIANT_PRINTS: u64 = 8;

/// One deferred action on the ring.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Deferred {
    /// Set the source's latch.
    Raise(NetId),
    /// Clear the source's latch.
    Lower(NetId),
    /// A scheduler post, made at the drain with the context's `now` and argument 0.
    Schedule {
        /// Ticks after `now`.
        delta: u64,
        /// Which callback.
        cb: CallbackId,
        /// Which instance.
        ctx_id: u16,
    },
}

const EMPTY: Deferred = Deferred::Lower(NetId(0));

/// A direct scheduler post from inside a callback (a fallback when a deferred post fails), posted at the drain before
/// the ring, in call order, where a post at call time would sit.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DirectPost {
    /// Ticks after `now`.
    pub delta: u64,
    /// Which callback.
    pub cb: CallbackId,
    /// Which instance.
    pub ctx_id: u16,
    /// The argument.
    pub arg: u32,
}

/// One view of a node (a master's address map): an index into the node's views.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct ViewId(pub u8);

/// One region of a view: an index into its region table (`0..32` on the UPP node).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct RegionId(pub u8);

/// One store of the node's store arena.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct StoreId(pub u16);

/// A region's kind as a number, with this build's kinds as constants. A newtype, not an enum: the `space` section saves
/// the byte and a load takes it unchecked, so any saved value round-trips.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RegionKind(pub u8);

impl RegionKind {
    /// Nothing decodes here.
    pub const UNMAPPED: RegionKind = RegionKind(0);
    /// RAM: its contents are the space's to save.
    pub const RAM: RegionKind = RegionKind(1);
    /// Read-only backing; a write is a fault, not a no-op.
    pub const ROM: RegionKind = RegionKind(2);
    /// Backing plus a command state machine on writes.
    pub const FLASH: RegionKind = RegionKind(3);
    /// No backing on reads: the device answers.
    pub const MMIO: RegionKind = RegionKind(4);
}

/// A change a device makes to a view. Each bumps the view's generation, so a cached fast path revalidates.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum BusChange {
    /// A region's kind: the NOR's FLASH↔MMIO flip.
    RegionKind {
        /// The view.
        view: ViewId,
        /// The region.
        region: RegionId,
        /// The new kind.
        kind: RegionKind,
    },
    /// A region's writability.
    RegionWritable {
        /// The view.
        view: ViewId,
        /// The region.
        region: RegionId,
        /// Writable or not.
        writable: bool,
    },
    /// A region's wait states (\[16/32-bit\]\[sequential/non-sequential\]).
    RegionWaitStates {
        /// The view.
        view: ViewId,
        /// The region.
        region: RegionId,
        /// The new wait states.
        ws: [[u8; 2]; 2],
    },
    /// A region's backing moves to `offset` of `store` (bank ownership moves).
    Remap {
        /// The view.
        view: ViewId,
        /// The region.
        region: RegionId,
        /// The store.
        store: StoreId,
        /// The offset in the store.
        offset: u32,
    },
}

/// Why a deferred post was refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum DeferError {
    /// Not inside a device callback: the caller must act directly ([`ResultCode::ErrState`]).
    NotInCallback,
    /// The ring is full ([`ResultCode::ErrNomem`]).
    Full,
}

impl DeferError {
    /// The result code.
    #[must_use]
    pub const fn code(self) -> ResultCode {
        match self {
            DeferError::NotInCallback => ResultCode::ErrState,
            DeferError::Full => ResultCode::ErrNomem,
        }
    }
}

/// The context's counters, each saved in the `ctx` section.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Counters {
    /// Deferred actions posted (inside callbacks).
    pub n_defer_posted: u64,
    /// Deferred actions drained.
    pub n_defer_drained: u64,
    /// Reads of an offset no register slot declares.
    pub n_unknown_reads: u64,
    /// Writes to an offset no register slot declares.
    pub n_unknown_writes: u64,
    /// Writes to a declared read-only register.
    pub n_ro_writes: u64,
    /// Reads of a declared write-only register.
    pub n_wo_reads: u64,
    /// Accesses to a hole the block map declares reserved.
    pub n_reserved_access: u64,
    /// Broken invariants of the machine's own rules.
    pub n_invariant_fail: u64,
}

/// The part of the machine context a device callback reaches, and the effects it queues.
#[derive(Clone, Debug)]
pub struct Effects {
    policy: FaultPolicy,
    abort: Option<Abort>,
    in_cb: bool,
    pub(crate) draining: bool,
    touched: bool,
    ring: Box<[Deferred; DEFER_CAP]>,
    head: u8,
    tail: u8,
    pub(crate) counters: Counters,
    pub(crate) direct_irqs: Vec<Deferred>,
    pub(crate) direct_posts: Vec<DirectPost>,
    pub(crate) bus: Vec<BusChange>,
    diags: Vec<Diag>,
    tracing: bool,
    trace: Vec<TraceRec>,
}

impl Default for Effects {
    fn default() -> Self {
        Effects::new(FaultPolicy::Abort)
    }
}

/// The bracket's token, from [`Effects::enter_callback`] back to [`Effects::leave_callback`].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[must_use = "give the token back to leave_callback"]
pub struct Callback {
    nested: bool,
}

impl Callback {
    /// Whether this callback is nested in another (a model re-entered the bus); the outer one drains.
    #[must_use]
    pub const fn nested(self) -> bool {
        self.nested
    }
}

/// What the effects held at a moment ([`Effects::mark`]): two equal marks, nothing queued between them.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct EffectsMark {
    tail: u8,
    irqs: usize,
    posts: usize,
    bus: usize,
}

impl Effects {
    /// Empty, outside any callback, under `policy`.
    #[must_use]
    pub fn new(policy: FaultPolicy) -> Effects {
        Effects {
            policy,
            abort: None,
            in_cb: false,
            draining: false,
            touched: false,
            ring: Box::new([EMPTY; DEFER_CAP]),
            head: 0,
            tail: 0,
            counters: Counters::default(),
            direct_irqs: Vec::new(),
            direct_posts: Vec::new(),
            bus: Vec::new(),
            diags: Vec::new(),
            tracing: false,
            trace: Vec::new(),
        }
    }

    // --- the policy and the abort latch -------------------------------------------------------------------------

    /// The fault policy for unmodelled accesses.
    #[must_use]
    pub const fn fault_policy(&self) -> FaultPolicy {
        self.policy
    }

    /// Sets the fault policy.
    pub fn set_fault_policy(&mut self, p: FaultPolicy) {
        self.policy = p;
    }

    /// What an unmodelled access of `size` bytes yields.
    #[must_use]
    pub const fn fault_value(&self, size: u8) -> u32 {
        self.policy.value(size)
    }

    /// Latches an abort (a register contract, or an unknown register under the ABORT policy); the first wins, and the
    /// processor consumes it at the next boundary.
    pub fn abort(&mut self, ab: Abort) {
        if self.abort.is_none() {
            self.abort = Some(ab);
        }
    }

    /// The latched abort.
    #[must_use]
    pub const fn pending_abort(&self) -> Option<&Abort> {
        self.abort.as_ref()
    }

    /// Takes the latched abort.
    pub fn take_abort(&mut self) -> Option<Abort> {
        self.abort.take()
    }

    // --- the bracket ---------------------------------------------------------------------------------------------

    /// Whether a device callback is running.
    #[must_use]
    pub const fn in_callback(&self) -> bool {
        self.in_cb
    }

    /// Opens a device callback: marks the context touched and defers from here on. A nested callback (a model
    /// re-entering the bus) is a counted invariant; the access still happens, and only the outermost drains. `write`
    /// picks the invariant's text.
    pub fn enter_callback(&mut self, write: bool) -> Callback {
        let nested = self.in_cb;
        if nested {
            self.invariant(if write {
                "nested device write -- a model re-entered the bus"
            } else {
                "nested device read -- a model re-entered the bus"
            });
        }
        self.in_cb = true;
        self.touched = true;
        Callback { nested }
    }

    /// Closes a device callback; `true` when it was the outermost, so the caller must drain now
    /// ([`Ctx::drain`](crate::Ctx::drain)).
    pub fn leave_callback(&mut self, cb: Callback) -> bool {
        self.in_cb = cb.nested;
        !cb.nested
    }

    // --- effects -------------------------------------------------------------------------------------------------

    /// Raises interrupt source `net` (a command on the fabric's latch). Inside a callback it is deferred and counted,
    /// or dropped uncounted when the ring is full; outside one it is queued for the context to apply at once.
    pub fn raise(&mut self, net: NetId) {
        self.irq(Deferred::Raise(net));
    }

    /// Lowers interrupt source `net`, as [`Effects::raise`].
    pub fn lower(&mut self, net: NetId) {
        self.irq(Deferred::Lower(net));
    }

    fn irq(&mut self, cmd: Deferred) {
        if self.in_cb {
            let _ = self.push(cmd);
        } else {
            self.direct_irqs.push(cmd);
        }
    }

    /// Defers a scheduler post from inside a callback; the drain posts it `delta` ticks after `now`, with argument 0.
    ///
    /// # Errors
    ///
    /// [`DeferError::NotInCallback`] outside a callback (act on [`Ctx::sched`](crate::Ctx) directly);
    /// [`DeferError::Full`] when the ring is full (the model decides: drop it, or fall back to
    /// [`Effects::post_direct`]).
    pub fn defer_schedule(&mut self, delta: u64, cb: CallbackId, ctx_id: u16) -> Result<(), DeferError> {
        if !self.in_cb {
            return Err(DeferError::NotInCallback);
        }
        self.push(Deferred::Schedule { delta, cb, ctx_id })
    }

    /// Posts to the scheduler from inside a callback, uncounted ([`DirectPost`]).
    pub fn post_direct(&mut self, delta: u64, cb: CallbackId, ctx_id: u16, arg: u32) {
        self.direct_posts.push(DirectPost { delta, cb, ctx_id, arg });
    }

    /// Changes a view (applied at the drain, first).
    pub fn bus_change(&mut self, change: BusChange) {
        self.bus.push(change);
    }

    /// Defers a raw item on the ring, counted.
    ///
    /// # Errors
    ///
    /// As [`Effects::defer_schedule`].
    pub fn defer(&mut self, item: Deferred) -> Result<(), DeferError> {
        if !self.in_cb {
            return Err(DeferError::NotInCallback);
        }
        self.push(item)
    }

    fn push(&mut self, item: Deferred) -> Result<(), DeferError> {
        let next = ((usize::from(self.tail) + 1) % DEFER_CAP) as u8;
        if next == self.head {
            return Err(DeferError::Full);
        }
        self.ring[usize::from(self.tail)] = item;
        self.tail = next;
        self.counters.n_defer_posted = self.counters.n_defer_posted.wrapping_add(1);
        Ok(())
    }

    pub(crate) fn pop(&mut self) -> Option<Deferred> {
        if self.head == self.tail {
            return None;
        }
        let it = self.ring[usize::from(self.head)];
        self.head = ((usize::from(self.head) + 1) % DEFER_CAP) as u8;
        Some(it)
    }

    /// Items on the ring, not yet drained.
    #[must_use]
    pub fn deferred(&self) -> usize {
        (usize::from(self.tail) + DEFER_CAP - usize::from(self.head)) % DEFER_CAP
    }

    /// What the effects hold so far: where the ring's tail is and how many direct nets, posts and view changes wait.
    /// Inside a callback, an access whose mark after it is the one before queued nothing: no net raised or lowered, no
    /// post, no view changed (lines printed and trace records are not effects here). A node's dispatch reads it to tell
    /// a quiet access from one that moved something.
    #[must_use]
    pub fn mark(&self) -> EffectsMark {
        EffectsMark {
            tail: self.tail,
            irqs: self.direct_irqs.len(),
            posts: self.direct_posts.len(),
            bus: self.bus.len(),
        }
    }

    /// Whether anything waits to be applied: the ring, direct nets and posts, or bus changes.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.head != self.tail || !self.direct_irqs.is_empty() || !self.direct_posts.is_empty() || !self.bus.is_empty()
    }

    // --- dev_touched ---------------------------------------------------------------------------------------------

    /// Something a tick may depend on changed outside the ticks (`dev_touched`): the quiet window ends.
    #[must_use]
    pub const fn touched(&self) -> bool {
        self.touched
    }

    /// Sets `dev_touched` (a write to a region that asks for it).
    pub fn touch(&mut self) {
        self.touched = true;
    }

    /// Reads and clears `dev_touched` (the quiet window).
    pub fn take_touched(&mut self) -> bool {
        core::mem::replace(&mut self.touched, false)
    }

    // --- counters and diagnostics --------------------------------------------------------------------------------

    /// The counters.
    #[must_use]
    pub const fn counters(&self) -> &Counters {
        &self.counters
    }

    /// The counters, mutable (a codec, a test).
    pub fn counters_mut(&mut self) -> &mut Counters {
        &mut self.counters
    }

    /// Counts an access to an undeclared register offset.
    pub fn count_unknown(&mut self, write: bool) {
        let c = if write {
            &mut self.counters.n_unknown_writes
        } else {
            &mut self.counters.n_unknown_reads
        };
        *c = c.wrapping_add(1);
    }

    /// Counts an access to a declared reserved hole.
    pub fn count_reserved(&mut self) {
        self.counters.n_reserved_access = self.counters.n_reserved_access.wrapping_add(1);
    }

    /// Counts a read of a declared write-only register.
    pub fn count_wo_read(&mut self) {
        self.counters.n_wo_reads = self.counters.n_wo_reads.wrapping_add(1);
    }

    /// Counts a write to a declared read-only register.
    pub fn count_ro_write(&mut self) {
        self.counters.n_ro_writes = self.counters.n_ro_writes.wrapping_add(1);
    }

    /// A broken invariant of the machine's own rules: counted always, reported the first [`INVARIANT_PRINTS`] times.
    pub fn invariant(&mut self, what: &'static str) {
        let n = self.counters.n_invariant_fail;
        self.counters.n_invariant_fail = n.wrapping_add(1);
        if n < INVARIANT_PRINTS {
            self.diags.push(Diag::Invariant { what });
        }
    }

    /// Reports a diagnostic (a stderr line, as data).
    pub fn diag(&mut self, d: Diag) {
        self.diags.push(d);
    }

    /// A line a model prints here, formatted from `args`. Allocates: such lines are rare (announcements, reports),
    /// never per access in the steady state.
    pub fn print(&mut self, stream: crate::diag::Stream, args: core::fmt::Arguments<'_>) {
        self.diags.push(Diag::Line {
            stream,
            text: alloc::fmt::format(args),
        });
    }

    /// Whether diagnostics wait to be taken.
    #[must_use]
    pub fn has_diags(&self) -> bool {
        !self.diags.is_empty()
    }

    /// Hands every pending diagnostic to `f`, oldest first, keeping the buffer's capacity.
    pub fn drain_diags(&mut self, mut f: impl FnMut(Diag)) {
        for d in self.diags.drain(..) {
            f(d);
        }
    }

    // --- the trace channel ---------------------------------------------------------------------------------------

    /// Whether the machine records the MMIO trace (`--trace`); producers check it before building a record.
    #[must_use]
    pub const fn tracing(&self) -> bool {
        self.tracing
    }

    /// Turns the trace channel on or off.
    pub fn set_tracing(&mut self, on: bool) {
        self.tracing = on;
    }

    /// Queues a trace record while tracing is on, else drops it.
    pub fn trace(&mut self, r: TraceRec) {
        if self.tracing {
            self.trace.push(r);
        }
    }

    /// Whether trace records wait to be taken.
    #[must_use]
    pub fn has_trace(&self) -> bool {
        !self.trace.is_empty()
    }

    /// Hands every queued trace record to `f`, oldest first, keeping the buffer's capacity.
    pub fn drain_trace(&mut self, mut f: impl FnMut(&TraceRec)) {
        for r in &self.trace {
            f(r);
        }
        self.trace.clear();
    }

    /// Clears the ring, the flags and the abort latch; the counters and the policy stay (the machine layer clears
    /// those on power-on).
    pub fn reset(&mut self) {
        self.head = 0;
        self.tail = 0;
        self.in_cb = false;
        self.draining = false;
        self.abort = None;
        self.direct_irqs.clear();
        self.direct_posts.clear();
        self.bus.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_holds_cap_minus_one_and_counts_each_post() {
        let mut fx = Effects::default();
        // outside a callback: nothing is counted, and a deferral is refused
        fx.raise(NetId(0x406));
        assert_eq!(fx.counters().n_defer_posted, 0);
        assert_eq!(fx.direct_irqs, [Deferred::Raise(NetId(0x406))]);
        assert_eq!(fx.defer_schedule(5, CallbackId(1), 0), Err(DeferError::NotInCallback));
        assert_eq!(DeferError::NotInCallback.code(), ResultCode::ErrState);

        let cb = fx.enter_callback(false);
        assert!(!cb.nested() && fx.in_callback() && fx.touched());
        let mut last = Ok(());
        for _ in 0..DEFER_CAP + 4 {
            let r = fx.defer(Deferred::Raise(NetId(1)));
            if r.is_err() {
                last = r;
                break;
            }
        }
        assert_eq!(
            last,
            Err(DeferError::Full),
            "overflow reports rather than corrupting the ring"
        );
        assert_eq!(fx.deferred(), DEFER_CAP - 1);
        assert_eq!(fx.counters().n_defer_posted, (DEFER_CAP - 1) as u64);
        // a raise on a full ring is dropped, uncounted (the Full refusal is ignored)
        fx.raise(NetId(2));
        assert_eq!(fx.counters().n_defer_posted, (DEFER_CAP - 1) as u64);
        assert!(fx.leave_callback(cb));
        let mut n = 0;
        while fx.pop().is_some() {
            n += 1;
        }
        assert_eq!(n, DEFER_CAP - 1);
    }

    #[test]
    fn nested_callbacks_are_counted_and_only_the_outer_drains() {
        let mut fx = Effects::default();
        let outer = fx.enter_callback(false);
        let inner = fx.enter_callback(true);
        assert!(inner.nested());
        assert_eq!(fx.counters().n_invariant_fail, 1);
        assert!(!fx.leave_callback(inner), "the inner one does not drain");
        assert!(fx.in_callback(), "the outer callback's flag is kept");
        assert!(fx.leave_callback(outer));
        let mut texts = Vec::new();
        fx.drain_diags(|d| texts.push(d));
        assert_eq!(
            texts,
            [Diag::Invariant {
                what: "nested device write -- a model re-entered the bus"
            }]
        );
    }

    #[test]
    fn a_mark_moves_with_every_effect_queued_and_not_with_a_line() {
        let mut fx = Effects::default();
        let cb = fx.enter_callback(true);
        let m = fx.mark();
        fx.print(crate::diag::Stream::Stderr, format_args!("a line"));
        fx.count_wo_read();
        assert_eq!(fx.mark(), m, "a line and a count queue nothing");
        fx.raise(NetId(3));
        assert_ne!(fx.mark(), m, "a raise");
        let m = fx.mark();
        let _ = fx.defer_schedule(5, CallbackId(1), 0);
        assert_ne!(fx.mark(), m, "a deferred post");
        let m = fx.mark();
        fx.post_direct(5, CallbackId(1), 0, 0);
        assert_ne!(fx.mark(), m, "a direct post");
        let m = fx.mark();
        fx.bus_change(BusChange::RegionWritable {
            view: ViewId(0),
            region: RegionId(0),
            writable: false,
        });
        assert_ne!(fx.mark(), m, "a view change");
        assert!(fx.leave_callback(cb));
    }

    #[test]
    fn invariants_print_eight_times_and_count_always() {
        let mut fx = Effects::default();
        for _ in 0..10 {
            fx.invariant("x");
        }
        assert_eq!(fx.counters().n_invariant_fail, 10);
        let mut n = 0;
        fx.drain_diags(|_| n += 1);
        assert_eq!(n, 8);
    }

    #[test]
    fn the_trace_channel_keeps_order_and_is_off_by_default() {
        let mut fx = Effects::default();
        let rec = |addr| TraceRec {
            addr,
            ..TraceRec::default()
        };
        fx.trace(rec(1));
        assert!(!fx.has_trace(), "off: dropped");
        fx.set_tracing(true);
        assert!(fx.tracing());
        let cb = fx.enter_callback(true);
        fx.trace(rec(2)); // a device's own record, from inside its callback
        assert!(fx.leave_callback(cb));
        fx.trace(rec(3));
        let mut got = Vec::new();
        fx.drain_trace(|r| got.push(r.addr));
        assert_eq!(got, [2, 3]);
        assert!(!fx.has_trace());
    }

    #[test]
    fn the_first_abort_wins() {
        let mut fx = Effects::default();
        fx.abort(Abort {
            addr: 1,
            ..Abort::default()
        });
        fx.abort(Abort {
            addr: 2,
            ..Abort::default()
        });
        assert_eq!(fx.pending_abort().map(|a| a.addr), Some(1));
        assert_eq!(fx.take_abort().map(|a| a.addr), Some(1));
        assert!(fx.pending_abort().is_none());
    }
}
