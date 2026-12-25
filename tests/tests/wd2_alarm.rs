// SPDX-License-Identifier: MPL-2.0

//! An alarm of a WD2 phone (the 7610 and the 6600, [`PHONES`]) rings when the machine's time reaches it. Needs
//! `--features wd2` and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die its build pins, started again as a session runs it with the built-in SIM card in and the default cell on the
//! air, the DSP's own code running (LLE mode), the power key pressed as the factory's procedure presses it. S60's two
//! questions at its first start (the time, the date) answered with OK; once the network has the phone, from the idle
//! screen: Menu, Extras ([`TO_EXTRAS`] rows down), Clock (Extras' fifth), Options, its first line (Set alarm), the time
//! of the second whole minute from then, OK, and out to the idle screen. There the phone is left alone: its cellular
//! software sleeps, and wakes for the alarm by the time it kept itself. The trial holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - left alone at the idle screen, the phone sleeps: its MCU is stopped at most looks;
//! - the phone is silent until the alarm's time, by the machine's steps from the time the phone had when it was set;
//! - it rings within [`LATE`] of it. A phone whose clock stands while it sleeps rings late, one whose clock runs ahead
//!   rings early;
//! - Stop, its left soft key, ends the ringing.
//!
//! It prints the times and the sound's level, never a sample. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::{Frontend, steady};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::phone::panel_took_all;
use ngfxe_tests::wd2::{ASKED_SHA256, PHONES};
use ngfxe_tests::{fail, read_image};

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// The stream's rate.
const RATE: u64 = ngfxe_part_audio::AUDIO_RATE as u64;
/// Steps between the walk's looks at the screen while it waits for one.
const LOOK: u64 = 1_000_000;
/// How long a screen stands unchanged before the walk takes it as drawn.
const STILL: u64 = SECOND / 2;
/// How long the walk waits for S60's first question from the start \[C:run: it stands by 580 M steps\].
const ASKED_BY: u64 = 60 * SECOND;
/// How long the walk waits for the network's acceptance after the questions \[C:run: about 25 s after power-on\].
const REGISTERED_BY: u64 = 40 * SECOND;
/// How long the walk waits for a key's answer on the screen.
const DRAWN_BY: u64 = 10 * SECOND;
/// The main menu's rows from its first down to Extras, in each of [`PHONES`].
const TO_EXTRAS: [usize; 2] = [6, 5];
/// The kernel's time at its virtual addresses \[C:fw\]: its base in microseconds, and the ticks counted since, 64 bits
/// each. The same on both of [`PHONES`] \[C:run: the 6600's reads nine in the morning at its first start\].
const TIME: (u32, u32) = (0x8000_17EC, 0x8000_0508);
/// The kernel's tick in microseconds.
const TICK_US: u64 = 15_625;
/// Steps a microsecond.
const US: u64 = SECOND / 1_000_000;
/// A minute and a day in microseconds.
const MINUTE: u64 = 60_000_000;
/// See [`MINUTE`].
const DAY: u64 = 24 * 60 * MINUTE;
/// The longest an alarm may take to sound past its time: S60's alarm server, its note drawn and the tone loaded.
const LATE: u64 = 3 * SECOND;
/// A sample over this is the phone's ringing: nothing else sounds once the last key's tone is over. S60 begins an alarm
/// quietly \[C:run: 115 at the first ring's peak, 2,100 at the second's, 3,300 at the third's, four seconds apart\].
const HEARD: u16 = 64;
/// How long the trial looks whether the phone sleeps, and the steps between two looks: a tenth of a tick.
const ASLEEP: (u64, u64) = (10 * SECOND, SECOND / 640);
/// Longer than the time from one ring to the next.
const RINGS: u64 = 5 * SECOND;

/// The phone in a session, with its sound kept.
struct Phone {
    f: Frontend,
    /// The phone's sound so far, at [`RATE`] from step 0.
    pcm: Vec<i16>,
}

