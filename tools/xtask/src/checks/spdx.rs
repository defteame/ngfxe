// SPDX-License-Identifier: MPL-2.0

//! check-spdx: every tracked text file carries `SPDX-License-Identifier: MPL-2.0` in its first five lines, but the ones
//! `repo-policy.toml [spdx] exempt` lists. Scoped by exemption, never by extension, so a new kind of file is checked
//! from its first commit. A file that is not text (a NUL in its first 8 KiB, as git judges) and a Git LFS pointer are
//! passed over. The line holds the expression and nothing after it but its comment's close (`*/`, `-->`): an SPDX tool
//! would read joined prose as part of the expression.

use std::path::Path;

use anyhow::Result;

use crate::util::policy;
use crate::util::{self, report::Report, tree::Source, tree::any_glob};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-spdx`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check =
    crate::util::report::check!("check-spdx", |root| check_spdx(root, Source::Worktree), spdx_self_test);

/// The line a file carries.
const SPDX_LINE: &str = "SPDX-License-Identifier: MPL-2.0";
/// The tag a licence line opens with.
const SPDX_TAG: &str = "SPDX-License-Identifier:";
/// What may close a licence line: its comment's end.
const SPDX_CLOSERS: [&str; 4] = ["*/}}", "*/", "-->", "#}"];

/// What `check-spdx` makes of one file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Spdx {
    /// `[spdx] exempt` lists it.
    Exempt,
    /// Not text: it cannot carry the line.
    Binary,
    /// The line is in its first five lines.
    Carries,
    /// A text file without it: the finding.
    Lacks,
    /// The line is there, but something follows its licence expression (prose joined to it): the finding.
    Joined,
}

/// Whether a licence line's text after its tag is a licence expression alone (the comment's close apart): identifiers
/// joined by `AND`, `OR` and `WITH`, in parentheses or not, and nothing after it.
fn spdx_expression_alone(after_tag: &str) -> bool {
    let mut rest = after_tag.trim();
    if let Some(c) = SPDX_CLOSERS.iter().find(|c| rest.ends_with(**c)) {
        rest = rest[..rest.len() - c.len()].trim_end();
    }
    let id = |t: &str| {
        let t = t.strip_suffix('+').unwrap_or(t);
        t.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    };
    let mut tokens = Vec::new();
    for word in rest.split_whitespace() {
        let mut w = word;
        while let Some(x) = w.strip_prefix('(') {
            tokens.push("(");
            w = x;
        }
        let closes = w.len() - w.trim_end_matches(')').len();
        w = w.trim_end_matches(')');
        if !w.is_empty() {
            tokens.push(w);
        }
        tokens.extend(std::iter::repeat_n(")", closes));
    }
    let (mut depth, mut want_id) = (0usize, true);
    for t in tokens {
        match (want_id, t) {
            (true, "(") => depth += 1,
            (true, t) if !matches!(t, "AND" | "OR" | "WITH" | ")") && id(t) => want_id = false,
            (false, ")") if depth > 0 => depth -= 1,
            (false, "AND" | "OR" | "WITH") => want_id = true,
            _ => return false,
        }
    }
    !want_id && depth == 0
}

/// One file against the rule: its path against the policy's exemptions (globs), then its bytes.
pub(crate) fn spdx_of(exempt: &[String], path: &str, data: &[u8]) -> Spdx {
    if any_glob(exempt, path) {
        return Spdx::Exempt;
    }
    // what git stores of a Git LFS file is its pointer, a few lines of text standing for a binary
    if util::tree::binary(data) || util::tree::lfs_pointer(data).is_some() {
        return Spdx::Binary;
    }
    let text = String::from_utf8_lossy(data);
    match text.lines().take(5).find(|l| l.contains(SPDX_LINE)) {
        Some(l) if spdx_expression_alone(&l[l.find(SPDX_TAG).unwrap_or(0) + SPDX_TAG.len()..]) => Spdx::Carries,
        Some(_) => Spdx::Joined,
        None => Spdx::Lacks,
    }
}

/// `cargo xtask check-spdx [--staged] | --self-test`: the report printed, whether it is clean.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if util::args::has(rest, "--self-test") {
        return Ok(spdx_self_test().print());
    }
    Ok(check_spdx(root, Source::of(rest))?.print())
}

pub(crate) fn check_spdx(root: &Path, source: Source) -> Result<Report> {
    let mut r = Report::new("check-spdx");
    let pol = policy::load(root)?;
    let (mut checked, mut binary, mut exempt) = (0, 0, 0);
    for f in util::tree::files(root, source)? {
        match spdx_of(&pol.spdx.exempt, &f.path, &f.data) {
            Spdx::Exempt => exempt += 1,
            Spdx::Binary => binary += 1,
            Spdx::Carries => checked += 1,
            Spdx::Lacks => {
                checked += 1;
                r.fail(format!(
                    "{}: no `{SPDX_LINE}` in its first five lines (a file that cannot carry it is listed in \
                     repo-policy.toml [spdx] exempt)",
                    f.path
                ));
            }
            Spdx::Joined => {
                checked += 1;
                r.fail(format!(
                    "{}: its licence line carries more than the licence expression (prose joined to it): the \
                     expression alone on its line, but its comment's close",
                    f.path
                ));
            }
        }
    }
    r.note(format!(
        "{checked} text files checked ({exempt} exempt, {binary} not text)"
    ));
    Ok(r)
}

/// Negative controls: a text file of any kind without the line is found — a C source, a Dockerfile, a kind no list
/// ever named, a file with the line too far down or another licence's —; one with it passes; an exempt path and a
/// file that is not text — or the Git LFS pointer git stores for one — are passed over.
pub(crate) fn spdx_self_test() -> Report {
    let mut r = Report::new("check-spdx --self-test");
    let exempt = ["docs/**", "**/*.stderr", "NOTICE"].map(str::to_owned);
    let late = format!("#!/bin/sh\n\n\n\n\n# {SPDX_LINE}\n");
    let pointer = b"version https://git-lfs.github.com/spec/v1\n\
                    oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n";
    let cases: [(&str, &[u8], Spdx); 21] = [
        (
            "crates/x/src/lib.rs",
            b"// SPDX-License-Identifier: MPL-2.0\n",
            Spdx::Carries,
        ),
        // prose joined to the licence line; an expression of several licences, a comment's close, a template's
        (
            "web/src/app.ts",
            b"// SPDX-License-Identifier: MPL-2.0 The page: Home, a model's page\n// or the running phone.\n",
            Spdx::Joined,
        ),
        (
            "crates/x/src/a.rs",
            b"// SPDX-License-Identifier: MPL-2.0 OR Apache-2.0\n",
            Spdx::Carries,
        ),
        (
            "crates/x/src/b.rs",
            b"// SPDX-License-Identifier: MPL-2.0 AND (BSD-3-Clause OR Apache-2.0 WITH LLVM-exception)\n",
            Spdx::Carries,
        ),
        (
            "web/index.html",
            b"<!-- SPDX-License-Identifier: MPL-2.0 -->\n",
            Spdx::Carries,
        ),
        (
            "deploy/x/_helpers.tpl",
            b"{{/* SPDX-License-Identifier: MPL-2.0 */}}\n",
            Spdx::Carries,
        ),
        (
            "web/public/icon.svg",
            b"<svg><!-- SPDX-License-Identifier: MPL-2.0 --><rect/></svg>\n",
            Spdx::Joined,
        ),
        ("crates/x/src/lib.rs", b"//! a crate\n", Spdx::Lacks),
        (
            "crates/x/tests/tables.c",
            b"/* SPDX-License-Identifier: MPL-2.0 */\nint x;\n",
            Spdx::Carries,
        ),
        ("crates/x/tests/tables.c", b"int x;\n", Spdx::Lacks),
        ("Dockerfile", b"FROM rust:1\n", Spdx::Lacks),
        ("web/public/icon.svg", b"<svg/>\n", Spdx::Lacks),
        (".gitignore", b"/target\n", Spdx::Lacks),
        ("tools/a.kind-of-its-own", b"words\n", Spdx::Lacks),
        (".githooks/pre-commit", late.as_bytes(), Spdx::Lacks),
        ("crates/x/src/a.rs", b"// SPDX-License-Identifier: MIT\n", Spdx::Lacks),
        ("docs/architecture/a.md", b"# a page\n", Spdx::Exempt),
        ("crates/x/tests/ui/a.stderr", b"error: expected\n", Spdx::Exempt),
        ("NOTICE", b"ngfxe\n", Spdx::Exempt),
        ("assets/a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", Spdx::Binary),
        ("modules/ngfxe-assets/skins/x/original.tif", pointer, Spdx::Binary),
    ];
    for (path, data, want) in cases {
        let got = spdx_of(&exempt, path, data);
        if got != want {
            r.fail(format!(
                "{path} ({:?}): expected {want:?}, got {got:?}",
                String::from_utf8_lossy(data)
            ));
        }
    }
    r.note(format!("{} planted files judged", cases.len()));
    r
}

#[cfg(test)]
mod tests {
    use super::spdx_self_test;

    /// The check's negative controls, in the tier's test step too.
    #[test]
    fn the_self_test_passes() {
        let r = spdx_self_test();
        assert!(r.failures.is_empty(), "{}: {:#?}", r.name, r.failures);
    }
}
