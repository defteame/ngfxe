// SPDX-License-Identifier: MPL-2.0

//! `counts`: the counts made anew (`make`), and what a build by hand needs to be laid out by them (`lay`).
//!
//! `make` builds the command line, the bench and the apps' driver with the compiler's counters in them
//! (`-Cprofile-generate`) as the programs of this system are built, and runs the trials of [`TRIALS`] on them: each
//! family of phones apart, so that each has the weight the list gives it and none is laid aside as cold because another
//! ran longer. `llvm-profdata` (`rustup component add llvm-tools`) reads what they counted. Stopped, it leaves its
//! programs for the next run.
//!
//! `make --android DEVICE` makes those of the Android app: the programs are built for Android here and the trials run on
//! the device ([`device`]), without the command line and its scenarios.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::device::{self, Device};
use super::profdata::Records;
use super::{ANDROID, COUNTING, Counts, Laid, NONE, PROBE, Rustc, System, names, numbered};
use crate::util::process::{cargo, clean};
use crate::util::report::Print as _;
use crate::util::tools::exe;
use crate::util::workspace;

/// What runs, from the repository's root.
const TRIALS: &str = "data/counts/trials.toml";

/// What runs the trials: the command line the scenarios, the bench the phones of two nodes, the apps' driver the phones
/// whose speed switches the apps turn on. Each with its packages and features for Cargo and its folder. Each holds every
/// family, as the apps do: a function over every kind of phone has another form with fewer.
const PROGRAMS: [(&str, &[&str], &str); 3] = [
    ("ngfxe", &OF_BOTH, ""),
    ("ngfxe-bench", &OF_BOTH, ""),
    (
        "scene_speed",
        &[
            "-p",
            "ngfxe-app-driver",
            "--features",
            "native,tiku,wd2,upp-omap1",
            "--example",
        ],
        "examples",
    ),
];
const OF_BOTH: [&str; 7] = [
    "-p",
    "ngfxe-cli",
    "-p",
    "ngfxe-bench",
    "--features",
    "ngfxe-cli/tiku,ngfxe-cli/wd2,ngfxe-cli/upp-omap1,ngfxe-bench/upp-omap1",
    "--bin",
];

/// The trials at once on a device where `--jobs` names no number: a virtual one has four processor cores.
const AT_ONCE: usize = 6;

/// The machine's steps in a millisecond of the phone's time.
const STEPS_A_MS: u64 = 26_000;

/// What all counts of a family of weight 1 add up to.
const WHOLE: u128 = 1_000_000_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trials {
    family: Vec<Family>,
}

/// A family of phones, its trials' counts brought to one size.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Family {
    name: String,
    weight: u32,
    #[serde(default)]
    scenario: Vec<Scenario>,
    #[serde(default)]
    phone: Vec<Phone>,
    #[serde(default)]
    scene: Vec<Scene>,
    /// On an Android device, in place of the scenarios.
    #[serde(default)]
    device: Vec<Scene>,
}

/// Scenarios of `ngfxe scenario run` on builds.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    defs: String,
    #[serde(default)]
    options: Vec<String>,
    builds: Vec<String>,
    names: Vec<String>,
}

/// A phone of two nodes in the bench (`ngfxe-bench phone`): its first seconds, with keys pressed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Phone {
    build: String,
    seconds: u32,
    keys: Vec<String>,
    /// The switches it is run a second time with.
    again: Option<Switches>,
}

/// The speed switches turned on in the nodes of a phone of two, a name each by commas.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switches {
    modem: String,
    engine: String,
}

/// A phone in the apps' driver (`ngfxe-app-driver`'s `scene_speed`), its speed switches as the apps set them:
/// its first seconds, with keys pressed and calls to it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    build: String,
    seconds: u64,
    keys: Vec<String>,
    #[serde(default)]
    calls: Vec<String>,
}

