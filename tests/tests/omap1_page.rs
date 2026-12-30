// SPDX-License-Identifier: MPL-2.0

//! The phones with an application engine (the 9500 and the 7710, [`PHONES`]) on the web over GPRS, and the 7710 put
//! away and opened again. Needs `--features upp-omap1`.
//!
//! Firmware trials on each phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build ra2-v4.55.01 rm12-v02300` makes them), a loud skip of the phone without them. Each phone is
//! started once and every trial goes on from its desk ([`ngfxe_tests::omap1`]): the built-in SIM card in, the default
//! cell on the air with the operator's own pages behind it, the DSP's own code running (LLE mode).
//!
//! - *a page*: the operator sends its settings, as after a first registration. The phone says that they came; they are
//!   opened and saved, on the 9500 with its command buttons, on the 7710 with the pen. Web starts, the address of the
//!   operator's sample page ([`SITE`]) is written, on the 9500 with its keyboard, on the 7710 on the one it draws, and
//!   the connection the settings brought is taken. The page and its picture come through the gateway, 200 OK, and stand
//!   on the display.
//! - *kept*: the 7710 with that page open is saved whole and loaded into a session of its own: the page stands there,
//!   and some seconds on both are the same. Then it is switched off with the list of its power key, and a session of its
//!   own starts what it keeps, its two flash memories and its clock: it comes to its desk and the network with no
//!   question asked, and opens the page again with the connection saved before, no settings sent.
//!
//! Every key and tap waits for the picture it is meant for ([`Step`]), known where no clock, sign or cursor changes. It
//! prints the steps and the network's lines for the page, never a byte of the phones' memory; a trial that fails leaves
//! its last picture as a PPM and says where. No firmware byte is kept.

use std::ops::Range;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::SettingsFormat;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::fail;
use ngfxe_tests::omap1::{
    DESK, DRAWN_BY, Drawn, HOLD, MAIN, PHONES, Part, RM12, STARTED_BY, desk, from_desk, morning, open, place,
};
use ngfxe_tests::phone::{Phone, Said, Start};
use ngfxe_tests::session::{sections_differing, steady};
use ngfxe_tests::soak::{SECOND, secs};

/// The operator's sample page: an address of the operator's own network, which reaches nobody.
const SITE: &str = "sample.operator";
/// The gateway's line for [`SITE`]'s page.
const GOT: &str = "GET http://sample.operator/ -> 200 OK";
/// How long a new 7710 has the network before its programs ask for messages, and how long the pen may rest meanwhile: a
/// message that comes earlier is taken and never shown \[C:run: they ask 79 to 100 s after the registration, and the
/// display locks 90 s after the last touch\]. The network waits as long before it sends its own settings.
const WATCHES: u64 = 114 * SECOND;
/// How often the pen touches the display until then, at a place that does nothing.
const TOUCHES: u64 = 6;
/// How long the settings' message may take to be on the phone, and a program its first start \[C:run: the 7710's
/// messages up to 16 s\].
const OPENS_BY: u64 = 40 * SECOND;
/// How long the page may take once the connection is taken, that one's start included \[C:run: 5 s for its first
/// line\].
const PAGE_BY: u64 = 60 * SECOND;
/// How long the pen rests between two signs of the keyboard the 7710 draws.
const SIGN: u64 = SECOND / 4;
/// How long a phone goes on with its page, for its saved machine to be held to.
const GOES_ON: u64 = 5 * SECOND;
/// How long the 7710 may take to be off after its *Switch off!* \[C:run\].
const OFF_BY: u64 = 40 * SECOND;
/// How long its power key is held for the list of what it switches.
const LIST: u64 = 300 * SECOND / 1_000;

/// What a person does.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Presses a key.
    Key(&'static str),
    /// Taps the display with the pen.
    Tap(u16, u16),
    /// Nothing yet: the next step says what else must stand there first.
    Nothing,
}

/// What stands on the main display, and what is done there.
#[derive(Clone, Debug)]
struct Step {
    /// What it is.
    what: &'static str,
    /// How long it may take.
    within: u64,
    /// How it is known.
    shown: Drawn,
    /// What is done.
    then: Act,
}

/// What stands in `columns` and `rows` of the main display.
const fn on_main(columns: Range<usize>, rows: Range<usize>, sha256: &'static str) -> Drawn {
    Drawn {
        part: Part {
            display: MAIN,
            columns,
            rows,
        },
        sha256,
    }
}

