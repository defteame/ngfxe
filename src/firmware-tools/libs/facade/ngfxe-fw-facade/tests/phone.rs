// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image through the dispatcher: its stores as views, its files listed and read whole, and no name of one
//! in what a log is made of, an error or a diagnostic. The phones are made, their names and bytes sentinels.

use std::sync::Arc;

use ngfxe_bytes::Memory;
use ngfxe_fw_core::Error;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::rpc::{Opened, Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_proto::phone::{Change, HexSpan, PhoneFiles, PhoneMark, PhoneRecords, PhoneStore, RecordState, SpanKind};
use ngfxe_fw_proto::{
    Answer, Body, ByteRange, ExportBody, Listing, NodeRecord, Page, PrivacyDto, Request, RootSpec, Terminal,
};
use ngfxe_media::Kind;
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
use ngfxe_testkit::synth::pmm::{RecSpec, object};
use ngfxe_testkit::synth::{cnt, fat, zip};

const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
/// What every name of a person's file holds.
const NAME: &str = "Zanzibar";

/// A phone with a picture it came with, a person's picture, a message, a file in pieces, two files of one name, a name no
/// path can hold, and a Gallery on a volume.
fn image(person: bool) -> Vec<u8> {
    let mut files = vec![FileSpec::new("Gallery/Graphics/Sun.gif", 0x2_0005, GIF)];
    if person {
        let locked = FileSpec {
            attrs: [1, 0, 1, 0],
            ..FileSpec::new("Gallery/Images/Zanzibar.gif", 0x2_0005, &[GIF, b"Zanzibar"].concat())
        };
        let message = FileSpec {
            record: 19,
            ..FileSpec::new("Messages/INBOX/19+15550100Zanzibar", 1, b"\x8C\x84Zanzibar")
        };
        let pieces = FileSpec {
            piece: Some(700),
            ..FileSpec::new("Hidden/Zanzibar.bin", 1, &b"Zanzibar".repeat(300))
        };
        files.extend([
            locked,
            message,
            pieces,
            FileSpec::new("Gallery/Images/Zanzibar two", 1, b"first Zanzibar"),
            FileSpec::new("Gallery/Images/Zanzibar two", 1, b"second Zanzibar"),
            FileSpec::new("Gallery/Images/..\\Zanzibar", 1, b"Zanzibar"),
        ]);
    }
    let gallery = fat::volume(&fat::FatSpec::phone(vec![fat::FatFile::new(
        "predefgallery/predefphotos/Zanzibar 2.gif",
        GIF,
    )]));
    phone(&PhoneSpec {
        files,
        sectors: if person {
            cnt::store(&cnt::slots_of(&gallery))
        } else {
            Vec::new()
        },
        ..PhoneSpec::default()
    })
    .die
}

/// Serves named in-memory files; `factory.nor`, where there is one, is the host's factory image of the build.
struct Files(Vec<(String, Arc<Vec<u8>>)>);

impl Opener for Files {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        let RootSpec::HostPath { path } = root else {
            return Err(Error::NotFound);
        };
        let (name, b) = self.0.iter().find(|(n, _)| n == path).ok_or(Error::NotFound)?;
        Ok(Opened {
            source: Memory::source(b.to_vec()),
            name: name.clone(),
        })
    }

    fn factory_of(&self, _: &[u8]) -> Option<Vec<u8>> {
        self.0.iter().find(|(n, _)| n == "factory.nor").map(|(_, b)| b.to_vec())
    }
}

/// A server with `files` open.
fn server(files: Vec<(&str, Vec<u8>)>) -> Server {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let names: Vec<String> = files.iter().map(|(n, _)| (*n).to_owned()).collect();
    let files = files.into_iter().map(|(n, b)| (n.to_owned(), Arc::new(b))).collect();
    let s = Server::new(s, Box::new(Files(files)));
    for path in names {
        ok(&ask(
            &s,
            Request::Open {
                root: RootSpec::HostPath { path },
            },
        ));
    }
    s
}

fn ask(s: &Server, r: Request) -> Answer {
    let d = DefaultCtx::default();
    s.dispatch(&r, &d.ctx(), &mut |_| {})
}

fn ok(a: &Answer) -> &Body {
    match &a.terminal {
        Terminal::Ok(r) => &r.body,
        Terminal::Err(e) => panic!("{:?}: {}", e.status, e.message),
    }
}

