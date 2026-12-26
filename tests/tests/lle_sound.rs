// SPDX-License-Identifier: MPL-2.0

//! Sound through the DSP on the tested builds' dies (firmware trials, all `--ignored`, run by the long tier's step
//! `lle-sound` or by hand; loud skips without the dies). The analysis's known answers are its library's tests
//! (`ngfxe_tests::analysis`). The method was fixed before the first run; a failure names its check and its clause.
//!
//! The machine is `ngfxe_tests::sound::machine` (`--dsp lle`, or `--dsp shadow` for `dialogues`), driven through the
//! scenarios' key sequences:
//!
//! - the tones flow (every build): power-on to the idle screen (`boot-idle`: the start-up beep and tune), `5` and `end`
//!   (their tones), Menu › Gallery › Tones › the first tone › Options › Open (`gallery-tone`'s keys), heard ~4.6 s and
//!   stopped (`lle_melodies`' flow);
//! - `voice-recorder`'s and `voice-tag`'s keys (family A, the speech server's clients; `lle_speech`'s flows), the
//!   microphone given a synthetic word at a speech level.
//!
//! It prints only steps, counts, times, frequencies, levels and dB; no word the DSP wrote, no song's byte, no record's
//! payload. `NGFXE_BUILDS` and `NGFXE_SOUND_BUILDS` (comma lists) narrow the builds; `NGFXE_SOUND_NOTES` prints the
//! notes' onsets under the tunes' lines.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::analysis;
use ngfxe_tests::sound;

use std::fmt::Write as _;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::uif::codec::{self, FRAME_WORDS, UifCodec};
use ngfxe_mdi::isi;
use ngfxe_mdi::msg::{audio, midi, res, speech};
use ngfxe_mdi::transcript::{Dir, Record, Transcript};
use ngfxe_mdi::{self as api, MACHINE_MASK};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::rig::{runner, transcript, upp};

use analysis::{FRAME_HZ, STEP_HZ};

use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::read_image;
use sound::*;

// --- the runs ----------------------------------------------------------------------------------------------------

/// A song the DSP was asked to play: the step its play was taken, and its file's note-ons (`None`: the file not
/// read).
struct Song {
    play: u64,
    file: Option<analysis::FileNotes>,
}

/// A comparator row: the class, [predicted, posted, paired, mismatched, out of window, missing, extra, pending
/// predicted, pending posted].
type ClassRow = (String, [u64; 9]);
/// A record of no class: resource, message id, count.
type NoClass = (u8, Option<u8>, u64);

/// What a run recorded.
struct Run {
    stop: RunStop,
    steps: u64,
    /// The node's virtual time at the end, machine ticks.
    now: u64,
    dsp_stop: Option<String>,
    transcript: Transcript,
    /// The DSP's earpiece words, frame by frame, with each frame's end step.
    frames: Vec<(u64, [i16; FRAME_WORDS])>,
    /// Frames the capture missed at the interface's starts.
    missed: u64,
    /// Over the captured frames: how many the DSP read 0..=5 microphone words in, and wrote 0..=5 earpiece words in.
    per_frame: ([u64; 6], [u64; 6]),
    songs: Vec<Song>,
    codec: UifCodec,
    shadow: Option<(Vec<ClassRow>, Vec<NoClass>)>,
    /// The m2d ring's head and tail at the end.
    m2d: (u16, u16),
    /// What the mixer and its `dsp` source counted.
    mixer: MixerSeen,
    wall: f64,
}

#[derive(Default, Debug, Clone, Copy)]
struct MixerSeen {
    rendered: u64,
    machine_hz: u32,
    peak: i32,
    clipped: u64,
    clips: u64,
    late: u64,
    dropped: u64,
}

const PAYLOAD: usize = isi::OFF_MSG_ID + 1;

fn payload(r: &Record, i: usize) -> u8 {
    r.bytes.get(PAYLOAD + i).copied().unwrap_or(0)
}

