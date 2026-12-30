// SPDX-License-Identifier: MPL-2.0

//! The Nokia 7710's radio, *Visual Radio*, heard through a headset. Needs `--features upp-omap1`.
//!
//! A firmware trial on the phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build rm12-v02300` makes them), a loud skip without them. It goes on from the phone's desk
//! ([`ngfxe_tests::omap1`]), the DSP's own code running (LLE mode).
//!
//! A headset is put into the Pop-Port: its wire is the radio's aerial, and the phone switches the radio on with one in
//! alone. *Visual Radio* opens switched off; its button switches it on, at 87.5 MHz, where the first of the emulator's
//! stations is, and that is heard. The search finds the next one, at 91.5 MHz, and that is heard too. Muted it is
//! silent, and heard again after. With the headset pulled out the phone switches the radio off and asks for one.
//!
//! It prints what is heard in counts. No firmware byte, picture or sample is kept: a picture is known by its digest,
//! taken where no clock and no sign changes.

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::omap1::sound::{Ear, HEARD, TALK};
use ngfxe_tests::omap1::{DRAWN_BY, Drawn, HOLD, MAIN, Part, RM12, from_desk, morning};
use ngfxe_tests::phone::{Phone, Start};
use ngfxe_tests::soak::{SECOND, secs};

/// Where the desk's *Visual Radio* is tapped: once to choose it, once more to open it.
const VISUAL_RADIO: (u16, u16) = (285, 116);
/// Where the radio's own button is tapped, and those of the search up and of its mute.
const BUTTON: (u16, u16) = (431, 162);
/// See [`BUTTON`].
const SEARCH_UP: (u16, u16) = (474, 226);
/// See [`BUTTON`].
const MUTE: (u16, u16) = (460, 86);

/// The radio's side of the program: its volume, its button, the frequency and the search.
const SIDE: Part = Part {
    display: MAIN,
    columns: 436..628,
    rows: 64..312,
};
/// It with the radio off, at 87.5 MHz.
const OFF: Drawn = Drawn {
    part: SIDE,
    sha256: "6a571807f4c47b435ea8a750a3de8fbccb14e3fe0f5b0ca980f6fdb93c912cd9",
};
/// Its first station.
const FIRST: Drawn = Drawn {
    part: SIDE,
    sha256: "6c48f5a06d500822a2f2826ff13be05798ca8a9e62aab3abc989bf63f2f55e77",
};
/// The next.
const NEXT: Drawn = Drawn {
    part: SIDE,
    sha256: "862271fc585860ba99d349f1f98dde2fb305d885b9d8b3142e4f9833ae23b2e2",
};
/// The sign beside the volume, crossed out.
const MUTED: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 440..480,
        rows: 72..100,
    },
    sha256: "ae2a85c81828550c07f34ddac0e5b60c867ddb0866cf0efb549d987e2084b4d6",
};
/// The box that asks for a headset.
const ASKED: Drawn = Drawn {
    part: Part {
        display: MAIN,
        columns: 110..530,
        rows: 104..228,
    },
    sha256: "c88041e2e649bd5efa196c070b206336fa018766aba17a3e49c92c2439ce69e7",
};
/// How long the phone's last sounds may go on after a key: the click of the key, and what waits to be played \[S\].
const FADES: u64 = 3 * SECOND;

/// The headset, put in or pulled out.
fn headset(p: &mut Phone, action: PlugAction) {
    p.give(Command::Plug {
        what: PlugAt::new("pop-port", "headset"),
        action,
    });
}

/// What the phone plays for two [`TALK`]s, once its last sounds are over: a station, or nothing.
fn plays(c: &mut Checks, p: &mut Phone, what: &str, station: bool) -> Result<(), Failed> {
    p.on(FADES)?;
    let mut ear = Ear::new(p);
    ear.listens(p, 2 * TALK)?;
    let (blocks, loudest) = ear.heard();
    c.ok(
        &format!(
            "{what}: {blocks} block(s) of 10 ms or more in every {} s, the loudest at RMS {loudest:.0}",
            TALK / SECOND
        ),
        if station { blocks > HEARD } else { loudest == 0.0 },
    )
}

/// The radio (the module's text).
fn radio(c: &mut Checks) -> Result<(), Failed> {
    let start = Start {
        heard: true,
        speaks: true,
        ..morning()
    };
    let mut p = from_desk("omap1_radio", RM12, start)?;
    let from = p.at();
    headset(&mut p, PlugAction::In);
    for _ in 0..2 {
        p.tap(VISUAL_RADIO.0, VISUAL_RADIO.1)?;
        p.on(HOLD)?;
    }
    p.until_shown("Visual Radio, switched off", 2 * DRAWN_BY, &OFF)?;
    p.tap(BUTTON.0, BUTTON.1)?;
    p.until_shown("the radio at 87.5 MHz", DRAWN_BY, &FIRST)?;
    plays(c, &mut p, "the first station is heard", true)?;
    p.tap(SEARCH_UP.0, SEARCH_UP.1)?;
    p.until_shown("the next station found, at 91.5 MHz", DRAWN_BY, &NEXT)?;
    plays(c, &mut p, "the next station is heard", true)?;
    p.tap(MUTE.0, MUTE.1)?;
    p.until_shown("the radio muted", DRAWN_BY, &MUTED)?;
    plays(c, &mut p, "muted it is silent", false)?;
    p.tap(MUTE.0, MUTE.1)?;
    p.until_shown("the radio again", DRAWN_BY, &NEXT)?;
    plays(c, &mut p, "the station is heard again", true)?;
    headset(&mut p, PlugAction::Out);
    p.until_shown("the box that asks for a headset", DRAWN_BY, &ASKED)?;
    plays(c, &mut p, "without a headset it is silent", false)?;
    say(&format!("{}: over after {}", p.f.test, secs(p.at() - from)));
    Ok(())
}

fn main() {
    trial::run(vec![trial::on_die(
        "omap1: the 7710's radio finds two stations and is heard through a headset",
        RM12,
        false,
        radio,
    )]);
}
