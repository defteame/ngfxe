// SPDX-License-Identifier: MPL-2.0

//! A call on a Bluetooth headset, on each of the WD2 phones (the 7610 and the 6600, [`PHONES`]). Needs `--features wd2`
//! and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a
//! loud skip of the phone without it.
//!
//! The die its build pins, started for the first time as an app starts it, with the network on the air and the DSP's own
//! code running (LLE mode), and *ngfxe Headset* beside it ([`Computer::with_headset`]). Every key waits for the view it is
//! meant for. The trials hold:
//!
//! - Bluetooth goes on by the menu, the phone's search finds the headset, and the two are paired by its code;
//! - the phone's *Connect* opens a line to it, by the one profile the phone asks for, Hands-Free;
//! - a call rings at the headset, and its button takes it: the phone answers and the voice link comes up. The far end
//!   gives back what it hears, so over [`TALK`] the headset's own microphone is heard on it, there and back, none of it
//!   an old round of itself and no level in the phrase's pauses, which are exact zeros, while the network takes a speech
//!   frame of the phone's every 20 ms, each passing its check;
//! - the button again ends the call: the phone clears it, and the voice link is gone.
//!
//! It prints the counts, never a pixel or a sample. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_emu_proto::api::Command;
use ngfxe_pc::bluetooth::{Event, Heard};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::voice::{STALE_MOST, held, stale};
use ngfxe_tests::wd2::pc::Computer;
use ngfxe_tests::wd2::phone::{HOLD, Phone, SOFT, SOFT_KEYS, Said, Start, panel_took_all, place};
use ngfxe_tests::wd2::{BUILD, PHONES};
use ngfxe_tests::{fail, read_image};

/// The first start's messages have come and gone by then, and no key meets them.
const SETTLED: u64 = 45 * SECOND;
/// How long the phone may take for each of its steps.
const DONE_BY: u64 = 60 * SECOND;
/// Who calls: the network's echo test, which sounds for a second and then gives back what the phone sends.
const PEER: &str = "+15550100";
/// How long the call is listened to: a round of the phrase the microphone hears, with its pauses, ...
const TALK: u64 = 10 * SECOND;
/// ... from so long after the phone answers: the echo test's own sound is over, and so are the 7610's first six seconds
/// on the speech channel, in which it hands its coder a constant for a faint noise, at a headset and in an ordinary call
/// alike, and the coder makes a level of some \[C:run\].
const SETTLES: u64 = 8 * SECOND;
/// Speech frames a second on a full-rate channel.
const SPEECH: u64 = 50;
/// A block of 10 ms counts as heard above this RMS (full scale 32767) \[S\].
const HEARD_RMS: f64 = 100.0;
/// Blocks heard in [`TALK`] for the microphone to count as heard.
const HEARD: usize = 50;

/// What the headset told so far.
fn told(p: &Phone) -> &[Event] {
    p.pc.as_deref().map_or(&[], |pc| &pc.calls[..])
}

/// Runs until the headset has told `what`, for at most [`DONE_BY`].
fn tells(p: &mut Phone, what: Heard) -> Result<(), Failed> {
    let what = Event::Headset(what);
    p.until(&format!("at the headset: {what}"), DONE_BY, |p| told(p).contains(&what))
}

/// Runs until the network has said a line that starts with `line` since step `from`.
fn says(p: &mut Phone, from: u64, line: &str) -> Result<(), Failed> {
    p.until(&format!("{line:?}"), DONE_BY, |p| {
        p.heard(from, |s| matches!(s, Said::Net(l) if l.starts_with(line)))
    })
}

/// Whether a call's sound goes over the headset: the phone brings it there for its ringing too, or for a key's tone.
fn sounds(p: &Phone) -> bool {
    let last = told(p).iter().rev().find_map(|e| match e {
        Event::Headset(Heard::Voice(on)) => Some(*on),
        _ => None,
    });
    last == Some(true)
}

/// Presses the headset's button, and the step.
fn button(p: &mut Phone) -> Result<u64, Failed> {
    let headset = p.pc.as_mut().and_then(|pc| pc.headset());
    if headset.is_some_and(|h| h.press()) {
        Ok(p.at())
    } else {
        Err(fail("the phone has no line to the headset"))
    }
}

