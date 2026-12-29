// SPDX-License-Identifier: MPL-2.0

//! A phone's files as the apps read them from its flash (`ngfxe_app_files`), held to the phone itself, on every build:
//!
//! - the bytes: each file the flash gives is at that place on the phone, under that name, with those bytes and the phone's
//!   own checksum, read over its cable. That the phone lists no other file is `phone_media.rs`'s. The message store is
//!   left out, as everywhere;
//! - the Java apps the build came with: each by the name, the maker, the version and the icon its JAR gives, as another
//!   reader of archives lists them;
//! - what came with the phone, made from the factory's die: every file the die holds as it is, wherever it lies (the
//!   3100's pictures are in a person's own folder), counted beside the rule an image brought in keeps; a picture the
//!   die holds, replaced at its path with other bytes, is the person's;
//! - an install: a picture and a tone sent by the install flow (`ngfxe run --install … --nor-out`) come back from the
//!   flash image byte for byte, through `ngfxe files save`, and nothing else on the phone is new;
//! - the stability rule, where the phone has a camera: a photo taken, then where the phone has them a video clip and a
//!   recording, the flash handed over every 0.2 s of the phone's own time. Whatever the rule takes is what the file is
//!   once the phone is at rest, each shows as being written before it is taken, and nothing is taken of a recording
//!   while it records.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip.

#![allow(clippy::print_stderr)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ngfxe_app_files::places::Place;
use ngfxe_app_files::reader::{BLOCK, Head, MadeFrom, Reader, Row};
use ngfxe_app_proto::protocol::{FileGroup, FileMark};
use ngfxe_content::fixture as synth;
use ngfxe_desc::content::FsFolder;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_hostlink::virtual_pc::{Job, Outcome};
use ngfxe_pc::fbus::files::{At, FileRead, FileRef};
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_phonet::fs::{self, Answer};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Linked, in_process};

/// A phone at rest on every build.
const AT_REST: u64 = 600_000_000;

/// The most bytes a file read over the cable is.
const FILE_MAX: usize = 4 << 20;

struct Phone {
    d: Linked,
    test: String,
}

impl Phone {
    fn open(test: &str, build: &str, die: &std::path::Path) -> Phone {
        let mut d = Linked::open(test, die, |o, _| {
            if ngfxe_tests::builds()
                .get(build)
                .is_some_and(|b| b.recorded_on_own_code())
            {
                o.machine.dsp = DspChoice::Lle;
            }
        });
        d.run_to(AT_REST);
        Phone {
            d,
            test: test.to_owned(),
        }
    }

    /// Runs `ms` of the phone's own time.
    fn run_ms(&mut self, ms: u64) {
        let to = self.d.s.steps() + self.d.link_step * ms;
        self.d.run_to(to);
    }

    fn press(&mut self, keys: &str) {
        for k in keys.split_whitespace() {
            self.d.press(k);
        }
    }

    fn job(&mut self, job: Job) -> Outcome {
        let what = job.what();
        let (_, r) = self.d.job(job, Duration::from_secs(600));
        r.unwrap_or_else(|e| panic!("{}: {what}: {e}", self.test))
    }

    /// One file system request over the cable and the phone's answer.
    fn fs(&mut self, payload: Vec<u8>) -> Answer {
        let step = Step {
            what: String::from("a request"),
            typ: fs::PN_FILE,
            payload,
            reply: None,
            msgids: None,
            timeout: Duration::from_secs(20),
            carries: 0,
        };
        let script = Script {
            steps: vec![step],
            total: 0,
        };
        match self.job(Job::Script(script)) {
            Outcome::Script(s) => fs::answer(&s.answers[0].payload).expect("a file system's answer"),
            o => panic!("{}: {o:?}", self.test),
        }
    }
}

/// The factory pictures a build refuses to delete over the cable, each with the phone's result, as measured: the 3100's
/// 06.31 refuses Control.jpg with 0x10 \[C:run\]. On every other build the first is let go.
const KEPT_FROM_THE_CABLE: &[(&str, &[(&str, u8)])] = &[("rh19-v0631", &[("Control.jpg", 0x10)])];

