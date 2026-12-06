// SPDX-License-Identifier: MPL-2.0

//! The 6230's bring-up die (`ngfxe_emu_factory::procedure::dct4_tiku`), made from its package and run to its idle
//! screen and through the menus. Firmware trials but [`tikus_pair`], skipped without `NGFXE_FIRMWARES`. Needs
//! `--features tiku`. No firmware byte is kept.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_tiku;
use ngfxe_emu_factory::{Host, NoLibrary, Options, Status, die_path, ensure, pair_of};
use ngfxe_emu_session::open::dct4::Spec;
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{ZIP, installer};

/// The build.
const BUILD: &str = "rh12-v0550";
/// The self-test table in 05.50's image: 27 rows of 16 bytes, byte `+0xB` a row's class \[C:fw\].
const TABLE: usize = 0x0074_2CA8;
/// The table's rows.
const ROWS: usize = 27;
/// Where the self-test server keeps each row's result byte, by row \[C:run: each test's function is called with its
/// row's byte, and stores 0 when it passes\].
const RESULTS: usize = 0x0A16_B394;
/// `ST_TX_IQ_DP_LOOP_TEST`'s function, which the firmware skips on this board: it reads the display driver's type, and
/// the test's pads are GenIO 4 and 5, GenIO 4 the panel's reset \[C:fw\].
const TX_IQ_DP: u32 = 0x0009_85E3;
/// A result byte: passed.
const PASSED: u8 = 0;
/// ... not run (the server's mark before a test runs, and the firmware's skip); class 0's rows are never requested.
const NOT_RUN: u8 = 3;
/// When the run looks at its idle screen: past the first one, at about step 281 M \[C:run\].
const IDLE_AT: u64 = 300_000_000;
/// ... and how much later it looks again.
const STEADY: u64 = 10_000_000;
/// The idle screen's FNV-1a 64 over its RGB888 rows: soft keys, battery bars, the network glyph with no bars, no
/// operator name \[C:run: 05.50 on the bring-up lay\].
const IDLE_FNV: u64 = 0xD766_62C6_BE45_7D8F;
/// Where the start-up tune (played by the A-DSP's MIDI server) is looked for: from the music server's first open to
/// the idle screen \[C:run: 05.50 opens at step 175.25 M; the tune sounds from about 192 M to 275 M\].
const TUNE: (u64, u64) = (175_000_000, IDLE_AT);
/// The key whose tone the run listens for: `end`, which leaves the idle screen as it is \[C:run\].
const KEY: &str = "end";
/// When it is pressed: after the idle screen's second look; held [`KEY_HOLD`] steps.
const KEY_AT: u64 = IDLE_AT + STEADY + 10_000_000;
/// ... how long: `ngfxe run --keys`' default.
const KEY_HOLD: u64 = 3_000_000;
/// How soon its tone is heard, and gone \[C:run: from about 2.1 M steps after the press, for about 120 ms\].
const TONE_WITHIN: u64 = 10_000_000;
/// How far the run is held: past step 419.58 M, where the music server's guard would reset the phone after a ninth
/// unanswered close.
const HELD_TO: u64 = 1_000_000_000;
/// How long after each walk press the glass is looked at (before the next press).
const LOOK: u64 = 15_000_000;
/// The menu walk after [`KEY`]'s tone: each key, its step, and the screen [`LOOK`] steps later \[C:run: 05.50 on the
/// bring-up lay, FNV-1a 64 of the glass's RGB888 rows\]. Select opens the menu at Messages, down moves to Call
/// register, up comes back (the title then carrying the item's number), End returns to the idle screen.
const MENU_WALK: [(&str, u64, u64); 4] = [
    ("select", 340_000_000, 0x98B8_E972_2DA8_106C),
    ("down", 360_000_000, 0xBC0A_F96D_E098_AD22),
    ("up", 380_000_000, 0xDBA1_83CE_3968_EC5F),
    ("end", 400_000_000, IDLE_FNV),
];
/// The walk from the idle screen to the ringing tones, as [`MENU_WALK`]: the menu, down three to Settings, in, down to
/// Tone settings, in, down to Ringing tone, into its list (Nokia tune highlighted) and down to its second tone,
/// Do-mi-so \[C:run: 05.50 on the bring-up lay\].
const TONES_WALK: [(&str, u64, u64); 10] = [
    ("select", 320_000_000, 0x98B8_E972_2DA8_106C),
    ("down", 340_000_000, 0xBC0A_F96D_E098_AD22),
    ("down", 360_000_000, 0x5B0F_C3C7_E230_4601),
    ("down", 380_000_000, 0x69E6_9CEE_E8AE_23C0),
    ("select", 400_000_000, 0x5540_477F_1773_442F),
    ("down", 420_000_000, 0xF64B_9E56_CC9E_7BFF),
    ("select", 440_000_000, 0xE217_0880_E11F_497B),
    ("down", 460_000_000, 0xD506_C70A_8B71_2B49),
    ("select", 480_000_000, 0x2697_D8DB_7102_53CC),
    ("down", 520_000_000, 0x4144_7902_6F88_7B60),
];
/// How far the ringing tone is listened for after the walk's last press \[C:run: Do-mi-so sounds for about 1.1 s from
/// about 29 M steps after the press\].
const RING_TO: u64 = 600_000_000;
/// A ringing tone, not a key's: over half a second of it heard.
const RING_BLOCKS: usize = 50;
/// A 10 ms block of the stream counts as heard above this RMS (full scale 32767) \[S\].
const HEARD_RMS: f64 = 100.0;
/// The power key's release: one second of machine time (26 M steps), `ngfxe run`'s default.
const RELEASE_AT: u64 = 26_000_000;
/// Where 05.50's language pack is laid, and its length \[C:fw: its container\].
const WINDOW: (usize, usize) = (0x0094_0000, 1_573_092);
/// The NOR: 16 MiB at 0.
const NOR: usize = 0x0100_0000;