fn children(s: &Server, path: &str) -> Listing {
    let a = ask(
        s,
        Request::Children {
            path: path.into(),
            page: Page::default(),
        },
    );
    let Body::Listing(l) = ok(&a) else { panic!() };
    l.clone()
}

fn files(s: &Server, path: &str) -> PhoneFiles {
    let a = ask(s, Request::Files { path: path.into() });
    let Body::Files(f) = ok(&a) else { panic!() };
    (**f).clone()
}

fn records(s: &Server, path: &str) -> PhoneRecords {
    let a = ask(s, Request::Records { path: path.into() });
    let Body::Records(r) = ok(&a) else { panic!() };
    (**r).clone()
}

fn structure(s: &Server, path: &str, range: ByteRange) -> Vec<HexSpan> {
    let a = ask(
        s,
        Request::Structure {
            path: path.into(),
            range,
        },
    );
    let Body::Structure(x) = ok(&a) else { panic!() };
    x.spans.clone()
}

/// The image of [`image`] with a file deleted on the phone, an older copy of another, and a record never finished.
fn used() -> Vec<u8> {
    let dead = |status, id, sub, payload: &[u8]| RecSpec {
        status,
        ..RecSpec::live(id, sub, payload)
    };
    let gone = object("Zanzibar gone.gif", 0x2_0005, 0x1_0001, GIF.len() as u32, 90, &[]);
    phone(&PhoneSpec {
        files: vec![FileSpec::new("Gallery/Zanzibar.gif", 0x2_0005, GIF)],
        records: vec![
            dead(0xCF30, 157, 200, &gone),
            dead(0xCF30, 158, 90, GIF),
            dead(0xCC30, 158, 1, &GIF[..20]),
            dead(0xFFCC, 158, 91, &[0xFF; 11]),
        ],
        ..PhoneSpec::default()
    })
    .die
}

/// The bytes of the node at `path`.
fn read(s: &Server, path: &str) -> Vec<u8> {
    let mut a = ask(
        s,
        Request::Read {
            path: path.into(),
            range: ByteRange::new(0, 1 << 20),
        },
    );
    assert!(matches!(ok(&a), Body::Read(_)));
    a.data.remove(0)
}

fn export(s: &Server, path: &str) -> ExportBody {
    let a = ask(
        s,
        Request::Export {
            path: path.into(),
            range: None,
        },
    );
    let Body::Export(x) = ok(&a) else { panic!() };
    x.clone()
}

/// The members of a zip by name, each held to a safe relative path.
fn members(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    let rules = ngfxe_zip::Rules {
        limits: ngfxe_zip::Limits::total(1 << 20),
        names: ngfxe_zip::Names::Strict,
        form: ngfxe_zip::Form::Exact,
    };
    ngfxe_zip::members(zip, &rules).unwrap()
}

fn save_all(s: &Server, path: &str, prebuilt: bool) -> Answer {
    ask(
        s,
        Request::SaveAll {
            path: path.into(),
            prebuilt,
        },
    )
}

/// The node of `name` under `path`.
fn child(s: &Server, path: &str, name: &str) -> NodeRecord {
    let l = children(s, path);
    l.records.into_iter().find(|r| r.name == name).unwrap()
}

#[test]
fn an_image_s_stores_are_its_views() {
    let s = server(vec![("a.nor", image(true))]);
    let top = children(&s, "a.nor");
    let names: Vec<&str> = top.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["@fm", "@cnt", "@pmm", "@mcu"]);
    for r in &top.records {
        let person = r.name != "@mcu";
        assert_eq!(r.privacy == PrivacyDto::UnitData, person, "{}", r.name);
    }
    // the volume's bytes, opened as a volume
    let photos = children(&s, "a.nor!/@cnt!/predefgallery/predefphotos");
    assert_eq!(photos.records[0].name, "Zanzibar 2.gif");
    // a record is its bytes, at its place in the image
    let objects = child(&s, "a.nor!/@pmm", "157");
    assert!(children(&s, &objects.path).total > 8);
}