/// `counts make [--jobs N] [--android DEVICE] | check [--built] | lay [TARGET]`.
///
/// # Errors
///
/// A tool, an image or a trial is missing or failed.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut words = rest.iter().map(String::as_str);
    match words.next() {
        Some("make") => {
            let (mut jobs, mut on) = (None, None);
            while let Some(w) = words.next() {
                match (w, words.next()) {
                    ("--jobs", Some(n)) => jobs = Some(n.parse().context("counts make: --jobs N, a number")?),
                    ("--android", Some(d)) => on = Some(d),
                    _ => bail!("counts make [--jobs N] [--android DEVICE]"),
                }
            }
            make(root, jobs, on)?;
            Ok(true)
        }
        Some("check") => match words.next() {
            None => Ok(super::check(root)?.print()),
            Some("--built") => Ok(super::built(root)?.print()),
            Some(_) => bail!("counts check [--built]"),
        },
        Some("lay") => lay(root, words.next()),
        _ => bail!("counts make [--jobs N] [--android DEVICE] | check [--built] | lay [TARGET]"),
    }
}

/// Prints what a build by hand is laid out with: the variables Cargo takes it from, a line each.
fn lay(root: &Path, target: Option<&str>) -> Result<bool> {
    let laid = Laid::new(root, &workspace::target_dir(root)?, target)?.map_err(anyhow::Error::msg)?;
    let mut c = cargo();
    laid.alone(&mut c)?;
    for (k, v) in c.get_envs() {
        if let Some(v) = v {
            println!("{}={}", k.display(), v.display());
        }
    }
    Ok(true)
}

fn make(root: &Path, jobs: Option<usize>, on: Option<&str>) -> Result<()> {
    let text = std::fs::read_to_string(root.join(TRIALS)).with_context(|| format!("cannot read {TRIALS}"))?;
    let trials: Trials = toml::from_str(&text).with_context(|| format!("{TRIALS} does not parse"))?;
    let rustc = Rustc::here(root)?;
    let reader = rustc.profdata()?;
    let system = match on {
        Some(_) => &ANDROID,
        None => System::of(&rustc.host).map_err(|why| anyhow::anyhow!("counts: {why}"))?,
    };
    let work = workspace::target_dir(root)?
        .join("counts")
        .join("make")
        .join(system.target);
    let raws = work.join("raw");
    if raws.exists() {
        std::fs::remove_dir_all(&raws).with_context(|| format!("cannot empty {}", raws.display()))?;
    }
    std::fs::create_dir_all(&raws).with_context(|| format!("cannot create {}", raws.display()))?;
    let dies = ngfxe_host::roots::cache()
        .map_err(|_| anyhow::anyhow!("no cache with the phones' images: set NGFXE_CACHE"))?
        .join("dies");
    // looked for before the programs are built, which takes minutes
    let place = on.map(Device::new).transpose()?;
    let programs = counting(root, &work, system)?;
    // a phone by itself takes its time on one processor: each beside the scenarios, which share the others
    let (mut phones, mut scenarios) = (Vec::new(), Vec::new());
    for f in &trials.family {
        let dir = |what: &str, n: usize| raws.join(&f.name).join(format!("{what}-{n}"));
        for p in &f.phone {
            for with in std::iter::once(None).chain(p.again.as_ref().map(Some)) {
                phones.push((phone(&programs[1], p, with, &dies)?, dir("phone", phones.len())));
            }
        }
        let more = place.iter().flat_map(|_| &f.device);
        for s in f.scene.iter().chain(more) {
            phones.push((scene(root, &programs[2], s, &dies)?, dir("scene", phones.len())));
        }
        for s in f.scenario.iter().filter(|_| place.is_none()) {
            scenarios.push((scenario(root, &programs[0], s, jobs), dir("scenarios", scenarios.len())));
        }
    }
    if let Some(d) = &place {
        println!("counts: the programs and the phones' images to the device");
        for p in programs.iter().filter(|p| p.is_file()) {
            d.bring(p, "programs")?;
        }
        d.bring(&root.join("modules").join("ngfxe-assets").join("sounds"), "programs")?;
        let images: BTreeSet<PathBuf> = phones.iter().filter_map(|(c, _)| device::images(c, &dies)).collect();
        for image in images {
            let build = image.parent().and_then(Path::file_name).and_then(|n| n.to_str());
            d.bring(&image, &format!("dies/{}", build.context("an image has no build")?))?;
        }
    }
    println!("counts: the trials");
    let at_once = match &place {
        Some(_) => jobs.unwrap_or(AT_ONCE).min(phones.len()),
        None => phones.len(),
    };
    let phones = Mutex::new(phones.into_iter());
    let next = || phones.lock().unwrap_or_else(PoisonError::into_inner).next();
    let by_itself = || -> Result<()> {
        while let Some((mut c, dir)) = next() {
            let st = match &place {
                Some(d) => d.run(&c, &dies, &raws, &dir)?,
                None => run(c.stdout(Stdio::null()), &dir)?,
            };
            counted(st, &dir)?;
        }
        Ok(())
    };
    std::thread::scope(|on| -> Result<()> {
        let beside: Vec<_> = (0..at_once).map(|_| on.spawn(by_itself)).collect();
        let done = scenarios
            .into_iter()
            .try_for_each(|(mut c, dir)| counted(run(&mut c, &dir)?, &dir));
        for b in beside {
            b.join().map_err(|_| anyhow::anyhow!("a trial's thread ended"))??;
        }
        done
    })?;
    if let Some(d) = &place {
        d.done()?;
    }
    let std = rustc.library(system.target)?;
    let put = |k: &str, old: &str| (std.get(k).map(String::as_str) == Some(old)).then(|| NONE.to_owned());
    let mut records = Records::new();
    for f in &trials.family {
        let text = merged(&reader, &raws.join(&f.name))?;
        let theirs = read(&text)?;
        let all: u128 = theirs.iter().flat_map(|(_, _, c)| c).map(|&c| u128::from(c)).sum();
        println!("counts: {}: {} functions", f.name, theirs.len());
        for (name, form, counts) in theirs {
            let name = names::renumbered(&name, &put).unwrap_or(name);
            // what ran at all stays counted
            let share = |c: u64| (u128::from(c) * WHOLE * u128::from(f.weight)).div_ceil(all.max(1));
            let counts = counts.into_iter().map(|c| u64::try_from(share(c)).unwrap_or(u64::MAX));
            let forms = records.entry(name).or_default();
            match forms.iter_mut().find(|(h, c)| *h == form && c.len() == counts.len()) {
                Some((_, sum)) => sum.iter_mut().zip(counts).for_each(|(s, c)| *s = s.saturating_add(c)),
                None => forms.push((form, counts.collect())),
            }
        }
    }
    records.values_mut().for_each(|forms| forms.sort_by_key(|(h, _)| *h));
    let counts = Counts {
        system,
        compiler: rustc.version.clone(),
        number: rustc.number(PROBE.0, PROBE.1)?,
        records,
    };
    let text = counts.text();
    // as it will be read: a name that is none of the compiler's ends here
    Counts::parse(&text, system)?;
    let file = system.file;
    std::fs::write(root.join(file), &text).with_context(|| format!("cannot write {file}"))?;
    println!("counts: {file}: {} functions, {} B", counts.records.len(), text.len());
    std::fs::remove_dir_all(&work).with_context(|| format!("cannot remove {}", work.display()))
}

