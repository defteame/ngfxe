// SPDX-License-Identifier: MPL-2.0

//! The Retu lineage: BB5's start-up and reset companion (RTC, ADC, watchdog, SIM and audio) on CBUS with a fixed 16-bit
//! data phase. One register map is one lineage, so its partner Tahvo is another
//! ([`companion::tahvo`](crate::companion::tahvo)). **VILMA, AVILMA and AVILMAS** have Retu's register map, so they are
//! Retu revisions (Retu's role beside BETTY on the later BB5 boards): a public driver reads VILMA through Retu's
//! register file, telling it apart by one bit of its revision register \[W\], and its phones' cores name the driver
//! `hw_retu.c` \[C:fw\]. Gazoo (the late boards' single PMIC) and Pearl, its pin-compatible alternative, are another
//! lineage. Reached only through [`CompanionFacts::Retu`](crate::part::CompanionFacts::Retu) (the chip-names rule).

use crate::digest::digest_fields;
use crate::fact::Fact;

/// A Retu part's facts.
#[derive(Clone, Copy, Debug)]
pub struct RetuFacts {
    /// Its CBUS device address.
    pub cbus_device: Fact<u8>,
    /// The width of a CBUS frame's data phase, in bits.
    pub cbus_data_bits: Fact<u8>,
}

// The machine digest's entries (`crate::digest`); `CompanionFacts` writes the lineage's key.

digest_fields!(RetuFacts { cbus_device => "cbus-device", cbus_data_bits => "cbus-data-bits" });
