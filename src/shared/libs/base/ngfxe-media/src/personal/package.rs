// SPDX-License-Identifier: MPL-2.0

//! The personal half of *Export all content*: each list in the files a person opens it with.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Names, Note, Personal, When, csv, html, ical, plain, vcard};
use crate::kind::Kind;
use crate::names::{self, Taken};

/// A file of the package.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExportFile {
    /// Its path in the package, `/`-separated safe names.
    pub path: String,
    /// What it holds, in a few words, for the package's own list of its files.
    pub about: &'static str,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The files `p` is exported as, made at `made` (a time in UTC): contacts as vCard and a table, the calendar with the
/// to-do list as iCalendar, a text a note, the messages and the templates as a page and a table, the calls as a table. A
/// list that was not read, or holds nothing, makes no file. Without `prebuilt`, the templates that came with the phone are
/// left out.
#[must_use]
pub fn package(p: &Personal, made: When, prebuilt: bool) -> Vec<ExportFile> {
    let mut out = Vec::new();
    let mut put = |path: String, about: &'static str, text: String| {
        out.push(ExportFile {
            path,
            about,
            bytes: text.into_bytes(),
        });
    };
    let contacts = p.contacts.as_deref().unwrap_or_default();
    let names = Names::of(contacts);
    if !contacts.is_empty() {
        put(
            "Contacts.vcf".into(),
            "the contacts, for an address book",
            vcard::write(contacts),
        );
        put(
            "Contacts.csv".into(),
            "the contacts, as a table",
            csv::contacts(contacts),
        );
    }
    if let Some(c) = &p.calendar {
        if !c.events.is_empty() || !c.todos.is_empty() {
            let about = "the calendar and the to-do list, for a calendar";
            put("Calendar.ics".into(), about, ical::write(c, made));
        }
        for (path, text) in notes(&c.notes, &["Notes"]) {
            put(path, "a note", text);
        }
    }
    let messages: Vec<_> = p
        .messages
        .iter()
        .flatten()
        .filter(|m| prebuilt || !m.prebuilt)
        .cloned()
        .collect();
    if !messages.is_empty() {
        let (to_read, as_table) = match (messages.iter().all(|m| m.template), messages.iter().any(|m| m.template)) {
            (true, _) => ("the templates, to read", "the templates, as a table"),
            (_, true) => (
                "the text messages and the templates, to read",
                "the text messages and the templates, as a table",
            ),
            _ => ("the text messages, to read", "the text messages, as a table"),
        };
        let page = html::conversations(&messages, &names);
        put("Messages/Conversations.html".into(), to_read, page);
        let table = csv::messages(&messages, &names);
        put("Messages/Messages.csv".into(), as_table, table);
    }
    let calls = p.calls.as_deref().unwrap_or_default();
    if !calls.is_empty() {
        put(
            "Calls/Calls.csv".into(),
            "the calls, as a table",
            csv::calls(calls, &names),
        );
    }
    out
}

/// Each note as a text file in the folder `within`, by a name of its own made of what it begins with.
#[must_use]
pub fn notes(all: &[Note], within: &[&str]) -> Vec<(String, String)> {
    let mut taken = Taken::default();
    let one = |n: &Note| {
        let text = plain(&n.text);
        let first: String = text
            .trim()
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(40)
            .collect();
        let title = if first.trim().is_empty() { "Note" } else { first.trim() };
        let path = names::zip_path(within.iter().copied(), &format!("{title}.txt"), Kind::Text);
        (taken.free(&path), text.replace('\n', "\r\n"))
    };
    all.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::super::Calendar;
    use super::super::tests::{at, sample};
    use super::*;

    fn paths(p: &Personal, prebuilt: bool) -> Vec<String> {
        let made = at("2026-12-07T09:00:00");
        package(p, made, prebuilt).into_iter().map(|f| f.path).collect()
    }

    #[test]
    fn a_package_holds_each_list_in_its_files() {
        let mut p = sample();
        assert_eq!(
            paths(&p, true),
            [
                "Contacts.vcf",
                "Contacts.csv",
                "Calendar.ics",
                "Notes/Shopping_ milk, eggs.txt",
                "Messages/Conversations.html",
                "Messages/Messages.csv",
                "Calls/Calls.csv",
            ]
        );
        // what was not read, and what holds nothing, makes no file
        assert!(paths(&Personal::default(), true).is_empty());
        p.messages.as_mut().unwrap().retain(|m| m.prebuilt);
        assert_eq!(p.messages.as_ref().unwrap().len(), 1);
        let some = |v: &[String]| v.iter().any(|p| p.starts_with("Messages/"));
        assert!(some(&paths(&p, true)) && !some(&paths(&p, false)));
    }

    /// Notes are named by what they begin with, each by a name of its own that no computer takes for a device or a
    /// program.
    #[test]
    fn notes_have_names_of_their_own() {
        let note = |t: &str| Note {
            location: 1,
            text: t.to_string(),
        };
        let p = Personal {
            calendar: Some(Calendar {
                notes: vec![
                    note("CON"),
                    note("a"),
                    note("A"),
                    note("../../x.exe"),
                    note("\r\n"),
                    note(""),
                ],
                ..Calendar::default()
            }),
            ..Personal::default()
        };
        assert_eq!(
            paths(&p, true),
            [
                "Notes/_CON.txt",
                "Notes/a.txt",
                "Notes/A (2).txt",
                "Notes/_.._x.exe.txt",
                "Notes/Note.txt",
                "Notes/Note (2).txt",
            ]
        );
    }
}