/// What came with a phone made from the factory's die (`MadeFrom::Factory`): a factory picture left as is is pre-built,
/// and one replaced at its path (removed, then made again under its name with other bytes) is the person's. The pictures
/// are the Gallery's, where a phone's factory pictures are in a folder of its own by id (the 3100's, Gallery › Images, a
/// person's own folder); elsewhere there are none to take. The one replaced is the first after the kept one that the
/// phone deletes over the cable; the ones before it it refuses are exactly [`KEPT_FROM_THE_CABLE`]'s.
fn kept_and_replaced(p: &mut Phone, build: &str, die: &std::path::Path) -> String {
    let test = p.test.clone();
    let image = std::fs::read(die).expect("the die");
    let read = |flash: Vec<u8>| {
        let mut r = at_rest(&test, flash);
        r.prebuilt_of(&image, MadeFrom::Factory).expect("its files");
        r
    };
    let caps =
        p.d.s
            .image_identity()
            .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version))
            .expect("the build's content facts");
    let folder = caps.folder(FsFolder::Graphics).expect("the Gallery's pictures");
    let Some(parent) = folder.id else {
        return String::from("its pictures folder is a volume's");
    };
    let r = read(p.d.flash());
    let in_folder = |r: &Reader| -> Vec<(String, bool, u32)> {
        r.rows()
            .iter()
            .filter(|row| row.entry.folder.last().map(String::as_str) == Some(folder.name))
            .map(|row| (row.entry.name.clone(), row.prebuilt, row.entry.id.0))
            .collect()
    };
    let came: Vec<(String, bool, u32)> = in_folder(&r).into_iter().filter(|(_, pre, _)| *pre).collect();
    let [(kept, ..), rest @ ..] = came.as_slice() else {
        return String::from("no factory picture in its pictures folder");
    };
    if rest.is_empty() {
        return String::from("one factory picture in its pictures folder, none beside it to replace");
    }
    // the first the phone lets go over the cable, those it refuses before it as measured
    let mut refused: Vec<(String, u8)> = Vec::new();
    let gone = rest
        .iter()
        .find(|(name, _, id)| match p.fs(fs::remove(*id)) {
            Answer::Removed { result: 1 } => true,
            Answer::Removed { result } => {
                refused.push((name.clone(), result));
                false
            }
            a => panic!("{test}: {name}: {a:?}"),
        })
        .map(|(name, ..)| name.clone());
    let measured: Vec<(String, u8)> = KEPT_FROM_THE_CABLE
        .iter()
        .find(|(b, _)| *b == build)
        .map_or_else(Vec::new, |(_, kept)| {
            kept.iter().map(|(n, r)| ((*n).to_owned(), *r)).collect()
        });
    assert_eq!(
        refused, measured,
        "{test}: the factory pictures it refuses to delete over the cable"
    );
    let Some(gone) = gone else {
        panic!("{test}: no factory picture but {kept} deleted over the cable");
    };
    let kept = kept.clone();
    let Answer::Made { result: 1, id } = p.fs(fs::create(parent, &gone, 0x0002_0002, None)) else {
        panic!("{test}: {gone} not made again");
    };
    assert_eq!(p.fs(fs::write(id, 0, &picture(12_000))), Answer::Written { result: 1 });
    p.run_ms(2_000);
    let now = in_folder(&read(p.d.flash()));
    let pre = |name: &str| now.iter().find(|(n, ..)| n == name).map(|(_, pre, _)| *pre);
    assert_eq!(
        pre(&kept),
        Some(true),
        "{test}: {kept}, left as is, came with the phone"
    );
    assert_eq!(pre(&gone), Some(false), "{test}: {gone}, replaced, is the person's");
    let refusals: Vec<String> = refused.iter().map(|(n, r)| format!("{n} ({r:#04x})")).collect();
    let refusals = if refusals.is_empty() {
        String::new()
    } else {
        format!(" ({} refused over the cable, as measured)", refusals.join(", "))
    };
    format!(
        "{} factory pictures of Gallery › {} pre-built, {gone} replaced and the person's{refusals}",
        came.len(),
        folder.name
    )
}

