// SPDX-License-Identifier: MPL-2.0

//! A basic headset plugged in and out, and the FM radio heard, on each tested UPP build made as the apps make a phone
//! (LLE, `--fit pop-port=empty` where the board has a Pop-Port). On the one-wire accessory line the phone reads the
//! basic headset's pull to 0 V. Boards without an FM receiver (the 3220) take the headset alone.
//!
//! Firmware trials (`--ignored`, the default tier's `headset` step) on dies from `ngfxe factory`, each build skipped
//! without its die.

use std::fmt::Write as _;
use std::path::Path;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{checkpoint_hash, in_process};

/// Steps past the station and its programme on every build (the 5140, slowest to its tuner, reaches it near 1.0 G).
const STEPS: &str = "2500M";
/// The sound's rate (`--audio-out`: mono 16-bit, 16 kHz).
const RATE: usize = 16_000;
/// The run's last seconds, measured for the station: all after the search stopped (the script waits 120 M steps,
/// about 4.6 s, after the tuner shows the station).
const TAIL_S: usize = 3;
/// The least level of those seconds, RMS of full scale: −50 dBFS. The programme plays at its files' level (peaks near
/// −6 dBFS), on the 8310 16 dB lower, since its radio opens at the sixth of ten volumes; silence is 0.
const FLOOR_RMS: f64 = 0.003;

/// The idle screen, once it has held still that long: 100M steps, and on the 2300, the 1600 and the 1100 150M, as their
/// start-up pictures hold still for longer than 100M (the 1600's for 132M; their menu scenarios wait as long). A headset
/// put in during that picture is serviced by the firmware (its interrupt taken, the accessory line's ADC read, the hook
/// polled), but the idle screen of the 2300 and of the 1100 then comes up without the headset's icon: seen in the
/// emulator \[C:run\], not tried on a real phone.
fn idle_wait(menus: &str) -> &'static str {
    match menus {
        "rm4" | "rh64" | "rh18" => "screen idle settle=150M timeout=1500M\n",
        _ => "screen idle settle=100M timeout=1500M\n",
    }
}

/// After the idle screen ([`idle_wait`]), the headset in, out and in again, each change a new screen.
const HEADSET: &str = "\
press headset
screen idle-headset timeout=1500M new
press headset
screen idle-out timeout=1500M new
press headset
screen idle-again timeout=1500M new
";

/// Keys from the idle screen to the tuner for each menu set (as in the scenario `radio-search`): the 6220's Media ›
/// Radio, the 6610i's and 7250i's Radio, the 5140's Media › Radio behind its centre key, the 8310's Radio, the 2300's
/// Radio four up from where its menu opens.
fn to_radio(menus: &str) -> Option<&'static str> {
    Some(match menus {
        "rh20" => {
            "key lsk\nscreen menu new\nkey down\nkey down\nkey down\nkey down\nkey down\nscreen media-item new\n\
                   key lsk\nscreen media new\nkey down\nscreen media-radio new\nkey lsk\n"
        }
        "rm37" => {
            "key lsk\nscreen menu new\nkey down\nkey down\nkey down\nkey down\nkey down\n\
                   screen radio-item new\nkey lsk\n"
        }
        "npl5" => {
            "key select\nscreen menu new\nkey down\nkey down\nkey down\nkey down\nkey down\n\
                   screen media-item new\nkey select\nscreen media new\nkey down\nscreen media-radio new\nkey select\n"
        }
        "nhm7" => {
            "key lsk\nscreen menu new\nkey down\nkey down\nkey down\nkey down\nkey down\nkey down\nkey down\n\
                   key down\nkey down\nscreen radio-item new\nkey lsk\n"
        }
        "rm4" => "key select\nscreen menu new\nkey up\nkey up\nkey up\nkey up\nscreen radio-item new\nkey select\n",
        _ => return None,
    })
}

/// The keys that start the chip's search from the tuner: up held, or on the 2300 its Options › Search, then up (as in
/// the scenario `radio-search`).
fn search(menus: &str) -> &'static str {
    match menus {
        "rm4" => {
            "key select\nscreen radio-options new\nkey down\nkey down\nscreen radio-search new\nkey select\n\
                   screen searching new\nkey up\n"
        }
        _ => "key up hold=40M\n",
    }
}

/// Opens the tuner; then the search ([`search`]).
const TUNER: &str = "screen radio settle=100M timeout=1500M new\n";

/// Waits for the station and lets its programme play.
const STATION: &str = "\
screen station new settle=100M timeout=1500M
wait 120M
end
";

fn lines<'a>(out: &'a str, head: &'a str) -> impl Iterator<Item = &'a str> {
    out.lines().filter(move |l| l.starts_with(head))
}

/// A mono 16-bit WAV's samples: its `data` chunk.
fn wav_samples(p: &Path) -> Vec<i16> {
    let b = std::fs::read(p).unwrap_or_default();
    let mut at = 12;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let n = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let body = &b[at + 8..(at + 8 + n).min(b.len())];
        if id == b"data" {
            return body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        }
        at += 8 + n + (n & 1);
    }
    Vec::new()
}

/// The RMS of `s`, of full scale.
fn rms(s: &[i16]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let sum: f64 = s.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
    (sum / s.len() as f64).sqrt() / 32768.0
}

