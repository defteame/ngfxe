// SPDX-License-Identifier: MPL-2.0

//! A phone's files out of its flash image (`ngfxe-fw-media`), on every build's die:
//!
//! - as the factory left it: every file reads whole, the stores are at rest, and the content pack's files are on the die
//!   the phone unpacked them to, byte for byte;
//! - as the phone itself lists them (`--ignored`: a run of the phone, some 20 s each): the FileManager walked over the
//!   cable (`--fbus-walk`), each object's id, path, type, size and attributes against the reader's over the same run's
//!   flash; and where a FAT volume holds the Gallery, entries asked for by path, each one's name, size, time and
//!   attributes. An object that records no size is answered with its data's length, which is the reader's size, so two
//!   sources are compared and never a field with itself;
//! - as the phone writes (`--ignored`): its flash read at every millisecond of its own time that changed it, through its
//!   first 10 s and, where it has a camera, as it keeps a photo and as that photo is deleted over the cable. A record, or
//!   a sector of the volume, is for some milliseconds neither the old nor the new; whatever moment the flash is read at,
//!   every file that does not change is there, at its place, with its bytes.
//!
//! Nothing of a die is kept: the trial compares and prints counts. `NGFXE_BUILDS` narrows the builds.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::Session;
use ngfxe_fw_media::{Entry, Mark, Media, PrebuiltSet, Store};
use ngfxe_hostlink::virtual_pc::{Job, Outcome, Update};
use ngfxe_pc::fbus::files::{At, FileRef};
use ngfxe_phonet::fs;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::cli_runs::{self, ngfxe};
use ngfxe_tests::fail;
use ngfxe_tests::session::{HostLinks, Linked, Pump};

/// The most messages a run's script sends.
const SENDS: usize = 16;

fn die(build: &str) -> Result<std::path::PathBuf, Failed> {
    #[cfg(feature = "tiku")]
    if build == ngfxe_tests::tiku::BUILD {
        return ngfxe_tests::tiku::die_or_skip("phone_media").ok_or_else(|| fail("no die"));
    }
    ngfxe_testkit::corpus::die_or_why(build).map_err(fail)
}

/// The phone's memory in the die's file at `path`: its NOR, and after it the NAND that lies beside it.
fn memory(path: &Path) -> Result<Vec<u8>, Failed> {
    ngfxe_app_files::native::read_flash(path)
        .map(|memory| memory.bytes)
        .map_err(fail)
}

/// The die as the factory left it.
fn factory(build: &str, ck: &mut Checks) -> Result<(), Failed> {
    let path = die(build)?;
    let nor = memory(&path)?;
    let m = Media::open(&nor).map_err(fail)?;
    ck.ok(&format!("{build}: {}", m.integrity()), m.integrity().at_rest())?;
    for e in m.entries() {
        let bytes = m.read(e.id).map_err(fail)?;
        ck.eq(&format!("{}: its size", e.log_label()), bytes.len() as u64, e.size)?;
    }
    // the pack's files, on the die the phone's first boot left: a later start removes some
    let work = path.with_file_name("work");
    let (Ok(pack), Ok(unpacked)) = (std::fs::read(work.join("ucp.win")), memory(&work.join("stageA.nor"))) else {
        return Ok(());
    };
    let set = PrebuiltSet::of_pack(&pack).ok_or_else(|| fail("the content pack does not read"))?;
    let mut m = Media::open(&unpacked).map_err(fail)?;
    m.mark(&set);
    let found = m.entries().iter().filter(|e| e.marks.has(Mark::Prebuilt)).count();
    ck.eq(&format!("{build}: the pack's files on its die"), found, set.len())
}

/// `ngfxe run` on `build`'s die to `steps` with `more` options: its lines, and the flash it left.
fn run(build: &str, dir: &Path, steps: &str, more: &[String]) -> Result<(String, Vec<u8>), Failed> {
    let (from, after) = (die(build)?, dir.join("after.nor"));
    let mut args: Vec<String> = [
        "run",
        "--flash",
        &from.display().to_string(),
        "--steps",
        steps,
        "--nor-out",
    ]
    .map(str::to_owned)
    .to_vec();
    args.push(after.display().to_string());
    args.extend_from_slice(more);
    let ran = ngfxe(&args, Some(dir)).map_err(fail)?;
    if ran.code != 0 {
        return Err(fail(format!("ngfxe run ended with {}: {}", ran.code, ran.err)));
    }
    Ok((ran.out + &ran.err, memory(&after)?))
}

