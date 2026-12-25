// SPDX-License-Identifier: MPL-2.0

//! One (scenario, build) run, phase by phase ([`run_job`]), and its inputs: the camera's still scene, the microphone's
//! word, the RTC file moved into the past.
//!
//! Each phase is a new `ngfxe run` process (this binary again, with the phase's options) whose output the report's
//! rules read, so every run starts from its files alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use ngfxe_host::wav;

use super::defs::{self, Defs, Scenario, Status};
use super::midlets;
use super::report::{self, Parsed, Rules};
use super::start::{self, Start};

/// A finished process: its exit code (-1 when it had none) and its streams as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// The exit code.
    pub code: i32,
    /// stdout.
    pub out: String,
    /// stderr.
    pub err: String,
}

/// A process's output as text: each byte one character (the firmware's text is printed byte for byte), and every line
/// ending `\n` (`\r\n` and a lone `\r` too).
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\r' {
            s.push('\n');
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
        } else {
            s.push(char::from(b));
        }
        i += 1;
    }
    s
}

/// Runs `exe` with `args` (its stdin empty), the streams captured.
///
/// # Errors
/// The process cannot be started.
pub(crate) fn run_process(exe: &Path, args: &[String]) -> Result<Ran, String> {
    let o = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    Ok(Ran {
        code: o.status.code().unwrap_or(-1),
        out: decode(&o.stdout),
        err: decode(&o.stderr),
    })
}

/// `{scene}`: a still picture for the camera (`--camera {scene}`), the same on every run (the default test card moves a
/// square every frame). Synthetic: eight colour bars over a grey ramp, as a binary PPM ([`write_scene`] makes it
/// 176 × 144).
#[must_use]
pub fn scene_ppm(w: usize, h: usize) -> Vec<u8> {
    const BARS: [[u8; 3]; 8] = [
        [255, 255, 255],
        [255, 255, 0],
        [0, 255, 255],
        [0, 255, 0],
        [255, 0, 255],
        [255, 0, 0],
        [0, 0, 255],
        [0, 0, 0],
    ];
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            if y < h * 2 / 3 {
                out.extend_from_slice(&BARS[x * BARS.len() / w]);
            } else {
                let v = u8::try_from(x * 255 / (w - 1)).unwrap_or(u8::MAX);
                out.extend_from_slice(&[v, v, v]);
            }
        }
    }
    out
}

/// The placeholder of [`dusk_ppm`]'s picture.
pub const DUSK: &str = "{dusk}";

/// [`DUSK`]: [`scene_ppm`] in little light, each value a fifth of its own, for the camera's night mode.
#[must_use]
pub fn dusk_ppm(w: usize, h: usize) -> Vec<u8> {
    let mut out = scene_ppm(w, h);
    let pixels = out.len() - w * h * 3;
    for v in &mut out[pixels..] {
        *v /= 5;
    }
    out
}

/// The placeholder of [`grain_ppm`]'s picture.
pub const GRAIN: &str = "{grain}";

/// [`GRAIN`]: [`scene_ppm`] half hidden by noise, the same on every run, for a photo that is hard to compress.
#[must_use]
pub fn grain_ppm(w: usize, h: usize) -> Vec<u8> {
    let mut out = scene_ppm(w, h);
    let pixels = out.len() - w * h * 3;
    let mut n = 1u32;
    for v in &mut out[pixels..] {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        *v = *v / 2 + (n >> 16) as u8 / 2;
    }
    out
}

/// Writes [`scene_ppm`] (176 × 144) to `path`.
///
/// # Errors
/// The file cannot be written.
pub fn write_scene(path: &Path) -> Result<PathBuf, String> {
    write_picture(path, &scene_ppm(176, 144))
}

