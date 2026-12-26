// SPDX-License-Identifier: MPL-2.0

//! What a person asks of a phone's cable besides installs (`ngfxe_app_model::content::tasks`) over a port that only
//! counts: the lists asked for read one after another once the phone has answered; files and folders deleted, folders
//! made, and what became of each; a phone still starting asked again after a pause with no job held, and one that has not
//! got to its SIM card; what is waited for, stopped and failed, in words; the contacts of a phone that is not asked for
//! them, from its memory; the PC module giving the cable to installs and tasks in turn, and what goes by infrared holding
//! none of them up.

use std::time::Duration;

use ngfxe_app_model::content::cable::{LINKS, PcIdent, Seen};
use ngfxe_app_model::content::flow::PcPort;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::tasks::Tasks;
use ngfxe_app_model::content::{ContentFile, Stage};
use ngfxe_app_model::files::{AppHeld, FileHeld, FilesDeleted, FolderHeld, words as deletes};
use ngfxe_app_model::personal::PersonalList::{Calls, Contacts, Messages};
use ngfxe_app_model::personal::{NoSim, Personal, PersonalState, words};
use ngfxe_content::fixture as synth;
use ngfxe_pc::fbus::files::{At, Deleted, FOLDER, FileDone, FolderDone};
use ngfxe_pc::fbus::personal::PersonalRead;
use ngfxe_pc::job::{JobError, Outcome};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{Job, JobId, Transport, Update, fbus};

/// The links by their places in an exchange.
const FBUS: usize = 0;
const IRDA: usize = 1;
const USB: usize = 3;

/// The links `on` and no other.
fn links(on: &[usize]) -> [bool; LINKS] {
    std::array::from_fn(|k| on.contains(&k))
}

/// A port that numbers the jobs and keeps them.
#[derive(Default)]
struct Port(Vec<Job>);

impl PcPort for Port {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        self.0.push(job);
        Ok(JobId(self.0.len() as u32))
    }

    // nothing here is cancelled
    fn stop(&mut self, _: Transport, _: JobId) {}
}

const S: Duration = Duration::from_secs(1);

/// The reads on their port, at a time of the phone's.
#[derive(Default)]
struct Bench {
    r: Tasks,
    port: Port,
    now: Duration,
    card: bool,
}

impl Bench {
    fn pump(&mut self) -> Option<JobId> {
        self.r.pump(&mut self.port, self.now, None, self.card)
    }

    fn say(&mut self, u: Update) {
        self.r.update(Transport::Fbus, &u, self.now);
    }

    /// The job queued last starts, and ends with `result`.
    fn end(&mut self, result: Result<Outcome, JobError>) {
        let id = JobId(self.port.0.len() as u32);
        self.say(Update::Started {
            id,
            what: String::new(),
        });
        self.say(Update::Finished { id, result });
    }

    fn states(&mut self) -> Vec<(PersonalState, Option<String>)> {
        let v = self.r.view_changed().expect("something moved");
        v.rows.into_iter().map(|r| (r.state, r.why)).collect()
    }
}

fn up() -> Result<Outcome, JobError> {
    Ok(Outcome::Present)
}

fn silence() -> JobError {
    JobError::Fbus(fbus::Error::NoAnswer(String::from("nothing")))
}

fn silent() -> Result<Outcome, JobError> {
    Err(silence())
}

fn found() -> Result<Outcome, JobError> {
    Ok(Outcome::Personal(PersonalRead {
        found: Personal {
            calls: Some(Vec::new()),
            ..Personal::default()
        },
        no_sim: None,
        lost: 2,
    }))
}

#[test]
fn lists_are_read_one_after_another_once_the_phone_answered() {
    let mut b = Bench::default();
    b.r.read(&[Calls, Contacts, Calls]);
    let waiting = (PersonalState::Waiting, None);
    assert_eq!(
        b.states(),
        [waiting.clone(), waiting.clone()],
        "a list asked for twice is one"
    );
    assert!(b.pump().is_some() && b.pump().is_none(), "one job at a time");
    assert_eq!(b.port.0[0], Job::Present);
    b.end(up());
    let id = b.pump().expect("the first list");
    assert!(matches!(
        b.port.0[1],
        Job::ReadPersonal {
            list: fbus::personal::List::Calls,
            ..
        }
    ));
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    b.say(Update::Counted { id, done: 3, total: 9 });
    let v = b.r.view_changed().expect("it moved");
    assert_eq!(
        (v.rows[0].state, v.rows[0].done, v.rows[0].total),
        (PersonalState::Reading, 3, 9)
    );
    b.say(Update::Finished { id, result: found() });
    let f = b.r.take_found();
    assert_eq!((f.len(), f[0].list, f[0].no_sim, f[0].lost), (1, Calls, None, 2));
    assert!(f[0].found.calls.is_some());
    assert!(!format!("{f:?}").contains("found"), "what was read stays out of a log");
    // the phone is known to be there: the next list at once
    b.pump();
    assert!(matches!(
        b.port.0[2],
        Job::ReadPersonal {
            list: fbus::personal::List::Contacts,
            ..
        }
    ));
    b.end(found());
    assert_eq!(b.states(), [(PersonalState::Ready, None), (PersonalState::Ready, None)]);
    assert!(!b.r.busy() && b.r.view_changed().is_none());
    // asked again, the earlier rows go
    b.r.read(&[Messages]);
    assert_eq!(b.states(), [waiting]);
}

