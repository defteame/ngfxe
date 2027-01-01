// SPDX-License-Identifier: MPL-2.0

//! The factory's machine stages, each a session run in process: opened with the stage's options and its media as bytes,
//! run to its end as `ngfxe run` runs it (slices of 4 M steps, every stop at the top of a step), and its die taken from
//! what `finish` leaves (`--nor-out`'s bytes). A run keeps every line printed (the stage's log, `work/stage*.log`), the
//! messages the scripted PC received (`Session::drain_fbus_received`, the `FBUS <<` lines), the first power-off's reason
//! (`PowerEvent::reason`) and each time the phone started again by itself. A stage that booted the DSP's own code
//! translated also leaves the translator's profile, which the phones made from the die start warm from (`crate::make`);
//! it is never part of the die.

use ngfxe_desc::{FirstKey, FirstPress};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::DisplayId;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{ExitKind, Line, PowerKind};
use ngfxe_emu_session::{FbusReceived, GuestDuration, RunStop, Session, SessionInputs};

use crate::error::{FactoryError, Stage};
use crate::procedure::dct4::MACHINE_HZ;

/// Steps per run slice (`ngfxe run`'s): the events are drained between slices.
pub(crate) const SLICE: u64 = 1 << 22;

/// What a stage's run left.
#[derive(Clone, Debug)]
pub struct Run {
    /// The die as the guest left it (`--nor-out`'s bytes): the session's first medium (every UPP board has one, a TIKU
    /// board a NAND beside it).
    pub die: Vec<u8>,
    /// The session's other media as the guest left them, each by its slot (`tiku.nand`), in the board's order; empty
    /// on a board of one medium.
    pub others: Vec<(String, Vec<u8>)>,
    /// Every line the run printed, in order (the stage's log).
    pub lines: Vec<Line>,
    /// The messages the scripted PC received, in order.
    pub rx: Vec<FbusReceived>,
    /// The first power-off: its step and its reason (`power     OFF at step N: <reason>`).
    pub power_off: Option<(u64, String)>,
    /// Each reset of the chip the phone's software asked and each start after a power-off: its step and its line.
    pub started_again: Vec<(u64, String)>,
    /// The step count at the end.
    pub steps: u64,
    /// The DSP translator's profile at the end (`XLP3`), when the stage ran the DSP's own code translated: what the
    /// phones made from the die start warm from. Not the die's: the machine runs the same with or without a translator.
    pub profile: Option<Vec<u8>>,
}

impl Run {
    /// The stage's log: every line, stdout's and stderr's, in order.
    #[must_use]
    pub fn log(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&l.text);
            s.push('\n');
        }
        s
    }
}

/// What the run left since the last drain: its events' lines, the messages the scripted PC received, the first
/// power-off, the phone's further starts.
struct Collected {
    buf: Vec<Event>,
    lines: Vec<Line>,
    rx: Vec<FbusReceived>,
    off: Option<(u64, String)>,
    again: Vec<(u64, String)>,
}

impl Collected {
    fn drain(&mut self, s: &mut Session) {
        s.drain_events(&mut self.buf);
        s.drain_fbus_received(&mut self.rx);
        for e in self.buf.drain(..) {
            if let Event::Power(p) = &e {
                if self.off.is_none()
                    && let Some(why) = p.reason()
                {
                    self.off = Some((p.step, why.to_owned()));
                }
                if matches!(p.kind, PowerKind::Reset | PowerKind::On) {
                    self.again.push((p.step, p.line.text.clone()));
                }
            }
            for l in e.lines() {
                self.lines.push(l.clone());
            }
        }
        // a watched build's progress by the phone's steps, and its stop (`crate::watch`)
        #[cfg(feature = "watch")]
        crate::watch::slice(s);
    }
}

