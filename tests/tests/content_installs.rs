// SPDX-License-Identifier: MPL-2.0

//! Install plans run as `ngfxe-pc` jobs (`ngfxe_content::install`) against a fake phone: a file system answering
//! Phonet requests as the six builds did in measured runs (`ngfxe_phonet::fs`'s layouts, the phone's CRC) and as the
//! 3220's 06.22 did for a folder reached by path; a phonebook; an OBEX server's outcomes. Checks each route's jobs, the
//! ids and handles carried between them, what lands where, and every refusal.

use ngfxe_content::fixture as synth;

use std::collections::BTreeMap;
use std::time::Duration;

use ngfxe_bytes::endian::be_u32;
use ngfxe_catalogue::caps;
use ngfxe_content::{FolderPut, Install, InstallPlan, Item, JobOptions, Next, Options, PutInto, Why, plan_all};
use ngfxe_desc::Ev;
use ngfxe_desc::content::{ContentCaps, ContentKind, FolderCaps, FsFolder, InstallRecipe, Route, Transport};
use ngfxe_pc::error::Error as LinkError;
use ngfxe_pc::fbus::decode::PhonebookEntry;
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRef};
use ngfxe_pc::fbus::seq::{Exchange, Script, ScriptResult, WriteResult};
use ngfxe_pc::fbus::{Error as FbusError, Memory};
use ngfxe_pc::irda::session::{FolderPutResult, SendResult, Sent};
use ngfxe_pc::job::{Job, JobError, Outcome};
use ngfxe_phonet::fs::fs_crc16;
use ngfxe_phonet::fs::{self as phonet, OBJECT};

const FBUS: &[Transport] = &[Transport::Fbus];
const IRDA: &[Transport] = &[Transport::Irda];

fn one(items: &[Item], c: &ContentCaps, t: &'static [Transport]) -> InstallPlan {
    let o = Options {
        transports: t,
        ..Options::default()
    };
    let mut v = plan_all(items, c, &o);
    assert_eq!(v.len(), 1, "{v:?}");
    v.remove(0).unwrap_or_else(|r| panic!("{r}"))
}

/// An object of the fake's file system.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Obj {
    name: String,
    fs_type: u32,
    parent: u32,
    bytes: Vec<u8>,
}

/// The fake's file system: the build's predefined folders, then what the jobs make.
struct Fs {
    objects: BTreeMap<u32, Obj>,
    next: u32,
    free: u32,
    /// Every write stored with its first byte flipped.
    corrupt: bool,
    /// Messages answered with the resource's refusal.
    refuse: Vec<u8>,
    /// By path: folders (path to name), files (path to bytes) and open files' handles.
    dirs: BTreeMap<String, String>,
    files: BTreeMap<String, Vec<u8>>,
    handles: BTreeMap<[u8; 6], String>,
    /// Those not closed yet: the phone deletes none of them.
    open: Vec<String>,
    /// Every write by path stored a byte short.
    short: bool,
    /// The writes by path still taken; the rest are refused.
    room: Option<usize>,
}

/// A path's characters from a request: its byte count at `at`, then UCS-2.
fn path_at(req: &[u8], at: usize) -> String {
    let n = usize::from(req[at]);
    let units: Vec<u16> = req[at + 1..at + 1 + n]
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).unwrap()
}

/// An entry as 06.22 answers `0x68` (the result, the size at bytes 11..14, the name's count at 31 and the name).
fn listed(result: u8, size: usize, name: &str) -> Vec<u8> {
    let mut v = vec![0x01, 0x3F, 0x00, 0x69, result, 0, 0, 0, 0x81, 0x80, 0];
    v.extend_from_slice(&(size as u32).to_be_bytes()[1..]);
    v.resize(31, 0);
    let units: Vec<u16> = name.encode_utf16().collect();
    v.push(units.len() as u8);
    for u in units {
        v.extend_from_slice(&u.to_be_bytes());
    }
    v.extend_from_slice(&[0, 0]);
    v
}

fn name_of(object: &[u8]) -> String {
    let units: Vec<u16> = object[..0xC8]
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16(&units).unwrap()
}

impl Fs {
    fn of(c: &ContentCaps) -> Fs {
        let objects = c
            .folders
            .iter()
            .filter_map(|f| {
                let o = Obj {
                    name: String::from(f.name),
                    fs_type: phonet::FOLDER,
                    parent: phonet::ROOT,
                    bytes: Vec::new(),
                };
                f.id.map(|id| (id, o))
            })
            .collect();
        let dirs = c
            .folders
            .iter()
            .filter(|f| f.id.is_none())
            .map(|f| (phonet::path(f.aliases, ""), String::from(f.name)))
            .collect();
        Fs {
            objects,
            next: 0x0001_0070,
            free: 3_094_558,
            corrupt: false,
            refuse: Vec::new(),
            dirs,
            files: BTreeMap::new(),
            handles: BTreeMap::new(),
            open: Vec::new(),
            short: false,
            room: None,
        }
    }

