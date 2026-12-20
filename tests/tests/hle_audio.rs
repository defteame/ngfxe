// SPDX-License-Identifier: MPL-2.0

//! HLE mode's sound after the synthesiser, as the DSP makes it, on the tested builds' dies (firmware trials; a loud
//! skip without the dies). The machine (the MCU's unmodified boot, built-in landmarks, `--net off --wdt-permissive`)
//! and keys are `lle_sound`'s `tones` flow (power-on with the start-up beep and tune, `5` and `end`, then Menu ›
//! Gallery › Tones › the first tone › Options › Open, heard ~4.6 s and stopped):
//!
//! - `hle` (the firmware tier): HLE mode alone. Every audio set-up (`F3/01`) is answered at its take by one `F3/02`
//!   (length 4, the request's objects swapped, its transaction kept, id 2); the build's layout is found by its digest;
//!   the start-up tune sounds through the DSP's path: on family A through the audio server's stages (the words v4 took
//!   differ from the synthesiser's), on both through v4's gain (the mixer's samples at the DSP's level, a fraction of
//!   the synthesiser's). Each check fails on a model that answers no set-up and passes the synthesiser's words through.
//! - `against-lle` (`--ignored`): a comparison fixed before its first run, the same flow in LLE mode (the reference)
//!   and HLE mode, its criteria numbered as the output prints them. Per song (the start-up tune, the Gallery tone): 1
//!   the audio server's stages' words slice by slice (family A), 2 v4's earpiece words frame by frame, 3 the mixer's
//!   input level and Goertzel gains; then 4 the tones' levels, 5 `F3/02` one for one. 2a and 2b, added after the first
//!   run, refine criterion 2 (v4's arithmetic on LLE's own ring reads; LLE's ring stream against HLE's).
//!
//! It prints steps, counts, levels, dB and offsets: no word, no table's value. `NGFXE_BUILDS` and `NGFXE_AUDIO_BUILDS`
//! (each a comma list) narrow the builds.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::analysis;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_dsp_hle_mdi::audio::v4::{V4, V4Consts};
use ngfxe_dsp_hle_mdi::audio::{SLICE, Tapped, WORDS};
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::uif::codec::{FRAME_WORDS, earpiece_pair};
use ngfxe_mdi::isi;
use ngfxe_mdi::msg::{audio, midi, res};
use ngfxe_mdi::transcript::{Dir, Record, Transcript};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::lle::one_fabric::DspAccess;
use ngfxe_node_upp::lle::{DspObserver, DspStep};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::{Gallery, ProgramFamily};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{transcript, upp};
use ngfxe_tests::sound::{self, CHUNK, Flow, STEPS_A_MS, TONES_BUDGET, codec_of, is, keys};

// --- the builds and the flow ---------------------------------------------------------------------------------------

/// A build, its keys and its audio chain, from its row in `ngfxe_tests::builds::upp` (the DSP program's family, the
/// Gallery's keys, `HleAudio`).
#[derive(Clone, Copy)]
struct Build {
    name: &'static str,
    family_a: bool,
    /// Its keys to the Gallery's tones.
    gallery: Gallery,
    /// Family A: the music path's ring write (the slice after the audio server's stages, before the call runs).
    ring_write: u32,
    /// v4's interpolator's entry (its four samples at XAR2), and whether the build halves them first.
    interp: u32,
    halve: bool,
    /// v4's dither and gain (the build's code's constants): to take the dither off a word.
    dither: i16,
    gain: i16,
}

/// The tested `upp` builds whose DSP program runs on the emulated Lead3 and whose Gallery keys and audio chain are
/// measured.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_AUDIO_BUILDS")
        .upp()
        .into_iter()
        .filter_map(|b| {
            let (g, a) = (b.gallery.as_ref()?, b.hle_audio.as_ref()?);
            Some(Build {
                name: b.name,
                family_a: b.program == Some(ProgramFamily::A),
                gallery: *g,
                ring_write: a.ring_write,
                interp: a.interp,
                halve: a.halve,
                dither: a.dither,
                gain: a.gain,
            })
        })
        .collect()
}

/// A codec frame: 1/8,000 s.
const FRAME_STEPS: u64 = STEPS_A_MS / 8;

/// `lle_sound`'s machine under `dsp`, the keys of its `tones` flow queued.
fn machine(image: &[u8], dsp: DspSetup, b: &Build) -> Result<Box<Assembled>, Failed> {
    sound::machine(image, dsp, &keys(Flow::Tones(b.gallery)).0, None)
}

// --- the runs -------------------------------------------------------------------------------------------------------

/// What a run recorded.
struct Run {
    transcript: Transcript,
    /// The mixer's rendered output from tick 0 (16 kHz).
    pcm: Vec<i16>,
    /// HLE mode: the audio path's tap, and v4's constants as the path read them.
    tap: Vec<Tapped>,
    v4: V4Consts,
    /// LLE mode: every codec frame's five earpiece words, with the frame's end tick.
    frames: Vec<(u64, [i16; FRAME_WORDS])>,
    /// LLE mode, family A: the slices at the music path's ring write, with the step.
    slices: Vec<(u64, [i16; SLICE])>,
    /// LLE mode: the four samples v4's interpolator took from its ring, with the step.
    reads: Vec<(u64, [i16; 4])>,
    wall: f64,
}