/// `opts` with the power key held for one second from power-on where they don't say, on every board: each published die
/// was made so, and a die's bytes follow its stages' steps, so a phone's own time (`ngfxe_desc::Keypad::start_hold_ms`)
/// would make another die.
fn held_for_a_second(mut opts: SessionOptions) -> SessionOptions {
    opts.machine.power_hold.get_or_insert(MACHINE_HZ);
    opts
}

/// How long each key of a first start is held: 120 ms.
pub const KEY_HELD: u64 = 3_120_000;
/// How long each touch of a first start stays down: 300 ms, as a finger's does.
pub const TOUCH_HELD: u64 = 7_800_000;

/// The steps the presses of a first start begin at.
#[must_use]
pub fn steps_of(keys: &[FirstKey]) -> Vec<u64> {
    keys.iter()
        .scan(0, |at, k| {
            *at += u64::from(k.after_ms) * (MACHINE_HZ / 1_000);
            Some(*at)
        })
        .collect()
}

/// The keys of a first start as a scripted user presses them (`STEP:KEY:HOLD`), and the step of its last press.
#[must_use]
pub fn pressed(keys: &[FirstKey]) -> (String, u64) {
    let steps = steps_of(keys);
    let all: Vec<String> = keys
        .iter()
        .zip(&steps)
        .filter_map(|(k, at)| match k.press {
            FirstPress::Key(name) => Some(format!("{at}:{name}:{KEY_HELD}")),
            FirstPress::Touch { .. } | FirstPress::Light { .. } => None,
        })
        .collect();
    (all.join(","), steps.last().copied().unwrap_or_default())
}

/// The touches of a first start on `display`, each put down and lifted, by their steps ([`run_seen`]).
#[must_use]
pub fn touches(keys: &[FirstKey], display: DisplayId) -> Vec<(u64, Command)> {
    let touch = |x, y, down| Command::Pointer { display, x, y, down };
    keys.iter()
        .zip(steps_of(keys))
        .filter_map(|(k, at)| match k.press {
            FirstPress::Touch { x, y } | FirstPress::Light { x, y } => {
                Some([(at, touch(x, y, true)), (at + TOUCH_HELD, touch(x, y, false))])
            }
            FirstPress::Key(_) => None,
        })
        .flatten()
        .collect()
}

/// Opens a session with `opts` and `inputs` and runs it as `ngfxe run` would (`opts.run.steps` from where it starts),
/// through its end of run; the die is `finish`'s. The power key is held for one second unless `opts` say.
///
/// # Errors
/// [`FactoryError::Failed`] (at `stage`) when the session refuses to open, breaks, or ends with a failing exit.
pub fn run(stage: Stage, opts: SessionOptions, inputs: SessionInputs) -> Result<Run, FactoryError> {
    run_seen(stage, opts, inputs, &[], &mut |_| true)
}

/// [`run`] with the speed switches on that the phone's nodes ask the apps to turn on ([`Session::app_speed`]), those
/// alone of what an app's opening does ([`Session::open_app`]). The machine does the same with and without them, so the
/// die is the same; they take memory, so a procedure chooses them where its phone gains more than that.
///
/// # Errors
/// [`run`]'s.
pub fn run_at_speed(stage: Stage, opts: SessionOptions, inputs: SessionInputs) -> Result<Run, FactoryError> {
    run_from(stage, opts, inputs, at_speed, &[], &mut |_| true)
}

pub(crate) fn at_speed(s: &mut Session) {
    for name in s.app_speed() {
        let _ = s.set_speed(name, true);
    }
}

/// [`run`], each of `touches` given at its step, in their order, and the session shown to `look` after each slice (some
/// 160 ms of the phone's at most), whose `false` ends the run there: for a stage that ends when the phone has come to
/// rest. A look changes nothing in the machine.
///
/// # Errors
/// [`run`]'s.
pub fn run_seen(
    stage: Stage,
    opts: SessionOptions,
    inputs: SessionInputs,
    touches: &[(u64, Command)],
    look: &mut dyn FnMut(&Session) -> bool,
) -> Result<Run, FactoryError> {
    run_from(stage, opts, inputs, |_| {}, touches, look)
}

