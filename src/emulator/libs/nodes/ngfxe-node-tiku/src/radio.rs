// SPDX-License-Identifier: MPL-2.0

//! The radio: the RF die on SCU's bus, MFI's receive and transmit paths, and the cell's air. The C-DSP's layer 1 drives
//! the 2G body's radio blocks as the UPP's later DSP generation does (05.50's C-DSP programs CTSI's timing engine, SCU
//! and MFI through the UPP's registers, and its vectors serve the UPP's sources \[C:fw, C:run\]), so the blocks are the
//! UPP's models and the join between them follows the UPP node's in LLE mode.
//!
//! | Wire | From | To | Evidence |
//! |---|---|---|---|
//! | the RF bus | SCU (`ngfxe_ip_upp::scu::RfBusTarget`) | the board's RF die (`ngfxe_part_rf::Helgo`, N500), if fitted | \[C:fw: the board's parts list; 05.50's C-DSP polls `SCUAR` bit 12 before its first frame\] |
//! | the RF die's reset | GENIO6 ("Helga Reset", the board's `TikuPoint::RfBus`) | the die's reset input, active low | \[C:fw: the schematics. C:run: 05.50's MCU pulses the line and leaves it high before the C-DSP's first frame, which a die held while high would not answer\] |
//! | DBUS | MFI's SIO-A (`ngfxe_ip_upp::mfi::DbusTarget`) | the power chip's DBUS target (`ngfxe_pmic_uem::dbus`) | \[C:fw: the C-DSP polls `MFISIOAAR` bit 12\] |
//! | the RX window, the TX line | the CTSI's timing engine (`CTSIRTC`, its RX strobes and TX line) | MFI's paths and FSMs | \[S: the UPP's\] |
//! | the TX window | the timing engine's TX line | the power chip's burst sample (`Uem::tx_burst`) | \[S: the UPP's\] |
//! | the power amplifier's mode | GENIO3 ("Edge Mode") | the amplifier, no model: its level is kept | \[C:fw: the schematics\] |
//!
//! With no cell on the air the receive path hears the Lead3 subsystem's noise floor (`ngfxe_subsys_lead3::rx`). With
//! one, the burst front end (`ngfxe_bts::Bts`, section `net.air`) is pushed a frame at a time at the network's due time
//! and heard at each window sample instant through the die's tune and gain; the transmit window's samples go to the
//! network's receiver when it closes. The node hears the running block's samples before anything changes them (a frame
//! pushed, an RX FSM entry, a C-DSP write reaching the die or the FSMs), so each sample sees the die and the air as at
//! its instant.
//!
//! The level \[S, the UPP node's calibration\]: a signal of P dBm through the receive chain's gain G dB has an amplitude
//! of `REF_AMP · 10^((P + G − CAL_DBM) / 20)` LSB.
//!
//! On a board whose RF part names a receive delay (`ngfxe_desc::RfPart::rx_delay`) a completed block travels the delay
//! line ([`RxDelay`], the UPP's and the WD2's) to the MFI's FIFO, with a cell on the air or not. The window opens at its
//! strobe and its samples are heard at their instants all the same; a block still on its way at the window's close is
//! dropped. A block's end is no due of its own there, since nothing can tell it: the block is completed at the next
//! arrival, before a change of what is heard, or at the window's close.
//!
//! State: `rf.helgo` (when a die is fitted), `mfi.air` (the noise floor), `mfi.cell` (with the cell on the air),
//! `mfi.delay` (on a board that names the delay) and `tiku.rf` ([`RfNet`]).

use core::fmt;

use ngfxe_bts::{AirConfig, Bts, Hearing, Layout};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_emu_state::Visit;
use ngfxe_gsm::band;
use ngfxe_ip_upp::mfi::fsm::Raised;
use ngfxe_ip_upp::mfi::{self, BLOCK_SAMPLES};
use ngfxe_ip_upp::scu;
use ngfxe_part_rf::Helgo;
use ngfxe_part_rf::helgo::Band;
use ngfxe_subsys_lead3::rx::{FORMAT, RxAir};
use ngfxe_subsys_radio::RxDelay;
use ngfxe_um::iq::{Iq, IqFormat};

