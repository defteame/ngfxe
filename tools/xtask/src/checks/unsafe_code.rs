// SPDX-License-Identifier: MPL-2.0

//! check-unsafe: `unsafe` is denied workspace-wide by the compiler; a module may allow it locally only when
//! repo-policy.toml `[unsafe].allow` lists it. An allowance is any attribute — `#[…]` or `#![…]`, on one line or many,
//! `cfg_attr` included — that names the `unsafe_code` lint under `allow`, `expect` or `warn`; a crate manifest that sets
//! `unsafe_code` itself (instead of inheriting the workspace's `deny`) is one too. Every Rust source of the tree is
//! read, xtask's own with the rest (its fixtures are string literals, which are blanked), and a row of the list that
//! allows nothing is a finding.

use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::util::policy;
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;

/// `check-unsafe`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-unsafe", check_unsafe, unsafe_self_test);

/// The 1-based lines of the attributes in `text` that lower the `unsafe_code` lint (comments and strings ignored).
pub(crate) fn unsafe_allowances(text: &str) -> Vec<usize> {
    let code = util::lex::blank(text, |k| k == util::lex::Class::Code);
    let mut out = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if code[i] != b'#' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if code.get(j) == Some(&b'!') {
            j += 1;
        }
        while code.get(j).is_some_and(u8::is_ascii_whitespace) {
            j += 1;
        }
        if code.get(j) != Some(&b'[') {
            i += 1;
            continue;
        }
        let mut depth = 0usize;
        let mut end = code.len();
        for (k, &b) in code.iter().enumerate().skip(j) {
            match b {
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = k + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        let attr = String::from_utf8_lossy(&code[j..end]);
        let words: Vec<&str> = attr
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .collect();
        if words.contains(&"unsafe_code") && words.iter().any(|w| matches!(*w, "allow" | "expect" | "warn")) {
            out.push(code[..i].iter().filter(|&&c| c == b'\n').count() + 1);
        }
        i = end;
    }
    out
}

/// The findings of `check-unsafe` over the tree's files (path, text) and `[unsafe] allow`'s rows (globs): a crate
/// manifest that sets the lint; an allowance in a file no row lists; and a row that allows nothing — no file it matches
/// lowers the lint — which is a module pre-authorised to hold `unsafe` that nobody reviewed. Every Rust source is
/// read, xtask's included.
pub(crate) fn unsafe_findings<'a>(allow: &[String], files: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let mut out = Vec::new();
    let mut needed = vec![false; allow.len()];
    for (path, text) in files {
        if path.ends_with("Cargo.toml") && path != "Cargo.toml" {
            for (i, line) in text.lines().enumerate() {
                if line.split('#').next().is_some_and(|l| l.contains("unsafe_code")) {
                    out.push(format!(
                        "{path}:{}: a crate manifest sets `unsafe_code`; crates inherit the workspace's `deny`",
                        i + 1
                    ));
                }
            }
            continue;
        }
        if !path.ends_with(".rs") {
            continue;
        }
        let lines = unsafe_allowances(text);
        if lines.is_empty() {
            continue;
        }
        let mut listed = false;
        for (row, used) in allow.iter().zip(&mut needed) {
            if glob_match(row, path) {
                listed = true;
                *used = true;
            }
        }
        if !listed {
            for line in lines {
                out.push(format!(
                    "{path}:{line}: allows unsafe code but is not listed in repo-policy.toml [unsafe].allow"
                ));
            }
        }
    }
    for (row, used) in allow.iter().zip(&needed) {
        if !used {
            out.push(format!(
                "[unsafe] allow `{row}`: listed, and no file it names allows unsafe code (a spare row: drop it)"
            ));
        }
    }
    out
}

pub(crate) fn check_unsafe(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-unsafe");
    let pol = policy::load(root)?;
    let files: Vec<(String, String)> = util::tree::files_where(root, Source::Worktree, |p| {
        p.ends_with(".rs") || p.ends_with("Cargo.toml")
    })?
    .into_iter()
    .map(|f| {
        let text = String::from_utf8_lossy(&f.data).into_owned();
        (f.path, text)
    })
    .collect();
    let sources = files.iter().filter(|(p, _)| p.ends_with(".rs")).count();
    for f in unsafe_findings(
        &pol.unsafe_code.allow,
        files.iter().map(|(p, t)| (p.as_str(), t.as_str())),
    ) {
        r.fail(f);
    }
    r.note(format!(
        "{sources} sources and {} manifests read; {} listed modules, each allowing unsafe code",
        files.len() - sources,
        pol.unsafe_code.allow.len()
    ));
    Ok(r)
}

