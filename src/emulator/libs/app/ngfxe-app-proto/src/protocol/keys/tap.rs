// SPDX-License-Identifier: MPL-2.0

//! The tap's rule as a page applies it over [`KeyBindings`]: the reference model of `@ngfxe/core`'s `keyboard`, whose
//! cases (`tap-cases.json`) hold the page's twin to it. Built only for the generator and tests (`cfg(test)`, feature
//! `ts`); no core runs it.

use core::str::FromStr as _;

use super::{KeyBindings, KeyChord, KeyVerdict};
use crate::protocol::PhoneCommand;
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keycode::{Code, KeySpec, Mods};
use ngfxe_app_model::keymap::takes_its_own_line;
use ngfxe_app_model::shortcuts::Table;
use ngfxe_app_model::stroke::by_sign;
use ngfxe_app_model::typing::{Holds, Typing, with_command};

/// Whether a person reaches a key of the phone in its position now, by the key's name. Asked of a keyboard's keys, and of
/// number keys by the sign on them.
pub(crate) type Reached<'a> = &'a dyn Fn(&str) -> bool;

/// The phone's keyboard, while a person reaches it.
#[derive(Clone, Copy)]
pub(crate) struct Keyboard<'a> {
    /// What it types.
    pub(crate) typing: &'a Typing,
    /// The names of the phone's keys, by their index.
    pub(crate) names: &'a [&'a str],
}

/// A key edge as a page reads it.
#[derive(Clone, Copy)]
pub(crate) struct Edge<'a> {
    /// `KeyboardEvent.code`.
    pub(crate) code: &'a str,
    /// A press, or a release.
    pub(crate) down: bool,
    /// `KeyboardEvent.repeat`.
    pub(crate) repeat: bool,
    /// A text field has the keyboard.
    pub(crate) text_focus: bool,
    /// The character it types (`KeyboardEvent.key`; `typing::ACCENT` for a dead key), but with an Alt held that
    /// isn't the layout's way to it.
    pub(crate) typed: Option<char>,
}

impl KeyBindings {
    /// The phone key a PC key presses: the line for exactly these modifiers, or the key's own line where they leave it
    /// that; a keyboard's first, where `reached` says that a person reaches its key (the rule of
    /// `ngfxe_app_model::keymap::KeyMap::lookup_reached`).
    #[must_use]
    pub fn target(&self, code: &str, mods: u8, reached: Reached<'_>) -> Option<&str> {
        self.line(code, mods, reached).map(|k| k.target.as_str())
    }

    /// The line of [`KeyBindings::target`].
    fn line(&self, code: &str, mods: u8, reached: Reached<'_>) -> Option<&KeyChord> {
        let line = |keyboard: bool| {
            let find = |m: u8| {
                let of = |k: &&KeyChord| k.keyboard == keyboard && k.code == code && k.mods == m;
                self.keys.iter().find(of)
            };
            let own = || Code::from_str(code).is_ok_and(|c| takes_its_own_line(KeySpec::new(c, Mods::from_bits(mods))));
            find(mods).or_else(|| find(0).filter(|_| own()))
        };
        line(true).filter(|k| reached(&k.target)).or_else(|| line(false))
    }
}

/// What a press that types a character does on the phone.
struct Typed {
    /// The character.
    sign: char,
    /// Whether it presses something.
    presses: bool,
    /// The letter typed in its stead.
    instead: Option<char>,
    /// Whether it is held with a Mac's Command key, which is the phone's Ctrl then.
    command: bool,
}

