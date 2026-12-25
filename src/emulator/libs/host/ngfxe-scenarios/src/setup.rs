// SPDX-License-Identifier: MPL-2.0

//! What `run` and `record` settle before their pool ([`setup`]): the definitions and the golden, the jobs ([`select`])
//! the device content allows, the dies, the starts, the pool's width and the scratch directory's stamp.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_desc::PmSource;
use ngfxe_host::console::Console;
use ngfxe_host::exit;
use ngfxe_host::roots::{self, Given};

use crate::cli::{Common, Select};
use crate::defs::{Defs, Status};
use crate::dies::{DieSource, DieState};
use crate::golden::Golden;
use crate::job::{self, Job};
use crate::start::{self, Ident, Start};
use crate::{complain, midlets, say};

/// What a running command has once its selection, dies and starts are settled.
pub(crate) struct Setup {
    pub(crate) d: Defs,
    pub(crate) g: Golden,
    pub(crate) exe: PathBuf,
    pub(crate) work: PathBuf,
    pub(crate) run_stamp: String,
    pub(crate) todo: Vec<Job>,
    pub(crate) jobs_n: usize,
    pub(crate) dies_root: PathBuf,
    pub(crate) dies: BTreeMap<String, PathBuf>,
    pub(crate) die_sha: BTreeMap<String, String>,
    /// Each build's machine-behaviour number, as the die source says it ([`DieSource::behaviour`]).
    pub(crate) behaviour: BTreeMap<String, u32>,
    pub(crate) other_die: Vec<String>,
    /// What the dies are laid from: the builds' reference dies, or their dies laid without a product file.
    pub(crate) from: PmSource,
    /// Each start by its key.
    pub(crate) all_starts: BTreeMap<String, Start>,
    /// The key of each job's start (by the job's index), for the starts that serve enough runs.
    pub(crate) starts: BTreeMap<usize, String>,
    /// The device content folder, when found (a phase's `{device-content}`).
    pub(crate) content: Option<PathBuf>,
    /// The built test apps' folder, when found ([`midlets::folder`]).
    pub(crate) midlets: Option<PathBuf>,
}

/// The dies a command runs on: where they come from, and what each build's die is laid from.
pub(crate) type DiesFrom<'a> = (&'a dyn DieSource, PmSource);

