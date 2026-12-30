// SPDX-License-Identifier: MPL-2.0

//! The files helper's messages: frames over its standard input and output, each the length of a JSON text and of its
//! bytes (two little-endian 32-bit counts), then the text and the bytes. The app asks ([`Ask`]), the helper answers
//! ([`Answer`]).

use std::io::{self, Read, Write};
use std::path::PathBuf;

use ngfxe_app_proto::protocol::{FilesSaved, FilesSaving, FilesSource, FilesState, FilesView, PersonalData};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::disk::To;
use crate::batch::Chosen;
use crate::reader::CARD_MAX;

/// The most bytes of a frame's JSON text.
const JSON_MAX: usize = 16 << 20;

/// What a piece of the phone's flash is ([`crate::reader::Head`]), its bytes beside.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flash {
    /// Where it came from.
    pub source: FilesSource,
    /// When it was kept or read, milliseconds since 1970.
    pub at: Option<u64>,
    /// It is the whole flash; else the blocks named.
    pub whole: bool,
    /// The blocks its bytes are.
    pub blocks: Vec<u32>,
    /// The phone may write on.
    pub running: bool,
    /// It is paused.
    pub paused: bool,
    /// The blocks' changes are known since the phone started.
    pub followed: bool,
    /// The phone's own time, microseconds.
    pub guest_us: u64,
    /// The blocks seen to change, each with the phone's own time then.
    pub changed: Vec<(u32, u64)>,
}

/// What a save or an export takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The files of these ids, and personal data beside them.
    Files(Vec<String>, Option<Box<PersonalData>>),
    /// Everything chosen.
    Everything(Chosen),
}

/// What the app asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    /// First: the phone as the page calls it, its name, model and firmware, and whether it came from someone else.
    Start {
        /// The page's key.
        key: String,
        /// Its name.
        name: String,
        /// Its model.
        model: String,
        /// Its firmware.
        firmware: String,
        /// The letter it has for its memory card's drive, where it has one.
        #[serde(default)]
        card_drive: Option<char>,
        /// It was imported: what is saved from it is marked as from the internet.
        elsewhere: bool,
    },
    /// The images the phone starts from, before its flash, as the volume of its DiskOnChip they lie in, beside.
    Images,
    /// The phone's flash, or the blocks of it that changed, beside.
    Flash(Flash),
    /// A phone that does not run: its flash is the file at `path`.
    Still {
        /// The kept die's file, or a flash image's.
        path: PathBuf,
        /// Where it came from.
        source: FilesSource,
        /// When it was kept, milliseconds since 1970.
        at: Option<u64>,
    },
    /// The running phone's memory card, its file beside.
    Card {
        /// The phone's own time it changed at, microseconds.
        guest_us: u64,
    },
    /// The memory card of a phone that does not run: the file at `path`.
    StillCard {
        /// The card's file.
        path: PathBuf,
    },
    /// The running phone's SIM card, the file it is kept in beside; no bytes where there is none in.
    Sim,
    /// The SIM card of a phone that does not run: the file at `path`, none where that is not there.
    StillSim {
        /// The card's file.
        path: PathBuf,
    },
    /// The files that came with the phone, as its folder keeps them.
    Prebuilt {
        /// `prebuilt.tsv`'s text.
        tsv: String,
    },
    /// The flash image the phone was made from: [`Answer::Prebuilt`] answers with the text to keep.
    Image {
        /// Its file.
        path: PathBuf,
        /// It is the factory's die, whose files all came with the phone (`reader::MadeFrom`); else an image brought in.
        #[serde(default)]
        factory: bool,
    },
    /// What was read is no longer the phone's, or it has no file system ([`crate::reader::Reader::dropped`]).
    Dropped {
        /// Where its listing stands then.
        state: FilesState,
    },
    /// The flash could not be had.
    Failed {
        /// Why.
        why: String,
    },
    /// A file's bytes.
    Bytes {
        /// The request's number.
        id: u32,
        /// The file's id.
        file: String,
        /// At most this many.
        max: Option<u32>,
        /// The picture it holds instead, decoded and packed.
        picture: bool,
    },
    /// What a save would be called ([`Answer::Planned`]).
    Plan {
        /// The request's number.
        id: u32,
        /// What it takes.
        what: What,
    },
    /// A save or an export.
    Save {
        /// The request's number.
        id: u32,
        /// What it takes.
        what: What,
        /// Where it goes.
        to: To,
    },
    /// The save under way is stopped.
    Cancel,
}

/// What the helper answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Answer {
    /// It reads a flash now.
    Busy,
    /// It is done with it.
    Idle,
    /// The listing.
    View(Box<FilesView>),
    /// The list of the files that came with the phone, to be kept in its folder.
    Prebuilt {
        /// `prebuilt.tsv`'s text.
        tsv: String,
    },
    /// A file's bytes, beside.
    Bytes {
        /// The request's number.
        id: u32,
        /// The file's whole length, where they are not all.
        total: Option<u64>,
        /// Its media type.
        mime: String,
    },
    /// What a save would be called.
    Planned {
        /// The request's number.
        id: u32,
        /// Its name: a file's with its extension, else without one.
        name: String,
        /// It is one file.
        one: bool,
    },
    /// How far a save is.
    Saving {
        /// The request's number.
        id: u32,
        /// How far.
        saving: Box<FilesSaving>,
    },
    /// A save is over.
    Saved {
        /// The request's number.
        id: u32,
        /// What it did.
        saved: Box<FilesSaved>,
    },
    /// A request was not served, and why.
    Refused {
        /// The request's number.
        id: u32,
        /// Why.
        why: String,
    },
}

/// Writes a frame.
///
/// # Errors
/// The pipe's.
pub fn write<T: Serialize>(w: &mut impl Write, m: &T, bytes: &[&[u8]]) -> io::Result<()> {
    let json = serde_json::to_vec(m)?;
    let count = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(io::Error::other);
    w.write_all(&count(json.len())?)?;
    w.write_all(&count(bytes.iter().map(|b| b.len()).sum())?)?;
    w.write_all(&json)?;
    for b in bytes {
        w.write_all(b)?;
    }
    w.flush()
}

/// Reads a frame; `None` at the end of the pipe.
///
/// # Errors
/// The pipe's; a frame that is none, or larger than any.
pub fn read<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<Option<(T, Vec<u8>)>> {
    let mut head = [0_u8; 8];
    match r.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let [a, b, c, d, e, f, g, h] = head;
    let (json, bytes) = (
        u32::from_le_bytes([a, b, c, d]) as usize,
        u32::from_le_bytes([e, f, g, h]) as usize,
    );
    if json > JSON_MAX || bytes > CARD_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a frame larger than any"));
    }
    let mut text = vec![0; json];
    r.read_exact(&mut text)?;
    let mut data = vec![0; bytes];
    r.read_exact(&mut data)?;
    Ok(Some((serde_json::from_slice(&text)?, data)))
}
