// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own settings, which the factory writes on every die of a build (`BuildPins::settings`): where ngfxe
//! chooses otherwise than Nokia's factory did, and a record a new phone has that the factory set does not write.
//!
//! Auto-update of date and time, On. The network sends its time after each registration (MM INFORMATION's 10.5.3.9),
//! and a phone takes it where this setting says so: On sets the clock silently, Confirm first asks, Off (the firmware's
//! default, as Nokia's phones left the factory) takes nothing. ngfxe's phones leave its factory with it On, so a new
//! phone shows the date and time once it registers, with nothing set by hand.
//!
//! The setting is item 8 of permanent-memory record 96/0, the phone's time and date settings: a word, Off 3, On 1,
//! Confirm first 2. Every build writes the record when the setting is changed in its menus (Settings › Time and date
//! settings › Auto-update of date & time), each word its own default but that one; measured on each build, the
//! record before and after written out and compared \[C:run\]. The record's length is its build's: ten words where
//! the menus are the 04.08 6220's, the 6610i's, the 7250i's and the 3100's, twelve where they are the 06.34 6220's,
//! the 3220's, the 5140's and the 6020's, two more words of the firmware's own. The 3220 keeps no such record until the setting
//! is first changed. The factory writes the record after its factory set, which sets it back to the firmware's own
//! (`ngfxe_emu_factory`'s stage C), as the phone writes a record again.
//!
//! The 2300's, the 1600's and the 1100's stores are of an older format, pages that open with `PMMCAT`. There the
//! setting is a word of record 0x16/0, Off 0, Confirm first 1, On 2: word 23 of 61 on the 2300, word 27 of 81 on the
//! 1600, word 23 of 58 on the 1100, counted from 0. The factory writes the record as the factory set leaves it, that
//! word On, as those phones write it when the setting is changed \[C:run\]. One more word moves as the phone runs,
//! whatever the setting (word 18 on the 2300 and the 1100, 21 on the 1600, 0 to 1, left Off too): the phone writes it
//! itself, so the factory leaves it.
//!
//! The 8310's store is of that format's earlier form, records of form 2. It keeps the setting as the later phones do,
//! item 8 of record 96/0 in ten words, but only from the first time the setting is changed: 06.20 writes the record's
//! first copy then, in its store's one page, each other word its own default \[C:run: the store after the setting is
//! changed in the menus, against a run that opens the setting and leaves it\]. The factory writes that first copy, On.
//! The 6230 keeps Nokia's Off: its store is little-endian.
//!
//! The 8310's card of the voice tags, none yet. 06.20 keeps the serial number of the SIM card whose names have the
//! phone's voice tags in record 66/26, ten bytes as EF_ICCID holds them, and compares it with the card in the phone. It
//! keeps a tag for a name on the card, and finds the name by it, only where the two are the same or the record names
//! none yet, each byte FF; the first such tag puts the card's number there. Without the record it takes every card for
//! another one, and never writes the record itself. Nokia's full factory set writes it, none yet; the set of user data
//! that the factory sends the 8310 does not \[C:run: the store after each\]. So the factory writes it. The names in the
//! phone's own memory do not ask for it.

use ngfxe_desc::{MadePayload, MadeRecord};

/// Why the setting is written: the evidence a build's `settings` carries.
pub const AUTO_UPDATE_WHY: &str = "set On so the phone takes the network's time, ngfxe's choice; Nokia's default is Off: \
                                   record 96/0's item 8 (Off 3, On 1, Confirm first 2), the other words the firmware's \
                                   own as it writes the record when the setting is changed [C:run] \
                                   (ngfxe:tests/scenarios/scenarios.toml, network-time; \
                                   ngfxe_products_upp::shared::settings)";

/// *Auto-update of date and time* On, in a record of ten words.
pub static AUTO_UPDATE_10: [MadeRecord; 1] = [MadeRecord {
    id: 96,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x000A, 0x0005, 0x0001, 0x001E,
    ]),
}];

