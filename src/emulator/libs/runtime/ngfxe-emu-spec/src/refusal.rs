// SPDX-License-Identifier: MPL-2.0

//! Why an open refuses ([`OpenError`]): the options' parsers return it for a spelling they do not take, and the
//! session for every later check of its open. The session's `api` re-exports it.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_proto::payload::{ExitKind, Line, OpenStage};

/// What took a snapshot this session cannot go on from ([`OpenError::taken_by`]): another version of ngfxe, or this
/// phone in its other `--dsp` mode or with other settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenBy {
    /// One before this.
    Earlier,
    /// One after this.
    Later,
    /// This one, or one whose snapshots it reads, in the mode of this name (`hle`).
    Mode(&'static str),
    /// This phone, with these settings otherwise.
    Settings(Settings),
}

/// A setting that is part of the options a phone's machine is made with, one the apps offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// `--net off`: the operator network.
    Network,
    /// `--sim`.
    Sim,
    /// `--battery`.
    Battery,
    /// `--camera`.
    Camera,
}

impl Setting {
    /// Every one, in the order the apps show them.
    pub const ALL: [Setting; 4] = [Setting::Network, Setting::Sim, Setting::Battery, Setting::Camera];

    /// Its name, as the options of a phone in the apps spell it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Setting::Network => "network",
            Setting::Sim => "sim",
            Setting::Battery => "battery",
            Setting::Camera => "camera",
        }
    }
}

/// Some of the settings ([`Setting`]). None of them, where a snapshot says no more than that its settings were others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings(u8);

impl Settings {
    /// These and `s`.
    #[must_use]
    pub const fn with(self, s: Setting) -> Settings {
        Settings(self.0 | (1 << s as u8))
    }

    /// Each, in [`Setting::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Setting> {
        Setting::ALL.into_iter().filter(move |s| self.0 & (1 << *s as u8) != 0)
    }
}

/// What a snapshot's identities say of the session that refused it: whose it is, or what was otherwise then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apart {
    /// Its firmware is another: another phone's. Or this one's from another run, where the firmware's identity is taken
    /// over the phone's memory too, as the 8310's is (its header names no end of the software): the host tells them apart
    /// by the flash each phone's runs started on.
    Phone,
    /// The same firmware on another start of the flash: another phone's of the kind, or this one's from another run.
    Die,
    /// This phone's, under other machine options.
    Options,
}

/// Why `open` refused: the first check that fails, in [`OpenStage`] order, with the run's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenError {
    /// Where in the build.
    pub stage: OpenStage,
    /// The exit it leads to.
    pub exit: ExitKind,
    /// The run's stderr lines, without the `ngfxe: ` prefix of the first.
    pub lines: Vec<String>,
    /// What was printed before the refusal, in order (the build's header lines on stdout up to the refusal, a note on
    /// stderr); a frontend prints them, then the refusal.
    pub printed: Vec<Line>,
    /// The snapshot to restore is another version of ngfxe's or another `--dsp` mode's, and that is why it is refused;
    /// `None` for every other refusal, one of a snapshot among them.
    pub taken_by: Option<TakenBy>,
}

impl OpenError {
    /// A one-line refusal.
    #[must_use]
    pub fn new(stage: OpenStage, exit: ExitKind, line: impl Into<String>) -> OpenError {
        OpenError {
            stage,
            exit,
            lines: alloc::vec![line.into()],
            printed: Vec::new(),
            taken_by: None,
        }
    }
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            f.write_str(l)?;
        }
        Ok(())
    }
}

impl core::error::Error for OpenError {}