#[test]
fn a_starting_phone_is_asked_again_with_the_cable_let_go_between() {
    let mut b = Bench::default();
    b.r.read(&[Contacts]);
    b.pump();
    b.end(silent());
    assert_eq!(b.states(), [(PersonalState::Waiting, Some(words::STARTING.to_owned()))]);
    assert!(
        b.pump().is_none() && !b.r.running() && b.r.busy(),
        "a pause: no job holds the cable"
    );
    b.now += 3 * S;
    assert!(b.pump().is_some());
    b.end(up());
    assert!(b.pump().is_some());
    // one that never answers is said to
    let mut b = Bench::default();
    b.r.read(&[Contacts, Calls]);
    while b.r.busy() {
        if b.pump().is_some() {
            b.now += 3 * S;
            b.end(silent());
        }
        b.now += S;
        assert!(b.now < 300 * S, "asked for ever");
    }
    let failed = (PersonalState::Failed, Some(words::SILENT.to_owned()));
    assert_eq!(b.states(), [failed.clone(), failed]);
}

fn no_card(why: NoSim) -> Result<Outcome, JobError> {
    Ok(Outcome::Personal(PersonalRead {
        found: Personal {
            contacts: Some(Vec::new()),
            ..Personal::default()
        },
        no_sim: Some(why),
        lost: 0,
    }))
}

/// The last job queued: whether it waits for the card.
fn waits_for_card(b: &Bench) -> bool {
    matches!(b.port.0.last(), Some(Job::ReadPersonal { wait: true, .. }))
}

/// A phone that answers and has not got to its SIM card: a list the card keeps a part of waits with the cable let go, what
/// needs no card goes on, and the list is read whole once the card is there.
#[test]
fn a_list_waits_for_the_card_while_the_phone_starts() {
    let mut b = Bench {
        card: true,
        ..Bench::default()
    };
    b.r.read(&[Contacts, Calls]);
    b.pump();
    b.end(up());
    b.pump();
    assert!(waits_for_card(&b));
    b.end(Ok(Outcome::CardNotReady));
    let starting = (PersonalState::Waiting, Some(words::STARTING.to_owned()));
    assert_eq!(b.states(), [starting.clone(), (PersonalState::Waiting, None)]);
    assert!(b.pump().is_some(), "the calls meanwhile");
    assert!(matches!(
        b.port.0.last(),
        Some(Job::ReadPersonal {
            list: fbus::personal::List::Calls,
            ..
        })
    ));
    b.end(found());
    assert_eq!(b.states(), [starting.clone(), (PersonalState::Ready, None)]);
    assert!(b.pump().is_none() && b.r.busy() && !b.r.wants(b.now), "a pause");
    b.now += 2 * S;
    let id = b.pump().expect("asked again");
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    assert!(
        b.r.view_changed().is_none(),
        "the same words until there is something to read"
    );
    b.say(Update::Counted { id, done: 0, total: 4 });
    assert_eq!(b.states()[0], (PersonalState::Reading, None));
    b.say(Update::Finished { id, result: found() });
    assert_eq!(
        b.r.take_found().last().map(|f| (f.list, f.no_sim)),
        Some((Contacts, None))
    );
    assert!(!b.r.busy());
}

/// A card the phone never gets to is waited for a while of the phone's own time, then the list is read without it and why is
/// said; with no card in the phone there is nothing to wait for.
#[test]
fn a_card_that_never_comes_is_said() {
    let mut b = Bench {
        card: true,
        ..Bench::default()
    };
    b.r.read(&[Contacts]);
    b.pump();
    b.end(up());
    let mut tries = 0;
    while b.r.busy() {
        if b.pump().is_some() {
            let ends = if waits_for_card(&b) {
                Ok(Outcome::CardNotReady)
            } else {
                no_card(NoSim::Out)
            };
            tries += 1;
            b.end(ends);
        }
        b.now += S;
        assert!(b.now < 60 * S, "waited for ever");
    }
    assert!(b.now > 25 * S && tries > 5, "{:?}, {tries} tries", b.now);
    let f = b.r.take_found();
    assert_eq!(
        f[0].no_sim,
        Some(NoSim::Unread),
        "a card is in, whatever the phone found"
    );
    for (card, why, said) in [
        (false, NoSim::Unread, NoSim::Out),
        (false, NoSim::NotGiven, NoSim::Out),
        (true, NoSim::NotGiven, NoSim::NotGiven),
        (true, NoSim::Pin, NoSim::Pin),
    ] {
        let mut b = Bench {
            card,
            ..Bench::default()
        };
        b.r.read(&[Messages]);
        b.pump();
        b.end(up());
        b.pump();
        assert_eq!(waits_for_card(&b), card);
        b.end(no_card(why));
        assert_eq!(b.r.take_found()[0].no_sim, Some(said));
        assert!(!b.r.busy());
    }
    // stopped while it waits, it is not asked again
    let mut b = Bench {
        card: true,
        ..Bench::default()
    };
    b.r.read(&[Contacts]);
    b.pump();
    b.end(up());
    b.pump();
    b.r.stop_reads();
    b.end(Ok(Outcome::CardNotReady));
    assert!(!b.r.busy());
    assert_eq!(b.states(), [(PersonalState::Stopped, None)]);
}

/// A list the phone refuses whole: asked for again while the phone starts, since it may not have got to it yet; from a
/// phone that has long been up it is the answer, as from the 1600, which gives its messages to no PC.
#[test]
fn a_list_a_starting_phone_refuses_is_asked_for_again() {
    let refuses = || Err(JobError::Fbus(fbus::Error::NotServed(String::from("no messages"))));
    // when the phone answers, and the list asked for
    let asked = |at: Duration| {
        let mut b = Bench {
            now: at,
            card: true,
            ..Bench::default()
        };
        b.r.read(&[Messages]);
        b.pump();
        b.end(up());
        b.pump();
        b.end(refuses());
        b
    };
    let failed = || (PersonalState::Failed, Some(words::SILENT.to_owned()));
    let mut b = asked(S);
    assert_eq!(b.states(), [(PersonalState::Waiting, Some(words::STARTING.to_owned()))]);
    assert!(b.pump().is_none() && b.r.busy(), "a pause");
    b.now += 2 * S;
    assert!(b.pump().is_some(), "asked again");
    b.end(found());
    assert_eq!(b.states(), [(PersonalState::Ready, None)]);
    let mut b = asked(10 * S);
    assert_eq!(b.states(), [failed()], "at once");
    assert!(!b.r.busy());
    // one that never gives it, asked as it starts
    let mut b = asked(S);
    while b.r.busy() {
        if b.pump().is_some() {
            b.end(refuses());
        }
        b.now += S;
        assert!(b.now < 60 * S, "asked for ever");
    }
    assert_eq!(b.states(), [failed()]);
}

