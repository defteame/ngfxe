// SPDX-License-Identifier: MPL-2.0

//! The key tap's rule, which the page's own `keydown` and `keyup` listeners apply to `KeyboardEvent.code`
//! (`@ngfxe/core` holds its twin to the cases `ngfxe-app-proto`'s `typescript` generates). For a key edge: the window's
//! shortcuts first; any other key goes straight to the running phone's driver unless a text field has the keyboard (a
//! key-up still goes: its press may have been the phone's). A held PC key is one press: the OS's repeat flag travels
//! with it and the translator drops the repeat. Every held phone key is released on a Meta or Control key-up (Chromium
//! drops a letter's key-up under either, and so may an OS shortcut), and when the window loses the keyboard or is
//! hidden.
//!
//! A phone with a keyboard has Shift, Ctrl and Chr keys of its own. A modifier key that the key map gives to the phone
//! ([`TapKeys::bound`]) is held there as any key is: it changes no other key's line, and its key-up releases itself
//! alone. A window shortcut still counts it, but for the phone's own Ctrl and Chr
//! ([`Typing::claims`](crate::typing::Typing::claims)): held with a key the phone has, both are the phone's, whose
//! programs have commands and whose keys have signs on them, and the window's commands are in its menus. A key the phone
//! lacks, that types nothing there either, stays the window's with them, so that it is not the browser's. Nor is a letter
//! or a figure with Alt and Shift a shortcut while a person types on such a keyboard ([`TapKeys::letters`]), nor the
//! phone's line for Alt with it ([`Held::mods_for`]). The character
//! a key types, which such a phone is given too, the page adds (`ngfxe-app-proto`'s `verdict`, [`crate::typing`]); this
//! rule goes by the key.
//!
//! On a Mac a key map's Alt is Control and Option together ([`Mods::on_mac`]): while the two are held, that Control is
//! none of the phone's, which lets go of its Ctrl key and has it back after the Option. The Command key keeps the
//! key-up of a key held with it from every page, so such a key is pressed and let go at once.

use crate::command::PhoneCmd;
use crate::keycode::{Code, KeySpec, Mods};
use crate::shortcuts::{ShortcutCmd, Table};

/// The modifier a key is, if it is one.
#[must_use]
pub fn modifier_of(code: Code) -> Option<Mods> {
    match code {
        Code::ShiftLeft | Code::ShiftRight => Some(Mods::SHIFT),
        Code::ControlLeft | Code::ControlRight => Some(Mods::CTRL),
        Code::AltLeft | Code::AltRight => Some(Mods::ALT),
        Code::MetaLeft | Code::MetaRight => Some(Mods::META),
        _ => None,
    }
}

/// The modifier keys held, each side apart (the modifiers are the keys held, so a release counts the moment it is
/// reported, whatever the OS's modifier state says by then), and the keys whose press a page kept from the browser for
/// the phone ([`Held::keep`]), so their key-up is kept too: a key-up the phone holds no press for is the page's (Space
/// activates a focused button on its key-up).
#[derive(Clone, Debug, Default)]
pub struct Held {
    down: Vec<Code>,
    kept: Vec<Code>,
}

impl Held {
    /// A key edge: remembers a modifier key's state.
    pub fn edge(&mut self, code: Code, down: bool) {
        if modifier_of(code).is_none() {
            return;
        }
        self.down.retain(|c| *c != code);
        if down {
            self.down.push(code);
        }
    }

    /// The modifiers held now.
    #[must_use]
    pub fn mods(&self) -> Mods {
        self.down
            .iter()
            .filter_map(|c| modifier_of(*c))
            .fold(Mods::NONE, Mods::with)
    }

    /// Whether a modifier key is the phone's own now: one that the key map gives to it (`bound`), but no Control key
    /// held on a Mac with an Option key that is none of the phone's.
    #[must_use]
    pub fn owns(&self, code: Code, bound: impl Fn(Code) -> bool, macos: bool) -> bool {
        let window_alt = |c: Code| modifier_of(c) == Some(Mods::ALT) && !bound(c);
        bound(code) && !(macos && modifier_of(code) == Some(Mods::CTRL) && self.holds(window_alt))
    }

    /// The modifiers held now, but for the keys that are the phone's own ([`Held::owns`]), as a key map's lines name
    /// them.
    #[must_use]
    pub fn mods_but(&self, bound: impl Fn(Code) -> bool, macos: bool) -> Mods {
        let window = self.down.iter().filter(|c| !self.owns(**c, &bound, macos));
        let mods = window.filter_map(|c| modifier_of(*c)).fold(Mods::NONE, Mods::with);
        if macos { mods.on_mac() } else { mods }
    }

