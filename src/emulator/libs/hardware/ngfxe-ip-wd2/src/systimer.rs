// SPDX-License-Identifier: MPL-2.0

//! WD2's timers: six counters in its system page, from `+0xA00` (Timer0 at [`BASE`] on the 7610's die), `0x20` apart,
//! with the PDA generation's registers at their offsets (`ID`, `MODE`, `STATE`, `PRESCALER`, `COUNT`, `DELTA`,
//! `PERIOD`) and WD2's behaviour, which TIKU's timers ([`crate::timer`]) do not have \[C:fw: the 7610's 4.0421.4: its
//! kernel's timer helpers `0x5031C240`-`0x5031C33C` and their callers, its boot's power-on wait `0x3A04`-`0x3A8C` and
//! interrupt handler `0x3898`\]:
//!
//! - `MODE` 2 runs a counter and reloads it from `PERIOD` at each zero: the kernel's tick writes `MODE` 2, `PERIOD` and
//!   `COUNT` its tick, 482,421 counts. `MODE` 1 runs it once: the kernel's busy-wait writes `MODE` 1, then `COUNT`,
//!   then polls `STATE`. `MODE` 0 stops it. A mode with both bits set is taken as 2 \[S\].
//! - `STATE` is set to 1 at a zero, and a write stores its value: the tick's handler acknowledges with 0, the boot's
//!   power-on handler writes 1 for its wait to see, the kernel's software interrupt (Timer4) writes 1. A non-zero
//!   `STATE` is the counter's interrupt request, a level \[D: the kernel acknowledges its tick at `STATE` alone, never at
//!   the interrupt controller, and clears `STATE` before it enables the source\].
//! - The count is 32 bits wide \[D: the kernel loads `0x7FFFFFFF`, the boot 21,000,000\]. It moves down by one every
//!   `PRESCALER + 1` clock ticks, as on TIKU \[S: the software writes `PRESCALER` 0 only\]. `DELTA` adds to the count
//!   \[S: as on TIKU; no code reached writes it\]. A zero is the count's step from 1 to 0 \[S\]; a reload puts `PERIOD`
//!   there at once, so zeros come `PERIOD` counts apart \[S\], and a `PERIOD` of 0 stops the counter at its zero \[S\]. A
//!   single run stops at 0 and stays there, `MODE` 1 written again or not, its flag as it was, until `COUNT` is written
//!   \[S\]. The write raises nothing \[D: the busy-wait writes `MODE` 1 on a count of 0 and polls `STATE` without
//!   clearing it\]; that it starts no new turn is chosen, no phone was measured. The reason is what a new turn leads to
//!   \[C:fw\]: the helper that writes `MODE` writes it six times over (`0x5031C250`), and the cellular software's light
//!   sleep (flash `0xA392C`) calls it once `COUNT` holds the rest of the tick, which may be over between two of the
//!   six; the sleep takes the ticks slept from `COUNT`, and a count gone on past 0 tells of more ticks than were
//!   wanted, for which the kernel resets the chip. A phone whose `COUNT` moves on after `MODE` 1 is written on an ended
//!   run would show the choice wrong \[U\]. `COUNT` written 0 in a single run is its end, and its zero falls at once
//!   \[D: the kernel's tick queue starts Timer1, a single run, with `MODE` 1, `COUNT` `0x7FFFFFFF` and `STATE` 0, then
//!   writes `COUNT` the first link's counts (`0x5031A4D4`), 0 for a wait of 0 ms, which the cellular software's start
//!   asks (its call at `0x5289B2B8`), and spins until the zero's handler (`0x5031A3D8`) has run the link's callback
//!   (`0x503249A4`)\]. In `MODE` 2 a running count of 0 next reaches zero a whole turn later, as on TIKU \[S\]. A write
//!   to `COUNT`, `PRESCALER`, `DELTA`, `PERIOD` or `MODE` while it runs restarts the prescaler's phase \[S\].
//! - `ID` and `PERIOD` read back as written.
//! - The clock of Timer0 to Timer4: a quarter of the MCU's rate ([`clock_on`]) \[D: the 7610's 4.0421.4 kernel uses
//!   482,421 counts per 15,625 µs at 123.5 MHz and the 6600's 5.53.0 uses 406,250 at 104 MHz (flash `0x311020`)
//!   \[C:fw\]\]. Whether they follow changes to the MCU's clock is unknown \[U\].
//! - The clock of Timer5, the sleep timer: 32,768 Hz ([`SLEEP_HZ`]) \[D: the cellular software's deep sleep stops Timer0,
//!   writes Timer5 the wanted time at 512 counts for each 15,625 µs tick, Timer0's rest converted at 942 of its counts
//!   for one, and on waking takes the ticks slept from Timer5's count at 512 a tick, which the kernel adds to its time
//!   (flash `0xA35F8`); the same routine in the 6600's 5.53.0, whose MCU runs at 104 MHz, has 512 too, and 793 for the
//!   942 (its `0x92E18`) \[C:fw\]\]. No register that selects a timer's clock was found \[U\]. The sleep clock's phase
//!   at a start is the write's \[S\].
//!
//! Each counter is held in closed form (its count at an epoch and the epoch's master time, and the next zero not yet
//! raised), so a read while it runs costs no ticking. The node advances the block at each zero ([`Timed`]).

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Timer0's base on the 7610's die: the system page's `+0xA00` \[C:fw\].
pub const BASE: u32 = 0x0C12_0A00;
/// The counters' spacing \[C:fw\].
pub const STRIDE: u32 = 0x20;
/// The counters \[C:fw: the kernel's interrupt names, Timer0 to Timer5\].
pub const TIMERS: usize = 6;
/// Timer5, the sleep timer.
pub const SLEEP: usize = 5;
/// The sleep timer's clock in Hz.
pub const SLEEP_HZ: u64 = 32_768;
/// The block's window in bytes.
pub const SPAN: u32 = STRIDE * TIMERS as u32;