#[test]
fn what_is_waited_for_is_said() {
    let mut b = Bench::default();
    b.r.read(&[Contacts]);
    assert!(b.r.pump(&mut b.port, b.now, Some(words::INSTALL), true).is_none());
    assert_eq!(b.states(), [(PersonalState::Waiting, Some(words::INSTALL.to_owned()))]);
    let id = b.pump().expect("the install is over");
    b.say(Update::Note {
        id,
        text: String::from("waiting: a PC tool (127.0.0.1:53012) has the FBUS cable; the job starts when it goes"),
    });
    assert_eq!(b.states(), [(PersonalState::Waiting, Some(words::TOOL.to_owned()))]);
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    assert_eq!(b.states(), [(PersonalState::Waiting, None)]);
}

#[test]
fn a_stop_ends_them() {
    let mut b = Bench::default();
    b.r.read(&[Contacts, Calls]);
    b.pump();
    b.end(up());
    let id = b.pump().expect("a list");
    assert_eq!(b.r.stop_reads(), Some(id), "the job to stop");
    // the job's end comes after, whole or not: what was stopped stays stopped
    b.end(found());
    let stopped = (PersonalState::Stopped, None);
    assert_eq!(b.states(), [stopped.clone(), stopped]);
    assert!(b.r.take_found().is_empty() && !b.r.busy());
}

/// A phone that goes back to a snapshot while its lists are read: they are begun anew, the one under way first. Where one
/// was read before it went back, the others fail, as the two would be from two times. One stopped stays stopped.
#[test]
fn a_snapshot_begins_them_anew() {
    let restored = || Err(JobError::Stopped(RESTORED.to_owned()));
    let mut b = Bench::default();
    b.r.read(&[Contacts, Calls]);
    b.pump();
    b.end(up());
    b.pump();
    b.end(restored());
    b.r.restored();
    let waits = (PersonalState::Waiting, None);
    assert_eq!(b.states(), [waits.clone(), waits]);
    // the phone is asked first whether it is there, as any new one
    b.pump();
    assert!(matches!(b.port.0.last(), Some(Job::Present)));
    b.end(up());
    for list in [fbus::personal::List::Contacts, fbus::personal::List::Calls] {
        b.pump().expect("a list");
        assert!(matches!(b.port.0.last(), Some(Job::ReadPersonal { list: l, .. }) if *l == list));
        b.end(found());
    }
    assert_eq!(b.r.take_found().len(), 2);
    assert!(!b.r.busy());

    b.r.read(&[Contacts, Calls]);
    b.pump();
    b.end(up());
    b.pump();
    b.end(found());
    b.pump();
    b.end(restored());
    b.r.restored();
    let back = (PersonalState::Failed, Some(words::RESTORED.to_owned()));
    assert_eq!(b.states(), [(PersonalState::Ready, None), back]);
    assert!(!b.r.busy());

    b.r.read(&[Contacts]);
    b.pump();
    b.end(up());
    b.pump();
    b.r.stop_reads();
    b.end(restored());
    b.r.restored();
    assert_eq!(b.states(), [(PersonalState::Stopped, None)]);
    assert!(!b.r.busy());
}

/// A PC with nothing to do hears of a snapshot with the first question after it: a list asked for then is read, a delete
/// is not done, nor a folder made.
#[test]
fn what_is_asked_for_after_a_snapshot() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    });
    let idle = <[Seen; LINKS]>::default();
    let mut back = idle.clone();
    back[FBUS].replugged = true;
    let _ = m.exchange(7200 * S, 100, &idle, true);
    m.read_personal(&[Contacts]);
    let x = m.exchange(5 * S, 200, &back, true);
    let v = m.personal_changed().expect("a row");
    assert_eq!(
        (v.rows[0].state, v.rows[0].why.as_deref()),
        (PersonalState::Waiting, None)
    );
    assert_eq!((x.want, m.busy()), (links(&[FBUS]), true), "it is asked");
    m.stop_personal();

    let mut r = Tasks::default();
    r.delete(vec![held("a.jpg", Some(1))], Vec::new());
    r.restored();
    let d = r.take_deleted().remove(0);
    assert_eq!((d.files, d.error.as_deref()), (0, Some(words::RESTORED)));
    assert!(!r.busy());
}

/// A snapshot loaded between two tries of a starting phone, whose time goes back with it: the list is asked for at once,
/// and does not wait for the moment of the next try, which may be hours off.
#[test]
fn a_snapshot_between_two_tries_ends_the_wait() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    });
    let idle = <[Seen; LINKS]>::default();
    let mut on = idle.clone();
    on[FBUS].held = true;
    m.read_personal(&[Contacts]);
    // nothing answers: the first try ends, and the cable is let go until the next
    let mut now = 7200 * S;
    let mut steps = 0;
    let _ = m.exchange(now, steps, &idle, true);
    loop {
        now += S;
        steps += 1;
        let x = m.exchange(now, steps, &on, true);
        if !x.want[0] {
            break;
        }
        assert!(steps < 60, "the try never ends");
    }
    let v = m.personal_changed().expect("a row");
    assert_eq!(v.rows[0].why.as_deref(), Some(words::STARTING));
    assert!(m.busy());
    let x = m.exchange(5 * S, steps + 1, &idle, true);
    let v = m.personal_changed().expect("it moved");
    assert_eq!(
        (v.rows[0].state, v.rows[0].why.as_deref()),
        (PersonalState::Waiting, None)
    );
    assert_eq!(x.want, links(&[FBUS]), "nothing waits for the old time");
}

