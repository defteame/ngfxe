// SPDX-License-Identifier: MPL-2.0

//! The translators' store a phone keeps in the app (`ngfxe_app_shell::xlat_store`, `Launch::xlat_store`): the 6230's
//! die (RH-12 05.50's newest in `ngfxe factory`'s cache) run by the driver with its translators' records kept, then
//! closed, writes its store under the phone's and the build's name (not as its files are read while it runs); opened
//! again with that store, the phone takes it
//! (its session says so in its log) and runs longer, and closing writes a newer store and removes the first. Opened
//! and closed with nothing new, it writes none; with the start-up cache cleared under it (*Storage…*'s Clear), it
//! writes its store again as it closes. Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its files, its words; a session's options and inputs on the test thread's stack"
)]

use std::path::{Path, PathBuf};

use ngfxe_app_driver::driver::{
    FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports, StorePlace,
};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_app_shell::xlat_store::{self, DIR};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{SessionInputs, XlatStore};
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::corpus::{self, CacheError};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{require_inputs, say};

/// The build: RH-12 05.50, the family's one build with pins.
const BUILD: &str = "rh12-v0550";

/// The slices of the first session: two guest seconds of 4 ms.
const SLICES: usize = 500;

/// The phone folder's name.
const PHONE: &str = "rh12-v0550-test";

/// The build's identity the stores are written and taken under.
const IDENTITY: &str = "ngfxe-tests xlat_store";

fn die_or_skip(test: &str) -> Option<PathBuf> {
    match corpus::die_or_why(BUILD) {
        Ok(d) => Some(d),
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => {
            assert!(
                !require_inputs(),
                "{test}: input absent ({e}) and NGFXE_REQUIRE_CORPUS is set"
            );
            say(&format!("SKIP {test}: {e}"));
            None
        }
    }
}

/// A host that keeps the jobs the phone hands its keeper and the lines it logs, at a wall clock and a time of its own.
#[derive(Default)]
struct Keeper {
    now: u64,
    unix: i64,
    writes: Vec<(String, Vec<u8>)>,
    removes: Vec<String>,
    lines: Vec<String>,
}

