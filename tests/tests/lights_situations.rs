// SPDX-License-Identifier: MPL-2.0

//! The 3220's lights through everyday situations, on LLE, checked against what the phone does (its user guide, Nokia's
//! pages and the 2004 reviews), each moment as measured on 06.22 \[C:run\]. Every light change comes from the
//! session's `Lights` events with its step; after each stretch they equal the lights the session reads.
//!
//! Firmware trials (the default tier) on the RH-37's die, skipped without it. `NGFXE_LIGHTS_SITUATIONS` (a comma list
//! of `on`, `off`, `cover`) narrows the sessions.

use std::collections::BTreeSet;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::options::{DspChoice, Fitted};
use ngfxe_emu_session::{GuestDuration, RunStop, Session};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::{die, fail, knob, session};

/// The 3220's build.
const BUILD: &str = "rh37-v0622";
/// The grips' channels, as the board lists them.
const REDS: [&str; 4] = [
    "grip.upper-left.red",
    "grip.upper-right.red",
    "grip.lower-left.red",
    "grip.lower-right.red",
];
const GREENS: [&str; 4] = [
    "grip.upper-left.green",
    "grip.upper-right.green",
    "grip.lower-left.green",
    "grip.lower-right.green",
];
/// The idle screen, the boot's display light timed out: 25 s from power-on.
const IDLE_MS: u64 = 25_000;
/// The most steps between two looks at the lights (about 77 ms).
const STRETCH: u64 = 2_000_000;

/// The lights at a moment: each light's level by name, in percent.
type Levels<'a> = &'a dyn Fn(&str) -> u8;

/// A session on the 3220's die and every change of its lights, folded as they come.
struct Run {
    s: Session,
    hz: u64,
    /// The lights' names, in the board's order.
    ids: Vec<&'static str>,
    /// Every change: its step, the light's index, its level.
    edges: Vec<(u64, usize, u8)>,
    /// The levels from the events so far.
    said: Vec<u8>,
    /// The looks at which the session's lights differed from the events'.
    unsaid: usize,
}

impl Run {
    fn open(cover: bool) -> Result<Run, Failed> {
        let path = die(BUILD).ok_or_else(|| fail("the die vanished"))?;
        let s = session::open(&path, |o, _| {
            o.machine.dsp = DspChoice::Lle;
            o.run.interactive = true;
            if cover {
                o.board.fitted = vec![Fitted::new("cover", "fun-shell")];
            }
        })?;
        let lights = s.lights();
        Ok(Run {
            hz: s.machine_hz(),
            ids: lights.iter().map(|l| l.id).collect(),
            said: lights.iter().map(|l| l.level).collect(),
            edges: Vec::new(),
            unsaid: 0,
            s,
        })
    }

    /// Steps in `ms` of guest time.
    fn steps(&self, ms: u64) -> u64 {
        ms * self.hz / 1000
    }

    /// The guest time of step `step`, ms.
    fn ms(&self, step: u64) -> u64 {
        step * 1000 / self.hz
    }

    fn now(&self) -> u64 {
        self.s.steps()
    }

    fn index(&self, id: &str) -> usize {
        self.ids.iter().position(|i| *i == id).unwrap()
    }

