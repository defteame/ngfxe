// SPDX-License-Identifier: MPL-2.0

//! The CCONT lineage: DCT-3's power companion (regulators, SIM interface, real-time clock, A/D converters and
//! watchdog) on the MAD's serial bus beside the display. DCT-4's UEM merges it with the codec and the charger switch;
//! on a DCT-3 board those two are **separate chips**, so parts of the node, not companions: COBBA a
//! [`CodecPart`](crate::part::CodecPart), CHAPS a [`ChargerPart`](crate::part::ChargerPart). A DCT-3 node lists CCONT
//! alone in [`Node::companions`](crate::node::Node::companions). Reached only through
//! [`CompanionFacts::Ccont`](crate::part::CompanionFacts::Ccont) (the chip-names rule).

use crate::digest::digest_fields;
use crate::fact::Fact;

/// A CCONT part's facts: its A/D converters and watchdog.
#[derive(Clone, Copy, Debug)]
pub struct CcontFacts {
    /// The A/D converters' result width, in bits.
    pub adc_bits: Fact<u8>,
    /// The watchdog's period from power-up, in seconds: what the counter is reset to before the MCU writes it.
    pub watchdog_s: Fact<u16>,
}

// The machine digest's entries (`crate::digest`); `CompanionFacts` writes the lineage's key.

digest_fields!(CcontFacts { adc_bits => "adc-bits", watchdog_s => "watchdog-s" });