/// Negative controls: every allowance shape is found at its line, `deny`/`forbid` and mentions in comments or strings
/// are not; over planted files, an allowance in an unlisted file, one in a source of xtask's, a manifest that sets
/// the lint and a row that allows nothing are each found, and the listed module is not.
pub(crate) fn unsafe_self_test() -> Report {
    let mut r = Report::new("check-unsafe --self-test");
    let src = [
        "#![allow(unsafe_code)]",
        "#![allow(",
        "    unsafe_code,",
        "    reason = \"the FFI\"",
        ")]",
        "#[allow(unused, unsafe_code)]",
        "#[expect(unsafe_code, reason = \"x\")]",
        "#[cfg_attr(test, allow(unsafe_code))]",
        "#![deny(unsafe_code)]",
        "#![forbid(unsafe_code)]",
        "// #[allow(unsafe_code)] in a comment",
        "const S: &str = \"#[allow(unsafe_code)]\";",
        "# [ warn ( unsafe_code ) ]",
    ]
    .join("\n");
    let src = src.as_str();
    let got = unsafe_allowances(src);
    let want = vec![1, 2, 6, 7, 8, 13];
    if got != want {
        r.fail(format!("expected allowances at lines {want:?}, got {got:?}"));
    }
    let allowing = "#![allow(unsafe_code)]\nfn f() {}\n";
    let quiet = "const S: &str = \"#![allow(unsafe_code)]\";\n";
    let tree = [
        ("Cargo.toml", "[workspace.lints.rust]\nunsafe_code = \"deny\"\n"),
        ("crates/x/ngfxe-x-one/Cargo.toml", "[lints]\nworkspace = true\n"),
        ("crates/x/ngfxe-x-one/src/ffi.rs", allowing),
        ("crates/x/ngfxe-x-one/src/lib.rs", "fn f() {}\n"),
        ("tools/xtask/src/fixtures.rs", quiet),
    ];
    let rows = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>();
    let listed = rows(&["crates/x/ngfxe-x-one/src/ffi.rs"]);
    type Case<'a> = (&'a str, Vec<String>, Vec<(&'a str, &'a str)>, Vec<&'a str>);
    let cases: Vec<Case<'_>> = vec![
        ("clean", listed.clone(), vec![], vec![]),
        (
            "an allowance in a file no row lists",
            listed.clone(),
            vec![(
                "crates/x/ngfxe-x-one/src/other.rs",
                "\n#[allow(unsafe_code)]\nfn g() {}\n",
            )],
            vec!["crates/x/ngfxe-x-one/src/other.rs:2: allows unsafe code but is not listed"],
        ),
        (
            "an allowance in a source of xtask's",
            listed.clone(),
            vec![("tools/xtask/src/win.rs", allowing)],
            vec!["tools/xtask/src/win.rs:1: allows unsafe code but is not listed"],
        ),
        (
            "a crate manifest that sets the lint",
            listed.clone(),
            vec![(
                "crates/x/ngfxe-x-two/Cargo.toml",
                "[lints.rust]\nunsafe_code = \"allow\" # here\n",
            )],
            vec!["crates/x/ngfxe-x-two/Cargo.toml:2: a crate manifest sets `unsafe_code`"],
        ),
        (
            "a row whose file allows nothing",
            rows(&["crates/x/ngfxe-x-one/src/ffi.rs", "crates/x/ngfxe-x-one/src/lib.rs"]),
            vec![],
            vec!["[unsafe] allow `crates/x/ngfxe-x-one/src/lib.rs`: listed, and no file it names allows unsafe code"],
        ),
        (
            "a row that names no file",
            rows(&["crates/x/ngfxe-x-one/src/ffi.rs", "crates/x/ngfxe-x-gone/src/**"]),
            vec![],
            vec!["[unsafe] allow `crates/x/ngfxe-x-gone/src/**`: listed, and no file it names allows unsafe code"],
        ),
        (
            "a glob row over the module's folder",
            rows(&["crates/x/ngfxe-x-one/src/**"]),
            vec![],
            vec![],
        ),
    ];
    for (what, allow, extra, want) in cases {
        let got = unsafe_findings(&allow, tree.iter().chain(&extra).copied());
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w)));
        if missed || got.len() != want.len() {
            r.fail(format!("{what}: expected {want:?}, got {got:?}"));
        }
    }
    r
}
