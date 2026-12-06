// SPDX-License-Identifier: MPL-2.0

//! The self-test (hermetic): every shipped definition loads and proves, its mutants are refused, and the full path
//! judges its falsifiers, its witnesses and no measurement at all; the negative fixtures are refused.

use std::collections::BTreeMap;
use std::path::Path;

use ngfxe_testkit::report::Report;

use crate::cli::def_entries;
use crate::judge::{RunOpts, Verdict, judge, measure, run, run_one};
use crate::metric::{CaseDef, CaseValue, Def, Measure, load, parse, prove};
use crate::rule::quote;
use crate::{DEFS_SOURCE, NEGATIVE_SOURCE, SELF_TEST_SOURCE, defs, negative, probes};

/// The six mutations of a shipped metric, each of which must be refused.
const MUTANTS: [(&str, &str); 6] = [
    ("rule-always-true", "the rule is made unfalsifiable (`v == v`)"),
    ("rule-always-false", "the rule is made unsatisfiable (`v != v`)"),
    ("rule-ignores-v", "the rule stops mentioning the measurement"),
    ("no-falsifier", "the falsifiers are deleted"),
    ("no-witness", "the witnesses are deleted"),
    ("rule-not-bool", "the rule is a number, not a condition"),
];

fn mutate(d: &Def, mutant: &str) -> Def {
    match mutant {
        "rule-always-true" => Def { expr: "v == v", ..*d },
        "rule-always-false" => Def { expr: "v != v", ..*d },
        "rule-ignores-v" => Def { expr: "1 < 2", ..*d },
        "no-falsifier" => Def { falsifiers: &[], ..*d },
        "no-witness" => Def { witnesses: &[], ..*d },
        _ => Def { expr: "v - v", ..*d },
    }
}

/// How the self-test hands a value to `--value`.
fn cli_text(v: i128) -> String {
    if v >= 0 { format!("0x{v:X}") } else { v.to_string() }
}

/// A metric whose probe cannot measure — its image is in no corpus, or there is no corpus: `NO VERDICT`, not `FAIL`.
const UNMEASURABLE: Def = Def {
    name: "selftest-unmeasurable-probe",
    title: "a probe over an image the corpus does not hold",
    basis: "[C] self-test fixture",
    unit: "",
    measure: Measure::Probe(probes::Probe {
        what: "a probe over an image the corpus does not hold",
        input: "selftest/no-such-image.bin",
        run: |_| Ok(1),
    }),
    rule: "any non-zero value",
    expr: "v != 0",
    params: &[],
    falsifiers: &[CaseDef {
        name: "zero",
        value: CaseValue::Is(0),
        why: "the degenerate answer",
    }],
    witnesses: &[CaseDef {
        name: "some value",
        value: CaseValue::Is(7),
        why: "an ordinary measurement",
    }],
};

struct Checks {
    run: usize,
    failures: Vec<String>,
}

impl Checks {
    fn check(&mut self, label: impl Into<String>, ok: bool, detail: impl Into<String>) {
        self.run += 1;
        if !ok {
            let d = detail.into();
            let l = label.into();
            self.failures.push(if d.is_empty() { l } else { format!("{l}: {d}") });
        }
    }
}

/// The last `n` characters of `s`.
fn tail(s: &str, n: usize) -> String {
    let t = s.trim();
    let k = t.chars().count().saturating_sub(n);
    t.chars().skip(k).collect()
}

/// One shipped definition through the checks: it loads and proves, its six mutants are refused, it is `NO VERDICT`
/// without a measurement, each falsifier `FAIL`s and each witness `PASS`es through the full path.
fn check_definition(d: &Def, root: &Path, c: &mut Checks) {
    let none = BTreeMap::new();
    let name = d.name;
    let m = match load(d, DEFS_SOURCE) {
        Ok(m) => {
            c.check(format!("{name}: loads and proves"), true, "");
            m
        }
        Err(e) => {
            c.check(format!("{name}: loads and proves"), false, e);
            return;
        }
    };
    for (mutant, what) in MUTANTS {
        let refused = parse(&mutate(d, mutant), DEFS_SOURCE).map_or(true, |m2| !prove(&m2).is_empty());
        c.check(
            format!("{name}: rejects mutant {mutant} ({what})"),
            refused,
            if refused {
                ""
            } else {
                "loader accepted a vacuous metric"
            },
        );
    }
    let blind = Def {
        measure: Measure::Cli { published_by: "" },
        ..*d
    };
    match parse(&blind, DEFS_SOURCE) {
        Ok(bm) => {
            let res = judge(&bm, measure(&bm, &none, root));
            c.check(
                format!("{name}: no measurement -> NO VERDICT"),
                res.verdict == Verdict::Unmeasured,
                res.verdict.label(),
            );
            let (code, text) = run_one(&bm, &none, root);
            c.check(
                format!("{name}: no measurement -> exit 2"),
                code == 2,
                format!("exit {code}"),
            );
            c.check(
                format!("{name}: no measurement never prints PASS"),
                !text.contains("PASS"),
                text.trim().chars().take(160).collect::<String>(),
            );
            c.check(
                format!("{name}: no measurement ends in NO VERDICT"),
                text.trim_end().ends_with("VERDICT: NO VERDICT (exit 2)"),
                tail(&text, 80),
            );
        }
        Err(e) => c.check(format!("{name}: no measurement -> NO VERDICT"), false, e),
    }
    for f in &m.falsifiers {
        let ov = BTreeMap::from([(m.name().to_owned(), cli_text(f.value))]);
        let (code, text) = run_one(&m, &ov, root);
        c.check(
            format!("{name}: falsifier {} -> FAIL", quote(f.name)),
            code == 1,
            format!("exit {code}: {}", tail(&text, 120)),
        );
        c.check(
            format!("{name}: falsifier {} never prints PASS", quote(f.name)),
            !text.contains("VERDICT: PASS"),
            "",
        );
    }
    for w in &m.witnesses {
        let ov = BTreeMap::from([(m.name().to_owned(), cli_text(w.value))]);
        let (code, text) = run_one(&m, &ov, root);
        c.check(
            format!("{name}: witness {} -> PASS", quote(w.name)),
            code == 0,
            format!("exit {code}: {}", tail(&text, 120)),
        );
    }
}

