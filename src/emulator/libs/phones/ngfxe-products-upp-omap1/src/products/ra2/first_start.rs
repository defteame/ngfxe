// SPDX-License-Identifier: MPL-2.0

//! What the factory presses at a new 9500's first start (`PackageRule::first_start`), as a person would.
//!
//! The start-up assistant asks for the language, of the two its files hold, with English marked: that is taken. It asks
//! for the city the phone is in, then for the time and the date, then says that it wants the person's own contact card
//! and shows an empty one, and says that it is done \[C:run\]. The city is London, typed into the list's search field,
//! which leaves it as the only one: its zone is GMT, so the clock stays at the 09:00 it has. The date is confirmed as it
//! stands, 1 January 2005, and the card is left empty: nothing of a person is made up.
//!
//! Then "Auto time update" is switched on, which a new 9500 has off: Desk, Tools, Control panel, General, Date and time.
//! The phone says that it takes effect after a restart, which is the die's next start \[C:run\].
//!
//! The clock this start sets is the power chip's, which is no part of the die. With a new chip a phone made from it
//! asks its person for the time and the date, and nothing else, and goes on to its desk. What tells it a new chip is
//! the alarm's hour: 31 in one that has never run, 30 once the phone has. With the 30 it asks nothing, though the
//! counter stands at 0, and its network sets the clock; without one it counts on from 1 January 2005, 00:00, and says
//! nothing \[C:run\].
//!
//! The times leave room: the languages stand from 62 s after the start, the list of cities 2.3 s after its key, the
//! card's form 3 s after its key, the control panel's folders 10 s after theirs, its page white until then, and each
//! other page within a second \[C:run\]. The two pages with the time are left before the clock's next minute, at 120 s and
//! at 243 s: their OK sets the clock to what they show \[C:run\].
//!
//! Each key is held to its page, by the part of the display that says which it is: beside the panel at the left, which
//! has the time, above the search field with its cursor, and without the lines that show the time \[C:run\].

use ngfxe_desc::{ClockLeft, FirstKey, FirstStartRule, Shown};

const fn key(after_ms: u32, name: &'static str) -> FirstKey {
    FirstKey::key(after_ms, name)
}

/// The part `columns` and `rows` of the display, whose pixels have the digest `sha256`.
const fn part(columns: (u16, u16), rows: (u16, u16), sha256: &'static str) -> Shown {
    Shown { columns, rows, sha256 }
}

/// A whole page with its command buttons, beside the panel with the time.
const fn page(sha256: &'static str) -> Shown {
    part((92, 640), (0, 200), sha256)
}

/// The list of cities, above the search field.
const fn cities(sha256: &'static str) -> Shown {
    part((92, 640), (0, 140), sha256)
}

/// The names of the settings of "Date and time", the marked one among them; the last is grey with "Auto time update" on.
const fn settings(sha256: &'static str) -> Shown {
    part((150, 324), (40, 170), sha256)
}

/// "Time and date", above the time.
const TIME: Shown = part(
    (92, 640),
    (0, 74),
    "00c8dffd0fa5b592cba9c76d86bd09c33b4158f408afc524281c0b365d841303",
);

/// The note on "My contact card".
const CARD_NOTE: Shown = part(
    (104, 540),
    (40, 156),
    "e2730d53b4b2045e3f4ff4b3294e642ac890f0d701d6bfaa67efa34f29eb3a5d",
);

/// The names of the empty form's fields.
const CARD: Shown = part(
    (92, 286),
    (0, 200),
    "0798ddf416aa4cd65f8043b55f3358a9b21f97f3a73cafc00962a507ca296887",
);

/// The folder Tools, "Control panel" marked.
const TOOLS: Shown = page("b9eed1eee0904c88f949ae1795570cddce750aadd20e5a33b047bf8d8fe45940");

/// The control panel's folders, "General" marked.
const CONTROL_PANEL: Shown = page("f695d616000ed1d3eea7fbf08bb917b99dd05f432db1fa4119026f0b85b9b41a");

/// The folder General, "Date and time" marked.
const GENERAL: Shown = page("cb69691c950c7247aa4b99516b68daccac76f1bd5014050d2d76f2354e9cdc5f");

/// The note that the change takes effect after a restart.
const NOTE: Shown = part(
    (128, 518),
    (62, 134),
    "43106c5514e28ed82aa5a1d1316d5eabb3db49257fdb5871f8810e154207ec8f",
);

/// The desk's command buttons, "Open", "Write note" and "Note list": a folder has "Exit" with them.
const DESK: Shown = part(
    (556, 640),
    (0, 200),
    "c0df455c6ec88b3d00ceff56e02ce5dfd6d654e0b86b227e05b0cca60789b147",
);

