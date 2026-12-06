// SPDX-License-Identifier: MPL-2.0

//! The speech server answered by the DSP's code, on family A's dies (firmware trials; a loud skip without the dies).
//! Family B's MCU firmware has no client of the speech server: RM-37 has no voice recorder, voice tags or video
//! recording, so no key sequence reaches `E8` there.
//!
//! The machine is `lle_melodies`' (`Rig::lle` with the codec path and the megacell's DMA fitted), driven through the
//! menus as a person would, with the `--mic` sound synthesised here. `recorder` and `control` run in the default tier,
//! the rest with `--ignored`.
//!
//! It prints only steps, counts, message ids, frequencies, levels and SHA-256 prefixes; no record's payload, no frame.
//! For a look by hand: `NGFXE_SPEECH_TIMING=none` runs the recorder with no memory waits; `NGFXE_SPEECH_DIAG` prints
//! the replay's levels and the recording's distinct frames, and with it `NGFXE_SPEECH_DUMP` (a folder) receives the
//! replay's earpiece words.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::analysis;

use std::fmt::Write as _;
use std::path::PathBuf;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::uif::codec::{FRAME_WORDS, UifCodec};
use ngfxe_mdi::isi;
use ngfxe_mdi::msg::res;
use ngfxe_mdi::transcript::Dir;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::ProgramFamily;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, press, runner, transcript, upp};
use ngfxe_tests::sound::{CHUNK, Flow, STEPS_A_MS, codec_of, keys};

/// The tested family A builds, the speech server's clients. `NGFXE_BUILDS` and `NGFXE_SPEECH_BUILDS` narrow them
/// (default: all).
fn builds() -> Vec<&'static str> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_SPEECH_BUILDS")
        .upp_where(|f| f.program == Some(ProgramFamily::A))
        .ids()
}

/// A record's payload's first byte.
const PAYLOAD: usize = isi::OFF_MSG_ID + 1;
/// `E8/1D`'s payload: `[u16 number][u16 count][4 × 36-byte slot]`.
const DATA_BYTES: usize = 4 + 4 * 36;

/// The tone the microphone hears in the recorder's trials: 1 kHz at about −12 dBFS.
const TONE_HZ: f64 = 1_000.0;
const TONE_AMP: f64 = 8_000.0;

// ---------------------------------------------------------------------------------------------------------------
// What the microphone hears

/// A steady tone at [`TONE_HZ`], `secs` long, 8 kHz.
fn tone(secs: f64) -> Vec<i16> {
    let n = (secs * 8_000.0) as usize;
    (0..n)
        .map(|i| (TONE_AMP * analysis::sin(2.0 * std::f64::consts::PI * TONE_HZ * i as f64 / 8_000.0)) as i16)
        .collect()
}

