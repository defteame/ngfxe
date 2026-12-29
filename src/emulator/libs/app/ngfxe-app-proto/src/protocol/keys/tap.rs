// SPDX-License-Identifier: MPL-2.0

//! The tap's rule as a page applies it over [`KeyBindings`]: the reference model of `@ngfxe/core`'s `keyboard`, whose
//! cases (`tap-cases.json`) hold the page's twin to it. Built only for the generator and tests (`cfg(test)`, feature
//! `ts`); no core runs it.

use core::str::FromStr as _;

use super::{KeyBindings, KeyChord, KeyVerdict};
use crate::protocol::PhoneCommand;
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keycode::{Code, KeySpec, Mods};
use ngfxe_app_model::shortcuts::Table;
use ngfxe_app_model::tap::PHONE_CTRL;

/// Whether a person reaches a key of the phone in its position now, by the key's name. Asked of a keyboard's keys
/// alone.
pub(crate) type Reached<'a> = &'a dyn Fn(&str) -> bool;

impl KeyBindings {
    /// The phone key a PC key presses: the line for exactly these modifiers, or with Shift alone held the key's own
    /// line; a keyboard's first, where `reached` says that a person reaches its key (the rule of
    /// `ngfxe_app_model::keymap::KeyMap::lookup_reached`).
    #[must_use]
    pub fn target(&self, code: &str, mods: u8, reached: Reached<'_>) -> Option<&str> {
        let line = |keyboard: bool| {
            let find = |m: u8| {
                let of = |k: &&KeyChord| k.keyboard == keyboard && k.code == code && k.mods == m;
                self.keys.iter().find(of)
            };
            find(mods)
                .or_else(|| (mods == Mods::SHIFT.bits()).then(|| find(0)).flatten())
                .map(|k| k.target.as_str())
        };
        line(true).filter(|t| reached(t)).or_else(|| line(false))
    }
}

/// [`KeyVerdict`] of one key edge (the rule of `ngfxe_app_model::tap::tap_key_in` with the page's `bound`). `phone`:
/// the running phone, by the keys a person reaches on it; `None` when no phone shows.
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
    // a key the key map's vocabulary names (`ngfxe_app_model::keycode::W3C_NAMES`, the client's `KEY_CODES`); any other
    // (a legacy name, `Unidentified`) is left to the browser
    let known = ngfxe_app_model::keycode::W3C_NAMES.contains(&code);
    let (true, Ok(c)) = (known, Code::from_str(code)) else {
        return KeyVerdict {
            prevent: false,
            shortcut: None,
            send: Vec::new(),
        };
    };
    let table = table_of(b);
    let presses = |code: &str, mods: Mods| phone.is_some_and(|reached| b.target(code, mods.bits(), reached).is_some());
    let own = |c: Code| presses(&c.to_string(), Mods::NONE);
    let ctrl = |c: Code| phone.is_some_and(|reached| b.target(&c.to_string(), 0, reached) == Some(PHONE_CTRL));
    let keys = ngfxe_app_model::tap::TapKeys {
        shortcuts: &table,
        bound: &own,
        ctrl: &ctrl,
    };
    let action = ngfxe_app_model::tap::tap_key_in(keys, held, c, down, repeat, phone.is_some(), text_focus);
    let bound = !text_focus && presses(code, held.mods_but(own));
    // a bound key-down while the phone has the keyboard is kept from the browser and remembered; its key-up is kept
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
                    } => Some(PhoneCommand::Key {
                        code: code.to_string(),
                        mods: mods.bits(),
                        down,
                        repeat,
                    }),
                    PhoneCmd::FocusLost => Some(PhoneCommand::FocusLost),
                    _ => None,
                })
                .collect(),
        },
        ngfxe_app_model::tap::TapAction::None => KeyVerdict {
            prevent: false,
            shortcut: None,
            send: Vec::new(),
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