/// Whether every byte of `b` is erased.
fn erased(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0xFF)
}

/// The bring-up die, made in an in-memory cache from 05.50's installer (found by its pins' name, checked against
/// their digest):
///
/// - the die: the whole NOR, the MCU image the pins name at its start, the reference variant's language pack at
///   `0x940000`, every other byte erased;
/// - the stamp: a bring-up stamp (lay `dct4-tiku r1`, the key naming the procedure, no content, no product file, no
///   DSP); a second request is served from the cache;
/// - the raw lay (`ngfxe_emu_session::open::tiku::raw`) is the die with its window erased; the opener and `ngfxe
///   identify` read the die as TIKU's `RH-12` 05.50, resolved to the build's first board.
///
/// `ngfxe factory publish` refuses such a die (the CLI's `images.rs`).
fn bring_up(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let mcu_pin = pins.mcu.ok_or_else(|| fail("05.50's pins name no MCU image"))?;
    let package = installer(fw, pins.package.name)?;
    c.eq(
        "the installer is the one the pins name",
        (package.len() as u64, sha256_hex(&package).to_string()),
        (pins.package.digest.size, pins.package.digest.sha256.to_owned()),
    )?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no bring-up recipe"))?;
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let opts = Options {
        rebuild: false,
        keep_work: true,
    };
    let ready = ensure(&r, &host, &opts).map_err(fail)?;
    c.eq("made now", ready.status, Status::Built)?;
    let s = &ready.stamp;
    c.eq(
        "its key's pair: the TIKU's",
        Some((s.key.factory, s.key.machine)),
        pair_of(&r),
    )?;
    c.ok("a bring-up stamp", s.is_bringup() && s.stage_c.is_none())?;
    c.eq(
        "its lay, its key's procedure, no DSP",
        (
            s.lay.as_ref().map(|l| l.procedure.clone()),
            s.key.recipe.procedure.as_ref().map(|p| (p.id.clone(), p.revision)),
            s.key.dsp.clone(),
            s.key.recipe.pm.clone(),
            s.key.recipe.ucp.clone(),
        ),
        (
            Some(String::from("dct4-tiku r1")),
            Some((String::from("dct4-tiku"), 1)),
            None,
            None,
            String::new(),
        ),
    )?;
    c.eq(
        "the MCU image is the one the pins name",
        (s.mcu.image.size, s.mcu.image.sha256.clone()),
        (mcu_pin.size, mcu_pin.sha256.to_owned()),
    )?;
    let die = host
        .read(&die_path(&r.build))
        .ok_or_else(|| fail("no die in the cache"))?;
    let ppm = host
        .read(&format!("{}/work/ppm.win", ngfxe_emu_factory::rev_dir(&r.build)))
        .ok_or_else(|| fail("no ppm.win among the work files"))?;
    let mcu_len = mcu_pin.size as usize;
    c.eq("the die is the whole NOR", die.len(), NOR)?;
    c.eq(
        "the die's SHA-256 is the stamp's",
        sha256_hex(&die).to_string(),
        s.die.image.sha256.clone(),
    )?;
    c.eq(
        "the MCU image at 0",
        sha256_hex(&die[..mcu_len]).to_string(),
        mcu_pin.sha256.to_owned(),
    )?;
    c.ok(
        "erased from the image's end to the window",
        erased(&die[mcu_len..WINDOW.0]),
    )?;
    c.eq(
        "the language pack at 0x940000",
        (ppm.len(), &die[WINDOW.0..WINDOW.0 + 4]),
        (WINDOW.1, &b"\0MPP"[..]),
    )?;
    c.ok(
        "the window holds the pack",
        die[WINDOW.0..WINDOW.0 + WINDOW.1] == ppm[..],
    )?;
    c.ok(
        "erased past the pack: the window's rest, the phone's storage, the last 64 KiB",
        erased(&die[WINDOW.0 + WINDOW.1..]),
    )?;
    let mcu = &die[..mcu_len];
    let board = DieBoard {
        id: pins.board.id,
        nor: Nor {
            base: 0,
            size: NOR as u32,
        },
    };
    let raw = tiku::raw("mcu.bin", mcu, ImageFlag::Firmware, &board).map_err(fail)?;
    let mut window_erased = die.clone();
    window_erased[WINDOW.0..WINDOW.0 + WINDOW.1].fill(0xFF);
    c.ok("the raw lay is the die without its window", raw.die == window_erased)?;
    c.eq(
        "the image and the die span the same bytes",
        tiku::span(mcu),
        tiku::span(&die),
    )?;
    c.ok("the opener reads the die as TIKU's", tiku::reads_as(&die))?;
    let e = ngfxe_emu_session::open::entry_only("final.nor", &Ok(die.clone()), false);
    c.eq(
        "`ngfxe identify` reads the die as TIKU's",
        (e.platform.name(), e.entry, e.exit),
        ("dct4-tiku", Some(0x200), ngfxe_emu_proto::payload::ExitKind::Ok),
    )?;
    let id = tiku::identity(&die).map_err(fail)?;
    c.eq(
        "its identity",
        (id.product.as_str(), id.version.as_str(), id.date.as_str()),
        ("RH-12", "05.50", "07-07-05"),
    )?;
    let by = tiku::resolve(&Spec::flash("final.nor", &die), None).map_err(|e| fail(e.lines.join(" ")))?;
    c.eq("resolved by its identity", by.resolved.board.id, pins.board.id)?;
    // a second request
    let again = ensure(&r, &host, &opts).map_err(fail)?;
    c.eq("served from the cache", again.status, Status::Cached)?;
    Ok(())
}