/// A synthetic spoken word shaped like the scenarios' `{word}`: 0.5 s of quiet, 0.7 s of an /a/-like vowel (a 140 Hz
/// pulse train through resonances at 700 Hz and 1,200 Hz), 1.3 s of quiet. Its voiced part's rms sits at `level` dBov,
/// relative to a full-scale square wave (ITU-T P.56's active speech level; the word has no pause).
fn word_at(level: f64) -> Vec<i16> {
    let rate = 8_000.0;
    let n = 5_600usize;
    let gains: Vec<f64> = (1..=25)
        .map(|h| 140.0 * f64::from(h))
        .take_while(|&f| f <= 3_500.0)
        .map(|f| {
            let (a, b) = ((f - 700.0) / 150.0, (f - 1_200.0) / 200.0);
            1.0 / (1.0 + a * a) + 0.6 / (1.0 + b * b)
        })
        .collect();
    let voiced: Vec<f64> = (0..n)
        .map(|i| {
            let env = (i.min(400).min(n - i) as f64) / 400.0;
            let t = i as f64 / rate;
            env * gains
                .iter()
                .enumerate()
                .map(|(k, g)| g * analysis::sin(2.0 * std::f64::consts::PI * 140.0 * (k + 1) as f64 * t))
                .sum::<f64>()
        })
        .collect();
    let rms = (voiced.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    // 32,768 · 10^(level / 20), by tenths of a dB (no powf)
    let mut want = 32_768.0f64;
    let mut l = level;
    while l < -0.05 {
        want *= 0.988_553_094_656_939_4;
        l += 0.1;
    }
    let mut out = vec![0i16; 4_000];
    out.extend(
        voiced
            .iter()
            .map(|v| (v * want / rms).round().clamp(-32_768.0, 32_767.0) as i16),
    );
    out.extend(std::iter::repeat_n(0, 10_400));
    out
}

/// A normal voice's active speech level: 3GPP TS 26.132's speech test level, −16 dBm0, with a sine's 0 dBm0 3.14 dB
/// under the codec's full load (its §5).
const WORD_DBOV: f64 = -19.1;

/// The trials' spoken word, at a normal voice's level.
fn word() -> Vec<i16> {
    word_at(WORD_DBOV)
}

// ---------------------------------------------------------------------------------------------------------------
// A run

/// How a run is set up.
#[derive(Clone)]
struct Setup {
    dsp: DspSetup,
    timing: DspTiming,
    dma_unfitted: bool,
    mic: Option<Vec<i16>>,
}

impl Setup {
    fn lle(mic: Option<Vec<i16>>) -> Setup {
        Setup {
            dsp: DspSetup::Lle,
            timing: DspTiming::UPP8M,
            dma_unfitted: false,
            mic,
        }
    }
}

/// One speech record (`at`: its take or post step).
#[derive(Clone, Debug)]
struct Rec {
    at: u64,
    dir: Dir,
    msg: u8,
    payload: Vec<u8>,
}

/// A row of `Shadow`'s comparator: the class, and its [predicted, posted, paired, mismatched, out of window, missing,
/// extra, pending predicted, pending posted].
type ClassRow = (String, [u64; 9]);
/// A record of no class: its resource, its message id, how many.
type NoClass = (u8, Option<u8>, u64);

/// What a run recorded.
struct Run {
    stop: RunStop,
    steps: u64,
    dsp_stop: Option<String>,
    speech: Vec<Rec>,
    /// The records of other resources the DSP posted after the first `E8` record: (resource, message id, count).
    others: Vec<(u8, u8, u64)>,
    /// The DSP's earpiece words, frame by frame, with each frame's end step.
    frames: Vec<(u64, [i16; FRAME_WORDS])>,
    codec: UifCodec,
    /// The megacell's DMA's counts: transfers started, ended, words moved, words refused.
    dma: [u64; 4],
    /// `Shadow`'s comparator's table, when the run was one, and the records of no class.
    shadow: Option<(Vec<ClassRow>, Vec<NoClass>)>,
    wall: f64,
}

fn machine(image: &[u8], flow: Flow, s: &Setup) -> Result<Box<Assembled>, Failed> {
    let mut a = Rig {
        mic: s.mic.clone().map(|m| (m, 8_000)),
        timing: Some(s.timing),
        transcript: true,
        ..Rig::of(s.dsp.clone())
    }
    .machine(image)?;
    upp(&mut a).fab_mut().devs_mut().lle_mut().unwrap().dma_unfitted = s.dma_unfitted;
    for (name, at, hold) in keys(flow).0 {
        press(&mut a, name, at, hold)?;
    }
    Ok(a)
}

/// Runs `flow` on `image` as `s` sets it up: frame by frame while the codec interface runs (the earpiece's words kept
/// when `capture`), in chunks otherwise.
fn run(image: &[u8], flow: Flow, s: &Setup, capture: bool) -> Result<Run, Failed> {
    let mut a = machine(image, flow, s)?;
    let budget = keys(flow).1;
    let mut r = runner();
    let t0 = std::time::Instant::now();
    let mut at = 0u64;
    let mut frames = Vec::new();
    let stop = loop {
        let k = codec_of(&mut a);
        let st = if k.on && capture {
            let due = k.due();
            let st = a.machine.run(&mut r, due - 1);
            r.lines.clear();
            let k = codec_of(&mut a);
            let mut w = [0i16; FRAME_WORDS];
            for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
                *x = k.tx[j] as i16;
            }
            if matches!(st, RunStop::Reached) {
                let st = a.machine.run(&mut r, due);
                r.lines.clear();
                frames.push((due, w));
                at = due;
                st
            } else {
                st
            }
        } else {
            at = (at + CHUNK).min(budget);
            let st = a.machine.run(&mut r, at);
            r.lines.clear();
            st
        };
        if !matches!(st, RunStop::Reached) || at >= budget {
            break st;
        }
    };
    let wall = t0.elapsed().as_secs_f64();
    let mut bytes = Vec::new();
    let t = transcript(&mut a, &mut bytes)?;
    let mut speech = Vec::new();
    let mut others: std::collections::BTreeMap<(u8, u8), u64> = std::collections::BTreeMap::new();
    for rec in t.records() {
        let e = rec.as_entry();
        if e.resource() == res::DSP_SPEECH {
            speech.push(Rec {
                at: rec.at,
                dir: rec.dir,
                msg: e.msg_id(),
                payload: rec.bytes.get(PAYLOAD..).unwrap_or_default().to_vec(),
            });
        } else if rec.dir == Dir::D2m
            && !speech.is_empty()
            && !matches!(
                e.resource(),
                0x23 | res::L1_DSP | res::GSM_DSP_CS | res::DSP_AUDIO | res::DSP_MIDI
            )
        {
            *others.entry((e.resource(), e.msg_id())).or_default() += 1;
        }
    }
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let steps = n.fab().ctx().steps;
    let dsp_stop = n.lle().unwrap().last_stop.clone();
    let codec = n.fab().devs().lle().unwrap().codec.clone();
    let dma = {
        let x = &n.fab().devs().lle().unwrap().dma;
        [x.n_started, x.n_done, x.n_words, x.n_refused]
    };
    let shadow = n.fab().devs().dsp().shadow().map(|slot| {
        let c = slot.finished(now);
        let rows = c
            .map()
            .iter()
            .enumerate()
            .filter_map(|(k, cl)| {
                let x = c.counts(k);
                (x.predicted != 0 || x.actual != 0).then(|| {
                    (
                        cl.name.to_owned(),
                        [
                            x.predicted,
                            x.actual,
                            x.paired,
                            x.mismatched,
                            x.out_of_window,
                            x.missing,
                            x.extra,
                            x.pending_predicted,
                            x.pending_actual,
                        ],
                    )
                })
            })
            .collect();
        let extras = c.unknown().iter().map(|(&(r, m), &k)| (r, m, k)).collect();
        (rows, extras)
    });
    Ok(Run {
        stop,
        steps,
        dsp_stop,
        speech,
        others: others.into_iter().map(|((r, m), k)| (r, m, k)).collect(),
        frames,
        codec,
        dma,
        shadow,
        wall,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the dialogue

impl Run {
    fn all(&self, dir: Dir, msg: u8) -> Vec<&Rec> {
        self.speech.iter().filter(|r| r.dir == dir && r.msg == msg).collect()
    }
    fn first(&self, dir: Dir, msg: u8) -> Option<&Rec> {
        self.speech.iter().find(|r| r.dir == dir && r.msg == msg)
    }
    /// The dialogue as `M2d/19 D2m/1A ...`, repeated records counted.
    fn dialogue(&self) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < self.speech.len() {
            let r = &self.speech[i];
            let mut n = 1;
            while i + n < self.speech.len() && self.speech[i + n].msg == r.msg && self.speech[i + n].dir == r.dir {
                n += 1;
            }
            // a short record's payload (a request's words, an answer's cause)
            let short = if r.payload.len() <= 4 && !r.payload.is_empty() {
                format!("[{}]", r.payload.iter().map(|b| format!("{b:02X}")).collect::<String>())
            } else {
                String::new()
            };
            let _ = write!(
                out,
                " {}/{:02X}{short}@{}{}",
                r.dir.name(),
                r.msg,
                r.at,
                if n > 1 { format!("x{n}") } else { String::new() }
            );
            i += n;
        }
        out
    }
    /// The DSP's earpiece words of the frames ending in `(a, b]`.
    fn words(&self, a: u64, b: u64) -> Vec<i16> {
        self.frames
            .iter()
            .filter(|(t, _)| *t > a && *t <= b)
            .flat_map(|(_, w)| w.iter().copied())
            .collect()
    }
}

/// The frames of `E8/1D` records: each record's (number, count, well formed), a SHA-256 prefix over every frame's
/// bytes, and the frame count.
fn frames_of(recs: &[&Rec], header: u8, frame_bytes: usize) -> (Vec<(u16, u16, bool)>, String, u64) {
    let mut h = ngfxe_digest::hash::Sha256::new();
    let mut out = Vec::new();
    let mut frames = 0u64;
    for r in recs {
        let p = &r.payload;
        let ok_len = p.len() == DATA_BYTES;
        let num = u16::from_be_bytes([p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(0)]);
        let count = u16::from_be_bytes([p.get(2).copied().unwrap_or(0), p.get(3).copied().unwrap_or(0)]);
        let mut ok = ok_len && count <= 4;
        for k in 0..usize::from(count.min(4)) {
            let slot = 4 + 36 * k;
            let s = p.get(slot..slot + 36).unwrap_or_default();
            let well = s.len() == 36 && s[0] == 0 && s[1] == header && s[1 + frame_bytes..].iter().all(|&b| b == 0);
            ok &= well;
            if s.len() == 36 {
                h.update(&s[1..=frame_bytes]);
                frames += 1;
            }
        }
        out.push((num, count, ok));
    }
    let d = h.finalize();
    (out, d[..8].iter().map(|b| format!("{b:02x}")).collect(), frames)
}

/// The step of the record, or 0.
fn at(r: Option<&Rec>) -> u64 {
    r.map_or(0, |r| r.at)
}

// ---------------------------------------------------------------------------------------------------------------
// The trials

/// The recorder (`voice-recorder`'s keys: Menu › Media › Voice recorder › Record, ~6 s heard, Stop, Replay last),
/// the microphone hearing a steady 1 kHz tone. It holds the dialogue as the DSP's code answers it; every `E8/1D` well
/// formed: its first word the frames sent before it (the DSP's numbering \[C\]), four slots, each `[00]` and a 5.9
/// kbit/s storage-format frame (`0x14`, 16 bytes: RFC 4867 §5.3), 50 frames a second; and the replay: the DSP's
/// decoder, fed its own encoder's frames, plays 1 kHz into the earpiece's words (Goertzel, within one bin).
fn recorder(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let mut setup = Setup::lle(Some(tone(12.0)));
    if std::env::var("NGFXE_SPEECH_TIMING").is_ok_and(|v| v == "none") {
        setup.timing = DspTiming::NONE;
    }
    let run = run(&image, Flow::Recorder, &setup, true)?;
    let d = Dir::D2m;
    let m = Dir::M2d;
    let open = run.first(m, 0x19);
    let go = run.first(m, 0x1C);
    let end = run.first(m, 0x1E);
    let data = run.all(d, 0x1D);
    let (framed, hash, nframes) = frames_of(&data, 0x14, 16);
    let recorded_ms = (at(end).saturating_sub(at(go))) as f64 / STEPS_A_MS as f64;
    // the replay's sound, from the player's play answer to its end
    let (play, ended) = (at(run.first(d, 0x24)), at(run.first(d, 0x2B)));
    let words = run.words(play + 200 * STEPS_A_MS, ended.saturating_sub(100 * STEPS_A_MS));
    if ngfxe_host::roots::flag("NGFXE_SPEECH_DIAG") {
        let s = analysis::dither_free(&words);
        let rms = (s.iter().map(|v| v * v).sum::<f64>() / s.len().max(1) as f64).sqrt();
        let x = analysis::hann(&s);
        let p: Vec<String> = [150.0, 300.0, 500.0, 1_000.0, 2_000.0]
            .iter()
            .map(|&f| {
                format!(
                    "{f} Hz {:.1} dB",
                    analysis::db(analysis::power_at(&x, analysis::WORD_HZ, f))
                )
            })
            .collect();
        let distinct: std::collections::BTreeSet<Vec<u8>> = data
            .iter()
            .flat_map(|r| (0..4).map(move |k| r.payload[4 + 36 * k + 1..4 + 36 * k + 17].to_vec()))
            .collect();
        say(&format!(
            "diag: the replay's words rms {rms:.1}, {p:?}; the recording's {} distinct frame(s) of {}",
            distinct.len(),
            4 * data.len()
        ));
        if let Some(dir) = std::env::var_os("NGFXE_SPEECH_DUMP") {
            // the replay's earpiece words (the DSP's decoding of the synthetic tone), with each frame's end step
            let mut bytes = Vec::new();
            for (t, w) in run.frames.iter().filter(|(t, _)| *t > play && *t <= ended) {
                bytes.extend_from_slice(&t.to_le_bytes());
                for x in w {
                    bytes.extend_from_slice(&x.to_le_bytes());
                }
            }
            let _ = std::fs::write(PathBuf::from(dir).join(format!("{build}-replay.raw")), bytes);
        }
    }
    let (heard, verdict) = if words.len() >= 40 * 400 {
        let s = analysis::dither_free(&words);
        let comps = analysis::tone_components(&s, &[TONE_HZ]);
        let line = comps
            .matched
            .iter()
            .map(|x| {
                format!(
                    "{:.2} Hz ({:+.3} bin, {:.1} dB)",
                    x.heard,
                    (x.heard - x.asked) / comps.bin,
                    x.rel_db
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        (format!("bin {:.2} Hz: {line}", comps.bin), comps.within_a_bin())
    } else {
        (format!("{} word(s): too few", words.len()), false)
    };
    say(&format!(
        "{build}: the recorder to step {} ({:?}) in {:.0} s of host time; the DSP's stop: {}; the codec interface {} \
         start(s), {} frame(s), the microphone's sound started again {} time(s)\n  the dialogue:{}\n  the frames: {} \
         E8/1D, {nframes} frame(s) of 5.9 kbit/s over {recorded_ms:.0} ms of recording ({:.1} a second), numbered \
         {:?}..{:?}, all well formed: {}; their SHA-256 {hash}\n  the replay's sound, {:.0} ms of it: {heard}\n  the \
         DSP's other records after its first E8: {:?}; the DMA (started, ended, words, refused): {:?}",
        run.steps,
        run.stop,
        run.wall,
        run.dsp_stop.as_deref().unwrap_or("none"),
        run.codec.n_starts,
        run.codec.n_frames,
        run.codec.n_mic_starts,
        run.dialogue(),
        data.len(),
        nframes as f64 * 1_000.0 / recorded_ms.max(1.0),
        framed.first().map(|f| f.0),
        framed.last().map(|f| f.0),
        framed.iter().all(|f| f.2),
        words.len() as f64 / 40.0,
        run.others,
        run.dma,
    ));
    c.eq("no DSP stop", run.dsp_stop.clone(), None)?;
    c.eq(
        "the run reaches its budget",
        format!("{:?}", run.stop),
        "Reached".to_owned(),
    )?;
    c.ok(
        "E8/19 opens the recorder at 5.9 kbit/s ([0001][0005])",
        open.is_some_and(|r| r.payload.get(..4) == Some(&[0, 1, 0, 5][..])),
    )?;
    c.ok("E8/1A answers it", run.first(d, 0x1A).is_some())?;
    c.ok("E8/1C, then the frames", go.is_some() && !data.is_empty())?;
    c.ok(
        "every E8/1D numbered by the frames sent before it (0, 4, 8, ...), four frames of 0x14 in [00][16 bytes][0 \
         ...] slots",
        framed
            .iter()
            .enumerate()
            .all(|(k, f)| usize::from(f.0) == 4 * k && f.1 == 4 && f.2),
    )?;
    c.ok(
        &format!("50 frames a second of recording (+-3 %): {nframes} in {recorded_ms:.0} ms"),
        (nframes as f64 * 20.0 / recorded_ms - 1.0).abs() <= 0.03,
    )?;
    c.ok(
        "E8/1E ends it, E8/1F answers",
        end.is_some() && run.first(d, 0x1F).is_some(),
    )?;
    c.ok(
        "the player: E8/20 -> E8/21, E8/26 -> E8/27, E8/23 -> E8/24, E8/2B",
        run.first(m, 0x20).is_some()
            && run.first(d, 0x21).is_some()
            && !run.all(m, 0x26).is_empty()
            && run.all(d, 0x27).len() >= run.all(m, 0x26).len().saturating_sub(1)
            && play != 0
            && ended != 0,
    )?;
    // the downlink's speech processing bit-reverses its FFT's input through a circular pointer that must move (the
    // delta register's L3-REV-CIRC); without it every element lands on one word pair and the sound is 20 ms-periodic
    c.ok(
        &format!("the replay plays the tone the microphone heard, within one bin of {TONE_HZ} Hz"),
        verdict,
    )
}

/// The control: the recording with the megacell's DMA unfitted (`LleDevs::dma_unfitted`). The speech code's tables
/// never arrive and no frame is sent.
fn control(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let s = Setup {
        dma_unfitted: true,
        ..Setup::lle(Some(tone(12.0)))
    };
    let run = run(&image, Flow::Recorder, &s, false)?;
    say(&format!(
        "{build}: the recorder with the DMA unfitted, to step {} in {:.0} s; the DSP's stop: {}\n  the dialogue:{}",
        run.steps,
        run.wall,
        run.dsp_stop.as_deref().unwrap_or("none"),
        run.dialogue()
    ));
    c.ok("E8/1C taken", run.first(Dir::M2d, 0x1C).is_some())?;
    c.eq("no E8/1D: the tables never arrive", run.all(Dir::D2m, 0x1D).len(), 0)
}

/// A voice tag (`voice-tag`'s keys: Contacts › Add, a name and a number, Options › Add voice tag › Start), with a
/// word said after the listen tone ([`word`]) and without one: the recogniser's dialogue, the word's sound at 12.2
/// kbit/s, then the model in `E8/0B`, or `E8/09` with its cause.
fn voice_tag(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    for said in [true, false] {
        let run = run(&image, Flow::VoiceTag, &Setup::lle(said.then(word)), false)?;
        let (d, m) = (Dir::D2m, Dir::M2d);
        let data = run.all(d, 0x1D);
        let (framed, hash, nframes) = frames_of(&data, 0x3C, 32);
        let model: usize = run.all(d, 0x0B).iter().map(|r| r.payload.len()).sum();
        let info = run.first(d, 0x08).or_else(|| run.first(d, 0x09));
        say(&format!(
            "{build}: a voice tag, {} a word, to step {} in {:.0} s; the DSP's stop: {}; the microphone's sound started \
             again {} time(s)\n  the dialogue:{}\n  the word's sound: {} E8/1D, {nframes} frame(s) of 12.2 kbit/s, well \
             formed: {}, SHA-256 {hash}; E8/0B: {} record(s), {model} byte(s)\n  the answer to E8/07: E8/{:02X} {:?}",
            if said { "with" } else { "without" },
            run.steps,
            run.wall,
            run.dsp_stop.as_deref().unwrap_or("none"),
            run.codec.n_mic_starts,
            run.dialogue(),
            data.len(),
            framed.iter().all(|f| f.2),
            run.all(d, 0x0B).len(),
            info.map_or(0, |r| r.msg),
            info.map(|r| r.payload.clone())
        ));
        c.eq("no DSP stop", run.dsp_stop.clone(), None)?;
        c.ok(
            "E8/01 -> E8/02, E8/04 -> E8/05",
            run.first(m, 0x01).is_some()
                && run.first(d, 0x02).is_some()
                && run.first(m, 0x04).is_some()
                && run.first(d, 0x05).is_some(),
        )?;
        c.ok(
            "the word's sound: E8/19 [0001][000A] -> E8/1A, E8/1C, 12.2 kbit/s frames, E8/2D",
            run.first(m, 0x19)
                .is_some_and(|r| r.payload.get(..4) == Some(&[0, 1, 0, 0x0A][..]))
                && !data.is_empty()
                && framed.iter().all(|f| f.2)
                && run.first(d, 0x2D).is_some(),
        )?;
        if said {
            c.ok(
                "a word heard: E8/07 -> E8/08, the model in E8/0B",
                run.first(d, 0x08).is_some() && model > 0,
            )?;
            c.ok(
                "the tag played back: E8/20 -> E8/21 ... E8/2B",
                run.first(m, 0x20).is_some() && run.first(d, 0x2B).is_some(),
            )?;
        } else {
            c.ok(
                "none heard: E8/07 -> E8/09 with cause 8 (the phone: \"Voice too quiet, try again?\")",
                run.first(d, 0x09).is_some_and(|r| r.payload == [0, 8]) && run.first(d, 0x08).is_none(),
            )?;
        }
    }
    Ok(())
}

/// `--dsp shadow` over the recorder, and over a voice tag then voice dialling (End, the right soft key held, the word
/// said again: `E8/0E` … `E8/15`). It prints the comparator's `E8` classes and holds the fields it compares \[C\].
fn shadow(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    for (flow, mic) in [(Flow::Recorder, tone(12.0)), (Flow::Dial, word())] {
        let s = Setup {
            dsp: DspSetup::Shadow,
            ..Setup::lle(Some(mic))
        };
        let run = run(&image, flow, &s, false)?;
        let (rows, extras) = run.shadow.clone().ok_or_else(|| fail("no comparator"))?;
        let mut t = String::new();
        for (name, v) in &rows {
            let _ = write!(t, "\n    {name}: {v:?}");
        }
        say(&format!(
            "{build}: --dsp shadow, {flow:?}, to step {} in {:.0} s; the DSP's stop: {}\n  the comparator (predicted, \
             posted, paired, mismatched, out of window, missing, extra, pending predicted, pending posted):{t}\n  the \
             records of no class: {extras:?}",
            run.steps,
            run.wall,
            run.dsp_stop.as_deref().unwrap_or("none"),
        ));
        c.eq("no DSP stop", run.dsp_stop.clone(), None)?;
        let e8: Vec<&(String, [u64; 9])> = rows.iter().filter(|r| r.0.starts_with("E8/")).collect();
        c.ok("the comparator paired E8 records", e8.iter().any(|r| r.1[2] > 0))?;
        c.eq(
            "no E8 field the MCU reads with a measured meaning mismatched",
            e8.iter().map(|r| r.1[3]).sum::<u64>(),
            0,
        )?;
        if flow == Flow::Dial {
            // voice dialling's answers predicted and paired
            let paired = |id: &str| e8.iter().any(|r| r.0.starts_with(id) && r.1[2] > 0);
            c.ok(
                "voice dialling: E8/0F, E8/12 and E8/15 paired",
                paired("E8/0F") && paired("E8/12") && paired("E8/15"),
            )?;
        }
    }
    Ok(())
}

/// A voice tag's word at active speech levels from −45 to −3 dBov through the companion's microphone path
/// (`ngfxe_ip_upp::uif::codec::mic_word`: the host's full scale at the DSP's headroom). It prints which the DSP takes
/// (`E8/08`) and refuses (`E8/09`), and holds a normal voice (−19.1 dBov) and a quiet one (−26 dBov, ITU-T P.56's
/// nominal file level) taken. A loud word is refused as a whisper is (reported only).
fn levels(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let mut rows = Vec::new();
    for level in [-45.0, -35.0, -26.0, -22.0, WORD_DBOV, -16.0, -14.0, -12.0, -9.0, -3.0] {
        let w = word_at(level);
        let peak = w.iter().map(|x| i32::from(*x).abs()).max().unwrap_or(0);
        let run = run(&image, Flow::VoiceTag, &Setup::lle(Some(w)), false)?;
        let d = Dir::D2m;
        let answer = run.first(d, 0x08).or_else(|| run.first(d, 0x09));
        let taken = run.first(d, 0x08).is_some();
        say(&format!(
            "{build}: a voice tag, the word at {level:.1} dBov active (peak {peak}), to step {} in {:.0} s; the DSP's stop: {}; the answer to E8/07: E8/{:02X} {:?}",
            run.steps,
            run.wall,
            run.dsp_stop.as_deref().unwrap_or("none"),
            answer.map_or(0, |r| r.msg),
            answer.map(|r| r.payload.clone())
        ));
        rows.push((level, taken, run.dsp_stop.clone()));
    }
    for (level, taken, stop) in rows {
        c.eq(&format!("{level:.1} dBov: no DSP stop"), stop, None)?;
        // the rest only reported: from −11 dBov this word's peaks clip in the host
        if level == -26.0 || level == WORD_DBOV {
            c.ok(&format!("{level:.1} dBov: the word taken (E8/07 -> E8/08)"), taken)?;
        }
    }
    Ok(())
}

/// The recorder under `UPP8M` (LLE mode's timing, with the instruction cache), `DspTiming::NONE` and
/// `UPP8M_UNCACHED`: whether the DSP keeps up \[D, cost-model-dependent\]. Each is reported; `UPP8M` is held to 50
/// frames a second (06.34 under `NONE` sends 48).
fn timing(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let mut rates = Vec::new();
    for (name, t) in [
        ("UPP8M", DspTiming::UPP8M),
        ("NONE", DspTiming::NONE),
        ("UPP8M_UNCACHED", DspTiming::UPP8M_UNCACHED),
    ] {
        let s = Setup {
            timing: t,
            ..Setup::lle(Some(tone(12.0)))
        };
        let run = run(&image, Flow::Recorder, &s, false)?;
        let data = run.all(Dir::D2m, 0x1D);
        let (go, end) = (at(run.first(Dir::M2d, 0x1C)), at(run.first(Dir::M2d, 0x1E)));
        let ms = end.saturating_sub(go) as f64 / STEPS_A_MS as f64;
        let rate = (4 * data.len()) as f64 * 1_000.0 / ms.max(1.0);
        let gaps: Vec<u64> = data.windows(2).map(|w| w[1].at - w[0].at).collect();
        let worst = gaps.iter().max().copied().unwrap_or(0) as f64 / STEPS_A_MS as f64;
        let (framed, _, _) = frames_of(&data, 0x14, 16);
        let numbered = framed.iter().enumerate().all(|(k, f)| usize::from(f.0) == 4 * k);
        say(&format!(
            "{build}: the recorder under {name}: {} E8/1D over {ms:.0} ms of recording, {rate:.1} frame(s) a second \
             (numbered without a gap: {numbered}), the first {:.1} ms after E8/1C, the longest gap between them \
             {worst:.1} ms; the codec interface's frames {}, the DSP wrote in {} ({} short); the DSP's stop: {}; {:.0} s \
             of host time",
            data.len(),
            at(data.first().copied()).saturating_sub(go) as f64 / STEPS_A_MS as f64,
            run.codec.n_frames,
            run.codec.n_played,
            run.codec.n_short,
            run.dsp_stop.as_deref().unwrap_or("none"),
            run.wall
        ));
        rates.push((name, rate, run.dsp_stop.clone()));
    }
    for (name, rate, stop) in rates {
        c.eq(&format!("{name}: no DSP stop"), stop, None)?;
        if name == "UPP8M" {
            c.ok(
                &format!("{name}: the recorder keeps up, 50 frames a second (+-3 %): {rate:.1}"),
                (rate / 50.0 - 1.0).abs() <= 0.03,
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------

type Body = fn(&str, &mut Checks) -> Result<(), Failed>;

fn main() {
    let mut trials = Vec::new();
    let kinds: [(&str, &str, Body, bool); 6] = [
        (
            "recorder",
            "the recorder answered by the DSP's code: the dialogue, the frames of a known tone, the tone replayed",
            recorder,
            false,
        ),
        (
            "control",
            "the control: the megacell's DMA unfitted, no frame of the recording",
            control,
            false,
        ),
        (
            "voice-tag",
            "a voice tag answered by the DSP's recogniser, a word said and none",
            voice_tag,
            true,
        ),
        (
            "shadow",
            "Shadow over the recorder, and a voice tag with voice dialling: the E8 classes",
            shadow,
            true,
        ),
        (
            "timing",
            "the recorder under UPP8M and the no-wait timing: does the DSP keep up",
            timing,
            true,
        ),
        (
            "levels",
            "a voice tag's word from a whisper to full scale: which the DSP takes",
            levels,
            true,
        ),
    ];
    for build in builds() {
        for &(kind, what, body, ignored) in &kinds {
            let name = format!("lle_speech {kind} {build}: {what}");
            trials.push(trial::on_die(&name, build, ignored, move |c| body(build, c)));
        }
    }
    trial::run_within_jobs(trials);
}
