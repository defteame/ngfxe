// SPDX-License-Identifier: MPL-2.0

//! `check-copies`: the copy register, `repo-policy.toml [copies]` (the copy rule,
//! `docs/architecture/overview.md#copy-rule`).
//!
//! Each deliberate copy is a row: what is copied, the files that keep it, and the test that holds them equal
//! (`path::name`: a `#[test] fn` of that name in a Rust file, an `it` or `test` of that title in a TypeScript or
//! JavaScript one). A row fails when a file or its test is missing. A comment that calls something a copy (the words
//! in [`WORDS`]) fails in a file no row names, unless `untested` lists the file (a copy whose test is still to be
//! written) or `senses` gives the word another meaning there (a skin's mirror axis, a registry's mirror). The
//! `untested` list only shrinks: an entry a row names now, or whose file calls nothing a copy, fails until it is
//! dropped, and no file joins it that [`UNTESTED`] does not hold.
//!
//! **Does not see**: a copy no comment calls one, or one called so in other words; a comment in a file of another
//! language (a manifest, a page).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::checks::chip_names::ts_comments;
use crate::util::lex::{self, Class};
use crate::util::policy::{self, Copies};
use crate::util::report::{Check, Report};
use crate::util::tree::{Source, any_glob, files_where, paths};

/// `check-copies`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-copies", check, self_test);

/// The words that call something a copy: each its name in `senses` and its pattern (case left aside), matched in
/// comments only.
pub(crate) const WORDS: [(&str, &str); 3] = [
    ("mirror", r"\bmirror(?:ed|s)\b"),
    (
        "in step",
        r"(?m)\bke(?:ep|eps|pt|eping)\b(?:\W+\w+){0,3}?\W+in\W+step(?:\W+(?:with|by)\b|\s*[.,;:)]|\s*$)",
    ),
    ("restate", r"\brestat(?:e|es|ed|ing)\b"),
];

/// The files whose copy had no test when the list was closed: `untested` may only drop entries from it.
pub(crate) const UNTESTED: &[&str] = &[
    "src/emulator/libs/core/ngfxe-emu-core/src/sched.rs",
    "src/emulator/libs/hardware/ngfxe-part-audio/src/mic.rs",
    "src/emulator/libs/hardware/ngfxe-part-mem/src/nor/attach.rs",
    "src/emulator/libs/hardware/ngfxe-part-mem/tests/support/parts.rs",
    "src/emulator/libs/hardware/ngfxe-part-mem/tests/support/tiku.rs",
];

/// The sources read: Rust, TypeScript and JavaScript.
const SOURCES: [&str; 7] = [".rs", ".ts", ".tsx", ".mts", ".js", ".mjs", ".cjs"];

/// Where a test lives and its name, from a row's `test` (`path::name`).
fn test_of(test: &str) -> Option<(&str, &str)> {
    test.split_once("::")
        .filter(|(p, n)| !p.is_empty() && !n.trim().is_empty())
}

/// The words compiled.
fn words() -> Vec<(&'static str, Regex)> {
    WORDS
        .iter()
        .map(|(w, re)| (*w, Regex::new(&format!("(?i){re}")).expect("a valid pattern")))
        .collect()
}

/// A source with everything but its comments blanked (lines kept).
fn comments(path: &str, src: &str) -> String {
    let b = if path.ends_with(".rs") {
        lex::blank(src, |c| c == Class::Comment)
    } else {
        lex::blank_marked(src, &ts_comments(src), |comment| comment)
    };
    String::from_utf8_lossy(&b).into_owned()
}

