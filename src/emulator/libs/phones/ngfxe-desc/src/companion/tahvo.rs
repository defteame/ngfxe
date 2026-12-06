// SPDX-License-Identifier: MPL-2.0

//! The Tahvo lineage: BB5's second companion beside Retu (core supply, charging, the USB/FBUS level shifters, the LED
//! driver) on CBUS with a fixed 16-bit data phase. Its register map differs from Retu's, so it is a separate lineage.
//! **BETTY**, VILMA's partner, has Tahvo's register map, so it is a Tahvo revision: a public driver reads it through
//! Tahvo's register file, telling it apart by one bit of its revision register \[W\], and its phones' cores name the
//! driver `hw_tahvo.c` \[C:fw\]. Reached only through [`CompanionFacts::Tahvo`](crate::part::CompanionFacts::Tahvo)
//! (the chip-names rule).

use crate::digest::digest_fields;
use crate::fact::Fact;

/// A Tahvo part's facts.
#[derive(Clone, Copy, Debug)]
pub struct TahvoFacts {
    /// Its CBUS device address.
    pub cbus_device: Fact<u8>,
    /// The width of a CBUS frame's data phase, in bits.
    pub cbus_data_bits: Fact<u8>,
}

// The machine digest's entries (`crate::digest`); `CompanionFacts` writes the lineage's key.

digest_fields!(TahvoFacts { cbus_device => "cbus-device", cbus_data_bits => "cbus-data-bits" });