    /// The answer to a request by path.
    fn by_path(&mut self, req: &[u8]) -> Vec<u8> {
        let folder = |p: &str| p.rsplit_once('\\').map_or(String::new(), |(d, _)| String::from(d));
        match req[3] {
            phonet::LIST => {
                let p = path_at(req, 5);
                if let Some(name) = self.dirs.get(&p) {
                    listed(0, 0, name)
                } else if let Some(b) = self.files.get(&p) {
                    listed(0, b.len(), p.rsplit('\\').next().unwrap())
                } else if self.dirs.contains_key(&folder(&p)) {
                    listed(phonet::NONE, 0, "")
                } else {
                    listed(0x06, 0, "")
                }
            }
            phonet::OPEN => {
                assert_eq!(req[4], phonet::OPEN_MAKE, "a file made");
                let p = path_at(req, 7);
                if !self.dirs.contains_key(&folder(&p)) {
                    return vec![0x01, 0x3F, 0x00, 0x73, 0x06, 0x00, 0xFF, 0xFF, 0xFF, 0xFF];
                }
                let h = [0, 0, 0, 0, 0, 0x23 + self.handles.len() as u8];
                self.files.insert(p.clone(), Vec::new());
                self.open.push(p.clone());
                self.handles.insert(h, p);
                vec![0x01, 0x3F, 0x00, 0x73, h[0], h[1], h[2], h[3], h[4], h[5]]
            }
            phonet::PATH_WRITE => {
                let h: [u8; 6] = req[4..10].try_into().unwrap();
                let n = be_u32(req, 10).unwrap() as usize;
                let mut data = req[14..14 + n].to_vec();
                if let Some(left) = self.room.as_mut() {
                    if *left == 0 {
                        return vec![0x01, 0x3F, 0x00, 0x59, 0x0C, 0x00];
                    }
                    *left -= 1;
                }
                if self.short {
                    data.pop();
                }
                self.files.get_mut(&self.handles[&h]).unwrap().extend_from_slice(&data);
                vec![0x01, 0x3F, 0x00, 0x59, 0x00, 0x00]
            }
            phonet::CLOSE => {
                let h: [u8; 6] = req[4..10].try_into().unwrap();
                self.open.retain(|p| self.handles.get(&h) != Some(p));
                vec![0x01, 0x3F, 0x00, 0x75, 0x00, 0x00]
            }
            phonet::PATH_REMOVE => {
                let there = self.files.remove(&path_at(req, 5)).is_some();
                vec![0x01, 0x3F, 0x00, 0x63, if there { 0 } else { phonet::NONE }, 0x00]
            }
            m => vec![0x01, 0x40, 0x00, phonet::REFUSED, 0x01, m],
        }
    }

    /// The phone's answer to one request (the payload of an FBUS message of type `0x6D`).
    fn answer(&mut self, req: &[u8]) -> Vec<u8> {
        let msg = req[3];
        let head = |m: u8, r: u8| vec![0x01, 0x40, 0x00, m, r, 0x00];
        if self.refuse.contains(&msg) {
            return vec![0x01, 0x40, 0x00, phonet::REFUSED, 0x01, msg];
        }
        match msg {
            phonet::DETAILS => match self.objects.get(&be_u32(req, 6).unwrap()) {
                Some(o) => {
                    let mut v = head(0x15, 1);
                    v.extend_from_slice(&[0; 4]);
                    v.extend_from_slice(&phonet::object(
                        &o.name,
                        o.bytes.len() as u32,
                        o.fs_type,
                        o.parent,
                        None,
                    ));
                    v
                }
                None => head(0x15, 2),
            },
            phonet::FREE => {
                let mut v = head(0x23, 1);
                v.extend_from_slice(&self.free.to_be_bytes());
                v
            }
            phonet::MAKE_FOLDER | phonet::CREATE => {
                let (parent, object) = (be_u32(req, 6).unwrap(), &req[14..14 + OBJECT]);
                let name = name_of(object);
                let taken = self.objects.values().any(|o| o.parent == parent && o.name == name);
                let mut v = head(msg + 1, if taken { 0x0A } else { 1 });
                if taken {
                    v.extend_from_slice(&[0; 4]);
                    return v;
                }
                let id = self.next;
                self.next += 1;
                let fs_type = be_u32(object, 0xD8).unwrap();
                self.objects.insert(
                    id,
                    Obj {
                        name,
                        fs_type,
                        parent,
                        bytes: Vec::new(),
                    },
                );
                v.extend_from_slice(&id.to_be_bytes());
                v
            }
            phonet::WRITE => {
                let (id, at, n) = (
                    be_u32(req, 6).unwrap(),
                    be_u32(req, 10).unwrap() as usize,
                    be_u32(req, 18).unwrap() as usize,
                );
                let mut data = req[22..22 + n].to_vec();
                if self.corrupt {
                    data[0] ^= 0xFF;
                }
                let o = self.objects.get_mut(&id).unwrap();
                assert_eq!(at, o.bytes.len(), "writes at rising offsets");
                o.bytes.extend_from_slice(&data);
                head(0x0D, 1)[..5].to_vec()
            }
            phonet::CRC => {
                let mut v = head(0x43, 1);
                v.extend_from_slice(&fs_crc16(&self.objects[&be_u32(req, 6).unwrap()].bytes).to_be_bytes());
                v
            }
            phonet::REMOVE => {
                let id = be_u32(req, 6).unwrap();
                let empty = self.under(id).is_empty();
                if empty {
                    self.objects.remove(&id);
                }
                head(0x1F, if empty { 1 } else { 0x11 })
            }
            phonet::LIST | phonet::OPEN | phonet::PATH_WRITE | phonet::CLOSE | phonet::PATH_REMOVE => self.by_path(req),
            m => vec![0x01, 0x40, 0x00, phonet::REFUSED, 0x01, m],
        }
    }

    fn run(&mut self, s: &Script) -> Outcome {
        let answers = s
            .steps
            .iter()
            .map(|st| {
                assert_eq!(st.typ, phonet::PN_FILE);
                let msgids = st.msgids.as_ref().unwrap();
                assert_eq!(msgids, &[st.payload[3] + 1, phonet::REFUSED], "{}", st.what);
                Exchange {
                    typ: String::from("6D"),
                    payload: self.answer(&st.payload),
                    frames: 1,
                }
            })
            .collect();
        Outcome::Script(ScriptResult { answers })
    }

    /// Files deleted as the phone's engine does (`ngfxe_pc::fbus::files`), each only while it is what `f` says.
    fn delete(&mut self, files: &[FileRef]) -> Outcome {
        let done = files.iter().map(|f| {
            let is = match &f.at {
                At::Id(id) => self.objects.get(id).is_some_and(|o| {
                    let folder = o.fs_type == phonet::FOLDER;
                    let holds = match f.crc {
                        Some(crc) => fs_crc16(&o.bytes) == crc,
                        None => o.bytes.is_empty(),
                    };
                    (o.name.as_str(), Some(o.parent), Some(o.fs_type)) == (f.name.as_str(), f.parent, f.store_type)
                        && holds
                        && (!folder || self.under(*id).is_empty())
                }),
                At::Path(p) => self.files.get(p).is_some_and(|b| match f.crc {
                    Some(crc) => fs_crc16(b) == crc,
                    None => b.is_empty(),
                }),
            };
            if !is {
                return FileDone::Changed;
            }
            if matches!(&f.at, At::Path(p) if self.open.contains(p)) {
                return FileDone::Refused(0x03);
            }
            match &f.at {
                At::Id(id) => drop(self.objects.remove(id)),
                At::Path(p) => drop(self.files.remove(p)),
            }
            FileDone::Deleted
        });
        Outcome::Deleted(Deleted { files: done.collect() })
    }

