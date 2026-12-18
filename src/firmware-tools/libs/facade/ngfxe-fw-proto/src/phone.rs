// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image: the files its stores hold ([`PhoneFiles`]), the records and pages of its permanent memory
//! ([`PhoneRecords`]) and what its bytes are made of ([`Structure`]); and two images held against each other
//! ([`PhoneCompare`]).
//!
//! A file's name, its folders and its path are the person's own: they are shown, and no log names them. Ids, kinds in a
//! label, sizes, addresses and counts are structure (public).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::{By, Kind};
use serde::{Deserialize, Serialize};

use crate::request::ByteRange;

/// The format id of a DCT-4 phone's whole NOR image: the node whose files and records these are.
pub const DCT4_NOR: &str = "phone.dct4-nor";
/// The format id of a phone's NAND (the 6230's), which holds its Gallery: one phone with the NOR of its name.
pub const NAND: &str = "phone.nand";

/// The format id of a DCT-4 phone's whole NOR as read off the chip, its MCU in the stored form: its view `@die` is the
/// flash image made from it, a [`DCT4_NOR`].
pub const DCT4_NOR_STORED: &str = "phone.dct4-nor-stored";

/// What keeps a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum PhoneStore {
    /// The FileManager, in the permanent memory's records.
    FileManager,
    /// A FAT volume in a sector store (the 3220's Gallery, the 6230's in its NAND).
    Fat,
}

/// A fact about a file, shown as a badge or a line: nothing is refused for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum PhoneMark {
    /// It came with the phone.
    Prebuilt,
    /// The phone does not send it on (its attributes say so).
    ForwardLocked,
    /// It stops before its end.
    CutShort,
    /// The image holds two live copies of one of its records.
    TwoCopies,
    /// Its bytes are not in the image.
    NoData,
    /// Deleted on the phone; its bytes are still in the flash.
    Deleted,
    /// An older copy of a file the phone wrote again.
    OlderCopy,
}

/// A file of a phone's flash image (unit data).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneFile {
    /// Its id, the phone's own for a file of the FileManager (`0x1006C`).
    pub id: String,
    /// Its name as it may be shown (no control or direction characters).
    pub name: String,
    /// The names of the folders it is in, from the top, as they may be shown.
    pub folder: Vec<String>,
    /// What it is.
    pub kind: Kind,
    /// What told its kind.
    pub kind_by: By,
    /// Its data's length, bytes.
    pub size: u64,
    /// The time the phone gave it, in the phone's own clock, which has no zone (`2004-12-07T18:03:00`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// The type the phone's store gives it, a number of the phone's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub store_type: Option<u32>,
    /// The kind that type names, where it names another than the bytes do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stored_as: Option<Kind>,
    /// Its marks.
    pub marks: Vec<PhoneMark>,
    /// Its node.
    pub path: String,
    /// The name it is saved under: safe on every computer.
    pub save_as: String,
    /// What a line of the log calls it: its id, the phone's own folder and its kind, never its name (public).
    pub label: String,
    /// What keeps it.
    pub store: PhoneStore,
    /// The size the phone recorded (a camera's photo has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub recorded_size: Option<u32>,
    /// Its attributes, the store's bytes in hex.
    pub attributes: String,
    /// The record its data are in (`158/73`), for a file of the FileManager.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub record: Option<String>,
}

/// A store of a phone's flash image, counted (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneStoreFacts {
    /// What it is.
    pub store: PhoneStore,
    /// Its folders.
    pub folders: u32,
    /// Its files.
    pub files: u32,
    /// Their bytes.
    pub bytes: u64,
}

/// The files of a phone's flash image (`ngfxe.fw.phone-files/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneFiles {
    /// The image's node (private): the phone's NOR, or its NAND where that is open alone.
    pub path: String,
    /// The node of the NAND that is the same phone's (private): the 6230's, beside its NOR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nand: Option<String>,
    /// What of the phone's memories is not open, in words, with the file to open (public).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub missing: Option<String>,
    /// Something tells the files that came with the phone, so the others are the person's.
    pub prebuilt_known: bool,
    /// The phone was not writing when the image was taken.
    pub at_rest: bool,
    /// The same in words ("At rest").
    pub verdict: String,
    /// Its stores.
    pub stores: Vec<PhoneStoreFacts>,
    /// The files deleted on the phone whose records the flash still holds.
    pub deleted: u32,
    /// The older copies of files it wrote again.
    pub older: u32,
    /// Its files, by path, then those deleted and the older copies, marked so.
    pub files: Vec<PhoneFile>,
}

/// What a record of the permanent memory is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum RecordState {
    /// In use.
    Live,
    /// Written again since: an older copy.
    OlderCopy,
    /// Deleted on the phone.
    Deleted,
    /// Its writing was not finished.
    Unfinished,
}

/// A record of the permanent memory: its header (public; its bytes are its node's).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneRecord {
    /// Its reference: `158/73`, a piece's `158/73.2`, a second live copy's `158/73;2`. A live record's node is this under
    /// [`PhoneRecords::view`], any other's its address under [`PhoneRecords::history`].
    pub name: String,
    /// Its id.
    pub record: u16,
    /// The flash address of its header.
    pub address: u32,
    /// Its data's length.
    pub len: u32,
    /// Its page, an index into [`PhoneRecords::pages`].
    pub page: u32,
    /// What it is.
    pub state: RecordState,
}

