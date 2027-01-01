// SPDX-License-Identifier: MPL-2.0

//! What a storage refuses of a running phone's files, as a person is told it: in plain words, once for all of them
//! (the driver's episode: `crate::driver`'s `keep`), never a file's path or the storage's own error. Both hosts' rule;
//! portable, so tested natively.

use std::collections::BTreeMap;

/// A browser's refusal of a write in a person's words (`raw`: its own, which go to the console).
#[cfg(any(target_arch = "wasm32", test))]
#[must_use]
pub(crate) fn browser(raw: &str) -> &'static str {
    let raw = raw.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| raw.contains(w));
    if says(&["quota", "space", "full", "wrote "]) {
        "this browser's storage is full"
    } else if says(&["not found", "not be found", "can be found", "is not open", "is gone"]) {
        crate::driver::GONE
    } else if says(&[
        "access handle",
        "locked",
        "modifications are not allowed",
        "another tab",
    ]) {
        "another tab holds its files"
    } else {
        "this browser's storage refused it"
    }
}

/// `why` said after a colon (`Memory card: the files need …`): its first word in lower case where it is a plain word,
/// a name's or a path's letters kept as they are (`C:\…`, `Song.mp3`, `MP3`).
#[must_use]
pub(crate) fn after_colon(why: &str) -> String {
    let word = why.split(' ').next().unwrap_or("");
    let mut letters = word.chars();
    let plain =
        letters.next().is_some_and(|c| c.is_ascii_uppercase()) && letters.all(|c| c.is_ascii_lowercase() || c == '\'');
    if !plain {
        return why.to_owned();
    }
    let mut chars = why.chars();
    let mut out: String = chars.next().map(|c| c.to_ascii_lowercase()).into_iter().collect();
    out.push_str(chars.as_str());
    out
}

/// What *Export phone instance* says of a running phone whose last changes were refused: the zip holds it as it was kept
/// `ago` seconds ago. Where the disk is full (`full`) a snapshot finds no room either.
#[must_use]
pub(crate) fn exported_older(ago: i64, full: bool) -> String {
    format!(
        "Export holds this phone as last kept, {} s ago: what it did since could not be kept. {} to keep it.",
        ago.max(0),
        if full { "Free some space" } else { "Save a snapshot" }
    )
}

/// What is said of a snapshot the browser's storage refused for `why`, once its download is with the person: that file
/// is all there is of it. Of a phone whose files are gone ([`crate::driver::GONE`]) it holds less than a phone needs to
/// open again.
#[cfg(any(target_arch = "wasm32", test))]
#[must_use]
pub(crate) fn only_downloaded(why: &str) -> String {
    if why == crate::driver::GONE {
        return "The snapshot went only to your downloads and may not open again: the browser deleted this phone's files"
            .to_owned();
    }
    format!("The snapshot went only to your downloads: {why}")
}

/// What *Export phone instance* says where the browser had deleted the running phone's files, so that the zip is made from
/// the phone's own memory: what is not in it, of the history where that was asked for too (`history`), and the memory card
/// that was taken out, where there was one (`card_out`). `None`: the zip has all that was asked for.
#[cfg(any(target_arch = "wasm32", test))]
#[must_use]
pub(crate) fn exported_from_memory(history: bool, card_out: bool) -> Option<String> {
    let missing = match (history, card_out) {
        (true, true) => "its snapshots, screenshots, captured sounds and the memory card that was taken out",
        (true, false) => "its snapshots, screenshots and captured sounds",
        (false, true) => "the memory card that was taken out",
        (false, false) => return None,
    };
    Some(format!(
        "The browser deleted this phone's files. The export holds the phone as it is now, without {missing}."
    ))
}

/// The files besides the kept state a storage refuses now.
#[derive(Debug, Default)]
pub(crate) struct Refusals {
    /// One since the last look, of a file that is not tried again.
    since: Option<String>,
    /// The logs whose last lines were refused: why, and how many are missing.
    logs: BTreeMap<String, (String, u64)>,
}

impl Refusals {
    /// What goes into the log `path` before its next lines, and how many are missing there: the storage refused them (the
    /// first newline ends one that was cut short). Where this is not written either, they are missing still
    /// ([`Refusals::log`]).
    pub(crate) fn gap(&mut self, path: &str) -> (String, u64) {
        let n = self.logs.get_mut(path).map_or(0, |(_, n)| std::mem::take(n));
        if n == 0 {
            return (String::new(), 0);
        }
        let lines = if n == 1 { "line is" } else { "lines are" };
        let text = format!("\nKEEP      {n} {lines} missing here: the storage refused them\n");
        (text, n)
    }

    /// The log `path` was written, or refused and why, `missing` more of its lines with it: whether it was not refused
    /// before.
    pub(crate) fn log(&mut self, path: &str, missing: u64, r: Result<(), String>) -> bool {
        match r {
            Ok(()) => {
                self.logs.remove(path);
                false
            }
            Err(why) => {
                let new = !self.logs.contains_key(path);
                let (w, n) = self.logs.entry(path.to_owned()).or_default();
                *w = why;
                *n += missing;
                new
            }
        }
    }

