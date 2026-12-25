// SPDX-License-Identifier: MPL-2.0

//! The 6600's infrared with a computer in front of it: the computer's files arrive in the phone's Inbox, and the phone's
//! go to the computer. Needs `--features wd2` and the die in the die cache (`NGFXE_CACHE`; `ngfxe factory build
//! nhl10-v5.53.0` makes it): a loud skip without it.
//!
//! The die its build pins, started for the first time as an app starts it, with the network on the air and the DSP's own
//! code running (LLE mode). The computer is the apps' ([`Computer`]): their install flow, their engines, on the phone's
//! time. Every key waits for the view it is meant for. The trials hold:
//!
//! - while the phone's infrared is off, its first start is the same with the computer in front of it and without one, its
//!   state and its sound byte for byte;
//! - infrared goes on by the menu, and the computer finds the phone;
//! - a picture sent, opened from the Inbox and sent back by the phone's own Send, Via infrared, while the computer has
//!   nothing to do but listen, comes back under its name and byte for byte;
//! - every 23 seconds the phone looks by itself at a computer it has met, and asks it for a connection. While an app is
//!   being sent the computer keeps quiet until the phone has done asking, and the app arrives whole;
//! - the phone's installer asks its questions and says that the installation is complete, and the app runs from the menu.
//!
//! It prints the counts, never a pixel. No firmware byte is kept.

use std::time::Duration;

use ngfxe_app_model::content::{ContentFile, Stage};
use ngfxe_assembly::any::AnyNode;
use ngfxe_content::fixture;
use ngfxe_digest::sha256_hex;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_pc::{Arrival, Outcome};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::pc::Computer;
use ngfxe_tests::wd2::phone::{HOLD, Phone, SOFT_KEYS, Start, panel_took_all};
use ngfxe_tests::{fail, read_image};

/// The build.
const BUILD: &str = "nhl10-v5.53.0";
/// What S60 writes over the soft keys for a new message ("Show", "Exit"), ...
const SHOW_SHA256: &str = "9840c72d8a23a954ce07dc8b89a75cc6d1cabd649f6cf55e58bc30f99c8ca53f";
/// ... for a question ("Yes", "No") ...
const YES_SHA256: &str = "b8d76cfb2232548675db3804d091087f788cb93ccdce4d56da7d58b523fb71d5";
/// ... and for the installer's choice ("OK", "Cancel").
const OK_SHA256: &str = "06ae91cca0f705ac2f466475b3036be83b22aed57df56f772c018aa987bb1b00";
/// The rows between the title and the soft keys, as S60 draws "Installation complete" over the Inbox, its box ticked: the
/// last picture of a moving one, there for some tenths of a second.
const BODY: std::ops::Range<usize> = 48..190;
const COMPLETE_SHA256: &str = "525823ff13029e66e0c6e6fb3af274d033dfd305dca81cf9f31e4ce2cc03f18f";
/// The same rows with the picture sent, as the phone's viewer shows it: it stands empty for a second or two before.
const PICTURE_SHA256: &str = "0cbc87d9a6a70ec232e64c60879eb8c0ec08b1d8af8c6600165067b0c617868c";
/// How long the phone may take to take a file, or to answer a key.
const SENT_BY: u64 = 60 * SECOND;
/// When the phone looks for the second time at a computer it has met, after its infrared went on ...
const SECOND_LOOK: u64 = 457 * SECOND / 10;
/// ... and so long before it the app's sending begins: the middle of the three seconds or so that the computer searches.
const BEFORE: u64 = 15 * SECOND / 10;
/// How often the phone asks then for a connection of its own, half a second apart. A connection of the computer's that
/// comes between two of them may be taken and never answered \[C:run\], so it has to wait ([`let_it_ask`]).
const ASKS: usize = 5;
/// The computer has heard the first of them whole: it can't know before that.
const HEARD: Duration = Duration::from_millis(100);
/// The app's colour, which its canvas paints all over.
const COLOUR: [u8; 3] = [0xFF, 0x00, 0xFF];

/// The computer in front of the phone.
fn computer(p: &Phone) -> Result<&Computer, Failed> {
    p.pc.as_deref().ok_or_else(|| fail("no computer"))
}

