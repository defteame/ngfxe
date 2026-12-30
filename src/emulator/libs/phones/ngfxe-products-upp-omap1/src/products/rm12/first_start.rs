// SPDX-License-Identifier: MPL-2.0

//! What the factory presses at a new 7710's first start (`PackageRule::first_start`), as a person would.
//!
//! The phone first asks for its touch screen to be calibrated: four marks, one after the other, each touched at its
//! middle. A real one stores no values before that either \[C:fw: no file of the package holds them\]. Then comes one
//! page of the start-up assistant, "Setup, Auto-update": whether the phone takes its date and time from the network,
//! which a new 7710 has off. It is switched on; the page says that the time is "not available", as no network is there.
//! Then Finish, and Finish again to the question whether to save. The phone shows its desk \[C:run\].
//!
//! There it is switched off, as its person does it: the power key opens the list of profiles with "Switch off!" marked,
//! and OK takes that. The modem's power chip stays on, the engine puts its display to sleep and sleeps itself
//! \[C:run\]. What a new phone gets from its SIM card, the message centre among it, it has from its second start on
//! \[C:run\], which is the first of the phone made from the die.
//!
//! The clock is the power chip's, which is no part of the die: a phone made from it has a new one. It takes the
//! network's date and time some ten seconds after its desk stands, and asks its person nothing. Where the network gives
//! none, it says "Date and time incorrect. Update settings?", as it does on every network with that box left empty
//! \[C:run\].
//!
//! The times leave room, as every change of the emulator moves a page by some seconds: the marks stand for 16 s before
//! the first touch, the assistant's page for 37 s, the desk for 60, and what answers a touch or a key, within a second,
//! for seven and more \[C:run\]. The marks are not to be touched too soon: with the last at 138.5 s the phone went to its
//! desk and left the assistant for its next start, with the last at any of nine times from 143 to 161 s it asked at once
//! \[C:run\]. The display's light goes out 30 s after the last touch or key, and the next touch only lights it
//! \[C:run\], so an empty place is touched first where the wait is longer.

use ngfxe_desc::{FirstKey, FirstStartRule};

const fn touch(after_ms: u32, x: u16, y: u16) -> FirstKey {
    FirstKey::touch(after_ms, x, y)
}

/// A place where neither the assistant's page nor the desk has anything.
const fn light(after_ms: u32) -> FirstKey {
    FirstKey::light(after_ms, 430, 20)
}

/// The 7710's: its touch screen, and the power key.
static RM12: [FirstKey; 11] = [
    // the four marks
    touch(136_000, 64, 32),
    touch(8_000, 576, 288),
    touch(8_000, 64, 288),
    touch(8_000, 576, 32),
    // "Setup, Auto-update": its box, empty in a new phone, so that the network sets the clock and its person is not
    // asked to; Finish, and Finish to "will save the changes"
    light(50_000),
    touch(5_000, 147, 146),
    touch(10_000, 573, 246),
    touch(10_000, 264, 240),
    // the desk: the list of profiles, "Switch off!" marked, and its OK
    light(65_500),
    FirstKey::key(5_000, "power"),
    touch(10_000, 207, 247),
];

/// The 7710's first start. The clock it leaves is not the die's, but the network sets a new one.
pub(super) const RM12_RULE: FirstStartRule = FirstStartRule {
    keys: &RM12,
    clock: None,
    switches_off: true,
    first_use: &super::first_use::RM12,
};

/// How the presses are known, and what a new clock chip asks for.
pub(super) const FIRST_START: &str = "ngfxe runs of 2.300 with both processors on the Euro1 variant, the eleven \
                                      presses in two runs of the same bytes, each page looked at: the desk in \
                                      English, \"Auto-update\" on, then the phone switched off; the next start with \
                                      a new clock chip asks nothing and has the network's date and time, and asks \
                                      for them where the network gives none [C:run] \
                                      (ngfxe:tests/tests/omap1_factory.rs)";