/// What a press types, held with `mods`, the modifiers that aren't the phone's; `None` where it counts by its place:
/// one that types nothing, one with a line that a person wrote, one with a modifier of the window's. The Alt with which
/// a layout makes a sign (and the Ctrl that Windows presses with it; a Mac's Option) is none, where the phone has the
/// sign; nor is a Mac's Command key with a sign that it takes to the phone (`with_command`).
///
/// On a phone's `keyboard` the character is `ngfxe_app_model::typing`'s. On number keys a sign that they lack counts by
/// its place where the key has one, as on a layout with the figures above its signs, but not with Shift held, which is
/// for another sign then; Space has one place.
fn typed_on(
    b: &KeyBindings,
    held: &ngfxe_app_model::tap::Held,
    edge: Edge<'_>,
    mods: Mods,
    reached: Reached<'_>,
    keyboard: Option<Keyboard<'_>>,
) -> Option<Typed> {
    let sign = edge.typed.filter(|_| edge.down && !edge.text_focus)?;
    let line = b.line(edge.code, mods.bits(), reached);
    let window = mods.without(Mods::SHIFT);
    let has = match keyboard {
        Some(Keyboard { typing, .. }) => typing.find(sign).is_some(),
        None => by_sign(sign, None).is_some_and(reached),
    };
    let with_alt = window == Mods::OPTION || window.without(Mods::CTRL) == Mods::ALT;
    let made = with_alt && !sign.is_ascii_alphanumeric() && has;
    let command = b.macos
        && window == Mods::META
        && keyboard.is_some_and(|k| k.typing.ctrl.is_some())
        && Code::from_str(edge.code).is_ok_and(|c| with_command(sign, c));
    if line.is_some_and(|k| k.own) || !(window.is_empty() || made || command) {
        return None;
    }
    let line = if command {
        b.line(edge.code, mods.without(Mods::META).bits(), reached)
    } else {
        line
    };
    let Some(Keyboard { typing, names }) = keyboard else {
        let by_place = line.is_some() && (sign == ' ' || !mods.contains(Mods::SHIFT));
        return (has || !by_place).then_some(Typed {
            sign,
            presses: has,
            instead: None,
            command: false,
        });
    };
    let held_for = |key: Option<&str>| held.holds(|c| key.is_some() && b.target(&c.to_string(), 0, reached) == key);
    let holds = Holds {
        shift: (typing.shift.iter()).any(|&k| held_for(names.get(k).copied())),
        ctrl: command || held_for(typing.ctrl.and_then(|k| names.get(k).copied())),
        third: held_for(names.get(typing.third).copied()),
    };
    let place = line.and_then(|k| names.iter().position(|n| *n == k.target));
    let named = by_sign(sign, Some(holds)).is_some_and(reached);
    let aim = typing.aim(sign, place, holds).filter(|_| !named);
    Some(Typed {
        sign,
        presses: named || aim.is_some(),
        instead: aim.and_then(|a| a.instead),
        command,
    })
}

/// [`verdict_on`] of a key edge on a phone without a keyboard, or with one that nobody reaches.
#[must_use]
pub fn verdict(
    b: &KeyBindings,
    held: &mut ngfxe_app_model::tap::Held,
    code: &str,
    down: bool,
    repeat: bool,
    phone: Option<Reached<'_>>,
    text_focus: bool,
) -> KeyVerdict {
    let edge = Edge {
        code,
        down,
        repeat,
        text_focus,
        typed: None,
    };
    verdict_on(b, held, edge, phone, None)
}