/// Writes `ppm` to `path`.
fn write_picture(path: &Path, ppm: &[u8]) -> Result<PathBuf, String> {
    std::fs::write(path, ppm).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// `{word}`: a spoken word for the microphone (`--mic {word}`), the same on every run: 0.5 s of quiet, 0.7 s of a
/// voiced vowel (a 140 Hz pulse train shaped by two resonances, like an /a/, with a 50 ms attack and decay), then 1.3 s
/// of quiet; 8 kHz, mono, 16-bit PCM. Integer arithmetic on a quarter-wave table, each step a floor division (toward
/// minus infinity) or a rounding half to even, makes the file the same byte for byte wherever it is made.
#[must_use]
pub fn word_wav() -> Vec<u8> {
    const RATE: i64 = 8000;
    const F0: i64 = 140;
    let table: Vec<i64> = (0..=1024)
        .map(|i| {
            let x = std::f64::consts::PI / 2.0 * f64::from(i) / 1024.0;
            (32767.0 * sin_series(x)).round_ties_even() as i64
        })
        .collect();
    let sin_q15 = |ph: i64| -> i64 {
        let ph = ph.rem_euclid(4096);
        let (q, x) = (ph / 1024, ph % 1024);
        let v = if q == 0 || q == 2 {
            table[x as usize]
        } else {
            table[(1024 - x) as usize]
        };
        if q < 2 { v } else { -v }
    };
    let mut gains: Vec<i64> = Vec::new();
    for h in 1..25_i64 {
        let f = F0 * h;
        if f > 3500 {
            break;
        }
        let a = (f - 700) as f64 / 150.0;
        let b = (f - 1200) as f64 / 200.0;
        let g = 1.0 / (1.0 + a * a) + 0.6 / (1.0 + b * b);
        gains.push((g * 4096.0).round_ties_even() as i64);
    }
    let mut pcm: Vec<i64> = vec![0; (RATE / 2) as usize];
    let n = RATE * 7 / 10;
    for i in 0..n {
        let env = i.min(400).min(n - i) * 4096 / 400;
        let mut acc: i64 = 0;
        for (k, g) in gains.iter().enumerate() {
            let h = k as i64 + 1;
            acc += g * sin_q15((i * F0 * h * 4096).div_euclid(RATE) + h * 651);
        }
        let v = ((acc >> 12) * env).div_euclid(4096) * 9000;
        let v = v.div_euclid(32767).div_euclid(2);
        pcm.push(v.clamp(-32767, 32767));
    }
    pcm.extend(std::iter::repeat_n(0, (RATE * 13 / 10) as usize));
    let mut out = Vec::with_capacity(wav::HEADER_LEN + 2 * pcm.len());
    out.extend_from_slice(&wav::header(8000, pcm.len() as u64));
    out.extend(pcm.iter().flat_map(|v| i16::try_from(*v).unwrap_or(0).to_le_bytes()));
    out
}

/// sin(x) for x in [0, π/2] by its Taylor series to x^25 (each term left out is below 2^-60 there), in plain
/// arithmetic, so every host gets the same bits; a library's `sin` may differ in the last one. The quarter-wave table
/// rounds 32767 × sin to an integer, which no last-bit difference moves.
fn sin_series(x: f64) -> f64 {
    let x2 = x * x;
    let mut term = x;
    let mut sum = x;
    for k in 1..=12_u32 {
        let d = f64::from(2 * k) * f64::from(2 * k + 1);
        term = -term * x2 / d;
        sum += term;
    }
    sum
}

/// Writes `wav` ([`word_wav`] or [`late_word_wav`]) to `path`.
///
/// # Errors
/// The file cannot be written.
pub fn write_word(path: &Path, wav: &[u8]) -> Result<PathBuf, String> {
    std::fs::write(path, wav).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// `{late-word}`: five seconds of quiet, then [`word_wav`]'s word twice with 60 ms between, for a phone that hears the
/// file from an earlier moment than the one it asks to speak at, and that takes no command as short as one word (the
/// 6230 listens from "Press Start, then speak after tone" on, about four seconds before its "Speak now").
#[must_use]
pub fn late_word_wav() -> Vec<u8> {
    const MS: usize = 2 * 8;
    let one = word_wav();
    let word = &one[wav::HEADER_LEN + 500 * MS..][..700 * MS];
    let mut said = vec![0; 5000 * MS];
    said.extend_from_slice(word);
    said.resize(said.len() + 60 * MS, 0);
    said.extend_from_slice(word);
    said.resize(said.len() + 1000 * MS, 0);
    let mut out = wav::header(8000, said.len() as u64 / 2).to_vec();
    out.extend(said);
    out
}

/// Makes the phone seem off for `seconds`: the `--rtc` file's `saved_unix` set that far before `now`, the rest of the
/// file (the RTC the phone left) untouched. `false` when the file is missing or holds no single `saved_unix` line.
#[must_use]
pub fn set_rtc_offset(path: &Path, seconds: i64, now: i64) -> bool {
    let Ok(txt) = std::fs::read_to_string(path) else {
        return false;
    };
    let crlf = txt.contains("\r\n");
    let lf = txt.replace("\r\n", "\n");
    let t = now - seconds;
    let mut n = 0;
    let lines: Vec<String> = lf
        .split('\n')
        .map(|l| match l.strip_prefix("saved_unix=") {
            Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
                n += 1;
                format!("saved_unix={t}")
            }
            _ => l.to_owned(),
        })
        .collect();
    if n != 1 {
        return false;
    }
    let mut new = lines.join("\n");
    if crlf {
        new = new.replace('\n', "\r\n");
    }
    std::fs::write(path, new).is_ok()
}

/// A (scenario, build) to run.
#[derive(Clone, Debug)]
pub struct Job {
    /// The scenario's index in the definitions.
    pub scenario: usize,
    /// The build.
    pub build: String,
    /// Its status there.
    pub status: Status,
    /// Why, for a failing or pending status.
    pub why: String,
    /// Its scratch directory.
    pub work: PathBuf,
    /// Recording: no expectations.
    pub record: bool,
    /// Its checkpoints' hashes.
    pub golden: BTreeMap<String, Vec<String>>,
    /// Boot for real even where a snapshot start exists (`--snapshot-check`'s twin).
    pub boot: bool,
    /// Keep each phase's machine at its end ([`END_STATE`]; both runs of a `--snapshot-check` pair).
    pub end_state: bool,
}

/// A phase's machine at its end, in its folder: the snapshot `ngfxe run --snapshot-out` writes for a job that keeps it
/// ([`Job::end_state`]).
pub const END_STATE: &str = "end.d4sn";

/// What one job did.
#[derive(Clone, Debug, Default)]
pub struct JobResult {
    /// Its phases, read.
    pub phases: Vec<Parsed>,
    /// Every phase passed.
    pub ok: bool,
    /// Why not.
    pub why: String,
    /// Checkpoints without a golden.
    pub missing: Vec<String>,
    /// The hashed checkpoints met: (phase, name, hash).
    pub checkpoints: Vec<(usize, String, String)>,
    /// The hashed events: (phase, kind, name, hash).
    pub events: Vec<(usize, String, String, String)>,
    /// Seconds.
    pub seconds: f64,
    /// The step the first phase was restored at, when it started from a snapshot.
    pub start: Option<u64>,
}

/// What every job's phase needs from the command: the definitions, the report's rules, the binary, the device content.
pub struct Context<'a> {
    /// The definitions.
    pub defs: &'a Defs,
    /// The report's patterns.
    pub rules: &'a Rules,
    /// The `ngfxe` binary each phase runs.
    pub exe: &'a Path,
    /// The device content folder that fills a phase's [`DEVICE_CONTENT`], when it is here.
    pub device_content: Option<&'a Path>,
    /// The built test apps' folder, for a phase naming one ([`midlets`]), when it is here.
    pub midlets: Option<&'a Path>,
}

