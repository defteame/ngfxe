// SPDX-License-Identifier: MPL-2.0

//! check-no-globals: libraries hold no static mutable or interior-mutable state. `const` items and statics of
//! plain immutable types pass; a `OnceLock` in a struct field or a local is session state and passes too. Lexical: a
//! type that hides its interior mutability behind another name is not seen. `[globals] allow` lists the files allowed
//! one (globs); a row with no global behind it is a finding.

use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::util::policy;
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;

/// `check-no-globals`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-no-globals", check_no_globals, globals_self_test);

const INTERIOR: &[&str] = &[
    "OnceLock",
    "LazyLock",
    "Once",
    "OnceCell",
    "LazyCell",
    "Mutex",
    "RwLock",
    "Condvar",
    "Cell",
    "RefCell",
    "UnsafeCell",
];

/// The sources `check-no-globals` scans: every product's crates, but [`GLOBALS_EXEMPT`] (the developer kits, under
/// `tools/`, are not in it).
pub(crate) const GLOBALS_SCOPE: &str = "src/**";
/// The crates `check-no-globals` leaves out: the apps may hold process state (and so may the dev packages, outside the
/// scope).
pub(crate) const GLOBALS_EXEMPT: [&str; 1] = ["src/*/apps/**"];

/// Library sources scanned: every crate except apps and dev packages (they may hold process state).
fn globals_scope(path: &str) -> bool {
    path.ends_with(".rs") && glob_match(GLOBALS_SCOPE, path) && !GLOBALS_EXEMPT.iter().any(|g| glob_match(g, path))
}

/// Returns the findings for one source text.
pub(crate) fn scan_globals(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let code = util::lex::without_comments(text);
    for (i, line) in code.lines().enumerate() {
        let t = line.trim_start();
        if t.contains("thread_local!") || t.contains("lazy_static!") {
            out.push((i + 1, "thread_local!/lazy_static! is global state".to_owned()));
            continue;
        }
        let t = strip_visibility(t);
        let Some(rest) = t.strip_prefix("static ") else {
            continue;
        };
        let rest = rest.trim_start();
        if rest.starts_with("mut ") {
            out.push((i + 1, "`static mut` is global mutable state".to_owned()));
            continue;
        }
        // the type runs from ':' to '=' or ';', possibly over several lines
        let mut ty = String::new();
        if let Some((_, after)) = rest.split_once(':') {
            ty.push_str(after);
            let mut j = i + 1;
            while !ty.contains('=') && !ty.contains(';') {
                match code.lines().nth(j) {
                    Some(next) => ty.push_str(next),
                    None => break,
                }
                j += 1;
            }
        }
        let ty = ty.split(['=', ';']).next().unwrap_or_default();
        let bad = INTERIOR.iter().any(|w| contains_word(ty, w)) || ty.contains("Atomic");
        if bad {
            out.push((i + 1, format!("static of interior-mutable type `{}`", ty.trim())));
        }
    }
    out
}

fn strip_visibility(t: &str) -> &str {
    if let Some(rest) = t.strip_prefix("pub") {
        let rest = rest.trim_start();
        if let Some(inner) = rest.strip_prefix('(') {
            return inner.split_once(')').map_or(rest, |(_, r)| r.trim_start());
        }
        return rest;
    }
    t
}

fn contains_word(hay: &str, word: &str) -> bool {
    let b = hay.as_bytes();
    let w = word.len();
    let mut start = 0;
    while let Some(pos) = hay[start..].find(word) {
        let at = start + pos;
        let before = at.checked_sub(1).and_then(|k| b.get(k)).copied();
        let after = b.get(at + w).copied();
        let ident = |c: Option<u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_');
        if !ident(before) && !ident(after) {
            return true;
        }
        start = at + w;
    }
    false
}