/// `ID`.
pub const ID: u32 = 0x00;
/// `MODE`: 0 stopped, 1 a single run, 2 runs reloaded from `PERIOD`.
pub const MODE: u32 = 0x04;
/// `STATE`: the zero's flag and the interrupt request.
pub const STATE: u32 = 0x08;
/// `PRESCALER`: the count moves every `PRESCALER + 1` clock ticks.
pub const PRESCALER: u32 = 0x0C;
/// `COUNT`: the down-counter.
pub const COUNT: u32 = 0x10;
/// `DELTA`, write-only: added to the count.
pub const DELTA: u32 = 0x14;
/// `PERIOD`: what a reload puts in the count.
pub const PERIOD: u32 = 0x18;

/// `MODE`'s single run.
pub const ONCE: u32 = 1;
/// `MODE`'s run reloaded from `PERIOD`.
pub const RELOAD: u32 = 2;

/// A count's turn: 32 bits.
const TURN: u64 = 1 << 32;
/// No zero due.
const NONE: u64 = u64::MAX;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The block's section leaf (`wd2.timers` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("timers", STATE_VERSION);

/// The clock of Timer0 to Timer4 on a master base of `master_hz`, at a quarter of the MCU's rate.
#[must_use]
pub const fn clock_on(master_hz: u64, mcu_hz: u64) -> Option<ClockDomain> {
    crate::timer::domain(master_hz, mcu_hz, 4)
}

/// The sleep timer's clock on a master base of `master_hz`.
#[must_use]
pub const fn sleep_clock_on(master_hz: u64) -> Option<ClockDomain> {
    crate::timer::domain(master_hz, SLEEP_HZ, 1)
}