/// A phase's placeholder for the device content folder ([`device_content`]), as in a cover's application offered over
/// the air (`--ota-offer {device-content}/xpresson-shell-apps/…/x.jad`). A job naming a file that is not there is
/// skipped, with a line saying so.
pub const DEVICE_CONTENT: &str = "{device-content}";

/// The folder every device content folder holds, the functional covers' applications: what [`device_content`] knows
/// one by.
pub const DEVICE_CONTENT_MARK: &str = "xpresson-shell-apps";

/// The device content folder, when it holds [`DEVICE_CONTENT_MARK`]: `given` (`--device-content`), else
/// `NGFXE_DEVICE_CONTENT` when set and not empty, else ngfxe-assets' `device-content/` in the checkout `repo`, where
/// the assets are mounted.
#[must_use]
pub fn device_content(given: Option<&Path>, repo: Option<&Path>) -> Option<PathBuf> {
    let d = given
        .map(Path::to_path_buf)
        .or_else(|| ngfxe_host::roots::env_path("NGFXE_DEVICE_CONTENT"))
        .or_else(|| repo.map(|r| r.join("modules").join("ngfxe-assets").join("device-content")))?;
    d.join(DEVICE_CONTENT_MARK).is_dir().then_some(d)
}

/// The options of `job`'s phases that name a file of the device content ([`DEVICE_CONTENT`]), in order.
#[must_use]
pub fn device_content_named(defs: &Defs, job: &Job) -> Vec<String> {
    defs.scenarios[job.scenario]
        .phases
        .iter()
        .flat_map(|ph| phase_args(defs, job, ph))
        .filter(|a| a.contains(DEVICE_CONTENT))
        .collect()
}

/// The first option of `job` naming a device content file that is not under `here` (the device content folder, when
/// it is here); such a job is skipped. `None` when every file it names is there, or it names none.
#[must_use]
pub fn device_content_absent(defs: &Defs, job: &Job, here: Option<&Path>) -> Option<String> {
    device_content_named(defs, job)
        .into_iter()
        .find(|a| here.is_none_or(|h| !Path::new(&a.replace(DEVICE_CONTENT, &h.display().to_string())).exists()))
}

/// The options of `job`'s phase `ph` (`defs::args_for`: its build's, its menu set's, else the phase's own), plus the
/// `--dsp` the build's goldens were recorded on where the options name none and the default differs
/// ([`recorded_dsp`]). A run's own `scenario --dsp` stands; a replay's DSP is its log's.
#[must_use]
pub fn phase_args(defs: &Defs, job: &Job, ph: &defs::Phase) -> Vec<String> {
    let menus = defs.build(&job.build).map_or("", |b| b.menus.as_str());
    let mut args = defs::args_for(ph, menus, &job.build).to_vec();
    if let Some(dsp) = recorded_dsp(&args, &job.build) {
        args.extend([String::from("--dsp"), dsp]);
    }
    args
}

/// The `--dsp` value a run of `build` (a die id) with `args` adds to run as the build's goldens were recorded
/// (`ngfxe_catalogue::dsp::recorded_request_of`). `None` where `args` name the DSP, take it from a replay's log, or
/// the build's default is the one recorded on.
#[must_use]
pub fn recorded_dsp(args: &[String], build: &str) -> Option<String> {
    if args.iter().any(|a| a == "--dsp" || a == "--replay") {
        return None;
    }
    ngfxe_catalogue::dsp::recorded_request_of(build)
}

/// The patterns `job`'s phase `ph` must print (`defs::log_for`: its build's, its menu set's, else the phase's own).
#[must_use]
pub fn phase_log<'a>(defs: &Defs, job: &Job, ph: &'a defs::Phase) -> &'a [String] {
    let menus = defs.build(&job.build).map_or("", |b| b.menus.as_str());
    defs::log_for(ph, menus, &job.build)
}

