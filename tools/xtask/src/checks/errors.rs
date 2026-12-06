// SPDX-License-Identifier: MPL-2.0

//! `check-errors`: an error's every variant says its own words (CONTRIBUTING's errors rule).
//!
//! thiserror's `#[from]`, `#[source]` and `#[error(transparent)]` hand a variant's words or its cause to another type,
//! so a refusal's text could change with a dependency's. The check reads the workspace's Rust sources (comments and
//! strings left out) and fails on each of the three; the submodules' files are not read.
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

/// The forms refused: each its pattern (on code with comments and strings blanked) and its name in a finding.
const FORMS: [(&str, &str); 3] = [
    (r"#\[\s*from\s*\]", "`#[from]`"),
    (r"#\[\s*source\s*\]", "`#[source]`"),
    (r"#\[\s*error\s*\(\s*transparent\s*\)\s*\]", "`#[error(transparent)]`"),
];

/// The forms compiled.
fn forms() -> Vec<(Regex, &'static str)> {
    FORMS
        .iter()
        .map(|(re, what)| (Regex::new(re).expect("a valid pattern"), *what))
        .collect()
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
            r.fail(format!(
                "{}:{line}: {what} -- each error variant says its own words (CONTRIBUTING.md, errors)",
                f.path
            ));
        }
    }
    r.note(format!("{scanned} Rust sources read"));
    Ok(r)
}

/// Negative controls: each form found at its line, spaced or not; the same words in a comment or a string, an
/// attribute's other use and a plain `#[error("…")]` not.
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
               #[error(\"transparent\")] struct U;\n";
    let got: Vec<usize> = scan(&forms(), src).into_iter().map(|(l, _)| l).collect();
    let want = vec![4, 5, 8];
    if got != want {
        r.fail(format!("expected hits at lines {want:?}, got {got:?}"));
    }
    r
}