use crate::devs::Devs;

/// The radio's known-limitations row: the receive chain's calibration and the transmit lead are the UPP boards'.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the receive level's calibration and the transmit lead, both the UPP boards' [S]
    Fidelity {
        device: "radio-calibration",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The MFI's FSMs on TIKU (`ngfxe_ip_upp::mfi::fsm`, which gives the evidence): `MFIRXFSMPCR` is the RX FSM's program
/// counter \[C:fw\]. The UPP's keeps the register a latch.
pub const MFI_FSM: mfi::fsm::FsmFacts = mfi::fsm::FsmFacts {
    rx_pc: mfi::fsm::RxPc::ProgramCounter,
    tx_run: mfi::fsm::TxRun::Fitted,
};

/// The wires' section leaf: `tiku.rf`.
pub const NET_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tiku.rf", NET_STATE_VERSION);
/// Its version.
pub const NET_STATE_VERSION: u32 = 1;

/// The join's section leaf (with a cell on the air): `mfi.cell`.
pub const CELL_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi.cell", CELL_STATE_VERSION);
/// Its version.
pub const CELL_STATE_VERSION: u32 = 1;

/// The receive chain's calibration \[S: the UPP node's, measured on RM-37's builds\]: antenna power plus chain gain,
/// dBm, at which a GMSK signal has [`REF_AMP`] LSB.
pub const CAL_DBM: i16 = -57;
/// The amplitude at [`CAL_DBM`], LSB ([`FORMAT`]'s).
pub const REF_AMP: i32 = 16;

/// The transmit samples' format for the network's receiver: the DSP's own waveform's level \[S: the UPP's\]; the
/// receiver does not read it.
pub const TX_FORMAT: IqFormat = IqFormat {
    osr: 4,
    bits: 8,
    ref_dbm: 0,
    ref_amp: 89,
};

/// The transmit samples a window keeps: more than a normal burst's 656 quarter bits.
pub const TX_WORDS: usize = 768;

/// The RF die's tune for ARFCN `arfcn`: GSM900 for 0–124 and 975–1023, DCS1800 for 512–885; `None` outside them.
#[must_use]
pub const fn cell_carrier(arfcn: u16) -> Option<(Band, u16)> {
    if band::GSM900.holds(arfcn) {
        Some((Band::Gsm900, arfcn))
    } else if band::DCS1800.holds(arfcn) {
        Some((Band::Dcs1800, arfcn))
    } else {
        None
    }
}

/// The receive path's format through a chain of `gain_db` dB: the reference moved down by the gain.
#[must_use]
pub const fn cell_format(gain_db: i32) -> IqFormat {
    let g = if gain_db < -200 {
        -200
    } else if gain_db > 200 {
        200
    } else {
        gain_db
    };
    IqFormat {
        osr: FORMAT.osr,
        bits: FORMAT.bits,
        ref_dbm: CAL_DBM - g as i16,
        ref_amp: REF_AMP,
    }
}

/// The wires' state ([`NET_SECTION`]).
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct RfNet {
    /// The TX line's level at the last device phase.
    #[state]
    pub tx_on: bool,
    /// Bursts reported to the power chip.
    #[state]
    pub n_tx_bursts: u64,
    /// The power amplifier's mode line (GENIO3) as last driven.
    #[state]
    pub pa_mode: bool,
    /// Its changes.
    #[state]
    pub n_pa_mode: u64,
}

/// The join's transmit side. Part of [`CELL_SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct CellTx {
    /// The running window's samples (the first [`CellTx::n`]).
    #[whole]
    pub words: [u16; TX_WORDS],
    /// How many.
    #[state]
    pub n: u16,
    /// Samples past [`TX_WORDS`] a window: sent, not kept.
    #[state]
    pub n_unkept: u64,
    /// Bursts handed to the network's receiver.
    #[state]
    pub n_bursts: u64,
}