fn held(name: &str, id: Option<u32>) -> FileHeld {
    FileHeld {
        id,
        folder: vec!["predefgallery".into(), "predefphotos".into()],
        name: name.into(),
        store_type: None,
        size: Some(4),
        time: None,
        crc: Some(1),
        app: None,
        card: false,
    }
}

/// Files are deleted between the lists, each by what it was, and what became of each is said once.
#[test]
fn files_are_deleted_and_what_became_of_each_is_said() {
    let mut b = Bench::default();
    b.r.read(&[Contacts]);
    b.pump();
    b.end(up());
    b.pump();
    b.r.delete(
        vec![
            held("a.jpg", Some(7)),
            held("b.jpg", None),
            held("c.jpg", Some(9)),
            FileHeld {
                folder: vec!["Music files".into()],
                card: true,
                ..held("e.mp3", None)
            },
        ],
        Vec::new(),
    );
    b.r.delete(vec![held("d.jpg", Some(8))], Vec::new());
    assert_eq!(
        b.r.take_deleted()[0].error.as_deref(),
        Some(deletes::BUSY),
        "one at a time"
    );
    assert_eq!(b.r.deleting_changed().map(|d| (d.done, d.of)), Some((0, 4)));
    b.end(found());
    let id = b.pump().expect("the delete");
    let Job::FsDelete(files) = &b.port.0[2] else {
        panic!("{:?}", b.port.0[2])
    };
    assert_eq!(files[0].at, At::Id(7));
    assert_eq!(files[1].at, At::Path("A:\\predefgallery\\predefphotos\\b.jpg".into()));
    // a file on the memory card by its path on the card's drive, from the card's top
    assert_eq!(files[3].at, At::Path("B:\\Music files\\e.mp3".into()));
    assert_eq!((files[0].size, files[0].crc), (Some(4), Some(1)));
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    b.say(Update::Counted { id, done: 1, total: 4 });
    assert_eq!(
        b.r.deleting_changed().map(|d| (d.done, d.of, d.why)),
        Some((1, 4, None))
    );
    let became = Deleted {
        files: vec![FileDone::Deleted, FileDone::Changed, FileDone::Gone, FileDone::Deleted],
    };
    b.say(Update::Finished {
        id,
        result: Ok(Outcome::Deleted(became)),
    });
    let d = b.r.take_deleted().remove(0);
    let left: Vec<_> = d.left_out.iter().map(|l| (l.name.as_str(), l.why.as_str())).collect();
    assert_eq!(
        (d.files, left, d.error),
        (2, vec![("b.jpg", deletes::CHANGED), ("c.jpg", deletes::GONE)], None)
    );
    assert!(!b.r.busy() && b.r.deleting_changed().is_none());
    assert!(
        !format!("{:?}", held("a.jpg", None)).contains("jpg"),
        "no name in a log"
    );
}

fn folder(path: &[&str], id: Option<u32>) -> FolderHeld {
    FolderHeld {
        id,
        path: path.iter().map(|f| String::from(*f)).collect(),
        words: path.join(" › "),
        card: false,
    }
}

/// A drive's top, and a folder in one that the phone came with and no menu of its names, are the phone's own: nothing of
/// such a delete is asked of it.
#[test]
fn a_folder_of_the_phone_s_own_is_not_asked_for() {
    let own = ["predefgallery", "predefthemeactive", "themes_setup2"];
    for path in [&[][..], &own[..2], &own[..]] {
        let mut b = Bench::default();
        b.r.delete(vec![held("a.jpg", None)], vec![folder(path, None)]);
        assert_eq!(b.r.take_deleted(), [FilesDeleted::ended(deletes::OWN)], "{path:?}");
        assert!(b.pump().is_none() && b.port.0.is_empty() && !b.r.busy(), "{path:?}");
    }
}

/// A folder goes after the files beside it, in a job of its own, with the files and the folders that were listed in it.
#[test]
fn a_folder_is_deleted_with_all_that_was_listed_in_it() {
    let trip = ["predefgallery", "predefphotos", "Trip"];
    let day = ["predefgallery", "predefphotos", "Trip", "Day 2"];
    let within = |path: &[&str], name: &str, id| FileHeld {
        folder: folder(path, None).path,
        ..held(name, id)
    };
    for ids in [true, false] {
        let id = |n: u32| ids.then_some(n);
        let files = vec![
            within(&day, "lake.jpg", id(12)),
            held("a.jpg", id(7)),
            within(&trip, "hill.jpg", id(11)),
        ];
        // in any order
        let folders = vec![folder(&day, id(21)), folder(&trip, id(20))];
        let mut b = Bench::default();
        b.r.delete(files, folders);
        assert_eq!(b.r.deleting_changed().map(|d| (d.done, d.of)), Some((0, 5)));
        b.pump();
        b.end(up());
        b.pump().expect("the file beside them");
        let of = |b: &Bench| match b.port.0.last() {
            Some(Job::FsDelete(f)) => f.clone(),
            j => panic!("{j:?}"),
        };
        let one = of(&b);
        assert_eq!((one.len(), one[0].name.as_str()), (1, "a.jpg"));
        let became = |d: FileDone| Ok(Outcome::Deleted(Deleted { files: vec![d] }));
        b.end(became(FileDone::Deleted));
        let job = b.pump().expect("the folder");
        let whole = of(&b);
        assert_eq!(
            (whole.len(), whole[0].name.as_str(), whole[0].store_type),
            (1, "Trip", Some(FOLDER))
        );
        let at = |n: u32, path: &str| {
            if ids {
                At::Id(n)
            } else {
                At::Path(format!("A:\\predefgallery\\predefphotos\\{path}"))
            }
        };
        assert_eq!(whole[0].at, at(20, "Trip"));
        let holds: Vec<_> = whole[0].holds.iter().map(|f| (f.at.clone(), f.store_type)).collect();
        assert_eq!(
            holds,
            [(at(11, "Trip\\hill.jpg"), None), (at(21, "Trip\\Day 2"), Some(FOLDER))]
        );
        assert_eq!(whole[0].holds[1].holds[0].at, at(12, "Trip\\Day 2\\lake.jpg"));
        // a folder that was begun is done with first
        b.say(Update::Started {
            id: job,
            what: String::new(),
        });
        assert_eq!(b.r.stop_delete(), None);
        b.end(became(FileDone::Deleted));
        let d = b.r.take_deleted().remove(0);
        assert_eq!((d.files, d.folders, d.left_out, d.error), (3, 2, Vec::new(), None));
        for (done, why) in [
            (FileDone::Changed, deletes::FOLDER_CHANGED),
            (FileDone::Gone, deletes::GONE),
            (FileDone::Refused(0x11), deletes::REFUSED),
            (FileDone::Part(0x11), deletes::PART),
        ] {
            let mut b = Bench::default();
            b.r.delete(Vec::new(), vec![folder(&trip, id(20))]);
            b.pump();
            b.end(up());
            b.pump().expect("the folder");
            b.end(became(done));
            let d = b.r.take_deleted().remove(0);
            assert_eq!((d.files, d.folders), (0, 0));
            assert_eq!((d.left_out[0].name.as_str(), d.left_out[0].why.as_str()), ("Trip", why));
        }
    }
}