/// LLE mode's watch, before each instruction: family A's slices at the music path's ring write (at XAR5), and the four
/// samples v4's interpolator takes (at XAR2).
struct RingWatch {
    pc: u32,
    interp: u32,
    got: Shared<[i16; SLICE]>,
    reads: Shared<[i16; 4]>,
}

/// A watch's records with their steps, read by the run afterwards.
type Shared<T> = Arc<Mutex<Vec<(u64, T)>>>;

fn words_at(fab: &Fab, base: u32, out: &mut [i16]) {
    for (k, w) in out.iter_mut().enumerate() {
        let mut b = [0u8; 2];
        let _ = fab.dsp_peek_program(2 * (base + k as u32), &mut b);
        *w = i16::from_be_bytes(b);
    }
}

impl DspObserver<Fab> for RingWatch {
    fn step(&mut self, core: &ngfxe_cpu_c55x::Lead3<Fab>, fab: &Fab, _: &[DspAccess], how: DspStep) {
        if how != DspStep::Ran {
            return;
        }
        let r = core.regs();
        let xar = |i: usize| u32::from(r.arh[i]) << 16 | u32::from(r.ar[i]);
        if self.pc != 0 && r.pc == self.pc {
            let mut s = [0i16; SLICE];
            words_at(fab, xar(5), &mut s);
            self.got
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((fab.ctx().steps, s));
        } else if r.pc == self.interp {
            let mut s = [0i16; 4];
            words_at(fab, xar(2), &mut s);
            self.reads
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((fab.ctx().steps, s));
        }
    }
}

fn run(image: &[u8], dsp: DspSetup, b: &Build, budget: u64) -> Result<Run, Failed> {
    let lle = matches!(dsp, DspSetup::Lle);
    let mut a = machine(image, dsp, b)?;
    let ring = Arc::new(Mutex::new(Vec::new()));
    let reads = Arc::new(Mutex::new(Vec::new()));
    if lle {
        let _ = upp(&mut a).observe_dsp(Some(Box::new(RingWatch {
            pc: b.ring_write,
            interp: b.interp,
            got: Arc::clone(&ring),
            reads: Arc::clone(&reads),
        })));
    }
    if !lle {
        let d = upp(&mut a)
            .fab_mut()
            .devs_mut()
            .dsp_mut()
            .hle_mut()
            .ok_or_else(|| fail("no HLE"))?;
        d.audio_server.tap.0 = Some(Vec::new());
    }
    let mut r = BasicRunner {
        quiet: true,
        keep_pcm: true,
        ..BasicRunner::default()
    };
    let t0 = std::time::Instant::now();
    let mut frames = Vec::new();
    let mut at = 0u64;
    loop {
        let k = if lle {
            upp(&mut a).fab().devs().lle().map(|l| l.codec.clone())
        } else {
            None
        };
        let st = match k {
            Some(k) if k.on => {
                let due = k.due();
                let st = a.machine.run(&mut r, due - 1);
                let k = codec_of(&mut a);
                let mut w = [0i16; FRAME_WORDS];
                for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
                    *x = k.tx[j] as i16;
                }
                if matches!(st, RunStop::Reached) {
                    let st = a.machine.run(&mut r, due);
                    frames.push((due, w));
                    at = due;
                    st
                } else {
                    st
                }
            }
            _ => {
                at = (at + CHUNK).min(budget);
                a.machine.run(&mut r, at)
            }
        };
        r.lines.clear();
        if !matches!(st, RunStop::Reached) || at >= budget {
            break;
        }
    }
    upp(&mut a).audio_render(|p| r.pcm.extend_from_slice(p));
    let wall = t0.elapsed().as_secs_f64();
    let _ = upp(&mut a).observe_dsp(None);
    let mut bytes = Vec::new();
    let transcript = transcript(&mut a, &mut bytes)?;
    let (tap, v4) = if lle {
        (Vec::new(), V4Consts::default())
    } else {
        let d = upp(&mut a)
            .fab_mut()
            .devs_mut()
            .dsp_mut()
            .hle_mut()
            .ok_or_else(|| fail("no HLE"))?;
        (d.audio_server.tap.0.take().unwrap_or_default(), d.audio_server.v4.k)
    };
    let slices = std::mem::take(&mut *ring.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    let reads = std::mem::take(&mut *reads.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    Ok(Run {
        transcript,
        pcm: std::mem::take(&mut r.pcm),
        tap,
        v4,
        frames,
        slices,
        reads,
        wall,
    })
}

// --- the analysis ---------------------------------------------------------------------------------------------------

/// A song: its play's take and its end (`E9/14` posted), ticks.
#[derive(Clone, Copy, Debug)]
struct Song {
    play: u64,
    end: u64,
}

fn songs(t: &Transcript) -> Vec<Song> {
    let recs: Vec<&Record> = t.records().collect();
    let mut out = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        if !is(r, Dir::M2d, res::DSP_MIDI, midi::PLAY) {
            continue;
        }
        let end = recs[i..]
            .iter()
            .find(|x| is(x, Dir::D2m, res::DSP_MIDI, midi::ENDED))
            .map_or(u64::MAX, |x| x.at);
        out.push(Song { play: r.at, end });
    }
    out
}

