// SPDX-License-Identifier: MPL-2.0

//! `check-fuzz-or-lint`: a crate that reads outside input (a person's files, a firmware, the network) is held to it:
//! nothing such input does may panic the host (`docs/decisions.md#errors`).
//!
//! `repo-policy.toml [fuzz_or_lint]` lists those crates. Each carries the parser lint set at its library's root
//! ([`PARSER_SET`], denied or forbidden: `docs/decisions.md#lint-sets`) or is a dependency of `ngfxe-fuzz`, whose
//! harnesses read it; a crate with neither fails. A row's `uncovered` (why a reader has neither) is allowed only for
//! the crates [`UNCOVERED`] holds (none), and fails on a covered crate.
//!
//! **Does not see**: a reader no row lists; whether a harness reaches every reader of a crate it depends on.

use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::util::lex;
use crate::util::policy::{self, FuzzOrLint};
use crate::util::report::{Check, Report};
use crate::util::workspace::{self, DepKind, Member};

/// `check-fuzz-or-lint`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-fuzz-or-lint", check, self_test);

/// The parser lint set.
pub(crate) const PARSER_SET: [&str; 4] = [
    "clippy::indexing_slicing",
    "clippy::unwrap_used",
    "clippy::expect_used",
    "clippy::panic",
];

/// The readers that may say why they have neither the parser set nor a harness: none.
pub(crate) const UNCOVERED: &[&str] = &[];

/// The crate whose dependencies its fuzz harnesses read.
const FUZZ: &str = "ngfxe-fuzz";

/// Whether a library root's code (comments and strings aside) denies or forbids every lint of the parser set.
pub(crate) fn has_parser_set(src: &str) -> bool {
    let code = lex::code_only(src);
    let re = Regex::new(r"#!\[\s*(?:deny|forbid)\s*\(([^\]]*)\)\s*\]").expect("a valid pattern");
    let named: Vec<String> = re
        .captures_iter(&code)
        .flat_map(|c| {
            c.get(1)
                .map_or("", |m| m.as_str())
                .split(',')
                .map(|l| l.split_whitespace().collect::<String>())
                .collect::<Vec<_>>()
        })
        .collect();
    PARSER_SET.iter().all(|l| named.iter().any(|n| n == l))
}

/// A crate's standing: `Some(true)` the parser set, `Some(false)` a fuzz dependency only, `None` neither.
fn coverage(lint: bool, fuzzed: bool) -> Option<bool> {
    if lint {
        Some(true)
    } else if fuzzed {
        Some(false)
    } else {
        None
    }
}

