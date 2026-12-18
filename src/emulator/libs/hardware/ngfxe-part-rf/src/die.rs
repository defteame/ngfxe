// SPDX-License-Identifier: MPL-2.0

//! The RF die seam: one type over the die models, which a node holds whatever die its board fits. The board's part
//! names its model by key ([`MODEL_KEYS`]); [`RfDie::of`] builds the model, and the node then sends it the serial
//! unit's frames and the reset line's level, and asks it what the receive and transmit paths need: the carrier it is
//! tuned to and the receiver's gain. Each model keeps its own section ([`RfDie::section`]): the Helgo family's
//! ([`crate::helgo`]), the HAGAR's ([`crate::hagar`]), the Mjoelner's ([`crate::mjoelner`]) and the Hugin+'s
//! ([`crate::hugin`]).
//!
//! A model's rules for its tune may read the MFI's FSM programs, where the die's driver leaves words the die itself
//! cannot tell apart ([`Programs`]); the node answers from the program memory.
//!
//! A model may take the SCU's scheduled frames, which the node sends at the CTSI's compare
//! ([`RfDie::takes_scheduled`]). The Hugin+ takes whole words instead of frames with an address field
//! ([`RfDie::takes_words`], [`RfDie::word`]).

use core::fmt;

use ngfxe_emu_core::Leaf;
use ngfxe_emu_state::{Visit, Visitor};

use crate::band::Band;
use crate::hagar::{self, Hagar};
use crate::helgo::{self, Helgo, HelgoConfig};
use crate::hugin::{self, Hugin};
use crate::mjoelner::{self, Mjoelner};

/// The model keys a board's RF part may name, one per model of this crate.
pub const MODEL_KEYS: &[&str] = &[
    helgo::MODEL_KEY,
    hagar::MODEL_KEY,
    mjoelner::MODEL_KEY,
    hugin::MODEL_KEY,
];

/// What the MFI's FSM program memory holds of the RF-bus writes, as a model's tune reads it: the RX program's entries
/// (`tx` false) or the TX program's.
pub trait Programs {
    /// The data of the program's last RF-bus write entry to register `reg`.
    fn rf_last(&self, tx: bool, reg: u8) -> Option<u16>;
    /// Whether an RF-bus write entry of the program sends `word` to register `reg`.
    fn rf_writes(&self, tx: bool, reg: u8, word: u32) -> bool;
}

/// The RF die a board fits, as its model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RfDie {
    /// The Helgo family ([`crate::helgo`]).
    Helgo(Helgo),
    /// HAGAR 5 ([`crate::hagar`]).
    Hagar(Hagar),
    /// The Mjoelner ([`crate::mjoelner`]).
    Mjoelner(Mjoelner),
    /// The Hugin+ ([`crate::hugin`]).
    Hugin(Hugin),
}

impl RfDie {
    /// The model a board's part names by `key`, out of reset, a version register answering `version` (the Helgo's;
    /// the Mjoelner's and the Hugin+'s code reads none); `None` when this crate has no model for the key.
    #[must_use]
    pub fn of(key: &str, version: u8) -> Option<RfDie> {
        match key {
            helgo::MODEL_KEY => Some(RfDie::Helgo(Helgo::new(&HelgoConfig { version }))),
            hagar::MODEL_KEY => Some(RfDie::Hagar(Hagar::default())),
            mjoelner::MODEL_KEY => Some(RfDie::Mjoelner(Mjoelner::new())),
            hugin::MODEL_KEY => Some(RfDie::Hugin(Hugin::new())),
            _ => None,
        }
    }

