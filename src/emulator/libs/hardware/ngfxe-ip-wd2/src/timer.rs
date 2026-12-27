// SPDX-License-Identifier: MPL-2.0

//! Timer0–Timer4, the PDA generation's general timers: five 24-bit counters from `0x0C3C0000` (`0x1C` bytes each,
//! `0x20` apart) on TIKU's die \[C:fw\]. They share the [`Counter`] model with RTC0/RTC1 ([`crate::rtc`]), configured
//! by its clock, its prescaler's width and its count's width ([`CounterConfig`]).
//!
//! The seven 32-bit registers are named \[C:fw: Nokia's register database, both TIKU devices; the same seven on the
//! RTCs\].
//!
//! The firmware \[C:fw: the 6230's 05.50\]:
//!
//! - Timer4 serves a queue of deadlines, not the operating system's tick (that is the CTSI's \[C:run\]). An entry is
//!   one-shot or periodic: the media player's clock is a 20 ms one \[C:fw: its callers at `0x13F1E0` and `0x13F25C`;
//!   C:run\]. The counter is armed with `MODE ← 1`, `PRESCALER ← 0`, `COUNT ← n` when the queue stops being empty and
//!   stopped with `MODE ← 0` when it empties. An earlier deadline reads `COUNT` as `r` and writes `DELTA ← n − r`; each
//!   expiry writes the next interval to `DELTA`.
//! - Timer0–3 and the RTCs go through the image's timer table (a number, the base, the count's mask, the largest
//!   prescaler, the clock). The prescaler is `⌊t / max⌋` when the wanted count is too large, and the count then
//!   `t / (p + 1)`. `MODE ← 1` runs and `0` stops; `COUNT` is read back for the time left.
//! - Timer4's handler (`0x5F4`) is registered on interrupt id `0x47E`, the IRQ controller's bank 0 bit 7, at the
//!   dispatcher's priority slot 58 \[C:fw: its own registration\]. The handler acknowledges nothing at the controller:
//!   at a zero it writes `DELTA` while its queue holds an entry, and when the queue empties it disables the source and
//!   stops the counter.
//! - The timer table gives each of the others its slot and its interrupt id: Timer0–3 slots 54–57 and ids `0x482` down
//!   to `0x47F`, bank 0 bits 3 to 6; the RTCs slots 59–60 and ids `0x4E5` and `0x4E4`, whose handler goes on at a third
//!   id, `0x4E3` \[C:fw\]. A timer is one-shot or periodic. Its handler (`0x25DC`) calls the timer's routine, writes the
//!   next count to `DELTA` and only then acknowledges; a routine that stops its timer leaves the request
//!   unacknowledged, and the next start writes `PRESCALER`, `COUNT` and `MODE` and enables the source \[C:fw\]. Timer0
//!   paces the accessory line's driver, Timer3 the USB cable's coming and going \[C:fw\].
//!
//! The model:
//!
//! - `MODE` bit 0 runs the counter \[C:fw: 1 and 0 are the only values written\]; its other bits are kept \[U\].
//! - `COUNT` counts down by one every `PRESCALER + 1` clock ticks \[D: the driver's division above\]. It is held in
//!   closed form (the count at an epoch and the epoch's master time), so a read while it runs costs no ticking. A write
//!   of `COUNT`, a write of `PRESCALER` while it runs, and a start restart the prescaler's phase at the access \[S\].
//! - `DELTA` adds to the count modulo the count's width, keeping the phase \[D: the tick's `DELTA ← n − r` after
//!   reading `r` makes the count `n`, and the interval it adds at each expiry keeps the schedule clear of the handler's
//!   latency\]. It reads 0.
//! - Reaching zero raises the counter's line, which stays high until the count is set again: a write of `COUNT` or
//!   `DELTA` lowers it \[D: Timer4's handler, which acknowledges nothing, re-arms with `DELTA`; a request latched until
//!   an acknowledge would take the core into the handler again at once, and a periodic entry would keep it there\]. A
//!   stop leaves the line as it is: the source is disabled first \[S\]. The block keeps no pending bit (`STATE` is
//!   never read) \[S\]. The count runs on, wrapping to `2^width − 1` \[D: an interval added at expiry keeps the
//!   schedule only if the count went on counting through the handler's latency; no code reads the count between the
//!   zero and the add, so the wrap is inferred\]. It raises at `1 → 0` \[S\], one count before the other choice,
//!   `0 → 2^width − 1`.
//! - `PRESCALER` keeps its low [`CounterConfig::prescaler_bits`] \[D: the timer table's largest prescaler, `0xFFF` for
//!   the timers, `0x3FF` for the RTCs\]. `ID`, `STATE` and `PERIOD`, which nothing reads or writes, are latches \[U\].
//!
//! Timer0–4 count at 20.583 MHz \[C:fw: the timer table's clock, 20.583334\], the 26 MHz reference × 19/24 \[D: the
//! same value to the float's precision\]: [`CLOCK_NUM`]`/`[`CLOCK_DEN`] Hz. The node gives the clock as a
//! [`ClockDomain`] of its master base ([`clock_on`]): 2,160/19 master ticks a count on the 2.34 GHz base.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Timer0's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_0000;
/// The timers' spacing: Timer `n` at `BASE + n × STRIDE` \[C:fw\].
pub const STRIDE: u32 = 0x20;
/// The timers \[C:fw\].
pub const TIMERS: usize = 5;
/// Timer4, which serves the operating system's deadlines \[C:fw\].
pub const TICK: usize = 4;
/// A counter's window in bytes: seven registers \[C:fw\].
pub const SPAN: u32 = 0x1C;