/// Settles the definitions, the jobs, the dies (laid from `source.1`) and the starts; the exit code when it cannot go
/// on.
#[inline(never)]
pub(crate) fn setup(
    sel: &Select,
    no_snapshot: bool,
    record: bool,
    common: &Common,
    con: &mut Console,
    source: DiesFrom<'_>,
) -> Result<Box<Setup>, u8> {
    let (d, g) = common
        .files
        .load()
        .and_then(|d| common.files.golden().map(|g| (d, g)))
        .map_err(|e| complain(con, &e, exit::USAGE))?;
    let d = common.with_options(d);
    let unknown: Vec<&str> = sel
        .names
        .iter()
        .filter(|n| d.scenario(n).is_none())
        .chain(sel.builds.iter().filter(|b| d.build(b).is_none()))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        let names: Vec<&str> = d.scenarios.iter().map(|s| s.name.as_str()).collect();
        let builds: Vec<&str> = d.builds.iter().map(|b| b.name.as_str()).collect();
        let e = format!(
            "unknown {unknown:?}; scenarios: {}; builds: {}",
            names.join(", "),
            builds.join(", ")
        );
        return Err(complain(con, &e, exit::USAGE));
    }
    let exe = std::env::current_exe().map_err(|e| complain(con, &format!("this binary: {e}"), exit::FAILURE))?;
    let root = common
        .work
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("ngfxe-scenarios"));
    let run_stamp = stamp();
    let work = std::path::absolute(root.join(&run_stamp)).unwrap_or_else(|_| root.join(&run_stamp));
    if ngfxe_host::files::inside_git_tree(&work) {
        let e = format!("refusing to write {}: it is inside a git work tree", work.display());
        return Err(complain(con, &e, exit::USAGE));
    }
    let todo = select(&d, &g, sel, &work, record);
    if todo.is_empty() {
        say(con, "ngfxe scenario: nothing to run");
        return Err(exit::OK);
    }
    let content = common.device_content();
    let todo = with_device_content(&d, todo, content.as_deref(), con);
    if todo.is_empty() {
        say(
            con,
            "ngfxe scenario: every job needs the device content, which is not here -- SKIP",
        );
        return Err(exit::SKIPPED);
    }
    let midlets = midlets::folder(common.midlets.as_deref(), &exe);
    let todo = with_midlets(&d, todo, midlets.as_deref(), con);
    if todo.is_empty() {
        say(
            con,
            "ngfxe scenario: every job needs a test app, and none is built -- SKIP",
        );
        return Err(exit::SKIPPED);
    }
    let jobs_n = common.jobs.unwrap_or_else(jobs_quota).max(1);
    let (dies_root, dies, die_sha) = dies_for(&todo, common, jobs_n, con, source)?;
    let todo: Vec<Job> = todo.into_iter().filter(|j| dies.contains_key(&j.build)).collect();
    // the machine-behaviour number each build's hashes are taken at, from the program
    let behaviour: BTreeMap<String, u32> = todo
        .iter()
        .filter_map(|j| source.0.behaviour(&j.build).map(|n| (j.build.clone(), n)))
        .collect();
    // provenance: the goldens were recorded on the builds' reference dies. A die laid without a product file is held
    // to the same goldens, and to the digest the catalogue pins for it (`Build::die_without_product_file`)
    let from = source.1;
    let bare = from == PmSource::Bare;
    let of_record = |b: &String| -> Option<String> {
        if bare {
            let (_, build) = ngfxe_catalogue::CATALOGUE.build(b)?;
            build.die_without_product_file().map(String::from)
        } else {
            g.dies.get(b).cloned()
        }
    };
    if bare {
        say(
            con,
            "  note: the dies laid without a product file (<build>-bare), held to the goldens recorded on the \
             reference dies",
        );
    }
    // a note, once per die, when it does not run fully with the `--dsp` implementation
    if let Some(dsp) = common.dsp.as_deref().and_then(dsp_named) {
        for b in die_sha.keys() {
            if let Some(n) = ngfxe_catalogue::dsp::limit_note(&ngfxe_catalogue::ids::die_id(b, from), dsp) {
                say(con, &format!("  note {n}"));
            }
        }
    }
    let other_die: Vec<String> = die_sha
        .iter()
        .filter(|(b, s)| of_record(b).is_some_and(|x| x != **s))
        .map(|(b, _)| b.clone())
        .collect();
    for b in &other_die {
        let was = of_record(b).unwrap_or_default();
        let was = &was[..12.min(was.len())];
        say(
            con,
            &if bare {
                format!(
                    "  note {b}: this die is not the one pinned for the build without a product file ({was}); a \
                     failure may be the die, not the phone"
                )
            } else {
                format!(
                    "  note {b}: this die is not the one its goldens were recorded on ({was}); a failure may be the \
                     die, not the phone"
                )
            },
        );
    }
    let mut s = Box::new(Setup {
        d,
        g,
        exe,
        work,
        run_stamp,
        todo,
        jobs_n,
        dies_root,
        dies,
        die_sha,
        behaviour,
        other_die,
        from,
        all_starts: BTreeMap::new(),
        starts: BTreeMap::new(),
        content,
        midlets,
    });
    if !no_snapshot {
        starts_for(&mut s).map_err(|e| complain(con, &e, exit::FAILURE))?;
    }
    Ok(s)
}