/// [`run_seen`], the session given to `begin` once it is open, before its first step.
pub(crate) fn run_from(
    stage: Stage,
    opts: SessionOptions,
    inputs: SessionInputs,
    begin: impl FnOnce(&mut Session),
    touches: &[(u64, Command)],
    look: &mut dyn FnMut(&Session) -> bool,
) -> Result<Run, FactoryError> {
    let budget = opts.run.steps;
    let mut s = Session::open(held_for_a_second(opts), inputs)
        .map_err(|e| FactoryError::failed(stage, format!("the session refused: {e}")))?;
    begin(&mut s);
    let hz = s.machine_hz();
    if hz != MACHINE_HZ {
        return Err(FactoryError::failed(
            stage,
            format!("the board's clock is {hz} Hz; the procedure's steps are at 26 MHz"),
        ));
    }
    // the scripted PC's answers as data, from the first step
    s.keep_fbus_received(true);
    let mut got = Collected {
        buf: Vec::new(),
        lines: Vec::new(),
        rx: Vec::new(),
        off: None,
        again: Vec::new(),
    };
    got.drain(&mut s);
    let target = s.steps().saturating_add(budget);
    let mut touches = touches.iter().peekable();
    while s.steps() < target {
        let now = s.steps();
        while let Some((_, c)) = touches.next_if(|(at, _)| *at <= now) {
            s.command(c.clone());
        }
        let next = touches.peek().map_or(target, |(at, _)| target.min(*at));
        let n = (next - now).min(SLICE);
        let stop = s.run(GuestDuration::Steps(n));
        got.drain(&mut s);
        match stop {
            RunStop::Budget => {}
            RunStop::Broken(why) => return Err(FactoryError::failed(stage, format!("the machine broke: {why}"))),
            RunStop::Ended(_) | RunStop::Off | RunStop::Paused | RunStop::Need(_) => break,
        }
        if !look(&s) {
            break;
        }
    }
    s.end();
    got.drain(&mut s);
    let Collected {
        lines, rx, off, again, ..
    } = got;
    let steps = s.steps();
    // the translators' profile, where one ran, as the app reads it
    let profile = s.xlat_profile().filter(|b| b.len() > 8);
    let f = s.finish();
    if let Some(b) = f.broken {
        return Err(FactoryError::failed(stage, format!("the machine broke: {b}")));
    }
    if f.exit != ExitKind::Ok {
        return Err(FactoryError::failed(stage, format!("the run exits {:?}", f.exit)));
    }
    // the die the session left, read through its handle (held whole: its slice, copied once), and the media beside it
    let mut media = f.media.iter().map(|(slot, m)| {
        ngfxe_emu_session::surface::read_whole(&**m)
            .ok()
            .map(|b| (slot.0.clone(), b.into_owned()))
    });
    let die = media
        .next()
        .flatten()
        .map(|(_, b)| b)
        .ok_or_else(|| FactoryError::failed(stage, "the session left no die"))?;
    let others = media
        .map(|m| m.ok_or_else(|| FactoryError::failed(stage, "the session left a medium unread")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Run {
        die,
        others,
        lines,
        rx,
        power_off: off,
        started_again: again,
        steps,
        profile,
    })
}

/// Stage A's answer: the first `0x6D` message with id `0x45`, its step and its result byte (1: the extraction
/// succeeded).
#[must_use]
pub fn extraction_answer(rx: &[FbusReceived]) -> Option<(u64, u8, &[u8])> {
    rx.iter()
        .filter(|r| r.ty == crate::procedure::dct4::PN_FILE)
        .find(|r| r.bytes.len() > 4 && r.bytes.get(3) == Some(&crate::procedure::dct4::EXTRACT_DONE))
        .and_then(|r| Some((r.at, *r.bytes.get(4)?, r.bytes.as_slice())))
}

/// One answer of stage C, found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// What it is.
    pub what: &'static str,
    /// The step it came at.
    pub at: u64,
    /// Its payload.
    pub bytes: Vec<u8>,
}

