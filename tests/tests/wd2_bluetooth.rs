// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' Bluetooth (the 6600's and the 7610's) with a computer beside it: the computer's files arrive in the
//! phone's Inbox once its person says yes, and the phone's go to the computer. Needs `--features wd2` and each one's die
//! in the die cache (`NGFXE_CACHE`; `ngfxe factory build nhl10-v5.53.0 rh51-v4.0421.4` makes them): a loud skip of the
//! phone without it.
//!
//! The die its build pins, started for the first time as an app starts it, with the network on the air and the DSP's own
//! code running (LLE mode). The computer is the apps' ([`Computer`]): their install flow, their engines, on the phone's
//! time. Every key waits for the view it is meant for. The trials hold:
//!
//! - in the apps' own driver, a start of the phone is the same with the PC near and without it, byte for byte, its state
//!   and its record alike: no link is open while the phone's infrared and Bluetooth are off; and the Bluetooth link opens
//!   by itself on a phone whose Bluetooth is on;
//! - while the phone's Bluetooth is off, their link isn't open and nothing passes between the two;
//! - Bluetooth goes on by the menu, the link opens, and the computer finds the phone;
//! - a picture is refused with No, and its row says so; sent again and taken with Yes, it is in the Inbox;
//! - opened there and sent back by the phone's own Send, Via Bluetooth, to the one device its search finds, it comes back
//!   under its name and byte for byte;
//! - the 7610 takes a business card, saves it to its contacts and sends it back from there.
//!
//! It prints the counts, never a pixel. No firmware byte is kept.

use std::time::Duration;

use ngfxe_app_model::content::{ContentFile, ItemView, Stage};
use ngfxe_content::fixture;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::common::LinkId;
use ngfxe_pc::{Arrival, Job, Outcome, Transport};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::near::{self, Media};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::pc::Computer;
use ngfxe_tests::wd2::phone::{HOLD, Phone, SOFT, SOFT_KEYS, panel_took_all, place};
use ngfxe_tests::{fail, read_image};

/// The build.
const BUILD: &str = "nhl10-v5.53.0";
/// What S60 writes over the soft keys for a new message ("Show", "Exit"), ...
const SHOW_SHA256: &str = "9840c72d8a23a954ce07dc8b89a75cc6d1cabd649f6cf55e58bc30f99c8ca53f";
/// ... for a question ("Yes", "No") ...
const YES_SHA256: &str = "b8d76cfb2232548675db3804d091087f788cb93ccdce4d56da7d58b523fb71d5";
/// ... while it searches for devices ("Stop") ...
const STOP_SHA256: &str = "1857ad1c35e9f0e22214586055d5469a34c1b9dd8418c24d9b38d3078e19d75f";
/// ... and once its search is over and a device stands in the list ("Select", "Cancel"), as over the menu before it.
const SELECT_SHA256: &str = "bc82b257e4945dda9e5daa88efeaf6ddfe9c6bf648c2058ad13416ba4cd23f37";
/// The rows between the title and the soft keys with the picture sent, as the phone's viewer shows it: it stands empty for
/// a second or two before.
const BODY: std::ops::Range<usize> = 48..190;
const PICTURE_SHA256: &str = "0cbc87d9a6a70ec232e64c60879eb8c0ec08b1d8af8c6600165067b0c617868c";
/// How long the phone may take to take a file, or to answer a key.
const SENT_BY: u64 = 60 * SECOND;

/// The 7610's build.
const BUILD_7610: &str = ngfxe_tests::wd2::BUILD;
/// Its first start's messages have come and gone by then, and no key meets them.
const SETTLED: u64 = 45 * SECOND;
/// The card it takes: a name and a mobile number, as phones write them.
const CARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nTEL;CELL:+15550099\r\nEND:VCARD\r\n";

/// The rows of [`BODY`] with that card opened from its Inbox.
const CARD_SHA256: &str = "1507a25de5c8de84b0f1466c053e680314e236166a009d358e3d3a4d77e8b1cf";
/// What it writes over the soft keys in its contacts ("Options", "Exit").
const OPTIONS_SHA256: &str = "4d21c591f0af63db46c7faf2c5ba461037308288d7a6db8502021234d039157a";