/// The jobs a selection names, in the definitions' order: each scenario on each build it names, working in
/// `work/<scenario>/<build>`. `record`: without the golden's expectations.
#[must_use]
pub fn select(d: &Defs, g: &Golden, sel: &Select, work: &Path, record: bool) -> Vec<Job> {
    let mut todo = Vec::new();
    for (si, s) in d.scenarios.iter().enumerate() {
        let named = sel.names.iter().any(|n| n == &s.name);
        if !sel.names.is_empty() && !named {
            continue;
        }
        if s.long && !(sel.long || sel.only_long) && !named {
            continue;
        }
        if sel.only_long && !s.long && !named {
            continue;
        }
        // a gate row's own scenario runs where the row runs it, or when named
        if s.row.is_some() && !named {
            continue;
        }
        for b in &s.builds {
            if !sel.builds.is_empty() && !sel.builds.contains(b) {
                continue;
            }
            let (st, why) = s.status_for(b);
            if st == Status::Pending && !(sel.pending || named) {
                continue;
            }
            todo.push(Job {
                scenario: si,
                build: b.clone(),
                status: st,
                why: why.to_owned(),
                work: work.join(&s.name).join(b),
                record,
                golden: g.for_run(s, b),
                boot: false,
                end_state: false,
            });
        }
    }
    todo
}

/// The jobs whose `{device-content}` files are all here; each job left out is reported as a SKIP.
#[inline(never)]
fn with_device_content(d: &Defs, todo: Vec<Job>, here: Option<&Path>, con: &mut Console) -> Vec<Job> {
    todo.into_iter()
        .filter(|j| {
            let missing = job::device_content_absent(d, j, here);
            if let Some(a) = &missing {
                say(
                    con,
                    &format!(
                        "  SKIP {} on {}: `{a}` is not here (the device content: --device-content, \
                         NGFXE_DEVICE_CONTENT, or ngfxe-assets' device-content/)",
                        d.scenarios[j.scenario].name, j.build
                    ),
                );
            }
            missing.is_none()
        })
        .collect()
}

/// The jobs whose test apps ([`midlets`]) are all here; each job left out is reported as a SKIP.
#[inline(never)]
fn with_midlets(d: &Defs, todo: Vec<Job>, here: Option<&Path>, con: &mut Console) -> Vec<Job> {
    todo.into_iter()
        .filter(|j| {
            let missing = midlets::absent(d, j, here);
            if let Some(a) = &missing {
                say(
                    con,
                    &format!(
                        "  SKIP {} on {}: `{a}` is not here (the test apps: `cargo xtask midlets`, or --midlets)",
                        d.scenarios[j.scenario].name, j.build
                    ),
                );
            }
            missing.is_none()
        })
        .collect()
}

/// The DSP implementation `--dsp NAME` names, as `ngfxe run` spells it (`DspImpl::name`).
fn dsp_named(name: &str) -> Option<ngfxe_desc::DspImpl> {
    ngfxe_desc::DspImpl::from_name(name)
}

/// The dies' root, each ready die by build, and each one's SHA-256.
type Dies = (PathBuf, BTreeMap<String, PathBuf>, BTreeMap<String, String>);

/// The dies the jobs need, laid from `source.1`: made by the program's factory, or taken from its cache.
#[inline(never)]
fn dies_for(todo: &[Job], common: &Common, jobs_n: usize, con: &mut Console, source: DiesFrom<'_>) -> Result<Dies, u8> {
    let mut need: Vec<String> = todo.iter().map(|j| j.build.clone()).collect();
    need.sort();
    need.dedup();
    let roots = Given {
        firmwares: common.firmwares.clone(),
        corpus: common.corpus.clone(),
        cache: common.cache.clone(),
        dies: common.dies.clone(),
    };
    let mut lines = Vec::new();
    let got = source.0.ensure(&need, source.1, &roots, jobs_n.min(3), &mut |l| {
        lines.push(format!("  {l}"));
    });
    for l in &lines {
        say(con, l);
    }
    let (dies_root, states) = got.map_err(|e| complain(con, &e, exit::USAGE))?;
    let mut dies = BTreeMap::new();
    let mut die_sha = BTreeMap::new();
    let (mut absent, mut failed) = (0usize, 0usize);
    for (b, s) in states {
        match s {
            DieState::Ready { path, sha256 } => {
                dies.insert(b.clone(), path);
                die_sha.insert(b, sha256);
            }
            DieState::Absent(why) => {
                absent += 1;
                say(con, &format!("  SKIP {b}: {why}"));
            }
            DieState::Failed(why) => {
                failed += 1;
                say(con, &format!("  SKIP {b}: {why}"));
            }
        }
    }
    if dies.is_empty() {
        say(con, "ngfxe scenario: no die could be had -- SKIP");
        return Err(if failed == 0 && absent > 0 {
            exit::SKIPPED
        } else {
            exit::FAILURE
        });
    }
    Ok((dies_root, dies, die_sha))
}