    fn under(&self, parent: u32) -> Vec<&Obj> {
        self.objects.values().filter(|o| o.parent == parent).collect()
    }
}

/// Runs the install's scripts on `fs`: each job's request count, and how it ended.
fn drive(inst: &mut Install, fs: &mut Fs) -> (Vec<usize>, Next) {
    drive_with(inst, fs, |_, _| {})
}

/// [`drive`], with what a person does on the phone before each delete.
fn drive_with(inst: &mut Install, fs: &mut Fs, person: impl Fn(&mut Fs, &[FileRef])) -> (Vec<usize>, Next) {
    let n = inst.start();
    drive_from(inst, fs, n, person)
}

/// [`drive_with`] from the job `n`.
fn drive_from(
    inst: &mut Install,
    fs: &mut Fs,
    mut n: Next,
    person: impl Fn(&mut Fs, &[FileRef]),
) -> (Vec<usize>, Next) {
    let mut jobs = Vec::new();
    loop {
        match n {
            Next::Run(Job::FsDelete(files)) => {
                person(fs, &files);
                let o = fs.delete(&files);
                n = inst.next(&Ok(o));
            }
            Next::Run(Job::Script(s)) => {
                jobs.push(s.steps.len());
                let o = fs.run(&s);
                n = inst.next(&Ok(o));
            }
            Next::Run(other) => panic!("not a script: {other:?}"),
            end => return (jobs, end),
        }
    }
}

/// The builds whose phone keeps files, apps and tones among them; the 8310 keeps none, and takes a card alone.
fn keeping_files() -> impl Iterator<Item = &'static &'static ContentCaps> {
    caps::all().filter(|c| !c.folders.is_empty())
}

#[test]
fn a_suite_over_the_cable_is_a_script_a_step_the_ids_carried() {
    // a JAR of three 4,096-byte writes
    let jar = synth::jar_padded("NgBig", 9_000);
    let chunks = jar.len().div_ceil(4096);
    assert_eq!(chunks, 3);
    for c in keeping_files() {
        let plan = one(&[Item::new("NgBig.jar", &jar)], c, FBUS);
        let jad = plan.files[0].bytes.clone();
        // "Games or Applications" on the six
        let lands = plan.lands.clone();
        let mut fs = Fs::of(c);
        let mut inst = Install::new(plan, JobOptions::default());
        let (jobs, end) = drive(&mut inst, &mut fs);
        // check the folder and the room; make the folder; the JAD made, written, checked; the JAR the same
        assert_eq!(jobs, [2, 1, 1, 2, 1, chunks + 1], "{}", c.id);
        assert_eq!(end, Next::Done(format!("NgBig: in {lands}")), "{}", c.id);
        let apps = c.folder(FsFolder::Applications).unwrap().id.unwrap();
        let folder = fs.under(apps);
        assert_eq!(folder.len(), 1, "{}: one folder in Applications", c.id);
        assert_eq!((folder[0].name.as_str(), folder[0].fs_type), ("NgBig", phonet::FOLDER));
        let id = *fs.objects.iter().find(|(_, o)| o.name == "NgBig").unwrap().0;
        let files: Vec<(String, u32, Vec<u8>)> = fs
            .under(id)
            .into_iter()
            .map(|o| (o.name.clone(), o.fs_type, o.bytes.clone()))
            .collect();
        assert_eq!(
            files,
            [
                (String::from("NgBig.jad"), 0x0001_0005, jad),
                (String::from("NgBig.jar"), 0x0010_0001, jar.clone())
            ],
            "{}",
            c.id
        );
        assert!(inst.ended());
        assert_eq!(
            inst.next(&Ok(Outcome::Script(ScriptResult { answers: vec![] }))),
            end,
            "the end, again"
        );
    }
}

#[test]
fn a_game_goes_to_games_and_a_picture_or_a_tone_to_its_gallery_folder() {
    let game = synth::jar("NgTest", 0x00FF00, "Nokia-MIDlet-Category: Game\r\n");
    for c in keeping_files() {
        let mut fs = Fs::of(c);
        let mut inst = Install::new(one(&[Item::new("NgTest.jar", &game)], c, FBUS), JobOptions::default());
        let (_, end) = drive(&mut inst, &mut fs);
        assert!(matches!(end, Next::Done(_)), "{end:?}");
        let games = c.folder(FsFolder::Games).unwrap().id.unwrap();
        assert_eq!(fs.under(games)[0].name, "NgTest", "{}", c.id);

        for (file, bytes, role, fs_type) in [
            ("p.gif", synth::gif(), FsFolder::Graphics, 0x0002_0005),
            ("t.mid", synth::midi(&[60, 64, 67]), FsFolder::Tones, 0x0004_0002),
        ] {
            let mut fs = Fs::of(c);
            let plan = one(&[Item::new(file, &bytes)], c, FBUS);
            let recipe = plan.recipe;
            let mut inst = Install::new(plan, JobOptions::default());
            let (jobs, end) = drive(&mut inst, &mut fs);
            assert!(matches!(end, Next::Done(_)), "{end:?}");
            let f = c.folder(role).unwrap();
            match recipe {
                // by id: check; make the file; write and check it
                InstallRecipe::FsFile { .. } => {
                    assert_eq!(jobs, [2, 1, 2], "{}", c.id);
                    let got = fs.under(f.id.unwrap());
                    assert_eq!(
                        (got[0].name.as_str(), got[0].fs_type, &got[0].bytes),
                        (file, fs_type, &bytes),
                        "{}",
                        c.id
                    );
                }
                // by path: check the folder and the name; make the file; write, close, read its entry (the phone
                // types it by its name)
                InstallRecipe::FsPathFile { .. } => {
                    assert_eq!(jobs, [2, 1, 3], "{}", c.id);
                    assert_eq!(fs.files.get(&phonet::path(f.aliases, file)), Some(&bytes), "{}", c.id);
                }
                other => panic!("{}: a picture or a tone over the cable by {other:?}", c.id),
            }
        }
    }
}

