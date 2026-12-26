// SPDX-License-Identifier: MPL-2.0

//! The 6230's die made by the factory's first boot (`ngfxe_emu_factory::procedure::dct4_tiku`) from 05.50's package,
//! and the phone started from it. Firmware trials, skipped without `NGFXE_FIRMWARES`. Needs `--features tiku`. No
//! firmware byte is kept.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_factory::{Host, NoLibrary, Options, Status, die_path, ensure, medium_path, pair_of};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{ZIP, installer};

/// The build.
const BUILD: &str = "rh12-v0550";
/// The board's slot of the NAND, the die's second medium.
const NAND_SLOT: &str = "tiku.nand";
/// Where 05.50's language pack is laid, and its length \[C:fw: its container\].
const WINDOW: (usize, usize) = (0x0094_0000, 1_573_092);
/// The end of the window's area, where the phone's own storage in the NOR begins \[C:fw: the containers' areas\].
const STORAGE: usize = 0x00B4_0000;
/// The NOR: 16 MiB at 0.
const NOR: usize = 0x0100_0000;
/// A NAND page's data and its spare bytes, as the medium holds them.
const CELL: usize = 512 + 16;
/// A NAND block's pages.
const PAGES: usize = 16;
/// The reference variant's content pack: 97 files in 7 folders, 1,565,117 bytes \[C:fw: its content list\].
const CONTENT: (usize, usize, u64) = (97, 7, 1_565_117);
/// The blocks the phone's first start formats: all but block 0 and the 22 it keeps spare (1,001 of 1,024)
/// \[C:run: 05.50's first start on an erased array\].
const FORMATTED: usize = 1001;
/// When the run looks at its idle screen: past the first one, at about step 395 M \[C:run\].
const IDLE_AT: u64 = 420_000_000;
/// The idle screen's FNV-1a 64 over its RGB888 rows: soft keys, battery bars, the network glyph with no bars, no
/// wallpaper; the bring-up die's idle screen pixel for pixel \[C:run: 05.50 on its first-boot die\].
const IDLE_FNV: u64 = 0xD766_62C6_BE45_7D8F;
/// The Tones folder's: Attraction, Blue ice and Brook, the first three of the content pack's tones \[C:run\].
const TONES_FNV: u64 = 0xAC70_C3AE_DAF7_4274;
/// The power key's release: one second of machine time (26 M steps), `ngfxe run`'s default.
const RELEASE_AT: u64 = 26_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const KEY_HOLD: u64 = 3_000_000;
/// The walk from the idle screen to the Gallery's Tones folder: the menu, down four to Gallery, in, down four to
/// Tones, in \[C:run: 05.50 on its first-boot die\]. The folder lists the content pack's tones from the NAND.
const TONES_WALK: [(&str, u64); 11] = [
    ("select", 440_000_000),
    ("down", 460_000_000),
    ("down", 480_000_000),
    ("down", 500_000_000),
    ("down", 520_000_000),
    ("select", 540_000_000),
    ("down", 570_000_000),
    ("down", 590_000_000),
    ("down", 610_000_000),
    ("down", 630_000_000),
    ("select", 650_000_000),
];
/// When the run looks at the Tones folder.
const TONES_AT: u64 = 665_000_000;

/// Whether every byte of `b` is erased.
fn erased(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0xFF)
}

/// The NAND's blocks holding a page with data.
fn blocks_written(nand: &[u8]) -> usize {
    nand.chunks(PAGES * CELL)
        .filter(|b| b.chunks(CELL).any(|p| !erased(&p[..512])))
        .count()
}

