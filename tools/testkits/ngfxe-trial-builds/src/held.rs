// SPDX-License-Identifier: MPL-2.0

//! The bench's held states as its cache keys them (`<cache>/bench/held-<name>-<key>.snap`, never in git): the maker
//! and the machine's behaviour, the die's bytes, the options, the preparation and the script. With the feature `held`
//! the maker itself is here too (`snapshot`: three runs of `ngfxe run`, the keys' snapshot checked against the
//! scenario's): `ngfxe-bench` makes its classes' states with it, and a trial that runs from one (the web's held call)
//! finds it by the same key or makes it the same way — one key and one maker, so the two never hold different states
//! under one name.

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64, fnv1a64_byte};

#[cfg(feature = "held")]
mod make;

#[cfg(feature = "held")]
pub use make::{Held, Maker, Presses, differ, expand, outcome, presses, recorded_dsp_unless_named, snapshot};

/// What makes the held states, as their key spells it: the command and the machine's behaviour (`behaviour`, the
/// session's `MACHINE_BEHAVIOUR`, which every golden move bumps).
#[must_use]
pub fn maker(behaviour: u32) -> String {
    format!("ngfxe run --no-landmarks, machine behaviour {behaviour}")
}

/// A held state's cache key: FNV-1a-64 over [`maker`]'s text, the die's bytes, the options and the preparation (each
/// list joined by U+0001) and the script, each part followed by a zero byte.
#[must_use]
pub fn key(behaviour: u32, die: &[u8], args: &[String], prep: &[String], script: &str) -> u64 {
    [
        maker(behaviour).as_bytes(),
        die,
        args.join("\u{1}").as_bytes(),
        prep.join("\u{1}").as_bytes(),
        script.as_bytes(),
    ]
    .iter()
    .fold(FNV1A64_OFFSET, |h, p| fnv1a64_byte(fnv1a64(h, p), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_one_the_cache_holds_its_states_by() {
        // a key that moved would strand every held state in the cache: FNV-1a-64 by its definition over
        // "ngfxe run --no-landmarks, machine behaviour 7", "die", "a\u{1}b", "" and "script", each closed by a zero
        let args = [String::from("a"), String::from("b")];
        assert_eq!(key(7, b"die", &args, &[], "script"), 0xC71B_F355_6893_0AD1);
        assert_ne!(key(8, b"die", &args, &[], "script"), 0xC71B_F355_6893_0AD1);
    }
}