impl Default for CellTx {
    fn default() -> CellTx {
        CellTx {
            words: [0; TX_WORDS],
            n: 0,
            n_unkept: 0,
            n_bursts: 0,
        }
    }
}

impl CellTx {
    /// A sample the MFI took.
    pub fn push(&mut self, w: u16) {
        match self.words.get_mut(usize::from(self.n)) {
            Some(x) => {
                *x = w;
                self.n += 1;
            }
            None => self.n_unkept = self.n_unkept.wrapping_add(1),
        }
    }
}

/// The join's receive side: the running block's samples heard so far, and counts of what was heard. Part of
/// [`CELL_SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct CellRx {
    /// The running block's samples heard so far: I then Q, a word each.
    #[whole]
    pub staged: [u16; 2 * BLOCK_SAMPLES],
    /// How many.
    #[state]
    pub n_staged: u16,
    /// The MFI's window count the staged samples belong to.
    #[state]
    pub window: u64,
    /// Samples heard of the cell's bursts.
    #[state]
    pub n_burst: u64,
    /// Samples heard on a carrier nobody transmits on.
    #[state]
    pub n_quiet: u64,
    /// Samples heard outside the frame on the air (a model defect if ever counted).
    #[state]
    pub n_outside: u64,
    /// Samples heard with the die's gain unknown (0 dB: no gain word since its reset).
    #[state]
    pub n_no_gain: u64,
    /// Blocks handed to the MFI.
    #[state]
    pub n_blocks: u64,
}

impl CellRx {
    /// Counts what a hearing held.
    pub fn count(&mut self, h: Hearing, no_gain: bool) {
        self.n_burst = self.n_burst.wrapping_add(u64::from(h.burst));
        self.n_quiet = self.n_quiet.wrapping_add(u64::from(h.quiet));
        self.n_outside = self.n_outside.wrapping_add(u64::from(h.outside));
        if no_gain {
            let n = u64::from(h.burst) + u64::from(h.quiet) + u64::from(h.outside);
            self.n_no_gain = self.n_no_gain.wrapping_add(n);
        }
    }
}

/// The cell's air joined to the MFI: the burst front end and the join's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellAir {
    /// The burst front end (section `net.air`, `ngfxe_bts::state`).
    pub bts: Bts,
    /// The join (section [`CELL_SECTION`]).
    pub rx: CellRx,
    /// The join's transmit side (section [`CELL_SECTION`], after [`CellAir::rx`]).
    pub tx: CellTx,
}

impl CellAir {
    /// The air of a cell laid out as `layout`, with the network options' `cfg`; nothing on the air until the first
    /// push.
    #[must_use]
    pub fn new(layout: &Layout, cfg: &AirConfig) -> CellAir {
        CellAir {
            bts: Bts::new(layout, cfg),
            rx: CellRx::default(),
            tx: CellTx::default(),
        }
    }

    /// The report lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        let s = self.bts.stats();
        let r = &self.rx;
        writeln!(
            f,
            "mfi.cell  the cell's air: {} frame(s) pushed, {} block(s) and {} dummy burst(s) on the air; heard {} \
             sample(s) of its bursts, {} of a quiet carrier, {} outside the frame on the air, {} with no gain word; {} \
             block(s) to the MFI",
            s.frames, s.dl_blocks, s.dl_dummy, r.n_burst, r.n_quiet, r.n_outside, r.n_no_gain, r.n_blocks
        )?;
        writeln!(
            f,
            "mfi.cell  the uplink: {} burst(s) to the network's receiver; {} heard, {} lost; {} access burst(s) to the \
             RACH ({} of 11 bits, {} of another colour), {} block(s) taken, {} failed their check; their timing from {} \
             to {} (τ, 64 a bit); the last: {:?}",
            self.tx.n_bursts,
            s.ul_bursts,
            s.ul_lost,
            s.rach,
            s.rach_11,
            s.rach_colour,
            s.ul_blocks,
            s.ul_bad,
            self.bts.uplink_timing().map_or(0, |t| t.0),
            self.bts.uplink_timing().map_or(0, |t| t.1),
            self.bts.last_uplink()
        )?;
        if s.dl_facch != 0 || s.dl_speech != 0 || s.ul_speech != 0 || s.ul_speech_bad != 0 {
            writeln!(
                f,
                "mfi.cell  the TCH/F: {} FACCH block(s) and {} speech frame(s) down; {} speech frame(s) up taken, {} \
                 failed their check",
                s.dl_facch, s.dl_speech, s.ul_speech, s.ul_speech_bad
            )?;
        }
        Ok(())
    }
}