/// Whether the phone's infrared is on, listening.
fn infrared_on(p: &Phone) -> bool {
    matches!(&p.f.s.assembled().machine.nodes()[0], AnyNode::Wd2(n) if n.fab().devs().accif.ir_hears())
}

/// Presses each of `keys`, a word each, once the view before it is drawn.
fn keys(p: &mut Phone, keys: &str) -> Result<(), Failed> {
    keys.split(' ').try_for_each(|k| p.press_drawn(k))
}

/// Back to the idle screen.
fn idle(p: &mut Phone) -> Result<(), Failed> {
    p.press("end", HOLD)?;
    p.on(2 * SECOND)
}

/// Sends `file` as *Install content...* does, to its end, checks what the phone took, and waits until it says so.
fn send(c: &mut Checks, p: &mut Phone, file: ContentFile) -> Result<(), Failed> {
    let (name, bytes) = (file.name.clone(), file.bytes.len());
    let pc = p.pc.as_mut().ok_or_else(|| fail("no computer"))?;
    let (id, before) = (pc.install(file), pc.ended.len());
    p.until(&format!("the end of sending {name}"), SENT_BY, |p| {
        p.pc.as_ref().is_some_and(|pc| pc.done(id))
    })?;
    let pc = computer(p)?;
    let stage = pc.item(id).map(|i| i.stage);
    let took = pc.ended[before..].iter().map(|r| match r {
        Ok(Outcome::Pushed(r)) => r.sent.as_ref().map(|s| (s.name.clone(), s.bytes)),
        _ => None,
    });
    c.eq(
        &format!("the phone took {name}: {stage:?}"),
        took.collect::<Vec<_>>(),
        vec![Some((name, bytes))],
    )?;
    c.ok(
        "the row says that the phone has it, not that it is installed",
        matches!(stage, Some(Stage::Sent { late: false, .. })),
    )?;
    p.until_drawn("\"1 new message\"", SENT_BY, SOFT_KEYS, SHOW_SHA256)
}

/// The phone asked for a connection of its own while the computer's sending, begun at `began`, was under way, and the
/// computer let it finish. This holds wherever in the computer's search the phone begins to ask, and never for a computer
/// that doesn't wait, also where nothing is lost by that.
fn let_it_ask(c: &mut Checks, p: &Phone, began: Duration) -> Result<(), Failed> {
    let pc = computer(p)?;
    let asked: Vec<Duration> = pc.asked.iter().copied().filter(|&t| t > began).collect();
    c.eq(
        "the times the phone asked for a connection of its own during the sending",
        asked.len(),
        ASKS,
    )?;
    let (first, last) = (asked[0], asked[ASKS - 1]);
    c.ok(
        "the computer's sending was under way by then",
        pc.spoke.iter().any(|&t| began <= t && t < first),
    )?;
    let spoke = pc.spoke.iter().filter(|&&t| first + HEARD < t && t <= last);
    c.eq("the times the computer spoke until the last of them", spoke.count(), 0)
}

/// The phone's first start with its infrared off, the computer in front of it from power-on, listening, or none there:
/// the step it ends at, its state and its sound.
fn start(near: bool) -> Result<(u64, String, String), Failed> {
    let mut p = Phone::open("wd2_infrared", read_image(BUILD)?, Start::default())?;
    if near {
        let mut pc = Computer::with_infrared(&p.f.s);
        pc.listen(true);
        p.meets(pc);
    }
    p.answers(BUILD)?;
    let mut sound = Vec::new();
    p.f.s.drain_audio(&mut sound);
    let sound: Vec<u8> = sound.iter().flat_map(|s| s.to_le_bytes()).collect();
    Ok((
        p.at(),
        sha256_hex(&p.save()?).to_string(),
        sha256_hex(&sound).to_string(),
    ))
}