/// A folder is made between the lists, and what became of it is said once.
#[test]
fn a_folder_is_made_and_what_became_of_it_is_said() {
    let into = || folder(&["predefgallery", "predefphotos"], None);
    let made = |d: FolderDone| Ok(Outcome::FolderMade(d));
    for (end, want) in [
        (made(FolderDone::Made), None),
        (
            made(FolderDone::Taken),
            Some("There is a file or folder named Trip already."),
        ),
        (made(FolderDone::Gone), Some(deletes::INTO_GONE)),
        (made(FolderDone::Refused(8)), Some(deletes::NOT_MADE)),
        (Err(JobError::Stopped(RESTORED.into())), Some(words::RESTORED)),
    ] {
        let mut b = Bench::default();
        b.r.read(&[Contacts]);
        b.r.make(into(), "Trip".into());
        b.pump();
        b.end(up());
        b.pump();
        b.end(found());
        b.pump().expect("the folder");
        let Some(Job::FsMakeFolder { into, name }) = b.port.0.last() else {
            panic!("{:?}", b.port.0.last())
        };
        assert_eq!(into.at, At::Path("A:\\predefgallery\\predefphotos".into()));
        assert_eq!((into.name.as_str(), name.as_str()), ("predefphotos", "Trip"));
        b.end(end);
        let m = b.r.take_made().remove(0);
        assert_eq!(m.error.as_deref(), want);
        assert_eq!(m.path.is_some(), want.is_none());
        assert!(!b.r.busy());
    }
    let mut b = Bench::default();
    for name in ["", "..", "a\\b", "a/b"] {
        b.r.make(into(), name.into());
        assert_eq!(b.r.take_made()[0].error.as_deref(), Some(deletes::NOT_THERE));
        assert!(!b.r.busy());
    }
}

/// An app's folder `id` with two files in it.
fn app(name: &str, id: u32) -> FileHeld {
    FileHeld {
        crc: None,
        size: None,
        app: Some(AppHeld {
            name: name.to_uppercase(),
            files: vec![held("a.jad", Some(id + 1)), held("a.jar", Some(id + 2))],
        }),
        ..held(name, Some(id))
    }
}

