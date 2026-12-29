// SPDX-License-Identifier: MPL-2.0

//! The phones with an application engine (the 9500 and the 7710, [`PHONES`]) started to their desk, and switched off
//! and on again. Needs `--features upp-omap1`.
//!
//! Firmware trials on each phone's die and the DiskOnChip beside it in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build ra2-v4.55.01 rm12-v02300` makes them), a loud skip of the phone without them. Each phone is
//! started once: the built-in SIM card in, the default cell on the air, the network's time nine in the morning, the DSP's
//! own code running (LLE mode).
//!
//! - *the desk*: the phone comes to it, and the network has it; the 9500 with its lid open, after its telephone was
//!   switched on, and with no question for the time, which the network gives. It has not fallen, and stands there. The
//!   whole machine saved there and loaded into a session of its own ends, some seconds on, as the first one does.
//! - *off and on*: the 9500's power key, held with the lid closed, switches its telephone off: the network has it no
//!   longer, and its organiser goes on. Held again it brings it back, and the desk is there when the lid opens. The
//!   7710's power key opens a list; *Switch off!* there puts its display out. The key starts it again, to its desk and
//!   the network, no question of a first start asked.
//!
//! It prints the steps, never a byte of the phones' memory. No firmware byte is kept.

use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::omap1::{
    DESK, DRAWN_BY, Drawn, MAIN, PHONES, Part, RA2, REGISTERED_BY, STARTED_BY, TELEPHONE, desk, from_desk, morning,
    place,
};
use ngfxe_tests::phone::{Phone, Start};
use ngfxe_tests::session::{sections_differing, steady};
use ngfxe_tests::soak::{SECOND, secs};

/// How long a phone goes on from its desk, for its saved machine to be held to.
const GOES_ON: u64 = 5 * SECOND;
/// How long a phone may take to be off, or on, after its key \[C:run\].
const OFF_BY: u64 = 40 * SECOND;
/// How long it stays off before it is switched on.
const OFF: u64 = 5 * SECOND;
/// How long the 7710's power key is held for the list of what it switches.
const LIST: u64 = 300 * SECOND / 1_000;
/// How long it is held to switch the 7710 on again, as the apps hold it.
const ON: u64 = 1_500 * SECOND / 1_000;
/// That list as it opens, *Switch off!* chosen, and where its OK is tapped.
const SWITCH_OFF: (Drawn, (u16, u16)) = (
    Drawn {
        part: Part {
            display: MAIN,
            columns: 70..570,
            rows: 44..200,
        },
        sha256: "56cc5285d10faed1a26a5a048eba07be81227c7820d6c14be0b7485e2c952649",
    },
    (207, 247),
);

/// The desk (the module's text).
fn at_the_desk(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let what = format!("omap1_desk {build}: the desk");
    let t0 = std::time::Instant::now();
    let (_, saved) = desk(build)?;
    let mut p = from_desk(&what, build, morning())?;
    say(&format!(
        "{what}: there and with the network by step {} ({}), {:.0} s of host time",
        p.at(),
        secs(p.at()),
        t0.elapsed().as_secs_f64()
    ));
    let shown = &DESK[place(build)?];
    c.ok("the desk stands", p.sum(&shown.part) == shown.sha256)?;
    c.ok("the network has it", p.f.s.status().network.registered)?;
    p.on(GOES_ON)?;
    steady(&p.f.s)?;
    c.ok("and still does", p.sum(&shown.part) == shown.sha256)?;
    let end = p.save()?;
    drop(p);
    let plain = Start {
        plain: true,
        ..morning()
    };
    let mut p = from_desk(&what, build, plain)?;
    p.on(GOES_ON)?;
    let alone = p.save()?;
    let why = if alone == end {
        String::new()
    } else {
        format!(": {}", sections_differing(&end, &alone))
    };
    c.ok(
        &format!(
            "from {} bytes saved there, every speed switch off, the same end{why}",
            saved.len()
        ),
        alone == end,
    )
}

/// The 9500's telephone off and on (the module's text).
fn telephone_off_and_on(c: &mut Checks, p: &mut Phone) -> Result<(), Failed> {
    c.eq("its telephone is on", p.f.s.telephone(), Some(true))?;
    p.lid(false);
    p.on(4 * SECOND)?;
    p.press("power", TELEPHONE)?;
    p.until("the telephone off", OFF_BY, |p| {
        p.f.s.telephone() == Some(false) && !p.f.s.status().network.registered
    })?;
    p.on(OFF)?;
    c.eq("it stays off", p.f.s.telephone(), Some(false))?;
    p.press("power", TELEPHONE)?;
    p.until("the network's again", REGISTERED_BY, |p| {
        p.f.s.telephone() == Some(true) && p.f.s.status().network.registered
    })?;
    p.lid(true);
    Ok(())
}

/// The 7710 off and on (the module's text).
fn whole_off_and_on(c: &mut Checks, p: &mut Phone) -> Result<(), Failed> {
    c.eq("it is on", p.f.s.switched_off(), Some(false))?;
    p.press("power", LIST)?;
    let (list, (x, y)) = SWITCH_OFF;
    p.until_shown("the list its power key opens", DRAWN_BY, &list)?;
    p.tap(x, y)?;
    p.until("off", OFF_BY, |p| p.f.s.switched_off() == Some(true))?;
    p.on(OFF)?;
    c.ok(
        "it stays off, and the network has it no longer",
        p.f.s.switched_off() == Some(true) && !p.f.s.status().network.registered,
    )?;
    p.press("power", ON)?;
    p.until("on", OFF_BY, |p| p.f.s.switched_off() == Some(false))
}

/// Off and on again (the module's text).
fn off_and_on(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let mut p = from_desk(&format!("omap1_desk {build}: off and on"), build, morning())?;
    let from = p.at();
    if build == RA2 {
        telephone_off_and_on(c, &mut p)?;
    } else {
        whole_off_and_on(c, &mut p)?;
    }
    p.until_shown("the desk again", STARTED_BY, &DESK[place(build)?])?;
    p.until("the network's again", REGISTERED_BY, |p| {
        p.f.s.status().network.registered
    })?;
    let st = p.f.s.assembled().machine.stats();
    say(&format!(
        "{}: over after {}, {} resets, {} times without power",
        p.f.test,
        secs(p.at() - from),
        st.resets,
        st.power_offs
    ));
    Ok(())
}

fn main() {
    let mut trials: Vec<Trial> = Vec::new();
    for (build, phone) in PHONES {
        trials.push(trial::on_die(
            &format!(
                "omap1: the {phone} comes to its desk and to the network, stands there, and goes on the same from its \
                 saved machine"
            ),
            build,
            false,
            move |c| at_the_desk(c, build),
        ));
        trials.push(trial::on_die(
            &format!("omap1: the {phone} is switched off and on again, to its desk and to the network"),
            build,
            false,
            move |c| off_and_on(c, build),
        ));
    }
    trial::run(trials);
}
