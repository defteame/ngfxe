// SPDX-License-Identifier: MPL-2.0

//! The real-time suite's rows on the 6230 (`tools/measure/ngfxe-bench/js/rt-rows.mjs`), with no timing: each a run of
//! `ngfxe` (this binary as the CLI) from a held state the trial makes as the suite's tool makes them, on 05.50's die
//! from the cache with a card of the suite's media, and judged by what the guest itself shows: the cells a scene of the
//! heavy load draws on its bottom rows (`tests/midlets/rt-load`: `Scene.java`), the screens, the sound. Nothing here is
//! a time on the host, so a loaded host cannot turn it red.
//!
//! - the heavy load (installed over the cable with its scenes cut to 4 guest seconds, All to 6): each of its eight
//!   scenes ends with its own number, done and not failed, its frames above a floor and its guest time as long as
//!   asked; the Sound scene and All heard;
//! - a clip from the phone's memory and one from the card play, their pictures moving and their sound heard;
//! - the card's 3-megapixel JPEG opens fitted to the screen, and zoomed and panned shows another part;
//! - a call rings with the heavy tune from the Tones folder as its ringing tone, heard, the vibra on;
//! - a photo taken: the moving viewfinder gives way to the still picture saved.
//!
//! Needs `--features tiku`, the die (`NGFXE_CACHE`) and `cargo xtask midlets`; skipped loudly without them.
//! `NGFXE_LOAD_KEEP=DIR` keeps the runs' files (held states, screens, sound) in `DIR/<build>`, emptied first; `DIR`
//! is outside any git tree.

use std::path::{Path, PathBuf};

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::{cli_runs, fail};

const BUILD: &str = "rh12-v0550";
/// A million steps, and a guest second (the 6230's 26 MHz step).
const M: u64 = 1_000_000;
const SECOND: u64 = 26 * M;
/// The heavy load's scenes cut short here (its JAD's `RT-Seconds` and `RT-All-Seconds`).
const SCENE_S: u64 = 4;
const ALL_S: u64 = 6;
/// The scenes, in the load's list, with the fewest frames each must have drawn in its time: about half of what each
/// drew on behaviour 18, so a change of the machine's timing moves no floor.
const SCENES: [(&str, u32); 8] = [
    ("3D", 14),
    ("Sprites", 30),
    ("Pixels", 5),
    ("GC", 14),
    ("Float", 35),
    ("Sound", 35),
    ("RMS", 40),
    ("All", 7),
];
/// The card's files, each under the name the suite gives it, from the test media (`tests/media`, the assets'
/// `test-media`); the `mem-` clips are moved into the phone's Video clips by [`READY`].
const CARD: [(&str, &str); 8] = [
    ("mem-h263.3gp", "rt-h263-qcif30.3gp"),
    ("mem-mp4v.3gp", "rt-mp4v-qcif30.3gp"),
    ("rt-h263-qcif30.3gp", "rt-h263-qcif30.3gp"),
    ("rt-mp4v-qcif30.3gp", "rt-mp4v-qcif30.3gp"),
    ("rt-tone.mp3", "rt-tone.mp3"),
    ("rt-tone.aac", "rt-tone.aac"),
    ("rt-2048x1536.jpg", "rt-2048x1536.jpg"),
    ("rt-3264x2448.jpg", "rt-3264x2448.jpg"),
];
/// The media installed over the cable beside the load.
const INSTALL: [&str; 4] = ["rt-heavy.mid", "rt-sp.mid", "rt-tone.amr", "rt-640x480.jpg"];
/// The network sends no time, as rt-suite.mjs's: Applications asks for the clock, which the walk to the load answers.
const NET: [&str; 2] = ["--net", "time=off"];
/// The walks of rt-rows.mjs, in M steps after the state they start from, `STEP:KEY[:HOLD]`.
const GALLERY: &str = "20:select,35:5,45:select";
const READY: (&str, u64) = (
    "20:select,35:5,45:select,90:select,140:lsk,160:down,168:down,180:select,220:down,228:down,240:select,\
     520:lsk,540:down,548:down,560:select,600:down,608:down,620:select,800:end",
    900,
);
const JAVA: (&str, u64) = (
    "10:select,40:8,100:select,160:select,240:select,370:select,420:select,480:select,580:select",
    640,
);

fn main() {
    cli_runs::serve();
    trial::run(vec![Trial::test(
        "tiku: the real-time suite's rows with no timing -- the heavy load's eight scenes, two clips, a large JPEG \
         zoomed, a call ringing with the heavy tune, a photo taken",
        rows,
    )]);
}

