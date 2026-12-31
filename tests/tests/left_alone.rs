// SPDX-License-Identifier: MPL-2.0

//! A phone whose clock is no longer the computer's hears the time by itself, whatever phone it is: the apps' driver
//! (`ngfxe_app_driver::driver`) has the network page it once nobody uses it (its `driver/clock.rs`). What the driver goes
//! by is the phone's own: its display's light put out, its picture standing. So each phone is held to it here. One whose
//! light stays on, or whose idle screen moves, fails its trial.
//!
//! Of each product the newest build with a reference die, started on it as the driver runs it, both clocks the
//! trial's own, the DSP's own code running, the cell without packet data, so that nothing else comes to it. Nothing is
//! pressed.
//!
//! - It registers and has its time from the network ([`SETTLES`]).
//! - The computer sleeps for two hours ([`ASLEEP`]). The phone is told the time once, [`TOLD_BY`] after that at the
//!   latest, and its clock is then the computer's again to a minute ([`OFF`]).
//!
//! Needs each one's die in the die cache; a loud skip without it. The trials of the family in the default bundle are
//! ignored here (the row `left-alone` runs them); the other families' run with their features (the row
//! `features-left-alone`). It prints times, never a byte of the phones' memory.

#![allow(
    clippy::large_stack_frames,
    reason = "a trial: a session's options and inputs on the test thread's stack"
)]

use std::path::Path;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, Next, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::{BuzzerChoice, computer_time};
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::{TestBuild, fail};

/// The family whose trials the default tier's own row runs.
const DEFAULT: &str = "upp";
/// What the network says once it told the phone the time.
const TOLD: &str = "NET  the phone is told the time";
/// The memory beside the die, by its family's slot and its file.
const BESIDE: [(&str, &str); 2] = [("tiku", "tiku.nand"), ("upp-omap1", "ape.nand")];
const BESIDE_FILE: &str = "final.nand";
/// The computer's clock as the trial begins, seconds since 1970.
const BEGINS: i64 = 1_798_624_813;
/// A second, µs.
const S: u64 = 1_000_000;
/// By when a phone has registered.
const REGISTERED_BY: u64 = 120 * S;
/// How long its clock may take to be the network's: a WD2 phone loads its chip's clock as a minute begins \[C:run\].
const SETTLES: u64 = 70 * S;
/// How long the computer sleeps, seconds.
const ASLEEP: i64 = 2 * 60 * 60;
/// By when it is told the time: a light that goes out late, thirty seconds alone, and the next minute's beginning.
const TOLD_BY: u64 = 180 * S;
/// How far its clock may be off, seconds: the phones take whole minutes.
const OFF: i64 = 61;

/// The driver's host: the computer's clock, and what the log says.
#[derive(Default)]
struct Desk {
    wall: u64,
    /// The time the computer slept, seconds.
    slept: i64,
    /// How often the phone was told the time.
    told: usize,
}

impl Host for Desk {
    fn wall_us(&self) -> u64 {
        self.wall
    }
    fn unix(&self) -> i64 {
        BEGINS + (self.wall / S).cast_signed() + self.slept
    }
    fn post(&mut self, _: PageEvent) {}
    fn frame(&mut self, _: &FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16], _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, job: Job) {
        if let Job::Log { lines, .. } = job {
            self.told += lines.iter().filter(|l| l.contains(TOLD)).count();
        }
    }
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The phone and its host.
struct Run {
    p: Box<Phone<TcpEndpoint>>,
    h: Desk,
}