/// A phase's script as the engine reads it (expanded and, when verifying, each checkpoint with its golden), and the
/// checkpoints that have no golden.
///
/// # Errors
/// The script does not expand, or no script serves the build.
pub fn phase_lines(defs: &Defs, job: &Job, phase: usize) -> Result<(Vec<String>, Vec<String>), String> {
    let s = &defs.scenarios[job.scenario];
    let menus = defs.build(&job.build).map_or("", |b| b.menus.as_str());
    let ph = &s.phases[phase];
    let lines = defs::expand(
        defs::script_for(ph, menus, &job.build)?,
        &defs.regions,
        menus,
        &job.build,
    )?;
    if job.record {
        Ok((lines, Vec::new()))
    } else {
        Ok(defs::with_expect(&lines, &job.golden))
    }
}

fn fill(s: &str, sub: &[(&str, String)]) -> String {
    let mut out = s.to_owned();
    for (k, v) in sub {
        out = out.replace(k, v);
    }
    out
}

fn unix_now() -> i64 {
    ngfxe_host::clock::unix_now().map_or(0, |s| i64::try_from(s).unwrap_or(0))
}

/// Whether a scenario's runs intercept an ASSERT or a RESET: not a `plain` one, and only where the build names a
/// landmark set.
#[must_use]
pub fn landmarks(defs: &Defs, s: &Scenario, build: &str) -> bool {
    !s.plain && defs.build(build).is_some_and(|b| b.landmarks)
}

/// The folder of `job`'s phase `i` (from 0): `phase<i + 1>` in its work folder, for its script, shots and files. The
/// caller creates it.
#[must_use]
pub fn phase_dir(job: &Job, i: usize) -> PathBuf {
    job.work.join(format!("phase{}", i + 1))
}

/// Why a phase is not run ([`plan_phase`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unplanned {
    /// Checkpoints of its script that have no golden.
    NoGolden(Vec<String>),
    /// It cannot run as defined: its script does not expand, its `rtc-offset` finds no `--rtc` file from the phase
    /// before, or the device content it names is not here.
    Refused(String),
    /// A file it needs could not be written: its script, the camera's scene, the microphone's word.
    Unwritten(String),
}

impl std::fmt::Display for Unplanned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unplanned::NoGolden(missing) => write!(f, "no golden for {}", missing.join(", ")),
            Unplanned::Refused(why) | Unplanned::Unwritten(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Unplanned {}

/// A phase made ready to run, or why it is not ([`plan_phase`]).
#[derive(Clone, Debug)]
pub struct PhasePlan<'s> {
    /// The snapshot start the phase begins from: the job's, for a first phase that begins at the start's screen on a
    /// machine the start fits. Chosen before anything that can stop the phase is written.
    pub start: Option<&'s Start>,
    /// `ngfxe`'s arguments with every placeholder filled, or why the phase is not run.
    pub cmd: Result<Vec<String>, Unplanned>,
}

/// Makes phase `i` of `job` ready to run on `die` in its folder ([`phase_dir`], made by the caller): writes its script
/// (`script.scn`, as [`phase_lines`] gives it, the first line resumed when it starts from `start`), moves the `--rtc`
/// file into the past (`rtc-offset`), writes the camera's scene and the microphone's word where its options name them,
/// and fills its command line's placeholders: `{work}`, `{die}`, `{defs}`, `{scene}`, `{dusk}`, `{grain}`,
/// [`DEVICE_CONTENT`], `{word}`, `{late-word}`, [`midlets::MIDLETS`] and [`midlets::INTERNET`].
#[must_use]
pub fn plan_phase<'s>(cx: &Context<'_>, job: &Job, die: &Path, i: usize, start: Option<&'s Start>) -> PhasePlan<'s> {
    let s = &cx.defs.scenarios[job.scenario];
    let ph = &s.phases[i];
    let pw = phase_dir(job, i);
    let not = |why: Unplanned| PhasePlan {
        start: None,
        cmd: Err(why),
    };
    let (mut lines, missing) = match phase_lines(cx.defs, job, i) {
        Ok(x) => x,
        Err(e) => return not(Unplanned::Refused(e)),
    };
    if !missing.is_empty() {
        return not(Unplanned::NoGolden(missing));
    }
    let st = start.filter(|st| {
        i == 0
            && st.snap.is_some()
            && !job.boot
            && lines.first() == Some(&st.line)
            && start::fits(&phase_args(cx.defs, job, ph), st)
    });
    if st.is_some() {
        lines[0] = start::resume_line(&lines[0]);
    }
    PhasePlan {
        start: st,
        cmd: phase_cmd(cx, job, die, i, st, &lines, &pw),
    }
}