/// The [`PROGRAMS`] for `system` with counters in them. No scenario runs on an Android device: the command line isn't
/// built for one.
fn counting(root: &Path, work: &Path, system: &System) -> Result<[PathBuf; 3]> {
    let (built, apart) = (work.join("target"), work.join("apart"));
    std::fs::create_dir_all(&apart).with_context(|| format!("cannot create {}", apart.display()))?;
    let android = system.target == ANDROID.target;
    for (program, of, _) in PROGRAMS.into_iter().skip(usize::from(android)) {
        let c = match android {
            true => crate::ship::android::build::cargo_for(root)?,
            false => cargo(),
        };
        let mut c = with_counters(c, system, root, &built, of, program);
        numbered(&mut c, &apart)?;
        if !c.status().context("cannot run cargo")?.success() {
            bail!("counts: `{program}` did not build with counters");
        }
    }
    let to = built
        .join(if android { system.target } else { "" })
        .join(system.profile);
    Ok(PROGRAMS.map(|(p, _, dir)| to.join(dir).join(exe(p))))
}

/// Cargo's build (`c`) of one of the [`PROGRAMS`] for `system`. The compiler puts its counters into a crate before any of
/// the program is optimised as one whole, which the profile asks for and which takes ten minutes and 7 GB a program:
/// without it a function is counted in the same form.
fn with_counters(mut c: Command, system: &System, root: &Path, built: &Path, of: &[&str], program: &str) -> Command {
    c.current_dir(root)
        .args(["build", "--locked", "--profile", system.profile]);
    if system.target == ANDROID.target {
        c.args(["--target", system.target]);
    }
    c.args(of)
        .arg(program)
        .env("CARGO_TARGET_DIR", built)
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", COUNTING);
    // the debug information, too: nothing here reads it, and it makes the link long
    for (what, put) in [("LTO", "off"), ("DEBUG", "false")] {
        c.env(format!("CARGO_PROFILE_{}_{what}", system.profile.to_uppercase()), put);
    }
    c
}

