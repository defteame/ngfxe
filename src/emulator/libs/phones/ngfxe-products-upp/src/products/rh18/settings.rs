// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own setting on the 1100: *Auto-update of date and time*, On ([`AUTO_UPDATE_RH18`]), in a record of the older
//! store ([`crate::shared::settings`]).

use ngfxe_desc::{MadePayload, MadeRecord};

/// *Auto-update of date and time* On, in the 1100's record: word 23 of 58, the rest as 08.11's factory set leaves it.
pub static AUTO_UPDATE_RH18: [MadeRecord; 1] = [MadeRecord {
    id: 0x16,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0044, 0x0000, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0002, 0x0006, 0x0006, 0x0006, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0011, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000,
        0x0000, 0x0000, 0x0000, 0x001E, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000,
        0x0000, 0x0000,
    ]),
}];

#[cfg(test)]
mod tests {
    use super::AUTO_UPDATE_RH18;
    use crate::shared::settings::assert_older_on;

    /// On in the setting's word of the 1100's record, and the record its build's length.
    #[test]
    fn the_record_sets_auto_update_on() {
        assert_older_on(&AUTO_UPDATE_RH18[0], 58, 23);
    }
}
