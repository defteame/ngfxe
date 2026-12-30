// SPDX-License-Identifier: MPL-2.0

//! The calls of the 9500, and the texts of the 9500 and the 7710, on the built-in network. Needs
//! `--features upp-omap1`.
//!
//! Firmware trials on each phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`; `ngfxe factory
//! build ra2-v4.55.01 rm12-v02300` makes them), a loud skip of the phone without them. Each goes on from the phone's
//! desk ([`ngfxe_tests::omap1::desk`]), the DSP's own code running (LLE mode).
//!
//! - *the calls*: a call rings at the 9500, which takes it and ends it; then it dials a number, which rings and
//!   answers, and ends that call too. While each is up, the network takes the phone's speech frames, every one good.
//! - *the texts*: a text is written on the phone as a person writes it, and the network has it, to its number and in
//!   its words. Then a text comes, the phone's note says so, and opened it shows the sender and the words.
//! - *a text in a call* (`--ignored`): the same two while a call is up, and the call goes on beside them until it is
//!   ended on the phone.
//!
//! Not covered: *Close* on a text that came, on the 7710. At the first text after a start the phone opens Messaging by
//! itself, about 4 s after the note; where *Open* is tapped before that, a second one starts, and *Close* leaves an
//! empty window in front \[C:run\]. So the trials open Messaging and send first, and leave the text that came open.
//!
//! What a display shows is known by the SHA-256 of a part of it where no clock, date, sign or cursor stands. No
//! firmware byte is kept.

use ngfxe_emu_proto::api::Command;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;
use ngfxe_tests::omap1::{DESK, DRAWN_BY, Drawn, HOLD, MAIN, PHONES, Part, RA2, from_desk, morning, place, speech};
use ngfxe_tests::phone::{Phone, Said, Start};
use ngfxe_tests::soak::{SECOND, secs};

/// Who calls. The far end's sound goes by the last digit, here a tune.
const CALLER: &str = "+15550123";
/// Who sends a text, and its words.
const TEXTER: (&str, &str) = ("+15550100", "Good morning");
/// The number the phone dials and writes to.
const NUMBER: &str = "5550199";
/// The words it writes.
const WORDS: &str = "Hello";
/// The longest the network may take to reach the phone, and the phone to answer it: a page, a channel and what follows
/// \[S; C:run: a call rings after 2.1 s, a text is there after 2.6 s\].
const REACHED_BY: u64 = 10 * SECOND;
/// How long a phone may take from *Send* until the network has the text \[C:run: 6 to 8 s\].
const SENT_BY: u64 = 20 * SECOND;
/// How long the first message, or *Messaging* itself, may take to stand there \[C:run: up to 20 s on the 7710\].
const OPENS_BY: u64 = 45 * SECOND;
/// How long a call is held for its speech to be counted.
const HELD: u64 = 3 * SECOND;
/// Speech frames a second on a traffic channel, and those of one of its multiframes, of 120 ms, which may be on its way
/// at either end of [`HELD`].
const FRAMES: (u64, u64) = (50, 6);

/// What stands in `columns` and `rows` of the main display.
const fn at(columns: std::ops::Range<usize>, rows: std::ops::Range<usize>, sha256: &'static str) -> Drawn {
    Drawn {
        part: Part {
            display: MAIN,
            columns,
            rows,
        },
        sha256,
    }
}

/// The 9500's command buttons, the column beside the inner display's programs.
const fn buttons(sha256: &'static str) -> Drawn {
    at(556..640, 0..200, sha256)
}

