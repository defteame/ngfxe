// SPDX-License-Identifier: MPL-2.0

//! A phone's folders over the cable, against a scripted phone that serves its file system by number or by path:
//!
//! - a folder is made where it was asked for, and not where its name is taken or its place is another folder now;
//! - a folder goes with all that was in it when it was listed, folders in folders too, or not at all;
//! - one the phone made for itself stays, with everything in it.

#[path = "support/phone.rs"]
mod phone;
#[path = "support/updates.rs"]
mod updates;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRef, FolderDone};
use ngfxe_pc::{Job, Outcome, Pc, Transport};
use ngfxe_phonet::fbus::SPLIT_NORMAL;
use ngfxe_phonet::fs;
use phone::{Phone, run_fbus};
use updates::finished;

/// The folder everything is in.
const TOP: u32 = 0x0001_0006;

/// A file (`data`) or a folder of the scripted phone.
#[derive(Clone, Debug)]
struct Node {
    id: u32,
    parent: u32,
    name: String,
    data: Option<Vec<u8>>,
    own: bool,
}

/// The scripted phone's file system.
#[derive(Clone, Debug)]
struct Files {
    by_path: bool,
    nodes: Vec<Node>,
    /// The file that is open.
    open: u32,
    /// Everything it was asked to change.
    asked: usize,
}

impl Files {
    /// `Trip`, with a picture, an empty folder, and a folder with a picture; beside it one of the phone's own.
    fn new(by_path: bool) -> Files {
        let mut f = Files {
            by_path,
            nodes: Vec::new(),
            open: 0,
            asked: 0,
        };
        let top = f.add(0, "Pictures", None);
        assert_eq!(top, TOP);
        let trip = f.add(TOP, "Trip", None);
        f.add(trip, "Hill.gif", Some(vec![1; 300]));
        f.add(trip, "Empty", None);
        let day = f.add(trip, "Day 2", None);
        f.add(day, "Lake.gif", Some(vec![2; 200]));
        let own = f.add(TOP, "Clip-arts", None);
        f.add(own, "Star.gif", Some(vec![3; 100]));
        f.nodes[0].own = true;
        f.node(own).own = true;
        f
    }

    fn add(&mut self, parent: u32, name: &str, data: Option<Vec<u8>>) -> u32 {
        let id = self.nodes.iter().map(|n| n.id + 1).max().unwrap_or(TOP);
        self.nodes.push(Node {
            id,
            parent,
            name: name.to_owned(),
            data,
            own: false,
        });
        id
    }

    fn node(&mut self, id: u32) -> &mut Node {
        self.nodes.iter_mut().find(|n| n.id == id).unwrap()
    }

    fn named(&self, name: &str) -> u32 {
        self.nodes.iter().find(|n| n.name == name).unwrap().id
    }

    fn inside(&self, id: u32) -> Vec<Node> {
        self.nodes.iter().filter(|n| n.parent == id).cloned().collect()
    }

    fn path(&self, id: u32) -> String {
        match self.nodes.iter().find(|n| n.id == id) {
            Some(n) => format!("{}\\{}", self.path(n.parent), n.name),
            None => fs::PATH_DRIVE.to_owned(),
        }
    }

    fn at(&self, path: &str) -> Option<u32> {
        self.nodes.iter().map(|n| n.id).find(|id| self.path(*id) == path)
    }

    /// What there is, as it is chosen.
    fn chosen(&self, name: &str) -> FileRef {
        let n = self.nodes.iter().find(|n| n.name == name).unwrap();
        FileRef {
            at: if self.by_path {
                At::Path(self.path(n.id))
            } else {
                At::Id(n.id)
            },
            name: n.name.clone(),
            parent: (!self.by_path).then_some(n.parent),
            store_type: n.data.is_none().then_some(fs::FOLDER),
            size: n.data.as_ref().map(|d| d.len() as u32),
            time: None,
            crc: n.data.as_ref().map(|d| fs::fs_crc16(d)),
            holds: self.inside(n.id).iter().map(|n| self.chosen(&n.name)).collect(),
        }
    }

    fn removed(&mut self, id: Option<u32>, folder: bool) -> Option<()> {
        self.asked += 1;
        let id = id?;
        if self.node(id).data.is_none() != folder || !self.inside(id).is_empty() {
            return None;
        }
        self.nodes.retain(|n| n.id != id);
        Some(())
    }

    fn answer(&mut self, p: &[u8]) -> Vec<Vec<u8>> {
        if self.by_path {
            self.answer_by_path(p)
        } else {
            vec![self.answer_by_id(p)]
        }
    }