/// The radio beside the 2G body's blocks: the RF die, its reset line, the wires, the noise floor and the cell's air.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Radio {
    /// The board's RF die on the SCU's bus; `None` if none is fitted.
    pub helgo: Option<Helgo>,
    /// The die's reset: its GENIO line (active low).
    pub reset: Option<u32>,
    /// The power amplifier's mode line: its GENIO line.
    pub pa_mode: Option<u32>,
    /// The wires' state.
    pub net: RfNet,
    /// The noise floor the MFI hears with no cell on the air (section `mfi.air`).
    pub air: RxAir,
    /// The cell's air, with a cell on the air.
    pub cell: Option<alloc::boxed::Box<CellAir>>,
    /// The receive chain's delay line, on a board whose RF part names a delay (section `mfi.delay`).
    pub delay: Option<alloc::boxed::Box<RxDelay>>,
}

impl Radio {
    /// The radio of a board whose RF die is `helgo` with its reset on `reset`, its amplifier's mode on `pa_mode`, and
    /// the cell's air `cell` when a cell is on the air; the receive chain hands on its blocks at once.
    #[must_use]
    pub fn new(
        helgo: Option<Helgo>,
        reset: Option<u32>,
        pa_mode: Option<u32>,
        cell: Option<alloc::boxed::Box<CellAir>>,
    ) -> Radio {
        Radio {
            helgo,
            reset,
            pa_mode,
            net: RfNet::default(),
            air: RxAir::default(),
            cell,
            delay: None,
        }
    }

    /// The radio with the receive chain's delay line of `ticks` machine ticks, where there is one.
    #[must_use]
    pub fn with_delay(mut self, ticks: Option<u64>) -> Radio {
        self.delay = ticks.map(|t| alloc::boxed::Box::new(RxDelay::new(t)));
        self
    }

    /// A GENIO line at `level` (PUP's observer): the die's reset, the amplifier's mode.
    pub(crate) fn genio(&mut self, pin: u32, level: bool) {
        if self.reset == Some(pin)
            && let Some(h) = self.helgo.as_mut()
        {
            h.set_reset(!level);
        }
        if self.pa_mode == Some(pin) && self.net.pa_mode != level {
            self.net.pa_mode = level;
            self.net.n_pa_mode = self.net.n_pa_mode.wrapping_add(1);
        }
    }

    /// Resamples the lines from `pup` after a reset, which PUP's observer does not hear.
    pub(crate) fn resample(&mut self, pup: &ngfxe_ip_upp::pup::Pup) {
        if let Some(line) = self.reset {
            self.genio(line, pup.out(line));
        }
        if let Some(line) = self.pa_mode {
            self.net.pa_mode = pup.out(line);
        }
    }

    /// The device phase after the CTSI's tick: the TX line at `on`; a rise reports a burst at `now` to the power chip.
    pub(crate) fn tx_window(&mut self, on: bool, now: u64, uem: &mut ngfxe_pmic_uem::Uem) {
        if on && !self.net.tx_on {
            self.net.n_tx_bursts = self.net.n_tx_bursts.wrapping_add(1);
            uem.tx_burst(now);
        }
        self.net.tx_on = on;
    }

