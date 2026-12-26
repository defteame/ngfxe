// SPDX-License-Identifier: MPL-2.0

//! `ngfxe scenario`'s arguments. The definitions and the golden default to the repository's; a program built for
//! others has no repository and asks for the flag.

use std::path::PathBuf;

use ngfxe_emu_spec::spec;
use ngfxe_host::roots;

use crate::defs::{self, Defs};
use crate::golden::Golden;
use crate::{job, shards};

/// Where the definitions and the golden are (default: this repository's `tests/scenarios/` and its golden's shards,
/// `tests/golden/scenarios/`).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct Files {
    /// Folder with scenarios.toml, builds.toml and menus/ (default: the repository's tests/scenarios)
    #[arg(long, value_name = "DIR")]
    defs: Option<PathBuf>,
    /// Golden screen hashes: a file or a shard tree (default: the repository's tests/golden/scenarios/)
    #[arg(long, value_name = "PATH")]
    golden: Option<PathBuf>,
}

/// Which scenarios run.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct Select {
    /// The scenarios (default: all of the tier)
    #[arg(value_name = "NAME")]
    pub(crate) names: Vec<String>,
    /// Only this build (repeatable)
    #[arg(short = 'b', long = "build", value_name = "BUILD")]
    pub(crate) builds: Vec<String>,
    /// Include the long tier (the soak, the app sweep)
    #[arg(long)]
    pub(crate) long: bool,
    /// Run the long tier only
    #[arg(long)]
    pub(crate) only_long: bool,
    /// Include the pending scenarios
    #[arg(long)]
    pub(crate) pending: bool,
}

impl Select {
    /// The default tier on `builds` (none: every build), with the long tier when `long`; no pending scenarios.
    #[must_use]
    pub fn tier(builds: Vec<String>, long: bool) -> Select {
        Select {
            builds,
            long,
            ..Select::default()
        }
    }
}

/// What every running command takes.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct Common {
    /// Runs at once (default: NGFXE_JOBS, else min(8, CPUs - 2))
    #[arg(short = 'j', long, value_name = "N")]
    pub(crate) jobs: Option<usize>,
    /// Scratch for the runs (default: the system's temporary directory)
    #[arg(long, value_name = "DIR")]
    pub(crate) work: Option<PathBuf>,
    /// Keep the work of passing runs
    #[arg(long)]
    pub(crate) keep: bool,
    #[command(flatten)]
    pub(crate) files: Files,
    /// The data package installers' folder (default: NGFXE_FIRMWARES, else ../_firmware/Nokia_DCT4_firmwares)
    #[arg(long, value_name = "DIR")]
    pub(crate) firmwares: Option<PathBuf>,
    /// The corpus folder (default: NGFXE_CORPUS, else ../ngfxe-corpus)
    #[arg(long, value_name = "DIR")]
    pub(crate) corpus: Option<PathBuf>,
    /// The cache folder; flash images go in its dies/ (default: NGFXE_CACHE, else the user's cache folder)
    #[arg(long, value_name = "DIR")]
    pub(crate) cache: Option<PathBuf>,
    /// The flash images' folder itself, holding <build>/r<N>/final.nor (default: the cache's dies/)
    #[allow(
        rustdoc::invalid_html_tags,
        reason = "the comment is `--help`'s text, printed as it is written"
    )]
    #[arg(long, value_name = "DIR")]
    pub(crate) dies: Option<PathBuf>,
    /// Add --dsp MODE to every phase, after its own options (lle: the DSP emulated); start snapshots use it too
    #[arg(long, value_name = "MODE")]
    pub(crate) dsp: Option<String>,
    /// Add --net SPEC to every phase, after its own options (off: no network); start snapshots use it too
    #[arg(long, value_name = "SPEC")]
    net: Option<String>,
    /// Give every phase the full SIM card, as the apps do (--sim full, with the phase's own PIN; an empty holder stays
    /// empty); start snapshots use it too
    #[arg(long)]
    full_sim: bool,
    /// Device content folder for a phase's {device-content} (default: NGFXE_DEVICE_CONTENT, else
    /// modules/ngfxe-assets/device-content/); a job whose file is missing is skipped, with a line saying so
    #[arg(long, value_name = "DIR")]
    device_content: Option<PathBuf>,
    /// The built test apps' folder, of `cargo xtask midlets`, for the scenarios that fetch one (default: midlets/ in the
    /// target folder this program was built into); a job whose app is missing is skipped, with a line saying so
    #[arg(long, value_name = "DIR")]
    pub(crate) midlets: Option<PathBuf>,
}