/// The files of `flash`, of a phone at rest.
fn at_rest(test: &str, flash: Vec<u8>) -> Reader {
    let mut r = Reader::new("");
    let head = Head {
        whole: true,
        followed: true,
        ..Head::default()
    };
    r.flash(head, flash);
    assert_eq!(r.error(), None, "{test}");
    r
}

/// Where the phone's own services find the file `r`.
fn place(r: &Row) -> At {
    if r.entry.store == ngfxe_app_files::Store::Fat {
        let folders: Vec<&str> = r.entry.folder.iter().map(String::as_str).collect();
        At::Path(fs::path(&folders, &r.entry.name))
    } else {
        At::Id(r.entry.id.0)
    }
}

/// Every file's bytes, held to the phone's.
fn bytes(p: &mut Phone) -> String {
    let test = p.test.clone();
    let r = at_rest(&test, p.d.flash());
    let (mut files, mut bytes) = (0, 0);
    for row in r.rows() {
        let at = place(row);
        let file = FileRef {
            at,
            name: row.entry.name.clone(),
            parent: None,
            store_type: row.entry.store_type,
            size: row.entry.recorded_size,
            time: None,
            crc: Some(row.entry.crc16),
            holds: Vec::new(),
        };
        let what = format!("{test}: {}", row.entry.log_label());
        match p.job(Job::FsRead { file, limit: FILE_MAX }) {
            Outcome::File(FileRead::Whole(b)) => assert!(b == row.data, "{what}: the phone gives other bytes"),
            o => panic!("{what}: {o:?}"),
        }
        files += 1;
        bytes += row.data.len();
    }
    format!("{files} files and {bytes} bytes as the phone gives them")
}

/// The Java apps of a build by their names: each one's version, and its icon's sides where it has one \[C:fw\].
fn suites(build: &str) -> &'static [(&'static str, &'static str, Option<[u32; 2]>)] {
    const ICON: Option<[u32; 2]> = Some([16, 16]);
    match build {
        "nhl4jx-v0541" => &[
            ("Bounce", "1.24", ICON),
            ("Converter II", "2.9", ICON),
            ("Triple Pop", "1.7", Some([18, 18])),
        ],
        "npl5-v0317" => &[
            ("Adventure Race", "1.5", Some([18, 18])),
            ("E-mail", "5.01", None),
            ("Fitness coach", "1.14", ICON),
        ],
        "rh12-v0550" => &[
            ("Beach Rally II", "1.11", ICON),
            ("Chess Puzzle", "2.4", Some([41, 41])),
            ("Converter II", "1.0", ICON),
            ("E-mail", "5.05", None),
            ("Golf", "0.24", ICON),
            ("Translator", "1.2", ICON),
            ("World clock II", "1.3", ICON),
        ],
        "rh20-0408" => &[
            ("Backgammon", "0.5", Some([16, 17])),
            ("Converter II", "2.3", ICON),
            ("E-mail", "2.27", None),
            ("Portfolio II", "1.5", ICON),
            ("Water Rapids", "1.4", ICON),
            ("World clock II", "1.10", ICON),
        ],
        "rh20-0634" => &[
            ("Backgammon", "0.7.6", Some([16, 17])),
            ("Converter II", "2.9", ICON),
            ("E-mail", "4.12", None),
            ("Portfolio II", "1.8", ICON),
            ("Water Rapids", "1.7", ICON),
            ("World clock II", "1.12", ICON),
        ],
        "rh19-v0310" => &[
            ("Beach Rally", "1.0", ICON),
            ("Bowling", "1.5", Some([12, 12])),
            ("Snake EX2", "1.19", Some([18, 18])),
        ],
        "rh19-v0631" => &[
            ("Beach Rally", "1.2", ICON),
            ("Bowling", "1.8", Some([12, 12])),
            ("Snake EX2", "1.23", Some([18, 18])),
        ],
        "rh37-v0622" => &[
            ("Adventure Race", "1.10", ICON),
            ("Club Pinball", "0.13", Some([32, 32])),
            ("Dance DeLight", "2.9", ICON),
            ("E-mail", "5.05", None),
            ("Phantom Spider", "0.14", Some([15, 15])),
            ("Water Rapids", "1.95", ICON),
        ],
        "rm30-v0352" => &[
            ("Backgammon II", "2.43", Some([16, 17])),
            ("Beach Rally", "1.4", ICON),
            ("Bowling", "1.8", Some([12, 12])),
            ("Converter II", "1.0", ICON),
            ("E-mail", "5.05", None),
            ("Puzzle", "0.2", ICON),
        ],
        "rm30-v0522" => &[
            ("Backgammon II", "2.51", ICON),
            ("Beach Rally", "1.5", ICON),
            ("Bowling", "1.8", Some([12, 12])),
            ("Converter II", "1.17", Some([32, 32])),
            ("E-mail", "5.05", None),
            ("Puzzle", "1.0", ICON),
        ],
        "rm37-0310" => &[
            ("Bounce", "1.23", ICON),
            ("Chess Puzzle", "2.3", Some([41, 41])),
            ("Converter II", "2.9", ICON),
            ("Portfolio II", "1.7", ICON),
        ],
        _ => &[
            ("Bounce", "1.24", ICON),
            ("Chess Puzzle", "2.3", Some([41, 41])),
            ("Converter II", "2.9", ICON),
            ("Portfolio II", "1.7", ICON),
        ],
    }
}

