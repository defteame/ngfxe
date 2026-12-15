// SPDX-License-Identifier: MPL-2.0

//! `check-errors`: an error's every variant says its own words (CONTRIBUTING's errors rule), and a `match` names every
//! variant (its rule against `#[non_exhaustive]`).
//!
//! thiserror's `#[from]`, `#[source]` and `#[error(transparent)]` hand a variant's words or its cause to another type,
//! so a refusal's text could change with a dependency's. `#[non_exhaustive]` makes a `match` outside its crate end in
//! a wildcard, so a new variant would not fail to build where it must be handled; no crate is published, so nothing
//! needs it. The check reads the workspace's Rust sources (comments and strings left out) and fails on each of the
//! four; the submodules' files are not read.
//!
//! **Does not see**: a variant that formats another error's `Display` into its own message by hand.

use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::util::lex::code_only;
use crate::util::report::{Check, Report};
use crate::util::tree::{Source, files_where};

/// `check-errors`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-errors", check, self_test);

/// Why an error's forms are refused.
const OWN_WORDS: &str = "each error variant says its own words (CONTRIBUTING.md, errors)";

/// The forms refused: each its pattern (on code with comments and strings blanked), its name in a finding and why.
const FORMS: [(&str, &str, &str); 4] = [
    (r"#\[\s*from\s*\]", "`#[from]`", OWN_WORDS),
    (r"#\[\s*source\s*\]", "`#[source]`", OWN_WORDS),
    (
        r"#\[\s*error\s*\(\s*transparent\s*\)\s*\]",
        "`#[error(transparent)]`",
        OWN_WORDS,
    ),
    (
        r"#\[\s*non_exhaustive\s*\]",
        "`#[non_exhaustive]`",
        "no crate is published, so a match names every variant (CONTRIBUTING.md, code rules)",
    ),
];

/// The forms compiled, each with why it is refused.
fn forms() -> Vec<(Regex, &'static str)> {
    FORMS
        .iter()
        .map(|(re, what, _)| (Regex::new(re).expect("a valid pattern"), *what))
        .collect()
}

/// Why the form named `what` is refused.
fn why(what: &str) -> &'static str {
    FORMS
        .iter()
        .find(|(_, w, _)| *w == what)
        .map_or(OWN_WORDS, |(_, _, why)| *why)
}

/// The hits in one source: (line, the form's name), in order.
pub(crate) fn scan(forms: &[(Regex, &'static str)], src: &str) -> Vec<(usize, &'static str)> {
    let code = code_only(src);
    let line_of = |i: usize| code[..i].bytes().filter(|&c| c == b'\n').count() + 1;
    let mut out: Vec<(usize, &'static str)> = forms
        .iter()
        .flat_map(|(re, what)| re.find_iter(&code).map(move |m| (line_of(m.start()), *what)))
        .collect();
    out.sort_unstable();
    out
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let forms = forms();
    let read = |p: &str| p.ends_with(".rs") && !p.starts_with("modules/");
    let mut r = Report::new("check-errors");
    let mut scanned = 0usize;
    for f in files_where(root, Source::Worktree, read)? {
        scanned += 1;
        for (line, what) in scan(&forms, &String::from_utf8_lossy(&f.data)) {
            r.fail(format!("{}:{line}: {what} -- {}", f.path, why(what)));
        }
    }
    r.note(format!("{scanned} Rust sources read"));
    Ok(r)
}

/// Negative controls: each form found at its line, spaced or not; the same words in a comment or a string, an
/// attribute's other use and a plain `#[error("…")]` not; and each form's finding says why.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-errors --self-test");
    let src = "#[derive(Debug, thiserror::Error)]\n\
               pub enum E {\n\
               #[error(\"read: {0}\")]\n\
               Read(#[from] std::io::Error),\n\
               #[error( transparent )]\n\
               Other(Box<dyn std::error::Error>),\n\
               #[error(\"with {source}\")]\n\
               Inner { #[ source ] source: X },\n\
               }\n\
               // #[from] in a comment, #[error(transparent)] too\n\
               const S: &str = \"#[source]\";\n\
               #[serde(from = \"u8\")] struct T;\n\
               #[error(\"transparent\")] struct U;\n\
               #[ non_exhaustive ]\n\
               pub enum V { A }\n\
               /// No enum here is `#[non_exhaustive]`.\n";
    let got: Vec<usize> = scan(&forms(), src).into_iter().map(|(l, _)| l).collect();
    let want = vec![4, 5, 8, 14];
    if got != want {
        r.fail(format!("expected hits at lines {want:?}, got {got:?}"));
    }
    if !why("`#[non_exhaustive]`").contains("names every variant") || why("`#[from]`") != OWN_WORDS {
        r.fail("each form's finding says why it is refused".to_owned());
    }
    r
}