    /// Runs to step `to`, taking every change of the lights.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.s.steps() < to {
            let n = (to - self.s.steps()).min(STRETCH);
            match self.s.run(GuestDuration::Steps(n)) {
                RunStop::Budget | RunStop::Off => {}
                other => {
                    return Err(fail(format!(
                        "the session stopped at step {}: {other:?}",
                        self.s.steps()
                    )));
                }
            }
            let mut ev = Vec::new();
            self.s.drain_events(&mut ev);
            for e in ev {
                if let Event::Lights(changes) = e {
                    for c in changes {
                        let i = self.index(&c.light);
                        self.said[i] = c.level;
                        self.edges.push((c.step, i, c.level));
                    }
                }
            }
            let l = self.s.lights();
            self.unsaid += usize::from(l.iter().zip(&self.said).any(|(l, s)| l.level != *s));
        }
        Ok(())
    }

    fn wait(&mut self, ms: u64) -> Result<(), Failed> {
        let to = self.now() + self.steps(ms);
        self.run_to(to)
    }

    /// Presses a key for 120 ms, then waits 700 ms for the phone to respond.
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

    /// Each state of the lights in `[from, to)` with its step: the state at `from` (its changes at `from` applied),
    /// then the state after each step that changed a light.
    fn states(&self, from: u64, to: u64) -> Vec<(u64, Vec<u8>)> {
        let mut l = vec![0u8; self.ids.len()];
        let mut out = Vec::new();
        let mut started = false;
        for (k, &(step, i, v)) in self.edges.iter().enumerate() {
            if step > from && !started {
                out.push((from, l.clone()));
                started = true;
            }
            if step >= to {
                break;
            }
            l[i] = v;
            // the changes of one step are one state
            let last_of_step = self.edges.get(k + 1).is_none_or(|e| e.0 != step);
            if step > from && last_of_step {
                out.push((step, l.clone()));
            }
        }
        if !started {
            out.push((from, l));
        }
        out
    }

    /// The first step in `[from, to)` at which `f` holds (`f` reads each light's level by name).
    fn first(&self, from: u64, to: u64, f: impl Fn(Levels<'_>) -> bool) -> Option<u64> {
        self.states(from, to)
            .into_iter()
            .find(|(_, l)| f(&|id: &str| l[self.index(id)]))
            .map(|(s, _)| s)
    }

    /// The levels light `id` took in `[from, to)`, each once.
    fn levels(&self, id: &str, from: u64, to: u64) -> BTreeSet<u8> {
        let i = self.index(id);
        self.edges
            .iter()
            .filter(|(s, j, _)| *j == i && *s >= from && *s < to)
            .map(|(_, _, v)| *v)
            .collect()
    }

    /// How many times light `id` went dark in `[from, to)`.
    fn falls(&self, id: &str, from: u64, to: u64) -> usize {
        let i = self.index(id);
        let mut was = self.states(from, from + 1)[0].1[i];
        let mut n = 0;
        for &(s, j, v) in &self.edges {
            if j != i || s < from {
                continue;
            }
            if s >= to {
                break;
            }
            n += usize::from(was > 0 && v == 0);
            was = v;
        }
        n
    }

    /// The first change of a grip in `[from, to)` that lights it.
    fn grip_lit(&self, from: u64, to: u64) -> Option<u64> {
        self.first(from, to, |l| REDS.iter().chain(&GREENS).any(|id| l(id) > 0))
    }
}

