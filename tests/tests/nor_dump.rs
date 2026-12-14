// SPDX-License-Identifier: MPL-2.0

//! A phone's NOR read off the chip, held to what ngfxe builds of its firmware. `NGFXE_NOR_DUMP` names the file: the
//! whole chip from `0x01000000`, its MCU in the stored form its installer's records give it, outside git.
//! `ngfxe_fw_facade::nor` unscrambles it; then
//!
//! - the MCU's area, up to the window its header names, equals its build's flash image in the cache (the build its MCU's
//!   own identity names) byte for byte, but for the phone's own bytes in the hole at `+0x2C`;
//! - the window's area equals its installer's language pack laid as the factory lays it (the pack at the window's
//!   base, erased after it): the pack of the variant its own product code names (record 4/4 of its permanent memory,
//!   a plain block), whose letter is the dump's pack's.
//!
//! The NOR is a person's: nothing of its bytes, its IMEI, its product code or its files is printed, only counts,
//! addresses and the build. Registered ignored and run by the gate's `nor-dump` row (`--ignored`); with the variable
//! unset, a loud skip. A dump whose build's flash image or installer is not here fails: whoever names a dump means it
//! to be checked.

use std::ops::Range;
use std::path::Path;

use ngfxe_bytes::Memory;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{KeyMethod, KeyState, Limits, Outcome};
use ngfxe_fw_facade::decrypt::checksum_closes;
use ngfxe_fw_facade::nor::{is_stored, unscramble};
use ngfxe_fw_facade::{Config, HostServices, Session, package, window};
use ngfxe_fw_mcu::header::{HOLE_LEN, HOLE_OFFSET, McuHeader};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, image_facts};
use ngfxe_fw_write::layout::{DieLayout, Nor};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;

/// The variable naming the NOR: a row of the host's table (`ngfxe_host::roots::ENV`).
const VAR: &str = "NGFXE_NOR_DUMP";

/// The phone's own bytes in the MCU's area: the hole at `+0x2C` (FAID and the PM-208 mirror).
const OWN: Range<usize> = HOLE_OFFSET as usize..(HOLE_OFFSET + HOLE_LEN) as usize;