#[test]
fn a_person_s_files_are_listed_and_read_whole() {
    let s = server(vec![("a.nor", image(true))]);
    let all = files(&s, "a.nor");
    assert_eq!((all.at_rest, all.verdict.as_str()), (true, "At rest"));
    let [fm, fat] = all.stores.as_slice() else {
        panic!("{:?}", all.stores)
    };
    assert_eq!((fm.store, fm.files, fm.folders), (PhoneStore::FileManager, 7, 6));
    assert_eq!(
        (fat.store, fat.files, fat.bytes),
        (PhoneStore::Fat, 1, GIF.len() as u64)
    );
    for path in ["a.nor!/@fm", "a.nor!/@fm/Gallery", "a.nor!/@cnt"] {
        let l = children(&s, path);
        assert!(l.total > 0 && l.records.len() as u64 == l.total, "{path}");
    }

    assert_eq!(all.files.len(), 8);
    let mut seen = std::collections::BTreeSet::new();
    for f in &all.files {
        assert!(seen.insert(f.path.clone()), "{} twice", f.path);
        assert!(!f.label.contains(NAME), "{}", f.label);
        let bytes = read(&s, &f.path);
        assert!(bytes.len() as u64 == f.size, "{}", f.path);
        let its = if f.name.ends_with(".gif") { GIF } else { NAME.as_bytes() };
        assert!(bytes.windows(its.len()).any(|w| w == its), "{}: its own bytes", f.path);
        // the node is the one the tree lists
        let (folder, _) = f.path.rsplit_once('/').unwrap();
        assert!(
            children(&s, folder).records.iter().any(|r| r.path == f.path),
            "{}",
            f.path
        );
    }
    let locked = all.files.iter().find(|f| f.name == "Zanzibar.gif").unwrap();
    assert_eq!(locked.path, "a.nor!/@fm/Gallery/Images/Zanzibar.gif");
    assert_eq!(
        (locked.kind, locked.marks.as_slice()),
        (Kind::Gif, &[PhoneMark::ForwardLocked][..])
    );
    assert_eq!(locked.attributes, "01 00 01 00");
    assert!(locked.record.as_ref().unwrap().starts_with("158/"));
    let bytes: Vec<Vec<u8>> = all
        .files
        .iter()
        .filter(|f| f.name == "Zanzibar two")
        .map(|f| read(&s, &f.path))
        .collect();
    assert_eq!(bytes, [b"first Zanzibar".to_vec(), b"second Zanzibar".to_vec()]);
}

/// Nothing a log or a notice is made of holds a name of the person's: an error, a diagnostic.
#[test]
fn no_error_and_no_diagnostic_names_a_file() {
    let s = server(vec![("a.nor", image(true))]);
    let mut asked = vec![
        Request::Files { path: "a.nor".into() },
        Request::Records { path: "a.nor".into() },
        Request::Die { path: "a.nor".into() },
        Request::Identify { path: "a.nor".into() },
        Request::Info { path: "a.nor".into() },
    ];
    for path in ["a.nor!/@fm/Gallery/Images/Zanzibar.gif", "a.nor!/@cnt"] {
        asked.push(Request::Info { path: path.into() });
        asked.push(Request::Identify { path: path.into() });
        asked.push(Request::Children {
            path: path.into(),
            page: Page::default(),
        });
    }
    // files that are not there
    for path in [
        "a.nor!/@fm/Gallery/Zanzibar none",
        "a.nor!/@fm/Gallery/Images/Zanzibar.gif!/x",
        "a.nor!/@cnt!/predefgallery/Zanzibar",
    ] {
        asked.push(Request::Info { path: path.into() });
        asked.push(Request::Identify { path: path.into() });
    }
    let mut errors = 0;
    for r in asked {
        let method = r.method();
        let said = match ask(&s, r).terminal {
            Terminal::Ok(r) => format!("{:?}", r.diagnostics),
            Terminal::Err(e) => {
                errors += 1;
                format!("{e:?}")
            }
        };
        assert!(!said.contains(NAME), "{method}: {said}");
    }
    assert!(errors >= 4, "{errors}");
}

