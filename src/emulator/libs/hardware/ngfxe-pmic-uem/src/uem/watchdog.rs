// SPDX-License-Identifier: MPL-2.0

//! The watchdog: its deadline, its wake-ups through the queue, its service.

use super::*;

impl Uem {
    /// Arranges a wake-up at the deadline from inside a device callback. A deferred post is the only legal exit and the
    /// queue has no cancel, so the posts accumulate (capped at [`WD_MAX_EVENTS`](crate::consts::WD_MAX_EVENTS)); each
    /// re-evaluates the deadline when it fires.
    ///
    /// Kept as recorded: the 64-bit delta is stored cut to 32 bits. A deadline more than 2^32 ticks ahead (over 165 s
    /// at 26 MHz, or 63 s past a 68 MHz clock) posts a wake-up that fires early and re-posts from outside the
    /// callback: never a late detection, always an extra event.
    pub(super) fn wd_schedule_deferred(&mut self, fx: &mut Effects, now: u64) {
        if self.wd_cb == CallbackId::NONE.0 || !self.wd_armed {
            return;
        }
        if self.wd_events >= WD_MAX_EVENTS {
            return;
        }
        let delta = self.wd_deadline.saturating_sub(now);
        let stored = u64::from(delta as u32);
        if fx.defer_schedule(stored, CallbackId(self.wd_cb), self.ctx_id).is_ok() {
            self.wd_events += 1;
            self.wd_event_deadline = now.wrapping_add(delta);
        }
    }

    /// As [`Uem::wd_schedule_deferred`], with the whole context. Outside a callback it collapses the queue to one event
    /// at the current deadline (a cancel, then a post), so a reload that shortens the deadline is never detected late.
    pub(super) fn wd_schedule(&mut self, cx: &mut Ctx) {
        if self.wd_cb == CallbackId::NONE.0 || !self.wd_armed {
            return;
        }
        let now = cx.now;
        if cx.fx.in_callback() {
            self.wd_schedule_deferred(&mut cx.fx, now);
            return;
        }
        let delta = self.wd_deadline.saturating_sub(now);
        if self.wd_events == 1 && self.wd_event_deadline == self.wd_deadline {
            return;
        }
        let cb = CallbackId(self.wd_cb);
        let _ = cx.sched.cancel(cb, self.ctx_id);
        self.wd_events = 0;
        if cx.sched.post(now, delta, cb, self.ctx_id, 0).is_ok() {
            self.wd_events = 1;
            self.wd_event_deadline = now.wrapping_add(delta);
        }
    }

    /// Evaluates the deadline; consumes no event.
    fn wd_check(&mut self, cx: &mut Ctx) {
        if !self.wd_armed {
            return;
        }
        if cx.now < self.wd_deadline {
            self.wd_schedule(cx);
            return;
        }
        self.n_wd_starvations = self.n_wd_starvations.wrapping_add(1);
        if self.destructive_watchdog {
            cx.fx.print(
                Stream::Stderr,
                format_args!(
                    "[uem] WDR starved: no reload within {} s -- power off",
                    self.wd_timeout_s
                ),
            );
            let now = cx.now;
            self.latch_power_off(&mut cx.fx, now, off_cause::WDR_STARVED);
            return;
        }
        cx.fx.print(
            Stream::Stderr,
            format_args!(
                "[uem] WDR starved: no reload within {} s -- power-off SUPPRESSED (destructive_watchdog is off)",
                self.wd_timeout_s
            ),
        );
        self.wd_deadline = cx
            .now
            .wrapping_add(u64::from(self.wd_timeout_s).wrapping_mul(self.ticks_per_second));
        self.wd_schedule(cx);
    }

    /// The watchdog's scheduler event: uncounts the dequeued event, then evaluates the deadline. Too early, it re-posts
    /// for the remainder; expired, it starves.
    pub fn wdog_service<P: UemPorts + ?Sized>(&mut self, cx: &mut Ctx, ports: &mut P) {
        if self.wd_events != 0 {
            self.wd_events -= 1;
        }
        self.wd_check(cx);
        self.flush(cx, ports);
    }

    /// Whether the watchdog is fed at `now`.
    #[must_use]
    pub const fn watchdog_satisfied(&self, now: u64) -> bool {
        !self.wd_armed || now < self.wd_deadline
    }
}