/// The phone's speech frames the network took, and how many of them failed their check.
fn speech(p: &Phone) -> Result<(u32, u32), Failed> {
    let cell = match p.f.s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => n.fab().d.lle.as_deref().and_then(|l| l.cell.as_deref()),
        _ => None,
    };
    let st = cell.ok_or_else(|| fail("no cell on the air"))?.bts.stats();
    Ok((st.ul_speech, st.ul_speech_bad))
}

/// Runs [`TALK`]: how many blocks of 10 ms are heard in it, how much of it is an old round of itself, and how many blocks
/// stand at a level.
fn listens(p: &mut Phone) -> Result<(usize, f64, usize), Failed> {
    let mut pcm = Vec::new();
    p.f.s.drain_audio(&mut pcm);
    pcm.clear();
    p.on(TALK)?;
    p.f.s.drain_audio(&mut pcm);
    let block = ngfxe_part_audio::AUDIO_RATE as usize / 100;
    let rms = |b: &[i16]| (b.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / block as f64).sqrt();
    let heard = pcm.chunks_exact(block).filter(|b| rms(b) > HEARD_RMS).count();
    Ok((heard, stale(&pcm), held(&pcm)))
}

/// The call (the module's text).
fn a_call(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let start = Start {
        heard: true,
        speaks: true,
        ..Start::default()
    };
    let mut p = Phone::open("wd2_headset", read_image(build)?, start)?;
    p.answers(build)?;
    p.on(SETTLED)?;
    let pc = Computer::with_headset(&p.f.s);
    p.meets(pc);
    // a known fault keeps the 7610's Bluetooth off now and then: a second On is its reserve, the 6600 has none
    if build == BUILD {
        p.bluetooth_on_or_again(build)?;
    } else {
        p.bluetooth_on(build)?;
    }

    // the paired devices, none yet: Options, New paired device; the headset is the first found
    p.keys("right lsk")?;
    p.finds(build, "select")?;
    p.press("lsk", HOLD)?;
    p.until_drawn(
        "the question for the code",
        DONE_BY,
        SOFT_KEYS,
        SOFT[place(build)?].empty,
    )?;
    for _ in 0..4 {
        p.press("0", HOLD)?;
        p.on(SECOND / 2)?;
    }
    p.press("lsk", HOLD)?;
    p.until("a pairing with the headset", DONE_BY, |p| {
        told(p).iter().any(|e| matches!(e, Event::Paired { .. }))
    })?;
    p.on(5 * SECOND)?;
    // Options, Connect
    p.keys("lsk down")?;
    p.press("select", HOLD)?;
    tells(&mut p, Heard::Connected)?;
    p.on(3 * SECOND)?;
    p.press("end", HOLD)?;
    p.on(2 * SECOND)?;

    let called = p.at();
    p.give(Command::CallIn {
        from: String::from(PEER),
    });
    says(&mut p, called, "NET  the phone rings")?;
    tells(&mut p, Heard::Ring)?;
    let pressed = button(&mut p)?;
    says(&mut p, pressed, "NET  the phone answers")?;
    p.until("the call's sound at the headset", DONE_BY, sounds)?;
    p.on(SETTLES)?;
    let from = speech(&p)?;
    let (heard, old, level) = listens(&mut p)?;
    let to = speech(&p)?;
    let (taken, bad) = (to.0 - from.0, to.1 - from.1);
    c.ok(
        &format!("the headset hears its microphone come back: {heard} blocks of 10 ms"),
        heard > HEARD,
    )?;
    c.ok(
        &format!("what it hears is new sound: {old:.3} of it as a round before"),
        old < STALE_MOST,
    )?;
    c.eq("blocks of 10 ms at a level", level, 0)?;
    c.ok(
        &format!("the network has the phone's speech: {taken} frames taken, {bad} failing their check"),
        bad == 0 && u64::from(taken) + 1 >= TALK / SECOND * SPEECH,
    )?;
    let ended = p.heard(
        called,
        |s| matches!(s, Said::Net(l) if l.starts_with("NET  call cleared")),
    );
    c.ok("the call is up, its sound at the headset", !ended && sounds(&p))?;

    let pressed = button(&mut p)?;
    says(&mut p, pressed, "NET  call cleared by the phone")?;
    p.until("the headset silent again", DONE_BY, |p| !sounds(p))?;
    p.on(3 * SECOND)?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!("wd2: a call on the {phone} is taken, heard and ended at a Bluetooth headset");
        trial::on_die(&name, build, false, move |c| a_call(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
