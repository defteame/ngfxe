// SPDX-License-Identifier: MPL-2.0

//! The 6600 as a PC's modem over infrared, and the 7610 over its USB cable. Needs `--features wd2` and the dies in the
//! die cache (`NGFXE_CACHE`; `ngfxe factory build nhl10-v5.53.0` and `rh51-v4.0421.4` make them): a loud skip without
//! one.
//!
//! The die each build pins, started for the first time as an app starts it, with the operator's GPRS and the DSP's own
//! code running (LLE mode). The 6600's *Menu › Connect. › Modem › Connect via infrared* gives a PC the modem; the 7610
//! offers its own to the PC on the cable by itself, no key pressed. The PC finds the phone, sets the access point,
//! dials `*99***1#`, agrees a PPP link, fetches a picture of the operator's site octet for octet, and hangs up
//! ([`Call`]). `NGFXE_LINK_KEEP=DIR` keeps the display at the call's start and end there.
//!
//! [`Call`]: ngfxe_tests::dialup::call::Call

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::dialup::folder;
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::phone::{HOLD, Phone, Start, panel_took_all};
use ngfxe_tests::{fail, read_image};

/// The builds: the 6600's and the 7610's.
const NHL10: &str = "nhl10-v5.53.0";
const RH51: &str = "rh51-v4.0421.4";
/// The 6600's menu's way to the modem's list, and to its infrared.
const TO_THE_MODEM: &str = "menu down down down down right right select down select";
const INFRARED: &str = "select";
/// How long the PC's whole call takes at most.
const CALL: u64 = 480 * SECOND;

/// Presses each of `keys`, a word each, a second apart.
fn keys(p: &mut Phone, keys: &str) -> Result<(), Failed> {
    keys.split(' ').try_for_each(|k| {
        p.press(k, HOLD)?;
        p.on(3 * SECOND / 2)
    })
}

/// Keeps the display as a picture in `dir`.
fn shot(p: &Phone, dir: &TempDir, name: &str) {
    if let Some(f) = p.f.s.frames().first() {
        let path = dir.path().join(name).display().to_string();
        let (w, h) = (u32::from(f.width), u32::from(f.height));
        ngfxe_host::outputs::write_shot(&ngfxe_host::files::Native, &path, f.rgb, w, h, 1);
    }
}

/// The phone of `build` at its idle screen, with packet data on the air.
fn phone(build: &str) -> Result<Phone, Failed> {
    let start = Start {
        packet_data: true,
        ..Start::default()
    };
    let mut p = Phone::open("wd2_modem", read_image(build)?, start)?;
    p.answers(build)?;
    Ok(p)
}

/// Runs to the end of the PC's call: what it came to.
fn called(c: &mut Checks, p: &mut Phone, dir: &TempDir) -> Result<(), Failed> {
    let r = p.until("the end of the call", CALL, |p| {
        p.caller.as_ref().is_some_and(|t| t.over.is_some())
    });
    shot(p, dir, "after.png");
    r?;
    let over = p.caller.take().and_then(|t| t.over).ok_or_else(|| fail("no call"))?;
    let call = over.map_err(|e| fail(format!("the PC: {e}")))?;
    let (line, good) = match call.judge() {
        Ok(l) => (l, true),
        Err(l) => (l, false),
    };
    c.ok(&line, good)?;
    panel_took_all(c, &p.f.s)
}

fn infrared(c: &mut Checks) -> Result<(), Failed> {
    let dir = folder(&format!("{NHL10}/infrared")).map_err(fail)?;
    let mut p = phone(NHL10)?;
    keys(&mut p, TO_THE_MODEM)?;
    shot(&p, &dir, "modem.png");
    keys(&mut p, INFRARED)?;
    p.on(2 * SECOND)?;
    shot(&p, &dir, "on.png");
    p.is_dialled();
    called(c, &mut p, &dir)
}

fn usb(c: &mut Checks) -> Result<(), Failed> {
    let dir = folder(&format!("{RH51}/usb")).map_err(fail)?;
    let mut p = phone(RH51)?;
    p.give(Command::Plug {
        what: PlugAt::new("pop-port", "usb-cable"),
        action: PlugAction::In,
    });
    p.on(2 * SECOND)?;
    shot(&p, &dir, "on.png");
    p.is_dialled_by_usb();
    called(c, &mut p, &dir)
}

fn main() {
    trial::run(vec![
        trial::on_die("wd2: a PC dials up through the 6600's infrared", NHL10, false, infrared),
        trial::on_die("wd2: a PC dials up through the 7610's USB cable", RH51, false, usb),
    ]);
}
