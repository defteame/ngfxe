// SPDX-License-Identifier: MPL-2.0

//! A phone's own files as a change names them: a file to delete by where it is and what it was when it was listed
//! ([`FileHeld`]), or a Java app's folder with all that is in it ([`AppHeld`]), a folder to put files into ([`FolderHeld`]), and what a delete did ([`FilesDeleted`]). The running
//! phone makes the change itself, asked over its cable; nothing writes its flash. A file or a folder on the memory card says so
//! (`card`): with the phone switched off, the card is changed as a card reader changes it.

use ngfxe_media::personal::When;
use serde::{Deserialize, Serialize};

/// A file that was left out of something, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LeftOut {
    /// The file: its name, or its path in what was picked or dropped.
    pub name: String,
    /// Why.
    pub why: String,
    /// The family of phones it is of, where this build is made without that family: a page that offers the family loads
    /// its module, which takes the file in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub family: Option<String>,
}

impl LeftOut {
    /// The file `name`, left out for `why`.
    #[must_use]
    pub fn new(name: impl Into<String>, why: impl Into<String>) -> LeftOut {
        LeftOut {
            name: name.into(),
            why: why.into(),
            family: None,
        }
    }
}

/// A file of the phone's as it was listed. The phone gives a deleted file's number to the next one it makes, so a delete
/// compares all of this first and leaves another file alone. What is left out was not known and is not compared.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FileHeld {
    /// Its number in the phone's file system; none where files are named by path alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub id: Option<u32>,
    /// The names of the folders it is in, from the top, as the phone has them.
    pub folder: Vec<String>,
    /// Its name, as the phone has it.
    pub name: String,
    /// The type the phone's store gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub store_type: Option<u32>,
    /// The size the phone recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub size: Option<u32>,
    /// The time the phone gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<When>,
    /// Its bytes' checksum, as the phone computes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub crc: Option<u16>,
    /// Where it is a Java app's folder: the app, which goes whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub app: Option<AppHeld>,
    /// It is on the memory card, its folders those from the card's top.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub card: bool,
}

/// A Java app of the phone's as it was listed: what is in its folder. All of it is compared before any is deleted, and an
/// app that was used since, or has one file more, is left alone.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AppHeld {
    /// Its name, as it may be shown.
    pub name: String,
    /// Every file in its folder, in the order they go.
    pub files: Vec<FileHeld>,
}

impl core::fmt::Debug for AppHeld {
    /// How many files it has, never its name.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("AppHeld")
            .field("files", &self.files.len())
            .finish_non_exhaustive()
    }
}

impl core::fmt::Debug for FileHeld {
    /// Where it is, never its name: that is the person's.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileHeld").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A folder of the phone's that files can be put into.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderHeld {
    /// Its number in the phone's file system; none where folders are named by path alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub id: Option<u32>,
    /// Its path: the names from the top, its own the last, as the phone has them; on the card, from the card's top (none: the
    /// card's top itself).
    pub path: Vec<String>,
    /// The same for a person (`Gallery › Graphics`, `Memory card › Music files`).
    pub words: String,
    /// It is on the memory card.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub card: bool,
}

impl core::fmt::Debug for FolderHeld {
    /// Where it is, never its name: that may be the person's.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FolderHeld")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A delete that waits or is under way. A Java app counts as one file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilesDeleting {
    /// The files done with so far.
    pub done: u32,
    /// The files to delete.
    pub of: u32,
    /// What it waits for, for people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<String>,
}

/// What a delete did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilesDeleted {
    /// The files deleted, a Java app one of them.
    pub files: u32,
    /// The folders deleted.
    #[serde(default, skip_serializing_if = "none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub folders: u32,
    /// The files left as they are, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LeftOut>>", optional))]
    pub left_out: Vec<LeftOut>,
    /// Why it ended before its end: files before it may be deleted, which the listing shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

impl FilesDeleted {
    /// How many files it dealt with, deleted or not.
    #[must_use]
    pub fn dealt_with(&self) -> u32 {
        let left = u32::try_from(self.left_out.len()).unwrap_or(u32::MAX);
        self.files.saturating_add(self.folders).saturating_add(left)
    }

