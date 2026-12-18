// SPDX-License-Identifier: MPL-2.0

//! `same`: **whether the bench runs the machine the command line runs**, on a classes file's TIKU classes. For each
//! class (those `--only` names, else every one held at a state reached by presses): its held state made by `ngfxe run`
//! (the cache's, [`crate::prep`]) and by this bench's `run` from power-on with the same presses and options (as a base
//! makes its own); then the class's stretch from that state by both programs (`ngfxe run --snapshot-in` and this bench's
//! `run`, `--steps` the class's or the asked one), each to its end snapshot. Each pair must be byte-identical; their
//! SHA-256s are printed, and the first section that differs named. Exit 1 when one differs.
//!
//! What it catches: a bench whose machine is not the session's (another microphone, no call, sounds never answered,
//! another slicing of the run), so that a base's own state or a class's stretch is not what a person's session runs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ngfxe_trial_builds::held;

use crate::class_file::Classes;
use crate::prep;

/// What `same` is asked.
pub(crate) struct Ask {
    /// The classes' file.
    pub(crate) file: PathBuf,
    /// The classes to compare (empty: every one held at a state reached by presses).
    pub(crate) only: Vec<String>,
    /// The built `ngfxe` whose runs the bench's must equal (and that makes a held state the cache lacks).
    pub(crate) ngfxe: PathBuf,
    /// The steps of each class's stretch (none: the class's own).
    pub(crate) steps: Option<u64>,
}

/// Two files' verdict: the same, or the first section that differs (`held::differ`), with each one's SHA-256.
fn verdict(what: &str, cli: &Path, bench: &Path) -> Result<bool, String> {
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let (a, b) = (read(cli)?, read(bench)?);
    let sha = |x: &[u8]| ngfxe_digest::sha256_hex(x).to_string();
    if a == b {
        println!(
            "same      {what}: byte-identical, {} byte(s), SHA-256 {}",
            a.len(),
            sha(&a)
        );
        return Ok(true);
    }
    let d = held::differ(&a, &b)?.unwrap_or_else(|| String::from("the header"));
    println!(
        "same      {what}: DIFFERS -- {d}; the command line's {} byte(s) {}, the bench's {} byte(s) {}",
        a.len(),
        sha(&a),
        b.len(),
        sha(&b)
    );
    Ok(false)
}

/// `args` as `ngfxe run` takes them on a TIKU die: without `--dsp` and its value, which that family's command line
/// refuses (its node holds both DSP cores); the bench's `--dsp lle` must then be the command line's own resolution,
/// which the states' comparison holds it to.
fn for_the_cli(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--dsp" {
            let _ = it.next();
        } else {
            out.push(a.clone());
        }
    }
    out
}

/// `ngfxe run` with `args` (after `--no-landmarks`, as the held states' maker runs it).
fn cli_run(ngfxe: &Path, args: &[String]) -> Result<(), String> {
    let o = Command::new(ngfxe)
        .args(["run", "--no-landmarks"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", ngfxe.display()))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} run {}: exit {:?}: {}",
            ngfxe.display(),
            args.join(" "),
            o.status.code(),
            String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")
        ))
    }
}

/// `same`: `Ok(true)` when every class's held state and stretch are byte-identical between the two programs.
///
/// # Errors
///
/// A classes file that does not parse, a class that is not there, a die or held state that cannot be had, a run that
/// fails.
pub(crate) fn same(ask: &Ask) -> Result<bool, String> {
    let text = std::fs::read_to_string(&ask.file).map_err(|e| format!("{}: {e}", ask.file.display()))?;
    let all = Classes::parse(&text)?;
    let chosen: Vec<_> = all
        .classes
        .iter()
        .filter(|c| {
            if ask.only.is_empty() {
                c.held.as_deref().is_some_and(|h| all.fixed.contains_key(h))
            } else {
                ask.only.contains(&c.name)
            }
        })
        .collect();
    if chosen.is_empty() {
        return Err(format!("no class named {}", ask.only.join(", ")));
    }
    let cache = ngfxe_testkit::corpus::cache_root()
        .map_err(|e| e.to_string())?
        .join("bench");
    let work = cache.join(format!("same-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let scene = cache.join("scene.ppm");
    crate::scene::write(&scene)?;
    println!(
        "same: the command line {} against this bench, the held states {}'s",
        ask.ngfxe.display(),
        prep::maker()
    );
    let mut all_same = true;
    for c in chosen {
        let die = ngfxe_testkit::corpus::die_or_why(&c.build).map_err(|e| e.to_string())?;
        let die_bytes = std::fs::read(&die).map_err(|e| format!("{}: {e}", die.display()))?;
        if !crate::machine::tiku::reads_as(&die_bytes) {
            println!(
                "same      {}: not a TIKU die: the bench's machine is its own, not compared",
                c.name
            );
            continue;
        }
        let held_name = c
            .held
            .as_deref()
            .ok_or_else(|| format!("{}: held at no state", c.name))?;
        let s = prep::start(&all, held_name, &die, &cache, &scene, Some(&ask.ngfxe), |l| {
            println!("  {l}")
        })?;
        let bytes = std::fs::read(&s.snap).map_err(|e| format!("{}: {e}", s.snap.display()))?;
        let step = ngfxe_emu_state::d4sn::read_header(&bytes, "the held snapshot")
            .map_err(|e| format!("{}: {}", s.snap.display(), e.why))?
            .steps;
        // the held state by this bench's run from power-on, its presses and options the maker's
        match held::presses(&s.snap) {
            Some(p) => {
                let own = work.join(format!("{}-held.snap", c.name));
                let a = prep::base_held_args(&c.build, &s.made_with, &p, &own);
                crate::run::run(&a[1..])?;
                all_same &= verdict(&format!("{} held at {held_name}", c.name), &s.snap, &own)?;
            }
            None => println!(
                "same      {}: {held_name} kept no presses: its making not compared",
                c.name
            ),
        }
        // the class's stretch from the held state, by both
        let args = held::expand(&[c.args.clone(), s.args].concat(), &scene);
        let keys = c.keys_spec(step);
        let steps = ask.steps.unwrap_or(c.steps).to_string();
        let mut common = vec![
            String::from("--snapshot-in"),
            s.snap.display().to_string(),
            String::from("--steps"),
            steps,
        ];
        common.extend(args);
        if !keys.is_empty() {
            common.extend([String::from("--keys"), keys]);
        }
        let (a, b) = (
            work.join(format!("{}-cli.snap", c.name)),
            work.join(format!("{}-bench.snap", c.name)),
        );
        let mut cli = vec![String::from("--flash"), die.display().to_string()];
        cli.extend(for_the_cli(&common));
        cli.extend([
            String::from("--snapshot-out"),
            a.display().to_string(),
            String::from("--quiet"),
        ]);
        cli_run(&ask.ngfxe, &cli)?;
        let mut bench = vec![c.build.clone()];
        bench.extend(common);
        bench.extend([
            String::from("--snapshot-out"),
            b.display().to_string(),
            String::from("--quiet"),
        ]);
        crate::run::run(&bench)?;
        all_same &= verdict(&format!("{}'s stretch", c.name), &a, &b)?;
    }
    if all_same {
        let _ = std::fs::remove_dir_all(&work);
    } else {
        println!("same: the files kept in {}", work.display());
    }
    Ok(all_same)
}