    /// The logs that are refused: each is tried again as the state is kept.
    pub(crate) fn again(&self) -> Vec<String> {
        self.logs.keys().cloned().collect()
    }

    /// Another file was refused, and why.
    pub(crate) fn file(&mut self, why: String) {
        self.since = Some(why);
    }

    /// Why a file is refused now, or was since the last look.
    pub(crate) fn look(&mut self) -> Option<String> {
        self.since
            .take()
            .or_else(|| self.logs.values().next().map(|(why, _)| why.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_as_last_kept_says_what_keeps_the_rest() {
        let said = |full| exported_older(12, full);
        assert!(said(false).ends_with("12 s ago: what it did since could not be kept. Save a snapshot to keep it."));
        assert!(said(true).ends_with("could not be kept. Free some space to keep it."));
    }

    #[test]
    fn a_browser_s_refusal_is_said_in_plain_words() {
        for (raw, words) in [
            (
                "Failed to execute 'write' on 'FileSystemSyncAccessHandle': No space available for this operation",
                "this browser's storage is full",
            ),
            ("QuotaExceededError", "this browser's storage is full"),
            (
                "wrote 4096 of 65536 bytes (the origin's quota?)",
                "this browser's storage is full",
            ),
            (
                "A requested file or directory could not be found at the time an operation was processed.",
                "its file is gone",
            ),
            (
                "Access Handles cannot be created if there is another open Access Handle",
                "another tab holds its files",
            ),
            (
                "phones/a/die.j0: another tab has it open (The object is in an invalid state.)",
                "another tab holds its files",
            ),
            ("the folder is another tab's now", "another tab holds its files"),
            ("UnknownError", "this browser's storage refused it"),
            ("", "this browser's storage refused it"),
        ] {
            assert_eq!(browser(raw), words, "{raw}");
        }
    }

    #[test]
    fn a_reason_said_after_a_colon_starts_in_lower_case_unless_it_starts_with_a_name() {
        for (why, said) in [
            ("The files need 40.0 MB.", "the files need 40.0 MB."),
            (
                "A file to delete is no longer on the memory card.",
                "a file to delete is no longer on the memory card.",
            ),
            ("There is no memory card.", "there is no memory card."),
            ("MP3 files only.", "MP3 files only."),
            ("Song.mp3: too large", "Song.mp3: too large"),
            ("the phone runs", "the phone runs"),
            ("", ""),
        ] {
            assert_eq!(after_colon(why), said, "{why}");
        }
    }

    #[test]
    fn a_snapshot_the_storage_refused_is_said_to_be_in_the_downloads_alone() {
        assert_eq!(
            only_downloaded(browser("QuotaExceededError")),
            "The snapshot went only to your downloads: this browser's storage is full"
        );
        // the phone's files are gone: no promise that it opens again
        assert_eq!(
            only_downloaded(browser("A requested file or directory could not be found")),
            "The snapshot went only to your downloads and may not open again: the browser deleted this phone's files"
        );
    }

    #[test]
    fn an_export_from_the_phones_own_memory_says_what_is_not_in_it() {
        let said = |history, card_out| {
            exported_from_memory(history, card_out)
                .map(|s| s.split_once(" as it is now, without ").unwrap().1.to_owned())
        };
        assert_eq!(said(false, false), None, "it has all that was asked for");
        assert_eq!(
            said(true, false).as_deref(),
            Some("its snapshots, screenshots and captured sounds.")
        );
        assert_eq!(
            said(false, true).as_deref(),
            Some("the memory card that was taken out.")
        );
        assert_eq!(
            said(true, true).as_deref(),
            Some("its snapshots, screenshots, captured sounds and the memory card that was taken out.")
        );
    }

    #[test]
    fn a_log_s_missing_lines_are_marked_once_it_is_written_again() {
        let mut r = Refusals::default();
        assert_eq!((r.gap("a"), r.look(), r.again().len()), ((String::new(), 0), None, 0));
        assert!(r.log("a", 2, Err("full".to_owned())), "new");
        assert!(!r.log("a", 1, Err("full".to_owned())));
        let three = "\nKEEP      3 lines are missing here: the storage refused them\n".to_owned();
        assert_eq!(r.gap("a"), (three.clone(), 3));
        assert_eq!(r.gap("a"), (String::new(), 0), "told once");
        // that was refused too
        r.log("a", 3, Err("full".to_owned()));
        assert_eq!(r.gap("a"), (three, 3));
        // it is refused until it is written again, whatever else is written
        assert_eq!((r.look().as_deref(), r.look().as_deref()), (Some("full"), Some("full")));
        r.log("b", 0, Ok(()));
        assert_eq!(r.again(), ["a"]);
        r.log("a", 0, Ok(()));
        assert_eq!((r.gap("a").1, r.look()), (0, None));
        // a file that is not tried again is said once
        r.file("full".to_owned());
        assert_eq!((r.look().as_deref(), r.look()), (Some("full"), None));
    }
}