/// The Java apps of the phone's `flash`, held to [`suites`]: each with its JAR and its descriptor, and all came with it.
fn apps(test: &str, build: &str, die: &std::path::Path, flash: Vec<u8>) -> String {
    let mut r = at_rest(test, flash);
    let came = ngfxe_app_files::native::read_flash(die).expect("the die");
    r.prebuilt_of(&came.bytes, MadeFrom::Factory).expect("its files");
    let view = r.view();
    let sides = |id: &str| {
        let (png, _) = r.bytes(id, None).expect("an icon's bytes");
        assert!(png.starts_with(b"\x89PNG"), "{test}: {id}");
        // its header's width and height
        [16, 20].map(|at| u32::from_be_bytes(png[at..at + 4].try_into().expect("four bytes")))
    };
    let seen: Vec<(&str, &str, Option<[u32; 2]>)> = view
        .apps
        .iter()
        .map(|a| {
            assert_eq!(
                (a.vendor.as_deref(), a.files.len()),
                (Some("Nokia"), 2),
                "{test}: {}",
                a.name
            );
            assert!(a.jar.is_some() && a.jad.is_some(), "{test}: {}", a.name);
            // the e-mail program is in neither of the phone's lists
            assert_eq!(a.kind.is_some(), a.name != "E-mail", "{test}: {}", a.name);
            assert!(a.marks.contains(&FileMark::Prebuilt), "{test}: {}", a.name);
            let icon = a.icon.as_ref().map(|i| sides(&i.id));
            (a.name.as_str(), a.version.as_deref().unwrap_or_default(), icon)
        })
        .collect();
    assert_eq!(seen, suites(build), "{test}");
    format!("{} Java apps by their names", seen.len())
}

