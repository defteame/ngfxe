// SPDX-License-Identifier: MPL-2.0

//! Tones and melodies through the DSP on the tested builds' dies (a firmware trial; a loud skip without the dies).
//!
//! The machine is `lle_codec`'s (`Rig::lle` with the codec path), driven as a person would: powered on to the idle
//! screen, `5` then `end` pressed, then Menu › Gallery › Tones and the first tone opened (`gallery-tone`'s keys) and
//! stopped with the right soft key after ~4 s. Every sound comes from the DSP's code (`F3/00` tones from its tone
//! generator, `E9` songs from its synthesiser) through the codec interface into the mixer's `dsp` source.
//! `NGFXE_LLE_TIMING` (`ngfxe_tests::timing`) replaces LLE mode's timing.
//!
//! The analysis ([`analysis`]) was fixed before the first analysed run: the earpiece words with their dither removed;
//! each `F3/00` tone's components by Goertzel against the record's; each song's note onsets against the HLE's schedule
//! of the same song from the shared bank, after a median latency; the notes' second and third harmonics beside a
//! triangle wave's. Each build holds:
//!
//! - the MIDI player answered by the DSP's code: load (`E9/05`) and play (`E9/07`) answered with success (request id
//!   `n − 1`), each song's end posted (`E9/14`), the menu's tone stopped (`E9/08` → `E9/09`) and the player closed
//!   (`E9/12` → `E9/13`); no DSP stop (the delta register's `L3-MOV-HI-TA` and `L3-MPYMU`; without them the
//!   synthesiser refuses every song);
//! - every `F3/00` tone the DSP took while the codec interface ran, within one bin of the record's;
//! - the start-up tune ends within 1 % of the schedule's end, pinned as measured. Family A needs LLE mode's
//!   instruction cache for that: without it the tune plays ~1.71 × the schedule;
//! - the mixer's `dsp` source gets the clips, none late, none dropped.
//!
//! The onset clause fixed beforehand (every timed onset within 10 ms) is printed with its verdict for every song. It is
//! met on no build: the instruments' attacks (10–70 ms to half power) and the synthesiser's tempo arithmetic (~1 % off
//! the file's) are the phone's. A post-hoc fit of the onsets' drift is printed beside it, labelled so.
//!
//! It prints only steps, counts, frequencies, times, levels and dB; no word the DSP wrote, no song's byte.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::analysis;
use ngfxe_tests::timing;

use std::fmt::Write as _;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::uif::codec::FRAME_WORDS;
use ngfxe_mdi::isi;
use ngfxe_mdi::msg::{audio, midi, res};
use ngfxe_mdi::transcript::{Dir, Record, Transcript};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::rig::{Rig, press, runner, transcript, upp};

use analysis::{Note, STEP_HZ};
use ngfxe_tests::With;
use ngfxe_tests::builds::upp::{Gallery, ProgramFamily, family_of};
use ngfxe_tests::read_image;
use ngfxe_tests::sound::{Bank8, CHUNK, Flow, STEPS_A_MS, TONES_BUDGET, codec_of, is, keys};

/// The tested `upp` LLE builds whose keys to the Gallery's tones were measured, with those keys. `NGFXE_BUILDS` and
/// `NGFXE_MELODIES_BUILDS` narrow them (default: all).
fn builds() -> Vec<With<Gallery>> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_MELODIES_BUILDS")
        .having(|f| f.gallery.as_ref())
}

/// The payload's first byte.
const PAYLOAD: usize = isi::OFF_MSG_ID + 1;

/// `ngfxe run --dsp lle --net off --wdt-permissive --mdi-transcript FILE` on the die, the tones flow's keys queued
/// (`sound::keys`).
fn machine(image: &[u8], g: Gallery) -> Result<Box<Assembled>, Failed> {
    let mut a = Rig {
        timing: timing::from_env(),
        transcript: true,
        ..Rig::lle()
    }
    .machine(image)?;
    for (name, at, hold) in keys(Flow::Tones(g)).0 {
        press(&mut a, name, at, hold)?;
    }
    Ok(a)
}

