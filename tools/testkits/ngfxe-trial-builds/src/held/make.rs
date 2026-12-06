// SPDX-License-Identifier: MPL-2.0

//! **The maker** (the feature `held`): `ngfxe run --no-landmarks` reaches a held state in three runs, by whatever runs
//! it ([`Maker`]: the bench's built program, a trial's own command line in process), and the snapshot goes into the
//! cache under its key ([`snapshot`]).
//!
//! The three runs (the bench's classes file's header says why): the scenario, whose `SCN key` lines give every press's
//! step and whose `SCN mark hold` gives the step; the same presses as `--keys` with no scenario, `--steps` to the mark,
//! writing the snapshot (a snapshot taken under a scenario carries its section, and a run without one refuses it); and
//! the scenario again with `--snapshot-at` the mark's step, whose snapshot must equal the keys' section for section but
//! for the scenario's own — the held state is exactly where the scenario was (which also holds for a state in motion,
//! where no screen hash would).

use std::path::{Path, PathBuf};

/// A state `ngfxe run` reaches once and the cache keeps as a snapshot: a `[held.NAME]` of the bench's classes file
/// (`tools/measure/ngfxe-bench/classes.toml`, whose header is the format).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// Its name.
    pub name: String,
    /// The die: a build's name in the dies' cache.
    pub build: String,
    /// Machine options every run from it takes (`{scene}` spelled as the camera's still scene: [`expand`]).
    pub args: Vec<String>,
    /// Options only the run that reaches it takes.
    pub prep: Vec<String>,
    /// The scenario that reaches it (ending with `mark hold`, `end`).
    pub script: String,
}

/// What runs `ngfxe run --no-landmarks` for [`snapshot`], and the machine behaviour the states it makes are keyed by.
pub trait Maker {
    /// The machine behaviour the held states are keyed by (the session's `MACHINE_BEHAVIOUR`): the one of the machine
    /// that runs from them.
    fn behaviour(&self) -> u32;

    /// `ngfxe run --no-landmarks ARGS…`: its stdout, or why it failed ([`outcome`]'s words).
    ///
    /// # Errors
    ///
    /// The program could not be run, or it exited with another code than 0.
    fn run(&mut self, args: &[String]) -> Result<String, String>;

    /// Whether `snapshot`, the state `h` made on `die` (the die's bytes) with `args` (its options as the runs took
    /// them), may go into the cache under the key [`Maker::behaviour`] names: a maker whose program may be another
    /// machine than the key's says why not. Any may, by default.
    ///
    /// # Errors
    ///
    /// Why the snapshot is not kept.
    fn check(&mut self, h: &Held, die: &[u8], args: &[String], snapshot: &[u8]) -> Result<(), String> {
        let _ = (h, die, args, snapshot);
        Ok(())
    }
}

/// A finished `ngfxe run --no-landmarks ARGS…` as [`Maker::run`] answers: its stdout when it exited 0, else why — the
/// code, its stderr and its stdout's last eight lines.
///
/// # Errors
///
/// An exit code other than 0.
pub fn outcome(args: &[String], code: i32, stdout: String, stderr: &str) -> Result<String, String> {
    if code == 0 {
        return Ok(stdout);
    }
    let tail: Vec<&str> = stdout.lines().rev().take(8).collect();
    Err(format!(
        "ngfxe run --no-landmarks {} exited {code}: {} | {}",
        args.join(" "),
        stderr.trim(),
        tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
    ))
}

/// [`crate::recorded_dsp`] — `--dsp` and what `build` was recorded on, where its default is another — unless `args`
/// already name a DSP (`--dsp`, or a replay's): empty then.
#[must_use]
pub fn recorded_dsp_unless_named(args: &[String], build: &str) -> Vec<String> {
    if args.iter().any(|a| a == "--dsp" || a == "--replay") {
        return Vec::new();
    }
    crate::recorded_dsp(build)
}

/// The value after `key=` in a line of `k=v` words.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
}

/// What the scenario run printed: the presses as `--keys`, the mark's step, hash and region.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reached {
    /// `STEP:KEY:HOLD,…`.
    keys: String,
    /// The mark's step.
    step: u64,
    /// The mark's screen hash.
    hash: String,
    /// Its region.
    region: String,
}