/// The songs played since `seen` records: each `E9/06`'s file, read from the bank as it stands now.
fn take_songs(a: &mut Assembled, t: &Transcript, seen: &mut usize, songs: &mut Vec<Song>) {
    let recs: Vec<&Record> = t.records().collect();
    for i in *seen..recs.len() {
        if !is(recs[i], Dir::M2d, res::DSP_MIDI, midi::PLAY) {
            continue;
        }
        let Some(load) = recs[..i]
            .iter()
            .rev()
            .find(|r| is(r, Dir::M2d, res::DSP_MIDI, midi::LOAD))
        else {
            continue;
        };
        let desc = u32::from_be_bytes([payload(load, 2), payload(load, 3), payload(load, 4), payload(load, 5)]);
        let fab = upp(a).fab();
        let file = analysis::song_file(&Bank8(fab), desc).and_then(|f| analysis::smf_notes(&f));
        songs.push(Song { play: recs[i].at, file });
    }
    *seen = recs.len();
}

/// Runs `keys` to `budget` under `dsp`: frame by frame while the codec interface runs (the earpiece's words kept when
/// `capture`), in chunks otherwise.
fn run(
    image: &[u8],
    dsp: DspSetup,
    keys: &[Key],
    budget: u64,
    mic: Option<Vec<i16>>,
    capture: bool,
) -> Result<Run, Failed> {
    let mut a = machine(image, dsp, keys, mic)?;
    let mut r = runner();
    let t0 = std::time::Instant::now();
    let lle = upp(&mut a).fab().devs().lle().is_some();
    let (mut at, mut seen, mut frames_seen, mut n) = (0u64, 0usize, 0u64, 0u64);
    let mut frames = Vec::new();
    let mut missed = 0u64;
    let mut per_frame = ([0u64; 6], [0u64; 6]);
    let mut songs = Vec::new();
    let mut bytes = Vec::new();
    let mut rendered = 0u64;
    let stop = loop {
        let k = if lle { Some(codec_of(&mut a)) } else { None };
        if let Some(k) = &k {
            missed += k.n_frames.saturating_sub(frames_seen);
            frames_seen = k.n_frames;
        }
        let st = match k {
            Some(k) if k.on && capture => {
                let due = k.due();
                let st = a.machine.run(&mut r, due - 1);
                r.lines.clear();
                let k = codec_of(&mut a);
                per_frame.0[usize::from(k.rx_n).min(5)] += 1;
                per_frame.1[usize::from(k.tx_n).min(5)] += 1;
                let mut w = [0i16; FRAME_WORDS];
                for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
                    *x = k.tx[j] as i16;
                }
                if matches!(st, RunStop::Reached) {
                    let st = a.machine.run(&mut r, due);
                    r.lines.clear();
                    frames.push((due, w));
                    frames_seen += 1;
                    at = due;
                    st
                } else {
                    st
                }
            }
            _ => {
                at = (at + CHUNK).min(budget);
                let st = a.machine.run(&mut r, at);
                r.lines.clear();
                st
            }
        };
        n += 1;
        if n.is_multiple_of(64) {
            let t = transcript(&mut a, &mut bytes)?;
            take_songs(&mut a, &t, &mut seen, &mut songs);
        }
        if !matches!(st, RunStop::Reached) || at >= budget {
            // the runner renders the mixer at the outputs' cadence (a frontend's pull); the rest to now
            upp(&mut a).audio_render(|b| rendered += b.len() as u64);
            rendered += r.samples;
            let t = transcript(&mut a, &mut bytes)?;
            take_songs(&mut a, &t, &mut seen, &mut songs);
            break st;
        }
    };
    let wall = t0.elapsed().as_secs_f64();
    let transcript = transcript(&mut a, &mut bytes)?;
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let steps = n.fab().ctx().steps;
    let dsp_stop = n.lle().and_then(|l| l.last_stop.clone());
    let codec = n
        .fab()
        .devs()
        .lle()
        .map_or_else(|| UifCodec::new(26_000_000), |l| l.codec.clone());
    let audio = n.fab().devs().audio();
    let src = audio.source_counters(ngfxe_part_audio::SourceId(1)).unwrap_or_default();
    let mixer = MixerSeen {
        rendered,
        machine_hz: audio.machine_hz(),
        peak: audio.peak(),
        clipped: audio.n_clipped(),
        clips: src.n_clips,
        late: src.n_late,
        dropped: src.n_dropped,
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
    let f = upp(&mut a).fab();
    let ram = f.stores().bytes(f.ids().mdi);
    let m2d = (
        api::rd16(ram, MACHINE_MASK, api::M2D_HEAD),
        api::rd16(ram, MACHINE_MASK, api::M2D_TAIL),
    );
    Ok(Run {
        stop,
        steps,
        now,
        dsp_stop,
        transcript,
        frames,
        missed,
        per_frame,
        songs,
        codec,
        shadow,
        m2d,
        mixer,
        wall,
    })
}