/// A phone whose infrared is off, and never was on.
///
/// One whose infrared was on with nobody there, and is off again, has two bytes of its state apart once a computer comes:
/// bytes 24959 and 24967 of `wd2.accif`, the read mark and the fill count of the buffer that holds what the phone sent
/// into the air (`AccifIr::to_host`; 207 bytes then). That is no fault: opening the link drops such old bytes on purpose,
/// for every phone. The computer hears none of them, and the phone's step, its sound and all the rest of its state are
/// the same. After infrared was used, with a computer there, not even these differ \[C:run\].
fn nothing_moves(c: &mut Checks) -> Result<(), Failed> {
    c.eq(
        "the same step, state and sound with the computer and without it",
        start(true)?,
        start(false)?,
    )
}

/// The files of both.
fn files_both_ways(c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::first_start("wd2_infrared", BUILD, read_image(BUILD)?)?;
    let mut pc = Computer::with_infrared(&p.f.s);
    pc.listen(true);
    p.meets(pc);
    keys(&mut p, "menu down down down down right right select right")?;
    p.press("select", HOLD)?;
    p.until("infrared on", SENT_BY, infrared_on)?;
    let on = p.at();
    idle(&mut p)?;

    // Show; Options, Send, Via infrared: S60 offers it for a GIF, and not for a PNG
    let picture = fixture::gif_of(64, 48);
    send(c, &mut p, ContentFile::new("grey.gif", picture.clone()))?;
    p.press("lsk", HOLD)?;
    p.until_drawn("the picture", SENT_BY, BODY, PICTURE_SHA256)?;
    keys(&mut p, "lsk down select down down")?;
    p.press("select", HOLD)?;
    p.until("a file from the phone", SENT_BY, |p| {
        p.pc.as_ref().is_some_and(|pc| !pc.came.is_empty())
    })?;
    let came = computer(&p)?.came.iter().map(|a| match a {
        Arrival::Arrived { name, bytes, .. } => (name.clone(), bytes.len(), sha256_hex(bytes).to_string()),
        a => (a.to_string(), 0, String::new()),
    });
    let sent = (
        String::from("grey.gif"),
        picture.len(),
        sha256_hex(&picture).to_string(),
    );
    c.eq("the picture came back", came.collect::<Vec<_>>(), vec![sent])?;
    idle(&mut p)?;

    let begin = on + SECOND_LOOK - BEFORE;
    c.ok("the picture is through before the phone's second look", p.at() < begin)?;
    p.on(begin - p.at())?;
    let began = guest_of(&p.f.s);
    let app = fixture::packed_jar("NgTest", i32::from_be_bytes([0, COLOUR[0], COLOUR[1], COLOUR[2]]), "");
    send(c, &mut p, ContentFile::new("NgTest.jar", app))?;
    let_it_ask(c, &p, began)?;
    // Show brings the Inbox, the app's message first in it; opened: "Install NgTest?" Yes; "Options:" OK; "... is
    // untrusted. Continue anyway?" Yes
    keys(&mut p, "lsk")?;
    p.press("select", HOLD)?;
    for (question, soft_keys) in [
        ("\"Install NgTest?\"", YES_SHA256),
        ("\"Options:\"", OK_SHA256),
        ("\"Continue anyway?\"", YES_SHA256),
    ] {
        p.until_drawn(question, SENT_BY, SOFT_KEYS, soft_keys)?;
        p.press("lsk", HOLD)?;
    }
    p.until("\"Installation complete\"", SENT_BY, |p| {
        p.rows(BODY) == COMPLETE_SHA256
    })?;
    p.on(2 * SECOND)?;
    idle(&mut p)?;
    keys(&mut p, "menu down down down down down down right")?;
    p.press("select", HOLD)?;
    p.until("the app's colour all over the screen", SENT_BY, |p| {
        p.f.s.frames().first().is_some_and(|f| {
            let of = f.rgb.chunks_exact(3).filter(|px| *px == COLOUR).count();
            of * 2 > f.rgb.len() / 3
        })
    })?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    trial::run(vec![
        trial::on_die(
            "wd2: a 6600 whose infrared is off starts the same with a computer in front of it and without one",
            BUILD,
            false,
            nothing_moves,
        ),
        trial::on_die(
            "wd2: the 6600's infrared takes an app and a picture from a computer and sends one back",
            BUILD,
            false,
            files_both_ways,
        ),
    ]);
}
