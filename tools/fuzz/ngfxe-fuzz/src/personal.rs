// SPDX-License-Identifier: MPL-2.0

//! A phone's personal data: its answers, its SIM card's records and those of its memory read (`ngfxe_phonet`'s `pbk`, `sms`,
//! `cal`, `sim` and `store`), and what they hold written as the files a person exports (`ngfxe_media::personal`). Whatever the phone answers, each
//! file keeps its format: a card, a calendar entry or a table's row is one for each record, no cell begins a formula, and
//! the page holds no element but its own.

use ngfxe_media::personal::{Calendar, CallList, Keeper, Personal, When, package};
use ngfxe_phonet::pbk::{self, Found};
use ngfxe_phonet::{cal, security, sim, sms, store};

use crate::media::safe;

/// The harness: each answer is a byte that picks its reader, one that says how long it is, and its bytes.
pub fn personal(data: &[u8]) {
    let p = read(data);
    let made = When::new(2026, 12, 7, 9, 0, 0).expect("a time");
    let files = package(&p, made, data.len().is_multiple_of(2));
    for f in &files {
        f.path.split('/').for_each(safe);
        let text = std::str::from_utf8(&f.bytes).expect("UTF-8");
        match f.path.as_str() {
            "Contacts.vcf" => {
                let cards = p.contacts.as_ref().map_or(0, Vec::len);
                assert_eq!(lines(text).iter().filter(|l| *l == "BEGIN:VCARD").count(), cards);
                assert_eq!(lines(text).iter().filter(|l| *l == "END:VCARD").count(), cards);
            }
            "Calendar.ics" => {
                let l = lines(text);
                for what in ["VCALENDAR", "VEVENT", "VTODO", "VALARM"] {
                    let count = |edge: &str| l.iter().filter(|l| **l == format!("{edge}:{what}")).count();
                    assert_eq!(count("BEGIN"), count("END"), "{what}");
                }
            }
            "Messages/Conversations.html" => page(text),
            path if path.ends_with(".csv") => table(text),
            _ => {}
        }
    }
}

/// The records the answers in `data` hold.
fn read(mut data: &[u8]) -> Personal {
    let mut p = Personal {
        contacts: Some(Vec::new()),
        messages: Some(Vec::new()),
        calendar: Some(Calendar::default()),
        calls: Some(Vec::new()),
    };
    let mut folder = sms::Folder {
        id: sms::TEMPLATES,
        name: String::from("Templates"),
    };
    let groups = pbk::GROUPS.map(String::from);
    while let [what, len, rest @ ..] = data {
        let (a, after) = rest.split_at(usize::from(*len).min(rest.len()));
        data = after;
        match what % 8 {
            0 | 1 => {
                if let Some(Found::Entry(e)) = pbk::entry(a) {
                    if what % 8 == 0 {
                        let mut c = e.contact(Keeper::Sim, u16::from(*len), &groups);
                        c.picture = a.to_vec();
                        p.contacts.get_or_insert_default().push(c);
                    } else {
                        p.calls.get_or_insert_default().push(e.call(CallList::Missed, 1));
                    }
                }
            }
            2 | 3 => p.messages.get_or_insert_default().extend(sms::message(a, &folder)),
            4 | 5 => {
                let c = p.calendar.get_or_insert_default();
                match cal::entry(a) {
                    Some(cal::Entry::Event(e)) => c.events.push(e),
                    Some(cal::Entry::Todo(t)) => c.todos.push(t),
                    Some(cal::Entry::Note(n)) => c.notes.push(n),
                    None => {}
                }
            }
            6 => {
                if let Some(f) = sms::folders_answer(a).and_then(|f| f.into_iter().next()) {
                    folder = f;
                }
            }
            _ => {
                let _ = (
                    pbk::status_answer(a),
                    sms::list_answer(a),
                    cal::list_answer(a),
                    sms::sim_there(a),
                    security::state_answer(a),
                );
                // the same bytes as a SIM card's records, the first of them their length
                if let Some((len, file)) = a.split_first() {
                    p.contacts.get_or_insert_default().extend(sim::contacts(file, *len).0);
                    p.messages
                        .get_or_insert_default()
                        .extend(sim::messages(file, *len, "SIM messages").0);
                }
                // and as the records of a page in the phone's memory
                let mut page = b"\xF0\xF0\xFF\xF8\x00\x02PMMCAT".to_vec();
                page.resize(0x18, 0);
                page.extend_from_slice(&[0, 3, 0, 0, 0, 0, 0, 0]);
                page.extend_from_slice(a);
                if let Some((all, _)) = store::contacts(&page) {
                    p.contacts.get_or_insert_default().extend(all);
                }
            }
        }
    }
    p
}

/// A vCard's or an iCalendar's lines, unfolded; each as long as the format lets it be, and ended as it asks.
fn lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let whole = text.strip_suffix("\r\n").expect("a last line that ends");
    for l in whole.split("\r\n") {
        assert!(l.len() <= 75, "{} octets: {l:?}", l.len());
        assert!(!l.contains(char::is_control), "{l:?}");
        match (l.strip_prefix(' '), out.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => out.push(l.to_owned()),
        }
    }
    out
}

/// A table: as many cells in each row, none a spreadsheet calculates.
fn table(text: &str) {
    let t = text.strip_prefix('\u{FEFF}').expect("the byte-order mark");
    let mut rows: Vec<Vec<String>> = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("a row");
        let cell = row.last_mut().expect("a cell");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(String::new()),
            '\r' if !quoted => {
                assert_eq!(chars.next(), Some('\n'), "a row's end");
                rows.push(vec![String::new()]);
            }
            c => cell.push(c),
        }
    }
    assert!(!quoted, "a cell without its end");
    assert_eq!(rows.pop(), Some(vec![String::new()]), "the last row ends");
    let across = rows.first().map_or(0, Vec::len);
    for r in &rows {
        assert_eq!(r.len(), across, "{r:?}");
        for c in r {
            let begins = c.trim_start().chars().next();
            assert!(!matches!(begins, Some('=' | '+' | '-' | '@')), "{c:?}");
        }
    }
}

/// The page: no element but the ones it is made of, and no character of control.
fn page(text: &str) {
    const OWN: [&str; 17] = [
        "!doctype", "html", "head", "meta", "title", "style", "body", "h1", "h2", "p", "nav", "ul", "li", "a", "span",
        "div", "img",
    ];
    assert!(!text.contains(|c: char| c.is_control() && c != '\n' && c != '\t'));
    for tag in text.split('<').skip(1).filter_map(|t| t.split(['>', ' ', '\n']).next()) {
        assert!(OWN.contains(&tag.trim_start_matches('/')), "<{tag}>");
    }
}
