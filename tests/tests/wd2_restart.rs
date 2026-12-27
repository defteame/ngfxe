// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones (the 7610 and the 6600, [`PHONES`]) switched off and on again, and restarted by their own software.
//! Needs `--features wd2`.
//!
//! Two legs have no firmware and always run. One is a synthetic die whose first instructions store 4 to `CTSIARR`: the
//! session goes on after a reset, so nothing but [`steady`] tells a trial that its phone fell over, and the leg shows
//! that it does. The other shows which pictures count as a blank display ([`one_colour`]).
//!
//! The others are firmware trials (`--ignored`) on each phone's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build
//! rh51-v4.0421.4 nhl10-v5.53.0` makes them), a loud skip of the phone without it. Each starts from the idle screen of
//! the die started once: the built-in SIM card in, the default cell on the air, the phone's time the network's, nine in the
//! morning, the DSP's own code running (LLE mode). From there on the network sends no time, so what a phone knows of it
//! after a fall is its own.
//!
//! - *off and on*: a text comes in, and the power key is held a second later until the phone switches itself off. A tap
//!   of the key leaves it off: the boot looks for the key about a second after the power is back \[C:fw\]. The key held
//!   as an app holds it starts it: no question of the first start comes again, the network has the phone again, and the
//!   text is there, in the note of new messages the phone shows as it starts.
//! - *a restart*: with a charger in, a phone switched off by its key asks for a reset of the chip instead (reason `0x0C`)
//!   and comes up charging. The power key then starts it whole, to its idle screen and the network.
//! - *asked where it is*: off and on again, and no key pressed since, so its DSP has sounded no tone. Somebody asks the
//!   7610 for its position, and the alert begins with a rest. For a rest too the DSP's tone routine reads a table,
//!   through a pointer that only a tone sets: without one it points at the DSP's own registers, which that operand
//!   cannot reach \[C:fw\]. The core raises the bus error (`L3-SD-YMEM-MMR`), the machine says so, and the routine goes
//!   on: the request stands on the display, and the network has the answer to it. Every speed switch off gives the same
//!   lines and the same snapshot. The 6600's software takes no such request.
//! - *a night off*: the software has the chip's clock wake a phone that is off at every midnight, to count the day
//!   \[C:fw\]. It is on for some seconds, silent, its lights off and its display blank, and switches itself off. Off, the
//!   machine steps over the time. The power key starts it to its idle screen with the time and the date of the day after,
//!   and once more after that. An alarm set in Clock starts it at its time, the next morning or midnight itself, its
//!   note stands, and it rings.
//! - *states*: each of the two falls again, with snapshots before it, behind it and on the way up. Every speed switch off
//!   gives the same snapshots; each of them, loaded into a session of its own, ends as the first run did; and one session
//!   goes back before the fall and ahead behind it, its translated blocks those of the later time, and ends the same.
//!
//! It prints the steps, never a byte of the phones' memory. No firmware byte is kept.

use std::sync::OnceLock;

use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_emu_proto::position::Notice;
use ngfxe_emu_session::open::wd2::named;
use ngfxe_testkit::synth::wd2 as syn;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::session::{sections_differing, steady};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{
    ASKED_BY, HOLD, MINUTE_OVER, MORNING, NO_TIME, Phone, SOFT_KEYS, Said, Start, panel_took_all, place,
};
use ngfxe_tests::{fail, read_image};

/// How long the trial waits for the idle screen or a note after a start.
const STARTED_BY: u64 = 60 * SECOND;
/// Who sends the text.
const PEER: &str = "+15551234";
/// The rows of the display under its status pane and its clock: what stands there does not change with the time.
const LOWER: std::ops::Range<usize> = 134..208;
/// The note "1 new message" over the idle screen, [`LOWER`] of it, of each of [`PHONES`] \[C:run\].
const NOTE_SHA256: [&str; 2] = [
    "d35400877e847279cb128cab2bd78dc0c29a70ecec4d579d0146dfa9acf4caf9",
    "413fd476caf7302c4ee73dba6ff6a3d2d53fe7bec1aa82c8bd5b1864a6c11e64",
];
/// "Accept", "Reject": the 7610's soft keys under a request for its position \[C:run\].
const REQUEST_SHA256: &str = "cf22d7374e524032e133178eea1f9d94865169bf47737a63fcf7d047f8422e82";
/// How long the phone stands at its idle screen before it is asked.
const RESTS: u64 = 5 * SECOND;

