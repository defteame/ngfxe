// SPDX-License-Identifier: MPL-2.0

//! What the factory presses at a new phone's first start (`PackageRule::first_start`), as a person would.
//!
//! S60 asks for the time, then for the date, until both have been answered once: the phone's memory keeps that they
//! were, whatever its clock holds later \[C:run\]. They are confirmed as they stand, 09:00 on 1 January 2004. Then
//! *Auto time update* is set to On, where Nokia's phones left the factory with it Off: a new phone takes the network's
//! date, time and time zone as it registers, with nothing set by hand. The phone asks "Phone will restart. Continue?"
//! and restarts itself.
//!
//! The times leave room: S60 asks for the time from about 19 s after the start on the 7610 and from 24 to 28 s on the
//! 6600, and draws each view within 2 s of its key \[C:run\]. The menu is opened once the first full minute after the
//! date is over: until then a phone that starts again asks for both once more
//! (`docs/architecture/families/wd2.md`).

use ngfxe_desc::{FirstKey, FirstStartRule};

const fn key(after_ms: u32, name: &'static str) -> FirstKey {
    FirstKey::key(after_ms, name)
}

/// Between two steps in one list.
const STEP: u32 = 400;
/// Until a view stands: the time after its key.
const VIEW: u32 = 3_000;
/// Until a view of the 6600's stands, whose processor is the slower one.
const VIEW_6600: u32 = 5_000;
/// Until S60 asks for the time, on the 7610 and on the 6600.
const ASKS: u32 = 30_000;
const ASKS_6600: u32 = 50_000;
/// Until the first full minute after the date is over.
const MINUTE_OVER: u32 = 100_000;

/// The 7610's: *Menu › Settings › Date and time › Auto time update*.
pub(crate) static RH51: [FirstKey; 23] = [
    key(ASKS, "lsk"),
    key(VIEW, "lsk"),
    key(MINUTE_OVER, "menu"),
    // the menu's sixth row: Settings
    key(5_000, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "select"),
    // Date and time
    key(VIEW, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(800, "select"),
    // Auto time update, the last item
    key(VIEW, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(1_500, "select"),
    // "Phone will restart. Continue?" Yes
    key(3_500, "lsk"),
];

/// The 6600's: *Menu › Tools › Settings › Date and time › Auto time update*.
pub(crate) static NHL10: [FirstKey; 25] = [
    key(ASKS_6600, "lsk"),
    key(VIEW_6600, "lsk"),
    key(MINUTE_OVER, "menu"),
    // the menu's sixth row, its second column: Tools, whose first item is Settings
    key(5_000, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "right"),
    key(STEP, "select"),
    key(VIEW_6600, "select"),
    // Date and time
    key(VIEW_6600, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(1_500, "select"),
    // Auto time update, the last item
    key(VIEW_6600, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(STEP, "down"),
    key(1_500, "select"),
    // "Phone will restart. Continue?" Yes
    key(5_000, "lsk"),
];

/// A first start with `keys`, after which the phone asks nothing, its clock chip new or kept.
pub(crate) const fn rule(keys: &'static [FirstKey]) -> FirstStartRule {
    FirstStartRule {
        keys,
        others: &[],
        clock: None,
        desk: None,
        switches_off: false,
        first_use: &[],
    }
}

/// How the keys are known.
pub(crate) const FIRST_START: &str = "S60's two questions answered as they stand, then Auto time update set to On in the \
                               phone's menu, each screen looked at; a phone started from the memory it leaves asks \
                               nothing and shows the network's date, time and zone at its first idle screen, its \
                               clock kept, new, ahead or behind; without the setting it asks nothing and keeps 2004 \
                               [C:run] (ngfxe:tests/scenarios/wd2/scenarios.toml, network-time)";
