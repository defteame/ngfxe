// SPDX-License-Identifier: MPL-2.0

//! What is said and heard on the phones with an application engine (the 9500 and the 7710, [`PHONES`]). Needs
//! `--features upp-omap1`.
//!
//! Firmware trials (`--ignored`) on each phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build ra2-v4.55.01 rm12-v02300` makes them), a loud skip of the phone without them. Each goes on from
//! the phone's desk ([`omap1::from_desk`]), the DSPs' own code running (LLE mode), and is judged by the measures of the
//! 7610's trials ([`sound`](ngfxe_tests::omap1::sound)).
//!
//! - *the voice recorder*: opened from the desk, it records the tone at the microphone for [`RECORD`] and plays it back
//!   whole. The microphone is the modem's, the loudspeaker the application processor's: the voice bus between the two,
//!   the speech coder and its decoder are all in it.
//! - *a call*: the network calls, the phone answers. With nobody at its microphone the far end's tune is heard all
//!   through [`CALL`], and the network has a good speech frame of the phone's every 20 ms. Then the echo test calls, which
//!   sends back what it hears: the tone at the microphone comes back, heard while the microphone itself is silent, so that
//!   the phone's own side tone doesn't count. The 9500's lid is open: its call is the hands-free one, and has none.
//!
//! At the desk, as it rings and in the call it is saved, and goes on from the save as it does itself
//! ([`saves`](ngfxe_tests::omap1::saves)).
//!
//! It prints counts and levels, never a sample. No firmware byte is kept.

use std::ops::Range;

use ngfxe_emu_proto::api::Command;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::omap1::saves::go_on;
use ngfxe_tests::omap1::sound::{CALLING, DICTATING, Ear, HEARD, PLAYED, PLAYED_BLOCKS, TALK, Voice};
use ngfxe_tests::omap1::{self, DRAWN_BY, Drawn, HOLD, MAIN, PHONES, Part, RA2, from_desk, morning};
use ngfxe_tests::phone::{Phone, STILL, Said, Start};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::{SECOND, secs};

/// How long the recorder records, as in `wd2_recorder`.
const RECORD: u64 = 5 * SECOND;
/// How long a step may take to its page: a program's first start on a phone as the factory leaves it takes up to 26 s
/// \[C:run\].
const OPENS: u64 = 40 * SECOND;
/// The whole main display.
const fn all(build_is_ra2: bool) -> Part {
    Part {
        display: MAIN,
        columns: 0..640,
        rows: 0..if build_is_ra2 { 200 } else { 320 },
    }
}

/// Who calls, and whose voice is a tune.
const PEER: &str = "+15551234";
/// The echo test: it sends back what it hears, 160 ms later.
const ECHO: &str = "+15550100";
/// How long a call may take to ring, to be answered and to end, as in `wd2_network`.
const ANSWERS: u64 = 10 * SECOND;
/// The network's assignment of the traffic channel and the phone's first speech on it.
const SETTLES: u64 = 2 * SECOND;
/// How long either call is listened to.
const CALL: u64 = 5 * TALK;
/// Speech frames a second on a full-rate channel.
const SPEECH: u64 = 50;

