// SPDX-License-Identifier: MPL-2.0

//! A metric's measurement taken and judged, and a run: its verdicts, its report and its record.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use crate::metric::{Case, Measure, Metric, params};
use crate::rule::{self, quote};
use crate::{PROBLEM_SEP, probes, show};

/// The version of a run's record (`--json`, `target/validate/metrics.json`).
const RECORD_SCHEMA: i64 = 1;

/// A verdict; the derived order is worst first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verdict {
    Vacuous,
    Unmeasured,
    Fail,
    Pass,
}

impl Verdict {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Verdict::Vacuous => "VACUOUS",
            Verdict::Unmeasured => "NO VERDICT",
            Verdict::Fail => "FAIL",
            Verdict::Pass => "PASS",
        }
    }

    pub(crate) fn exit(self) -> u8 {
        match self {
            Verdict::Vacuous => 3,
            Verdict::Unmeasured => 2,
            Verdict::Fail => 1,
            Verdict::Pass => 0,
        }
    }
}

/// A value in the record: a JSON number, or its decimal text beyond 64 bits.
fn json_value(v: i128) -> serde_json::Value {
    i64::try_from(v).map_or_else(|_| serde_json::json!(v.to_string()), |i| serde_json::json!(i))
}

/// A measurement, or why there is none.
#[derive(Clone, Default)]
pub(crate) struct Measurement {
    pub(crate) value: Option<i128>,
    how: String,
    pub(crate) reason: String,
}

impl Measurement {
    fn none(how: impl Into<String>, reason: impl Into<String>) -> Self {
        Measurement {
            value: None,
            how: how.into(),
            reason: reason.into(),
        }
    }
}

/// Takes the metric's measurement: a `--value`, else its kind's.
pub(crate) fn measure(m: &Metric, overrides: &BTreeMap<String, String>, root: &Path) -> Measurement {
    if let Some(raw) = overrides.get(m.name()) {
        return match rule::parse_int(raw) {
            Ok(v) => Measurement {
                value: Some(v),
                how: "--value (supplied on the command line)".to_owned(),
                reason: String::new(),
            },
            Err(e) => Measurement::none("--value", format!("cannot read {} as an integer: {e}", quote(raw))),
        };
    }
    match m.def.measure {
        Measure::Cli { published_by } => {
            let mut reason = "no --value supplied for a cli-published metric".to_owned();
            if !published_by.is_empty() {
                let _ = write!(reason, "; it is published by: {published_by}");
            }
            Measurement::none("cli", reason)
        }
        Measure::Probe(p) => match probes::measure(&p, root) {
            Ok((value, how)) => Measurement {
                value: Some(value),
                how,
                reason: String::new(),
            },
            Err((how, reason)) => Measurement::none(how, reason),
        },
    }
}

/// One line of a run: a metric (or a load failure, or a selection or `--value` that went nowhere) and its verdict.
pub(crate) struct Outcome {
    source: String,
    pub(crate) name: String,
    pub(crate) verdict: Verdict,
    metric: Option<Metric>,
    pub(crate) measurement: Option<Measurement>,
    pub(crate) problem: String,
}

/// The verdict: without a measurement, never `PASS`.
pub(crate) fn judge(m: &Metric, meas: Measurement) -> Outcome {
    let (verdict, problem) = match meas.value {
        None => (Verdict::Unmeasured, String::new()),
        Some(v) => match m.evaluate(v) {
            Ok(true) => (Verdict::Pass, String::new()),
            Ok(false) => (Verdict::Fail, String::new()),
            Err(e) => (Verdict::Vacuous, e),
        },
    };
    Outcome {
        source: m.source.clone(),
        name: m.name().to_owned(),
        verdict,
        metric: Some(m.clone()),
        measurement: Some(meas),
        problem,
    }
}

