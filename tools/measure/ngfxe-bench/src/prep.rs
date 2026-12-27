// SPDX-License-Identifier: MPL-2.0

//! Held states: `ngfxe run` reaches each once and the bench keeps its snapshot in the cache (`<cache>/bench/`, never in
//! git), keyed by everything that makes it — the maker and the machine's behaviour
//! (`ngfxe_emu_session::MACHINE_BEHAVIOUR`, which every golden move bumps), the die's bytes, the options, the script.
//! The maker is the trials' build table's (`ngfxe_trial_builds::held::snapshot`: three runs a state, the keys'
//! snapshot checked against the scenario's), which a trial that runs from a held state shares.
//!
//! **The program** is the built `ngfxe` that `--ngfxe` names (`cargo xtask bench` builds this tree's and passes it), run
//! as a process: `ngfxe run --no-landmarks`, its stdout and stderr read as a console would. The key names this bench's
//! machine behaviour, so a state made by another tree's program would be filed under the wrong key. A state is kept only
//! when the program's machine behaviour is this bench's (the run that writes the kept snapshot writes its replay log
//! beside it, `--log`, whose header names the machine's behaviour in either DSP mode) and this bench's machine restores
//! the snapshot ([`Program`]'s check).
//!
//! **A base commit's side** starts from a snapshot of its own ([`base_held_snapshot`]): a base of another machine may
//! not restore this tree's, so the base's bench runs the build from power-on by the presses kept beside this tree's
//! snapshot to the same step, with every option the maker's run was given, its preparation's (`--call-in`) among them.
//! A state made with an option the base's `run` refuses (`--call-in`, which a bench's `run` takes since its TIKU machine
//! is the session's, and of a TIKU die alone) the base cannot reach: its class is measured on this tree's side alone
//! ([`BaseOwn::Refused`]), and the report says so; it never reaches another state silently. One exception, by the base's exact words: a base
//! from before the network's time refuses `--net time=off` (its bench's `--net` knows no time), and its network gives
//! no time, as the option asks, so it makes its own and runs without the pair ([`BaseOwn::MadeWithoutTime`]), and the
//! report says so too.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ngfxe_trial_builds::held::{self, Held};

use crate::class_file::{Classes, Fixed};
use crate::machine;

/// What makes the held states, as their cache key spells it: the command and the machine's behaviour
/// (`ngfxe_trial_builds::held::maker`).
#[must_use]
pub(crate) fn maker() -> String {
    held::maker(ngfxe_emu_session::MACHINE_BEHAVIOUR)
}

/// The behaviour of the machine a die runs on: the TIKU node's for a TIKU die (`ngfxe_emu_session::behaviour`, the
/// number its replay log names), else the machine's of record (`MACHINE_BEHAVIOUR`), so every UPP state keeps its key.
#[must_use]
fn behaviour_of(die: &[u8]) -> u32 {
    if ngfxe_emu_session::open::tiku::reads_as(die)
        && let Some(b) = ngfxe_emu_session::behaviour(ngfxe_desc::SocKind::Tiku)
    {
        return b;
    }
    ngfxe_emu_session::MACHINE_BEHAVIOUR
}

/// `ngfxe run --no-landmarks` as a process of the program `--ngfxe` names, keyed by this machine's
/// behaviour.
struct Program<'a> {
    /// The program; `None`, no program: a held state the cache lacks cannot be made.
    exe: Option<&'a Path>,
    /// The replay log of the run whose snapshot is kept ([`log_of`]), which [`held::Maker::check`] reads.
    log: Option<PathBuf>,
    /// The behaviour of the machine the die runs on ([`behaviour_of`]).
    behaviour: u32,
}

/// The replay log the run of `args` writes: the one that writes the snapshot kept (`--snapshot-out` without
/// `--snapshot-at`: the keys' run), its log beside that snapshot (`held.snap`, `held.log`); the others write none.
fn log_of(args: &[String]) -> Option<PathBuf> {
    if args.iter().any(|a| a == "--snapshot-at") {
        return None;
    }
    let i = args.iter().position(|a| a == "--snapshot-out")?;
    args.get(i + 1).map(|s| Path::new(s).with_extension("log"))
}

