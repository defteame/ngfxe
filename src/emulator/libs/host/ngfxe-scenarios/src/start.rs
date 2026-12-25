// SPDX-License-Identifier: MPL-2.0

//! Starting from the booted phone ([`Start`], [`start_of`], [`make`]).
//!
//! Most scenarios first wait for the idle screen, 300–500 M steps into the boot. The emulator is deterministic, so
//! every run with the same first line on the same machine (the binary, the die, the landmarks, the options that shape
//! the machine) meets it at the same step S. That boot is made once, and the machine is kept as a snapshot at the top
//! of the loop at step S − 1, taken by a second boot with no script running so that it holds the phone alone. Each run
//! restores it and starts its own script there: its first line, with `settle=0`, is met at once at S, and from there
//! both runs are the same machine running the same script, poll for poll (`--snapshot-check` checks that line for
//! line, and the machine at each phase's end).
//!
//! The snapshots are cached beside the die (`<dies>/<die id>/r<N>/starts/<key>/`), keyed by the SHA-256 of this
//! binary, the die's, the landmarks, the machine's options and the first line.

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use ngfxe_emu_spec::count::parse_count_all;

use super::job::{self, Job};
use super::report::{self, Rules};

/// The maker's method, part of a start's key: bump it when the method changes. 2: the phone alone, kept by a boot with
/// no script running.
const START_FORMAT: u32 = 2;
/// Options that shape the machine: part of a start's key, and the snapshot is made with them. `--dsp` comes from
/// `ngfxe scenario --dsp`, or from the runner where a build's goldens were recorded under a DSP mode other than its
/// default (`job::phase_args`).
const START_MACHINE: [&str; 9] = [
    "--lcd",
    "--sim",
    "--camera",
    "--battery",
    "--net",
    "--adc",
    "--poll-k",
    "--flash-id",
    "--dsp",
];
/// Machine-shaping flags without a value.
const START_MACHINE_FLAGS: [&str; 3] = ["--nor-instant", "--no-irq-deliver", "--no-osmo"];
/// The world's events: a restored run plays those after the snapshot, so a phase may start there when all of its
/// events come later.
const START_EVENTS: [&str; 3] = ["--call-in", "--sms-in", "--hangup"];
/// What a run writes; not the machine.
const START_OUTPUTS: [&str; 1] = ["--nor-out"];
/// A start serves at least this many runs of one check, or the runs boot: its snapshot costs two boots.
pub const START_MIN_RUNS: usize = 3;
/// A phase's step budget when it names none.
const DEFAULT_STEPS: u64 = super::defs::DEFAULT_STEPS;

/// A phase's options as a start sees them: the options that shape the machine and the steps of its world events.
/// `None` when the boot cannot be skipped: an option the boot reads (`--rtc`, `--keys`, …), an option not known here,
/// or a machine option naming the job's own files.
#[must_use]
pub fn split(args: &[String]) -> Option<(Vec<String>, Vec<u64>)> {
    let (mut machine, mut times) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if START_MACHINE_FLAGS.contains(&a) {
            machine.push(a.to_owned());
            i += 1;
            continue;
        }
        let v = args.get(i + 1)?;
        if START_MACHINE.contains(&a) {
            if v.contains("{work}") || v.contains("{die}") {
                return None;
            }
            machine.push(a.to_owned());
            machine.push(v.clone());
        } else if START_EVENTS.contains(&a) {
            // the event's step, read as `ngfxe run` reads it
            times.push(parse_count_all(v.split(':').next().unwrap_or(v))?);
        } else if !START_OUTPUTS.contains(&a) {
            return None;
        }
        i += 2;
    }
    Some((machine, times))
}

/// The first line of a run restored at S − 1: the same checkpoint, met at the first poll (its screen has been at rest
/// since before the snapshot).
#[must_use]
pub fn resume_line(line: &str) -> String {
    let mut t: Vec<&str> = line.split_whitespace().filter(|t| !t.starts_with("settle=")).collect();
    t.push("settle=0");
    t.join(" ")
}

/// Where the runs with one first line on one machine start: that line's screen, reached by one boot and kept as a
/// snapshot.
#[derive(Clone, Debug, Default)]
pub struct Start {
    /// Its cache key.
    pub key: String,
    /// The build.
    pub build: String,
    /// The options that shape the machine (`{scene}` as is).
    pub machine: Vec<String>,
    /// Its runs intercept an ASSERT or a RESET.
    pub landmarks: bool,
    /// The first line, as each of its runs has it.
    pub line: String,
    /// Its cache entry.
    pub dir: PathBuf,
    /// `{scene}` for its runs: a fixed path, which the snapshot names.
    pub scene: PathBuf,
    /// The runs of this check that start here.
    pub runs: usize,
    /// The snapshot, once made.
    pub snap: Option<PathBuf>,
    /// S: the step the first line's screen is met at.
    pub at: u64,
    /// The step the snapshot holds, S − 1.
    pub step: u64,
    /// Why there is no snapshot: its runs boot.
    pub why: String,
    /// `cached`, or how it was made.
    pub how: String,
}