/// The findings of each row: `members` (name, its library root's source when it has one), `fuzzed` the names
/// `ngfxe-fuzz` depends on.
fn judge(p: &FuzzOrLint, members: &[(String, Option<String>)], fuzzed: &[String], excused: &[&str], r: &mut Report) {
    for row in &p.readers {
        let at = format!("[fuzz_or_lint] `{}`", row.krate);
        let Some((_, src)) = members.iter().find(|(n, _)| *n == row.krate) else {
            r.fail(format!(
                "{at}: no such workspace crate (renamed or gone: update the row)"
            ));
            continue;
        };
        let Some(src) = src else {
            r.fail(format!("{at}: no library to read"));
            continue;
        };
        let covered = coverage(has_parser_set(src), fuzzed.contains(&row.krate));
        let why = row.uncovered.as_deref().map(str::trim).filter(|w| !w.is_empty());
        if why.is_some() && !excused.contains(&row.krate.as_str()) {
            r.fail(format!(
                "{at}: `uncovered` names a new exception -- a reader carries the parser lint set or a harness in {FUZZ}"
            ));
        }
        match (covered, why) {
            (None, None) => r.fail(format!(
                "{at} reads {}, with neither the parser lint set at its root nor a harness in {FUZZ} -- add one \
                 (docs/decisions.md#lint-sets)",
                row.reads
            )),
            (Some(_), Some(_)) => r.fail(format!("{at}: covered now -- drop its `uncovered`")),
            _ => {}
        }
    }
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let ws = workspace::load(root)?;
    let lib_src = |m: &Member| -> Result<Option<String>> {
        let Some(t) = m
            .targets
            .iter()
            .find(|t| t.kinds.iter().any(|k| workspace::LIBRARY_KINDS.contains(&k.as_str())))
        else {
            return Ok(None);
        };
        Ok(Some(std::fs::read_to_string(&t.src_path)?))
    };
    let wanted: Vec<&str> = pol.fuzz_or_lint.readers.iter().map(|r| r.krate.as_str()).collect();
    let mut members = Vec::new();
    for m in ws.members.iter().filter(|m| wanted.contains(&m.name.as_str())) {
        members.push((m.name.clone(), lib_src(m)?));
    }
    let fuzzed: Vec<String> = ws
        .members
        .iter()
        .find(|m| m.name == FUZZ)
        .map(|m| {
            m.deps
                .iter()
                .filter(|d| d.kind == DepKind::Normal)
                .map(|d| d.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut r = Report::new("check-fuzz-or-lint");
    if fuzzed.is_empty() {
        r.fail(format!(
            "no workspace crate `{FUZZ}` with dependencies: the harnesses moved?"
        ));
    }
    judge(&pol.fuzz_or_lint, &members, &fuzzed, UNCOVERED, &mut r);
    r.note(format!(
        "{} readers: {} by lint, {} by {FUZZ}",
        pol.fuzz_or_lint.readers.len(),
        members
            .iter()
            .filter(|(_, s)| s.as_deref().is_some_and(has_parser_set))
            .count(),
        members.iter().filter(|(n, _)| fuzzed.contains(n)).count()
    ));
    Ok(r)
}

/// Negative controls: the set found denied or forbidden, across attributes, and not in a comment, a string, a warn or
/// short of a lint; a reader with neither, an unknown crate, one with no library, a why on a covered crate and a why
/// the excused list does not hold each fail; a reader by lint, by harness and an excused one with its why pass.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-fuzz-or-lint --self-test");
    let full = "#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]\n";
    let split =
        "#![deny(clippy::indexing_slicing, clippy::unwrap_used)]\n#![forbid(clippy::expect_used,\n clippy::panic)]\n";
    for (src, want) in [
        (full, true),
        (split, true),
        (
            "// #![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]\n",
            false,
        ),
        (
            "#![warn(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]\n",
            false,
        ),
        (
            "#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]\n",
            false,
        ),
        (
            "const S: &str = \"#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, \
             clippy::panic)]\";\n",
            false,
        ),
    ] {
        if has_parser_set(src) != want {
            r.fail(format!("the parser set in {src:?}: expected {want}"));
        }
    }
    let p: FuzzOrLint = match toml::from_str(
        r#"
readers = [
  { crate = "linted", reads = "a" },
  { crate = "fuzzed", reads = "b" },
  { crate = "bare", reads = "c" },
  { crate = "excused", reads = "d", uncovered = "why" },
  { crate = "excused-but-linted", reads = "e", uncovered = "why" },
  { crate = "gone", reads = "f" },
  { crate = "binary", reads = "g" },
  { crate = "new-excuse", reads = "h", uncovered = "why" },
]
"#,
    ) {
        Ok(p) => p,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let lib = |s: &str| Some(s.to_owned());
    let members = vec![
        ("linted".to_owned(), lib(full)),
        ("fuzzed".to_owned(), lib("")),
        ("bare".to_owned(), lib("#![warn(clippy::panic)]\n")),
        ("excused".to_owned(), lib("")),
        ("excused-but-linted".to_owned(), lib(split)),
        ("binary".to_owned(), None),
        ("new-excuse".to_owned(), lib("")),
    ];
    let mut got = Report::new("x");
    judge(
        &p,
        &members,
        &["fuzzed".to_owned()],
        &["excused", "excused-but-linted"],
        &mut got,
    );
    let want = [
        "`bare` reads c, with neither",
        "`gone`: no such workspace crate",
        "`binary`: no library to read",
        "`excused-but-linted`: covered now",
        "`new-excuse`: `uncovered` names a new exception",
    ];
    for w in want {
        if !got.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if got.failures.len() != want.len() {
        r.fail(format!("expected {} findings, got {:?}", want.len(), got.failures));
    }
    r
}
