// SPDX-License-Identifier: MPL-2.0

//! The web half of the live sources: `@ngfxe/core`'s live camera and microphone in headless Chrome, whose fake
//! devices play synthetic media written here, on the RH-20 04.08 die (a board with a camera). The core keeps the live
//! media because this trial asks it as a log-taking tool does (`keepLiveInputs`); an app session never keeps them.
//!
//! Skips loudly without the die (`ngfxe_testkit::corpus::die_or_why`), the web build with its core demo
//! (`NGFXE_WEB_DIST`, else `target/web`: `cargo xtask web`), Node (`NGFXE_NODE`) or Chrome (`NGFXE_CHROME`, else
//! Chrome for Testing in the puppeteer cache, else an installed Chrome; always a throw-away profile).
//! `NGFXE_LIVE_KEEP` keeps the scratch folder (its media are synthetic).

use std::path::{Path, PathBuf};
use std::process::Command;

use ngfxe_emu_proto::api::ReplayEntry;
use ngfxe_emu_proto::decode_replay;
use ngfxe_emu_proto::payload::{InputKind, InputSupply};
use ngfxe_emu_session::replay::{LIVE_DIR, LIVE_NOTE, live_file_name, live_input};
use ngfxe_host::wav;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::analysis::goertzel;
use ngfxe_tests::web::chrome_or_skip;
use ngfxe_tests::web::dist_or_skip;
use ngfxe_tests::web::node_or_skip;
use ngfxe_tests::web::serve;

/// The camera's pattern: its size and frames a second (a loop of two seconds).
const PATTERN: (usize, usize, usize) = (320, 240, 15);
/// The tone, and the WAV's rate.
const TONE_HZ: u32 = 1_000;
const WAV_RATE: u32 = 48_000;

/// BT.601's studio-range YCbCr of an RGB colour (integer).
fn ycbcr([r, g, b]: [i32; 3]) -> [u8; 3] {
    let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
    let cb = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
    let cr = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    [y, cb, cr].map(|v| u8::try_from(v.clamp(0, 255)).unwrap_or(0))
}

/// The moving pattern as a Y4M file (4:2:0): frame `k` has the left half red, the right half blue and a 48-pixel green
/// square 16 pixels further right than the frame before, across the middle.
fn pattern_y4m() -> Vec<u8> {
    let (w, h, fps) = PATTERN;
    let sq = 48;
    let mut out = format!("YUV4MPEG2 W{w} H{h} F{fps}:1 Ip A1:1 C420jpeg\n").into_bytes();
    for k in 0..2 * fps {
        let x0 = (k * 16) % (w - sq);
        let y0 = (h - sq) / 2;
        let px = |x: usize, y: usize| {
            ycbcr(if (x0..x0 + sq).contains(&x) && (y0..y0 + sq).contains(&y) {
                [0, 255, 0]
            } else if x < w / 2 {
                [255, 0, 0]
            } else {
                [0, 0, 255]
            })
        };
        out.extend_from_slice(b"FRAME\n");
        for y in 0..h {
            out.extend((0..w).map(|x| px(x, y)[0]));
        }
        // every 2 x 2 block is of one colour (the edges fall on even pixels): its chroma is its top left's
        for c in 1..3 {
            for y in (0..h).step_by(2) {
                out.extend((0..w).step_by(2).map(|x| px(x, y)[c]));
            }
        }
    }
    out
}

/// The tone as a mono 16-bit WAV of two seconds (whole cycles: it loops without a click).
#[allow(
    clippy::disallowed_methods,
    reason = "the test tone, synthesised: a test's analysis in floating point, never the machine's"
)]
fn tone_wav() -> Vec<u8> {
    let n = WAV_RATE * 2;
    let mut w = Vec::with_capacity(wav::HEADER_LEN + n as usize * 2);
    w.extend_from_slice(&wav::header(WAV_RATE, u64::from(n)));
    w.extend((0..n).flat_map(|i| {
        let t = f64::from(i) / f64::from(WAV_RATE);
        ((8_000.0 * (2.0 * std::f64::consts::PI * f64::from(TONE_HZ) * t).sin()) as i16).to_le_bytes()
    }));
    w
}

/// What the logs written out name and keep: camera frames and microphone samples taken in (in the logs' order).
#[derive(Default)]
struct Taken {
    logs: usize,
    frames: usize,
    mic: Vec<i16>,
    notes: usize,
}

