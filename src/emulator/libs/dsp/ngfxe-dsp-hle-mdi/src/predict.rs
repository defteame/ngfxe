// SPDX-License-Identifier: MPL-2.0

//! The HLE as `Shadow`'s **predictor**: this crate's [`HleDsp`] beside the DSP's own code, fed what the MDI tap saw
//! that code take, its answers handed to `ngfxe-dsp`'s comparator; nothing of it reaches the machine. Its sinks, each a
//! private stand-in for a port the machine's HLE reaches:
//!
//! - **its mailbox**: a private API RAM and window (`ngfxe_mdi::Window` over 2 KiB). An m2d record the tap saw the DSP
//!   take is written into the private m2d ring at the tick of the take ([`Predictor::feed`]); what the model posts to
//!   its private d2m ring is handed over at the tick it posted it, its predicted tick (below). No interrupt is raised
//!   (the window's `raise_irqs` is off) and the machine's API RAM is never read or written;
//! - **the tap's wipes** ([`Predictor::wipe`]): the MCU's reset of a ring (`hw_mdi_reset` zeroes all four cursors) zeroes
//!   the private ring's cursors, so the model's "its d2m head reset" re-announcement follows as in HLE mode;
//! - **its sleep controller** ([`PrivateSleep`]): the model's RET writes go to a private comparator on the CTSI's
//!   closed-form sleep counter, free-running from power-on at the CTSI's edge ratio as HLE mode's CTSI counts it, which
//!   calls the model's `regevent` when the counter reaches the model's RET. The machine's CTSI would never wake the
//!   model: in LLE mode it carries the DSP's RET and its SCC restarts at each of the DSP's own registered events, and
//!   `HleDsp::regevent` takes only its own RET;
//! - **DSPMIF's writes** reach it through the node's hook as in HLE mode (its ports private: no mixer, no network
//!   clock), and the UPP's reset and power-off through [`Predictor::reset`] and [`Predictor::silence`];
//! - **what it reads**, without side effects: the system-select latch's value, the shared bank through a peek of the
//!   MCU's view, the microphone's samples; no radio, no mixer (its voices are silent), no UEM burst port.
//!
//! **Its time** is its own, never the machine's due: [`Predictor::advance`] (at every device phase and tap bracket of
//! the node) ticks the model at each tick it asks for, in order (its outbox's due ticks, its frame boundaries, its
//! boot), and delivers each registered event at its arrival. So its posts carry their predicted ticks however seldom it
//! is advanced, and its due time enters neither the quiet window nor the sleep bound (a `shadow` run's machine is the
//! `lle` run's). The system-select latch it reads at a catch-up tick is the value the last advance saw, the new one
//! only at the tick it is advanced to: the node advances it at every device phase, and every write of the latch is
//! followed by one in the same step (the write touches the CTSI).
//!
//! **Not state**: a `Shadow` session's snapshot holds the LLE machine; the predictor cannot be re-derived from it, so a
//! load into `Shadow` is refused.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::marker::PhantomData;

use mdi::transcript::Dir;
use ngfxe_dsp::DspPorts;
use ngfxe_dsp::WindowPort;
use ngfxe_dsp::ports::{Arrivals, McuPeek, MicPort, NoPort, SccRead, SleepPort, Wiring};
use ngfxe_emu_core::{CeilEdgeSchedule, Effects};
use ngfxe_mdi::{self as mdi, Consumed, Produced, Window};

use crate::hle::{HleDsp, SCC_MASK};

/// One lap of SCC (its 20 bits, `SCC_MASK`).
const LAP: u64 = SCC_MASK as u64 + 1;

/// The model's private sleep controller: SCC free-running from tick 0 at the edge ratio (input edge `e` at
/// `edge_at(e)`, the closed form of `ngfxe_emu_core::CeilEdgeSchedule`), RET as the model writes it, and the registered
/// event when SCC steps onto RET (a RET equal to SCC is a lap away).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PrivateSleep {
    sched: Option<CeilEdgeSchedule>,
    ret: u32,
    /// The edge of the next arrival at RET, once RET is written.
    next: Option<u64>,
    /// RET writes.
    pub writes: u64,
    /// Arrivals delivered (by a sync inside a read or write, or by the predictor's own delivery).
    pub arrivals: u64,
}

