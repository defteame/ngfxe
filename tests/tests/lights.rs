// SPDX-License-Identifier: MPL-2.0

//! The lights each phone shows at known moments, sampled every half million steps (about 19 ms) of a session opened as
//! an app opens one. On every phone the session's `Lights` events, folded as they come, equal the lights the session
//! reads at every look.
//!
//! Firmware trials (the default tier), skipped without the dies. `NGFXE_BUILDS` and `NGFXE_LIGHTS_BUILDS` (each a
//! comma list) narrow the builds.

use ngfxe_emu_session::surface::{Light, LightKind};
use std::collections::BTreeMap;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::{GuestDuration, RunStop, Session};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::LightsCase as Case;
use ngfxe_tests::{die, fail, session};

/// Steps between two looks at the lights.
const LOOK: u64 = 500_000;
/// A plain phone's run: power-on to its idle screen.
const PLAIN_RUN: u64 = 400_000_000;
/// When the call for the phone with grips comes, and how long it rings before the run ends.
const CALL_AT: u64 = 420_000_000;
const RING: u64 = 160_000_000;
/// When a torch phone's key is pressed (at its idle screen, about 20 s in), how long it is held, and how long the run
/// looks on after the release: the NPL-5's `#` about 1.2 s (the firmware lights the torch after 0.8 s), the RH-18's `C`
/// about 3 s, past the 1.5 s a short press lights it for.
const HASH_AT: u64 = 520_000_000;
const HASH_HOLD: u64 = 30_000_000;
const C_HOLD: u64 = 78_000_000;
const AFTER: u64 = 52_000_000;

/// A session on `build`'s die as an app opens one: HLE (the stand-in behind the MDI), or LLE with `lle` (the only
/// choice of the RH-37 and the RM-30).
fn open(build: &str, lle: bool) -> Result<Session, Failed> {
    let path = die(build).ok_or_else(|| fail("the die vanished"))?;
    session::open(&path, |o, _| {
        if lle {
            o.machine.dsp = DspChoice::Lle;
        }
        o.run.interactive = true;
    })
}

/// Whether `build`'s MCU lays its DSP's program into the shared banks itself (the later form of the DSP region,
/// `ngfxe_fw_mcu::dsp::late`, the 2300's): the HLE map holds no banks, and its MCU stops at its first write to them, so
/// the phone opens on the DSP's own code, as an app opens it.
fn lays_dsp_program(build: &str) -> bool {
    die(build)
        .and_then(|p| std::fs::read(p).ok())
        .is_some_and(|nor| ngfxe_fw_mcu::dsp::late::list_of(&nor).is_some())
}

/// Runs `s` to step `to`, handing its lights to `look` every [`LOOK`] steps; returns how many looks found the folded
/// [`Event::Lights`] differing from the session's lights.
fn run_looking(s: &mut Session, to: u64, look: &mut dyn FnMut(u64, &[Light])) -> Result<usize, Failed> {
    let mut said: BTreeMap<String, u8> = s.lights().iter().map(|l| (l.id.to_owned(), l.level)).collect();
    let mut apart = 0;
    while s.steps() < to {
        let n = (to - s.steps()).min(LOOK);
        match s.run(GuestDuration::Steps(n)) {
            RunStop::Budget | RunStop::Off => {}
            other => return Err(fail(format!("the session stopped at step {}: {other:?}", s.steps()))),
        }
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
        for e in ev {
            if let Event::Lights(changes) = e {
                for c in changes {
                    said.insert(c.light, c.level);
                }
            }
        }
        let l = s.lights();
        apart += usize::from(l.iter().any(|l| said.get(l.id) != Some(&l.level)));
        look(s.steps(), &l);
    }
    Ok(apart)
}

fn level(l: &[Light], id: &str) -> u8 {
    l.iter().find(|x| x.id == id).map_or(0, |x| x.level)
}

