// SPDX-License-Identifier: MPL-2.0

//! The 9500 carried and opened: its lid closed and opened again during a call, and a memory card in its slot. Needs
//! `--features upp-omap1`.
//!
//! Firmware trials (`--ignored`) on the phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build ra2-v4.55.01` makes them), a loud skip without them. The built-in SIM card in, the default cell
//! on the air, the network's time nine in the morning, the DSP's own code running (LLE mode).
//!
//! - *the lid in a call*: a call comes in at the desk and is answered with the lid open. The lid closes: the display
//!   inside goes dark, the cover shows who is spoken to, and the call goes on. It opens: the desk is back, and the call
//!   still goes on. In each of the three the network takes the phone's speech frames, none of them broken, and the far
//!   end is heard. The Telephone program ends the call.
//! - *a memory card*: the phone starts with a card in its slot, a text on it. Its File manager shows the text on the
//!   card, and Documents opens it from there.
//!
//! It prints the steps and counts, never a byte of the phone's memory. No firmware byte is kept.

use ngfxe_app_files::PhoneTime;
use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_emu_proto::api::Command;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::omap1::{COVER, DESK, DRAWN_BY, Drawn, HOLD, MAIN, Part, RA2, from_desk, made, morning, open, speech};
use ngfxe_tests::phone::{Phone, Said, Start};
use ngfxe_tests::soak::{SECOND, secs};

/// Who calls.
const CALLER: &str = "+15550123";
/// How long the network and the phone take for a call's steps.
const CALLED_BY: u64 = 20 * SECOND;
/// The call coming in, on the main display: the number and "CALLING".
const CALLING: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 190..490,
        rows: 60..140,
    },
    sha256: "28136b02cef88bfbc2a392b6384fa4b6b7e2c8a28820bb19f4f8ae0049f4aac4",
};
/// The call on the cover, answered: its sign and the number, between the bars of the signal and the battery.
const ON_THE_COVER: Drawn = Drawn {
    part: Part {
        display: COVER,
        columns: 14..118,
        rows: 14..48,
    },
    sha256: "159d33a9e93860c9187f2c75a094d1da571d5efdc85e639c49cd7fde22f771ca",
};
/// The Telephone program in the call: the number and "ACTIVE", without the seconds beside them.
const ACTIVE: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 190..400,
        rows: 70..118,
    },
    sha256: "7a137141aefb9d8924c25042afc2d71822b06c5d33452c3c3bb4f53bbeadc0ac",
};

/// A call is judged over so long, the far end playing its music, by the measure of `wd2_network`:
const TALK: u64 = 4 * SECOND;
/// a block of 10 ms counts as heard above this RMS \[S\],
const HEARD_RMS: f64 = 100.0;
/// and more than these are heard.
const HEARD: usize = 50;
/// The speech frames of [`TALK`], 50 a second, less those of a handful of control blocks.
const FRAMES: u32 = 190;

/// Runs until the network has said `words` since step `from`.
fn says(p: &mut Phone, from: u64, words: &str) -> Result<(), Failed> {
    p.until(&format!("the network's {words:?}"), CALLED_BY, |p| {
        p.heard(from, |s| matches!(s, Said::Net(l) if l.contains(words)))
    })
}

/// The call goes on over [`TALK`]: the phone's speech frames come whole, and the far end is heard.
fn goes_on(c: &mut Checks, p: &mut Phone, how: &str) -> Result<(), Failed> {
    let (taken, broken) = speech(p)?;
    let mut pcm = Vec::new();
    p.f.s.drain_audio(&mut pcm);
    pcm.clear();
    p.on(TALK)?;
    p.f.s.drain_audio(&mut pcm);
    let block = ngfxe_part_audio::AUDIO_RATE as usize / 100;
    let rms = |b: &[i16]| (b.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / block as f64).sqrt();
    let heard = pcm.chunks_exact(block).filter(|b| rms(b) > HEARD_RMS).count();
    let (now, broken_now) = speech(p)?;
    let (frames, bad) = (now - taken, broken_now - broken);
    c.ok(
        &format!("{how}: {frames} speech frames, {bad} of them broken; {heard} blocks of the far end heard"),
        frames >= FRAMES && bad == 0 && heard > HEARD,
    )
}

/// Whether the main display is dark.
fn dark(p: &Phone) -> bool {
    let shown = p.part_of(MAIN, 0..640, 0..200);
    !shown.is_empty() && shown.iter().all(|&b| b == 0)
}