    /// The modifiers whose line a key is looked up by: [`Held::mods_but`]'s, and Shift too for a letter or a figure held
    /// with Alt, though Shift is the phone's own. Alt and Shift change the computer's layout, and what is typed right
    /// after them is no Alt line of the phone's.
    #[must_use]
    pub fn mods_for(&self, code: Code, bound: impl Fn(Code) -> bool, macos: bool) -> Mods {
        let mods = self.mods_but(bound, macos);
        if letter_or_figure(code) && mods.contains(Mods::ALT) && self.mods().contains(Mods::SHIFT) {
            mods.with(Mods::SHIFT)
        } else {
            mods
        }
    }

    /// Whether a modifier key held now is one that `is` says.
    #[must_use]
    pub fn holds(&self, is: impl Fn(Code) -> bool) -> bool {
        self.down.iter().any(|c| is(*c))
    }

    /// A key whose press the page kept from the browser for the phone (a key the map binds, pressed while the phone
    /// had the keyboard).
    pub fn keep(&mut self, code: Code) {
        if !self.kept.contains(&code) {
            self.kept.push(code);
        }
    }

    /// A key's release: whether its press was kept for the phone ([`Held::keep`]), which is then forgotten.
    pub fn release_kept(&mut self, code: Code) -> bool {
        let was = self.kept.contains(&code);
        self.kept.retain(|c| *c != code);
        was
    }

    /// Forgets them all (the window lost the keyboard: their releases go elsewhere).
    pub fn clear(&mut self) {
        self.down.clear();
        self.kept.clear();
    }
}

/// The browser's reload and its caret browsing, which lie beside the phone's F4 and the page's own F6 and F8.
const RELOAD_AND_CARET: [Code; 2] = [Code::F5, Code::F7];

/// Whether a key held with `mods` does nothing while the phone has the keyboard and is kept from the browser all the
/// same: a slip beside a key of the phone's would take the person out of it. F5 and F7 are such keys, and, where a
/// person reaches a keyboard with letters (`letters`), Alt, which opens a browser's menus as it is let go, and the
/// letters and figures held with it, which open one menu each, go to the address or to another tab.
#[must_use]
pub fn idle(code: Code, mods: Mods, letters: bool) -> bool {
    let with_alt = letters && mods.without(Mods::SHIFT) == Mods::ALT;
    (mods.is_empty() && RELOAD_AND_CARET.contains(&code))
        || (with_alt && (letter_or_figure(code) || modifier_of(code) == Some(Mods::ALT)))
}

/// The keys a tap is judged by.
#[derive(Clone, Copy)]
pub struct TapKeys<'a> {
    /// The window's shortcuts: the web's, or natively the native ones.
    pub shortcuts: &'a Table,
    /// Whether the key map gives a key, held with nothing, to the phone.
    pub bound: &'a dyn Fn(Code) -> bool,
    /// Whether the key map gives a key to a modifier of the phone's that claims the keys held with it
    /// ([`Typing::claims`](crate::typing::Typing::claims)), where a person reaches it.
    pub claims: &'a dyn Fn(Code) -> bool,
    /// Whether the key pressed types a character that presses something on the phone's keyboard ([`crate::typing`]),
    /// whatever the key map gives it.
    pub types: bool,
    /// Whether a person reaches a keyboard with letters on the phone. Alt and Shift held with a letter are no shortcut
    /// then: the two change the computer's layout, and the letter typed right after them is meant for the phone.
    pub letters: bool,
}

/// Whether a key is one of the letters or of the figures above them, by its place.
fn letter_or_figure(code: Code) -> bool {
    (Code::KeyA..=Code::KeyZ).contains(&code) || (Code::Digit0..=Code::Digit9).contains(&code)
}

/// Whether a key held with `mods` may be typed right after a change of the computer's layout (Alt+Shift).
fn after_layout(code: Code, mods: Mods) -> bool {
    mods == Mods::ALT.with(Mods::SHIFT) && letter_or_figure(code)
}

/// What the tap does with one key edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapAction {
    /// A window shortcut, for the window's next frame.
    Shortcut(ShortcutCmd),
    /// Commands for the phone's driver, in order.
    Phone(Vec<PhoneCmd>),
    /// Nothing for the phone (no phone shows, or a text field has the keyboard).
    None,
}