/// The bring-up die of `fw`'s library and its build's first board.
fn die_of(fw: &Corpus) -> Result<(Vec<u8>, &'static ngfxe_desc::Board), Failed> {
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let pins = build.pins.ok_or_else(|| fail("05.50 has no pins"))?;
    let package = installer(fw, pins.package.name)?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no bring-up recipe"))?;
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), package);
    let opts = Options {
        rebuild: false,
        keep_work: false,
    };
    let _ = ensure(&r, &host, &opts).map_err(fail)?;
    let die = host
        .read(&die_path(&r.build))
        .ok_or_else(|| fail("no die in the cache"))?;
    Ok((die, pins.board))
}

/// The node's glass as RGB888 rows.
fn glass(n: &ngfxe_node_tiku::TikuNode) -> Result<Vec<u8>, Failed> {
    use ngfxe_emu_core::surface::PhoneIo;
    let d = n.display(0).ok_or_else(|| fail("the node serves no display"))?;
    let (w, h) = d.size();
    let mut px = vec![0u8; 3 * usize::from(w) * usize::from(h)];
    if !d.rgb888(&mut px) {
        return Err(fail("the glass's picture does not fit its size"));
    }
    Ok(px)
}

/// The runner: keeps the node's sound stream, rendered at the outputs cadence (every 10 ms of machine time) as
/// `--audio-out` does.
#[derive(Default)]
struct Heard {
    pcm: Vec<i16>,
}

