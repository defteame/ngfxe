// SPDX-License-Identifier: MPL-2.0

//! The machine context: time and steps, the event queue and the [`Effects`] a device callback reaches, saved as the
//! `ctx` section.
//!
//! The interrupt fabric, the trace sink, the poll detector and the machine are the node's fields (split borrows, not
//! saved here); a drain hands its effects to the node's [`EffectSink`].

use crate::diag::{Diag, DiagEvent};
use crate::effects::{BusChange, Deferred, Effects};
use crate::net::NetId;
use crate::result::{FaultPolicy, ResultCode};
use crate::sched::{Event, EventQueue, RUN_DUE_CUT, SCHED_CAP};
use crate::visit::{Skip, Visit, Visitor};
use alloc::format;

/// The `ctx` section's version.
pub const CTX_STATE_VERSION: u32 = 2;
/// The context's section leaf.
pub const SECTION: crate::section::Leaf = crate::leaf!("ctx", CTX_STATE_VERSION);

/// Where drained effects go: the node's interrupt fabric and its views.
///
/// Raise and lower are **commands on the fabric's latch** (`docs/architecture/machine.md#effects`), applied every
/// time; the fabric applies each at once and enqueues nothing further.
pub trait EffectSink {
    /// Raise interrupt source `net`.
    fn raise(&mut self, net: NetId);
    /// Lower interrupt source `net`.
    fn lower(&mut self, net: NetId);
    /// A device changed a view (applied first in a drain, never counted).
    fn bus_change(&mut self, change: BusChange);
}

fn apply_irq<S: EffectSink + ?Sized>(sink: &mut S, cmd: Deferred) {
    match cmd {
        Deferred::Raise(net) => sink.raise(net),
        Deferred::Lower(net) => sink.lower(net),
        Deferred::Schedule { .. } => {}
    }
}

/// The machine context.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// The name every diagnostic carries (wiring).
    pub name: &'static str,
    /// Virtual time in the node's ticks (26 MHz ticks on a UPP node).
    pub now: u64,
    /// The executed-step count.
    pub steps: u64,
    /// The event queue.
    pub sched: EventQueue,
    /// What a device callback reaches, and the effects waiting to be applied.
    pub fx: Effects,
}

impl Ctx {
    /// A fresh context named `name`: time zero, an empty queue, the ABORT fault policy.
    #[must_use]
    pub fn new(name: &'static str) -> Ctx {
        Ctx {
            name,
            now: 0,
            steps: 0,
            sched: EventQueue::new(),
            fx: Effects::new(FaultPolicy::Abort),
        }
    }

    /// Clears deferred work, the callback flags and the abort latch; time, steps and the queue stay (the machine layer
    /// clears those on power-on).
    pub fn reset(&mut self) {
        self.fx.reset();
    }

    /// Runs `f` as a device callback outside the address map (the CBUS tick writing the UEM's registers): the context
    /// is marked touched, what `f` raises or posts is deferred and counted, and the outermost bracket drains into
    /// `sink` before returning. No space counter moves and no observer sees it.
    pub fn bracket<R, S: EffectSink + ?Sized>(
        &mut self,
        write: bool,
        sink: &mut S,
        f: impl FnOnce(&mut Effects) -> R,
    ) -> R {
        let cb = self.fx.enter_callback(write);
        let r = f(&mut self.fx);
        if self.fx.leave_callback(cb) {
            self.drain(sink);
        }
        r
    }

    /// Fires every event due at `now`, in `(deadline, seq)` order, handing each to `f` with the whole context; returns
    /// how many fired. A callback may post or cancel. One re-posted at or before its own deadline fires again, and the
    /// loop is cut with an invariant after [`RUN_DUE_CUT`] firings.
    pub fn run_due(&mut self, mut f: impl FnMut(&mut Ctx, Event)) -> u32 {
        let mut fired = 0u32;
        while let Some(e) = self.sched.pop_due(self.now) {
            f(self, e);
            fired += 1;
            if fired >= RUN_DUE_CUT {
                self.fx
                    .invariant("scheduler callback re-posted at or before its own deadline (loop cut)");
                break;
            }
        }
        fired
    }

