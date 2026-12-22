// SPDX-License-Identifier: MPL-2.0

//! A pass: each side's program, the pool that runs `jobs` at a time, one unit's runs, the
//! scenario starts made first, every unit run under the run root; a pass's run root moved aside.

use super::*;

impl Opts {
    /// A's program: its binary, the variables every run gets, no arguments of its own.
    #[must_use]
    pub fn side_a(&self) -> Prog<'_> {
        Prog {
            exe: &self.a,
            env: &self.env,
            args: &[],
        }
    }

    /// B's: its binary, the same variables, and [`Opts::b_args`].
    #[must_use]
    pub fn side_b(&self) -> Prog<'_> {
        Prog {
            exe: &self.b,
            env: &self.env,
            args: &self.b_args,
        }
    }
}

/// Runs `f` on every item, `jobs` at a time, started in the items' order; the results in that order. A panic in `f`
/// is the caller's.
fn pool<T: Sync, R: Send>(items: &[T], jobs: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let mut got: Vec<(usize, R)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..jobs.clamp(1, items.len().max(1)))
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        let Some(item) = items.get(i) else { break };
                        mine.push((i, f(item)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    got.sort_by_key(|(i, _)| *i);
    got.into_iter().map(|(_, r)| r).collect()
}

pub(super) fn s(v: &str) -> String {
    v.to_owned()
}

/// One unit's runs with `exe`, under the run root `root` (`starts`: the scenario starts made in this pass).
#[allow(clippy::too_many_arguments)]
fn run_unit(
    exe: Prog<'_>,
    (boot_steps, dr4t_steps): (u64, u64),
    root: &Path,
    u: &Unit,
    scn: Option<&(ngfxe_scenarios::defs::Defs, ngfxe_scenarios::golden::Golden)>,
    rules: &Rules,
    starts: &BTreeMap<String, Start>,
    keys: &BTreeMap<PathBuf, String>,
) -> Result<(), Error> {
    let dir = root.join(&u.rel);
    let die = u.die.display().to_string();
    let mk = |d: &Path| std::fs::create_dir_all(d).map_err(|e| Error::io("make", d, &e));
    // the DSP the build's goldens were recorded on, where a run told nothing would run another (`--dsp hle` on the
    // first six builds, recorded on the stand-in; the scenarios' phases take it from the runner, `job::phase_args`): the
    // build table's, of the build `u.build` names (a die id, or a die's path)
    let recorded = ngfxe_trial_builds::recorded_dsp(&u.build);
    match &u.work {
        Work::Boot => {
            mk(&dir)?;
            let pts: Vec<String> = boot_points(boot_steps).iter().map(u64::to_string).collect();
            let args = vec![
                s("run"),
                s("--flash"),
                die,
                s("--steps"),
                (boot_steps + 1).to_string(),
                s("--snapshot-at"),
                pts.join(","),
                s("--snapshot-out"),
                dir.join("s.snap").display().to_string(),
            ];
            let args = [args, recorded].concat();
            run_logged(exe, &args, &dir, "boot").map(|_| ())
        }
        Work::Dr4t => {
            mk(&dir)?;
            let args = vec![
                s("run"),
                s("--flash"),
                die,
                s("--steps"),
                dr4t_steps.to_string(),
                s("--trace"),
                dir.join("s.dr4t").display().to_string(),
            ];
            let args = [args, recorded].concat();
            run_logged(exe, &args, &dir, "dr4t").map(|_| ())
        }
        Work::Dsp => {
            mk(&dir)?;
            let args = vec![
                s("run"),
                s("--flash"),
                die,
                s("--steps"),
                boot_steps.to_string(),
                s("--dsp-log"),
                s("--swi-log"),
            ];
            let args = [args, recorded].concat();
            run_logged(exe, &args, &dir, "dsp").map(|_| ())
        }
        Work::Plan(w) => {
            let Some((d, _)) = scn else {
                return Err(Error::Run(String::from("no scenario definitions")));
            };
            let script = plans::table::script_on(&u.build, w.scenario(), d).map_err(Error::Format)?;
            match w {
                plans::Which::Plan(p) => plans::run_plan(exe, &u.die, &recorded, p, &script, &dir),
                plans::Which::Rewind(r) => plans::run_rewind(exe, &u.die, &recorded, r, &script, &dir),
            }
        }
        Work::Starts => Ok(()),
        Work::Scenario(j) => {
            let Some((d, _)) = scn else {
                return Err(Error::Run(String::from("no scenario definitions")));
            };
            let st = keys.get(&u.rel).and_then(|k| starts.get(k));
            scenarios::run(exe, d, rules, j, st)
        }
    }
}

/// The folder of built-in sounds a program finds beside itself (`ngfxe_host::sounds::BESIDE`).
pub(super) const SOUNDS: &str = "sounds";

/// The manifest a sounds folder holds, today's first: `sounds.yaml`, or a base's from before the YAML,
/// `sounds.json` (`ngfxe_host::sounds::MANIFEST`).
pub(super) const SOUNDS_MANIFESTS: [&str; 2] = ["sounds.yaml", "sounds.json"];

/// A side's built-in sounds beside the binary it runs as: the `sounds/` beside `exe` (the side's tree's, which
/// `cargo xtask parity ab` puts there) copied whole beside `bin`, whatever the other side left there taken away first
/// — so each side hears its own set, and one with none finds what it finds itself. Whether it copied.
pub(super) fn sounds_beside(exe: &Path, bin: &Path) -> Result<bool, Error> {
    fn copy(from: &Path, to: &Path) -> Result<(), Error> {
        std::fs::create_dir_all(to).map_err(|e| Error::io("make", to, &e))?;
        for entry in std::fs::read_dir(from).map_err(|e| Error::io("list", from, &e))? {
            let entry = entry.map_err(|e| Error::io("list", from, &e))?;
            let (src, dst) = (entry.path(), to.join(entry.file_name()));
            if entry.path().is_dir() {
                copy(&src, &dst)?;
            } else {
                std::fs::copy(&src, &dst).map_err(|e| Error::io("copy", &src, &e))?;
            }
        }
        Ok(())
    }
    let Some(to) = bin.parent().map(|d| d.join(SOUNDS)) else {
        return Ok(false);
    };
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| Error::io("remove", &to, &e))?;
    }
    match exe.parent().map(|d| d.join(SOUNDS)) {
        Some(from) if from.is_dir() => copy(&from, &to).map(|()| true),
        _ => Ok(false),
    }
}