impl ngfxe_emu_machine::Runner<ngfxe_node_tiku::TikuNode> for Heard {
    fn fire(
        &mut self,
        nodes: &mut [ngfxe_node_tiku::TikuNode],
        f: &mut ngfxe_emu_machine::Fire<'_>,
    ) -> ngfxe_emu_machine::Flow {
        use ngfxe_emu_core::surface::PhoneIo;
        if f.cadence == ngfxe_emu_machine::Cadence::Outputs {
            let pcm = &mut self.pcm;
            for n in nodes.iter_mut() {
                n.render_sound(0, &mut |b| pcm.extend_from_slice(b));
            }
        }
        ngfxe_emu_machine::Flow::Go
    }
}

/// The stream's sample of machine step `step`: 16 kHz over the 26 MHz step.
fn sample_of(step: u64) -> usize {
    (step * u64::from(ngfxe_part_audio::AUDIO_RATE) / 26_000_000) as usize
}

/// The heard 10 ms blocks of `pcm` from step `from` to step `to`: (the first heard block's step, the heard blocks, the
/// loudest block's RMS).
fn heard(pcm: &[i16], from: u64, to: u64) -> (Option<u64>, usize, f64) {
    let block = ngfxe_part_audio::AUDIO_RATE as usize / 100;
    let (a, b) = (sample_of(from).min(pcm.len()), sample_of(to).min(pcm.len()));
    let mut first = None;
    let (mut n, mut loudest) = (0, 0.0f64);
    for (k, w) in pcm[a..b].chunks_exact(block).enumerate() {
        let rms = (w.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / block as f64).sqrt();
        loudest = loudest.max(rms);
        if rms > HEARD_RMS {
            n += 1;
            first.get_or_insert((a + k * block) as u64 * 26_000_000 / u64::from(ngfxe_part_audio::AUDIO_RATE));
        }
    }
    (first, n, loudest)
}

/// The machine on the bring-up die: the power key held from power-on to [`RELEASE_AT`], a script's keys moved at their
/// steps, the sound kept by [`Heard`].
struct Run {
    m: ngfxe_emu_machine::Machine<ngfxe_node_tiku::TikuNode>,
    board: &'static ngfxe_desc::Board,
    sound: Heard,
    power: u16,
    released: bool,
    /// Each press and release, (step, key, down), in step order.
    script: Vec<(u64, u16, bool)>,
}

