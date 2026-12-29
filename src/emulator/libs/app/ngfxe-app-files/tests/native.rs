// SPDX-License-Identifier: MPL-2.0

//! A batch on a person's disk, and the files helper over a pair of pipes.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a test: its files, its clock, its threads"
)]

mod support;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use ngfxe_app_files::PhoneTime;
use ngfxe_app_files::native::disk::{Meanwhile, To, save, write_new};
use ngfxe_app_files::native::wire::{self, Answer, Ask, Flash, What};
use ngfxe_app_files::reader::{Head, QUIET_US, Reader};
use ngfxe_app_files::{About, Batch, Chosen};
use ngfxe_app_proto::protocol::{FileGroup, FilesSaved, FilesSource, FilesState};
use ngfxe_testkit::scratch::TempDir;
use support::{block_of_page, die, file, gif, jpeg};

/// A save nobody stops, of a phone at rest.
struct Still(Reader);

impl Meanwhile for Still {
    fn reader(&self) -> &Reader {
        &self.0
    }
    fn go_on(&mut self, _: &Batch) -> bool {
        true
    }
    fn flash(&mut self, _: Instant) -> bool {
        false
    }
}

fn still(d: Vec<u8>) -> Still {
    let mut r = Reader::new("k");
    r.flash(
        Head {
            whole: true,
            followed: true,
            ..Head::default()
        },
        d,
    );
    Still(r)
}

fn about() -> About {
    About {
        name: "My 6220".into(),
        model: "Nokia 6220 (RH-20)".into(),
        firmware: "V 06.34".into(),
        today: "2026-12-07".into(),
    }
}

fn saved(m: &mut Still, ids: &[String], to: &To, elsewhere: bool) -> FilesSaved {
    let mut b = Batch::save(&m.0, "k", ids, None, &about());
    save(&mut b, to, elsewhere, m).expect("saved")
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("the folder")
        .map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn the_same_photo_saved_twice_is_two_files() {
    let dir = TempDir::new("files-twice").expect("a scratch folder");
    let mut m = still(die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]));
    let ids = vec![m.0.rows()[0].id.clone()];
    let to = To::File(dir.path().join("Image001.jpg"));
    let a = saved(&mut m, &ids, &to, false);
    let b = saved(&mut m, &ids, &to, false);
    assert_eq!((a.name.as_str(), b.name.as_str()), ("Image001.jpg", "Image001 (2).jpg"));
    assert_eq!((a.files, b.files), (1, 1));
    assert_eq!(names(dir.path()), ["Image001 (2).jpg", "Image001.jpg"]);
    for n in names(dir.path()) {
        assert_eq!(std::fs::read(dir.path().join(n)).expect("the file"), jpeg(1));
    }
}