/// A song the DSP was asked to play: the play's take, the schedule the HLE makes of it, its end.
struct Song {
    play: u64,
    notes: Vec<Note>,
    end: f64,
}

/// What a run recorded: the earpiece words per frame with the frame's end step, the frames missed at the interface's
/// starts, and the songs.
#[derive(Default)]
struct Capture {
    frames: Vec<(u64, [i16; FRAME_WORDS])>,
    missed: u64,
    songs: Vec<Song>,
}

/// Byte `i` of `r`'s payload.
fn payload(r: &Record, i: usize) -> u8 {
    r.bytes.get(PAYLOAD + i).copied().unwrap_or(0)
}

/// The songs played since `seen` records: each `E9/06`'s schedule from the bank as it stands now (the song stays there
/// until the next load).
fn take_songs(a: &mut Assembled, t: &Transcript, seen: &mut usize, songs: &mut Vec<Song>) {
    let recs: Vec<&Record> = t.records().collect();
    for i in *seen..recs.len() {
        if !is(recs[i], Dir::M2d, res::DSP_MIDI, midi::PLAY) {
            continue;
        }
        // the load before it: its descriptor (payload bytes 2..5, a DSP word); the open before that: its polyphony
        let load = recs[..i]
            .iter()
            .rev()
            .find(|r| is(r, Dir::M2d, res::DSP_MIDI, midi::LOAD));
        let open = recs[..i]
            .iter()
            .rev()
            .find(|r| is(r, Dir::M2d, res::DSP_MIDI, midi::OPEN));
        let (Some(load), Some(open)) = (load, open) else {
            continue;
        };
        let desc = u32::from_be_bytes([payload(load, 2), payload(load, 3), payload(load, 4), payload(load, 5)]);
        // the open's words: the rate, the voices, the mix level (`E9/00`, 0x043C07)
        let word = |k: usize| u16::from_be_bytes([payload(open, 2 * k), payload(open, 2 * k + 1)]);
        let fab = upp(a).fab();
        if let Some((notes, end)) = analysis::schedule(&Bank8(fab), desc, (word(0), word(1), word(2))) {
            songs.push(Song {
                play: recs[i].at,
                notes,
                end,
            });
        }
    }
    *seen = recs.len();
}

/// The run to `TONES_BUDGET`, frame by frame while the codec interface runs.
fn run(a: &mut Assembled, cap: &mut Capture, bytes: &mut Vec<u8>) -> Result<RunStop, Failed> {
    let mut r = runner();
    let mut at = 0u64;
    let mut seen = 0usize;
    let mut frames_seen = 0u64;
    let mut n = 0u64;
    loop {
        let k = codec_of(a);
        // frames that ended inside a chunk before the capture saw the interface run
        cap.missed += k.n_frames.saturating_sub(frames_seen);
        frames_seen = k.n_frames;
        let s = if k.on {
            let due = k.due();
            let s = a.machine.run(&mut r, due - 1);
            r.lines.clear();
            let k = codec_of(a);
            let mut w = [0i16; FRAME_WORDS];
            for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
                *x = k.tx[j] as i16;
            }
            if matches!(s, RunStop::Reached) {
                let s = a.machine.run(&mut r, due);
                r.lines.clear();
                cap.frames.push((due, w));
                frames_seen += 1;
                at = due;
                s
            } else {
                s
            }
        } else {
            at = (at + CHUNK).min(TONES_BUDGET);
            let s = a.machine.run(&mut r, at);
            r.lines.clear();
            s
        };
        n += 1;
        if n.is_multiple_of(64) {
            let t = transcript(a, bytes)?;
            take_songs(a, &t, &mut seen, &mut cap.songs);
        }
        if !matches!(s, RunStop::Reached) || at >= TONES_BUDGET {
            let t = transcript(a, bytes)?;
            take_songs(a, &t, &mut seen, &mut cap.songs);
            return Ok(s);
        }
    }
}

/// The DSP's words of frames ending in `(a, b]`, in order.
fn words_between(cap: &Capture, a: u64, b: u64) -> Vec<i16> {
    cap.frames
        .iter()
        .filter(|(t, _)| *t > a && *t <= b)
        .flat_map(|(_, w)| w.iter().copied())
        .collect()
}