    fn answer_by_id(&mut self, p: &[u8]) -> Vec<u8> {
        let id = u32::from_be_bytes([p[6], p[7], p[8], p[9]]);
        let mut a = vec![1, 0x40, 0, p[3] + 1, 1, 0];
        let Some(n) = self.nodes.iter().find(|n| n.id == id).cloned() else {
            a[4] = fs::NO_OBJECT;
            return a;
        };
        match (p[3], &n.data) {
            (fs::DETAILS, data) => {
                a.extend([0; 4]);
                let size = data.as_ref().map_or(0, |d| d.len() as u32);
                let kind = if data.is_some() { 0x0002_0002 } else { fs::FOLDER };
                let mut o = fs::object(&n.name, size, kind, n.parent, None);
                o[0xE1] = u8::from(n.own);
                a.extend(o);
                let inside = self.inside(id);
                a.extend([0, 0, 0, 8 + 4 * inside.len() as u8, 0, 0, 0, 3]);
                a.extend(inside.iter().flat_map(|n| [0, 1, (n.id >> 8) as u8, n.id as u8]));
            }
            (fs::CRC, Some(d)) => a.extend(fs::fs_crc16(d).to_be_bytes()),
            (fs::REMOVE, data) => {
                if n.own || self.removed(Some(id), data.is_none()).is_none() {
                    a[4] = 0x11;
                }
            }
            (fs::MAKE_FOLDER, None) => {
                self.asked += 1;
                let name = p[14..].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
                let name: Vec<u16> = name.take_while(|u| *u != 0).collect();
                let name = String::from_utf16(&name).unwrap();
                if self.inside(id).iter().any(|n| n.name == name) {
                    a[4] = 0x0A;
                    a.extend([0; 4]);
                } else {
                    a.extend(self.add(id, &name, None).to_be_bytes());
                }
            }
            other => panic!("{other:?}"),
        }
        a
    }

