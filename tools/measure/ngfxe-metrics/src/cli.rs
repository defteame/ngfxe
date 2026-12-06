// SPDX-License-Identifier: MPL-2.0

//! The command line: the flags read, the shipped metrics loaded and run, the self-test and the gate started.

use std::collections::BTreeMap;
use std::path::Path;

use crate::gate::gate;
use crate::judge::{Entry, RunOpts, run};
use crate::metric::{Def, load, source_of};
use crate::self_test::self_test;
use crate::{DEFS_SOURCE, defs};

/// The definitions of `source`, each loaded and proved, or refused with its defects.
pub(crate) fn def_entries(defs: &[Def], source: &str) -> Vec<Entry> {
    defs.iter()
        .map(|d| match load(d, source) {
            Ok(m) => Entry::Loaded(Box::new(m)),
            Err(problem) => Entry::Broken {
                source: source_of(d, source),
                stem: d.name.to_owned(),
                problem,
            },
        })
        .collect()
}

pub(crate) const USAGE: &str = "\
usage: cargo xtask metrics [--metric NAME]... [--value NAME=V | V]... [--check-only] [--list] [--json] [--quiet]
                           [--self-test] [--verbose-self-test] [--gate]

  ngfxe's metrics are code (tools/measure/ngfxe-metrics/src/defs.rs).
  --gate runs the default tier's step: the metrics measured in process over the corpus, and the falsifiers' wrong
  answers re-measured on the same image (its record in target/validate/metrics.json).
  exit codes: 0 PASS, 1 FAIL, 2 NO VERDICT, 3 vacuous or malformed (and 2 for a usage error)";

/// The flags of `rest`, and what they ask for: the run's exit code, or a usage error.
pub(crate) fn cli(root: &Path, rest: &[String]) -> Result<u8, String> {
    let mut select: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    let (mut check_only, mut list, mut json, mut quiet, mut selftest, mut verbose_selftest, mut gate_only) =
        (false, false, false, false, false, false, false);
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--metric" => select.push(it.next().ok_or("--metric needs a name")?.clone()),
            "--value" => values.push(it.next().ok_or("--value needs NAME=VALUE or VALUE")?.clone()),
            "--check-only" => check_only = true,
            "--list" => list = true,
            "--json" => json = true,
            "--quiet" => quiet = true,
            "--self-test" => selftest = true,
            "--verbose-self-test" => verbose_selftest = true,
            "--gate" => gate_only = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(0);
            }
            s if s.starts_with('-') => return Err(format!("unknown option `{s}`")),
            s => return Err(format!("unexpected argument `{s}`")),
        }
    }
    if gate_only {
        return match gate(root) {
            Ok(r) => {
                print!("{r}");
                Ok(u8::from(!r.ok()))
            }
            Err(e) => Err(format!("{e:#}")),
        };
    }
    if selftest || verbose_selftest {
        let r = self_test(root);
        print!("{r}");
        let ok = r.ok();
        if verbose_selftest {
            let o = RunOpts {
                verbose: false,
                ..RunOpts::default()
            };
            for e in def_entries(defs::ALL, DEFS_SOURCE) {
                let name = match &e {
                    Entry::Loaded(m) => m.name().to_owned(),
                    Entry::Broken { stem, .. } => stem.clone(),
                };
                let (code, text, _) = run(vec![e], &BTreeMap::new(), &o, root);
                println!("  [{name}] shipped measurement run -> exit {code}");
                for l in text.trim().lines() {
                    println!("      {l}");
                }
            }
        }
        return Ok(u8::from(!ok));
    }
    let entries = || def_entries(defs::ALL, DEFS_SOURCE);
    if list {
        let es = entries();
        for e in &es {
            match e {
                Entry::Loaded(m) => println!(
                    "{:28} {}  [{}]  {}",
                    m.name(),
                    m.def.title,
                    m.def.measure.kind(),
                    m.source
                ),
                Entry::Broken { stem, problem, .. } => println!("{stem:28} VACUOUS/MALFORMED: {problem}"),
            }
        }
        return Ok(if es.is_empty() { 2 } else { 0 });
    }
    let mut overrides: BTreeMap<String, String> = BTreeMap::new();
    for item in &values {
        if let Some((k, v)) = item.split_once('=') {
            overrides.insert(k.trim().to_owned(), v.to_owned());
        } else if select.len() == 1 {
            overrides.insert(select[0].clone(), item.clone());
        } else {
            let es = entries();
            if es.len() == 1 {
                match &es[0] {
                    Entry::Loaded(m) => {
                        overrides.insert(m.name().to_owned(), item.clone());
                    }
                    Entry::Broken { problem, .. } => {
                        eprintln!("cannot apply bare --value: {problem}");
                        return Ok(3);
                    }
                }
            } else {
                eprintln!("--value needs NAME=VALUE unless exactly one metric is selected");
                return Ok(3);
            }
        }
    }
    let o = RunOpts {
        select,
        check_only,
        verbose: !quiet,
        json,
    };
    let (code, text, _) = run(entries(), &overrides, &o, root);
    print!("{text}");
    Ok(code)
}
