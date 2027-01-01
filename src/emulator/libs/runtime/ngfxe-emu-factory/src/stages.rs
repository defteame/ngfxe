// SPDX-License-Identifier: MPL-2.0

//! The factory's machine stages, each a session run in process: opened with the stage's options and its media as bytes,
//! run to its end as `ngfxe run` runs it (slices of 4 M steps, every stop at the top of a step), and its die taken from
//! what `finish` leaves (`--nor-out`'s bytes). A run keeps every line printed (the stage's log, `work/stage*.log`), the
//! messages the scripted PC received (`Session::drain_fbus_received`, the `FBUS <<` lines), the first power-off's reason
//! (`PowerEvent::reason`) and each time the phone started again by itself. A stage that booted the DSP's own code
//! translated also leaves the translator's profile, which the phones made from the die start warm from (`crate::make`);
//! it is never part of the die.

use std::collections::VecDeque;

use ngfxe_desc::{Field, FirstKey, FirstPress};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::DisplayId;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{ExitKind, Line, PowerKind};
use ngfxe_emu_session::{FbusReceived, Frame, GuestDuration, RunStop, Session, SessionInputs};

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

/// The keys of a first start as a scripted user presses them (`STEP:KEY:HOLD`), and the step of its last press. The
/// touches are the running session's ([`Hand`]).
#[must_use]
pub fn pressed(keys: &[FirstKey]) -> (String, u64) {
    let steps = steps_of(keys);
    let all: Vec<String> = keys
        .iter()
        .zip(&steps)
        .filter_map(|(k, at)| match k.press {
            FirstPress::Key(name) => Some(format!("{at}:{name}:{KEY_HELD}")),
            _ => None,
        })
        .collect();
    (all.join(","), steps.last().copied().unwrap_or_default())
}

/// The touches of a first start, which the running session is given, each at its step ([`run_seen`]). The keys are the
/// run's script ([`pressed`]).
#[derive(Debug, Default)]
pub struct Hand {
    /// The display touched; `None` on a board without a touch screen, where no touch is given.
    display: Option<DisplayId>,
    /// The touches still to come, each its number from 1, its step and what it is.
    left: VecDeque<(usize, u64, FirstPress)>,
    /// What lifts the finger that is down, and the step it is given at.
    lift: Option<(u64, Command)>,
    /// The first touch that was not made, as its field was nowhere on the display, by its number.
    missed: Option<usize>,
}

impl Hand {
    /// The touches among `keys`, on `display`.
    #[must_use]
    pub fn new(keys: &[FirstKey], display: Option<DisplayId>) -> Self {
        let left = (1..).zip(keys).zip(steps_of(keys));
        Self {
            display,
            left: left
                .filter(|((_, k), _)| !matches!(k.press, FirstPress::Key(_)))
                .map(|((n, k), at)| (n, at, k.press))
                .collect(),
            ..Self::default()
        }
    }

    /// The first touch that was not made, as its field was nowhere on the display, by its number from 1.
    #[must_use]
    pub fn missed(&self) -> Option<usize> {
        self.missed
    }

    /// The step something is given at next.
    fn next_at(&self) -> Option<u64> {
        let press = self.left.front().map(|p| p.1);
        let lift = self.lift.as_ref().map(|l| l.0);
        press.into_iter().chain(lift).min()
    }

    /// What is given at `now`, in its order: `shown` finds a field on the display as it stands, by its middle.
    fn given(&mut self, now: u64, shown: impl Fn(&Field) -> Option<(u16, u16)>) -> Vec<Command> {
        let mut out = Vec::new();
        while let Some(due) = self.next_at().filter(|at| *at <= now) {
            if let Some((_, up)) = self.lift.take_if(|l| l.0 <= due) {
                out.push(up);
                continue;
            }
            let Some((n, at, press)) = self.left.pop_front() else {
                break;
            };
            let Some(display) = self.display else { continue };
            let place = match press {
                FirstPress::Key(_) => continue,
                FirstPress::Touch { x, y } | FirstPress::Light { x, y } => Some((x, y)),
                FirstPress::TouchField(field) => shown(&field),
            };
            let Some((x, y)) = place else {
                self.missed.get_or_insert(n);
                continue;
            };
            let touch = |down| Command::Pointer { display, x, y, down };
            out.push(touch(true));
            self.lift = Some((at + TOUCH_HELD, touch(false)));
        }
        out
    }
}