fn scenario(root: &Path, ngfxe: &Path, s: &Scenario, jobs: Option<usize>) -> Command {
    let mut c = clean(ngfxe);
    c.current_dir(root)
        .args(["scenario", "run", "--defs"])
        .arg(root.join(&s.defs))
        .args(&s.options)
        .args(jobs.iter().flat_map(|n| ["--jobs".to_owned(), n.to_string()]));
    for b in &s.builds {
        c.args(["--build", b]);
    }
    c.args(&s.names);
    c
}

/// The newest image of `build` in the cache's `dies` that has all of `parts`.
fn image(dies: &Path, build: &str, parts: &[&str]) -> Result<PathBuf> {
    let dir = dies.join(build);
    std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|r| parts.iter().all(|p| r.join(p).is_file()))
        .max()
        .with_context(|| format!("no image of {build} in {}", dir.display()))
}

fn scene(root: &Path, driver: &Path, s: &Scene, dies: &Path) -> Result<Command> {
    let at = |ms: &str| Some(ms.parse::<u64>().ok()? * STEPS_A_MS);
    let bad = |what: &str| format!("{TRIALS}: {what}");
    let mut keys = Vec::new();
    for key in &s.keys {
        let step = |k: &str| {
            let (ms, name) = k.split_once(':')?;
            Some(match name.split_once(':') {
                Some((name, held)) => format!("{}:{name}:{}", at(ms)?, at(held)?),
                None => format!("{}:{name}", at(ms)?),
            })
        };
        keys.push(step(key).with_context(|| bad(key))?);
    }
    let mut c = clean(driver);
    c.current_dir(root)
        .arg(image(dies, &s.build, &["final.nor"])?.join("final.nor"))
        .args(["--operator", "--steps", &(s.seconds * 1000 * STEPS_A_MS).to_string()])
        .args(["--keys", &keys.join(",")]);
    for call in &s.calls {
        let (ms, from) = call.split_once(':').with_context(|| bad(call))?;
        let step = at(ms).with_context(|| bad(call))?;
        c.args(["--call-in", &format!("{step}:{from}")]);
    }
    Ok(c)
}

fn phone(bench: &Path, p: &Phone, with: Option<&Switches>, dies: &Path) -> Result<Command> {
    let image = image(dies, &p.build, &["final.nor", "final.nand"])?;
    let mut c = clean(bench);
    c.arg("phone")
        .args([image.join("final.nor"), image.join("final.nand")])
        .args(["--to", &p.seconds.to_string(), "--keys", &pressed(&p.keys)?.join(",")])
        .args(["--mpu-xlat", "on", "--dsp-xlat", "on"]);
    if let Some(s) = with {
        c.args(["--modem", &s.modem, "--engine", &s.engine]);
    }
    Ok(c)
}

/// `keys` as the bench takes them: a stroke of the pen (`MS:drawX.Y-Y2`) is 63 places of it in a second, each down
/// until the stroke's end.
fn pressed(keys: &[String]) -> Result<Vec<String>> {
    const PLACES: i64 = 62;
    let mut out = Vec::new();
    for key in keys {
        let Some((at, way)) = key.split_once(":draw") else {
            out.push(key.clone());
            continue;
        };
        let read = || {
            let (x, way) = way.split_once('.')?;
            let (from, to) = way.split_once('-')?;
            Some((at.parse().ok()?, x, from.parse().ok()?, to.parse().ok()?))
        };
        let (at, x, from, to): (i64, &str, i64, i64) = read().with_context(|| format!("{TRIALS}: {key}"))?;
        for i in 0..=PLACES {
            let y = from + ((to - from) * i).div_euclid(PLACES);
            out.push(format!("{}:pen{x}.{y}:{}", at + 16 * i, 16 * (PLACES + 1 - i)));
        }
    }
    Ok(out)
}