    /// The radio's report lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match &self.helgo {
            Some(h) => h.report(f)?,
            None => writeln!(f, "rf.helgo  no RF die fitted: the SCU's transfers go unanswered")?,
        }
        match self.cell.as_deref() {
            Some(c) => c.report(f)?,
            None => self.air.report(f)?,
        }
        if let Some(d) = self.delay.as_deref() {
            d.report(f)?;
        }
        writeln!(
            f,
            "tiku.rf   {} TX burst(s) reported to the power chip (the CTSI's TX window); the amplifier's mode line {} \
             ({} change(s))",
            self.net.n_tx_bursts,
            if self.net.pa_mode { "high" } else { "low" },
            self.net.n_pa_mode
        )
    }
}

/// The SCU's RF-bus port: the die, or nothing.
pub(crate) struct RfPort<'a>(pub Option<&'a mut Helgo>);

impl scu::RfBusTarget for RfPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.as_deref_mut().and_then(|h| h.transfer(addr, bits, data))
    }
}

/// The carrier the RF die is tuned to, for both paths \[S: the UPP node's rule\]: its tune (`Helgo::tuned`), unless
/// register 2 holds a transmit word (one only the TX FSM's program writes), which names no band; then the divider's
/// channel in the band of the RX program's last register-2 word (`Helgo::transmit_tuned`).
fn die_tune(h: &Helgo, fsm: &mfi::Fsm) -> Option<(Band, u16)> {
    let band = ngfxe_part_rf::helgo::REG_BAND;
    let transmit_word = h.reg(band).is_some_and(|w| {
        fsm.rf_writes(mfi::fsm::TX_BASE, mfi::fsm::TX_END, band, w) && !fsm.rf_writes(0, mfi::fsm::TX_BASE, band, w)
    });
    h.transmit_tuned(transmit_word, fsm.rf_last(0, mfi::fsm::TX_BASE, band))
}

/// `rx`'s next block, complete: into the MFI's FIFO, or onto the delay line at its last sample's instant.
fn completed(rx: &mut mfi::MfiRx, delay: Option<&mut RxDelay>, block: &[(i16, i16); BLOCK_SAMPLES]) {
    match delay {
        Some(d) => {
            d.push(rx.due(), block);
            rx.complete();
        }
        None => rx.push(block),
    }
}

impl Devs {
    /// The device phase's receive path at machine tick `now`, after the CTSI's tick. The MFI follows the RX window
    /// (`enabled`: `CTSIRTC` bit 0), its RX FSM the timing engine's strobes so far (`strobes`) and the window's close,
    /// and FSM entries due by `now` run ([`Devs::radio_catch_up`]). With no cell on the air each completed block is
    /// drawn from the noise floor into the MFI's FIFO. With one, the network's frames due by `now` are pushed too, and
    /// the window's samples are heard ([`Devs::radio_arrive`]).
    pub(crate) fn radio_rx(&mut self, now: u64, enabled: bool, strobes: u32, fx: &mut Effects) {
        let was_open = self.mfi.rx.open;
        if was_open && !enabled {
            self.radio_settle(now.saturating_sub(1));
        }
        let m = &mut self.mfi;
        m.rx.follow(now, enabled, strobes);
        m.fsm.strobe(strobes, now);
        // the window's close sends a waiting RX run on (`ngfxe_ip_upp::mfi::fsm`)
        m.fsm.rx_window(m.rx.open, now);
        // and drops the blocks still on their way to the FIFO
        if was_open
            && !m.rx.open
            && let Some(d) = self.radio.delay.as_deref_mut()
        {
            d.drop_all();
        }
        if self.radio.cell.is_none() {
            self.radio_catch_up(now, false, fx);
            self.radio_arrive(now);
            return;
        }
        // the air starts at the first device phase that sees it
        if let Some(c) = self.radio.cell.as_deref_mut()
            && c.bts.frame().is_none()
        {
            c.bts.advance(&mut *self.net, fx, now);
        }
        self.radio_catch_up(now, true, fx);
        self.radio_arrive(now);
    }