#[test]
fn the_files_a_phone_came_with_are_told_by_its_build_s_factory_image() {
    let s = server(vec![("factory.nor", image(false)), ("a.nor", image(true))]);
    let f = files(&s, "factory.nor");
    let [sun] = f.files.as_slice() else {
        panic!("{:?}", f.files)
    };
    assert!(f.prebuilt_known && sun.marks == [PhoneMark::Prebuilt]);
    assert_eq!(read(&s, &sun.path), GIF);
    let f = files(&s, "a.nor");
    let came = f.files.iter().filter(|f| f.marks.contains(&PhoneMark::Prebuilt));
    assert_eq!(came.map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Sun.gif"]);
}

#[test]
fn the_files_a_phone_came_with_are_told_by_its_folder_s_list() {
    let nor = image(true);
    let factory = image(false);
    let list = ngfxe_fw_media::PrebuiltSet::of(&ngfxe_fw_media::Media::open(&factory).unwrap()).to_tsv();
    let stored = |name: &str, data: Vec<u8>| zip::Entry {
        name: name.to_owned(),
        data,
        method: zip::Method::Stored,
    };
    let kept = zip::build(
        &[
            stored("phone.toml", b"name = \"My phone\"\n".to_vec()),
            stored("prebuilt.tsv", list.into_bytes()),
            stored("media/upp.nor", nor.clone()),
        ],
        &[],
    );
    let s = server(vec![("a.nor", nor), ("kept.zip", kept)]);
    assert!(!files(&s, "a.nor").prebuilt_known, "nothing beside it says");
    let f = files(&s, "kept.zip!/media/upp.nor");
    assert!(f.prebuilt_known);
    let came: Vec<&str> = f
        .files
        .iter()
        .filter(|f| f.marks.contains(&PhoneMark::Prebuilt))
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(came, ["Sun.gif"]);

    // saved: all of them, then the person's alone
    let a = save_all(&s, "kept.zip!/media/upp.nor", true);
    let Body::Export(x) = ok(&a) else { panic!() };
    assert_eq!(x.name, "upp files.zip");
    assert_eq!(members(&a.data[0]).len(), 8);
    let a = save_all(&s, "kept.zip!/media/upp.nor", false);
    let names: Vec<String> = members(&a.data[0]).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 7);
    assert!(
        names
            .iter()
            .all(|n| !n.contains("Sun") && !n.contains("..") && !n.contains('\\')),
        "{names:?}"
    );
    assert!(
        names.contains(&String::from("Gallery/Images/Zanzibar two (2).txt")),
        "{names:?}"
    );
}

#[test]
fn a_file_is_saved_under_its_safe_name_with_the_phone_s_time() {
    let s = server(vec![("a.nor", image(true))]);
    let f = files(&s, "a.nor");
    for f in &f.files {
        let x = export(&s, &f.path);
        assert_eq!((x.name.as_str(), &x.time), (f.save_as.as_str(), &f.time), "{}", f.path);
        assert!(!x.name.contains(['/', '\\']) && !x.name.starts_with('.'), "{}", x.name);
    }
    assert!(f.files.iter().any(|f| f.time.is_some()));
}

#[test]
fn the_records_table_is_the_image_s_records_and_pages() {
    let s = server(vec![("a.nor", image(true))]);
    let t = records(&s, "a.nor");
    assert_eq!(t.view, "a.nor!/@pmm");
    assert!(t.records.len() > 20 && t.records.windows(2).all(|w| w[0].address < w[1].address));
    for p in &t.pages {
        assert!(p.live + p.dead + p.free <= p.size, "{p:?}");
    }
    assert!(
        t.uses.iter().any(|u| (u.record, u.measured) == (158, false)),
        "{:?}",
        t.uses
    );
    for r in &t.records {
        assert_eq!(r.state, RecordState::Live);
        let bytes = read(&s, &format!("{}/{}", t.view, r.name));
        assert_eq!(bytes.len() as u32, r.len, "{}", r.name);
        let page = &t.pages[r.page as usize];
        assert!((page.address..page.address + page.size).contains(&r.address));
    }
}

