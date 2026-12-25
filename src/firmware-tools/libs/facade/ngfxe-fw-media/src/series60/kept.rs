// SPDX-License-Identifier: MPL-2.0

//! A list a Series 60 phone keeps of its person's, read record by record.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::personal::When;

use crate::entry::PhoneTime;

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

/// The time `micros`, as Symbian OS counts it.
pub(super) fn when(micros: i64) -> Option<When> {
    let t = PhoneTime::of_symbian(u64::try_from(micros).ok()?)?;
    When::new(t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// A text of the phone's as others write it: the phone ends a paragraph and a line with a character of its own.
pub(super) fn plain(text: &str) -> String {
    text.replace(['\u{2028}', '\u{2029}'], "\n")
}