#[test]
fn what_the_phone_refuses_is_said_in_words_and_ends_the_install() {
    let c = caps::by_id("rh20-0408").unwrap();
    let jar = synth::jar("NgTest", 1, "");
    let plan = || one(&[Item::new("NgTest.jar", &jar)], c, FBUS);
    let stopped = |fs: &mut Fs| match drive(&mut Install::new(plan(), JobOptions::default()), fs).1 {
        Next::Stopped(why) => why,
        other => panic!("{other:?}"),
    };
    let mut fs = Fs::of(c);
    let _ = drive(&mut Install::new(plan(), JobOptions::default()), &mut fs);
    let why = stopped(&mut fs);
    assert!(
        why.contains("making the folder NgTest: a folder of that name is there already"),
        "{why}"
    );
    let mut fs = Fs::of(c);
    fs.corrupt = true;
    let why = stopped(&mut fs);
    assert!(
        why.contains("the phone's copy of NgTest.jad differs from what was sent"),
        "{why}"
    );
    // what was written of it is deleted, its folder too, so the next try finds no folder of that name
    let left = |fs: &Fs| fs.objects.values().any(|o| o.name.starts_with("NgTest"));
    assert!(!left(&fs));
    // what took one's place meanwhile is left alone: the person deleted the file on the phone and took a photo, which has
    // its number; the folder is then not empty, and stays too
    let mut fs = Fs::of(c);
    fs.corrupt = true;
    let photo = |fs: &mut Fs, files: &[FileRef]| {
        let At::Id(id) = files[0].at else { panic!("{files:?}") };
        let o = fs.objects.get_mut(&id).unwrap();
        o.bytes = b"a photo".to_vec();
    };
    let mut inst = Install::new(plan(), JobOptions::default());
    let (_, end) = drive_with(&mut inst, &mut fs, photo);
    assert!(matches!(end, Next::Stopped(_)), "{end:?}");
    assert!(fs.objects.values().any(|o| o.bytes == b"a photo"), "the photo is there");
    assert!(inst.left(), "and its folder");
    // a phone that stops answering is asked for nothing more
    let mut fs = Fs::of(c);
    let mut inst = Install::new(plan(), JobOptions::default());
    let mut n = inst.start();
    while !left(&fs) {
        let Next::Run(Job::Script(s)) = n else { panic!("{n:?}") };
        n = inst.next(&Ok(fs.run(&s)));
    }
    let silent = FbusError::NoAnswer(String::from("no answer of type 6D"));
    let mut back = inst.clone();
    assert!(matches!(inst.next(&Err(JobError::Fbus(silent))), Next::Stopped(_)));
    assert_eq!((inst.why(), inst.left()), (Why::NoAnswer, true));
    // one that went back to a snapshot meanwhile is not said to have it
    let snapshot = JobError::Stopped(String::from("the phone went back to a snapshot"));
    assert!(matches!(back.next(&Err(snapshot)), Next::Stopped(_)));
    assert_eq!((back.why(), back.left()), (Why::Stopped, false));
    let mut fs = Fs::of(c);
    fs.free = 100;
    let why = stopped(&mut fs);
    assert!(why.contains("the phone's memory is full: 100 bytes free"), "{why}");
    let mut inst = Install::new(plan(), JobOptions::default());
    let _ = drive(&mut inst, &mut fs);
    assert_eq!((inst.why(), inst.left()), (Why::NoRoom, false));
    // the folder the caps name is something else on this phone
    let mut fs = Fs::of(c);
    fs.objects.get_mut(&0x0001_000C).unwrap().name = String::from("Other");
    let why = stopped(&mut fs);
    assert!(why.contains("is \"Other\""), "{why}");
    // a request the phone does not serve
    let mut fs = Fs::of(c);
    fs.refuse.push(phonet::MAKE_FOLDER);
    let why = stopped(&mut fs);
    assert_eq!(why, "making the folder NgTest: the phone does not serve the request");
    // the job itself failed: the protocol's error text
    let mut inst = Install::new(plan(), JobOptions::default());
    assert!(matches!(inst.start(), Next::Run(_)));
    let n = inst.next(&Err(JobError::Fbus(FbusError::NoAnswer(String::from(
        "no answer of type 6D",
    )))));
    assert_eq!(
        n,
        Next::Stopped(String::from("checking the phone before writing: no answer of type 6D"))
    );
    // started twice: refused, nothing changed
    let mut inst = Install::new(plan(), JobOptions::default());
    let first = inst.start();
    assert!(matches!(inst.start(), Next::Stopped(_)));
    assert!(!inst.ended());
    let mut fs = Fs::of(c);
    let Next::Run(Job::Script(s)) = first else {
        panic!("{first:?}")
    };
    assert!(matches!(inst.next(&Ok(fs.run(&s))), Next::Run(_)));
}

#[test]
fn a_card_over_the_cable_goes_to_the_first_empty_location() {
    let c = caps::by_id("rm37-0310").unwrap();
    let card = synth::vcard("Iris", "Tester", "+15550099");
    let plan = one(&[Item::new("iris.vcf", &card)], c, FBUS);
    let entry = |location: u16, error: Option<&str>| PhonebookEntry {
        error: error.map(String::from),
        numbers: error.is_none().then(|| vec![String::from("+1")]),
        name: error.is_none().then(|| String::from("x")),
        group: None,
        location,
    };
    let mut inst = Install::new(plan.clone(), JobOptions::default());
    assert_eq!(
        inst.start(),
        Next::Run(Job::ReadPhonebook {
            memory: Memory::Phone,
            first: 1,
            last: 10
        })
    );
    // the first ten full: the next ten read
    let full: Vec<PhonebookEntry> = (1..=10).map(|l| entry(l, None)).collect();
    assert_eq!(
        inst.next(&Ok(Outcome::Phonebook(full))),
        Next::Run(Job::ReadPhonebook {
            memory: Memory::Phone,
            first: 11,
            last: 20
        })
    );
    let some: Vec<PhonebookEntry> = (11..=20).map(|l| entry(l, (l >= 13).then_some("empty"))).collect();
    assert_eq!(
        inst.next(&Ok(Outcome::Phonebook(some))),
        Next::Run(Job::WritePhonebook {
            memory: Memory::Phone,
            location: 13,
            name: String::from("Iris Tester"),
            number: String::from("+15550099")
        })
    );
    let took = WriteResult {
        ok: true,
        answer: String::new(),
    };
    assert_eq!(
        inst.next(&Ok(Outcome::PhonebookWrite(took))),
        Next::Done(String::from("Iris Tester: in Contacts (the name and the numbers)"))
    );
    // a memory that ends before an empty location: full
    let mut inst = Install::new(plan, JobOptions::default());
    let _ = inst.start();
    let ended: Vec<PhonebookEntry> = (1..=10)
        .map(|l| entry(l, (l > 4).then_some("invalid location")))
        .collect();
    assert_eq!(
        inst.next(&Ok(Outcome::Phonebook(ended))),
        Next::Stopped(String::from("the phone's phonebook is full"))
    );
}

