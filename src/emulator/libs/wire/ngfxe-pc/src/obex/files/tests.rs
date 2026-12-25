// SPDX-License-Identifier: MPL-2.0

//! A person's work on a phone's folders over OBEX, on any link: looking, copying both ways, replacing only when asked,
//! deleting, having a file opened, and an object into the Inbox.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::time::Duration;

use crate::Error;
use crate::files::{Drive, FileAnswer, FileStep, Service};
use crate::io::{Io, Task};
use crate::obex::client::{Carrier, Client, OnLine};
use crate::obex::files::{run, target};
use crate::testing::Phone;

/// A link with the phone at its other end.
struct Wire {
    io: Io,
    phone: Phone,
}

impl Carrier for Wire {
    fn io(&self) -> &Io {
        &self.io
    }
    fn log(&mut self, _: &str) {}
    async fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error> {
        Ok(self.phone.answer(packet))
    }
}

/// `steps` on `service` of a phone that takes packets of `max` bytes: the answers, and the phone after.
fn work(service: Service, steps: Vec<FileStep>, max: u16) -> (Vec<FileAnswer>, Phone) {
    let io = Io::new(Duration::ZERO);
    let wire = Wire {
        io: io.clone(),
        phone: Phone::new(max),
    };
    let mut t = Task::new(async move {
        let mut c = wire;
        let client = Client::connect(&mut c, target(&service), 0x2000).await.unwrap();
        let a = run(&mut c, &client, &service, &steps, 0x2000).await.unwrap();
        client.disconnect(&mut c).await.unwrap();
        (a, c.phone)
    });
    t.poll(&io).expect("nothing here waits")
}

fn s(x: &str) -> String {
    String::from(x)
}

fn list(path: &str) -> FileStep {
    FileStep::List { path: s(path) }
}

fn put(path: &str, data: &[u8], make: bool, replace: bool) -> FileStep {
    FileStep::Write {
        path: s(path),
        data: data.to_vec(),
        make,
        replace,
        modified: None,
    }
}

/// The names in an answer, a folder's with a `/`.
fn names(a: &FileAnswer) -> Vec<String> {
    let FileAnswer::Entries(e) = a else {
        panic!("no listing: {a:?}");
    };
    e.iter()
        .map(|e| format!("{}{}", e.name, if e.folder { "/" } else { "" }))
        .collect()
}

#[test]
fn looking_and_copying_to_the_pc() {
    let get = |path: &str, limit| FileStep::Read { path: s(path), limit };
    for max in [255, 1024, 4000] {
        let steps = vec![
            FileStep::Drives,
            list("E:\\Images"),
            get("E:/Images/a.jpg", 10_000),
            get("E:/Images/a.jpg", 8_999),
            get("C:/none", 1),
            list("D:"),
            FileStep::Capability,
            get("C:/Nokia/note.txt", 5),
        ];
        let (a, phone) = work(Service::PcSuite, steps, max);
        let drives = ["C:", "E:"].map(|d| Drive {
            path: s(d),
            ..Drive::default()
        });
        assert_eq!(a[0], FileAnswer::Drives(drives.into()));
        assert_eq!(names(&a[1]), ["a.jpg"]);
        assert_eq!(a[2], FileAnswer::Bytes(phone.files["E:/Images/a.jpg"].clone()));
        assert_eq!(a[3], FileAnswer::TooLarge);
        for (k, what) in [(4, "GET 'none'"), (5, "SETPATH 'D:'")] {
            assert_eq!(
                a[k],
                FileAnswer::Refused {
                    what: s(what),
                    code: 0xC4
                }
            );
        }
        assert_eq!(a[6], FileAnswer::Bytes(b"<Capability/>".to_vec()));
        assert_eq!(a[7], FileAnswer::Bytes(b"hello".to_vec()), "the steps behind a refusal");
    }
}

#[test]
fn copying_to_the_phone_replaces_only_when_asked() {
    let big: Vec<u8> = (0..20_000u32).map(|x| (x * 7) as u8).collect();
    for max in [255, 1024, 4000] {
        let steps = vec![
            put("E:/Images/New/b.jpg", &big, false, false),
            put("E:/Images/New/b.jpg", &big, true, false),
            put("C:/Nokia/NOTE.TXT", b"other", false, false),
            put("C:/Nokia/note.txt", b"other", false, true),
            put("C:/Nokia/empty", b"", false, false),
        ];
        let (a, phone) = work(Service::PcSuite, steps, max);
        assert!(matches!(a[0], FileAnswer::Refused { code: 0xC4, .. }));
        assert_eq!(
            a[1..],
            [FileAnswer::Done, FileAnswer::Exists, FileAnswer::Done, FileAnswer::Done]
        );
        assert_eq!(phone.files["E:/Images/New/b.jpg"], big);
        assert_eq!(phone.files["C:/Nokia/note.txt"], b"other");
        assert_eq!(phone.files["C:/Nokia/empty"], b"");
    }
}

