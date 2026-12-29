// SPDX-License-Identifier: MPL-2.0

//! A made permanent file store and a database in it, and a direct one: what was put in is read back, what is damaged is counted or refused,
//! and nothing a file holds makes the readers panic.

use ngfxe_fmt_symbian::database::{Database, Value};
use ngfxe_fmt_symbian::store::{Direct, Store};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::series60::{self, BIT, Cell, LONG_BYTES, LONG_TEXT, SHORT, TEXT, Table, WHEN, WORD};
use proptest::prelude::*;

/// Every 0x4000 bytes a mark, which no stream's place counts.
#[test]
fn a_stream_is_read_across_the_marks() {
    let mut r = Rng::seeded(1);
    let streams = [10, 0x3FFE, 1, 0x4000, 70_000, 3].map(|n| r.bytes(n));
    for changed in [0, 2, 6] {
        let file = series60::store(&streams, 3, changed);
        let s = Store::open(&file).unwrap();
        assert_eq!(s.root(), 3);
        assert_eq!(s.streams().collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        for (n, bytes) in streams.iter().enumerate() {
            assert_eq!(*s.stream(n as u32 + 1).unwrap(), bytes[..], "{n} of {changed}");
        }
        assert!(s.stream(7).is_none() && s.stream(0x0100_0001).is_none());
    }
    // where the phones' own files have them
    let file = series60::store(&[vec![7; 0x9000], b"after".to_vec()], 1, 0);
    let mark = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]);
    assert_eq!(
        [0x1E, 0x4020, 0x8022, 0x9024].map(mark),
        [0x4000, 0xC000, 0xD000, 0x4005]
    );
    assert_eq!(*Store::open(&file).unwrap().stream(2).unwrap(), b"after"[..]);
}

/// A store open for a change says where the list before it is.
#[test]
fn a_store_being_changed_reads_as_before() {
    let mut file = series60::store(&[b"one".to_vec()], 1, 0);
    let last = u32::from_le_bytes(file[24..28].try_into().unwrap());
    file[16..20].copy_from_slice(&(last << 1 | 1).to_le_bytes());
    file[24..28].fill(0xFF);
    assert_eq!(*Store::open(&file).unwrap().stream(1).unwrap(), b"one"[..]);
}

/// The plainer store: its first stream names the others by what they are, each by its place in the file.
#[test]
fn a_direct_store_s_streams_are_found_by_their_names() {
    let file = series60::note("the first note");
    let s = Direct::open(&file).unwrap();
    assert_eq!(s.named(0x101F_8E50).unwrap().text().unwrap(), "the first note");
    let mut program = s.named(0x1000_3A34).unwrap();
    assert_eq!(program.u32(), Some(0x101F_8E50));
    assert_eq!(program.text().unwrap(), "Note.app");
    assert!(s.named(1).is_none());
    // the head is no stream, nor is what lies past the end
    for at in [0u32, 0x13, file.len() as u32 + 1, u32::MAX] {
        let mut bad = file.clone();
        bad[16..20].copy_from_slice(&at.to_le_bytes());
        assert!(Direct::open(&bad).is_none(), "{at:#x}");
    }
    assert!(Direct::open(&file[..file.len() - 1]).is_none() && Direct::open(&[]).is_none());
    assert!(Direct::open(&series60::store(&[b"one".to_vec()], 1, 0)).is_none());
}

/// A text no row holds, of Latin letters and others.
fn long() -> String {
    "a long note, \u{41F}\u{E9}\n".repeat(60)
}

fn table(rows: usize) -> Table {
    let row = |n: usize| {
        let text = Cell::Text(format!("row {n} \u{41F}\u{2029}"));
        vec![
            Cell::Number(n as i64 - 1),
            if n.is_multiple_of(3) {
                Cell::None
            } else {
                Cell::Number(-5)
            },
            Cell::Number(series60::TIME),
            text.clone(),
            match n {
                9 => Cell::Text(long()),
                _ if n.is_multiple_of(2) => Cell::None,
                _ => text,
            },
            Cell::Bytes(vec![n as u8; if n == 4 { 5000 } else { 7 }]),
        ]
    };
    Table {
        name: "Things",
        columns: vec![
            ("Id", WORD, true),
            ("Kind", SHORT, false),
            ("Time", WHEN, true),
            ("Name", TEXT, false),
            ("Text", LONG_TEXT, false),
            ("Data", LONG_BYTES, false),
        ],
        rows: (0..rows).map(row).collect(),
    }
}

