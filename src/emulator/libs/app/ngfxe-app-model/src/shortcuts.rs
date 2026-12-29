// SPDX-License-Identifier: MPL-2.0

//! The app's own shortcuts, fixed and listed once here: used by the menus, the key-map help, the key map's refusal of a
//! line that takes one, and the key tap, which asks this table before the key map so a key never does two things (while
//! a phone's keyboard has the Ctrl key for itself, the map goes first: [`crate::tap`]). On macOS a shortcut's Ctrl is
//! the Command key; a key-map line's `Ctrl` is always the Control key.
//!
//! A page uses this table with some commands moved to other keys by the key map's `[shortcuts.web]` section
//! ([`Table::with`]): a page never sees Ctrl+T, Ctrl+N, Ctrl+W or Alt+F4 (the browser's tabs and windows), should not
//! take Ctrl+L, Ctrl+H, Ctrl+R or Ctrl+K (address bar, history, reload, search), and many keyboards lack Pause. The
//! window, its menus and the page's key listeners ask a [`Table`].

use crate::keycode::{Code, KeySpec, Mods};

/// What a shortcut does.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShortcutCmd {
    /// Hold the power key: on, or off.
    PowerHold,
    /// Pause or resume the machine.
    Pause,
    /// Real time or as fast as it goes.
    Speed,
    /// A short message from the network.
    Sms,
    /// A call to the phone.
    Call,
    /// The far end hangs up.
    Hangup,
    /// Save the whole machine.
    SnapSave,
    /// Load a saved machine.
    SnapLoad,
    /// Load the last one saved.
    SnapLast,
    /// The window and the screen as PNGs.
    Shot,
    /// Help: the keyboard map.
    KeymapShow,
    /// Read the keyboard map again.
    KeymapReload,
    /// A larger screen.
    ZoomIn,
    /// A smaller one.
    ZoomOut,
    /// The screen as large as fits.
    ZoomFit,
    /// Close the window: the session ends.
    Close,
}

impl ShortcutCmd {
    /// Every command, in the enum's order.
    pub const ALL: [ShortcutCmd; 16] = [
        ShortcutCmd::PowerHold,
        ShortcutCmd::Pause,
        ShortcutCmd::Speed,
        ShortcutCmd::Sms,
        ShortcutCmd::Call,
        ShortcutCmd::Hangup,
        ShortcutCmd::SnapSave,
        ShortcutCmd::SnapLoad,
        ShortcutCmd::SnapLast,
        ShortcutCmd::Shot,
        ShortcutCmd::KeymapShow,
        ShortcutCmd::KeymapReload,
        ShortcutCmd::ZoomIn,
        ShortcutCmd::ZoomOut,
        ShortcutCmd::ZoomFit,
        ShortcutCmd::Close,
    ];

    /// Its name in a key map's `[shortcuts.web]` section.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ShortcutCmd::PowerHold => "power",
            ShortcutCmd::Pause => "pause",
            ShortcutCmd::Speed => "speed",
            ShortcutCmd::Sms => "sms",
            ShortcutCmd::Call => "call",
            ShortcutCmd::Hangup => "hangup",
            ShortcutCmd::SnapSave => "save",
            ShortcutCmd::SnapLoad => "load",
            ShortcutCmd::SnapLast => "load-last",
            ShortcutCmd::Shot => "screenshot",
            ShortcutCmd::KeymapShow => "keymap",
            ShortcutCmd::KeymapReload => "keymap-reload",
            ShortcutCmd::ZoomIn => "zoom-in",
            ShortcutCmd::ZoomOut => "zoom-out",
            ShortcutCmd::ZoomFit => "zoom-fit",
            ShortcutCmd::Close => "close",
        }
    }

    /// The command of a name ([`ShortcutCmd::name`], ASCII case ignored).
    #[must_use]
    pub fn from_name(name: &str) -> Option<ShortcutCmd> {
        ShortcutCmd::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name))
    }

    /// What it does, for people.
    #[must_use]
    pub const fn what(self) -> &'static str {
        match self {
            ShortcutCmd::PowerHold => "Switch on or off",
            ShortcutCmd::Pause => "Pause or resume",
            ShortcutCmd::Speed => "Speed: Realtime or Unlimited",
            ShortcutCmd::Sms => "Incoming message",
            ShortcutCmd::Call => "Incoming call",
            ShortcutCmd::Hangup => "The caller hangs up",
            ShortcutCmd::SnapSave => "Save a snapshot",
            ShortcutCmd::SnapLoad => "Load a snapshot",
            ShortcutCmd::SnapLast => "Load the last snapshot",
            ShortcutCmd::Shot => "Screenshot",
            ShortcutCmd::KeymapShow => "Keyboard map",
            ShortcutCmd::KeymapReload => "Reload keyboard map",
            ShortcutCmd::ZoomIn => "Zoom in",
            ShortcutCmd::ZoomOut => "Zoom out",
            ShortcutCmd::ZoomFit => "Fit",
            ShortcutCmd::Close => "Close the window",
        }
    }
}