/// An object as both sides give it: whether it is a folder, its path, its size, its type and its attributes in hex.
type Object = (bool, String, u64, u32, String);

/// The objects of the walk's lines (`FS  0x0002 <- 0x0001  dir  'Gallery'  size 0  type 00000002  data 9E:0000  attrs
/// 00010000  children 10`), by id.
fn walked(lines: &str) -> Result<BTreeMap<u32, Object>, Failed> {
    let mut raw: BTreeMap<u32, (u32, bool, &str, u64, u32, &str)> = BTreeMap::new();
    for l in lines.lines().filter(|l| l.starts_with("FS  0x") && l.contains(" <- ")) {
        let row = || {
            let (ids, rest) = l[6..].split_once("  ")?;
            let (id, parent) = ids.split_once(" <- 0x")?;
            let hex = |s: &str| u32::from_str_radix(s, 16).ok();
            let (kind, rest) = rest.split_once('\'')?;
            let (name, facts) = rest.rsplit_once('\'')?;
            let after = |word: &str| facts.split(word).nth(1)?.split_whitespace().next();
            Some((
                hex(id)?,
                (
                    hex(parent)?,
                    kind.trim() == "dir",
                    name,
                    after("size ")?.parse().ok()?,
                    hex(after("type ")?)?,
                    after("attrs ")?,
                ),
            ))
        };
        let (id, object) = row().ok_or_else(|| fail(format!("a walk line that does not read: {l}")))?;
        raw.insert(id, object);
    }
    let path = |mut id: u32| {
        let mut names = Vec::new();
        while let Some((parent, _, name, ..)) = raw.get(&id).filter(|o| o.0 != 0xFFFF) {
            names.push(*name);
            id = *parent;
        }
        names.reverse();
        format!("/{}", names.join("/"))
    };
    Ok(raw
        .iter()
        .map(|(id, (_, dir, _, size, typ, attrs))| (*id, (*dir, path(*id), *size, *typ, (*attrs).to_owned())))
        .collect())
}

/// The FileManager as the phone walks it over the cable.
fn as_walked(build: &str, ck: &mut Checks) -> Result<(), Failed> {
    let dir = TempDir::new("phone-media").map_err(fail)?;
    let options = ["--fbus-walk", "600M"].map(str::to_owned);
    let (lines, nor) = run(build, dir.path(), "800M", &options)?;
    ck.ok(
        "the walk ended",
        lines.contains("FS  walk done") && lines.contains(" 0 error(s)"),
    )?;
    let phone = walked(&lines)?;
    let m = Media::open(&nor).map_err(fail)?;
    // the walk's lines are ASCII
    let shown = |p: String| -> String { p.chars().map(|c| if c.is_ascii() { c } else { '?' }).collect() };
    let hex = |a: &dyn std::fmt::Display| a.to_string().replace(' ', "");
    let folders = m
        .folders()
        .iter()
        .filter(|f| f.store == Store::FileManager)
        .map(|f| (f.id.0 & 0xFFFF, (true, shown(f.path()), 0, 2, hex(&f.attrs))));
    let files = m.entries().iter().filter(|e| e.store == Store::FileManager).map(|e| {
        let typ = e.store_type.unwrap_or_default();
        (e.id.0 & 0xFFFF, (false, shown(e.path()), e.size, typ, hex(&e.attrs)))
    });
    let reader: BTreeMap<u32, Object> = folders.chain(files).collect();
    ck.eq("objects", reader.len(), phone.len())?;
    for (id, object) in &phone {
        ck.eq(&format!("object 0x{id:04X}"), reader.get(id), Some(object))?;
    }
    Ok(())
}

