// SPDX-License-Identifier: MPL-2.0

//! ZIP archives: a reader bounded by the caller's limits, and a writer that gives the same bytes for the same files.
//!
//! The format is PKWARE's APPNOTE 6.3.10, read for facts: §4.3.7 the local header, §4.3.12 the central directory's
//! entries, §4.3.16 the end record, §4.4 their fields.
//!
//! - [`Zip::read`] (the directory, the entries' bytes on demand) and [`members`] (every file's bytes at once): an
//!   archive read on a caller's [`Rules`]: its [`Limits`] (the entries, one entry's size, their sum, the expansion
//!   ratio, each checked on the declared sizes before anything is allocated), its [`Names`] (strict, or decoded
//!   lossily through the caller's rule) and its [`Form`] (exact, as a JAR loader holds an archive; loose, as an
//!   operating system's zip is taken). Every member's CRC-32 is checked; no encryption, no ZIP64. A refusal is an
//!   [`Error`].
//! - [`Writer`] and [`write`](fn@write): the files in the caller's order, each stored or deflated at level 9 when that
//!   is smaller ([`Method`]), its names flagged UTF-8 or not ([`Options`]), stamped with the caller's MS-DOS time
//!   ([`DosTime`]).
//! - [`StreamWriter`]: the same archive, its files stored, given out piece by piece as it is made.
//!
//! The CRC-32 is `ngfxe-digest`'s. `no_std` + `alloc`; nothing here panics.

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

mod read;
mod write;

pub use read::{Entry, Error, Form, Limits, Names, Rules, Zip, members};
pub use write::{DosTime, Method, Options, Part, StreamWriter, WriteError, Writer, write};