/// What is no more: counted and listed apart from the live files, read, saved by itself, and never in an archive of all of
/// them.
#[test]
fn deleted_files_and_older_copies_are_listed_apart() {
    let s = server(vec![("u.nor", used())]);
    let f = files(&s, "u.nor");
    assert_eq!((f.deleted, f.older, f.files.len()), (1, 1, 3));
    assert_eq!(f.stores[0].files, 1, "the live files alone");
    assert_eq!(
        children(&s, "u.nor!/@fm:all").total,
        2,
        "the folder and the deleted file"
    );
    let said = format!(
        "{:?}",
        ask(
            &s,
            Request::Info {
                path: "u.nor!/@fm:all/Zanzibar none".into()
            }
        )
        .terminal
    );
    assert!(!said.contains(NAME), "{said}");

    let told: Vec<(&str, &[PhoneMark], &str)> = f
        .files
        .iter()
        .map(|f| (f.name.as_str(), f.marks.as_slice(), f.path.as_str()))
        .collect();
    assert_eq!(told[0], ("Zanzibar.gif", &[][..], "u.nor!/@fm/Gallery/Zanzibar.gif"));
    let (gone, older) = (&f.files[1], &f.files[2]);
    assert_eq!(gone.path, "u.nor!/@fm:all/Zanzibar gone.gif");
    assert!(gone.marks.contains(&PhoneMark::Deleted));
    assert!(
        older.path.starts_with("u.nor!/@fm:all/Gallery/Zanzibar.gif (0x1A"),
        "{}",
        older.path
    );
    assert_eq!(older.marks, [PhoneMark::OlderCopy]);
    for (file, bytes) in [(gone, GIF), (older, &GIF[..20])] {
        assert_eq!(read(&s, &file.path), bytes);
        assert!(!file.label.contains(NAME));
    }
    assert_eq!(export(&s, &gone.path).name, "Zanzibar gone.gif");
    let a = save_all(&s, "u.nor", true);
    let names: Vec<String> = members(&a.data[0]).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["Gallery/Zanzibar.gif"]);

    // the records, by their address
    let t = records(&s, "u.nor");
    let dead: Vec<&ngfxe_fw_proto::PhoneRecord> = t.records.iter().filter(|r| r.state != RecordState::Live).collect();
    let states: Vec<(&str, RecordState)> = dead.iter().map(|r| (r.name.as_str(), r.state)).collect();
    assert_eq!(
        states,
        [
            ("157/200", RecordState::Deleted),
            ("158/90", RecordState::Deleted),
            ("158/1", RecordState::OlderCopy),
            ("158/91", RecordState::Unfinished),
        ]
    );
    let node = format!("{}/0x{:08X}", t.history, dead[1].address);
    assert_eq!(read(&s, &node), GIF);
}

/// A phone held against its factory image: what was added, removed and changed, what only moved, each file by its name.
#[test]
fn two_images_are_held_against_each_other() {
    let s = server(vec![
        ("factory.nor", image(false)),
        ("a.nor", image(true)),
        ("u.nor", used()),
    ]);
    let compare = |a: &str, b: &str| {
        let answer = ask(
            &s,
            Request::Compare {
                a: a.into(),
                b: b.into(),
            },
        );
        let Body::Compare(c) = ok(&answer) else { panic!() };
        (**c).clone()
    };
    let same = compare("a.nor", "a.nor");
    assert!(same.blocks.is_empty() && same.records.is_empty() && same.files.is_empty() && same.moved == 0);

    let c = compare("factory.nor", "a.nor");
    assert!(c.same_firmware && c.of_blocks == 256);
    let files: Vec<Change> = c.files.iter().map(|f| f.change).collect();
    assert_eq!(
        files,
        vec![Change::Added; 7],
        "the person's; the picture both have is not among them"
    );
    // what is laid before the store's other records moves them
    assert!(c.moved > 0);
    let picture = c.files.iter().find(|f| f.name == "Gallery › Images › Zanzibar.gif");
    let node = picture.unwrap().b.clone().unwrap();
    assert!(read(&s, &node).starts_with(GIF));
    let fat = c.files.iter().filter(|f| f.store == PhoneStore::Fat).count();
    assert_eq!(fat, 1, "the volume's file too");

    // the other way round they are gone, and a file of one path with other bytes is changed
    let back = compare("a.nor", "factory.nor");
    assert!(
        back.files
            .iter()
            .all(|f| f.change == Change::Removed && f.a.is_some() && f.b.is_none())
    );
    let c = compare("a.nor", "u.nor");
    let first: Vec<&ngfxe_fw_proto::ComparedRecord> =
        c.records.iter().filter(|r| r.change == Change::Changed).collect();
    assert!(!first.is_empty());
    for r in first {
        let (a, b) = (r.a.clone().unwrap(), r.b.clone().unwrap());
        assert_ne!(read(&s, &a), read(&s, &b), "{}", r.name);
    }
}