/// `exe` copied to `bin`, the one place every pass runs its binary in. The binary the pass before left there is renamed,
/// not written over: one that has only just ended can stay mapped for a while (on Windows a virus scanner reads it),
/// and a mapped file refuses the write, though not a new name. The renamed one goes with the scratch, or at the next
/// pass.
pub(super) fn program_at(exe: &Path, bin: &Path) -> Result<(), Error> {
    if bin.exists() {
        let aside = (0u32..)
            .map(|n| bin.with_extension(format!("{n}.before")))
            .find(|p| std::fs::remove_file(p).is_ok() || !p.exists())
            .unwrap_or_else(|| bin.with_extension("before"));
        std::fs::rename(bin, &aside).map_err(|e| Error::io("rename", bin, &e))?;
    }
    std::fs::copy(exe, bin)
        .map(|_| ())
        .map_err(|e| Error::io("copy", exe, &e))
}

/// One pass: `side`'s binary copied to `bin` with its built-in sounds ([`sounds_beside`]), every unit
/// run under `root`; each unit's outcome by its directory. `log` hears each unit as it ends.
#[allow(clippy::too_many_arguments)]
pub(super) fn pass(
    side: Prog<'_>,
    bin: &Path,
    lengths: (u64, u64),
    root: &Path,
    units: &[Unit],
    scn: Option<&(ngfxe_scenarios::defs::Defs, ngfxe_scenarios::golden::Golden)>,
    jobs: usize,
    tag: &str,
    log: &(dyn Fn(&str) + Sync),
) -> Result<BTreeMap<PathBuf, Result<(), String>>, Error> {
    if let Some(d) = bin.parent() {
        std::fs::create_dir_all(d).map_err(|e| Error::io("make", d, &e))?;
    }
    program_at(side.exe, bin)?;
    sounds_beside(side.exe, bin)?;
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).map_err(|e| Error::io("make", root, &e))?;
    let rules = Rules::new();
    // the scenario starts first, each made once by this pass's binary (scenarios::starts)
    let mut starts: BTreeMap<String, Start> = BTreeMap::new();
    let mut keys: BTreeMap<PathBuf, String> = BTreeMap::new();
    if let Some((d, _)) = scn {
        let jobs_s: Vec<&Unit> = units.iter().filter(|u| matches!(u.work, Work::Scenario(_))).collect();
        let sj: Vec<scenarios::ScnJob> = jobs_s
            .iter()
            .filter_map(|u| match &u.work {
                Work::Scenario(j) => Some((**j).clone()),
                _ => None,
            })
            .collect();
        let mut die_sha: BTreeMap<String, String> = BTreeMap::new();
        for u in &jobs_s {
            if !die_sha.contains_key(&u.build) {
                let bytes = std::fs::read(&u.die).map_err(|e| Error::io("read", &u.die, &e))?;
                die_sha.insert(
                    u.build.clone(),
                    ngfxe_digest::Hex(&ngfxe_digest::sha256(&bytes)).to_string(),
                );
            }
        }
        let (k, all) = scenarios::starts(d, &sj, |b| root.join(starts_rel(b)), &die_sha);
        for (u, key) in jobs_s.iter().zip(k) {
            if let Some(key) = key {
                keys.insert(u.rel.clone(), key);
            }
        }
        let todo: Vec<(String, Start)> = all.into_iter().collect();
        let t0 = Instant::now();
        let made = pool(&todo, jobs, |(key, st)| {
            let die = units
                .iter()
                .find(|u| u.build == st.build)
                .map(|u| u.die.clone())
                .unwrap_or_default();
            (key.clone(), start::make(st.clone(), &rules, bin, &die))
        });
        for (key, st) in made {
            log(&format!(
                "  {tag}  start {:<10} {} ({})",
                st.build,
                if st.snap.is_some() {
                    format!("at step {}", st.step)
                } else {
                    format!("none: {}", st.why)
                },
                st.how
            ));
            starts.insert(key, st);
        }
        if !starts.is_empty() {
            log(&format!(
                "  {tag}  {} start(s) in {:.0} s",
                starts.len(),
                t0.elapsed().as_secs_f64()
            ));
        }
    }
    let out = pool(units, jobs, |u| {
        let t0 = Instant::now();
        let prog = Prog { exe: bin, ..side };
        let r = run_unit(prog, lengths, root, u, scn, &rules, &starts, &keys).map_err(|e| e.to_string());
        log(&format!(
            "  {tag}  {:<9} {:<10} {:<18} {:>6.1} s{}",
            u.leg.name(),
            u.build,
            u.name,
            t0.elapsed().as_secs_f64(),
            match &r {
                Ok(()) => String::new(),
                Err(e) => format!("  ERROR {e}"),
            }
        ));
        (u.rel.clone(), r)
    });
    Ok(out.into_iter().collect())
}

/// Moves `from` to `to` (a pass's run root aside), `to` removed first.
pub(super) fn move_dir(from: &Path, to: &Path) -> Result<(), Error> {
    let _ = std::fs::remove_dir_all(to);
    std::fs::rename(from, to).map_err(|e| Error::io("move", from, &e))
}