fn case_summary(cases: &[Case]) -> String {
    if cases.is_empty() {
        return "(none)".to_owned();
    }
    cases
        .iter()
        .map(|c| format!("{} -> {}", show(c.value), c.name))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// The report's text of `results`.
fn render(results: &[Outcome], verbose: bool, out: &mut String) {
    for r in results {
        let Some(m) = &r.metric else {
            let _ = write!(
                out,
                "\n{}  [{}]\n    source     {}\n",
                r.name,
                Verdict::Vacuous.label(),
                r.source
            );
            if r.verdict == Verdict::Vacuous {
                for line in r.problem.split(PROBLEM_SEP) {
                    let _ = writeln!(out, "    defect     {line}");
                }
            } else if let Some(meas) = &r.measurement {
                let _ = writeln!(out, "    reason     {}", meas.reason);
            }
            continue;
        };
        let d = &m.def;
        let meas = r.measurement.as_ref();
        let taken = meas.and_then(|x| x.value);
        let value_s = taken.map_or_else(|| "(not measured)".to_owned(), show);
        let unit = if !d.unit.is_empty() && taken.is_some() {
            format!(" {}", d.unit)
        } else {
            String::new()
        };
        let _ = writeln!(out, "\n{}  [{}]", m.name(), r.verdict.label());
        let _ = writeln!(out, "    title      {}", d.title);
        let _ = writeln!(out, "    value      {value_s}{unit}");
        if let Some(x) = meas
            && x.value.is_none()
        {
            let _ = writeln!(out, "    reason     {}", x.reason);
        }
        let _ = writeln!(out, "    rule       {}", d.rule);
        // a hand-supplied number is always marked as such, even under --quiet
        if !verbose
            && let Some(x) = meas
            && x.value.is_some()
            && x.how.starts_with("--value")
        {
            let _ = writeln!(out, "    measured   {}", x.how);
        }
        if verbose {
            let _ = writeln!(out, "    expr       {}", d.expr);
            if !d.params.is_empty() {
                let ps: Vec<String> = params(d).iter().map(|(k, v)| format!("{k}={}", show(*v))).collect();
                let _ = writeln!(out, "    params     {}", ps.join(", "));
            }
            let _ = writeln!(out, "    falsifier  {}", case_summary(&m.falsifiers));
            let _ = writeln!(out, "    witness    {}", case_summary(&m.witnesses));
            if let Some(x) = meas {
                let _ = writeln!(out, "    measured   {}", x.how);
            }
            let _ = writeln!(out, "    source     {}", m.source);
        }
        let _ = writeln!(out, "    basis      {}", d.basis.trim());
        if !r.problem.is_empty() {
            let _ = writeln!(out, "    defect     {}", r.problem);
        }
    }
}

/// The worst verdict; nothing at all is `NO VERDICT`.
fn overall(results: &[Outcome]) -> Verdict {
    results.iter().map(|r| r.verdict).min().unwrap_or(Verdict::Unmeasured)
}

fn counts_line(results: &[Outcome]) -> String {
    let n = |v: Verdict| results.iter().filter(|r| r.verdict == v).count();
    format!(
        "{} metric(s) — pass {}, fail {}, no-verdict {}, vacuous {}",
        results.len(),
        n(Verdict::Pass),
        n(Verdict::Fail),
        n(Verdict::Unmeasured),
        n(Verdict::Vacuous)
    )
}

fn as_json(results: &[Outcome], verdict: Verdict) -> serde_json::Value {
    let cases = |cs: &[Case]| -> Vec<serde_json::Value> {
        cs.iter()
            .map(|c| serde_json::json!({"name": c.name, "value": json_value(c.value), "why": c.why}))
            .collect()
    };
    let metrics: Vec<serde_json::Value> = results
        .iter()
        .map(|r| {
            let d = r.metric.as_ref().map(|m| &m.def);
            let meas = r.measurement.as_ref();
            serde_json::json!({
                "name": r.name,
                "source": r.source,
                "verdict": r.verdict.label(),
                "value": meas.and_then(|x| x.value).map(json_value),
                "unit": d.map_or("", |d| d.unit),
                "rule": d.map_or("", |d| d.rule),
                "expr": d.map_or("", |d| d.expr),
                "params": d.map(|d| params(d).into_iter().map(|(k, v)| (k.to_owned(), json_value(v))).collect::<serde_json::Map<_, _>>()).unwrap_or_default(),
                "basis": d.map_or("", |d| d.basis.trim()),
                "how": meas.map_or("", |x| x.how.as_str()),
                "reason": meas.filter(|x| x.value.is_none()).map_or("", |x| x.reason.as_str()),
                "falsifiers": r.metric.as_ref().map(|m| cases(&m.falsifiers)).unwrap_or_default(),
                "witnesses": r.metric.as_ref().map(|m| cases(&m.witnesses)).unwrap_or_default(),
                "defect": r.problem,
            })
        })
        .collect();
    serde_json::json!({
        "schema": RECORD_SCHEMA,
        "verdict": verdict.label(),
        "exit": verdict.exit(),
        "metrics": metrics,
    })
}

/// A metric to run: loaded, or refused at load.
pub(crate) enum Entry {
    Loaded(Box<Metric>),
    Broken {
        source: String,
        stem: String,
        problem: String,
    },
}

/// Options of one run.
#[derive(Default)]
pub(crate) struct RunOpts {
    pub(crate) select: Vec<String>,
    pub(crate) check_only: bool,
    pub(crate) verbose: bool,
    pub(crate) json: bool,
}

/// A run: load, prove, measure and judge; the exit code and the text. Also returns the outcomes (for the gate).
pub(crate) fn run(
    entries: Vec<Entry>,
    overrides: &BTreeMap<String, String>,
    o: &RunOpts,
    root: &Path,
) -> (u8, String, Vec<Outcome>) {
    let mut results: Vec<Outcome> = Vec::new();
    for e in entries {
        match e {
            Entry::Broken { source, stem, problem } => results.push(Outcome {
                source,
                name: stem,
                verdict: Verdict::Vacuous,
                metric: None,
                measurement: None,
                problem,
            }),
            Entry::Loaded(m) => {
                if !o.select.is_empty() && !o.select.iter().any(|s| s == m.name()) {
                    continue;
                }
                results.push(Outcome {
                    source: m.source.clone(),
                    name: m.name().to_owned(),
                    verdict: Verdict::Pass,
                    metric: Some(*m),
                    measurement: None,
                    problem: String::new(),
                });
            }
        }
    }
    if !o.select.is_empty() {
        let known: BTreeSet<String> = results.iter().map(|r| r.name.clone()).collect();
        for want in &o.select {
            if !known.contains(want) {
                results.push(Outcome {
                    source: "(selection)".to_owned(),
                    name: want.clone(),
                    verdict: Verdict::Unmeasured,
                    metric: None,
                    measurement: Some(Measurement::none("", "no metric with this name was found")),
                    problem: String::new(),
                });
            }
        }
    }
    // a --value naming nothing is a published measurement that went nowhere: reported loudly
    let loaded: BTreeSet<String> = results
        .iter()
        .filter(|r| r.metric.is_some())
        .map(|r| r.name.clone())
        .collect();
    for key in overrides.keys() {
        if !loaded.contains(key) {
            let sel = if loaded.is_empty() {
                "none".to_owned()
            } else {
                loaded.iter().cloned().collect::<Vec<_>>().join(", ")
            };
            results.push(Outcome {
                source: "(command line)".to_owned(),
                name: key.clone(),
                verdict: Verdict::Vacuous,
                metric: None,
                measurement: None,
                problem: format!("--value {key}=... names no selected metric (selected: {sel})"),
            });
        }
    }
    let mut out = String::new();
    if o.check_only {
        let bad: Vec<&Outcome> = results.iter().filter(|r| r.verdict == Verdict::Vacuous).collect();
        if o.verbose {
            render(&results, true, &mut out);
        } else {
            for r in &results {
                if r.verdict == Verdict::Vacuous {
                    render(std::slice::from_ref(r), false, &mut out);
                }
            }
        }
        let _ = write!(out, "\n{} metric(s) loaded — vacuous {}\n", results.len(), bad.len());
        if !bad.is_empty() {
            out.push_str("VERDICT: VACUOUS (exit 3)\n");
            return (3, out, results);
        }
        out.push_str("RULES-OK: every rule is provably falsifiable and provably satisfiable.\n");
        // no measurement was taken, so the token that means one was never appears here
        out.push_str("NO MEASUREMENT TAKEN (--check-only) — a lint of the rules, not a verdict.\n");
        return (0, out, results);
    }
    for r in &mut results {
        if let Some(m) = &r.metric {
            let judged = judge(m, measure(m, overrides, root));
            r.verdict = judged.verdict;
            r.problem = judged.problem;
            r.measurement = judged.measurement;
        }
    }
    let verdict = overall(&results);
    if o.json {
        let text = serde_json::to_string_pretty(&as_json(&results, verdict)).unwrap_or_default();
        return (verdict.exit(), format!("{text}\n"), results);
    }
    render(&results, o.verbose, &mut out);
    let _ = write!(out, "\n{}\n", counts_line(&results));
    if results.is_empty() {
        out.push_str("no metric was selected, so nothing was measured\n");
    }
    let _ = writeln!(out, "VERDICT: {} (exit {})", verdict.label(), verdict.exit());
    (verdict.exit(), out, results)
}

/// One loaded metric through the full path.
pub(crate) fn run_one(m: &Metric, overrides: &BTreeMap<String, String>, root: &Path) -> (u8, String) {
    let result = judge(m, measure(m, overrides, root));
    let results = [result];
    let mut out = String::new();
    render(&results, false, &mut out);
    let _ = write!(out, "\n{}\n", counts_line(&results));
    let verdict = overall(&results);
    let _ = writeln!(out, "VERDICT: {} (exit {})", verdict.label(), verdict.exit());
    (verdict.exit(), out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::def_entries;
    use crate::metric::{Def, load};
    use crate::{DEFS_SOURCE, defs};

    /// A shipped definition whose number another instrument publishes: no run of it reads the corpus.
    fn published(name: &str) -> Metric {
        let d = defs::ALL.iter().find(|d| d.name == name).unwrap();
        let blind = Def {
            measure: Measure::Cli {
                published_by: "another instrument",
            },
            ..*d
        };
        load(&blind, DEFS_SOURCE).unwrap()
    }

    #[test]
    fn verdicts_and_their_text() {
        let root = ngfxe_testkit::corpus::repo_root();
        let m = published("mmio-block-count-0408");
        let value = |v: &str| BTreeMap::from([(m.name().to_owned(), v.to_owned())]);
        let (code, text) = run_one(&m, &value("1"), &root);
        assert_eq!(code, 1, "{text}");
        assert!(
            text.contains("mmio-block-count-0408  [FAIL]") && text.contains("measured   --value"),
            "{text}"
        );
        let (code, text) = run_one(&m, &value("0x16"), &root);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("value      22 (0x16) blocks"), "{text}");
        let (code, text) = run_one(&m, &BTreeMap::new(), &root);
        assert_eq!(code, 2, "{text}");
        assert!(
            !text.contains("PASS") && text.contains("it is published by: another instrument"),
            "{text}"
        );
        let (code, text) = run_one(&m, &value("x"), &root);
        assert_eq!(code, 2);
        assert!(text.contains("cannot read 'x' as an integer"), "{text}");
    }

    #[test]
    fn a_published_number_goes_somewhere_or_is_vacuous() {
        let root = ngfxe_testkit::corpus::repo_root();
        let ov = BTreeMap::from([("no-such-metric".to_owned(), "1".to_owned())]);
        let (code, text, _) = run(
            vec![Entry::Loaded(Box::new(published("mmio-block-count-0408")))],
            &ov,
            &RunOpts {
                select: vec!["mmio-block-count-0408".to_owned()],
                ..RunOpts::default()
            },
            &root,
        );
        assert_eq!(code, 3, "{text}");
        assert!(text.contains("names no selected metric"), "{text}");
        let (code, text, _) = run(
            def_entries(defs::ALL, DEFS_SOURCE),
            &BTreeMap::new(),
            &RunOpts {
                check_only: true,
                ..RunOpts::default()
            },
            &root,
        );
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("RULES-OK") && !text.contains("PASS"), "{text}");
    }
}