/// Reads the scenario run's `SCN` lines (`SCN key NAME step=S down|up`, `SCN mark hold step=N hash=H region=R`,
/// `SCN result PASS …`).
///
/// # Errors
///
/// The scenario did not pass, or no mark, or a press without its release.
fn reached(stdout: &str) -> Result<Reached, String> {
    let result = stdout
        .lines()
        .find(|l| l.starts_with("SCN result"))
        .ok_or("the scenario printed no result")?;
    if !result.starts_with("SCN result PASS") {
        return Err(format!("the scenario failed: {result}"));
    }
    let mut downs: Vec<(String, u64)> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for l in stdout.lines().filter(|l| l.starts_with("SCN key ")) {
        let mut w = l.split_whitespace().skip(2);
        let name = w.next().ok_or_else(|| format!("`{l}`"))?.to_owned();
        let step: u64 = field(l, "step")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("`{l}`: no step"))?;
        if l.ends_with(" down") {
            downs.push((name, step));
        } else if l.ends_with(" up") {
            let i = downs
                .iter()
                .position(|(n, _)| *n == name)
                .ok_or_else(|| format!("`{l}`: a release without its press"))?;
            let (n, at) = downs.remove(i);
            keys.push(format!("{at}:{n}:{}", step - at));
        }
    }
    if let Some((n, _)) = downs.first() {
        return Err(format!("the key {n} is still down at the mark"));
    }
    let mark = stdout
        .lines()
        .find(|l| l.starts_with("SCN mark ") && l.split_whitespace().nth(2) == Some("hold"))
        .ok_or("the scenario marked no `hold`")?;
    Ok(Reached {
        keys: keys.join(","),
        step: field(mark, "step")
            .and_then(|s| s.parse().ok())
            .ok_or("the mark has no step")?,
        hash: field(mark, "hash").ok_or("the mark has no hash")?.to_owned(),
        region: field(mark, "region").ok_or("the mark has no region")?.to_owned(),
    })
}

/// The first section (by name, the scenario's own left out) whose bytes differ between two D4SN files at the same
/// step, or `None` when every one is equal.
///
/// # Errors
///
/// A file that is not a well-framed D4SN.
pub fn differ(a: &[u8], b: &[u8]) -> Result<Option<String>, String> {
    let h = ngfxe_emu_state::d4sn::HEADER_BYTES;
    let sections = |f: &[u8]| -> Result<Vec<(String, Vec<u8>)>, String> {
        let payload = f.get(h..).ok_or("a snapshot shorter than its header")?;
        ngfxe_emu_state::Framing::new(payload)
            .map(|s| {
                let s = s.map_err(|e| e.why)?;
                Ok((s.name_lossy(), payload[s.range].to_vec()))
            })
            .filter(|r| r.as_ref().map_or(true, |(n, _)| n != "scenario"))
            .collect()
    };
    let (sa, sb) = (sections(a)?, sections(b)?);
    if sa.len() != sb.len() {
        return Ok(Some(format!("{} sections against {}", sa.len(), sb.len())));
    }
    for ((na, pa), (nb, pb)) in sa.iter().zip(&sb) {
        if na != nb {
            return Ok(Some(format!("section {na} against {nb}")));
        }
        if pa != pb {
            let k = pa
                .iter()
                .zip(pb)
                .position(|(x, y)| x != y)
                .unwrap_or(pa.len().min(pb.len()));
            return Ok(Some(format!("section {na} from byte {k}")));
        }
    }
    Ok(None)
}

/// `args` with `{scene}` spelled as `scene`.
#[must_use]
pub fn expand(args: &[String], scene: &Path) -> Vec<String> {
    args.iter()
        .map(|a| a.replace("{scene}", &scene.display().to_string()))
        .collect()
}

/// Where this process makes held state `name` of cache key `key`: its own folder, by the key and the process
/// (two bench processes making the same state, for two machine behaviours or one, each in `work-<name>/` failed one of
/// them), so no other maker's runs write or remove its files.
fn work_dir(cache: &Path, name: &str, key: u64) -> PathBuf {
    cache.join(format!("work-{name}-{key:016x}-{}", std::process::id()))
}