#[test]
fn a_table_has_the_rows_put_in_it() {
    let file = series60::database(&[table(0), table(40)].map(|mut t| {
        t.name = if t.rows.is_empty() { "None" } else { t.name };
        t
    }));
    let db = Database::open(&file).unwrap();
    assert_eq!(db.rows("None").map(|r| (r.rows.len(), r.lost)), Some((0, 0)));
    assert!(db.rows("Other").is_none());
    let rows = db.rows("Things").unwrap();
    assert_eq!((rows.rows.len(), rows.lost), (40, 0));
    for (n, r) in rows.rows.iter().enumerate() {
        assert_eq!(r.number("Id"), Some(n as i64 - 1));
        assert_eq!(r.number("Kind"), (n % 3 != 0).then_some(-5));
        assert_eq!(r.number("Time"), Some(series60::TIME));
        let text = format!("row {n} \u{41F}\u{2029}");
        assert_eq!(r.text("Name"), Some(text.as_str()));
        let text = if n == 9 { long() } else { text };
        assert_eq!(r.text("Text"), (n % 2 != 0).then_some(text.as_str()));
        assert_eq!(r.bytes("Data").unwrap(), vec![n as u8; if n == 4 { 5000 } else { 7 }]);
        assert_eq!((r.value("Id").is_some(), r.value("None")), (true, None));
    }
}

/// The long value's stream is not there: the row is, and says so.
#[test]
fn a_value_that_does_not_read_is_told_from_none() {
    let mut file = series60::database(&[table(5)]);
    let at = file.windows(5000).position(|w| w == [4; 5000]).unwrap();
    file[at - 1] = 0;
    let rows = Database::open(&file).unwrap().rows("Things").unwrap();
    assert_eq!((rows.rows.len(), rows.lost), (5, 0));
    assert_eq!(rows.rows[4].value("Data"), Some(&Value::Unread));
}

/// A long text that is not as long as its row says.
#[test]
fn a_long_text_cut_short_is_told_from_none() {
    let mut file = series60::database(&[table(10)]);
    let long = series60::compressed(&long());
    let at = file.windows(long.len()).position(|w| w == long).unwrap();
    // a character that takes the two after it with it
    file[at] = 0x0E;
    let rows = Database::open(&file).unwrap().rows("Things").unwrap();
    assert_eq!((rows.rows.len(), rows.lost), (10, 0));
    assert_eq!(rows.rows[9].value("Text"), Some(&Value::Unread));
}

/// A bit is a value too: a small file of many bits gives no more of them than it has bytes, and counts the rows left out.
#[test]
fn a_file_has_no_more_values_than_bytes() {
    let bits = |rows: usize| Table {
        name: "Bits",
        columns: vec![("Bit", BIT, true); 64],
        rows: vec![vec![Cell::Number(1); 64]; rows],
    };
    let read = |rows| {
        let file = series60::database(&[bits(rows)]);
        let of = Database::open(&file).unwrap().rows("Bits").unwrap();
        assert!(of.rows.iter().all(|r| r.number("Bit") == Some(1)));
        (of.rows.len(), of.lost, file.len())
    };
    let (few, lost, _) = read(3);
    assert_eq!((few, lost), (3, 0));
    let (many, lost, bytes) = read(400);
    assert_eq!(many + lost, 400);
    assert_eq!(many, bytes / 64);
}

/// A cluster that is gone takes its rows with it, and those of the cluster after it.
#[test]
fn rows_that_are_gone_are_counted() {
    let mut file = series60::database(&[table(40)]);
    let at = file.windows(6).position(|w| w == b"row 16").unwrap();
    // the descriptor of the second cluster, before its next one's number and its sixteen rows
    let from = (0..at).rev().find(|i| file[*i..*i + 2] == [0xFF, 0xFF]).unwrap() - 6;
    file[from + 1] = 0;
    let rows = Database::open(&file).unwrap().rows("Things").unwrap();
    assert_eq!((rows.rows.len(), rows.lost), (16, 24));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn hostile_files_never_panic(seed: u64, rows in 0usize..40, hits in 1usize..12, cut: bool) {
        let mut r = Rng::seeded(seed);
        let mut file = series60::database(&[table(rows)]);
        for _ in 0..hits {
            let at = r.below(file.len() as u64) as usize;
            let word = r.bytes(1 + at % 4);
            let end = (at + word.len()).min(file.len());
            file[at..end].copy_from_slice(&word[..end - at]);
        }
        if cut {
            file.truncate(r.below(file.len() as u64) as usize);
        }
        if let Some(s) = Store::open(&file) {
            for n in s.streams().collect::<Vec<_>>() {
                let _ = s.stream(n);
            }
        }
        if let Some(db) = Database::open(&file) {
            let _ = db.rows("Things");
        }
        let mut file = series60::note("a note \u{41F}");
        let at = r.below(file.len() as u64) as usize;
        file[at] = r.bytes(1)[0];
        if let Some(mut text) = Direct::open(&file).and_then(|s| s.named(0x101F_8E50)) {
            let _ = text.text();
        }
    }
}
