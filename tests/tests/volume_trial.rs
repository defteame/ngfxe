// SPDX-License-Identifier: MPL-2.0

//! Each phone's sounds at the level its own setting gives them (`ngfxe_pmic_uem::level`), on the tested UPP builds'
//! dies: firmware trials, `--ignored`, run by the long tier's step `volume` or by hand; loud skips without the dies.
//! `NGFXE_BUILDS` narrows the builds.
//!
//! Each build runs on LLE from power-on at the settings it comes with. At the idle screen a key tone (`1`), a call
//! rung and answered, its volume one step quieter, the call ended; then the loudest profile from the power key's list
//! (the fourth row under Switch off!: Outdoor, the 2300's and the 3100's Loud; the 1600's power key is its End key)
//! and the key tone again. Checked:
//!
//! - at the defaults, each sound leaves the power chip on the way out and at the code the board's volume references
//!   name (`ngfxe_desc::companion::uem::VolumeRef`, the rows' source). The rows are the board's: on a build being
//!   brought up, one that writes another code is said and goes on (the 6020's 03.52 opens a call at code 2, its 05.22
//!   at the row's 8);
//! - the call's volume key moves the call's code by one step;
//! - in the loud profile the key tone goes out at another code, and plays louder by that code's gain over the
//!   default's, within 1 dB: its loudest sample against the default's, the DSP's words being the same at every code.
//!
//! It prints only steps, codes and levels.

use ngfxe_desc::companion::uem::{SoundOutput, VolumeRef};
use ngfxe_desc::{CompanionSetup, KeyFunction};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::{GuestDuration, RunStop, Session};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_pmic_uem::level::{self, Output, SoundOut};
use std::fmt::Debug;

use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::{fail, session};

/// The mixer's rate: samples a second.
const RATE: u64 = 16_000;
/// The idle screen, from power-on, on every build (by ~325 M steps; the start-up tune over).
const IDLE_MS: u64 = 27_000;
/// The most steps between two looks at the power chip's registers (about 10 ms).
const LOOK: u64 = 260_000;
/// The shortest sound measured.
const SOUND_MS: u64 = 50;
/// Left out at each end of a sound, where its code or its words change.
const EDGE_MS: u64 = 10;

/// A session from power-on, its sound and its way out at each look.
struct Run {
    s: Session,
    hz: u64,
    pcm: Vec<i16>,
    /// The way out from each look's step on: `(step, way out)`, a row a change.
    outs: Vec<(u64, Option<SoundOut>)>,
}

impl Run {
    fn open(build: &str) -> Result<Run, Failed> {
        let die = ngfxe_tests::die(build).ok_or_else(|| fail("the die vanished"))?;
        let s = session::open(&die, |o, _| {
            o.machine.dsp = DspChoice::Lle;
            o.run.interactive = true;
        })?;
        Ok(Run {
            hz: s.machine_hz(),
            s,
            pcm: Vec::new(),
            outs: Vec::new(),
        })
    }

    fn steps(&self, ms: u64) -> u64 {
        ms * self.hz / 1000
    }

    fn ms(&self, step: u64) -> u64 {
        step * 1000 / self.hz
    }

    fn now(&self) -> u64 {
        self.s.steps()
    }

    fn sound_out(&self) -> Option<SoundOut> {
        ngfxe_tests::rig::upp_of(self.s.assembled())
            .fab()
            .devs()
            .uem()
            .sound_out()
    }

