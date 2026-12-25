// SPDX-License-Identifier: MPL-2.0

//! A list a Series 60 phone keeps of its person's, read record by record.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use ngfxe_fmt_symbian::store::Store;

/// A list a Series 60 phone keeps of its person's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept<T> {
    /// Its records.
    pub records: Vec<T>,
    /// How many more there are, which could not be read.
    pub lost: u32,
}

impl<T> Kept<T> {
    /// The list of `records`, `None` for one that could not be read, and of `lost` more.
    pub(super) fn of(records: impl Iterator<Item = Option<T>>, lost: usize) -> Kept<T> {
        let mut lost = u32::try_from(lost).unwrap_or(u32::MAX);
        let mut kept = Vec::new();
        for r in records {
            match r {
                Some(r) => kept.push(r),
                None => lost = lost.saturating_add(1),
            }
        }
        Kept { records: kept, lost }
    }
}

/// A store whose streams are all read. Each lies in the file once, so together they are no longer than it. A damaged one may
/// give the same bytes under any number of numbers: it gives nothing more once it gave as many bytes as it has.
pub(super) struct Streams<'a> {
    store: Store<'a>,
    left: Cell<usize>,
}

impl<'a> Streams<'a> {
    /// Those of the store in `file`; `None` where it is none.
    pub(super) fn open(file: &'a [u8]) -> Option<Streams<'a>> {
        Some(Streams {
            store: Store::open(file)?,
            left: Cell::new(file.len()),
        })
    }

    /// The bytes of the stream a program reads first.
    pub(super) fn first(&self) -> Option<Cow<'a, [u8]>> {
        self.stream(self.store.root())
    }

    /// The bytes of the stream `number`.
    pub(super) fn stream(&self, number: u32) -> Option<Cow<'a, [u8]>> {
        let left = Some(self.left.get()).filter(|n| *n > 0)?;
        let bytes = self.store.stream(number)?;
        self.left.set(left.saturating_sub(bytes.len()));
        Some(bytes)
    }
}

/// A text of the phone's as others write it: the phone ends a paragraph and a line with a character of its own.
pub(super) fn plain(text: &str) -> String {
    text.replace(['\u{2028}', '\u{2029}'], "\n")
}