/// The middle of `field` on the display `f`: of the pixels of its colour in its part. `None` where the part has none.
#[must_use]
pub fn middle_of(field: &Field, f: &Frame<'_>) -> Option<(u16, u16)> {
    let (columns, rows) = (field.columns.0..field.columns.1, field.rows.0..field.rows.1);
    let lines = (0u16..).zip(f.rgb.chunks_exact(usize::from(f.width.max(1)) * 3));
    // the first and the last column, and the first and the last row
    let mut span: Option<(u16, u16, u16, u16)> = None;
    for (y, line) in lines.filter(|(y, _)| rows.contains(y)) {
        for (x, rgb) in (0u16..).zip(line.chunks_exact(3)) {
            if columns.contains(&x) && *rgb == field.rgb {
                let (left, right, top, _) = span.unwrap_or((x, x, y, y));
                span = Some((left.min(x), right.max(x), top, y));
            }
        }
    }
    span.map(|(left, right, top, bottom)| (left.midpoint(right), top.midpoint(bottom)))
}

/// Opens a session with `opts` and `inputs` and runs it as `ngfxe run` would (`opts.run.steps` from where it starts),
/// through its end of run; the die is `finish`'s. The power key is held for one second unless `opts` say.
///
/// # Errors
/// [`FactoryError::Failed`] (at `stage`) when the session refuses to open, breaks, or ends with a failing exit.
pub fn run(stage: Stage, opts: SessionOptions, inputs: SessionInputs) -> Result<Run, FactoryError> {
    run_seen(stage, opts, inputs, &mut Hand::default(), &mut |_| true)
}

/// [`run`] with the speed switches on that the phone's nodes ask the apps to turn on ([`Session::app_speed`]), those
/// alone of what an app's opening does ([`Session::open_app`]). The machine does the same with and without them, so the
/// die is the same; they take memory, so a procedure chooses them where its phone gains more than that.
///
/// # Errors
/// [`run`]'s.
pub fn run_at_speed(stage: Stage, opts: SessionOptions, inputs: SessionInputs) -> Result<Run, FactoryError> {
    run_from(stage, opts, inputs, at_speed, &mut Hand::default(), &mut |_| true)
}

pub(crate) fn at_speed(s: &mut Session) {
    for name in s.app_speed() {
        let _ = s.set_speed(name, true);
    }
}

/// [`run`], each press of `hand` given at its step, and the session shown to `look` after each slice (some 160 ms of the
/// phone's at most), whose `false` ends the run there: for a stage that ends when the phone has come to rest. A look
/// changes nothing in the machine.
///
/// # Errors
/// [`run`]'s.
pub fn run_seen(
    stage: Stage,
    opts: SessionOptions,
    inputs: SessionInputs,
    hand: &mut Hand,
    look: &mut dyn FnMut(&Session) -> bool,
) -> Result<Run, FactoryError> {
    run_from(stage, opts, inputs, |_| {}, hand, look)
}

