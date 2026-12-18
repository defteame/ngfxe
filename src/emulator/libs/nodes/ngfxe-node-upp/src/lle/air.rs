// SPDX-License-Identifier: MPL-2.0

//! LLE mode's radio join: what the MFI's receive path hears, and where its transmit samples go. With no network it
//! hears the Lead3 subsystem's noise floor (`ngfxe_subsys_lead3::rx`). With the network on it hears the cell's air
//! ([`CellAir`]), and the transmit samples go to the network's receiver. The network is the world's, handed to the node
//! as the radio layer's port (`ngfxe_bts::Network`).
//!
//! # The cell's air
//!
//! The burst front end (`ngfxe_bts::Bts`, section `net.air`) is pushed a frame at a time at the network's due time and
//! heard at each window sample instant (`Bts::hear`), at the carrier and gain the RF die is set to
//! (`ngfxe_part_rf::RfDie::rx_tuned`, `RfDie::gain_db`). The node hears the running block's samples before anything changes
//! them (a frame pushed, an RX FSM entry, a DSP write reaching the die or the FSM), so each sample sees the die and the
//! air as at its instant. A completed block goes into the MFI's FIFO.
//!
//! The level \[S, calibrated\]: a signal of P dBm at the antenna through the receive chain's gain G dB
//! (the die's model's, [`ngfxe_part_rf::RfDie::gain_db`]; 0 dB before a gain word) has an amplitude of
//! `REF_AMP · 10^((P + G − CAL_DBM) / 20)` LSB ([`cell_format`]); the noise floor goes through the same gain.
//!
//! The transmit side ([`CellTx`]) collects the window's samples and hands them to the network's receiver in
//! [`TX_FORMAT`] when the window closes.
//!
//! # The receive chain's delay
//!
//! A completed block reaches the MFI's FIFO at its last sample, unless the board's RF die names a receive delay
//! (`ngfxe_desc::RfPart::rx_delay`): then it travels the delay line ([`RxDelay`], section [`DELAY_SECTION`]) and
//! reaches the FIFO, raising the request, that many machine ticks later. The window still opens at its strobe and its
//! samples are still heard at their instants, so the delay moves only when the DSP has them; a block still on its way
//! when the window closes is dropped, the model taking the FIFO's input to be the window's \[D\]. No document gives
//! where the die gates the samples against the chain's latency \[U\]: a real phone may still deliver those last blocks
//! after the close, so the drop is the model's simplification (the line counts what it drops: [`RxDelay`]'s
//! `n_dropped`). The baseband's search sets its frame from
//! when the FCCH's samples reach it (the FCCH loop's loads of `CTSIFTC`), so a chain that delivers later puts the frame
//! later \[D\]. With the network on or off alike; the Helgo boards name no delay and have no line.

use ngfxe_bts::{AirConfig, Bts, Hearing, Layout};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;
use ngfxe_gsm::band;
use ngfxe_ip_upp::mfi::{BLOCK_SAMPLES, BLOCK_WORDS};
use ngfxe_part_rf::Band;
use ngfxe_subsys_lead3::rx::FORMAT;
use ngfxe_um::iq::IqFormat;

// --- the cell's air --------------------------------------------------------------------------------------

/// The join's section leaf (LLE mode with the network on): `mfi.cell`, flat on a one-node board.
pub const CELL_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi.cell", CELL_STATE_VERSION);
/// Its version.
pub const CELL_STATE_VERSION: u32 = 2;

/// The receive chain's calibration \[S, calibrated\]: antenna power plus chain gain, dBm, at which a GMSK signal has
/// [`REF_AMP`] LSB. At it, the DSP's idle measurement (`RSSI_RESULTS`, the bars) reads the default cell's configured
/// −62 dBm on RM-37's builds. The factory's receive tuning (`ngfxe-products-upp`'s `shared::tuning::LEVEL`) was
/// measured at this value; `tests/rx_tuning.rs` fails when it moves.
pub const CAL_DBM: i16 = -57;
/// The amplitude at [`CAL_DBM`], LSB ([`FORMAT`]'s).
pub const REF_AMP: i32 = 16;