/// Runs a trial, its counts into `dir`. How it ended.
fn run(c: &mut Command, dir: &Path) -> Result<ExitStatus> {
    c.env("LLVM_PROFILE_FILE", dir.join("%m.profraw"))
        .status()
        .with_context(|| format!("cannot run {}", c.get_program().display()))
}

/// Whether the trial of `dir`, which ended with `st`, counted.
fn counted(st: ExitStatus, dir: &Path) -> Result<()> {
    match st.code() {
        Some(0) => {}
        // a scenario that saw something else than its golden ran all the same: its counts are good
        Some(1) => println!("counts: {} ended red; what it ran is counted", dir.display()),
        _ => bail!("counts: {} failed ({st})", dir.display()),
    }
    if files(dir).is_empty() {
        bail!("counts: {} ended without its counts", dir.display());
    }
    Ok(())
}

/// What lies in `dir`: nothing where there is none.
fn files(dir: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
    all.map(|e| e.path()).collect()
}

/// What the trials left in the folders of `dir`, as `llvm-profdata` writes it for reading.
fn merged(reader: &Path, dir: &Path) -> Result<String> {
    let raws: Vec<PathBuf> = files(dir).iter().flat_map(|trial| files(trial)).collect();
    let to = dir.with_extension("txt");
    let mut c = clean(reader);
    c.args(["merge", "-text", "-o"]).arg(&to).args(&raws);
    if !c.status().context("cannot run llvm-profdata")?.success() {
        bail!("counts: llvm-profdata did not read {}", dir.display());
    }
    std::fs::read_to_string(&to).with_context(|| format!("cannot read {}", to.display()))
}

