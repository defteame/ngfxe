// SPDX-License-Identifier: MPL-2.0

//! Folders made and deleted on a running phone that shows its drives (`ngfxe_app_model::content::changes`), over a port
//! whose phone is a list of paths: what is gone or changed since it was listed is left alone, a folder with something the
//! page did not show is left whole, a name that is there is said, and a stop or a snapshot ends what waits.

use std::collections::BTreeMap;

use ngfxe_app_model::content::changes::Changes;
use ngfxe_app_model::content::flow::PcPort;
use ngfxe_app_model::files::{FileHeld, FilesDeleted, FolderHeld, FolderMade, words};
use ngfxe_app_model::personal::words::RESTORED as WENT_BACK;
use ngfxe_pc::error::Error;
use ngfxe_pc::files::{Entry, FileAnswer, FileStep, Service, split};
use ngfxe_pc::job::{JobError, Outcome};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{Job, JobId, Transport, Update};

/// The phone's files by their paths, whose case it does not mind, each with its size; a folder's is none. And the jobs it
/// was given.
struct Phone {
    has: BTreeMap<String, Option<u64>>,
    jobs: Vec<Vec<FileStep>>,
}

impl PcPort for Phone {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        let Job::Files { on, service, steps, .. } = job else {
            panic!("no job on the phone's files")
        };
        assert_eq!((on, service), (Transport::Usb, Service::PcSuite));
        self.jobs.push(steps);
        Ok(JobId(u32::try_from(self.jobs.len()).unwrap()))
    }

    fn stop(&mut self, _: Transport, _: JobId) {}
}

impl Phone {
    /// What is at `path`, by its own spelling.
    fn at(&self, path: &str) -> Option<String> {
        self.has.keys().find(|p| p.eq_ignore_ascii_case(path)).cloned()
    }

    fn step(&mut self, s: &FileStep) -> FileAnswer {
        let gone = || FileAnswer::Refused {
            what: String::new(),
            code: 0xC4,
        };
        match s {
            FileStep::List { path } => {
                if !(path.ends_with(':') || self.at(path).is_some()) {
                    return gone();
                }
                let inside = self.has.iter().filter(|(p, _)| split(p).0.eq_ignore_ascii_case(path));
                let entry = |(p, size): (&String, &Option<u64>)| Entry {
                    name: split(p).1.to_owned(),
                    folder: size.is_none(),
                    size: *size,
                    ..Entry::default()
                };
                FileAnswer::Entries(inside.map(entry).collect())
            }
            FileStep::MakeFolder { path } => {
                self.has.insert(path.clone(), None);
                FileAnswer::Done
            }
            FileStep::Delete { path } | FileStep::RemoveFolder { path } => {
                if path.ends_with("open.txt") {
                    return FileAnswer::InUse;
                }
                let full = self.has.keys().any(|p| split(p).0.eq_ignore_ascii_case(path));
                assert!(!full, "{path}: deleted with something in it");
                let Some(at) = self.at(path) else {
                    return gone();
                };
                self.has.remove(&at);
                FileAnswer::Done
            }
            s => panic!("{s:?}"),
        }
    }
}

struct Bench {
    c: Changes,
    phone: Phone,
}

fn bench() -> Bench {
    let has = [
        ("E:\\Images", None),
        ("E:\\Images\\Trip", None),
        ("E:\\Images\\Trip\\Day 1", None),
        ("E:\\Images\\Trip\\Day 1\\Sea.jpg", Some(4)),
        ("E:\\Images\\Trip\\Hill.jpg", Some(5)),
        ("C:\\Nokia", None),
        ("C:\\Nokia\\Images", None),
        ("C:\\Nokia\\Images\\Own.jpg", Some(6)),
    ];
    Bench {
        c: Changes::over(Some((Transport::Usb, "E:"))),
        phone: Phone {
            has: has.map(|(p, s)| (p.to_owned(), s)).into(),
            jobs: Vec::new(),
        },
    }
}

impl Bench {
    /// The next job; `false`: none.
    fn begin(&mut self) -> bool {
        self.c.pump(&mut self.phone).is_some()
    }

    /// The job under way ends with `result`.
    fn end(&mut self, result: Result<Outcome, JobError>) {
        let id = JobId(u32::try_from(self.phone.jobs.len()).unwrap());
        self.c.update(Transport::Usb, &Update::Finished { id, result });
    }

    /// Every job there is, done by the phone.
    fn run(&mut self) {
        while self.begin() {
            let steps = self.phone.jobs.last().cloned().unwrap();
            let answers = steps.iter().map(|s| self.phone.step(s)).collect();
            self.end(Ok(Outcome::Files(answers)));
        }
        assert!(!self.c.busy());
    }

    fn has(&self, path: &str) -> bool {
        self.phone.has.contains_key(path)
    }
}

fn names(path: &str) -> Vec<String> {
    path.split('/').filter(|n| !n.is_empty()).map(String::from).collect()
}

fn folder(path: &str, card: bool) -> FolderHeld {
    FolderHeld {
        id: None,
        path: names(path),
        words: path.to_owned(),
        card,
    }
}

