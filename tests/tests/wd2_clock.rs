// SPDX-License-Identifier: MPL-2.0

//! A kept WD2 phone's clock (the 7610 and the 6600, [`PHONES`]) goes on from one session to the next. Needs
//! `--features wd2` and each phone's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die started for the first time, the phone's time the network's, the phone switched off by its key once its time's
//! first minute is over: it can load its chip's clock with whole minutes alone, so it loads it again at that minute, some
//! seconds behind until then \[C:run\]. The session leaves what an app keeps of it, the flash and the power chip's clock,
//! and the next one starts from these, the clock a day and some hours on as the app puts it, on a network that sends no
//! time. Held:
//!
//! - the clock it leaves has the phone's own time of day;
//! - the phone comes to its idle screen with no question, and its own time, as its kernel keeps it, is the first
//!   session's and the time that passed since, on and off, within [`OFF`];
//! - the second session's log, whose header holds the clock it started with, replays to the same machine, with the
//!   messages between its processors printed (`--dsp-log`) as without;
//! - a phone kept by an older build, whose clock was saved as 0 with its registers, takes it as lost and asks for the time
//!   and the date once more; from then on it has the ones answered, on the same network without time.
//!
//! It prints times, never a byte of the phones' memory. No firmware byte is kept.

use std::path::Path;

use ngfxe_emu_proto::common::RtcState;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::read_image;
use ngfxe_tests::session::{Logged, in_process, replay_and_hold};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{MINUTE_OVER, NO_TIME, Phone, SOFT_KEYS, Start, panel_took_all};

/// Microseconds a second.
const US: u64 = 1_000_000;
/// How long the phone is away between the two sessions, in seconds: a day, three hours and twenty-one minutes.
const AWAY: u64 = (27 * 60 + 21) * 60;
/// How far apart the phone's own time and the chip's clock may be, in seconds: the chip takes a new time up at its next
/// second, and gives and keeps whole ones.
const OFF: u64 = 3;
/// Seconds a day.
const DAY: u64 = 24 * 60 * 60;

/// How far `clock`'s time of day is from the phone's own time `now` ([`Phone::time`]), in seconds.
fn apart(clock: RtcState, now: u64) -> u64 {
    let off = (clock.seconds % DAY).abs_diff(now / US % DAY);
    off.min(DAY - off)
}

/// The replay in `dir` (`session.ngrl` on `kept.nor`) once more with the messages printed: the machine is `l`'s.
fn replays_printed(c: &mut Checks, dir: &Path, l: &Logged) -> Result<(), Failed> {
    let at = |name: &str| dir.join(name).display().to_string();
    let (die_at, log_at, out) = (at("kept.nor"), at("session.ngrl"), at("printed.snap"));
    let steps = l.end_at.to_string();
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die_at,
        "--replay",
        &log_at,
        "--steps",
        &steps,
        "--snapshot-out",
        &out,
        "--dsp-log",
    ]);
    let printed = |head: &str| so.lines().filter(|l| l.starts_with(head)).count();
    let (dsp, isa) = (printed("DSP d2m @"), printed("ISA  up "));
    c.ok(
        &format!(
            "replayed with --dsp-log (exit {code}; {dsp} records of the DSP and {isa} frames up printed): the same \
             machine; {}",
            se.lines().last().unwrap_or("")
        ),
        code == 0 && dsp > 0 && isa > 0 && std::fs::read(&out).is_ok_and(|b| b == l.end),
    )
}

/// The kept clock (the module's text).
fn kept(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_clock {build}");
    let mut p = Phone::first_start(&format!("{what}: the first session"), build, read_image(build)?)?;
    let keys = p.rows(SOFT_KEYS);
    p.run_to(MINUTE_OVER)?;
    let (set, set_at) = (p.time()?, p.at());
    p.falls()?;
    c.ok("switched off", !p.powered())?;
    let (die, left) = (p.f.flash(), p.f.s.rtc());
    let on_for = p.at() - set_at;
    let off = apart(left, set + on_for / SECOND * US);
    c.ok(
        &format!("the clock it leaves, {} s, is {off} s from its own time", left.seconds),
        off <= OFF,
    )?;
    drop(p);

    let scratch = TempDir::new(&format!("wd2-clock-{build}")).map_err(ngfxe_tests::fail)?;
    let given = |clock: RtcState| RtcState {
        seconds: clock.seconds + AWAY,
        ..clock
    };
    let start = Start {
        clock: Some(given(left)),
        time: NO_TIME,
        ..Start::default()
    };
    let mut p = Phone::open(&format!("{what}: kept"), die.clone(), start)?;
    p.registers()?;
    // no question has the idle screen's soft keys
    p.until_drawn("the idle screen", 20 * SECOND, SOFT_KEYS, &keys)?;
    let now = p.time()?;
    let want = set + (AWAY + (on_for + p.at()) / SECOND) * US;
    c.ok(
        &format!("the phone's time is {:.1} s off", (now as f64 - want as f64) / 1e6),
        now.abs_diff(want) <= OFF * US,
    )?;
    let end = p.save()?;
    let l = Logged {
        records: p.f.records.clone(),
        end_at: p.at(),
        end,
    };
    p.f.s.end();
    p.f.drain();
    std::fs::write(scratch.path().join("session.ngrl"), &p.f.log)?;
    std::fs::write(scratch.path().join("kept.nor"), &die)?;
    replay_and_hold(&what, &scratch.path().join("kept.nor"), scratch.path(), &l);
    replays_printed(c, scratch.path(), &l)?;
    drop(p);
    asked_again(c, build, die, given(RtcState::default()))
}

/// The phone kept by an older build, with `clock`: it asks for the time and the date once more, and has them from then on.
#[inline(never)]
fn asked_again(c: &mut Checks, build: &'static str, die: Vec<u8>, clock: RtcState) -> Result<(), Failed> {
    let start = Start {
        clock: Some(clock),
        time: NO_TIME,
        ..Start::default()
    };
    let mut p = Phone::open(&format!("wd2_clock {build}: kept by an older build"), die, start)?;
    p.answers(build)?;
    p.run_to(MINUTE_OVER)?;
    let off = apart(p.f.s.rtc(), p.time()?);
    c.ok(
        &format!("asked again, its clock is {off} s from the phone's own time"),
        off <= OFF,
    )?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    let trials = PHONES
        .iter()
        .map(|&(build, phone)| {
            trial::on_die(
                &format!("wd2: a kept {phone}'s clock goes on over a session's end, and its log replays"),
                build,
                false,
                move |c| kept(c, build),
            )
        })
        .collect();
    trial::run(trials);
}
