// SPDX-License-Identifier: MPL-2.0

//! HLE mode's speech server answers as the DSP's code does (the DSP's speech server read and run in LLE mode), on
//! family A's dies (firmware trials; a loud skip without the dies). Family B's MCU has no client of the speech server
//! (RM-37 names no voice server's source), so no flow reaches `E8` there.
//!
//! The machine (the MCU's unmodified boot, built-in landmarks, `--net off --wdt-permissive`) and keys are
//! `lle_speech`'s flows, with a `--mic` sound made in the trial:
//!
//! - `dialogue` (the default tier): HLE mode alone, on the recorder, a voice tag with the scenarios' spoken word
//!   (`ngfxe scenario`'s `{word}`) and one with nothing said, then voice dialling hearing the tag's word again and,
//!   from a save before its End, nothing. Each answer is the DSP's code's \[C: read at `0x839B95`, measured in LLE
//!   mode\]: acknowledgements at once (the tick that takes the request) and without payload; `E8/1D` numbered by the
//!   frames sent before it, 80 ms apart, the first ~40 ms after `E8/1C`; a voice tag's recording ended by `E8/2D` after
//!   its last group; `E8/07` answered `E8/08 [start][end]`, or `E8/09 [u16 8]` for nothing heard; the model in the
//!   DSP's size (`0x8666D6`) in pieces of 100 bytes numbered by the transaction id; `E8/14` answered at the
//!   recogniser's decision (`0x83A4C1`) with `E8/15 [0001][score]` (the first model, matched) and the name played back,
//!   or `E8/15 [0002][FDBC]` 4.0 s after `E8/11` (the DSP's 400 frames).
//! - `against-lle` (`--ignored`): the same flows in LLE mode (the reference) and HLE mode, the voice tag with
//!   `lle_speech`'s word (−11 dBFS peak: LLE mode's uplink does not overflow on it). Every field of a dialogue's
//!   `Shape` must be equal, and the at-once answers come within the tick that takes their request; for voice dialling
//!   also `E8/15`'s first word (the model, matched or not) and its time after `E8/11`, within 150 ms of the DSP's. The
//!   score and the recogniser's measures (the word's bounds, the recording's length) are printed, not compared: the
//!   score is the DSP's recogniser's own measure, not modelled, and differs between the builds even for nothing heard;
//!   HLE mode hears the microphone from `E8/04`, LLE mode from the listen tone's end (~90 ms later) and through its own
//!   detector.
//!
//! `NGFXE_SPEECH_FLOWS` (`recorder`, `tag`, `silent`, `dial`; comma-separated) runs some of the `against-lle` flows;
//! `NGFXE_BUILDS` and `NGFXE_SPEECH_BUILDS` narrow the builds. It prints steps, counts, message ids, the protocol's
//! fields and SHA-256 prefixes: no frame, no model byte.

use ngfxe_tests::analysis;

use std::fmt::Write as _;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_mdi::isi;
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::msg::res;
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::ProgramFamily;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, press, runner, upp};
use ngfxe_tests::sound::{Flow, Key, STEPS_A_MS, keys};

/// The tested family A builds (`ProgramFamily::A`), the speech server's clients.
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
/// A TDMA frame in steps: the HLE's tick.
const FRAME: u64 = 120_000;

/// A run's chunk, in steps.
const CHUNK: u64 = 1_000_000;

// ---------------------------------------------------------------------------------------------------------------
// What the microphone hears

/// A steady 1 kHz tone at about −12 dBFS, `secs` long, 8 kHz (`lle_speech`'s).
fn tone(secs: f64) -> Vec<i16> {
    let n = (secs * 8_000.0) as usize;
    (0..n)
        .map(|i| (8_000.0 * analysis::sin(2.0 * std::f64::consts::PI * 1_000.0 * i as f64 / 8_000.0)) as i16)
        .collect()
}

/// `lle_speech`'s spoken word: 0.5 s of quiet, 0.7 s of a voiced vowel peaking at 7,178, then 1.3 s of quiet.
fn word() -> Vec<i16> {
    let rate = 8_000.0;
    let mut out = vec![0i16; 4_000];
    let n = 5_600usize;
    let gains: Vec<f64> = (1..=25)
        .map(|h| 140.0 * f64::from(h))
        .take_while(|&f| f <= 3_500.0)
        .map(|f| {
            let (a, b) = ((f - 700.0) / 150.0, (f - 1_200.0) / 200.0);
            1.0 / (1.0 + a * a) + 0.6 / (1.0 + b * b)
        })
        .collect();
    let sum: f64 = gains.iter().sum();
    for i in 0..n {
        let env = (i.min(400).min(n - i) as f64) / 400.0;
        let t = i as f64 / rate;
        let v: f64 = gains
            .iter()
            .enumerate()
            .map(|(k, g)| g * analysis::sin(2.0 * std::f64::consts::PI * 140.0 * (k + 1) as f64 * t))
            .sum();
        out.push((9_000.0 * env * v / sum) as i16);
    }
    out.extend(std::iter::repeat_n(0, 10_400));
    out
}