/// A folder put's outcome: the files named taken, each in two packets.
fn folder_put(files: &[(&str, usize)]) -> Result<Outcome, JobError> {
    Ok(Outcome::FolderPut(FolderPutResult {
        phone_nickname: String::from("phone"),
        connection: Some(1),
        max_packet: 1024,
        put: files
            .iter()
            .map(|(name, bytes)| Sent {
                name: String::from(*name),
                bytes: *bytes,
                packets: 2,
            })
            .collect(),
        ..FolderPutResult::default()
    }))
}

#[test]
fn an_inbox_push_is_an_obex_push_and_folder_browsing_a_folder_put() {
    let pushed = |name: &str, bytes: usize| {
        Ok(Outcome::Pushed(SendResult {
            sent: Some(Sent {
                name: String::from(name),
                bytes,
                packets: 2,
            }),
            phone_nickname: String::from("phone"),
        }))
    };
    // a vCard to the inbox, and the person's steps
    let c = caps::by_id("rh20-0634").unwrap();
    let card = synth::vcard("Iris", "Tester", "+15550099");
    let mut inst = Install::new(one(&[Item::new("iris.vcf", &card)], c, IRDA), JobOptions::default());
    let first = inst.start();
    assert_eq!(
        first,
        Next::Run(Job::ObexPush {
            on: ngfxe_pc::Transport::Irda,
            name: String::from("iris.vcf"),
            mime: Some(String::from("text/x-vcard")),
            data: card.clone(),
            obex_max: 65_535,
            timeout: Duration::from_secs(30)
        })
    );
    let Next::Run(job) = first else { unreachable!() };
    assert_eq!(job.transport(), ngfxe_pc::Transport::Irda);
    assert_eq!(
        inst.next(&pushed("iris.vcf", card.len())),
        Next::Done(String::from(
            "Iris Tester: sent to the phone — on the phone: The phone says \"Business card received\": Show, then Save"
        ))
    );
    // the phone took nothing
    let mut inst = Install::new(one(&[Item::new("iris.vcf", &card)], c, IRDA), JobOptions::default());
    let _ = inst.start();
    assert_eq!(
        inst.next(&Ok(Outcome::Pushed(SendResult::default()))),
        Next::Stopped(String::from("pushing iris.vcf over infrared: the phone took nothing"))
    );
    // a suite by folder browsing on every build that takes one so: one FolderPut down the aliases, making its folder
    let jar = synth::jar("IrGame", 0xFF8000, "Nokia-MIDlet-Category: Game\r\n");
    let jad = synth::jad("IrGame", &jar, "IrGame.jar");
    let by_infrared = |c: &&&ContentCaps| {
        let mut routes = c.routes_of(ContentKind::MidletSuite);
        routes.any(|r| r.transport == Transport::Irda && !matches!(r.recipe, InstallRecipe::ObexInbox { .. }))
    };
    for c in caps::all().filter(by_infrared) {
        let plan = one(&[Item::new("IrGame.jad", &jad), Item::new("IrGame.jar", &jar)], c, IRDA);
        let mut inst = Install::new(plan, JobOptions::default());
        let put = FolderPut {
            path: vec![String::from("predefjava"), String::from("predefgames")],
            make: Some(String::from("IrGame")),
            objects: vec![
                (String::from("IrGame.jad"), jad.clone()),
                (String::from("IrGame.jar"), jar.clone()),
            ],
            obex_max: 65_535,
            timeout: Duration::from_secs(30),
        };
        let n = inst.start();
        assert_eq!(n, Next::Run(Job::FolderPut(put)), "{}", c.id);
        let Next::Run(job) = n else { unreachable!() };
        assert_eq!(
            job.what(),
            "put 2 file(s) into predefjava/predefgames/IrGame over infrared"
        );
        assert_eq!(job.transport(), ngfxe_pc::Transport::Irda);
        let both = folder_put(&[("IrGame.jad", jad.len()), ("IrGame.jar", jar.len())]);
        assert_eq!(
            inst.next(&both),
            Next::Done(String::from("IrGame: in Games or Applications"))
        );
    }
    // a folder put that took one of two files, and the phone's refusal
    let c = caps::by_id("rh20-0408").unwrap();
    let plan = || one(&[Item::new("IrGame.jad", &jad), Item::new("IrGame.jar", &jar)], c, IRDA);
    let mut inst = Install::new(plan(), JobOptions::default());
    let _ = inst.start();
    assert_eq!(
        inst.next(&folder_put(&[("IrGame.jad", jad.len())])),
        Next::Stopped(String::from(
            "putting 2 file(s) over infrared: the phone took 1 of 2 file(s)"
        ))
    );
    let mut inst = Install::new(plan(), JobOptions::default());
    let _ = inst.start();
    let refused = Err(JobError::Irda(ngfxe_pc::irda::Error::Refused {
        what: String::from("SETPATH 'predefgames'"),
        code: 0xC4,
    }));
    assert_eq!(
        inst.next(&refused),
        Next::Stopped(String::from(
            "putting 2 file(s) over infrared: the phone has no such folder (Not Found) (the phone's answer to OBEX \
             SETPATH 'predefgames': 0xc4)"
        ))
    );
    // a picture by folder browsing: no folder made
    let c = caps::by_id("rm37-0440").unwrap();
    let jpeg = synth::jpeg();
    let mut inst = Install::new(one(&[Item::new("j.jpg", &jpeg)], c, IRDA), JobOptions::default());
    let Next::Run(Job::FolderPut(p)) = inst.start() else {
        panic!()
    };
    assert_eq!(
        (p.path.as_slice(), p.make.as_deref(), p.objects.len()),
        (
            &[String::from("predefgallery"), String::from("predefgraphics")][..],
            None,
            1
        )
    );
}

