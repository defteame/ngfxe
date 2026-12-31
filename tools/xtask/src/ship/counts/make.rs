// SPDX-License-Identifier: MPL-2.0

//! `counts`: the counts made anew (`make`), and what a build by hand needs to be laid out by them (`lay`).
//!
//! `make` builds the command line, the bench and the desktop core's driver with the compiler's counters in them
//! (`-Cprofile-generate`) as the desktop's programs are built, and runs the trials of [`TRIALS`] on them: each family of
//! phones apart, so that each has the weight the list gives it and none is laid aside as cold because another ran longer.
//! `llvm-profdata` (`rustup component add llvm-tools`) reads what they counted. Stopped, it leaves its programs for the
//! next run.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::profdata::Records;
use super::{COUNTING, Counts, FILE, Laid, NONE, PROBE, Rustc, names, numbered};
use crate::util::process::{cargo, clean};
use crate::util::report::Print as _;
use crate::util::tools::exe;
use crate::util::workspace;

/// What runs, from the repository's root.
const TRIALS: &str = "data/counts/trials.toml";

/// The profile of what is counted: a panic unwinds, as in the desktop's programs.
const PROFILE: &str = "desktop";

/// What runs the trials: the command line the scenarios, the bench the phones of two nodes, the desktop core's driver
/// the phones whose speed switches the apps turn on. Each with its packages and features for Cargo and its folder.
const PROGRAMS: [(&str, &[&str], &str); 3] = [
    ("ngfxe", &OF_BOTH, ""),
    ("ngfxe-bench", &OF_BOTH, ""),
    (
        "scene_speed",
        &["-p", "ngfxe-app-driver", "--features", "native,tiku,wd2", "--example"],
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

/// A phone in the desktop core's driver (`ngfxe-app-driver`'s `scene_speed`), its speed switches as the apps set them:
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

/// `counts make [--jobs N] | check [--built] | lay [TARGET]`.
///
/// # Errors
///
/// A tool, an image or a trial is missing or failed.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut words = rest.iter().map(String::as_str);
    match words.next() {
        Some("make") => {
            let mut jobs = None;
            while let Some(w) = words.next() {
                match (w, words.next()) {
                    ("--jobs", Some(n)) => jobs = Some(n.to_owned()),
                    _ => bail!("counts make [--jobs N]"),
                }
            }
            make(root, jobs.as_deref())?;
            Ok(true)
        }
        Some("check") => match words.next() {
            None => Ok(super::check(root)?.print()),
            Some("--built") => Ok(super::built(root)?.print()),
            Some(_) => bail!("counts check [--built]"),
        },
        Some("lay") => lay(root, words.next()),
        _ => bail!("counts make [--jobs N] | check [--built] | lay [TARGET]"),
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

fn make(root: &Path, jobs: Option<&str>) -> Result<()> {
    let text = std::fs::read_to_string(root.join(TRIALS)).with_context(|| format!("cannot read {TRIALS}"))?;
    let trials: Trials = toml::from_str(&text).with_context(|| format!("{TRIALS} does not parse"))?;
    let rustc = Rustc::here(root)?;
    let reader = rustc.profdata()?;
    let work = workspace::target_dir(root)?.join("counts").join("make");
    let raws = work.join("raw");
    if raws.exists() {
        std::fs::remove_dir_all(&raws).with_context(|| format!("cannot empty {}", raws.display()))?;
    }
    std::fs::create_dir_all(&raws).with_context(|| format!("cannot create {}", raws.display()))?;
    let dies = ngfxe_host::roots::cache()
        .map_err(|_| anyhow::anyhow!("no cache with the phones' images: set NGFXE_CACHE"))?
        .join("dies");
    let programs = counting(root, &work)?;
    println!("counts: the trials");
    // a phone by itself takes its time on one processor: each beside the scenarios, which share the others
    let (mut phones, mut scenarios) = (Vec::new(), Vec::new());
    for f in &trials.family {
        let dir = |what: &str, n: usize| raws.join(&f.name).join(format!("{what}-{n}"));
        for p in &f.phone {
            for with in std::iter::once(None).chain(p.again.as_ref().map(Some)) {
                let mut c = phone(&programs[1], p, with, &dies)?;
                c.stdout(Stdio::null());
                phones.push((c, dir("phone", phones.len())));
            }
        }
        for s in &f.scene {
            let mut c = scene(root, &programs[2], s, &dies)?;
            c.stdout(Stdio::null());
            phones.push((c, dir("scene", phones.len())));
        }
        for s in &f.scenario {
            scenarios.push((scenario(root, &programs[0], s, jobs), dir("scenarios", scenarios.len())));
        }
    }
    std::thread::scope(|on| -> Result<()> {
        let beside: Vec<_> = phones
            .into_iter()
            .map(|(c, dir)| on.spawn(move || run(c, &dir)))
            .collect();
        let done = scenarios.into_iter().try_for_each(|(c, dir)| run(c, &dir));
        for b in beside {
            b.join().map_err(|_| anyhow::anyhow!("a trial's thread ended"))??;
        }
        done
    })?;
    let std = rustc.library(&rustc.host)?;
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
        target: rustc.host.clone(),
        compiler: rustc.version.clone(),
        number: rustc.number(PROBE.0, PROBE.1)?,
        records,
    };
    let text = counts.text();
    std::fs::write(root.join(FILE), &text).with_context(|| format!("cannot write {FILE}"))?;
    println!("counts: {FILE}: {} functions, {} B", counts.records.len(), text.len());
    std::fs::remove_dir_all(&work).with_context(|| format!("cannot remove {}", work.display()))
}

/// The [`PROGRAMS`] with counters in them, of every family.
fn counting(root: &Path, work: &Path) -> Result<[PathBuf; 3]> {
    let built = work.join("target");
    let apart = work.join("apart");
    std::fs::create_dir_all(&apart).with_context(|| format!("cannot create {}", apart.display()))?;
    for (program, of, _) in PROGRAMS {
        let mut c = with_counters(root, &built, of, program);
        numbered(&mut c, &apart)?;
        if !c.status().context("cannot run cargo")?.success() {
            bail!("counts: `{program}` did not build with counters");
        }
    }
    Ok(PROGRAMS.map(|(p, _, dir)| built.join(PROFILE).join(dir).join(exe(p))))
}

/// Cargo's build of one of the [`PROGRAMS`]. The compiler puts its counters into a crate before any of the program is
/// optimised as one whole, which `desktop` asks for and which takes ten minutes and 7 GB a program: without it a function
/// is counted in the same form.
fn with_counters(root: &Path, built: &Path, of: &[&str], program: &str) -> Command {
    let mut c = cargo();
    c.current_dir(root)
        .args(["build", "--locked", "--profile", PROFILE])
        .args(of)
        .arg(program)
        .env("CARGO_TARGET_DIR", built)
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", COUNTING);
    // the debug information, too: nothing here reads it, and it makes the link long
    for (what, put) in [("LTO", "off"), ("DEBUG", "false")] {
        c.env(format!("CARGO_PROFILE_{}_{what}", PROFILE.to_uppercase()), put);
    }
    c
}

fn scenario(root: &Path, ngfxe: &Path, s: &Scenario, jobs: Option<&str>) -> Command {
    let mut c = clean(ngfxe);
    c.current_dir(root)
        .args(["scenario", "run", "--defs"])
        .arg(root.join(&s.defs))
        .args(&s.options)
        .args(jobs.map(|n| ["--jobs", n]).into_iter().flatten());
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

/// Runs a trial, its counts into `dir`.
fn run(mut c: Command, dir: &Path) -> Result<()> {
    let st = c
        .env("LLVM_PROFILE_FILE", dir.join("%m.profraw"))
        .status()
        .with_context(|| format!("cannot run {}", c.get_program().display()))?;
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
    use super::{OF_BOTH, Phone, Scene, Switches, phone, pressed, read, scene, with_counters};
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
    fn a_program_with_counters_is_the_desktops_but_not_optimised_as_a_whole() {
        let at = std::path::Path::new("built");
        let c = with_counters(at, at, &OF_BOTH, "ngfxe");
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.windows(2).any(|w| w == ["--profile", "desktop"]), "{args:?}");
        assert_eq!(args.last().map(String::as_str), Some("ngfxe"));
        let put = |k: &str| c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v?.to_str());
        assert_eq!(put("CARGO_PROFILE_DESKTOP_LTO"), Some("off"));
        assert_eq!(put("CARGO_ENCODED_RUSTFLAGS"), Some("--cfg=ngfxe_counting"));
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