    /// The blocks that reach the MFI's FIFO by machine tick `now`. Samples are heard when a block arrives or before an
    /// event that changes them, never earlier: a device phase in a quiet window must change nothing.
    fn radio_arrive(&mut self, now: u64) {
        if self.radio_rx_due() <= now {
            self.radio_settle(now);
            self.radio_deliver(now);
        }
    }

    /// The receive path's due: the next block's arrival in the MFI's FIFO, at its last sample or, on a board with a
    /// delay line, the chain's delay after it.
    fn radio_rx_due(&self) -> u64 {
        let end = self.mfi.rx.due();
        match self.radio.delay.as_deref() {
            Some(d) => d.next_due().unwrap_or(end.saturating_add(d.ticks)),
            None => end,
        }
    }

    /// Completes the running window's blocks whose last sample came by machine tick `upto`, through the die as it stands
    /// (the caller runs earlier changes first), and hears nothing past them. Without a delay line none is left to
    /// complete at a window's close or before a write: each was complete at its end.
    fn radio_settle(&mut self, upto: u64) {
        let r = &self.mfi.rx;
        let n = r.blocks_due(upto);
        if n == 0 {
            return;
        }
        if self.radio.cell.is_some() {
            let samples = r.blocks.saturating_add(n).saturating_mul(BLOCK_SAMPLES as u64);
            let last = r.sample_at(samples.saturating_sub(1));
            self.radio_hear_to(last);
            return;
        }
        for _ in 0..n {
            let b = self.radio.air.block::<BLOCK_SAMPLES>();
            completed(&mut self.mfi.rx, self.radio.delay.as_deref_mut(), &b);
        }
    }

    /// The blocks the receive chain's delay line holds that are due by machine tick `now`, into the MFI's FIFO; nothing
    /// without a line.
    fn radio_deliver(&mut self, now: u64) {
        if let Some(d) = self.radio.delay.as_deref_mut() {
            while let Some(b) = d.pop_due(now) {
                self.mfi.rx.deliver(&b);
            }
        }
    }

    /// The radio's due: the next received block's and the FSMs' next entry while they run, the transmit side's request,
    /// and the network's next frame.
    #[must_use]
    pub(crate) fn radio_due(&self) -> u64 {
        let net = self
            .radio
            .cell
            .as_deref()
            .and_then(|c| c.bts.next_due())
            .unwrap_or(u64::MAX);
        let fsm = self.mfi.fsm.next().unwrap_or(u64::MAX);
        self.radio_rx_due().min(net).min(fsm).min(self.mfi.tx.due())
    }

    /// The device phase's transmit path at machine tick `now`, after the receive path: the MFI's TX side takes its
    /// window's samples and follows the window (`line` and `CTSIRTC` bit 2, `enabled`). With a cell on the air, a closed
    /// window's burst goes to the network's receiver (`ngfxe_bts::Bts::hear_uplink`) on the uplink of the channel the
    /// RF die receives. The TX FSM saw the line first ([`Devs::radio_tx_line`]).
    pub(crate) fn radio_tx(&mut self, now: u64, line: bool, enabled: bool, fx: &mut Effects) {
        // taken when the FIFO's request is due, when the window closes, or before a C-DSP write to the MFI
        if self.mfi.tx.due() <= now || (self.mfi.tx.open && !(line && enabled)) {
            self.radio_tx_take(now);
        }
        if self.mfi.tx.follow(now, line && enabled)
            && let Some(c) = self.radio.cell.as_deref_mut()
        {
            c.tx.n = 0;
        }
        let Some((t0, _)) = self.mfi.tx.take_end() else { return };
        let Some(c) = self.radio.cell.as_deref_mut() else {
            return;
        };
        let tuned = self.radio.helgo.as_ref().and_then(|h| die_tune(h, &self.mfi.fsm));
        let layout = *c.bts.layout();
        let arfcn = match (tuned, cell_carrier(layout.arfcn)) {
            (Some(t), Some(cc)) if t == cc => layout.arfcn,
            _ => u16::MAX,
        };
        let mut iq = [Iq::default(); TX_WORDS];
        let n = usize::from(c.tx.n).min(iq.len());
        for (s, &w) in iq.iter_mut().zip(&c.tx.words[..n]) {
            let (i, q) = mfi::tx::word_iq(w);
            *s = Iq {
                i: i16::from(i),
                q: i16::from(q),
            };
        }
        let samples = ngfxe_bts::uplink::Samples {
            arfcn,
            t0,
            step: self.mfi.tx.period,
            iq: &iq[..n],
            fmt: TX_FORMAT,
        };
        let _ = c.bts.hear_uplink(&mut *self.net, fx, &samples);
        c.tx.n_bursts = c.tx.n_bursts.wrapping_add(1);
    }