/// The block's configuration: its clocks and each counter's interrupt net (none: its zeros are counted, not raised).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SysTimerConfig {
    /// One clock tick of Timer0 to Timer4 in master ticks.
    pub clock: ClockDomain,
    /// One of the sleep timer's.
    pub sleep: ClockDomain,
    /// Each counter's interrupt net, Timer0 first.
    pub irq: [Option<NetId>; TIMERS],
}

/// One counter.
#[derive(ngfxe_emu_state::Visit, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SysCounter {
    /// The clock as a domain (wiring: the block's facts give its ratio).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// The net its request drives (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `ID`'s latch.
    #[state]
    pub id: u32,
    /// `MODE` as written.
    #[state]
    pub mode: u32,
    /// `STATE`: non-zero, the request.
    #[state]
    pub state: u32,
    /// `PRESCALER` as written.
    #[state]
    pub prescaler: u32,
    /// `PERIOD` as written.
    #[state]
    pub period: u32,
    /// The count at the epoch (stopped: the count).
    #[state]
    pub at_epoch: u32,
    /// The epoch: the master time the running count is reckoned from.
    #[state]
    pub epoch: u64,
    /// While running: the counts since the epoch at which the next zero not yet raised falls; `u64::MAX` for none.
    #[state]
    pub next_zero: u64,
    /// Zeros reached since power-on.
    #[state]
    pub zeros: u64,
}

impl SysCounter {
    /// A counter on `clock` driving `irq`: stopped, every register zero.
    #[must_use]
    pub const fn new(clock: ClockDomain, irq: Option<NetId>) -> SysCounter {
        SysCounter {
            clock,
            irq,
            id: 0,
            mode: 0,
            state: 0,
            prescaler: 0,
            period: 0,
            at_epoch: 0,
            epoch: 0,
            next_zero: NONE,
            zeros: 0,
        }
    }

    /// Whether `MODE` runs it.
    #[must_use]
    pub const fn running(&self) -> bool {
        self.mode & (ONCE | RELOAD) != 0
    }

    /// Whether `MODE` runs it once.
    const fn once(&self) -> bool {
        self.mode & (ONCE | RELOAD) == ONCE
    }

    /// Whether a zero reloads it.
    const fn reloads(&self) -> bool {
        self.mode & RELOAD != 0 && self.period != 0
    }

    /// Clock ticks a count.
    const fn per_count(&self) -> u64 {
        self.prescaler as u64 + 1
    }

    /// Counts since the epoch by master time `t` (0 stopped).
    fn counts_by(&self, t: Time) -> u64 {
        if !self.running() {
            return 0;
        }
        self.clock.edges_by(Time(self.epoch), t) / self.per_count()
    }

    /// The counts from the epoch to the first zero: the count there; from 0 a whole turn, and none in a single run,
    /// which is at its end.
    const fn first_zero(&self) -> u64 {
        if self.at_epoch == 0 && !self.once() {
            TURN
        } else {
            self.at_epoch as u64
        }
    }

    /// The count at master time `t`.
    #[must_use]
    pub fn count_at(&self, t: Time) -> u32 {
        if !self.running() {
            return self.at_epoch;
        }
        let k = self.counts_by(t);
        let first = self.first_zero();
        if k < first {
            return ((u64::from(self.at_epoch) + TURN - k) % TURN) as u32;
        }
        if self.reloads() {
            let p = u64::from(self.period);
            return (p - (k - first) % p) as u32;
        }
        0
    }

    /// The master time of the next zero not yet raised; [`Time::NEVER`] for none.
    #[must_use]
    pub fn zero_time(&self) -> Time {
        if !self.running() || self.next_zero == NONE {
            return Time::NEVER;
        }
        match self.next_zero.checked_mul(self.per_count()) {
            Some(e) => self.clock.edge_time(Time(self.epoch), e),
            None => Time::NEVER,
        }
    }

