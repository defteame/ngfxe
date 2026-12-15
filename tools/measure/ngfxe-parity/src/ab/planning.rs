// SPDX-License-Identifier: MPL-2.0

//! What a run plans before its passes: the dies, the device content, the units of the legs on the builds (the
//! longest first), a build's scenario starts, the binary's one place, the plan of the options.

use super::*;

/// The dies of `builds`: each `build` itself when it names a file, else that build's current die in `ngfxe factory`'s
/// cache (the test kit's die resolver, `ngfxe_testkit::corpus::die_or_file`).
fn dies(builds: &[String]) -> Result<Vec<(String, PathBuf)>, Error> {
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for b in builds {
        match ngfxe_testkit::corpus::die_or_file(b).map_err(Error::from) {
            Ok(d) => out.push((b.clone(), d)),
            Err(e) => missing.push(e.to_string()),
        }
    }
    if missing.is_empty() {
        Ok(out)
    } else {
        Err(Error::Unavailable(missing.join("; ")))
    }
}

/// The units of `legs` on `builds`, under the run root `root`, in the order a pass starts them (the
/// longest first). `device_content`: where the scenarios' `{device-content}` is, if it is here.
fn units(
    legs: &[Leg],
    builds: &[(String, PathBuf)],
    scn: Option<&(ngfxe_scenarios::defs::Defs, ngfxe_scenarios::golden::Golden)>,
    (long_scenarios, mode, device_content): (bool, ScenarioMode, Option<&Path>),
    root: &Path,
) -> Vec<Unit> {
    let mut v = Vec::new();
    let unit = |leg: Leg, build: &str, name: &str, rel: PathBuf, die: &Path, work: Work| Unit {
        leg,
        build: build.to_owned(),
        name: name.to_owned(),
        rel,
        die: die.to_path_buf(),
        host_clock: matches!(&work, Work::Scenario(j) if j.host_clock),
        work,
    };
    if legs.contains(&Leg::Plans) {
        for (b, die) in builds.iter().filter(|(b, _)| plans::runs_on(b)) {
            for w in plans::all() {
                let rel = Path::new("plans").join(w.name()).join(b);
                v.push(unit(Leg::Plans, b, w.name(), rel, die, Work::Plan(w)));
            }
        }
    }
    for (leg, work, name) in [(Leg::Dsp, Work::Dsp, "dsp"), (Leg::Boot, Work::Boot, "boot")] {
        if legs.contains(&leg) {
            for (b, die) in builds {
                v.push(unit(leg, b, name, Path::new(name).join(b), die, work.clone()));
            }
        }
    }
    if legs.contains(&Leg::Scenarios)
        && let Some((d, g)) = scn
    {
        let sroot = root.join("scenarios");
        let modes = (long_scenarios, mode == ScenarioMode::Record);
        for j in scenarios::select(d, g, builds, &sroot, modes, device_content) {
            let rel = Path::new("scenarios").join(&j.name).join(&j.job.build);
            let (b, name, die) = (j.job.build.clone(), j.name.clone(), j.die.clone());
            v.push(unit(Leg::Scenarios, &b, &name, rel, &die, Work::Scenario(Box::new(j))));
        }
        for (b, die) in builds {
            v.push(unit(Leg::Scenarios, b, "starts", starts_rel(b), die, Work::Starts));
        }
    }
    if legs.contains(&Leg::Dr4t) {
        for (b, die) in builds {
            v.push(unit(Leg::Dr4t, b, "dr4t", Path::new("dr4t").join(b), die, Work::Dr4t));
        }
    }
    // the longest first, so that the pass's tail is short (the order changes no result)
    let seconds = durations();
    let guess = |u: &Unit| -> f64 {
        match &u.work {
            Work::Plan(_) => 1e6,
            Work::Scenario(_) => seconds.get(&format!("{}/{}", u.name, u.build)).copied().unwrap_or(1e5),
            Work::Dsp => 25.0,
            Work::Boot => 5.0,
            Work::Dr4t => 1.0,
            Work::Starts => 0.0,
        }
    };
    v.sort_by(|x, y| guess(y).total_cmp(&guess(x)));
    v
}

/// The seconds each (scenario, build) took when the scenario tier last ran it — `<NGFXE_CACHE>/dies/durations.json`,
/// `ngfxe scenario run`'s record, by `scenario/build` (`ngfxe_scenarios::load_durations`) — to start the longest
/// first; empty when there is none.
fn durations() -> BTreeMap<String, f64> {
    ngfxe_testkit::corpus::cache_root()
        .ok()
        .map(|c| ngfxe_scenarios::load_durations(&c.join("dies")))
        .unwrap_or_default()
}

/// A build's scenario starts, relative to the run root.
pub(super) fn starts_rel(build: &str) -> PathBuf {
    Path::new("scenarios").join("starts").join(build)
}

/// The platform's name of the binary's one place (`ngfxe.exe` on Windows).
fn exe_name() -> String {
    format!("ngfxe{}", std::env::consts::EXE_SUFFIX)
}

/// The plan of `o` for a scratch whose root is `scratch_root` (nothing is made there).
pub(super) fn plan(o: &Opts, scratch_root: &Path) -> Result<Planned, Error> {
    // the plans' scripts take their rectangles from the definitions too
    let defined = o.legs.contains(&Leg::Scenarios) || o.legs.contains(&Leg::Plans);
    let scn = if defined || o.builds.is_empty() {
        Some(scenarios::load(&o.repo)?)
    } else {
        None
    };
    let builds: Vec<String> = if o.builds.is_empty() {
        scn.as_ref()
            .map(|(d, _)| d.builds.iter().map(|b| b.name.clone()).collect())
            .unwrap_or_default()
    } else {
        o.builds.clone()
    };
    if builds.is_empty() {
        return Err(Error::Usage(String::from("no builds")));
    }
    let builds = dies(&builds)?;
    let root = scratch_root.join("run");
    let bin = scratch_root.join("bin").join(exe_name());
    let scn_for_units = if o.legs.contains(&Leg::Scenarios) {
        scn.as_ref()
    } else {
        None
    };
    // where `ngfxe scenario` finds the device content, in the checkout both sides run the scenarios of
    let device_content = scn_for_units
        .and_then(|_| ngfxe_scenarios::job::device_content(o.device_content.as_deref(), Some(o.repo.as_path())));
    let all = units(
        &o.legs,
        &builds,
        scn_for_units,
        (o.long_scenarios, o.scenario_mode, device_content.as_deref()),
        &root,
    );
    Ok(Planned {
        scn,
        device_content,
        builds,
        root,
        bin,
        all,
    })
}