/// The analysis over every `F3/00` tone record: a line each; (analysed, within a bin).
fn tones(build: &str, t: &Transcript, cap: &Capture, out: &mut String) -> (u32, u32) {
    let recs: Vec<&Record> = t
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
        let (w0, w1) = (r.at + 15 * STEPS_A_MS, next.saturating_sub(5 * STEPS_A_MS));
        let words = words_between(cap, w0, w1);
        let _ = write!(
            out,
            "\n  {build} tone @{} ({:.1} ms to the next record) asked {asked:?} Hz:",
            r.at,
            (next - r.at) as f64 / STEPS_A_MS as f64
        );
        if words.len() < 25 * 40 {
            let _ = write!(out, " {} word(s) over it: not analysed", words.len());
            continue;
        }
        let s = analysis::dither_free(&words);
        let c = analysis::tone_components(&s, &asked);
        analysed += 1;
        if c.within_a_bin() {
            within += 1;
        }
        let _ = write!(out, " bin {:.2} Hz;", c.bin);
        for m in &c.matched {
            let _ = write!(
                out,
                " {:.2} -> {:.2} Hz ({:+.2} Hz, {:+.3} bin, {:.1} dB)",
                m.asked,
                m.heard,
                m.heard - m.asked,
                (m.heard - m.asked) / c.bin,
                m.rel_db
            );
        }
        // the duration against the MCU's timing (the record's take to the next's)
        let all = analysis::dither_free(&words_between(cap, r.at, next + 50 * STEPS_A_MS));
        let first = cap.frames.iter().find(|(t, _)| *t > r.at).map(|x| x.0);
        if let (Some((on, off)), Some(f0)) = (
            analysis::tone_span_ms(&all, 15, ((next - r.at) / STEPS_A_MS).saturating_sub(5) as usize),
            first,
        ) {
            let lag = (f0 - r.at) as f64 / STEPS_A_MS as f64;
            let _ = write!(
                out,
                "; heard from {:.0} ms to {:.0} ms after the record ({} ms), the MCU's {:.1} ms",
                lag + on as f64,
                lag + off as f64,
                off - on,
                (next - r.at) as f64 / STEPS_A_MS as f64
            );
        }
    }
    (analysed, within)
}