#[test]
fn a_batch_of_awkward_names_is_as_many_files_none_a_device() {
    let scratch = TempDir::new("files-names").expect("a scratch folder");
    let dir = scratch.path().join("in");
    std::fs::create_dir(&dir).expect("a folder");
    let mut m = still(die(&[
        file("Gallery/Images", "COM\u{B9}.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "con .jpg", 0x20001, &jpeg(2)),
        file("Gallery/Images", "a.jpg", 0x20001, &jpeg(3)),
        file("Gallery/Images", "A.JPG", 0x20001, &jpeg(4)),
        file("Gallery/Images", "..\\..\\up.jpg", 0x20001, &jpeg(5)),
    ]));
    // one of their names is taken already
    std::fs::write(dir.join("a.jpg"), b"mine").expect("a file there");
    let ids: Vec<String> = m.0.rows().iter().map(|r| r.id.clone()).collect();
    let s = saved(&mut m, &ids, &To::Folder(dir.clone()), false);
    assert_eq!((s.files, s.left_out.len()), (5, 0));
    let n = names(&dir);
    assert_eq!(n.len(), 6, "{n:?}");
    assert!(n.iter().all(|n| !ngfxe_media::names::reserved(n)), "{n:?}");
    assert_eq!(std::fs::read(dir.join("a.jpg")).expect("the file there"), b"mine");
    assert_eq!(names(scratch.path()), ["in"], "nothing beside the folder chosen");
}

/// Everything of `groups`.
fn chosen(groups: &[FileGroup]) -> Chosen {
    Chosen {
        groups: groups.to_vec(),
        prebuilt: true,
        ..Chosen::default()
    }
}

#[test]
fn an_export_is_a_new_folder_or_a_zip_in_the_phones_folders() {
    let dir = TempDir::new("files-export").expect("a scratch folder");
    let mut m = still(die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Graphics", "Dot.gif", 0x20005, &gif()),
    ]));
    let all = chosen(&[FileGroup::Photos, FileGroup::Pictures]);
    let mut export = |to: To| {
        let mut b = Batch::export(&m.0, "k", &all, &about());
        save(&mut b, &to, false, &mut m).expect("exported")
    };
    let a = export(To::NewFolder(dir.path().to_owned()));
    let b = export(To::NewFolder(dir.path().to_owned()));
    let z = export(To::Zip(dir.path().join("all.zip")));
    assert_eq!(
        (a.name.as_str(), b.name.as_str(), z.name.as_str()),
        ("6220 export 2026-12-07", "6220 export 2026-12-07 (2)", "all.zip")
    );
    assert_eq!((a.files, z.files), (2, 2));
    let at = dir.path().join(&a.name);
    assert_eq!(names(&at), ["Gallery", "README.txt"]);
    assert_eq!(
        std::fs::read(at.join("Gallery/Images/Image001.jpg")).expect("the photo"),
        jpeg(1)
    );
    let zip = std::fs::read(dir.path().join("all.zip")).expect("the zip");
    let rules = ngfxe_zip::Rules {
        limits: ngfxe_zip::Limits {
            entries: 10,
            entry: 1 << 20,
            total: 1 << 20,
            ratio: 100,
        },
        names: ngfxe_zip::Names::Strict,
        form: ngfxe_zip::Form::Exact,
    };
    let members = ngfxe_zip::members(&zip, &rules).expect("a whole archive");
    let got: Vec<&str> = members.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        got,
        ["Gallery/Graphics/Dot.gif", "Gallery/Images/Image001.jpg", "README.txt"]
    );
    assert_eq!(members[1].1, jpeg(1));
}

/// A zip is under its own name once it is whole, and there is none when its save was stopped.
#[test]
fn a_zip_being_written_has_no_name_of_its_own() {
    struct Looks<'d>(Still, &'d Path, Vec<Vec<String>>, bool);
    impl Meanwhile for Looks<'_> {
        fn reader(&self) -> &Reader {
            &self.0.0
        }
        fn go_on(&mut self, _: &Batch) -> bool {
            self.2.push(names(self.1));
            self.3
        }
        fn flash(&mut self, _: Instant) -> bool {
            false
        }
    }
    let dir = TempDir::new("files-zip-name").expect("a scratch folder");
    let to = To::Zip(dir.path().join("all.zip"));
    let photos = chosen(&[FileGroup::Photos]);
    for goes_on in [false, true] {
        let one = still(die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]));
        let mut m = Looks(one, dir.path(), Vec::new(), goes_on);
        let mut b = Batch::export(&m.0.0, "k", &photos, &about());
        let s = save(&mut b, &to, false, &mut m).expect("no error");
        assert_eq!(s.cancelled, !goes_on);
        let during = &m.2[0];
        assert!(during.len() == 1 && during[0] != "all.zip", "{during:?}");
        let after = names(dir.path());
        assert_eq!(
            after,
            if goes_on {
                vec!["all.zip".to_owned()]
            } else {
                Vec::new()
            }
        );
    }
}