/// `ID` \[U: never reached\].
pub const ID: u32 = 0x00;
/// `MODE`: bit 0 runs the counter.
pub const MODE: u32 = 0x04;
/// `STATE` \[U: never reached\].
pub const STATE: u32 = 0x08;
/// `PRESCALER`: the count moves every `PRESCALER + 1` clock ticks.
pub const PRESCALER: u32 = 0x0C;
/// `COUNT`: the down-counter.
pub const COUNT: u32 = 0x10;
/// `DELTA`, write-only: added to the count.
pub const DELTA: u32 = 0x14;
/// `PERIOD` \[U: never reached\].
pub const PERIOD: u32 = 0x18;

/// `MODE`'s run bit \[C:fw\].
pub const RUN: u32 = 1;

/// The timers' count width in bits \[C:fw: the timer table's mask `0x00FFFFFF`\].
pub const WIDTH: u8 = 24;
/// The timers' prescaler width in bits \[C:fw: the timer table's largest prescaler `0xFFF`\].
pub const PRESCALER_BITS: u8 = 12;
/// The timers' clock, as the fraction `CLOCK_NUM / CLOCK_DEN` Hz: the 26 MHz reference × 19/24, 20,583,333⅓ Hz.
pub const CLOCK_NUM: u64 = 26_000_000 * 19;
/// Its denominator.
pub const CLOCK_DEN: u64 = 24;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The timers' section leaf (`tiku.timer4` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("timer", STATE_VERSION);

/// Timer `n`'s base.
#[must_use]
pub const fn base(n: usize) -> u32 {
    BASE + (n as u32) * STRIDE
}

/// The domain of a clock of `num / den` Hz on a master base of `master_hz`: `master_hz × den / num` master ticks a
/// clock tick. `None` for a zero or a product past `u64`.
#[must_use]
pub const fn domain(master_hz: u64, num: u64, den: u64) -> Option<ClockDomain> {
    match master_hz.checked_mul(den) {
        Some(m) => ClockDomain::new(m, num),
        None => None,
    }
}

/// The timers' clock on a master base of `master_hz`.
#[must_use]
pub const fn clock_on(master_hz: u64) -> Option<ClockDomain> {
    domain(master_hz, CLOCK_NUM, CLOCK_DEN)
}

/// A timer's configuration on a master base of `master_hz`, raising `irq` (none: the zeros are counted, not raised).
#[must_use]
pub const fn config(master_hz: u64, irq: Option<NetId>) -> Option<CounterConfig> {
    match clock_on(master_hz) {
        Some(clock) => Some(CounterConfig {
            clock,
            width: WIDTH,
            prescaler_bits: PRESCALER_BITS,
            irq,
        }),
        None => None,
    }
}

/// The mask of a field's low `n` bits, all 32 from `n` = 32 on: a count's and a prescaler's.
const fn low_bits(n: u8) -> u32 {
    if n >= 32 { u32::MAX } else { (1u32 << n) - 1 }
}