/// The maximal ranges where `a` and `b` differ (offsets).
fn differing(a: &[u8], b: &[u8]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x == y {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// Ranges as the report prints them: flash addresses and lengths.
fn places(rs: &[Range<usize>]) -> String {
    let at = |o: usize| u64::from(DCT4_LINK_BASE) + o as u64;
    let v: Vec<String> = rs
        .iter()
        .map(|r| format!("0x{:08X}+{}", at(r.start), r.len()))
        .collect();
    if v.is_empty() {
        String::from("none")
    } else {
        v.join(", ")
    }
}

/// The product code a flash image's permanent memory holds (record 4/4, ASCII to its NUL), never printed.
fn product_code(die: &[u8]) -> Option<String> {
    let mcu = image_facts(die).span.slice(die);
    let g = ngfxe_fmt_pm::Geometry::locate(mcu).ok()?;
    let space = ngfxe_fmt_pm::Space::flat(DCT4_LINK_BASE, die);
    let s = ngfxe_fmt_pm::scan(&space, &g, 0);
    let r = s.in_use().find(|r| r.id == 4 && r.sub == 4)?;
    let at = usize::try_from(r.payload_addr().checked_sub(DCT4_LINK_BASE)?).ok()?;
    let v = die.get(at..at + usize::try_from(r.len).ok()?)?;
    let code: Vec<u8> = v.iter().copied().take_while(|b| *b != 0).collect();
    (!code.is_empty() && code.iter().all(u8::is_ascii_digit)).then(|| String::from_utf8_lossy(&code).into_owned())
}

/// The language pack's window of `build`'s installer for the variant `code` names, the factory's choice
/// (`ngfxe_emu_factory::variant::pick`), with the letter its entry gives.
fn installer_pack(build: &str, designator: &str, code: &str) -> Result<(window::Window, Option<String>), Failed> {
    let recipe = ngfxe_tests::library::recipes()
        .into_iter()
        .find(|r| r.build == build)
        .ok_or_else(|| fail(format!("{build}: no recipe in this computer's library (NGFXE_LIBRARY)")))?;
    let fw = Corpus::open(Root::Firmwares)
        .map_err(fail)?
        .ok_or_else(|| fail("NGFXE_FIRMWARES is not here"))?;
    let bytes = fw
        .read(&recipe.installer)
        .map_err(|e| fail(format!("{}: {e}", recipe.installer)))?;
    let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(Memory::source(bytes), &recipe.installer, &ctx)
        .map_err(fail)?;
    let entries = package::variants(&s, root, designator, &ctx).map_err(fail)?;
    let i = ngfxe_emu_factory::variant::pick(&entries, code).map_err(fail)?;
    let e = entries.get(i).ok_or_else(|| fail("the variant picked is not listed"))?;
    let ppm = e
        .ppm
        .as_deref()
        .ok_or_else(|| fail("the variant names no language pack"))?;
    let from = match e.container.as_deref() {
        Some(dpc) => package::find(&s, root, dpc, &ctx).map_err(fail)?,
        None => root,
    };
    let n = package::find(&s, from, ppm, &ctx).map_err(fail)?;
    say(&format!(
        "nor_dump: the language pack of the variant its product code names: {ppm}"
    ));
    let w = window::window(package::bytes(&s, n).map_err(fail)?, &Limits::default()).map_err(fail)?;
    Ok((w, e.letter.clone()))
}

fn check(path: &Path, c: &mut Checks) -> Result<(), Failed> {
    let nor = std::fs::read(path).map_err(|e| fail(format!("{VAR}: {e}")))?;
    c.ok("a whole chip in the stored form", is_stored(&nor, nor.len() as u64))?;
    let u = unscramble(&nor).map_err(fail)?;
    c.eq("the MCU's decryption", u.report.outcome.clone(), Outcome::Supported)?;
    c.eq("its key", u.report.key.clone(), KeyState::Recovered(KeyMethod::Anchor4))?;
    c.ok("Nokia's checksum closes", checksum_closes(&u.report))?;
    let id = image_facts(&u.die).identity.map_err(fail)?;
    let (_, build) = CATALOGUE
        .build_of(&id.product, &id.version)
        .ok_or_else(|| fail(format!("no build registers {} {}", id.product, id.version)))?;
    let h = McuHeader::parse(&u.die).ok_or_else(|| fail("no header"))?;
    let window = (h.ppm_base() - DCT4_LINK_BASE) as usize;
    let span = u.span as usize;
    say(&format!(
        "nor_dump: the MCU's own identity {} {} {}: build {}; its span {span} bytes; its window 0x{:08X}",
        id.product,
        id.version,
        id.date,
        build.id,
        h.ppm_base()
    ));

    // the MCU's area against the build's flash image
    let die_path = ngfxe_testkit::corpus::die_or_why(build.id).map_err(|e| fail(format!("{}: {e}", build.id)))?;
    let die = std::fs::read(&die_path).map_err(fail)?;
    c.eq("the flash image's size", die.len(), u.die.len())?;
    let mcu = differing(&u.die[..span], &die[..span]);
    let tail = differing(&u.die[span..window], &die[span..window]);
    let bytes = |rs: &[Range<usize>]| rs.iter().map(ExactSizeIterator::len).sum::<usize>();
    say(&format!(
        "nor_dump: the MCU's span, {span} bytes against {}'s flash image: {} differ, at {}",
        build.id,
        bytes(&mcu),
        places(&mcu)
    ));
    say(&format!(
        "nor_dump: the rest of the MCU's area, {} bytes to the window: {} differ",
        window - span,
        bytes(&tail)
    ));
    c.ok(
        "every byte of the MCU's span but the phone's own in the hole is the factory's",
        mcu.iter().all(|r| OWN.start <= r.start && r.end <= OWN.end),
    )?;
    c.eq(
        "the rest of the MCU's area, to the window: bytes that differ",
        bytes(&tail),
        0,
    )?;

    // the window's area against the installer's language pack, laid as the factory lays it
    let code = product_code(&u.die).ok_or_else(|| fail("no product code in the permanent memory (record 4/4)"))?;
    let (pack, letter) = installer_pack(build.id, &id.product, &code)?;
    c.eq("the pack's base", pack.base, Some(h.ppm_base()))?;
    let own = ngfxe_fw_facade::identify::window_pack(&u.die).and_then(|p| p.letter);
    c.eq("the pack's letter, the dump's and its variant's", own, letter)?;
    let area = DieLayout::of_image(&u.die, Nor::DCT4).window;
    let end = (area.end() - u64::from(DCT4_LINK_BASE)) as usize;
    let mut laid = pack.bytes.clone();
    laid.resize(end - window, 0xFF);
    let ppm = differing(&u.die[window..end], &laid);
    say(&format!(
        "nor_dump: the window's area, {} bytes ({} of the pack): {} differ from the installer's pack laid there",
        end - window,
        pack.bytes.len(),
        bytes(&ppm)
    ));
    c.eq("the window's area: bytes that differ", bytes(&ppm), 0)?;

    // the rest is the phone's own: counted, not held
    let rest = differing(&u.die[end..], &die[end..]);
    say(&format!(
        "nor_dump: the phone's own areas from 0x{:08X}: {} bytes, {} differ from {}'s flash image",
        area.end(),
        u.die.len() - end,
        bytes(&rest),
        build.id
    ));
    Ok(())
}

fn main() {
    let name = "nor_dump: a phone's NOR read off the chip, unscrambled: its MCU the factory's, its language pack its \
                installer's";
    let t = match ngfxe_host::roots::env_path(VAR) {
        None => trial::absent(
            name,
            "NGFXE_NOR_DUMP (a phone's NOR read off the chip, outside git) is not set",
        ),
        Some(path) => Trial::test(name, move || {
            let mut c = Checks::new("nor_dump");
            check(&path, &mut c)?;
            c.finish()
        })
        .with_kind(VAR)
        .with_ignored_flag(true),
    };
    trial::run(vec![t]);
}