/// The functions that ran of `llvm-profdata`'s text: the name, the form's hash, how many counts, the counts, then what
/// else it knows of the function, until an empty line; lines with `#` and `:` before them say what follows.
fn read(text: &str) -> Result<Vec<(String, u64, Vec<u64>)>> {
    let mut out = Vec::new();
    let mut lines = text.lines().filter(|l| !l.starts_with(['#', ':']));
    while let Some(name) = lines.next() {
        if name.is_empty() {
            continue;
        }
        let mut next = || lines.next().and_then(|l| l.parse::<u64>().ok());
        let entry = (|| {
            let (form, n) = (next()?, next()?);
            let counts = (0..n).map(|_| next()).collect::<Option<Vec<u64>>>()?;
            Some((form, counts))
        })();
        let (form, counts) = entry.with_context(|| format!("llvm-profdata's text is not read at {name}"))?;
        lines.by_ref().take_while(|l| !l.is_empty()).for_each(drop);
        if counts.iter().any(|&c| c > 0) {
            out.push((name.to_owned(), form, counts));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{
        OF_BOTH, PROGRAMS, Phone, Scene, Switches, TRIALS, Trials, phone, pressed, read, scene, with_counters,
    };
    use crate::ship::counts::{ANDROID, WINDOWS};
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn a_stroke_of_the_pen_is_a_second_of_places() {
        let got = pressed(&["5:lid0".to_owned(), "1000:draw614.230-60".to_owned()]).unwrap();
        assert_eq!(got.len(), 64);
        assert_eq!(got[0], "5:lid0");
        assert_eq!(
            (got[1].as_str(), got[2].as_str()),
            ("1000:pen614.230:1008", "1016:pen614.227:992")
        );
        assert_eq!(got[63], "1992:pen614.60:16");
    }

    #[test]
    fn a_program_with_counters_is_the_releases_but_not_optimised_as_a_whole() {
        let at = std::path::Path::new("built");
        for (system, for_it, lto) in [
            (&WINDOWS, None, "CARGO_PROFILE_DESKTOP_LTO"),
            (&ANDROID, Some("aarch64-linux-android"), "CARGO_PROFILE_ANDROID_LTO"),
        ] {
            let c = with_counters(
                crate::util::process::clean("a-cargo"),
                system,
                at,
                at,
                &OF_BOTH,
                "ngfxe",
            );
            let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            assert!(args.windows(2).any(|w| w == ["--profile", system.profile]), "{args:?}");
            let target = args.iter().position(|a| a == "--target").map(|i| args[i + 1].as_str());
            assert_eq!(target, for_it);
            assert_eq!(args.last().map(String::as_str), Some("ngfxe"));
            let put = |k: &str| c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v?.to_str());
            assert_eq!(put(lto), Some("off"));
            assert_eq!(put("CARGO_ENCODED_RUSTFLAGS"), Some("--cfg=ngfxe_counting"));
        }
        // each program with every family, as the apps have them
        for (program, of, _) in PROGRAMS {
            for family in crate::ship::desktop::FAMILIES.split(',') {
                assert!(of.iter().any(|a| a.contains(family)), "{program}: {family}");
            }
        }
    }

    /// A device runs no scenario: each family has a trial of another kind for it, and no phone has two.
    #[test]
    fn each_family_is_counted_on_a_device_too() {
        let text = std::fs::read_to_string(crate::util::tree::repo_root().join(TRIALS)).unwrap();
        let trials: Trials = toml::from_str(&text).unwrap();
        for f in &trials.family {
            let builds: Vec<&str> = (f.phone.iter().map(|p| p.build.as_str()))
                .chain(f.scene.iter().chain(&f.device).map(|s| s.build.as_str()))
                .collect();
            assert!(!builds.is_empty(), "{} runs on no device", f.name);
            let once: std::collections::BTreeSet<&str> = builds.iter().copied().collect();
            assert_eq!(once.len(), builds.len(), "{builds:?}");
        }
    }

    #[test]
    fn a_phone_is_run_with_the_switches_of_its_second_time() {
        let dies = TempDir::new("counts-phone").unwrap();
        let dir = dies.path().join("a-phone").join("r1");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["final.nor", "final.nand"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let p = Phone {
            build: "a-phone".to_owned(),
            seconds: 2,
            keys: vec!["10:menu".to_owned()],
            again: Some(Switches {
                modem: "one".to_owned(),
                engine: "two,three".to_owned(),
            }),
        };
        let args = |with: Option<&Switches>| -> Vec<String> {
            let c = phone(std::path::Path::new("bench"), &p, with, dies.path()).unwrap();
            c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let (first, second) = (args(None), args(p.again.as_ref()));
        assert!(second.starts_with(&first), "{second:?}");
        assert_eq!(second[first.len()..], ["--modem", "one", "--engine", "two,three"]);
    }

    #[test]
    fn a_scene_s_times_are_steps_and_its_image_the_newest() {
        let dies = TempDir::new("counts-scene").unwrap();
        for r in ["r1", "r2"] {
            let dir = dies.path().join("a-phone").join(r);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("final.nor"), "").unwrap();
        }
        let s = Scene {
            build: "a-phone".to_owned(),
            seconds: 2,
            keys: vec!["10:menu".to_owned(), "20:lsk:115".to_owned()],
            calls: vec!["30:+15551234".to_owned()],
        };
        let c = scene(dies.path(), std::path::Path::new("driver"), &s, dies.path()).unwrap();
        let got: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(got[0].contains("r2"), "{}", got[0]);
        assert_eq!(
            got[1..],
            [
                "--operator",
                "--steps",
                "52000000",
                "--keys",
                "260000:menu,520000:lsk:2990000",
                "--call-in",
                "780000:+15551234"
            ]
        );
        let none = Scene {
            build: "no-phone".to_owned(),
            ..s
        };
        assert!(scene(dies.path(), std::path::Path::new("driver"), &none, dies.path()).is_err());
    }

    #[test]
    fn the_functions_that_ran_are_read_without_what_else_is_known_of_them() {
        let text = "# IR level Instrumentation Flag\n:ir\n_Rone\n# Func Hash:\n7\n# Num Counters:\n2\n# Counter Values:\n5\n\
                    0\n# Num Value Kinds:\n1\n# ValueKind = IPVK_MemOPSize:\n1\n# NumValueSites:\n1\n1\n17:1053\n\n_Rnone\n\
                    # Func Hash:\n8\n# Num Counters:\n1\n# Counter Values:\n0\n\na.1-cgu.0;_Rtwo\n9\n1\n3\n\n";
        let got = read(text).unwrap();
        assert_eq!(
            got,
            [
                ("_Rone".to_owned(), 7, vec![5, 0]),
                ("a.1-cgu.0;_Rtwo".to_owned(), 9, vec![3])
            ]
        );
    }
}
