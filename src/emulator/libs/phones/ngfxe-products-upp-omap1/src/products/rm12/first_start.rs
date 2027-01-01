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
//!
//! Each press is held to its page, by the part of the display that says which it is: without the marks, which grow and
//! shrink, and without the time \[C:run\].

use ngfxe_desc::{Field, FirstKey, FirstStartRule, Shown};

const fn touch(after_ms: u32, x: u16, y: u16) -> FirstKey {
    FirstKey::touch(after_ms, x, y)
}

/// A place where neither the assistant's page nor the desk has anything.
const fn light(after_ms: u32) -> FirstKey {
    FirstKey::light(after_ms, 430, 20)
}

/// The part `columns` and `rows` of the display, whose pixels have the digest `sha256`.
const fn part(columns: (u16, u16), rows: (u16, u16), sha256: &'static str) -> Shown {
    Shown { columns, rows, sha256 }
}

/// The line that says which mark is asked for.
const fn mark(sha256: &'static str) -> Shown {
    part((15, 625), (140, 180), sha256)
}

/// The text of "Setup, Auto-update" and its box.
const fn setup(sha256: &'static str) -> Shown {
    part((10, 505), (52, 300), sha256)
}

/// Its box empty, as a new phone has it.
const EMPTY_BOX: Shown = setup("cf56f18647f984ff732c8636bfe21f28eede21f4fbe6b8a9fd89a3d92bbb02fc");

/// Its box ticked, "Auto-update of date and time not available" below.
const TICKED_BOX: Shown = setup("2f3adabeb5eb1103a601436de9bcd801910583abb38e9981af790083b63f7e1e");

/// The question whether to save the changes, "Finish" at its left.
const QUESTION: Shown = part(
    (100, 540),
    (56, 266),
    "34540b851178551e4db72ce23681805be6b437a79a347ef6febc1d115e7bc360",
);

/// The desk's name, "Desk, All": a list over it covers its lower edge.
const DESK: Shown = part(
    (20, 290),
    (10, 46),
    "9a654be9b74476820cb4f584347ca783826181905a8a05f20ad5269fa31f2287",
);

/// The list of profiles, "Switch off!" marked.
const PROFILES: Shown = part(
    (70, 570),
    (45, 270),
    "e945ca687adfaa6185fcd2b14cbdaf41745a36bfda97980397a3dd55f4359b62",
);

/// The 7710's: its touch screen, and the power key.
static RM12: [FirstKey; 11] = [
    // the four marks
    touch(136_000, 64, 32).on(mark("1602515647f22d9f2f3f401c0a5b526e7e7baf523da11bfa15db71663692d753")),
    touch(8_000, 576, 288).on(mark("edbf82ab9b0f491a37b1460aab3705ca3c097c0deec015fa1f4ef76f3293e641")),
    touch(8_000, 64, 288).on(mark("49a3fdfa24e646fd0fabdce4ac8cc5917e818155295b0fb60bb95121b126dbb5")),
    touch(8_000, 576, 32).on(mark("5987e3aefee10cb8bddc65bf9f32aa97daf4bbe77989f9b926ff12ad7803cc78")),
    // "Setup, Auto-update": its box, empty in a new phone, so that the network sets the clock and its person is not
    // asked to; Finish, and Finish to "will save the changes"
    light(50_000).on(EMPTY_BOX),
    touch(5_000, 147, 146).on(EMPTY_BOX),
    touch(10_000, 573, 246).on(TICKED_BOX),
    touch(10_000, 264, 240).on(QUESTION),
    // the desk: the list of profiles, "Switch off!" marked, and its OK
    light(65_500).on(DESK),
    FirstKey::key(5_000, "power").on(DESK),
    touch(10_000, 207, 247).on(PROFILES),
];

/// The box of "Setup, Auto-update": the only thing of its colour in the page's text, which stands above it in as many
/// lines as its language takes.
const BOX: Field = Field {
    columns: (10, 505),
    rows: (52, 300),
    rgb: [255, 222, 139],
};

/// The same for another version or variant. The marks and the page's "Finish" stand at the same places at the same times
/// in every one of them. The texts of the questions have other lengths, so their buttons are taken by the phone's own
/// OK key, which takes the marked one \[C:run\].
static RM12_OTHERS: [FirstKey; 11] = [
    touch(136_000, 64, 32),
    touch(8_000, 576, 288),
    touch(8_000, 64, 288),
    touch(8_000, 576, 32),
    light(50_000),
    FirstKey::touch_field(5_000, BOX),
    touch(10_000, 573, 246),
    FirstKey::key(10_000, "select"),
    // the desk, before the phone locks its keys and its touch screen, two minutes after the last of them
    light(65_500),
    FirstKey::key(5_000, "power"),
    FirstKey::key(10_000, "select"),
];

/// The 7710's first start. The clock it leaves is not the die's, but the network sets a new one.
pub(super) const RM12_RULE: FirstStartRule = FirstStartRule {
    keys: &RM12,
    others: &RM12_OTHERS,
    clock: None,
    desk: Some(DESK),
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