impl Common {
    /// The device content folder ([`job::device_content`]): `--device-content`, else `NGFXE_DEVICE_CONTENT`, else
    /// ngfxe-assets' `device-content/` in the repository (none in a program built for others).
    pub(crate) fn device_content(&self) -> Option<PathBuf> {
        job::device_content(self.device_content.as_deref(), roots::repository().as_deref())
    }

    /// The definitions with `--dsp` and `--net` appended to every phase's options and `--full-sim`'s card in them, so the
    /// runs, the starts' identities and their makers see them as the phase's own.
    pub(crate) fn with_options(&self, mut d: Defs) -> Defs {
        let extra: Vec<String> = [("--dsp", &self.dsp), ("--net", &self.net)]
            .into_iter()
            .filter_map(|(flag, v)| v.as_ref().map(|v| [flag.to_owned(), v.clone()]))
            .flatten()
            .collect();
        for ph in d.scenarios.iter_mut().flat_map(|s| &mut s.phases) {
            for args in core::iter::once(&mut ph.args).chain(ph.args_by.values_mut()) {
                args.extend(extra.iter().cloned());
                if self.full_sim {
                    with_full_sim(args);
                }
            }
        }
        d
    }
}

/// The card in `args`' holder made the full one ([`spec::full_sim`]); a phase that names none has the plain card.
fn with_full_sim(args: &mut Vec<String>) {
    let at = args.iter().position(|a| a == "--sim").map(|i| i + 1);
    match at.and_then(|i| args.get_mut(i)) {
        Some(card) => {
            if let Some(full) = spec::full_sim(card) {
                *card = full;
            }
        }
        None => args.extend(["--sim", "full"].map(String::from)),
    }
}

/// `ngfxe scenario`'s commands.
#[derive(clap::Subcommand, Debug)]
pub enum Cmd {
    /// Run the scenarios and check every checkpoint against the golden
    Run {
        /// Which scenarios run.
        #[command(flatten)]
        sel: Select,
        /// Boot every run (default: runs that begin at the same screen restore one boot's snapshot)
        #[arg(long, conflicts_with = "snapshot_check")]
        no_snapshot: bool,
        /// Run each run that starts from a snapshot twice, booted and restored, and require the same output from its
        /// first screen on (the run statistics, which each run counts from its own start, reported beside) and the
        /// same machine at each phase's end
        #[arg(long)]
        snapshot_check: bool,
        /// Run on each build's flash image made without a product file (BUILD-bare), against the same goldens
        #[arg(long)]
        no_product_file: bool,
        /// What every running command takes.
        #[command(flatten)]
        common: Common,
    },
    /// Run without expectations, twice; write each checkpoint's frame, index.html and proposal.json for review, then
    /// rerun the runs that differ against the golden and print what the tier still meets
    Record {
        /// Which scenarios run.
        #[command(flatten)]
        sel: Select,
        /// One run, not two, and none against the golden (a recording to compare, not to accept)
        #[arg(long)]
        once: bool,
        /// Where the frames go (default: the system's temporary directory)
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Boot every run
        #[arg(long)]
        no_snapshot: bool,
        /// What every running command takes.
        #[command(flatten)]
        common: Common,
    },
    /// Take DIR/proposal.json into the golden after review
    Accept {
        /// The recording's directory
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        /// Where the definitions and the golden are.
        #[command(flatten)]
        files: Files,
    },
    /// What exists, and its status
    List {
        /// Where the definitions and the golden are.
        #[command(flatten)]
        files: Files,
    },
    /// Compare two recordings checkpoint by checkpoint (each its directory's proposal.json, or a golden file): the
    /// same, different, or met in one only
    Compare {
        /// The first recording (a directory holding proposal.json, or the file), or a golden (a file or a tree of
        /// shards)
        #[arg(value_name = "A")]
        a: PathBuf,
        /// The second
        #[arg(value_name = "B")]
        b: PathBuf,
    },
}

/// The repository defaults are read from; a program built for others has none and asks for `flag`.
fn repository_for(flag: &str) -> Result<PathBuf, String> {
    or_give(roots::repository(), flag)
}

/// `repo`, else a refusal asking for `flag`.
fn or_give(repo: Option<PathBuf>, flag: &str) -> Result<PathBuf, String> {
    repo.ok_or_else(|| format!("this program knows no repository (it was built for others): give {flag}"))
}