    fn answer_by_path(&mut self, p: &[u8]) -> Vec<Vec<u8>> {
        let a = |result: u8| vec![1, 0x3F, 0, p[3] + 1, result, 0];
        let done = |ok: Option<()>| vec![a(if ok.is_some() { 0 } else { 6 })];
        if p[3] == fs::PATH_CRC {
            let open = self.open;
            let crc = fs::fs_crc16(self.node(open).data.as_ref().unwrap());
            return vec![[a(0), crc.to_be_bytes().to_vec()].concat()];
        }
        if p[3] == fs::CLOSE {
            return done(Some(()));
        }
        let at = if p[3] == fs::OPEN { 7 } else { 5 };
        let units: Vec<u16> = p[at + 1..at + 1 + usize::from(p[at])]
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        let path = String::from_utf16(&units).unwrap();
        let entry = |n: &Node, result: u8| {
            let mut e = a(result);
            e.resize(10, 0);
            e.extend(n.data.as_ref().map_or(0, |d| d.len() as u32).to_be_bytes());
            e.resize(29, 0);
            e.push(if n.data.is_none() { 0x10 } else { 0x20 } | if n.own { 0x04 } else { 0 });
            e.extend([0, n.name.len() as u8]);
            e.extend(n.name.encode_utf16().flat_map(u16::to_be_bytes));
            e
        };
        match (p[3], path.strip_suffix("\\*")) {
            (fs::LIST, Some(folder)) => {
                let Some(id) = self.at(folder) else {
                    return vec![a(6)];
                };
                let inside = self.inside(id);
                if inside.is_empty() {
                    return vec![a(fs::NONE)];
                }
                let last = inside.len() - 1;
                let result = |k: usize| if k == last { 0 } else { fs::MORE };
                inside.iter().enumerate().map(|(k, n)| entry(n, result(k))).collect()
            }
            (fs::LIST, None) => match self.at(&path) {
                Some(id) => vec![entry(self.node(id), 0)],
                None => vec![a(fs::NONE)],
            },
            (fs::OPEN, None) => {
                self.open = self.at(&path).unwrap();
                vec![[a(0), vec![0, 0, 0, 5]].concat()]
            }
            (fs::PATH_REMOVE, None) => done(self.removed(self.at(&path), false)),
            (fs::PATH_REMOVE_FOLDER, None) => done(self.removed(self.at(&path), true)),
            (fs::PATH_MAKE_FOLDER, None) => {
                self.asked += 1;
                let (folder, name) = path.rsplit_once('\\').unwrap();
                let parent = self.at(folder).filter(|_| self.at(&path).is_none());
                done(parent.map(|id| {
                    self.add(id, name, None);
                }))
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Runs `job` on a phone with `files`: the job's end, and the files after.
fn run(job: Job, files: Files) -> (Outcome, Files) {
    let files = Rc::new(RefCell::new(files));
    let f = Rc::clone(&files);
    // a long request comes in pieces, every one but its last full
    let mut asked = Vec::new();
    let mut phone = Phone::new(Box::new(move |typ, p, _| {
        if typ != 0x6D {
            return Some(Vec::new());
        }
        asked.extend_from_slice(p);
        if p.len() == usize::from(SPLIT_NORMAL) {
            return Some(Vec::new());
        }
        let whole = std::mem::take(&mut asked);
        Some(f.borrow_mut().answer(&whole).into_iter().map(|a| (typ, a)).collect())
    }));
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let id = pc.push(job).unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(600));
    let end = finished(&ups, id).clone().unwrap_or_else(|e| panic!("{e:?}"));
    let after = files.borrow().clone();
    (end, after)
}

/// Deletes the folder `name` as it was chosen, after `change`: what came of it, what is left, and what was asked.
fn delete(by_path: bool, name: &str, change: fn(&mut Files)) -> (FileDone, Vec<String>, usize) {
    let mut files = Files::new(by_path);
    let chosen = files.chosen(name);
    change(&mut files);
    let (end, after) = run(Job::FsDelete(vec![chosen]), files);
    let Outcome::Deleted(Deleted { files }) = end else {
        panic!("{end:?}");
    };
    let left = after.nodes.iter().map(|n| n.name.clone()).collect();
    (files[0], left, after.asked)
}

const BESIDE: [&str; 3] = ["Pictures", "Clip-arts", "Star.gif"];

#[test]
fn a_folder_goes_with_the_folders_in_it() {
    for by_path in [false, true] {
        let (done, left, _) = delete(by_path, "Trip", |_| ());
        assert_eq!((done, &left[..]), (FileDone::Deleted, &BESIDE.map(String::from)[..]));
        // an empty one
        let (done, left, asked) = delete(by_path, "Empty", |_| ());
        assert_eq!((done, left.len(), asked), (FileDone::Deleted, 7, 1), "{by_path}");
    }
}

/// One more file or folder, however deep, another file by the same name, or another folder there: nothing is deleted.
#[test]
fn a_folder_that_changed_is_left_whole() {
    let changes: [fn(&mut Files); 6] = [
        |f| {
            let id = f.named("Day 2");
            f.add(id, "New.gif", Some(vec![9]));
        },
        |f| {
            let id = f.named("Empty");
            f.add(id, "New", None);
        },
        |f| {
            let id = f.named("Lake.gif");
            f.node(id).data = Some(vec![7; 200]);
        },
        |f| {
            let id = f.named("Hill.gif");
            f.node(id).name = String::from("Hills.gif");
        },
        // a file where a folder was
        |f| {
            let id = f.named("Empty");
            f.node(id).data = Some(vec![1]);
        },
        // one of the phone's own in it
        |f| {
            let id = f.named("Day 2");
            f.node(id).own = true;
        },
    ];
    for by_path in [false, true] {
        for (k, change) in changes.into_iter().enumerate() {
            let (done, left, asked) = delete(by_path, "Trip", change);
            let want = if k == 5 {
                FileDone::Refused(0x11)
            } else {
                FileDone::Changed
            };
            assert_eq!((done, asked), (want, 0), "{by_path}, change {k}");
            assert!(left.len() >= 8, "{by_path}, change {k}: {left:?}");
        }
        let gone: fn(&mut Files) = |f| f.nodes.retain(|n| BESIDE.contains(&n.name.as_str()));
        let (done, _, asked) = delete(by_path, "Trip", gone);
        assert_eq!((done, asked), (FileDone::Gone, 0), "{by_path}");
    }
}

/// The phone's own folder stays with the files in it, though they could be deleted one by one.
#[test]
fn a_folder_of_the_phone_s_own_stays() {
    for by_path in [false, true] {
        let (done, left, asked) = delete(by_path, "Clip-arts", |_| ());
        assert_eq!((done, left.len(), asked), (FileDone::Refused(0x11), 8, 0), "{by_path}");
    }
}

#[test]
fn a_folder_is_made_where_it_was_asked_for() {
    let make = |by_path: bool, into: &str, name: &str, change: fn(&mut Files)| {
        let mut files = Files::new(by_path);
        let into = Box::new(files.chosen(into));
        change(&mut files);
        let name = name.to_owned();
        match run(Job::FsMakeFolder { into, name }, files) {
            (Outcome::FolderMade(done), after) => (done, after),
            (end, _) => panic!("{end:?}"),
        }
    };
    for by_path in [false, true] {
        // also into one of the phone's own
        for into in ["Trip", "Day 2", "Pictures"] {
            let (done, after) = make(by_path, into, "New", |_| ());
            assert_eq!(done, FolderDone::Made, "{by_path}, {into}");
            let new = after.nodes.iter().find(|n| n.name == "New").unwrap();
            assert_eq!(new.parent, after.named(into), "{by_path}");
        }
        for taken in ["Empty", "Hill.gif"] {
            let (done, after) = make(by_path, "Trip", taken, |_| ());
            assert_eq!((done, after.nodes.len()), (FolderDone::Taken, 8), "{by_path}, {taken}");
        }
        let renamed: fn(&mut Files) = |f| {
            let id = f.named("Trip");
            f.node(id).name = String::from("Other");
        };
        let (done, after) = make(by_path, "Trip", "New", renamed);
        assert_eq!((done, after.asked), (FolderDone::Gone, 0), "{by_path}");
    }
}
