// SPDX-License-Identifier: MPL-2.0

//! The two records ngfxe's factory writes on the 8310 ([`SETTINGS_NHM7`]): its own setting *Auto-update of date and
//! time*, On, and a record a new phone has that the factory set does not write, the SIM card of the voice tags.
//!
//! Its store is of the older format's earlier form ([`crate::shared::settings`]), records of form 2. It keeps the
//! setting as the later phones do, item 8 of record 96/0 in ten words, but only from the first time the setting is
//! changed: 06.20 writes the record's first copy then, in its store's one page, each other word its own default
//! \[C:run: the store after the setting is changed in the menus, against a run that opens the setting and leaves it\].
//! The factory writes that first copy, On.
//!
//! The card of the voice tags, none yet. 06.20 keeps the serial number of the SIM card whose names have the phone's
//! voice tags in record 66/26, ten bytes as EF_ICCID holds them, and compares it with the card in the phone. It keeps a
//! tag for a name on the card, and finds the name by it, only where the two are the same or the record names none yet,
//! each byte FF; the first such tag puts the card's number there. Without the record it takes every card for another
//! one, and never writes the record itself. Nokia's full factory set writes it, none yet; the set of user data that the
//! factory sends the 8310 does not \[C:run: the store after each\]. So the factory writes it. The names in the phone's
//! own memory do not ask for it.

use ngfxe_desc::{MadePayload, MadeRecord};

/// Why the 8310's two records are written: the evidence its build's `settings` carries.
pub const SETTINGS_NHM7_WHY: &str = "set On so the phone takes the network's time, ngfxe's choice; Nokia's default is \
                                     Off: record 96/0's item 8 (Off 3, On 1, Confirm first 2), which 06.20 writes \
                                     the first time the setting is changed, its other words the firmware's own; the \
                                     store before and after the setting is changed in the menus written out and \
                                     compared, against a run that opens the setting and leaves it [C:run] \
                                     (ngfxe:tests/scenarios/scenarios.toml, network-time). Record 66/26, the card \
                                     whose names have voice tags: none yet, each byte FF, as Nokia's full factory \
                                     set writes it and the set of user data does not; without it no voice tag of a \
                                     name on the card is kept [C:run] (ngfxe:tests/scenarios/scenarios.toml, \
                                     voice-tag-sim). ngfxe_products_upp::products::nhm7::settings";

/// The 8310's records. *Auto-update of date and time* On, in ten words: its first copy, as 06.20 writes it. Then the
/// SIM card whose names have the phone's voice tags: none yet.
pub static SETTINGS_NHM7: [MadeRecord; 2] = [
    MadeRecord {
        id: 96,
        sub: 0,
        payload: MadePayload::Words(&[
            0x0000, 0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x0005, 0x0005, 0x0001, 0x001E,
        ]),
    },
    MadeRecord {
        id: 66,
        sub: 26,
        payload: MadePayload::Bytes(&[0xFF; 10]),
    },
];

#[cfg(test)]
mod tests {
    use super::SETTINGS_NHM7;
    use crate::shared::settings::assert_on;

    /// The setting's word is On in the 8310's record, ten words long.
    #[test]
    fn the_record_sets_auto_update_on() {
        assert_on(&SETTINGS_NHM7[0], 10);
    }

    /// The 8310's card of the voice tags: a card's serial number long, and none.
    #[test]
    fn a_new_8310_knows_no_card_of_voice_tags() {
        let r = &SETTINGS_NHM7[1];
        assert_eq!((r.id, r.sub, r.len()), (66, 26, 10));
        assert!(r.bytes().all(|b| b == 0xFF), "no card yet");
    }
}