/// The starts: the runs that begin at the same screen on the same machine start from one boot's snapshot of it, when
/// at least [`start::START_MIN_RUNS`] do.
#[inline(never)]
fn starts_for(s: &mut Setup) -> Result<(), String> {
    let exe_sha = std::fs::read(&s.exe)
        .map(|b| ngfxe_digest::sha256_hex(&b).to_string())
        .map_err(|e| format!("{}: {e}", s.exe.display()))?;
    for (i, j) in s.todo.iter().enumerate() {
        let ident = Ident {
            ngfxe: exe_sha.clone(),
            die: s.die_sha.get(&j.build).cloned().unwrap_or_default(),
        };
        // beside the die the run starts from (`<die id>/r<N>/`): a build's two dies keep their starts apart, and a
        // build whose only die is laid without a product file keeps them beside it under either source
        let root = s.dies.get(&j.build).and_then(|d| d.parent()).map_or_else(
            || {
                s.dies_root
                    .join(ngfxe_catalogue::ids::die_id(&j.build, s.from))
                    .join(format!("r{}", ngfxe_emu_proto::FACTORY_REV))
            },
            Path::to_path_buf,
        );
        let root = root.join("starts");
        if let Some(st) = start::start_of(&s.d, j, &root, &ident) {
            let e = s.all_starts.entry(st.key.clone()).or_insert(st);
            e.runs += 1;
            s.starts.insert(i, e.key.clone());
        }
    }
    let all = &s.all_starts;
    s.starts
        .retain(|_, k| all.get(k).is_some_and(|st| st.runs >= start::START_MIN_RUNS));
    Ok(())
}

/// The number of runs at once by default: `NGFXE_JOBS`, else min(8, CPUs − 2).
fn jobs_quota() -> usize {
    roots::jobs().ok().flatten().unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .saturating_sub(2)
            .clamp(1, 8)
    })
}

/// `YYYYmmdd-HHMMSS` (UTC) of now: a run's scratch directory.
fn stamp() -> String {
    stamp_of(ngfxe_host::clock::unix_now().unwrap_or(0))
}

/// `YYYYmmdd-HHMMSS` (UTC) of a Unix time ([`ngfxe_host::clock::civil`]).
fn stamp_of(secs: u64) -> String {
    let (y, m, d, h, mi, s) = ngfxe_host::clock::civil(secs);
    format!("{y:04}{m:02}{d:02}-{h:02}{mi:02}{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run's stamp follows the civil calendar.
    #[test]
    fn a_runs_stamp_is_the_civil_calendar() {
        assert_eq!(stamp_of(0), "19700101-000000");
        assert_eq!(stamp_of(951_782_400), "20000229-000000");
        assert_eq!(stamp_of(1_790_294_400 + 3_661), "20260925-010101");
    }

    /// A gate row's own scenario (`row`) is left out of the tiers, the long one too, and runs where it is named.
    #[test]
    fn a_rows_scenario_runs_only_where_named() {
        let builds = crate::defs::load_builds("[b1]\nmenus = \"u\"\n").unwrap();
        let text = r#"
[scenario.tier]
title = "t"
script = "end"

[scenario.own]
title = "o"
row = "internet"
script = "end"
"#;
        let d = crate::defs::load_scenarios(text, builds).unwrap();
        assert_eq!(d.scenario("own").unwrap().row.as_deref(), Some("internet"));
        let names = |sel: &Select| -> Vec<String> {
            select(&d, &Golden::default(), sel, Path::new("w"), false)
                .iter()
                .map(|j| d.scenarios[j.scenario].name.clone())
                .collect()
        };
        assert_eq!(names(&Select::tier(Vec::new(), true)), ["tier"]);
        let named = Select {
            names: vec![String::from("own")],
            ..Select::default()
        };
        assert_eq!(names(&named), ["own"]);
    }
}