/// Every byte of the permanent memory is one thing, named from its page in, a file's by the file too.
#[test]
fn the_structure_covers_every_page() {
    let s = server(vec![("u.nor", used()), ("a.nor", image(true))]);
    for path in ["u.nor", "a.nor"] {
        for page in (0xA0_0000..0xA4_0000u64).step_by(0x1_0000) {
            let spans = structure(&s, path, ByteRange::new(page, page + 0x1_0000));
            let mut at = page;
            for x in &spans {
                assert_eq!(x.range.start, at, "{path} at {page:X}: {x:?}");
                assert!(x.words[0].starts_with("Page "));
                at = x.range.end;
            }
            assert_eq!(at, page + 0x1_0000, "{path}");
        }
    }
    // the sector store's, and a window of one picture in a file
    let area = ByteRange::new(0x90_0000, 0x91_0000);
    let store = structure(&s, "a.nor", area);
    assert_eq!(
        (store[0].range.start, store.last().unwrap().range.end),
        (area.start, area.end)
    );
    assert!(
        store.windows(2).all(|w| w[0].range.end == w[1].range.start),
        "no gap and no overlap"
    );
    let named: Vec<&str> = store
        .iter()
        .filter_map(|x| x.file.as_ref())
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(named, ["Zanzibar 2.gif"]);
    let f = files(&s, "u.nor");
    let t = records(&s, "u.nor");
    let data = t
        .records
        .iter()
        .find(|r| r.name == f.files[0].record.clone().unwrap())
        .unwrap();
    let from = u64::from(data.address - 0x0100_0000) + 16;
    let within = ByteRange::new(from + 4, from + 5);
    let [one] = structure(&s, "u.nor", within).try_into().unwrap();
    assert_eq!(
        (one.kind, one.range.start, one.range.len()),
        (SpanKind::Live, from, GIF.len() as u64)
    );
    let file = one.file.unwrap();
    assert_eq!((file.name.as_str(), file.at), ("Zanzibar.gif", 0));

    // an object's record by itself: its fields, from its own start
    let object = t
        .records
        .iter()
        .find(|r| r.record == 157 && r.state == RecordState::Live)
        .unwrap();
    let fields = structure(&s, &format!("{}/{}", t.view, object.name), ByteRange::new(0, 4096));
    let names: Vec<&str> = fields.iter().map(|x| x.words.last().unwrap().as_str()).collect();
    assert_eq!(names[..3], ["Name", "Time", "Size"]);
    assert_eq!((fields[0].range.start, fields[1].range.start), (0, 0xC8));
    // a file's own bytes have no structure here
    assert!(structure(&s, &f.files[0].path, ByteRange::new(0, 64)).is_empty());
}

/// The 6230's two memories: a NOR from 0, little-endian, and the NAND its Gallery is in.
fn little_phone(gallery: &[(&str, &[u8])]) -> (Vec<u8>, Vec<u8>) {
    use ngfxe_testkit::synth::{little, nand};
    let files = gallery.iter().map(|(p, b)| fat::FatFile::new(p, b)).collect();
    let volume = fat::volume(&fat::FatSpec {
        sectors: 900,
        per_cluster: 4,
        files,
        scattered: false,
    });
    let chip = nand::store(&volume, 60);
    let both = little::image(
        &PhoneSpec {
            files: vec![FileSpec::new("Gallery/Graphics/Sun.gif", 0x2_0005, GIF)],
            ..PhoneSpec::default()
        },
        &chip,
    );
    (both[..16 << 20].to_vec(), chip)
}