/// What a start is keyed by besides its build, line, machine and landmarks: this binary and the die.
#[derive(Clone, Debug)]
pub struct Ident {
    /// The SHA-256 of the binary that runs the phases.
    pub ngfxe: String,
    /// The SHA-256 of the die.
    pub die: String,
}

/// The start a job's first phase can have (not made), or `None` when it must boot: a booted twin, a `plain` or `boot`
/// scenario, a phase on another flash or with an RTC offset, an option the boot reads, the camera in little light
/// or in noise ([`job::DUSK`] and [`job::GRAIN`], files of the job's own), or a first line that is not a checkpoint.
#[must_use]
pub fn start_of(defs: &super::defs::Defs, j: &Job, root: &Path, ident: &Ident) -> Option<Start> {
    let s = &defs.scenarios[j.scenario];
    if j.boot || s.plain || s.boot {
        return None;
    }
    let ph = s.phases.first()?;
    let sp = split(&job::phase_args(defs, j, ph))?;
    if ph.flash != "{die}" || ph.rtc_offset.is_some() {
        return None;
    }
    let (lines, missing) = job::phase_lines(defs, j, 0).ok()?;
    if !missing.is_empty()
        || lines
            .first()
            .is_none_or(|l| l.split_whitespace().next() != Some("screen"))
    {
        return None;
    }
    let machine = sp.0;
    if machine.iter().any(|a| a.contains(job::DUSK) || a.contains(job::GRAIN)) {
        return None;
    }
    let scene = root.join("scene.ppm");
    let landmarks = job::landmarks(defs, s, &j.build);
    // the options as the run sees them: the scene's path is part of the machine's identity, so a cache that moved
    // makes new snapshots
    let shown: Vec<String> = machine
        .iter()
        .map(|a| a.replace("{scene}", &scene.display().to_string()))
        .collect();
    let blob = serde_json::json!({
        "build": j.build, "die": ident.die, "format": START_FORMAT, "landmarks": landmarks,
        "line": lines[0], "machine": shown, "ngfxe": ident.ngfxe,
    })
    .to_string();
    let key = ngfxe_digest::sha256_hex(blob.as_bytes())[..20].to_owned();
    Some(Start {
        dir: root.join(&key),
        key,
        build: j.build.clone(),
        machine,
        landmarks,
        line: lines[0].clone(),
        scene,
        ..Start::default()
    })
}

/// Whether every world event of the phase comes after the first screen, so the restored run plays it where the booted
/// run would.
#[must_use]
pub fn fits(args: &[String], st: &Start) -> bool {
    split(args).is_some_and(|(_, times)| times.iter().all(|t| *t > st.at))
}