/// A counter's configuration: what differs between a timer and an RTC, and its interrupt's net.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CounterConfig {
    /// Its clock: one clock tick in master ticks.
    pub clock: ClockDomain,
    /// The count's width in bits, 1 to 32.
    pub width: u8,
    /// The prescaler's width in bits, 0 to 31.
    pub prescaler_bits: u8,
    /// The net its zero raises (the node's wiring).
    pub irq: Option<NetId>,
}

/// One counter: a timer or an RTC.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct Counter {
    /// The clock, master ticks a tick: its numerator.
    #[fact("the counter's clock: master ticks a tick, the numerator")]
    pub clock_num: u64,
    /// Its denominator.
    #[fact("the counter's clock: master ticks a tick, the denominator")]
    pub clock_den: u64,
    /// The count's width in bits.
    #[fact("the count's width in bits")]
    pub width: u8,
    /// The prescaler's width in bits.
    #[fact("the prescaler's width in bits")]
    pub prescaler_bits: u8,
    /// The clock as a domain (wiring: the facts above are its ratio).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// The net a zero raises (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `ID`'s latch.
    #[state]
    pub id: u32,
    /// `MODE`'s latch; bit 0 runs the counter.
    #[state]
    pub mode: u32,
    /// `STATE`'s latch.
    #[state]
    pub state: u32,
    /// `PRESCALER`, masked to its width.
    #[state]
    pub prescaler: u32,
    /// `PERIOD`'s latch.
    #[state]
    pub period: u32,
    /// The count at the epoch (stopped: the count).
    #[state]
    pub at_epoch: u32,
    /// The epoch: the master time the running count is reckoned from.
    #[state]
    pub epoch: u64,
    /// While running: the count since the epoch at which the count next reaches zero.
    #[state]
    pub next_zero: u64,
    /// Zeros reached since power-on; a late catch-up raises once for several.
    #[state]
    pub zeros: u64,
    /// Writes per register, indexed `off >> 2`, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; 7],
}

impl Counter {
    /// A counter configured by `c`: stopped, every latch zero.
    #[must_use]
    pub const fn new(c: CounterConfig) -> Counter {
        let (clock_num, clock_den) = c.clock.ratio();
        Counter {
            clock_num,
            clock_den,
            width: c.width,
            prescaler_bits: c.prescaler_bits,
            clock: c.clock,
            irq: c.irq,
            id: 0,
            mode: 0,
            state: 0,
            prescaler: 0,
            period: 0,
            at_epoch: 0,
            epoch: 0,
            next_zero: 0,
            zeros: 0,
            n_wr: [0; 7],
        }
    }

    /// The count's mask.
    #[must_use]
    pub const fn mask(&self) -> u32 {
        low_bits(self.width)
    }

    /// The count's modulus, `2^width`.
    const fn modulus(&self) -> u64 {
        (self.mask() as u64) + 1
    }

