// SPDX-License-Identifier: MPL-2.0

//! A metric's definition as code, and its proof at load: every falsifier breaks the rule and every witness satisfies
//! it, before anything is measured.

use std::collections::BTreeSet;

use crate::rule::{self, quote};
use crate::{PROBLEM_SEP, probes, show};

/// A declared falsifier's or witness's value: an integer, or an integer expression over the parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CaseValue {
    Is(i64),
    Expr(&'static str),
}

/// A declared falsifier or witness.
pub(crate) struct CaseDef {
    pub(crate) name: &'static str,
    pub(crate) value: CaseValue,
    pub(crate) why: &'static str,
}

/// How a definition's number is obtained.
#[derive(Clone, Copy)]
pub(crate) enum Measure {
    /// Published by another instrument, supplied with `--value NAME=V`.
    Cli { published_by: &'static str },
    /// Measured in process over a corpus image.
    Probe(probes::Probe),
}

impl Measure {
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Measure::Cli { .. } => "cli",
            Measure::Probe(_) => "probe",
        }
    }
}

/// A metric definition as code.
#[derive(Clone, Copy)]
pub(crate) struct Def {
    pub(crate) name: &'static str,
    pub(crate) title: &'static str,
    /// An evidence tag first, then the section the rule comes from.
    pub(crate) basis: &'static str,
    pub(crate) unit: &'static str,
    pub(crate) measure: Measure,
    /// The rule in prose.
    pub(crate) rule: &'static str,
    /// The rule as a condition on `v` and the parameters ([`rule`]'s language).
    pub(crate) expr: &'static str,
    pub(crate) params: &'static [(&'static str, i64)],
    pub(crate) falsifiers: &'static [CaseDef],
    pub(crate) witnesses: &'static [CaseDef],
}

/// A declared falsifier or witness, its value worked out.
#[derive(Clone)]
pub(crate) struct Case {
    pub(crate) name: &'static str,
    pub(crate) value: i128,
    pub(crate) why: &'static str,
    kind: &'static str,
}

/// A metric that loaded: its definition, where it is defined, its compiled rule, its cases.
#[derive(Clone)]
pub(crate) struct Metric {
    pub(crate) def: Def,
    pub(crate) source: String,
    rule: rule::Cond,
    pub(crate) falsifiers: Vec<Case>,
    pub(crate) witnesses: Vec<Case>,
}

fn name_ok(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// Where a definition of `source` is reported from.
pub(crate) fn source_of(d: &Def, source: &str) -> String {
    format!("{source} ({})", d.name)
}

/// A definition's parameters as the rule reads them.
pub(crate) fn params(d: &Def) -> Vec<(&'static str, i128)> {
    d.params.iter().map(|(k, v)| (*k, i128::from(*v))).collect()
}

/// The checks of a definition before the proof: its name, its basis, its rule and its cases' values.
pub(crate) fn parse(d: &Def, source: &str) -> Result<Metric, String> {
    let src = source_of(d, source);
    if !name_ok(d.name) {
        return Err(format!(
            "{src}: name must be lower-case [a-z0-9._-], got {}",
            quote(d.name)
        ));
    }
    let basis = d.basis.trim();
    if !["[C]", "[D]", "[S]", "[U]", "[R]"].iter().any(|t| basis.starts_with(t)) {
        return Err(format!(
            "{src}: basis must start with an evidence tag [C]/[D]/[S]/[U]/[R] and cite the document section it comes \
             from, got {}",
            quote(d.basis)
        ));
    }
    if d.params.iter().any(|(k, _)| *k == "v") {
        return Err(format!("{src}: params: 'v' is reserved for the measurement"));
    }
    let names: BTreeSet<String> = d.params.iter().map(|(k, _)| (*k).to_owned()).collect();
    let mut with_v = names.clone();
    with_v.insert("v".to_owned());
    let tree = rule::condition(d.expr, &with_v).map_err(|e| format!("{src}: expr: {e}"))?;
    if !tree.mentions("v") {
        return Err(format!(
            "{src}: expr: the rule never mentions the measurement `v` — it is constant with respect to what was \
             measured (vacuous rule)"
        ));
    }
    let env = params(d);
    let cases = |list: &'static [CaseDef], kind: &'static str| -> Result<Vec<Case>, String> {
        let mut out = Vec::with_capacity(list.len());
        for (i, c) in list.iter().enumerate() {
            let place = format!("{src}: {kind} #{i}");
            if c.name.trim().is_empty() || c.why.trim().is_empty() {
                return Err(format!("{place}: name and why must be non-empty"));
            }
            let value = match c.value {
                CaseValue::Is(v) => i128::from(v),
                CaseValue::Expr(e) => rule::integer(e, &names)
                    .and_then(|t| t.eval(&env))
                    .map_err(|m| format!("{place}: {m}"))?,
            };
            out.push(Case {
                name: c.name,
                value,
                why: c.why,
                kind,
            });
        }
        Ok(out)
    };
    let falsifiers = cases(d.falsifiers, "falsifier")?;
    let witnesses = cases(d.witnesses, "witness")?;
    Ok(Metric {
        def: *d,
        source: src,
        rule: tree,
        falsifiers,
        witnesses,
    })
}

impl Metric {
    pub(crate) fn name(&self) -> &'static str {
        self.def.name
    }

    /// The rule at `v`, or why it cannot be evaluated.
    pub(crate) fn evaluate(&self, v: i128) -> Result<bool, String> {
        let mut env = vec![("v", v)];
        env.extend(params(&self.def));
        self.rule
            .eval(&env)
            .map_err(|e| format!("{}: the rule cannot be evaluated: {e}", self.source))
    }
}

