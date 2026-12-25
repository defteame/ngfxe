// SPDX-License-Identifier: MPL-2.0

//! What a host keeps, by kind ([`StorageUse`], *Storage…*'s rows): [`super::Event::Storage`] answers
//! [`super::Command::Storage`], [`super::Command::RemoveLeftovers`], [`super::Command::ClearData`] and
//! [`super::Command::ClearCache`].

use serde::{Deserialize, Serialize};

/// A kind of what a host keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    /// The phones' folders.
    Phones,
    /// The flash images: imported ones and the die caches' dies.
    Images,
    /// Downloads of flash images not finished (a part each).
    Downloads,
    /// The start-up cache: the DSP translator's profiles (`dsp-xlat/`) and the translators' stores (`xlat/`).
    Dsp,
    /// Imported skins and skin drafts.
    Skins,
    /// The key map, the launcher's memory and the other settings.
    Settings,
    /// Anything else (pictures and sounds for the camera and the microphone, temporaries).
    Other,
}

/// What one kind holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StoragePart {
    /// Its kind.
    pub kind: StorageKind,
    /// Its files' bytes.
    pub bytes: u64,
    /// Its files.
    pub files: u32,
}

/// Whether the browser's database answers nothing ([`super::Event::StorageSilent`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StorageSilence {
    /// Whether it is silent.
    pub silent: bool,
}

/// What a host keeps ([`super::Event::Storage`]): each kind's files, what *Remove leftovers* would remove, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StorageUse {
    /// Each kind that holds anything, in [`StorageKind`]'s order.
    pub parts: Vec<StoragePart>,
    /// What no phone uses, bytes: downloads stopped part way, temporaries a write left, empty folders, a phone folder
    /// left without a phone or an image.
    pub leftovers: u64,
    /// Those leftovers' files and folders.
    pub leftover_files: u32,
    /// The folders it is kept in (the desktop's: its data, its configuration, its die caches); empty in a browser.
    pub folders: Vec<String>,
    /// Why a phone stops *Clear all data* (it runs), or nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub busy: Option<String>,
}

impl StorageUse {
    /// Every kind's bytes.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
}