/// [`KeyVerdict`] of one key edge (the rule of `ngfxe_app_model::tap::tap_key_in` with the page's `bound`, and of
/// `ngfxe_app_model::typing` for a key that types a character). `phone`: the running phone, by the keys a person
/// reaches on it; `None` when no phone shows. `keyboard`: its keyboard, while a person reaches that.
#[must_use]
pub(crate) fn verdict_on(
    b: &KeyBindings,
    held: &mut ngfxe_app_model::tap::Held,
    edge: Edge<'_>,
    phone: Option<Reached<'_>>,
    keyboard: Option<Keyboard<'_>>,
) -> KeyVerdict {
    let Edge {
        code,
        down,
        repeat,
        text_focus,
        typed: _,
    } = edge;
    // a key the key map's vocabulary names (`ngfxe_app_model::keycode::W3C_NAMES`, the client's `KEY_CODES`); any other
    // (a legacy name, `Unidentified`) is left to the browser
    let known = ngfxe_app_model::keycode::W3C_NAMES.contains(&code);
    let (true, Ok(c)) = (known, Code::from_str(code)) else {
        return KeyVerdict {
            prevent: false,
            shortcut: None,
            send: Vec::new(),
            lacks: None,
            instead: None,
        };
    };
    let table = table_of(b);
    let presses = |code: &str, mods: Mods| phone.is_some_and(|reached| b.target(code, mods.bits(), reached).is_some());
    let own = |c: Code| presses(&c.to_string(), Mods::NONE);
    let claims = |c: Code| {
        phone
            .zip(keyboard)
            .is_some_and(|(reached, Keyboard { typing, names })| {
                let target = b.target(&c.to_string(), 0, reached);
                target.is_some_and(|name| names.iter().position(|n| *n == name).is_some_and(|k| typing.claims(k)))
            })
    };
    // the keys held once this edge has come; the tap's rule takes the edge itself, by what was held before
    let mut now = held.clone();
    now.edge(c, down);
    let mods = now.mods_for(c, own, b.macos);
    let on_phone = phone.and_then(|reached| typed_on(b, &now, edge, mods, reached, keyboard));
    let command = on_phone.as_ref().is_some_and(|t| t.command);
    let claims = |c: Code| claims(c) || command && ngfxe_app_model::tap::modifier_of(c) == Some(Mods::META);
    let keys = ngfxe_app_model::tap::TapKeys {
        shortcuts: &table,
        bound: &own,
        claims: &claims,
        types: on_phone.as_ref().is_some_and(|t| t.presses),
        letters: keyboard.is_some(),
    };
    let action = ngfxe_app_model::tap::tap_key_in(keys, held, c, down, repeat, phone.is_some(), text_focus);
    let typed = on_phone.as_ref().map(|t| t.sign);
    // a character is never the browser's, though the phone lacks it: it would search the page
    let idle = ngfxe_app_model::tap::idle(c, mods, keyboard.is_some());
    let bound = phone.is_some() && !text_focus && (on_phone.is_some() || presses(code, mods) || idle);
    let instead = on_phone.as_ref().and_then(|t| t.instead).filter(|_| !repeat);
    let lacks = on_phone
        .filter(|t| !repeat && (!t.presses || t.instead.is_some()))
        .map(|t| t.sign);
    // such a key-down while the phone has the keyboard is kept from the browser and remembered; its key-up is kept
    // only if the press was (`Held::keep`), since Space's key-up activates a focused button
    let to_phone = matches!(action, ngfxe_app_model::tap::TapAction::Phone(_));
    let kept = if down {
        if bound && to_phone {
            held.keep(c);
        }
        bound
    } else {
        held.release_kept(c)
    };
    match action {
        ngfxe_app_model::tap::TapAction::Shortcut(cmd) => KeyVerdict {
            prevent: true,
            shortcut: Some(cmd.name().to_owned()),
            send: Vec::new(),
            lacks: None,
            instead: None,
        },
        ngfxe_app_model::tap::TapAction::Phone(cmds) => KeyVerdict {
            prevent: kept,
            shortcut: None,
            send: cmds
                .into_iter()
                .filter_map(|c| match c {
                    PhoneCmd::Key {
                        code,
                        mods,
                        down,
                        repeat,
                        ..
                    } => Some(PhoneCommand::Key {
                        code: code.to_string(),
                        mods: mods.bits(),
                        down,
                        repeat,
                        typed: typed.filter(|_| down),
                    }),
                    PhoneCmd::FocusLost => Some(PhoneCommand::FocusLost),
                    _ => None,
                })
                .collect(),
            lacks,
            instead,
        },
        ngfxe_app_model::tap::TapAction::None => KeyVerdict {
            prevent: false,
            shortcut: None,
            send: Vec::new(),
            lacks: None,
            instead: None,
        },
    }
}

/// The shortcut table [`KeyBindings`] lists.
#[must_use]
pub fn table_of(b: &KeyBindings) -> Table {
    let moved: Vec<ngfxe_app_model::shortcuts::Shortcut> = b
        .shortcuts
        .iter()
        .filter_map(|s| {
            Some(ngfxe_app_model::shortcuts::Shortcut {
                key: KeySpec::new(Code::from_str(&s.code).ok()?, Mods::from_bits(s.mods)),
                cmd: ngfxe_app_model::shortcuts::ShortcutCmd::from_name(&s.command)?,
            })
        })
        .collect();
    Table::exactly(b.macos, &moved)
}