/// Runs `ngfxe` with `args`; its output (both streams), or a failure that names the run.
fn ngfxe(args: &[String]) -> Result<String, Failed> {
    let r = cli_runs::ngfxe(args, None).map_err(fail)?;
    if r.code != 0 {
        return Err(fail(format!(
            "ngfxe {} exited {}:\n{}{}",
            args.join(" "),
            r.code,
            r.out,
            r.err
        )));
    }
    Ok(r.out + &r.err)
}

/// A string's arguments.
fn args(s: &[&str]) -> Vec<String> {
    s.iter().map(|a| (*a).to_owned()).collect()
}

/// A walk's keys moved on to start at `from`, in steps as `--keys` takes them.
fn keys(walk: &str, from: u64) -> String {
    walk.split(',')
        .map(|k| {
            let mut p = k.trim().split(':');
            let at: f64 = p.next().unwrap_or("0").parse().unwrap_or(0.0);
            let key = p.next().unwrap_or("");
            let hold = p
                .next()
                .map(|h| format!(":{}", (h.parse::<f64>().unwrap_or(0.0) * M as f64) as u64));
            format!("{}:{key}{}", from + (at * M as f64) as u64, hold.unwrap_or_default())
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The work: its folder, the die there with its NAND and card, the steps of the held states.
struct Work {
    dir: PathBuf,
    die: String,
}

impl Work {
    fn path(&self, name: &str) -> String {
        self.dir.join(name).display().to_string()
    }

    /// A run from `from` (a held state at `at`) for `steps`, its keys `walk`; more arguments after.
    fn run(&self, from: &str, at: u64, steps: u64, walk: &str, more: &[String]) -> Result<String, Failed> {
        let mut a = args(&["run", "--flash", &self.die, "--snapshot-in", &self.path(from)]);
        a.extend(args(&NET));
        a.extend(args(&["--steps", &steps.to_string()]));
        if !walk.is_empty() {
            a.extend(args(&["--keys", &keys(walk, at)]));
        }
        a.extend(more.iter().cloned());
        ngfxe(&a)
    }

    /// A held state: from `from` at `at`, the walk, held `steps` later as `name`.
    fn hold(&self, name: &str, from: &str, at: u64, walk: &str, steps: u64, more: &[String]) -> Result<u64, Failed> {
        let mut m = args(&["--quiet", "--snapshot-out", &self.path(&format!("{name}.snap"))]);
        m.extend(more.iter().cloned());
        self.run(from, at, steps * M, walk, &m)?;
        Ok(at + steps * M)
    }
}

/// The folder the runs keep their files in: `NGFXE_LOAD_KEEP`'s folder for the build, emptied first, else a scratch
/// one.
fn work_dir() -> Result<TempDir, Failed> {
    TempDir::in_or_fresh("NGFXE_LOAD_KEEP", BUILD, "tiku-load").map_err(fail)
}

/// The heavy load's JAD and JAR from `cargo xtask midlets`, or why there are none.
fn load_suite() -> Result<(PathBuf, PathBuf), String> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .ok_or("no target folder")?
        .to_path_buf();
    let dir = target.join("midlets").join("rt-load");
    let (jad, jar) = (dir.join("rt-load.jad"), dir.join("rt-load.jar"));
    if jad.is_file() && jar.is_file() {
        Ok((jad, jar))
    } else {
        Err(format!(
            "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
            jar.display()
        ))
    }
}

/// A test media file: `tests/media`'s, else the assets' `test-media`.
fn media(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let here = root.join("media").join(name);
    if here.is_file() {
        here
    } else {
        root.join("..")
            .join("modules")
            .join("ngfxe-assets")
            .join("test-media")
            .join(name)
    }
}

/// A screen: its width, height and RGB888 rows.
struct Screen {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn screen(path: &str) -> Result<Screen, Failed> {
    let bytes = std::fs::read(path).map_err(|e| fail(format!("{path}: {e}")))?;
    let mut r = png::Decoder::new(std::io::Cursor::new(&bytes[..]))
        .read_info()
        .map_err(fail)?;
    let mut buf = vec![0; r.output_buffer_size().ok_or_else(|| fail("no buffer size"))?];
    let info = r.next_frame(&mut buf).map_err(fail)?;
    let px = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => return Err(fail(format!("{path}: {other:?}"))),
    };
    let (w, h) = (info.width as usize, info.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let row = &buf[y * info.line_size..];
        for x in 0..w {
            rgb.extend_from_slice(&row[x * px..x * px + 3]);
        }
    }
    Ok(Screen { w, h, rgb })
}

/// The heavy load's cells (Scene.java): scene, frames, guest ms, checksum, done, failed; `None` where none are drawn.
fn cells(s: &Screen) -> Option<(u32, u32, u32, u32, bool, bool)> {
    let scale = s.w / 128;
    let bits = |y: usize| {
        (0..32).fold(0u32, |v, i| {
            let o = ((y * scale) * s.w + (4 * i + 2) * scale) * 3;
            let lit = u32::from(s.rgb[o]) + u32::from(s.rgb[o + 1]) + u32::from(s.rgb[o + 2]) > 384;
            (v << 1) | u32::from(lit)
        })
    };
    let (a, b) = (bits(122), bits(126));
    (a >> 28 == 0xA && b & 3 == 1).then_some((
        (a >> 24) & 15,
        a & 0xFF_FFFF,
        b >> 12,
        (b >> 4) & 0xFF,
        b & 8 != 0,
        b & 4 != 0,
    ))
}

/// The root-mean-square of a WAV's samples (mono, 16-bit) between two guest seconds.
fn rms(path: &str, from: f64, to: f64) -> Result<f64, Failed> {
    let b = std::fs::read(path).map_err(|e| fail(format!("{path}: {e}")))?;
    let rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]) as f64;
    let data = b
        .windows(4)
        .position(|w| w == b"data")
        .ok_or_else(|| fail(format!("{path}: no data chunk")))?
        + 8;
    let samples: Vec<i16> = b[data..]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    let (i, j) = (
        ((from * rate) as usize).min(samples.len()),
        ((to * rate) as usize).min(samples.len()),
    );
    if j <= i {
        return Ok(0.0);
    }
    let sum: f64 = samples[i..j].iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    Ok((sum / (j - i) as f64).sqrt())
}

