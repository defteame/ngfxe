// SPDX-License-Identifier: MPL-2.0

//! What files are for: an import ([`ImportFor`]) and its report ([`ImportReport`]), the host's file dialog
//! ([`PickFor`]), and what files dragged over the host's window hold ([`DragGuess`]).

#[cfg(doc)]
use super::{Capability, Command, Event};
use serde::{Deserialize, Serialize};

/// What the files of an import are for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ImportFor {
    /// Flash images (the image picker, a drop): kept in storage and listed. A dropped folder's files keep their places:
    /// a die cache's `<build>/r<N>/final.nor` (with its `stamp.json`) is a die of the cache, a phone folder
    /// (`media/upp.nor`) a kept phone, anything else an image.
    Images,
    /// The camera input's picture file.
    Camera,
    /// The microphone input's WAV file.
    Mic,
    /// A snapshot to load into the running phone.
    Snapshot,
    /// Files a measurement reads once (the test drivers' probes): not kept.
    Probe,
    /// Skins (`docs/architecture/apps.md#phone-skins`): a dropped or picked folder's files (the package's `skin.json`
    /// at its root or in one folder) or `.ngfxe-skin` files, each checked and imported into storage's `skins/<id>/`.
    /// [`Event::ImportReport`] says what each became, and the library follows.
    Skins,
}

/// What an import did ([`Event::ImportReport`]): what it took in, each file it left out and why, and any other notes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImportReport {
    /// Flash images imported: kept in storage (the web), or listed by their paths (the desktop).
    pub images: u32,
    /// Phone instances imported.
    pub phones: u32,
    /// The files not imported.
    pub left_out: Vec<LeftOut>,
    /// The rest, a line each: a skin imported, a picture's or a sound's path, a folder's other files.
    pub notes: Vec<String>,
}

impl ImportReport {
    /// A report of `notes` alone.
    #[must_use]
    pub fn notes(notes: Vec<String>) -> ImportReport {
        ImportReport {
            notes,
            ..ImportReport::default()
        }
    }
}

/// A file an import did not take in ([`ImportReport::left_out`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LeftOut {
    /// The file: its name, or its path in what was picked or dropped.
    pub name: String,
    /// Why.
    pub why: String,
}

impl LeftOut {
    /// The file `name`, left out for `why`.
    #[must_use]
    pub fn new(name: impl Into<String>, why: impl Into<String>) -> LeftOut {
        LeftOut {
            name: name.into(),
            why: why.into(),
        }
    }
}

/// What the host's file dialog is for ([`Command::Pick`]): the page's pickers ([`Capability::Import`], bytes copied
/// into storage) as host dialogs, whose files are taken in by path ([`Capability::HostDialogs`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PickFor {
    /// Flash images (several): listed by path, as the recent list.
    Images,
    /// A folder (*Import phone instance folder…*): a die cache, phone folders, or images.
    Folder,
    /// An exported instance's zip (*Import phone instance…*): its phone folder taken in.
    Instance,
    /// A picture for the camera: its path answered as [`Event::Imported`] (the options' `camera_file`).
    Camera,
    /// A WAV for the microphone: its path answered as [`Event::Imported`] (the options' `mic_file`).
    Mic,
    /// A snapshot loaded into the running phone (*Load snapshot…*); the dialog starts in its snapshots' folder.
    Snapshot,
    /// Content installed on the running phone (*Install content…*, several).
    Content,
    /// A skin: a `.ngfxe-skin`, or a package's `skin.json`.
    Skin,
    /// A skin's folder.
    SkinFolder,
    /// The files of a firmware package (*New phone › Build from your firmware*, several): identified and answered as
    /// [`Event::FirmwareFiles`], never added to the list.
    Firmware,
    /// A firmware package's folder, unpacked or installed: its files identified as one set and answered as
    /// [`Event::FirmwareFiles`], never added to the list.
    FirmwareFolder,
}

/// What files dragged over the host's window hold, as far as their drop's route goes ([`Event::Drag`]): the page's own
/// guess for its own drags, where the browser gives only the items' types.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DragGuess {
    /// Every one is content for the running phone (a JAR, a picture, a tone, a card …).
    Content,
    /// Firmware for the list of phones, a skin, or a mix.
    Unknown,
}