/// A page of the permanent memory (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhonePage {
    /// Its flash address.
    pub address: u32,
    /// Its length.
    pub size: u32,
    /// The category of the records it takes.
    pub category: Option<u8>,
    /// Its state in words (`active`, `formatted`, …).
    pub state: String,
    /// How many times it was started afresh.
    pub generation: u32,
    /// Its live records.
    pub records: u32,
    /// The bytes live records take.
    pub live: u32,
    /// The bytes records no longer live take.
    pub dead: u32,
    /// The bytes free.
    pub free: u32,
}

/// What a record id is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RecordUse {
    /// The id.
    pub record: u16,
    /// Its use in a few words.
    pub words: String,
    /// It was measured on this build; on another the same id is taken for the same use.
    pub measured: bool,
}

/// The permanent memory of a phone's flash image (`ngfxe.fw.phone-records/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneRecords {
    /// The image's node (private).
    pub path: String,
    /// The live records' view.
    pub view: String,
    /// The other records' view.
    pub history: String,
    /// What the records' ids are for, by id, as far as known.
    pub uses: Vec<RecordUse>,
    /// Its pages, by address.
    pub pages: Vec<PhonePage>,
    /// Its records, by address.
    pub records: Vec<PhoneRecord>,
}

/// What a run of a flash image's bytes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SpanKind {
    /// A page's, a block's or a chunk's header, or a page's end mark.
    Page,
    /// A record's or a sector's header.
    Header,
    /// The data of a live record or sector.
    Live,
    /// The data of one that is no longer live.
    Dead,
    /// A field of a live record whose layout is known.
    Field,
    /// Space set aside or left over in a record.
    Pad,
    /// Space not written yet.
    Free,
    /// The phone's software or its language pack.
    Software,
}

/// The file a run of bytes is of (unit data).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SpanFile {
    /// Its name.
    pub name: String,
    /// The file's offset the run starts at.
    pub at: u64,
}

/// A run of bytes and what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HexSpan {
    /// The bytes: the whole of the thing, which a window may show a part of.
    pub range: ByteRange,
    /// What they are.
    pub kind: SpanKind,
    /// The same in words, from the outermost thing in (`Page 3`, `Record 158/73`, `Data`; public).
    pub words: Vec<String>,
    /// The file they are of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub file: Option<SpanFile>,
}

/// What a range of a flash image's bytes, or of a record's, is made of (`ngfxe.fw.structure/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Structure {
    /// The node (private).
    pub path: String,
    /// The range asked for.
    pub range: ByteRange,
    /// The runs that meet it, by their start.
    pub spans: Vec<HexSpan>,
}

/// What became of a thing from one image to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    /// The second image alone has it.
    Added,
    /// The first alone.
    Removed,
    /// Both, with other data.
    Changed,
}

/// A record two images differ in: its headers (public).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComparedRecord {
    /// Its reference (`158/73`).
    pub name: String,
    /// Its id.
    pub record: u16,
    /// What became of it.
    pub change: Change,
    /// Its data's length in the first image.
    pub len_a: Option<u32>,
    /// And in the second.
    pub len_b: Option<u32>,
    /// Its node in the first image (private).
    pub a: Option<String>,
    /// And in the second.
    pub b: Option<String>,
    /// The phone writes it again at every start, whatever is done on it.
    pub start_up: bool,
}

/// A file two images differ in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComparedFile {
    /// What became of it.
    pub change: Change,
    /// What keeps it.
    pub store: PhoneStore,
    /// Its folders and its name (unit data).
    pub name: String,
    /// Its size in the first image.
    pub size_a: Option<u64>,
    /// And in the second.
    pub size_b: Option<u64>,
    /// Its node in the first image (private).
    pub a: Option<String>,
    /// And in the second.
    pub b: Option<String>,
}

/// The blocks of a second memory two phones differ in (the 6230's NAND).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComparedBlocks {
    /// Its node in the first phone (private).
    pub a: String,
    /// And in the second.
    pub b: String,
    /// A block's bytes.
    pub block: u32,
    /// Those whose bytes differ, by number.
    pub blocks: Vec<u32>,
    /// The blocks in all.
    pub of_blocks: u32,
}

/// Two flash images held against each other (`ngfxe.fw.phone-compare/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneCompare {
    /// The first image's node (private).
    pub a: String,
    /// The second's.
    pub b: String,
    /// Both hold the same firmware.
    pub same_firmware: bool,
    /// The erase blocks of 64 KiB whose bytes differ, by number.
    pub blocks: Vec<u32>,
    /// The blocks in all.
    pub of_blocks: u32,
    /// The flash address of the first block: 0 on a little-endian phone, 16 MiB on the others.
    #[serde(default)]
    pub base: u32,
    /// The NAND's blocks, where the two phones have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nand: Option<ComparedBlocks>,
    /// The permanent memory's pages started afresh since.
    pub pages_afresh: u32,
    /// The records added, removed and changed, by reference.
    pub records: Vec<ComparedRecord>,
    /// The records written again elsewhere with the same data.
    pub moved: u32,
    /// The files added, removed and changed, by store and path.
    pub files: Vec<ComparedFile>,
    /// What the records' ids are for, as far as known.
    pub uses: Vec<RecordUse>,
}