    /// The count `c` at master time `t`, the prescaler's phase restarted there. A single run at 0 has no zero to come.
    fn rebase(&mut self, t: Time, c: u32) {
        self.at_epoch = c;
        self.epoch = t.0;
        self.next_zero = match self.first_zero() {
            0 => NONE,
            n => n,
        };
    }

    /// `STATE` set to `v`, its request raised or lowered as it becomes non-zero or zero.
    fn set_state(&mut self, v: u32, fx: &mut Effects) {
        let was = self.state != 0;
        self.state = v;
        match (was, v != 0, self.irq) {
            (false, true, Some(net)) => fx.raise(net),
            (true, false, Some(net)) => fx.lower(net),
            _ => {}
        }
    }

    /// The zeros reached by master time `t`: each counted, `STATE` set at the first (one raise however many passed: a
    /// node advances the block at each zero, so more than one passes only in a test that skips ahead).
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.running() || self.next_zero == NONE {
            return;
        }
        let k = self.counts_by(t);
        if k < self.next_zero {
            return;
        }
        let n = if self.reloads() {
            let p = u64::from(self.period);
            let n = (k - self.next_zero) / p + 1;
            self.next_zero += n * p;
            n
        } else {
            self.next_zero = NONE;
            1
        };
        self.zeros = self.zeros.wrapping_add(n);
        if self.state == 0 {
            self.set_state(1, fx);
        }
    }

    /// The register at `off` as a debugger reads it at master time `t`.
    #[must_use]
    pub fn value_at(&self, off: u32, t: Time) -> u32 {
        match off & !3 {
            ID => self.id,
            MODE => self.mode,
            STATE => self.state,
            PRESCALER => self.prescaler,
            COUNT => self.count_at(t),
            PERIOD => self.period,
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.value_at(a.off, a.time), a)
    }

    fn wr_id(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.id = lanes::merge(self.id, a, v);
    }

    fn wr_mode(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let was = self.running();
        let count = self.count_at(a.time);
        self.mode = lanes::merge(self.mode, a, v);
        if self.running() {
            self.rebase(a.time, count);
        } else if was {
            self.at_epoch = count;
            self.next_zero = NONE;
        }
    }

    fn wr_state(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let s = lanes::merge(self.state, a, v);
        self.set_state(s, fx);
    }

    fn wr_prescaler(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let count = self.count_at(a.time);
        self.prescaler = lanes::merge(self.prescaler, a, v);
        if self.running() {
            self.rebase(a.time, count);
        }
    }

    fn wr_count(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let count = lanes::merge(self.count_at(a.time), a, v);
        if self.running() {
            self.rebase(a.time, count);
            // a single run written 0 has reached its end: its zero at once
            if count == 0 && self.once() {
                self.next_zero = 0;
            }
        } else {
            self.at_epoch = count;
        }
    }

    fn wr_delta(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let count = self.count_at(a.time).wrapping_add(lanes::merge(0, a, v));
        if self.running() {
            self.rebase(a.time, count);
        } else {
            self.at_epoch = count;
        }
    }

    fn wr_period(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let count = self.count_at(a.time);
        self.period = lanes::merge(self.period, a, v);
        if self.running() {
            self.rebase(a.time, count);
        }
    }

    /// Stopped, every register zero, its request lowered \[S\]; its zeros' count survives.
    fn reset_with(&mut self, fx: &mut Effects) {
        self.set_state(0, fx);
        self.id = 0;
        self.mode = 0;
        self.prescaler = 0;
        self.period = 0;
        self.at_epoch = 0;
        self.epoch = 0;
        self.next_zero = NONE;
    }
}