/// The volume's entries as the phone answers for them by path: as many as a run's script asks, from one end to the
/// other.
fn as_asked_by_path(build: &str, ck: &mut Checks) -> Result<(), Failed> {
    let dir = TempDir::new("phone-media").map_err(fail)?;
    let nor = memory(&die(build)?)?;
    let m = Media::open(&nor).map_err(fail)?;
    // the name, the size (a folder's is its bytes'), the time and the attributes
    let all: Vec<(String, Option<u64>, String, String)> = m
        .folders()
        .iter()
        .filter(|f| f.store == Store::Fat)
        .map(|f| (f.path(), None, f.time, f.attrs))
        .chain(
            m.entries()
                .iter()
                .filter(|e| e.store == Store::Fat)
                .map(|e| (e.path(), Some(e.size), e.time, e.attrs)),
        )
        .map(|(p, n, t, a)| (p, n, t.map(|t| t.to_string()).unwrap_or_default(), a.to_string()))
        .collect();
    let asked: Vec<_> = all.iter().step_by(all.len().div_ceil(SENDS)).collect();
    let mut options = vec![String::from("--fbus-log")];
    for (i, (path, ..)) in asked.iter().enumerate() {
        let request = fs::list(&format!("A:{}", path.replace('/', "\\")));
        options.push(String::from("--fbus-send"));
        options.push(format!("{}M:6D:{}", 600 + 5 * i, ngfxe_bytes::hex::HexUpper(&request)));
    }
    let (lines, _) = run(build, dir.path(), "720M", &options)?;
    let answers: Vec<Vec<u8>> = lines
        .lines()
        .filter(|l| l.starts_with("FBUS <<") && l.contains("type 0x6D "))
        .filter_map(|l| l.split_once("bytes: "))
        .map(|(_, b)| {
            b.split_whitespace()
                .filter_map(|b| u8::from_str_radix(b, 16).ok())
                .collect()
        })
        .collect();
    ck.eq("answers", answers.len(), asked.len())?;
    for ((path, size, time, attrs), a) in asked.into_iter().zip(answers) {
        let name = String::from(path.rsplit('/').next().unwrap_or_default());
        // the size and the time at 10 and 14, the attributes at 29, the name's characters at 31 and 32
        let n = usize::from(a[31]);
        let units: Vec<u16> = a[32..32 + 2 * n]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        let said = String::from_utf16_lossy(&units);
        let at = |i: usize| a[i];
        let phone = (
            String::from(said.trim_end_matches('\0')),
            size.map(|_| u64::from(u32::from_be_bytes([a[10], a[11], a[12], a[13]]))),
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                u16::from_be_bytes([a[14], a[15]]),
                at(16),
                at(17),
                at(18),
                at(19),
                at(20)
            ),
            format!("{:02X}", a[29]),
        );
        ck.eq("an entry by path", (name, *size, time.clone(), attrs.clone()), phone)?;
    }
    Ok(())
}

/// The files on the phone, by path, each with its size and checksum, and the folders that hold any. An empty folder is left
/// out: the 3220 makes its temporary one anew at each start.
type Held = BTreeMap<String, Option<(u64, u16)>>;

fn held(m: &Media<'_>) -> Held {
    let files = m.entries().iter().map(|e| (e.path(), Some((e.size, e.crc16))));
    let full: BTreeSet<&[String]> = m.entries().iter().map(|e| e.folder.as_slice()).collect();
    let folders = m.folders().iter().filter(|f| {
        let path = [f.folder.as_slice(), std::slice::from_ref(&f.name)].concat();
        full.contains(path.as_slice())
    });
    files.chain(folders.map(|f| (f.path() + "/", None))).collect()
}

/// The phone's files read from its flash each time it changed, a millisecond of its own time at the most between two looks.
#[derive(Default)]
struct Watch {
    on: bool,
    /// Where the phone writes files, and what was there at the last look.
    spans: Vec<Range<usize>>,
    last: Vec<Vec<u8>>,
    before: Held,
    /// The looks that found a change, and what differed from `before` in any of them: how, and the phone's time then.
    looks: usize,
    odd: BTreeMap<String, String>,
}