/// *Auto-update of date and time* On, in a record of twelve words.
pub static AUTO_UPDATE_12: [MadeRecord; 1] = [MadeRecord {
    id: 96,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x000A, 0x000A, 0x0001, 0x001E, 0x003F, 0x0064,
    ]),
}];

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
                                     voice-tag-sim). ngfxe_products_upp::shared::settings";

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

/// Why the setting is written on a phone of the older store: the evidence its build's `settings` carries.
pub const AUTO_UPDATE_OLDER_WHY: &str = "set On so the phone takes the network's time, ngfxe's choice; Nokia's default \
                                         is Off: record 0x16/0's word, Off 0, Confirm first 1, On 2, the other words \
                                         as the factory set leaves them; the record before and after the setting is \
                                         changed in the menus written out and compared [C:run] \
                                         (ngfxe:tests/scenarios/scenarios.toml, network-time; \
                                         ngfxe_products_upp::shared::settings)";

/// *Auto-update of date and time* On, in the 2300's record: word 23 of 61, the rest as 08.11's factory set leaves it.
pub static AUTO_UPDATE_RM4: [MadeRecord; 1] = [MadeRecord {
    id: 0x16,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0044, 0x0000, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0002, 0x0006, 0x0006, 0x0000, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0011, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0067, 0x0000, 0x0067, 0x0000, 0x0000, 0x001E, 0x0000, 0x0000, 0x0000, 0x0000,
        0x0000, 0x0001, 0x0000, 0x0000, 0x0000,
    ]),
}];

/// *Auto-update of date and time* On, in the 1600's record: word 27 of 81, the rest as 07.02's factory set leaves it.
pub static AUTO_UPDATE_RH64: [MadeRecord; 1] = [MadeRecord {
    id: 0x16,
    sub: 0,
    payload: MadePayload::Words(&[
        0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0055, 0x0001, 0x0000,
        0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0002,
        0x0006, 0x0006, 0x0006, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000,
        0x0000, 0x0011, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0003, 0x006E, 0x0000,
        0x006E, 0x0000, 0x0000, 0x001E, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0000,
        0x0000, 0x0001, 0x0000, 0x0000, 0x0000, 0x0001, 0x0005, 0x0000, 0x0000, 0x0000, 0x0000,
    ]),
}];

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
    use super::*;

    /// The setting's word is On in the records of 96/0, and each is the length its builds' record is.
    #[test]
    fn the_records_set_auto_update_on() {
        for (r, words) in [
            (&AUTO_UPDATE_10[0], 10),
            (&AUTO_UPDATE_12[0], 12),
            (&SETTINGS_NHM7[0], 10),
        ] {
            assert_eq!((r.id, r.sub, r.len()), (96, 0, words * 2));
            assert_eq!(
                (r.bytes().nth(16), r.bytes().nth(17)),
                (Some(0x00), Some(0x01)),
                "item 8: On"
            );
        }
    }

    /// The 8310's card of the voice tags: a card's serial number long, and none.
    #[test]
    fn a_new_8310_knows_no_card_of_voice_tags() {
        let r = &SETTINGS_NHM7[1];
        assert_eq!((r.id, r.sub, r.len()), (66, 26, 10));
        assert!(r.bytes().all(|b| b == 0xFF), "no card yet");
    }

    /// The older store's records: On in the setting's word, and each the length its build's record is.
    #[test]
    fn the_older_records_set_auto_update_on() {
        for (r, words, at) in [
            (&AUTO_UPDATE_RM4[0], 61, 23),
            (&AUTO_UPDATE_RH64[0], 81, 27),
            (&AUTO_UPDATE_RH18[0], 58, 23),
        ] {
            assert_eq!((r.id, r.sub, r.len()), (0x16, 0, words * 2));
            assert_eq!(
                (r.bytes().nth(at * 2), r.bytes().nth(at * 2 + 1)),
                (Some(0x00), Some(0x02)),
                "word {at}: On"
            );
        }
    }
}