regs! {
    /// A counter's registers at their offsets in it. A halfword access at `+2` finds no register and is counted as
    /// unknown.
    pub const REGS: RegTable<SysCounter> = "WD2 timer" {
        0x00 ID        L0 off rw(SysCounter::rd, SysCounter::wr_id);
        0x04 MODE      L1 off rw(SysCounter::rd, SysCounter::wr_mode);
        0x08 STATE     L1 off rw(SysCounter::rd, SysCounter::wr_state);
        0x0C PRESCALER L1 off rw(SysCounter::rd, SysCounter::wr_prescaler);
        0x10 COUNT     L1 off rw(SysCounter::rd, SysCounter::wr_count);
        0x14 DELTA     L0 off w(SysCounter::wr_delta);
        0x18 PERIOD    L1 off rw(SysCounter::rd, SysCounter::wr_period);
    }
}

/// The six counters, one window.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "t->")]
pub struct SysTimers {
    /// The clock of Timer0 to Timer4, master ticks a tick: its numerator.
    #[fact("the timers' clock: master ticks a tick, the numerator")]
    pub clock_num: u64,
    /// Its denominator.
    #[fact("the timers' clock: master ticks a tick, the denominator")]
    pub clock_den: u64,
    /// Timer0 to Timer5.
    #[state]
    pub t: [SysCounter; TIMERS],
}

impl SysTimers {
    /// The block as `c` configures it: every counter stopped.
    #[must_use]
    pub const fn new(c: &SysTimerConfig) -> SysTimers {
        let (clock_num, clock_den) = c.clock.ratio();
        let mut t = [SysCounter::new(c.clock, None); TIMERS];
        let mut k = 0;
        while k < TIMERS {
            t[k].irq = c.irq[k];
            if k == SLEEP {
                t[k].clock = c.sleep;
            }
            k += 1;
        }
        SysTimers {
            clock_num,
            clock_den,
            t,
        }
    }

    /// The word a read at `off` gives at master time `t` where the read moves nothing: `None` where a zero has come by
    /// then that is still to be raised, and where no register is read.
    #[must_use]
    pub fn quiet_word(&self, off: u32, t: Time) -> Option<u32> {
        let (n, off) = Self::split(off);
        let c = self.t.get(n)?;
        (matches!(off, ID | MODE | STATE | PRESCALER | COUNT | PERIOD) && t < c.zero_time()).then(|| c.value_at(off, t))
    }

    /// The counters whose `STATE` asks for an interrupt, a bit each, Timer0's lowest.
    #[must_use]
    pub fn asks(&self) -> u8 {
        self.t
            .iter()
            .enumerate()
            .fold(0, |bits, (k, c)| bits | u8::from(c.state != 0) << k)
    }

    /// The counter an offset falls in, and the offset in it.
    const fn split(off: u32) -> (usize, u32) {
        ((off / STRIDE) as usize, off % STRIDE)
    }
}

impl Device for SysTimers {
    // Its known-limitations row is `ngfxe-ip-wd2::timers`.
    const FIDELITY: Fidelity = Fidelity {
        device: "timers",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let (n, off) = Self::split(a.off);
        match self.t.get_mut(n) {
            Some(c) => REGS.read(c, &Access { off, ..*a }, fx),
            None => {
                fx.count_unknown(false);
                fx.fault_value(a.size())
            }
        }
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        let (n, off) = Self::split(a.off);
        match self.t.get_mut(n) {
            Some(c) => REGS.write(c, &Access { off, ..*a }, value, fx),
            None => fx.count_unknown(true),
        }
    }

    /// `COUNT` needs the time: [`SysCounter::value_at`] takes it.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        let (n, off) = Self::split(off);
        let c = self.t.get(n)?;
        if off & !3 == COUNT {
            return None;
        }
        Some(lanes::peek(c.value_at(off, Time::ZERO), off, w))
    }

    /// Every counter stopped, every register zero, the requests lowered.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        for c in &mut self.t {
            c.reset_with(&mut cx.fx);
        }
    }
}

impl Timed for SysTimers {
    fn next_due(&self) -> Time {
        self.t.iter().map(SysCounter::zero_time).min().unwrap_or(Time::NEVER)
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        for c in &mut self.t {
            c.catch_up(now, &mut cx.fx);
        }
    }
}