/// A phone with only a display light and a keypad light (RH-20, RM-37, NHL-4JX), neither signalling: the display's
/// light comes on between power-on and the idle screen, and the keypad's always equals it (one output lights both).
fn plain(build: &str, gated: bool, c: &mut Checks) -> Result<(), Failed> {
    // a program of the later DSP generation (the 6020's) runs on its own code alone: the stand-in refuses its MDI;
    // a die whose MCU lays its DSP's program into the shared banks (the 2300's) opens on its own code too
    let later = lays_dsp_program(build)
        || !ngfxe_tests::builds()
            .trialled()
            .first_dsp_generation()
            .ids()
            .contains(&build);
    let mut s = open(build, later)?;
    let ids: Vec<&str> = s.lights().iter().map(|l| l.id).collect();
    c.eq("its lights", ids, Vec::from(["display", "keypad"]))?;
    c.ok(
        "none signals",
        s.lights()
            .iter()
            .all(|l| matches!(l.kind, LightKind::Display | LightKind::Keypad)),
    )?;
    let (mut lit, mut apart, mut keypad_on) = (0u32, Vec::new(), None);
    let unsaid = run_looking(&mut s, PLAIN_RUN, &mut |step, l| {
        let (d, k) = (level(l, "display"), level(l, "keypad"));
        lit += u32::from(d != 0);
        if k != 0 && keypad_on.is_none() {
            keypad_on = Some(step);
        }
        // a gated keypad light is apart only until the start-up first sets its line
        if d != k && !(gated && keypad_on.is_none()) {
            apart.push(step);
        }
    })?;
    if gated {
        say(&format!(
            "lights {build}: the keypad's light first on at step {keypad_on:?}"
        ));
        c.ok("the keypad's light comes on with the display's", keypad_on.is_some())?;
    }
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        unsaid,
        0,
    )?;
    say(&format!(
        "lights {build}: the display lit at {lit} of {} looks",
        PLAIN_RUN / LOOK
    ));
    c.ok("the display's light comes on from power-on to the idle screen", lit > 0)?;
    c.eq(
        "the looks at which the keypad's light is not the display's",
        apart,
        Vec::new(),
    )
}

/// The RH-37: the display's and keypad's lights and eight signalling grip channels. While a call rings the firmware
/// plays the grips (every channel lit at some moment; all four yellow at one moment, green alone at another) and
/// switches the keypad's pair off with GenIO 19 while the display stays lit, so the keypad cannot sit on DLIGHT alone
/// (`tests/golden/moves/2026-10-19-rh37-lights.moves`).
fn grips(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let mut s = open(build, true)?;
    let list = s.lights();
    let ids: Vec<&str> = list.iter().map(|l| l.id).collect();
    let grip_ids: Vec<&'static str> = list
        .iter()
        .filter(|l| l.kind == LightKind::Signal)
        .map(|l| l.id)
        .collect();
    c.eq("its lights", ids.len(), 10)?;
    c.eq("its first two", ids[..2].to_vec(), Vec::from(["display", "keypad"]))?;
    c.eq("its grip channels", grip_ids.len(), 8)?;
    let mut unsaid = run_looking(&mut s, CALL_AT, &mut |_, _| {})?;
    s.command(Command::CallIn {
        from: String::from("+15551234"),
    });
    let (mut ever, mut yellow, mut green, mut dark_keys) = (vec![false; 8], None, None, None);
    unsaid += run_looking(&mut s, CALL_AT + RING, &mut |step, l| {
        for (i, id) in grip_ids.iter().enumerate() {
            ever[i] |= level(l, id) != 0;
        }
        let lit = |id: &&str| level(l, id) != 0;
        let (reds, greens): (Vec<&str>, Vec<&str>) = grip_ids.iter().partition(|id| id.ends_with(".red"));
        if yellow.is_none() && grip_ids.iter().all(lit) {
            yellow = Some(step);
        }
        if green.is_none() && greens.iter().all(lit) && !reds.iter().any(lit) {
            green = Some(step);
        }
        if dark_keys.is_none() && level(l, "display") != 0 && level(l, "keypad") == 0 {
            dark_keys = Some(step);
        }
    })?;
    say(&format!(
        "lights {build}: ringing from step {CALL_AT}: every grip lit {}, yellow at {yellow:?}, green at {green:?}, \
         the keypad dark with the display lit at {dark_keys:?}",
        ever.iter().all(|e| *e)
    ));
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        unsaid,
        0,
    )?;
    c.ok("every grip channel lit while it rings", ever.iter().all(|e| *e))?;
    c.ok("the four grips red and green at once (yellow)", yellow.is_some())?;
    c.ok("the four grips green alone", green.is_some())?;
    c.ok(
        "the keypad's pair dark with the display lit (GenIO 19 low): the firmware switches it off",
        dark_keys.is_some(),
    )
}