/// How many of the files of a phone at rest, made from the factory's `die`, came with it: every file the die holds as
/// it is (`MadeFrom::Factory`), and, beside, by the rule an image brought in keeps (`MadeFrom::Elsewhere`: a person's
/// own folders are that person's). The two differ only by the die's files in such folders.
fn prebuilt_counts(test: &str, die: &std::path::Path, flash: &[u8]) -> String {
    let image = std::fs::read(die).expect("the die");
    let count = |from: MadeFrom| {
        let mut r = at_rest(test, flash.to_vec());
        r.prebuilt_of(&image, from).expect("its files");
        r.rows().iter().filter(|row| row.prebuilt).count()
    };
    let all = at_rest(test, flash.to_vec()).rows().len();
    let (factory, elsewhere) = (count(MadeFrom::Factory), count(MadeFrom::Elsewhere));
    assert!(
        factory >= elsewhere,
        "{test}: {factory} pre-built, {elsewhere} by the own folders' rule"
    );
    format!("{factory} of its {all} files pre-built, {elsewhere} by an image brought in")
}

/// A whole JPEG of at least `len` bytes, most of them its comments.
fn picture(len: usize) -> Vec<u8> {
    let mut j = synth::jpeg();
    let tail = j.split_off(2);
    let mut x = 1_u32;
    while j.len() < len {
        j.extend([0xFF, 0xFE, 0x40, 0x02]);
        j.extend((0..0x4000).map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (x >> 16) as u8
        }));
    }
    j.extend(tail);
    j
}

/// A picture and a tone installed by the flow, read back from the flash image.
fn install(test: &str, build: &str, die: &std::path::Path) {
    let scratch = TempDir::new("phone-files").expect("a scratch directory");
    let d = scratch.path();
    let content = [
        ("NgFile.jpg", picture(40_000)),
        ("NgFile.mid", synth::midi(&[72, 67, 64, 60])),
    ];
    let after = d.join("after.nor");
    let mut run = vec![
        String::from("run"),
        String::from("--flash"),
        die.display().to_string(),
        String::from("--no-landmarks"),
        String::from("--quiet"),
        String::from("--nor-out"),
        after.display().to_string(),
        String::from("--install"),
    ];
    for (name, bytes) in &content {
        std::fs::write(d.join(name), bytes).expect("a file");
        run.push(d.join(name).display().to_string());
    }
    run.extend(ngfxe_tests::recorded_dsp(build));
    let (code, out, err) = in_process(&run);
    assert_eq!(code, 0, "{test}: {out}\n{err}");
    let save = [
        String::from("files"),
        String::from("save"),
        after.display().to_string(),
        String::from("--made-from"),
        die.display().to_string(),
        String::from("--no-prebuilt"),
        String::from("--out"),
        d.join("out").display().to_string(),
    ];
    let (code, out, err) = in_process(&save);
    assert_eq!(code, 0, "{test}: {out}\n{err}");
    // what the phone keeps for itself from its first start after the factory's; the 6230 also its register of Java
    // programs, which it makes 10 to 17 s after its power key
    let own = |name: &String| match name.as_str() {
        "FIM_perm_id" => [ngfxe_tests::tiku::BUILD, "rm30-v0352"].contains(&build),
        "ÂÂjavaÂmidletÂregÂsuiteÂattribÂfileÂÂ" => build == ngfxe_tests::tiku::BUILD,
        _ => false,
    };
    let mut saved: Vec<String> = std::fs::read_dir(d.join("out"))
        .expect("the folder")
        .map(|e| e.expect("a file").file_name().to_string_lossy().into_owned())
        .filter(|n| !own(n))
        .collect();
    saved.sort();
    assert_eq!(
        saved,
        content.each_ref().map(|(n, _)| (*n).to_owned()),
        "{test}: what is new"
    );
    for (name, bytes) in &content {
        let got = std::fs::read(d.join("out").join(name)).expect("saved");
        assert!(got == *bytes, "{test}: {name} came back otherwise");
    }
}

/// The phone followed as an app follows it: its flash every 0.2 s, and what the rule took, as it was first taken.
struct Followed {
    reader: Reader,
    last: Vec<u8>,
    /// Each file the rule took, by id, with its name and bytes then.
    taken: BTreeMap<String, (String, Vec<u8>)>,
    /// The files that were seen as being written, by name.
    written: BTreeSet<String>,
}