impl PrivateSleep {
    /// A controller counting `clk_in` edges a second of a `clk_m` machine clock; `None` for no controller (a zero).
    #[must_use]
    pub fn new(clk_m: u64, clk_in: u32) -> PrivateSleep {
        let sched = match (
            core::num::NonZeroU64::new(clk_m),
            core::num::NonZeroU64::new(u64::from(clk_in)),
        ) {
            (Some(clk_m), Some(clk_in)) => Some(CeilEdgeSchedule { t0: 0, clk_m, clk_in }),
            _ => None,
        };
        PrivateSleep {
            sched,
            ret: 0,
            next: None,
            writes: 0,
            arrivals: 0,
        }
    }

    /// SCC at `now`.
    #[must_use]
    pub fn scc(&self, now: u64) -> u32 {
        self.sched.map_or(0, |s| (s.edges_by(now) & u64::from(SCC_MASK)) as u32)
    }

    /// The tick of the next arrival at RET, `u64::MAX` for none.
    #[must_use]
    pub fn next_arrival(&self) -> u64 {
        match (self.sched, self.next) {
            (Some(s), Some(e)) => s.edge_at(e),
            _ => u64::MAX,
        }
    }

    /// The arrivals at or before `now` not yet delivered, delivered now.
    fn sync(&mut self, now: u64) -> Arrivals {
        let mut n = 0u32;
        while self.next_arrival() <= now {
            n += 1;
            self.next = self.next.and_then(|e| e.checked_add(LAP));
        }
        self.arrivals += u64::from(n);
        Arrivals {
            count: n,
            ret: self.ret,
        }
    }

    /// The next arrival, delivered by the predictor at its tick: its RET.
    fn arrive(&mut self) -> u32 {
        self.next = self.next.and_then(|e| e.checked_add(LAP));
        self.arrivals += 1;
        self.ret
    }

    /// Forgets RET (the UPP's reset).
    fn reset(&mut self) {
        self.ret = 0;
        self.next = None;
    }
}

impl SleepPort for PrivateSleep {
    fn read_scc(&mut self, now: u64, _: &mut Effects) -> SccRead {
        let arrivals = self.sync(now);
        SccRead {
            scc: self.scc(now),
            arrivals,
        }
    }

    fn write_ret(&mut self, now: u64, _: &mut Effects, ret: u32) -> Arrivals {
        let arrivals = self.sync(now);
        let Some(s) = self.sched else { return arrivals };
        self.ret = ret & SCC_MASK;
        self.writes += 1;
        let e = s.edges_by(now);
        let to = (u64::from(self.ret).wrapping_sub(e + 1)) & u64::from(SCC_MASK);
        self.next = Some(e + 1 + to);
        arrivals
    }
}

/// The predictor's ports: its private mailbox and sleep controller, the node's peek of the MCU's view and microphone as
/// it lends them, nothing else.
struct PredWiring<'a, B: ?Sized, K: ?Sized>(PhantomData<&'a ()>, PhantomData<fn(&B)>, PhantomData<fn(&K)>);

impl<'a, B: McuPeek + ?Sized + 'a, K: MicPort + ?Sized + 'a> Wiring for PredWiring<'a, B, K> {
    type Mdi = WindowPort<'a>;
    type Sleep = PrivateSleep;
    type Air = NoPort;
    type Voices = NoPort;
    type Peek = B;
    type Mic = K;
}

/// What the predictor reads of the machine for one call.
pub struct Reads<'a, B: ?Sized, K: ?Sized> {
    /// CTSI's system-select latch, as it stands now.
    pub sssr: u16,
    /// A peek of the MCU's view (the shared bank's songs, the DSP image's audio tables in flash), when the node lends
    /// it.
    pub mcu_peek: Option<&'a B>,
    /// The microphone, when the node lends it.
    pub mic: Option<&'a K>,
}

/// The predictor's counts (not state: an instrument's).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PredictorCounts {
    /// m2d records fed.
    pub fed: u64,
    /// m2d records the private ring could not hold (the model had not taken the ones before).
    pub refused: u64,
    /// d2m records the model posted.
    pub posted: u64,
    /// Ring resets forwarded.
    pub wipes: u64,
    /// Ticks run.
    pub ticks: u64,
}