/// A request a stage C sends between the factory set and the power-off, and the answer it wants.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    /// The step it is sent at.
    pub at: u64,
    /// The type of the message that answers it.
    pub msg_type: u8,
    /// Whether that message's payload is the answer wanted.
    pub ok: fn(&[u8]) -> bool,
    /// The answer, as the stamp names it.
    pub what: &'static str,
}

/// Stage C's answers in order: the boot announced NORMAL (`C0 01`), the factory set answered `NVD_SET_DEFAULT_RESP`
/// with status 0, the power-off answered `68 00`, and the phone switched itself off after the request.
///
/// # Errors
/// [`FactoryError::Failed`] naming the first answer missing or wrong.
pub fn factory_set_check(run: &Run) -> Result<(Vec<Answer>, u64, String), FactoryError> {
    use crate::procedure::dct4::{FACTORY_SET_AT, POWER_OFF_AT};
    factory_set_check_at(
        run,
        (FACTORY_SET_AT, POWER_OFF_AT),
        "factory set User Data: NVD_SET_DEFAULT_RESP, status 0",
        &[],
    )
}

/// [`factory_set_check`] for a stage C that sends the factory set at step `set_at` and the power-off at `off_at`, its
/// answer named `set`, and `asked` between the two, in the order of their steps. A phone whose software resets it in the
/// set ([`reset_in_the_set`]) has answered with that.
///
/// # Errors
/// [`FactoryError::Failed`] naming the first answer missing or wrong.
pub fn factory_set_check_at(
    run: &Run,
    (set_at, off_at): (u64, u64),
    set: &'static str,
    asked: &[Asked],
) -> Result<(Vec<Answer>, u64, String), FactoryError> {
    use crate::procedure::dct4::{PN_MTC, PN_NVD};
    let mode_normal = |b: &[u8]| b.len() > 4 && b.get(3) == Some(&0xC0) && b.get(4) == Some(&1);
    let nvd_ok = |b: &[u8]| b.len() > 7 && b.get(3) == Some(&0x02) && b.get(4..8) == Some(&[0u8; 4][..]);
    let off_ok = |b: &[u8]| b.len() > 4 && b.get(3) == Some(&0x68) && b.get(4) == Some(&0);
    type Check<'a> = (u64, u64, u8, &'a dyn Fn(&[u8]) -> bool, &'static str);
    let mut checks: Vec<Check<'_>> = vec![
        (
            0,
            set_at,
            PN_MTC,
            &mode_normal,
            "the boot: NORMAL mode announced (C0 01)",
        ),
        (set_at, off_at, PN_NVD, &nvd_ok, set),
    ];
    checks.extend(
        asked
            .iter()
            .map(|a| -> Check<'_> { (a.at, off_at, a.msg_type, &a.ok, a.what) }),
    );
    checks.push((off_at, 1 << 62, PN_MTC, &off_ok, "power off: 68 00"));
    let mut out = Vec::new();
    for (after, before, ty, ok, what) in checks {
        let hit = run
            .rx
            .iter()
            .find(|r| after <= r.at && r.at < before && r.ty == ty && ok(&r.bytes))
            .map(|r| Answer {
                what,
                at: r.at,
                bytes: r.bytes.clone(),
            });
        let hit = match hit {
            None if what == set => reset_in_the_set(run, (set_at, off_at), &mode_normal),
            hit => hit,
        };
        out.push(hit.ok_or_else(|| FactoryError::failed(Stage::StageC, format!("no \"{what}\" from the phone")))?);
    }
    match &run.power_off {
        Some((at, why)) if *at >= off_at => Ok((out, *at, why.clone())),
        _ => Err(FactoryError::failed(
            Stage::StageC,
            "the phone did not switch itself off",
        )),
    }
}

