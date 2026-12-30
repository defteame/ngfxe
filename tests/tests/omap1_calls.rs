// SPDX-License-Identifier: MPL-2.0

//! The Nokia 7710 used with its pen: a call that comes in, and one it makes. Needs `--features upp-omap1`.
//!
//! Firmware trials on the phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build rm12-v02300` makes them), a loud skip without them. The phone is started once and every trial
//! goes on from its desk ([`ngfxe_tests::omap1`]), the DSP's own code running (LLE mode).
//!
//! - *called*: the network calls the phone, it rings and shows its *Answer*; answered with the pen the call stands, the
//!   far end is heard and the phone's own speech reaches the network frame after frame. Its End key ends the call, and
//!   the desk is there again.
//! - *calling*: *Telephone* opens from the desk, the number is tapped in and *Call* calls it: the far end answers and is
//!   heard. It hangs up, and the phone shows its keys again.
//!
//! It prints the counts. No firmware byte, picture or sample is kept: a picture is known by its digest, taken where no
//! clock and no sign changes.

use ngfxe_emu_proto::api::Command;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::omap1::sound::{Ear, HEARD, TALK};
use ngfxe_tests::omap1::{DESK, DRAWN_BY, Drawn, HOLD, MAIN, Part, RM12, from_desk, morning, place, speech};
use ngfxe_tests::phone::{Phone, Said, Start};
use ngfxe_tests::soak::{SECOND, secs};

/// Who calls. The far end's sound goes by the last digit, here a tune.
const PEER: &str = "+15551234";
/// The number the phone calls, the same tune, and where each of its digits is tapped.
const DIALLED: (&str, [(u16, u16); 7]) = (
    "5551234",
    [FIVE, FIVE, FIVE, (117, 116), (248, 116), (380, 116), (117, 164)],
);
/// Where a 5 is tapped.
const FIVE: (u16, u16) = (248, 164);
/// How long the network may take to answer what the phone asks, and the phone what the network asks \[S\].
const ANSWERS: u64 = 15 * SECOND;
/// The network's assignment of the traffic channel and the phone's first speech on it \[S\].
const SETTLES: u64 = 2 * SECOND;
/// How long a call is listened to, whole [`TALK`]s.
const CALL: u64 = 3 * TALK;
/// Speech frames a second on a full-rate channel.
const SPEECH: u64 = 50;

/// *Answer* under the number that calls, and where it is tapped.
const ANSWER: (Drawn, (u16, u16)) = (
    Drawn {
        part: Part {
            display: MAIN,
            columns: 70..180,
            rows: 190..232,
        },
        sha256: "519bd2255ab813714482d192c2a4e9069508a34bc452cbf6d3e3bc79fe61df78",
    },
    (125, 211),
);
/// The first call, and that it is active.
const ACTIVE: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 100..490,
        rows: 148..176,
    },
    sha256: "2c6199fee172d8eb904b8671a5d62b397f139f1794bcdb53076051c5e3aeed4d",
};
/// The keys *Telephone* shows.
const KEYS: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 48..466,
        rows: 108..305,
    },
    sha256: "9cd550ef84ea607a5dc6e1853ea8ba5f3189021ce02a13ced920af209eb1366f",
};
/// Where the desk's *Telephone* is tapped, in the row under its programs.
const TELEPHONE: (u16, u16) = (87, 295);
/// Where *Call* is tapped beside [`KEYS`].
const CALLS: (u16, u16) = (572, 86);

/// Whether the network said a line that starts with `line` from step `from` on.
fn net(p: &Phone, from: u64, line: &str) -> bool {
    p.heard(from, |s| matches!(s, Said::Net(n) if n.starts_with(line)))
}

/// Runs until the network says a line that starts with `line`, from step `from` on.
fn until_net(p: &mut Phone, from: u64, line: &str) -> Result<(), Failed> {
    p.until(line, ANSWERS, |p| net(p, from, line))
}