/// [`PHONES`] as a call rings: *Answer*, *Silence*, *Reject*. The 7710 takes no key before they stand there.
const RINGS: [Drawn; 2] = [
    buttons("b27a971c013c1b05ecadcf193d40a1d48ceac4b1bbfcbb8a8eb03d4a4f80a006"),
    at(
        64..404,
        186..236,
        "694a1c5b2f6503cc9a8ada5d5ae224babaac5266813a378aee1400fecc70df59",
    ),
];
/// [`PHONES`]' telephone while a call is up: *Audio controls*, *New call*, *Mute*, *End call*; *Hold*, *End*.
const TALKS: [Drawn; 2] = [
    buttons("4fea9a678ce33b4d356718de6cebda23cb6d0a41baf5129f766927e645894fe8"),
    at(
        140..374,
        186..236,
        "ad84af1b01471e7e86ef4e1e80900fb6469d17868560e3e8bf8214fe08b592a9",
    ),
];
/// The telephone's directory, once a call is over: *Call*, *Recent calls*, *Voice mailbox*, *Exit*.
const DIRECTORY: Drawn = buttons("7572dcc6db3caf0d0011051e86a16c47d01f7b5a9995f31d07b8280d9ee92a56");
/// [`NUMBER`] in the directory's field, the cursor behind it left out.
const DIALLED: Drawn = at(
    125..181,
    162..188,
    "ff1932c17da826a89e877f5f029fffdcff023ef4516b861db9fda20f9630ee8a",
);

/// A phone's way to a text that came: what says so, the sender and the words once it is opened.
struct Comes {
    /// The note.
    note: Drawn,
    /// The sender.
    sender: Drawn,
    /// The words.
    words: Drawn,
}

/// [`PHONES`]' notes and texts.
const COMES: [Comes; 2] = [
    Comes {
        note: at(
            115..525,
            28..160,
            "8d66a432e652cef8f808125d0d2f8e2740e43fd0c4f3516a5597988409eeb547",
        ),
        sender: at(
            40..425,
            20..46,
            "aa23cec22fdba0cb8716f1cb9f5ce36182d62afcd3ccca7983a81fd6c066a5c0",
        ),
        words: at(
            50..160,
            84..112,
            "86e3cefac0a5b8d54c85d0326f104eb375d7e7be0bbbece46ed1b354807bd92c",
        ),
    },
    Comes {
        note: at(
            85..360,
            136..162,
            "693e65191c62b8bff10dbfc8ff38513a4d19de4915a89428c33323eb8d75ecad",
        ),
        sender: at(
            88..340,
            50..80,
            "9adadef128a1136b3eb2ac1bece75d0824b0eeed5fac6ce85f6be7a39b91549c",
        ),
        words: at(
            16..160,
            138..166,
            "fd3fd51f088cfb39da0aa02cb2448192dea87b41fba81ddcb8da7f6b9cb94cc9",
        ),
    },
];

/// A phone's way to a text of its own.
struct Writes {
    /// *Messaging* with what it offers.
    messaging: Drawn,
    /// An empty text message.
    empty: Drawn,
    /// [`NUMBER`] in its field.
    number: Drawn,
    /// [`WORDS`] below, the cursor behind them left out.
    words: Drawn,
    /// *Messaging* again once the text is on its way.
    left: Drawn,
}

/// [`PHONES`]' way.
const WRITES: [Writes; 2] = [
    Writes {
        messaging: buttons("4e3d30a75ecf39812fe734a69d71c0000ec407473fb798b0d5444f2fd2481c83"),
        empty: buttons("601fd7c38b0bf20f25254ebdb6d44aeacbe0f15d13134263098a9a0b490d6329"),
        number: at(
            40..425,
            16..46,
            "4097ccbd7f71b6b3abf3cfe97907651a73d94f579229599c615fe748c980f4f0",
        ),
        words: at(
            40..83,
            84..112,
            "213640de5971a246d59c68637acf13d5ff5b701edb892fa7b4b1fa8afb212136",
        ),
        left: buttons("4e3d30a75ecf39812fe734a69d71c0000ec407473fb798b0d5444f2fd2481c83"),
    },
    Writes {
        messaging: at(
            512..632,
            60..200,
            "6ee9e6bde805560de003f4b59d1ba139f017baa3c05e888355a9b7df7489a5f5",
        ),
        empty: at(
            512..632,
            60..290,
            "f7e097a743bb4cfbc7c263b4bf9fc02601a1d9014bb311026161963b61fb4e6d",
        ),
        number: at(
            92..340,
            50..80,
            "3589a84ba136002f87178888efc0e65122c753c60a668247ee35a127bf61a2e6",
        ),
        words: at(
            24..60,
            112..138,
            "b72d2d3e36aa385b451c29854d0b7e63c773239257ea7eff4ca31be179719c82",
        ),
        left: at(
            512..632,
            60..200,
            "6ee9e6bde805560de003f4b59d1ba139f017baa3c05e888355a9b7df7489a5f5",
        ),
    },
];
/// The 9500's list of what one may write, *Text message* chosen.
const KINDS: Drawn = at(
    162..420,
    40..160,
    "e0063d42ed28b4c10ccb11b8abafa1ad02980bf384206d5129e1d6bb3f6328f1",
);

