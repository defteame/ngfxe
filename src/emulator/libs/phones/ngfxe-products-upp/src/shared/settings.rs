// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own settings, which the factory writes on every die of a build (`BuildPins::settings`): where ngfxe
//! chooses otherwise than Nokia's factory did.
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
//! The 8310 keeps the setting in a record of its own ([`crate::products::nhm7::settings`]), and each of the three older
//! phones has its record in its folder (`products/<slug>/settings.rs`).
//!
//! The 6230 has the twelve words too, with its own settings in `ngfxe-products-tiku`.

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

/// Why the setting is written on a phone of the older store: the evidence its build's `settings` carries.
pub const AUTO_UPDATE_OLDER_WHY: &str = "set On so the phone takes the network's time, ngfxe's choice; Nokia's default \
                                         is Off: record 0x16/0's word, Off 0, Confirm first 1, On 2, the other words \
                                         as the factory set leaves them; the record before and after the setting is \
                                         changed in the menus written out and compared [C:run] \
                                         (ngfxe:tests/scenarios/scenarios.toml, network-time; \
                                         ngfxe_products_upp::shared::settings)";

/// A record of the older store with the setting On, for the phones' tests: its length and its word `at`.
#[cfg(test)]
pub(crate) fn assert_older_on(r: &MadeRecord, words: usize, at: usize) {
    assert_eq!((r.id, r.sub, r.len()), (0x16, 0, words * 2));
    assert_eq!(
        (r.bytes().nth(at * 2), r.bytes().nth(at * 2 + 1)),
        (Some(0x00), Some(0x02)),
        "word {at}: On"
    );
}

/// A record 96/0 with the setting On, for the tests here and the 8310's: its length and its item 8.
#[cfg(test)]
pub(crate) fn assert_on(r: &MadeRecord, words: usize) {
    assert_eq!((r.id, r.sub, r.len()), (96, 0, words * 2));
    assert_eq!(
        (r.bytes().nth(16), r.bytes().nth(17)),
        (Some(0x00), Some(0x01)),
        "item 8: On"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The setting's word is On in the records of 96/0, and each is the length its builds' record is.
    #[test]
    fn the_records_set_auto_update_on() {
        assert_on(&AUTO_UPDATE_10[0], 10);
        assert_on(&AUTO_UPDATE_12[0], 12);
    }
}