/// The HLE as a predictor.
pub struct Predictor {
    hle: Box<HleDsp>,
    win: Window,
    ram: Box<[u8]>,
    sleep: PrivateSleep,
    fx: Effects,
    /// Where it stands.
    t: u64,
    /// The latch as the last advance saw it.
    sssr: u16,
    /// The model asks for a tick at once with nothing it can do before this tick (not booted): its boot.
    wait_until: u64,
    /// Its counts.
    pub counts: PredictorCounts,
}

impl core::fmt::Debug for Predictor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Predictor")
            .field("t", &self.t)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

impl Predictor {
    /// A model on a machine of `machine_hz` whose CTSI counts the sleep clock at `sleep_ratio` (machine ticks, sleep
    /// clocks: `Ctsi::edge_ratio`), not released, standing at tick 0; silent, logging nothing.
    #[must_use]
    pub fn new(machine_hz: u64, sleep_ratio: (u64, u32)) -> Predictor {
        let mut hle = HleDsp::new(machine_hz);
        hle.attach_sleep(Some(sleep_ratio));
        hle.attach_audio(None);
        hle.set_log(false);
        let win = Window::new(mdi::MACHINE_MASK);
        let mut ram = alloc::vec![0u8; mdi::STORE_BYTES].into_boxed_slice();
        win.reset_cursors(&mut ram);
        Predictor {
            hle,
            win,
            ram,
            sleep: PrivateSleep::new(sleep_ratio.0, sleep_ratio.1),
            fx: Effects::default(),
            t: 0,
            sssr: 0,
            wait_until: 0,
            counts: PredictorCounts::default(),
        }
    }

    /// The model.
    #[must_use]
    pub fn hle(&self) -> &HleDsp {
        &self.hle
    }

    /// Its private sleep controller.
    #[must_use]
    pub const fn sleep(&self) -> &PrivateSleep {
        &self.sleep
    }

    /// Where it stands.
    #[must_use]
    pub const fn at(&self) -> u64 {
        self.t
    }

    /// What the model has decided and not yet posted, each with its predicted tick (`HleDsp::queued`).
    #[must_use]
    pub fn queued(&self) -> Vec<(u64, Vec<u8>)> {
        self.hle.queued().into_iter().map(|(t, b)| (t, b.to_vec())).collect()
    }