/// The proof: the rule can fail and can pass; every problem, before anything is measured.
pub(crate) fn prove(m: &Metric) -> Vec<String> {
    let mut problems = Vec::new();
    if m.falsifiers.is_empty() {
        problems.push(
            "no falsifier declared — an undeclared falsifier is an unproven one; name a value that MUST make this rule \
             fail"
                .to_owned(),
        );
    }
    if m.witnesses.is_empty() {
        problems.push(
            "no witness declared — PASS is not shown to be reachable; name a value that MUST make this rule pass"
                .to_owned(),
        );
    }
    for c in m.falsifiers.iter().chain(&m.witnesses) {
        let holds = match m.evaluate(c.value) {
            Ok(b) => b,
            Err(e) => {
                problems.push(format!("{} {}: {e}", c.kind, quote(c.name)));
                continue;
            }
        };
        if c.kind == "falsifier" && holds {
            problems.push(format!(
                "falsifier {} (v = {}) does NOT falsify the rule {} — the rule cannot fail (vacuous rule)",
                quote(c.name),
                show(c.value),
                quote(m.def.expr)
            ));
        }
        if c.kind == "witness" && !holds {
            problems.push(format!(
                "witness {} (v = {}) does NOT satisfy the rule {} — the rule cannot pass (unsatisfiable rule)",
                quote(c.name),
                show(c.value),
                quote(m.def.expr)
            ));
        }
    }
    problems
}

/// Parse and prove: a metric, or its defects joined by [`PROBLEM_SEP`].
pub(crate) fn load(d: &Def, source: &str) -> Result<Metric, String> {
    let m = parse(d, source)?;
    let problems = prove(&m);
    if problems.is_empty() {
        Ok(m)
    } else {
        Err(format!("{}: {}", m.source, problems.join(PROBLEM_SEP)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DEFS_SOURCE, NEGATIVE_SOURCE, defs, negative};

    #[test]
    fn the_shipped_definitions_prove_and_the_fixtures_are_refused() {
        for d in defs::ALL {
            if let Err(e) = load(d, DEFS_SOURCE) {
                panic!("{}: {e}", d.name);
            }
        }
        for d in negative::ALL {
            assert!(load(d, NEGATIVE_SOURCE).is_err(), "{} loaded", d.name);
        }
    }

    #[test]
    fn the_historic_guard_is_refused_by_its_own_falsifier() {
        let d = negative::ALL
            .iter()
            .find(|d| d.name == "negative-timer-k-nonzero-guard")
            .unwrap();
        let Err(e) = load(d, NEGATIVE_SOURCE) else {
            panic!("the guard loaded");
        };
        assert!(e.contains("does NOT falsify the rule 'v != 0'"), "{e}");
    }
}