/// The 7710's corner once a program stands there without the box *Opening*; while that is up, no tap is taken.
const OPENED: Drawn = at(
    384..506,
    38..50,
    "89add1610e8559204b32bae0aad66f6e6a2af30c1b3711595b0bca3f3a80f433",
);

/// `build`'s phone shows `drawn` as it opens a program or one of its windows, and is ready for a key or the pen.
fn opens(p: &mut Phone, build: &str, what: &str, drawn: &Drawn) -> Result<(), Failed> {
    p.until_shown(what, OPENS_BY, drawn)?;
    if build == RA2 {
        return Ok(());
    }
    p.until_shown("no Opening any more", OPENS_BY, &OPENED)
}

/// The step at which the network said a line that starts with `line`, from step `from` on.
fn when(p: &Phone, from: u64, line: &str) -> Option<u64> {
    p.said.iter().find_map(|(at, s)| match s {
        Said::Net(l) if *at >= from && l.starts_with(line) => Some(*at),
        _ => None,
    })
}

/// Runs until the network says a line that starts with `line`, for at most `within` steps: the step of the line. What
/// was said from step `from` on counts.
fn says(p: &mut Phone, from: u64, line: &str, within: u64) -> Result<u64, Failed> {
    p.until(&format!("the network's {line:?}"), within, |p| {
        when(p, from, line).is_some()
    })?;
    when(p, from, line).ok_or_else(|| fail("the line was there"))
}

/// The call that is up goes on for [`HELD`], and the network takes the phone's speech all the while.
fn talks(c: &mut Checks, p: &mut Phone, what: &str) -> Result<(), Failed> {
    let before = speech(p)?;
    p.on(HELD)?;
    let after = speech(p)?;
    let (taken, bad) = (after.0 - before.0, after.1 - before.1);
    let due = HELD / SECOND * FRAMES.0;
    c.ok(
        &format!(
            "{what}: {taken} speech frames of {due} in {}, {bad} of them bad",
            secs(HELD)
        ),
        bad == 0 && u64::from(taken).abs_diff(due) <= FRAMES.1,
    )
}

/// The 9500 is called at its desk and takes the call.
fn is_called(p: &mut Phone) -> Result<(), Failed> {
    let from = p.at();
    p.give(Command::CallIn { from: CALLER.into() });
    says(p, from, "NET  the phone rings", REACHED_BY)?;
    p.until_shown("the call, with Answer", DRAWN_BY, &RINGS[place(RA2)?])?;
    p.press("cba1", HOLD)?;
    says(p, from, "NET  the phone answers: call active", REACHED_BY)?;
    p.until_shown("the desk, with the call behind it", DRAWN_BY, &DESK[place(RA2)?])
}

/// The 9500's telephone comes in front, with the call that is up.
fn shows_the_call(p: &mut Phone) -> Result<(), Failed> {
    p.press("kb-telephone", HOLD)?;
    p.until_shown("the call, with End call", DRAWN_BY, &TALKS[place(RA2)?])
}

/// The 9500 ends its call with *End call*.
fn hangs_up(p: &mut Phone) -> Result<(), Failed> {
    let from = p.at();
    p.press("cba4", HOLD)?;
    says(p, from, "NET  call cleared by the phone", REACHED_BY)?;
    p.until_shown("the directory once the call is over", DRAWN_BY, &DIRECTORY)
}

