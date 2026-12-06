// SPDX-License-Identifier: MPL-2.0

//! An identified accessory plugged in and pulled out while the phone runs, as the apps report it: a car kit, a loopset
//! and the like on the Pop-Port's accessory line, which every phone whose Pop-Port takes them has
//! ([`crate::options::PhoneOptions::pop_port`] keeps the one plugged in). A page shows the core's text as given.
//!
//! What the phone does \[C:run, RH-20 06.34\]: one plugged in is identified at once, its icon on the idle screen within
//! about 3 s; one pulled out is noticed when the phone next talks to it (after a key press its measurements fail, it
//! switches the accessory's supply off and the icon goes). Without a key press it does not look again: pulled out at
//! the idle screen, the supply stayed on and no measurement came in 15 G steps, about 9.6 min of phone time (06.34 and
//! the 6610i's 04.40 alike) \[C:run\].

use crate::command::Notice;

/// The answer on a session opened without the Pop-Port's accessory line (the apps open every phone whose Pop-Port takes
/// identified accessories with it, so a restart has it; a basic headset plugs in without it).
pub const NOT_READY: &str = "Restart the phone to plug in accessories.";

/// The answer when the phone's firmware does not know the accessory `title` (its own accessory table has no such row).
#[must_use]
pub fn unknown(title: &str) -> Notice {
    Notice::error(format!("{title}: not known to this firmware"))
}

/// The answer when the accessory `title` goes in (`going_in`: the phone identifies it and shows its icon) or comes out
/// (noticed when the phone next talks to it: after a key press, its icon goes).
#[must_use]
pub fn plugged(title: &str, going_in: bool) -> Notice {
    Notice::info(if going_in {
        format!("{title} plugged in")
    } else {
        format!("{title} pulled out")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_say_what_the_phone_does() {
        let n = plugged("Car kit", true);
        assert!(!n.error && n.text == "Car kit plugged in", "{}", n.text);
        let n = plugged("Car kit", false);
        assert!(!n.error && n.text == "Car kit pulled out", "{}", n.text);
        let n = unknown("Loopset");
        assert!(n.error && n.text == "Loopset: not known to this firmware", "{}", n.text);
        assert_eq!(NOT_READY, "Restart the phone to plug in accessories.");
    }
}