#[test]
fn a_file_keeps_the_date_the_phone_gave_it() {
    let dir = TempDir::new("files-date").expect("a scratch folder");
    let t = PhoneTime {
        year: 2004,
        month: 12,
        day: 7,
        hour: 18,
        minute: 3,
        second: 8,
    };
    let p = write_new(&dir.path().join("a.jpg"), b"x", Some(&t)).expect("written");
    let at = std::fs::metadata(p).expect("its facts").modified().expect("a date");
    assert_eq!(Some(at), ngfxe_host::local::instant((2004, 12, 7, 18, 3, 8)));
}

#[cfg(windows)]
#[test]
fn a_file_from_someone_elses_phone_is_marked_as_from_the_internet() {
    let dir = TempDir::new("files-mark").expect("a scratch folder");
    let mut m = still(die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]));
    let ids = vec![m.0.rows()[0].id.clone()];
    let mut zone = |name: &str, elsewhere| {
        let p = dir.path().join(name);
        let _ = saved(&mut m, &ids, &To::File(p.clone()), elsewhere);
        std::fs::read_to_string(format!("{}:Zone.Identifier", p.display())).ok()
    };
    assert_eq!(zone("mine.jpg", false), None);
    assert!(zone("theirs.jpg", true).is_some_and(|z| z.contains("ZoneId=3")));
}

#[test]
fn a_folder_that_is_none_refuses_in_words() {
    let dir = TempDir::new("files-none").expect("a scratch folder");
    let mut m = still(die(&[file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1))]));
    let ids = vec![m.0.rows()[0].id.clone()];
    std::fs::write(dir.path().join("file"), b"x").expect("a file");
    let s = saved(&mut m, &ids, &To::File(dir.path().join("gone/a.jpg")), false);
    assert_eq!((s.files, s.left_out.len()), (0, 1));
    assert_eq!(s.left_out[0].why, "the folder is gone");
    let mut b = Batch::save(&m.0, "k", &ids, None, &about());
    let why = save(&mut b, &To::Folder(dir.path().join("file")), false, &mut m).expect_err("no folder");
    assert!(why.starts_with("Nothing saved: "), "{why}");
}