/// Light effects on, as on a new phone:
///
/// - Power-on: display and keypad lit within 3 s; the grips' start-up show (all eight channels lit, then the
///   lower-left, lower-right and upper-right grip alone in turn, then the four greens fading out); every light dark by
///   the idle screen ("color diodes will blink underneath them", GSMArena's review).
/// - A key at the idle screen: display and keypad fade in (full within 0.5 s), hold about 15 s and fade out, always
///   equal; no grip lit.
/// - A text message: the grips flash with its alert and again about half a minute later while unread; none once read.
/// - A call: every grip channel lit, all four yellow at one moment and green alone at another, the display blinking
///   with them ("the display illumination is also blinking simultaneously"), the keypad's pair off by GenIO 19 at
///   moments. Missed, its reminder flashes about half a minute later ("lights as reminder for missed calls", Nokia's
///   product page).
fn effects_on(c: &mut Checks) -> Result<(), Failed> {
    let mut r = Run::open(false)?;
    let ids = r.ids.clone();
    c.eq("its lights", ids.len(), 10)?;
    r.run_to(r.steps(IDLE_MS))?;
    let idle = r.now();

    // power-on
    let lit = r.first(0, idle, |l| l("display") > 0 && l("keypad") > 0);
    let all = r.first(0, idle, |l| REDS.iter().chain(&GREENS).all(|id| l(id) == 100));
    let alone = |r: &Run, from: u64, grip: &str| {
        r.first(from, idle, |l| {
            REDS.iter().chain(&GREENS).all(|id| (l(id) > 0) == id.starts_with(grip))
        })
    };
    let ll = all.and_then(|a| alone(&r, a, "grip.lower-left."));
    let lr = ll.and_then(|a| alone(&r, a, "grip.lower-right."));
    let ur = lr.and_then(|a| alone(&r, a, "grip.upper-right."));
    let fading = ur.and_then(|a| {
        r.first(a, idle, |l| {
            GREENS.iter().all(|id| l(id) > 0 && l(id) < 100) && REDS.iter().all(|id| l(id) == 0)
        })
    });
    let ms = |s: Option<u64>| s.map(|s| r.ms(s));
    say(&format!(
        "lights {BUILD}: power-on: display and keypad at {} ms; the grips all lit at {} ms, lower-left alone at {} ms, \
         lower-right at {} ms, upper-right at {} ms, the greens fading at {} ms",
        ms(lit).unwrap_or(0),
        ms(all).unwrap_or(0),
        ms(ll).unwrap_or(0),
        ms(lr).unwrap_or(0),
        ms(ur).unwrap_or(0),
        ms(fading).unwrap_or(0),
    ));
    c.ok(
        "the display's and the keypad's light within 3 s of power-on",
        lit.is_some_and(|s| s < r.steps(3_000)),
    )?;
    c.ok("the start-up show: every grip channel lit at once", all.is_some())?;
    c.ok(
        "then the lower-left, the lower-right, the upper-right grip each alone, in turn",
        ur.is_some(),
    )?;
    c.ok("then the four greens fading together", fading.is_some())?;
    let end = r.s.lights();
    c.ok(
        "at the idle screen every light dark (the boot's display light timed out)",
        end.iter().all(|l| l.level == 0),
    )?;

    // a key at the idle screen
    let press = r.now();
    r.key("end")?;
    r.wait(17_000)?;
    let after = r.now();
    let full = r.first(press, after, |l| l("display") == 100);
    let off = full.and_then(|f| r.first(f, after, |l| l("display") < 100));
    let dark = off.and_then(|f| r.first(f, after, |l| l("display") == 0));
    let rise = full.map_or(0, |f| r.levels("display", press, f).len());
    let fall = match (off, dark) {
        (Some(o), Some(d)) => r.levels("display", o, d + 1).len(),
        _ => 0,
    };
    let apart = r.first(press, after, |l| l("keypad") != l("display"));
    say(&format!(
        "lights {BUILD}: a key at {} ms: the display at full {} ms later ({rise} levels on the way), falling from {} ms \
         after the key, dark {} ms after it ({fall} levels)",
        r.ms(press),
        full.map_or(0, |f| r.ms(f - press)),
        off.map_or(0, |o| r.ms(o - press)),
        dark.map_or(0, |d| r.ms(d - press)),
    ));
    c.ok(
        "a key lights the display, fading in to full within 0.5 s",
        full.is_some_and(|f| f - press < r.steps(500)) && rise >= 5,
    )?;
    c.ok(
        "held about 15 s after the key, then fading out within 0.5 s",
        off.is_some_and(|o| o - press > r.steps(13_500) && o - press < r.steps(16_500))
            && dark.is_some_and(|d| d - off.unwrap_or(d) < r.steps(500))
            && fall >= 5,
    )?;
    c.eq("the moments the keypad's light is not the display's", apart, None)?;
    c.eq("a grip lit by a key", r.grip_lit(press, after), None)?;

    // a message arrives, unread, then read
    let sms = r.now();
    r.s.command(Command::SmsIn {
        from: String::from("+15551234"),
        text: String::from("Lights"),
    });
    r.wait(50_000)?;
    let alert = r.grip_lit(sms, sms + r.steps(15_000));
    let alert_all = r.first(sms, sms + r.steps(15_000), |l| {
        REDS.iter().chain(&GREENS).all(|id| l(id) > 0)
    });
    let quiet = alert.map(|a| {
        r.edges
            .iter()
            .filter(|(s, i, v)| *s >= a && *s < a + r.steps(15_000) && *v == 0 && ids[*i].starts_with("grip."))
            .map(|(s, _, _)| *s)
            .max()
            .unwrap_or(a)
    });
    let again = quiet.and_then(|q| r.grip_lit(q + 1, sms + r.steps(50_000)));
    say(&format!(
        "lights {BUILD}: a message at {} ms: the grips flash {} ms later, dark from {} ms, again {} ms after it",
        r.ms(sms),
        alert.map_or(0, |a| r.ms(a - sms)),
        quiet.map_or(0, |q| r.ms(q - sms)),
        again.map_or(0, |a| r.ms(a - sms)),
    ));
    c.ok("a message's alert flashes every grip", alert_all.is_some())?;
    c.ok(
        "and, unread, flashes them again 20 to 50 s after it arrived",
        again.is_some_and(|a| a - sms > r.steps(20_000)),
    )?;
    r.key("select")?;
    r.wait(1_500)?;
    r.key("end")?;
    let read = r.now();
    r.wait(40_000)?;
    let reminded = r.grip_lit(read, r.now());
    c.eq(
        "read, the message is reminded no more",
        reminded.map(|s| r.ms(s - read)),
        None,
    )?;

    // a call rings, is missed
    let call = r.now();
    r.s.command(Command::CallIn {
        from: String::from("+15551234"),
    });
    r.wait(15_000)?;
    let hangup = r.now();
    let ring = |r: &Run, f: &dyn Fn(Levels<'_>) -> bool| r.first(call, hangup, f);
    let yellow = ring(&r, &|l| REDS.iter().chain(&GREENS).all(|id| l(id) > 0));
    let green = ring(&r, &|l| {
        GREENS.iter().all(|id| l(id) > 0) && REDS.iter().all(|id| l(id) == 0)
    });
    let every: Vec<&str> = REDS
        .iter()
        .chain(&GREENS)
        .copied()
        .filter(|id| ring(&r, &|l| l(id) > 0).is_none())
        .collect();
    let blinks = r.falls("display", call, hangup);
    let keys_off = ring(&r, &|l| l("display") > 0 && l("keypad") == 0);
    say(&format!(
        "lights {BUILD}: a call at {} ms: yellow {} ms later, green alone {} ms later, the display dark {blinks} times \
         while it rang",
        r.ms(call),
        yellow.map_or(0, |s| r.ms(s - call)),
        green.map_or(0, |s| r.ms(s - call)),
    ));
    c.eq("the grip channels never lit while it rings", every, Vec::new())?;
    c.ok("the four grips yellow at a moment", yellow.is_some())?;
    c.ok("the four grips green alone at another", green.is_some())?;
    c.ok("the display's light blinking with them", blinks >= 3)?;
    c.ok(
        "the keypad's pair switched off with the display lit (GenIO 19)",
        keys_off.is_some(),
    )?;
    r.s.command(Command::Hangup);
    r.wait(40_000)?;
    let alert_end = r
        .edges
        .iter()
        .filter(|(s, i, v)| *s >= hangup && *s < hangup + r.steps(8_000) && *v == 0 && ids[*i].starts_with("grip."))
        .map(|(s, _, _)| *s)
        .max()
        .unwrap_or(hangup);
    let reminder = r.grip_lit(alert_end + 1, r.now());
    say(&format!(
        "lights {BUILD}: the call missed at {} ms: its reminder {} ms later",
        r.ms(hangup),
        reminder.map_or(0, |s| r.ms(s - hangup)),
    ));
    c.ok(
        "a missed call's reminder flashes the grips 25 to 40 s after it",
        reminder.is_some_and(|s| s - hangup > r.steps(25_000) && s - hangup < r.steps(40_000)),
    )?;
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        r.unsaid,
        0,
    )
}

