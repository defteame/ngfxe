// SPDX-License-Identifier: MPL-2.0

//! The files a phone came with, each by its path, size and checksum: taken from its flash image as it left the factory,
//! or from the content pack the factory put on it. A file the person changed, or one of the same name with other bytes,
//! is not among them.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fmt_ppm::{Ppm, fman};

use crate::Media;
use crate::entry::Entry;

/// The files a phone came with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrebuiltSet(BTreeSet<(String, u64, u16)>);

/// The first line of a set's text.
const HEAD: &str = "path\tsize\tcrc16";

/// The most files a set's text is read for.
const MAX_LINES: usize = 2 * crate::MAX_ENTRIES;

/// A path on one line of a set's text: what would break the line escaped, so each path is kept apart.
fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

/// A pack's path as the phone has it: the 6230's pack names the drive of the Gallery's volume (`C:/predefgallery/…`), and a
/// phone's path has none.
fn on_phone(path: &str) -> &str {
    path.strip_prefix(|c: char| c.is_ascii_uppercase())
        .and_then(|p| p.strip_prefix(':'))
        .unwrap_or(path)
}

impl PrebuiltSet {
    /// Every file of `media`, an image as it left the factory.
    #[must_use]
    pub fn of(media: &Media<'_>) -> PrebuiltSet {
        PrebuiltSet::of_those(media, |_| true)
    }

    /// The files of `media` that `came` takes: an image read from a used phone has its owner's files too.
    #[must_use]
    pub fn of_those(media: &Media<'_>, came: impl Fn(&Entry) -> bool) -> PrebuiltSet {
        PrebuiltSet(media.entries().iter().filter(|e| came(e)).map(key).collect())
    }

    /// Every file of a content pack's window, `None` when `window` is none.
    #[must_use]
    pub fn of_pack(window: &[u8]) -> Option<PrebuiltSet> {
        let pack = Ppm::parse(window).ok().filter(|p| p.header.is_ucp())?;
        Some(PrebuiltSet(
            fman::entries(&pack, window)
                .iter()
                .filter(|e| !e.is_folder())
                .map(|e| {
                    let data = window.get(e.data.clone()).unwrap_or_default();
                    (
                        escape(on_phone(&e.full_path())),
                        data.len() as u64,
                        ngfxe_digest::crc::fman16(data),
                    )
                })
                .collect(),
        ))
    }

    /// Whether `entry` is one of them.
    #[must_use]
    pub fn has(&self, entry: &Entry) -> bool {
        self.0.contains(&key(entry))
    }

    /// How many files.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The set as its file's text: a line of names, then a line a file.
    #[must_use]
    pub fn to_tsv(&self) -> String {
        let mut out = format!("{HEAD}\n");
        for (path, size, crc) in &self.0 {
            out.push_str(&format!("{path}\t{size}\t{crc:04x}\n"));
        }
        out
    }

    /// The set of its file's text; `None` when a line is not one [`PrebuiltSet::to_tsv`] writes.
    #[must_use]
    pub fn from_tsv(text: &str) -> Option<PrebuiltSet> {
        let mut lines = text.lines();
        if lines.next() != Some(HEAD) {
            return None;
        }
        let files: Option<Vec<_>> = lines
            .take(MAX_LINES)
            .map(|line| {
                let mut fields = line.split('\t');
                let file = (
                    String::from(fields.next()?),
                    fields.next()?.parse().ok()?,
                    u16::from_str_radix(fields.next()?, 16).ok()?,
                );
                fields.next().is_none().then_some(file)
            })
            .collect();
        Some(PrebuiltSet(files?.into_iter().collect()))
    }
}

/// What tells `entry` from another file.
fn key(entry: &Entry) -> (String, u64, u16) {
    (escape(&entry.path()), entry.size, entry.crc16)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_set_s_text_reads_back() {
        let mut set = PrebuiltSet::default();
        set.0.insert((escape("/Gallery/a\tb\\n.jpg"), 12, 0xBEEF));
        set.0.insert((escape("/Gallery/a\nb.jpg"), 0, 0));
        let text = set.to_tsv();
        assert_eq!(text.lines().count(), 3);
        assert_eq!(PrebuiltSet::from_tsv(&text), Some(set));
        assert_eq!(PrebuiltSet::from_tsv(""), None);
        assert_eq!(PrebuiltSet::from_tsv("path\tsize\tcrc16\n/a\t1\n"), None);
        assert!(PrebuiltSet::from_tsv("path\tsize\tcrc16\n").unwrap().is_empty());
    }
}