/// The calls (the module's text).
fn calls(c: &mut Checks) -> Result<(), Failed> {
    let mut p = from_desk("omap1_texts: the 9500's calls", RA2, heard())?;
    is_called(&mut p)?;
    shows_the_call(&mut p)?;
    talks(c, &mut p, "the call it took")?;
    hangs_up(&mut p)?;
    let from = p.at();
    p.types(NUMBER)?;
    p.until_shown("the number in the directory's field", DRAWN_BY, &DIALLED)?;
    p.press("cba1", HOLD)?;
    says(
        &mut p,
        from,
        &format!("NET  call from the phone to {NUMBER}"),
        REACHED_BY,
    )?;
    let rings = says(&mut p, from, &format!("NET  {NUMBER} rings"), REACHED_BY)?;
    says(&mut p, rings, "NET  call active", REACHED_BY)?;
    p.until_shown("the call it made, with End call", DRAWN_BY, &TALKS[place(RA2)?])?;
    talks(c, &mut p, "the call it made")?;
    hangs_up(&mut p)
}

/// How the trials' calls are started: the far end is heard, the microphone hears nothing.
fn heard() -> Start {
    Start {
        heard: true,
        ..morning()
    }
}

/// Where the 7710's pen goes: the note's *Open*; *Messaging* among the desk's programs; *New text message*; the address
/// field and the text's own, on an empty message; *Send*.
const OPEN: (u16, u16) = (208, 197);
/// See [`OPEN`].
const MESSAGING: (u16, u16) = (180, 295);
/// See [`OPEN`].
const NEW_TEXT: (u16, u16) = (569, 86);
/// See [`OPEN`].
const TO: (u16, u16) = (300, 68);
/// See [`OPEN`].
const BODY: (u16, u16) = (120, 200);
/// See [`OPEN`].
const SEND: (u16, u16) = (569, 86);

/// A text comes to `build`'s phone at its desk: the note says so, and opened it shows who sent it and the words. The
/// 9500 closes it and is at its desk again; on the 7710 it stays open.
fn gets_a_text(c: &mut Checks, p: &mut Phone, build: &str) -> Result<(), Failed> {
    let shown = &COMES[place(build)?];
    let from = p.at();
    p.give(Command::SmsIn {
        from: TEXTER.0.into(),
        text: TEXTER.1.into(),
    });
    let line = format!("NET  sms delivered to the phone (from {})", TEXTER.0);
    let there = says(p, from, &line, REACHED_BY)?;
    p.until_shown("the note that a text came", DRAWN_BY, &shown.note)?;
    if build == RA2 {
        p.press("cba1", HOLD)?;
    } else {
        p.tap(OPEN.0, OPEN.1)?;
    }
    opens(p, build, "the text's words", &shown.words)?;
    c.ok(
        &format!(
            "the text, there {} after it was sent, shows its sender",
            secs(there - from)
        ),
        p.sum(&shown.sender.part) == shown.sender.sha256,
    )?;
    if build == RA2 {
        p.press("cba4", HOLD)?;
        p.until_shown("the desk once the text is closed", DRAWN_BY, &DESK[place(build)?])?;
    }
    Ok(())
}