/// Light effects off (Settings › Light settings › Light effects › Off by keys; the user guide's "to set the light
/// effects on or off"): a call rings and is missed and a text message arrives with every grip dark, and the display's
/// light is steady while the call rings.
fn effects_off(c: &mut Checks) -> Result<(), Failed> {
    let mut r = Run::open(false)?;
    r.run_to(r.steps(IDLE_MS))?;
    // Menu › Settings (the fourth) › Light settings (the fourth) › Light effects › Off (the second)
    for k in [
        "select", "down", "down", "down", "select", "down", "down", "down", "select", "select", "down", "select",
    ] {
        r.key(k)?;
    }
    r.wait(1_500)?;
    r.key("end")?;
    r.wait(1_000)?;
    let call = r.now();
    r.s.command(Command::CallIn {
        from: String::from("+15551234"),
    });
    r.wait(15_000)?;
    let hangup = r.now();
    let blinks = r.falls("display", call, hangup);
    let lit_at_ring = r.first(call, hangup, |l| l("display") == 100);
    r.s.command(Command::Hangup);
    r.wait(40_000)?;
    let sms = r.now();
    r.s.command(Command::SmsIn {
        from: String::from("+15551234"),
        text: String::from("Lights"),
    });
    r.wait(20_000)?;
    let grips = r.grip_lit(call, r.now());
    say(&format!(
        "lights {BUILD}: Light effects off: a call at {} ms, missed, a message at {} ms: a grip lit at {:?} ms, the \
         display dark {blinks} times while it rang",
        r.ms(call),
        r.ms(sms),
        grips.map(|s| r.ms(s)),
    ));
    c.eq(
        "a grip lit by the call, its reminder or the message",
        grips.map(|s| r.ms(s)),
        None,
    )?;
    c.ok("the display lit while it rings", lit_at_ring.is_some())?;
    c.eq("the display's light going dark while it rings", blinks, 0)?;
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        r.unsaid,
        0,
    )
}

