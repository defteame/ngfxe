// SPDX-License-Identifier: MPL-2.0

//! `check-homes`: a helper more than one crate needs has one home (`docs/architecture/repo-layout.md#shared-helpers`),
//! and the hand-written forms of one do not spread.
//!
//! `repo-policy.toml [homes]` names each hand pattern, the files it is looked for in and its homes, where it belongs.
//! Outside its homes it is counted by file (comments left out, strings kept) against [`BASELINE`], whose rows are the
//! tree's counts exactly: a file with more hits than its row, or hits and no row, fails, and so does a row above the
//! tree's count or with none left (`--list` prints the tree's rows). A pattern's rows together never pass its
//! [`CEILINGS`] total, so a row moved to a new file cannot carry a new site with it.
//!
//! **A new dependency says why**: an external row of the root manifest's `[workspace.dependencies]` carries a comment
//! (on the row, or heading the rows it stands in) saying why its home or our own code does not do the job and what it
//! adds to the web module. The rows that say nothing are the baseline's `dependencies`: one that says why leaves the
//! list, and no name joins it that [`QUIET_DEPENDENCIES`] does not hold.
//!
//! **What a family's phones share is taken by two of them** ([`shared`]): an item of a products crate's `src/shared/`
//! that fewer phones take is a finding.
//!
//! **Does not see**: a pattern written another way (a helper renamed, a loop's body on the next line); whether a
//! dependency's comment says why.

mod shared;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use regex::Regex;
use serde::Deserialize;

use crate::util::args::has;
use crate::util::lex::{self, Class};
use crate::util::policy::{self, Homes};
use crate::util::ratchet::Standing;
use crate::util::report::{Check, Print as _, Report};
use crate::util::tree::{Source, any_glob, files_where};

/// `check-homes`: its check and self-test as validate's rows.
pub(crate) const CHECK: Check = crate::util::report::check!("check-homes", check, self_test);

/// Today's counts outside the homes, by pattern and file.
pub(crate) const BASELINE: &str = "tools/xtask/homes-baseline.toml";

/// This check's own source, whose self-test spells every pattern.
const SELF: &str = "tools/xtask/src/checks/homes.rs";

/// Each pattern's most hits outside its homes, all files together: the counts when the baseline was set.
pub(crate) const CEILINGS: [(&str, usize); 8] = [
    ("crc32-table", 8),
    ("hex-loop", 47),
    ("system-time", 14),
    ("env-read", 60),
    ("git-command", 8),
    ("temp-dir-in-tests", 10),
    ("kept-file-write", 81),
    ("cfg-clippy", 0),
];

/// The external dependency rows that said nothing of why when the baseline was set: the baseline's `dependencies` may
/// only drop names from it.
pub(crate) const QUIET_DEPENDENCIES: &[&str] = &[
    "thiserror",
    "hashbrown",
    "miniz_oxide",
    "crc32fast",
    "md-5",
    "sha1",
    "sha2",
    "lzxd",
    "zip",
    "sevenz-rust2",
    "serde",
    "serde_json",
    "toml",
    "postcard",
    "syn",
    "quote",
    "proc-macro2",
    "clap",
    "anyhow",
    "crossbeam-channel",
    "rtrb",
    "cpal",
    "png",
    "zune-core",
    "directories",
    "wasm-bindgen-futures",
    "js-sys",
    "web-sys",
    "trybuild",
];

/// The baseline's rows.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Baseline {
    pub(crate) counts: Vec<Count>,
    /// The root manifest's external dependency rows that say nothing of why, by name.
    pub(crate) dependencies: Vec<String>,
}

/// A file's count of one pattern.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Count {
    pub(crate) pattern: String,
    pub(crate) path: String,
    pub(crate) hits: usize,
}

/// The hits: by pattern, by file, each hit's line.
type Hits = BTreeMap<String, BTreeMap<String, Vec<usize>>>;