/// A person writes [`WORDS`] to [`NUMBER`] on `build`'s phone and sends them, and the network has them. The phone is at
/// its desk before and after.
fn sends_a_text(c: &mut Checks, p: &mut Phone, build: &str) -> Result<(), Failed> {
    let shown = &WRITES[place(build)?];
    let keyed = build == RA2;
    if keyed {
        p.press("kb-messaging", HOLD)?;
        opens(p, build, "Messaging", &shown.messaging)?;
        p.press("cba2", HOLD)?;
        p.until_shown("what one may write", DRAWN_BY, &KINDS)?;
        p.press("cba1", HOLD)?;
    } else {
        p.tap(MESSAGING.0, MESSAGING.1)?;
        opens(p, build, "Messaging", &shown.messaging)?;
        p.tap(NEW_TEXT.0, NEW_TEXT.1)?;
    }
    opens(p, build, "an empty message", &shown.empty)?;
    if keyed {
        p.types(NUMBER)?;
        p.press("kb-down", HOLD)?;
        p.types(WORDS)?;
    } else {
        for ((x, y), text) in [(TO, NUMBER), (BODY, WORDS)] {
            p.tap(x, y)?;
            p.draws_keyboard(true)?;
            p.types(text)?;
            p.draws_keyboard(false)?;
        }
    }
    p.until_shown("the number it goes to", DRAWN_BY, &shown.number)?;
    p.until_shown("the words", DRAWN_BY, &shown.words)?;
    let from = p.at();
    if keyed {
        p.press("cba1", HOLD)?;
    } else {
        p.tap(SEND.0, SEND.1)?;
    }
    let line = format!("NET  sms from the phone to {NUMBER} via ");
    let there = says(p, from, &line, SENT_BY)?;
    let words = format!(": \"{WORDS}\"");
    c.ok(
        &format!(
            "the network has the text {} after Send, in its words",
            secs(there - from)
        ),
        p.heard(
            there,
            |s| matches!(s, Said::Net(l) if l.starts_with(&line) && l.ends_with(&words)),
        ),
    )?;
    p.until_shown("Messaging again", OPENS_BY, &shown.left)?;
    p.press(if keyed { "kb-desk" } else { "home" }, HOLD)?;
    p.until_shown("the desk again", DRAWN_BY, &DESK[place(build)?])
}

/// The texts (the module's text).
fn texts(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let mut p = from_desk(&format!("omap1_texts {build}: the texts"), build, morning())?;
    sends_a_text(c, &mut p, build)?;
    gets_a_text(c, &mut p, build)
}

/// A text in a call, one each way (the module's text).
fn texts_in_a_call(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let mut p = from_desk(&format!("omap1_texts {build}: a text in a call"), build, heard())?;
    if build == RA2 {
        is_called(&mut p)?;
    } else {
        let from = p.at();
        p.give(Command::CallIn { from: CALLER.into() });
        says(&mut p, from, "NET  the phone rings", REACHED_BY)?;
        p.until_shown("the call, with Answer", DRAWN_BY, &RINGS[place(build)?])?;
        p.press("send", HOLD)?;
        says(&mut p, from, "NET  the phone answers: call active", REACHED_BY)?;
        p.until_shown("the call, with End", DRAWN_BY, &TALKS[place(build)?])?;
        p.press("home", HOLD)?;
        p.until_shown("the desk, with the call behind it", DRAWN_BY, &DESK[place(build)?])?;
    }
    let up = p.at();
    sends_a_text(c, &mut p, build)?;
    gets_a_text(c, &mut p, build)?;
    talks(c, &mut p, "the call beside the texts")?;
    c.ok("the call was up all the while", when(&p, up, "NET  call ").is_none())?;
    if build == RA2 {
        shows_the_call(&mut p)?;
        hangs_up(&mut p)
    } else {
        let from = p.at();
        p.press("end", HOLD)?;
        says(&mut p, from, "NET  call cleared by the phone", REACHED_BY)?;
        Ok(())
    }
}

fn main() {
    let mut trials: Vec<Trial> = vec![trial::on_die(
        "omap1: the 9500 takes a call and ends it, then calls a number and ends that call",
        RA2,
        false,
        calls,
    )];
    for (build, phone) in PHONES {
        trials.push(trial::on_die(
            &format!("omap1: the {phone} sends a text written on it, and shows one that comes"),
            build,
            false,
            move |c| texts(c, build),
        ));
        trials.push(trial::on_die(
            &format!("omap1: the {phone} sends a text and gets one in a call, and the call goes on"),
            build,
            true,
            move |c| texts_in_a_call(c, build),
        ));
    }
    trial::run(trials);
}