/// [`plan_phase`]'s files and command line, from the phase's script `lines` and its start `st`.
fn phase_cmd(
    cx: &Context<'_>,
    job: &Job,
    die: &Path,
    i: usize,
    st: Option<&Start>,
    lines: &[String],
    pw: &Path,
) -> Result<Vec<String>, Unplanned> {
    let s = &cx.defs.scenarios[job.scenario];
    let ph = &s.phases[i];
    let script = pw.join("script.scn");
    std::fs::write(&script, format!("{}\n", lines.join("\n")))
        .map_err(|e| Unplanned::Unwritten(format!("{}: {e}", script.display())))?;
    if let Some(off) = ph.rtc_offset
        && !set_rtc_offset(&job.work.join("rtc.txt"), off, unix_now())
    {
        return Err(Unplanned::Refused(format!(
            "rtc-offset, but no --rtc file from the phase before ({})",
            job.work.join("rtc.txt").display()
        )));
    }
    let mut sub: Vec<(&str, String)> = vec![
        ("{work}", job.work.display().to_string()),
        ("{die}", die.display().to_string()),
        // the definitions' folder, as in `--internet-from {defs}/internet`
        ("{defs}", cx.defs.dir.display().to_string()),
    ];
    let args = phase_args(cx.defs, job, ph);
    if args.iter().any(|a| a.contains("{scene}")) {
        let scene = match st {
            Some(st) => st.scene.clone(),
            None => write_scene(&job.work.join("scene.ppm")).map_err(Unplanned::Unwritten)?,
        };
        sub.push(("{scene}", scene.display().to_string()));
    }
    // a picture as large as the largest sensor's keeps its noise
    for (key, file, picture, (w, h)) in [
        (DUSK, "dusk.ppm", dusk_ppm as fn(usize, usize) -> Vec<u8>, (176, 144)),
        (GRAIN, "grain.ppm", grain_ppm, (640, 480)),
    ] {
        if args.iter().any(|a| a.contains(key)) {
            let p = job.work.join(file);
            write_picture(&p, &picture(w, h)).map_err(Unplanned::Unwritten)?;
            sub.push((key, p.display().to_string()));
        }
    }
    if args.iter().any(|a| a.contains(DEVICE_CONTENT)) {
        let p = cx
            .device_content
            .ok_or_else(|| Unplanned::Refused(format!("{DEVICE_CONTENT}, but the device content is not here")))?;
        sub.push((DEVICE_CONTENT, p.display().to_string()));
    }
    if args
        .iter()
        .any(|a| a.contains(midlets::MIDLETS) || a.contains(midlets::INTERNET))
    {
        let p = cx
            .midlets
            .ok_or_else(|| Unplanned::Refused(String::from("a test app, but the test apps are not here")))?;
        sub.push((midlets::MIDLETS, p.display().to_string()));
        if args.iter().any(|a| a.contains(midlets::INTERNET)) {
            let to = job.work.join("internet");
            let suites = midlets::SITES.map(|(name, site)| (midlets::descriptor(p, name), site));
            midlets::internet_with(&cx.defs.dir.join("internet"), &to, &suites)
                .map_err(|e| Unplanned::Unwritten(format!("{}: {e}", to.display())))?;
            sub.push((midlets::INTERNET, to.display().to_string()));
        }
    }
    if args.iter().any(|a| a.contains("{word}")) {
        let w = write_word(&job.work.join("word.wav"), &word_wav()).map_err(Unplanned::Unwritten)?;
        sub.push(("{word}", w.display().to_string()));
    }
    if args.iter().any(|a| a.contains("{late-word}")) {
        let w = write_word(&job.work.join("late-word.wav"), &late_word_wav()).map_err(Unplanned::Unwritten)?;
        sub.push(("{late-word}", w.display().to_string()));
    }
    let mut cmd: Vec<String> = vec![String::from("run"), String::from("--flash"), fill(&ph.flash, &sub)];
    match (st, st.and_then(|st| st.snap.as_ref())) {
        (Some(st), Some(snap)) => cmd.extend([
            String::from("--snapshot-in"),
            snap.display().to_string(),
            String::from("--steps"),
            ph.steps.saturating_sub(st.step).to_string(),
        ]),
        _ => cmd.extend([String::from("--steps"), ph.steps.to_string()]),
    }
    cmd.extend([
        String::from("--scenario"),
        script.display().to_string(),
        String::from("--scenario-shots"),
        pw.display().to_string(),
    ]);
    if !landmarks(cx.defs, s, &job.build) {
        cmd.push(String::from("--no-landmarks"));
    }
    if job.end_state {
        cmd.extend([String::from("--snapshot-out"), pw.join(END_STATE).display().to_string()]);
    }
    cmd.extend(args.iter().map(|a| fill(a, &sub)));
    Ok(cmd)
}