/// A phone that installs an app from its inbox (Series 60) gets the JAR alone, within the build's limits, by its MIME type.
#[test]
fn a_suite_to_the_inbox_is_its_jar() {
    static TO_INBOX: [Route; 1] = [Route {
        kind: ContentKind::MidletSuite,
        transport: Transport::Irda,
        recipe: InstallRecipe::ObexInbox {
            mime: "application/java-archive",
        },
        lands: "Menu",
        after: &[],
        ev: Ev::d("made for this test"),
    }];
    let c = ContentCaps {
        routes: &TO_INBOX,
        ..*caps::by_id("rh20-0408").unwrap()
    };
    let jar = synth::jar("IrGame", 0xFF8000, "");
    let jad = synth::jad("IrGame", &jar, "Download.jar");
    let plan = one(
        &[Item::new("IrGame.jad", &jad), Item::new("IrGame.jar", &jar)],
        &c,
        IRDA,
    );
    assert_eq!(plan.lands, "Menu");
    let n = Install::new(plan, JobOptions::default()).start();
    assert_eq!(
        n,
        Next::Run(Job::ObexPush {
            on: ngfxe_pc::Transport::Irda,
            name: String::from("Download.jar"),
            mime: Some(String::from("application/java-archive")),
            data: jar,
            obex_max: 65_535,
            timeout: Duration::from_secs(30),
        })
    );
    // 04.08 runs 79,000 bytes at most
    let o = Options {
        transports: IRDA,
        ..Options::default()
    };
    let big = synth::jar_padded("Big", 80_000);
    let r = plan_all(&[Item::new("Big.jar", &big)], &c, &o).remove(0).unwrap_err();
    assert!(r.why.contains("runs suites of at most 79000 bytes"), "{r}");
}

#[test]
fn the_same_answers_make_the_same_jobs() {
    let items = [Item::new("t.mid", &synth::midi(&[60]))];
    for c in keeping_files() {
        let run = || {
            let mut fs = Fs::of(c);
            let mut inst = Install::new(one(&items, c, FBUS), JobOptions::default());
            let mut seen = Vec::new();
            let mut n = inst.start();
            while let Next::Run(Job::Script(s)) = &n {
                seen.push(s.clone());
                let o = fs.run(s);
                n = inst.next(&Ok(o));
            }
            (seen, n)
        };
        assert_eq!(run(), run(), "{}", c.id);
    }
}