/// One shortcut.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// The key and its modifiers (Ctrl: Command on macOS).
    pub key: KeySpec,
    /// What it does.
    pub cmd: ShortcutCmd,
}

const fn sc(code: Code, mods: Mods, cmd: ShortcutCmd) -> Shortcut {
    Shortcut {
        key: KeySpec::new(code, mods),
        cmd,
    }
}

/// The table.
pub const SHORTCUTS: [Shortcut; 20] = [
    sc(Code::KeyO, Mods::CTRL, ShortcutCmd::PowerHold),
    sc(Code::Pause, Mods::NONE, ShortcutCmd::Pause),
    sc(Code::Space, Mods::CTRL, ShortcutCmd::Pause),
    sc(Code::KeyM, Mods::CTRL, ShortcutCmd::Speed),
    sc(Code::KeyT, Mods::CTRL, ShortcutCmd::Sms),
    sc(Code::KeyI, Mods::CTRL, ShortcutCmd::Call),
    sc(Code::KeyH, Mods::CTRL, ShortcutCmd::Hangup),
    sc(Code::KeyS, Mods::CTRL, ShortcutCmd::SnapSave),
    sc(Code::KeyL, Mods::CTRL, ShortcutCmd::SnapLoad),
    sc(Code::KeyL, Mods::CTRL.with(Mods::SHIFT), ShortcutCmd::SnapLast),
    sc(Code::KeyP, Mods::CTRL, ShortcutCmd::Shot),
    sc(Code::KeyK, Mods::CTRL, ShortcutCmd::KeymapShow),
    sc(Code::KeyR, Mods::CTRL, ShortcutCmd::KeymapReload),
    sc(Code::Equal, Mods::CTRL, ShortcutCmd::ZoomIn),
    sc(Code::NumpadAdd, Mods::CTRL, ShortcutCmd::ZoomIn),
    sc(Code::Minus, Mods::CTRL, ShortcutCmd::ZoomOut),
    sc(Code::NumpadSubtract, Mods::CTRL, ShortcutCmd::ZoomOut),
    sc(Code::Digit0, Mods::CTRL, ShortcutCmd::ZoomFit),
    sc(Code::Numpad0, Mods::CTRL, ShortcutCmd::ZoomFit),
    sc(Code::F4, Mods::ALT, ShortcutCmd::Close),
];

/// A shortcut table: the native one, or the web's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    entries: Vec<Shortcut>,
    macos: bool,
}

impl Table {
    /// The built-in table ([`SHORTCUTS`]), before `[shortcuts.web]` moves any, on a host that is (or is not) macOS.
    #[must_use]
    pub fn builtin(macos: bool) -> Table {
        Table {
            entries: SHORTCUTS.to_vec(),
            macos,
        }
    }

    /// No shortcut at all (a key map's `[keys]` read for the web, whose own table is asked after).
    #[must_use]
    pub fn none(macos: bool) -> Table {
        Table {
            entries: Vec::new(),
            macos,
        }
    }

    /// Exactly these shortcuts, in order (a table as the web core's protocol lists it, read back).
    #[must_use]
    pub fn exactly(macos: bool, entries: &[Shortcut]) -> Table {
        Table {
            entries: entries.to_vec(),
            macos,
        }
    }

    /// The native table with every command `moved` names on its keys there instead of its native ones (a key map's
    /// `[shortcuts.web]` lines, in order; a command named twice has both keys).
    #[must_use]
    pub fn with(macos: bool, moved: &[Shortcut]) -> Table {
        let mut entries: Vec<Shortcut> = SHORTCUTS
            .iter()
            .filter(|s| !moved.iter().any(|m| m.cmd == s.cmd))
            .copied()
            .collect();
        for m in moved {
            entries.retain(|e| e.key != m.key);
            entries.push(*m);
        }
        Table { entries, macos }
    }

    /// The shortcuts, in order.
    #[must_use]
    pub fn entries(&self) -> &[Shortcut] {
        &self.entries
    }

    /// Whether this is macOS's (Ctrl is the Command key).
    #[must_use]
    pub const fn macos(&self) -> bool {
        self.macos
    }

    /// The command a key takes with exactly these modifiers, the table's own spelling (a key map's refusal).
    #[must_use]
    pub fn takes(&self, key: KeySpec) -> Option<ShortcutCmd> {
        self.entries.iter().find(|s| s.key == key).map(|s| s.cmd)
    }