/// Refuses a state whose program, as its replay log's header names it, is of another machine behaviour than `wanted`
/// (`exe` the program's name to say).
fn logged(log: Option<&Path>, wanted: u32, exe: &str) -> Result<(), String> {
    let log = log.ok_or_else(|| format!("{exe} wrote no replay log to name its machine behaviour by"))?;
    let bytes = std::fs::read(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let (header, _) = ngfxe_emu_proto::decode_replay(&bytes).map_err(|e| {
        format!(
            "the replay log {exe} wrote ({}) does not read here: {e} (an ngfxe of another tree than this bench's is \
             the likely reason)",
            log.display()
        )
    })?;
    match header.machine_behaviour {
        Some(b) if b == wanted => Ok(()),
        Some(b) => Err(format!(
            "{exe} runs machine behaviour {b}, this bench {wanted}: --ngfxe names another tree's ngfxe"
        )),
        None => Err(format!(
            "{exe}'s replay log names no machine behaviour: an older ngfxe than this tree's"
        )),
    }
}

impl held::Maker for Program<'_> {
    fn behaviour(&self) -> u32 {
        self.behaviour
    }

    /// The run the program makes, the one that writes the snapshot kept writing its replay log too ([`log_of`]).
    fn run(&mut self, args: &[String]) -> Result<String, String> {
        let exe = self
            .exe
            .ok_or("no program to make it with: --ngfxe EXE, a built `ngfxe` (`cargo xtask bench` builds one)")?;
        let mut args = args.to_vec();
        if let Some(log) = log_of(&args) {
            args.extend([String::from("--log"), log.display().to_string()]);
            self.log = Some(log);
        }
        let o = Command::new(exe)
            .args(["run", "--no-landmarks"])
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
        held::outcome(
            &args,
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            &String::from_utf8_lossy(&o.stderr),
        )
    }

    /// The program's machine behaviour, as the replay log of the run that wrote the snapshot names it, this bench's
    /// ([`logged`]); then the snapshot restored in this bench's machine, built from the state's options as a class's
    /// runs build it.
    fn check(&mut self, h: &Held, die: &[u8], args: &[String], snapshot: &[u8]) -> Result<(), String> {
        let exe = self.exe.map_or_else(String::new, |p| p.display().to_string());
        logged(self.log.as_deref(), self.behaviour(), &exe)?;
        let mut run = vec![
            h.build.clone(),
            String::from("--snapshot-in"),
            String::from("the held snapshot"),
        ];
        run.extend(args.iter().cloned());
        let o = machine::opts(&run)?;
        let ppm = match o.camera.as_deref() {
            Some(f) if f != "pattern" && f != "none" => Some(std::fs::read(f).map_err(|e| format!("{f}: {e}"))?),
            _ => None,
        };
        machine::build(die, &o, Some(snapshot), ppm.as_deref()).map(|_| ()).map_err(|e| {
            format!(
                "this bench's machine, built from the state's options with the snapshot {exe} made, refuses: {e} (an \
                 ngfxe of another tree than this bench's is the likely reason)"
            )
        })
    }
}

/// The held state `h`'s snapshot on `die`, made by the program `ngfxe` names unless the cache has it
/// (`ngfxe_trial_builds::held::snapshot`); `log` hears what happens.
///
/// # Errors
///
/// No program where the cache lacks the state, a run failed, the scenario did not reach its mark, the keys' snapshot
/// is not the scenario's, the program is of another machine behaviour, or this bench's machine does not restore it.
pub(crate) fn held_snapshot(
    h: &Held,
    die: &Path,
    cache: &Path,
    scene: &Path,
    ngfxe: Option<&Path>,
    log: impl FnMut(&str),
) -> Result<PathBuf, String> {
    let bytes = std::fs::read(die).map_err(|e| format!("{}: {e}", die.display()))?;
    let mut p = Program {
        exe: ngfxe,
        log: None,
        behaviour: behaviour_of(&bytes),
    };
    held::snapshot(h, die, cache, scene, &mut p, log)
}

/// The text a [`Fixed`] state is keyed by in place of a script (`held::key`'s last part): its step and its presses.
fn fixed_text(f: &Fixed) -> String {
    format!("fixed: step {}, keys {}", f.step, f.keys)
}