/// The mixer's two samples a frame from its five words and the frame before (the codec model's, `earpiece_pair`).
fn to_mixer(frames: &[[i16; FRAME_WORDS]]) -> Vec<f64> {
    let mut prev = [0i32; FRAME_WORDS];
    let mut out = Vec::with_capacity(2 * frames.len());
    for f in frames {
        let cur: [i32; FRAME_WORDS] = core::array::from_fn(|k| i32::from(f[k]));
        out.extend(earpiece_pair(&prev, &cur).map(f64::from));
        prev = cur;
    }
    out
}

/// HLE mode's v4 keeps its own copy of the codec model's earpiece arithmetic (the HLE may not reach the IP blocks'
/// models); it gives what [`earpiece_pair`] gives over the same words, frame by frame, music alone and halved under a
/// tone, from silence on, over a stride through the whole 16-bit range. No die needed.
fn v4_mixer_pair_is_the_codec_models() -> Result<(), Failed> {
    let mut frames = 0usize;
    for tone in [false, true] {
        let mut v = V4::default();
        let x: Vec<i16> = (0..4000i32).map(|i| ((i * 7919) % 65_536 - 32_768) as i16).collect();
        let (mut out, mut words) = (vec![0i16; x.len()], vec![0i16; x.len() * 5 / 2]);
        v.run(&x, tone, &mut out, Some(&mut words));
        let mut prev = [0i32; FRAME_WORDS];
        for (k, f) in words.chunks_exact(FRAME_WORDS).enumerate() {
            let cur: [i32; FRAME_WORDS] = core::array::from_fn(|j| i32::from(f[j]));
            let want = earpiece_pair(&prev, &cur).map(|y| y as i16);
            if out[2 * k..2 * k + 2] != want {
                return Err(fail(format!(
                    "frame {k}, tone {tone}: v4's {:?}, the codec model's {want:?}",
                    &out[2 * k..2 * k + 2]
                )));
            }
            prev = cur;
            frames += 1;
        }
    }
    say(&format!(
        "hle_audio v4: {frames} frames, the mixer's pair the codec model's in each"
    ));
    Ok(())
}

/// Whether a frame's words are the dither alone (`±d·gain`, alternating).
fn dither_alone(f: &[i16; FRAME_WORDS], b: &Build) -> bool {
    let p = ((2 * i64::from(b.dither) * i64::from(b.gain)) >> 16) as i16;
    let n = ((2 * -i64::from(b.dither) * i64::from(b.gain)) >> 16) as i16;
    f.iter().all(|&w| w == p || w == n)
}

/// The gain between two series at `f` Hz (dB): the mean Goertzel power of Hann-windowed 20 ms blocks.
fn gain_between(a: &[f64], b: &[f64], rate: f64, f: f64) -> f64 {
    let pw = |x: &[f64]| -> f64 {
        let n = (rate * 0.020) as usize;
        let blocks: Vec<f64> = x
            .chunks_exact(n)
            .map(|c| analysis::power_at(&analysis::hann(c), rate, f) / (n * n) as f64)
            .collect();
        blocks.iter().sum::<f64>() / blocks.len().max(1) as f64
    };
    analysis::db(pw(b) / pw(a).max(1e-30))
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

// --- the trials ----------------------------------------------------------------------------------------------------

/// HLE mode alone: `F3/02` for every `F3/01`; the layout found; the start-up tune through the DSP's path.
#[allow(
    clippy::disallowed_methods,
    reason = "the trial's levels in dB (a power ratio): a test's analysis in floating point, never the machine's"
)]
fn hle(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let run = run(&image, DspSetup::Hle, b, 230_000_000)?;
    let recs: Vec<&Record> = run.transcript.records().collect();
    let setups: Vec<&&Record> = recs
        .iter()
        .filter(|r| is(r, Dir::M2d, res::DSP_AUDIO, audio::SETUP))
        .collect();
    let answers: Vec<&&Record> = recs
        .iter()
        .filter(|r| is(r, Dir::D2m, res::DSP_AUDIO, audio::SETUP_ANSWER))
        .collect();
    say(&format!(
        "{}: hle_audio hle: {} set-up(s), {} F3/02; {} slice(s) through the path in {:.0} s",
        b.name,
        setups.len(),
        answers.len(),
        run.tap.len(),
        run.wall
    ));
    c.ok("a set-up taken", !setups.is_empty())?;
    c.eq("one F3/02 for each F3/01", answers.len(), setups.len())?;
    for (s, a) in setups.iter().zip(&answers) {
        let (q, p) = (&s.bytes, &a.bytes);
        c.eq("F3/02's length", (p[isi::OFF_LEN_HI], p[isi::OFF_LEN_LO]), (0, 4))?;
        c.eq(
            "F3/02's objects: the request's swapped",
            (p[isi::OFF_RECV_OBJ], p[isi::OFF_SEND_OBJ]),
            (q[isi::OFF_SEND_OBJ], q[isi::OFF_RECV_OBJ]),
        )?;
        c.eq("F3/02's transaction: the request's", p[isi::OFF_TID], q[isi::OFF_TID])?;
        c.ok(
            "F3/02 at the set-up's take (within 5 ms)",
            a.at.abs_diff(s.at) < 5 * STEPS_A_MS,
        )?;
    }
    // the start-up tune: the first song
    let song = *songs(&run.transcript).first().ok_or_else(|| fail("no song played"))?;
    let tapped: Vec<&Tapped> = run
        .tap
        .iter()
        .filter(|t| t.at > song.play && t.at <= song.end + 30 * STEPS_A_MS)
        .collect();
    c.ok("the start-up tune through the DSP's path", tapped.len() > 400)?;
    let sounding: Vec<&&Tapped> = tapped.iter().filter(|t| t.slice.iter().any(|&w| w != 0)).collect();
    // v4's gain: the mixer's samples a fraction of the words v4 took (the gain and the interpolator: −9.4 dB on
    // family A, −8.4 dB on family B)
    let (mut sl, mut mx) = (Vec::new(), Vec::new());
    for t in &sounding {
        sl.extend(t.slice.iter().map(|&w| f64::from(w)));
        mx.extend(t.pcm.iter().map(|&w| f64::from(w)));
    }
    let ratio = analysis::db((rms(&mx) / rms(&sl).max(1e-9)).powi(2));
    say(&format!(
        "  the start-up tune: {} slice(s), {} sounding; the mixer's samples {ratio:+.2} dB under the words v4 took",
        tapped.len(),
        sounding.len()
    ));
    c.ok(
        "the mixer's samples at v4's level (−11 … −7 dB under the words it took)",
        (-11.0..=-7.0).contains(&ratio),
    )?;
    Ok(())
}