/// `c`'s caps with Graphics and Tones reached by path, as in the S40 2nd edition's Gallery: no id, named by their last
/// alias, every file route over the cable by path.
fn by_path(c: &'static ContentCaps) -> &'static ContentCaps {
    let folders: Vec<FolderCaps> = c
        .folders
        .iter()
        .map(|f| match f.folder {
            FsFolder::Graphics | FsFolder::Tones => FolderCaps {
                id: None,
                name: f.aliases[1],
                ..*f
            },
            _ => *f,
        })
        .collect();
    let routes: Vec<Route> = c
        .routes
        .iter()
        .map(|r| match r.recipe {
            InstallRecipe::FsFile { folder, .. } => Route {
                recipe: InstallRecipe::FsPathFile { folder },
                ..*r
            },
            _ => *r,
        })
        .collect();
    Box::leak(Box::new(ContentCaps {
        folders: Box::leak(folders.into_boxed_slice()),
        routes: Box::leak(routes.into_boxed_slice()),
        ..*c
    }))
}

#[test]
fn a_file_by_path_is_checked_made_written_closed_and_its_entry_read() {
    let c = by_path(caps::by_id("rh20-0408").unwrap());
    // a picture and a tone: the checks (the folder's entry, none at the file's path), the file made, its write, the
    // close and its entry
    for (file, bytes, folder) in [
        ("p.gif", synth::gif(), "A:\\predefgallery\\predefgraphics"),
        ("t.mid", synth::midi(&[60, 64, 67]), "A:\\predefgallery\\predeftones"),
    ] {
        let mut fs = Fs::of(c);
        let plan = one(&[Item::new(file, &bytes)], c, FBUS);
        assert!(matches!(plan.recipe, InstallRecipe::FsPathFile { .. }));
        let mut inst = Install::new(plan, JobOptions::default());
        let (jobs, end) = drive(&mut inst, &mut fs);
        assert_eq!(
            jobs,
            [2, 1, 3],
            "the checks; the file made; one write, the close, its entry"
        );
        assert!(
            matches!(&end, Next::Done(w) if w.starts_with(&format!("{file}: in Gallery"))),
            "{end:?}"
        );
        assert_eq!(fs.files.get(&format!("{folder}\\{file}")), Some(&bytes));
    }
    // a file of three writes: the handle carried to each, and to the close
    let bmp = synth::bmp(64, 64);
    let mut fs = Fs::of(c);
    let mut inst = Install::new(one(&[Item::new("b.bmp", &bmp)], c, FBUS), JobOptions::default());
    let (jobs, _) = drive(&mut inst, &mut fs);
    let writes = bmp.len().div_ceil(4096);
    assert!(writes > 1);
    assert_eq!(jobs, [2, 1, writes + 2]);
    assert_eq!(fs.files.get("A:\\predefgallery\\predefgraphics\\b.bmp"), Some(&bmp));
    // a long name cut so the whole path is at most PATH_MAX characters
    let long = format!("{}.mid", "n".repeat(120));
    let plan = one(&[Item::new(&long, &synth::midi(&[60]))], c, FBUS);
    assert_eq!(
        plan.files[0].name.chars().count(),
        phonet::PATH_MAX - 29,
        "{}",
        plan.files[0].name
    );
    assert!(plan.files[0].name.ends_with(".mid"));
    // refusals: a name taken (the phone would replace it), a folder the phone lacks, a copy cut short
    let tone = [Item::new("t.mid", &synth::midi(&[60]))];
    let stopped = |fs: &mut Fs| match drive(&mut Install::new(one(&tone, c, FBUS), JobOptions::default()), fs).1 {
        Next::Stopped(why) => why,
        other => panic!("{other:?}"),
    };
    let mut fs = Fs::of(c);
    let _ = drive(&mut Install::new(one(&tone, c, FBUS), JobOptions::default()), &mut fs);
    assert_eq!(
        stopped(&mut fs),
        "t.mid: a file of that name is on the phone already — it would be replaced \
         (delete or rename it on the phone, or rename the file)"
    );
    let mut fs = Fs::of(c);
    fs.dirs.clear();
    assert_eq!(
        stopped(&mut fs),
        "checking the phone before writing: no such folder on the phone (or a name holding \\ or /) (the phone's \
         result 0x06)"
    );
    let mut fs = Fs::of(c);
    fs.short = true;
    let why = stopped(&mut fs);
    assert!(why.starts_with("the phone's copy of t.mid holds "), "{why}");
    assert_eq!(
        fs.files.len(),
        1,
        "a file that holds other bytes than were sent is no proof of whose it is: it stays"
    );
    // a phone that refuses the second piece: what it took of the first is deleted, and nothing a person put there
    let bmp = [Item::new("b.bmp", &synth::bmp(64, 64))];
    for person in [false, true] {
        let mut fs = Fs::of(c);
        fs.room = Some(1);
        let put = |fs: &mut Fs, files: &[FileRef]| {
            let At::Path(p) = &files[0].at else { panic!("{files:?}") };
            if person {
                fs.files.insert(p.clone(), b"a photo".to_vec());
            }
        };
        let (_, end) = drive_with(
            &mut Install::new(one(&bmp, c, FBUS), JobOptions::default()),
            &mut fs,
            put,
        );
        assert!(matches!(end, Next::Stopped(_)), "{end:?}");
        assert_eq!(fs.files.len(), usize::from(person));
    }
}

/// A folder a person chose, one of the phone's own making or theirs: a picture goes into it whatever its kind's own is, by
/// id or by path, and an app where apps go.
#[test]
fn a_file_goes_into_the_folder_a_person_chose() {
    let gif = synth::gif();
    let game = synth::jar("NgTest", 1, "Nokia-MIDlet-Category: Game\r\n");
    for c in keeping_files() {
        let mut fs = Fs::of(c);
        let path = ["predefgallery", "predefphotos", "Holiday"];
        let into = PutInto {
            id: (c.folder(FsFolder::Graphics).and_then(|f| f.id)).map(|_| 0x0001_0069),
            path: path.map(String::from).to_vec(),
            words: String::from("Gallery › Images › Holiday"),
            card: false,
        };
        let dir = phonet::path(&path, "");
        fs.dirs.insert(dir.clone(), String::from("Holiday"));
        let holiday = Obj {
            name: String::from("Holiday"),
            fs_type: phonet::FOLDER,
            parent: 0x0001_0004,
            bytes: Vec::new(),
        };
        fs.objects.insert(0x0001_0069, holiday);
        let o = Options {
            transports: FBUS,
            into: Some(&into),
            ..Options::default()
        };
        let items = [Item::new("p.gif", &gif), Item::new("NgTest.jar", &game)];
        let mut plans = plan_all(&items, c, &o);
        let app = plans.remove(1).unwrap_or_else(|r| panic!("{r}"));
        assert!(!app.lands.contains("Holiday"), "{}: {}", c.id, app.lands);
        let plan = plans.remove(0).unwrap_or_else(|r| panic!("{r}"));
        let (_, end) = drive(&mut Install::new(plan, JobOptions::default()), &mut fs);
        assert_eq!(
            end,
            Next::Done(String::from("p.gif: in Gallery › Images › Holiday")),
            "{}",
            c.id
        );
        let by_id = fs.under(0x0001_0069).iter().any(|o| o.bytes == gif);
        let by_path = fs.files.get(&format!("{dir}\\p.gif")) == Some(&gif);
        assert!(by_id || by_path, "{}", c.id);
        // a folder that is another now
        fs.dirs.insert(dir, String::from("Work"));
        fs.objects.get_mut(&0x0001_0069).unwrap().name = String::from("Work");
        let plan = plan_all(&items[..1], c, &o).remove(0).unwrap_or_else(|r| panic!("{r}"));
        let (_, end) = drive(&mut Install::new(plan, JobOptions::default()), &mut fs);
        assert!(matches!(&end, Next::Stopped(w) if w.contains("\"Work\"")), "{end:?}");
    }
}

/// Runs `inst`'s scripts on `fs` up to the first that `at` picks; the phone answers its first `take` requests, then the
/// person cancels (the job stopped, its result never handed on): what the install does next.
fn cancelled_at(inst: &mut Install, fs: &mut Fs, at: impl Fn(&Script) -> bool, take: usize) -> Next {
    stopped_at(inst, fs, at, take);
    inst.cancel()
}

/// Runs `inst`'s scripts on `fs` up to the first that `at` picks, of which the phone answers the first `take` requests.
fn stopped_at(inst: &mut Install, fs: &mut Fs, at: impl Fn(&Script) -> bool, take: usize) {
    let mut n = inst.start();
    loop {
        let Next::Run(Job::Script(s)) = n else { panic!("{n:?}") };
        if at(&s) {
            for st in s.steps.iter().take(take) {
                let _ = fs.answer(&st.payload);
            }
            return;
        }
        let o = fs.run(&s);
        n = inst.next(&Ok(o));
    }
}

/// The bytes the fake holds in a file called `name`, by number or by path.
fn held(fs: &Fs, name: &str) -> Option<Vec<u8>> {
    let by_id = fs.objects.values().find(|o| o.name == name).map(|o| o.bytes.clone());
    let by_path = fs
        .files
        .iter()
        .find(|(p, _)| p.ends_with(&format!("\\{name}")))
        .map(|(_, b)| b.clone());
    by_id.or(by_path)
}

/// The USB cable comes out mid-file: over the FBUS cable the phone gives up what it got, by path once it is closed. The end
/// is the cable's all the same. Where the phone doesn't answer there either, what was sent is there.
#[test]
fn a_file_whose_usb_cable_came_out_is_taken_off_the_phone() {
    let bmp = synth::bmp(64, 64);
    let pic = [Item::new("b.bmp", &bmp)];
    let by_id = caps::by_id("rh20-0408").unwrap();
    let left = || JobError::Link(LinkError::Timeout(String::from("the phone left the USB cable")));
    for c in [by_id, by_path(by_id)] {
        for answers in [true, false] {
            let mut fs = Fs::of(c);
            let mut inst = Install::new(one(&pic, c, FBUS), JobOptions::default());
            stopped_at(&mut inst, &mut fs, |s| s.total > 0, 2);
            assert_eq!(held(&fs, "b.bmp").as_deref(), Some(&bmp[..2 * 4096]), "{}", c.id);
            let mut n = inst.next(&Err(left()));
            if answers {
                n = drive_from(&mut inst, &mut fs, n, |_, _| {}).1;
            }
            while let Next::Run(_) = n {
                let silent = FbusError::NoAnswer(String::from("no answer of type 6D"));
                n = inst.next(&Err(JobError::Fbus(silent)));
            }
            let words = String::from("writing b.bmp: the phone left the USB cable");
            assert_eq!(n, Next::Stopped(words), "{}", c.id);
            assert_eq!((inst.why(), inst.left()), (Why::Stopped, !answers), "{}", c.id);
            assert_eq!(held(&fs, "b.bmp").is_none(), answers, "{}", c.id);
        }
    }
    // out before anything was made: nothing to take back
    let mut inst = Install::new(one(&pic, by_id, FBUS), JobOptions::default());
    assert!(matches!(inst.start(), Next::Run(_)));
    assert!(matches!(inst.next(&Err(left())), Next::Stopped(_)));
    assert!(!inst.left());
}

/// A person cancels an install mid-file: the file cut short is measured (by path closed first) and deleted while it
/// holds the first bytes sent, by number and by path; one a person changed meanwhile stays, said in words. Cancelled
/// before anything was made, nothing is asked of the phone; while a file was being made by number, whether it is there
/// is not known, and the words say so; by path it is there, open, and nobody has the handle that closes it.
#[test]
fn a_cancel_mid_file_takes_back_what_was_written() {
    let bmp = synth::bmp(64, 64);
    assert!(bmp.len() > 3 * 4096, "four writes or more");
    let pic = [Item::new("b.bmp", &bmp)];
    let by_id = caps::by_id("rh20-0408").unwrap();
    let writes = |s: &Script| s.total > 0;
    for c in [by_id, by_path(by_id)] {
        for person in [false, true] {
            let mut fs = Fs::of(c);
            let mut inst = Install::new(one(&pic, c, FBUS), JobOptions::default());
            let n = cancelled_at(&mut inst, &mut fs, writes, 2);
            assert_eq!(
                held(&fs, "b.bmp").as_deref(),
                Some(&bmp[..2 * 4096]),
                "{}: two pieces taken",
                c.id
            );
            let change = |fs: &mut Fs, _: &[FileRef]| {
                if person {
                    for o in fs.objects.values_mut().filter(|o| o.name == "b.bmp") {
                        o.bytes[0] ^= 0xFF;
                    }
                    for b in fs.files.values_mut() {
                        b[0] ^= 0xFF;
                    }
                }
            };
            let (jobs, end) = drive_from(&mut inst, &mut fs, n, change);
            // by number its details; by path the close and its entry; then the delete (no script)
            let measure = if c.folder(FsFolder::Graphics).unwrap().id.is_some() {
                1
            } else {
                2
            };
            assert_eq!(jobs, [measure], "{}", c.id);
            if person {
                assert_eq!(
                    end,
                    Next::Stopped(String::from(
                        "b.bmp is still on the phone, cut short: delete it in Phone content"
                    )),
                    "{}",
                    c.id
                );
                assert!(held(&fs, "b.bmp").is_some(), "{}: a person's file stays", c.id);
            } else {
                assert_eq!(end, Next::Stopped(String::new()), "{}", c.id);
                assert_eq!(held(&fs, "b.bmp"), None, "{}: nothing left", c.id);
            }
            assert!(fs.handles.len() <= 1, "{}", c.id);
            assert!(inst.ended());
        }
    }
    // before anything was made: nothing asked
    let mut inst = Install::new(one(&pic, by_id, FBUS), JobOptions::default());
    let _ = inst.start();
    assert_eq!(inst.cancel(), Next::Stopped(String::new()));
    // the file being made by number when the job stopped: its number never came
    let mut fs = Fs::of(by_id);
    let mut inst = Install::new(one(&pic, by_id, FBUS), JobOptions::default());
    let making = |s: &Script| s.steps[0].payload[3] == phonet::CREATE;
    assert_eq!(
        cancelled_at(&mut inst, &mut fs, making, 1),
        Next::Stopped(String::from(
            "b.bmp may be on the phone, empty: delete it in Phone content"
        ))
    );
    // by path its place is known, the handle that closes it isn't: the phone keeps the empty file, and the words say so
    let c = by_path(by_id);
    let mut fs = Fs::of(c);
    let mut inst = Install::new(one(&pic, c, FBUS), JobOptions::default());
    let opening = |s: &Script| s.steps[0].payload[3] == phonet::OPEN;
    let n = cancelled_at(&mut inst, &mut fs, opening, 1);
    assert_eq!(held(&fs, "b.bmp"), Some(Vec::new()));
    let (jobs, end) = drive_from(&mut inst, &mut fs, n, |_, _| {});
    let words = String::from("b.bmp is still on the phone: delete it in Phone content");
    assert_eq!((jobs.len(), end), (0, Next::Stopped(words)));
    assert_eq!(held(&fs, "b.bmp"), Some(Vec::new()));
}