/// A phone with a torch: the display's and keypad's lights and the torch, none signalling. The torch is dark to the
/// idle screen and lights at full while the key is held; the keypad's light equals the display's throughout (one output
/// lights both). On the NPL-5 the key is `#`, and the torch stays lit after the release (3.17 switches it through
/// `DriverR` bit 5). On the RH-18 it is `C`, and the torch goes dark with the release (8.11 switches it by its level,
/// `LightOutput::KlightLevel`), at any level above 0.
fn torch(build: &str, held: bool, c: &mut Checks) -> Result<(), Failed> {
    let (name, hold) = if held { ("clear", C_HOLD) } else { ("#", HASH_HOLD) };
    let mut s = open(build, true)?;
    let list = s.lights();
    let ids: Vec<&str> = list.iter().map(|l| l.id).collect();
    let kinds: Vec<LightKind> = list.iter().map(|l| l.kind).collect();
    c.eq("its lights", ids, Vec::from(["display", "keypad", "torch"]))?;
    c.eq(
        "their kinds",
        kinds,
        Vec::from([LightKind::Display, LightKind::Keypad, LightKind::Torch]),
    )?;
    let pad = s.keypad().ok_or_else(|| fail("the board has no keypad"))?;
    let key = pad
        .keys
        .iter()
        .position(|k| k.name == name)
        .and_then(|i| u16::try_from(i).ok())
        .map(KeyId)
        .ok_or_else(|| fail(format!("the keypad has no {name}")))?;
    let (mut before, mut apart) = (0u32, Vec::new());
    let mut unsaid = run_looking(&mut s, HASH_AT, &mut |step, l| {
        before += u32::from(level(l, "torch") != 0);
        if level(l, "display") != level(l, "keypad") {
            apart.push(step);
        }
    })?;
    s.command(Command::Key { key, down: true });
    let (mut lit_at, mut last_lit) = (None, 0);
    let mut look = |step: u64, l: &[Light]| {
        let t = level(l, "torch");
        if t != 0 {
            last_lit = step;
        }
        if lit_at.is_none() && (t == 100 || (held && t != 0)) {
            lit_at = Some(step);
        }
        if level(l, "display") != level(l, "keypad") {
            apart.push(step);
        }
    };
    unsaid += run_looking(&mut s, HASH_AT + hold, &mut look)?;
    s.command(Command::Key { key, down: false });
    unsaid += run_looking(&mut s, HASH_AT + hold + AFTER, &mut look)?;
    let after = level(&s.lights(), "torch");
    say(&format!(
        "lights {build}: {name} held from step {HASH_AT}: the torch lit from {lit_at:?} to {last_lit}, {after} % at the \
         run's end"
    ));
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        unsaid,
        0,
    )?;
    c.eq("the looks with the torch lit before the key is held", before, 0)?;
    c.ok(
        "the torch lit while the key is held",
        lit_at.is_some_and(|at| at <= HASH_AT + hold),
    )?;
    c.ok("the torch lit to the release", last_lit + LOOK >= HASH_AT + hold)?;
    c.eq("the torch after the release", after, if held { 0 } else { 100 })?;
    c.eq(
        "the looks at which the keypad's light is not the display's",
        apart,
        Vec::new(),
    )
}

fn main() {
    let mut trials = Vec::new();
    // one build of each phone, each with its case (the `lights` field in `ngfxe_tests::builds::upp`)
    let all = ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .selected()
        .named_by("NGFXE_LIGHTS_BUILDS")
        .having(|f| f.lights.as_ref());
    for b in all {
        let (build, case) = (b.name, *b.pins);
        let name = match case {
            Case::Grips => {
                format!("lights {build}: its list, and while a call rings its grips played and its keypad switched off")
            }
            Case::Torch => format!("lights {build}: its list, and the torch lit by holding # and staying lit"),
            Case::HeldTorch => format!("lights {build}: its list, and the torch lit while C is held"),
            Case::Plain => {
                format!("lights {build}: its list, the display's and the keypad's, lit together from power-on")
            }
            Case::Gated => {
                format!("lights {build}: its list, the keypad's light with the display's once the start-up sets it")
            }
        };
        trials.push(trial::on_die(&name, build, false, move |c| {
            match case {
                Case::Grips => grips(build, c)?,
                Case::Torch => torch(build, false, c)?,
                Case::HeldTorch => torch(build, true, c)?,
                Case::Plain => plain(build, false, c)?,
                Case::Gated => plain(build, true, c)?,
            }
            Ok(())
        }));
    }
    trial::run_within_jobs(trials);
}