/// A check's label and verdict: equal.
fn eq3<T: PartialEq + std::fmt::Debug>(label: &str, a: T, b: T) -> (String, bool) {
    let ok = a == b;
    (
        if ok {
            label.to_owned()
        } else {
            format!("{label} ({a:?} against {b:?})")
        },
        ok,
    )
}

/// A check's label and verdict.
fn ok2(label: &str, ok: bool) -> (String, bool) {
    (label.to_owned(), ok)
}

/// The pre-registered comparison.
#[allow(
    clippy::large_stack_frames,
    reason = "a trial's frame: the two runs' records beside the models' states and their slices, some 29 KiB; the \
              trial's thread has its 1 MiB at least"
)]
#[allow(
    clippy::disallowed_methods,
    reason = "the trial's levels in dB (a power ratio): a test's analysis in floating point, never the machine's"
)]
fn against_lle(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let mut checks: Vec<(String, bool)> = Vec::new();
    let image = read_image(b.name)?;
    let h = run(&image, DspSetup::Hle, b, TONES_BUDGET)?;
    let l = run(&image, DspSetup::Lle, b, TONES_BUDGET)?;
    let (hs, ls) = (songs(&h.transcript), songs(&l.transcript));
    let mut out = format!(
        "{}: hle_audio against-lle: HLE {:.0} s, LLE {:.0} s; songs HLE {}, LLE {}; LLE frames {}, ring writes {}; HLE \
         slices {}",
        b.name,
        h.wall,
        l.wall,
        hs.len(),
        ls.len(),
        l.frames.len(),
        l.slices.len(),
        h.tap.len()
    );
    checks.push(eq3("the same songs played in both modes", hs.len(), ls.len()));
    // v4's state carries from song to song, so the trial's models run over every slice and read in order:
    // criterion 2's re-run over HLE's slices, 2a's over LLE's reads
    let mut v_re = V4 {
        k: h.v4,
        ..V4::default()
    };
    let mut v_2a = v_re;
    let (mut t_next, mut r_next) = (0usize, 0usize);
    for (si, (hsong, lsong)) in hs.iter().zip(&ls).enumerate() {
        let name = if si == 0 {
            "the start-up tune"
        } else {
            "the Gallery tone"
        };
        // the song's slices, ring writes and frames: from its play to its end, and a slice after
        let hsl: Vec<&Tapped> = h
            .tap
            .iter()
            .filter(|t| t.at > hsong.play && t.at <= hsong.end.saturating_add(30 * STEPS_A_MS))
            .collect();
        let _ = write!(out, "\n  {name}: HLE {} slice(s)", hsl.len());
        // criterion 1: the stages' words (family A)
        if b.family_a {
            let lsl: Vec<&(u64, [i16; SLICE])> = l
                .slices
                .iter()
                .filter(|(t, _)| *t > lsong.play && *t <= lsong.end.saturating_add(30 * STEPS_A_MS))
                .collect();
            // aligned at the first slice not silent in each
            let hf = hsl.iter().position(|t| t.slice.iter().any(|&w| w != 0));
            let lf = lsl.iter().position(|(_, s)| s.iter().any(|&w| w != 0));
            let (Some(hf), Some(lf)) = (hf, lf) else {
                return Err(fail(format!("{name}: no sounding slice")));
            };
            let n = (hsl.len() - hf).min(lsl.len() - lf);
            let mut same = 0usize;
            let mut first_diff = None;
            for k in 0..n {
                if hsl[hf + k].slice == lsl[lf + k].1 {
                    same += 1;
                } else if first_diff.is_none() {
                    let d = (0..SLICE)
                        .find(|&i| hsl[hf + k].slice[i] != lsl[lf + k].1[i])
                        .unwrap_or(0);
                    first_diff = Some((k, d, hsl[hf + k].slice[d], lsl[lf + k].1[d]));
                }
            }
            let _ = write!(
                out,
                "; criterion 1 (the stages' words): LLE {} ring write(s), the first sounding HLE {hf} and LLE {lf}; {same} \
                 of {n} slices identical",
                lsl.len()
            );
            if let Some((k, d, hw, lw)) = first_diff {
                let _ = write!(
                    out,
                    " (the first that differs: slice {k}, word {d}: HLE {hw}, LLE {lw})"
                );
            }
            checks.push(eq3(
                &format!("criterion 1, {name}: the stages' words, every slice"),
                same,
                n,
            ));
        }
        // criterion 2: v4's words; aligned at the first frame not the dither alone
        let hw: Vec<[i16; FRAME_WORDS]> = hsl
            .iter()
            .flat_map(|t| {
                t.words
                    .chunks_exact(FRAME_WORDS)
                    .map(|f| core::array::from_fn(|k| f[k]))
            })
            .collect();
        let lfr: Vec<&(u64, [i16; FRAME_WORDS])> = l
            .frames
            .iter()
            .filter(|(t, _)| *t > lsong.play && *t <= lsong.end.saturating_add(60 * STEPS_A_MS))
            .collect();
        let hf = hw.iter().position(|f| !dither_alone(f, b));
        let lf = lfr.iter().position(|(_, f)| !dither_alone(f, b));
        let (Some(hf), Some(lf)) = (hf, lf) else {
            return Err(fail(format!("{name}: no sounding frame")));
        };
        let n = (hw.len() - hf).min(lfr.len() - lf);
        let tones: Vec<(u64, u64)> = tone_spans(&l.transcript);
        let compare = |hw: &[[i16; FRAME_WORDS]]| {
            let (mut same, mut compared, mut left_out) = (0usize, 0usize, 0usize);
            let mut first_diff = None;
            for k in 0..n {
                let at = lfr[lf + k].0;
                if tones.iter().any(|&(a, e)| at > a && at <= e) {
                    left_out += 1;
                    continue;
                }
                compared += 1;
                if hw[hf + k] == lfr[lf + k].1 {
                    same += 1;
                } else if first_diff.is_none() {
                    first_diff = Some((k, hw[hf + k], lfr[lf + k].1));
                }
            }
            (same, compared, left_out, first_diff)
        };
        let (mut same, compared, left_out, mut first_diff) = compare(&hw);
        let _ = write!(
            out,
            "\n    criterion 2 (v4's words): the first sounding frame HLE {hf}, LLE {lf}; {same} of {compared} frames \
             identical ({left_out} left out: a tone)"
        );
        // HLE's slices through v4 again, its state carried over the slices before the song
        let first = h.tap.partition_point(|t| t.at <= hsong.play);
        let (mut pcm, mut words) = ([0i16; SLICE], [0i16; WORDS]);
        for t in h.tap.get(t_next..first).unwrap_or(&[]) {
            v_re.run(&t.slice, false, &mut pcm, Some(&mut words));
        }
        let mut v = v_re;
        let mut again = Vec::with_capacity(hw.len());
        for t in &hsl {
            v_re.run(&t.slice, false, &mut pcm, Some(&mut words));
            again.extend_from_slice(&words);
        }
        t_next = first + hsl.len();
        let _ = write!(
            out,
            "; v4 again on HLE's slices: {}",
            if again.chunks_exact(WORDS).zip(&hsl).all(|(a, t)| a == t.words) {
                "HLE's words"
            } else {
                "not HLE's words"
            }
        );
        // the dither's other phase: the same, its sign flipped at the song's first slice
        v.plus = !v.plus;
        let mut hw2 = Vec::with_capacity(hw.len());
        for t in &hsl {
            v.run(&t.slice, false, &mut pcm, Some(&mut words));
            hw2.extend(
                words
                    .chunks_exact(FRAME_WORDS)
                    .map(|f| -> [i16; FRAME_WORDS] { core::array::from_fn(|k| f[k]) }),
            );
        }
        if same != compared {
            let r2 = compare(&hw2);
            let _ = write!(out, "; with the dither's other phase {} of {}", r2.0, r2.1);
            if r2.0 > same {
                (same, first_diff) = (r2.0, r2.3);
            }
        }
        if let Some((k, hv, lv)) = first_diff {
            let _ = write!(out, " (the first that differs: frame {k}: HLE {hv:?}, LLE {lv:?})");
        }
        // criterion 3: the mixer's input over the frames compared
        let hm = to_mixer(&hw[hf..hf + n]);
        let lm = to_mixer(&lfr[lf..lf + n].iter().map(|x| x.1).collect::<Vec<_>>());
        let lvl = analysis::db((rms(&hm) / rms(&lm).max(1e-9)).powi(2));
        let _ = write!(
            out,
            "\n    criterion 3 (the mixer's input): rms HLE {:.1}, LLE {:.1}, {lvl:+.3} dB;",
            rms(&hm),
            rms(&lm)
        );
        let mut worst = lvl.abs();
        for f in [250.0, 1_000.0, 2_000.0, 4_000.0] {
            let g = gain_between(&lm, &hm, 16_000.0, f);
            worst = worst.max(g.abs());
            let _ = write!(out, " {f:.0} Hz {g:+.3} dB;");
        }
        // the offset: HLE's word against LLE's (ticks), from the first sounding frames
        let hat = hsl.get(hf / (WORDS / FRAME_WORDS)).map_or(0, |t| t.at);
        let _ = write!(
            out,
            " the offset HLE − LLE at the first sounding frame {:.1} ms",
            (hat as f64 - lfr[lf].0 as f64) / STEPS_A_MS as f64
        );
        // the pre-registered verdicts, reported only (LLE mode's ring underflows, its own timing, break them); the
        // checks are the refined criteria
        let tol = if same == compared { 0.1 } else { 0.5 };
        let _ = write!(
            out,
            "\n    as pre-registered: criterion 2 {}, criterion 3 {} (±{tol} dB: {worst:.3})",
            if same == compared { "met" } else { "not met" },
            if worst <= tol { "met" } else { "not met" }
        );
        // 2a: the model's v4 given the four samples LLE's v4 took from its ring, against LLE's words of the two
        // frames that follow each read
        let r0 = l.reads.partition_point(|(t, _)| *t <= lsong.play);
        let r1 = l
            .reads
            .partition_point(|(t, _)| *t <= lsong.end.saturating_add(60 * STEPS_A_MS));
        let rd: Vec<&(u64, [i16; 4])> = l.reads.get(r0..r1).unwrap_or(&[]).iter().collect();
        let v = &mut v_2a;
        for r in l.reads.get(r_next..r0).unwrap_or(&[]) {
            let x: [i16; 4] = if b.halve { r.1.map(|s| s.wrapping_shl(1)) } else { r.1 };
            let (mut pcm, mut words) = ([0i16; 4], [0i16; 2 * FRAME_WORDS]);
            v.run(&x, false, &mut pcm, Some(&mut words));
        }
        r_next = r1;
        // each read's two frames: the first ending within a frame after it and the one after that. A read with no
        // frame so close is counted, not compared: the codec model's path unpowered, or its frames started after the
        // read, the first holding the read's last five words, where the dither's phase would be taken a frame off
        // (the 6220 04.08's Gallery tone). So is a frame after the song's stop (`E9/14`), the DSP's once the music
        // path is off, not v4's music
        let (mut a_same, mut a_n, mut a_left, mut a_unframed, mut a_after, mut a_first) =
            (0usize, 0usize, 0usize, 0usize, 0usize, None);
        let mut lle_frame_of_read: Vec<Option<usize>> = Vec::with_capacity(rd.len());
        let mut phased = false;
        for r in &rd {
            let fi = l.frames.partition_point(|(t, _)| *t <= r.0);
            let framed = fi + 1 < l.frames.len()
                && l.frames[fi].0 - r.0 <= FRAME_STEPS
                && l.frames[fi + 1].0 - l.frames[fi].0 < 2 * FRAME_STEPS;
            let x: [i16; 4] = if b.halve { r.1.map(|s| s.wrapping_shl(1)) } else { r.1 };
            let (mut pcm, mut words) = ([0i16; 4], [0i16; 2 * FRAME_WORDS]);
            if framed && !phased {
                // the dither's phase: LLE's, at the first read with its frames
                phased = true;
                let v0 = *v;
                v.run(&x, false, &mut pcm, Some(&mut words));
                if words[..FRAME_WORDS] != l.frames[fi].1 {
                    *v = v0;
                    v.plus = !v.plus;
                    v.run(&x, false, &mut pcm, Some(&mut words));
                }
            } else {
                v.run(&x, false, &mut pcm, Some(&mut words));
            }
            if !framed {
                a_unframed += 1;
                lle_frame_of_read.push(None);
                continue;
            }
            lle_frame_of_read.push(Some(fi));
            for (k, f) in [&l.frames[fi], &l.frames[fi + 1]].iter().enumerate() {
                if f.0 > lsong.end {
                    a_after += 1;
                    continue;
                }
                if tones.iter().any(|&(a, e)| f.0 > a && f.0 <= e) {
                    a_left += 1;
                    continue;
                }
                a_n += 1;
                if words[FRAME_WORDS * k..FRAME_WORDS * (k + 1)] == f.1 {
                    a_same += 1;
                } else if a_first.is_none() {
                    let mw: [i16; FRAME_WORDS] = core::array::from_fn(|j| words[FRAME_WORDS * k + j]);
                    let since = tones
                        .iter()
                        .filter(|&&(a, _)| a < f.0)
                        .map(|&(_, e)| f.0.saturating_sub(e))
                        .min();
                    a_first = Some((fi + k, mw, f.1, since.map(|d| d as f64 / STEPS_A_MS as f64)));
                }
            }
        }
        let _ = write!(
            out,
            "\n    2a (v4's arithmetic on LLE's own ring reads): {} read(s) ({a_unframed} without their frames), {a_same} of \
             {a_n} frames identical ({a_left} left out: a tone; {a_after} after the song's stop)",
            rd.len()
        );
        if let Some((k, mw, lw, since)) = a_first {
            let _ = write!(
                out,
                " (the first that differs: LLE frame {k}: the model {mw:?}, LLE {lw:?}; the last tone's off {since:?} ms before)"
            );
        }
        checks.push(eq3(
            &format!("2a, {name}: v4's words from LLE's own ring reads, every frame"),
            a_same,
            a_n,
        ));
        // and 2a compares nearly all: at most 16 reads without their frames, at least 99 % of the reads' frames
        let written = 2 * rd.len();
        checks.push(ok2(
            &format!(
                "2a, {name}: {a_n} of the reads' {written} frames compared (99 % at least), {a_unframed} of {} reads \
                 without their frames (16 at most)",
                rd.len()
            ),
            100 * a_n >= 99 * written && a_unframed <= 16,
        ));
        // 2b: LLE's ring stream against HLE's (the words v4 took), sample by sample
        let hs: Vec<i16> = hsl
            .iter()
            .flat_map(|t| t.slice.iter().map(|&x| if b.halve { x >> 1 } else { x }))
            .collect();
        let ls: Vec<i16> = rd.iter().flat_map(|r| r.1).collect();
        let (h0, l0) = (hs.iter().position(|&x| x != 0), ls.iter().position(|&x| x != 0));
        let (Some(h0), Some(l0)) = (h0, l0) else {
            return Err(fail(format!("{name}: no sounding sample")));
        };
        let m = (hs.len() - h0).min(ls.len() - l0);
        let run_len = (0..m).find(|&k| hs[h0 + k] != ls[l0 + k]).unwrap_or(m);
        let stale = if run_len < m {
            (0..m - run_len)
                .take_while(|&k| {
                    let j = h0 + run_len + k;
                    j >= 300 && ls[l0 + run_len + k] == hs[j - 300]
                })
                .count()
        } else {
            0
        };
        let _ = write!(
            out,
            "\n    2b (LLE's ring against HLE's stream): the first sounding sample HLE {h0}, LLE {l0}; identical for {run_len} \
             of {m} samples ({:.3} s)",
            run_len as f64 / 16_000.0
        );
        if run_len < m {
            let _ = write!(
                out,
                "; then LLE's v4 re-read {stale} sample(s) 300 back (its ring's underflow: LLE mode's timing)"
            );
        }
        checks.push(ok2(
            &format!("2b, {name}: LLE's ring the model's stream until LLE's first underflow"),
            run_len == m || stale > 0,
        ));
        // 3b: criterion 3 over the span 2b finds identical, on the frames of the reads it covers
        let reads_ok = run_len / 4;
        let first_read = l0 / 4;
        if reads_ok > 50 && first_read + reads_ok <= lle_frame_of_read.len() {
            // pair by pair: LLE's two frames after each read, HLE's two of the same four samples (its groups start at
            // the song's first sample; the streams' offset a multiple of 4), in the dither's phase LLE's show (the
            // phase is the model's choice [S])
            let pairs = |hw: &[[i16; FRAME_WORDS]]| {
                let (mut hp, mut lp) = (Vec::new(), Vec::new());
                for (i, fr) in lle_frame_of_read.iter().enumerate().skip(first_read).take(reads_ok) {
                    let j = 4 * i + h0 - l0;
                    let hfr = 2 * (j / 4);
                    if hfr + 1 >= hw.len() {
                        break;
                    }
                    let Some(lfr0) = *fr else {
                        continue;
                    };
                    hp.extend([hw[hfr], hw[hfr + 1]]);
                    lp.extend([l.frames[lfr0].1, l.frames[lfr0 + 1].1]);
                }
                let same = hp.iter().zip(&lp).filter(|(a, b)| a == b).count();
                (hp, lp, same)
            };
            let (a, b2) = (pairs(&hw), pairs(&hw2));
            let (phase, (hp, lp, same_3b)) = if b2.2 > a.2 { ("the other", b2) } else { ("HLE's", a) };
            let nfr = hp.len();
            let hm = to_mixer(&hp);
            let lm = to_mixer(&lp);
            let lvl = analysis::db((rms(&hm) / rms(&lm).max(1e-9)).powi(2));
            let mut worst = lvl.abs();
            let _ = write!(
                out,
                "\n    3b (the mixer's input over 2b's span, {nfr} frames; the dither's phase {phase}; {same_3b} frames \
                 identical): {lvl:+.3} dB;"
            );
            for f in [250.0, 1_000.0, 2_000.0, 4_000.0] {
                let g = gain_between(&lm, &hm, 16_000.0, f);
                worst = worst.max(g.abs());
                let _ = write!(out, " {f:.0} Hz {g:+.3} dB;");
            }
            checks.push(ok2(
                &format!("3b, {name}: the mixer's level and gains over 2b's span within ±0.1 dB ({worst:.3})"),
                worst <= 0.1,
            ));
        }
    }
    // criterion 4: the tones' levels at the mixer (the rendered output while only the tone sounds)
    let _ = write!(out, "\n  criterion 4 (the tones' levels, HLE against LLE):");
    let ht = tone_levels(&h);
    let lt = tone_levels(&l);
    for (i, (hv, lv)) in ht.iter().zip(&lt).enumerate() {
        let _ = write!(out, "\n    tone {i} ({:.1} Hz …):", hv.0.first().map_or(0.0, |x| x.0));
        for ((f, ha), (_, la)) in hv.0.iter().zip(&lv.0) {
            let _ = write!(
                out,
                " {f:.1} Hz HLE {ha:.1} LLE {la:.1} ({:+.2} dB);",
                analysis::db((ha / la.max(1e-9)).powi(2))
            );
        }
        if i == 0 {
            let (ha, la) = (hv.0[0].1, lv.0[0].1);
            let d = analysis::db((ha / la.max(1e-9)).powi(2));
            checks.push(ok2(
                &format!("criterion 4: the start-up beep within ±0.5 dB ({d:+.2})"),
                d.abs() <= 0.5,
            ));
        }
    }
    // criterion 5: F3/02 one for one in HLE mode
    let f301 = h
        .transcript
        .records()
        .filter(|r| is(r, Dir::M2d, res::DSP_AUDIO, audio::SETUP))
        .count();
    let f302 = h
        .transcript
        .records()
        .filter(|r| is(r, Dir::D2m, res::DSP_AUDIO, audio::SETUP_ANSWER))
        .count();
    let l301 = l
        .transcript
        .records()
        .filter(|r| is(r, Dir::M2d, res::DSP_AUDIO, audio::SETUP))
        .count();
    let l302 = l
        .transcript
        .records()
        .filter(|r| is(r, Dir::D2m, res::DSP_AUDIO, audio::SETUP_ANSWER))
        .count();
    let _ = write!(
        out,
        "\n  criterion 5: HLE {f301} F3/01, {f302} F3/02; LLE {l301}, {l302}"
    );
    checks.push(eq3(
        "criterion 5: HLE mode answers every F3/01 with one F3/02",
        f302,
        f301,
    ));
    say(&out);
    for (label, ok) in checks {
        c.ok(&label, ok)?;
    }
    Ok(())
}