    /// Takes the transmit window's samples up to machine tick `upto` from the MFI's FIFO: into the join with a cell on
    /// the air, dropped without.
    pub(crate) fn radio_tx_take(&mut self, upto: u64) {
        match self.radio.cell.as_deref_mut() {
            Some(c) => {
                let tx = &mut c.tx;
                self.mfi.tx.take_to(upto, &mut |w| tx.push(w));
            }
            None => self.mfi.tx.take_to(upto, &mut |_| {}),
        }
    }

    /// The CTSI's TX line at machine tick `now`, for the TX FSM, before the FSMs' due entries run.
    pub(crate) fn radio_tx_line(&mut self, now: u64, line: bool) {
        self.mfi.fsm.tx_line(line, now);
    }

    /// Runs everything that changes what the receive path hears up to machine tick `upto`, in time order: RX FSM
    /// entries (band, gain) and, with `net` and a cell on the air, the network's frames, each after hearing the samples
    /// before it. An FSM event raises its interrupt through `fx` (`HW_MFIRxFSMInt` or `HW_MFITxFSMInt`).
    pub(crate) fn radio_catch_up(&mut self, upto: u64, net: bool, fx: &mut Effects) {
        loop {
            let t_fsm = self.mfi.fsm.next().filter(|&t| t <= upto);
            let t_net = if net {
                self.radio
                    .cell
                    .as_deref()
                    .and_then(|c| c.bts.next_due())
                    .filter(|&t| t <= upto)
            } else {
                None
            };
            let (t, frame) = match (t_fsm, t_net) {
                (Some(a), Some(b)) if b <= a => (b, true),
                (Some(a), _) => (a, false),
                (None, Some(b)) => (b, true),
                (None, None) => break,
            };
            self.radio_hear_to(t.saturating_sub(1));
            if frame {
                if let Some(c) = self.radio.cell.as_deref_mut() {
                    c.bts.advance(&mut *self.net, fx, t);
                }
            } else if let Some(s) = self.mfi.fsm_step(t, &mut RfPort(self.radio.helgo.as_mut())) {
                match s.raised() {
                    Some(Raised::Rx(_)) => fx.raise(crate::wiring::MFI_RX_FSM),
                    Some(Raised::Tx(_)) => fx.raise(crate::wiring::MFI_TX_FSM),
                    None => {}
                }
            }
        }
    }