/// A source with its comments blanked (lines kept), by its language's lexer ([`lex::classify_at`]).
fn without_comments(path: &str, src: &str) -> String {
    let b = lex::blank_marked(src, &lex::classify_at(path, src), |c| c != Class::Comment);
    String::from_utf8_lossy(&b).into_owned()
}

/// The lines of `src` (comments blanked) where `re` matches, in order.
pub(crate) fn scan(re: &Regex, path: &str, src: &str) -> Vec<usize> {
    let text = without_comments(path, src);
    let line_of = |i: usize| text[..i].bytes().filter(|&c| c == b'\n').count() + 1;
    re.find_iter(&text).map(|m| line_of(m.start())).collect()
}

/// The patterns compiled, by name; a pattern that does not compile is a finding.
fn compiled(h: &Homes, r: &mut Report) -> Vec<(String, Regex)> {
    let mut out = Vec::new();
    for p in &h.patterns {
        match Regex::new(&p.pattern) {
            Ok(re) => out.push((p.name.clone(), re)),
            Err(e) => r.fail(format!("[homes] `{}`: its pattern does not compile: {e}", p.name)),
        }
    }
    out
}

/// Every pattern's hits outside its homes over `texts` (path, source).
fn hits_of<'a>(h: &Homes, res: &[(String, Regex)], texts: impl Iterator<Item = (&'a str, &'a str)> + Clone) -> Hits {
    let mut out: Hits = BTreeMap::new();
    for (p, (name, re)) in h.patterns.iter().zip(res) {
        let by_file = out.entry(name.clone()).or_default();
        for (path, src) in texts.clone() {
            if any_glob(&p.files, path) && !any_glob(&p.homes, path) {
                let lines = scan(re, path, src);
                if !lines.is_empty() {
                    by_file.insert(path.to_owned(), lines);
                }
            }
        }
    }
    out
}

/// The findings and notes of the tree's hits against the baseline.
fn judge(h: &Homes, hits: &Hits, base: &Baseline, ceilings: &[(&str, usize)], r: &mut Report) {
    let names: BTreeSet<&str> = h.patterns.iter().map(|p| p.name.as_str()).collect();
    let mut rows: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for c in &base.counts {
        if !names.contains(c.pattern.as_str()) {
            r.fail(format!(
                "{BASELINE}: `{}` counts a pattern [homes] does not name",
                c.pattern
            ));
        }
        if rows.insert((c.pattern.as_str(), c.path.as_str()), c.hits).is_some() {
            r.fail(format!("{BASELINE}: `{}` in `{}` counted twice", c.pattern, c.path));
        }
    }
    for p in &h.patterns {
        let empty = BTreeMap::new();
        let by_file = hits.get(&p.name).unwrap_or(&empty);
        for (path, lines) in by_file {
            match Standing::of(lines.len(), rows.get(&(p.name.as_str(), path.as_str())).copied()) {
                Standing::Unlisted => {
                    for line in lines {
                        r.fail(format!(
                            "{path}:{line}: {} outside its home -- {} (a new site: take the helper from its home)",
                            p.name, p.why
                        ));
                    }
                }
                Standing::Grown(n) => r.fail(format!(
                    "{path}: {} {} hits, {n} counted -- a new site (lines {}): {}",
                    lines.len(),
                    p.name,
                    lines.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
                    p.why
                )),
                Standing::Shrunk(n) => r.fail(format!(
                    "{path}: {} {} hits, {n} counted -- lower its row in {BASELINE} (the counts only fall)",
                    lines.len(),
                    p.name
                )),
                Standing::Held => {}
            }
        }
        for ((pat, path), n) in &rows {
            if *pat == p.name && !by_file.contains_key(*path) {
                r.fail(format!(
                    "{BASELINE}: `{pat}` in `{path}` counted {n}, none found -- drop the row"
                ));
            }
        }
        let total: usize = rows.iter().filter(|((pat, _), _)| *pat == p.name).map(|(_, n)| n).sum();
        match ceilings.iter().find(|(name, _)| *name == p.name) {
            None => r.fail(format!(
                "[homes] `{}`: no ceiling in the check (a new pattern starts at today's total)",
                p.name
            )),
            Some((_, most)) if total > *most => r.fail(format!(
                "{BASELINE}: `{}` counts {total} in all, above its ceiling of {most} (a new site moved into the list)",
                p.name
            )),
            Some(_) => {}
        }
    }
}