/// Boots to the start's first screen and keeps the machine at S − 1, or finds it in the cache. Never fails: a start
/// that cannot be made says why in `why`, and its runs boot.
#[must_use]
pub fn make(mut st: Start, rules: &Rules, exe: &Path, die: &Path) -> Start {
    match make_inner(&mut st, rules, exe, die) {
        Ok(()) => st,
        Err(e) => {
            st.snap = None;
            st.why = format!("the maker failed: {e}");
            st
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    at: u64,
    step: u64,
    line: String,
    machine: Vec<String>,
    build: String,
    boots: u32,
    seconds: f64,
}

fn make_inner(st: &mut Start, rules: &Rules, exe: &Path, die: &Path) -> Result<(), String> {
    let meta = st.dir.join("meta.json");
    let idle = st.dir.join("idle.snap");
    if meta.is_file() && idle.is_file() {
        let m: Meta = serde_json::from_slice(&std::fs::read(&meta).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", meta.display()))?;
        st.snap = Some(idle);
        st.at = m.at;
        st.step = m.step;
        st.how = String::from("cached");
        // last used: what pruning keeps
        if let Ok(f) = std::fs::File::options().append(true).open(&meta) {
            let _ = f.set_modified(SystemTime::now());
        }
        return Ok(());
    }
    let t0 = Instant::now();
    let root = st
        .dir
        .parent()
        .ok_or("a start's directory has no parent")?
        .to_path_buf();
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let tag = format!("{}-{:?}", std::process::id(), std::thread::current().id())
        .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "");
    if st.machine.iter().any(|a| a.contains("{scene}")) && !st.scene.is_file() {
        let tmp_scene = root.join(format!("scene.ppm.{tag}"));
        job::write_scene(&tmp_scene)?;
        std::fs::rename(&tmp_scene, &st.scene).map_err(|e| format!("{}: {e}", st.scene.display()))?;
    }
    let tmp = root.join(format!("{}.tmp-{tag}", st.key));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let maker = tmp.join("maker.scn");
    std::fs::write(&maker, format!("{}\nend\n", st.line)).map_err(|e| e.to_string())?;
    let mut phone: Vec<String> = vec![String::from("run"), String::from("--flash"), die.display().to_string()];
    if !st.landmarks {
        phone.push(String::from("--no-landmarks"));
    }
    phone.extend(
        st.machine
            .iter()
            .map(|a| a.replace("{scene}", &st.scene.display().to_string())),
    );
    let first = st.line.split_whitespace().nth(1).unwrap_or("").to_owned();
    let run = |extra: &[String], name: &str| -> Result<job::Ran, String> {
        let mut args = phone.clone();
        args.extend(extra.iter().cloned());
        let r = job::run_process(exe, &args)?;
        let shown = std::iter::once(exe.display().to_string())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        let _ = std::fs::write(tmp.join(name), format!("{shown}\n{}{}", r.out, r.err));
        Ok(r)
    };
    // one boot to the first screen, the maker's script watching: S
    let p = run(
        &[
            String::from("--steps"),
            DEFAULT_STEPS.to_string(),
            String::from("--scenario"),
            maker.display().to_string(),
        ],
        "maker-boot.txt",
    )?;
    let mut pr = report::parse_run(rules, &p.out);
    pr.rc = p.code;
    pr.other_chip = report::of_another_chip(&st.build);
    let why = report::run_problems(
        rules,
        &format!("start {}", st.build),
        &p.out,
        &p.err,
        &mut pr,
        &[],
        &tmp,
        false,
    );
    let at = match pr.checkpoints.first() {
        Some((name, _, step)) if why.is_empty() && *name == first => *step,
        _ => {
            return Err(format!(
                "the boot to the first screen: {}",
                if why.is_empty() {
                    String::from("no checkpoint")
                } else {
                    why.join(" | ")
                }
            ));
        }
    };
    // the phone alone at S - 1: the same boot with no script running, kept at the top of the loop there
    let keep = at - 1;
    let end = tmp.join("end.snap");
    let p = run(
        &[
            String::from("--steps"),
            (keep + 1).to_string(),
            String::from("--snapshot-at"),
            keep.to_string(),
            String::from("--snapshot-out"),
            end.display().to_string(),
        ],
        &format!("maker-{keep}.txt"),
    )?;
    let point = rules
        .snap_point
        .captures(&p.out)
        .filter(|m| m[1].parse::<u64>().ok() == Some(keep))
        .map(|m| PathBuf::from(m[2].trim()));
    let Some(point) = point.filter(|_| report::RUN_EXITS.contains(&p.code)) else {
        let last = p.err.trim().lines().last().unwrap_or("").to_owned();
        return Err(format!("no snapshot at step {keep}: ngfxe exit {}: {last}", p.code));
    };
    std::fs::rename(&point, tmp.join("idle.snap")).map_err(|e| format!("{}: {e}", point.display()))?;
    let _ = std::fs::remove_file(&end);
    let boots = 2;
    let m = Meta {
        at,
        step: keep,
        line: st.line.clone(),
        machine: st.machine.clone(),
        build: st.build.clone(),
        boots,
        seconds: (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    };
    std::fs::write(
        tmp.join("meta.json"),
        serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut moved = false;
    for attempt in 0..4 {
        match std::fs::rename(&tmp, &st.dir) {
            Ok(()) => {
                moved = true;
                break;
            }
            Err(e) => {
                if st.dir.join("meta.json").is_file() {
                    // another check made it first
                    let _ = std::fs::remove_dir_all(&tmp);
                    break;
                }
                if attempt == 3 {
                    return Err(format!("{}: {e}", st.dir.display()));
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
    }
    let m: Meta = serde_json::from_slice(&std::fs::read(st.dir.join("meta.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    st.snap = Some(st.dir.join("idle.snap"));
    st.at = m.at;
    st.step = m.step;
    st.how = if moved {
        format!(
            "made in {:.0} s ({boots} boot{})",
            t0.elapsed().as_secs_f64(),
            if boots > 1 { "s" } else { "" }
        )
    } else {
        String::from("cached")
    };
    prune(&root, 12, 6 * 3600);
    Ok(())
}

/// Prunes a build's starts: the `keep` last used stay, and any used in the last `fresh` seconds (another check may be
/// running from it); a maker's leftovers older than an hour are removed.
pub fn prune(root: &Path, keep: usize, fresh: u64) {
    let now = SystemTime::now();
    let age = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .map_or(0, |d| d.as_secs())
    };
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut used: Vec<(u64, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.contains(".tmp-") {
            if age(&p) > 3600 {
                let _ = std::fs::remove_dir_all(&p);
            }
            continue;
        }
        let meta = p.join("meta.json");
        if meta.is_file() {
            used.push((age(&meta), p));
        }
    }
    used.sort_by_key(|(a, _)| *a);
    for (a, d) in used.into_iter().skip(keep) {
        if a > fresh {
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