/// An app goes whole, in a job of its own between the files: a stop lets the one under way come to its end, and what was
/// done until then is said.
#[test]
fn an_app_is_deleted_whole_and_a_stop_waits_for_its_end() {
    let start = |b: &mut Bench| {
        b.r.delete(
            vec![
                held("a.jpg", Some(7)),
                held("b.jpg", Some(8)),
                app("golf", 20),
                app("chess", 30),
                held("c.jpg", Some(9)),
            ],
            Vec::new(),
        );
        b.pump();
        b.end(up());
        b.pump().expect("the first files")
    };
    let of = |b: &Bench| match b.port.0.last() {
        Some(Job::FsDelete(f)) => f.clone(),
        j => panic!("{j:?}"),
    };
    let became = |files: &[FileDone]| Ok(Outcome::Deleted(Deleted { files: files.to_vec() }));
    let begun = |id| Update::Started {
        id,
        what: String::new(),
    };
    let mut b = Bench::default();
    start(&mut b);
    assert_eq!(of(&b).len(), 2, "the files before the app");
    b.end(became(&[FileDone::Deleted, FileDone::Gone]));
    let id = b.pump().expect("the app");
    let golf = of(&b);
    assert_eq!((golf.len(), &golf[0].at), (1, &At::Id(20)));
    let inside: Vec<_> = golf[0].holds.iter().map(|f| (&f.at, f.parent, f.crc)).collect();
    assert_eq!(
        inside,
        [(&At::Id(21), Some(20), Some(1)), (&At::Id(22), Some(20), Some(1))]
    );
    b.say(begun(id));
    b.say(Update::Counted { id, done: 1, total: 1 });
    assert_eq!(b.r.deleting_changed().map(|d| (d.done, d.of)), Some((3, 5)));
    b.end(became(&[FileDone::Part(9)]));
    assert!(b.r.take_deleted().is_empty() && b.r.busy());
    b.pump().expect("the other app");
    b.end(became(&[FileDone::Deleted]));
    b.pump().expect("the last file");
    b.end(became(&[FileDone::Deleted]));
    let d = b.r.take_deleted().remove(0);
    let left: Vec<_> = d.left_out.iter().map(|l| (l.name.as_str(), l.why.as_str())).collect();
    assert_eq!(
        (d.files, left, d.error),
        (3, vec![("b.jpg", deletes::GONE), ("GOLF", deletes::PART)], None)
    );

    // stopped in the files before it; then inside an app, which is finished; then before it was begun
    let mut b = Bench::default();
    let id = start(&mut b);
    b.say(begun(id));
    assert_eq!(b.r.stop_delete(), Some(id));
    b.end(Err(JobError::Stopped("stopped by the person".into())));
    assert_eq!(b.r.take_deleted()[0].error.as_deref(), Some(deletes::STOPPED));
    start(&mut b);
    b.end(became(&[FileDone::Deleted, FileDone::Deleted]));
    let id = b.pump().expect("the app");
    b.say(begun(id));
    assert_eq!(b.r.stop_delete(), None, "it goes on");
    b.end(became(&[FileDone::Deleted]));
    let d = b.r.take_deleted().remove(0);
    assert_eq!((d.files, d.error.as_deref()), (3, Some(deletes::STOPPED)));
    assert!(!b.r.busy() && b.pump().is_none());
    start(&mut b);
    b.end(became(&[FileDone::Deleted, FileDone::Deleted]));
    let id = b.pump().expect("the app");
    assert_eq!(b.r.stop_delete(), Some(id), "another tool has the cable");
    b.end(Err(JobError::Stopped("stopped by the person".into())));
    let d = b.r.take_deleted().remove(0);
    assert_eq!((d.files, d.error.as_deref()), (2, Some(deletes::STOPPED)));
    // a phone that went back to a snapshot has them all again
    start(&mut b);
    b.end(became(&[FileDone::Deleted, FileDone::Deleted]));
    b.pump().expect("the app");
    b.end(Err(JobError::Stopped(RESTORED.into())));
    let d = b.r.take_deleted().remove(0);
    assert_eq!((d.files, d.error.as_deref()), (0, Some(words::RESTORED)));
    // the last one, and nothing is left to stop
    b.r.delete(vec![app("golf", 20)], Vec::new());
    b.pump();
    b.end(up());
    let id = b.pump().expect("the app");
    b.say(begun(id));
    assert_eq!(b.r.stop_delete(), None);
    b.end(became(&[FileDone::Deleted]));
    let d = b.r.take_deleted().remove(0);
    assert_eq!((d.files, d.error), (1, None));
    assert!(
        !format!("{:?}", app("golf", 20).app).contains("GOLF"),
        "no name in a log"
    );
}

/// Stopping one thing leaves the other: a delete stopped while it waits, or under way, and a delete behind stopped reads.
#[test]
fn a_delete_is_stopped_and_the_reads_go_on() {
    let mut b = Bench::default();
    b.r.read(&[Contacts]);
    b.r.delete(vec![held("a.jpg", Some(7))], Vec::new());
    assert!(b.r.stop_delete().is_none(), "it had not begun");
    assert_eq!(b.r.take_deleted()[0].error.as_deref(), Some(deletes::STOPPED));
    b.r.delete(vec![held("a.jpg", Some(7))], Vec::new());
    b.pump();
    assert!(b.r.stop_reads().is_none(), "the phone is still asked, for the delete");
    b.end(up());
    let id = b.pump().expect("the delete");
    assert_eq!(b.r.stop_delete(), Some(id));
    b.end(Err(JobError::Stopped("stopped by the person".into())));
    assert_eq!(b.r.take_deleted()[0].error.as_deref(), Some(deletes::STOPPED));
    // a phone that stops answering, and one that is no longer the one listed
    for (why, said) in [
        (JobError::Stopped(RESTORED.into()), words::RESTORED),
        (silence(), deletes::SILENT),
    ] {
        b.r.delete(vec![held("a.jpg", Some(7))], Vec::new());
        b.pump();
        b.end(up());
        b.pump();
        b.end(Err(why));
        assert_eq!(b.r.take_deleted()[0].error.as_deref(), Some(said));
        assert!(!b.r.busy());
    }
}

/// The phone is said to be starting while it is asked again whether it is there, never once it answered: a delete under
/// way on a phone that answered says nothing of it, however long the asking took.
#[test]
fn a_delete_on_a_phone_that_answered_is_not_said_to_wait_for_it() {
    let mut b = Bench::default();
    let card = FileHeld {
        folder: vec!["Music files".into()],
        card: true,
        ..held("a.mp3", None)
    };
    b.r.delete(vec![card], Vec::new());
    assert_eq!(b.r.deleting_changed().map(|d| d.why), Some(None));
    b.pump();
    b.end(silent());
    b.now += 2 * S;
    b.pump();
    let id = JobId(b.port.0.len() as u32);
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    assert_eq!(
        b.r.deleting_changed().map(|d| d.why),
        Some(Some(words::STARTING.to_owned())),
        "asked again: still starting"
    );
    b.say(Update::Finished { id, result: up() });
    b.now += S / 20;
    let id = b.pump().expect("the delete");
    assert!(matches!(b.port.0.last(), Some(Job::FsDelete(_))));
    b.say(Update::Started {
        id,
        what: String::new(),
    });
    assert_eq!(b.r.deleting_changed().map(|d| d.why), Some(None), "the phone answered");
    b.say(Update::Counted { id, done: 0, total: 1 });
    assert!(b.r.deleting_changed().is_none_or(|d| d.why.is_none()));
}