impl Watch {
    fn look(&mut self, s: &Session) {
        // the memories, each with where it begins in the reader's image of them
        let media = s.media();
        let mut at = 0;
        let parts: Vec<(usize, &[u8])> = media
            .iter()
            .filter_map(|(_, m)| m.as_slice())
            .map(|b| {
                at += b.len();
                (at - b.len(), b)
            })
            .collect();
        let now = |r: &Range<usize>| {
            let part = parts.iter().rfind(|(from, _)| *from <= r.start);
            part.and_then(|(from, b)| b.get(r.start - from..r.end - from))
                .unwrap_or_default()
        };
        if self.spans.iter().zip(&self.last).all(|(r, l)| now(r) == l.as_slice()) {
            return;
        }
        self.last = self.spans.iter().map(|r| now(r).to_vec()).collect();
        let flash: Cow<'_, [u8]> = match parts[..] {
            [(_, one)] => Cow::Borrowed(one),
            _ => Cow::Owned(parts.iter().flat_map(|(_, b)| b.iter().copied()).collect()),
        };
        self.looks += 1;
        let at = s.status().guest_us / 1000;
        let here = match Media::open(&flash) {
            Ok(m) => held(&m),
            Err(e) => {
                self.odd.entry(String::new()).or_insert(format!("at {at} ms: {e}"));
                return;
            }
        };
        for (path, was) in &self.before {
            if here.get(path) != Some(was) {
                let is = here
                    .get(path)
                    .map_or_else(|| String::from("gone"), |h| format!("{h:?}"));
                self.odd.entry(path.clone()).or_insert_with(|| {
                    format!("at {at} ms {is}, {} of {} things there", here.len(), self.before.len())
                });
            }
        }
    }
}

impl Pump for Watch {
    fn after(&mut self, s: &mut Session, _: &mut HostLinks, _: &[(LinkId, Update)]) {
        if self.on {
            self.look(s);
        }
    }
    fn busy(&self, _: &HostLinks) -> bool {
        self.on
    }
}

/// A phone followed from its start.
struct Writing {
    d: Box<Linked<Watch>>,
}

impl Writing {
    #[inline(never)]
    fn open(build: &str, die: &Path) -> Writing {
        let own = ngfxe_tests::builds()
            .get(build)
            .is_some_and(|b| b.recorded_on_own_code());
        let configure = |o: &mut ngfxe_emu_proto::options::SessionOptions, _: &mut _| {
            if own {
                o.machine.dsp = DspChoice::Lle;
            }
        };
        let test = format!("phone_media {build}");
        Writing {
            d: Box::new(Linked::open_with(&test, die, configure, |_| Watch::default())),
        }
    }

    fn run_ms(&mut self, ms: u64) {
        let to = self.d.s.steps() + self.d.link_step * ms;
        self.d.run_to(to);
    }

    /// Looks at every change while `f` runs; what is the same after it as before was so all along.
    fn watched(&mut self, what: &str, ck: &mut Checks, f: impl FnOnce(&mut Writing)) -> Result<(), Failed> {
        let nor = self.flash();
        let m = Media::open(&nor).map_err(fail)?;
        let spans = m.spans().to_vec();
        self.d.pump = Watch {
            on: true,
            last: spans.iter().map(|r| nor[r.clone()].to_vec()).collect(),
            spans,
            before: held(&m),
            ..Watch::default()
        };
        f(self);
        self.d.pump.on = false;
        let nor = self.flash();
        let after = held(&Media::open(&nor).map_err(fail)?);
        let w = &self.d.pump;
        let wrong: Vec<String> = w
            .odd
            .iter()
            .filter(|(path, _)| path.is_empty() || after.get(*path) == w.before.get(*path))
            .map(|(path, how)| format!("{path} {how}"))
            .collect();
        // a NAND takes a sector at once, so a delete there is done in two changes
        let least = if self.d.s.media().len() > 1 { 2 } else { 3 };
        ck.ok(&format!("{what}: the phone wrote, {} looks", w.looks), w.looks >= least)?;
        ck.ok(
            &format!(
                "{what}: {} looks; what does not change was not there in some: {} things, {:?}",
                w.looks,
                wrong.len(),
                wrong.first()
            ),
            wrong.is_empty(),
        )
    }

    fn flash(&self) -> Vec<u8> {
        self.d.flash()
    }
}

/// The keys from the idle screen to a photo taken, by the build's menus. The 6020's 03.52 has been at rest long enough
/// for its theme's moving screen saver, which the first key only wakes \[C:run\]: End first.
fn shot(build: &str) -> &'static str {
    if build == "rm30-v0352" {
        return "end select down down down down down select select select";
    }
    match build.split('-').next().unwrap_or_default() {
        "rh20" => "lsk down down down down down lsk lsk lsk lsk",
        "npl5" | "rh12" => "select down down down down down select select select select",
        "rh37" | "rm30" => "select down down down down down select select select",
        _ => "lsk down down down down down down lsk lsk lsk",
    }
}

