// SPDX-License-Identifier: MPL-2.0

//! The radio's join in LLE mode: the timing engine's windows to MFI's receive side, transmit side and FSMs, the FSMs'
//! words to the board's RF die and their events to the CTSI, the DSP's serial frames to the RF die and the power chip,
//! and the samples the receiver hears. The DSP's layer 1 drives the 2G body's radio blocks through the UPP's registers,
//! so the blocks are the UPP's models (`ngfxe-ip-upp`) and the join runs them in the UPP node's and TIKU's order.
//! Addresses are the DSP program's on 4.0421.4.
//!
//! | Wire | From | To | Evidence |
//! |---|---|---|---|
//! | the receive window | the CTSI: `CTSIRTC` bit 0 and the RX strobe at `CTSIRTR` | MFI's receive side, its RX FSM | \[C:fw: the receiver's start writes `CTSIRTR` (`0x0459AC`) and sets the bit (`0x0459B2`); its end clears it (`0x0459BC`, `0x019D4C`)\] |
//! | a block of samples | MFI's receive side | vector 2 ([`crate::dsp::MFI_RX_VECTOR`]) | \[C:fw: the handler (`0x01977A`) reads 32 words of `MFIRXSR` an interrupt (`0x019813`)\] |
//! | the RX FSM's start | `MFIFSMCR` bit 10 | MFI's RX FSM | \[C:fw: the receiver's start loads the program (`0x01B8BA`), then sets the bit (`0x0463F7`)\] |
//! | an FSM's event | MFI's FSMs | the CTSI ([`wiring::MFI_RX_FSM`], [`wiring::MFI_TX_FSM`]), vector 7 | \[C:fw: the handler (`0x01A2C0`) reads the event's id in `MFIFSMIIDR` for each (`0x01A45A`, `0x01A503`)\] |
//! | the RF bus | SCU, and MFI's FSMs | the board's RF die | \[C:fw: the tune polls `SCUAR` bit 12 and sends the divider (`0x045B2C`)\] |
//! | a queued RF frame | SCU on a CTSI `SCSBFTCR` match | a Mjoelner on the RF bus | \[S: the UPP's serial path on the same RF die\] |
//! | DBUS | MFI's SIO-A | the power chip's DBUS target | \[C:fw: the receive event's handler reads it there (`0x01A58F`)\] |
//! | the transmit window | the CTSI: `CTSIRTC` bit 2 and the TX line | MFI's transmit side, its TX FSM | \[S: the UPP's\] |
//!
//! The join is the subsystems' (`ngfxe_subsys_radio`): the node lends it the MFI, the RF die, the noise floor and, with
//! a cell on the air, the cell's air, and hands it the world's network, the radio layer's port (`ngfxe_bts::Network`).
//! With a cell on the air the receiver hears it through the RF die's tune and gain, and a transmit window's samples go
//! to the network's receiver on the uplink of the channel the die transmits on. With none (`--net off`, the factory's
//! stages) the receiver hears the Lead3 subsystem's noise floor (`ngfxe_subsys_lead3::rx`) whatever the RF die is tuned
//! to, and a transmit window's samples go nowhere. The blocks come at the window's pace either way, and the DSP waits for
//! them: its band scan idles at each channel until the receive handler has taken nine blocks and measured it
//! (`0x046B27`, `0x019D46`), so a receiver that gives none holds the DSP, which then answers nobody \[C:fw\].

use core::fmt;

use ngfxe_bts::Network;
use ngfxe_emu_core::{Access, Effects};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::ctsi::{Ctsi, dsp, tdma};
use ngfxe_ip_upp::mfi::DbusTarget;
use ngfxe_ip_upp::mfi::fsm::{FsmFacts, RunEnd, RxPc, TxRun};
use ngfxe_ip_upp::scu::RfBusTarget;
use ngfxe_part_rf::RfDie;
use ngfxe_pmic_uem::dbus::Dbus;
use ngfxe_subsys_radio::{Events, Join};

use crate::devs::DspSide;
use crate::wiring;