impl Followed {
    fn new(p: &Phone) -> Followed {
        let flash = p.d.flash();
        let mut reader = Reader::new("");
        let head = Head {
            whole: true,
            running: true,
            followed: true,
            guest_us: p.d.s.status().guest_us,
            ..Head::default()
        };
        reader.flash(head, flash.clone());
        Followed {
            reader,
            last: flash,
            taken: BTreeMap::new(),
            written: BTreeSet::new(),
        }
    }

    /// Follows the phone for `ms`.
    fn watch(&mut self, p: &mut Phone, ms: u64) {
        for _ in 0..ms / 200 {
            p.run_ms(200);
            let now = p.d.flash();
            let guest_us = p.d.s.status().guest_us;
            let blocks: Vec<u32> = (0..now.len() / BLOCK)
                .filter(|b| now[b * BLOCK..(b + 1) * BLOCK] != self.last[b * BLOCK..(b + 1) * BLOCK])
                .map(|b| b as u32)
                .collect();
            let bytes = blocks
                .iter()
                .flat_map(|b| now[*b as usize * BLOCK..(*b as usize + 1) * BLOCK].iter().copied())
                .collect();
            let head = Head {
                running: true,
                followed: true,
                guest_us,
                changed: blocks.iter().map(|b| (*b, guest_us)).collect(),
                blocks,
                ..Head::default()
            };
            self.reader.flash(head, bytes);
            self.last = now;
            for r in self.reader.rows() {
                if r.settled {
                    self.taken
                        .entry(r.id.clone())
                        .or_insert_with(|| (r.entry.name.clone(), r.data.clone()));
                } else {
                    self.written.insert(r.entry.name.clone());
                }
            }
        }
    }

    /// The files that are not in `before`: each name, its kind, whether it is taken.
    fn new_files(&self, before: &BTreeSet<String>) -> Vec<(String, FileGroup, bool)> {
        self.reader
            .rows()
            .iter()
            .filter(|r| !before.contains(&r.id))
            .map(|r| (r.entry.name.clone(), r.group, r.settled))
            .collect()
    }

    /// The one file that is new since `before`, of `group`, taken after it was seen as being written; it is no longer new.
    fn one_new(&self, test: &str, before: &mut BTreeSet<String>, group: FileGroup) -> String {
        let new = self.new_files(before);
        let [(name, g, settled)] = new.as_slice() else {
            panic!("{test}: one new file: {new:?}");
        };
        assert!(*g == group && *settled, "{test}: {new:?}");
        assert!(
            self.written.contains(name),
            "{test}: {name} was never seen as being written"
        );
        before.extend(self.reader.rows().iter().map(|r| r.id.clone()));
        let len = self.taken.values().find(|(n, _)| n == name).map_or(0, |(_, b)| b.len());
        format!("{name} of {len} bytes")
    }
}

/// The keys from the idle screen to a photo taken, and to a clip and a sound that are being recorded, by the build's
/// menus; none for what the phone has not (the 6230 cannot save a clip on its node).
fn keys(build: &str) -> [Option<&'static str>; 3] {
    match build.split('-').next().unwrap_or_default() {
        "rh20" => [
            Some("lsk down down down down down lsk lsk lsk lsk"),
            Some("lsk down down down down down lsk lsk down down down lsk lsk"),
            Some("lsk down down down down down lsk down down lsk lsk"),
        ],
        "npl5" => [
            Some("select down down down down down select select select select"),
            Some("select down down down down down select select down down down select select"),
            Some("select down down down down down select down down select select"),
        ],
        "rh37" | "rm30" => [
            Some("select down down down down down select select select"),
            Some("select down down down down down select select lsk select down down down select select"),
            Some("select down down down down down select down select select"),
        ],
        "rh12" => [
            Some("select down down down down down select select select select"),
            None,
            Some("select down down down down down select down down down down select select"),
        ],
        _ => [Some("lsk down down down down down down lsk lsk lsk"), None, None],
    }
}