/// The spans of every `F3/00` tone (its take to the next `F3/00`), ticks.
fn tone_spans(t: &Transcript) -> Vec<(u64, u64)> {
    let recs: Vec<&Record> = t
        .records()
        .filter(|r| is(r, Dir::M2d, res::DSP_AUDIO, audio::TONE))
        .collect();
    recs.iter()
        .enumerate()
        .filter(|(_, r)| r.bytes.get(isi::OFF_MSG_ID + 2).is_some_and(|b| b & 1 != 0))
        .map(|(i, r)| (r.at, recs.get(i + 1).map_or(r.at + 2_600_000, |n| n.at)))
        .collect()
}

/// Each tone's components' amplitudes in the mixer's rendered output: (Hz, amplitude) per component.
struct ToneLevel(Vec<(f64, f64)>);

fn tone_levels(r: &Run) -> Vec<ToneLevel> {
    let recs: Vec<&Record> = r
        .transcript
        .records()
        .filter(|x| is(x, Dir::M2d, res::DSP_AUDIO, audio::TONE))
        .collect();
    let mut out = Vec::new();
    for (i, rec) in recs.iter().enumerate() {
        let p = |k: usize| rec.bytes.get(isi::OFF_MSG_ID + 1 + k).copied().unwrap_or(0);
        if p(1) & 1 == 0 {
            continue;
        }
        let asked: Vec<f64> = (0..4)
            .map(|c| f64::from(u16::from_be_bytes([p(4 + 2 * c), p(5 + 2 * c)])) / 4.0)
            .filter(|&f| f > 0.0)
            .collect();
        let next = recs.get(i + 1).map_or(rec.at + 2_600_000, |n| n.at);
        let (a, b) = (rec.at + 15 * STEPS_A_MS, next.saturating_sub(5 * STEPS_A_MS));
        // the mixer's samples: 16 kHz from tick 0, 1,625 ticks a sample
        let (sa, sb) = ((a / 1625) as usize, (b / 1625) as usize);
        let Some(x) = r.pcm.get(sa..sb.min(r.pcm.len())) else {
            continue;
        };
        if x.len() < 400 {
            continue;
        }
        let xs: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
        let h = analysis::hann(&xs);
        out.push(ToneLevel(
            asked
                .iter()
                .map(|&f| (f, 4.0 * analysis::power_at(&h, 16_000.0, f).sqrt() / xs.len() as f64))
                .collect(),
        ));
    }
    out
}

type Body = fn(&Build, &mut Checks) -> Result<(), Failed>;

fn main() {
    let mut trials = Vec::new();
    let kinds: [(&str, &str, Body, bool); 2] = [
        (
            "hle",
            "HLE mode answers every audio set-up with F3/02 and sounds the start-up tune through the DSP's path",
            hle,
            false,
        ),
        (
            "against-lle",
            "the pre-registered comparison: the stages' words, v4's words, the mixer's level, the tones, F3/02",
            against_lle,
            true,
        ),
    ];
    for b in builds() {
        for &(kind, what, body, ignored) in &kinds {
            let name = format!("hle_audio {kind} {}: {what}", b.name);
            trials.push(trial::on_die(&name, b.name, ignored, move |c| body(&b, c)));
        }
    }
    trials.push(trial::Trial::test(
        "hle_audio v4: the mixer's two samples a frame are the codec model's",
        v4_mixer_pair_is_the_codec_models,
    ));
    trial::run_within_jobs(trials);
}