    /// Runs to step `to`, looking at the way out every [`LOOK`] steps and taking the sound.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.now() < to {
            let n = (to - self.now()).min(LOOK);
            match self.s.run(GuestDuration::Steps(n)) {
                RunStop::Budget => {}
                other => return Err(fail(format!("the session stopped at step {}: {other:?}", self.now()))),
            }
            self.s.drain_audio(&mut self.pcm);
            let o = self.sound_out();
            if self.outs.last().is_none_or(|l| l.1 != o) {
                self.outs.push((self.now(), o));
            }
        }
        Ok(())
    }

    fn wait(&mut self, ms: u64) -> Result<(), Failed> {
        let to = self.now() + self.steps(ms);
        self.run_to(to)
    }

    fn has(&self, name: &str) -> bool {
        self.s.keypad().is_some_and(|p| p.keys.iter().any(|k| k.name == name))
    }

    /// The name of the key that switches the phone off (the 1600's End key).
    fn power(&self) -> Result<&'static str, Failed> {
        self.s
            .keypad()
            .and_then(|p| p.with(KeyFunction::Power))
            .map(|(_, k)| k.name)
            .ok_or_else(|| fail("the keypad has no power key"))
    }

    /// Presses `name` for 120 ms, then waits 700 ms for the phone to answer.
    fn key(&mut self, name: &str) -> Result<(), Failed> {
        let pad = self.s.keypad().ok_or_else(|| fail("the board has no keypad"))?;
        let key = pad
            .keys
            .iter()
            .position(|k| k.name == name)
            .and_then(|i| u16::try_from(i).ok())
            .map(KeyId)
            .ok_or_else(|| fail(format!("the keypad has no {name}")))?;
        self.s.command(Command::Key { key, down: true });
        self.wait(120)?;
        self.s.command(Command::Key { key, down: false });
        self.wait(700)
    }

    /// The first stretch from step `from` on whose way out `want` holds for at least [`SOUND_MS`]: its way out and
    /// its loudest sample, [`EDGE_MS`] off each end.
    fn first(&self, from: u64, want: impl Fn(&SoundOut) -> bool) -> Option<(SoundOut, u16)> {
        let at = |step: u64| usize::try_from(step * RATE / self.hz).unwrap_or(usize::MAX);
        self.outs.iter().enumerate().find_map(|(i, &(step, o))| {
            let o = o.filter(|o| step >= from && want(o))?;
            let end = self.outs.get(i + 1).map_or(self.now(), |n| n.0);
            if end - step < self.steps(SOUND_MS) {
                return None;
            }
            let (a, b) = (at(step + self.steps(EDGE_MS)), at(end - self.steps(EDGE_MS)));
            let peak = self
                .pcm
                .get(a..b.min(self.pcm.len()))?
                .iter()
                .map(|x| x.unsigned_abs())
                .max()?;
            (peak > 0).then_some((o, peak))
        })
    }
}

/// The model's output of a descriptor's.
const fn output(o: SoundOutput) -> Output {
    match o {
        SoundOutput::Ear => Output::Ear,
        SoundOutput::Hf => Output::Hf,
        SoundOutput::Xear => Output::Xear,
        SoundOutput::Pa => Output::Pa,
        SoundOutput::Loudspeaker => Output::Loudspeaker,
    }
}

/// The volume references of `build`'s boards (a product's boards share them): the first board's that has them.
fn refs(build: &str) -> Vec<&'static VolumeRef> {
    let Some((p, _)) = ngfxe_catalogue::CATALOGUE.build(build) else {
        return Vec::new();
    };
    p.boards
        .iter()
        .map(|b| {
            b.step_node
                .companions
                .iter()
                .filter_map(|c| match c.setup {
                    CompanionSetup::Uem(s) => Some(s.volume.iter()),
                    CompanionSetup::Unrecorded(_) => None,
                })
                .flatten()
                .collect::<Vec<_>>()
        })
        .find(|r| !r.is_empty())
        .unwrap_or_default()
}

/// The reference of `sound`, as a way out.
fn reference(refs: &[&VolumeRef], sound: &str) -> Option<SoundOut> {
    refs.iter().find(|r| r.name == sound).and_then(|r| {
        Some(SoundOut {
            output: output(r.output),
            mic: r.mic.value()?,
            code: r.code.value()?,
        })
    })
}

/// A key tone's way out: the earpiece, the microphone off, a code short of the fade's F.
fn key_tone(o: &SoundOut) -> bool {
    o.output == Output::Ear && !o.mic && o.code < 15
}

/// A sound at its default against the board's reference: binding on a verified build; on one being brought up a
/// difference is said, and the trial goes on.
fn at_default<T: PartialEq + Debug>(
    c: &mut Checks,
    build: &str,
    verified: bool,
    what: &str,
    got: T,
    want: T,
) -> Result<(), Failed> {
    if verified || got == want {
        return c.eq(what, got, want);
    }
    say(&format!(
        "volume {build}: {what}: {got:?}, the board's reference {want:?}: it plays by its own code (being brought up)"
    ));
    Ok(())
}