/// The RF die's tune for ARFCN `arfcn` \[S\]: GSM900 for 0–124 and 975–1023, DCS1800 for 512–885 ([`band`]); `None`
/// outside them. The network's options take GSM900's 1–124 (`CellOptions::arfcn`).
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

/// The transmit samples' format for the network's receiver (`ngfxe_ip_upp::mfi::tx`). The level is the DSP's own
/// waveform's (an envelope of about 89 LSB \[C: RM-37 03.10, RH-20 04.08\]); the receiver does not read it.
pub const TX_FORMAT: IqFormat = IqFormat {
    osr: 4,
    bits: 8,
    ref_dbm: 0,
    ref_amp: 89,
};

/// The transmit samples the join keeps \[S\]: more than the longest window the six builds open (656 quarter bits, a
/// normal burst).
pub const TX_WORDS: usize = 768;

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

/// The join's receive side: the running block's samples heard so far, and counts of what was heard.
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
    /// Samples heard on a carrier nobody transmits on (the die tuned elsewhere, or nothing on the air yet).
    #[state]
    pub n_quiet: u64,
    /// Samples heard outside the frame on the air (the noise floor; a model defect if ever counted).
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
    /// The air of a cell laid out as `layout`, with the network options' `cfg` (`ber`, `seed`, `speech`); nothing on
    /// the air until the first push.
    #[must_use]
    pub fn new(layout: &Layout, cfg: &AirConfig) -> CellAir {
        CellAir {
            bts: Bts::new(layout, cfg),
            rx: CellRx::default(),
            tx: CellTx::default(),
        }
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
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
             RACH ({} of 11 bits, {} of another colour), {} block(s) taken, {} failed their check; the last: {:?}",
            self.tx.n_bursts,
            s.ul_bursts,
            s.ul_lost,
            s.rach,
            s.rach_11,
            s.rach_colour,
            s.ul_blocks,
            s.ul_bad,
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
        if s.dl_pdch_cs != 0 || s.ul_pdch_cs != 0 {
            // The PDCH's blocks in CS-2 to CS-4 (`--net cs=`)
            writeln!(
                f,
                "mfi.cell  the PDCH: {} block(s) down and {} up in CS-2 to CS-4",
                s.dl_pdch_cs, s.ul_pdch_cs
            )?;
        }
        Ok(())
    }
}

// --- the receive chain's delay ---------------------------------------------------------------------------------

/// The delay line's section leaf (LLE mode, a board whose RF die names a receive delay): `mfi.delay`.
pub const DELAY_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi.delay", DELAY_STATE_VERSION);
/// Its version.
pub const DELAY_STATE_VERSION: u32 = 1;
/// The blocks the line holds at once: a delay a block's duration short of this many blocks fits ([`RxDelay::fits`]).
pub const DELAY_BLOCKS: usize = 16;

/// The receive delay's known-limitations row: the Mjoelner's, the HAGAR 5's and the Hugin+'s are fitted, not measured.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the Mjoelner's, the HAGAR 5's and the Hugin+'s receive delays are each fitted to centre their builds' SCH
    // searches, not measured on a phone
    Fidelity {
        device: "rx-delay",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The receive chain's delay line: the blocks the window completed and the DSP does not have yet, each with the
/// machine tick it reaches the FIFO (see the module doc). Its section is [`DELAY_SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct RxDelay {
    /// The delay, machine ticks (the part's quarter bits on the build's clocks).
    #[skip(wiring)]
    pub ticks: u64,
    /// The blocks on their way, from slot [`RxDelay::head`]: [`BLOCK_WORDS`] words each, I then Q.
    #[whole]
    pub words: [u16; DELAY_BLOCKS * BLOCK_WORDS],
    /// Each slot's delivery, machine tick.
    #[whole]
    pub due: [u64; DELAY_BLOCKS],
    /// The oldest block's slot.
    #[state]
    pub head: u8,
    /// Blocks on their way.
    #[state]
    pub n: u8,
    /// Blocks delivered.
    #[state]
    pub n_delivered: u64,
    /// Blocks dropped at a window's close.
    #[state]
    pub n_dropped: u64,
    /// A load visited the section ([`RxDelay::loading`]).
    #[skip(transient)]
    loaded: bool,
}