/// How a held state's snapshot was reached from power-on: the mark's step and the presses before it, as `--keys`
/// spells them (empty: none). Kept beside the snapshot (`<snapshot>.presses`), so another machine (a base commit's)
/// makes its own snapshot of the same state by running them ([`presses`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presses {
    /// The mark's step: where the snapshot stands.
    pub step: u64,
    /// `STEP:KEY:HOLD,…`, or empty.
    pub keys: String,
}

/// Where the presses of the held snapshot `snap` are kept.
fn presses_path(snap: &Path) -> PathBuf {
    snap.with_extension("presses")
}

/// The presses that reach the held snapshot `snap` ([`Presses`]), as its maker kept them beside it; `None` where none
/// were kept (a snapshot made before they were).
#[must_use]
pub fn presses(snap: &Path) -> Option<Presses> {
    let text = std::fs::read_to_string(presses_path(snap)).ok()?;
    let mut lines = text.lines();
    let step = lines.next()?.strip_prefix("step ")?.parse().ok()?;
    let keys = lines.next()?.strip_prefix("keys")?.trim_start().to_owned();
    Some(Presses { step, keys })
}

/// The held state `h`'s snapshot on `die` in `cache` (`<cache>/bench/` for the bench's), made by `maker`'s
/// `ngfxe run` unless the cache has it with its presses ([`presses`]), `scene` the camera's still scene `{scene}`
/// spells; `log` hears what happens. Two makers at once each work in their own folder (`work-<name>-<key>-<process>`)
/// and the first to finish puts the snapshot in place (the same bytes: its key names everything that makes it); a
/// snapshot the maker's [`Maker::check`] refuses is never put there.
///
/// # Errors
///
/// A run failed, the scenario did not reach its mark, the keys' snapshot is not the scenario's, or the maker's check
/// refused it.
pub fn snapshot(
    h: &Held,
    die: &Path,
    cache: &Path,
    scene: &Path,
    maker: &mut impl Maker,
    mut log: impl FnMut(&str),
) -> Result<PathBuf, String> {
    let bytes = std::fs::read(die).map_err(|e| format!("{}: {e}", die.display()))?;
    let args = expand(&h.args, scene);
    let prep = expand(&h.prep, scene);
    let key = super::key(maker.behaviour(), &bytes, &args, &prep, &h.script);
    let snap = cache.join(format!("held-{}-{key:016x}.snap", h.name));
    if snap.is_file() && presses(&snap).is_some() {
        return Ok(snap);
    }
    let dir = work_dir(cache, &h.name, key);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let at = |name: &str| dir.join(name).display().to_string();
    let script = at("reach.scn");
    std::fs::write(&script, &h.script).map_err(|e| format!("{}: {e}", dir.display()))?;
    // the DSP the build was recorded on where the state names none and its default is another (`--dsp hle` on the
    // first six builds, recorded on the stand-in): the machine every state of theirs was made on, so its key stays
    let args = [args.clone(), recorded_dsp_unless_named(&args, &h.build)].concat();
    let flash = || vec![String::from("--flash"), die.display().to_string()];
    log(&format!("held {}: the scenario on {} ...", h.name, h.build));
    let mut a = flash();
    a.extend(args.iter().cloned());
    a.extend(prep.iter().cloned());
    a.extend([
        String::from("--scenario"),
        script.clone(),
        String::from("--steps"),
        String::from("4000M"),
    ]);
    let r = reached(&maker.run(&a)?).map_err(|e| format!("held {}: {e}", h.name))?;
    log(&format!(
        "held {}: the mark at step {} (hash {}); its presses as --keys, to a snapshot ...",
        h.name, r.step, r.hash
    ));
    let mut a = flash();
    a.extend(args.iter().cloned());
    a.extend(prep.iter().cloned());
    if !r.keys.is_empty() {
        a.extend([String::from("--keys"), r.keys.clone()]);
    }
    a.extend([
        String::from("--steps"),
        r.step.to_string(),
        String::from("--snapshot-out"),
        at("held.snap"),
        String::from("--quiet"),
    ]);
    let _ = maker.run(&a)?;
    log(&format!(
        "held {}: the scenario again, to a snapshot at step {} ...",
        h.name, r.step
    ));
    let mut a = flash();
    a.extend(args.iter().cloned());
    a.extend(prep.iter().cloned());
    a.extend([
        String::from("--scenario"),
        script,
        String::from("--steps"),
        String::from("4000M"),
        String::from("--snapshot-at"),
        r.step.to_string(),
        String::from("--snapshot-out"),
        at("scn.snap"),
        String::from("--quiet"),
    ]);
    let _ = maker.run(&a)?;
    let keys = std::fs::read(dir.join("held.snap")).map_err(|e| format!("held {}: {e}", h.name))?;
    let scn = std::fs::read(dir.join(format!("scn-{}.snap", r.step)))
        .map_err(|e| format!("held {}: the scenario's snapshot at {}: {e}", h.name, r.step))?;
    if let Some(d) = differ(&keys, &scn)? {
        return Err(format!(
            "held {}: the keys' snapshot at step {} is not where the scenario was: {d}",
            h.name, r.step
        ));
    }
    maker
        .check(h, &bytes, &args, &keys)
        .map_err(|e| format!("held {}: not kept: {e}", h.name))?;
    // another maker of the same state may have put it there meanwhile: the same bytes by its key, either kept
    if let Err(e) = std::fs::rename(dir.join("held.snap"), &snap)
        && !snap.is_file()
    {
        return Err(format!("{}: {e}", snap.display()));
    }
    let kept = presses_path(&snap);
    std::fs::write(&kept, format!("step {}\nkeys {}\n", r.step, r.keys))
        .map_err(|e| format!("{}: {e}", kept.display()))?;
    let _ = std::fs::remove_dir_all(&dir);
    log(&format!("held {}: {}", h.name, snap.display()));
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two makers never share a folder: not for two keys of one state (two machine behaviours), and not for one key.
    #[test]
    fn each_maker_works_in_a_folder_of_its_own() {
        let c = Path::new("cache");
        let (a, b) = (work_dir(c, "lle-call", 1), work_dir(c, "lle-call", 2));
        assert_ne!(a, b);
        let me = std::process::id().to_string();
        assert!(a.to_string_lossy().ends_with(&me), "{}", a.display());
        assert!(a.to_string_lossy().contains("0000000000000001"), "{}", a.display());
    }

    /// A snapshot's presses read back as kept beside it, none or some; a snapshot without them has none.
    #[test]
    fn a_snapshot_s_presses_read_back_as_kept() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("held-presses").unwrap();
        let snap = scratch.path().join("held-idle-0000000000000001.snap");
        assert_eq!(presses(&snap), None);
        std::fs::write(presses_path(&snap), "step 337903616\nkeys 337903616:lsk:3145728\n").unwrap();
        assert_eq!(
            presses(&snap),
            Some(Presses {
                step: 337_903_616,
                keys: String::from("337903616:lsk:3145728")
            })
        );
        std::fs::write(presses_path(&snap), "step 9\nkeys \n").unwrap();
        assert_eq!(
            presses(&snap),
            Some(Presses {
                step: 9,
                keys: String::new()
            })
        );
    }

    #[test]
    fn the_scenario_run_s_lines_become_keys_and_a_mark() {
        let out = "KEY       step 26000000 power up\n\
                   SCN ok     idle step=337903616 hash=5E0F region=0,112,128,16 waited=1\n\
                   SCN key    lsk step=337903616 down\n\
                   SCN key    lsk step=341049344 up\n\
                   SCN key    down step=370409472 down\n\
                   SCN key    down step=373555200 up\n\
                   SCN mark   hold step=736362496 hash=1236DD42B7A11AC9 region=0,0,128,128\n\
                   SCN result PASS step=736362496 checkpoints=9\n";
        let r = reached(out).unwrap();
        assert_eq!(r.keys, "337903616:lsk:3145728,370409472:down:3145728");
        assert_eq!(
            (r.step, r.hash.as_str(), r.region.as_str()),
            (736_362_496, "1236DD42B7A11AC9", "0,0,128,128")
        );
        assert!(reached("SCN result FAIL step=1 checkpoints=0 timeout\n").is_err());
        assert!(
            reached(
                "SCN key    lsk step=1 down\nSCN mark   hold step=2 hash=1 region=0,0,1,1\nSCN result PASS step=2\n"
            )
            .is_err()
        );
    }

    /// A maker whose runs answer as `ngfxe run` does — the scenario's lines, the keys' snapshot, the scenario's at its
    /// mark (a snapshot of no section) — and whose check refuses every snapshot when told to.
    struct Fake {
        refuse: bool,
    }

    impl Maker for Fake {
        fn behaviour(&self) -> u32 {
            7
        }

        fn run(&mut self, args: &[String]) -> Result<String, String> {
            let value = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
            let snap = [vec![0u8; ngfxe_emu_state::d4sn::HEADER_BYTES], vec![0u8; 4]].concat();
            match (value("--scenario"), value("--snapshot-out"), value("--snapshot-at")) {
                (Some(_), None, _) => Ok(String::from(
                    "SCN mark   hold step=5 hash=1 region=0,0,1,1\nSCN result PASS step=5 checkpoints=1\n",
                )),
                (Some(_), Some(out), Some(at)) => {
                    let dir = Path::new(&out).parent().ok_or("no folder")?;
                    std::fs::write(dir.join(format!("scn-{at}.snap")), snap).map_err(|e| e.to_string())?;
                    Ok(String::new())
                }
                (None, Some(out), _) => std::fs::write(out, snap)
                    .map(|()| String::new())
                    .map_err(|e| e.to_string()),
                _ => Err(format!("a run the maker never makes: {args:?}")),
            }
        }

        fn check(&mut self, _: &Held, _: &[u8], _: &[String], _: &[u8]) -> Result<(), String> {
            if self.refuse {
                Err(String::from("another machine"))
            } else {
                Ok(())
            }
        }
    }

    /// A snapshot the maker's check refuses is never filed under the key; one it passes is, and found there after.
    #[test]
    fn a_snapshot_the_check_refuses_never_goes_into_the_cache() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("held-check").unwrap();
        let (die, cache) = (scratch.path().join("final.nor"), scratch.path().join("bench"));
        std::fs::write(&die, b"die").unwrap();
        let h = Held {
            name: String::from("idle"),
            build: String::from("no-such-build"),
            args: vec![String::from("--dsp"), String::from("hle")],
            prep: Vec::new(),
            script: String::from("mark hold\nend\n"),
        };
        let scene = scratch.path().join("scene.ppm");
        let e = snapshot(&h, &die, &cache, &scene, &mut Fake { refuse: true }, |_| {}).unwrap_err();
        assert_eq!(e, "held idle: not kept: another machine");
        let filed = || {
            std::fs::read_dir(&cache)
                .unwrap()
                .filter_map(Result::ok)
                .any(|f| f.file_name().to_string_lossy().starts_with("held-"))
        };
        assert!(!filed(), "a refused snapshot went into the cache");
        let kept = snapshot(&h, &die, &cache, &scene, &mut Fake { refuse: false }, |_| {}).unwrap();
        let key = crate::held::key(7, b"die", &h.args, &[], &h.script);
        assert_eq!(kept, cache.join(format!("held-idle-{key:016x}.snap")));
        assert!(filed() && kept.is_file());
        // found by its key: no run made again (a maker that refuses everything finds it all the same)
        assert_eq!(
            snapshot(&h, &die, &cache, &scene, &mut Fake { refuse: true }, |_| {}),
            Ok(kept)
        );
    }

    /// A failed run says its arguments, its code, its stderr and the end of its stdout; a run that exited 0 is its
    /// stdout.
    #[test]
    fn a_run_s_outcome_is_its_stdout_or_why_it_failed() {
        let args = [String::from("--steps"), String::from("1")];
        assert_eq!(outcome(&args, 0, String::from("out\n"), ""), Ok(String::from("out\n")));
        let out: String = (1..=10).map(|i| format!("line {i}\n")).collect();
        assert_eq!(
            outcome(&args, 3, out, "refused\n"),
            Err(String::from(
                "ngfxe run --no-landmarks --steps 1 exited 3: refused | line 3 | line 4 | line 5 | line 6 | line 7 | \
                 line 8 | line 9 | line 10"
            ))
        );
    }
}
