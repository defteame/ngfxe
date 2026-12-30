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

use ngfxe_desc::{ClockLeft, FirstKey, FirstStartRule};

const fn key(after_ms: u32, name: &'static str) -> FirstKey {
    FirstKey::key(after_ms, name)
}

/// The 9500's: the first command button is each page's OK, the fourth its way out.
static RA2: [FirstKey; 25] = [
    // the language: English, as it is marked
    key(90_000, "cba1"),
    // the city: enough of "London" that the list has no other
    key(10_000, "kb-l"),
    key(1_000, "kb-o"),
    key(1_000, "kb-n"),
    key(1_000, "kb-d"),
    key(4_000, "cba1"),
    // the time and the date
    key(9_000, "cba1"),
    // "My contact card", then its empty form
    key(10_000, "cba1"),
    key(12_000, "cba1"),
    // "Startup completed"
    key(15_000, "cba1"),
    // the desk, from Personal to Tools, which opens
    key(15_000, "kb-right"),
    key(2_000, "kb-right"),
    key(2_000, "kb-right"),
    key(2_000, "cba1"),
    // the control panel, whose page stays white for some seconds; General; Date and time
    key(10_000, "cba1"),
    key(20_000, "cba1"),
    key(9_000, "cba1"),
    // "Auto time update", the third row: On, Done, and the note's OK
    key(7_000, "kb-down"),
    key(2_500, "kb-down"),
    key(2_500, "kb-right"),
    key(2_500, "cba4"),
    key(8_000, "cba1"),
    // "Close folder", then "Exit" twice: the desk
    key(8_000, "cba4"),
    key(8_000, "cba4"),
    key(8_000, "cba4"),
];

/// The 9500's first start: its keys, and what it leaves in the clock's registers.
pub(super) const RA2_RULE: FirstStartRule = FirstStartRule {
    keys: &RA2,
    clock: Some(ClockLeft {
        alarm_minute: 0,
        alarm_hour: 30,
        calibration: 0xC0,
    }),
    switches_off: false,
    first_use: &super::first_use::RA2,
};

/// How the keys are known, and what a new clock chip asks for.
pub(super) const FIRST_START: &str = "ngfxe runs of 4.55.01 with both processors on the Euro English variant, the 25 keys in \
                                      one run and each page looked at: the desk at the end, in English, the city \
                                      London, the clock not moved, \"Auto time update\" on; the next start asks \
                                      nothing with the clock chip kept, and the time and the date alone with a new \
                                      one [C:run] (ngfxe:tests/tests/omap1_factory.rs)";