/// The negative fixtures (each refused with exit 3), the empty run and the unmeasurable probe (both `NO VERDICT`).
fn check_edges(root: &Path, c: &mut Checks) {
    let none = BTreeMap::new();
    // the negative fixtures: each refused with exit 3
    c.check(
        "negative fixtures exist",
        negative::ALL.len() >= 3,
        format!("found {}", negative::ALL.len()),
    );
    for d in negative::ALL {
        let (code, text, _) = run(
            def_entries(std::slice::from_ref(d), NEGATIVE_SOURCE),
            &none,
            &RunOpts::default(),
            root,
        );
        c.check(
            format!("negative {}: exit 3", d.name),
            code == 3,
            format!("exit {code}"),
        );
        c.check(
            format!("negative {}: never prints PASS", d.name),
            !text.contains("VERDICT: PASS"),
            "",
        );
    }
    // an empty selection is NO VERDICT, not PASS
    let (code, text, _) = run(Vec::new(), &none, &RunOpts::default(), root);
    c.check("empty run -> exit 2", code == 2, format!("exit {code}"));
    c.check(
        "empty run never prints PASS",
        !text.contains("PASS"),
        text.trim().chars().take(160).collect::<String>(),
    );
    // a probe that cannot measure is NO VERDICT, not FAIL
    match load(&UNMEASURABLE, SELF_TEST_SOURCE) {
        Ok(m) => {
            let (code, text) = run_one(&m, &none, root);
            c.check("unmeasurable probe -> exit 2", code == 2, format!("exit {code}"));
            c.check("unmeasurable probe never prints PASS", !text.contains("PASS"), "");
        }
        Err(e) => c.check("unmeasurable probe -> exit 2", false, e),
    }
}

/// The self-test: every shipped metric loads and proves, its six mutants are refused, it is `NO VERDICT` without a
/// measurement (and never prints `PASS` then), each falsifier `FAIL`s and each witness `PASS`es through the full
/// path; every negative fixture exits 3; an empty run and an unmeasurable probe are `NO VERDICT`. Hermetic: it never
/// depends on whether this machine can take the shipped measurements.
pub(crate) fn self_test(root: &Path) -> Report {
    let mut r = Report::new("metrics --self-test");
    let mut c = Checks {
        run: 0,
        failures: Vec::new(),
    };
    c.check(
        "at-least-three-worked-examples",
        defs::ALL.len() >= 3,
        format!("found {}", defs::ALL.len()),
    );
    for d in defs::ALL {
        check_definition(d, root, &mut c);
    }
    check_edges(root, &mut c);
    r.note(format!(
        "self-test: {}/{} checks passed, {} failed",
        c.run - c.failures.len(),
        c.run,
        c.failures.len()
    ));
    for f in c.failures {
        r.fail(f);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PROBLEM_SEP;

    #[test]
    fn each_mutant_is_refused_for_its_own_reason() {
        let d = defs::ALL.iter().find(|d| d.name == "mmio-block-count-0408").unwrap();
        let why = |mutant: &str| match parse(&mutate(d, mutant), DEFS_SOURCE) {
            Err(e) => e,
            Ok(m) => prove(&m).join(PROBLEM_SEP),
        };
        assert!(why("rule-always-true").contains("does NOT falsify"));
        assert!(why("rule-always-false").contains("does NOT satisfy"));
        assert!(why("rule-ignores-v").contains("never mentions the measurement"));
        assert!(why("no-falsifier").contains("no falsifier declared"));
        assert!(why("no-witness").contains("no witness declared"));
        assert!(why("rule-not-bool").contains("is a number, not a condition"));
    }
}
