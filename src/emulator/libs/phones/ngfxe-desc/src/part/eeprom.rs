// SPDX-License-Identifier: MPL-2.0

//! The serial EEPROM (L6): a separate part holding a unit's records (tuning, settings, the user's short memory) on a
//! serial bus the MCU drives. It is a handset medium (`MediaSource::Handset`), never an image's. Ten-odd DCT-3 product
//! types fit one (the product catalog's item `eeprom-serial`); the rest keep these records in a flash region. It
//! attaches at its line's point (`MadPoint::Eeprom`, [`Role::Eeprom`](crate::part::Role::Eeprom)).

use crate::digest::digest_fields;
use crate::fact::Fact;
use crate::part::ModelKey;

/// A serial EEPROM part.
#[derive(Clone, Copy, Debug)]
pub struct EepromPart {
    /// The parts list's words for it.
    pub title: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its capacity, in bytes.
    pub bytes: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(EepromPart { nokia_code => "nokia-code", bytes => "bytes", model => "model" } skip { title });