/// The comments of one source that call something a copy: (line, the word's name), in order.
pub(crate) fn scan(words: &[(&'static str, Regex)], path: &str, src: &str) -> Vec<(usize, &'static str)> {
    let text = comments(path, src);
    let line_of = |i: usize| text[..i].bytes().filter(|&c| c == b'\n').count() + 1;
    let mut out: Vec<(usize, &'static str)> = words
        .iter()
        .flat_map(|(w, re)| re.find_iter(&text).map(move |m| (m.start(), *w)))
        .map(|(at, w)| (line_of(at), w))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether `src` (at `path`) holds the test `name`: a `#[test] fn` in Rust, an `it`/`test` of that title elsewhere.
pub(crate) fn has_test(path: &str, src: &str, name: &str) -> bool {
    if path.ends_with(".rs") {
        let code = lex::code_only(src);
        let Ok(re) = Regex::new(&format!(r"\bfn\s+{}\s*[<(]", regex::escape(name))) else {
            return false;
        };
        re.find_iter(&code).any(|m| {
            let before = &code[..m.start()];
            let item = before.rfind(['{', '}', ';']).map_or(before, |k| &before[k + 1..]);
            item.contains("#[test]") || item.contains("#[tokio::test")
        })
    } else {
        let Ok(re) = Regex::new(&format!(
            r#"\b(?:it|test)(?:\.\w+)?\s*\(\s*(?:"{0}"|'{0}'|`{0}`)"#,
            regex::escape(name)
        )) else {
            return false;
        };
        re.is_match(src)
    }
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let all: BTreeSet<String> = paths(root, Source::Worktree)?.into_iter().collect();
    let read = |p: &str| !p.starts_with("modules/") && SOURCES.iter().any(|e| p.ends_with(e));
    let texts: BTreeMap<String, String> = files_where(root, Source::Worktree, read)?
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let mut r = Report::new("check-copies");
    let hits = judge(&pol.copies, &all, &texts, UNTESTED, &mut r);
    r.note(format!(
        "{} sources read; {} rows, {} files whose copy has no test yet; {hits} comments calling something a copy",
        texts.len(),
        pol.copies.rows.len(),
        pol.copies.untested.len()
    ));
    Ok(r)
}

/// The findings: each row against the tree (`all`, the paths; `texts`, the sources read), each comment calling
/// something a copy against the rows; the count of such comments.
fn judge(
    c: &Copies,
    all: &BTreeSet<String>,
    texts: &BTreeMap<String, String>,
    closed: &[&str],
    r: &mut Report,
) -> usize {
    let known: BTreeSet<&str> = WORDS.iter().map(|(w, _)| *w).collect();
    let mut named: BTreeSet<&str> = BTreeSet::new();
    for row in &c.rows {
        let at = format!("[copies] `{}`", row.what);
        if row.places.len() < 2 {
            r.fail(format!("{at}: name both places (two files or more)"));
        }
        for p in &row.places {
            if !all.contains(p) {
                r.fail(format!("{at}: no file `{p}` (moved or gone: update the row)"));
            }
            named.insert(p);
        }
        match test_of(&row.test) {
            None => r.fail(format!(
                "{at}: `test` is `path::name`, the test that holds the places equal"
            )),
            Some((path, name)) => {
                named.insert(path);
                match texts.get(path) {
                    None => r.fail(format!("{at}: no source `{path}` for its test")),
                    Some(src) if !has_test(path, src, name) => r.fail(format!(
                        "{at}: `{path}` holds no test `{name}` (a copy with no test is a defect)"
                    )),
                    Some(_) => {}
                }
            }
        }
    }
    for s in &c.senses {
        for w in &s.words {
            if !known.contains(w.as_str()) {
                r.fail(format!(
                    "[copies] senses {:?}: no word `{w}` (the words: {known:?})",
                    s.globs
                ));
            }
        }
    }
    let words = words();
    let mut total = 0;
    let mut flagged: BTreeSet<&str> = BTreeSet::new();
    let untested: BTreeSet<&str> = c.untested.iter().map(|u| u.path.as_str()).collect();
    for (path, src) in texts {
        let other = |w: &str| {
            c.senses
                .iter()
                .any(|s| s.words.iter().any(|x| x == w) && any_glob(&s.globs, path))
        };
        let found: Vec<(usize, &'static str)> =
            scan(&words, path, src).into_iter().filter(|(_, w)| !other(w)).collect();
        if found.is_empty() {
            continue;
        }
        total += found.len();
        flagged.insert(path);
        if named.contains(path.as_str()) || untested.contains(path.as_str()) {
            continue;
        }
        for (line, w) in found {
            r.fail(format!(
                "{path}:{line}: a comment calls something a copy (`{w}`) and no [copies] row names the file -- a \
                 deliberate copy is a row with the test that holds it; another sense of the word is a `senses` row"
            ));
        }
    }
    for u in &c.untested {
        if !closed.contains(&u.path.as_str()) {
            r.fail(format!(
                "[copies] untested `{}`: joins the list -- a new copy comes with the test that holds it, as a row",
                u.path
            ));
        }
        if !all.contains(&u.path) {
            r.fail(format!(
                "[copies] untested `{}`: no such file (moved or gone: drop or move the row)",
                u.path
            ));
        } else if named.contains(u.path.as_str()) {
            r.fail(format!(
                "[copies] untested `{}`: a row names it now -- drop it from `untested`",
                u.path
            ));
        } else if !flagged.contains(u.path.as_str()) {
            r.fail(format!(
                "[copies] untested `{}`: no comment calls a copy there now -- drop the row",
                u.path
            ));
        }
    }
    total
}

/// The scopes `check-scopes` holds to the tree: the rows' files, the files listed untested, the senses' globs.
pub(crate) fn scopes(c: &Copies) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = Vec::new();
    for row in &c.rows {
        v.extend(row.places.iter().map(|p| (p.clone(), false)));
        if let Some((path, _)) = test_of(&row.test) {
            v.push((path.to_owned(), false));
        }
    }
    v.extend(c.untested.iter().map(|u| (u.path.clone(), false)));
    v.extend(c.senses.iter().flat_map(|s| s.globs.iter().map(|g| (g.clone(), true))));
    v
}

/// Negative controls: each word found in comments only, in Rust and in TypeScript, and the near misses not; a test
/// found by its name, and not without `#[test]`; a comment in an unnamed file, a row with a missing file or test, an
/// unknown word, an untested entry whose file calls nothing a copy and one the closed list does not hold each a
/// failure; a named file, an untested one and another sense each pass.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-copies --self-test");
    let words = words();
    let rs = "/// Mirrors `Ctx::run_due`.\n\
              const S: &str = \"mirrored in a string\";\n\
              // a structureState; in step with the reference\n\
              //! the timing engine kept in step\n\
              /* the node's wiring, restated */ fn mirror_x() {}\n\
              // which this keeps the tables in step with\n\
              // the script keeps them in step order\n";
    let got: Vec<(usize, &str)> = scan(&words, "a.rs", rs);
    let want = vec![(1, "mirror"), (4, "in step"), (5, "restate"), (6, "in step")];
    if got != want {
        r.fail(format!("the Rust scan: expected {want:?}, got {got:?}"));
    }
    let ts = "const a = \"// mirrored\"; // Mirrored from the core\nconst b = `restated`; /* restates it */\n";
    let got: Vec<(usize, &str)> = scan(&words, "a.ts", ts);
    let want = vec![(1, "mirror"), (2, "restate")];
    if got != want {
        r.fail(format!("the TypeScript scan: expected {want:?}, got {got:?}"));
    }
    let rust_test = "mod t {\n    #[test]\n    /// the two\n    fn held() {}\n    fn not_a_test() {}\n}\n";
    for (name, want) in [("held", true), ("not_a_test", false), ("gone", false)] {
        if has_test("t.rs", rust_test, name) != want {
            r.fail(format!("the Rust test `{name}`: expected {want}"));
        }
    }
    let ts_test = "describe(\"x\", () => {\n  it(\"holds the two equal\", () => {});\n});\n";
    if !has_test("t.test.ts", ts_test, "holds the two equal") || has_test("t.test.ts", ts_test, "x") {
        r.fail("the TypeScript test by its title");
    }
    let policy: Copies = match toml::from_str(
        r#"
rows = [
  { what = "a value", places = ["a/one.rs", "b/two.ts"], test = "t/held.rs::held" },
  { what = "no test", places = ["a/one.rs", "c/gone.rs"], test = "t/held.rs::not_a_test" },
  { what = "one place", places = ["a/one.rs"], test = "t/held.rs" },
]
untested = [{ path = "u/later.rs", why = "x" }, { path = "u/quiet.rs", why = "x" }, { path = "u/new.rs", why = "x" }]
senses = [{ globs = ["skin/**"], words = ["mirror", "reflected"], why = "x" }]
"#,
    ) {
        Ok(p) => p,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let texts: BTreeMap<String, String> = [
        ("a/one.rs", "// mirrored in b/two.ts\n"),
        ("b/two.ts", "// mirrors a/one.rs\n"),
        ("t/held.rs", rust_test),
        ("u/later.rs", "// kept in step with x\n"),
        ("u/quiet.rs", "// nothing\n"),
        ("u/new.rs", "// restated from x\n"),
        ("skin/ring.rs", "// a shape mirrored by its axis\n// restated here\n"),
        ("x/new.rs", "fn f() {}\n// Mirrors the die's own guards\n"),
    ]
    .into_iter()
    .map(|(p, s)| (p.to_owned(), s.to_owned()))
    .collect();
    let all: BTreeSet<String> = texts.keys().cloned().collect();
    let mut got = Report::new("x");
    let hits = judge(&policy, &all, &texts, &["u/later.rs", "u/quiet.rs"], &mut got);
    let want = [
        "[copies] `no test`: no file `c/gone.rs`",
        "[copies] `no test`: `t/held.rs` holds no test `not_a_test`",
        "[copies] `one place`: name both places",
        "[copies] `one place`: `test` is `path::name`",
        "no word `reflected`",
        "skin/ring.rs:2: a comment calls something a copy (`restate`)",
        "x/new.rs:2: a comment calls something a copy (`mirror`)",
        "untested `u/quiet.rs`: no comment calls a copy there now",
        "untested `u/new.rs`: joins the list",
    ];
    for w in want {
        if !got.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if got.failures.len() != want.len() {
        r.fail(format!("expected {} findings, got {:?}", want.len(), got.failures));
    }
    if hits != 6 {
        r.fail(format!("expected 6 comments calling a copy, got {hits}"));
    }
    r
}