/// The findings of `check-no-globals` over the library sources (path, text) and `[globals] allow`'s rows (globs, as
/// `check-scopes` and `check-unsafe` read their lists): a global in a file no row lists, and a row with no global
/// behind it (a spare row).
pub(crate) fn globals_findings<'a>(allow: &[String], files: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let mut out = Vec::new();
    let mut needed = vec![false; allow.len()];
    for (path, text) in files {
        let found = scan_globals(text);
        if found.is_empty() {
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
            out.extend(found.into_iter().map(|(line, msg)| format!("{path}:{line}: {msg}")));
        }
    }
    for (row, used) in allow.iter().zip(&needed) {
        if !used {
            out.push(format!(
                "[globals] allow `{row}`: listed, and no file it names holds a global (a spare row: drop it)"
            ));
        }
    }
    out
}

pub(crate) fn check_no_globals(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-no-globals");
    let pol = policy::load(root)?;
    let files: Vec<(String, String)> = util::tree::files_where(root, Source::Worktree, globals_scope)?
        .into_iter()
        .map(|f| {
            let text = String::from_utf8_lossy(&f.data).into_owned();
            (f.path, text)
        })
        .collect();
    for f in globals_findings(&pol.globals.allow, files.iter().map(|(p, t)| (p.as_str(), t.as_str()))) {
        r.fail(f);
    }
    r.note(format!("{} library sources scanned", files.len()));
    Ok(r)
}

/// The rule can fail: known-bad snippets are rejected and known-good ones pass; over planted files, a global in a
/// listed file passes — by its path or by a glob over its folder —, one in an unlisted file is found, and a row with no
/// global behind it is spare.
pub(crate) fn globals_self_test() -> Report {
    let mut r = Report::new("check-no-globals --self-test");
    let bad = [
        "static X: OnceLock<u8> = OnceLock::new();",
        "pub static N: AtomicU32 = AtomicU32::new(0);",
        "pub(crate) static mut S: u32 = 0;",
        "static M: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());",
        "thread_local! { static T: u8 = 0; }",
        "static C: core::cell::RefCell<u8> =\n    core::cell::RefCell::new(0);",
    ];
    let good = [
        "struct S { c: OnceLock<u8> }",
        "const T: [u16; 16] = [0; 16];",
        "static TABLE: [u32; 4] = [1, 2, 3, 4];",
        "// static X: OnceLock<u8> = OnceLock::new();",
        "static NAME: &str = \"Mutex\";",
    ];
    for s in bad {
        if scan_globals(s).is_empty() {
            r.fail(format!("not rejected: {s:?}"));
        }
    }
    for s in good {
        if !scan_globals(s).is_empty() {
            r.fail(format!("wrongly rejected: {s:?}"));
        }
    }
    let tree = [
        ("crates/x/ngfxe-x-one/src/exports.rs", bad[0]),
        ("crates/x/ngfxe-x-one/src/lib.rs", good[0]),
    ];
    let cases: [(&str, &[&str], &[&str]); 5] = [
        ("the file listed", &["crates/x/ngfxe-x-one/src/exports.rs"], &[]),
        ("its folder listed", &["crates/x/ngfxe-x-one/src/**"], &[]),
        (
            "no row",
            &[],
            &["crates/x/ngfxe-x-one/src/exports.rs:1: static of interior-mutable type"],
        ),
        (
            "a row whose file holds no global",
            &["crates/x/ngfxe-x-one/src/exports.rs", "crates/x/ngfxe-x-one/src/lib.rs"],
            &["[globals] allow `crates/x/ngfxe-x-one/src/lib.rs`: listed, and no file it names holds a global"],
        ),
        (
            "a row that names no file",
            &["crates/x/ngfxe-x-one/src/exports.rs", "crates/x/ngfxe-x-gone/src/a.rs"],
            &["[globals] allow `crates/x/ngfxe-x-gone/src/a.rs`: listed, and no file it names holds a global"],
        ),
    ];
    for (what, allow, want) in cases {
        let allow: Vec<String> = allow.iter().map(|s| (*s).to_owned()).collect();
        let got = globals_findings(&allow, tree.iter().copied());
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w)));
        if missed || got.len() != want.len() {
            r.fail(format!("{what}: expected {want:?}, got {got:?}"));
        }
    }
    r
}