/// Every replay folder written out (`out/N/`): its log read as a replay reads it, each supply's input found by its
/// SHA-256 in `live/`.
fn read_out(test: &str, out: &Path) -> Taken {
    let mut t = Taken::default();
    let mut dirs: Vec<(u64, PathBuf)> = std::fs::read_dir(out)
        .expect("the written replays")
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .collect();
    dirs.sort();
    for (_, dir) in dirs {
        let Ok(bytes) = std::fs::read(dir.join("session.ngrl")) else {
            continue;
        };
        let (_, records) = decode_replay(&bytes).unwrap_or_else(|e| panic!("{test}: {}: {e:?}", dir.display()));
        t.logs += 1;
        let mut live = 0;
        for r in records {
            let ReplayEntry::Supply { kind, sha256 } = r.entry else {
                continue;
            };
            let path = dir.join(LIVE_DIR).join(live_file_name(&sha256));
            let kept = std::fs::read(&path).unwrap_or_else(|_| panic!("{test}: {} is not kept", path.display()));
            let input = live_input(&kept, &sha256)
                .unwrap_or_else(|| panic!("{test}: {} is not the input its record names", path.display()));
            live += 1;
            match (kind, input) {
                (InputKind::CameraScene, InputSupply::Camera(_)) => t.frames += 1,
                (InputKind::Mic, InputSupply::Mic(p)) => t.mic.extend_from_slice(&p.samples),
                (k, _) => panic!("{test}: a supply of {k:?} kept as another kind"),
            }
        }
        if live > 0 {
            assert!(
                dir.join(LIVE_DIR).join(LIVE_NOTE).is_file(),
                "{test}: {} keeps live media without its personal-data note",
                dir.display()
            );
            t.notes += 1;
        }
    }
    t
}

/// The browser's camera and microphone reach the phone through `getUserMedia`, `attachCamera` and `attachMic`, the fake
/// devices playing [`pattern_y4m`] and [`tone_wav`]. `live-test.mjs` reads the viewfinder back from the canvas (halves
/// in place, square moving), records five seconds in the voice recorder and writes out the exported replay logs and
/// live media. Read as a replay reads them, every input is kept beside its log with the personal-data note, and the
/// sound the DSP heard is the tone (Goertzel).
#[test]
#[ignore = "gate: a real die and the web build (cargo xtask validate --tier default)"]
fn the_browsers_camera_and_microphone_reach_the_phone() {
    let test = "web_live::the_browsers_camera_and_microphone_reach_the_phone";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let Some(dist) = dist_or_skip(
        test,
        &["core/index.html", "ngfxe_web_core_bg.wasm"],
        "web build with the @ngfxe/core demo",
    ) else {
        return;
    };
    let Some(node) = node_or_skip(test) else { return };
    if !chrome_or_skip(test) {
        return;
    }
    // the synthetic media and what comes out, outside the repository
    let scratch = TempDir::new("web-live")
        .expect("a scratch folder")
        .keep_if("NGFXE_LIVE_KEEP");
    let dir = scratch.path();
    let (y4m, wav, out) = (dir.join("pattern.y4m"), dir.join("tone.wav"), dir.join("out"));
    std::fs::write(&y4m, pattern_y4m()).expect("the pattern written");
    std::fs::write(&wav, tone_wav()).expect("the tone written");
    let url = serve(&dist);
    let run = Command::new(&node)
        .arg(repo_root().join("src/emulator/libs/app/ngfxe-core/test/live-test.mjs"))
        .args(["--url", &url, "--die"])
        .arg(&die)
        .arg("--y4m")
        .arg(&y4m)
        .arg("--wav")
        .arg(&wav)
        .arg("--out")
        .arg(&out)
        .env("NGFXE_TEST_TMP", dir)
        .output()
        .expect("node runs");
    let text = String::from_utf8_lossy(&run.stdout);
    let line = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_else(|| {
        panic!(
            "{test}: no result from live-test.mjs; stderr {}",
            String::from_utf8_lossy(&run.stderr)
        )
    });
    let r: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{test}: {e}: {line}"));
    say(&format!("{test}: {r}"));
    assert_eq!(r["ok"], true, "{test}: the browser's half failed: {r}");
    let t = read_out(test, &out);
    let rms = (t.mic.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / t.mic.len().max(1) as f64).sqrt();
    let at = goertzel(&t.mic, f64::from(TONE_HZ));
    let others = [500.0, 700.0, 1_300.0, 2_000.0, 3_000.0].map(|f| goertzel(&t.mic, f));
    let best_other = others.iter().copied().fold(0.0f64, f64::max);
    say(&format!(
        "{test}: {} log(s) with their live media ({} with the personal-data note): {} camera frame(s) taken in; {} microphone \
         samples at 8 kHz ({:.1} s, RMS {rms:.0}); Goertzel at {TONE_HZ} Hz {at:.3e}, the best of 500/700/1300/2000/3000 \
         Hz {best_other:.3e} ({:.0} x)",
        t.logs,
        t.notes,
        t.frames,
        t.mic.len(),
        t.mic.len() as f64 / 8_000.0,
        at / best_other.max(1.0)
    ));
    assert!(t.logs >= 2, "{test}: the two sessions' logs");
    assert!(t.frames >= 10, "{test}: {} camera frame(s) taken in", t.frames);
    assert!(t.mic.len() > 8_000 * 3, "{test}: only {} samples taken in", t.mic.len());
    assert!(rms > 3_000.0, "{test}: what the phone heard is silent (RMS {rms:.0})");
    assert!(at > 100.0 * best_other, "{test}: the tone is not what the phone heard");
}
