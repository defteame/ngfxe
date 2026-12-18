// SPDX-License-Identifier: MPL-2.0

//! Audio parts (L6): a loudspeaker amplifier, a buzzer, and a codec chip beside the baseband. DCT-3's COBBA holds the
//! audio codec and the radio's I/Q converters on a chip beside the power companion (DCT-4's UEM holds them on its own
//! die); it attaches at its line's point (`MadPoint::Codec`, [`Role::Codec`](crate::part::Role::Codec)). A buzzer is on
//! the power companion's own output: the companion's setup names it.

use crate::digest::digest_fields;
use crate::fact::{Fact, FactValue};
use crate::part::ModelKey;

/// A codec chip: the audio's converters and, on DCT-3, the radio's.
#[derive(Clone, Copy, Debug)]
pub struct CodecPart {
    /// The parts list's name for it (`"Cobba_gjp v4.1"`).
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// A loudspeaker amplifier: drives the power companion's or the codec's output into the loudspeaker; a die line shuts
/// it down.
///
/// Its gain and its level are not in the machine digest: the machine never hears itself.
#[derive(Clone, Copy, Debug)]
pub struct AmplifierPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The model of its enable.
    pub model: Fact<ModelKey>,
    /// Its voltage gain as the board sets it, Q16 (65,536 is 1 V/V).
    pub gain_q16: Fact<u32>,
    /// How much louder the phone's mix plays what it drives while it is on, Q16: its gain as heard beside the released
    /// phones, whose own output stages the mix does not play either. Unknown: as it comes.
    pub level_q16: Fact<u32>,
}

/// A buzzer: a small sounder the power companion drives with pulses. It gives back each overtone of a pulse at a
/// strength of its own, so what is heard is its response and not the pulse.
///
/// Not in the machine digest: the machine never hears itself, so snapshots and laid dies do not depend on it.
#[derive(Clone, Copy, Debug)]
pub struct BuzzerPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its response behind the phone's case.
    pub soft: Fact<&'static [BuzzerPoint]>,
    /// Its response on its own, as makers' data sheets draw it.
    pub bright: Fact<&'static [BuzzerPoint]>,
    /// How loud the phone's mix plays it: the peak, Q15, of a half-duty pulse's first overtone at the loudest pitch
    /// is 4/π of this.
    pub level: Fact<u16>,
}

/// A point of a buzzer's response, with a straight line of amplitude from each to the next: below the first point the
/// first's strength, past the last nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BuzzerPoint {
    /// The frequency, in Hz.
    pub hz: u16,
    /// How far below the loudest, in dB.
    pub down_db: u8,
}

impl FactValue for BuzzerPoint {}

// The machine digest's entries (`crate::digest`).

digest_fields!(CodecPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(AmplifierPart { name => "name", nokia_code => "nokia-code", model => "model" } skip { gain_q16, level_q16 });