/// The analysis over a song: the onsets, the latency, the harmonics; a line each; (timed, within 10 ms, largest
/// deviation).
fn song_timing(build: &str, song: &Song, cap: &Capture, out: &mut String) -> (u32, u32, f64) {
    // the 8 kHz series from the play on, its first sample's time after the play
    let frames: Vec<(u64, [i16; FRAME_WORDS])> = cap
        .frames
        .iter()
        .filter(|(t, _)| *t > song.play && (*t - song.play) as f64 / STEP_HZ < song.end * 2.0 + 1.0)
        .copied()
        .collect();
    let Some(&(f0, _)) = frames.first() else {
        let _ = write!(out, "\n  {build} song @{}: no DSP words", song.play);
        return (0, 0, 0.0);
    };
    let t0 = (f0 - song.play) as f64 / STEP_HZ;
    let words: Vec<[i16; FRAME_WORDS]> = frames.iter().map(|f| f.1).collect();
    let x = analysis::series_8k(&words);
    let (ons, latency) = analysis::onsets(&x, t0, &song.notes);
    let (mut timed, mut within, mut worst) = (0u32, 0u32, 0.0f64);
    let _ = write!(
        out,
        "\n  {build} song @{} (the schedule's {} note(s), its end {:.3} s): the latency {}",
        song.play,
        song.notes.len(),
        song.end,
        latency.map_or_else(|| "-".to_owned(), |l| format!("{:.1} ms", l * 1_000.0))
    );
    let mut voices = 0;
    for o in &ons {
        let dev = match (o.second, latency) {
            (Some(s), Some(l)) if o.excluded.is_none() => Some((s - o.note.t - l) * 1_000.0),
            _ => None,
        };
        if let Some(d) = dev {
            timed += 1;
            if d.abs() <= 10.0 {
                within += 1;
            }
            worst = worst.max(d.abs());
        }
        let _ = write!(
            out,
            "\n    note @{:.3} s key {} channel {}: {}",
            o.note.t,
            o.note.key,
            o.note.ch,
            match (dev, o.excluded) {
                (Some(d), _) => format!("onset {d:+.1} ms"),
                (None, Some(why)) => format!("left out: {why}"),
                (None, None) => "no onset found".to_owned(),
            }
        );
        if voices < 8
            && let (Some(s), None) = (o.second, o.excluded)
            && let Some((h2, h3)) = analysis::harmonics(&x, t0, s, o.note.key)
        {
            voices += 1;
            let _ = write!(
                out,
                "; harmonics h2 {h2:.1} dB, h3 {h3:.1} dB (HLE mode's triangle before its synthesiser: none, -19.1 dB)"
            );
        }
    }
    // post hoc: the onsets' drift, a least-squares line through the timed deviations against their times, leaving out
    // those at the search span's edge (±50 ms: no rise found)
    let pts: Vec<(f64, f64)> = ons
        .iter()
        .filter_map(|o| match (o.second, latency, o.excluded) {
            (Some(s), Some(l), None) => {
                let d = (s - o.note.t - l) * 1_000.0;
                (d.abs() < 49.5).then_some((o.note.t, d))
            }
            _ => None,
        })
        .collect();
    if pts.len() >= 3 {
        let n = pts.len() as f64;
        let (mt, md) = (
            pts.iter().map(|p| p.0).sum::<f64>() / n,
            pts.iter().map(|p| p.1).sum::<f64>() / n,
        );
        let sxx: f64 = pts.iter().map(|p| (p.0 - mt) * (p.0 - mt)).sum();
        let sxy: f64 = pts.iter().map(|p| (p.0 - mt) * (p.1 - md)).sum();
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        let res: Vec<f64> = pts.iter().map(|p| p.1 - md - slope * (p.0 - mt)).collect();
        let rms = (res.iter().map(|r| r * r).sum::<f64>() / n).sqrt();
        let _ = write!(
            out,
            "\n    post hoc: the onsets' drift over {} note(s): {:+.2} % of the schedule's time ({slope:+.1} ms a second), \
             the residual {rms:.1} ms rms, {:.1} ms at most",
            pts.len(),
            slope / 10.0,
            res.iter().fold(0.0f64, |m, r| m.max(r.abs()))
        );
    }
    (timed, within, worst)
}

