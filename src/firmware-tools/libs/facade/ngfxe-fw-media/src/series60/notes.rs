// SPDX-License-Identifier: MPL-2.0

//! The notes of a phone that keeps each in a file of its own \[C:run: the 9500's, `System/Apps/NOTE/notes`\]: a direct store,
//! whose text is the stream with the notes' program's own number.

use alloc::string::String;

use ngfxe_fmt_symbian::store::Direct;

use super::kept::plain;

/// The folder they are in.
pub(super) const FOLDER: [&str; 4] = ["System", "Apps", "NOTE", "notes"];
/// The number of the program that keeps them.
const PROGRAM: u32 = 0x101F_8E50;

/// What the note in `file` says; `None` where it does not read as one.
pub(super) fn read(file: &[u8]) -> Option<String> {
    let text = Direct::open(file)?.named(PROGRAM)?.text()?;
    Some(plain(text.trim_end_matches('\u{2029}')))
}
