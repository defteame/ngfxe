// SPDX-License-Identifier: MPL-2.0

//! A phone of the family being brought up in the app (the `tiku` feature): the 6230's die (RH-12 05.50's newest in
//! `ngfxe factory`'s cache) identified by the shell as the session reads it, its model among those an import keeps,
//! and the driver's phone over its first guest second: frames handed on, its NOR the medium the folder keeps, its NAND
//! (the die's `final.nand`, where the factory left one) among the session's media and kept whole beside the kept die.
//! Skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::large_stack_frames,
    reason = "a trial: its files, its words; a session's options and inputs on the test thread's stack"
)]

use std::path::{Path, PathBuf};

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_shell::image::{PhoneImage, identify_file};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::corpus::{self, CacheError};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{require_inputs, say};

/// The build: RH-12 05.50, the family's one build with pins.
const BUILD: &str = "rh12-v0550";

/// The slices the phone runs: a guest second of 4 ms.
const SLICES: usize = 250;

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

fn identified(die: &Path, bytes: &[u8]) -> PhoneImage {
    let mut img = PhoneImage::at(die);
    identify_file(&mut img, bytes);
    img
}

/// The die is identified as the session reads it: the 6230, 05.50, on its first board, a whole die with its 128 × 128
/// screen and its keys; its model is one an import keeps.
#[test]
fn the_6230_s_die_is_identified_and_kept() {
    let Some(die) = die_or_skip("the 6230's die identified") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let img = identified(&die, &bytes);
    assert!(img.ok, "{}: {}", die.display(), img.why);
    assert_eq!((img.product.as_str(), img.whole_die), ("RH-12", true));
    assert!(img.version.contains("05.50"), "{}", img.version);
    assert_eq!(img.entry, Some(0x200));
    assert_eq!(img.dsp, ["lle"]);
    let m = img.machine.as_ref().expect("its machine");
    assert_eq!(m.board_id, "rh12-0660");
    assert_eq!((m.face.lcd_w, m.face.lcd_h), (128, 128));
    assert!(m.face.key_count() > 20, "{}", m.fitted);
    assert!(ngfxe_app_shell::intake::Models::read().runs("RH-12"));
}

/// A host that counts the frames handed on and keeps the whole files given its keeper and the snapshots handed it.
#[derive(Default)]
struct Counting {
    now: u64,
    frames: u64,
    written: Vec<(String, Vec<u8>)>,
    snaps: Vec<Vec<u8>>,
}

impl Host for Counting {
    fn wall_us(&self) -> u64 {
        self.now
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _e: PageEvent) {}
    fn frame(&mut self, _header: &FrameHeader, _rgb: &[u8]) {
        self.frames += 1;
    }
    fn pcm(&mut self, _first: u64, _samples: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, p: &Persist<'_>) -> Result<Given, String> {
        self.written.extend(p.with.iter().chain(p.media).cloned());
        Ok(Given::Kept)
    }
    fn job(&mut self, _job: Job) {}
    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        if name.starts_with("snap") {
            self.snaps.push(bytes);
        }
    }
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The phone the app's launcher opens on the die, its folder in `dir`.
fn launch(die: &Path, bytes: &[u8], nand: Option<&Vec<u8>>, dir: &TempDir) -> Launch {
    let img = identified(die, bytes);
    let face = img.machine.expect("its machine").face;
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    let kept = format!("{}/media/upp.nor", dir.path().display());
    let ports = Ports::take(&mut options, Vec::new());
    Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes.to_vec())),
            builtin_signatures: true,
            media: nand
                .iter()
                .map(|b| (MediaSlot("tiku.nand".to_owned()), Ok((*b).clone())))
                .collect(),
            ..SessionInputs::default()
        },
        face,
        map: KeyMap::builtin(),
        dir: dir.path().display().to_string(),
        keep: Some((kept, format!("{}/rtc.txt", dir.path().display()))),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        ports,
    }
}