impl Phone {
    /// The session on the die, the built-in SIM card in and the default cell on the air.
    fn open(test: &str, die: Vec<u8>) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        // the sound kept for the trial, as for an app
        o.run.interactive = true;
        o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
        o.sim.spec = String::from(dct4_wd2::SIM);
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        let mut p = Phone {
            f: Frontend::new(test, s),
            pcm: Vec::new(),
        };
        p.take();
        Ok(p)
    }

    /// Takes the session's events and keeps the sound.
    fn take(&mut self) {
        self.f.drain();
        self.f.s.drain_audio(&mut self.pcm);
    }

    /// Runs to step `to`.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.f.s.steps() < to {
            let n = (to - self.f.s.steps()).min(SLICE);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.take();
            if stop != RunStop::Budget {
                return Err(fail(format!(
                    "the session stopped at step {}: {stop:?}",
                    self.f.s.steps()
                )));
            }
        }
        steady(&self.f.s)
    }

    /// Presses `name` for [`HOLD`] steps.
    fn press(&mut self, name: &str) -> Result<(), Failed> {
        let key = self.f.key(name);
        self.f.s.command(Command::Key { key, down: true });
        self.take();
        self.run_to(self.f.s.steps() + HOLD)?;
        self.f.s.command(Command::Key { key, down: false });
        self.take();
        Ok(())
    }

    /// Presses `name` and waits for the screen it brings, which `what` names.
    fn moves(&mut self, name: &str, what: &str) -> Result<(), Failed> {
        let was = self.screen();
        self.press(name)?;
        self.until(what, DRAWN_BY, |now, still| now != was && still >= STILL)
    }

    /// Runs until the screen is `pin` and has stood [`STILL`] steps, for at most `within` steps from now.
    fn until_screen(&mut self, what: &str, pin: &str, within: u64) -> Result<(), Failed> {
        self.until(what, within, |now, still| now == pin && still >= STILL)
    }

    /// Runs [`LOOK`] steps at a time until `drawn` holds for the screen and the steps it has stood unchanged, for at
    /// most `within` steps from now: `what` names the screen awaited.
    fn until(&mut self, what: &str, within: u64, drawn: impl Fn(&str, u64) -> bool) -> Result<(), Failed> {
        let by = self.f.s.steps() + within;
        let (mut seen, mut since) = (self.screen(), self.f.s.steps());
        loop {
            let now = self.screen();
            if now != seen {
                (seen, since) = (now, self.f.s.steps());
            }
            if drawn(&seen, self.f.s.steps() - since) {
                return Ok(());
            }
            if self.f.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the screen is not {what}: its sha256 is {seen}"
                )));
            }
            self.run_to((self.f.s.steps() + LOOK).min(by))?;
        }
    }

    /// The screen: the RGB888 SHA-256 of the session's frame.
    fn screen(&self) -> String {
        self.f
            .s
            .frames()
            .first()
            .map_or_else(String::new, |f| sha256_hex(f.rgb).to_string())
    }

    /// The phone's time of day in microseconds, as its kernel keeps it.
    fn time(&self) -> Result<u64, Failed> {
        let Some(AnyNode::Wd2(n)) = self.f.s.assembled().machine.nodes().first() else {
            return Err(fail("no WD2 node"));
        };
        let word = |at: u32| {
            let pa = n.core().mmu().peek_pa(at, |pa| n.fab().word(pa))?;
            n.fab().word(pa)
        };
        let long = |at: u32| Some(u64::from(word(at)?) | u64::from(word(at + 4)?) << 32);
        match (long(TIME.0), long(TIME.1)) {
            (Some(base), Some(ticks)) => Ok(base.wrapping_add(ticks.wrapping_mul(TICK_US)) % DAY),
            _ => Err(fail("the kernel's time is not mapped")),
        }
    }

    /// Runs on for `for_steps`, a look at the MCU every `look`: the looks that found it stopped, and all.
    fn sleeps(&mut self, (for_steps, look): (u64, u64)) -> Result<(u64, u64), Failed> {
        let (end, mut stopped, mut looks) = (self.f.s.steps() + for_steps, 0, 0);
        while self.f.s.steps() < end {
            self.run_to(self.f.s.steps() + look)?;
            let Some(AnyNode::Wd2(n)) = self.f.s.assembled().machine.nodes().first() else {
                return Err(fail("no WD2 node"));
            };
            stopped += u64::from(n.core().waiting());
            looks += 1;
        }
        Ok((stopped, looks))
    }

    /// The first step from `from` on at which the phone's sound is over [`HEARD`].
    fn heard_from(&self, from: u64) -> Option<u64> {
        let at = (from * RATE / SECOND) as usize;
        let i = self.pcm.get(at..)?.iter().position(|v| v.unsigned_abs() > HEARD)?;
        Some((at + i) as u64 * SECOND / RATE)
    }
}