/// The operator's settings opened and saved, on each of [`PHONES`]; the last step is the note that they are saved.
const SETTINGS: [&[Step]; 2] = [
    &[
        Step {
            what: "the box that settings came",
            within: OPENS_BY,
            shown: on_main(
                120..520,
                30..165,
                "4ccdd8c1974d03bf50ff0e032eb73c1f8965634b2988ecc787964054a819f141",
            ),
            then: Act::Key("cba1"),
        },
        Step {
            what: "the settings' message with its commands",
            within: OPENS_BY,
            shown: on_main(
                556..640,
                0..200,
                "aad5e47d70decaf0519c793b78dda211c7649515c805fd7d2fec7ca4b9399d63",
            ),
            then: Act::Key("cba1"),
        },
        Step {
            what: "the box that they are saved",
            within: OPENS_BY,
            shown: on_main(
                74..512,
                66..132,
                "4fd4ae48aebf6ce7492e6cd8ab62c4a37b61bf25244927797f8b95a6c84428b5",
            ),
            then: Act::Key("cba1"),
        },
    ],
    &[
        Step {
            what: "the box that a message came, with its Open",
            within: OPENS_BY,
            shown: on_main(
                155..485,
                182..218,
                "ed6a986864d31259ad7862c41f42c1c5258fc80be600bb61850b5d91296668f0",
            ),
            then: Act::Tap(209, 198),
        },
        Step {
            what: "the settings' message",
            within: OPENS_BY,
            shown: on_main(
                16..300,
                90..290,
                "e23272f7e8b15d143ab279d58e18f6b0c507fbba3cb66111923722c9211336cf",
            ),
            then: Act::Nothing,
        },
        // The phone takes no tap while its sign "Opening" stands.
        Step {
            what: "the settings' message without the sign over it",
            within: OPENS_BY,
            shown: on_main(
                384..506,
                38..50,
                "89add1610e8559204b32bae0aad66f6e6a2af30c1b3711595b0bca3f3a80f433",
            ),
            then: Act::Tap(572, 86),
        },
        Step {
            what: "the note that they are saved",
            within: OPENS_BY,
            shown: on_main(
                340..500,
                48..78,
                "e9c7f71d7c1d832355e16d61a38155ecee384408df408df6766839c670408fc2",
            ),
            then: Act::Key("home"),
        },
    ],
];
/// What starts Web on each of [`PHONES`]: the 9500's key, and the 7710's place in the row under its programs.
const WEB: [Act; 2] = [Act::Key("kb-web"), Act::Tap(274, 295)];
/// Web on each of [`PHONES`] up to where the address is written.
const ADDRESS: [&[Step]; 2] = [
    &[Step {
        what: "Web with the phone's own page",
        within: OPENS_BY,
        shown: on_main(
            30..505,
            2..24,
            "7fc7e13873b679e74c1bf3a0145756cd298b895fc1d64032f51b6f1a35c7d652",
        ),
        then: Act::Key("cba1"),
    }],
    &[
        Step {
            what: "Web with the phone's own page",
            within: OPENS_BY,
            shown: on_main(
                60..300,
                8..46,
                "778b122d000578664cba0ba67763b041cbb6758c64bfc9b41d8040d072add767",
            ),
            then: Act::Tap(230, 294),
        },
        Step {
            what: "the pen's small field",
            within: DRAWN_BY,
            shown: on_main(
                545..575,
                78..248,
                "e02f7fccfdcbafc09a0f442f4b408328a083919e8ebcd92c09e59f212a9f518d",
            ),
            then: Act::Tap(562, 239),
        },
    ],
];
/// Where the address is written on each of [`PHONES`], and what ends it.
const WRITES: [Step; 2] = [
    Step {
        what: "the field for the address",
        within: DRAWN_BY,
        shown: on_main(
            97..480,
            50..104,
            "f923324342f814166ac3f9e3d7d2c2392bd440da805804804dfec6cd2f6c632c",
        ),
        then: Act::Key("cba1"),
    },
    Step {
        what: "the keyboard on the display",
        within: DRAWN_BY,
        shown: on_main(
            246..576,
            102..220,
            "b1630db3bf0f0fce2b559e455fc8d9ecd617e9d79528cd86c581c5da70e18ffb",
        ),
        then: Act::Tap(564, 163),
    },
];
/// The question which connection to take on each of [`PHONES`], the one from the settings chosen.
const CONNECT: [Step; 2] = [
    Step {
        what: "the choice of a connection",
        within: OPENS_BY,
        shown: on_main(
            76..478,
            26..172,
            "3de464741b59704a9af07d5956e26df4f4e950a1cefd06c16053281e952efd80",
        ),
        then: Act::Key("cba1"),
    },
    Step {
        what: "the question whether to connect",
        within: OPENS_BY,
        shown: on_main(
            190..452,
            100..236,
            "9a482d5d1f66fd08a3b71723a44a455dd9f404c8eb68891bde20f0b01979c8dd",
        ),
        then: Act::Tap(262, 193),
    },
];
/// [`SITE`]'s page with its picture on each of [`PHONES`].
const PAGE: [Drawn; 2] = [
    on_main(
        48..545,
        60..190,
        "8c614311825e86ce60bd50569b634e3ec3c8b47b10627ec3df661631914eae44",
    ),
    on_main(
        16..600,
        60..224,
        "19bccba0ab76b9ed6ca22331f9470703f6f2acdb6704c0be9f22073116e7bfb9",
    ),
];
/// The 7710's list of what its power key switches, *Switch off!* chosen, and its OK.
const SWITCH_OFF: Step = Step {
    what: "the list its power key opens",
    within: DRAWN_BY,
    shown: on_main(
        70..570,
        44..200,
        "56cc5285d10faed1a26a5a048eba07be81227c7820d6c14be0b7485e2c952649",
    ),
    then: Act::Tap(207, 247),
};