/// How long the driver's phone runs from its start: past the first start's first question.
const START: u64 = 40 * SECOND;

/// The PC near a phone that has nothing on the air.
fn nothing_moves(c: &mut Checks) -> Result<(), Failed> {
    near::nothing_moves(c, &Media::from(read_image(BUILD)?), [false, true, true, false], START)
}

/// The PC near a 7610 that has nothing on the air: it has no infrared.
fn nothing_moves_7610(c: &mut Checks) -> Result<(), Failed> {
    let media = Media::from(read_image(BUILD_7610)?);
    near::nothing_moves(c, &media, [false, false, true, false], START)
}

/// The computer beside the phone.
fn computer(p: &Phone) -> Result<&Computer, Failed> {
    p.pc.as_deref().ok_or_else(|| fail("no computer"))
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

/// Sends `file` as *Install content...* does, answers the phone's question with `answer`, and runs to the item's end.
fn send(p: &mut Phone, file: ContentFile, answer: &str) -> Result<ItemView, Failed> {
    let name = file.name.clone();
    let id = p.pc.as_mut().ok_or_else(|| fail("no computer"))?.install(file);
    p.until_drawn(
        "\"Receive message via Bluetooth from ngfxe PC?\"",
        SENT_BY,
        SOFT_KEYS,
        YES_SHA256,
    )?;
    p.press(answer, HOLD)?;
    p.until(&format!("the end of sending {name}"), SENT_BY, |p| {
        p.pc.as_ref().is_some_and(|pc| pc.done(id))
    })?;
    computer(p)?
        .item(id)
        .ok_or_else(|| fail(format!("{name}: no row of it is left")))
}

/// The files of both.
fn files_both_ways(c: &mut Checks) -> Result<(), Failed> {
    let mut p = Phone::first_start("wd2_bluetooth", BUILD, read_image(BUILD)?)?;
    let pc = Computer::with_bluetooth(&p.f.s);
    p.meets(pc);
    p.on(5 * SECOND)?;
    c.eq(
        "no link and nothing said while the phone's Bluetooth is off",
        (p.f.s.link_open(LinkId::BT), computer(&p)?.crossed),
        (false, (0, 0)),
    )?;
    // Connect., Bluetooth: Bluetooth on; the phone's name is asked for first
    keys(&mut p, "menu down down down down right right select select lsk select")?;
    p.until("the phone on the air", SENT_BY, |p| p.f.s.link_open(LinkId::BT))?;
    idle(&mut p)?;
    // the apps' driver on this phone: its link opens by itself
    let (_, open) = near::run(Media::from(read_image(BUILD)?), Some(p.save()?), true, SECOND)?;
    c.eq("in the apps the Bluetooth link alone is open now", open, [false, true])?;

    // S60 sends a GIF on, and not a PNG
    let picture = fixture::gif_of(64, 48);
    let refused = send(&mut p, ContentFile::new("grey.gif", picture.clone()), "rsk")?;
    c.ok(
        &format!("No: the row says that the phone did not take it: {:?}", refused.stage),
        matches!(refused.stage, Stage::Refused { .. }),
    )?;
    p.on(2 * SECOND)?;
    let taken = send(&mut p, ContentFile::new("grey.gif", picture.clone()), "lsk")?;
    c.ok(
        &format!("Yes: the row says that the phone has it: {:?}", taken.stage),
        matches!(taken.stage, Stage::Sent { late: false, .. }),
    )?;
    p.until_drawn("\"1 new message\"", SENT_BY, SOFT_KEYS, SHOW_SHA256)?;

    // Show; Options, Send, Via Bluetooth; the device found
    p.press("lsk", HOLD)?;
    p.until_drawn("the picture", SENT_BY, BODY, PICTURE_SHA256)?;
    keys(&mut p, "lsk down select down")?;
    p.press("select", HOLD)?;
    p.until_drawn("the search", SENT_BY, SOFT_KEYS, STOP_SHA256)?;
    p.until_drawn("\"ngfxe PC\" found", SENT_BY, SOFT_KEYS, SELECT_SHA256)?;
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
    panel_took_all(c, &p.f.s)
}

/// A business card to the 7610 and from it.
fn card_7610(c: &mut Checks) -> Result<(), Failed> {
    let soft = &SOFT[place(BUILD_7610)?];
    let mut p = Phone::first_start("wd2_bluetooth", BUILD_7610, read_image(BUILD_7610)?)?;
    let pc = Computer::with_bluetooth(&p.f.s);
    p.meets(pc);
    p.on(SETTLED)?;
    c.eq(
        "no link and nothing said while the phone's Bluetooth is off",
        (p.f.s.link_open(LinkId::BT), computer(&p)?.crossed),
        (false, (0, 0)),
    )?;
    p.bluetooth_on_or_again(BUILD_7610)?;
    idle(&mut p)?;

    let pc = p.pc.as_mut().ok_or_else(|| fail("no computer"))?;
    pc.job(Job::ObexPush {
        on: Transport::Bluetooth,
        name: String::from("iris.vcf"),
        mime: None,
        data: CARD.to_vec(),
        obex_max: 0x2000,
        timeout: Duration::from_secs(60),
    });
    p.until_drawn(
        "\"Receive message via Bluetooth from ngfxe PC?\"",
        SENT_BY,
        SOFT_KEYS,
        soft.yes,
    )?;
    p.press("lsk", HOLD)?;
    p.until("the end of sending the card", SENT_BY, |p| {
        p.pc.as_ref().is_some_and(|pc| !pc.ended.is_empty())
    })?;
    let ended = &computer(&p)?.ended[0];
    c.ok(
        &format!("Yes: the phone took the card: {ended:?}"),
        matches!(ended, Ok(Outcome::Pushed(_))),
    )?;
    p.until_drawn("\"1 new message\"", SENT_BY, SOFT_KEYS, soft.show)?;
    // Show; Options, Save business card
    p.press("lsk", HOLD)?;
    p.until_drawn("the card", SENT_BY, BODY, CARD_SHA256)?;
    p.keys("lsk select")?;
    idle(&mut p)?;

    // Contacts, the card's name alone in them, a cursor blinking below: Options, Send, Via Bluetooth
    p.keys("menu right")?;
    p.press("select", HOLD)?;
    p.until_drawn("the contacts", SENT_BY, SOFT_KEYS, OPTIONS_SHA256)?;
    p.on(2 * SECOND)?;
    p.keys("lsk up up up up up up select up")?;
    p.finds(BUILD_7610, "select")?;
    p.press("select", HOLD)?;
    p.until("a file from the phone", SENT_BY, |p| {
        p.pc.as_ref().is_some_and(|pc| !pc.came.is_empty())
    })?;
    let came = computer(&p)?.came.iter().map(|a| match a {
        Arrival::Arrived { name, bytes, .. } => (name.clone(), String::from_utf8_lossy(bytes).into_owned()),
        a => (a.to_string(), String::new()),
    });
    let sent = (
        String::from("Tester Iris.vcf"),
        String::from_utf8_lossy(CARD).into_owned(),
    );
    c.eq("the contact came", came.collect::<Vec<_>>(), vec![sent])?;
    idle(&mut p)?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    trial::run(vec![
        trial::on_die(
            "wd2: a 6600 whose infrared and Bluetooth are off starts the same with the PC near and without it",
            BUILD,
            false,
            nothing_moves,
        ),
        trial::on_die(
            "wd2: a 7610 whose Bluetooth is off starts the same with the PC near and without it",
            BUILD_7610,
            false,
            nothing_moves_7610,
        ),
        trial::on_die(
            "wd2: the 6600's Bluetooth takes a picture from a computer once its person says yes and sends it back",
            BUILD,
            false,
            files_both_ways,
        ),
        trial::on_die(
            "wd2: the 7610's Bluetooth takes a business card once its person says yes, and sends the contact",
            BUILD_7610,
            false,
            card_7610,
        ),
    ]);
}