fn file(at: &str, name: &str, size: u32, card: bool) -> FileHeld {
    FileHeld {
        id: None,
        folder: names(at),
        name: name.to_owned(),
        store_type: None,
        size: Some(size),
        time: None,
        crc: None,
        app: None,
        card,
    }
}

/// *Trip* with all that is in it, as the page listed it.
fn trip() -> (Vec<FileHeld>, Vec<FolderHeld>) {
    (
        vec![
            file("Images/Trip", "Hill.jpg", 5, true),
            file("Images/Trip/Day 1", "Sea.jpg", 4, true),
        ],
        vec![folder("Images/Trip", true), folder("Images/Trip/Day 1", true)],
    )
}

#[test]
fn a_folder_is_made_unless_its_name_is_there() {
    let mut b = bench();
    b.c.make(folder("Images", true), "Holiday".into());
    b.c.make(folder("Nokia", false), "Mine".into());
    assert!(b.c.busy() && !b.c.take_begun());
    b.run();
    assert!(b.c.take_begun() && !b.c.take_begun());
    let made = |p: &str| FolderMade {
        path: Some(p.into()),
        error: None,
    };
    assert_eq!(b.c.take_made(), [made("Images/Holiday"), made("Nokia/Mine")]);
    assert!(b.has("E:\\Images\\Holiday") && b.has("C:\\Nokia\\Mine"));

    b.c.make(folder("Images", true), "TRIP".into());
    b.run();
    let there = "There is a file or folder named TRIP already.";
    assert_eq!(b.c.take_made(), [FolderMade::not(there)]);
}

#[test]
fn a_folder_goes_with_what_the_page_showed_of_it() {
    let mut b = bench();
    let (files, folders) = trip();
    b.c.delete(files, folders);
    let d = b.c.deleting_changed().expect("it waits");
    assert_eq!((d.done, d.of), (0, 4));
    b.run();
    let all = FilesDeleted {
        files: 2,
        folders: 2,
        ..FilesDeleted::default()
    };
    assert_eq!(b.c.take_deleted(), [all]);
    assert!(!b.has("E:\\Images\\Trip") && b.has("E:\\Images"));
    assert_eq!(b.phone.jobs.len(), 2, "a look, and the delete");

    // something came into it since: nothing of it goes
    let mut b = bench();
    b.phone.has.insert("E:\\Images\\Trip\\Day 1\\New.jpg".into(), Some(1));
    let (files, folders) = trip();
    b.c.delete(files, folders);
    b.run();
    assert_eq!(b.c.take_deleted(), [FilesDeleted::ended(words::FOLDER_CHANGED)]);
    assert!(b.has("E:\\Images\\Trip\\Hill.jpg"));
}

#[test]
fn a_file_goes_only_while_it_is_the_one_listed() {
    let mut b = bench();
    b.phone.has.insert("C:\\Nokia\\Images\\open.txt".into(), Some(2));
    b.c.delete(
        vec![
            file("Nokia/Images", "own.jpg", 6, false),
            file("Nokia/Images", "Gone.jpg", 6, false),
            file("Nokia/Images", "open.txt", 2, false),
            file("Images/Trip", "Hill.jpg", 7, true),
        ],
        Vec::new(),
    );
    b.run();
    let ended = b.c.take_deleted().remove(0);
    let left: Vec<(&str, &str)> = ended.left_out.iter().map(|l| (&l.name[..], &l.why[..])).collect();
    assert_eq!(
        left,
        [
            ("Gone.jpg", words::GONE),
            ("Hill.jpg", words::CHANGED),
            ("open.txt", words::IN_USE)
        ]
    );
    assert_eq!((ended.files, ended.error), (1, None));
    assert!(b.has("E:\\Images\\Trip\\Hill.jpg"), "another file than the one listed");
}

#[test]
fn a_folder_whose_file_changed_stays() {
    let mut b = bench();
    b.phone.has.insert("E:\\Images\\Trip\\Hill.jpg".into(), Some(50));
    let (files, folders) = trip();
    b.c.delete(files, folders);
    b.run();
    assert_eq!(b.c.take_deleted(), [FilesDeleted::ended(words::FOLDER_CHANGED)]);
    assert!(b.has("E:\\Images\\Trip\\Day 1\\Sea.jpg"), "nothing of it went");
}

