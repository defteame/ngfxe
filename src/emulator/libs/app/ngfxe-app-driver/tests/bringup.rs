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

/// A host that counts the frames handed on and keeps the whole files given its keeper.
#[derive(Default)]
struct Counting {
    now: u64,
    frames: u64,
    written: Vec<(String, Vec<u8>)>,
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
    fn persist(&mut self, _p: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Write { path, bytes } = job {
            self.written.push((path, bytes));
        }
    }
    fn download(&mut self, _name: &str, _bytes: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The driver's phone runs the die: frames are handed on, the medium the folder keeps is its NOR (the whole die), and
/// its NAND is the session's second medium, laid from the die's `final.nand` (erased where there is none), written
/// whole beside the kept die as the phone opens and again, as it is then, at each write of the kept state.
#[test]
fn the_driver_runs_the_6230() {
    let Some(die) = die_or_skip("the driver runs the 6230") else {
        return;
    };
    let bytes = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let nand = std::fs::read(die.with_extension("nand")).ok();
    let img = identified(&die, &bytes);
    let face = img.machine.expect("its machine").face;
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    let dir = TempDir::new("bringup-phone").expect("a scratch directory");
    let kept = format!("{}/media/upp.nor", dir.path().display());
    let ports = Ports::take(&mut options, Vec::new());
    let launch = Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes.clone())),
            builtin_signatures: true,
            media: nand
                .iter()
                .map(|b| (MediaSlot("tiku.nand".to_owned()), Ok(b.clone())))
                .collect(),
            ..SessionInputs::default()
        },
        face,
        map: KeyMap::builtin(),
        dir: dir.path().display().to_string(),
        keep: Some((kept.clone(), format!("{}/rtc.txt", dir.path().display()))),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        ports,
    };
    let mut h = Counting::default();
    let mut p = Box::new(Phone::<TcpEndpoint>::open(launch, &mut h).unwrap());
    // its SIM card's contents and its NAND, written whole beside the kept die as it opens: the die's own where it has one
    let (sim, beside) = (kept.replace("upp.nor", "upp.sim"), kept.replace("upp.nor", "upp.nand"));
    let paths: Vec<&str> = h.written.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, [sim.as_str(), beside.as_str()]);
    if let Some(n) = &nand {
        assert!(h.written[1].1 == *n, "the NAND kept is not the die's");
    }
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