/// Where the pen writes the signs of [`SITE`] on the keyboard the 7710 draws.
const SIGNS: [(char, (u16, u16)); 10] = [
    ('e', (313, 115)),
    ('r', (341, 115)),
    ('t', (369, 115)),
    ('o', (481, 115)),
    ('p', (509, 115)),
    ('a', (257, 146)),
    ('s', (285, 146)),
    ('l', (481, 146)),
    ('m', (425, 177)),
    ('.', (481, 177)),
];

/// Does `act`.
fn does(p: &mut Phone, act: Act) -> Result<(), Failed> {
    match act {
        Act::Key(name) => p.press(name, HOLD),
        Act::Tap(x, y) => p.tap(x, y),
        Act::Nothing => Ok(()),
    }
}

/// Waits for what `step` is known by.
fn waits(p: &mut Phone, step: &Step) -> Result<(), Failed> {
    p.until_shown(step.what, step.within, &step.shown)
}

/// Takes each of `steps`.
fn takes(p: &mut Phone, steps: &[Step]) -> Result<(), Failed> {
    steps.iter().try_for_each(|step| {
        waits(p, step)?;
        does(p, step.then)
    })
}

/// Writes [`SITE`], the phone at `at` in [`PHONES`]: with the keys of its keyboard, or the pen on the drawn one.
fn writes(p: &mut Phone, at: usize) -> Result<(), Failed> {
    for sign in SITE.chars() {
        if at == 0 {
            let key = if sign == '.' {
                String::from("kb-fullstop")
            } else {
                format!("kb-{sign}")
            };
            p.press(&key, HOLD)?;
            p.on(HOLD)?;
        } else {
            let &(_, (x, y)) = SIGNS
                .iter()
                .find(|(s, _)| *s == sign)
                .ok_or_else(|| fail(format!("no place for {sign:?}")))?;
            p.tap(x, y)?;
            p.on(SIGN)?;
        }
    }
    Ok(())
}

/// The operator's settings come and are saved (the module's text); the 7710 then stands at its desk.
fn settings(p: &mut Phone, at: usize) -> Result<(), Failed> {
    if at == 1 {
        for _ in 0..TOUCHES {
            p.tap(430, 20)?;
            p.on(WATCHES / TOUCHES)?;
        }
    }
    p.give(Command::SettingsIn {
        format: SettingsFormat::All,
    });
    takes(p, SETTINGS[at])?;
    if at == 1 {
        p.until_shown("the desk", DRAWN_BY, &DESK[at])?;
    }
    Ok(())
}