/// A file's date goes with it, and one written over it without a date has none.
#[test]
fn a_file_brings_its_date() {
    let dated = |modified: Option<&str>| FileStep::Write {
        path: s("E:/Images/b.jpg"),
        data: vec![7; 3_000],
        make: false,
        replace: true,
        modified: modified.map(s),
    };
    let steps = vec![
        dated(Some("20040921T120000Z")),
        list("E:/Images"),
        dated(None),
        list("E:/Images"),
    ];
    let (a, _) = work(Service::PcSuite, steps, 1024);
    let date = |a: &FileAnswer| match a {
        FileAnswer::Entries(e) => e.iter().find(|e| e.name == "b.jpg").and_then(|e| e.modified.clone()),
        other => panic!("no listing: {other:?}"),
    };
    assert_eq!(date(&a[1]).as_deref(), Some("20040921T120000Z"));
    assert_eq!(date(&a[3]), None);
}

#[test]
fn deleting_and_opening() {
    let open = |name: &str| FileStep::Open {
        path: format!("C:/Nokia/{name}"),
    };
    let delete = |name: &str| FileStep::Delete {
        path: format!("C:\\Nokia\\{name}"),
    };
    let steps = vec![
        FileStep::MakeFolder {
            path: s("C:/Nokia/New/Folder"),
        },
        FileStep::Rename {
            path: s("C:/Nokia/note.txt"),
            name: s("other.txt"),
        },
        put("C:/Nokia/game.jar", b"PK", false, false),
        open("game.jar"),
        open("none.jar"),
        delete("note.txt"),
        delete("note.txt"),
        list("C:/Nokia"),
    ];
    let (a, phone) = work(Service::PcSuite, steps, 4000);
    assert_eq!(phone.opened, ["C:/Nokia/game.jar"]);
    assert!(phone.folders.contains("C:/Nokia/New/Folder"));
    assert_eq!(
        a[..4],
        [
            FileAnswer::Done,
            FileAnswer::NotOffered,
            FileAnswer::Done,
            FileAnswer::Done
        ]
    );
    assert!(matches!(a[4], FileAnswer::Refused { code: 0xC4, .. }));
    assert_eq!(a[5], FileAnswer::Done);
    assert!(matches!(a[6], FileAnswer::Refused { code: 0xC4, .. }));
    assert_eq!(names(&a[7]), ["New/", "game.jar"]);
}

#[test]
fn an_object_into_the_inbox() {
    let steps = vec![put("a.vcf", b"BEGIN:VCARD", false, false), list("")];
    let (a, phone) = work(Service::ObjectPush, steps, 1024);
    assert_eq!(
        phone.inbox,
        [(s("a.vcf"), Some(s("text/x-vcard")), b"BEGIN:VCARD".to_vec())]
    );
    assert_eq!(a, [FileAnswer::Done, FileAnswer::NotOffered]);
}

/// The plain stream's carrier: an answer in pieces, a phone that says nothing, one that goes.
#[test]
fn a_stream_of_bytes_carries_it() {
    let io = Io::new(Duration::ZERO);
    let start = |io: &Io| {
        let mut c = OnLine::new(io.clone());
        Task::new(async move { Client::connect(&mut c, None, 0x2000).await })
    };
    let mut t = start(&io);
    assert!(t.poll(&io).is_none());
    assert_eq!(io.output(), [0x80, 0, 7, 0x10, 0, 0x20, 0]);
    io.input(Duration::from_millis(1), &[0xA0, 0, 7, 0x10]);
    assert!(t.poll(&io).is_none());
    io.input(Duration::from_millis(2), &[0, 0x0F, 0xA0]);
    let c = t.poll(&io).unwrap().unwrap();
    assert_eq!((c.response, c.max, c.connection), (0xA0, 4000, None));
    let mut t = start(&io);
    assert!(t.poll(&io).is_none());
    io.tick(Duration::from_secs(121));
    assert!(matches!(t.poll(&io), Some(Err(Error::Timeout(_)))));
    let mut t = start(&io);
    assert!(t.poll(&io).is_none());
    io.close(Duration::from_secs(122));
    assert_eq!(t.poll(&io), Some(Err(Error::Closed)));
}
