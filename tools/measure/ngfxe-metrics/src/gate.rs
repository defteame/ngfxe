// SPDX-License-Identifier: MPL-2.0

//! The default tier's measured run: the probe metrics over the corpus, and the falsifiers' wrong answers re-measured
//! on the same image.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::report::Report;

use crate::cli::def_entries;
use crate::judge::{RunOpts, Verdict, run};
use crate::metric::Measure;
use crate::{DEFS_SOURCE, defs, probes, show};

/// The `default` tier's step: every definition measured in process ([`probes`]) over the corpus must `PASS`; the
/// falsifiers' measured wrong answers must reproduce on the same image; a `cli` metric is listed with its publisher,
/// not measured. No corpus: a loud skip (a failure under `NGFXE_REQUIRE_CORPUS`). The run's record goes to
/// `target/validate/metrics.json`.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    let mut r = Report::new("metrics");
    let Some(corpus) = probes::corpus_root(root)? else {
        let why = "no corpus (NGFXE_CORPUS, or the sibling ngfxe-corpus): the probe metrics were not measured";
        if probes::require_corpus() {
            r.fail(format!("{why}, and NGFXE_REQUIRE_CORPUS is set"));
            return Ok(r);
        }
        return Ok(Report::skip("metrics", why));
    };
    let mut entries = Vec::new();
    for d in defs::ALL {
        match d.measure {
            Measure::Probe(_) => entries.extend(def_entries(std::slice::from_ref(d), DEFS_SOURCE)),
            Measure::Cli { published_by } => {
                r.note(format!("{}: not measured here — published by {published_by}", d.name));
            }
        }
    }
    let o = RunOpts {
        json: true,
        ..RunOpts::default()
    };
    let (code, text, outcomes) = run(entries, &BTreeMap::new(), &o, root);
    // the gate's own folder of logs and records, in the checkout whatever the target directory is
    let log = root.join("target").join("validate");
    let _ = std::fs::create_dir_all(&log);
    let _ = std::fs::write(log.join("metrics.json"), &text);
    for o in &outcomes {
        let value = o
            .measurement
            .as_ref()
            .and_then(|m| m.value)
            .map_or_else(|| "(not measured)".to_owned(), show);
        if o.verdict == Verdict::Pass {
            r.note(format!("{} = {value}: PASS", o.name));
        } else {
            let why = o
                .measurement
                .as_ref()
                .filter(|m| m.value.is_none())
                .map_or_else(|| o.problem.clone(), |m| m.reason.clone());
            r.fail(format!("{} = {value}: {} {why}", o.name, o.verdict.label()));
        }
    }
    if code != 0 && r.failures.is_empty() {
        r.fail(format!("the run ended in exit {code}"));
    }
    for (what, ok) in probes::falsifier_provenance(&corpus) {
        if ok {
            r.note(format!("falsifier reproduced: {what}"));
        } else {
            r.fail(format!("falsifier not reproduced: {what}"));
        }
    }
    Ok(r)
}