/// Web opens [`SITE`]'s page with the connection the phone has (the module's text), its address written where `steps` of
/// [`ADDRESS`] lead.
fn opens(c: &mut Checks, p: &mut Phone, at: usize, steps: &[Step]) -> Result<(), Failed> {
    does(p, WEB[at])?;
    takes(p, steps)?;
    waits(p, &WRITES[at])?;
    writes(p, at)?;
    does(p, WRITES[at].then)?;
    let from = p.at();
    takes(p, std::slice::from_ref(&CONNECT[at]))?;
    p.until_shown("the page and its picture", PAGE_BY, &PAGE[at])?;
    let said: Vec<&str> = p
        .said
        .iter()
        .filter_map(|(step, s)| match s {
            Said::Net(n) if *step >= from && n.contains(SITE) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    c.ok(
        &format!("{}: the gateway handed over {said:?}", p.f.test),
        said.iter().any(|l| l.contains(GOT)),
    )?;
    steady(&p.f.s)
}

/// `trial` on the phone `p`; if it fails, its last picture is left as a PPM, and it says where.
fn seen(name: &str, mut p: Phone, trial: impl FnOnce(&mut Phone) -> Result<(), Failed>) -> Result<Phone, Failed> {
    let (from, t0) = (p.at(), std::time::Instant::now());
    let dir = TempDir::new("omap1-page").map_err(fail)?;
    let r = trial(&mut p);
    if r.is_err()
        && let Some(f) = p.f.s.frames().iter().find(|f| f.display == MAIN)
    {
        let mut ppm = format!("P6 {} {} 255\n", f.width, f.height).into_bytes();
        ppm.extend_from_slice(f.rgb);
        say(&format!(
            "{}: the last picture: {:?}",
            p.f.test,
            dir.write(&format!("{name}.ppm"), &ppm)
        ));
    }
    dir.finish(r)?;
    say(&format!(
        "{}: {} of the phone's time, {:.0} s of host time",
        p.f.test,
        secs(p.at() - from),
        t0.elapsed().as_secs_f64()
    ));
    Ok(p)
}

/// A page of the web (the module's text).
fn page(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let at = place(build)?;
    let p = from_desk(&format!("omap1_page {build}: a page"), build, morning())?;
    seen(build, p, |p| {
        settings(p, at)?;
        opens(c, p, at, ADDRESS[at])
    })
    .map(drop)
}

/// The 7710 with a page open, saved there, and run on for [`GOES_ON`]: the phone, what was saved, and its state now.
fn put_away(c: &mut Checks, at: usize) -> Result<(Phone, Vec<u8>, Vec<u8>), Failed> {
    let mut saved = Vec::new();
    let p = from_desk("omap1_page: the 7710 to be put away", RM12, morning())?;
    let mut p = seen("away", p, |p| {
        settings(p, at)?;
        opens(c, p, at, ADDRESS[at])?;
        saved = p.save()?;
        p.on(GOES_ON)
    })?;
    let end = p.save()?;
    Ok((p, saved, end))
}

/// What was `saved` opened again and run to the step `to`: the page, then the state `end`.
fn goes_on(c: &mut Checks, at: usize, saved: Vec<u8>, to: u64, end: &[u8]) -> Result<(), Failed> {
    let (made, _) = desk(RM12)?;
    let start = Start {
        snapshot: Some(saved),
        ..morning()
    };
    let p = open("omap1_page: the 7710 saved with its page", made, start)?;
    seen("saved", p, |p| {
        p.until_shown("the page it was saved with", GOES_ON, &PAGE[at])?;
        p.run_to(to)?;
        let now = p.save()?;
        let why = if now == end {
            String::new()
        } else {
            format!(": {}", sections_differing(end, &now))
        };
        c.ok(&format!("it goes on as the first one does{why}"), now == end)
    })
    .map(drop)
}

/// `p` switched off by the list of its power key and opened again with what it keeps: the desk, and a page once more.
fn off_and_on(c: &mut Checks, at: usize, mut p: Phone) -> Result<(), Failed> {
    p.press("home", HOLD)?;
    let p = seen("off", p, |p| {
        p.until_shown("the desk", DRAWN_BY, &DESK[at])?;
        p.press("power", LIST)?;
        takes(p, &[SWITCH_OFF])?;
        p.until("off", OFF_BY, |p| p.f.s.switched_off() == Some(true))
    })?;
    started(c, at, p)
}

/// The phone started with what `off` keeps, which was switched off.
fn started(c: &mut Checks, at: usize, off: Phone) -> Result<(), Failed> {
    let start = Start {
        clock: Some(off.f.s.rtc()),
        ..morning()
    };
    let memory = off.kept()?;
    drop(off);
    let p = open("omap1_page: the 7710 started with what it keeps", memory, start)?;
    seen("kept", p, |p| {
        p.until_shown("its desk, no question asked", STARTED_BY, &DESK[at])?;
        p.to_desk(RM12)?;
        // It keeps what the pen wrote with last: its keyboard comes at once, not the small field.
        opens(c, p, at, &ADDRESS[at][..1])
    })
    .map(drop)
}

/// The 7710 put away and opened again (the module's text).
fn kept(c: &mut Checks) -> Result<(), Failed> {
    let at = place(RM12)?;
    let (p, saved, end) = put_away(c, at)?;
    goes_on(c, at, saved, p.at(), &end)?;
    off_and_on(c, at, p)
}

fn main() {
    let mut trials: Vec<Trial> = PHONES
        .into_iter()
        .map(|(build, phone)| {
            trial::on_die(
                &format!(
                    "omap1: the {phone} takes the operator's settings and opens a page with a picture over GPRS, its \
                     address written on the phone"
                ),
                build,
                false,
                move |c| page(c, build),
            )
        })
        .collect();
    trials.push(trial::on_die(
        "omap1: the 7710 is put away with a page open and opened again, and once more after it was switched off, its \
         settings kept",
        RM12,
        true,
        kept,
    ));
    trial::run(trials);
}