    /// The command a key held on this host takes: on macOS the table's Ctrl is the Command key, so Cmd+S saves and
    /// Control+S is left to the key map.
    #[must_use]
    pub fn command(&self, key: KeySpec) -> Option<ShortcutCmd> {
        if !self.macos {
            return self.takes(key);
        }
        if key.mods.contains(Mods::CTRL) {
            return None;
        }
        let mods = if key.mods.contains(Mods::META) {
            key.mods.without(Mods::META).with(Mods::CTRL)
        } else {
            key.mods
        };
        self.takes(KeySpec::new(key.code, mods))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first shortcut of a command as the menus show it (the protocol's shortcut list, `KeySpec::friendly`).
    fn text(t: &Table, cmd: ShortcutCmd) -> Option<String> {
        t.entries().iter().find(|s| s.cmd == cmd).map(|s| s.key.friendly())
    }

    #[test]
    fn every_command_has_a_shortcut_and_none_is_there_twice() {
        for (i, a) in SHORTCUTS.iter().enumerate() {
            assert!(!a.cmd.what().is_empty());
            for b in &SHORTCUTS[i + 1..] {
                assert_ne!(a.key, b.key);
            }
        }
        let native = Table::builtin(false);
        for c in ShortcutCmd::ALL {
            assert!(text(&native, c).is_some(), "{c:?}");
        }
        assert_eq!(
            native.takes(KeySpec::new(Code::KeyS, Mods::CTRL)),
            Some(ShortcutCmd::SnapSave)
        );
        assert_eq!(native.takes(KeySpec::new(Code::KeyS, Mods::NONE)), None);
        assert_eq!(text(&native, ShortcutCmd::SnapSave).as_deref(), Some("Ctrl+S"));
        assert_eq!(text(&native, ShortcutCmd::SnapLast).as_deref(), Some("Ctrl+Shift+L"));
        assert_eq!(text(&native, ShortcutCmd::ZoomIn).as_deref(), Some("Ctrl+Equals"));
        assert_eq!(text(&native, ShortcutCmd::ZoomFit).as_deref(), Some("Ctrl+0"));
        assert_eq!(text(&native, ShortcutCmd::Close).as_deref(), Some("Alt+F4"));
        assert_eq!(text(&native, ShortcutCmd::Pause).as_deref(), Some("Pause"));
    }

    #[test]
    fn names_read_back_and_the_web_moves_commands() {
        for c in ShortcutCmd::ALL {
            assert_eq!(ShortcutCmd::from_name(c.name()), Some(c));
        }
        assert_eq!(ShortcutCmd::from_name("SMS"), Some(ShortcutCmd::Sms));
        assert_eq!(ShortcutCmd::from_name("nothing"), None);
        let alt_shift = Mods::ALT.with(Mods::SHIFT);
        let t = Table::with(
            false,
            &[
                sc(Code::KeyT, alt_shift, ShortcutCmd::Sms),
                sc(Code::KeyP, alt_shift, ShortcutCmd::Pause),
            ],
        );
        assert_eq!(
            t.command(KeySpec::new(Code::KeyT, Mods::CTRL)),
            None,
            "Ctrl+T is the browser's"
        );
        assert_eq!(t.command(KeySpec::new(Code::KeyT, alt_shift)), Some(ShortcutCmd::Sms));
        assert_eq!(t.command(KeySpec::new(Code::Pause, Mods::NONE)), None);
        assert_eq!(
            t.command(KeySpec::new(Code::Space, Mods::CTRL)),
            None,
            "a moved command leaves all its native keys"
        );
        assert_eq!(
            t.command(KeySpec::new(Code::KeyS, Mods::CTRL)),
            Some(ShortcutCmd::SnapSave)
        );
        assert_eq!(text(&t, ShortcutCmd::Sms).as_deref(), Some("Alt+Shift+T"));
        assert_eq!(
            text(&Table::builtin(false), ShortcutCmd::Sms).as_deref(),
            Some("Ctrl+T")
        );
    }

    #[test]
    fn macos_uses_command() {
        let cmd_s = KeySpec::new(Code::KeyS, Mods::META);
        let ctrl_s = KeySpec::new(Code::KeyS, Mods::CTRL);
        let (mac, other) = (Table::builtin(true), Table::builtin(false));
        assert_eq!(mac.command(cmd_s), Some(ShortcutCmd::SnapSave));
        assert_eq!(mac.command(ctrl_s), None);
        assert_eq!(other.command(ctrl_s), Some(ShortcutCmd::SnapSave));
        assert_eq!(other.command(cmd_s), None);
        assert_eq!(
            mac.command(KeySpec::new(Code::Pause, Mods::NONE)),
            Some(ShortcutCmd::Pause)
        );
    }
}