/// One end of a pipe made of a channel.
struct Pipe(Receiver<Vec<u8>>, Vec<u8>);

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.1.is_empty() {
            match self.0.recv() {
                Ok(b) => self.1 = b,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.1.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

struct Into(Sender<Vec<u8>>);

impl Write for Into {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.send(b.to_vec()).map_err(std::io::Error::other)?;
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A helper on a thread, and the app's ends of its pipes.
struct App {
    to: Option<Into>,
    from: Pipe,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl App {
    fn start() -> App {
        let (to, input) = channel();
        let (output, from) = channel();
        let thread = std::thread::spawn(move || {
            ngfxe_app_files::native::helper::run(Pipe(input, Vec::new()), Into(output));
        });
        let mut a = App {
            to: Some(Into(to)),
            from: Pipe(from, Vec::new()),
            thread: Some(thread),
        };
        a.ask(
            &Ask::Start {
                key: "k".into(),
                name: "My 6220".into(),
                model: "Nokia 6220 (RH-20)".into(),
                firmware: "V 06.34".into(),
                card_drive: None,
                elsewhere: false,
            },
            &[],
        );
        a
    }

    fn ask(&mut self, a: &Ask, bytes: &[u8]) {
        wire::write(self.to.as_mut().expect("the pipe"), a, &[bytes]).expect("sent");
    }

    /// The answers up to the first `f` takes, that one's value.
    fn until<T>(&mut self, f: impl Fn(&Answer, &[u8]) -> Option<T>) -> T {
        loop {
            let (a, b) = wire::read::<Answer>(&mut self.from)
                .expect("a frame")
                .expect("an answer");
            if let Some(t) = f(&a, &b) {
                return t;
            }
        }
    }

    fn end(mut self) {
        self.to = None;
        self.thread
            .take()
            .expect("its thread")
            .join()
            .expect("ended with its input");
    }
}

#[test]
fn the_helper_lists_reads_and_saves_and_ends_with_its_input() {
    let dir = TempDir::new("files-helper").expect("a scratch folder");
    let image = dir.path().join("final.nor");
    std::fs::write(&image, die(&[file("Gallery/Graphics", "Dot.gif", 0x20005, &gif())])).expect("an image");
    let mut a = App::start();
    a.ask(
        &Ask::Image {
            path: image.clone(),
            factory: true,
        },
        &[],
    );
    let tsv = a.until(|a, _| match a {
        Answer::Prebuilt { tsv } => Some(tsv.clone()),
        _ => None,
    });
    assert!(tsv.contains("Dot.gif"), "{tsv}");
    a.ask(
        &Ask::Still {
            path: image,
            source: FilesSource::Image,
            at: None,
        },
        &[],
    );
    let v = a.until(|a, _| match a {
        Answer::View(v) if v.state == FilesState::Ready => Some(v.clone()),
        _ => None,
    });
    assert!(v.prebuilt && v.files.len() == 1);
    let id = v.files[0].view.id.clone();
    a.ask(
        &Ask::Bytes {
            id: 7,
            file: id.clone(),
            max: None,
            picture: false,
        },
        &[],
    );
    let got = a.until(|a, b| matches!(a, Answer::Bytes { id: 7, .. }).then(|| b.to_vec()));
    assert_eq!(got, gif());
    // its picture: a frame of one pixel, after its facts
    let picture = |file: &str| Ask::Bytes {
        id: 10,
        file: file.to_owned(),
        max: None,
        picture: true,
    };
    a.ask(&picture(&id), &[]);
    let got = a.until(|a, b| matches!(a, Answer::Bytes { id: 10, .. }).then(|| b.to_vec()));
    assert_eq!((got.len(), &got[..8]), (6 * 4 + 4, &[1, 0, 0, 0, 1, 0, 0, 0][..]));
    a.ask(&picture("no such file"), &[]);
    let why = a.until(|a, _| match a {
        Answer::Refused { id: 10, why } => Some(why.clone()),
        _ => None,
    });
    assert_eq!(why, "This file is no longer on the phone as it was listed");
    let what = What::Files(vec![id], None);
    a.ask(
        &Ask::Plan {
            id: 8,
            what: what.clone(),
        },
        &[],
    );
    let (name, one) = a.until(|a, _| match a {
        Answer::Planned { id: 8, name, one } => Some((name.clone(), *one)),
        _ => None,
    });
    assert_eq!((name.as_str(), one), ("Dot.gif", true));
    let to = To::File(dir.path().join(&name));
    a.ask(&Ask::Save { id: 9, what, to }, &[]);
    let s = a.until(|a, _| match a {
        Answer::Saved { id: 9, saved } => Some(saved.clone()),
        _ => None,
    });
    assert_eq!((s.files, s.name.as_str()), (1, "Dot.gif"));
    a.end();
}

#[test]
fn the_helper_waits_for_a_file_the_phone_is_writing_and_stops_when_told() {
    let dir = TempDir::new("files-wait").expect("a scratch folder");
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image002.jpg", 0x20001, &jpeg(2)).on_page(1),
    ]);
    let mut a = App::start();
    let flash = |whole, guest_us, changed: Vec<(u32, u64)>| {
        Ask::Flash(Flash {
            whole,
            running: true,
            followed: true,
            guest_us,
            changed,
            ..Flash::default()
        })
    };
    a.ask(&flash(true, 0, vec![(block_of_page(1), 0)]), &d);
    let v = a.until(|a, _| match a {
        Answer::View(v) if v.state == FilesState::Ready => Some(v.clone()),
        _ => None,
    });
    let ids: Vec<String> = v.files.iter().map(|f| f.view.id.clone()).collect();
    let ask = |id| Ask::Save {
        id,
        what: What::Files(ids.clone(), None),
        to: To::Folder(dir.path().to_owned()),
    };
    let waiting = |a: &Answer, _: &[u8]| match a {
        Answer::Saving { saving, .. } if !saving.waiting.is_empty() => Some(saving.waiting.clone()),
        _ => None,
    };
    let over = |a: &Answer, _: &[u8]| match a {
        Answer::Saved { saved, .. } => Some(saved.clone()),
        _ => None,
    };
    a.ask(&ask(1), &[]);
    assert_eq!(a.until(waiting), ["Image002.jpg"]);
    // another asked meanwhile is refused, and the first goes on
    a.ask(&ask(2), &[]);
    let why = a.until(|a, _| match a {
        Answer::Refused { id: 2, why } => Some(why.clone()),
        _ => None,
    });
    assert!(why.contains("under way"), "{why}");
    a.ask(&Ask::Cancel, &[]);
    let s = a.until(over);
    assert!(s.cancelled && s.files == 1, "{s:?}");
    // and once it settles it is taken
    a.ask(&ask(3), &[]);
    let _ = a.until(waiting);
    a.ask(&flash(false, QUIET_US, Vec::new()), &[]);
    let s = a.until(over);
    assert!(!s.cancelled && s.files == 2 && s.left_out.is_empty(), "{s:?}");
    a.end();
}

/// The helper's answers to a save, and the app that hears them: as the notice comes that the save waits, it hands over
/// the flash it has for the pipe, and the notice's write ends once the helper has that.
struct HandsOver {
    answer: Vec<u8>,
    flash: Option<(SyncSender<Vec<u8>>, Vec<u8>)>,
    saved: Sender<FilesSaved>,
}

impl Write for HandsOver {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.answer.extend(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        let answer = std::mem::take(&mut self.answer);
        match wire::read::<Answer>(&mut &answer[..])? {
            Some((Answer::Saving { saving, .. }, _)) if !saving.waiting.is_empty() => {
                if let Some((asks, f)) = self.flash.take() {
                    // the pipe holds nothing, so the empty piece is taken when the helper asks for what follows the flash
                    for piece in [f, Vec::new()] {
                        asks.send(piece).map_err(std::io::Error::other)?;
                    }
                }
            }
            Some((Answer::Saved { saved, .. }, _)) => {
                self.flash = None;
                self.saved.send(*saved).map_err(std::io::Error::other)?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// The flash that shows a file settled may come in the very moment the app hears that the save waits for it: it is the
/// one waited for, and a phone paused until then runs again with it.
#[test]
fn a_flash_that_comes_as_a_save_begins_to_wait_is_the_one_it_waits_for() {
    let d = die(&[
        file("Gallery/Images", "Image001.jpg", 0x20001, &jpeg(1)),
        file("Gallery/Images", "Image002.jpg", 0x20001, &jpeg(2)).on_page(1),
    ]);
    let frame = |a: &Ask, bytes: &[u8]| {
        let mut f = Vec::new();
        wire::write(&mut f, a, &[bytes]).expect("a frame");
        f
    };
    let flash = |whole, paused, guest_us, changed: Vec<(u32, u64)>| {
        Ask::Flash(Flash {
            whole,
            running: true,
            paused,
            followed: true,
            guest_us,
            changed,
            ..Flash::default()
        })
    };
    for paused in [false, true] {
        let dir = TempDir::new("files-as-it-waits").expect("a scratch folder");
        let (asks, input) = sync_channel(0);
        let (saved, end) = channel();
        let out = HandsOver {
            answer: Vec::new(),
            flash: Some((asks.clone(), frame(&flash(false, false, QUIET_US, Vec::new()), &[]))),
            saved,
        };
        let helper = std::thread::spawn(move || {
            ngfxe_app_files::native::helper::run(Pipe(input, Vec::new()), out);
        });
        let save = Ask::Save {
            id: 1,
            what: What::Everything(chosen(&[FileGroup::Photos])),
            to: To::NewFolder(dir.path().to_owned()),
        };
        for f in [
            frame(&flash(true, paused, 0, vec![(block_of_page(1), 0)]), &d),
            frame(&save, &[]),
        ] {
            asks.send(f).expect("asked");
        }
        let s = end.recv().expect("saved");
        assert!(s.files == 2 && s.left_out.is_empty(), "paused {paused}: {s:?}");
        drop(asks);
        helper.join().expect("ended with its input");
    }
}

#[test]
fn a_frame_that_is_none_ends_the_helper() {
    let mut a = App::start();
    let w = a.to.as_mut().expect("the pipe");
    w.write_all(&[0xFF; 64]).expect("sent");
    let t = a.thread.take().expect("its thread");
    let begun = Instant::now();
    while !t.is_finished() && begun.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(t.is_finished());
}

/// A NAND's file beside its phone's NOR is read after it; a flash image alone, and a NAND asked for by its own name, are
/// what they are. Of a DiskOnChip there, the drive on it is read, by its own name too.
#[test]
fn a_nand_beside_its_nor_is_read_after_it() {
    use ngfxe_app_files::native::read_flash;
    use ngfxe_card::disk::{Disk, FLOOR};
    use ngfxe_card::volumes::UNIT;
    let t = TempDir::new("nand-beside").unwrap();
    let nor = t.path().join("upp.nor");
    std::fs::write(&nor, [1; 10]).unwrap();
    let read = |p: &Path| read_flash(p).map(|f| (f.nor().to_vec(), f.bytes));
    assert_eq!(read(&nor), Ok((vec![1; 10], vec![1; 10])));
    let nand = t.path().join("upp.nand");
    std::fs::write(&nand, [2; 6]).unwrap();
    assert_eq!(read(&nor), Ok((vec![1; 10], [vec![1; 10], vec![2; 6]].concat())));
    assert_eq!(read(&nand), Ok((vec![2; 6], vec![2; 6])));
    // a chip nothing was laid on yet: its drive is still to be made
    std::fs::write(&nand, Disk::erased(FLOOR).unwrap().to_file()).unwrap();
    assert_eq!(read(&nor), Ok((vec![1; 10], vec![0xFF; UNIT])));
    assert_eq!(read(&nand), Ok((Vec::new(), vec![0xFF; UNIT])));
    std::fs::write(&nand, &Disk::erased(FLOOR).unwrap().to_file()[..20]).unwrap();
    assert!(read(&nor).is_err(), "a chip's file that was cut short");
    assert!(read_flash(&t.path().join("none.nor")).is_err());
}

/// A stopped phone's SIM card is the file beside its memory; with none there the phone has none in.
#[test]
fn the_helper_reads_a_stopped_phone_s_sim_card() {
    use ngfxe_testkit::synth::{lffs::Drive, series60, sim, wd2};
    let dir = TempDir::new("files-sim").expect("a scratch folder");
    let (nor, card) = (dir.path().join("upp.nor"), dir.path().join("upp.sim"));
    let mut d = Drive::new(8);
    d.file_at(
        "System/Data/Contacts.cdb",
        &series60::contacts(&[&[("First name", "Anna")]]),
    );
    d.list();
    std::fs::write(&nor, wd2::phone(&wd2::core(7), &[], &d.bytes)).expect("its memory");
    let mut a = App::start();
    let mut contacts = |there: bool| {
        if there {
            std::fs::write(&card, sim::card(&[sim::contact("Cy Card", "5550199")], &[])).expect("its card");
        }
        a.ask(&Ask::StillSim { path: card.clone() }, &[]);
        a.ask(
            &Ask::Still {
                path: nor.clone(),
                source: FilesSource::Kept,
                at: None,
            },
            &[],
        );
        a.until(|a, _| match a {
            Answer::View(v) if v.state == FilesState::Ready => {
                let found = v.personal[0].found.as_ref().expect("read");
                Some((v.personal[0].row.total, found.no_sim))
            }
            _ => None,
        })
    };
    assert_eq!(contacts(false), (1, Some(ngfxe_media::personal::NoSim::Out)));
    assert_eq!(contacts(true), (2, None));
    a.end();
}
