// SPDX-License-Identifier: MPL-2.0

//! The lists as comma-separated tables (RFC 4180), in UTF-8 with a byte-order mark, so that a spreadsheet opens them with
//! their letters right.
//!
//! A spreadsheet takes a cell that begins with `=`, `+`, `-` or `@` for a formula, whitespace of any kind before it
//! passed over, and a message's sender chooses its words. Such a cell, and one that begins with a tab or a line break,
//! is written with a `'` before it, which makes it text. A phone number with its `+` is one of them.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Call, Contact, Names, NumberKind, TextMessage, When, joined, plain};

/// The contacts.
#[must_use]
pub fn contacts(contacts: &[Contact]) -> String {
    let mut out = table(&[
        "Name",
        "Number",
        "Mobile",
        "Home",
        "Work",
        "Fax",
        "E-mail",
        "Postal address",
        "Web address",
        "Chat",
        "Note",
        "Group",
        "Kept on",
    ]);
    for c in contacts {
        let of = |k: NumberKind| list(c.numbers.iter().filter(|n| n.kind == k).map(|n| n.number.as_str()));
        let mut cells: Vec<String> = Vec::from([c.name.clone()]);
        cells.extend(NumberKind::ALL.map(of));
        for v in [&c.emails, &c.addresses, &c.urls, &c.chats, &c.notes] {
            cells.push(list(v.iter().map(String::as_str)));
        }
        cells.push(c.group.clone());
        cells.push(c.keeper.name().into());
        row(&mut out, cells.iter().map(String::as_str));
    }
    out
}

/// The text messages, the parts of a longer one put together, each with the name `names` has for its number.
#[must_use]
pub fn messages(messages: &[TextMessage], names: &Names) -> String {
    let mut out = table(&["Time", "Kind", "Folder", "Name", "Number", "Text", "Unread", "Kept on"]);
    for m in &joined(messages) {
        let time = m.time.map(When::spaced).unwrap_or_default();
        row(
            &mut out,
            [
                time.as_str(),
                if m.template { "Template" } else { m.kind.name() },
                &m.folder,
                names.name(&m.number),
                &m.number,
                words(m),
                if m.unread { "Yes" } else { "" },
                m.keeper.name(),
            ],
        );
    }
    out
}

/// A message's text, or what it holds instead.
pub(super) fn words(m: &TextMessage) -> &str {
    if !m.text.is_empty() {
        &m.text
    } else if m.picture.is_some() {
        "(a picture)"
    } else if m.data {
        "(data, not text)"
    } else {
        ""
    }
}

/// The calls, each with the phone's name for its number, or the one `names` has.
#[must_use]
pub fn calls(calls: &[Call], names: &Names) -> String {
    let mut out = table(&["Time", "Kind", "Name", "Number"]);
    for c in calls {
        let time = c.time.map(When::spaced).unwrap_or_default();
        let name = if c.name.is_empty() {
            names.name(&c.number)
        } else {
            &c.name
        };
        row(&mut out, [time.as_str(), c.list.name(), name, &c.number]);
    }
    out
}

/// Several values in one cell.
fn list<'t>(values: impl Iterator<Item = &'t str>) -> String {
    values.collect::<Vec<_>>().join("; ")
}

/// A table begun: the byte-order mark and the titles.
fn table(titles: &[&str]) -> String {
    let mut out = String::from("\u{FEFF}");
    row(&mut out, titles.iter().copied());
    out
}

/// One line of the table.
fn row<'t>(out: &mut String, cells: impl IntoIterator<Item = &'t str>) {
    for (i, c) in cells.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&cell(c));
    }
    out.push_str("\r\n");
}

