// SPDX-License-Identifier: MPL-2.0

//! The pool of runs ([`run_pool`]), and the last durations that order it ([`load_durations`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use ngfxe_host::console::Console;
use ngfxe_host::files::{process_tmp, write_atomic};

use crate::defs::Defs;
use crate::job::{self, Context, Job, JobResult};
use crate::start::{self, Start};
use crate::{commas, say};

/// The shared state of one pool of runs: the starts made so far.
struct Makers {
    made: Mutex<BTreeMap<String, Start>>,
    ready: Condvar,
}

/// Runs `jobs` on `width` threads. The starts they need are made first, in the same pool, and each job waits for its
/// own; then the jobs that boot, then those from a start, each group longest first. Returns each job's result and the
/// starts made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_pool(
    cx: &Context<'_>,
    jobs: &[Job],
    starts: &BTreeMap<usize, String>,
    all_starts: &BTreeMap<String, Start>,
    dies: &BTreeMap<String, PathBuf>,
    durations: &BTreeMap<String, f64>,
    width: usize,
    con: &mut Console,
) -> (Vec<Option<JobResult>>, BTreeMap<String, Start>) {
    // the makers first: every job that waits for one is queued after all of them
    let mut need: Vec<String> = Vec::new();
    for (i, j) in jobs.iter().enumerate() {
        if let Some(k) = starts.get(&i).filter(|_| !j.boot)
            && !need.contains(k)
        {
            need.push(k.clone());
        }
    }
    let mut order: Vec<usize> = (0..jobs.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            let j = &jobs[i];
            let from = !j.boot && starts.contains_key(&i);
            let name = format!("{}/{}", cx.defs.scenarios[j.scenario].name, j.build);
            let dur = durations.get(&name).copied().unwrap_or(f64::INFINITY);
            (from, -dur)
        };
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    });
    enum Task {
        Maker(String),
        Job(usize),
    }
    let tasks: Vec<Task> = need
        .iter()
        .cloned()
        .map(Task::Maker)
        .chain(order.into_iter().map(Task::Job))
        .collect();
    let makers = Makers {
        made: Mutex::new(BTreeMap::new()),
        ready: Condvar::new(),
    };
    let results: Mutex<Vec<Option<JobResult>>> = Mutex::new((0..jobs.len()).map(|_| None).collect());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..width.clamp(1, tasks.len().max(1)) {
            s.spawn(|| {
                loop {
                    let t = next.fetch_add(1, Ordering::SeqCst);
                    let Some(task) = tasks.get(t) else { break };
                    match task {
                        Task::Maker(k) => {
                            // every maker leaves a start, made or saying why not: its runs wait for it
                            let made = match all_starts.get(k) {
                                Some(st) => {
                                    let die = dies.get(&st.build).cloned().unwrap_or_default();
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        start::make(st.clone(), cx.rules, cx.exe, &die)
                                    }))
                                    .unwrap_or_else(|_| Start {
                                        snap: None,
                                        why: String::from("the maker panicked"),
                                        ..st.clone()
                                    })
                                }
                                None => Start {
                                    why: String::from("no such start"),
                                    ..Start::default()
                                },
                            };
                            makers
                                .made
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .insert(k.clone(), made);
                            makers.ready.notify_all();
                        }
                        Task::Job(i) => {
                            let j = &jobs[*i];
                            let st = match starts.get(i).filter(|_| !j.boot) {
                                Some(k) => {
                                    let mut m = makers.made.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                    while !m.contains_key(k) {
                                        m = makers.ready.wait(m).unwrap_or_else(std::sync::PoisonError::into_inner);
                                    }
                                    m.get(k).cloned()
                                }
                                None => None,
                            };
                            let die = dies.get(&j.build).cloned().unwrap_or_default();
                            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                job::run_job(cx, j, &die, st.as_ref())
                            }))
                            .unwrap_or_else(|_| JobResult {
                                why: String::from("runner: the job panicked"),
                                ..JobResult::default()
                            });
                            if let Ok(mut v) = results.lock()
                                && let Some(slot) = v.get_mut(*i)
                            {
                                *slot = Some(r);
                            }
                        }
                    }
                }
            });
        }
    });
    let made = makers.made.into_inner().unwrap_or_default();
    for k in &need {
        let Some(st) = made.get(k) else { continue };
        let mut names: Vec<&str> = jobs
            .iter()
            .enumerate()
            .filter(|(i, j)| !j.boot && starts.get(i) == Some(k))
            .map(|(_, j)| cx.defs.scenarios[j.scenario].name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        let from = if st.snap.is_some() {
            format!("step {} ({})", commas(st.at), st.how)
        } else {
            format!("a boot each: {}", st.why)
        };
        say(
            con,
            &format!("start    {:<10} {:>3} scenario(s) from {from}", st.build, names.len()),
        );
    }
    (results.into_inner().unwrap_or_default(), made)
}

/// The seconds each `scenario/build` took when last run (`<dies>/durations.json`; empty when absent), which orders the
/// next pool, longest first.
#[must_use]
pub fn load_durations(dies: &Path) -> BTreeMap<String, f64> {
    std::fs::read(dies.join("durations.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn save_durations(dies: &Path, d: &Defs, jobs: &[Job], res: &[Option<JobResult>]) {
    let mut m = load_durations(dies);
    for (j, r) in jobs.iter().zip(res) {
        if let Some(r) = r
            && !j.boot
            && r.seconds > 0.0
        {
            m.insert(format!("{}/{}", d.scenarios[j.scenario].name, j.build), r.seconds);
        }
    }
    // several runs may share the dies: each writes through its own temporary file, and a failure keeps the last
    // durations
    let path = dies.join("durations.json");
    if let Ok(text) = serde_json::to_vec_pretty(&m) {
        let _ = write_atomic(&path, &process_tmp(&path), &text);
    }
}