/// A phone's memory with one contact in it, whose record has the status `status`: 0xF4 is a live one's.
fn memory(status: u8) -> Vec<u8> {
    let mut b = b"\xF0\xF0\xFF\xF8\x00\x02PMMCAT".to_vec();
    b.resize(0x18, 0);
    b.extend_from_slice(&[0, 3, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&[status, 13, 0, 0xFF, 0, 33, 0, 0x49, 3, 0x12, 0x30]);
    b.resize(0x38, 0);
    b.extend_from_slice(b"\x01Ann\xFF");
    b.resize(0x49, 0);
    b.resize(0x4000, 0xFF);
    b
}

/// The contacts of a phone that a question for them can restart come from its memory, whoever has the cable, and the phone
/// is never asked for them; one that is writing them is looked at again.
#[test]
fn contacts_kept_in_memory_take_no_cable() {
    let (whole, half) = (memory(0xF4), memory(0xFC));
    let mut b = Bench {
        r: Tasks::new(true),
        card: true,
        ..Bench::default()
    };
    assert!(!b.r.wants_memory(b.now) && b.r.memory(&whole, b.now).is_none());
    b.r.read(&[Contacts, Calls, Contacts]);
    assert!(b.r.wants_memory(b.now) && b.r.busy());
    b.pump();
    assert_eq!(b.port.0, [Job::Present], "the calls are asked for");
    // the phone is writing
    b.now += S;
    assert_eq!(b.r.memory(&half, b.now), None);
    assert!(!b.r.wants_memory(b.now) && b.r.wants_memory(b.now + S));
    b.now += S;
    let said = b.r.memory(&whole, b.now).expect("a line for the log");
    assert!(said.contains(": 1,") && !said.contains("Ann"), "{said}");
    let f = b.r.take_found();
    assert_eq!(
        (f.len(), f[0].list, f[0].no_sim, f[0].lost),
        (1, Contacts, Some(NoSim::NotGiven), 0)
    );
    let all = f[0].found.contacts.as_ref().expect("contacts");
    assert_eq!(
        (all[0].name.as_str(), all[0].numbers[0].number.as_str()),
        ("Ann", "123")
    );
    let v = b.r.view_changed().expect("a row");
    let rows: Vec<_> = v.rows.iter().map(|r| (r.list, r.state, r.done)).collect();
    assert_eq!(
        rows,
        [(Contacts, PersonalState::Ready, 1), (Calls, PersonalState::Waiting, 0)]
    );
    // the calls end as they would, and no job was for the contacts
    b.end(up());
    b.pump();
    b.end(found());
    assert!(!b.r.busy() && b.pump().is_none());
    assert_eq!(b.port.0.len(), 2);

    // asked for again, they are read again: whatever was changed on the phone since is there
    b.r.read(&[Contacts]);
    assert!(b.r.wants_memory(b.now));
    assert!(b.r.memory(&whole, b.now).is_some());
}

/// What is no store of contacts is said after a while; a stop ends the wait at once, and a snapshot begins it anew.
#[test]
fn contacts_that_cannot_be_read_from_memory_are_said() {
    let half = memory(0xFC);
    let asked = || {
        let mut r = Tasks::new(true);
        r.read(&[Contacts]);
        assert!(r.memory(&half, S).is_none());
        r
    };
    let ended = |mut r: Tasks| {
        assert!(!r.busy() && !r.wants_memory(100 * S) && r.take_found().is_empty());
        let row = r.view_changed().expect("a row").rows.remove(0);
        (row.state, row.why)
    };
    let mut r = asked();
    assert!((2..21).all(|t| r.memory(&half, t * S).is_none()));
    assert!(r.memory(&half, 21 * S).is_some());
    assert_eq!(ended(r), (PersonalState::Failed, Some(words::UNREAD.to_owned())));
    let mut r = asked();
    assert_eq!(r.stop_reads(), None);
    assert!(r.memory(&half, 2 * S).is_none());
    assert_eq!(ended(r), (PersonalState::Stopped, None));
    let mut r = asked();
    r.restored();
    assert!(r.wants_memory(Duration::ZERO), "looked at at once");
    assert!(r.memory(&half, Duration::ZERO).is_none());
    assert!(r.memory(&memory(0xF4), S).is_some());
    let row = r.view_changed().expect("a row").rows.remove(0);
    assert_eq!((row.state, r.take_found().len()), (PersonalState::Ready, 1));
}

/// An install's item and a list take the cable in turn, and neither comes between the jobs of the other.
#[test]
fn installs_and_lists_take_turns() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    });
    let idle = <[Seen; LINKS]>::default();
    let _ = m.add(vec![
        ContentFile::new("One.gif", synth::gif()),
        ContentFile::new("Two.gif", synth::gif()),
    ]);
    m.read_personal(&[Contacts]);
    // the list was asked for while nothing was under way: it goes first, and no item begins
    let begun = |lines: &[String]| lines.iter().filter(|l| l.contains(": installing ")).count();
    let x = m.exchange(S, 100, &idle, true);
    assert_eq!((x.want, begun(&x.lines)), (links(&[FBUS]), 0));
    // stopped: the installs go on
    m.stop_personal();
    let x = m.exchange(2 * S, 200, &idle, true);
    assert_eq!(begun(&x.lines), 1, "{:?}", x.lines);
    m.read_personal(&[Contacts]);
    let _ = m.exchange(4 * S, 400, &idle, true);
    let v = m.personal_changed().expect("a row");
    assert_eq!(v.rows[0].why.as_deref(), Some(words::INSTALL));
    assert!(m.busy());
}