impl RxDelay {
    /// An empty line of `ticks` machine ticks.
    #[must_use]
    pub fn new(ticks: u64) -> RxDelay {
        RxDelay {
            ticks,
            words: [0; DELAY_BLOCKS * BLOCK_WORDS],
            due: [0; DELAY_BLOCKS],
            head: 0,
            n: 0,
            n_delivered: 0,
            n_dropped: 0,
            loaded: false,
        }
    }

    /// A load visited the section.
    pub const fn loading(&mut self) {
        self.loaded = true;
    }

    /// After a load: a snapshot without the section (one saved before the board's RF part named its delay,
    /// `ngfxe_catalogue::corrections::RX_DELAYS`) leaves the line as a fresh machine's, empty. The mark is cleared.
    pub fn loaded(&mut self) {
        if !core::mem::replace(&mut self.loaded, false) {
            *self = RxDelay::new(self.ticks);
        }
    }

    /// Whether a delay of `ticks` fits the line with blocks of `block_ticks` ticks: no more than
    /// [`DELAY_BLOCKS`] are on their way at once.
    #[must_use]
    pub const fn fits(ticks: u64, block_ticks: u64) -> bool {
        block_ticks != 0 && ticks / block_ticks + 2 <= DELAY_BLOCKS as u64
    }

    /// A block completed at its last sample `last`, on its way.
    pub fn push(&mut self, last: u64, iq: &[(i16, i16); BLOCK_SAMPLES]) {
        if usize::from(self.n) == DELAY_BLOCKS {
            // full (a delay [`RxDelay::fits`] refuses): the oldest goes
            self.head = ((usize::from(self.head) + 1) % DELAY_BLOCKS) as u8;
            self.n -= 1;
            self.n_dropped = self.n_dropped.wrapping_add(1);
        }
        let slot = (usize::from(self.head) + usize::from(self.n)) % DELAY_BLOCKS;
        for (k, &(i, q)) in iq.iter().enumerate() {
            self.words[slot * BLOCK_WORDS + 2 * k] = i as u16;
            self.words[slot * BLOCK_WORDS + 2 * k + 1] = q as u16;
        }
        self.due[slot] = last.saturating_add(self.ticks);
        self.n += 1;
    }

    /// The next delivery, machine tick; `None` when nothing is on its way.
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        (self.n != 0).then(|| self.due[usize::from(self.head)])
    }

    /// The oldest block when it is due by machine tick `now`, off the line.
    pub fn pop_due(&mut self, now: u64) -> Option<[(i16, i16); BLOCK_SAMPLES]> {
        if self.next_due()? > now {
            return None;
        }
        let slot = usize::from(self.head);
        let w = &self.words[slot * BLOCK_WORDS..(slot + 1) * BLOCK_WORDS];
        let block = core::array::from_fn(|k| (w[2 * k] as i16, w[2 * k + 1] as i16));
        self.head = ((slot + 1) % DELAY_BLOCKS) as u8;
        self.n -= 1;
        self.n_delivered = self.n_delivered.wrapping_add(1);
        Some(block)
    }

    /// The window closed: what is on its way is dropped.
    pub fn drop_all(&mut self) {
        self.n_dropped = self.n_dropped.wrapping_add(u64::from(self.n));
        self.n = 0;
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.delay the receive chain's delay: {} machine tick(s); {} block(s) delivered, {} dropped at a window's \
             close, {} on their way",
            self.ticks, self.n_delivered, self.n_dropped, self.n
        )
    }
}