/// The scenarios' `{word}` (`ngfxe scenario`'s WAV, its samples).
fn scenario_word() -> Vec<i16> {
    let w = ngfxe_scenarios::job::word_wav();
    w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The flows: the keys a person presses (`sound::keys`)

/// Where a dial's run is split: before its End, so the dial can hear another sound than the tag (`--mic`'s sound is
/// heard from its start at each listening).
fn dial_split() -> u64 {
    let (ks, _) = keys(Flow::Dial);
    ks.iter().find(|k| k.0 == "end").map_or(0, |k| k.1) - 2_000_000
}

// ---------------------------------------------------------------------------------------------------------------
// A run

/// One speech record: its step, direction, message id, transaction id, ISI length and payload.
#[derive(Clone, Debug)]
struct Rec {
    at: u64,
    dir: Dir,
    msg: u8,
    tid: u8,
    islen: u16,
    payload: Vec<u8>,
}

fn machine(image: &[u8], lle: bool, mic: Option<Vec<i16>>) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        mic: mic.map(|m| (m, 8_000)),
        timing: lle.then_some(DspTiming::UPP8M),
        ..Rig::of(if lle { DspSetup::Lle } else { DspSetup::Hle })
    }
    .machine(image)?)
}

/// The MDI transcript recorded from now.
fn start_transcript(a: &mut Assembled, lle: bool) {
    upp(a).record_mdi_transcript(&Header {
        mode: if lle { Mode::Lle } else { Mode::Hle },
        firmware: 0,
    });
}

fn push_keys(a: &mut Assembled, ks: &[Key]) -> Result<(), Failed> {
    for &(name, at, hold) in ks {
        press(a, name, at, hold)?;
    }
    Ok(())
}

/// Runs from step `from` to `to`.
fn run_to(a: &mut Assembled, from: u64, to: u64) -> Result<(), Failed> {
    let mut r = runner();
    let mut at = from;
    while at < to {
        at = (at + CHUNK).min(to);
        let st = a.machine.run(&mut r, at);
        r.lines.clear();
        if !matches!(st, RunStop::Reached) {
            return Err(fail(format!("the run stopped at {at}: {st:?}")));
        }
    }
    Ok(())
}

/// Runs `flow` in LLE or HLE mode with `mic`; the speech records.
fn run(image: &[u8], flow: Flow, lle: bool, mic: Option<Vec<i16>>) -> Result<Vec<Rec>, Failed> {
    let mut a = machine(image, lle, mic)?;
    start_transcript(&mut a, lle);
    let (ks, budget) = keys(flow);
    push_keys(&mut a, &ks)?;
    run_to(&mut a, 0, budget)?;
    speech_records(&mut a)
}

/// Voice dialling in LLE or HLE mode: the tag said once with `tag_mic`, up to [`dial_split`]; then, from a save there,
/// one dial per sound in `dials`. Returns each dial's speech records, the tag's first.
fn run_dial(
    image: &[u8],
    lle: bool,
    tag_mic: Option<Vec<i16>>,
    dials: &[Option<Vec<i16>>],
) -> Result<Vec<Vec<Rec>>, Failed> {
    let (ks, budget) = keys(Flow::Dial);
    let split = dial_split();
    let (before, after): (Vec<Key>, Vec<Key>) = ks.iter().partition(|k| k.1 < split);
    let mut a = machine(image, lle, tag_mic)?;
    start_transcript(&mut a, lle);
    push_keys(&mut a, &before)?;
    run_to(&mut a, 0, split)?;
    let snap = a
        .machine
        .save()
        .map_err(|e| fail(format!("the save at {split}: {e:?}")))?;
    let tag = speech_records(&mut a)?;
    let mut out = Vec::new();
    for mic in dials {
        let mut b = machine(image, lle, mic.clone())?;
        b.machine
            .load(&snap)
            .map_err(|e| fail(format!("the load at {split}: {e:?}")))?;
        start_transcript(&mut b, lle);
        push_keys(&mut b, &after)?;
        run_to(&mut b, split, budget)?;
        let mut recs = tag.clone();
        recs.extend(speech_records(&mut b)?);
        out.push(recs);
    }
    Ok(out)
}