    /// The model's ports for one call, over its private sinks and `r`'s reads, with the latch `s`.
    fn ports<'p, B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        port: &'p mut WindowPort<'p>,
        sleep: &'p mut PrivateSleep,
        fx: &'p mut Effects,
        s: u16,
        r: &Reads<'p, B, K>,
    ) -> DspPorts<'p, PredWiring<'p, B, K>> {
        DspPorts {
            mdi: port,
            sys_select: Some(s),
            sleep: Some(sleep),
            air: None,
            voices: None,
            mcu_peek: r.mcu_peek,
            mic: r.mic,
            fx,
        }
    }

    /// The latch the model reads at its tick `t` of an advance to `to`: the last advance's before `to`, `now` at `to`.
    const fn latch_at(&self, t: u64, to: u64, now: u16) -> u16 {
        if t < to { self.sssr } else { now }
    }

    /// When the model asks to be ticked next (at or after where it stands), with the latch `s`.
    fn due(&mut self, s: u16) -> u64 {
        let port = WindowPort {
            win: &mut self.win,
            ram: &mut self.ram,
        };
        let d = self.hle.tick_due(&port, Some(s));
        if d <= self.t && self.wait_until > self.t {
            return self.wait_until;
        }
        d.max(self.t)
    }

    /// One tick of the model at `t` (where it stands), its posts to `sink` at `t`.
    fn tick<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        s: u16,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        let t = self.t;
        {
            let mut port = WindowPort {
                win: &mut self.win,
                ram: &mut self.ram,
            };
            let mut p = Self::ports(&mut port, &mut self.sleep, &mut self.fx, s, r);
            self.hle.tick(t, &mut p);
        }
        self.counts.ticks += 1;
        self.take_posts(t, sink);
        // the model prints nothing (its log is off); what a model queues on its effects is never the machine's
        self.fx.drain_diags(|_| {});
        // asking at once again with nothing it can do now: it waits for its boot, its own next due
        let again = {
            let port = WindowPort {
                win: &mut self.win,
                ram: &mut self.ram,
            };
            self.hle.tick_due(&port, Some(s))
        };
        self.wait_until = if again <= t && self.hle.next_due > t {
            self.hle.next_due
        } else if again <= t {
            u64::MAX
        } else {
            0
        };
    }

    /// Hands what the model posted to its private d2m ring to `sink`, at `t`, and frees the ring.
    fn take_posts(&mut self, t: u64, sink: &mut dyn FnMut(u64, &[u8])) {
        let mut buf = [0u8; mdi::RECORD_BYTES];
        let ring = self.win.d2m;
        while let Consumed::Taken { bytes, .. } = mdi::consume(&mut self.ram, mdi::MACHINE_MASK, &ring, &mut buf) {
            self.counts.posted += 1;
            sink(t, &buf[..bytes]);
        }
    }

    /// Brings the model to tick `to`: every tick it asks for up to it, in order, each registered event at its arrival
    /// (at one tick, the CTSI's event before the DSP's tick, as recorded), the latch `r.sssr` from `to` on; its posts
    /// to `sink` at their ticks. Never back.
    pub fn advance<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        to: u64,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        if to < self.t {
            return;
        }
        loop {
            let s = self.latch_at(self.t, to, r.sssr);
            let tick_at = self.due(s);
            let ret_at = self.sleep.next_arrival().max(self.t);
            let next = tick_at.min(ret_at);
            if next > to {
                if self.t < to {
                    // nothing due before `to` under the latch the last advance saw: `to` itself, under the latch now
                    self.t = to;
                    continue;
                }
                break;
            }
            self.t = next;
            if ret_at <= tick_at {
                let ret = self.sleep.arrive();
                self.hle.regevent(ret);
                continue;
            }
            let s = self.latch_at(self.t, to, r.sssr);
            self.tick(s, r, sink);
            if self.wait_until == u64::MAX {
                // it asks at once and can do nothing, and nothing of its own is due: it waits for an input
                self.t = to;
                break;
            }
        }
        self.t = to;
        self.sssr = r.sssr;
        if self.wait_until == u64::MAX {
            self.wait_until = 0;
        }
    }

    /// An m2d record the DSP took at tick `at` (the tap's): the model brought to `at`, the record written into its
    /// private m2d ring, the model ticked at `at` to take it.
    pub fn feed<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        at: u64,
        record: &[u8],
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        self.advance(at, r, sink);
        match mdi::produce(&mut self.ram, mdi::MACHINE_MASK, &self.win.m2d, record) {
            Produced::Sent { .. } => self.counts.fed += 1,
            Produced::Full | Produced::Oversize { .. } => self.counts.refused += 1,
        }
        self.wait_until = 0;
        self.advance(at, r, sink);
    }

    /// The MCU reset ring `dir` at tick `at` (the tap's wipe): the model brought to `at`, the private ring's cursors
    /// zeroed as `hw_mdi_reset` zeroes the machine's — the d2m head the model's own, whose move it answers with its
    /// announcement.
    pub fn wipe<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        dir: Dir,
        at: u64,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        self.advance(at, r, sink);
        let ring = match dir {
            Dir::M2d => self.win.m2d,
            Dir::D2m => self.win.d2m,
        };
        mdi::wr16(&mut self.ram, mdi::MACHINE_MASK, ring.head_addr, 0);
        mdi::wr16(&mut self.ram, mdi::MACHINE_MASK, ring.tail_addr, 0);
        self.counts.wipes += 1;
        self.wait_until = 0;
        self.advance(at, r, sink);
    }

    /// A DSPMIF write at tick `now` (the node's hook, the DSPMIF-hook back door, every port private): `0x0AA9` at
    /// `+0x02` releases the model, `+0x04` is the bank word.
    pub fn dspmif_write<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        off: u32,
        value: u32,
        now: u64,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        self.advance(now, r, sink);
        {
            let s = r.sssr;
            let mut port = WindowPort {
                win: &mut self.win,
                ram: &mut self.ram,
            };
            let mut p = Self::ports(&mut port, &mut self.sleep, &mut self.fx, s, r);
            let _ = self.hle.dspmif_write(off, value, now, &mut p);
        }
        self.wait_until = 0;
        self.advance(now, r, sink);
    }

    /// The UPP's reset at tick `now`: a fresh model, its wiring kept, its private rings and sleep controller cleared.
    pub fn reset<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        now: u64,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        self.advance(now, r, sink);
        {
            let mut port = WindowPort {
                win: &mut self.win,
                ram: &mut self.ram,
            };
            let mut p = Self::ports(&mut port, &mut self.sleep, &mut self.fx, r.sssr, r);
            self.hle.power_reset(now, &mut p);
        }
        self.win.reset_cursors(&mut self.ram);
        self.sleep.reset();
        self.wait_until = 0;
    }

    /// The power goes at tick `now`: what the model plays falls silent (it plays nothing: its voices are private).
    pub fn silence<B: McuPeek + ?Sized, K: MicPort + ?Sized>(
        &mut self,
        now: u64,
        r: &Reads<'_, B, K>,
        sink: &mut dyn FnMut(u64, &[u8]),
    ) {
        self.advance(now, r, sink);
        let mut port = WindowPort {
            win: &mut self.win,
            ram: &mut self.ram,
        };
        let mut p = Self::ports(&mut port, &mut self.sleep, &mut self.fx, r.sssr, r);
        self.hle.silence(now, &mut p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hle::SS_MDI_READY;
    use ngfxe_mdi::{dspmif, isi};

    type Log = Vec<(u64, Vec<u8>)>;

    const HZ: u64 = 26_000_000;
    const RATIO: (u64, u32) = (26_000_000, 32_768);

    fn reads(sssr: u16) -> Reads<'static, NoPort, NoPort> {
        Reads {
            sssr,
            mcu_peek: None,
            mic: None,
        }
    }

    /// A record from the MCU to the DSP.
    fn rec(res: u8, id: u8, sobj: u8, tid: u8, payload: &[u8]) -> Vec<u8> {
        let h = isi::Header {
            rdev: isi::DEV_DSP,
            sdev: 0x00,
            res,
            robj: 0x01,
            sobj,
            tid,
            id,
        };
        isi::record(&h, payload)
    }

    fn sink(log: &mut Log) -> impl FnMut(u64, &[u8]) + '_ {
        move |t, b| log.push((t, b.to_vec()))
    }

    /// Released, booted, told the rings are ready: the announcement at the tick the latch says so, however seldom the
    /// predictor is advanced; nothing before.
    #[test]
    fn the_announcement_comes_at_the_latch_whatever_the_advances() {
        for step in [1_000u64, 10_000_000] {
            let mut p = Predictor::new(HZ, RATIO);
            let mut log = Log::new();
            p.dspmif_write(
                dspmif::CTRL1,
                u32::from(dspmif::START),
                1_000,
                &reads(0),
                &mut sink(&mut log),
            );
            // the boot is 100 ms (2.6 M ticks) [S]; the rings ready at 50 M
            let mut t = 1_000;
            while t < 50_000_000 {
                t = (t + step).min(50_000_000);
                let s = if t >= 50_000_000 { SS_MDI_READY } else { 0 };
                p.advance(t, &reads(s), &mut sink(&mut log));
            }
            assert_eq!(log.len(), 1, "step {step}");
            assert_eq!(log[0].0, 50_000_000, "step {step}");
            assert_eq!((log[0].1[3], log[0].1[9]), (0xDA, 0x01));
            // later advances post nothing more
            p.advance(60_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
            assert_eq!(log.len(), 1);
        }
    }

    /// A record fed at the tick of the take is answered at the model's predicted tick: `F2/03` two seconds later (2¹⁶
    /// sleep clocks), `26,000,000` with the CTSI's exact ratio — the whole prediction handed over even when the run ends
    /// first ([`Predictor::queued`]).
    #[test]
    fn a_fed_request_is_answered_at_its_predicted_tick() {
        let mut p = Predictor::new(HZ, RATIO);
        let mut log = Log::new();
        p.dspmif_write(
            dspmif::CTRL1,
            u32::from(dspmif::START),
            0,
            &reads(SS_MDI_READY),
            &mut sink(&mut log),
        );
        p.advance(3_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
        assert_eq!(log.len(), 1, "the announcement");
        p.feed(
            10_000_000,
            &rec(0xF2, 0x03, 0x31, 0x01, &[0, 0]),
            &reads(SS_MDI_READY),
            &mut sink(&mut log),
        );
        assert_eq!(p.counts.fed, 1);
        assert_eq!(log.len(), 1, "not yet");
        let q = p.queued();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0, 10_000_000 + 52_000_000);
        assert_eq!(&q[0].1[10..], &[0x00, 0x01, 0x8C, 0xBA, 0x80], "status 0, 26,000,000");
        assert_eq!(
            (q[0].1[6], q[0].1[7], q[0].1[8]),
            (0x31, 0x01, 0x01),
            "to the asking object, the tid echoed"
        );
        p.advance(70_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
        assert_eq!(log.len(), 2);
        assert_eq!(
            (log[1].0, &log[1].1[10..]),
            (62_000_000, &[0x00, 0x01, 0x8C, 0xBA, 0x80][..])
        );
    }

    /// A wipe of the d2m ring after the announcement makes the model announce again (its "d2m head reset"), as the
    /// MCU's `hw_mdi_reset` does in HLE mode.
    #[test]
    fn a_forwarded_wipe_makes_the_model_announce_again() {
        let mut p = Predictor::new(HZ, RATIO);
        let mut log = Log::new();
        p.dspmif_write(
            dspmif::CTRL1,
            u32::from(dspmif::START),
            0,
            &reads(SS_MDI_READY),
            &mut sink(&mut log),
        );
        p.advance(3_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
        assert_eq!(log.len(), 1);
        p.wipe(Dir::D2m, 4_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
        assert_eq!(log.len(), 2);
        assert_eq!((log[1].0, log[1].1[3], log[1].1[9]), (4_000_000, 0xDA, 0x01));
        assert_eq!(p.hle().hellos, 2);
    }

    /// The private RET comparator: the model registers its wake-ups on its own sleep controller, and each arrival is
    /// delivered at its tick, so the model re-registers — nothing of it on the machine's CTSI.
    #[test]
    fn the_private_sleep_controller_delivers_the_models_own_events() {
        let mut p = Predictor::new(HZ, RATIO);
        let mut log = Log::new();
        p.dspmif_write(
            dspmif::CTRL1,
            u32::from(dspmif::START),
            0,
            &reads(SS_MDI_READY),
            &mut sink(&mut log),
        );
        // idle, nothing asked: a wake-up every 9 multiframes (2.12 s) [S]; 10 s of it
        p.advance(260_000_000, &reads(SS_MDI_READY), &mut sink(&mut log));
        let s = p.sleep();
        assert!(s.writes >= 4, "{}", s.writes);
        assert!(p.hle().n_ev_arrived >= 3 && p.hle().n_ev_arrived <= p.hle().n_ev_registered);
        assert_eq!(s.arrivals, p.hle().n_ev_arrived);
        // the closed form: SCC counts 32,768 a second from tick 0
        assert_eq!(s.scc(26_000_000), 32_768);
        assert_eq!(s.scc(2 * 26_000_000 * 16), (2 * 32_768 * 16) & 0xF_FFFF);
    }

    /// A RET equal to SCC arrives a lap later; one written ahead arrives at its edge.
    #[test]
    fn a_ret_arrives_when_scc_steps_onto_it() {
        let mut s = PrivateSleep::new(26_000_000, 32_768);
        let mut fx = Effects::default();
        let now = 26_000_000; // SCC 32,768
        let _ = s.write_ret(now, &mut fx, 32_768 + 10);
        let at = s.next_arrival();
        assert_eq!(s.scc(at), 32_768 + 10);
        assert_eq!(s.scc(at - 1), 32_768 + 9);
        let _ = s.write_ret(now, &mut fx, s.scc(now));
        assert_eq!(s.scc(s.next_arrival()), s.scc(now), "a lap later");
        assert!(s.next_arrival() > now + 30 * 26_000_000);
        // three laps on (32 s each): three arrivals found by the read's sync
        let later = s.next_arrival() + 2 * 32 * 26_000_000 + 26_000_000;
        assert_eq!(s.read_scc(later, &mut fx).arrivals.count, 3);
        assert_eq!(s.arrivals, 3);
    }
}
