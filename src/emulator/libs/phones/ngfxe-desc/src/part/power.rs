// SPDX-License-Identifier: MPL-2.0

//! Power parts: the battery pack a board is sold with, a charging switch beside the power companion (DCT-3's CHAPS),
//! a current gauge on the power companion's control bus and the memory card's supply and level shifter.

use crate::digest::digest_fields;
use crate::fact::Fact;
use crate::part::ModelKey;

/// A battery pack.
#[derive(Clone, Copy, Debug)]
pub struct BatteryPack {
    /// The pack's type name as printed on it (`"BLD-3"`).
    pub name: &'static str,
    /// The rated capacity, in mAh.
    pub capacity_mah: Fact<u32>,
    /// The cell's internal resistance, in mΩ.
    pub r_int_mohm: Fact<u32>,
}

/// A charging switch: passes the charger's current to the battery under the power companion's control (DCT-3's CHAPS,
/// on CCONT's charger control). It sits on the companion's pins, not on a point of the die.
#[derive(Clone, Copy, Debug)]
pub struct ChargerPart {
    /// The parts list's name for it (`"Chaps v2.0"`).
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// A current gauge: a part on the power companion's control bus that counts the battery's current through a sense
/// resistor.
#[derive(Clone, Copy, Debug)]
pub struct CurrentGaugePart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The model of its registers.
    pub model: Fact<ModelKey>,
}

/// The supply of an MMC socket, with the level shifter to its host where it has one. Its enable lines and their use
/// belong to the board's attachment point.
#[derive(Clone, Copy, Debug)]
pub struct MmcInterfacePart {
    /// The part's name.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(BatteryPack { name => "name", capacity_mah => "capacity-mah", r_int_mohm => "r-int-mohm" });

digest_fields!(ChargerPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(CurrentGaugePart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(MmcInterfacePart { name => "name", nokia_code => "nokia-code" });
