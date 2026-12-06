// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-ab`: Rust against Rust, the A/B that proves a change keeps the machine's behaviour. `cargo xtask parity ab
//! --base REV` builds the two `ngfxe` binaries and runs it. Options, legs and exit codes: [`USAGE`].

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ngfxe_parity::Error;
use ngfxe_parity::ab::{self, Leg, Move, PassA, Plant, ScenarioMode};
use ngfxe_parity::scratch::Scratch;

const USAGE: &str = "\
usage: ngfxe-ab --a NGFXE --b NGFXE [--long] [--build B]... [--leg L]... [options]
       (cargo xtask parity ab --base REV [--head REV] [options] builds A and B and runs this)

Two ngfxe binaries -- A a base commit, B its head -- run the same command lines on the same dies in the same paths,
and every file they write is compared: 16 points of a 400 M-step boot (whole D4SN files), the DR4T of the first 6 M
steps, --dsp-log --swi-log over the boot, every default-tier scenario run (each phase's stdout, stderr, exit and the
files it writes; the starts); --long adds the snapshot plans. Each differing file is listed with its first
difference. Exit 0 the same (or different only where the named moves say, every expect moved), 1 not, 2 a usage
error, 3 something unavailable (a die, a binary).

  --a-label S, --b-label S               the sides' names in the report (base 0123abc, head ...)
  --leg boot|dr4t|dsp|scenarios|plans    the legs (repeatable or comma-separated; default all but plans; --long adds
                                         plans)
  --build B                              a build of tests/scenarios/builds.toml (repeatable; default every build of
                                         the file)
  --scenario-mode tier|record            the scenario runs as the default tier plans them (with the golden's
                                         expectations; the default) or as `ngfxe scenario record` does (without: a
                                         golden move's base runs on past a screen the head re-pinned)
  --long-scenarios                       the long scenario tier too
  --device-content DIR                   the device content a scenario's {device-content} names (default:
                                         NGFXE_DEVICE_CONTENT, else --repo's modules/ngfxe-assets/device-content);
                                         a scenario naming a file of it that is not there is skipped, as the tier
                                         skips it

A golden move names what it moves (a difference inside a named move is a move; any other is a failure; an expect
that nothing matched is a failure):
  --expect PATTERN                       expected to move (repeatable)
  --allow PATTERN                        allowed to move (repeatable)
  --moves FILE                           `expect PATTERN` or `allow PATTERN` a line, `#` comments
  PATTERN: GLOB (a path from the run root: boot/*/s-*.snap, scenarios/**/run.out), GLOB#SECTION[,SECTION...]
  (those sections of the snapshots only; `header` the header's fields), checkpoint:SCENARIO[/BUILD]:NAME (its frames,
  and its lines in the runs' stdout)

  --bisect                               take a boot that differs to its first differing step
  --jobs N                               units at once within a pass (default NGFXE_JOBS)
  --retries N                            attempts more for a unit that takes the host's clock and differs (default 2)
  --plant snap:REL:FILE:SECTION:OFFSET | swap:REL:FILE:LINE
                                         a planted difference in B's files: the negative control (repeatable)
  --b-arg ARG                            an argument B's `ngfxe run` command lines end with (repeatable): the
                                         machines themselves part, the negative control of --bisect
                                         (--b-arg --keys --b-arg 5M:5)
  --repo DIR                             the checkout whose scenarios both sides run (default: this one)
  --boot-steps N, --dr4t-steps N         shorter legs, to try the tool (default 400M and 6M: the proof's)
  --json FILE                            the report as JSON too
  --keep DIR                             keep the runs' trees in DIR (never inside a git tree)
  --scratch DIR                          run in DIR, emptied first and removed after (the same paths every run: the
                                         A/B's base cached; never inside a git tree)

The base's pass, made before (`cargo xtask parity ab` keeps it in its cache):
  --a-inputs FILE                        write pass A's inputs to FILE and run nothing: A's binary, the dies and the
                                         scenario files by their SHA-256, the run root, the legs, the variables the
                                         runs inherit (--b not needed; --scratch or --keep names the paths)
  --a-tree DIR                           pass A's tree, made before with the same inputs: only B runs
  --a-save DIR                           after the comparison, move pass A's tree to DIR when every unit of it ran";

fn usage(why: impl Into<String>) -> Error {
    Error::Usage(format!("{}\n\n{USAGE}", why.into()))
}

fn run(args: &[String]) -> Result<bool, Error> {
    let mut o = ab::Opts {
        a: PathBuf::new(),
        b: PathBuf::new(),
        a_label: String::from("A"),
        b_label: String::from("B"),
        // this checkout (`--repo`'s default)
        repo: ngfxe_testkit::corpus::repo_root(),
        legs: Vec::new(),
        builds: Vec::new(),
        jobs: ngfxe_testkit::trial::jobs(),
        retries: 2,
        long_scenarios: false,
        device_content: None,
        scenario_mode: ScenarioMode::Tier,
        plants: Vec::new(),
        moves: Vec::new(),
        bisect: false,
        env: Vec::new(),
        b_args: Vec::new(),
        boot_steps: ab::BOOT_STEPS,
        dr4t_steps: ab::DR4T_STEPS,
    };
    let (mut long, mut json, mut keep) = (false, None::<PathBuf>, None::<PathBuf>);
    let (mut at, mut inputs, mut a_from) = (None::<PathBuf>, None::<PathBuf>, PassA::Run);
    let mut it = args.iter();
    let value = |it: &mut std::slice::Iter<'_, String>, o: &str| {
        it.next().cloned().ok_or_else(|| usage(format!("{o} needs a value")))
    };
    let number = |v: String, o: &str| {
        v.parse::<usize>()
            .map_err(|_| usage(format!("{o} `{v}` is not a number")))
    };
    let steps = |v: String, o: &str| {
        ngfxe_emu_spec::count::parse_count_all(&v).ok_or_else(|| usage(format!("{o} `{v}` is not a step count")))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(true);
            }
            "--a" => o.a = PathBuf::from(value(&mut it, a)?),
            "--b" => o.b = PathBuf::from(value(&mut it, a)?),
            "--a-label" => o.a_label = value(&mut it, a)?,
            "--b-label" => o.b_label = value(&mut it, a)?,
            "--long" => long = true,
            "--leg" => {
                for l in value(&mut it, a)?.split(',') {
                    o.legs
                        .push(Leg::parse(l).ok_or_else(|| usage(format!("no leg `{l}`")))?);
                }
            }
            "--build" => o.builds.push(value(&mut it, a)?),
            "--scenario-mode" => {
                o.scenario_mode = match value(&mut it, a)?.as_str() {
                    "tier" => ScenarioMode::Tier,
                    "record" => ScenarioMode::Record,
                    other => return Err(usage(format!("--scenario-mode `{other}`: tier or record"))),
                }
            }
            "--long-scenarios" => o.long_scenarios = true,
            "--device-content" => o.device_content = Some(PathBuf::from(value(&mut it, a)?)),
            "--expect" => o.moves.push(Move::parse(true, &value(&mut it, a)?)?),
            "--allow" => o.moves.push(Move::parse(false, &value(&mut it, a)?)?),
            "--moves" => {
                let p = PathBuf::from(value(&mut it, a)?);
                let text = std::fs::read_to_string(&p).map_err(|e| Error::io("read", &p, &e))?;
                o.moves.extend(Move::parse_file(&text)?);
            }
            "--bisect" => o.bisect = true,
            "--jobs" => o.jobs = number(value(&mut it, a)?, a)?.max(1),
            "--retries" => o.retries = number(value(&mut it, a)?, a)?,
            "--plant" => o.plants.push(Plant::parse(&value(&mut it, a)?)?),
            "--b-arg" => o.b_args.push(value(&mut it, a)?),
            "--repo" => o.repo = PathBuf::from(value(&mut it, a)?),
            "--boot-steps" => o.boot_steps = steps(value(&mut it, a)?, a)?.max(16),
            "--dr4t-steps" => o.dr4t_steps = steps(value(&mut it, a)?, a)?.max(1),
            "--json" => json = Some(PathBuf::from(value(&mut it, a)?)),
            "--keep" => keep = Some(PathBuf::from(value(&mut it, a)?)),
            "--scratch" => at = Some(PathBuf::from(value(&mut it, a)?)),
            "--a-inputs" => inputs = Some(PathBuf::from(value(&mut it, a)?)),
            "--a-tree" | "--a-save" if a_from != PassA::Run => {
                return Err(usage("one of --a-tree and --a-save"));
            }
            "--a-tree" => a_from = PassA::Made(PathBuf::from(value(&mut it, a)?)),
            "--a-save" => a_from = PassA::RunAndSave(PathBuf::from(value(&mut it, a)?)),
            other => return Err(usage(format!("unknown option `{other}`"))),
        }
    }
    if o.a.as_os_str().is_empty() || (o.b.as_os_str().is_empty() && inputs.is_none()) {
        return Err(usage("--a NGFXE and --b NGFXE"));
    }
    if keep.is_some() && at.is_some() {
        return Err(usage("one of --keep and --scratch"));
    }
    if o.legs.is_empty() {
        o.legs = Leg::ALL.into_iter().filter(|l| long || *l != Leg::Plans).collect();
    } else if long && !o.legs.contains(&Leg::Plans) {
        o.legs.push(Leg::Plans);
    }
    o.legs.sort();
    o.legs.dedup();
    let place = Place { keep, at, json, a_from };
    match &inputs {
        Some(f) => write_inputs(&o, &place, f),
        None => run_ab(&o, &place),
    }
}

/// Where the runs go and what is kept of them: the options past the A/B's own.
struct Place {
    keep: Option<PathBuf>,
    at: Option<PathBuf>,
    json: Option<PathBuf>,
    a_from: PassA,
}

/// `--a-inputs FILE`: pass A's inputs for the paths the runs would take — `--scratch`'s or `--keep`'s, as given
/// (nothing is made there) — written to `f`; nothing runs.
fn write_inputs(o: &ab::Opts, p: &Place, f: &Path) -> Result<bool, Error> {
    let root =
        p.at.as_ref()
            .or(p.keep.as_ref())
            .ok_or_else(|| usage("--a-inputs needs --scratch DIR or --keep DIR: the runs' paths are inputs"))?;
    let text = ab::pass_a_inputs(o, root)?;
    std::fs::write(f, text).map_err(|e| Error::io("write", f, &e))?;
    Ok(true)
}

/// The A/B in its scratch, its report printed (and written as JSON when asked); whether the proof holds.
fn run_ab(o: &ab::Opts, p: &Place) -> Result<bool, Error> {
    let scratch = match (&p.keep, &p.at) {
        (Some(d), _) => Scratch::keep_in(d)?,
        (None, Some(d)) => Scratch::at(d)?,
        (None, None) => Scratch::temp("ab")?,
    };
    let say = |l: &str| println!("{l}");
    let r = ab::ab_with(o, &p.a_from, &scratch, &say)?;
    print!("{}", ab::table::text(&r));
    if let Some(j) = &p.json {
        let s = serde_json::to_string_pretty(&ab::table::json(&r)).map_err(|e| Error::Run(e.to_string()))?;
        std::fs::write(j, s).map_err(|e| Error::io("write", j, &e))?;
        println!("parity ab: the report as JSON: {}", j.display());
    }
    if scratch.kept() {
        println!("parity ab: the runs' trees are kept in {}", scratch.root().display());
    }
    Ok(r.passed())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ngfxe-ab: {e}");
            ExitCode::from(e.exit_code())
        }
    }
}
