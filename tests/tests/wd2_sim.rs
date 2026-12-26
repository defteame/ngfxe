// SPDX-License-Identifier: MPL-2.0

//! The full SIM card in the WD2 phones (the 7610 and the 6600, [`PHONES`]), as an app gives it: the texts on it, and
//! fixed dialling. Needs `--features wd2` and each phone's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build
//! rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! Each starts its die for the first time with a card that has two texts, a contact and a number that fixed dialling
//! allows, the default cell on the air, the DSP's own code running (LLE mode). It is switched off by its key and started
//! again from what it left. No picture is pinned: a key waits until the screen has changed and stands still.
//!
//! - *texts*: Messaging's *SIM messages* lists both, the card's second first. That one is copied to the Inbox, then
//!   deleted from the card. The phone's own memory has the copy, the card has the other text alone, and the list shows the
//!   same after the restart.
//! - *fixed dialling*: switched on with PIN2 in the settings. A number that isn't on the card's list makes no call, one
//!   that is does; both hold after the restart, and the card's file says that it is on.
//!
//! It prints steps and the card's counts, never a byte of the phones' memory. No firmware byte is kept.

use std::ops::Range;

use ngfxe_card::sim;
use ngfxe_fw_media::Media;
use ngfxe_testkit::synth::sim::{came, card, contact};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{HOLD, Phone, Said, Start, panel_took_all, place};
use ngfxe_tests::{fail, read_image};

/// The texts on the card: who each is from, its words, whether it is unread.
const TEXTS: [(&str, &str, bool); 2] = [
    ("5550177", "It stays there", true),
    ("5550188", "It goes to the Inbox", false),
];
/// The number that fixed dialling allows, and one it doesn't.
const ALLOWED: &str = "5550188";
const OTHER: &str = "5550123";
/// The full card's second code, made up (`ngfxe-part-sim`'s `minisim::codes`).
const PIN2: &str = "5678";
/// A message's record, and the state of one with nothing in it.
const MESSAGE: usize = 176;
const FREE: u8 = 0;

/// The display under its status pane, where the idle screen's clock and the signal are.
const BODY: Range<usize> = 44..208;
/// How long a key waits for the screen it leads to.
const DRAWN_BY: u64 = 20 * SECOND;
/// How long that stands before it is taken as drawn: S60's menu stands empty for part of a second first.
const STILL: u64 = SECOND;
/// Until a call is on its way or refused.
const CALLED: u64 = 9 * SECOND;

/// Each phone's keys from its idle screen to the page with the SIM card's settings: the menu, its Settings, their
/// fifth page, that page's first entry \[C:run\].
const TO_SIM_SETTINGS: [&[&str]; 2] = [
    &[
        "menu", "down", "down", "down", "down", "down", "select", "down", "down", "down", "down", "select", "select",
    ],
    &[
        "menu", "down", "down", "down", "down", "down", "right", "select", "select", "down", "down", "down", "down",
        "select", "select",
    ],
];

/// Presses `key` and waits for the screen it leads to.
fn to(p: &mut Phone, key: &str) -> Result<(), Failed> {
    let before = p.rows(BODY);
    p.press(key, HOLD)?;
    let (mut last, mut since) = (before.clone(), p.at());
    p.until(&format!("another screen, still, after {key}"), DRAWN_BY, |p| {
        let now = p.rows(BODY);
        if now != last {
            (last, since) = (now, p.at());
        }
        last != before && p.at() - since > STILL
    })
}

/// [`to`] for each of `keys`.
fn walk(p: &mut Phone, keys: &[&str]) -> Result<(), Failed> {
    keys.iter().try_for_each(|key| to(p, key))
}

/// From the idle screen to the list of the card's texts: Messaging's options, their second.
fn to_texts(p: &mut Phone) -> Result<(), Failed> {
    walk(p, &["menu", "select", "lsk", "down", "select"])
}

/// The state of each record for a message on `card`.
fn states(card: &[u8]) -> Result<Vec<u8>, Failed> {
    for f in sim::files(card).map_err(fail)? {
        let f = f.map_err(fail)?;
        if f.id == sim::MESSAGES {
            return Ok(f.bytes.chunks_exact(MESSAGE).map(|r| r[0]).collect());
        }
    }
    Err(fail("the card has no messages"))
}

/// Whether `card` says that fixed dialling is on: its codes' last byte.
fn fixed(card: &[u8]) -> Result<bool, Failed> {
    for f in sim::files(card).map_err(fail)? {
        let f = f.map_err(fail)?;
        if f.id == sim::CODES {
            return Ok(f.bytes.last() == Some(&1));
        }
    }
    Err(fail("the card has no codes"))
}

/// The card's file the phones start with.
fn given() -> Vec<u8> {
    let texts = TEXTS.map(|(from, words, unread)| came(from, words, unread));
    let mut file = card(&[contact("Ada Example", "5550177")], &texts);
    let allowed = contact("Bob Example", ALLOWED);
    for n in [sim::FIXED.0, sim::FIXED.1, allowed.len() as u16] {
        file.extend(n.to_be_bytes());
    }
    file.push(allowed.len() as u8);
    file.extend(allowed);
    file
}