/// The shots `--shot-every` kept of a run (`NAME.png-N.png`), by the step each shows: a shot is taken among the
/// cadences of the step that names it, before that step's device phase moves the time on, so the one named N is the
/// screen at step N - 1's time.
fn shots(dir: &Path, name: &str) -> Vec<(u64, String)> {
    let mut v: Vec<(u64, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let n = e.ok()?.file_name().to_string_lossy().into_owned();
            let named: u64 = n
                .strip_prefix(&format!("{name}.png-"))?
                .strip_suffix(".png")?
                .parse()
                .ok()?;
            Some((named.checked_sub(1)?, dir.join(&n).display().to_string()))
        })
        .collect();
    v.sort();
    v
}

/// The shot showing `step`, else the last one before it.
fn shot_at(v: &[(u64, String)], step: u64) -> Option<&str> {
    v.iter().rev().find(|(s, _)| *s <= step).map(|(_, p)| p.as_str())
}

fn same_picture(a: &str, b: &str) -> Result<bool, Failed> {
    Ok(screen(a)?.rgb == screen(b)?.rgb)
}

#[allow(
    clippy::too_many_lines,
    clippy::large_stack_frames,
    reason = "a trial: its rows one after another, each a run and its checks, their arguments and answers in its one \
              frame (some 26 KiB; a trial's thread has 1 MiB at least)"
)]
fn rows() -> Result<(), Failed> {
    let test = "tiku_load";
    let mut c = Checks::new(test);
    let Some(die) = ngfxe_tests::die_or_skip(test, BUILD) else {
        return Ok(());
    };
    let (jad, jar) = match load_suite() {
        Ok(s) => s,
        Err(why) => {
            ngfxe_tests::skip::skip(test, &why);
            return Ok(());
        }
    };
    let scratch = work_dir()?;
    let dir = scratch.path().to_path_buf();
    // the die, its NAND and a card of the suite's media; the load's scenes cut short in its JAD
    std::fs::copy(&die, dir.join("final.nor")).map_err(fail)?;
    std::fs::copy(die.with_extension("nand"), dir.join("final.nand")).map_err(fail)?;
    let staged = dir.join("card");
    std::fs::create_dir_all(&staged).map_err(fail)?;
    let mut card = args(&["card", "new", &dir.join("final.mmc").display().to_string()]);
    for (name, source) in CARD {
        std::fs::copy(media(source), staged.join(name)).map_err(|e| fail(format!("{source}: {e}")))?;
        card.push(staged.join(name).display().to_string());
    }
    ngfxe(&card)?;
    let mut text = std::fs::read_to_string(&jad).map_err(fail)?;
    text.push_str(&format!("RT-Seconds: {SCENE_S}\nRT-All-Seconds: {ALL_S}\n"));
    std::fs::write(dir.join("rt-load.jad"), text).map_err(fail)?;
    std::fs::copy(&jar, dir.join("rt-load.jar")).map_err(fail)?;
    let w = Work {
        dir: dir.clone(),
        die: dir.join("final.nor").display().to_string(),
    };
    // the base: the installs done, the idle screen
    let mut a = args(&["run", "--flash", &w.die, "--steps", &(700 * M).to_string(), "--quiet"]);
    a.extend(args(&NET));
    for f in ["rt-load.jad", "rt-load.jar"] {
        a.extend(args(&["--install", &w.path(f)]));
    }
    for f in INSTALL {
        a.extend(args(&["--install", &media(f).display().to_string()]));
    }
    a.extend(args(&["--snapshot-out", &w.path("base.snap")]));
    ngfxe(&a)?;
    let base = 700 * M;

    // the heavy load's scenes, each from its list
    let java = w.hold("java", "base.snap", base, JAVA.0, JAVA.1, &[])?;
    for (i, (name, floor)) in SCENES.iter().enumerate() {
        let i = i as u64;
        let secs = if i == 7 { ALL_S } else { SCENE_S };
        let mut walk: Vec<String> = (0..i).map(|k| format!("{}:down", 10 + 8 * k)).collect();
        walk.push(format!("{}:select", 12 + 8 * i));
        let start = (12 + 8 * i) * M;
        let (shot, wav) = (w.path(&format!("{name}.png")), w.path(&format!("{name}.wav")));
        w.run(
            "java.snap",
            java,
            start + (secs + 3) * SECOND,
            &walk.join(","),
            &args(&["--quiet", "--screenshot", &shot, "--audio-out", &wav]),
        )?;
        let got = cells(&screen(&shot)?);
        let Some((scene, frames, ms, _, done, failed)) = got else {
            return Err(fail(format!("{test}: {name}: no cells on its end screen ({shot})")));
        };
        c.eq(
            &format!("{name}: its number, done, not failed"),
            (scene, done, failed),
            (i as u32, true, false),
        )?;
        c.ok(
            &format!("{name}: {frames} frames in {ms} guest ms (at least {floor}, at least {secs} s)"),
            frames >= *floor && u64::from(ms) >= secs * 1000 && u64::from(ms) < secs * 1000 + 1500,
        )?;
        if *name == "Sound" || *name == "All" {
            let begin = start as f64 / SECOND as f64 + 1.0;
            let heard = rms(&wav, begin, begin + secs as f64 - 1.5)?;
            c.ok(&format!("{name}: its music heard (RMS {heard:.0})"), heard > 500.0)?;
        }
    }

    // the clips moved into the phone's memory, then each row's held state
    let ready = w.hold("ready", "base.snap", base, READY.0, READY.1, &[])?;
    let walk_card = format!("{GALLERY},90:select");
    let walk_phone = format!("{GALLERY},90:down,98:down,110:select");
    let vcard = w.hold("vcard", "ready.snap", ready, &walk_card, 160, &[])?;
    let vphone = w.hold("vphone", "ready.snap", ready, &walk_phone, 200, &[])?;
    for (name, held, at, walk) in [
        ("clip-phone", "vphone.snap", vphone, "10:select"),
        ("clip-card", "vcard.snap", vcard, "10:down,20:select"),
    ] {
        let (shot, wav) = (w.path(&format!("{name}.png")), w.path(&format!("{name}.wav")));
        w.run(
            held,
            at,
            5 * SECOND,
            walk,
            &args(&[
                "--quiet",
                "--screenshot",
                &shot,
                "--shot-every",
                "13M",
                "--shot-scale",
                "1",
                "--audio-out",
                &wav,
            ]),
        )?;
        let v = shots(&dir, name);
        let (Some(a), Some(b)) = (shot_at(&v, at + 3 * SECOND), shot_at(&v, at + 4 * SECOND)) else {
            return Err(fail(format!(
                "{test}: {name}: no screens kept 3 and 4 guest seconds in"
            )));
        };
        c.ok(&format!("{name}: the picture moves"), !same_picture(a, b)?)?;
        let heard = rms(&wav, 2.5, 4.5)?;
        c.ok(&format!("{name}: its sound heard (RMS {heard:.0})"), heard > 500.0)?;
    }

    // the large JPEG opened, then zoomed and panned
    let walk_photo = format!("{GALLERY},90:select,140:down,148:down,156:down,164:down");
    let photos = w.hold("photos", "ready.snap", ready, &walk_photo, 200, &[])?;
    w.run(
        "photos.snap",
        photos,
        300 * M,
        "10:select,70:lsk,90:select,130:right:52",
        &args(&[
            "--quiet",
            "--screenshot",
            &w.path("photo.png"),
            "--shot-every",
            "13M",
            "--shot-scale",
            "1",
        ]),
    )?;
    let v = shots(&dir, "photo");
    if let (Some(fitted), Some(zoomed)) = (shot_at(&v, photos + 65 * M), shot_at(&v, photos + 250 * M)) {
        let s = screen(fitted)?;
        let pink = s
            .rgb
            .chunks_exact(3)
            .filter(|p| p[0] > 200 && p[2] > 200 && p[1] < 190)
            .count();
        c.ok(
            &format!("the JPEG fitted: {pink} of {} pixels its pink", s.w * s.h),
            pink * 10 > s.w * s.h,
        )?;
        c.ok(
            "the JPEG zoomed and panned: another part",
            !same_picture(fitted, zoomed)?,
        )?;
    } else {
        return Err(fail(format!("{test}: the JPEG: no screens kept")));
    }

    // a call ringing with the heavy tune (its Options' sixth item: Set as ring tone), the idle screen left until its
    // lights are off; the call then: the tune heard, the vibra pulsing and the display's light on (the power chip's
    // VCLKR and DriverR, as the firmware writes them)
    let walk_ring = format!(
        "{GALLERY},90:down,98:down,106:down,114:down,122:down,135:select,{},280:lsk,300:down,308:down,316:down,\
         324:down,332:down,350:select,400:end,420:end",
        (0..15)
            .map(|k| format!("{}:down", 180 + 6 * k))
            .collect::<Vec<_>>()
            .join(",")
    );
    let set = w.hold("ringset", "ready.snap", ready, &walk_ring, 940, &[])?;
    let wav = w.path("ring.wav");
    let out = w.run(
        "ringset.snap",
        set,
        6 * SECOND,
        "",
        &args(&[
            "--call-in",
            &format!("{}:+15551234", set + SECOND),
            "--uem-log",
            "0x10,0x11",
            "--audio-out",
            &wav,
        ]),
    )?;
    let heard = rms(&wav, 3.5, 6.0)?;
    c.ok(
        &format!("the call rings with the heavy tune (RMS {heard:.0})"),
        heard > 500.0,
    )?;
    let written = |reg: &str, bit: u32| {
        out.lines().any(|l| {
            l.contains("UEM  W")
                && l.contains(reg)
                && l.split("<- 0x")
                    .nth(1)
                    .and_then(|v| u32::from_str_radix(v.get(..4)?, 16).ok())
                    .is_some_and(|v| v & bit != 0)
        })
    };
    c.ok("the vibra on while it rings (VCLKR bit 3)", written("0x11", 8))?;
    c.ok(
        "the display's light on for the call (DriverR bit 0)",
        written("0x10", 1),
    )?;

    // a photo taken: the moving viewfinder, then, once saved ("Saving to Images"), the photo shown and standing still:
    // no screen kept in the run's last 2 guest seconds (a shot is kept only where the screen changed). Every run tried
    // has its last change in the shot of 4 s (held states from cards of other host times, the release CLI, this trial)
    let walk_cam = "10:select,40:down,50:down,60:down,70:down,80:down,100:select,140:select,180:select";
    let camera = w.hold("camera", "ready.snap", ready, walk_cam, 220, &[])?;
    w.run(
        "camera.snap",
        camera,
        6 * SECOND,
        &format!("{}:select", SECOND / M),
        &args(&[
            "--quiet",
            "--screenshot",
            &w.path("cam.png"),
            "--shot-every",
            "13M",
            "--shot-scale",
            "1",
        ]),
    )?;
    let v = shots(&dir, "cam");
    match (shot_at(&v, camera + 13 * M), shot_at(&v, camera + 26 * M), v.last()) {
        (Some(a), Some(b), Some((last, _))) => {
            c.ok("the viewfinder moves", !same_picture(a, b)?)?;
            c.ok(
                &format!(
                    "the photo taken stands still (the last change shown {} M steps in)",
                    (last - camera) / M
                ),
                camera + 4 * SECOND >= *last,
            )?;
        }
        _ => return Err(fail(format!("{test}: the camera: no screens kept"))),
    }
    c.finish()
}