/// The call that stands is heard for [`CALL`]: the far end all through it, and the phone at the network, a frame every
/// 20 ms, each passing its check.
fn talks(c: &mut Checks, p: &mut Phone, from: u64) -> Result<(), Failed> {
    p.until_shown("the call as an active one", DRAWN_BY, &ACTIVE)?;
    p.on(SETTLES)?;
    let (before, mut ear) = (speech(p)?, Ear::new(p));
    ear.listens(p, CALL)?;
    let (after, (fewest, loudest)) = (speech(p)?, ear.heard());
    let (frames, bad) = (after.0 - before.0, after.1 - before.1);
    c.ok(
        &format!(
            "the far end is heard: {fewest} block(s) of 10 ms or more in every {} s, the loudest at RMS {loudest:.0}",
            TALK / SECOND
        ),
        fewest > HEARD,
    )?;
    c.ok(
        &format!(
            "the network hears the phone for {} s: {frames} speech frames, {bad} failing their check",
            CALL / SECOND
        ),
        bad == 0 && u64::from(frames) + 1 >= CALL / SECOND * SPEECH,
    )?;
    c.ok("the call still stands", !net(p, from, "NET  call cleared"))
}

/// The phone at its desk, the far end's sounds given.
fn at_the_desk(what: &str) -> Result<Phone, Failed> {
    let start = Start {
        heard: true,
        ..morning()
    };
    from_desk(&format!("omap1_calls: {what}"), RM12, start)
}

/// What a trial took.
fn over(p: &Phone, from: u64) {
    say(&format!("{}: over after {}", p.f.test, secs(p.at() - from)));
}

/// A call comes in (the module's text).
fn called(c: &mut Checks) -> Result<(), Failed> {
    let mut p = at_the_desk("called")?;
    let from = p.at();
    p.give(Command::CallIn {
        from: String::from(PEER),
    });
    until_net(&mut p, from, "NET  the phone rings")?;
    let (answer, (x, y)) = ANSWER;
    p.until_shown("the call and its Answer", DRAWN_BY, &answer)?;
    p.tap(x, y)?;
    until_net(&mut p, from, "NET  the phone answers")?;
    talks(c, &mut p, from)?;
    p.press("end", HOLD)?;
    until_net(&mut p, from, "NET  call cleared by the phone")?;
    p.until_shown("the desk again", DRAWN_BY, &DESK[place(RM12)?])?;
    over(&p, from);
    Ok(())
}

/// The phone calls (the module's text).
fn calling(c: &mut Checks) -> Result<(), Failed> {
    let mut p = at_the_desk("calling")?;
    let from = p.at();
    p.tap(TELEPHONE.0, TELEPHONE.1)?;
    p.until_shown("Telephone's keys", DRAWN_BY, &KEYS)?;
    let (number, digits) = DIALLED;
    for (x, y) in digits {
        p.tap(x, y)?;
        p.on(HOLD)?;
    }
    p.tap(CALLS.0, CALLS.1)?;
    until_net(&mut p, from, "NET  call from the phone")?;
    c.ok(
        "it calls the number tapped",
        net(&p, from, &format!("NET  call from the phone to {number}")),
    )?;
    until_net(&mut p, from, "NET  call active")?;
    talks(c, &mut p, from)?;
    p.give(Command::Hangup);
    until_net(&mut p, from, "NET  call cleared by the far end")?;
    p.until_shown("Telephone's keys again", DRAWN_BY, &KEYS)?;
    over(&p, from);
    Ok(())
}

fn main() {
    trial::run(vec![
        trial::on_die(
            "omap1: the 7710 is called, answers with its pen and hears who calls",
            RM12,
            false,
            called,
        ),
        trial::on_die(
            "omap1: the 7710 calls a number tapped in, and the far end is heard",
            RM12,
            false,
            calling,
        ),
    ]);
}