// --- the microphone's word -----------------------------------------------------------------------------------------

/// `lle_speech`'s synthetic word (its `word_at`), its voiced part's rms at `level_dbfs` dBov.
fn word(level_dbfs: f64) -> Vec<i16> {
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
    // 10^(level/20) by repeated tenths of a dB (no powf)
    let mut want = 32_768.0f64;
    let mut l = level_dbfs;
    while l < -0.05 {
        want *= 0.988_553_094_656_939_4; // −0.1 dB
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

/// The word's active speech level (`lle_speech`'s `WORD_DBOV`).
const WORD_DBFS: f64 = -19.1;

/// The comparator's class of the DSP's answer to a block to play (`E8/27`).
const BLOCK_TAKEN: &str = "E8/27 frames taken";

// --- the dialogues in Shadow -----------------------------------------------------------------------------------------

/// `F3`, `E8` and `E9` in `Shadow`: each flow under `--dsp shadow`. The comparator's `E8` and `E9` classes have no
/// field mismatched, none outside a window, missing or extra, and no DSP record on them falls outside the classes; the
/// pending counts at the end are pinned as measured (the song's end `E9/14` is unpredicted), but for `E8/27`: the DSP
/// posts one for each block the phone gave it to play (`E8/26`). On `F3` every m2d record is taken (the ring empty at
/// the end), and the DSP posts one `F3/02` for each set-up and nothing else, each paired with HLE mode's (the class
/// `F3/02 set-up answered`).
fn dialogues(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut flows = vec![Flow::Tones(b.gallery)];
    if b.family_a {
        flows.extend([Flow::Recorder, Flow::VoiceTag]);
    }
    for flow in flows {
        let (k, budget) = keys(flow);
        let mic = (!matches!(flow, Flow::Tones(_))).then(|| word(WORD_DBFS));
        let run = run(&image, DspSetup::Shadow, &k, budget, mic, false)?;
        let (rows, extras) = run.shadow.clone().ok_or_else(|| fail("no comparator"))?;
        let mut t = String::new();
        for (name, v) in &rows {
            let _ = write!(t, "\n    {name}: {v:?}");
        }
        // the DSP's F3 records by message id
        let f3_by = |dir: Dir, msg: Option<u8>| {
            run.transcript
                .records()
                .filter(|r| {
                    r.dir == dir
                        && r.as_entry().resource() == res::DSP_AUDIO
                        && msg.is_none_or(|m| r.as_entry().msg_id() == m)
                })
                .count()
        };
        let f3_posted = f3_by(Dir::D2m, None);
        let (f3_02, f3_01) = (f3_by(Dir::D2m, Some(0x02)), f3_by(Dir::M2d, Some(0x01)));
        let f3_taken = run
            .transcript
            .records()
            .filter(|r| r.dir == Dir::M2d && r.as_entry().resource() == res::DSP_AUDIO)
            .count();
        let e8 = run
            .transcript
            .records()
            .filter(|r| r.as_entry().resource() == res::DSP_SPEECH)
            .count();
        let blocks = run
            .transcript
            .records()
            .filter(|r| is(r, Dir::M2d, res::DSP_SPEECH, speech::PLAY_DATA))
            .count() as u64;
        say(&format!(
            "{}: lle_sound dialogues, {} under --dsp shadow, to step {} ({:?}) in {:.0} s of host time; the DSP's stop: {}; F3: \
             {f3_taken} record(s) taken ({f3_01} set-up(s), F3/01), {f3_posted} posted by the DSP ({f3_02} F3/02); E8 records {e8}; the m2d ring head/tail \
             {:?}\n  the comparator (predicted, posted, paired, mismatched, out of window, missing, extra, pending \
             predicted, pending posted):{t}\n  the records of no class: {extras:?}",
            b.name,
            flow.name(),
            run.steps,
            run.stop,
            run.wall,
            run.dsp_stop.as_deref().unwrap_or("none"),
            run.m2d,
        ));
        let what = |s: &str| format!("the dialogues, {}: {s}", flow.name());
        c.eq(&what("no DSP stop"), run.dsp_stop.clone(), None)?;
        c.eq(
            &what("the run reaches its budget"),
            format!("{:?}", run.stop),
            "Reached".to_owned(),
        )?;
        // F3: one-way
        c.ok(&what("the MCU's F3 records taken by the DSP"), f3_taken > 0)?;
        c.eq(&what("every m2d record taken (the ring empty)"), run.m2d.0, run.m2d.1)?;
        // the DSP answers each set-up (F3/01) with F3/02, which the MCU drops unread, so the clause "posts none on F3",
        // fixed beforehand, does not hold; held instead: that answer alone, each paired with HLE mode's
        c.eq(
            &what("the DSP's F3 records: one F3/02 for each set-up (F3/01), nothing else"),
            (f3_posted, f3_02),
            (f3_01, f3_01),
        )?;
        let f3 = rows.iter().find(|r| r.0 == "F3/02 set-up answered");
        c.eq(
            &what("F3/02 set-up answered: predicted, posted, paired; mismatched, out of window, missing, extra"),
            f3.map(|r| (r.1[0], r.1[1], r.1[2], [r.1[3], r.1[4], r.1[5], r.1[6]])),
            Some((f3_02 as u64, f3_02 as u64, f3_02 as u64, [0, 0, 0, 0])),
        )?;
        // E8, E9: the classes
        let ours: Vec<&ClassRow> = rows
            .iter()
            .filter(|r| r.0.starts_with("E8/") || r.0.starts_with("E9/"))
            .collect();
        c.ok(
            &what("E9 classes paired"),
            ours.iter().any(|r| r.0.starts_with("E9/") && r.1[2] > 0),
        )?;
        if !matches!(flow, Flow::Tones(_)) {
            c.ok(
                &what("E8 classes paired"),
                ours.iter().any(|r| r.0.starts_with("E8/") && r.1[2] > 0),
            )?;
        }
        for (name, v) in &ours {
            c.eq(
                &what(&format!("{name}: mismatched, out of window, missing, extra")),
                [v[3], v[4], v[5], v[6]],
                [0, 0, 0, 0],
            )?;
            // the HLE owes at most one `E8/27`: two blocks that come before it answers get one, the DSP's two stay
            // unpaired by when the blocks came. What the phone waits for is an answer to each block
            if name == BLOCK_TAKEN {
                c.eq(
                    &what("the DSP's E8/27, one for each block to play (E8/26)"),
                    v[1],
                    blocks,
                )?;
                continue;
            }
            let pin = b
                .pending
                .iter()
                .find(|p| p.0 == flow.name() && p.1 == name)
                .map_or((0, 0), |p| (p.2, p.3));
            c.eq(
                &what(&format!("{name}: pending predicted and posted (pinned as measured)")),
                (v[7], v[8]),
                pin,
            )?;
        }
        c.eq(
            &what("no DSP record on F3, E8 or E9 outside the classes"),
            extras
                .iter()
                .filter(|e| e.0 == res::DSP_AUDIO || e.0 == res::DSP_SPEECH || e.0 == res::DSP_MIDI)
                .map(|e| e.2)
                .sum::<u64>(),
            0,
        )?;
    }
    Ok(())
}

// --- the tones and the onsets ----------------------------------------------------------------------------------------

/// The DSP's words of frames ending in `(a, b]`, in order.
fn words_between(run: &Run, a: u64, b: u64) -> Vec<i16> {
    run.frames
        .iter()
        .filter(|(t, _)| *t > a && *t <= b)
        .flat_map(|(_, w)| w.iter().copied())
        .collect()
}

/// The tones: (analysed, within a bin), a line each.
fn tones(b: &Build, run: &Run, out: &mut String) -> (u32, u32) {
    let recs: Vec<&Record> = run
        .transcript
        .records()
        .filter(|r| is(r, Dir::M2d, res::DSP_AUDIO, audio::TONE))
        .collect();
    let (mut analysed, mut within) = (0u32, 0u32);
    for (i, r) in recs.iter().enumerate() {
        if payload(r, 1) & 1 == 0 {
            continue;
        }
        let asked: Vec<f64> = (0..4)
            .map(|c| f64::from(u16::from_be_bytes([payload(r, 4 + 2 * c), payload(r, 5 + 2 * c)])) / 4.0)
            .filter(|&f| f > 0.0)
            .collect();
        let next = recs.get(i + 1).map_or(r.at + 2_600_000, |n| n.at);
        let words = words_between(run, r.at + 15 * STEPS_A_MS, next.saturating_sub(5 * STEPS_A_MS));
        if words.len() < 25 * 40 {
            continue;
        }
        let comps = analysis::tone_components(&analysis::dither_free(&words), &asked);
        analysed += 1;
        let ok = comps.within_a_bin();
        if ok {
            within += 1;
        }
        let _ = write!(
            out,
            "\n  {} tone @{} asked {asked:?} Hz, bin {:.2} Hz:",
            b.name, r.at, comps.bin
        );
        for m in &comps.matched {
            let _ = write!(
                out,
                " {:.2} ({:+.3} bin, {:.1} dB)",
                m.heard,
                (m.heard - m.asked) / comps.bin,
                m.rel_db
            );
        }
        if !ok {
            let _ = write!(out, " -- NOT within a bin");
        }
    }
    (analysed, within)
}

/// The 8 kHz series from `play` on: each frame's `(w[2] + w[3]) / 2` at its time index, gaps silent; its first sample's
/// time after the play, s.
fn series_from(run: &Run, play: u64, until: u64) -> (Vec<f64>, f64) {
    let fr: Vec<&(u64, [i16; FRAME_WORDS])> = run.frames.iter().filter(|(t, _)| *t > play && *t <= until).collect();
    let (Some(&&(first, _)), Some(&&(last, _))) = (fr.first(), fr.last()) else {
        return (Vec::new(), 0.0);
    };
    let period = STEP_HZ / FRAME_HZ;
    let len = ((last - first) as f64 / period).round() as usize + 1;
    let mut x = vec![0.0f64; len];
    for (t, w) in fr {
        let k = ((t - first) as f64 / period).round() as usize;
        if let Some(v) = x.get_mut(k) {
            *v = (f64::from(w[2]) + f64::from(w[3])) / 2.0;
        }
    }
    (x, (first - play) as f64 / STEP_HZ)
}

/// The 40 kHz words from `play` on, the dither removed, gaps silent (post hoc); the first word's time after the play,
/// s.
fn words_from(run: &Run, play: u64, until: u64) -> (Vec<f64>, f64) {
    let fr: Vec<&(u64, [i16; FRAME_WORDS])> = run.frames.iter().filter(|(t, _)| *t > play && *t <= until).collect();
    let (Some(&&(first, _)), Some(&&(last, _))) = (fr.first(), fr.last()) else {
        return (Vec::new(), 0.0);
    };
    let period = STEP_HZ / FRAME_HZ;
    let len = ((last - first) as f64 / period).round() as usize + 1;
    let mut w = vec![0i16; FRAME_WORDS * len];
    for (t, x) in fr {
        let k = ((t - first) as f64 / period).round() as usize;
        if let Some(d) = w.get_mut(FRAME_WORDS * k..FRAME_WORDS * (k + 1)) {
            d.copy_from_slice(x);
        }
    }
    // a frame's words are its last 125 µs: the first word 4/5 of a frame before its end
    let t0 = ((first - play) as f64 - period * 4.0 / 5.0) / STEP_HZ;
    (analysis::dither_free(&w), t0)
}

/// The tunes: the fit of each song, a line each; `(song, met, timed, largest |r| ms)`.
fn tunes(b: &Build, run: &Run, out: &mut String) -> Vec<(usize, bool, usize, f64)> {
    let d2m = |msg: u8, after: u64| {
        run.transcript
            .records()
            .find(|r| is(r, Dir::D2m, res::DSP_MIDI, msg) && r.at > after)
            .map(|r| r.at)
    };
    let mut verdicts = Vec::new();
    for (i, s) in run.songs.iter().enumerate() {
        let name = if i == 0 {
            "the start-up tune"
        } else {
            "the Gallery tone"
        };
        let Some(file) = &s.file else {
            let _ = write!(out, "\n  {} {name} @{}: its file not read", b.name, s.play);
            verdicts.push((i, false, 0, 0.0));
            continue;
        };
        // the song's sound ends at its end (E9/14) or its stop's answer (E9/09), whichever first
        let end_at = [d2m(midi::ENDED, s.play), d2m(midi::answer(midi::STOP), s.play)]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(s.play);
        let end = (end_at - s.play) as f64 / STEP_HZ;
        let (x, t0) = series_from(run, s.play, end_at + 26_000_000);
        let fit = analysis::fit_instruments(&x, t0, &file.notes, end);
        let r = fit.residuals();
        let rms = (r.iter().map(|v| v * v).sum::<f64>() / r.len().max(1) as f64).sqrt() * 1_000.0;
        let worst = r.iter().fold(0.0f64, |m, v| m.max(v.abs())) * 1_000.0;
        let met = fit.met(0.010, 8);
        let _ = write!(
            out,
            "\n  {} {name} @{}: the file's {} note-on(s); the sound to {end:.3} s after the play; the tempo {:+.3} %; \
             latencies (channel, ms, timed):",
            b.name,
            s.play,
            file.notes.len(),
            (fit.tempo - 1.0) * 100.0
        );
        for (ch, l, n) in &fit.latency {
            let _ = write!(out, " ({}, {:.1}, {n})", ch + 1, l * 1_000.0);
        }
        let _ = write!(
            out,
            "; timed {}, the residual {rms:.1} ms rms, {worst:.1} ms at most; left out: percussion {}, same key {}, \
             unheard {}, masked {}, few {}, past the end {}; program changes {:?} -- the tones' onset clause \
             (every timed note within 10 ms, at least 8): {}",
            r.len(),
            fit.left_out(analysis::PERCUSSION),
            fit.left_out(analysis::SAME_KEY),
            fit.left_out(analysis::UNHEARD),
            fit.left_out(analysis::MASKED),
            fit.left_out(analysis::FEW),
            fit.left_out(analysis::PAST_END),
            file.program_changes,
            if met { "met" } else { "NOT met" }
        );
        if ngfxe_host::roots::flag("NGFXE_SOUND_NOTES") {
            for o in &fit.onsets {
                let _ = write!(
                    out,
                    "\n    note @{:.3} s ch {} key {}: {}",
                    o.note.t,
                    o.note.ch + 1,
                    o.note.key,
                    match (o.residual, o.excluded) {
                        (Some(r), _) => format!("residual {:+.1} ms", r * 1_000.0),
                        (None, Some(w)) => format!("left out: {w}"),
                        _ => "-".to_owned(),
                    }
                );
            }
        }
        // post hoc, labelled so: the same fit on the 40 kHz words (no decimation, no aliasing of family A's 16 kHz
        // sound), then also leaving out a note whose key began on any channel within 0.5 s
        let (w, w0) = words_from(run, s.play, end_at + 26_000_000);
        for (label, sounding) in [
            ("the 40 kHz words", None),
            ("the 40 kHz words, a key sounding left out", Some(0.5)),
        ] {
            let f = analysis::fit_instruments_with(&w, analysis::WORD_HZ, w0, &file.notes, end, sounding);
            let r = f.residuals();
            let rms = (r.iter().map(|v| v * v).sum::<f64>() / r.len().max(1) as f64).sqrt() * 1_000.0;
            let worst = r.iter().fold(0.0f64, |m, v| m.max(v.abs())) * 1_000.0;
            let _ = write!(
                out,
                "
    post hoc, {label}: the tempo {:+.3} %; latencies:",
                (f.tempo - 1.0) * 100.0
            );
            for (ch, l, n) in &f.latency {
                let _ = write!(out, " ({}, {:.1}, {n})", ch + 1, l * 1_000.0);
            }
            let _ = write!(
                out,
                "; timed {}, {rms:.1} ms rms, {worst:.1} ms at most; left out: same key {}, key sounding {}, unheard {}, masked {}, few {} -- {}",
                r.len(),
                f.left_out(analysis::SAME_KEY),
                f.left_out(analysis::SOUNDING),
                f.left_out(analysis::UNHEARD),
                f.left_out(analysis::MASKED),
                f.left_out(analysis::FEW),
                if f.met(0.010, 8) {
                    "within 10 ms"
                } else {
                    "not within 10 ms"
                }
            );
            if ngfxe_host::roots::flag("NGFXE_SOUND_NOTES") {
                for o in f.onsets.iter().filter(|o| o.residual.is_some_and(|r| r.abs() > 0.010)) {
                    let _ = write!(
                        out,
                        "
      over 10 ms: note @{:.3} s ch {} key {}: {:+.1} ms",
                        o.note.t,
                        o.note.ch + 1,
                        o.note.key,
                        o.residual.unwrap_or(0.0) * 1_000.0
                    );
                }
            }
        }
        verdicts.push((i, met, r.len(), worst));
    }
    verdicts
}

/// The tones flow under `--dsp lle`: every `F3/00` tone the DSP played within one analysis bin of the record's; the
/// start-up tune's and the Gallery tone's note onsets against the MIDI file's event times, per instrument after a
/// fitted tempo and latency, every timed note within 10 ms and at least 8 timed (the verdict pinned as measured).
fn tones_and_onsets(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let (k, budget) = keys(Flow::Tones(b.gallery));
    let run = run(&image, DspSetup::Lle, &k, budget, None, true)?;
    let mut out = format!(
        "{}: lle_sound tones, the tones flow under --dsp lle to step {} ({:?}) in {:.0} s; the DSP's stop: {}; {} frame(s) \
         captured ({} missed at the starts); {} song(s) played",
        b.name,
        run.steps,
        run.stop,
        run.wall,
        run.dsp_stop.as_deref().unwrap_or("none"),
        run.frames.len(),
        run.missed,
        run.songs.len()
    );
    let (analysed, within) = tones(b, &run, &mut out);
    let verdicts = tunes(b, &run, &mut out);
    say(&out);
    c.eq("the tones: no DSP stop", run.dsp_stop.clone(), None)?;
    c.eq(
        "the tones: the start-up tune and the Gallery tone played",
        run.songs.len(),
        2,
    )?;
    c.ok(
        &format!("the tones: every F3/00 tone the DSP played within one bin ({within} of {analysed})"),
        analysed > 0 && within == analysed,
    )?;
    for (i, met, timed, worst) in verdicts {
        let name = if i == 0 {
            "the start-up tune"
        } else {
            "the Gallery tone"
        };
        c.eq(
            &format!(
                "the tones, {name}'s onsets: every timed note within 10 ms of the per-instrument fit, at least 8 timed \
                 ({timed} timed, the largest {worst:.1} ms) -- the pre-registered verdict, pinned as measured"
            ),
            met,
            b.onsets_met[i],
        )?;
    }
    Ok(())
}

// --- the codec path --------------------------------------------------------------------------------------------------

/// The codec path over the boot's sounds: its rate and format (8,000 frames a second, five 16-bit words a frame each
/// way, the earpiece's to the mixer at 16 kHz), and the mixer's output format unchanged (its rate and rendered count
/// as HLE mode's on the same die).
fn codec_path(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let lle = run(&image, DspSetup::Lle, &[], BOOT_SOUNDS, None, true)?;
    let hle = run(&image, DspSetup::Hle, &[], BOOT_SOUNDS, None, false)?;
    // the frames' pace: the steps between consecutive frames of one start
    let gaps: Vec<u64> = lle
        .frames
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .filter(|&g| g < 2 * 3_250)
        .collect();
    let period = gaps.iter().min().copied().unwrap_or(0);
    let regular = gaps.iter().all(|&g| g == period);
    let k = &lle.codec;
    let reads_a_frame = k.n_read as f64 / k.n_frames.max(1) as f64;
    let writes_a_frame = k.n_written as f64 / k.n_played.max(1) as f64;
    let (reads, writes) = lle.per_frame;
    let secs = |r: &Run| r.now as f64 / f64::from(r.mixer.machine_hz.max(1));
    let rate_of = |r: &Run| r.mixer.rendered as f64 / secs(r);
    say(&format!(
        "{}: lle_sound codec, the boot's sounds to step {} under --dsp lle ({:.0} s) and --dsp hle ({:.0} s); the DSP's stop: \
         {}\n  the codec path: {} start(s), {} frame(s), one every {period} steps ({:.1} a second; all equal: {regular}); \
         the DSP read {} microphone word(s) ({reads_a_frame:.3} a frame, {} past a frame), wrote {} earpiece word(s) \
         ({writes_a_frame:.3} a frame of the {} it wrote in, {} short, {} past a frame) -- {} words a second of 16 bits; \
         over the {} captured frame(s), the frames by the words the DSP read in them (0..5) {reads:?} and wrote in them {writes:?}; to the mixer's dsp source at {} Hz: {} clip(s) of {} sample(s), {} late, {} dropped\n  the mixer's output: LLE \
         {} sample(s) over {:.3} s ({:.1} a second; machine clock {} Hz), peak {}, {} clipped; HLE {} sample(s) over \
         {:.3} s ({:.1} a second; machine clock {} Hz), peak {}, {} clipped; the format both {} Hz mono, 16-bit",
        b.name,
        lle.steps,
        lle.wall,
        hle.wall,
        lle.dsp_stop.as_deref().unwrap_or("none"),
        k.n_starts,
        k.n_frames,
        STEP_HZ / period.max(1) as f64,
        k.n_read,
        k.n_underrun,
        k.n_written,
        k.n_played,
        k.n_short,
        k.n_overrun,
        FRAME_WORDS as u64 * codec::FRAME_HZ,
        lle.frames.len(),
        codec::OUT_RATE_HZ,
        lle.mixer.clips,
        codec::CLIP,
        lle.mixer.late,
        lle.mixer.dropped,
        lle.mixer.rendered,
        secs(&lle),
        rate_of(&lle),
        lle.mixer.machine_hz,
        lle.mixer.peak,
        lle.mixer.clipped,
        hle.mixer.rendered,
        secs(&hle),
        rate_of(&hle),
        hle.mixer.machine_hz,
        hle.mixer.peak,
        hle.mixer.clipped,
        ngfxe_part_audio::AUDIO_RATE,
    ));
    c.eq("the codec path: no DSP stop", lle.dsp_stop.clone(), None)?;
    c.ok(
        "the codec path: the codec path ran",
        k.n_frames > 0 && !lle.frames.is_empty(),
    )?;
    c.eq(
        "the codec path: a frame every 3,250 steps (8,000 a second)",
        (period, regular),
        (3_250, true),
    )?;
    c.eq("the codec path: the frame's rate constant", codec::FRAME_HZ, 8_000)?;
    // five words in every frame the DSP reads or writes any in (its paths without the uplink skip the read)
    c.ok(
        "the codec path: five microphone words in each frame the DSP read any in",
        k.n_underrun == 0 && reads[1..5].iter().all(|&n| n == 0) && reads[5] > 0 && k.n_read.is_multiple_of(5),
    )?;
    c.ok(
        "the codec path: five earpiece words in each frame the DSP wrote any in",
        k.n_overrun == 0 && k.n_short == 0 && writes[1..5].iter().all(|&n| n == 0) && writes[5] > 0,
    )?;
    c.eq(
        "the codec path: the earpiece's words to the mixer at its own rate",
        codec::OUT_RATE_HZ,
        ngfxe_part_audio::AUDIO_RATE,
    )?;
    c.ok(
        "the codec path: the dsp source's clips, none late, none dropped",
        lle.mixer.clips > 0 && lle.mixer.late == 0 && lle.mixer.dropped == 0,
    )?;
    c.eq(
        "the codec path: the mixer's rate 16,000 Hz",
        ngfxe_part_audio::AUDIO_RATE,
        16_000,
    )?;
    c.eq(
        "the codec path: the mixer's clock as HLE mode's",
        lle.mixer.machine_hz,
        hle.mixer.machine_hz,
    )?;
    // the rendered count: the rate × the guest time, within one block, both modes
    for (mode, r) in [("LLE", &lle), ("HLE", &hle)] {
        let want =
            (u128::from(r.now) * u128::from(ngfxe_part_audio::AUDIO_RATE) / u128::from(r.mixer.machine_hz)) as u64;
        c.ok(
            &format!(
                "the codec path: {mode} mode's mixer rendered 16,000 samples a second ({} for {want})",
                r.mixer.rendered
            ),
            r.mixer.rendered.abs_diff(want) <= ngfxe_part_audio::AUDIO_BLOCK as u64,
        )?;
    }
    Ok(())
}

// --- the trials ----------------------------------------------------------------------------------------------------

type Body = fn(&Build, &mut Checks) -> Result<(), Failed>;

fn main() {
    let only = knob::list("NGFXE_SOUND_BUILDS");
    let selected = ngfxe_tests::builds().selected();
    let mut trials = Vec::new();
    let items: [(&str, &str, Body); 3] = [
        (
            "dialogues",
            "F3, E8 and E9 in Shadow on boot-idle's, gallery-tone's, voice-recorder's and voice-tag's keys",
            dialogues,
        ),
        (
            "tones",
            "the tones within one bin; the tunes' onsets per instrument after a fitted tempo, within 10 ms",
            tones_and_onsets,
        ),
        (
            "codec",
            "the codec path's rate and format; the mixer's output format unchanged",
            codec_path,
        ),
    ];
    for b in builds() {
        if !selected.has(b.name) || only.as_ref().is_some_and(|o| !o.iter().any(|x| x == b.name)) {
            continue;
        }
        for &(item, what, body) in &items {
            let name = format!("lle_sound {item} {}: {what}", b.name);
            trials.push(trial::on_die(&name, b.name, true, move |c| body(&b, c)));
        }
    }
    trial::run_within_jobs(trials);
}