/// [`run_seen`], the session given to `begin` once it is open, before its first step.
pub(crate) fn run_from(
    stage: Stage,
    opts: SessionOptions,
    inputs: SessionInputs,
    begin: impl FnOnce(&mut Session),
    hand: &mut Hand,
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
    while s.steps() < target {
        let now = s.steps();
        for c in hand.given(now, |field| s.frames().first().and_then(|f| middle_of(field, f))) {
            s.command(c);
        }
        let next = hand.next_at().map_or(target, |at| target.min(at));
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
/// set has answered with that.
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
        let mut hand = Hand::new(&start, Some(DisplayId(0)));
        assert_eq!(
            given(&mut hand, None),
            [
                touch(second, 64, 32, true),
                touch(second + TOUCH_HELD, 64, 32, false),
                touch(second * 7 / 2, 576, 288, true),
                touch(second * 7 / 2 + TOUCH_HELD, 576, 288, false),
                touch(second * 9 / 2, 320, 160, true),
                touch(second * 9 / 2 + TOUCH_HELD, 320, 160, false),
            ]
        );
        assert_eq!(hand.missed(), None);
        let mut none = Hand::new(&start, None);
        assert_eq!(given(&mut none, None), [], "a board without a touch screen");
    }

    fn touch(at: u64, x: u16, y: u16, down: bool) -> (u64, Command) {
        let display = DisplayId(0);
        (at, Command::Pointer { display, x, y, down })
    }

    /// All that `hand` gives and when, a field's middle at `stands` on the display.
    fn given(hand: &mut Hand, stands: Option<(u16, u16)>) -> Vec<(u64, Command)> {
        let mut out = Vec::new();
        while let Some(at) = hand.next_at() {
            let now = hand.given(at, |_| stands);
            out.extend(now.into_iter().map(|c| (at, c)));
        }
        out
    }

    /// A touch meant for a field is made at its middle, wherever it stands. One that finds no field is not made and is
    /// told.
    #[test]
    fn a_touch_finds_its_field() {
        let box_of = Field {
            columns: (0, 4),
            rows: (0, 4),
            rgb: [1, 2, 3],
        };
        let start = [
            FirstKey::key(1_000, "select"),
            FirstKey::touch_field(1_000, box_of),
            FirstKey::touch(1_000, 5, 6),
        ];
        let second = MACHINE_HZ;
        let last = [
            touch(second * 3, 5, 6, true),
            touch(second * 3 + TOUCH_HELD, 5, 6, false),
        ];
        let mut hand = Hand::new(&start, Some(DisplayId(0)));
        let found = [
            touch(second * 2, 146, 124, true),
            touch(second * 2 + TOUCH_HELD, 146, 124, false),
        ];
        assert_eq!(given(&mut hand, Some((146, 124))), [found, last.clone()].concat());
        assert_eq!(hand.missed(), None);
        let mut nowhere = Hand::new(&start, Some(DisplayId(0)));
        assert_eq!(given(&mut nowhere, None), last);
        assert_eq!(nowhere.missed(), Some(2));
    }

    /// A field's middle is that of its colour's pixels in its part alone.
    #[test]
    fn a_field_is_found_by_its_colour_in_its_part() {
        // six columns, four rows: the colour at the columns 2 to 4 of the rows 1 to 3, and once in the last column
        let at = |x: usize, y: usize| (2..=4).contains(&x) && y >= 1 || (x, y) == (5, 0);
        let rgb: Vec<u8> = (0..24)
            .flat_map(|n| if at(n % 6, n / 6) { [9, 8, 7] } else { [0; 3] })
            .collect();
        let f = Frame {
            display: DisplayId(0),
            width: 6,
            height: 4,
            generation: 0,
            rgb: &rgb,
        };
        let of = |columns, rows, rgb| middle_of(&Field { columns, rows, rgb }, &f);
        assert_eq!(of((0, 5), (0, 4), [9, 8, 7]), Some((3, 2)));
        assert_eq!(of((5, 6), (0, 4), [9, 8, 7]), Some((5, 0)));
        assert_eq!(of((0, 2), (0, 4), [9, 8, 7]), None, "beside it");
        assert_eq!(of((0, 6), (0, 4), [9, 8, 6]), None, "another colour");
        assert_eq!(of((0, 99), (9, 99), [9, 8, 7]), None, "a part off the display");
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