impl Host for Keeper {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        self.unix
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {}
    fn pcm(&mut self, _first: u64, _samples: &[i16], _side: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        match job {
            Job::Write { path, bytes } | Job::Cache { path, bytes } => self.writes.push((path, bytes)),
            Job::Remove { path } => self.removes.push(path),
            Job::Log { lines, .. } => self.lines.extend(lines),
            _ => {}
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The phone's launch: the die from `die`'s bytes, its NAND beside it, in a folder under `dir`, its store kept in
/// `dir`'s `xlat` (`old`: the stores of the phone there), taking `store` where given.
fn launch(die: &Path, bytes: &[u8], dir: &TempDir, store: Option<Vec<u8>>, old: Vec<String>) -> Launch {
    let mut img = PhoneImage::at(die);
    identify_file(&mut img, bytes);
    let face = img.machine.expect("its machine").face;
    let nand = std::fs::read(die.with_extension("nand")).ok();
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    let ports = Ports::take(&mut options, Vec::new());
    let mut inputs = SessionInputs {
        image: Some(Ok(bytes.to_vec())),
        builtin_signatures: true,
        media: nand
            .iter()
            .map(|b| (MediaSlot("tiku.nand".to_owned()), Ok(b.clone())))
            .collect(),
        xlat_record: true,
        ..SessionInputs::default()
    };
    if let Some(b) = store {
        inputs.xlat_store = XlatStore::of(b, IDENTITY);
    }
    let at = format!("{}/{DIR}", dir.path().display());
    Launch {
        options,
        inputs,
        face,
        map: KeyMap::builtin(),
        dir: format!("{}/phones/{PHONE}", dir.path().display()),
        keep: None,
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: Some(Box::new(StorePlace {
            dir: at,
            phone: PHONE.to_owned(),
            build: IDENTITY.to_owned(),
            old,
        })),
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports,
    }
}

/// Runs the phone `slices` slices of 4 ms of wall time.
fn run(p: &mut Phone<TcpEndpoint>, h: &mut Keeper, slices: usize) {
    for _ in 0..slices {
        h.now += 4_000;
        if p.step(h) == Next::Yield && p.may_run_on(h) {
            p.run_on();
        }
    }
}

/// The stores among `h`'s writes, by path, with their bytes.
fn stores(h: &Keeper) -> Vec<(String, Vec<u8>)> {
    h.writes
        .iter()
        .filter(|(p, _)| p.contains(&format!("/{DIR}/")))
        .cloned()
        .collect()
}

/// A phone's store is written as it closes, under its folder's and its build's name; the next opening takes it, and a
/// newer store, written as that session closes, replaces it.
#[test]
fn a_phone_keeps_its_store_and_takes_it_at_its_next_opening() {
    let test = "a phone keeps its translators' store";
    let Some(die) = die_or_skip(test) else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let dir = TempDir::new("xlat-store-phone").expect("a scratch directory");
    // the first session: no store, its records kept from its start
    let mut h = Keeper {
        unix: 1_790_000_000,
        ..Keeper::default()
    };
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch(&die, &bytes, &dir, None, Vec::new()), &mut h).unwrap());
    run(&mut p, &mut h, SLICES);
    // a page reading the phone's files (its pre-built content listed after it is made, the files shown) writes the
    // kept state, not the store: the phone is busy, and its first minute is not over
    assert!(p.read_files(&mut h), "{test}: the flash handed over");
    assert!(
        stores(&h).is_empty(),
        "{test}: a store written as the phone's files were read"
    );
    let records = p.session().xlat_records();
    p.close(&mut h);
    let first = stores(&h);
    eprintln!(
        "first session: {} step(s), {records} record(s), stores written {:?}",
        p.session().steps(),
        first.iter().map(|(p, b)| (p, b.len())).collect::<Vec<_>>()
    );
    assert!(records > 0, "{test}: no translator kept a record");
    assert_eq!(first.len(), 1, "{test}: one store written as the phone closes");
    let (path, store) = first[0].clone();
    let name = path.rsplit('/').next().unwrap_or_default();
    let k = xlat_store::kept_of(&format!("{DIR}/{name}"), store.len() as u64).expect("a store's name");
    assert_eq!(
        (k.phone.as_str(), k.tag.as_str(), k.unix),
        (PHONE, xlat_store::tag(IDENTITY).as_str(), h.unix),
        "{test}: {path}"
    );
    // the next opening: the store taken, a longer run, a newer store in its place
    let mut h2 = Keeper {
        unix: h.unix + 60,
        ..Keeper::default()
    };
    let mut p2 = Box::new(
        Phone::<TcpEndpoint>::open(launch(&die, &bytes, &dir, Some(store), vec![path.clone()]), &mut h2).unwrap(),
    );
    run(&mut p2, &mut h2, SLICES * 2);
    p2.close(&mut h2);
    let taken: Vec<&String> = h2.lines.iter().filter(|l| l.starts_with("store ")).collect();
    eprintln!("second session: {taken:?}, removed {:?}", h2.removes);
    assert!(
        taken.iter().any(|l| l.contains("the translators' store taken")),
        "{test}: the store was not taken: {taken:?}"
    );
    let second = stores(&h2);
    assert_eq!(second.len(), 1, "{test}: one newer store written as the phone closes");
    assert_ne!(second[0].0, path, "{test}: the newer store's name");
    assert_eq!(
        h2.removes,
        [path],
        "{test}: the first store removed once the newer is written"
    );
    // opened with that store and closed at once: nothing new, no store written
    let (path2, store2) = second[0].clone();
    let mut h3 = Keeper {
        unix: h.unix + 120,
        ..Keeper::default()
    };
    let mut p3 = Box::new(
        Phone::<TcpEndpoint>::open(
            launch(&die, &bytes, &dir, Some(store2.clone()), vec![path2.clone()]),
            &mut h3,
        )
        .unwrap(),
    );
    p3.close(&mut h3);
    assert!(stores(&h3).is_empty(), "{test}: nothing new, yet a store written");
    // the same with the start-up cache cleared under it (Storage's Clear): its store is written again as it closes,
    // the cleared store's path let go (one written while the host cleared would go with it)
    let mut h4 = Keeper {
        unix: h.unix + 180,
        ..Keeper::default()
    };
    let mut p4 = Box::new(
        Phone::<TcpEndpoint>::open(
            launch(&die, &bytes, &dir, Some(store2.clone()), vec![path2.clone()]),
            &mut h4,
        )
        .unwrap(),
    );
    p4.cache_cleared();
    p4.close(&mut h4);
    let fourth = stores(&h4);
    eprintln!(
        "after the cache was cleared: stores written {:?}, removed {:?}",
        fourth.iter().map(|(p, b)| (p, b.len())).collect::<Vec<_>>(),
        h4.removes
    );
    assert_eq!(
        fourth.len(),
        1,
        "{test}: the store written again after the cache was cleared"
    );
    assert!(
        fourth[0].1.len() >= store2.len() / 2,
        "{test}: the store written again holds what was taken ({} against {} bytes)",
        fourth[0].1.len(),
        store2.len()
    );
    assert_eq!(h4.removes, [path2], "{test}: the cleared store's path let go");
}