    /// Hears the running window's samples up to machine tick `upto` into the running block, through the die as it
    /// stands (the caller runs earlier changes first). A completed block goes into the MFI's FIFO, or onto the delay
    /// line. Nothing with no cell on the air or no window open.
    pub(crate) fn radio_hear_to(&mut self, upto: u64) {
        let Some(c) = self.radio.cell.as_deref_mut() else {
            return;
        };
        let r = &mut self.mfi.rx;
        if !r.open {
            c.rx.n_staged = 0;
            return;
        }
        if c.rx.window != r.windows {
            c.rx.window = r.windows;
            c.rx.n_staged = 0;
        }
        let per = BLOCK_SAMPLES as u64;
        // block `blocks`'s first sample, `blocks × per`, saturating by a bound test
        let start_of = |blocks: u64| {
            if blocks <= u64::MAX / per {
                blocks * per
            } else {
                u64::MAX
            }
        };
        loop {
            let first = start_of(r.blocks) + u64::from(c.rx.n_staged);
            let t_first = r.sample_at(first);
            if t_first > upto {
                return;
            }
            // the samples of the running block with instants up to `upto`
            let last = ((upto - r.start) / r.period.max(1))
                .saturating_sub(r.lead)
                .min(start_of(r.blocks) + per - 1);
            let n = usize::try_from(last + 1 - first).unwrap_or(0);
            let (tuned, gain) = match self.radio.helgo.as_ref() {
                Some(h) => (die_tune(h, &self.mfi.fsm), h.gain()),
                None => (None, None),
            };
            let layout = *c.bts.layout();
            let arfcn = match (tuned, cell_carrier(layout.arfcn)) {
                (Some(t), Some(cc)) if t == cc => layout.arfcn,
                _ => u16::MAX,
            };
            let fmt = cell_format(gain.unwrap_or(0));
            let mut iq = [Iq::default(); BLOCK_SAMPLES];
            let at = usize::from(c.rx.n_staged);
            let h = c.bts.hear(arfcn, &fmt, t_first, r.period, &mut iq[..n]);
            c.rx.count(h, gain.is_none());
            for (k, s) in iq[..n].iter().enumerate() {
                c.rx.staged[2 * (at + k)] = s.i as u16;
                c.rx.staged[2 * (at + k) + 1] = s.q as u16;
            }
            c.rx.n_staged += n as u16;
            if usize::from(c.rx.n_staged) == BLOCK_SAMPLES {
                let block: [(i16, i16); BLOCK_SAMPLES] =
                    core::array::from_fn(|k| (c.rx.staged[2 * k] as i16, c.rx.staged[2 * k + 1] as i16));
                completed(r, self.radio.delay.as_deref_mut(), &block);
                c.rx.n_staged = 0;
                c.rx.n_blocks = c.rx.n_blocks.wrapping_add(1);
            }
        }
    }

    /// Before a C-DSP write reaches the RF die or the MFI's FSMs at machine tick `now`: runs the RX FSM's due entries
    /// and hears the samples before it.
    pub(crate) fn before_rf_write(&mut self, now: u64, fx: &mut Effects) {
        self.radio_catch_up(now, false, fx);
        self.radio_settle(now);
        self.radio_hear_to(now.saturating_sub(1));
    }

    /// The network, when a cell is on the air for the radio.
    #[must_use]
    pub fn on_air(&self) -> bool {
        self.radio.cell.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The die's tune names GSM900's and DCS1800's carriers, nothing else; the receive format moves its reference down
    /// by the chain's gain, clamped.
    #[test]
    fn the_cell_s_carrier_and_the_receive_format() {
        assert_eq!(cell_carrier(62), Some((Band::Gsm900, 62)));
        assert_eq!(cell_carrier(1000), Some((Band::Gsm900, 1000)));
        assert_eq!(cell_carrier(600), Some((Band::Dcs1800, 600)));
        assert_eq!(cell_carrier(300), None);
        assert_eq!(cell_format(20).ref_dbm, CAL_DBM - 20);
        assert_eq!(cell_format(1000).ref_dbm, CAL_DBM - 200);
    }

    /// GENIO6 holds the die in reset while low; GENIO3's changes are counted.
    #[test]
    fn the_reset_and_the_mode_line() {
        let h = Helgo::new(&ngfxe_part_rf::HelgoConfig { version: 10 });
        let mut r = Radio::new(Some(h), Some(6), Some(3), None);
        r.genio(6, false);
        assert!(r.helgo.as_ref().is_some_and(|h| h.in_reset));
        r.genio(6, true);
        assert!(r.helgo.as_ref().is_some_and(|h| !h.in_reset));
        r.genio(3, true);
        r.genio(3, true);
        r.genio(3, false);
        assert_eq!((r.net.pa_mode, r.net.n_pa_mode), (false, 2));
    }
}