/// The modem front end's sequencers on this die: the receive one's program counter a register, a run ended by the
/// control entry too, as on TIKU's \[C:fw: 4.0421.4's programs end their runs so\]; the transmit one runs its program
/// as the instructions its entries are, so a call's run passes the entries that the DSP leaves unwritten behind a jump
/// (`ngfxe_ip_upp::mfi::fsm`, "The TX program's instructions").
pub const MFI_FSM: FsmFacts = FsmFacts {
    rx_pc: RxPc::ProgramCounter,
    run_end: RunEnd::Control,
    tx_run: TxRun::Instructions,
};

/// The timing engine's outputs the join follows, as the CTSI stands after its tick.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
struct Windows {
    /// The receive window's enable: `CTSIRTC` bit 0.
    pub rx: bool,
    /// The RX strobes so far: one at each match of `CTSIRTR`.
    pub strobes: u32,
    /// The transmit window's enable: `CTSIRTC` bit 2.
    pub tx: bool,
    /// The TX line: on at `CTSITTR`, off at `CTSITSTR`.
    pub line: bool,
}

impl Windows {
    /// The outputs of `c`: none, every window closed, without its DSP half (no LLE mode).
    fn of(c: &Ctsi) -> Windows {
        let rtc = c.dsp_half().map_or(0, |h| h.rtc);
        let (lines, pulses) = c.tdma_outputs().unwrap_or_default();
        Windows {
            rx: rtc & dsp::RTC_RX != 0,
            strobes: pulses[usize::from(tdma::PULSE_RX)],
            tx: rtc & dsp::RTC_TX != 0,
            line: lines & (1 << tdma::LINE_TX) != 0,
        }
    }
}

/// SCU's RF-bus port: the board's RF die, or nothing.
struct RfPort<'a>(Option<&'a mut RfDie>);

impl RfBusTarget for RfPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.as_deref_mut().and_then(|h| h.transfer(addr, bits, data))
    }
}

/// MFI's DBUS port: the power chip's DBUS target.
struct DbusPort<'a>(&'a mut Dbus);

impl DbusTarget for DbusPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.transfer(addr, bits, data)
    }
}

