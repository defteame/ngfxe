// SPDX-License-Identifier: MPL-2.0

//! How a file's hits stand against its row of an allow-list that only shrinks ([`Standing`]), and the tree's rows as
//! such a list writes them ([`print_rows`], a check's `--list`).

/// How a file's hits stand against its row of an allow-list that only shrinks (`[chip_names] allow`, `[compositions]
/// sites`): the one judge of the two counts. Each check words its own findings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Standing {
    /// No row: every hit is a finding.
    Unlisted,
    /// More hits than the row lists (its count): something new.
    Grown(usize),
    /// Fewer than the row lists (its count): the row is to be lowered.
    Shrunk(usize),
    /// As listed.
    Held,
}

impl Standing {
    /// `found` hits against the row's count (`None`: the file has no row).
    pub(crate) fn of(found: usize, listed: Option<usize>) -> Standing {
        match listed {
            None => Standing::Unlisted,
            Some(n) if found > n => Standing::Grown(n),
            Some(n) if found < n => Standing::Shrunk(n),
            Some(_) => Standing::Held,
        }
    }
}

/// The tree's hits by file as the rows of a shrink-only list (`  { path = "…", hits = N },`): a check's `--list`.
pub(crate) fn print_rows<T>(by_file: &std::collections::BTreeMap<String, Vec<T>>) {
    for (path, hits) in by_file {
        println!("  {{ path = \"{path}\", hits = {} }},", hits.len());
    }
}

/// A row of a shrink-only list gone stale ([`stale`]), its finding in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stale {
    /// The check reads no such file: it moved or is gone.
    Gone(String),
    /// The file has no hit left: the row is to be dropped.
    Spent(String),
}

/// The row `at` (how the findings name it: ``[docs] allow `path` ``) of `path`, listed with `hits`, against what the
/// check read (`read`) and found (`by_file`): a file it does not read (`gone`: what it reads, `no living document`),
/// or one with no hit (`noun`: the hits', `dangling references`); `None` when the row stands.
pub(crate) fn stale<T>(
    at: &str,
    path: &str,
    hits: usize,
    read: &std::collections::BTreeSet<String>,
    by_file: &std::collections::BTreeMap<String, Vec<T>>,
    (gone, noun): (&str, &str),
) -> Option<Stale> {
    if !read.contains(path) {
        Some(Stale::Gone(format!(
            "{at}: {gone} (moved or gone: drop or move the row)"
        )))
    } else if !by_file.contains_key(path) {
        Some(Stale::Spent(format!(
            "{at}: listed with {hits} {noun}, has none -- drop the row (the list only shrinks)"
        )))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Stale, Standing, stale};

    #[test]
    fn a_shrinking_lists_count_is_judged_one_way() {
        assert_eq!(Standing::of(2, None), Standing::Unlisted);
        assert_eq!(Standing::of(3, Some(2)), Standing::Grown(2));
        assert_eq!(Standing::of(1, Some(2)), Standing::Shrunk(2));
        assert_eq!(Standing::of(2, Some(2)), Standing::Held);
    }

    /// A row of no file read is gone, of a file with no hit spent, else it stands.
    #[test]
    fn a_stale_row_is_said_one_way() {
        let read: BTreeSet<String> = ["a.rs", "b.rs"].iter().map(|s| (*s).to_owned()).collect();
        let by_file: BTreeMap<String, Vec<u8>> = [(String::from("a.rs"), vec![1])].into_iter().collect();
        let words = ("no file the check reads", "names");
        assert_eq!(stale("[x] `a.rs`", "a.rs", 1, &read, &by_file, words), None);
        assert_eq!(
            stale("[x] `b.rs`", "b.rs", 2, &read, &by_file, words),
            Some(Stale::Spent(String::from(
                "[x] `b.rs`: listed with 2 names, has none -- drop the row (the list only shrinks)"
            )))
        );
        assert_eq!(
            stale("[x] `c.rs`", "c.rs", 2, &read, &by_file, words),
            Some(Stale::Gone(String::from(
                "[x] `c.rs`: no file the check reads (moved or gone: drop or move the row)"
            )))
        );
    }
}