/// The tap's rule for a key edge by `keys`; updates `held`. `phone_shows`: a phone's window is up; `text_focus`: a text
/// field has the keyboard.
pub fn tap_key_in(
    keys: TapKeys<'_>,
    held: &mut Held,
    code: Code,
    down: bool,
    repeat: bool,
    phone_shows: bool,
    text_focus: bool,
) -> TapAction {
    let macos = keys.shortcuts.macos();
    let owned = |held: &Held| -> Vec<(Code, bool)> {
        let others = held.down.iter().filter(|c| **c != code);
        others.map(|c| (*c, held.owns(*c, keys.bound, macos))).collect()
    };
    let before = owned(held);
    held.edge(code, down);
    let claimed = held.holds(keys.claims) && (keys.types || (keys.bound)(code));
    let phones = phone_shows && !text_focus && (claimed || keys.letters && after_layout(code, held.mods()));
    if down
        && !repeat
        && !phones
        && let Some(cmd) = keys.shortcuts.command(KeySpec::new(code, held.mods()))
    {
        return TapAction::Shortcut(cmd);
    }
    if !phone_shows {
        return TapAction::None;
    }
    let mut out = Vec::new();
    let key = |code, mods, down, repeat| PhoneCmd::Key {
        code,
        mods,
        typed: None,
        down,
        repeat,
    };
    for ((c, was), (_, is)) in before.into_iter().zip(owned(held)) {
        if was != is && !(is && text_focus) {
            out.push(key(c, Mods::NONE, is, false));
        }
    }
    let mods = held.mods_for(code, keys.bound, macos);
    if !(down && text_focus) {
        out.push(key(code, mods, down, repeat));
        if down && macos && mods.contains(Mods::META) && modifier_of(code).is_none() {
            out.push(key(code, mods, false, false));
        }
    }
    if !down
        && matches!(
            code,
            Code::MetaLeft | Code::MetaRight | Code::ControlLeft | Code::ControlRight
        )
        && !held.owns(code, keys.bound, macos)
    {
        out.push(PhoneCmd::FocusLost);
    }
    if out.is_empty() {
        TapAction::None
    } else {
        TapAction::Phone(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys of a phone that has no modifier key of its own.
    fn by(shortcuts: &Table) -> TapKeys<'_> {
        TapKeys {
            shortcuts,
            bound: &|_| false,
            claims: &|_| false,
            types: false,
            letters: false,
        }
    }

    #[test]
    fn shortcuts_first_then_the_phone_and_ctrl_up_lets_go() {
        let native = Table::builtin(false);
        let mut h = Held::default();
        assert_eq!(
            tap_key_in(by(&native), &mut h, Code::NumpadMultiply, true, false, true, false),
            TapAction::Phone(vec![PhoneCmd::Key {
                code: Code::NumpadMultiply,
                mods: Mods::NONE,
                typed: None,
                down: true,
                repeat: false
            }])
        );
        assert_eq!(
            tap_key_in(by(&native), &mut h, Code::Pause, true, false, true, false),
            TapAction::Shortcut(ShortcutCmd::Pause)
        );
        let _ = tap_key_in(by(&native), &mut h, Code::ControlLeft, true, false, true, false);
        assert_eq!(
            tap_key_in(by(&native), &mut h, Code::KeyS, true, false, true, false),
            TapAction::Shortcut(ShortcutCmd::SnapSave)
        );
        match tap_key_in(by(&native), &mut h, Code::ControlLeft, false, false, true, false) {
            TapAction::Phone(v) => assert_eq!(v.last(), Some(&PhoneCmd::FocusLost)),
            other => panic!("{other:?}"),
        }
        // a text field has the keyboard: a press is not the phone's, its release is
        assert_eq!(
            tap_key_in(by(&native), &mut h, Code::Digit5, true, false, true, true),
            TapAction::None
        );
        assert!(matches!(
            tap_key_in(by(&native), &mut h, Code::Digit5, false, false, true, true),
            TapAction::Phone(_)
        ));
        // no phone: nothing
        assert_eq!(
            tap_key_in(by(&native), &mut h, Code::Digit5, true, false, false, false),
            TapAction::None
        );
    }

    #[test]
    fn modifiers_are_the_keys_held() {
        let mut h = Held::default();
        h.edge(Code::ControlLeft, true);
        h.edge(Code::ShiftRight, true);
        h.edge(Code::KeyA, true);
        assert_eq!(h.mods(), Mods::CTRL | Mods::SHIFT);
        h.edge(Code::ControlLeft, false);
        assert_eq!(h.mods(), Mods::SHIFT);
        h.edge(Code::ShiftLeft, true);
        h.edge(Code::ShiftRight, false);
        assert_eq!(h.mods(), Mods::SHIFT, "the other Shift still held");
        h.clear();
        assert!(h.mods().is_empty());
    }

    #[test]
    fn the_webs_table_is_asked_on_the_web() {
        let alt_shift = Mods::ALT.with(Mods::SHIFT);
        let web = Table::with(
            false,
            &[crate::shortcuts::Shortcut {
                key: KeySpec::new(Code::KeyT, alt_shift),
                cmd: ShortcutCmd::Sms,
            }],
        );
        let mut h = Held::default();
        let _ = tap_key_in(by(&web), &mut h, Code::ControlLeft, true, false, true, false);
        assert!(matches!(
            tap_key_in(by(&web), &mut h, Code::KeyT, true, false, true, false),
            TapAction::Phone(_)
        ));
        let _ = tap_key_in(by(&web), &mut h, Code::KeyT, false, false, true, false);
        let _ = tap_key_in(by(&web), &mut h, Code::ControlLeft, false, false, true, false);
        let _ = tap_key_in(by(&web), &mut h, Code::AltLeft, true, false, true, false);
        let _ = tap_key_in(by(&web), &mut h, Code::ShiftLeft, true, false, true, false);
        assert_eq!(
            tap_key_in(by(&web), &mut h, Code::KeyT, true, false, true, false),
            TapAction::Shortcut(ShortcutCmd::Sms)
        );
    }

    /// The keyboard's Shift, Ctrl and Chr keys, which the map gives to the phone, are held there and change no other
    /// key's line; a shortcut of the window's still counts them, but for the phone's own Ctrl and Chr with a key the phone
    /// has, and a modifier the map does not give is one.
    #[test]
    fn a_modifier_the_phone_has_is_a_key_of_its_own() {
        let native = Table::builtin(false);
        // the phone has every key but Minus, and neither the right Control nor the left Alt is one of its own
        let own = |c: Code| !matches!(c, Code::Minus | Code::ControlRight | Code::AltLeft);
        let keys = TapKeys {
            shortcuts: &native,
            bound: &own,
            claims: &|c| matches!(c, Code::ControlLeft | Code::AltRight),
            types: false,
            letters: true,
        };
        let mut h = Held::default();
        let mut edge = |code, down| tap_key_in(keys, &mut h, code, down, false, true, false);
        let key = |code, mods, down| {
            TapAction::Phone(vec![PhoneCmd::Key {
                code,
                mods,
                typed: None,
                down,
                repeat: false,
            }])
        };
        for own in [Code::ShiftLeft, Code::ControlLeft, Code::AltRight] {
            assert_eq!(edge(own, true), key(own, Mods::NONE, true));
            assert_eq!(edge(Code::KeyQ, true), key(Code::KeyQ, Mods::NONE, true), "{own}");
            assert_eq!(edge(Code::KeyQ, false), key(Code::KeyQ, Mods::NONE, false));
            assert_eq!(edge(own, false), key(own, Mods::NONE, false), "{own} alone comes up");
        }
        let _ = edge(Code::ControlLeft, true);
        assert_eq!(
            edge(Code::KeyS, true),
            key(Code::KeyS, Mods::NONE, true),
            "the phone's Ctrl"
        );
        let _ = edge(Code::KeyS, false);
        assert_eq!(edge(Code::Minus, true), TapAction::Shortcut(ShortcutCmd::ZoomOut));
        let _ = edge(Code::Minus, false);
        let typed = TapKeys { types: true, ..keys };
        let mut with_ctrl = Held::default();
        with_ctrl.edge(Code::ControlLeft, true);
        assert_eq!(
            tap_key_in(typed, &mut with_ctrl, Code::Minus, true, false, true, false),
            key(Code::Minus, Mods::NONE, true),
            "a sign of the phone's, wherever the PC has it"
        );
        let _ = edge(Code::ControlLeft, false);
        let _ = edge(Code::AltRight, true);
        assert_eq!(edge(Code::F4, true), key(Code::F4, Mods::NONE, true), "the phone's Chr");
        let _ = edge(Code::F4, false);
        let _ = edge(Code::AltRight, false);
        let _ = edge(Code::AltLeft, true);
        assert_eq!(
            edge(Code::F4, true),
            TapAction::Shortcut(ShortcutCmd::Close),
            "the other Alt"
        );
        let _ = edge(Code::F4, false);
        let _ = edge(Code::AltLeft, false);
        let _ = edge(Code::ControlRight, true);
        assert_eq!(
            edge(Code::KeyS, true),
            TapAction::Shortcut(ShortcutCmd::SnapSave),
            "a Control key that is not the phone's"
        );
        let _ = edge(Code::KeyS, false);
        let _ = edge(Code::ControlRight, false);
        let _ = edge(Code::AltLeft, true);
        assert_eq!(edge(Code::Digit1, true), key(Code::Digit1, Mods::ALT, true));
        let _ = edge(Code::Digit1, false);
        // Alt and Shift, in either order, have just changed the computer's layout: no line for Alt alone
        let _ = edge(Code::ShiftLeft, true);
        for (first, then) in [(Code::AltLeft, Code::ShiftLeft), (Code::ShiftLeft, Code::AltLeft)] {
            for code in [Code::KeyC, Code::Digit1] {
                assert_eq!(
                    edge(code, true),
                    key(code, Mods::ALT | Mods::SHIFT, true),
                    "{first} {then}"
                );
                let _ = edge(code, false);
            }
            let _ = (
                edge(first, false),
                edge(then, false),
                edge(then, true),
                edge(first, true),
            );
        }
        assert_eq!(
            edge(Code::ArrowLeft, true),
            key(Code::ArrowLeft, Mods::ALT, true),
            "the joystick"
        );
        let _ = (
            edge(Code::ArrowLeft, false),
            edge(Code::ShiftLeft, false),
            edge(Code::AltLeft, false),
        );
        // a text field has the keyboard: the phone is not typed on, and the window's shortcut is its own
        assert_eq!(
            [Code::ControlLeft, Code::KeyS].map(|c| tap_key_in(keys, &mut h, c, true, false, true, true)),
            [TapAction::None, TapAction::Shortcut(ShortcutCmd::SnapSave)]
        );
    }

    /// On a Mac Control and Option held together are the Alt of a key map's lines, in either order: the phone's Ctrl is
    /// let go of for the two and held again after them. A key with Command is let go of as it is pressed.
    #[test]
    fn a_macs_control_and_option_are_one_alt() {
        let mac = Table::builtin(true);
        let keys = TapKeys {
            bound: &|c| matches!(c, Code::ControlLeft | Code::AltRight),
            ..by(&mac)
        };
        let mut h = Held::default();
        let mut edge = |code, down| match tap_key_in(keys, &mut h, code, down, false, true, false) {
            TapAction::Phone(v) => v,
            other => panic!("{other:?}"),
        };
        let key = |code, mods, down| PhoneCmd::Key {
            code,
            mods,
            typed: None,
            down,
            repeat: false,
        };
        let (ctrl, option, one) = (Code::ControlLeft, Code::AltLeft, Code::Digit1);
        assert_eq!(edge(ctrl, true), [key(ctrl, Mods::NONE, true)]);
        assert_eq!(
            edge(option, true),
            [key(ctrl, Mods::NONE, false), key(option, Mods::ALT, true)]
        );
        assert_eq!(edge(one, true), [key(one, Mods::ALT, true)]);
        assert_eq!(edge(one, false), [key(one, Mods::ALT, false)]);
        assert_eq!(
            edge(option, false),
            [key(ctrl, Mods::NONE, true), key(option, Mods::NONE, false)]
        );
        assert_eq!(edge(ctrl, false), [key(ctrl, Mods::NONE, false)]);
        assert_eq!(edge(option, true), [key(option, Mods::OPTION, true)]);
        assert_eq!(edge(one, true), [key(one, Mods::OPTION, true)]);
        assert_eq!(edge(one, false), [key(one, Mods::OPTION, false)]);
        assert_eq!(edge(ctrl, true), [key(ctrl, Mods::ALT, true)]);
        assert_eq!(edge(ctrl, false), [key(ctrl, Mods::OPTION, false), PhoneCmd::FocusLost]);
        let _ = edge(option, false);
        // the right Option is the phone's own, and Control with it is too
        assert_eq!(edge(Code::AltRight, true), [key(Code::AltRight, Mods::NONE, true)]);
        assert_eq!(edge(ctrl, true), [key(ctrl, Mods::NONE, true)]);
        let _ = (edge(ctrl, false), edge(Code::AltRight, false));
        let _ = edge(Code::MetaLeft, true);
        assert_eq!(
            edge(Code::KeyC, true),
            [true, false].map(|down| key(Code::KeyC, Mods::META, down))
        );
    }
}