/// The lid closed and opened again during a call (the module's text).
fn the_lid_in_a_call(c: &mut Checks) -> Result<(), Failed> {
    let start = Start {
        heard: true,
        ..morning()
    };
    let mut p = from_desk("omap1_lid: the lid in a call", RA2, start)?;
    let from = p.at();
    p.give(Command::CallIn {
        from: String::from(CALLER),
    });
    p.until_shown("the call coming in", CALLED_BY, &CALLING)?;
    p.press("cba1", HOLD)?;
    says(&mut p, from, "call active")?;
    p.until_shown("the desk again, the call answered", DRAWN_BY, &DESK[0])?;
    goes_on(c, &mut p, "the lid open")?;
    p.lid(false);
    p.until("the display inside dark", DRAWN_BY, dark)?;
    p.until_shown("the call on the cover", DRAWN_BY, &ON_THE_COVER)?;
    goes_on(c, &mut p, "the lid closed")?;
    p.lid(true);
    p.until_shown("the desk, the lid open again", DRAWN_BY, &DESK[0])?;
    goes_on(c, &mut p, "the lid open again")?;
    c.ok(
        "nobody hung up",
        !p.heard(from, |s| matches!(s, Said::Net(l) if l.contains("hangs up"))),
    )?;
    p.press("kb-telephone", HOLD)?;
    p.until_shown("the call in the Telephone program", DRAWN_BY, &ACTIVE)?;
    p.press("cba4", HOLD)?;
    says(&mut p, from, "the phone hangs up")?;
    say(&format!("{}: over after {}", p.f.test, secs(p.at() - from)));
    p.press("kb-desk", HOLD)?;
    p.until_shown("the desk, the call over", DRAWN_BY, &DESK[0])
}

/// The text on the card, and what it says.
const NOTE: (&str, &[u8]) = ("Note.txt", b"This was read from the memory card.\r\n");
/// How long the File manager may take to list the card.
const LISTED_BY: u64 = 40 * SECOND;
/// The desk's folder Office, open: its File manager chosen, the fourth of its programs.
const OFFICE: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 100..540,
        rows: 0..200,
    },
    sha256: "1913cb91d214f46ed18855aa1b0bd202fe14042ee4d13befb2e433861b0142e5",
};
/// The File manager's tree: the phone's memory, its two folders, and the memory card, chosen.
const TREE: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 34..290,
        rows: 0..190,
    },
    sha256: "e51e098c3f41e6d66a7e6ca96a382acf63c11c1b8856d5431e54b7b9c922a526",
};
/// The card opened: its name, and the text on it with its icon.
const ON_THE_CARD: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 34..300,
        rows: 0..60,
    },
    sha256: "3b88ba4ef41b66675314ba8bdde94850e3f3bdb66fb2b30d8a559c7b2401cb35",
};
/// The text opened in Documents, right of the cursor before its first letter.
const READ: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 48..540,
        rows: 0..200,
    },
    sha256: "82991b8d56a988e9b973975f34edd4326b5fe4502cf8b53e994c15ebf1fd5cd8",
};

/// A memory card put in and read (the module's text).
fn a_memory_card(c: &mut Checks) -> Result<(), Failed> {
    let given = Given {
        path: String::from(NOTE.0),
        data: Some(NOTE.1.to_vec()),
        time: None,
    };
    let now = PhoneTime::new(2026, [1, 1, 9, 0, 0]).ok_or_else(|| fail("a time"))?;
    let card = new_card(SECTORS_32_MB, now, &[given]).map_err(|e| fail(format!("the card: {e}")))?;
    let start = Start {
        card: Some(card.to_file()),
        ..morning()
    };
    let mut p = open("omap1_lid: a memory card", made(RA2)?, start)?;
    p.to_desk(RA2)?;
    let from = p.at();
    // the folder Office is the desk's second, the File manager its fourth
    p.press("kb-right", HOLD)?;
    p.on(HOLD)?;
    p.press("cba1", HOLD)?;
    p.on(6 * SECOND)?;
    for _ in 0..3 {
        p.press("kb-right", HOLD)?;
        p.on(5 * HOLD)?;
    }
    p.until_shown("the File manager in Office", DRAWN_BY, &OFFICE)?;
    p.press("cba1", HOLD)?;
    p.on(15 * SECOND)?;
    for _ in 0..3 {
        p.press("kb-down", HOLD)?;
        p.on(5 * HOLD)?;
    }
    p.until_shown("the memory card in the File manager's tree", LISTED_BY, &TREE)?;
    p.press("cba1", HOLD)?;
    p.until_shown("the text on the card", LISTED_BY, &ON_THE_CARD)?;
    p.press("cba1", HOLD)?;
    p.until_shown("the text opened", LISTED_BY, &READ)?;
    say(&format!("{}: over after {}", p.f.test, secs(p.at() - from)));
    c.ok("the phone has not fallen", p.f.s.telephone() == Some(true))
}

fn main() {
    let trials = vec![
        trial::on_die(
            "omap1: the 9500's lid closed and opened during a call",
            RA2,
            true,
            the_lid_in_a_call,
        ),
        trial::on_die("omap1: the 9500 reads a memory card put in", RA2, true, a_memory_card),
    ];
    trial::run(trials);
}