impl DspSide {
    /// The radio's join over this side's parts (`ngfxe_subsys_radio`), the sequencers' events on the CTSI's sources.
    fn join(&mut self) -> Join<'_> {
        Join {
            mfi: &mut self.mfi,
            die: self.rf.as_mut(),
            floor: &mut self.air,
            cell: self.cell.as_deref_mut(),
            delay: self.rx_delay.as_deref_mut(),
            events: Events {
                rx: wiring::MFI_RX_FSM,
                tx: wiring::MFI_TX_FSM,
            },
        }
    }

    /// A queued register write goes out at the serial compare, before the DSP handler can load the next one.
    /// The join hears up to that instant with the old tune, just as for a direct SCU write.
    fn scheduled_rf(&mut self, ctsi: &mut Ctsi, now: u64, fx: &mut Effects) {
        if !self.rf.as_ref().is_some_and(RfDie::takes_scheduled) {
            return;
        }
        let matches = ctsi.take_scsb_matches();
        if matches == 0 {
            return;
        }
        let Some((addr, bits, data)) = self.scu.scheduled() else {
            return;
        };
        self.join().before_write(now, fx);
        if let Some(die) = &mut self.rf {
            for _ in 0..matches {
                die.scheduled(addr, bits, data);
            }
        }
    }

    /// The device phase's radio at node tick `now`, after the CTSI's tick, with the timing engine's outputs and the
    /// network: the TX FSM sees its line, the receive path its window, then the transmit path its own
    /// ([`Join::rx`], [`Join::tx`]). Returns whether a transmit window opened, for the power chip's burst sample.
    pub(crate) fn radio_tick(
        &mut self,
        ctsi: &mut Ctsi,
        now: u64,
        mut net: Option<&mut dyn Network>,
        fx: &mut Effects,
    ) -> bool {
        self.scheduled_rf(ctsi, now, fx);
        let w = Windows::of(ctsi);
        let mut j = self.join();
        j.tx_line(now, w.line);
        j.rx(now, w.rx, w.strobes, net.as_deref_mut(), fx);
        j.tx(now, w.line && w.tx, net, fx)
    }

    /// The radio's due, in node ticks (`ngfxe_subsys_radio::due`).
    #[must_use]
    pub(crate) fn radio_due(&self) -> u64 {
        ngfxe_subsys_radio::due(&self.mfi, self.cell.as_deref(), self.rx_delay.as_deref())
    }

    /// The DSP's store `a` to MFI: first what is due before it (the FSMs' entries, the samples heard and sent), then
    /// the store, a SIO-A frame reaching the power chip's DBUS target.
    pub(crate) fn mfi_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        let now = clock::ticks(a.time);
        let mut j = self.join();
        j.before_write(now, fx);
        j.tx_take(now.saturating_sub(1));
        self.mfi.write_bus(a, value, fx, &mut DbusPort(&mut self.dbus));
    }

    /// The DSP's store `a` to SCU: first what is due before it, then the store, an RF-bus frame reaching the board's RF
    /// die.
    pub(crate) fn scu_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.join().before_write(clock::ticks(a.time), fx);
        self.scu.write_bus(a, value, fx, &mut RfPort(self.rf.as_mut()));
    }

    /// The radio's report lines: MFI's receive side, FSMs and transmit side, the RF die, the power chip's DBUS target,
    /// the noise floor.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn radio_report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        self.mfi.rx.report(f)?;
        self.mfi.fsm.report(f)?;
        self.mfi.tx.report(f)?;
        self.coder.unit.report(f)?;
        match &self.rf {
            Some(h) => h.report(f)?,
            None => writeln!(f, "rf.helgo  no RF die fitted: the SCU's transfers go unanswered")?,
        }
        self.dbus.report(f)?;
        if let Some(d) = self.rx_delay.as_deref() {
            d.report(f)?;
        }
        match self.cell.as_deref() {
            Some(c) => c.report(f),
            None => self.air.report(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec::Vec;

    use ngfxe_emu_bus::Device;
    use ngfxe_emu_core::{AccessAttrs, AccessKind, AddrSpace, BusChange, Ctx, EffectSink, NetId, Origin, Width};
    use ngfxe_ip_upp::ctsi::dsp::{RTCCR, RTCSR};
    use ngfxe_ip_upp::ctsi::tdma::{FTCLR, RTR, TSTR, TTR};
    use ngfxe_ip_upp::mfi::fsm::{CR_RX_START, EVENT_END, FPRAR, FSMCR, RXPTR};
    use ngfxe_ip_upp::mfi::tx::TXSR;
    use ngfxe_ip_upp::mfi::{FIRST_SAMPLE, RXSR};

    use super::*;

    /// A received sample in node ticks: 24 clocks of the 13 MHz system clock.
    const SAMPLE: u64 = 48;

    /// The radio's blocks as the node builds them, with a unit's RF die, beside the CTSI with its DSP half.
    struct Rig {
        ctsi: Ctsi,
        l: DspSide,
        cx: Ctx,
        /// The FSMs' sources raised, in order.
        events: Vec<NetId>,
    }

    /// The lines a drain applies: the FSMs' kept.
    struct Events<'a>(&'a mut Vec<NetId>);

    impl EffectSink for Events<'_> {
        fn raise(&mut self, net: NetId) {
            if net == wiring::MFI_RX_FSM || net == wiring::MFI_TX_FSM {
                self.0.push(net);
            }
        }
        fn lower(&mut self, _: NetId) {}
        fn bus_change(&mut self, _: BusChange) {}
    }

    /// An access of the DSP's at `off` of a block, at node tick `now`.
    fn access(off: u32, kind: AccessKind, now: u64) -> Access {
        Access {
            master: crate::masters::DSP,
            space: AddrSpace::Io,
            off,
            width: Width::W16,
            kind,
            attrs: AccessAttrs::CPU,
            origin: Origin::default(),
            time: clock::time(now),
        }
    }

    impl Rig {
        fn new() -> Rig {
            Rig::with(ngfxe_part_rf::helgo::MODEL_KEY, None)
        }

        /// With the RF die `key` and a receive delay of `rx_delay` node ticks.
        fn with(key: &str, rx_delay: Option<u64>) -> Rig {
            let mut ctsi = Ctsi::build(&wiring::ctsi(crate::TIME_BASE.step_hz()), 0).expect("its clock");
            ctsi.attach_dsp_half(crate::masters::DSP);
            let layout = crate::mdi::layout(None, 0x1000).expect("the first layout");
            Rig {
                ctsi,
                l: DspSide::new(
                    crate::devs::RfChain {
                        die: RfDie::of(key, 4),
                        tx_lead: ngfxe_ip_upp::mfi::tx::FIRST_SAMPLE,
                        rx_delay,
                    },
                    None,
                    layout,
                    None,
                    ngfxe_ip_lead3::dma::LocalMap::High,
                ),
                cx: Ctx::new("radio"),
                events: Vec::new(),
            }
        }

        fn drain(&mut self) {
            self.cx.drain(&mut Events(&mut self.events));
        }

        /// The DSP's store to a register of the CTSI.
        fn ctsi_wr(&mut self, off: u32, v: u16) {
            let a = access(off, AccessKind::Write, self.cx.now);
            self.ctsi.write_with(&a, u32::from(v), &mut self.cx.fx, &mut ());
            self.drain();
        }

        /// The DSP's store to a register of MFI.
        fn mfi_wr(&mut self, off: u32, v: u16) {
            let a = access(off, AccessKind::Write, self.cx.now);
            self.l.mfi_write(&a, u32::from(v), &mut self.cx.fx);
            self.drain();
        }

        /// The DSP's read of a register of MFI.
        fn mfi_rd(&mut self, off: u32) -> u16 {
            let a = access(off, AccessKind::Read, self.cx.now);
            Device::read(&mut self.l.mfi, &a, &mut self.cx.fx) as u16
        }

        /// Loads `program` into the FSMs' memory from entry 0 as the DSP's loader does (`0x01B8BA`): an entry's number,
        /// then its low half, then its high.
        fn load(&mut self, program: &[u32]) {
            for (k, w) in (0u16..).zip(program) {
                self.mfi_wr(FPRAR, k);
                self.mfi_wr(RXPTR, *w as u16);
                self.mfi_wr(RXPTR, (w >> 16) as u16);
            }
        }

        /// The node's device phase at its tick: the CTSI, then the radio.
        fn phase(&mut self) {
            let now = self.cx.now;
            self.ctsi.tick(now, &mut self.cx.fx, &mut ());
            self.drain();
            self.l.radio_tick(&mut self.ctsi, now, None, &mut self.cx.fx);
            self.drain();
        }

        /// A phase now, as after a store, then one at each due up to node tick `until`, as the quiet window lets them
        /// come.
        fn run_to(&mut self, until: u64) {
            self.phase();
            while self.cx.now < until {
                let due = self.ctsi.tick_due().min(self.l.radio_due());
                self.cx.now = due.clamp(self.cx.now + 1, until);
                self.phase();
            }
        }

        /// Opens a receive window as the DSP's receiver start does: a frame of 5,000 quarter bits, the strobe at 200,
        /// the enable. Returns the strobe's node tick, where the window opened.
        fn receive(&mut self) -> u64 {
            self.ctsi_wr(FTCLR, 4_999);
            self.ctsi_wr(RTR, 200);
            self.ctsi_wr(RTCSR, dsp::RTC_RX);
            let windows = self.l.mfi.rx.windows;
            while self.l.mfi.rx.windows == windows {
                let due = self.ctsi.tick_due().min(self.l.radio_due());
                self.run_to(due);
                assert!(self.cx.now < 400_000, "the window opens within three frames");
            }
            self.l.mfi.rx.start
        }
    }

    /// An RF-bus write of `data` to the die's register `reg`, as an FSM entry.
    const fn rf(reg: u32, data: u32) -> u32 {
        (0b1_0001 << 27) | (reg << 21) | (data << 5) | 0x1E
    }

    /// A wait of `clocks` system clocks, as an FSM entry.
    const fn wait(clocks: u32) -> u32 {
        (clocks << 5) | 0x0B
    }

    /// An event with id `id`, as an FSM entry.
    const fn event(id: u32) -> u32 {
        (id << 21) | 0x07
    }

    /// The scheduled write reaches only the die which takes one. A Helgo keeps both its registers and the CTSI's
    /// count of unconsumed matches. A slot with the queued bit clear has no effect.
    #[test]
    fn a_serial_compare_delivers_only_a_queued_frame_to_a_scheduled_die() {
        use ngfxe_ip_upp::scu::{SCAR, SCAR_LEN_SHIFT, SCAR_QUEUED, SCLDR};
        use ngfxe_part_rf::{helgo, mjoelner};
        for (key, queued) in [
            (mjoelner::MODEL_KEY, true),
            (mjoelner::MODEL_KEY, false),
            (helgo::MODEL_KEY, true),
        ] {
            let mut r = Rig::new();
            r.l.rf = RfDie::of(key, 4);
            let before = r.l.rf.clone();
            let flag = if queued { SCAR_QUEUED } else { 0 };
            for (off, value) in [(SCLDR, 0x1234), (SCAR, (15 << SCAR_LEN_SHIFT) | flag | 8)] {
                r.l.scu_write(&access(off, AccessKind::Write, 0), value, &mut r.cx.fx);
            }
            r.ctsi_wr(FTCLR, 4_999);
            r.ctsi_wr(tdma::SCSBFTCR, 200);
            r.run_to(100);
            assert_eq!(r.l.rf, before, "the compare is still ahead");
            r.run_to(10_000);
            let die = r.l.rf.as_ref().unwrap();
            if let Some(m) = die.mjoelner() {
                assert_eq!(r.ctsi.take_scsb_matches(), 0);
                assert_eq!(m.n_scheduled, u64::from(queued));
                assert_eq!(m.reg(8), queued.then_some(0x1234));
                assert_eq!(die.section(), mjoelner::SECTION);
            } else {
                assert_eq!(r.ctsi.take_scsb_matches(), 1);
                assert_eq!(die.section(), helgo::SECTION);
                assert_eq!(r.l.rf, before);
            }
        }
    }

    /// A receive window opens at its strobe and gives a block of 16 samples at a time, each raising the request until
    /// the DSP reads a word; the enable's fall closes it, and no block follows.
    #[test]
    fn a_receive_window_paces_its_blocks() {
        let mut r = Rig::new();
        assert_eq!(r.l.radio_due(), u64::MAX, "nothing due with no window");
        let start = r.receive();
        assert_eq!(start, r.cx.now);
        let first = start + (FIRST_SAMPLE + 15) * SAMPLE;
        assert_eq!(r.l.radio_due(), first, "the first block's last sample");
        r.run_to(first - 1);
        assert!(!r.l.mfi.rx_request());
        r.run_to(first);
        assert!(r.l.mfi.rx_request());
        let words: Vec<u16> = (0..32).map(|_| r.mfi_rd(RXSR)).collect();
        assert!(words.iter().any(|w| *w != 0), "the noise floor's samples");
        assert!(!r.l.mfi.rx_request(), "taken");
        r.run_to(first + 16 * SAMPLE);
        assert_eq!((r.l.mfi.rx.n_requests, r.l.mfi.rx.n_overrun), (2, 0));
        r.ctsi_wr(RTCCR, dsp::RTC_RX);
        r.run_to(r.cx.now + 64 * SAMPLE);
        assert_eq!((r.l.mfi.rx.open, r.l.mfi.rx.n_blocks), (false, 2));
    }

    /// On a chain with a receive delay a block reaches the FIFO that much after its last sample, the window opening at
    /// its strobe as without one; a block still on its way at the window's close never comes.
    #[test]
    fn a_receive_delay_brings_each_block_later() {
        const DELAY: u64 = 2_496;
        let mut r = Rig::with(ngfxe_part_rf::mjoelner::MODEL_KEY, Some(DELAY));
        assert_eq!(r.l.radio_due(), u64::MAX, "nothing due with no window");
        let first = r.receive() + (FIRST_SAMPLE + 15) * SAMPLE;
        r.run_to(first);
        assert_eq!(
            (r.l.mfi.rx.n_blocks, r.l.mfi.rx_request()),
            (1, false),
            "heard, on its way"
        );
        r.run_to(first + DELAY - 1);
        assert!(!r.l.mfi.rx_request());
        r.run_to(first + DELAY);
        assert!(r.l.mfi.rx_request(), "delivered");
        assert_eq!(r.l.mfi.rx.n_requests, 1);
        r.ctsi_wr(RTCCR, dsp::RTC_RX);
        r.run_to(r.cx.now + 2 * DELAY);
        let d = r.l.rx_delay.as_deref().expect("its line");
        assert_eq!((d.n_delivered, d.n), (1, 0));
        assert_eq!(
            d.n_dropped + 1,
            r.l.mfi.rx.n_blocks,
            "the ones on their way at the close"
        );
        let mut lines = String::new();
        r.l.radio_report(&mut lines).expect("a string takes every line");
        assert!(lines.contains("mfi.delay the receive chain's delay: 2496"), "{lines}");
    }

    /// The RX FSM's words reach the RF die in their time, round an event that waits for the window's strobe; each event
    /// raises its source, and the last ends the run.
    #[test]
    fn the_receive_program_reaches_the_rf_die() {
        let mut r = Rig::new();
        r.load(&[
            rf(2, 0x6801),
            event(1),
            wait(1_000),
            rf(13, 0x8005),
            event(2) | EVENT_END,
        ]);
        r.mfi_wr(FSMCR, CR_RX_START);
        r.phase();
        let reg = |r: &Rig, n: u8| r.l.rf.as_ref().and_then(RfDie::helgo).and_then(|h| h.reg(n));
        assert_eq!((reg(&r, 2), reg(&r, 13)), (Some(0x6801), None));
        assert_eq!(r.events, [wiring::MFI_RX_FSM]);
        assert_eq!(r.l.radio_due(), u64::MAX, "waiting for the strobe");
        let start = r.receive();
        // a wait counts system clocks, two node ticks each
        r.run_to(start + 2 * 1_000 - 1);
        assert_eq!(reg(&r, 13), None);
        r.run_to(start + 2 * 1_000);
        assert_eq!(reg(&r, 13), Some(0x8005));
        assert_eq!(r.events, [wiring::MFI_RX_FSM; 2]);
        assert!(!r.l.mfi.fsm.rx_running(), "its last event ends the run");
    }

    /// A transmit window, open while the TX line is high and its enable set, takes the DSP's words at their pace; with
    /// no cell on the air its bursts reach no network: the report has no cell's lines.
    #[test]
    fn a_transmit_window_s_samples_go_nowhere() {
        let mut r = Rig::new();
        for w in 0..64 {
            r.mfi_wr(TXSR, w);
        }
        r.ctsi_wr(FTCLR, 4_999);
        r.ctsi_wr(TTR, 300);
        r.ctsi_wr(TSTR, 900);
        r.ctsi_wr(RTCSR, dsp::RTC_TX);
        // two frames of 5,000 quarter bits, 24 node ticks each
        r.run_to(240_000);
        let t = &r.l.mfi.tx;
        assert_eq!((t.windows, t.open, t.ring.count()), (2, false, 0), "{t:?}");
        assert!(t.n_sent >= 64, "{t:?}");
        assert_eq!(r.l.mfi.rx.windows, 0, "no receive window");
        let mut lines = String::new();
        r.l.radio_report(&mut lines).expect("a string takes every line");
        assert!(lines.contains("2 window(s) (none running), 2 burst(s)"), "{lines}");
        assert!(r.l.cell.is_none() && !lines.contains("mfi.cell"), "{lines}");
    }

    /// A CTSI without its DSP half has every window closed.
    #[test]
    fn no_window_opens_without_the_ctsi_s_dsp_half() {
        let c = Ctsi::build(&wiring::ctsi(crate::TIME_BASE.step_hz()), 0).expect("its clock");
        assert_eq!(Windows::of(&c), Windows::default());
    }
}