/// The fixed held state `f`'s snapshot on `die` (no scenario: a family whose run takes no scripted user yet), made by
/// the program `ngfxe` names unless the cache has it, keyed as a scripted state is (`held::key`, its step and presses
/// in place of the script): `ngfxe run --no-landmarks` from power-on with its options and presses to its step, writing
/// the snapshot and its replay log, twice, the two snapshots equal section for section (the run is deterministic);
/// then [`Program`]'s check (the log's machine behaviour, the restore in this bench's machine). The presses are kept
/// beside it, as a scripted state's are, for a base's own.
///
/// # Errors
///
/// No program where the cache lacks the state, a run failed, the two snapshots differ, the check refused it.
pub(crate) fn fixed_snapshot(
    f: &Fixed,
    die: &Path,
    cache: &Path,
    ngfxe: Option<&Path>,
    mut log: impl FnMut(&str),
) -> Result<PathBuf, String> {
    use held::Maker as _;
    let bytes = std::fs::read(die).map_err(|e| format!("{}: {e}", die.display()))?;
    let mut p = Program {
        exe: ngfxe,
        log: None,
        behaviour: behaviour_of(&bytes),
    };
    let key = held::key(p.behaviour(), &bytes, &f.args, &f.prep, &fixed_text(f));
    let snap = cache.join(format!("held-{}-{key:016x}.snap", f.name));
    if snap.is_file() && held::presses(&snap).is_some() {
        return Ok(snap);
    }
    let dir = cache.join(format!("work-{}-{key:016x}-{}", f.name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let at = |name: &str| dir.join(name).display().to_string();
    let run = |extra: &[String]| {
        let mut a = vec![String::from("--flash"), die.display().to_string()];
        a.extend(f.args.iter().chain(&f.prep).cloned());
        if !f.keys.is_empty() {
            a.extend([String::from("--keys"), f.keys.clone()]);
        }
        a.extend([String::from("--steps"), f.step.to_string()]);
        a.extend(extra.iter().cloned());
        a.push(String::from("--quiet"));
        a
    };
    log(&format!(
        "held {}: {} from power-on to step {}, to a snapshot ...",
        f.name, f.build, f.step
    ));
    let _ = p.run(&run(&[String::from("--snapshot-out"), at("held.snap")]))?;
    log(&format!("held {}: the same run again ...", f.name));
    // its replay log names the same machine behaviour as the first's
    let _ = p.run(&run(&[String::from("--snapshot-out"), at("again.snap")]))?;
    let first = std::fs::read(dir.join("held.snap")).map_err(|e| format!("held {}: {e}", f.name))?;
    let second = std::fs::read(dir.join("again.snap"))
        .map_err(|e| format!("held {}: the second run's snapshot: {e}", f.name))?;
    if let Some(d) = held::differ(&first, &second)? {
        return Err(format!(
            "held {}: two runs to step {} differ: {d} (the machine is not deterministic)",
            f.name, f.step
        ));
    }
    let h = Held {
        name: f.name.clone(),
        build: f.build.clone(),
        args: f.args.clone(),
        prep: f.prep.clone(),
        script: String::new(),
    };
    p.check(&h, &bytes, &f.args, &first)
        .map_err(|e| format!("held {}: not kept: {e}", f.name))?;
    if let Err(e) = std::fs::rename(dir.join("held.snap"), &snap)
        && !snap.is_file()
    {
        return Err(format!("{}: {e}", snap.display()));
    }
    let kept = snap.with_extension("presses");
    std::fs::write(&kept, format!("step {}\nkeys {}\n", f.step, f.keys))
        .map_err(|e| format!("{}: {e}", kept.display()))?;
    let _ = std::fs::remove_dir_all(&dir);
    log(&format!("held {}: {}", f.name, snap.display()));
    Ok(snap)
}

/// Where a class held at state `name` of `all` starts: the state's snapshot on `die` (made unless the cache has it:
/// [`held_snapshot`], [`fixed_snapshot`]), the options every run from it takes, and the options it was made with (for a
/// base's own snapshot).
pub(crate) struct Start {
    /// The snapshot.
    pub(crate) snap: PathBuf,
    /// The state's options, `{scene}` spelled.
    pub(crate) args: Vec<String>,
    /// Its options and its preparation's, as its maker ran them.
    pub(crate) made_with: Vec<String>,
}

/// The start of a class held at state `name` ([`Start`]).
///
/// # Errors
///
/// As [`held_snapshot`] and [`fixed_snapshot`]; a state the file lacks.
pub(crate) fn start(
    all: &Classes,
    name: &str,
    die: &Path,
    cache: &Path,
    scene: &Path,
    ngfxe: Option<&Path>,
    log: impl FnMut(&str),
) -> Result<Start, String> {
    if let Some(f) = all.fixed.get(name) {
        let snap = fixed_snapshot(f, die, cache, ngfxe, log)?;
        return Ok(Start {
            snap,
            args: f.args.clone(),
            // its preparation's options too (`--call-in`): a base's own run is given what the maker's was, or refuses
            made_with: f.args.iter().chain(&f.prep).cloned().collect(),
        });
    }
    let state = all.held.get(name).ok_or_else(|| format!("no held state {name}"))?;
    let snap = held_snapshot(state, die, cache, scene, ngfxe, log)?;
    Ok(Start {
        snap,
        args: held::expand(&state.args, scene),
        made_with: [held::expand(&state.args, scene), held::expand(&state.prep, scene)].concat(),
    })
}

/// The run that makes a base commit's own snapshot of a held state: the bench's `run` of `build` from power-on with
/// the state's options (`args`, the recorded DSP where they name none), the presses kept beside this tree's snapshot,
/// to their step, writing `out`.
pub(crate) fn base_held_args(build: &str, args: &[String], p: &held::Presses, out: &Path) -> Vec<String> {
    let mut a = vec![String::from("run"), build.to_owned()];
    a.extend(args.iter().cloned());
    a.extend(held::recorded_dsp_unless_named(args, build));
    if !p.keys.is_empty() {
        a.extend([String::from("--keys"), p.keys.clone()]);
    }
    a.extend([
        String::from("--steps"),
        p.step.to_string(),
        String::from("--snapshot-out"),
        out.display().to_string(),
        String::from("--quiet"),
    ]);
    a
}

/// A base commit's own snapshot of the held state whose snapshot in this tree is `snap`: a base of another machine
/// may not restore this tree's (a section's version moved since: "'net' was saved by version 5 of its model; this
/// build's is 4"), so `base` (the base commit's bench) runs `build` from power-on with the state's options `args` and
/// the presses kept beside `snap` ([`held::presses`]) to their step, and writes its own. It is kept beside `snap`, named
/// by it and by the base program's bytes, unless the cache has it; `log` hears what happens.
///
/// # Errors
///
/// No presses beside `snap`, the base program unreadable, its run failed other than by refusing an option, or it
/// wrote no snapshot.
pub(crate) fn base_held_snapshot(
    base: &Path,
    build: &str,
    args: &[String],
    snap: &Path,
    mut log: impl FnMut(&str),
) -> Result<BaseOwn, String> {
    let p = held::presses(snap).ok_or_else(|| {
        format!(
            "{}: no presses kept beside it to make the base's own from",
            snap.display()
        )
    })?;
    let exe = std::fs::read(base).map_err(|e| format!("{}: {e}", base.display()))?;
    let stem = snap
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let exe_hash = ngfxe_digest::fnv::fnv1a64_of(&exe);
    let out = snap.with_file_name(format!("{stem}-base-{exe_hash:016x}.snap"));
    let out_no_time = snap.with_file_name(format!("{stem}-base-{exe_hash:016x}-notime.snap"));
    if out.is_file() {
        return Ok(BaseOwn::Made(out));
    }
    if out_no_time.is_file() {
        return Ok(BaseOwn::MadeWithoutTime(out_no_time));
    }
    let work = out.with_extension(format!("{}.part", std::process::id()));
    log(&format!(
        "held, the base's own: its presses to step {}, by {} ...",
        p.step,
        base.display()
    ));
    let run = |a: &[String]| {
        Command::new(base)
            .args(a)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", base.display()))
    };
    let mut a = base_held_args(build, args, &p, &work);
    let mut o = run(&a)?;
    let mut no_time = false;
    if !o.status.success() && has_time_off(args) && refuses_time_off(&String::from_utf8_lossy(&o.stderr)) {
        log(&format!(
            "held, the base's own: {} refuses `--net time=off` (\"{TIME_OFF_REFUSED}\"): a base from before the \
             network's time, whose network gives none; made again without the pair, and its runs leave it out",
            base.display()
        ));
        let _ = std::fs::remove_file(&work);
        a = base_held_args(build, &without_time_off(args), &p, &work);
        o = run(&a)?;
        no_time = true;
    }
    let out = if no_time { out_no_time } else { out };
    let refused = base_outcome(
        &a,
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        &String::from_utf8_lossy(&o.stderr),
    )?;
    if let Some(opt) = refused {
        log(&format!(
            "held, the base's own: its run takes no `{opt}`, so it cannot reach this state"
        ));
        return Ok(BaseOwn::Refused(opt));
    }
    if !work.is_file() {
        return Err(format!("{} wrote no snapshot to {}", base.display(), work.display()));
    }
    // another bench may have put the same one there meanwhile
    if let Err(e) = std::fs::rename(&work, &out)
        && !out.is_file()
    {
        return Err(format!("{}: {e}", out.display()));
    }
    let _ = std::fs::remove_file(&work);
    log(&format!("held, the base's own: {}", out.display()));
    Ok(if no_time {
        BaseOwn::MadeWithoutTime(out)
    } else {
        BaseOwn::Made(out)
    })
}

/// A base's refusal of `--net time=off`, its bench's words exactly: the `--net` of the benches from before the
/// network's time (0.4.5's).
pub(crate) const TIME_OFF_REFUSED: &str = "--net time=off: the bench takes off, gprs=1 or codec=NAME";

/// Whether a base's `run` failed on [`TIME_OFF_REFUSED`] alone: a line of its error output that is its words with the
/// bench's prefix, nothing looser.
fn refuses_time_off(stderr: &str) -> bool {
    says(stderr, TIME_OFF_REFUSED)
}

/// Whether a line of a bench's error output is `words` with the bench's prefix, nothing looser.
fn says(stderr: &str, words: &str) -> bool {
    stderr
        .lines()
        .any(|l| l.trim_end().strip_prefix("ngfxe-bench: ") == Some(words))
}

/// Whether the state's options hold the pair `--net time=off`.
pub(crate) fn has_time_off(args: &[String]) -> bool {
    args.windows(2).any(|w| w[0] == "--net" && w[1] == "time=off")
}

/// The state's options without the pair `--net time=off`, for a base from before the network's time.
pub(crate) fn without_time_off(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--net" && args.get(i + 1).is_some_and(|v| v == "time=off") {
            i += 2;
        } else {
            out.push(args[i].clone());
            i += 1;
        }
    }
    out
}

