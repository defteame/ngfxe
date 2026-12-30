// SPDX-License-Identifier: MPL-2.0

//! A file put on a drive of the running phone's by PC Suite's service, which shows the drives ([`ngfxe_pc::files`]),
//! over whatever link carries it, and opened there by the phone where the plan says so.
//!
//! It goes in jobs, since each step rests on the answer to the one before, and a phone may keep a file it has just
//! taken open until its session ends:
//!
//! 1. The drives, for a file that goes by its kind: its folder on the memory card where one is in and has room, else in
//!    the phone's own memory.
//! 2. The folder's entries. A name that is there already is the person's to decide (`Then::Taken`). A file the phone
//!    opens gets a number instead: it goes from the phone again once it is installed.
//! 3. The file, its folder made where it is missing.
//! 4. The file opened, as the phone's own list of files does: its installer comes up and asks its person. An installer
//!    that is up takes no other file, and after one program it closes for some seconds (\[C:run\] on the 7610, where a
//!    second program came at once), so the file is opened again (`Then::Later`). One that is still up after some tries has
//!    its person at it: a 9500's asks where on its Desk a program goes when it is done with the file already \[C:run\].
//! 5. The folder's entries now and then (`Then::Person`): the phone deletes the file by itself once it is installed
//!    (\[C:run\] on the 7610, `.jar` and `.sis`). While its person answers, and after a No, the file is there.
//!    A phone that leaves the file there is asked to delete it instead, and refuses while its installer has it
//!    (\[C:run\] on the 9500 and the 7710): once it is gone the installer is done with it, whatever its person said.
//!    It deletes the file for the asking too where its installer is only starting, which then finds none. So the first
//!    look waits until the installer has it for sure (`DrivePut::starts`).
//!
//! Until the entries were read nothing is known to be the install's own, so nothing is deleted before that.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::names::Taken;
use ngfxe_media::personal::When;
use ngfxe_pc::files::{Drive, FileAnswer, FileStep};
use ngfxe_pc::obex;

use crate::why::Why;

/// The drive of a phone's own memory.
const OWN: &str = "C:";

/// How often a file is opened, a pause between, before the installer that is up is the person's and not one that closes.
const CLOSES: u8 = 8;
/// How often before the person is taken to have left it open: five minutes, at a pause of two seconds.
const OPENS: u8 = 150;

/// Where a file goes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DriveTo {
    /// By its kind, a folder from the drive's top: on the memory card, or in the phone's own memory where no card is in or
    /// it has no room.
    Kind {
        /// The card's, with its drive (`E:\Images`); `None`: not on the card.
        card: Option<String>,
        /// The phone's own memory's, without.
        phone: String,
    },
    /// The folder a person chose, with its drive (`E:\Images`).
    Folder(String),
}

impl DriveTo {
    /// The folder of `path`, its names from the top of the memory card, whose drive is `card`, else of the phone's own drive.
    #[must_use]
    pub fn folder(card: Option<&str>, path: &[String]) -> DriveTo {
        DriveTo::Folder(path_on(card, path))
    }
}

/// `path`, its names from the top of the memory card, whose drive is `card`, else of the phone's own drive, as the phone writes
/// it.
#[must_use]
pub fn path_on(card: Option<&str>, path: &[String]) -> String {
    let top = String::from(card.unwrap_or(OWN));
    path.iter().fold(top, |at, name| join(&at, name))
}

/// What comes after a job.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Then {
    /// The next one ([`DrivePut::steps`]).
    Job,
    /// Nothing until the person says what becomes of the file of this name ([`DrivePut::named`]).
    Taken(String),
    /// The phone's installer has it: the next job after a while.
    Person,
    /// The phone does not take this step yet: the same one after a while.
    Later,
    /// The phone has it.
    Done,
}

/// Where a put stands: what its next job does.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum At {
    Drives,
    Entries,
    Write,
    Open,
    Look,
}