/// The die, made in an in-memory cache from 05.50's installer (found by its pins' name), by the first boot:
///
/// - the stamp: the procedure's revision, the DSPs' own code and the content member in the key; stage A's answer
///   (`0x45`, result 1) and the content found in what the phone wrote, file by file; FINAL; stage C's four answers
///   (the boot, the full factory set, the hardware version, the power-off) and the phone off; the NAND named beside the die; no bring-up
///   mark. A second request is served from the cache.
/// - the NOR: the MCU image the pins name at 0, the language pack over the window, its area's rest erased, the
///   phone's own storage written; the NAND: the stamp's, its blocks formatted and the content's pages written.
///
/// Then the phone started from both: its idle screen, and the Gallery's Tones folder listing the content's tones from
/// the NAND as the first boot left it, not formatted again.
fn first_boot(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let mcu_pin = pins.mcu.ok_or_else(|| fail("05.50's pins name no MCU image"))?;
    let package = installer(fw, pins.package.name)?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no recipe"))?;
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let opts = Options {
        rebuild: false,
        keep_work: false,
    };
    let ready = ensure(&r, &host, &opts).map_err(fail)?;
    c.eq("made now", ready.status, Status::Built)?;
    let s = &ready.stamp;
    trial::say(&format!("the die: {}", s.die.image.sha256));
    c.eq(
        "its key's pair: the TIKU's",
        Some((s.key.factory, s.key.machine)),
        pair_of(&r),
    )?;
    c.eq(
        "its key: the procedure, the DSPs' own code, the content pack, no product file",
        (
            s.key.recipe.procedure.as_ref().map(|p| (p.id.clone(), p.revision)),
            s.key.dsp.clone(),
            s.key.recipe.ucp.clone(),
            s.key.recipe.pm.clone(),
        ),
        (
            Some((String::from("dct4-tiku"), dct4_tiku::REVISION)),
            Some(String::from("lle")),
            pins.member(ngfxe_desc::ImageRole::Ucp)
                .map(String::from)
                .unwrap_or_default(),
            None,
        ),
    )?;
    c.ok("no bring-up mark", !s.is_bringup())?;
    c.eq(
        "the die is the one the build pins",
        (s.die.image.sha256.as_str(), s.die.golden.as_str()),
        (build.reference_die().unwrap_or_default(), "equal"),
    )?;
    let a = s.stage_a.as_ref().ok_or_else(|| fail("no stage A"))?;
    c.eq(
        "stage A: the extraction at the package's delay, answered with result 1",
        (a.send_at, a.before_extract_ms, a.result),
        (169_000_000, 6500, 1),
    )?;
    c.eq(
        "the content found in what the phone wrote: every file",
        (a.files, a.folders, a.bytes),
        CONTENT,
    )?;
    c.ok("FINAL", s.final_lay.is_some())?;
    let sc = s.stage_c.as_ref().ok_or_else(|| fail("no stage C"))?;
    c.eq(
        "stage C: the boot, the full factory set, the hardware version and the power-off answered, the phone off after",
        (
            sc.answers.iter().map(|x| x.what.as_str()).collect::<Vec<_>>(),
            sc.answers
                .first()
                .is_some_and(|normal| sc.off_at > dct4_tiku::stage_c_sends(normal.at).1),
        ),
        (
            vec![
                "the boot: NORMAL mode announced (C0 01)",
                dct4_tiku::FACTORY_SET_ANSWER,
                dct4_tiku::VERSION_ANSWER,
                "power off: 68 00",
            ],
            true,
        ),
    )?;
    let die = host
        .read(&die_path(&r.build))
        .ok_or_else(|| fail("no die in the cache"))?;
    let nand = host
        .read(&medium_path(&r.build, NAND_SLOT))
        .ok_or_else(|| fail("no NAND beside the die"))?;
    c.eq(
        "the die and its NAND are the stamp's",
        (
            sha256_hex(&die).to_string(),
            s.die
                .media
                .iter()
                .map(|m| (m.slot.clone(), m.image.sha256.clone()))
                .collect::<Vec<_>>(),
        ),
        (
            s.die.image.sha256.clone(),
            vec![(String::from(NAND_SLOT), sha256_hex(&nand).to_string())],
        ),
    )?;
    let mcu_len = mcu_pin.size as usize;
    c.eq("the die is the whole NOR", die.len(), NOR)?;
    c.eq(
        "the MCU image at 0",
        sha256_hex(&die[..mcu_len]).to_string(),
        mcu_pin.sha256.to_owned(),
    )?;
    c.eq(
        "the language pack over the window",
        &die[WINDOW.0..WINDOW.0 + 4],
        &b"\0MPP"[..],
    )?;
    c.ok(
        "the window's rest erased: no content pack left",
        erased(&die[WINDOW.0 + WINDOW.1..STORAGE]),
    )?;
    c.ok(
        "the phone's storage in the NOR written",
        !erased(&die[STORAGE..NOR - 0x1_0000]),
    )?;
    c.ok(
        "the NAND formatted: a page written in every block of the format",
        blocks_written(&nand) == FORMATTED,
    )?;
    let again = ensure(&r, &host, &opts).map_err(fail)?;
    c.eq("served from the cache", again.status, Status::Cached)?;
    // the phone started from both
    let (looks, nand_after, commands) = start(die, nand.clone(), pins.board)?;
    trial::say(&format!(
        "started: the glass {:016X} at step {IDLE_AT}, {:016X} at {TONES_AT}; {commands} NAND command(s)",
        looks[0], looks[1]
    ));
    c.eq(
        "the idle screen, then the Gallery's Tones folder listing the content's tones",
        looks,
        [IDLE_FNV, TONES_FNV],
    )?;
    let moved = nand
        .chunks(PAGES * CELL)
        .zip(nand_after.chunks(PAGES * CELL))
        .filter(|(a, b)| a != b)
        .count();
    c.ok(
        &format!("the NAND not formatted again: {moved} block(s) changed"),
        moved < FORMATTED / 10,
    )?;
    Ok(())
}