/// A card and a picture that go by infrared wait for the person to turn it on, and hold up neither a list nor an item that
/// go over the cable.
#[test]
fn what_waits_for_infrared_holds_nothing_up_on_the_cable() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    });
    let idle = <[Seen; LINKS]>::default();
    let card = |n: &str| ContentFile::new(&format!("{n}.vcf"), synth::vcard(n, "Example", "+15550123"));
    let _ = m.add(vec![card("Ada"), card("Bob")]);
    let x = m.exchange(S, 100, &idle, true);
    assert_eq!(x.want, links(&[IRDA]), "the card goes by infrared");
    m.read_personal(&[Contacts]);
    let x = m.exchange(2 * S, 200, &idle, true);
    assert_eq!(
        x.want,
        links(&[FBUS, IRDA]),
        "the phone is asked over the cable at once"
    );
    let v = m.personal_changed().expect("a row");
    assert_eq!(v.rows[0].why, None, "nothing is in its way");
    m.stop_personal();
    let _ = m.add(vec![ContentFile::new("One.gif", synth::gif())]);
    let x = m.exchange(3 * S, 300, &idle, true);
    let begun: Vec<_> = x.lines.iter().filter(|l| l.contains(": installing ")).collect();
    assert!(matches!(begun.as_slice(), [l] if l.contains("One")), "{begun:?}");
    let waiting = |v: &ngfxe_app_model::content::ContentView| {
        let w = |s: &Stage| matches!(s, Stage::WaitingLink { .. });
        v.items.iter().map(|i| w(&i.stage)).collect::<Vec<_>>()
    };
    assert_eq!(
        waiting(&m.view()),
        [true, false, true],
        "one on each link, the second card behind the first"
    );
}

/// An item for a phone that is still starting asks with the cable let go between, says what it waits for, and so does a list
/// behind it; a phone that never answers ends it.
#[test]
fn an_item_lets_the_cable_go_while_the_phone_starts() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    });
    let idle = <[Seen; LINKS]>::default();
    let mut on = idle.clone();
    on[FBUS].held = true;
    let _ = m.add(vec![ContentFile::new("One.gif", synth::gif())]);
    let (mut now, mut steps) = (S, 100);
    let mut x = m.exchange(now, steps, &idle, true);
    m.read_personal(&[Contacts]);
    let (mut held, mut free) = (0, 0);
    while now < 100 * S {
        now += S / 4;
        steps += 100;
        x = m.exchange(now, steps, if x.want[0] { &on } else { &idle }, true);
        *(if x.want[0] { &mut held } else { &mut free }) += 1;
    }
    assert!(free * 3 > held, "held {held}, free {free} quarters of a second");
    assert!(
        matches!(&m.view().items[0].stage, Stage::WaitingLink { words, .. } if words == "the phone is still starting"),
        "{:?}",
        m.view().items[0].stage
    );
    let v = m.personal_changed().expect("a row");
    assert_eq!(
        v.rows[0].why.as_deref(),
        Some(words::STARTING),
        "no install has the cable"
    );
    while !matches!(m.view().items[0].stage, Stage::Refused { .. }) {
        now += S / 4;
        steps += 100;
        x = m.exchange(now, steps, if x.want[0] { &on } else { &idle }, true);
        assert!(now < 140 * S, "asked for ever");
    }
    // a snapshot between two questions ends it too
    let _ = m.add(vec![ContentFile::new("Two.gif", synth::gif())]);
    m.stop_personal();
    let mut asked = false;
    loop {
        now += S / 4;
        x = m.exchange(now, steps, if x.want[0] { &on } else { &idle }, true);
        asked |= x.want[0];
        if asked && !x.want[0] {
            break;
        }
    }
    let _ = m.exchange(S, steps, &idle, true);
    let _ = m.exchange(2 * S, steps, &idle, true);
    assert!(
        matches!(m.view().items[1].stage, Stage::Refused { .. }),
        "{:?}",
        m.view().items[1].stage
    );
}

/// With the USB cable in the connector it shares with the FBUS cable, the same jobs go over USB: a read and an install wait
/// for a phone that is still starting, a stopped one lets the cable go, and with the plug out all is on the FBUS cable
/// again.
#[test]
fn with_the_usb_cable_in_the_jobs_go_over_usb() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA, USB]),
        memory: false,
    });
    let mut plugged = <[Seen; LINKS]>::default();
    plugged[USB].live = true;
    let mut held = plugged.clone();
    held[USB].held = true;
    m.read_personal(&[Contacts]);
    let (mut now, mut steps) = (S, 100);
    let mut x = m.exchange(now, steps, &plugged, true);
    let mut on_usb = false;
    while now < 40 * S {
        now += S / 4;
        steps += 100;
        x = m.exchange(now, steps, if x.want[USB] { &held } else { &plugged }, true);
        assert!(!x.want[FBUS], "nothing is asked where no cable fits");
        on_usb |= x.want[USB];
    }
    assert!(on_usb);
    let v = m.personal_changed().expect("a row");
    assert_eq!(v.rows[0].why.as_deref(), Some(words::STARTING), "asked again and again");
    // stopped while a try is under way
    while !x.want[USB] {
        now += S / 4;
        x = m.exchange(now, steps, &plugged, true);
    }
    m.stop_personal();
    let x = m.exchange(now + S / 4, steps, &held, true);
    assert_eq!((x.want, m.busy()), (links(&[]), false));

    // an install, the same way
    let _ = m.add(vec![ContentFile::new("One.gif", synth::gif())]);
    now += S;
    let mut x = m.exchange(now, steps, &plugged, true);
    assert_eq!(x.want, links(&[USB]));
    while x.want[USB] {
        now += S / 4;
        x = m.exchange(now, steps, &held, true);
    }
    assert!(
        matches!(&m.view().items[0].stage, Stage::WaitingLink { words, .. } if words == "the phone is still starting"),
        "{:?}",
        m.view().items[0].stage
    );
    // the plug is out
    let mut out = plugged;
    out[FBUS].live = true;
    let mut x = m.exchange(now, steps, &out, true);
    while !x.want[FBUS] {
        now += S / 4;
        x = m.exchange(now, steps, &out, true);
        assert!(!x.want[USB] && now < 80 * S);
    }
}