    /// Applies every pending effect, in this order:
    ///
    /// 1. bus changes, in order (synchronous in effect, so first);
    /// 2. direct scheduler posts from inside a callback (as if posted at call time);
    /// 3. nets queued outside a callback, in order;
    /// 4. the deferred ring, FIFO, each counted in `n_defer_drained`: nets to the fabric, scheduler posts at `now`
    ///    with argument 0.
    ///
    /// A drain inside a callback is refused (a counted invariant); a re-entrant drain leaves the work to the outer
    /// one.
    pub fn drain<S: EffectSink + ?Sized>(&mut self, sink: &mut S) {
        if self.fx.in_callback() {
            self.fx
                .invariant("defer_drain() called from inside a device callback (not drained)");
            return;
        }
        if self.fx.draining {
            return;
        }
        self.fx.draining = true;
        for i in 0..self.fx.bus.len() {
            sink.bus_change(self.fx.bus[i]);
        }
        self.fx.bus.clear();
        for i in 0..self.fx.direct_posts.len() {
            let p = self.fx.direct_posts[i];
            let _ = self.sched.post(self.now, p.delta, p.cb, p.ctx_id, p.arg);
        }
        self.fx.direct_posts.clear();
        for i in 0..self.fx.direct_irqs.len() {
            apply_irq(sink, self.fx.direct_irqs[i]);
        }
        self.fx.direct_irqs.clear();
        while let Some(item) = self.fx.pop() {
            // n_defer_drained counts an item before it is applied
            self.fx.counters.n_defer_drained = self.fx.counters.n_defer_drained.wrapping_add(1);
            match item {
                Deferred::Raise(_) | Deferred::Lower(_) => apply_irq(sink, item),
                Deferred::Schedule { delta, cb, ctx_id } => {
                    // a refused post is dropped
                    let _ = self.sched.post(self.now, delta, cb, ctx_id, 0);
                }
            }
        }
        self.fx.draining = false;
    }

    /// Whether the context is at an instruction boundary, where it may be saved: not inside a callback, nothing
    /// deferred, no abort pending.
    ///
    /// # Errors
    ///
    /// Why it is not.
    pub fn at_boundary(&self) -> Result<(), &'static str> {
        if self.fx.in_callback() || self.fx.draining || self.fx.is_live() {
            return Err("not at an instruction boundary (a device callback or deferred actions are live)");
        }
        if self.fx.pending_abort().is_some() {
            return Err("an abort is pending");
        }
        Ok(())
    }

    /// Hands every pending diagnostic to `f`, stamped with this context's name and step count.
    pub fn drain_diags(&mut self, mut f: impl FnMut(DiagEvent)) {
        let (machine, step) = (self.name, self.steps);
        self.fx.drain_diags(|diag: Diag| f(DiagEvent { machine, step, diag }));
    }
}