impl Files {
    /// Where the definitions are: `--defs`, else the repository's `tests/scenarios`.
    fn defs_dir(&self) -> Result<PathBuf, String> {
        match &self.defs {
            Some(d) => Ok(d.clone()),
            None => Ok(repository_for("--defs DIR")?.join("tests").join("scenarios")),
        }
    }

    /// Where the golden is: `--golden`'s file or shard tree, else the repository's ([`shards::Place`]).
    pub(crate) fn golden_place(&self) -> Result<shards::Place, String> {
        Ok(match &self.golden {
            Some(p) if p.is_dir() => shards::Place::Tree(p.clone()),
            Some(p) => shards::Place::File(p.clone()),
            None => shards::Place::repo(&repository_for("--golden PATH")?),
        })
    }

    /// The definitions, read and checked ([`defs::load_dir`]).
    pub(crate) fn load(&self) -> Result<Defs, String> {
        defs::load_dir(&self.defs_dir()?)
    }

    /// The golden (empty when there is none).
    pub(crate) fn golden(&self) -> Result<Golden, String> {
        self.golden_place()?.load()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::defs::{Phase, Scenario, Status};
    use crate::start;

    /// Without `--defs` and `--golden`, the definitions are the repository's `tests/scenarios` and the golden its shard
    /// tree; a program built for others asks for the flag.
    #[test]
    fn the_defaults_are_in_the_repository_or_a_flag_is_asked_for() {
        let repo = roots::repository().expect("the tests are built in the tree");
        let files = Files::default();
        assert_eq!(files.defs_dir().unwrap(), repo.join("tests").join("scenarios"));
        assert!(files.defs_dir().unwrap().join("scenarios.toml").is_file());
        assert_eq!(files.golden_place().unwrap(), shards::Place::repo(&repo));
        assert_eq!(
            or_give(None, "--defs DIR").unwrap_err(),
            "this program knows no repository (it was built for others): give --defs DIR"
        );
        assert_eq!(or_give(Some(repo.clone()), "--defs DIR").unwrap(), repo);
    }

    /// `--dsp` and `--net` follow every phase's own options and so reach the starts' identity; without them the
    /// definitions are unchanged.
    #[test]
    fn dsp_and_net_reach_every_phase_after_its_own_options() {
        let phase = |args: &[&str]| Phase {
            scripts: BTreeMap::new(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            args_by: BTreeMap::from([(String::from("u"), vec![String::from("--sim"), String::from("none")])]),
            flash: String::from("{die}"),
            steps: 1,
            rtc_offset: None,
            log: Vec::new(),
            log_by: BTreeMap::new(),
        };
        let d = Defs {
            scenarios: vec![Scenario {
                name: String::from("s"),
                title: String::new(),
                builds: Vec::new(),
                status: Status::Passing,
                why: String::new(),
                failing: BTreeMap::new(),
                pending: BTreeMap::new(),
                phases: vec![phase(&["--net", "arfcn=5"]), phase(&[])],
                long: false,
                plain: false,
                goldens_from: None,
                boot: false,
                row: None,
            }],
            ..Defs::default()
        };
        let none = Common::default().with_options(d.clone());
        assert_eq!(none.scenarios[0].phases, d.scenarios[0].phases);
        let with = Common {
            dsp: Some(String::from("lle")),
            net: Some(String::from("off")),
            ..Common::default()
        }
        .with_options(d);
        let p = &with.scenarios[0].phases;
        assert_eq!(p[0].args, ["--net", "arfcn=5", "--dsp", "lle", "--net", "off"]);
        assert_eq!(p[1].args, ["--dsp", "lle", "--net", "off"]);
        // a menu set's or a build's own options get them too
        assert_eq!(p[0].args_by["u"], ["--sim", "none", "--dsp", "lle", "--net", "off"]);
        // the starts' identity: both options shape the machine
        let (machine, _) = start::split(&p[0].args).unwrap();
        assert_eq!(machine, p[0].args);
        // the full card, with a phase's own PIN; an empty holder stays empty
        let mut args = ["--steps", "5"].map(String::from).to_vec();
        with_full_sim(&mut args);
        assert_eq!(args, ["--steps", "5", "--sim", "full"]);
        for (own, card) in [("pin:1234", "full:1234"), ("none", "none")] {
            let mut args = ["--sim", own, "--steps", "5"].map(String::from).to_vec();
            with_full_sim(&mut args);
            assert_eq!(args, ["--sim", card, "--steps", "5"]);
        }
    }
}