/// The driver's phone runs the die: frames are handed on, the medium the folder keeps is its NOR (the whole die), and
/// its NAND is the session's second medium, laid from the die's `final.nand` (erased where there is none), kept whole
/// beside the kept die, as it is then, with the first write of the kept state and with each one it changed before.
#[test]
fn the_driver_runs_the_6230() {
    let Some(die) = die_or_skip("the driver runs the 6230") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let nand = std::fs::read(die.with_extension("nand")).ok();
    let dir = TempDir::new("bringup-phone").expect("a scratch directory");
    let kept = format!("{}/media/upp.nor", dir.path().display());
    let mut h = Counting::default();
    let launch = launch(&die, &bytes, nand.as_ref(), &dir);
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    let beside = kept.replace("upp.nor", "upp.nand");
    let laid = p.session().media()[1].1.whole().expect("its NAND").into_owned();
    assert!(
        nand.is_none_or(|n| n == laid),
        "the phone opens with another NAND than the die's"
    );
    for _ in 0..SLICES {
        h.now += 4_000;
        if p.step(&mut h) == Next::Yield && p.may_run_on(&h) {
            p.run_on();
        }
    }
    eprintln!("{} steps, {} frames handed on", p.session().steps(), h.frames);
    assert!(h.frames > 0, "no frame handed on");
    assert_eq!(p.kept_medium().len(), bytes.len(), "the folder keeps the NOR");
    let media: Vec<String> = p.session().media().into_iter().map(|(s, _)| s.0).collect();
    assert_eq!(media.len(), 2, "{media:?}");
    assert!(media[1].ends_with("nand"), "{media:?}");
    // a write of the kept state: the NAND beside the kept die is the session's now
    p.command(PhoneCmd::Persist, &mut h);
    let last = h
        .written
        .iter()
        .rev()
        .find(|(p, _)| *p == beside)
        .map(|(_, b)| b.clone());
    let now = p.session().media()[1].1.whole().map(|b| b.into_owned()).ok();
    assert!(last.is_some() && last == now, "the NAND kept is not the phone's");
    eprintln!(
        "the NAND written {} time(s)",
        h.written.iter().filter(|(p, _)| *p == beside).count()
    );
}

/// A stall the sound queue covers is a debt the paced phone pays back at full speed (its slices longer than 4 ms of
/// guest time until it is back on the line); a load or a resume during one starts from the wall instead (the pacer
/// anchored afresh at the restore's event, at the resume): the slice after either is 4 ms, no burst.
#[test]
fn a_load_or_a_resume_during_a_debt_starts_no_burst() {
    let Some(die) = die_or_skip("no burst after a load or a resume") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let nand = std::fs::read(die.with_extension("nand")).ok();
    let dir = TempDir::new("bringup-debt").expect("a scratch directory");
    let mut h = Counting::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch(&die, &bytes, nand.as_ref(), &dir), &mut h).unwrap());
    // the browser's queue, 1.5 s: a debt up to that
    p.audio_queue(1_500);
    // a guest second on the line: a 4 ms slice a 4 ms wall
    for _ in 0..SLICES {
        h.now += 4_000;
        if p.step(&mut h) == Next::Yield && p.may_run_on(&h) {
            p.run_on();
        }
    }
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    h.now += 4_000;
    let _ = p.step(&mut h);
    let held = h.snaps.last().cloned().expect("a snapshot handed");
    // one step's guest time, steps (4 ms: 104,000)
    let slice = |p: &mut Phone<TcpEndpoint>, h: &mut Counting| {
        let s0 = p.session().steps();
        let _ = p.step(h);
        p.session().steps() - s0
    };
    // back on the line: the wall stands while slices run until the pacer sleeps the lead
    let settle = |p: &mut Phone<TcpEndpoint>, h: &mut Counting| {
        for _ in 0..200 {
            if matches!(p.step(h), Next::Sleep(_)) {
                return;
            }
        }
        panic!("never back on the line");
    };
    // a slice of 4 ms, and how far past its end the sleep skip of a session as the apps hold one may take it (to the
    // next sound tick, 10 ms)
    const FOUR_MS: u64 = 104_000;
    const SKIP: u64 = 260_000;
    // a 800 ms stall, kept as a debt: the next slice runs long
    h.now += 800_000;
    let paid = slice(&mut p, &mut h);
    assert!(paid > FOUR_MS + SKIP, "a debt is paid back at full speed: {paid} steps");
    settle(&mut p, &mut h);
    // the same stall, then a load: from the wall, 4 ms
    h.now += 800_000;
    p.load("held", held.clone(), &mut h);
    let after = slice(&mut p, &mut h);
    assert!(after <= FOUR_MS + SKIP, "a slice after a load: {after} steps");
    settle(&mut p, &mut h);
    // the same stall, then a pause and a resume: from the wall, 4 ms
    h.now += 800_000;
    p.command(PhoneCmd::Pause(true), &mut h);
    p.command(PhoneCmd::Pause(false), &mut h);
    let after = slice(&mut p, &mut h);
    assert!(after <= FOUR_MS + SKIP, "a slice after a resume: {after} steps");
}