/// The external rows of a manifest's `[workspace.dependencies]` (a row with no `path`) with no comment: none at the
/// row's end, and none heading the rows it stands in (a comment line, then rows with none of their own). A comment line
/// with `----` in it divides the table and heads nothing.
pub(crate) fn unexplained(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut inside, mut headed) = (false, false);
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[workspace.dependencies]";
            headed = false;
        } else if !inside {
        } else if t.is_empty() {
            headed = false;
        } else if let Some(c) = t.strip_prefix('#') {
            headed = !c.contains("----");
        } else if let Some((name, row)) = t.split_once('=') {
            let commented = row.split('"').step_by(2).any(|outside| outside.contains('#'));
            let internal = row.split('"').step_by(2).any(|outside| outside.contains("path"));
            if commented {
                headed = false;
            } else if !headed && !internal {
                out.push(name.trim().to_owned());
            }
        }
    }
    out
}

/// The findings of the manifest's rows that say nothing against the baseline's list.
fn judge_dependencies(found: &[String], base: &Baseline, quiet: &[&str], r: &mut Report) {
    for name in found {
        if !base.dependencies.contains(name) {
            r.fail(format!(
                "Cargo.toml: `{name}`: a new dependency row says why its home or our own code does not do the job, and \
                 what it adds to the web module (a comment on the row)"
            ));
        }
    }
    for name in &base.dependencies {
        if !found.contains(name) {
            r.fail(format!(
                "{BASELINE}: dependency `{name}` says why now, or is gone -- drop it from the list"
            ));
        }
        if !quiet.contains(&name.as_str()) {
            r.fail(format!(
                "{BASELINE}: dependency `{name}` joins the list -- a new dependency row says why it is there instead"
            ));
        }
    }
}

/// The baseline file, read.
fn baseline(root: &Path) -> Result<Baseline> {
    let text = std::fs::read_to_string(root.join(BASELINE)).with_context(|| format!("cannot read {BASELINE}"))?;
    toml::from_str(&text).with_context(|| format!("{BASELINE} does not parse"))
}

/// Today's hits outside the homes, and the findings of any pattern that does not compile.
fn today(root: &Path, r: &mut Report) -> Result<(std::sync::Arc<policy::Policy>, Hits)> {
    let pol = policy::load(root)?;
    let h = &pol.homes;
    let res = compiled(h, r);
    let read = |p: &str| !p.starts_with("modules/") && p != SELF && h.patterns.iter().any(|x| any_glob(&x.files, p));
    let texts: Vec<(String, String)> = files_where(root, Source::Worktree, read)?
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let hits = hits_of(h, &res, texts.iter().map(|(p, s)| (p.as_str(), s.as_str())));
    Ok((pol, hits))
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-homes");
    let (pol, hits) = today(root, &mut r)?;
    let base = baseline(root)?;
    judge(&pol.homes, &hits, &base, &CEILINGS, &mut r);
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).context("cannot read Cargo.toml")?;
    judge_dependencies(&unexplained(&manifest), &base, QUIET_DEPENDENCIES, &mut r);
    shared::check(root, &mut r)?;
    let total: usize = hits.values().flat_map(|f| f.values()).map(Vec::len).sum();
    r.note(format!(
        "{} patterns; {total} hits outside their homes",
        pol.homes.patterns.len()
    ));
    Ok(r)
}