/// Longer than a phone that is off is on at midnight \[C:run: 3.4 s on both\].
const MIDNIGHT_BY: u64 = 6 * SECOND;
/// How far the phone's own time may be from the machine's over a night, in microseconds: the software takes whole
/// seconds of its chip's clock at each start.
const NIGHT_OFF: u64 = 3_000_000;
/// Seconds a day.
const DAY: u64 = 24 * 60 * 60;
/// An alarm: the digits typed for it, in the morning as Clock offers it, and its time in seconds of the day.
type Alarm = (&'static str, u64);
/// How long the trial waits for an alarm's ring over [`LOUD`] once its note stands. S60 begins an alarm quietly
/// \[C:run: 115 at the first ring's peak, ten or eleven seconds after the alarm's time on a phone that was off, and 2,100
/// at the second's, four seconds later\].
const RINGS_BY: u64 = 20 * SECOND;
/// A peak over this is a ring, not the one buffer the phone fills before the DSP asks for more.
const LOUD: u16 = 1_000;
/// The nights' alarms: none, the next morning's, and midnight's own.
const NIGHTS: [(&str, Option<Alarm>); 3] = [
    ("no alarm set", None),
    ("an alarm set for 8:00 am", Some(("0800", 8 * 60 * 60))),
    ("an alarm set for 12:00 am", Some(("1200", 0))),
];
/// The main menu's rows from Messaging down to Extras, on each of [`PHONES`].
const TO_EXTRAS: [usize; 2] = [6, 5];
/// The alarm's note over the empty screen, [`LOWER`] of it, of each of [`PHONES`] at 8:00 am and at 12:00 am \[C:run\].
const ALARM_SHA256: [[&str; 2]; 2] = [
    [
        "a73aa82e0207cd02f361110a16671d23f10b9fd050d50f4b56bba26144c225a4",
        "2e452690ee2be189dc60122516cd3f8a81127e3b83f96a1ce47314b6f77d84c8",
    ],
    [
        "cc885601eefd2156ddc6528cf75c54c9955bd089b054f0f0f47d7bd9f810b7ad",
        "f57ba13ac3dd1ccd75ad86253a519dbc8acd356c3d758d7acc10b2c45caaa922",
    ],
];

/// `p` goes on from `snapshot`, at the idle screen, by its own clock, with every speed switch on, or off where `plain`.
fn from(what: &str, die: Vec<u8>, snapshot: Vec<u8>, plain: bool) -> Result<Phone, Failed> {
    let start = Start {
        snapshot: Some(snapshot),
        plain,
        time: NO_TIME,
        ..Start::default()
    };
    Phone::open(what, die, start)
}

/// Whether nothing is on the display: it is of one colour, black where it is off.
fn blank(p: &Phone) -> bool {
    p.f.s.frames().first().is_some_and(|f| one_colour(f.rgb))
}

/// Whether every pixel of a picture is the same, whatever its colour. A phone's first picture is white, on the 6600 in
/// 12 bits a pixel, where its driver's colour table makes white a little darker and not quite grey.
fn one_colour(rgb: &[u8]) -> bool {
    !rgb.is_empty() && rgb.chunks_exact(3).all(|px| px == &rgb[..3])
}

/// The 6600's white in 12 bits a pixel is a blank display; the same with one pixel one step off is none, wherever the
/// pixel stands, and neither is no picture at all.
fn blank_or_not(c: &mut Checks) -> Result<(), Failed> {
    let white = [246, 242, 246].repeat(176 * 208);
    c.ok("one colour that is no grey", one_colour(&white))?;
    for at in [0, 1, white.len() / 2, white.len() - 1] {
        let mut other = white.clone();
        other[at] += 1;
        c.ok(&format!("not with byte {at} one step off"), !one_colour(&other))?;
    }
    c.ok("not without a picture", !one_colour(&[]))
}

/// Puts the charger in.
fn charger(p: &mut Phone) {
    p.give(Command::Plug {
        what: PlugAt::new("charger-jack", "charger"),
        action: PlugAction::In,
    });
}

/// A phone at its idle screen: the whole machine, and the soft keys' picture there; or why it did not get there.
type Idle = Result<(Vec<u8>, String), String>;

/// `build`'s die, and its phone at the idle screen, as [`Idle`]. Made once.
fn idle(build: &'static str) -> Result<(Vec<u8>, Vec<u8>, String), Failed> {
    static IDLE: [OnceLock<Idle>; 2] = [const { OnceLock::new() }; 2];
    let die = read_image(build)?;
    let made = IDLE[place(build)?].get_or_init(|| {
        let start = Start {
            time: MORNING,
            ..Start::default()
        };
        let mut p = Phone::open(&format!("wd2_restart {build}: the first start"), die.clone(), start)
            .and_then(|mut p| p.starts(build).map(|()| p))
            .and_then(|p| steady(&p.f.s).map(|()| p))
            .map_err(|e| format!("{e:?}"))?;
        let keys = p.rows(SOFT_KEYS);
        Ok((p.save().map_err(|e| format!("{e:?}"))?, keys))
    });
    let (saved, keys) = made.clone().map_err(fail)?;
    Ok((die, saved, keys))
}

/// A text, off, a tap, on again (the module's text).
fn off_and_on(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let (die, idle, keys) = idle(build)?;
    let mut p = from(&format!("wd2_restart {build}: off and on"), die, idle, false)?;
    let sent = p.at();
    p.give(Command::SmsIn {
        from: String::from(PEER),
        text: String::from("Hello"),
    });
    p.until("the text delivered", ASKED_BY, |p| {
        p.heard(
            sent,
            |s| matches!(s, Said::Net(l) if l.starts_with("NET  sms delivered to the phone")),
        )
    })?;
    p.on(SECOND)?;
    let from = p.at();
    p.falls()?;
    c.ok(
        &format!("the key held switches the phone off: {:?}", p.power(from)),
        matches!(p.power(from)[..], [(PowerKind::Off, why)] if why.contains("the firmware wrote WDR = 0")),
    )?;
    c.ok("off, the display blank", !p.powered() && blank(&p))?;
    p.on(3 * SECOND)?;
    c.ok("still off", !p.powered() && p.power(from).len() == 1)?;

    let tapped = p.at();
    p.press("power", SECOND / 4)?;
    p.on(3 * SECOND)?;
    c.ok(
        &format!("a tap leaves it off: {:?}", p.power(tapped)),
        matches!(p.power(tapped)[..], [(PowerKind::On, _), (PowerKind::Off, _)]) && !p.powered(),
    )?;

    let from = p.at();
    p.press("power", dct4_wd2::POWER_PRESS)?;
    c.ok(
        &format!("the key held switches it on: {:?}", p.power(from)),
        matches!(p.power(from)[..], [(PowerKind::On, by)] if by.contains(": the power key -- ")),
    )?;
    p.until_drawn(
        "the note of the text that came before",
        STARTED_BY,
        LOWER,
        NOTE_SHA256[place(build)?],
    )?;
    let noted = p.at();
    p.registers()?;
    p.press("rsk", HOLD)?;
    p.until_drawn("the idle screen", STARTED_BY, SOFT_KEYS, &keys)?;
    say(&format!(
        "{}: on at step {from}, the text's note {} later, the idle screen at step {}",
        p.f.test,
        secs(noted - from),
        p.at()
    ));
    c.ok("on, and nothing more said of its power", p.power(from).len() == 1)
}

/// What the DSP's core said, each line with its step.
fn dsp_said(p: &Phone) -> Vec<(u64, String)> {
    let lines = p.said.iter().filter_map(|(at, s)| match s {
        Said::Dsp(line) => Some((*at, line.clone())),
        _ => None,
    });
    lines.collect()
}

/// Asked for its position before it has sounded a tone (the module's text).
fn asked_where(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_restart {build}: asked where it is");
    let start = |snapshot, plain| Start {
        services: true,
        snapshot,
        plain,
        ..Start::default()
    };
    let asked = |p: &mut Phone| {
        p.give(Command::PositionIn {
            notice: Notice::AskElseNo,
            from: String::from("Taxi"),
        });
    };
    let allowed = |s: &Said| matches!(s, Said::Net(l) if l == "NET  position request: allowed on the phone");
    let die = read_image(build)?;
    let mut p = Phone::open(&what, die.clone(), start(None, false))?;
    p.starts(build)?;
    let keys = p.rows(SOFT_KEYS);
    p.falls()?;
    p.on(3 * SECOND)?;
    p.press("power", dct4_wd2::POWER_PRESS)?;
    p.registers()?;
    p.until_drawn("the idle screen", STARTED_BY, SOFT_KEYS, &keys)?;
    p.on(RESTS)?;

    let (from, saved) = (p.at(), p.save()?);
    asked(&mut p);
    p.until_drawn("the request", ASKED_BY, SOFT_KEYS, REQUEST_SHA256)?;
    let shown = p.at();
    p.press("lsk", HOLD)?;
    p.until("the answer", ASKED_BY, |p| p.heard(shown, allowed))?;
    p.on(RESTS)?;
    let (told, end) = (dsp_said(&p), p.at());
    c.ok(
        &format!("the DSP's core says its bus errors, none before the request at step {from}, and no stop: {told:?}"),
        !told.is_empty()
            && told
                .iter()
                .all(|(at, l)| *at >= from && l.contains(" bus error at ") && l.ends_with("(L3-SD-YMEM-MMR)")),
    )?;
    panel_took_all(c, &p.f.s)?;
    let saved_at_end = p.save()?;
    drop(p);

    let mut p = Phone::open(&what, die, start(Some(saved), true))?;
    asked(&mut p);
    p.run_to(shown)?;
    p.press("lsk", HOLD)?;
    p.run_to(end)?;
    c.eq("every speed switch off, the same lines", dsp_said(&p), told)?;
    same(c, "every speed switch off, the end", &p.save()?, &saved_at_end)
}

/// The restart the software asks for (the module's text).
fn restart(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let (die, idle, keys) = idle(build)?;
    let mut p = from(&format!("wd2_restart {build}: a restart"), die, idle, false)?;
    charger(&mut p);
    p.on(4 * SECOND)?;
    let from = p.at();
    p.falls()?;
    c.ok(
        &format!("the software resets the chip: {:?}", p.power(from)),
        matches!(p.power(from)[..], [(PowerKind::Reset, why)] if why.contains("CTSIARR=8 ") && why.contains("reason 0x0C ")),
    )?;
    let charging = |s: &Said| matches!(s, Said::Software(l) if l.contains("\"MTC:SU:CHARGING\""));
    p.until("started to charge", 10 * SECOND, |p| p.heard(from, charging))?;
    p.on(20 * SECOND)?;
    c.ok(
        &format!("it stays there: {:?}", p.power(from)),
        p.power(from).len() == 1 && p.powered() && !p.f.s.status().network.registered,
    )?;
    let from = p.at();
    p.press("power", dct4_wd2::POWER_PRESS)?;
    p.registers()?;
    p.until_drawn("the idle screen", STARTED_BY, SOFT_KEYS, &keys)?;
    say(&format!(
        "{}: the idle screen {} after the power key",
        p.f.test,
        secs(p.at() - from)
    ));
    c.ok(
        &format!("no further fall: {:?}", p.power(from)),
        p.power(from).is_empty() && p.powered(),
    )
}

/// Sets Clock's alarm to the time of `digits`, from the idle screen and back to it.
fn set_alarm(p: &mut Phone, build: &str, digits: &str) -> Result<(), Failed> {
    let mut keys = vec!["menu"];
    keys.extend(std::iter::repeat_n("down", TO_EXTRAS[place(build)?]));
    // Extras, Clock, its options, the first of them: the alarm's time asked
    keys.extend(["select", "down", "right", "select", "lsk", "select"]);
    for key in keys {
        p.press(key, HOLD)?;
        p.on(2 * SECOND)?;
    }
    for digit in digits.chars() {
        p.press(&digit.to_string(), HOLD)?;
        p.on(SECOND)?;
    }
    for key in ["lsk", "end"] {
        p.press(key, HOLD)?;
        p.on(3 * SECOND)?;
    }
    Ok(())
}

/// The alarm, its note drawn, rings within [`RINGS_BY`].
fn rings(c: &mut Checks, p: &mut Phone) -> Result<(), Failed> {
    let (from, mut sound, mut peak) = (p.at(), Vec::new(), 0);
    p.f.s.drain_audio(&mut sound);
    while peak <= LOUD && p.at() < from + RINGS_BY {
        p.on(SECOND)?;
        sound.clear();
        p.f.s.drain_audio(&mut sound);
        peak = sound.iter().map(|v| v.unsigned_abs()).fold(peak, u16::max);
    }
    c.ok(
        &format!("the alarm rings, {} after its note, at {peak}", secs(p.at() - from)),
        peak > LOUD,
    )
}

/// A night off (the module's text).
fn night(c: &mut Checks, build: &'static str, alarm: Option<Alarm>) -> Result<(), Failed> {
    let (die, idle, keys) = idle(build)?;
    let mut p = from(&format!("wd2_restart {build}: a night off"), die, idle, false)?;
    p.run_to(MINUTE_OVER)?;
    let (set, set_at) = (p.time()?, p.at());
    let right = |c: &mut Checks, p: &Phone| {
        let off = p.time()? as i64 - (set + (p.at() - set_at) / (SECOND / 1_000_000)) as i64;
        c.ok(
            &format!("the phone's own time is {:.1} s off", off as f64 / 1e6),
            off.unsigned_abs() <= NIGHT_OFF,
        )
    };
    if let Some((digits, _)) = alarm {
        set_alarm(&mut p, build, digits)?;
    }
    let from = p.at();
    p.falls()?;
    let midnight = p.at() + (DAY - p.f.s.rtc().seconds % DAY) * SECOND;
    p.run_to(midnight - SECOND)?;
    c.ok(
        &format!("off until midnight: {:?}", p.power(from)),
        matches!(p.power(from)[..], [(PowerKind::Off, _)]),
    )?;
    let by_clock =
        |p: &Phone, from| matches!(p.power(from)[..], [(PowerKind::On, by), ..] if by.contains(": the RTC alarm -- "));
    let from = p.at();
    if alarm.is_none_or(|(_, at)| at != 0) {
        p.until("on at midnight", 3 * SECOND, |p| by_clock(p, from))?;
        let mut sound = Vec::new();
        p.f.s.drain_audio(&mut sound);
        sound.clear();
        let (mut lit, mut shown) = (false, false);
        p.until("off again", MIDNIGHT_BY, |p| {
            let st = p.f.s.status();
            lit |= st.lights.display || st.lights.keypad;
            shown |= !blank(p);
            !p.powered()
        })?;
        p.f.s.drain_audio(&mut sound);
        c.ok("on at midnight, no light on", !lit)?;
        c.ok("the display blank", !shown)?;
        c.ok("and silent", sound.iter().all(|&v| v == 0))?;
        let (at, jumped) = (p.at(), p.f.s.assembled().machine.stats().off_jumped);
        p.run_to(midnight + 5 * 60 * SECOND)?;
        let jumped = p.f.s.assembled().machine.stats().off_jumped - jumped;
        c.eq("off, and all its time stepped over", jumped, p.at() - at)?;
        c.eq("the day taken from the chip's clock", p.f.s.rtc().seconds / DAY, 0)?;
        c.ok(
            &format!("on and off once: {:?}", p.power(from)),
            matches!(p.power(from)[..], [(PowerKind::On, _), (PowerKind::Off, _)]),
        )?;
    }
    if let Some((_, at)) = alarm {
        let from = if at == 0 { from } else { p.at() };
        p.run_to(midnight + at * SECOND - SECOND)?;
        c.ok("off until the alarm", !p.powered())?;
        p.until("on for the alarm", 3 * SECOND, |p| by_clock(p, from))?;
        p.until_drawn(
            "the alarm's note",
            30 * SECOND,
            LOWER,
            ALARM_SHA256[place(build)?][usize::from(at == 0)],
        )?;
        rings(c, &mut p)?;
        c.ok("on, and nothing more said of its power", p.power(from).len() == 1)?;
        right(c, &p)?;
        return panel_took_all(c, &p.f.s);
    }
    for _ in 0..2 {
        p.press("power", dct4_wd2::POWER_PRESS)?;
        p.registers()?;
        p.until_drawn("the idle screen", STARTED_BY, SOFT_KEYS, &keys)?;
        right(c, &p)?;
        p.falls()?;
        p.on(3 * SECOND)?;
    }
    panel_took_all(c, &p.f.s)
}

/// What a person does in a fall, and when, in steps from the idle screen.
#[derive(Copy, Clone, Debug)]
enum Hand {
    Charger,
    Power(bool),
}

/// A fall for the states' trial: its inputs, and where its snapshots are taken: before it, behind it ([`Fall::met`]), on
/// the way up and at the end. No key is held at any of them.
struct Fall {
    name: &'static str,
    hands: &'static [(u64, Hand)],
    marks: [u64; 4],
    /// The power-offs and the resets counted behind it.
    falls: (u64, u64),
    /// How much later than the second mark says a phone has it behind it: that mark and all after it move by this.
    late: u64,
}

/// Half a second, the grid of [`FALLS`].
const HALF: u64 = SECOND / 2;
/// The latest a fall may be, against its second mark.
const LATEST: u64 = 10 * HALF;
const FALLS: [Fall; 2] = [
    Fall {
        name: "off and on",
        hands: &[
            (0, Hand::Power(true)),
            (3 * HALF, Hand::Power(false)),
            (12 * HALF, Hand::Power(true)),
            (16 * HALF, Hand::Power(false)),
        ],
        marks: [4 * HALF, 10 * HALF, 17 * HALF, 24 * HALF],
        falls: (1, 0),
        late: 0,
    },
    Fall {
        name: "a restart",
        hands: &[
            (0, Hand::Charger),
            (8 * HALF, Hand::Power(true)),
            (11 * HALF, Hand::Power(false)),
        ],
        marks: [12 * HALF, 13 * HALF, 16 * HALF, 24 * HALF],
        falls: (0, 1),
        late: 0,
    },
];

/// The power-offs and the resets `p` has counted.
fn falls(p: &Phone) -> (u64, u64) {
    let st = p.f.s.assembled().machine.stats();
    (st.power_offs, st.resets)
}

impl Fall {
    /// This fall as `p` takes it from `t0`: as late, in half seconds, as `p` has it behind it. How long the software
    /// takes to it, with its files to write, is each phone's own.
    fn met(&self, p: &mut Phone, t0: u64) -> Result<Fall, Failed> {
        self.of(p, t0, 1)?;
        let mut late = 0;
        while falls(p) != self.falls && late < LATEST {
            late += HALF;
            p.run_to(t0 + self.marks[1] + late)?;
        }
        Ok(Fall { late, ..*self })
    }

    /// The step from `t0` that `at` of its inputs or marks stands for.
    fn step(&self, at: u64) -> u64 {
        if at < self.marks[1] { at } else { at + self.late }
    }

    /// Runs `p` on through the fall, `t0` its start, to its mark `to`: the snapshots at the marks passed.
    fn of(&self, p: &mut Phone, t0: u64, to: usize) -> Result<Vec<Vec<u8>>, Failed> {
        let mut saves = Vec::new();
        let from = p.at();
        for (i, &mark) in self.marks[..=to].iter().enumerate() {
            for &(at, hand) in self.hands {
                let step = t0 + self.step(at);
                if step >= p.at() && at < mark && (i == 0 || at >= self.marks[i - 1]) {
                    p.run_to(step)?;
                    match hand {
                        Hand::Charger => charger(p),
                        Hand::Power(down) => p.key("power", down),
                    }
                }
            }
            let step = t0 + self.step(mark);
            if step > from {
                p.run_to(step)?;
                saves.push(p.save()?);
            }
        }
        Ok(saves)
    }
}

/// `got` is `want`, a snapshot at the same step.
fn same(c: &mut Checks, what: &str, got: &[u8], want: &[u8]) -> Result<(), Failed> {
    let why = if got == want {
        String::new()
    } else {
        format!(": {}", sections_differing(want, got))
    };
    c.ok(&format!("{what}{why}"), got == want)
}

/// The states of each fall (the module's text).
fn states(c: &mut Checks, build: &'static str, fall: &Fall) -> Result<(), Failed> {
    let (die, idle, _) = idle(build)?;
    let what = format!("wd2_restart {build}: {}, its states", fall.name);
    let mut p = from(&what, die.clone(), idle.clone(), false)?;
    let t0 = p.at();
    let fall = &fall.met(&mut from(&what, die.clone(), idle.clone(), false)?, t0)?;
    say(&format!("{what}: behind it by {}", secs(fall.step(fall.marks[1]))));
    // a phone of its own from `saved`, to the last mark
    let alone = |saved: &Vec<u8>, plain| fall.of(&mut from(&what, die.clone(), saved.clone(), plain)?, t0, 3);
    let before = fall.of(&mut p, t0, 0)?;
    c.eq("no fall before the first mark", falls(&p), (0, 0))?;
    let mut saves = before;
    saves.extend(fall.of(&mut p, t0, 1)?);
    c.eq("the fall before the second", falls(&p), fall.falls)?;
    saves.extend(fall.of(&mut p, t0, 3)?);
    c.eq("no further fall", (falls(&p), p.powered()), (fall.falls, true))?;
    c.eq("a snapshot at each mark", saves.len(), 4)?;
    let end = &saves[3];

    // back before the fall, on to behind it, back again, ahead behind it
    for (i, to) in [(0, 1), (2, 3), (1, 3), (0, 3)] {
        p.give(Command::LoadSnapshot(saves[i].clone()));
        let got = fall.of(&mut p, t0, to)?;
        same(
            c,
            &format!("one session, from its mark {i} to its mark {to}"),
            got.last().ok_or_else(|| fail("no mark"))?,
            &saves[to],
        )?;
    }
    drop(p);
    for (i, save) in saves[..3].iter().enumerate() {
        let got = alone(save, false)?;
        same(
            c,
            &format!("a session of its own from mark {i}"),
            got.last().ok_or_else(|| fail("no mark"))?,
            end,
        )?;
    }
    let t = std::time::Instant::now();
    let plain = alone(&idle, true)?;
    say(&format!(
        "{what}: {} with every speed switch off in {:.0} s of host time",
        secs(fall.step(fall.marks[3])),
        t.elapsed().as_secs_f64()
    ));
    for (i, (got, want)) in plain.iter().zip(&saves).enumerate() {
        same(c, &format!("every speed switch off, mark {i}"), got, want)?;
    }
    Ok(())
}

/// A synthetic die whose first instructions store 4 to `CTSIARR` (the module's text).
fn planted(c: &mut Checks) -> Result<(), Failed> {
    /// Free in the synthetic core: its vectors are below, its boot memory map behind.
    const AT: usize = 0x100;
    let core = syn::core_named(0x7D20, &["V 4.0421.4", "22-05-04", "RH-51", "(c)NMP"]);
    let variant = syn::variant(&core, 0x26, "26", &[1, 16, 93]);
    let n = named("core.c1", &core.file, Some(("v.26", &variant.file)), None)
        .map_err(|e| fail(format!("{:?}", e.lines)))?;
    let quiet = n.media.media[0].bytes.to_vec();
    let mut resets = quiet.clone();
    let mut word = |at: usize, v: u32| resets[at..at + 4].copy_from_slice(&v.to_le_bytes());
    word(0, 0xEA00_0000 | (AT as u32 - 8) >> 2); // B AT
    word(AT, 0xE59F_0008); // LDR R0, [PC, #8]
    word(AT + 4, 0xE3A0_1004); // MOV R1, #4
    word(AT + 8, 0xE1C0_10B0); // STRH R1, [R0]
    word(AT + 12, 0xEAFF_FFFE); // B .
    word(AT + 16, 0x0C15_0000); // CTSIARR
    let mut stays = resets.clone();
    stays[AT + 4..AT + 8].copy_from_slice(&0xE3A0_1000u32.to_le_bytes()); // MOV R1, #0
    for (die, falls) in [(stays, false), (resets, true)] {
        let mut p = Phone::open("wd2_restart: a synthetic die", die, Start::default())?;
        p.on(1_000)?;
        let verdict = steady(&p.f.s).map_err(|e| format!("{e:?}"));
        c.ok(
            &format!(
                "a program that {} is told: {verdict:?}",
                if falls { "resets the chip" } else { "stays" }
            ),
            verdict.is_err() == falls && verdict.err().is_none_or(|e| e.contains("the phone has reset itself ")),
        )?;
    }
    Ok(())
}

fn main() {
    let mut trials = vec![
        Trial::test("wd2: a synthetic phone that resets itself is no steady one", || {
            let mut c = Checks::new("wd2_restart: planted");
            planted(&mut c)?;
            c.finish()
        }),
        Trial::test("wd2: a display of one colour is blank, and of two is not", || {
            let mut c = Checks::new("wd2_restart: a blank display");
            blank_or_not(&mut c)?;
            c.finish()
        }),
    ];
    let (build, phone) = PHONES[0];
    trials.push(trial::on_die(
        &format!(
            "wd2: the {phone} is asked for its position before it has sounded a tone since its start: its DSP goes on \
             from the bus errors of the alert's first rest, each one said, and the request is shown and allowed"
        ),
        build,
        true,
        move |c| asked_where(c, build),
    ));
    for (build, phone) in PHONES {
        trials.push(trial::on_die(
            &format!(
                "wd2: the {phone} is switched off by its power key a second after a text came in, a tap leaves it off, \
                 and the key held starts it again: no first start's question, the network and the text's note"
            ),
            build,
            true,
            move |c| off_and_on(c, build),
        ));
        trials.push(trial::on_die(
            &format!(
                "wd2: the {phone} switched off with a charger in resets its chip and charges, and its power key starts \
                 it whole"
            ),
            build,
            true,
            move |c| restart(c, build),
        ));
        for (what, alarm) in NIGHTS {
            trials.push(trial::on_die(
                &format!(
                    "wd2: the {phone} off over midnight, {what}: its day counted, and off again until it is wanted"
                ),
                build,
                true,
                move |c| night(c, build, alarm),
            ));
        }
        for fall in &FALLS {
            trials.push(trial::on_die(
                &format!(
                    "wd2: the {phone}, {}: the same states with every speed switch off, from every snapshot, and back \
                     and ahead in one session",
                    fall.name
                ),
                build,
                true,
                move |c| states(c, build, fall),
            ));
        }
    }
    trial::run(trials);
}
