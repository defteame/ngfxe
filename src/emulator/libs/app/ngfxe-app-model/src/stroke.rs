// SPDX-License-Identifier: MPL-2.0

//! What a phone does with several of its keys, by name: a computer has one key or one sign for it, the phone has none
//! (Home on a keyboard without a Home key, `+` on number keys). The board says which keys that takes
//! (`ngfxe_desc::Stroke`); a line of the key map names a stroke as it names a key ([`crate::keymap::PhoneKeys`]), a
//! few signs name one by themselves ([`by_sign`]), and [`crate::input`] presses its keys.

use serde::{Deserialize, Serialize};

use crate::typing::Holds;

/// The plus sign of a phone with number keys.
pub const PLUS: &str = "plus";

/// Larger, on a phone with a keyboard.
pub const ZOOM_IN: &str = "kb-zoom-in";

/// Smaller, likewise.
pub const ZOOM_OUT: &str = "kb-zoom-out";

/// Something the phone does with several of its keys, or with one pressed more than once; its keys by their index in the
/// board's key set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Stroke {
    /// Its name.
    pub name: String,
    /// The keys held for it, in the order they go down. Omitted where there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<usize>>", optional))]
    pub held: Vec<usize>,
    /// The key pressed.
    pub key: usize,
    /// How often, one after the other. Omitted where it is once.
    #[serde(default = "once", skip_serializing_if = "is_once")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u8>", optional))]
    pub times: u8,
    /// How long the held keys have to be down before the phone counts the key, milliseconds of its own time. Omitted
    /// where it needs none.
    #[serde(default, skip_serializing_if = "no_lead")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub lead_ms: u32,
}

/// The usual number of presses.
const fn once() -> u8 {
    1
}

/// Whether a stroke's key is pressed once.
#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde passes a field by reference")]
const fn is_once(times: &u8) -> bool {
    *times == once()
}

/// Whether the phone needs no time between a stroke's held keys and its key.
#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde passes a field by reference")]
const fn no_lead(ms: &u32) -> bool {
    *ms == 0
}

impl Stroke {
    /// Its keys: those held, then the one pressed.
    pub fn keys(&self) -> impl Iterator<Item = usize> + '_ {
        self.held.iter().copied().chain([self.key])
    }

    /// The key it is a second name of, where it is no more than that.
    #[must_use]
    pub fn is_name_of(&self) -> Option<usize> {
        (self.held.is_empty() && is_once(&self.times)).then_some(self.key)
    }
}

/// What a sign typed on the PC stands for by itself, by its name. On a phone's keyboard, before the sign's own key is
/// looked for: with the phone's Ctrl held (`keyboard`: what the PC holds of it) plus and minus zoom, as in a computer's
/// programs. On number keys: the key with the sign, and for `+` the plus sign.
#[must_use]
pub fn by_sign(sign: char, keyboard: Option<Holds>) -> Option<&'static str> {
    /// The signs of a telephone's keys, which are their names.
    const NUMBER_KEYS: &str = "0123456789*#";
    match (sign, keyboard) {
        ('+', None) => Some(PLUS),
        (_, None) => NUMBER_KEYS.find(sign).map(|i| &NUMBER_KEYS[i..=i]),
        ('+' | '=', Some(holds)) if holds.ctrl => Some(ZOOM_IN),
        ('-', Some(holds)) if holds.ctrl => Some(ZOOM_OUT),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{PLUS, Stroke, ZOOM_IN, ZOOM_OUT, by_sign};
    use crate::typing::Holds;

    #[test]
    fn plus_and_minus_zoom_with_the_keyboards_ctrl_alone() {
        let ctrl = Holds {
            ctrl: true,
            ..Holds::default()
        };
        let shift = Holds { shift: true, ..ctrl };
        for holds in [ctrl, shift] {
            assert_eq!(
                ['+', '=', '-'].map(|s| by_sign(s, Some(holds))),
                [Some(ZOOM_IN), Some(ZOOM_IN), Some(ZOOM_OUT)]
            );
            assert_eq!(by_sign('a', Some(holds)), None);
        }
        assert_eq!(['+', '=', '-'].map(|s| by_sign(s, Some(Holds::default()))), [None; 3]);
    }

    #[test]
    fn number_keys_go_by_their_signs() {
        let signs = ['+', '0', '9', '*', '#', '-', '=', 'a', '٣'].map(|s| by_sign(s, None));
        let some = [PLUS, "0", "9", "*", "#"].map(Some);
        assert_eq!(signs[..5], some);
        assert_eq!(signs[5..], [None; 4]);
    }

    #[test]
    fn a_stroke_of_one_key_alone_is_a_name_of_it() {
        let stroke = |held: &[usize], times| Stroke {
            name: "x".to_owned(),
            held: held.to_vec(),
            key: 7,
            times,
            lead_ms: 0,
        };
        assert_eq!(stroke(&[], 1).is_name_of(), Some(7));
        assert_eq!(stroke(&[], 2).is_name_of(), None);
        assert_eq!(stroke(&[3], 1).is_name_of(), None);
        assert_eq!(stroke(&[3, 4], 1).keys().collect::<Vec<_>>(), [3, 4, 7]);
    }
}