/// What a base commit's bench made of a held state ([`base_held_snapshot`]).
pub(crate) enum BaseOwn {
    /// Its own snapshot of the state.
    Made(PathBuf),
    /// Its own snapshot of the state, made without `--net time=off`, which it refused in [`TIME_OFF_REFUSED`]'s words:
    /// a base from before the network's time, whose network gives none. Its runs leave the pair out too.
    MadeWithoutTime(PathBuf),
    /// The option its `run` refused: it cannot reach the state.
    Refused(String),
}

/// The options a bench's `run` takes of a TIKU die alone.
const TIKU_ASKS: [&str; 3] = ["--call-in", "--mic", "--sounds"];

/// The option a bench's `run` with `args` refused, as its error names it: one it does not know (unknown argument
/// `--call-in`), or the first of [`TIKU_ASKS`] among `args`, on another die ([`machine::ASKS_REFUSED`]).
fn refused_option(stderr: &str, args: &[String]) -> Option<String> {
    if let Some((_, rest)) = stderr.split_once("unknown argument `") {
        let (opt, _) = rest.split_once('`')?;
        return Some(opt.to_owned());
    }
    if !says(stderr, machine::ASKS_REFUSED) {
        return None;
    }
    args.iter().find(|a| TIKU_ASKS.contains(&a.as_str())).cloned()
}