/// A photo taken, a clip and a sound recorded, followed every 0.2 s.
fn stability(p: &mut Phone, build: &str) -> String {
    let test = p.test.clone();
    let [photo, clip, sound] = keys(build);
    let mut f = Followed::new(p);
    let mut before: BTreeSet<String> = f.reader.rows().iter().map(|r| r.id.clone()).collect();
    let mut said = Vec::new();
    if let Some((to_viewfinder, capture)) = photo.and_then(|k| k.rsplit_once(' ')) {
        // the 6020's 03.52 has been at rest long enough for its theme's moving screen saver, which the first key only
        // wakes \[C:run\]
        if build == "rm30-v0352" {
            p.press("end");
        }
        p.press(to_viewfinder);
        f.watch(p, 4_000);
        p.press(capture);
        f.watch(p, 25_000);
        said.push(f.one_new(&test, &mut before, FileGroup::Photos));
    }
    for (keys, group) in [(clip, FileGroup::Photos), (sound, FileGroup::Sounds)] {
        let Some(keys) = keys else { continue };
        p.press("end end");
        f.watch(p, 2_000);
        p.press(keys);
        // longer than the rule's quiet time, so a file that waits for its end would be taken for a whole one; a clip ends
        // by itself after some ten seconds
        for _ in 0..100 {
            f.watch(p, 200);
            let early: Vec<_> = f.new_files(&before).into_iter().filter(|(.., s)| *s).collect();
            let recording = group == FileGroup::Sounds;
            assert!(
                !recording || early.is_empty(),
                "{test}: taken while it records: {early:?}"
            );
        }
        p.press("rsk");
        f.watch(p, 25_000);
        said.push(f.one_new(&test, &mut before, group));
    }

    // what was taken is what the file is once the phone is at rest
    let rest = at_rest(&test, p.d.flash());
    for (id, (name, bytes)) in &f.taken {
        if let Some(r) = rest.row(id).filter(|r| r.place == Place::Gallery) {
            assert!(*bytes == r.data, "{test}: {name} was taken before it was whole");
            assert!(!r.cut, "{test}: {name} is cut short");
        }
    }
    said.join(", ")
}

fn trial(build: &str) {
    let test = format!("phone_files::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let mut p = Phone::open(&test, build, &die);
    let read = bytes(&mut p);
    let apps = apps(&test, build, &die, p.d.flash());
    let counts = prebuilt_counts(&test, &die, &p.d.flash());
    let kept = kept_and_replaced(&mut p, build, &die);
    drop(p);
    install(&test, build, &die);
    let followed = if ngfxe_tests::builds().camera().ids().contains(&build) {
        let mut p = Phone::open(&test, build, &die);
        stability(&mut p, build)
    } else {
        String::from("no camera: nothing of its own to follow as it is written")
    };
    say(&format!(
        "{test}: PASS ({read}; {apps}; {counts}; {kept}; an install back byte for byte; {followed})"
    ));
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("A phone's files on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's phone-files step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    phone_files_on_nhl4jx_v0541 => "nhl4jx-v0541";
    phone_files_on_npl5_v0317 => "npl5-v0317";
    phone_files_on_rh19_v0310 => "rh19-v0310";
    phone_files_on_rh19_v0631 => "rh19-v0631";
    phone_files_on_rh20_0408 => "rh20-0408";
    phone_files_on_rh20_0634 => "rh20-0634";
    phone_files_on_rh37_v0622 => "rh37-v0622";
    phone_files_on_rm30_v0522 => "rm30-v0522";
    phone_files_on_rm30_v0352 => "rm30-v0352";
    phone_files_on_rm37_0310 => "rm37-0310";
    phone_files_on_rm37_0410 => "rm37-0410";
    phone_files_on_rm37_0420 => "rm37-0420";
    phone_files_on_rm37_0440 => "rm37-0440";
}

#[cfg(feature = "tiku")]
trials! {
    phone_files_on_rh12_v0550 => "rh12-v0550";
}