/// The alarm (the module's text).
fn alarm(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (build, _) = PHONES[at];
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build} is not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let t0 = std::time::Instant::now();
    let mut p = Phone::open("alarm", die)?;
    let [time, date] = ASKED_SHA256[at];
    p.until_screen("S60's first question, the time", time, ASKED_BY)?;
    p.press("lsk")?;
    p.until_screen("its second, the date", date, DRAWN_BY)?;
    p.moves("lsk", "the idle screen")?;
    let by = p.f.s.steps() + REGISTERED_BY;
    while !p.f.s.status().network.registered && p.f.s.steps() < by {
        p.run_to(p.f.s.steps() + LOOK)?;
    }
    c.ok("the network has the phone", p.f.s.status().network.registered)?;
    p.run_to(p.f.s.steps() + 5 * SECOND)?;
    p.moves("menu", "the main menu")?;
    // the menu is drawn in parts, and a key before it stands is lost
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    for _ in 0..TO_EXTRAS[at] {
        p.moves("down", "the main menu's next row")?;
    }
    p.moves("select", "Extras")?;
    p.moves("down", "Extras' second row")?;
    p.moves("right", "Clock chosen")?;
    p.moves("select", "Clock")?;
    p.moves("lsk", "Clock's options")?;
    p.moves("select", "the alarm's time asked")?;
    let (set, set_at) = (p.time()?, p.f.s.steps());
    let due = (set / MINUTE + 2) * MINUTE;
    let due_at = set_at + (due - set) * US;
    let (hour, minute) = (due % DAY / (60 * MINUTE), due / MINUTE % 60);
    // the time asked says "am", which stands: the phone starts at nine in the morning
    c.ok(
        &format!("the alarm's time is in the morning ({hour:02}:{minute:02})"),
        hour < 12,
    )?;
    // the cursor in the time blinks, so its screen never stands still
    for digit in format!("{hour:02}{minute:02}").chars() {
        p.press(&digit.to_string())?;
        p.run_to(p.f.s.steps() + SECOND)?;
    }
    p.moves("lsk", "the alarm set")?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    p.press("rsk")?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    p.press("end")?;
    let alone = p.f.s.steps() + 5 * SECOND;
    c.ok(
        &format!(
            "the phone is left alone at {}, before the alarm's time at {}",
            secs(alone),
            secs(due_at)
        ),
        alone + ASLEEP.0 + 5 * SECOND < due_at,
    )?;
    p.run_to(alone)?;
    let (stopped, looks) = p.sleeps(ASLEEP)?;
    c.ok(
        &format!("the phone sleeps at its idle screen: the MCU stopped at {stopped} of {looks} looks"),
        2 * stopped > looks,
    )?;
    p.run_to(due_at + 2 * LATE)?;
    let rang = p.heard_from(alone);
    let drift = p.time()? as i64 - (due + 2 * LATE / US) as i64;
    say(&format!(
        "wd2_alarm {build}: set for {hour:02}:{minute:02} at {}; due at {}, rang at {}; the phone's clock there {:.3} s \
         off the machine's; {:.0} s of host time",
        secs(set_at),
        secs(due_at),
        rang.map_or_else(|| String::from("no time"), secs),
        drift as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    ));
    let rang = rang.ok_or_else(|| fail("the alarm did not ring"))?;
    // the kernel's count moves at a tick, and a sleep is counted at its end
    c.ok("the alarm does not ring before its time", rang + SECOND / 10 >= due_at)?;
    c.ok(
        &format!("the alarm rings within {} of its time", secs(LATE)),
        rang <= due_at + LATE,
    )?;
    p.press("lsk")?;
    let quiet = p.f.s.steps() + 3 * SECOND;
    p.run_to(quiet + RINGS)?;
    c.ok("Stop ends the ringing", p.heard_from(quiet).is_none())?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    let phones = PHONES.into_iter().enumerate();
    let trials = phones.map(|(at, (build, phone))| {
        let name = format!(
            "wd2: an alarm set in the {phone}'s Clock rings when the machine's time reaches it, the phone asleep until \
             then"
        );
        trial::on_die(&name, build, false, move |c| alarm(c, at))
    });
    trial::run(trials.collect());
}