#[test]
fn a_stop_a_snapshot_and_silence_end_a_delete() {
    let one = || vec![file("Nokia/Images", "Own.jpg", 6, false)];
    let ended = |b: &mut Bench| b.c.take_deleted().remove(0).error;

    let mut b = bench();
    b.c.delete(one(), Vec::new());
    assert_eq!(b.c.stop_delete(), None, "no job yet");
    assert_eq!(ended(&mut b).as_deref(), Some(words::STOPPED));

    b.c.delete(one(), Vec::new());
    assert!(b.begin());
    b.c.delete(one(), Vec::new());
    assert_eq!(ended(&mut b).as_deref(), Some(words::BUSY));
    assert_eq!(b.c.stop_delete(), Some((Transport::Usb, JobId(1))));
    b.end(Err(JobError::Stopped("stopped by the person".into())));
    assert_eq!(ended(&mut b).as_deref(), Some(words::STOPPED));

    b.c.delete(one(), Vec::new());
    assert!(b.begin());
    b.c.make(folder("", true), "Later".into());
    b.end(Err(JobError::Stopped(RESTORED.into())));
    assert_eq!(ended(&mut b).as_deref(), Some(WENT_BACK));
    assert_eq!(b.c.take_made(), [FolderMade::not(WENT_BACK)]);

    b.c.delete(one(), Vec::new());
    assert!(b.begin());
    b.end(Ok(Outcome::Reset));
    assert_eq!(ended(&mut b).as_deref(), Some(words::SILENT));
    assert!(!b.c.busy() && b.has("C:\\Nokia\\Images\\Own.jpg"));
}

/// A phone at its first start's questions takes no notice of the cable: a change says what to do first, while it waits and
/// once it ended. One the phone answered says what it always did.
#[test]
fn a_phone_that_takes_no_notice_of_the_cable_may_be_asking_something_first() {
    let one = || vec![file("Nokia/Images", "Own.jpg", 6, false)];
    let ended = |b: &mut Bench| b.c.take_deleted().remove(0).error;
    let silent = || Err(JobError::Link(Error::Timeout("nothing on the cable".into())));
    let mut b = bench();
    b.c.delete(one(), Vec::new());
    assert!(b.begin());
    b.c.unnoticed();
    assert_eq!(
        b.c.deleting_changed().and_then(|d| d.why).as_deref(),
        Some(words::FIRST)
    );
    b.end(silent());
    assert_eq!(ended(&mut b).as_deref(), Some(words::UNNOTICED));

    b.c.make(folder("", true), "Later".into());
    assert!(b.begin());
    b.c.unnoticed();
    b.end(silent());
    assert_eq!(b.c.take_made(), [FolderMade::not(words::UNNOTICED)]);

    // it answered the first look: the delete is under way
    b.c.delete(one(), Vec::new());
    assert!(b.begin());
    let steps = b.phone.jobs.last().cloned().unwrap();
    let answers = steps.iter().map(|s| b.phone.step(s)).collect();
    b.end(Ok(Outcome::Files(answers)));
    assert!(b.begin());
    b.c.unnoticed();
    b.end(silent());
    assert_eq!(ended(&mut b).as_deref(), Some(words::SILENT));
}

/// The phone's own files and folders stay, whatever is asked for: no job is made of it.
#[test]
fn what_is_the_phone_s_own_is_not_touched() {
    let own = |path: &str| (Vec::new(), vec![folder(path, false)]);
    for (files, folders) in [
        own("Nokia"),
        own("Nokia/Images"),
        own("nokia/OTHERS"),
        own("System"),
        own("System/Data"),
        own("NokiaX/Mine"),
        own(""),
        // the card itself
        (Vec::new(), vec![folder("", true)]),
        (vec![file("System/Data", "Contacts.cdb", 6, false)], Vec::new()),
        // a way out of the folder
        (vec![file("Nokia/..", "a.txt", 6, false)], Vec::new()),
        (
            vec![file("Nokia/Images", "..\\..\\System\\a.txt", 6, false)],
            Vec::new(),
        ),
        // one of them among others
        (
            vec![
                file("Nokia/Images", "Own.jpg", 6, false),
                file("System", "a.txt", 6, false),
            ],
            Vec::new(),
        ),
    ] {
        let mut b = bench();
        b.c.delete(files, folders);
        assert_eq!(b.c.take_deleted(), [FilesDeleted::ended(words::OWN)]);
        assert!(!b.c.busy() && !b.begin());
    }
    for (into, name) in [
        (folder("System", false), "Mine"),
        (folder("", false), "Mine"),
        (folder("Nokia", false), "..\\System"),
        (folder("Images", true), "a\\b"),
        (folder("Images", true), ""),
    ] {
        let mut b = bench();
        b.c.make(into, name.into());
        assert_eq!(b.c.take_made(), [FolderMade::not(words::NOT_THERE)]);
        assert!(!b.c.busy());
    }
    // a person's own folder beside the phone's goes
    let mut b = bench();
    b.phone.has.insert("C:\\Nokia\\Trip".into(), None);
    b.c.delete(Vec::new(), vec![folder("Nokia/Trip", false)]);
    b.run();
    assert_eq!(b.c.take_deleted().remove(0).folders, 1);
    assert!(!b.has("C:\\Nokia\\Trip") && b.has("C:\\Nokia\\Images\\Own.jpg"));
}

#[test]
fn a_phone_without_drives_takes_no_change() {
    let mut c = Changes::default();
    assert!(!c.there());
    c.make(folder("", true), "Mine".into());
    assert_eq!(c.take_made(), [FolderMade::not(words::NO_CABLE)]);
    assert!(!c.busy());
}