impl Run {
    /// The machine on `die`, the node of `board`.
    fn new(die: Vec<u8>, board: &'static ngfxe_desc::Board) -> Result<Self, Failed> {
        use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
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
        let n = TikuBuilder::build(
            &r,
            &NodeBuildOptions {
                power_key_held: true,
                trace: None,
            },
            &{
                let mut k = TikuOptions::default();
                k.run.quiet = true;
                k
            },
            media,
            &Accel::default(),
        )
        .map_err(fail)?;
        let m = Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| fail(format!("{e:?}")))?;
        Ok(Run {
            m,
            board,
            sound: Heard::default(),
            power: u16::try_from(power).map_err(fail)?,
            released: false,
            script: Vec::new(),
        })
    }

    /// Key `name` pressed at step `at`, released [`KEY_HOLD`] steps later.
    fn press(&mut self, name: &str, at: u64) -> Result<(), Failed> {
        let k = self
            .board
            .keys
            .keys
            .iter()
            .position(|k| k.name == name)
            .ok_or_else(|| fail(format!("the board has no key {name}")))?;
        let id = u16::try_from(k).map_err(fail)?;
        self.script.extend([(at, id, true), (at + KEY_HOLD, id, false)]);
        self.script.sort_by_key(|e| e.0);
        Ok(())
    }

    /// The machine run to step `to`: the power key released and the script's keys moved on the way.
    fn to(&mut self, to: u64) -> Result<(), Failed> {
        use ngfxe_emu_core::surface::{Input, PhoneIo};
        while self.m.steps() < to {
            let now = self.m.steps();
            if !self.released && now >= RELEASE_AT {
                self.released = true;
                let _ = self.m.node_mut(0).input(&Input::Key {
                    id: self.power,
                    down: false,
                });
            }
            for &(at, id, down) in &self.script {
                if at == now {
                    let _ = self.m.node_mut(0).input(&Input::Key { id, down });
                }
            }
            let mut next = if self.released { to } else { RELEASE_AT.min(to) };
            if let Some(&(at, _, _)) = self.script.iter().find(|e| e.0 > now) {
                next = next.min(at);
            }
            let at = (now + 10_000_000).min(next);
            match self.m.run(&mut self.sound, at) {
                ngfxe_emu_machine::RunStop::Reached => {}
                other => return Err(fail(format!("the run stopped at step {}: {other:?}", self.m.steps()))),
            }
            if let Some(s) = self.m.nodes()[0].fab().stop.clone() {
                return Err(fail(format!("the node stopped at step {}: {s}", self.m.steps())));
            }
        }
        Ok(())
    }

    /// The node.
    fn node(&self) -> &ngfxe_node_tiku::TikuNode {
        &self.m.nodes()[0]
    }

    /// The glass's FNV-1a 64 now.
    fn screen(&self) -> Result<u64, Failed> {
        Ok(fnv1a64_of(&glass(self.node())?))
    }

    /// Presses `walk`'s keys and checks each screen [`LOOK`] steps after its press.
    fn walk(&mut self, c: &mut Checks, walk: &[(&str, u64, u64)]) -> Result<(), Failed> {
        for &(name, at, _) in walk {
            self.press(name, at)?;
        }
        for &(name, at, want) in walk {
            self.to(at + LOOK)?;
            let got = self.screen()?;
            trial::say(&format!("{name} at step {at}: the screen's FNV-1a 64 {got:016X}"));
            c.eq(&format!("{name} at step {at}: the screen as recorded"), got, want)?;
        }
        Ok(())
    }

    /// The stream so far, at 16 kHz to the step; the codec interface's frames at 8 kHz.
    fn stream(&mut self, c: &mut Checks, to: u64) -> Result<Vec<i16>, Failed> {
        use ngfxe_emu_core::surface::PhoneIo;
        let pcm = std::mem::take(&mut self.sound.pcm);
        let block = ngfxe_part_audio::AUDIO_RATE as usize / 100;
        c.ok(
            &format!(
                "the stream at 16 kHz: {} sample(s) to step {to}, the steps' worth {} (one 10 ms render apart)",
                pcm.len(),
                sample_of(to)
            ),
            pcm.len().abs_diff(sample_of(to)) <= block,
        )?;
        let n = self.node();
        let s = n.sound(0).ok_or_else(|| fail("the node has no sound stream"))?;
        c.eq(
            "the stream: the mixer's, mono",
            (s.rate, s.channels),
            (ngfxe_part_audio::AUDIO_RATE, 1),
        )?;
        c.eq(
            "the stream's samples, the node's count",
            n.sound_samples(0),
            pcm.len() as u64,
        )?;
        c.eq(
            "the codec interface's frame: 8 kHz on the 26 MHz step",
            n.fab().d.codec.frame_ticks,
            26_000_000 / ngfxe_ip_upp::uif::codec::FRAME_HZ,
        )?;
        Ok(pcm)
    }
}

