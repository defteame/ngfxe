// SPDX-License-Identifier: MPL-2.0

//! A kept WD2 phone's clock (the 7610 and the 6600, [`PHONES`]) goes on from one session to the next. Needs
//! `--features wd2` and each phone's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die started for the first time, S60's two questions answered as they stand (09:00 on 1 January 2004), the phone
//! switched off by its key once its time's first minute is over: it can load its chip's clock with whole minutes alone, so
//! it loads it again at that minute, some seconds behind until then \[C:run\]. The session leaves what an app keeps of it,
//! the flash and the power chip's clock, and the next one starts from these, the clock a day and some hours on as the app
//! puts it. Held:
//!
//! - the clock it leaves has the phone's own time of day;
//! - the phone comes to its idle screen with no question, and its own time, as its kernel keeps it, is the first
//!   session's and the time that passed since, on and off, within [`OFF`];
//! - the second session's log, whose header holds the clock it started with, replays to the same machine;
//! - a phone kept by an older build, whose clock was saved as 0 with its registers, takes it as lost and asks for the time
//!   and the date once more; from then on it has them.
//!
//! It prints times, never a byte of the phones' memory. No firmware byte is kept.

use ngfxe_emu_proto::common::RtcState;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::read_image;
use ngfxe_tests::session::{Logged, replay_and_hold};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{Phone, SOFT_KEYS, Start};

/// The kernel's time at its virtual addresses, the same in both phones' kernels \[C:fw\]: its base in microseconds since
/// the year 0, and the ticks counted since, 64 bits each.
const TIME: (u32, u32) = (0x8000_17EC, 0x8000_0508);
/// The kernel's tick in microseconds.
const TICK_US: u64 = 15_625;
/// Microseconds a second.
const US: u64 = 1_000_000;
/// How long the phone is away between the two sessions, in seconds: a day, three hours and twenty-one minutes.
const AWAY: u64 = (27 * 60 + 21) * 60;
/// How far apart the phone's own time and the chip's clock may be, in seconds: the chip takes a new time up at its next
/// second, and gives and keeps whole ones.
const OFF: u64 = 3;
/// When the phone's time is over its first minute, in steps from power-on, with room: it is set by 32 s \[C:run\].
const MINUTE_OVER: u64 = 100 * SECOND;
/// Seconds a day.
const DAY: u64 = 24 * 60 * 60;

/// The time of `p` in microseconds, as its kernel keeps it.
fn time(p: &Phone) -> Result<u64, Failed> {
    let (base, ticks) = TIME;
    let long = |at| Some(u64::from(p.word(at)?) | u64::from(p.word(at + 4)?) << 32);
    match (long(base), long(ticks)) {
        (Some(base), Some(ticks)) => Ok(base.wrapping_add(ticks.wrapping_mul(TICK_US))),
        _ => Err(ngfxe_tests::fail("the kernel's time is not mapped")),
    }
}

/// How far `clock`'s time of day is from the phone's own time `now` ([`time`]), in seconds.
fn apart(clock: RtcState, now: u64) -> u64 {
    let off = (clock.seconds % DAY).abs_diff(now / US % DAY);
    off.min(DAY - off)
}

/// The kept clock (the module's text).
fn kept(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_clock {build}");
    let mut p = Phone::first_start(&format!("{what}: the first session"), build, read_image(build)?)?;
    let keys = p.rows(SOFT_KEYS);
    p.run_to(MINUTE_OVER)?;
    let (set, set_at) = (time(&p)?, p.at());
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
    let open = |how: &str, clock| {
        let start = Start {
            clock: Some(clock),
            ..Start::default()
        };
        Phone::open(&format!("{what}: {how}"), die.clone(), start)
    };
    let mut p = open("kept", given(left))?;
    p.registers()?;
    // no question has the idle screen's soft keys
    p.until_drawn("the idle screen", 20 * SECOND, SOFT_KEYS, &keys)?;
    let now = time(&p)?;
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
    drop(p);

    let mut p = open("kept by an older build", given(RtcState::default()))?;
    p.answers(build)?;
    p.run_to(MINUTE_OVER)?;
    let off = apart(p.f.s.rtc(), time(&p)?);
    c.ok(
        &format!("asked again, its clock is {off} s from the phone's own time"),
        off <= OFF,
    )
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
