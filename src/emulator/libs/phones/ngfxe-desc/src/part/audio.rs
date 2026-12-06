// SPDX-License-Identifier: MPL-2.0

//! Audio parts (L6): a loudspeaker amplifier, and a codec chip beside the baseband. DCT-3's COBBA holds the audio codec
//! and the radio's I/Q converters on a chip beside the power companion (DCT-4's UEM holds them on its own die); it
//! attaches at its line's point (`MadPoint::Codec`, [`Role::Codec`](crate::part::Role::Codec)).

use crate::digest::digest_fields;
use crate::fact::Fact;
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
#[derive(Clone, Copy, Debug)]
pub struct AmplifierPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The model of its enable.
    pub model: Fact<ModelKey>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(CodecPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(AmplifierPart { name => "name", nokia_code => "nokia-code", model => "model" });