    /// A delete that ended for `why`.
    #[must_use]
    pub fn ended(why: &str) -> FilesDeleted {
        FilesDeleted {
            error: Some(why.to_owned()),
            ..FilesDeleted::default()
        }
    }
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` gives a reference"
)]
const fn none(n: &u32) -> bool {
    *n == 0
}

/// What became of a folder to make on a running phone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FolderMade {
    /// Its path from its drive's top, once it is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub path: Option<String>,
    /// Why it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

impl FolderMade {
    /// There is something named `name` already.
    #[must_use]
    pub fn taken(name: &str) -> FolderMade {
        FolderMade::not(&format!("There is a file or folder named {name} already."))
    }

    /// It was not made, for `why`.
    #[must_use]
    pub fn not(why: &str) -> FolderMade {
        FolderMade {
            path: None,
            error: Some(why.to_owned()),
        }
    }
}

/// Whether `name` is one name, and not a way to somewhere else.
#[must_use]
pub fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['\\', '/', ':'])
}

/// The folders that a by-path file system came with (the 3220's, the 6020's), which all have a name of one kind. The phone
/// marks most of them as its own, and its mark is asked for before a folder is deleted. Whatever deletes one asks here for
/// the rest.
pub mod predefined {
    /// The ones that a menu of the phone names.
    pub const NAMED: [&str; 17] = [
        "predefgallery",
        "predefphotos",
        "predefvideos",
        "predefmusic",
        "predefgraphics",
        "predefclipart",
        "predefcliparts",
        "predeftones",
        "predefrecordings",
        "predefthemes",
        "predeffilereceived",
        "predeffilerecieved",
        "predefreceived",
        "predefmessages",
        "predefjava",
        "predefplaylist",
        "predefhiddenfolder",
    ];

    /// Whether the folder `name` is one of them.
    #[must_use]
    pub fn is(name: &str) -> bool {
        name.get(..6).is_some_and(|n| n.eq_ignore_ascii_case("predef"))
    }

    /// Whether the folder at `path` (its raw names from the top) is, or lies in, one that no menu names: the phone's software
    /// alone puts anything there, and it does not mark every folder in it \[C:run: `themes_setup2` in the 3220's and the
    /// 6020's `predefthemeactive`\].
    #[must_use]
    pub fn unnamed(path: &[String]) -> bool {
        let named = |name: &str| NAMED.iter().any(|n| n.eq_ignore_ascii_case(name));
        path.iter().any(|name| is(name) && !named(name))
    }
}

/// What a computer may change in the own memory of a Symbian OS phone (its C:) while the phone runs, by the names of a folder
/// from the drive's top. The page offers nothing else, and whatever carries a change out asks here again. A phone that does
/// not run has its memory left alone.
pub mod series60 {
    use super::plain;

    /// The folders a Series 60 phone keeps in [`TOPS`]' first for each kind of file.
    pub const KINDS: [&str; 6] = ["Images", "Sounds", "Videos", "Games", "Installs", "Others"];
    /// The same of a phone whose own folder is called *My files*.
    const MY_KINDS: [&str; 4] = ["Images", "Sound clips", "Video clips", "Downloaded"];
    /// The folder with all that is a person's, by the names the phones have for it, and the ones in it for each kind
    /// \[C:run: the 7610 and the 6600; the 9500; the 7710\].
    pub const TOPS: [(&str, &[&str]); 3] = [("Nokia", &KINDS), ("My files", &MY_KINDS), ("Mydocs", &MY_KINDS)];

    /// The folders for each kind in `top`, where that is a person's.
    fn kinds(top: &str) -> Option<&'static [&'static str]> {
        let (_, kinds) = TOPS.iter().find(|(t, _)| t.eq_ignore_ascii_case(top))?;
        Some(kinds)
    }

    /// Whether files and folders may be put into `folder` and deleted from it: the person's own folder and all in it.
    #[must_use]
    pub fn is_persons(folder: &[String]) -> bool {
        folder.first().is_some_and(|top| kinds(top).is_some()) && folder.iter().all(|f| plain(f))
    }

    /// Whether `folder` is one the phone counts on, which is not deleted: the person's own, and its folder for a kind.
    #[must_use]
    pub fn stays(folder: &[String]) -> bool {
        match folder {
            [top] => kinds(top).is_some(),
            [top, kind] => kinds(top).is_some_and(|all| all.iter().any(|k| k.eq_ignore_ascii_case(kind))),
            _ => false,
        }
    }
}

/// What a person is told of a file that was not deleted, and of a delete that ended early.
pub mod words {
    /// It is gone.
    pub const GONE: &str = "It is no longer on the phone.";
    /// Another file has its place.
    pub const CHANGED: &str = "It changed since it was listed, so it was left as it is.";
    /// The phone refused.
    pub const REFUSED: &str = "The phone did not delete it.";
    /// The phone has it open.
    pub const IN_USE: &str = "The phone has it open. Close it there, then try again.";
    /// A folder has something in it that was not listed.
    pub const FOLDER_CHANGED: &str = "The folder changed since it was listed, so nothing was deleted.";
    /// The phone refused a new folder.
    pub const NOT_MADE: &str = "The phone did not make the folder.";
    /// The folder a new one was to go into is gone.
    pub const INTO_GONE: &str = "The folder to make it in is no longer on the phone.";
    /// No folder can be made there, or by that name.
    pub const NOT_THERE: &str = "No folder can be made there.";
    /// The phone refused once some of an app was gone.
    pub const PART: &str = "The phone deleted only a part of it. The list shows what is left.";
    /// No phone runs.
    pub const NO_PHONE: &str = "Start the phone first: its files are changed while it runs.";
    /// This phone's cable does not do it.
    pub const NO_CABLE: &str = "This phone's files can't be changed.";
    /// They are not a person's to change ([`super::series60`], [`super::predefined`]).
    pub const OWN: &str = "These are the phone's own files, so they stay as they are.";
    /// One is under way.
    pub const BUSY: &str = "Other files are being deleted. Try again when that is done.";
    /// The person cancelled it.
    pub const STOPPED: &str = "Cancelled. The list shows what is left.";
    /// The phone stopped answering.
    pub const SILENT: &str = "The phone didn't answer. The list shows what is left.";
    /// The phone takes no notice of the cable for now: it may be asking its person something first.
    pub const FIRST: &str = "If the phone asks for the time and the date, answer that first.";
    /// It took no notice until the end.
    pub const UNNOTICED: &str =
        "The phone didn't answer. If it asks for the time and the date, answer that first, then try again.";
}