/// The Fun Shell fitted (`--fit cover=fun-shell`): the same ten lights and the same start-up show. The cover's twelve
/// LEDs belong to its processor, not the phone.
fn cover(c: &mut Checks) -> Result<(), Failed> {
    let mut r = Run::open(true)?;
    let plain = Run::open(false)?.ids;
    c.eq("its lights, the phone's without the cover", r.ids.clone(), plain)?;
    r.run_to(r.steps(9_000))?;
    let all = r.first(0, r.now(), |l| REDS.iter().chain(&GREENS).all(|id| l(id) == 100));
    say(&format!(
        "lights {BUILD}: the Fun Shell fitted: every grip lit at {:?} ms",
        all.map(|s| r.ms(s))
    ));
    c.ok("the start-up show with the cover fitted", all.is_some())?;
    c.eq(
        "the looks at which the session's Lights events had not said the lights",
        r.unsaid,
        0,
    )
}

fn main() {
    let only = knob::list("NGFXE_LIGHTS_SITUATIONS");
    type Body = fn(&mut Checks) -> Result<(), Failed>;
    let cases: [(&str, &str, Body); 3] = [
        (
            "on",
            "lights rh37-v0622: Light effects on -- power-on, a key, a message, a call and its reminder",
            effects_on,
        ),
        (
            "off",
            "lights rh37-v0622: Light effects off -- a call, its miss and a message with the grips dark",
            effects_off,
        ),
        (
            "cover",
            "lights rh37-v0622: the Fun Shell fitted -- the same lights and start-up show",
            cover,
        ),
    ];
    let mut trials = Vec::new();
    for (key, name, body) in cases {
        if only.as_ref().is_some_and(|o| !o.iter().any(|b| b == key)) {
            continue;
        }
        trials.push(trial::on_die(name, BUILD, false, body));
    }
    trial::run_within_jobs(trials);
}