/// Whether a spreadsheet may take `text` for a formula: the whitespace before it passed over as spreadsheets pass it
/// over, of any kind (`char::is_whitespace`: the no-break, em and ideographic spaces among them), then a character a
/// formula begins with (its full-width form too), or a tab or a line break in that whitespace.
fn formula(text: &str) -> bool {
    let mut before = text.chars().take_while(|c| c.is_whitespace());
    before.any(|c| matches!(c, '\t' | '\r' | '\n'))
        || text
            .trim_start_matches(char::is_whitespace)
            .starts_with(['=', '+', '-', '@', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}'])
}

/// One cell, as text whatever it begins with.
#[must_use]
pub fn cell(text: &str) -> Cow<'_, str> {
    let clean = plain(text);
    // neither what came nor what is written may begin a formula
    let guard = formula(text) || formula(&clean);
    if !guard && clean == text && !text.contains(['"', ',', ';', '\n', '\t', '\'']) {
        return Cow::Borrowed(text);
    }
    let mut out = String::from(if guard { "\"'" } else { "\"" });
    for c in clean.chars() {
        match c {
            '"' => out.push_str("\"\""),
            '\n' => out.push_str("\r\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::super::tests::sample;
    use super::*;

    #[test]
    fn the_lists_are_tables() {
        let p = sample();
        let names = Names::of(p.contacts.as_deref().unwrap());
        assert_eq!(
            contacts(p.contacts.as_deref().unwrap()),
            "\u{FEFF}Name,Number,Mobile,Home,Work,Fax,E-mail,Postal address,Web address,Chat,Note,Group,Kept on\r\n\
             Ada Example,,\"'+15550123\",\"'+15550124\",,,ada@example.com,\"1 Test Street, Testville\",\
             http://example.com/,,\"Met at the fair; likes tea\",Family,Phone\r\n\
             Bob Sample,5550199,,,,,,,,,,,SIM card\r\n"
        );
        let m = messages(p.messages.as_deref().unwrap(), &names);
        let lines: Vec<&str> = m.split("\r\n").collect();
        assert_eq!(
            lines[1],
            "2026-12-07 10:32:00,Received,Inbox,Ada Example,\"'+15550123\",Hello <b>there</b>,Yes,SIM card"
        );
        assert_eq!(
            lines[2], "2026-12-07 10:33:00,Received,Inbox,,\"'+15550177\",\"'=1+1 and the rest\",,Phone",
            "two parts, one message"
        );
        assert_eq!(
            calls(p.calls.as_deref().unwrap(), &names),
            "\u{FEFF}Time,Kind,Name,Number\r\n2026-12-07 10:32:43,Missed,Bob Sample,5550199\r\n,Dialled,,\r\n"
        );
    }

    /// No cell begins a formula, whatever its sender wrote before it, and none ends early.
    #[test]
    fn a_cell_is_never_a_formula() {
        for evil in [
            "=cmd|' /C calc'!A0",
            "+1+1",
            "-2+3",
            "@SUM(A1:A9)",
            "\t=1",
            "\r=1",
            "\n=1",
            "  =1",
            "\u{0}=1",
            "\u{7}+1",
            "\u{FEFF}=1",
            "\u{FF1D}1",
        ] {
            let c = cell(evil);
            assert!(c.starts_with("\"'"), "{evil:?}: {c:?}");
            assert!(c.ends_with('"'));
        }
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a \"quoted\", word"), "\"a \"\"quoted\"\", word\"");
        assert_eq!(cell("two\nlines"), "\"two\r\nlines\"");
        assert_eq!(cell(""), "");
        assert_eq!(cell("x\",=1,\""), "\"x\"\",=1,\"\"\"");
    }

    /// Whitespace of any kind before a formula's first character is passed over, as a spreadsheet passes it over: the
    /// ideographic space before `+` (the fuzzer's find), and the no-break space, the em space, a tab and a run of kinds
    /// before each character a formula begins with. Whitespace before plain words leaves the cell as it is.
    #[test]
    fn whitespace_of_any_kind_before_a_formula_is_passed_over() {
        assert!(cell("\u{3000}+1").starts_with("\"'"), "{:?}", cell("\u{3000}+1"));
        for space in ["\u{3000}", "\u{A0}", "\u{2003}", "\t", "\u{2003}\u{3000} "] {
            for start in ['=', '+', '-', '@', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}'] {
                let evil = format!("{space}{start}1");
                let c = cell(&evil);
                assert!(c.starts_with("\"'") && c.ends_with('"'), "{evil:?}: {c:?}");
            }
        }
        assert_eq!(cell("\u{3000}plain"), "\u{3000}plain");
    }
}