#[allow(
    clippy::disallowed_methods,
    reason = "the key tones' levels in dB: a test's analysis in floating point, never the machine's"
)]
fn one(build: &str, verified: bool, c: &mut Checks) -> Result<(), Failed> {
    let refs = refs(build);
    c.ok("the board names its sounds' references", !refs.is_empty())?;
    let mut r = Run::open(build)?;
    r.run_to(r.steps(IDLE_MS))?;

    // a phone without Send and End keys (the 2300) answers and ends a call with its Navi key, and clears with C
    let send = if r.has("send") { "send" } else { "select" };
    let hang = if r.has("end") { "end" } else { "select" };
    let clear = if r.has("end") { "end" } else { "clear" };

    // the key tone at the defaults
    let at = r.now();
    r.key("1")?;
    let quiet = r.first(at, key_tone).ok_or_else(|| fail("no key tone"))?;
    r.key(clear)?;
    r.wait(1_000)?;
    at_default(
        c,
        build,
        verified,
        "the key tone at the default",
        Some(quiet.0),
        reference(&refs, "key tones"),
    )?;

    // a call rung, answered, one step quieter
    let at = r.now();
    r.s.command(Command::CallIn {
        from: String::from("+15551234"),
    });
    // the 1600's ringing tone rises to its code over its first 6 s
    r.wait(12_000)?;
    let ring = reference(&refs, "ringing tone");
    if let Some(want) = ring {
        // its lead-in goes out at another code, silent; the ring holds the reference's
        let got = r.first(at, |o| o.output == want.output && !o.mic && o.code == want.code);
        at_default(
            c,
            build,
            verified,
            "the ringing tone at the default",
            got.map(|g| g.0),
            Some(want),
        )?;
    }
    let at = r.now();
    r.key(send)?;
    r.wait(3_000)?;
    let call = reference(&refs, "a call").ok_or_else(|| fail("no call reference"))?;
    // the 5140 opens the call on its loudspeaker's amplifier for 0.4 s
    let got = r.first(at, |o| o.mic && o.output == Output::Ear).map(|g| g.0);
    at_default(c, build, verified, "the call at the default", got, Some(call))?;
    let opened = got.map_or(call.code, |g| g.code);
    // the side key, else the Navi key's left, else (the 1100) its scroll key's down
    let quieter = ["voldown", "left", "down"]
        .into_iter()
        .find(|k| r.has(k))
        .ok_or_else(|| fail("the keypad has no key for a quieter call"))?;
    let at = r.now();
    r.key(quieter)?;
    // the 2300's volume bar stays 2 s, and the Navi key's press while it shows only closes it
    r.wait(3_000)?;
    let stepped = r
        .first(at, |o| o.mic && o.output == Output::Ear && o.code != opened)
        .map(|g| g.0.code);
    c.eq("the call one step quieter", stepped, Some(opened + 1))?;
    r.key(hang)?;
    r.wait(2_000)?;

    // the loudest profile, and the key tone in it
    let select = if r.has("select") { "select" } else { "lsk" };
    for k in [r.power()?, "down", "down", "down", "down", select] {
        r.key(k)?;
    }
    r.wait(2_000)?;
    let at = r.now();
    r.key("1")?;
    let loud = r
        .first(at, key_tone)
        .ok_or_else(|| fail("no key tone in the loud profile"))?;
    r.key(clear)?;
    let want = level::gain_db(loud.0.output, loud.0.code) - level::gain_db(quiet.0.output, quiet.0.code);
    let got = 20.0 * (f64::from(loud.1) / f64::from(quiet.1)).log10();
    say(&format!(
        "volume {build}: key tone at code {} peak {}, in the loud profile at code {} peak {}: {got:+.2} dB for {want:+} \
         dB",
        quiet.0.code, quiet.1, loud.0.code, loud.1
    ));
    c.ok(
        "the loud profile moves the key tone's code",
        loud.0.code != quiet.0.code,
    )?;
    c.ok(
        "the key tone louder by its code's gain, within 1 dB",
        (got - f64::from(want)).abs() <= 1.0,
    )?;
    say(&format!("volume {build}: done at {} ms", r.ms(r.now())));
    Ok(())
}

fn main() {
    let builds = ngfxe_tests::builds().family("upp").trialled().lle().selected();
    let mut trials = Vec::new();
    for b in builds.iter() {
        let id = b.build.id;
        let verified = b.verified();
        let name = format!("volume {id}: each sound at the level its setting gives it");
        trials.push(trial::on_die(&name, id, true, move |c: &mut Checks| {
            one(id, verified, c)
        }));
    }
    trial::run_within_jobs(trials);
}