impl Run {
    /// The phone started on the die at `die`, what `family` has beside it with it.
    fn open(die: &Path, family: &str) -> Result<Run, Failed> {
        let mut h = Desk::default();
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.machine.dsp = DspChoice::Lle;
        o.net.cell.clock_again = true;
        o.net.cell.time = computer_time(h.unix(), 0, 0);
        let mut media = Vec::new();
        for (_, slot) in BESIDE.iter().filter(|(f, _)| *f == family) {
            let bytes = std::fs::read(die.with_file_name(BESIDE_FILE)).map_err(fail)?;
            media.push((MediaSlot(String::from(*slot)), Ok(bytes)));
        }
        let launch = Launch {
            options: o,
            inputs: SessionInputs {
                image: Some(Ok(std::fs::read(die).map_err(fail)?)),
                builtin_signatures: true,
                media,
                ..SessionInputs::default()
            },
            face: Face::default(),
            map: KeyMap::builtin(),
            dir: String::from("phone"),
            keep: None,
            as_kept: true,
            replay: None,
            snapshots: Vec::new(),
            sound: true,
            keep_live: false,
            xlat_profiles: Vec::new(),
            xlat_store: None,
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
            ports: Ports::default(),
        };
        let p = Phone::open(launch, &mut h).map_err(|e| fail(format!("the driver's phone: {e:?}")))?;
        Ok(Run { p: Box::new(p), h })
    }

    /// The machine's time, µs.
    fn now(&self) -> u64 {
        self.p.session().status().guest_us
    }

    /// Runs until `done`, `within` µs of the machine's time at most: whether it came.
    fn until(&mut self, within: u64, done: impl Fn(&Run) -> bool) -> Result<bool, Failed> {
        let by = self.now() + within;
        while !done(self) {
            if self.now() >= by {
                return Ok(false);
            }
            match self.p.step(&mut self.h) {
                Next::Sleep(us) => self.h.wall += us,
                Next::Yield => self.h.wall += 1_000,
                Next::Wait => return Err(fail("the driver's phone stopped")),
            }
        }
        Ok(true)
    }

    /// How far the phone's clock is before the computer's, seconds, from an epoch of its own.
    fn before(&self) -> i64 {
        self.p.session().rtc().seconds.cast_signed() - self.h.unix()
    }
}

/// The trial of the build `b` (the module's text).
fn left_alone(c: &mut Checks, b: &TestBuild) -> Result<(), Failed> {
    let t0 = std::time::Instant::now();
    let die = ngfxe_testkit::corpus::die_or_why(b.id).map_err(fail)?;
    let mut r = Run::open(&die, b.family)?;
    let registered = |r: &Run| r.p.session().network().unwrap_or_default().registered;
    c.ok("it registers", r.until(REGISTERED_BY, registered)?)?;
    r.until(SETTLES, |_| false)?;
    let (before, at) = (r.before(), r.now());
    c.eq("told while nothing was owed", r.h.told, 0)?;

    r.h.slept += ASLEEP;
    let told = r.until(TOLD_BY, |r| r.h.told > 0)?;
    let after = (r.now() - at) / S;
    let lit = r.p.session().status().lights.display;
    c.ok(
        &format!("left alone, it is told the time: {told}, after {after} s, its display's light on: {lit}"),
        told,
    )?;
    let right = |r: &Run| (r.before() - before).abs() <= OFF;
    let is = r.until(SETTLES, right)?;
    let off = r.before() - before;
    c.ok(&format!("its clock is {off} s from the computer's"), is)?;
    r.until(5 * S, |_| false)?;
    c.eq("told so often", r.h.told, 1)?;
    say(&format!(
        "left_alone {}: told {after} s after the computer woke, its clock then {off} s off; {:.0} s of host time",
        b.id,
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// Of each product the newest build with a reference die, in the catalogue's order: a build without one can be in no die
/// cache, and a product may list its newest first.
fn phones() -> Vec<TestBuild> {
    let mut out: Vec<TestBuild> = Vec::new();
    let all = ngfxe_tests::builds().trialled().lle();
    for b in all.iter().filter(|b| b.build.reference_die().is_some()) {
        match out.iter_mut().find(|x| x.product.designator == b.product.designator) {
            Some(x) => *x = *b,
            None => out.push(*b),
        }
    }
    out
}

fn main() {
    let trials: Vec<Trial> = phones()
        .into_iter()
        .map(|b| {
            let name = format!(
                "{}: the {} left alone hears the time after the computer slept",
                b.family, b.id
            );
            trial::on_die(&name, b.id, b.family == DEFAULT, move |c| left_alone(c, &b))
        })
        .collect();
    trial::run(trials);
}
