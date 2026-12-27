// SPDX-License-Identifier: MPL-2.0

//! A phone's own files for the apps: their kinds, when a running phone's file can be taken, saves and Export all content.
//!
//! The readers of the phones' stores are `ngfxe-fw-media`'s; this crate is the apps' policy over them, the same in the
//! browser's files worker, the desktop's files helper and the command line:
//!
//! - [`reader`]: one phone's files, followed while it runs ([`Reader`]), with the stability rule;
//! - [`apps`]: the Java apps its files make, with their names and icons;
//! - [`messages`]: the multimedia messages of the phone's own store, as messages with their parts;
//! - `personal`: the contacts a Series 60 phone keeps in its files;
//! - [`places`]: what the phone's folders are for, and their names for a person;
//! - [`batch`]: the files a save or *Export all content…* takes, each with a safe, free name ([`Batch`]), and the README;
//! - [`drives`]: every file of a Series 60 phone's drives, the system's too, and their lists;
//! - [`card`]: a memory card made from a person's files, and what is told of one;
//! - [`mod@zip`]: a batch as a zip, given out piece by piece;
//! - `native` (feature `native`): a batch written to a person's disk, and the files helper the desktop app reads a phone's
//!   files in.
//!
//! Nothing is refused or hidden for a mark: everything a phone holds can be listed, previewed and saved. The message
//! store's files are shown as messages, never by their names. No line of a log names a file.

pub mod apps;
pub mod batch;
pub mod card;
pub mod drives;
pub mod messages;
#[cfg(feature = "native")]
pub mod native;
mod personal;
pub mod places;
pub mod reader;
pub mod zip;

pub use batch::{About, Batch, Chosen, Item, Made, Next};
/// A time the phone gave a file, as its store keeps it; what keeps a file.
pub use ngfxe_fw_media::{PhoneTime, Store};
pub use reader::{Head, MadeFrom, Reader};
pub use zip::ZipOut;