/// Judges phase `i` of `job`, planned by [`plan_phase`] from `start` and finished as `ran`: the run as the report's
/// rules read it, and why the job stops there (empty: it goes on). The reasons are the report's problems
/// ([`report::run_problems`]) and, from a snapshot start, a restore at another step than the start's or a first
/// checkpoint met at another step than the boot met it.
#[must_use]
pub fn judge_phase(cx: &Context<'_>, job: &Job, i: usize, start: Option<&Start>, ran: &Ran) -> (Parsed, Vec<String>) {
    let s = &cx.defs.scenarios[job.scenario];
    let ph = &s.phases[i];
    let pw = phase_dir(job, i);
    let mut pr = report::parse_run(cx.rules, &ran.out);
    pr.rc = ran.code;
    pr.dir = pw.display().to_string();
    pr.stdout_lines = ran.out.lines().count();
    pr.other_chip = report::of_another_chip(&job.build);
    let logs: Vec<regex::Regex> = phase_log(cx.defs, job, ph)
        .iter()
        .filter_map(|rx| defs::log_regex(rx).ok())
        .collect();
    let label = format!("{}/{} phase {}", s.name, job.build, i + 1);
    let mut why = report::run_problems(
        cx.rules,
        &label,
        &ran.out,
        &ran.err,
        &mut pr,
        &logs,
        &pw,
        start.is_some(),
    );
    if let Some(st) = start {
        match cx.rules.restored.captures(&ran.out) {
            Some(m) if m[1].parse::<u64>().ok() == Some(st.step) => {
                if let Some((name, _, step)) = pr.checkpoints.first()
                    && *step != st.at
                {
                    why.push(format!(
                        "started from the snapshot, {name} was met at step {step}, the boot met it at {}",
                        st.at
                    ));
                }
            }
            _ => why.push(format!(
                "the snapshot start did not restore the machine at step {} ({}); --no-snapshot boots every run",
                st.step,
                st.snap.as_ref().map_or_else(String::new, |p| p.display().to_string())
            )),
        }
    }
    (pr, why)
}