    /// Its model's key.
    #[must_use]
    pub const fn model_key(&self) -> &'static str {
        match self {
            RfDie::Helgo(_) => helgo::MODEL_KEY,
            RfDie::Hagar(_) => hagar::MODEL_KEY,
            RfDie::Mjoelner(_) => mjoelner::MODEL_KEY,
            RfDie::Hugin(_) => hugin::MODEL_KEY,
        }
    }

    /// Its model's section leaf.
    #[must_use]
    pub const fn section(&self) -> Leaf {
        match self {
            RfDie::Helgo(_) => helgo::SECTION,
            RfDie::Hagar(_) => hagar::SECTION,
            RfDie::Mjoelner(_) => mjoelner::SECTION,
            RfDie::Hugin(_) => hugin::SECTION,
        }
    }

    /// One transfer on the serial bus: `addr` the frame's 6-bit address field (bit 0 set for a read), `bits` the data's
    /// length, `data` what a write carries. A read's answer; `None` for a write, or when the die does not answer.
    pub fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        match self {
            RfDie::Helgo(h) => h.transfer(addr, bits, data),
            RfDie::Hagar(h) => h.transfer(addr, bits, data),
            RfDie::Mjoelner(m) => m.transfer(addr, bits, data),
            RfDie::Hugin(h) => h.transfer(),
        }
    }

    /// Whether its model takes whole 24-bit words ([`RfDie::word`]) in place of the frames with an address field
    /// ([`RfDie::transfer`]): the Hugin+'s alone.
    #[must_use]
    pub const fn takes_words(&self) -> bool {
        matches!(self, RfDie::Hugin(_))
    }

    /// One whole word, to a die that takes them ([`RfDie::takes_words`]); nothing to another.
    pub fn word(&mut self, word: u32) {
        match self {
            RfDie::Hugin(h) => h.word(word),
            RfDie::Helgo(_) | RfDie::Hagar(_) | RfDie::Mjoelner(_) => {}
        }
    }

    /// Whether its model takes what the SCU sends at each `SCSBFTCR` match (`ngfxe_ip_upp::scu::Scu::scheduled`, and
    /// for the Hugin+ `ngfxe_ip_upp::scu::Scu::scheduled_word`): the Mjoelner's and the Hugin+'s do; the Helgo's tune
    /// rules stand in for them ([`RfDie::rx_tuned`], [`RfDie::tx_tuned`]; the known limitation
    /// `ngfxe-node-upp::helgo-scheduled`). The HAGAR takes its frames by a path of its own, the node's once the CTSI's
    /// serial compare count moves (`ngfxe_ip_upp::scu::Scu::scheduled_write`).
    #[must_use]
    pub const fn takes_scheduled(&self) -> bool {
        matches!(self, RfDie::Mjoelner(_) | RfDie::Hugin(_))
    }

    /// A frame the SCU sends at its scheduled time, as [`RfDie::transfer`]'s write: `addr` the address field, `bits`
    /// the length, `data` the data. Taken by a model that takes scheduled frames ([`RfDie::takes_scheduled`]); the
    /// Hugin+'s scheduled words come through [`RfDie::word`].
    pub fn scheduled(&mut self, addr: u8, bits: u8, data: u32) {
        match self {
            RfDie::Mjoelner(m) => m.scheduled(addr, bits, data),
            RfDie::Hagar(h) => {
                let _ = h.transfer(addr, bits, data);
            }
            RfDie::Helgo(_) | RfDie::Hugin(_) => {}
        }
    }

    /// The reset input's level, `held` when the line holds the die in reset.
    pub fn set_reset(&mut self, held: bool) {
        match self {
            RfDie::Helgo(h) => h.set_reset(held),
            RfDie::Hagar(h) => h.set_reset(held),
            RfDie::Mjoelner(m) => m.set_reset(held),
            RfDie::Hugin(h) => h.set_reset(held),
        }
    }

    /// The carrier a receive window hears through the die: its band and ARFCN, or `None` when it names none.
    #[must_use]
    pub fn rx_tuned(&self, programs: &impl Programs) -> Option<(Band, u16)> {
        match self {
            RfDie::Helgo(h) => helgo_tune(h, programs),
            RfDie::Hagar(h) => h.tuned(),
            RfDie::Mjoelner(m) => m.rx_tuned(),
            RfDie::Hugin(h) => h.rx_tuned(),
        }
    }

    /// The carrier a transmit window sends on: its band and the ARFCN whose uplink it is, or `None` when it names
    /// none.
    #[must_use]
    pub fn tx_tuned(&self, programs: &impl Programs) -> Option<(Band, u16)> {
        match self {
            RfDie::Helgo(h) => helgo_tune(h, programs),
            RfDie::Hagar(h) => h.transmit_tuned(),
            RfDie::Mjoelner(m) => m.tx_tuned(),
            RfDie::Hugin(h) => h.tx_tuned(),
        }
    }

    /// The receiver's gain in dB, once the die has been given one.
    #[must_use]
    pub fn gain_db(&self) -> Option<i32> {
        match self {
            RfDie::Helgo(h) => h.gain(),
            RfDie::Hagar(h) => h.gain(),
            RfDie::Mjoelner(m) => m.gain(),
            RfDie::Hugin(h) => h.gain(),
        }
    }

    /// The Helgo, when the die is one (for instruments and trials).
    #[must_use]
    pub const fn helgo(&self) -> Option<&Helgo> {
        match self {
            RfDie::Helgo(h) => Some(h),
            RfDie::Hagar(_) | RfDie::Mjoelner(_) | RfDie::Hugin(_) => None,
        }
    }

    /// The HAGAR, when the die is one (its receive program's tracking words, the scheduled frame).
    #[must_use]
    pub const fn hagar(&self) -> Option<&Hagar> {
        match self {
            RfDie::Hagar(h) => Some(h),
            RfDie::Helgo(_) | RfDie::Mjoelner(_) | RfDie::Hugin(_) => None,
        }
    }

    /// The Mjoelner, when the die is one (for instruments and trials).
    #[must_use]
    pub const fn mjoelner(&self) -> Option<&Mjoelner> {
        match self {
            RfDie::Mjoelner(m) => Some(m),
            RfDie::Helgo(_) | RfDie::Hagar(_) | RfDie::Hugin(_) => None,
        }
    }

    /// The Hugin+, when the die is one (for instruments and trials).
    #[must_use]
    pub const fn hugin(&self) -> Option<&Hugin> {
        match self {
            RfDie::Hugin(h) => Some(h),
            RfDie::Helgo(_) | RfDie::Hagar(_) | RfDie::Mjoelner(_) => None,
        }
    }

    /// The model's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match self {
            RfDie::Helgo(h) => h.report(f),
            RfDie::Hagar(h) => h.report(f),
            RfDie::Mjoelner(m) => m.report(f),
            RfDie::Hugin(h) => h.report(f),
        }
    }
}

impl Visit for RfDie {
    fn visit(&mut self, v: &mut dyn Visitor) {
        match self {
            RfDie::Helgo(h) => h.visit(v),
            RfDie::Hagar(h) => h.visit(v),
            RfDie::Mjoelner(m) => m.visit(v),
            RfDie::Hugin(h) => h.visit(v),
        }
    }
}

/// Helgo's tune, for both paths \[S\]: the die's own ([`Helgo::tuned`]), unless register 2 holds a transmit word (one
/// only the TX program writes), which names no band; then the divider's channel in the band of the RX program's last
/// register-2 word ([`Helgo::transmit_tuned`]). The receive path needs this too \[C:run\]: the later DSP generation
/// starts its TX FSM before the receive window of the frame it transmits in (RH-37 06.22, entry `0x43`), and tuning by
/// the word itself heard a quiet carrier in every frame that sent a PDCH block.
fn helgo_tune(h: &Helgo, programs: &impl Programs) -> Option<(Band, u16)> {
    let band = helgo::REG_BAND;
    let transmit_word = h
        .reg(band)
        .is_some_and(|w| programs.rf_writes(true, band, w) && !programs.rf_writes(false, band, w));
    h.transmit_tuned(transmit_word, programs.rf_last(false, band))
}