/// A file on its way to a drive.
#[derive(Clone, Debug)]
pub(crate) struct DrivePut {
    to: DriveTo,
    name: String,
    size: u64,
    open: bool,
    /// The phone leaves it there once it is opened: its delete says when the installer is done.
    stays: bool,
    /// It was looked at since it was opened.
    looked: bool,
    at: At,
    /// How often it was opened for nobody.
    opened: u8,
    /// The folder, once it is known.
    folder: String,
    /// The names in it.
    there: Vec<String>,
    replace: bool,
    /// The file, or a part of it, may be on the phone, and is this install's.
    wrote: bool,
    /// When it was last changed (UTC), where that is known.
    modified: Option<When>,
}

/// `t` as a file's date goes over a link, UTC: `20040921T120000Z`.
fn utc(t: When) -> String {
    let (day, time) = ((t.year, t.month, t.day), (t.hour, t.minute, t.second));
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        day.0, day.1, day.2, time.0, time.1, time.2
    )
}

/// `folder` and `name` as one path; the folder itself where there is no name.
fn join(folder: &str, name: &str) -> String {
    let folder = folder.trim_end_matches('\\');
    if name.is_empty() {
        return folder.to_owned();
    }
    format!("{folder}\\{name}")
}

/// Whether a phone's file system takes `a` and `b` for one name: it has no upper and lower case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl DrivePut {
    /// The file `name` of `size` bytes, to go to `to` and be opened there where `open`.
    pub(crate) fn new(to: DriveTo, (name, size): (&str, u64), open: bool) -> DrivePut {
        let (at, folder) = match &to {
            DriveTo::Kind { .. } => (At::Drives, String::new()),
            DriveTo::Folder(f) => (At::Entries, f.clone()),
        };
        DrivePut {
            to,
            name: name.to_owned(),
            size,
            open,
            stays: false,
            looked: false,
            at,
            opened: 0,
            folder,
            there: Vec::new(),
            replace: false,
            wrote: false,
            modified: None,
        }
    }

    /// The same, last changed at `modified` (UTC): the phone shows that date for it.
    pub(crate) fn dated(mut self, modified: Option<When>) -> DrivePut {
        self.modified = modified;
        self
    }

    /// The same, left there by the phone once it is opened (`stays`).
    pub(crate) fn staying(mut self, stays: bool) -> DrivePut {
        self.stays = stays;
        self
    }

    /// Whether the phone was only just told to open it, and may still delete it before its installer has it.
    pub(crate) fn starts(&self) -> bool {
        self.stays && self.at == At::Look && !self.looked
    }

    /// Whether it waits for an installer that has its person at it.
    pub(crate) fn queues(&self) -> bool {
        self.at == At::Open && self.opened >= CLOSES
    }

    /// Where the file is, or goes.
    pub(crate) fn path(&self) -> String {
        join(&self.folder, &self.name)
    }

    /// Whether it goes by its kind and the phone's memory card is where it is, or goes.
    pub(crate) fn on_card(&self) -> bool {
        matches!(&self.to, DriveTo::Kind { card: Some(card), .. } if *card == self.folder)
    }

    /// Whether the phone's installer has the file: no failure of a job is the install's any more.
    pub(crate) fn given(&self) -> bool {
        self.at == At::Look
    }

    /// Whether the phone said that it has the whole file. Of one cut off on its way it may have nothing: a 7610 deletes the
    /// part it got by itself once the link is gone \[C:run\].
    pub(crate) fn whole(&self) -> bool {
        matches!(self.at, At::Open | At::Look)
    }

    /// The file's name on the phone, as the page has it.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether the job under way only looks where the file would go: it carries nothing of it.
    pub(crate) fn looks(&self) -> bool {
        matches!(self.at, At::Drives | At::Entries)
    }

    /// Whether a job's progress to `whole` bytes in all is the file's; the folder it goes to is read first.
    pub(crate) fn sends(&self, whole: u64) -> bool {
        self.at == At::Write && whole == self.size
    }

    /// What the next job does, for its failure's words: with the file's name, never its path.
    pub(crate) fn doing(&self) -> String {
        match self.at {
            At::Drives => String::from("looking for the phone's drives"),
            At::Look if self.stays => format!("deleting {}", self.name),
            At::Entries | At::Look => format!("looking into the folder of {}", self.name),
            At::Write => format!("writing {}", self.name),
            At::Open => format!("opening {}", self.name),
        }
    }

    /// The next job's steps; `bytes` are the file's.
    pub(crate) fn steps(&mut self, bytes: &[u8]) -> Vec<FileStep> {
        let path = self.path();
        self.looked = self.at == At::Look;
        alloc::vec![match self.at {
            At::Drives => FileStep::Drives,
            At::Look if self.stays => FileStep::Delete { path },
            At::Entries | At::Look => FileStep::List {
                path: self.folder.clone(),
            },
            At::Write => {
                // the person's own file stays theirs, also where its replacing stopped half way
                self.wrote = !self.replace;
                FileStep::Write {
                    path,
                    data: bytes.to_vec(),
                    make: true,
                    replace: self.replace,
                    modified: self.modified.map(utc),
                }
            }
            At::Open => FileStep::Open { path },
        }]
    }

    /// Takes the last job's answer.
    ///
    /// # Errors
    ///
    /// Why the put stops, and the same in words.
    pub(crate) fn take(&mut self, answers: &[FileAnswer]) -> Result<Then, (Why, String)> {
        let doing = self.doing();
        let Some(answer) = answers.first() else {
            if self.given() {
                return Ok(Then::Person);
            }
            return Err((Why::Other, format!("{doing}: the phone gave no answer")));
        };
        let refused = |code: u32| {
            let code = u8::try_from(code).unwrap_or_default();
            (
                Why::of_code(code),
                format!("{doing}: {} ({code:#04x})", obex::response_words(code)),
            )
        };
        match (self.at, answer) {
            (At::Drives, FileAnswer::Drives(all)) => {
                self.folder = self.choose(all)?;
                self.at = At::Entries;
                Ok(Then::Job)
            }
            // a folder that is not there is made with the file
            (At::Entries, FileAnswer::Entries(_) | FileAnswer::Refused { .. }) => {
                if let FileAnswer::Entries(all) = answer {
                    self.there = all.iter().map(|e| e.name.clone()).collect();
                }
                self.at = At::Write;
                if self.there.iter().any(|n| same(n, &self.name)) {
                    return Ok(self.taken());
                }
                Ok(Then::Job)
            }
            (At::Write, FileAnswer::Done) => {
                if self.open {
                    self.at = At::Open;
                    return Ok(Then::Job);
                }
                Ok(Then::Done)
            }
            // made on the phone since the entries were read
            (At::Write, FileAnswer::Exists) => {
                self.wrote = false;
                self.there.push(self.name.clone());
                Ok(self.taken())
            }
            (At::Open, FileAnswer::Done) => {
                self.at = At::Look;
                Ok(Then::Person)
            }
            (At::Look, FileAnswer::Done) => Ok(Then::Done),
            // its person deleted it there (OBEX's Not Found)
            (At::Look, FileAnswer::Refused { code, .. }) if self.stays && code & 0x7F == 0x44 => Ok(Then::Done),
            (At::Look, FileAnswer::Entries(all)) if !all.iter().any(|e| same(&e.name, &self.name)) => Ok(Then::Done),
            (At::Look, _) => Ok(Then::Person),
            // the phone starts an installer that runs already for nobody (OBEX's Conflict)
            (At::Open, FileAnswer::Refused { code, .. }) if code & 0x7F == 0x49 => {
                self.opened += 1;
                if self.opened < OPENS {
                    return Ok(Then::Later);
                }
                Err((
                    Why::InstallerOpen,
                    String::from("the phone's installer is open already"),
                ))
            }
            (_, FileAnswer::InUse) => Err((Why::Other, format!("{doing}: the phone has it open"))),
            (_, FileAnswer::Refused { code, .. }) => Err(refused(*code)),
            (_, a) => Err((Why::Other, format!("{doing}: {a}"))),
        }
    }

    /// The name is taken: the person says what becomes of it. A file to open gets a number, as it goes again.
    fn taken(&mut self) -> Then {
        if !self.open {
            return Then::Taken(self.name.clone());
        }
        self.renumber();
        Then::Job
    }

    /// What becomes of the name that is taken: the phone's file replaced, or this one under a name with a number.
    pub(crate) fn named(&mut self, replace: bool) {
        self.replace = replace;
        if !replace {
            self.renumber();
        }
    }

    /// The steps that take back what is this install's; `None` where nothing is.
    pub(crate) fn undo(&self) -> Option<Vec<FileStep>> {
        self.wrote.then(|| alloc::vec![FileStep::Delete { path: self.path() }])
    }

    /// A name no entry of the folder has: `Game (2).jar`.
    fn renumber(&mut self) {
        let mut taken = Taken::default();
        for n in &self.there {
            let _ = taken.free(n);
        }
        self.name = taken.free(&self.name);
    }

    /// The folder on the drive it goes to.
    fn choose(&self, all: &[Drive]) -> Result<String, (Why, String)> {
        let DriveTo::Kind { card, phone } = &self.to else {
            return Ok(self.folder.clone());
        };
        let there = |folder: &str| {
            let letter = folder.split('\\').next().unwrap_or_default();
            all.iter()
                .find(|d| same(d.path.trim_end_matches('\\'), letter) && d.writable != Some(false))
        };
        let own = join(OWN, phone);
        let mut folders = card.iter().chain([&own]);
        let fits = |d: &Drive| d.free.is_none_or(|free| free >= self.size);
        if let Some(folder) = folders.clone().find(|f| there(f).is_some_and(fits)) {
            return Ok(folder.clone());
        }
        Err(if folders.any(|f| there(f).is_some()) {
            (
                Why::NoRoom,
                format!("{} needs {} bytes, more than the phone has free", self.name, self.size),
            )
        } else {
            (Why::Other, String::from("the phone shows none of its drives"))
        })
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_pc::files::Entry;

    use super::*;

    fn put(open: bool) -> DrivePut {
        let to = DriveTo::Kind {
            card: Some("E:\\Images".into()),
            phone: "Nokia\\Images".into(),
        };
        DrivePut::new(to, ("Lake.jpg", 5), open)
    }

    fn drives(all: &[(&str, Option<u64>)]) -> [FileAnswer; 1] {
        let drive = |&(path, free): &(&str, Option<u64>)| Drive {
            path: path.into(),
            free,
            ..Drive::default()
        };
        [FileAnswer::Drives(all.iter().map(drive).collect())]
    }

    fn entries(names: &[&str]) -> [FileAnswer; 1] {
        let entry = |n: &&str| Entry {
            name: (*n).into(),
            ..Entry::default()
        };
        [FileAnswer::Entries(names.iter().map(entry).collect())]
    }

    const NOT_THERE: FileAnswer = FileAnswer::Refused {
        what: String::new(),
        code: 0xC4,
    };

    #[test]
    fn a_file_goes_to_the_card_else_to_the_phone() {
        for (all, folder) in [
            (&[("C:", None), ("E:", None)][..], "E:\\Images"),
            (&[("C:", None)], "C:\\Nokia\\Images"),
            (&[("C:", Some(9)), ("E:", Some(4))], "C:\\Nokia\\Images"),
        ] {
            let mut p = put(false);
            assert_eq!(p.steps(b"bytes"), [FileStep::Drives]);
            assert_eq!(p.take(&drives(all)), Ok(Then::Job));
            assert_eq!(p.steps(b"bytes"), [FileStep::List { path: folder.into() }]);
            assert!(p.undo().is_none(), "nothing is the install's yet");
            assert_eq!(p.take(&[NOT_THERE]), Ok(Then::Job));
            let path = format!("{folder}\\Lake.jpg");
            assert_eq!(
                p.steps(b"bytes"),
                [FileStep::Write {
                    path: path.clone(),
                    data: b"bytes".to_vec(),
                    make: true,
                    replace: false,
                    modified: None,
                }]
            );
            assert_eq!(p.undo(), Some(alloc::vec![FileStep::Delete { path }]));
            assert_eq!(p.take(&[FileAnswer::Done]), Ok(Then::Done));
        }
    }

    #[test]
    fn a_file_goes_with_its_own_date() {
        let date = |modified| {
            let mut p = DrivePut::new(DriveTo::folder(Some("E:"), &[]), ("a.txt", 1), false).dated(modified);
            let _ = p.steps(b"a");
            assert_eq!(p.take(&entries(&[])), Ok(Then::Job));
            match p.steps(b"a").remove(0) {
                FileStep::Write { modified, .. } => modified,
                s => panic!("{s:?}"),
            }
        };
        assert_eq!(
            date(When::new(2004, 9, 1, 12, 5, 0)).as_deref(),
            Some("20040901T120500Z")
        );
        assert_eq!(date(None), None);
    }

    #[test]
    fn a_folder_a_person_chose_is_on_its_drive() {
        let path = ["Images", "Holiday"].map(String::from);
        assert_eq!(
            DriveTo::folder(Some("D:"), &path),
            DriveTo::Folder("D:\\Images\\Holiday".into())
        );
        assert_eq!(DriveTo::folder(None, &[]), DriveTo::Folder("C:".into()));
        let mut p = DrivePut::new(DriveTo::folder(Some("E:"), &[]), ("a.txt", 1), false);
        assert_eq!(
            p.steps(b"a"),
            [FileStep::List { path: "E:".into() }],
            "no drives asked for"
        );
        assert_eq!(p.path(), "E:\\a.txt");
    }

    #[test]
    fn a_kind_goes_to_the_card_s_top_or_never_to_the_card() {
        for (card, path) in [(Some("E:"), "E:\\Lake.jpg"), (None, "C:\\Nokia\\Others\\Lake.jpg")] {
            let to = DriveTo::Kind {
                card: card.map(String::from),
                phone: "Nokia\\Others".into(),
            };
            let mut p = DrivePut::new(to, ("Lake.jpg", 5), false);
            assert_eq!(p.take(&drives(&[("C:", None), ("E:", None)])), Ok(Then::Job));
            assert_eq!(p.path(), path);
        }
    }

    #[test]
    fn no_room_and_no_drive_are_said() {
        let full = put(false).take(&drives(&[("C:", Some(1)), ("E:", Some(4))]));
        assert_eq!(full.map_err(|(w, _)| w), Err(Why::NoRoom));
        let none = put(false).take(&drives(&[("Z:", None)]));
        assert_eq!(none.map_err(|(w, _)| w), Err(Why::Other));
    }

    #[test]
    fn a_taken_name_is_the_persons_to_decide() {
        let taken = || {
            let mut p = put(false);
            p.take(&drives(&[("E:", None)])).expect("the drives");
            let there = entries(&["LAKE.JPG", "Lake (2).jpg"]);
            assert_eq!(p.take(&there), Ok(Then::Taken("Lake.jpg".into())));
            p
        };
        let mut p = taken();
        p.named(false);
        assert_eq!(p.path(), "E:\\Images\\Lake (3).jpg");
        let mut p = taken();
        p.named(true);
        let steps = p.steps(b"bytes");
        assert!(matches!(&steps[..], [FileStep::Write { replace: true, path, .. }] if path == "E:\\Images\\Lake.jpg"));
        assert!(p.undo().is_none(), "the person's file is not deleted");
    }

    #[test]
    fn a_file_to_open_gets_a_number_and_is_opened() {
        let mut p = put(true);
        p.take(&drives(&[("E:", None)])).expect("the drives");
        assert_eq!(p.take(&entries(&["Lake.jpg"])), Ok(Then::Job));
        let _ = p.steps(b"bytes");
        assert_eq!(p.take(&[FileAnswer::Done]), Ok(Then::Job));
        let path = String::from("E:\\Images\\Lake (2).jpg");
        let open = [FileStep::Open { path }];
        assert_eq!(p.steps(b""), open);
        // the installer closes after another program, or its person is at it: asked again, and not for ever
        let busy = [FileAnswer::Refused {
            what: String::new(),
            code: 0xC9,
        }];
        for n in 1..OPENS {
            assert_eq!(p.take(&busy), Ok(Then::Later));
            assert_eq!(p.queues(), n >= CLOSES);
            assert_eq!(p.steps(b""), open);
            assert!(!p.given() && p.undo().is_some(), "the file is the install's still");
        }
        assert_eq!(p.clone().take(&busy).map_err(|(w, _)| w), Err(Why::InstallerOpen));
        // its person answers; then it is installed, and the phone has deleted it
        assert_eq!(p.take(&[FileAnswer::Done]), Ok(Then::Person));
        let look = [FileStep::List {
            path: "E:\\Images".into(),
        }];
        for still in [entries(&["Lake.jpg", "Lake (2).jpg"]), [NOT_THERE]] {
            assert_eq!(p.steps(b""), look);
            assert_eq!(p.take(&still), Ok(Then::Person));
        }
        assert_eq!(p.take(&entries(&["Lake.jpg"])), Ok(Then::Done));
    }

    /// A phone that leaves the file refuses its delete while the installer has it.
    #[test]
    fn a_file_that_stays_is_deleted_once_the_installer_is_done() {
        let refused = |code| {
            [FileAnswer::Refused {
                what: String::new(),
                code,
            }]
        };
        for end in [[FileAnswer::Done], [NOT_THERE]] {
            let mut p = put(true).staying(true);
            p.take(&drives(&[("C:", None)])).expect("the drives");
            assert_eq!(p.take(&entries(&[])), Ok(Then::Job));
            let _ = p.steps(b"bytes");
            assert_eq!(p.take(&[FileAnswer::Done]), Ok(Then::Job));
            let path = String::from("C:\\Nokia\\Images\\Lake.jpg");
            assert_eq!(p.steps(b""), [FileStep::Open { path: path.clone() }]);
            assert!(!p.starts());
            assert_eq!(p.take(&[FileAnswer::Done]), Ok(Then::Person));
            assert!(p.starts(), "the installer may not have it yet");
            for _ in 0..3 {
                assert_eq!(p.steps(b""), [FileStep::Delete { path: path.clone() }]);
                assert!(!p.starts());
                assert_eq!(p.take(&refused(0xC8)), Ok(Then::Person), "the installer has it");
            }
            assert_eq!(p.take(&end), Ok(Then::Done));
        }
    }

    #[test]
    fn a_name_taken_meanwhile_is_no_file_of_the_installs() {
        let mut p = put(false);
        p.take(&drives(&[("E:", None)])).expect("the drives");
        p.take(&entries(&[])).expect("free");
        let _ = p.steps(b"bytes");
        assert_eq!(p.take(&[FileAnswer::Exists]), Ok(Then::Taken("Lake.jpg".into())));
        assert!(p.undo().is_none());
        p.named(false);
        assert_eq!(p.path(), "E:\\Images\\Lake (2).jpg");
    }
}