/// Runs one job's phases in order; the first that fails ends it. With `start`, the first phase starts from its
/// snapshot instead of booting, where it fits ([`plan_phase`]).
#[must_use]
pub fn run_job(cx: &Context<'_>, job: &Job, die: &Path, start: Option<&Start>) -> JobResult {
    let _ = std::fs::remove_dir_all(&job.work);
    let mut res = JobResult {
        ok: true,
        ..JobResult::default()
    };
    if let Err(e) = std::fs::create_dir_all(&job.work) {
        res.ok = false;
        res.why = format!("{}: {e}", job.work.display());
        return res;
    }
    let s = &cx.defs.scenarios[job.scenario];
    let t0 = Instant::now();
    for i in 0..s.phases.len() {
        let n = i + 1;
        let pw = phase_dir(job, i);
        let _ = std::fs::create_dir_all(&pw);
        let plan = plan_phase(cx, job, die, i, start);
        let st = plan.start;
        if let Some(st) = st {
            res.start = Some(st.step);
        }
        let cmd = match plan.cmd {
            Ok(cmd) => cmd,
            Err(Unplanned::NoGolden(missing)) => {
                res.ok = false;
                res.why = format!(
                    "no golden for {} -- record it (ngfxe scenario record) and accept it (ngfxe scenario accept)",
                    missing.join(", ")
                );
                res.missing.extend(missing);
                break;
            }
            Err(e) => {
                res.ok = false;
                res.why = format!("phase {n}: {e}");
                break;
            }
        };
        let ran = match run_process(cx.exe, &cmd) {
            Ok(r) => r,
            Err(e) => {
                res.ok = false;
                res.why = format!("phase {n}: {e}");
                break;
            }
        };
        let shown = std::iter::once(cx.exe.display().to_string())
            .chain(cmd.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        let _ = std::fs::write(pw.join("run.txt"), format!("{shown}\n{}{}", ran.out, ran.err));
        let (pr, why) = judge_phase(cx, job, i, st, &ran);
        for (name, hash, _) in &pr.checkpoints {
            if let Some(h) = hash {
                res.checkpoints.push((n, name.clone(), h.clone()));
            }
        }
        for e in &pr.events {
            if let Some(h) = &e.hash {
                res.events.push((n, e.kind.clone(), e.name.clone(), h.clone()));
            }
        }
        res.phases.push(pr);
        if !why.is_empty() {
            res.ok = false;
            res.why = format!("phase {n}: {}", why.join(" | "));
            break;
        }
    }
    res.seconds = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILDS: &str = "[b1]\ntitle = \"one\"\nmenus = \"u\"\n";

    const SCENARIOS: &str = r#"
[regions]
softkeys = "0,112,128,16"

[scenario.every]
title = "every placeholder"

[[scenario.every.phase]]
args = ["--rtc", "{work}/rtc.txt", "--camera", "{scene}", "--mic", "{word}", "--internet-from", "{defs}/internet",
        "--ota-offer", "{device-content}/a/b.jad"]
steps = 1_000
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[[scenario.every.phase]]
args = ["--rtc", "{work}/rtc.txt"]
rtc-offset = 61
steps = 2_000
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.dusk]
title = "in little light"
args = ["--camera", "{dusk}"]
steps = 1_000
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.grain]
title = "in noise"
args = ["--camera", "{grain}"]
steps = 1_000
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.started]
title = "from a start"
args = ["--camera", "{scene}"]
steps = 1_000
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""
"#;

    /// An empty scratch folder for the test.
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ngfxe-scenarios-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn job(d: &Defs, name: &str, work: &Path, record: bool) -> Job {
        let si = d.scenarios.iter().position(|s| s.name == name).unwrap();
        Job {
            scenario: si,
            build: String::from("b1"),
            status: Status::Passing,
            why: String::new(),
            work: work.to_path_buf(),
            record,
            golden: BTreeMap::new(),
            boot: false,
            end_state: false,
        }
    }

    /// A device content folder is known by its covers' applications' folder, whichever way it is given; a folder
    /// without it is none.
    #[test]
    fn a_device_content_folder_is_known_by_its_covers_folder() {
        let dir = scratch("device-content");
        let content = dir.join("content");
        std::fs::create_dir_all(&content).unwrap();
        assert_eq!(device_content(Some(&content), None), None);
        std::fs::create_dir_all(content.join(DEVICE_CONTENT_MARK)).unwrap();
        assert_eq!(device_content(Some(&content), None), Some(content.clone()));
        let repo = dir.join("repo");
        let mounted = repo.join("modules").join("ngfxe-assets").join("device-content");
        std::fs::create_dir_all(mounted.join(DEVICE_CONTENT_MARK)).unwrap();
        if ngfxe_host::roots::env_path("NGFXE_DEVICE_CONTENT").is_none() {
            assert_eq!(device_content(None, Some(&repo)), Some(mounted));
        }
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A phase's command line: `run`, the flash, the steps, the script and shots folder, `--no-landmarks` (the build
    /// names no landmark set), then its options with every placeholder filled. Its script is the one the engine reads.
    #[test]
    fn a_phase_is_planned_with_every_placeholder_filled() {
        let work = scratch("plan");
        let mut d = defs::load_scenarios(SCENARIOS, defs::load_builds(BUILDS).unwrap()).unwrap();
        d.dir = PathBuf::from("DEFS");
        let rules = Rules::new();
        let content = PathBuf::from("CONTENT");
        let cx = Context {
            defs: &d,
            rules: &rules,
            exe: Path::new("ngfxe"),
            device_content: Some(&content),
            midlets: None,
        };
        let j = job(&d, "every", &work, true);
        let pw = phase_dir(&j, 0);
        assert_eq!(pw, work.join("phase1"));
        std::fs::create_dir_all(&pw).unwrap();
        let plan = plan_phase(&cx, &j, Path::new("DIE"), 0, None);
        assert!(plan.start.is_none());
        let w = work.display().to_string();
        let script = pw.join("script.scn");
        let want = [
            strs(&["run", "--flash", "DIE", "--steps", "1000", "--scenario"]),
            vec![script.display().to_string()],
            vec![String::from("--scenario-shots"), pw.display().to_string()],
            strs(&["--no-landmarks", "--rtc"]),
            vec![format!("{w}/rtc.txt")],
            vec![String::from("--camera"), work.join("scene.ppm").display().to_string()],
            vec![String::from("--mic"), work.join("word.wav").display().to_string()],
            strs(&["--internet-from", "DEFS/internet", "--ota-offer", "CONTENT/a/b.jad"]),
        ]
        .concat();
        assert_eq!(plan.cmd, Ok(want));
        assert_eq!(
            std::fs::read_to_string(&script).unwrap(),
            "screen idle region=0,112,128,16 settle=100M timeout=1500M\nend\n"
        );
        assert_eq!(std::fs::read(work.join("scene.ppm")).unwrap(), scene_ppm(176, 144));
        assert_eq!(std::fs::read(work.join("word.wav")).unwrap(), word_wav());
        // little light: the same picture, a fifth as bright, and a boot of its own
        let j = job(&d, "dusk", &work, true);
        let cmd = plan_phase(&cx, &j, Path::new("DIE"), 0, None).cmd.unwrap();
        let dusk = work.join("dusk.ppm");
        assert!(cmd.contains(&dusk.display().to_string()), "{cmd:?}");
        let (dark, light) = (std::fs::read(&dusk).unwrap(), scene_ppm(176, 144));
        assert_eq!(
            (dark.len(), &dark[..15]),
            (light.len(), b"P6\n176 144\n255\n".as_slice())
        );
        assert!(dark[15..].iter().zip(&light[15..]).all(|(d, l)| *d == l / 5));
        let ident = start::Ident {
            ngfxe: String::new(),
            die: String::new(),
        };
        assert!(start::start_of(&d, &j, &work, &ident).is_none());
        // noise: at the largest sensor's size, a boot of its own too
        let j = job(&d, "grain", &work, true);
        let cmd = plan_phase(&cx, &j, Path::new("DIE"), 0, None).cmd.unwrap();
        let grain = work.join("grain.ppm");
        assert!(cmd.contains(&grain.display().to_string()), "{cmd:?}");
        assert_eq!(std::fs::read(&grain).unwrap(), grain_ppm(640, 480));
        assert!(start::start_of(&d, &j, &work, &ident).is_none());
        assert!(start::start_of(&d, &job(&d, "started", &work, true), &work, &ident).is_some());
        let j = job(&d, "every", &work, true);
        // no device content: refused, naming what is missing
        let none = Context {
            device_content: None,
            ..cx
        };
        assert_eq!(
            plan_phase(&none, &j, Path::new("DIE"), 0, None).cmd,
            Err(Unplanned::Refused(String::from(
                "{device-content}, but the device content is not here"
            )))
        );
        // a phase moving the RTC into the past: refused without the file of the phase before, planned with it
        std::fs::create_dir_all(phase_dir(&j, 1)).unwrap();
        let refused = plan_phase(&cx, &j, Path::new("DIE"), 1, None).cmd.unwrap_err();
        assert!(
            matches!(&refused, Unplanned::Refused(w) if w.starts_with("rtc-offset, but no --rtc file")),
            "{refused:?}"
        );
        std::fs::write(work.join("rtc.txt"), "saved_unix=100\n").unwrap();
        let second = plan_phase(&cx, &j, Path::new("DIE"), 1, None).cmd.unwrap();
        assert_eq!(
            &second[..5],
            strs(&["run", "--flash", "DIE", "--steps", "2000"]).as_slice()
        );
        assert_ne!(
            std::fs::read_to_string(work.join("rtc.txt")).unwrap(),
            "saved_unix=100\n"
        );
        // verifying, a checkpoint with no golden: not run, the checkpoint named
        let verify = job(&d, "every", &work, false);
        let missing = plan_phase(&cx, &verify, Path::new("DIE"), 0, None).cmd.unwrap_err();
        assert_eq!(missing, Unplanned::NoGolden(strs(&["idle"])));
        assert_eq!(missing.to_string(), "no golden for idle");
        let _ = std::fs::remove_dir_all(&work);
    }

    /// From a start: the snapshot restored, the steps left after it, the start's scene, the first line resumed. A start
    /// for another first line is not taken, and the phase boots.
    #[test]
    fn a_first_phase_starts_from_its_start() {
        let work = scratch("start");
        let d = defs::load_scenarios(SCENARIOS, defs::load_builds(BUILDS).unwrap()).unwrap();
        let rules = Rules::new();
        let cx = Context {
            defs: &d,
            rules: &rules,
            exe: Path::new("ngfxe"),
            device_content: None,
            midlets: None,
        };
        let j = job(&d, "started", &work, true);
        let pw = phase_dir(&j, 0);
        std::fs::create_dir_all(&pw).unwrap();
        let st = Start {
            line: String::from("screen idle region=0,112,128,16 settle=100M timeout=1500M"),
            snap: Some(PathBuf::from("SNAP")),
            scene: PathBuf::from("SCENE"),
            at: 400,
            step: 399,
            ..Start::default()
        };
        let plan = plan_phase(&cx, &j, Path::new("DIE"), 0, Some(&st));
        assert_eq!(plan.start.map(|s| s.step), Some(399));
        let want = [
            strs(&[
                "run",
                "--flash",
                "DIE",
                "--snapshot-in",
                "SNAP",
                "--steps",
                "601",
                "--scenario",
            ]),
            vec![pw.join("script.scn").display().to_string()],
            vec![String::from("--scenario-shots"), pw.display().to_string()],
            strs(&["--no-landmarks", "--camera", "SCENE"]),
        ]
        .concat();
        assert_eq!(plan.cmd, Ok(want));
        assert_eq!(
            std::fs::read_to_string(pw.join("script.scn")).unwrap(),
            "screen idle region=0,112,128,16 timeout=1500M settle=0\nend\n"
        );
        let other = Start {
            line: String::from("screen menu"),
            ..st.clone()
        };
        let booted = plan_phase(&cx, &j, Path::new("DIE"), 0, Some(&other));
        assert!(booted.start.is_none());
        assert_eq!(
            booted.cmd.unwrap()[..5],
            strs(&["run", "--flash", "DIE", "--steps", "1000"])
        );
        let _ = std::fs::remove_dir_all(&work);
    }

    /// The judge: a run that printed no scenario result stops the job, and so does a start whose machine was not
    /// restored at its step.
    #[test]
    fn the_judge_of_a_phase() {
        let d = defs::load_scenarios(SCENARIOS, defs::load_builds(BUILDS).unwrap()).unwrap();
        let rules = Rules::new();
        let cx = Context {
            defs: &d,
            rules: &rules,
            exe: Path::new("ngfxe"),
            device_content: None,
            midlets: None,
        };
        let j = job(&d, "started", Path::new("W"), true);
        let ran = Ran {
            code: 0,
            out: String::from("a line\n"),
            err: String::new(),
        };
        let (pr, why) = judge_phase(&cx, &j, 0, None, &ran);
        assert_eq!(pr.rc, 0);
        assert_eq!(pr.stdout_lines, 1);
        assert_eq!(pr.dir, phase_dir(&j, 0).display().to_string());
        assert!(why.iter().any(|w| w == "no scenario result"), "{why:?}");
        let st = Start {
            snap: Some(PathBuf::from("SNAP")),
            step: 399,
            ..Start::default()
        };
        let (_, why) = judge_phase(&cx, &j, 0, Some(&st), &ran);
        assert!(
            why.iter()
                .any(|w| w.starts_with("the snapshot start did not restore the machine at step 399 (SNAP)")),
            "{why:?}"
        );
    }
}