/// A 6230's NOR and NAND are one phone where both are open, by their names: either's files are the phone's, its Gallery's
/// nodes in the NAND, its records the NOR's; the hex view of either is told by its own offsets. One open without the other
/// lists what it holds and says which file to open.
#[test]
fn a_nor_and_its_nand_are_one_phone() {
    let (nor, nand) = little_phone(&[("predefgallery/predefphotos/Zanzibar.jpg", GIF)]);
    let (other_nor, _) = little_phone(&[]);
    let s = server(vec![
        ("a.nor", nor.clone()),
        ("a.nand", nand.clone()),
        ("b.nor", other_nor),
    ]);
    let top = children(&s, "a.nand");
    let names: Vec<&str> = top.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["@cnt"]);
    let all = files(&s, "a.nor");
    assert_eq!(
        (all.path.as_str(), all.nand.as_deref(), all.missing.as_deref()),
        ("a.nor", Some("a.nand"), None)
    );
    assert_eq!(files(&s, "a.nand"), all, "either memory gives the phone");
    let stores: Vec<(PhoneStore, u32)> = all.stores.iter().map(|s| (s.store, s.files)).collect();
    assert_eq!(stores, [(PhoneStore::FileManager, 1), (PhoneStore::Fat, 1)]);
    let photo = all.files.iter().find(|f| f.store == PhoneStore::Fat).unwrap();
    assert_eq!(photo.path, "a.nand!/@cnt!/predefgallery/predefphotos/Zanzibar.jpg");
    assert_eq!(read(&s, &photo.path), GIF);
    // the records are the NOR's, whichever is asked
    assert_eq!(records(&s, "a.nor").view, "a.nor!/@pmm");
    assert_eq!(records(&s, "a.nand"), records(&s, "a.nor"));
    // the NAND's bytes, as its own offsets: a unit's header, a sector and its spare bytes
    let unit = structure(&s, "a.nand", ByteRange::new(0x2100, 0x2100 + 528 * 2));
    let words: Vec<String> = unit.iter().map(|x| x.words.join(" / ")).collect();
    assert!(words.iter().any(|w| w.ends_with("The unit's header")), "{words:?}");
    assert!(unit.iter().all(|x| x.range.end <= 0x2100 + 528 * 16), "{words:?}");
    // the NOR alone, and the NAND alone
    let alone = files(&s, "b.nor");
    assert_eq!(alone.stores.len(), 1);
    assert!(
        alone.missing.as_deref().is_some_and(|m| m.contains("Open b.nand too")),
        "{:?}",
        alone.missing
    );
    // a phone's folder, exported: its memories side by side
    let stored = |name: &str, data: Vec<u8>| zip::Entry {
        name: name.to_owned(),
        data,
        method: zip::Method::Stored,
    };
    let kept = zip::build(
        &[
            stored(
                "phone.toml",
                b"name = \"My phone\"
"
                .to_vec(),
            ),
            stored("media/upp.nor", nor),
            stored("media/upp.nand", nand.clone()),
        ],
        &[],
    );
    let s = server(vec![("kept.zip", kept)]);
    let f = files(&s, "kept.zip!/media/upp.nor");
    assert_eq!(
        (f.nand.as_deref(), f.missing.as_deref(), f.files.len()),
        (Some("kept.zip!/media/upp.nand"), None, 2)
    );
    let s = server(vec![("c.nand", nand)]);
    let gallery = files(&s, "c.nand");
    assert_eq!((gallery.path.as_str(), gallery.files.len()), ("c.nand", 1));
    assert!(
        gallery.missing.as_deref().is_some_and(|m| m.contains("Open c.nor too")),
        "{:?}",
        gallery.missing
    );
}

/// Two 6230s held against each other: the NOR's blocks and the NAND's, and the files of both.
#[test]
fn two_phones_of_two_memories_are_held_against_each_other() {
    let (a_nor, a_nand) = little_phone(&[("predefgallery/predefphotos/One.jpg", GIF)]);
    let (b_nor, b_nand) = little_phone(&[
        ("predefgallery/predefphotos/One.jpg", GIF),
        ("predefgallery/predefphotos/Two.jpg", GIF),
    ]);
    let s = server(vec![
        ("a.nor", a_nor),
        ("a.nand", a_nand),
        ("b.nor", b_nor),
        ("b.nand", b_nand),
    ]);
    let a = ask(
        &s,
        Request::Compare {
            a: "a.nor".into(),
            b: "b.nand".into(),
        },
    );
    let Body::Compare(c) = ok(&a) else { panic!() };
    assert_eq!((c.a.as_str(), c.b.as_str(), c.base), ("a.nor", "b.nor", 0));
    let nand = c.nand.as_ref().unwrap();
    assert!(!nand.blocks.is_empty() && nand.block == 528 * 16, "{nand:?}");
    let added: Vec<&str> = c
        .files
        .iter()
        .filter(|f| f.change == Change::Added)
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(added, ["predefgallery › predefphotos › Two.jpg"]);
    // a little-endian NOR's map: from 0
    let a = ask(&s, Request::Die { path: "a.nor".into() });
    let Body::Die(d) = ok(&a) else { panic!() };
    assert_eq!(d.base, 0);
    assert!(d.regions.iter().any(|r| r.kind == ngfxe_fw_proto::die::RegionKind::Pmm));
}