    /// Whether `MODE` runs the counter.
    #[must_use]
    pub const fn running(&self) -> bool {
        self.mode & RUN != 0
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

    /// The count at master time `t`.
    #[must_use]
    fn count_at(&self, t: Time) -> u32 {
        let k = self.counts_by(t) % self.modulus();
        ((u64::from(self.at_epoch) + self.modulus() - k) % self.modulus()) as u32
    }

    /// The master time the count next reaches zero; [`Time::NEVER`] stopped.
    #[must_use]
    fn zero_time(&self) -> Time {
        if !self.running() {
            return Time::NEVER;
        }
        match self.next_zero.checked_mul(self.per_count()) {
            Some(e) => self.clock.edge_time(Time(self.epoch), e),
            None => Time::NEVER,
        }
    }

    /// The count to the next zero from a count of `c`: `c`, or a whole turn from zero.
    const fn to_zero(&self, c: u32) -> u64 {
        if c == 0 { self.modulus() } else { c as u64 }
    }

    /// The count `c` at master time `t`, the prescaler's phase restarted there.
    fn rebase(&mut self, t: Time, c: u32) {
        self.at_epoch = c & self.mask();
        self.epoch = t.0;
        self.next_zero = self.to_zero(self.at_epoch);
    }

    /// Raises the zeros reached by master time `t`: one raise however many passed, each counted. A node advances the
    /// counter at each zero, so more than one passes only in a test that skips ahead.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.running() || self.zero_time() > t {
            return;
        }
        let k = self.counts_by(t);
        let turns = (k - self.next_zero) / self.modulus() + 1;
        self.zeros = self.zeros.wrapping_add(turns);
        self.next_zero += turns * self.modulus();
        if let Some(net) = self.irq {
            fx.raise(net);
        }
    }

    /// The register at `off` (word-aligned) as a debugger reads it at master time `t`.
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

    fn count_wr(&mut self, off: u32) {
        if let Some(n) = self.n_wr.get_mut((off >> 2) as usize) {
            *n = n.wrapping_add(1);
        }
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.value_at(a.off, a.time), a)
    }

    fn wr_id(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(ID);
        self.id = lanes::merge(self.id, a, v);
    }

    fn wr_mode(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.count_wr(MODE);
        self.catch_up(a.time, fx);
        let was = self.running();
        let count = self.count_at(a.time);
        self.mode = lanes::merge(self.mode, a, v);
        match (was, self.running()) {
            (false, true) => self.rebase(a.time, count),
            (true, false) => self.at_epoch = count,
            _ => {}
        }
    }

    fn wr_state(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(STATE);
        self.state = lanes::merge(self.state, a, v);
    }

    fn wr_prescaler(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.count_wr(PRESCALER);
        self.catch_up(a.time, fx);
        let count = self.count_at(a.time);
        self.prescaler = lanes::merge(self.prescaler, a, v) & low_bits(self.prescaler_bits);
        if self.running() {
            self.rebase(a.time, count);
        }
    }

    fn wr_count(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.count_wr(COUNT);
        self.catch_up(a.time, fx);
        let count = lanes::merge(self.count_at(a.time), a, v);
        if self.running() {
            self.rebase(a.time, count);
        } else {
            self.at_epoch = count & self.mask();
        }
        self.rearmed(fx);
    }

    fn wr_delta(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.count_wr(DELTA);
        self.catch_up(a.time, fx);
        let d = lanes::merge(0, a, v);
        let m = self.modulus();
        self.at_epoch = ((u64::from(self.at_epoch) + u64::from(d)) % m) as u32;
        if self.running() {
            // the phase kept: the next zero is the new count's distance on from now
            let k = self.counts_by(a.time);
            let now = self.count_at(a.time);
            self.next_zero = k + self.to_zero(now);
        }
        self.rearmed(fx);
    }

    /// The count set again (`COUNT`, `DELTA`): the line a zero raised falls.
    fn rearmed(&self, fx: &mut Effects) {
        if let Some(net) = self.irq {
            fx.lower(net);
        }
    }

    fn wr_period(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.count_wr(PERIOD);
        self.period = lanes::merge(self.period, a, v);
    }
}

regs! {
    /// The counter's registers at their offsets in Nokia's register database. A halfword access at `+2` finds no
    /// register and is counted as unknown.
    pub const REGS: RegTable<Counter> = "PDA counter" {
        0x00 ID        L0 off rw(Counter::rd, Counter::wr_id);
        0x04 MODE      L1 off rw(Counter::rd, Counter::wr_mode);
        0x08 STATE     L0 off rw(Counter::rd, Counter::wr_state);
        0x0C PRESCALER L1 off rw(Counter::rd, Counter::wr_prescaler);
        0x10 COUNT     L2 off rw(Counter::rd, Counter::wr_count);
        0x14 DELTA     L2 off w(Counter::wr_delta);
        0x18 PERIOD    L0 off rw(Counter::rd, Counter::wr_period);
    }
}

impl Device for Counter {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.counter",
        rung: Rung::L2,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    /// `COUNT` needs the time: [`Counter::value_at`] takes it.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        if off & !3 == COUNT {
            return None;
        }
        Some(lanes::peek(self.value_at(off, Time::ZERO), off, w))
    }

    /// Stopped, every latch zero \[S\]; the counters of zeros and writes survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.id = 0;
        self.mode = 0;
        self.state = 0;
        self.prescaler = 0;
        self.period = 0;
        self.at_epoch = 0;
        self.epoch = 0;
        self.next_zero = 0;
    }
}

impl Timed for Counter {
    fn next_due(&self) -> Time {
        self.zero_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