/// The `ctx` section: time, steps, the fault policy as a build fact, the scheduler's `seq` and pending events by stable
/// id, and the counters. Saves only at an instruction boundary; a restored event naming an id this machine does not
/// register refuses the load.
impl Visit for Ctx {
    fn visit(&mut self, v: &mut dyn Visitor) {
        if !v.loading()
            && let Err(why) = self.at_boundary()
        {
            v.fail(ResultCode::ErrState, why.into());
            return;
        }
        v.skip(Skip::Wiring); // name
        v.field("ctx->now");
        v.u64(&mut self.now);
        v.field("ctx->steps");
        v.u64(&mut self.steps);
        v.skip(Skip::Wiring); // irq, trace, discovery, polldet, machine
        v.field("ctx->fault_policy");
        v.fact(u64::from(self.fx.fault_policy() as u8), "the fault policy");

        let q = &mut self.sched;
        v.field("q->seq");
        v.u64(&mut q.seq);
        let mut n = q.n;
        v.field("n");
        v.u32(&mut n);
        if v.loading() && v.ok() && n as usize > SCHED_CAP {
            let why = format!("{n} pending events; the scheduler holds {SCHED_CAP}");
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        let mut i = 0usize;
        while i < n as usize && v.ok() {
            let e = &mut q.ev[i];
            v.field("e->deadline");
            v.u64(&mut e.deadline);
            v.field("e->seq");
            v.u64(&mut e.seq);
            v.field("e->cb_id");
            v.u16(&mut e.cb.0);
            v.field("e->ctx_id");
            v.u16(&mut e.ctx_id);
            v.field("e->arg");
            v.u32(&mut e.arg);
            let cb = e.cb;
            if v.loading() && v.ok() && !q.is_registered(cb) {
                let why = format!(
                    "a pending event names callback id {}, which this machine does not register",
                    cb.0
                );
                v.fail(ResultCode::ErrMismatch, why);
                return;
            }
            i += 1;
        }
        v.skip(Skip::Unused); // q->ev past n
        v.skip(Skip::Wiring); // the callback table
        v.skip(Skip::Transient); // the abort latch, the callback flags, dev_touched, the ring
        if v.loading() && v.ok() {
            q.n = n;
            self.fx.reset();
        }
        let c = self.fx.counters_mut();
        v.field("ctx->n_defer_posted");
        v.u64(&mut c.n_defer_posted);
        v.field("ctx->n_defer_drained");
        v.u64(&mut c.n_defer_drained);
        v.field("ctx->n_unknown_reads");
        v.u64(&mut c.n_unknown_reads);
        v.field("ctx->n_unknown_writes");
        v.u64(&mut c.n_unknown_writes);
        v.field("ctx->n_ro_writes");
        v.u64(&mut c.n_ro_writes);
        v.field("ctx->n_wo_reads");
        v.u64(&mut c.n_wo_reads);
        v.field("ctx->n_reserved_access");
        v.u64(&mut c.n_reserved_access);
        v.field("ctx->n_invariant_fail");
        v.u64(&mut c.n_invariant_fail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sched::CallbackId;
    use alloc::vec::Vec;

    #[derive(Default)]
    struct Fabric {
        raised: Vec<u16>,
        lowered: Vec<u16>,
        changes: usize,
    }

    impl EffectSink for Fabric {
        fn raise(&mut self, net: NetId) {
            self.raised.push(net.0);
        }
        fn lower(&mut self, net: NetId) {
            self.lowered.push(net.0);
        }
        fn bus_change(&mut self, _: BusChange) {
            self.changes += 1;
        }
    }

    /// Outside a callback a raise acts at once, uncounted; inside one it is deferred, counted, and drained FIFO.
    #[test]
    fn raises_defer_inside_a_callback() {
        let mut ctx = Ctx::new("defer");
        let mut fab = Fabric::default();
        ctx.fx.raise(NetId(0x406));
        ctx.drain(&mut fab);
        assert_eq!(fab.raised, [0x406]);
        assert_eq!(ctx.fx.counters().n_defer_posted, 0);
        // a deferral outside a callback is refused
        assert!(ctx.fx.defer(Deferred::Raise(NetId(1))).is_err());

        // inside a callback, the same call queues instead
        fab.raised.clear();
        let cb = ctx.fx.enter_callback(false);
        ctx.fx.raise(NetId(0x405));
        ctx.fx.raise(NetId(0x406));
        assert!(
            fab.raised.is_empty(),
            "an IRQ reached the fabric from inside a device callback"
        );
        assert_eq!(ctx.fx.counters().n_defer_posted, 2);
        assert!(ctx.fx.leave_callback(cb));
        ctx.drain(&mut fab);
        assert_eq!(fab.raised, [0x405, 0x406], "FIFO, not LIFO");
        assert_eq!(ctx.fx.counters().n_defer_drained, 2);
        // draining an empty queue is a no-op, not a fault
        ctx.drain(&mut fab);
        assert_eq!(ctx.fx.counters().n_defer_drained, 2);
    }

    /// A drain from inside a callback is refused, and a callback re-posting at its own deadline is cut, once.
    #[test]
    fn invariants_refuse_and_cut() {
        let mut ctx = Ctx::new("invariants");
        let mut fab = Fabric::default();
        let cb = ctx.fx.enter_callback(false);
        ctx.drain(&mut fab);
        assert_eq!(ctx.fx.counters().n_invariant_fail, 1);
        let _ = ctx.fx.leave_callback(cb);

        const CB_SPIN: CallbackId = CallbackId(3);
        ctx.sched.register(CB_SPIN, "spin").unwrap();
        ctx.sched.post(ctx.now, 0, CB_SPIN, 0, 0).unwrap();
        let fired = ctx.run_due(|c, e| {
            let _ = c.sched.post(c.now, 0, e.cb, e.ctx_id, e.arg); // its own deadline
        });
        assert_eq!(fired, RUN_DUE_CUT);
        assert_eq!(ctx.fx.counters().n_invariant_fail, 2);
        let mut lines = Vec::new();
        ctx.drain_diags(|d| lines.push(alloc::format!("{d}")));
        assert_eq!(
            lines,
            [
                "INVARIANT invariants: defer_drain() called from inside a device callback (not drained) (step 0)",
                "INVARIANT invariants: scheduler callback re-posted at or before its own deadline (loop cut) (step 0)",
            ]
        );
    }

    #[test]
    fn deferred_schedule_posts_at_the_drain_with_arg_zero() {
        let mut ctx = Ctx::new("sched");
        let mut fab = Fabric::default();
        let id = CallbackId(0x11);
        ctx.sched.register(id, "wdog").unwrap();
        ctx.now = 100;
        let cb = ctx.fx.enter_callback(true);
        ctx.fx.defer_schedule(1_000_000_000_000, id, 7).unwrap();
        ctx.fx.post_direct(5, id, 8, 99);
        let _ = ctx.fx.leave_callback(cb);
        ctx.drain(&mut fab);
        let ev = ctx.sched.events();
        // the direct post goes first (as if posted at call time), the deferred one at the drain
        assert_eq!(ev.len(), 2);
        assert_eq!((ev[0].deadline, ev[0].ctx_id, ev[0].arg, ev[0].seq), (105, 8, 99, 0));
        assert_eq!(
            (ev[1].deadline, ev[1].ctx_id, ev[1].arg, ev[1].seq),
            (1_000_000_000_100, 7, 0, 1)
        );
        assert_eq!(ctx.fx.counters().n_defer_posted, 1, "the direct post is not counted");
        assert_eq!(ctx.fx.counters().n_defer_drained, 1);
    }

    /// A raise is a command: two raises of one source are two applications, and a lower after them clears.
    #[test]
    fn raise_and_lower_are_commands() {
        let mut ctx = Ctx::new("latch");
        let mut fab = Fabric::default();
        let cb = ctx.fx.enter_callback(true);
        ctx.fx.raise(NetId(0x405));
        ctx.fx.raise(NetId(0x405));
        ctx.fx.lower(NetId(0x400));
        let _ = ctx.fx.leave_callback(cb);
        ctx.drain(&mut fab);
        assert_eq!(fab.raised, [0x405, 0x405], "every repeat raise reaches the latch");
        assert_eq!(fab.lowered, [0x400]);
        assert_eq!(ctx.fx.counters().n_defer_posted, 3);
        assert_eq!(ctx.fx.counters().n_defer_drained, 3);
    }

    /// A tick opens a bracket (a serial bus writing its target): what the device raises or posts inside it is deferred
    /// and counted, the context is touched, and the tick's earlier raise reaches the fabric first.
    #[test]
    fn a_tick_can_open_a_bracket() {
        let mut ctx = Ctx::new("tick");
        let mut fab = Fabric::default();
        let wdog = CallbackId(0x11);
        ctx.sched.register(wdog, "pmic.wdog").unwrap();
        ctx.now = 1000;
        ctx.fx.raise(NetId(0x401)); // the tick's own raise: direct, uncounted
        let got = ctx.bracket(true, &mut fab, |fx| {
            fx.raise(NetId(0x400)); // the target's interrupt, from inside its register write
            fx.defer_schedule(u64::from(0x1234_5678u32), wdog, 0).unwrap(); // its watchdog post
            7
        });
        assert_eq!(got, 7);
        assert_eq!(
            fab.raised,
            [0x401, 0x400],
            "the tick's direct raise first, then the bracket's"
        );
        assert_eq!(
            (ctx.fx.counters().n_defer_posted, ctx.fx.counters().n_defer_drained),
            (2, 2)
        );
        assert!(ctx.fx.take_touched(), "a bracket ends the quiet window");
        assert_eq!(ctx.sched.events()[0].deadline, 1000 + 0x1234_5678);
        assert!(!ctx.fx.in_callback());
        assert!(ctx.at_boundary().is_ok());
    }
}