/// What the phone's own services find `e` by.
fn found_by(e: &Entry) -> FileRef {
    let folders: Vec<&str> = e.folder.iter().map(String::as_str).collect();
    FileRef {
        at: match e.store {
            Store::Fat => At::Path(fs::path(&folders, &e.name)),
            Store::FileManager => At::Id(e.id.0),
            Store::Card | Store::Drive | Store::Rom => panic!("{}: no such store in these phones' flash", e.name),
        },
        name: e.name.clone(),
        parent: None,
        store_type: e.store_type,
        size: None,
        time: None,
        crc: Some(e.crc16),
        holds: Vec::new(),
    }
}

/// The flash read at every change: through the phone's first 10 s, and where it has a camera as it keeps a photo.
fn as_it_writes(build: &str, ck: &mut Checks) -> Result<(), Failed> {
    let mut p = Writing::open(build, &die(build)?);
    p.watched("its first 10 s", ck, |p| p.run_ms(10_000))?;
    if !ngfxe_tests::builds().camera().ids().contains(&build) {
        return Ok(());
    }
    p.run_ms(13_000);
    let (before_it, capture) = shot(build).rsplit_once(' ').unwrap_or_default();
    let there = |p: &Writing| -> Result<BTreeSet<String>, Failed> {
        Ok(held(&Media::open(&p.flash()).map_err(fail)?).into_keys().collect())
    };
    for k in before_it.split_whitespace() {
        p.d.press(k);
    }
    p.run_ms(4_000);
    let old = there(&p)?;
    p.watched("a photo", ck, |p| {
        p.d.press(capture);
        p.run_ms(15_000);
    })?;
    let nor = p.flash();
    let m = Media::open(&nor).map_err(fail)?;
    let new: Vec<&Entry> = m.entries().iter().filter(|e| !old.contains(&e.path())).collect();
    ck.eq("the photo", new.len(), 1)?;
    let file = found_by(new[0]);
    p.watched("the photo deleted", ck, |p| {
        let (_, done) = p.d.job(Job::FsDelete(vec![file]), Duration::from_secs(60));
        assert!(matches!(done, Ok(Outcome::Deleted(_))), "{done:?}");
        p.run_ms(8_000);
    })?;
    let nor = p.flash();
    let left = held(&Media::open(&nor).map_err(fail)?);
    ck.eq("gone with it", left.into_keys().filter(|k| !old.contains(k)).count(), 0)
}

type Body = fn(&str, &mut Checks) -> Result<(), Failed>;

/// The trials of the build `b`: each one's name, whether it runs the phone, and its body.
fn of_build(b: &str) -> Vec<(String, bool, Body)> {
    let mut all: Vec<(&str, bool, Body)> = vec![
        ("the factory's die", false, factory),
        ("as the phone walks its files", true, as_walked),
        ("as the phone writes", true, as_it_writes),
    ];
    // where the phone's file service takes paths, the Gallery is in a volume
    if ngfxe_catalogue::caps::by_id(b).is_some_and(|c| c.folders.iter().any(|f| f.id.is_none())) {
        all.push(("as the phone answers by path", true, as_asked_by_path));
    }
    all.into_iter()
        .map(|(what, runs, body)| (format!("phone_media {b}: {what}"), runs, body))
        .collect()
}

fn main() {
    cli_runs::serve();
    let mut trials: Vec<Trial> = Vec::new();
    for b in ngfxe_tests::builds().trialled().selected().family("upp").files().ids() {
        for (name, runs, body) in of_build(b) {
            trials.push(trial::on_die(&name, b, runs, move |ck| body(b, ck)));
        }
    }
    // the die is made where the cache has none, so each needs the firmware and is run by `--ignored`
    #[cfg(feature = "tiku")]
    {
        use ngfxe_testkit::Root;
        use ngfxe_tests::tiku::{BUILD, ZIP};
        for (name, _, body) in of_build(BUILD) {
            let t = trial::root_trial(&name, Root::Firmwares, &[ZIP], move |_, ck| body(BUILD, ck));
            trials.push(t.with_ignored_flag(true));
        }
    }
    trial::run_within_jobs(trials);
}