/// The 9500's: the first command button is each page's OK, the fourth its way out.
static RA2: [FirstKey; 25] = [
    // the language: English, as it is marked
    key(90_000, "cba1").on(page("60b91e352ce2ee6de9702956ed63ec37fc34d4d2c1d44573335504a09b2414d7")),
    // the city: enough of "London" that the list has no other
    key(10_000, "kb-l").on(cities(
        "fe07603ac8f1c79e7465f22cf344be2b6d8f70e91aac81cc83a076dd0fada738",
    )),
    key(1_000, "kb-o").on(cities(
        "32c0e9f1c05a5a0d33118e74db93b6716fe7da061bb2505dc1612ea42773209c",
    )),
    key(1_000, "kb-n").on(cities(
        "1566d7a6a86dd26c00f2982c34f93d3b987ce7da1d0fb3e021f460d1914382cf",
    )),
    key(1_000, "kb-d").on(cities(
        "1586e3c4f7e2c16b968587046d543e12998925c2b9fb1fc9eb2164b380b00ae2",
    )),
    key(4_000, "cba1").on(cities(
        "fba9f6dc0eac32e9bf4822fc6dcecb0ab77c9648d680dd483714c4ae9f35082d",
    )),
    // the time and the date
    key(9_000, "cba1").on(TIME),
    // "My contact card", then its empty form
    key(10_000, "cba1").on(CARD_NOTE),
    key(12_000, "cba1").on(CARD),
    // "Startup completed"
    key(15_000, "cba1").on(page("b983855b9d47de0f8c2cb1bb06548c9eabb5f9a1136e763537130ed3fef1eaf6")),
    // the desk, from Personal to Tools, which opens
    key(15_000, "kb-right").on(page("eb204319ff3f7e62859f9b8f850761ea69d41b8c68d801906b47a608e94b67fe")),
    key(2_000, "kb-right").on(page("e31088a59313d0270f98918384337b13a4ae1f1ffa9e55e2561c72e0aad6a07f")),
    key(2_000, "kb-right").on(page("6122f75498da1e7da7b6709bec82aa234510ca2bacaa13dccb22d9dac801dd5d")),
    key(2_000, "cba1").on(page("7096efa4a88f75ddbb16fb8e3017cf84e941ef8822c92e5c79999bfce2ee9348")),
    // the control panel, whose page stays white for some seconds; General; Date and time
    key(10_000, "cba1").on(TOOLS),
    key(20_000, "cba1").on(CONTROL_PANEL),
    key(9_000, "cba1").on(GENERAL),
    // "Auto time update", the third row: On, Done, and the note's OK
    key(7_000, "kb-down").on(settings(
        "5301c90952c1b5ef6d8517a990b249e88f23bb8b259eedaa5042d1a6a21c6e6e",
    )),
    key(2_500, "kb-down").on(settings(
        "5cb4500fe92e082e2f9a46879d8a4d58076b7808a62e87f1c95406d3ea7185c0",
    )),
    key(2_500, "kb-right").on(settings(
        "67c14e2e7a644a58d354adb01ca155baa14cb4bfd5130a8d2957058539784df7",
    )),
    key(2_500, "cba4").on(settings(
        "3f0acf879b68ef38cb8e6360b338bc927561c9b0e29bb76d2203092aa9d5f1c8",
    )),
    key(8_000, "cba1").on(NOTE),
    // "Close folder", then "Exit" twice: the desk
    key(8_000, "cba4").on(GENERAL),
    key(8_000, "cba4").on(CONTROL_PANEL),
    key(8_000, "cba4").on(TOOLS),
];

/// The 9500's first start: its keys, and what it leaves in the clock's registers.
pub(super) const RA2_RULE: FirstStartRule = FirstStartRule {
    keys: &RA2,
    others: &[],
    clock: Some(ClockLeft {
        alarm_minute: 0,
        alarm_hour: 30,
        calibration: 0xC0,
    }),
    desk: Some(DESK),
    switches_off: false,
    first_use: &super::first_use::RA2,
};

/// How the keys are known, and what a new clock chip asks for.
pub(super) const FIRST_START: &str = "ngfxe runs of 4.55.01 with both processors on the Euro English variant, the 25 keys in \
                                      one run and each page looked at: the desk at the end, in English, the city \
                                      London, the clock not moved, \"Auto time update\" on; the next start asks \
                                      nothing with the clock chip kept, and the time and the date alone with a new \
                                      one [C:run] (ngfxe:tests/tests/omap1_factory.rs)";