/// The bring-up die run to its idle screen, SIM in, and through [`MENU_WALK`] to [`HELD_TO`]: the power-up self-tests
/// pass unforced, the panel comes up, the screens are as recorded, the start-up tune and each key's tone are heard,
/// then silence, a quiet keypad interrupt and no reset.
fn idle(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (die, board) = die_of(fw)?;
    let table: Vec<(u32, u8)> = (0..ROWS)
        .map(|k| {
            let row = &die[TABLE + 16 * k..TABLE + 16 * k + 16];
            (u32::from_le_bytes([row[0], row[1], row[2], row[3]]), row[0xB])
        })
        .collect();
    let mut run = Run::new(die, board)?;
    run.press(KEY, KEY_AT)?;
    run.to(IDLE_AT)?;
    // the self-tests: every row's result byte against its class
    let n = run.node();
    let f = n.fab();
    let sdram = f.stores.bytes(f.ids.sdram);
    let at = RESULTS - 0x0A00_0000;
    let results = &sdram[at..at + ROWS];
    for (k, &(func, class)) in table.iter().enumerate() {
        let want = match class {
            0 => NOT_RUN,
            _ if func == TX_IQ_DP => NOT_RUN,
            _ => PASSED,
        };
        c.eq(
            &format!("self-test row {k} (class {class}, its function 0x{func:06X})"),
            results[k],
            want,
        )?;
    }
    let per_class = |cl: u8| table.iter().filter(|r| r.1 == cl).count();
    c.eq(
        "the classes' rows: 17, 2, 4 and 4",
        (per_class(1), per_class(4), per_class(2), per_class(0)),
        (17, 2, 4, 4),
    )?;
    // the panel initialised
    let p = f.d.panel.as_deref().ok_or_else(|| fail("the board fits no panel"))?;
    let l = &p.lcd;
    c.eq(
        "the panel: out of sleep, on, 16 bits a pixel, its tearing line on, nothing unknown",
        (l.sleep_out, l.display_on, l.colmod & 0x07, l.te_on, l.n_unknown_cmds),
        (true, true, 0x05, true, 0),
    )?;
    c.ok("the panel's RAM written", l.n_pixels > 0 && l.fb_generation > 0)?;
    // the idle screen, steady
    let first = glass(n)?;
    run.to(IDLE_AT + STEADY)?;
    let again = glass(run.node())?;
    trial::say(&format!(
        "the idle screen's FNV-1a 64 at step {IDLE_AT}: {:016X}",
        fnv1a64_of(&first)
    ));
    c.ok("the idle screen steady", first == again)?;
    c.eq("the idle screen as recorded", fnv1a64_of(&first), IDLE_FNV)?;
    // the keypad's tone, the menu walk, then the run held
    run.to(KEY_AT + TONE_WITHIN)?;
    run.walk(c, &MENU_WALK)?;
    // the keypad's interrupt quiet after the walk: a key latch left set by its acknowledge would raise it on every pass
    // of the keyboard handler
    let kbd = run.node().fab().d.uif.n_kbd_irq;
    run.to(HELD_TO)?;
    c.eq(
        &format!("the keypad's interrupt quiet from the walk's last look to step {HELD_TO}"),
        run.node().fab().d.uif.n_kbd_irq,
        kbd,
    )?;
    c.eq(
        &format!("the idle screen as recorded at step {HELD_TO}, the walk past"),
        run.screen()?,
        IDLE_FNV,
    )?;
    // the sound
    let pcm = run.stream(c, HELD_TO)?;
    let (tune_at, tune_blocks, tune_loudest) = heard(&pcm, TUNE.0, TUNE.1);
    trial::say(&format!(
        "the start-up tune: heard from step {tune_at:?}, {tune_blocks} block(s) of 10 ms, the loudest at RMS {tune_loudest:.0}"
    ));
    c.ok("the start-up tune heard, over a second of it", tune_blocks > 100)?;
    let (tone_at, tone_blocks, tone_loudest) = heard(&pcm, KEY_AT, KEY_AT + TONE_WITHIN);
    trial::say(&format!(
        "the keypad's tone ({KEY} at step {KEY_AT}): heard from step {tone_at:?}, {tone_blocks} block(s) of 10 ms, the \
         loudest at RMS {tone_loudest:.0}"
    ));
    c.ok("the keypad's tone heard", tone_blocks > 0)?;
    for &(name, at, _) in &MENU_WALK {
        let (_, blocks, _) = heard(&pcm, at, at + TONE_WITHIN);
        c.ok(&format!("{name} at step {at}: its tone heard"), blocks > 0)?;
    }
    let last = MENU_WALK[MENU_WALK.len() - 1].1;
    let (_, quiet_blocks, _) = heard(&pcm, last + TONE_WITHIN, HELD_TO);
    c.eq(
        "nothing heard after the walk's last tone, the phone idle",
        quiet_blocks,
        0,
    )?;
    // no reset since power-on: each DSP released once, never reset since (a die reset resets both)
    let a = run
        .node()
        .dsp_agents()
        .ok_or_else(|| fail("the node holds no DSP agents: a build without LLE mode"))?;
    for (k, g) in a.iter().enumerate() {
        let st = g.agent.stats();
        c.eq(
            &format!("DSP {k}: released once, never reset since"),
            (st.releases, st.resets),
            (1, 1),
        )?;
    }
    Ok(())
}