/// The headset taken, let go and taken again (its idle-screen icon comes and goes). With the FM receiver, Radio's
/// search ([`search`]) stops on the next station up, whose programme fills the last [`TAIL_S`] seconds of `--audio-out`
/// above [`FLOOR_RMS`].
#[test]
#[ignore = "a firmware trial: the default tier's headset step (cargo xtask validate --tier default)"]
fn the_headset_is_taken_and_the_radio_heard_on_every_build() {
    let test = "headset_trial::the_headset_is_taken_and_the_radio_heard_on_every_build";
    let fm: Vec<&str> = ngfxe_tests::builds().family("upp").trialled().fm().ids();
    let builds = ngfxe_tests::builds().family("upp").trialled().selected();
    let scratch = TempDir::new("headset").expect("a scratch directory");
    let dir = scratch.path();
    let mut report = String::new();
    let mut ran = 0;
    for b in builds.iter() {
        let id = b.id;
        let Some(die) = ngfxe_tests::die_or_skip(&format!("{test} ({id})"), id) else {
            continue;
        };
        let radio = fm.contains(&id);
        let mut script = String::from(idle_wait(b.menus));
        script.push_str(HEADSET);
        if radio {
            let Some(keys) = to_radio(b.menus) else {
                panic!(
                    "{test}: {id}: a board with the FM receiver, and no way to its Radio for menus {:?}",
                    b.menus
                );
            };
            script.push_str(keys);
            script.push_str(TUNER);
            script.push_str(search(b.menus));
            script.push_str(STATION);
        } else {
            script.push_str("end\n");
        }
        let scn = dir.join(format!("{id}.scn"));
        let wav = dir.join(format!("{id}.wav"));
        std::fs::write(&scn, &script).expect("the script written");
        let mut args: Vec<String> = [
            "run",
            "--flash",
            &die.display().to_string(),
            "--dsp",
            "lle",
            "--steps",
            STEPS,
            "--scenario",
            &scn.display().to_string(),
            "--audio-out",
            &wav.display().to_string(),
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        // the accessory line, as the apps make it where the board has a Pop-Port (the 8310 has a jack for its headset)
        let has = |b: &ngfxe_desc::Board| ngfxe_desc::connector::find(b.connectors, "pop-port").is_some();
        if b.board().is_some_and(has) {
            args.extend(["--fit", "pop-port=empty"].map(String::from));
        }
        let (rc, out, err) = in_process(&args);
        let scn_lines = || lines(&out, "SCN").collect::<Vec<_>>().join("\n");
        assert_eq!(
            rc,
            0,
            "{test}: {id}: the run (the script's checkpoints): {err}\n{}",
            scn_lines()
        );
        let edges: Vec<&str> = lines(&out, "HEADSET  ")
            .map(|l| l.rsplit(' ').next().unwrap_or(""))
            .collect();
        assert_eq!(edges, ["in", "out", "in"], "{test}: {id}: the headset's edges");
        let h = |n: &str| {
            checkpoint_hash(&out, n).unwrap_or_else(|| panic!("{test}: {id}: no {n} checkpoint:\n{}", scn_lines()))
        };
        let (idle, with, out_, again) = (h("idle"), h("idle-headset"), h("idle-out"), h("idle-again"));
        assert_ne!(
            idle, with,
            "{test}: {id}: the idle screen did not change with the headset in"
        );
        assert_eq!(
            idle, out_,
            "{test}: {id}: the idle screen with the headset out is not the idle's"
        );
        assert_eq!(with, again, "{test}: {id}: the headset in again shows another screen");
        let _ = write!(report, "{id}: headset in/out/in, idle {idle} with it {with}");
        if radio {
            // the station the search stopped on: the next one on the air above where Radio opens
            let air = lines(&out, "fm3wire: ").next().unwrap_or_default();
            let station = air.split(" on the air: ").nth(1).unwrap_or_else(|| {
                panic!("{test}: {id}: the receiver on no station: {air}");
            });
            let buzzer = lines(&out, "audio     source buzzer ").next().unwrap_or_default();
            let clips: u64 = buzzer
                .split("clips=")
                .nth(1)
                .and_then(|c| c.split_whitespace().next())
                .and_then(|n| n.parse().ok())
                .unwrap_or_default();
            assert!(clips > 0, "{test}: {id}: no station clip mixed: {buzzer}");
            let pcm = wav_samples(&wav);
            assert!(
                pcm.len() > TAIL_S * RATE,
                "{test}: {id}: {} samples of sound",
                pcm.len()
            );
            let tail = rms(&pcm[pcm.len() - TAIL_S * RATE..]);
            assert!(
                tail > FLOOR_RMS,
                "{test}: {id}: the station's last {TAIL_S} s at {:.1} dBFS",
                ngfxe_tests::analysis::db(tail * tail)
            );
            let _ = write!(
                report,
                "; Radio {station}, {clips} clip(s), the last {TAIL_S} s at {:.1} dBFS",
                ngfxe_tests::analysis::db(tail * tail)
            );
        } else {
            report.push_str("; no FM receiver");
        }
        report.push('\n');
        ran += 1;
    }
    say(&format!("{test}:\n{report}PASS on {ran} build(s)"));
}