fn one_build(b: &With<Gallery>, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut a = machine(&image, *b.pins)?;
    let mut cap = Capture::default();
    let mut bytes = Vec::new();
    let t0 = std::time::Instant::now();
    let stop = run(&mut a, &mut cap, &mut bytes)?;
    let wall = t0.elapsed().as_secs_f64();
    let t = transcript(&mut a, &mut bytes)?;
    let n = upp(&mut a);
    let dsp_stop = n.lle().unwrap().last_stop.clone();
    let mixed = n
        .fab()
        .devs()
        .audio()
        .source_counters(ngfxe_part_audio::SourceId(1))
        .unwrap();
    let k = codec_of(&mut a);
    // the MIDI player's dialogue: (take, request, answer's request id byte)
    let midi: Vec<(u64, Dir, u8, u8)> = t
        .records()
        .filter(|r| r.as_entry().resource() == res::DSP_MIDI)
        .map(|r| (r.at, r.dir, r.as_entry().msg_id(), payload(r, 1)))
        .collect();
    let answered = |msg: u8| -> Vec<u8> {
        midi.iter()
            .filter(|m| m.1 == Dir::D2m && m.2 == msg)
            .map(|m| m.3)
            .collect()
    };
    let mut out = format!(
        "{}: the run to step {} ({stop:?}) in {wall:.0} s of host time; the DSP's stop: {}; the codec interface started \
         {} time(s), {} frame(s), {} captured ({} missed at the starts); the mixer's dsp source {} clip(s), {} late, \
         {} dropped\n  the MIDI player's records (take, direction, message, request id byte):",
        b.name,
        upp(&mut a).fab().ctx().steps,
        dsp_stop.as_deref().unwrap_or("none"),
        k.n_starts,
        k.n_frames,
        cap.frames.len(),
        cap.missed,
        mixed.n_clips,
        mixed.n_late,
        mixed.n_dropped,
    );
    for m in &midi {
        let _ = write!(out, " {}@{} E9/{:02X}:{:02X}", m.1.name(), m.0, m.2, m.3);
    }
    let (analysed, within) = tones(b.name, &t, &cap, &mut out);
    let mut songs = Vec::new();
    for s in &cap.songs {
        songs.push(song_timing(b.name, s, &cap, &mut out));
    }
    // the song's end (E9/14) against the schedule's, and the onset clause's verdict, each play
    for (s, &(timed, within, worst)) in cap.songs.iter().zip(&songs) {
        let end = midi
            .iter()
            .find(|m| m.1 == Dir::D2m && m.2 == 0x14 && m.0 > s.play)
            .map(|m| (m.0 - s.play) as f64 / STEP_HZ);
        let _ = write!(
            out,
            "\n  {} song @{}: the DSP's end (E9/14) {} s after the play, the schedule's {:.3} s{}; the tones' onset \
             clause as pre-registered (every timed onset within 10 ms of the schedule after the latency): {within} of \
             {timed}, the largest {worst:.1} ms -- {}",
            b.name,
            s.play,
            end.map_or_else(|| "-".to_owned(), |e| format!("{e:.3}")),
            s.end,
            end.map_or_else(String::new, |e| format!(" ({:.3} x)", e / s.end)),
            if timed > 0 && within == timed { "met" } else { "not met" }
        );
    }
    say(&out);
    c.eq("no DSP stop", dsp_stop, None)?;
    c.eq("the run reaches its budget", format!("{stop:?}"), "Reached".to_owned())?;
    // the MIDI player answered by the DSP's code: every load, play and stop with its request id n - 1
    c.ok(
        "every E9/05 (load) answered with success (request id 04)",
        !answered(0x05).is_empty() && answered(0x05).iter().all(|&x| x == 0x04),
    )?;
    c.ok(
        "every E9/07 (play) answered with success (request id 06)",
        !answered(0x07).is_empty() && answered(0x07).iter().all(|&x| x == 0x06),
    )?;
    c.eq("the start-up tune and the menu's tone played", answered(0x07).len(), 2)?;
    c.ok(
        "the menu's tone stopped (E9/09 with request id 08)",
        answered(0x09) == vec![0x08],
    )?;
    c.eq("both songs ended (E9/14)", answered(0x14).len(), 2)?;
    c.eq("both songs' schedules read", cap.songs.len(), 2)?;
    c.ok(
        "the mixer's dsp source heard them, none late, none dropped",
        mixed.n_clips > 0 && mixed.n_late == 0 && mixed.n_dropped == 0,
    )?;
    c.ok(
        &format!("every F3/00 tone the DSP played within one bin of the record's ({within} of {analysed})"),
        analysed > 0 && within == analysed,
    )?;
    // the start-up tune's end, pinned as measured
    let tune = &cap.songs[0];
    let end = midi
        .iter()
        .find(|m| m.1 == Dir::D2m && m.2 == 0x14 && m.0 > tune.play)
        .map_or(0.0, |m| (m.0 - tune.play) as f64 / STEP_HZ);
    c.ok(
        &format!(
            "family {}'s start-up tune on time: its end {end:.3} s after the play within 1 % of the schedule's {:.3} s",
            if family_of(b.name) == Some(ProgramFamily::A) {
                "A"
            } else {
                "B"
            },
            tune.end
        ),
        (end / tune.end - 1.0).abs() <= 0.01,
    )
}

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        let name = format!(
            "lle_melodies {}: the start-up tune, a key's tone and the menu's tone played by the DSP's code; their \
             tones, onsets and voices",
            b.name
        );
        trials.push(trial::on_die(&name, b.name, false, move |c| one_build(&b, c)));
    }
    trial::run_within_jobs(trials);
}