/// A ringing tone from the Tones menu: from the idle screen, [`TONES_WALK`] with each screen as recorded; the
/// highlighted second tone is heard for over [`RING_BLOCKS`] blocks of 10 ms after the last key's tone, before
/// [`RING_TO`].
fn ringing(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (die, board) = die_of(fw)?;
    let mut run = Run::new(die, board)?;
    run.to(IDLE_AT)?;
    c.eq("the idle screen as recorded", run.screen()?, IDLE_FNV)?;
    run.walk(c, &TONES_WALK)?;
    run.to(RING_TO)?;
    let pcm = run.stream(c, RING_TO)?;
    let last = TONES_WALK[TONES_WALK.len() - 1].1;
    let (_, key_blocks, _) = heard(&pcm, last, last + TONE_WITHIN);
    c.ok("the last press's tone heard", key_blocks > 0)?;
    let (ring_at, ring_blocks, ring_loudest) = heard(&pcm, last + TONE_WITHIN, RING_TO);
    trial::say(&format!(
        "the ringing tone: heard from step {ring_at:?}, {ring_blocks} block(s) of 10 ms, the loudest at RMS \
         {ring_loudest:.0}"
    ));
    c.ok(
        &format!("the ringing tone heard, over {RING_BLOCKS} blocks of it"),
        ring_blocks > RING_BLOCKS,
    )?;
    Ok(())
}

/// The bring-up recipe's pair (no firmware): the TIKU lay's revision and the TIKU node crate's machine-behaviour
/// number, never the UPP node's, so a change to the TIKU machines moves only the TIKU die.
fn tikus_pair() -> Result<(), Failed> {
    let mut c = Checks::new("pair");
    let (product, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD} is not registered")))?;
    let r = dct4_tiku::recipe(product, build, &NoLibrary).ok_or_else(|| fail("no bring-up recipe"))?;
    let tiku = ngfxe_emu_session::behaviour(ngfxe_desc::SocKind::Tiku);
    c.ok("the TIKU node crate is linked (the feature tiku)", tiku.is_some())?;
    c.eq(
        "its pair: the TIKU lay's revision, the TIKU node's number",
        pair_of(&r),
        tiku.map(|m| (dct4_tiku::REVISION, m)),
    )?;
    c.eq(
        "its board's number: the TIKU node's",
        ngfxe_emu_session::board_behaviour(r.board),
        tiku,
    )?;
    c.finish()
}

fn main() {
    trial::run(vec![
        Trial::test(
            "tiku: a TIKU die's pair is the TIKU lay's and the TIKU node's",
            tikus_pair,
        ),
        trial::root_trial(
            "tiku: the 6230's 05.50 bring-up die -- its image and its language pack where its containers put them",
            Root::Firmwares,
            &[ZIP],
            bring_up,
        ),
        trial::root_trial(
            "tiku: the self-tests, the panel and the idle screen on 05.50's bring-up die -- the power-up self-tests unforced, the panel up, the idle screen, the \
             menus on the direct keys",
            Root::Firmwares,
            &[ZIP],
            idle,
        ),
        trial::root_trial(
            "tiku: a ringing tone from the Tones menu on 05.50's bring-up die -- walked to on the direct keys, heard",
            Root::Firmwares,
            &[ZIP],
            ringing,
        ),
    ]);
}