/// Switches the phone off, and gives what it leaves: its die and its card's file.
fn left(p: &mut Phone) -> Result<(Vec<u8>, Vec<u8>), Failed> {
    steady(&p.f.s)?;
    p.on(5 * SECOND)?;
    p.falls()?;
    let card = p.f.s.sim_card().ok_or_else(|| fail("no card"))?;
    Ok((p.f.flash(), card))
}

/// `build`'s phone on `die` with the card `sim`; its first start where `first`.
fn open(what: &str, build: &str, die: Vec<u8>, sim: Vec<u8>, first: bool) -> Result<Phone, Failed> {
    let start = Start {
        sim: Some(sim),
        ..Start::default()
    };
    let mut p = Phone::open(what, die, start)?;
    if first {
        p.answers(build)?;
    } else {
        p.registers()?;
        p.on(20 * SECOND)?;
    }
    Ok(p)
}

/// The texts on the card (the module's text).
fn texts(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_sim {build}: texts");
    let mut p = open(&what, build, read_image(build)?, given(), true)?;
    to_texts(&mut p)?;
    // its options, Copy, and the first folder it offers, the Inbox
    walk(&mut p, &["lsk", "down", "select", "lsk"])?;
    // the text's own options, Delete, and Yes
    walk(&mut p, &["select", "lsk", "lsk"])?;
    let one = p.rows(BODY);
    let (die, card) = left(&mut p)?;
    panel_took_all(c, &p.f.s)?;
    drop(p);

    let kept = Media::open(&die).map_err(fail)?.messages().map_err(fail)?;
    let copies = kept.records.iter().filter(|m| m.text == TEXTS[1].1).count();
    c.ok(&format!("the phone's own memory has the copy ({copies})"), copies == 1)?;
    let on_it = states(&card)?;
    c.ok(
        &format!("the card has the first text alone: {on_it:?}"),
        on_it[0] != FREE && on_it[1..].iter().all(|s| *s == FREE),
    )?;

    let mut p = open(&format!("{what}, again"), build, die, card, false)?;
    to_texts(&mut p)?;
    c.ok("the list is the same after a restart", p.rows(BODY) == one)?;
    steady(&p.f.s)?;
    Ok(())
}

/// Calls `number` from the idle screen, and ends it. Whether the network was asked for the call.
fn call(p: &mut Phone, number: &str) -> Result<bool, Failed> {
    let from = p.at();
    for digit in number.chars() {
        p.press(&digit.to_string(), HOLD)?;
        p.on(SECOND / 2)?;
    }
    p.press("send", HOLD)?;
    p.on(CALLED)?;
    let asked = p.heard(
        from,
        |s| matches!(s, Said::Net(l) if l.starts_with("NET  call from the phone to")),
    );
    p.press("end", HOLD)?;
    p.on(3 * SECOND)?;
    p.press("end", HOLD)?;
    p.on(2 * SECOND)?;
    Ok(asked)
}

/// Fixed dialling (the module's text).
fn fixed_dialling(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("wd2_sim {build}: fixed dialling");
    let mut p = open(&what, build, read_image(build)?, given(), true)?;
    c.ok("off, any number is called", call(&mut p, OTHER)?)?;
    walk(&mut p, TO_SIM_SETTINGS[place(build)?])?;
    // its seventh entry, the note that it is off closed, and the third of its options, which asks for PIN2
    walk(&mut p, &["down"; 6])?;
    walk(&mut p, &["select", "lsk", "lsk", "down", "down", "lsk"])?;
    // its caret blinks, so no screen stands still here
    for digit in PIN2.chars() {
        p.press(&digit.to_string(), HOLD)?;
        p.on(SECOND / 2)?;
    }
    to(&mut p, "lsk")?;
    p.press("end", HOLD)?;
    p.on(2 * SECOND)?;
    c.ok("on, a number off the list is not called", !call(&mut p, OTHER)?)?;
    c.ok("one on it is", call(&mut p, ALLOWED)?)?;
    let (die, card) = left(&mut p)?;
    c.ok("the card's file says that it is on", fixed(&card)?)?;
    drop(p);

    let mut p = open(&format!("{what}, again"), build, die, card, false)?;
    c.ok(
        "after a restart a number off the list is not called",
        !call(&mut p, OTHER)?,
    )?;
    c.ok("one on it is", call(&mut p, ALLOWED)?)?;
    steady(&p.f.s)?;
    Ok(())
}

fn main() {
    let trials = PHONES
        .iter()
        .flat_map(|&(build, phone)| {
            [
                trial::on_die(
                    &format!("wd2: the {phone} copies a text from its SIM card, deletes it, and lists the rest"),
                    build,
                    true,
                    move |c| texts(c, build),
                ),
                trial::on_die(
                    &format!("wd2: the {phone} calls the numbers of its SIM card's list alone with fixed dialling on"),
                    build,
                    true,
                    move |c| fixed_dialling(c, build),
                ),
            ]
        })
        .collect();
    trial::run(trials);
}