/// `check-homes [--list] [--self-test]`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if let Some(other) = rest.iter().find(|a| !matches!(a.as_str(), "--list" | "--self-test")) {
        anyhow::bail!("check-homes: unknown option `{other}` (--list, --self-test)");
    }
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    if has(rest, "--list") {
        let mut r = Report::new("check-homes --list");
        let (_, hits) = today(root, &mut r)?;
        println!("counts = [");
        for (pattern, by_file) in &hits {
            for (path, lines) in by_file {
                println!(
                    "  {{ pattern = \"{pattern}\", path = \"{path}\", hits = {} }},",
                    lines.len()
                );
            }
        }
        println!("]");
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).context("cannot read Cargo.toml")?;
        println!("dependencies = [");
        for name in unexplained(&manifest) {
            println!("  \"{name}\",");
        }
        println!("]");
        return Ok(r.print());
    }
    Ok(check(root)?.print())
}

/// The scopes `check-homes` holds to the tree: each pattern's files and homes, the baseline and the shared modules.
pub(crate) fn scopes(h: &Homes) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = h
        .patterns
        .iter()
        .flat_map(|p| p.files.iter().chain(&p.homes).map(|g| (g.clone(), true)))
        .collect();
    v.push((BASELINE.to_owned(), false));
    v.push((shared::SCOPE.to_owned(), true));
    v
}

