// SPDX-License-Identifier: MPL-2.0

//! `ngfxe scenario record` after setup ([`record_mode`]): the runs without expectations, twice unless `--once`, the
//! runs whose recording differs from the golden once more against it, then the review page and the proposal
//! ([`crate::review`]).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ngfxe_host::console::Console;
use ngfxe_host::exit;

use crate::job::{Context, Job, JobResult};
use crate::pool::{load_durations, run_pool};
use crate::report::Rules;
use crate::setup::Setup;
use crate::{complain, prune, review, say};

/// `record`: the runs without expectations (twice unless `once`), the frames, the page, the proposal.
#[inline(never)]
pub(crate) fn record_mode(
    s: &Setup,
    rules: &Rules,
    once: bool,
    out: Option<PathBuf>,
    keep: bool,
    con: &mut Console,
) -> u8 {
    let out = out.unwrap_or_else(|| {
        std::env::temp_dir()
            .join("ngfxe-scenarios")
            .join(format!("record-{}", s.run_stamp))
    });
    let out = std::path::absolute(&out).unwrap_or(out);
    if ngfxe_host::files::inside_git_tree(&out) {
        let e = format!("refusing to write {}: it is inside a git work tree", out.display());
        return complain(con, &e, exit::USAGE);
    }
    if let Err(e) = std::fs::create_dir_all(&out) {
        return complain(con, &format!("{}: {e}", out.display()), exit::FAILURE);
    }
    let cx = Context {
        defs: &s.d,
        rules,
        exe: &s.exe,
        device_content: s.content.as_deref(),
        midlets: s.midlets.as_deref(),
    };
    let durations = load_durations(&s.dies_root);
    let pool_from = |jobs: &[Job], starts: &BTreeMap<usize, String>, con: &mut Console| {
        run_pool(&cx, jobs, starts, &s.all_starts, &s.dies, &durations, s.jobs_n, con).0
    };
    let pool = |jobs: &[Job], con: &mut Console| pool_from(jobs, &s.starts, con);
    let keyed = |v: Vec<Option<JobResult>>| -> BTreeMap<usize, JobResult> {
        v.into_iter()
            .enumerate()
            .filter_map(|(i, r)| r.map(|r| (i, r)))
            .collect()
    };
    let first = keyed(pool(&s.todo, con));
    let second = (!once).then(|| {
        let again: Vec<Job> = s
            .todo
            .iter()
            .map(|j| {
                let mut w = j.work.clone().into_os_string();
                w.push("-b");
                Job {
                    work: PathBuf::from(w),
                    ..j.clone()
                }
            })
            .collect();
        keyed(pool(&again, con))
    });
    // the runs whose recording differs from the golden, once more against it (why: `review`)
    let tier = (!once).then(|| {
        let idx = review::to_check(&s.todo, &first);
        let again: Vec<Job> = idx
            .iter()
            .map(|&i| {
                let j = &s.todo[i];
                let mut w = j.work.clone().into_os_string();
                w.push("-t");
                Job {
                    work: PathBuf::from(w),
                    record: false,
                    ..j.clone()
                }
            })
            .collect();
        // each run's start is its job's, under its place in this pool
        let starts: BTreeMap<usize, String> = idx
            .iter()
            .enumerate()
            .filter_map(|(k, i)| s.starts.get(i).map(|st| (k, st.clone())))
            .collect();
        if !again.is_empty() {
            say(
                con,
                &format!(
                    "tier     {} run(s) differ from the golden: each once more against it",
                    again.len()
                ),
            );
        }
        let res = pool_from(&again, &starts, con);
        idx.into_iter()
            .zip(res)
            .filter_map(|(i, r)| r.map(|r| (i, r)))
            .collect::<BTreeMap<usize, JobResult>>()
    });
    let mut lines = Vec::new();
    let (rows, proposal) = review::collect(
        &review::Recording {
            defs: &s.d,
            jobs: &s.todo,
            first: &first,
            second: second.as_ref(),
            tier: tier.as_ref(),
            out: &out,
            golden: &s.g,
            dies: &s.die_sha,
            behaviour: &s.behaviour,
            keep,
        },
        &mut |l| lines.push(l.to_owned()),
    );
    for l in &lines {
        say(con, l);
    }
    if let Err(e) = std::fs::write(out.join("proposal.json"), proposal.render()) {
        return complain(con, &e.to_string(), exit::FAILURE);
    }
    let page = match review::write_review(&out, &rows, &s.g) {
        Ok(p) => p,
        Err(e) => return complain(con, &e, exit::FAILURE),
    };
    prune(&s.work);
    say(con, "");
    let met: usize = rows.iter().map(|r| r.met.len()).sum();
    if met > 0 {
        say(
            con,
            &format!(
                "note     {met} recorded hash(es) differ from a golden the tier still meets (green on the page): the \
                 recording took a screen before the one the tier waits for -- accepting moves those goldens without \
                 need"
            ),
        );
    }
    say(con, &format!("review   {}", page.display()));
    say(con, &format!("accept   ngfxe scenario accept {}", out.display()));
    if rows.iter().all(|r| r.ok && r.unstable.is_empty()) {
        exit::OK
    } else {
        exit::FAILURE
    }
}