/// The speech records of the transcript so far.
fn speech_records(a: &mut Assembled) -> Result<Vec<Rec>, Failed> {
    let mut bytes = Vec::new();
    let _ = upp(a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, t): (_, Transcript) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    Ok(t.records()
        .filter(|rec| rec.as_entry().resource() == res::DSP_SPEECH)
        .map(|rec| {
            let b = &rec.bytes;
            Rec {
                at: rec.at,
                dir: rec.dir,
                msg: rec.as_entry().msg_id(),
                tid: b[isi::OFF_TID],
                islen: u16::from_be_bytes([b[4], b[5]]),
                payload: b.get(PAYLOAD..).unwrap_or_default().to_vec(),
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Reading a dialogue

fn be16(p: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([p.get(at).copied().unwrap_or(0), p.get(at + 1).copied().unwrap_or(0)])
}

/// The dialogue in one line: `M2d/19 D2m/1A ...`, repeated records counted, short payloads shown (protocol fields
/// only).
fn dialogue(recs: &[Rec]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < recs.len() {
        let r = &recs[i];
        let mut n = 1;
        while i + n < recs.len() && recs[i + n].msg == r.msg && recs[i + n].dir == r.dir {
            n += 1;
        }
        let short = if r.payload.len() <= 4 {
            format!("[{}]", r.payload.iter().map(|b| format!("{b:02X}")).collect::<String>())
        } else {
            String::new()
        };
        let _ = write!(
            out,
            " {}/{:02X}{short}{}",
            r.dir.name(),
            r.msg,
            if n > 1 { format!("x{n}") } else { String::new() }
        );
        i += n;
    }
    out
}

/// What a dialogue shows of the protocol (the compared fields and the recogniser's measures).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shape {
    /// The MCU's requests in order and the DSP's answers in order, a run of one id as one (the transcript logs the
    /// DSP's take of a request when its handler is done: in LLE mode after its answer, in HLE mode before it).
    requests: Vec<u8>,
    answers: Vec<u8>,
    /// How many of each the DSP answered: `E8/1D`, `E8/0B`, `E8/27`, and the MCU's `E8/26`.
    counts: [usize; 4],
    /// Every answer's ISI length by message id (the lengths seen).
    lengths: Vec<(u8, Vec<u16>)>,
    /// `E8/1D`: numbered 0, 4, 8, … with four frames each, and the slots' headers seen.
    frames_numbered: bool,
    frame_heads: Vec<u8>,
    /// `E8/27`'s payloads seen.
    taken: Vec<Vec<u8>>,
    /// Refusals' payloads (`E8/03`, `E8/06`, `E8/09`, `E8/10`, `E8/13`, `E8/16`, `E8/1B`, `E8/22`, `E8/25`).
    causes: Vec<(u8, Vec<u8>)>,
    /// `E8/0B`: each piece's `[last]` and its tid, the pieces' sizes.
    pieces: Vec<(u16, u8, u16)>,
}

fn shape(recs: &[Rec]) -> Shape {
    let runs = |dir: Dir| -> Vec<u8> {
        let mut v: Vec<u8> = Vec::new();
        for r in recs.iter().filter(|r| r.dir == dir) {
            if v.last() != Some(&r.msg) {
                v.push(r.msg);
            }
        }
        v
    };
    let (requests, answers) = (runs(Dir::M2d), runs(Dir::D2m));
    let count = |dir: Dir, msg: u8| recs.iter().filter(|r| r.dir == dir && r.msg == msg).count();
    let counts = [
        count(Dir::D2m, 0x1D),
        count(Dir::D2m, 0x0B),
        count(Dir::D2m, 0x27),
        count(Dir::M2d, 0x26),
    ];
    let mut lengths: Vec<(u8, Vec<u16>)> = Vec::new();
    for r in recs.iter().filter(|r| r.dir == Dir::D2m && r.msg != 0x0B) {
        match lengths.iter_mut().find(|(m, _)| *m == r.msg) {
            Some((_, v)) => {
                if !v.contains(&r.islen) {
                    v.push(r.islen);
                }
            }
            None => lengths.push((r.msg, vec![r.islen])),
        }
    }
    lengths.sort();
    let data: Vec<&Rec> = recs.iter().filter(|r| r.dir == Dir::D2m && r.msg == 0x1D).collect();
    let frames_numbered = data
        .iter()
        .enumerate()
        .all(|(k, r)| usize::from(be16(&r.payload, 0)) == 4 * k && be16(&r.payload, 2) == 4);
    let mut frame_heads: Vec<u8> = data
        .iter()
        .flat_map(|r| (0..4).map(|k| r.payload.get(4 + 36 * k + 1).copied().unwrap_or(0)))
        .collect();
    frame_heads.sort_unstable();
    frame_heads.dedup();
    let mut taken: Vec<Vec<u8>> = recs
        .iter()
        .filter(|r| r.dir == Dir::D2m && r.msg == 0x27)
        .map(|r| r.payload.clone())
        .collect();
    taken.sort();
    taken.dedup();
    let causes = recs
        .iter()
        .filter(|r| r.dir == Dir::D2m && matches!(r.msg, 0x03 | 0x06 | 0x09 | 0x10 | 0x13 | 0x16 | 0x1B | 0x22 | 0x25))
        .map(|r| (r.msg, r.payload.clone()))
        .collect();
    let pieces = recs
        .iter()
        .filter(|r| r.dir == Dir::D2m && r.msg == 0x0B)
        .map(|r| (be16(&r.payload, 0), r.tid, be16(&r.payload, 2)))
        .collect();
    Shape {
        requests,
        answers,
        counts,
        lengths,
        frames_numbered,
        frame_heads,
        taken,
        causes,
        pieces,
    }
}

/// The requests the DSP's handler answers at once, each with its answer's delay after the request's take (steps;
/// the DSP's LLE transcript logs the take after the answer: negative), each answer matched once, in order.
fn at_once(recs: &[Rec]) -> Vec<(u8, i64)> {
    // (E8/26 is answered at once only while the player holds fewer than three: its answers are counted instead)
    const AT_ONCE: [(u8, &[u8]); 12] = [
        (0x01, &[0x02]),
        (0x04, &[0x05]),
        (0x0E, &[0x0F, 0x10]),
        (0x11, &[0x12, 0x13]),
        (0x17, &[0x18]),
        (0x19, &[0x1A, 0x1B]),
        (0x1E, &[0x1F]),
        (0x07, &[0x08, 0x09]),
        (0x0A, &[0x0B]),
        (0x0C, &[0x0D]),
        (0x20, &[0x21, 0x22]),
        (0x2A, &[0x2B]),
    ];
    let mut used = vec![false; recs.len()];
    let mut out = Vec::new();
    for q in recs.iter().filter(|r| r.dir == Dir::M2d) {
        let Some(&(_, ids)) = AT_ONCE.iter().find(|(req, _)| *req == q.msg) else {
            continue;
        };
        let lo = q.at.saturating_sub(2 * STEPS_A_MS);
        let hi = q.at + FRAME + 2 * STEPS_A_MS;
        if let Some((j, a)) = recs
            .iter()
            .enumerate()
            .find(|(j, a)| !used[*j] && a.dir == Dir::D2m && ids.contains(&a.msg) && a.at >= lo && a.at <= hi)
        {
            used[j] = true;
            out.push((q.msg, a.at as i64 - q.at as i64));
        } else {
            // unanswered within a frame: noted
            out.push((q.msg, i64::MAX));
        }
    }
    out
}

/// The word's bounds (`E8/08`), the model's bytes, the recording's groups and `E8/2D`'s delay after the last group.
fn recogniser(recs: &[Rec]) -> String {
    let bounds = recs
        .iter()
        .find(|r| r.dir == Dir::D2m && r.msg == 0x08)
        .map(|r| (be16(&r.payload, 0), be16(&r.payload, 2)));
    let model: usize = recs
        .iter()
        .filter(|r| r.dir == Dir::D2m && r.msg == 0x0B)
        .map(|r| usize::from(be16(&r.payload, 2)))
        .sum();
    let prompt = recs.iter().position(|r| r.dir == Dir::D2m && r.msg == 0x2D);
    let groups = prompt.map_or(0, |p| {
        recs[..p].iter().filter(|r| r.dir == Dir::D2m && r.msg == 0x1D).count()
    });
    let refused = recs
        .iter()
        .find(|r| r.dir == Dir::D2m && r.msg == 0x09)
        .map(|r| be16(&r.payload, 0));
    format!("bounds {bounds:?} model {model} B, the word's recording {groups} group(s), refused {refused:?}")
}

/// Voice dialling's part of a dialogue: from the MCU's `E8/0E` on.
fn dial_part(recs: &[Rec]) -> &[Rec] {
    let i = recs
        .iter()
        .position(|r| r.dir == Dir::M2d && r.msg == 0x0E)
        .unwrap_or(recs.len());
    &recs[i..]
}

/// `E8/15`'s payload and its delay after the take of `E8/11` (ms), and after `E8/14`'s (ms).
fn name_heard(recs: &[Rec]) -> Option<(Vec<u8>, f64, f64)> {
    let listen = recs.iter().find(|r| r.dir == Dir::M2d && r.msg == 0x11)?;
    let ask = recs.iter().find(|r| r.dir == Dir::M2d && r.msg == 0x14)?;
    let name = recs.iter().find(|r| r.dir == Dir::D2m && r.msg == 0x15)?;
    let ms = |from: &Rec| (name.at as f64 - from.at as f64) / STEPS_A_MS as f64;
    Some((name.payload.clone(), ms(listen), ms(ask)))
}

// ---------------------------------------------------------------------------------------------------------------
// The trials

/// The checks every dialogue of the DSP's code passes, on a run's records.
fn dsp_answers(what: &str, recs: &[Rec], c: &mut Checks) -> Result<(), Failed> {
    let s = shape(recs);
    let acks: Vec<&(u8, Vec<u16>)> = s
        .lengths
        .iter()
        .filter(|(m, _)| {
            matches!(
                m,
                0x02 | 0x05 | 0x0D | 0x0F | 0x12 | 0x18 | 0x1A | 0x1F | 0x21 | 0x24 | 0x2B | 0x2D
            )
        })
        .collect();
    c.ok(
        &format!("{what}: every acknowledgement without payload (ISI length 4): {acks:?}"),
        !acks.is_empty() && acks.iter().all(|(_, v)| v == &[4]),
    )?;
    let slow: Vec<(u8, i64)> = at_once(recs)
        .into_iter()
        .filter(|&(_, d)| d.unsigned_abs() > FRAME)
        .collect();
    c.ok(
        &format!("{what}: the DSP's at-once answers within a TDMA frame of their request's take: late {slow:?}"),
        slow.is_empty(),
    )?;
    if recs.iter().any(|r| r.msg == 0x1D) {
        c.ok(
            &format!("{what}: every E8/1D numbered by the frames sent before it, four frames each"),
            s.frames_numbered,
        )?;
        let go = recs.iter().find(|r| r.dir == Dir::M2d && r.msg == 0x1C).map(|r| r.at);
        let first = recs.iter().find(|r| r.dir == Dir::D2m && r.msg == 0x1D).map(|r| r.at);
        let delay = first.zip(go).map_or(u64::MAX, |(f, g)| f.saturating_sub(g));
        c.ok(
            &format!(
                "{what}: the first E8/1D ~40 ms after E8/1C (29-43 ms on the DSP): {:.1} ms",
                delay as f64 / STEPS_A_MS as f64
            ),
            delay <= 45 * STEPS_A_MS + FRAME,
        )?;
    }
    if !s.taken.is_empty() {
        c.eq(&format!("{what}: E8/27 is [u16 1]"), s.taken.clone(), vec![vec![0, 1]])?;
    }
    Ok(())
}

/// HLE mode alone: the flows' dialogues as the DSP's code answers them.
fn dialogue_kind(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    // the recorder
    let rec = run(&image, Flow::Recorder, false, Some(tone(12.0)))?;
    say(&format!("{build}: HLE, the recorder:{}", dialogue(&rec)));
    dsp_answers("the recorder", &rec, c)?;
    let data = rec.iter().filter(|r| r.dir == Dir::D2m && r.msg == 0x1D).count();
    let (go, end) = (
        rec.iter().find(|r| r.msg == 0x1C).map_or(0, |r| r.at),
        rec.iter().find(|r| r.msg == 0x1E).map_or(0, |r| r.at),
    );
    let rate = (4 * data) as f64 * STEPS_A_MS as f64 * 1_000.0 / end.saturating_sub(go).max(1) as f64;
    c.ok(
        &format!("the recorder: 50 frames a second (+-3 %): {rate:.1}"),
        (rate / 50.0 - 1.0).abs() <= 0.03,
    )?;
    let taken_at_once = rec
        .iter()
        .filter(|r| r.dir == Dir::M2d && r.msg == 0x26)
        .take(2)
        .all(|q| {
            rec.iter()
                .any(|a| a.dir == Dir::D2m && a.msg == 0x27 && a.at >= q.at && a.at - q.at <= FRAME)
        });
    c.ok(
        "the replay: the first two E8/26 taken at once (at the DSP's next frame)",
        taken_at_once,
    )?;
    // a voice tag, the scenarios' word said
    let tag = run(&image, Flow::VoiceTag, false, Some(scenario_word()))?;
    say(&format!(
        "{build}: HLE, a voice tag with the scenarios' word:{}\n  {}",
        dialogue(&tag),
        recogniser(&tag)
    ));
    dsp_answers("a voice tag", &tag, c)?;
    let s = shape(&tag);
    let listen = tag.iter().position(|r| r.dir == Dir::M2d && r.msg == 0x04);
    let listening = listen
        .and_then(|i| tag[i + 1..].iter().find(|r| r.dir == Dir::D2m))
        .map(|r| r.msg);
    c.eq(
        "a voice tag: E8/04 answered E8/05 at once (listening)",
        listening,
        Some(0x05),
    )?;
    let prompt_after_last = tag
        .iter()
        .rposition(|r| r.dir == Dir::D2m && r.msg == 0x1D)
        .is_some_and(|i| tag.get(i + 1).is_some_and(|r| r.msg == 0x2D));
    c.ok(
        "a voice tag: E8/2D right after the word's last group",
        prompt_after_last,
    )?;
    c.ok(
        "a voice tag: E8/07 answered E8/08 [start][end], start before end",
        tag.iter()
            .find(|r| r.dir == Dir::D2m && r.msg == 0x08)
            .is_some_and(|r| r.payload.len() == 4 && be16(&r.payload, 0) < be16(&r.payload, 2)),
    )?;
    let lasts: Vec<u16> = s.pieces.iter().map(|p| p.0).collect();
    let sizes: Vec<u16> = s.pieces.iter().map(|p| p.2).collect();
    let tids: Vec<u8> = s.pieces.iter().map(|p| p.1).collect();
    let total: usize = sizes.iter().map(|&n| usize::from(n)).sum();
    c.ok(
        &format!("a voice tag: the model in pieces of 100 bytes, [2] then [1] the last, tids 0, 1, ...: {s:?}"),
        !lasts.is_empty()
            && lasts[..lasts.len() - 1].iter().all(|&l| l == 2)
            && lasts.last() == Some(&1)
            && sizes[..sizes.len() - 1].iter().all(|&n| n == 100)
            && tids.iter().enumerate().all(|(k, &t)| usize::from(t) == k),
    )?;
    c.ok(
        &format!("a voice tag: the model the DSP's size, 2 (1 + 14 states) bytes: {total}"),
        // 1 + 14 states words (the DSP's 0x8666D6): written out, so the trial runs on any model
        (1..=25usize).any(|st| 2 * (1 + 14 * st) == total),
    )?;
    c.ok(
        "a voice tag: played back (E8/20 ... E8/2B)",
        tag.iter().any(|r| r.msg == 0x20) && tag.iter().any(|r| r.dir == Dir::D2m && r.msg == 0x2B),
    )?;
    // a voice tag, nothing said
    let none = run(&image, Flow::VoiceTag, false, None)?;
    say(&format!(
        "{build}: HLE, a voice tag with nothing said:{}\n  {}",
        dialogue(&none),
        recogniser(&none)
    ));
    dsp_answers("a silent voice tag", &none, c)?;
    let groups = none.iter().filter(|r| r.dir == Dir::D2m && r.msg == 0x1D).count();
    c.eq("a silent voice tag: the recogniser's 2 s, 25 groups", groups, 25)?;
    c.ok(
        "a silent voice tag: E8/07 refused E8/09 [u16 8] (the phone: \"Voice too quiet, try again?\")",
        none.iter()
            .any(|r| r.dir == Dir::D2m && r.msg == 0x09 && r.payload == [0, 8])
            && none.iter().all(|r| r.msg != 0x06),
    )?;
    // voice dialling: the tag said, then the same word said again, and nothing said
    let dials = run_dial(&image, false, Some(scenario_word()), &[Some(scenario_word()), None])?;
    for (what, recs) in [
        ("voice dialling, the tag's word", &dials[0]),
        ("voice dialling, nothing said", &dials[1]),
    ] {
        let d = dial_part(recs);
        let heard = name_heard(d);
        say(&format!(
            "{build}: HLE, {what}:{}\n  E8/15, its delay after E8/11 and after E8/14 (ms): {:?}",
            dialogue(d),
            heard
                .as_ref()
                .map(|h| (ngfxe_digest::HexUpper(&h.0).to_string(), h.1, h.2))
        ));
        dsp_answers(what, d, c)?;
        let first = |dir: Dir, msg: u8| d.iter().position(|r| r.dir == dir && r.msg == msg);
        c.ok(
            &format!("{what}: E8/0E -> E8/0F, E8/11 -> E8/12, E8/14 -> E8/15 (voice dialling answered, 0x83A175)"),
            first(Dir::D2m, 0x0F).is_some() && first(Dir::D2m, 0x12).is_some() && heard.is_some(),
        )?;
        c.ok(
            &format!(
                "{what}: E8/14, asked while the DSP listens, answered at the recogniser's decision (0x83A4C1): {:?} ms \
                 after it",
                heard.as_ref().map(|h| h.2)
            ),
            heard.as_ref().is_some_and(|h| h.2 > 1_000.0),
        )?;
    }
    let said = name_heard(dial_part(&dials[0]));
    c.ok(
        &format!(
            "voice dialling, the tag's word: E8/15 [u16 (0 << 8) | 1][score] -- the first model, matched: {:?}",
            said.as_ref().map(|h| ngfxe_digest::HexUpper(&h.0).to_string())
        ),
        said.as_ref().is_some_and(|h| h.0.len() == 4 && h.0[..2] == [0, 1]),
    )?;
    let d = dial_part(&dials[0]);
    let name_at = d
        .iter()
        .position(|r| r.dir == Dir::D2m && r.msg == 0x15)
        .unwrap_or(d.len());
    c.ok(
        "voice dialling, the tag's word: the name played back after E8/15 (E8/20 ... E8/2B)",
        d[name_at..].iter().any(|r| r.msg == 0x20) && d[name_at..].iter().any(|r| r.dir == Dir::D2m && r.msg == 0x2B),
    )?;
    // the score is the DSP's recogniser's own measure, even for nothing heard (0xFDBC on 04.08, 0xFE7B on 06.34 in LLE
    // mode): not held
    let none = name_heard(dial_part(&dials[1]));
    c.ok(
        &format!(
            "voice dialling, nothing said: E8/15 [u16 (0 << 8) | 2][score] 4.0 s after E8/11 (the recogniser's 400 \
             frames; 3.97-3.98 s on the DSP): {:?}",
            none.as_ref().map(|h| (ngfxe_digest::HexUpper(&h.0).to_string(), h.1))
        ),
        none.as_ref()
            .is_some_and(|h| h.0.len() == 4 && h.0[..2] == [0, 2] && (h.1 - 4_000.0).abs() <= 50.0),
    )
}

/// Whether `against-lle` runs the flow `name` (`recorder`, `tag`, `silent`, `dial`): all of them, or those
/// `NGFXE_SPEECH_FLOWS` lists (LLE runs are slow).
fn wanted(name: &str) -> bool {
    ngfxe_tests::knob::list("NGFXE_SPEECH_FLOWS").is_none_or(|v| v.iter().any(|x| x == name))
}

/// The same flows in LLE mode and HLE mode, side by side.
fn against_lle(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    for (name, what, flow, mic) in [
        ("recorder", "the recorder", Flow::Recorder, Some(tone(12.0))),
        ("tag", "a voice tag, a word", Flow::VoiceTag, Some(word())),
        ("silent", "a voice tag, nothing said", Flow::VoiceTag, None),
    ] {
        if !wanted(name) {
            continue;
        }
        let t0 = std::time::Instant::now();
        let lle = run(&image, flow, true, mic.clone())?;
        let t1 = t0.elapsed().as_secs_f64();
        let hle = run(&image, flow, false, mic)?;
        let (sl, sh) = (shape(&lle), shape(&hle));
        let delays = |recs: &[Rec]| -> String {
            let d: Vec<i64> = at_once(recs).iter().map(|&(_, d)| d).collect();
            let (lo, hi) = (
                d.iter().min().copied().unwrap_or(0),
                d.iter().max().copied().unwrap_or(0),
            );
            format!(
                "{} answered at once, {:.3}..{:.3} ms after the take",
                d.len(),
                lo as f64 / STEPS_A_MS as f64,
                hi as f64 / STEPS_A_MS as f64
            )
        };
        say(&format!(
            "{build}: {what} ({t1:.0} s in LLE mode)\n  LLE:{}\n  HLE:{}\n  LLE's recogniser: {}\n  HLE's: {}\n  \
             E8/1D, E8/0B, E8/27 posted and E8/26 taken: LLE {:?}, HLE {:?}\n  LLE: {}\n  HLE: {}",
            dialogue(&lle),
            dialogue(&hle),
            recogniser(&lle),
            recogniser(&hle),
            sl.counts,
            sh.counts,
            delays(&lle),
            delays(&hle)
        ));
        if flow == Flow::Recorder {
            c.ok(
                &format!(
                    "{what}: the recording's E8/1D as many as the DSP's, +-1 (the MCU's own time): {} and {}",
                    sh.counts[0], sl.counts[0]
                ),
                sh.counts[0].abs_diff(sl.counts[0]) <= 1,
            )?;
        }
        compare(what, &lle, &hle, c)?;
    }
    // voice dialling, as in `dialogue_kind`
    if !wanted("dial") {
        return Ok(());
    }
    let t0 = std::time::Instant::now();
    let lle = run_dial(&image, true, Some(word()), &[Some(word()), None])?;
    let t1 = t0.elapsed().as_secs_f64();
    let hle = run_dial(&image, false, Some(word()), &[Some(word()), None])?;
    for (k, what) in ["voice dialling, the tag's word", "voice dialling, nothing said"]
        .into_iter()
        .enumerate()
    {
        let (l, h) = (dial_part(&lle[k]), dial_part(&hle[k]));
        let (nl, nh) = (name_heard(l), name_heard(h));
        let show = |n: &Option<(Vec<u8>, f64, f64)>| {
            n.as_ref()
                .map(|n| format!("[{}] {:.1} ms after E8/11", ngfxe_digest::HexUpper(&n.0), n.1))
        };
        say(&format!(
            "{build}: {what} ({t1:.0} s in LLE mode, both dials)\n  LLE:{}\n  HLE:{}\n  E8/15: LLE {:?}, HLE {:?}",
            dialogue(l),
            dialogue(h),
            show(&nl),
            show(&nh)
        ));
        c.ok(&format!("{what}: E8/15 in both modes"), nl.is_some() && nh.is_some())?;
        let (nl, nh) = (nl.unwrap_or_default(), nh.unwrap_or_default());
        // the score (E8/15's second word): printed, not held
        c.eq(
            &format!("{what}: E8/15's model and whether it matched (its first word)"),
            nh.0.get(..2).map(<[u8]>::to_vec),
            nl.0.get(..2).map(<[u8]>::to_vec),
        )?;
        c.ok(
            &format!(
                "{what}: E8/15 at the DSP's time after E8/11, +-150 ms (the microphone heard ~90 ms later in LLE mode): \
                 {:.1} and {:.1} ms",
                nh.1, nl.1
            ),
            (nh.1 - nl.1).abs() <= 150.0,
        )?;
        compare(what, l, h, c)?;
    }
    Ok(())
}

/// Compares the fields of LLE mode's dialogue `lle` and HLE mode's `hle`.
fn compare(what: &str, lle: &[Rec], hle: &[Rec], c: &mut Checks) -> Result<(), Failed> {
    let (sl, sh) = (shape(lle), shape(hle));
    dsp_answers(&format!("{what}, LLE"), lle, c)?;
    dsp_answers(&format!("{what}, HLE"), hle, c)?;
    c.eq(
        &format!("{what}: the MCU's requests in order"),
        sh.requests.clone(),
        sl.requests.clone(),
    )?;
    c.eq(
        &format!("{what}: the DSP's answers in order"),
        sh.answers.clone(),
        sl.answers.clone(),
    )?;
    c.eq(
        &format!("{what}: the answers' lengths"),
        sh.lengths.clone(),
        sl.lengths.clone(),
    )?;
    c.eq(
        &format!("{what}: E8/1D numbered as the DSP numbers them"),
        sh.frames_numbered,
        sl.frames_numbered,
    )?;
    c.eq(
        &format!("{what}: the frames' headers"),
        sh.frame_heads.clone(),
        sl.frame_heads.clone(),
    )?;
    c.eq(&format!("{what}: E8/27's payload"), sh.taken.clone(), sl.taken.clone())?;
    c.eq(
        &format!("{what}: the refusals' causes"),
        sh.causes.clone(),
        sl.causes.clone(),
    )?;
    let layout = |s: &Shape| -> Vec<(u16, u8)> { s.pieces.iter().map(|p| (p.0, p.1)).collect() };
    c.eq(
        &format!("{what}: the model's pieces: [last] and tid"),
        layout(&sh),
        layout(&sl),
    )
}

// ---------------------------------------------------------------------------------------------------------------

type Body = fn(&str, &mut Checks) -> Result<(), Failed>;

fn main() {
    let mut trials = Vec::new();
    let kinds: [(&str, &str, Body, bool); 2] = [
        (
            "dialogue",
            "HLE mode's speech server answers as the DSP's code: the recorder, a voice tag said and silent, voice dialling",
            dialogue_kind,
            false,
        ),
        (
            "against-lle",
            "the same flows in LLE mode (the DSP's code) and HLE mode, the compared fields equal",
            against_lle,
            true,
        ),
    ];
    for build in builds() {
        for &(kind, what, body, ignored) in &kinds {
            let name = format!("hle_speech {kind} {build}: {what}");
            trials.push(trial::on_die(&name, build, ignored, move |c| body(build, c)));
        }
    }
    trial::run_within_jobs(trials);
}