/// What a base's finished `run` with `args` came to: none, or the option it refused ([`refused_option`]), which leaves
/// the class to this tree's side.
///
/// # Errors
///
/// Any other failure: the base's run is broken, and the report ends on it.
fn base_outcome(args: &[String], code: i32, stdout: String, stderr: &str) -> Result<Option<String>, String> {
    if code != 0
        && let Some(opt) = refused_option(stderr, args)
    {
        return Ok(Some(opt));
    }
    held::outcome(args, code, stdout, stderr).map(|_| None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use held::Maker as _;
    use ngfxe_emu_proto::api::ReplayHeader;
    use ngfxe_emu_proto::encode_replay_header;
    use ngfxe_emu_proto::options::SessionOptions;
    use ngfxe_emu_session::MACHINE_BEHAVIOUR;

    /// A command line's words.
    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    /// A base's own snapshot of a held state: its bench's `run` of the build from power-on with the state's options,
    /// the presses kept beside this tree's snapshot, to their step, quiet; no `--keys` where there were no presses, and
    /// the state's own `--dsp` kept as it named it.
    #[test]
    fn a_base_makes_its_own_held_snapshot_by_the_presses_to_their_step() {
        let out = Path::new("cache/held-idle-1-base-2.snap");
        let p = held::Presses {
            step: 337_903_616,
            keys: String::from("26000000:pwr:1000000"),
        };
        let a = base_held_args("ab12-0100", &args("--net off --dsp hle"), &p, out);
        assert_eq!(
            a,
            args(
                "run ab12-0100 --net off --dsp hle --keys 26000000:pwr:1000000 --steps 337903616 --snapshot-out \
                 cache/held-idle-1-base-2.snap --quiet"
            )
        );
        let none = held::Presses {
            step: 9,
            keys: String::new(),
        };
        let a = base_held_args("ab12-0100", &args("--dsp lle"), &none, out);
        assert!(!a.iter().any(|w| w == "--keys"), "{a:?}");
        assert_eq!(
            a[a.len() - 5..],
            args("--steps 9 --snapshot-out cache/held-idle-1-base-2.snap --quiet")
        );
    }

    /// 0.4.6's refusal of a call on a die that is no TIKU one, its words exactly.
    const TIKU_ALONE: &str = "ngfxe-bench: --call-in and --mic: a TIKU machine's here (the session's machine); this \
                              die's is the bench's own\n";

    /// A base whose `run` refuses an option the state is made with leaves the class to this side and names the option,
    /// whether it does not know it or takes it of a TIKU die alone.
    #[test]
    fn a_base_that_refuses_an_option_names_it() {
        let a = args("run ab12-0100 --call-in 800M:+1 --dsp hle --steps 9");
        for refusal in [
            "ngfxe-bench: unknown argument `--call-in`\n",
            TIKU_ALONE,
            &format!("POLL pc=0\n{TIKU_ALONE}"),
        ] {
            assert_eq!(
                base_outcome(&a, 1, String::new(), refusal),
                Ok(Some(String::from("--call-in"))),
                "{refusal}"
            );
        }
    }

    /// A base whose `run` fails otherwise is broken: the report ends on it, with a call among its options too.
    #[test]
    fn a_base_whose_run_fails_ends_the_report() {
        let a = args("run ab12-0100 --call-in 800M:+1 --dsp hle --steps 9");
        for (code, failure) in [
            (1, "ngfxe-bench: ab12-0100: no such build"),
            (1, "ngfxe-bench: --call-in 800M:+1: STEP:FROM"),
            (1, "ngfxe-bench: --call-in and --mic: a TIKU machine's here"),
            (101, "thread 'main' panicked at src/machine.rs:1:1"),
            (-1, ""),
        ] {
            let e = base_outcome(&a, code, String::new(), failure).unwrap_err();
            assert!(e.contains(&format!("exited {code}: {failure}")), "{e}");
        }
        // the refusal's words without such an option in the run: not a refusal of this state's
        assert!(base_outcome(&args("run ab12-0100 --steps 9"), 1, String::new(), TIKU_ALONE).is_err());
        assert_eq!(base_outcome(&a, 0, String::new(), TIKU_ALONE), Ok(None));
    }

    /// The keys' run, whose snapshot is kept, logs beside it; the scenario's runs log nothing.
    #[test]
    fn the_run_that_writes_the_kept_snapshot_logs_beside_it() {
        let keys = args("--keys 1:lsk:2 --steps 9 --snapshot-out work/held.snap --quiet");
        assert_eq!(log_of(&keys), Some(PathBuf::from("work/held.log")));
        let again = args("--scenario work/reach.scn --snapshot-at 9 --snapshot-out work/scn.snap");
        assert_eq!(log_of(&again), None);
        assert_eq!(log_of(&args("--scenario work/reach.scn --steps 4000M")), None);
    }

    /// A state made by an `ngfxe` whose log names another machine behaviour, or none, or that wrote no log, is refused
    /// before its snapshot is restored; one of this bench's goes on to the restore.
    #[test]
    fn a_program_of_another_machine_behaviour_is_refused() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("bench-held-log").unwrap();
        let log = scratch.path().join("held.log");
        let write = |b: Option<u32>| {
            let h = ReplayHeader {
                headset_jack: false,
                options: SessionOptions::default(),
                start_media: Vec::new(),
                rtc: None,
                blobs: Vec::new(),
                machine_behaviour: b,
            };
            std::fs::write(&log, encode_replay_header(&h).unwrap()).unwrap();
        };
        let h = Held {
            name: String::from("idle"),
            build: String::from("ab12-0100"),
            args: Vec::new(),
            prep: Vec::new(),
            script: String::new(),
        };
        let mut p = Program {
            exe: Some(Path::new("ngfxe")),
            log: Some(log.clone()),
            behaviour: MACHINE_BEHAVIOUR,
        };
        write(Some(MACHINE_BEHAVIOUR + 1));
        let e = p.check(&h, b"die", &[], b"snapshot").unwrap_err();
        assert!(e.contains("another tree's ngfxe"), "{e}");
        write(None);
        let e = p.check(&h, b"die", &[], b"snapshot").unwrap_err();
        assert!(e.contains("names no machine behaviour"), "{e}");
        p.log = None;
        let e = p.check(&h, b"die", &[], b"snapshot").unwrap_err();
        assert!(e.contains("wrote no replay log"), "{e}");
        // this bench's behaviour: on to the restore, which a die of three bytes fails
        write(Some(MACHINE_BEHAVIOUR));
        p.log = Some(log.clone());
        let e = p.check(&h, b"die", &[], b"snapshot").unwrap_err();
        assert!(e.starts_with("this bench's machine"), "{e}");
    }

    /// A base from before the network's time runs a state made with `--net time=off` without the pair, and only on its
    /// bench's exact refusal: the pair goes wherever it stands, other `--net` values stay, and any other refusal (of
    /// another `--net` value, the same words without the bench's prefix, or more words after them) is not taken for it.
    #[test]
    fn a_base_from_before_the_networks_time_runs_without_time_off_on_its_exact_refusal() {
        let a = args("--dsp lle --net time=off --keys 5:sel:1");
        assert!(has_time_off(&a));
        assert_eq!(without_time_off(&a), args("--dsp lle --keys 5:sel:1"));
        assert_eq!(without_time_off(&args("--net time=off")), Vec::<String>::new());
        let kept = args("--net gprs=1 --dsp lle --net time=on");
        assert!(!has_time_off(&kept));
        assert_eq!(without_time_off(&kept), kept);
        assert!(refuses_time_off(
            "POLL pc=0 addr=0\nngfxe-bench: --net time=off: the bench takes off, gprs=1 or codec=NAME\n"
        ));
        assert!(refuses_time_off(
            "ngfxe-bench: --net time=off: the bench takes off, gprs=1 or codec=NAME\r\n"
        ));
        for other in [
            "ngfxe-bench: --net time=on: the bench takes off, gprs=1 or codec=NAME",
            "ngfxe-bench: --net time=off: the bench takes off, gprs=1, time=off or codec=NAME",
            "--net time=off: the bench takes off, gprs=1 or codec=NAME",
            "ngfxe-bench: --net time=off: the bench takes off, gprs=1 or codec=NAME (and more)",
            "ngfxe-bench: unknown argument `--net`",
            "",
        ] {
            assert!(!refuses_time_off(other), "{other}");
        }
    }
}