/// A moment of the walk: its step, a key's move (the key, down) and the look taken there.
type Event = (u64, Option<(u16, bool)>, Option<usize>);

/// The node of `board` started from `die` and `nand`, the power key held to [`RELEASE_AT`], the idle screen looked at
/// ([`IDLE_AT`]), then [`TONES_WALK`] to the Tones folder, looked at ([`TONES_AT`]): the glass's FNV-1a 64 over its
/// RGB888 rows at each look, the NAND, the NAND commands.
fn start(die: Vec<u8>, nand: Vec<u8>, board: &'static ngfxe_desc::Board) -> Result<([u64; 2], Vec<u8>, u64), Failed> {
    use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
    use ngfxe_emu_core::surface::{Input, PhoneIo};
    use ngfxe_emu_machine::{Machine, MachineConfig};
    use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuOptions};

    let r = ngfxe_desc::ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    let (power, _) = board
        .keys
        .with(ngfxe_desc::KeyFunction::Power)
        .ok_or_else(|| fail("the board has no power key"))?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NAND_SLOT,
        bytes: nand.into_boxed_slice(),
    });
    let mut k = TikuOptions::default();
    k.run.quiet = true;
    // no cell on the air (`--net off`): the radio hears the noise floor
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, &k, TIME_BASE.step_hz()).map_err(fail)?;
    let n = TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &k,
        net,
        media,
        &Accel::default(),
    )
    .map_err(fail)?;
    let mut m = Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| fail(format!("{e:?}")))?;
    let key = |name: &str| -> Result<u16, Failed> {
        let k = board
            .keys
            .keys
            .iter()
            .position(|k| k.name == name)
            .ok_or_else(|| fail(format!("the board has no key {name}")))?;
        u16::try_from(k).map_err(fail)
    };
    // every key move, in step order: the power key's release, then the walk's presses and releases
    let mut moves = vec![(RELEASE_AT, u16::try_from(power).map_err(fail)?, false)];
    for (name, at) in TONES_WALK {
        moves.extend([(at, key(name)?, true), (at + KEY_HOLD, key(name)?, false)]);
    }
    let mut looks = [0u64; 2];
    let mut events: Vec<Event> = moves
        .into_iter()
        .map(|(at, id, down)| (at, Some((id, down)), None))
        .collect();
    events.extend([(IDLE_AT, None, Some(0)), (TONES_AT, None, Some(1))]);
    events.sort_by_key(|e| e.0);
    let mut quiet = ngfxe_emu_machine::NoRunner;
    for (at, input, look) in events {
        match m.run(&mut quiet, at) {
            ngfxe_emu_machine::RunStop::Reached => {}
            other => return Err(fail(format!("the run stopped at step {}: {other:?}", m.steps()))),
        }
        if let Some(s) = m.nodes()[0].fab().stop.clone() {
            return Err(fail(format!("the node stopped at step {}: {s}", m.steps())));
        }
        if let Some((id, down)) = input {
            let _ = m.node_mut(0).input(&Input::Key { id, down });
        }
        if let Some(i) = look {
            let d = m.nodes()[0]
                .display(0)
                .ok_or_else(|| fail("the node serves no display"))?;
            let (w, h) = d.size();
            let mut px = vec![0u8; 3 * usize::from(w) * usize::from(h)];
            if !d.rgb888(&mut px) {
                return Err(fail("the glass's picture does not fit its size"));
            }
            looks[i] = fnv1a64_of(&px);
        }
    }
    let f = m.nodes()[0].fab();
    let nand = f.d.nand.array(&f.stores).to_vec();
    Ok((looks, nand, f.d.nand.n_commands))
}

fn main() {
    trial::run(vec![trial::root_trial(
        "tiku: the 6230's 05.50 die by its first boot -- the NAND formatted, the content extracted, the language pack, \
         the factory set; the phone started from it",
        Root::Firmwares,
        &[ZIP],
        first_boot,
    )]);
}