/// A factory set sent at `set_at` that the phone's software ended by a reset of its own before `off_at`, with the phone
/// up again after it: the announcement of its mode (`normal`) then. What it wrote by then stays, as in a real phone.
fn reset_in_the_set(run: &Run, (set_at, off_at): (u64, u64), normal: &dyn Fn(&[u8]) -> bool) -> Option<Answer> {
    let (reset, _) = run.started_again.iter().find(|(at, _)| (set_at..off_at).contains(at))?;
    let up = run
        .rx
        .iter()
        .find(|r| (*reset..off_at).contains(&r.at) && r.ty == crate::procedure::dct4::PN_MTC && normal(&r.bytes))?;
    Some(Answer {
        what: "factory set: the phone's own reset, NORMAL mode again",
        at: up.at,
        bytes: up.bytes.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rx(at: u64, ty: u8, bytes: &[u8]) -> FbusReceived {
        FbusReceived {
            at,
            ty,
            src: 0,
            bytes: bytes.to_vec(),
            broadcast: false,
        }
    }

    /// A first start's keys go to the script and its touches to the run, each at the sum of the waits before it; the
    /// last press ends it, whichever it is.
    #[test]
    fn a_first_start_presses_keys_and_touches() {
        let start = [
            FirstKey::touch(1_000, 64, 32),
            FirstKey::key(500, "menu"),
            FirstKey::touch(2_000, 576, 288),
            FirstKey::light(1_000, 320, 160),
        ];
        let second = MACHINE_HZ;
        assert_eq!(
            steps_of(&start),
            [second, second * 3 / 2, second * 7 / 2, second * 9 / 2]
        );
        assert_eq!(pressed(&start), (String::from("39000000:menu:3120000"), second * 9 / 2));
        let display = DisplayId(0);
        let touch = |at, x, y, down| (at, Command::Pointer { display, x, y, down });
        assert_eq!(
            touches(&start, display),
            [
                touch(second, 64, 32, true),
                touch(second + TOUCH_HELD, 64, 32, false),
                touch(second * 7 / 2, 576, 288, true),
                touch(second * 7 / 2 + TOUCH_HELD, 576, 288, false),
                touch(second * 9 / 2, 320, 160, true),
                touch(second * 9 / 2 + TOUCH_HELD, 320, 160, false),
            ]
        );
    }

    /// Stage A's answer is the first file message with id `0x45`, its result the byte after the id; an empty message
    /// or another id is passed over.
    #[test]
    fn the_extraction_answer_is_the_first_0x45_reply() {
        let a = [
            rx(3, 0x6D, &[]),
            rx(5, 0x6D, &[1, 0x40, 0, 0x44, 1]),
            rx(7, 0x15, &[1, 0x40, 0, 0x45, 1, 0]),
            rx(9, 0x6D, &[1, 0x40, 0, 0x45, 1, 0]),
            rx(11, 0x6D, &[1, 0x40, 0, 0x45, 0, 0]),
        ];
        assert_eq!(extraction_answer(&a).map(|x| (x.0, x.1)), Some((9, 1)));
        assert_eq!(extraction_answer(&a[..3]), None);
    }

    /// A stage holds the power key for one second on every board, the one whose phone is started with a longer press
    /// too, and as long as its options say where they do.
    #[test]
    fn a_stage_holds_the_power_key_for_a_second() {
        let held = |hold| {
            let mut o = SessionOptions::default();
            o.machine.power_hold = hold;
            held_for_a_second(o).machine.power_hold
        };
        assert_eq!(held(None), Some(26_000_000));
        assert_eq!(held(Some(0)), Some(0));
        assert_eq!(held(Some(5)), Some(5));
    }
}