/// Negative controls: a pattern found in code and strings and not in comments, in Rust and in TypeScript, and not in
/// its home or outside its files; against a baseline, an unlisted file, a grown count, a shrunk count, a spent row, a
/// row of no pattern, a row counted twice, a pattern with no ceiling and a total above its ceiling each fail; a
/// dependency row with no comment found, one with its own or under a heading not; an unlisted one, a listed one that
/// says why now and a name the quiet list does not hold each fail; and the shared items' ([`shared::self_test`]).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-homes --self-test");
    let h: Homes = match toml::from_str(
        r#"
patterns = [
  { name = "git", pattern = 'Command::new\(\s*"git"\s*\)', files = ["**/*.rs"], homes = ["x/process.rs"], why = "git through `git_in`" },
  { name = "crc", pattern = '(?i)0xedb8_?8320', files = ["**/*.rs", "**/*.ts"], homes = [], why = "CRC-32 from its home" },
]
"#,
    ) {
        Ok(h) => h,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let mut fixture_report = Report::new("x");
    let res = compiled(&h, &mut fixture_report);
    let texts = [
        (
            "a/one.rs",
            "let c = Command::new(\"git\");\n// Command::new(\"git\") in a comment\nconst T: u32 = 0xEDB8_8320;\n",
        ),
        (
            "a/two.rs",
            "let c = Command::new( \"git\" );\nlet d = Command::new(\"git\");\n",
        ),
        (
            "a/three.rs",
            "fn f() {}\nlet c = std::process::Command::new(\"git\");\n",
        ),
        ("x/process.rs", "let c = Command::new(\"git\");\n"),
        (
            "web/crc.ts",
            "// 0xedb88320 in a comment\nc = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;\n",
        ),
        ("web/page.mjs", "c = 0xedb88320;\n"),
    ];
    let hits = hits_of(&h, &res, texts.iter().map(|(p, s)| (*p, *s)));
    let got = |pat: &str, path: &str| hits.get(pat).and_then(|f| f.get(path)).cloned().unwrap_or_default();
    for (pat, path, want) in [
        ("git", "a/one.rs", vec![1]),
        ("git", "a/two.rs", vec![1, 2]),
        ("git", "a/three.rs", vec![2]),
        ("git", "x/process.rs", vec![]),
        ("crc", "a/one.rs", vec![3]),
        ("crc", "web/crc.ts", vec![2]),
        ("crc", "web/page.mjs", vec![]),
    ] {
        if got(pat, path) != want {
            r.fail(format!(
                "{pat} in {path}: expected lines {want:?}, got {:?}",
                got(pat, path)
            ));
        }
    }
    let base: Baseline = match toml::from_str(
        r#"
dependencies = ["listed", "explained"]
counts = [
  { pattern = "git", path = "a/one.rs", hits = 1 },
  { pattern = "git", path = "a/two.rs", hits = 1 },
  { pattern = "git", path = "a/three.rs", hits = 3 },
  { pattern = "git", path = "a/gone.rs", hits = 1 },
  { pattern = "crc", path = "a/one.rs", hits = 1 },
  { pattern = "crc", path = "a/one.rs", hits = 1 },
  { pattern = "nope", path = "a/one.rs", hits = 1 },
]
"#,
    ) {
        Ok(b) => b,
        Err(e) => {
            r.fail(format!("the baseline fixture does not parse: {e}"));
            return r;
        }
    };
    let mut j = Report::new("x");
    judge(&h, &hits, &base, &[("git", 6)], &mut j);
    let failures = [
        "a/two.rs: 2 git hits, 1 counted -- a new site (lines 1, 2)",
        "web/crc.ts:2: crc outside its home",
        "`crc` in `a/one.rs` counted twice",
        "`nope` counts a pattern [homes] does not name",
        "a/three.rs: 1 git hits, 3 counted -- lower its row",
        "`git` in `a/gone.rs` counted 1, none found -- drop the row",
        "[homes] `crc`: no ceiling in the check",
    ];
    for w in failures {
        if !j.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if j.failures.len() != failures.len() {
        r.fail(format!("expected {} findings, got {:?}", failures.len(), j.failures));
    }
    let mut over = Report::new("x");
    judge(&h, &hits, &base, &[("git", 5), ("crc", 2)], &mut over);
    if !over
        .failures
        .iter()
        .any(|f| f.contains("`git` counts 6 in all, above its ceiling of 5"))
    {
        r.fail(format!(
            "a total above its ceiling is not a finding: {:?}",
            over.failures
        ));
    }
    let manifest = "[workspace.dependencies]\n# ---- internal ----\nngfxe-a = { path = \"a\" }\n\
                    # ---- external ----\nlisted = \"1\"\nnew = { version = \"1\", features = [\"x\"] }\n\
                    hashed = \"1\" # why it is here\nalso = \"1\"\n# the relay's runtime\ntokio = \"1\"\nhyper = \"1\"\n\
                    url = \"2\" # its own\nexplained = \"1\" # now it says\nquote = \"#1\"\n\n[workspace.lints]\nx = \"1\"\n";
    let found = unexplained(manifest);
    if found != ["listed", "new", "also", "quote"] {
        r.fail(format!(
            "the rows that say nothing: expected [listed, new, also, quote], got {found:?}"
        ));
    }
    let mut d = Report::new("x");
    judge_dependencies(&found, &base, &["listed"], &mut d);
    let want = [
        "`new`: a new dependency row says why",
        "`also`: a new dependency",
        "`quote`: a new dependency",
        "dependency `explained` says why now",
        "dependency `explained` joins the list",
    ];
    for w in want {
        if !d.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if d.failures.len() != want.len() {
        r.fail(format!("the dependency rows: {:?}", d.failures));
    }
    let mut bad = Report::new("x");
    let broken: Homes =
        toml::from_str(r#"patterns = [{ name = "b", pattern = "(", files = ["**"], homes = [], why = "x" }]"#)
            .unwrap_or_else(|_| Homes { patterns: Vec::new() });
    compiled(&broken, &mut bad);
    if !bad
        .failures
        .iter()
        .any(|f| f.contains("[homes] `b`: its pattern does not compile"))
    {
        r.fail(format!(
            "a pattern that does not compile is not a finding: {:?}",
            bad.failures
        ));
    }
    shared::self_test(&mut r);
    r
}