/// What a trial does to a phone.
#[derive(Clone, Copy)]
enum Do {
    /// A key.
    Key(&'static str),
    /// The pen, at a place.
    Tap(u16, u16),
}

impl Do {
    fn to(self, p: &mut Phone) -> Result<(), Failed> {
        match self {
            Do::Key(name) => p.press(name, HOLD),
            Do::Tap(x, y) => p.tap(x, y),
        }
    }
}

/// The names of a phone's keys or commands on its main display, which tell a page.
const fn page(columns: Range<usize>, rows: Range<usize>, sha256: &'static str) -> Drawn {
    let part = Part {
        display: MAIN,
        columns,
        rows,
    };
    Drawn { part, sha256 }
}

/// The names of the 9500's keys beside its main display \[C:run\].
const fn beside(sha256: &'static str) -> Drawn {
    page(556..640, 0..200, sha256)
}

/// The 7710's round key that records and stops \[C:run\].
const fn record_key(sha256: &'static str) -> Drawn {
    page(576..622, 172..218, sha256)
}

/// Where a phone's voice recorder and its calls are. A step stands beside the page it leads to: a program's first start
/// on a phone as the factory leaves it takes up to 26 s \[C:run\], its page white meanwhile.
struct Ways {
    /// From the desk to the recorder; a step without a page chooses something on the page that is there.
    recorder: &'static [(Do, Option<Drawn>)],
    /// Record, Stop and Play.
    record: (Do, Drawn),
    stop: (Do, Drawn),
    play: (Do, Drawn),
    /// The volume up, as often as it takes from the phone's own setting to where the recording is as loud as the 7610's.
    louder: (Do, usize),
    /// The page of a call that rings, known by its *Answer*, and that answered.
    rings: Drawn,
    answer: Do,
}

/// Each of [`PHONES`]' \[C:run\].
const WAYS: [Ways; 2] = [
    Ways {
        recorder: &[
            (Do::Key("kb-right"), None),
            (Do::Key("kb-right"), None),
            (
                Do::Key("cba1"),
                Some(beside(
                    "4c4f25356f7be3e252a797b6597b6945596355e1eee9effd971d7ffae45306c2",
                )),
            ),
            (Do::Key("kb-right"), None),
            (Do::Key("kb-right"), None),
            (
                Do::Key("cba1"),
                Some(beside(
                    "c2ff40f2e40c9337c481ece6faece492e99450d4310e482fbc670308592038ae",
                )),
            ),
        ],
        record: (
            Do::Key("cba1"),
            beside("f5fd4a75716163a71bb2a910a8af641ef6eda8920b760fa83227d3c5dfed8bc1"),
        ),
        stop: (
            Do::Key("cba2"),
            beside("d9efb15b257e099a0bebd321f0cec65125355fb0e0cae2877316a290448ba892"),
        ),
        play: (
            Do::Key("cba2"),
            beside("e060f294c323197776f6972f5295adad1993c21a502e856902f5561e901088d2"),
        ),
        louder: (Do::Key("cba1"), 0),
        rings: beside("b27a971c013c1b05ecadcf193d40a1d48ceac4b1bbfcbb8a8eb03d4a4f80a006"),
        answer: Do::Key("cba1"),
    },
    Ways {
        recorder: &[
            (Do::Tap(285, 235), None),
            (
                Do::Tap(285, 235),
                Some(record_key(
                    "b6c4f9fba11cf61d897a58573625f0413e73cc67d1e8451da5945413eeaf7624",
                )),
            ),
        ],
        record: (
            Do::Tap(600, 195),
            record_key("212e7837461caad6089f57247d3567f9fe46a0e2558f76099db44f578ad6b76c"),
        ),
        // its Play is there again once the recording is kept
        stop: (
            Do::Tap(600, 195),
            page(
                420..484,
                138..202,
                "5d2f6ab23b3c627b6d6bb8384fcca2246bcb120d25550f9973bee95ca5bb2c32",
            ),
        ),
        play: (
            Do::Tap(452, 168),
            record_key("212e7837461caad6089f57247d3567f9fe46a0e2558f76099db44f578ad6b76c"),
        ),
        louder: (Do::Tap(609, 87), 3),
        rings: page(
            70..180,
            190..232,
            "519bd2255ab813714482d192c2a4e9069508a34bc452cbf6d3e3bc79fe61df78",
        ),
        answer: Do::Tap(125, 211),
    },
];

/// Does `step` on `p`, and waits until the page `what` has come.
fn turns(p: &mut Phone, (step, shows): &(Do, Drawn), what: &str) -> Result<(), Failed> {
    step.to(p)?;
    p.until_shown(what, OPENS, shows)
}

/// The voice recorder (the module's text).
fn recorder(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let ((build, _), ways, t0) = (PHONES[at], &WAYS[at], std::time::Instant::now());
    let display = all(build == RA2);
    let mut p = from_desk(&format!("omap1_sound {build}: the voice recorder"), build, morning())?;
    go_on(c, &mut p, build, "at its desk", &morning())?;
    for (step, shows) in ways.recorder {
        let before = p.sum(&display);
        step.to(&mut p)?;
        match shows {
            Some(shows) => p.until_shown("the program", OPENS, shows)?,
            None => drop(p.until_still(&display, &before, STILL, DRAWN_BY)?),
        }
    }
    let mut ear = Ear::new(&mut p);
    turns(&mut p, &ways.record, "Stop, as it records")?;
    Voice::new(&p, DICTATING).speaks(&mut p, &mut ear, RECORD)?;
    turns(&mut p, &ways.stop, "Play, the recording kept")?;
    let (step, times) = ways.louder;
    for _ in 0..times {
        step.to(&mut p)?;
        p.on(SECOND / 2)?;
    }
    ear = Ear::new(&mut p);
    let from = p.at();
    turns(&mut p, &ways.play, "Stop, as it plays")?;
    ear.listens(&mut p, PLAYED)?;
    steady(&p.f.s)?;
    let (played, strongest) = ear.toned();
    say(&format!(
        "omap1_sound {build}: played from {}: {played} block(s) of 10 ms with the tone, the strongest {strongest:.0}; \
         {:.0} s of host time",
        secs(from),
        t0.elapsed().as_secs_f64()
    ));
    c.ok(
        &format!("the recorder plays the microphone's tone back, over {PLAYED_BLOCKS} blocks ({played})"),
        played > PLAYED_BLOCKS,
    )
}

/// `from` calls the phone at its desk, which answers.
fn called(c: &mut Checks, at: usize, from: &str) -> Result<Phone, Failed> {
    let build = PHONES[at].0;
    let start = Start {
        heard: true,
        ..morning()
    };
    let mut p = from_desk(
        &format!("omap1_sound {build}: a call from {from}"),
        build,
        start.clone(),
    )?;
    let says = |p: &Phone, from: u64, line: &str| p.heard(from, |s| matches!(s, Said::Net(t) if t.starts_with(line)));
    let began = p.at();
    p.give(Command::CallIn {
        from: String::from(from),
    });
    p.until("ringing", ANSWERS, |p| says(p, began, "NET  the phone rings"))?;
    // the 9500 shows the call up to 12 s after it rings: its program starts for it [C:run]
    p.until_shown("the call and its Answer", DRAWN_BY, &WAYS[at].rings)?;
    if from == PEER {
        go_on(c, &mut p, build, "that rings", &start)?;
    }
    WAYS[at].answer.to(&mut p)?;
    p.until("answered", ANSWERS, |p| says(p, began, "NET  the phone answers"))?;
    c.ok(&format!("the phone answers {from}"), true)?;
    p.on(SETTLES)?;
    if from == PEER {
        go_on(c, &mut p, build, "in a call", &start)?;
    }
    Ok(p)
}

/// The call of `p` was held for [`CALL`], from when the network's counts were `before`, and `heard` is what the ear had of `who`.
fn held(c: &mut Checks, p: &Phone, before: (u32, u32), who: &str, heard: (usize, f64)) -> Result<(), Failed> {
    steady(&p.f.s)?;
    let (speech, bad) = omap1::speech(p)?;
    let (speech, bad) = (speech - before.0, bad - before.1);
    let ended = p.heard(
        p.at() - CALL,
        |s| matches!(s, Said::Net(t) if t.starts_with("NET  call cleared")),
    );
    c.ok(
        &format!(
            "the call holds for {} s ({speech} speech frames taken from the phone, {bad} failing their check)",
            CALL / SECOND
        ),
        bad == 0 && u64::from(speech) + 1 >= CALL / SECOND * SPEECH && !ended,
    )?;
    let (fewest, loudest) = heard;
    c.ok(
        &format!(
            "{who} heard all through the call: {fewest} block(s) of 10 ms or more in every {} s, the loudest at RMS \
             {loudest:.0}",
            TALK / SECOND
        ),
        fewest > HEARD,
    )
}

/// A call heard both ways (the module's text).
fn call(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let mut p = called(c, at, PEER)?;
    let (before, mut ear) = (omap1::speech(&p)?, Ear::new(&mut p));
    ear.listens(&mut p, CALL)?;
    held(c, &p, before, "the far end's tune", ear.heard())?;
    drop(p);
    let mut p = called(c, at, ECHO)?;
    let (before, mut ear) = (omap1::speech(&p)?, Ear::new(&mut p));
    let mut voice = Voice::new(&p, CALLING);
    voice.speaks(&mut p, &mut ear, CALL)?;
    say(&format!(
        "{}: with the side tone {:?}, without {:?}",
        p.f.test,
        ear.heard(),
        ear.heard_back(&voice)
    ));
    held(
        c,
        &p,
        before,
        "what was said at the microphone, sent back,",
        ear.heard_back(&voice),
    )
}

fn main() {
    let mut trials: Vec<Trial> = Vec::new();
    for (at, (build, phone)) in PHONES.into_iter().enumerate() {
        trials.push(trial::on_die(
            &format!("omap1: the {phone}'s voice recorder records the microphone and plays it back"),
            build,
            true,
            move |c| recorder(c, at),
        ));
        trials.push(trial::on_die(
            &format!("omap1: a call is heard both ways on the {phone}"),
            build,
            true,
            move |c| call(c, at),
        ));
    }
    trial::run(trials);
}
