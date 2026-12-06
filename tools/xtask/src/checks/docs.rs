// SPDX-License-Identifier: MPL-2.0

//! `check-docs`: what a living document points at exists.
//!
//! Living documents are every Markdown file of the tree, the two submodules' included. The rules:
//!
//! | Rule | What it holds | Where |
//! |---|---|---|
//! | `link` | a relative link's target is a file or folder of the tree (no scheme, not `mailto:`); inline links (`[text](target)`, `[text](<target>)`) and reference definitions (`[label]: target`) are both read | every living document |
//! | `fragment` | a link's `#fragment` into a Markdown file — the document's own, or another's — is a heading of it (the pages' renderer's slug: lower case, punctuation dropped, spaces as hyphens, a repeated heading numbered) or an anchor it writes (`<a id="…">`) | every living document |
//! | `path` | a code span that is a path of the repository exists: one that starts with a top-level folder (`src/…`, `docs/…`, `tools/xtask/src/…`), or with `src/`, `tests/`, `benches/` or `examples/` inside a package — a crate's or a web package's, **any** of them: a README writes "`ngfxe-emu-machine`'s `tests/toy_phone.rs`" and an architecture page `src/modelled.rs` of the crate it is describing. A line number after it (`a.rs:42`) is no part of the path; a path git ignores is a build's output and passes; a path under a retired name is `check-residue`'s to count | the living documents but the documents of record, and the Rust sources' doc comments (`///`, `//!`) |
//! | `name` | a code span that is `ngfxe-<name>` names a crate of the workspace, one of its programs, or a name the documents that define names write (the catalog's hardware inventory and its overview: the designed crates), or a retired one (`[retired_names]`: `check-residue`'s to count) | the same |
//! | `leaves`, `submodule` | a relative link stays inside its own repository: a submodule's page never climbs out of it, ngfxe's page never goes into a submodule (each is published alone; [`repos`]) | every living document |
//! | `url` | a link to one of the three repositories' public pages (`<repository>/blob/main/<path>`) names a file or folder of the mounted tree, and a heading or anchor of a Markdown page | every living document |
//! | `anchor` | a source file's `<page>.md#<anchor>` names a heading or anchor of that page | every source file (by its extension) |
//!
//! **The documents of record** (`check-residue`'s list: the changelog, the Python tools' defects) cite files and crates
//! as they were: the `path` and `name` rules do not read them; their links and fragments are held like any page's.
//!
//! **A Rust source's doc comments** are held to the `path` rule as a page is. Their crate names, plain comments (`//`)
//! and the code are not read, and a source's finding is never listed: it is corrected.
//!
//! **What the `fragment`, `path` and `name` rules find is listed** in `repo-policy.toml [docs] allow` (a file, its
//! count, the change that corrects it) and judged as `[chip_names]`' list is: a finding in a file without a row, more
//! than a row says, fewer (lower the row) or none (drop the row) each fail, so the list is exact and only shrinks; a
//! document with no row is held strictly. `--list` prints the rows, `--report` every listed finding.
//!
//! **Does not see**: a path written outside a code span or with a placeholder in it (`src/<product>/libs/<group>/`,
//! `tests/*.rs`); a relative path that begins `./` or `../` (an import's specifier as often as a file); which package a
//! package-relative path is meant in (it passes when some package has it); what a path's file says; a span that names
//! a module, a type or a function.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};

use crate::util::args::has;
use crate::util::policy::{self, DocAllow};
use crate::util::ratchet::{Stale, Standing, stale};
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-docs`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-docs", check, self_test);

pub(crate) mod repos;

/// The source files the `anchor` rule reads, by extension: text whose comments or strings point at a page's section.
const SOURCES: [&str; 13] = [
    "rs", "ts", "tsx", "js", "mjs", "cjs", "toml", "yaml", "yml", "sh", "py", "html", "css",
];

/// Every link target of a Markdown text with its line number (inline code spans and fenced blocks are skipped).
pub(crate) fn links(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (no, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if let Some(t) = reference_definition(line) {
            out.push((no + 1, t));
            continue;
        }
        // drop inline code spans
        let mut clean = String::with_capacity(line.len());
        let mut in_code = false;
        for ch in line.chars() {
            if ch == '`' {
                in_code = !in_code;
                continue;
            }
            if !in_code {
                clean.push(ch);
            }
        }
        let b = clean.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            if b[i] == b']' && b[i + 1] == b'(' {
                let start = i + 2;
                let mut depth = 1;
                let mut j = start;
                while j < b.len() {
                    match b[j] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                let inner = clean[start..j.min(clean.len())].trim();
                let target = if let Some(rest) = inner.strip_prefix('<') {
                    rest.split('>').next().unwrap_or_default()
                } else {
                    inner.split_whitespace().next().unwrap_or_default() // drop a "title"
                };
                out.push((no + 1, target.to_owned()));
                i = j;
            } else {
                i += 1;
            }
        }
    }
    out
}

/// `[label]: target` (up to three spaces of indentation; the target looks like a path or URL).
pub(crate) fn reference_definition(line: &str) -> Option<String> {
    let t = line.trim_start();
    if line.len() - t.len() > 3 || !t.starts_with('[') {
        return None;
    }
    let close = t.find("]:")?;
    let rest = t[close + 2..].trim();
    let target = if let Some(r) = rest.strip_prefix('<') {
        r.split('>').next()?.to_owned()
    } else {
        rest.split_whitespace().next()?.to_owned()
    };
    let plausible = (target.contains('/') || target.contains('.'))
        && !target.starts_with(['"', '\'', '*', '`'])
        && rest
            .split_whitespace()
            .nth(1)
            .is_none_or(|w| w.starts_with(['"', '\'', '(']));
    plausible.then_some(target)
}

/// Whether a link's target is no file of the tree for the `link` rule: the document's own anchor, another scheme's,
/// a mail address.
pub(crate) fn is_external(t: &str) -> bool {
    t.is_empty() || t.starts_with('#') || t.contains("://") || t.starts_with("mailto:") || t.starts_with("sandbox:")
}

/// The documents that define names: a crate name one of them writes is a name of record — designed, or retired.
pub(crate) const NAMES_OF_RECORD: [&str; 2] = [crate::r#gen::emulation::HARDWARE, crate::r#gen::emulation::DESIGNED];

/// The folders a package-relative path begins with.
const IN_A_PACKAGE: [&str; 4] = ["src", "tests", "benches", "examples"];

/// The inline code spans of a Markdown text with their line numbers (fenced blocks skipped; a span is what stands
/// between two backticks of one line).
pub(crate) fn spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (no, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        out.extend(line.split('`').skip(1).step_by(2).map(|s| (no + 1, s)));
    }
    out
}

/// The inline code spans of a Rust source's doc comments (`///` and `//!` lines, Markdown themselves) with their line
/// numbers: a fenced block inside them skipped, a plain comment (`//`, `////`) and the code not read.
pub(crate) fn doc_spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (no, line) in text.lines().enumerate() {
        let t = line.trim_start();
        let Some(doc) = t
            .strip_prefix("//!")
            .or_else(|| t.strip_prefix("///").filter(|d| !d.starts_with('/')))
        else {
            continue;
        };
        if doc.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        out.extend(doc.split('`').skip(1).step_by(2).map(|s| (no + 1, s)));
    }
    out
}

/// The anchor a heading's text gets from the pages' renderer: its Markdown taken off (a code span's backticks, a
/// link's target), lower case, every character but letters, digits, `-`, `_` and spaces dropped, spaces as hyphens.
pub(crate) fn slug(heading: &str) -> String {
    // a link `[text](target)` is its text
    let mut plain = String::with_capacity(heading.len());
    let mut rest = heading;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|k| k + open) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|k| k + close) else {
            break;
        };
        plain.push_str(&rest[..open]);
        plain.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    plain.push_str(rest);
    plain
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .map(|c| if c == ' ' { '-' } else { c })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The anchors of a Markdown text: each heading's [`slug`] (a repeated one numbered `-1`, `-2`, …) and the ids it
/// writes itself (`id="…"`, `name="…"` of an HTML tag).
pub(crate) fn anchors(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let hashes = t.len() - t.trim_start_matches('#').len();
        if (1..=6).contains(&hashes) && line.len() - t.len() <= 3 && t[hashes..].starts_with(' ') {
            let s = slug(t[hashes..].trim().trim_end_matches('#'));
            let n = seen.entry(s.clone()).or_insert(0);
            out.insert(if *n == 0 { s } else { format!("{s}-{n}") });
            *n += 1;
        }
        for key in ["id=\"", "name=\""] {
            let mut rest = line;
            while let Some(at) = rest.find(key) {
                rest = &rest[at + key.len()..];
                if let Some(end) = rest.find('"') {
                    out.insert(rest[..end].to_owned());
                }
            }
        }
    }
    out
}

/// `rel` from `base` (both `/`-separated, relative to the root), `.` and `..` resolved; `None` when it leaves the root.
fn joined(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for c in rel.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some(parts.join("/"))
}

/// What the tree has, for the `path` and `name` rules.
#[derive(Default)]
pub(crate) struct Tree {
    /// The tracked files, and every folder that holds one.
    pub(crate) files: BTreeSet<String>,
    pub(crate) dirs: BTreeSet<String>,
    /// The folders that hold a package: a crate's (`Cargo.toml`) or a web package's (`package.json`).
    pub(crate) packages: Vec<String>,
    /// The names a `ngfxe-<name>` span may carry: the workspace's crates and programs, the names of record.
    pub(crate) names: BTreeSet<String>,
    /// The retired names (`[retired_names]`): a path under one is `check-residue`'s to count.
    pub(crate) retired: BTreeSet<String>,
}

impl Tree {
    /// The tree of `paths`, with `names` and the `retired` ones as given.
    pub(crate) fn of(paths: &[String], names: BTreeSet<String>, retired: BTreeSet<String>) -> Tree {
        let mut t = Tree {
            names,
            retired,
            ..Tree::default()
        };
        for p in paths {
            let mut at = p.as_str();
            while let Some((dir, _)) = at.rsplit_once('/') {
                if !t.dirs.insert(dir.to_owned()) {
                    break;
                }
                at = dir;
            }
            if let Some((dir, file)) = p.rsplit_once('/')
                && matches!(file, "Cargo.toml" | "package.json")
                && !dir.starts_with(crate::checks::layers::NOT_PACKAGES)
            {
                t.packages.push(dir.to_owned());
            }
            t.files.insert(p.clone());
        }
        t
    }

    fn has(&self, path: &str) -> bool {
        let path = path.trim_end_matches('/');
        self.files.contains(path) || self.dirs.contains(path)
    }

    /// Whether a path is under a retired name: a piece of it is a retired crate's name, or it is a retired folder's
    /// path or inside it.
    fn retired_path(&self, path: &str) -> bool {
        path.split('/').any(|piece| self.retired.contains(piece))
            || self.retired.iter().any(|n| {
                n.contains('/')
                    && path
                        .strip_prefix(n.as_str())
                        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
            })
    }

    /// Whether the first piece of a path is a top-level folder or file of the tree.
    fn top_level(&self, first: &str) -> bool {
        self.dirs.contains(first) || self.files.contains(first)
    }
}

/// The path a code span is, if it is one: its line number and a closing `/` off. Not a path: a span
/// with anything but a path's characters (a placeholder, a glob, a space), without a `/`, or whose first piece is
/// neither a top-level entry of the tree nor a package's folder.
pub(crate) fn path_span<'a>(span: &'a str, tree: &Tree) -> Option<&'a str> {
    let mut s = span.trim();
    // `a.rs:42`, `a.rs:42-45`, `a.rs:42:7`
    if let Some((before, after)) = s.split_once(':') {
        let numbers = !after.is_empty()
            && after
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | ',' | ':'));
        if !numbers {
            return None;
        }
        s = before;
    }
    let s = s.trim_end_matches('/');
    let path_chars = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/');
    if s.is_empty() || !s.chars().all(path_chars) || !s.contains('/') {
        return None;
    }
    let first = s.split('/').next().unwrap_or_default();
    (first != "." && first != ".." && (tree.top_level(first) || IN_A_PACKAGE.contains(&first))).then_some(s)
}

/// Whether a path a document writes exists: from the root, from the document's folder, or — a
/// package-relative one — in some package.
pub(crate) fn resolves(path: &str, doc: &str, tree: &Tree) -> bool {
    if tree.has(path) {
        return true;
    }
    let dir = doc.rsplit_once('/').map_or("", |(d, _)| d);
    if joined(dir, path).is_some_and(|p| tree.has(&p)) {
        return true;
    }
    let first = path.split('/').next().unwrap_or_default();
    IN_A_PACKAGE.contains(&first) && tree.packages.iter().any(|d| tree.has(&format!("{d}/{path}")))
}

/// Whether a code span is a crate's name as the tree writes them: `ngfxe-<name>`, lower case.
pub(crate) fn crate_span(span: &str) -> bool {
    span.strip_prefix("ngfxe-").is_some_and(|rest| {
        !rest.is_empty()
            && !rest.ends_with('-')
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

/// Every `ngfxe-<name>` a text writes (a name's characters; a closing hyphen is a prefix, `ngfxe-part-`, not a name).
pub(crate) fn names_in(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("ngfxe-") {
        let end = rest[at..]
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
            .map_or(rest.len(), |k| k + at);
        let name = rest[at..end].trim_end_matches('-');
        if name.len() > "ngfxe-".len() {
            out.insert(name.to_owned());
        }
        rest = &rest[end.max(at + 1)..];
    }
    out
}

/// One finding of the `fragment`, `path` or `name` rule.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) line: usize,
    pub(crate) what: String,
}

/// The `path` finding of one code span written in `doc`, if it is a path the tree does not have (`ignored`: the
/// missing paths git ignores — a build's outputs).
fn path_finding(doc: &str, line: usize, span: &str, tree: &Tree, ignored: &BTreeSet<String>) -> Option<Finding> {
    let path = path_span(span, tree)?;
    (!resolves(path, doc, tree) && !ignored.contains(path) && !tree.retired_path(path)).then(|| Finding {
        line,
        what: format!("path: `{span}` is no file or folder of the tree"),
    })
}

/// The `path` and `name` findings of one document (not a document of record's): each code span that is a path the
/// tree does not have (`ignored`: the missing paths git ignores — a build's outputs), or a crate name nobody defines.
pub(crate) fn span_findings(doc: &str, text: &str, tree: &Tree, ignored: &BTreeSet<String>) -> Vec<Finding> {
    let mut out = Vec::new();
    for (line, span) in spans(text) {
        if path_span(span, tree).is_some() {
            out.extend(path_finding(doc, line, span, tree, ignored));
        } else if crate_span(span) && !tree.names.contains(span) {
            out.push(Finding {
                line,
                what: format!(
                    "name: `{span}` is no crate or program of the workspace, no name the catalog's hardware inventory \
                     or its overview writes, and no retired one"
                ),
            });
        }
    }
    out
}

/// The `path` findings of one Rust source (not a document of record's): each code span of its doc comments
/// ([`doc_spans`]) that is a path the tree does not have, as [`span_findings`] reads a document's.
pub(crate) fn doc_comment_findings(file: &str, text: &str, tree: &Tree, ignored: &BTreeSet<String>) -> Vec<Finding> {
    doc_spans(text)
        .into_iter()
        .filter_map(|(line, span)| path_finding(file, line, span, tree, ignored))
        .collect()
}

/// The `fragment` findings of one document: each relative link into a Markdown file whose fragment is not one of that
/// file's anchors. `anchors_of`: a Markdown file's anchors by its path (`None`: not a file of the tree — the `link`
/// rule's finding).
pub(crate) fn fragment_findings(
    doc: &str,
    text: &str,
    anchors_of: &mut dyn FnMut(&str) -> Option<BTreeSet<String>>,
) -> Vec<Finding> {
    let dir = doc.rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = Vec::new();
    for (line, target) in links(text) {
        // the document's own anchor (`#here`) is read; any other target the `link` rule passes over is not
        if is_external(&target) && !target.starts_with('#') {
            continue;
        }
        let Some((path, fragment)) = target.split_once('#') else {
            continue;
        };
        let file = if path.is_empty() {
            Some(doc.to_owned())
        } else {
            joined(dir, &path.replace("%20", " "))
        };
        let Some(file) = file.filter(|f| f.ends_with(".md")) else {
            continue;
        };
        let Some(have) = anchors_of(&file) else { continue };
        if !fragment.is_empty() && !have.contains(fragment) && !have.contains(&fragment.to_lowercase()) {
            out.push(Finding {
                line,
                what: format!("fragment: `{target}`: `#{fragment}` is no heading or anchor of {file}"),
            });
        }
    }
    out
}

/// What the three listed rules found, against `[docs] allow`.
#[derive(Default)]
pub(crate) struct Outcome {
    /// What fails: a finding beyond the list, a row behind it, a mistake in the list.
    pub(crate) failures: Vec<String>,
    /// Every finding by document.
    pub(crate) by_file: BTreeMap<String, Vec<Finding>>,
}

/// The findings by document against the allow rows, by the one judge of a shrinking list ([`Standing`]). `read`: the
/// living documents.
pub(crate) fn judge(allow: &[DocAllow], by_file: BTreeMap<String, Vec<Finding>>, read: &BTreeSet<String>) -> Outcome {
    let mut failures = Vec::new();
    let lines = |f: &[Finding]| {
        let mut l: Vec<usize> = f.iter().map(|x| x.line).collect();
        l.dedup();
        l.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    };
    for (path, found) in &by_file {
        let listed = allow.iter().find(|a| &a.path == path).map(|a| a.hits);
        match Standing::of(found.len(), listed) {
            Standing::Unlisted => {
                failures.extend(found.iter().map(|f| format!("{path}:{}: {}", f.line, f.what)));
            }
            Standing::Grown(listed) => failures.push(format!(
                "{path}: {} dangling references, {listed} listed -- a new one (they are at lines {}; `cargo xtask \
                 check-docs --report` prints each)",
                found.len(),
                lines(found)
            )),
            Standing::Shrunk(listed) => failures.push(format!(
                "{path}: {} dangling references, {listed} listed -- lower the row's count in repo-policy.toml [docs] \
                 (the list only shrinks)",
                found.len()
            )),
            Standing::Held => {}
        }
    }
    let mut seen = BTreeSet::new();
    for a in allow {
        let at = format!("[docs] allow `{}`", a.path);
        if !seen.insert(&a.path) {
            failures.push(format!("{at}: listed twice"));
        }
        if let Some(Stale::Gone(s) | Stale::Spent(s)) = stale(
            &at,
            &a.path,
            a.hits,
            read,
            &by_file,
            ("no living document", "dangling references"),
        ) {
            failures.push(s);
        }
    }
    Outcome { failures, by_file }
}

/// The paths of `missing` that git ignores (a path as written, and as a folder): a build's outputs.
fn ignored(root: &Path, missing: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let asked: Vec<String> = missing.iter().flat_map(|p| [p.clone(), format!("{p}/")]).collect();
    for chunk in asked.chunks(200) {
        let got = std::process::Command::new("git")
            .args(["check-ignore", "--no-index", "--"])
            .args(chunk)
            .current_dir(root)
            .output();
        // exit 1: none of them is ignored
        if let Ok(got) = got {
            for line in String::from_utf8_lossy(&got.stdout).lines() {
                out.insert(line.trim_end_matches('/').to_owned());
            }
        }
    }
    out
}

/// `cargo xtask check-docs [--list] [--report] | --self-test`: `--list` prints the rows of `[docs] allow`, `--report`
/// every listed finding.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    let (r, outcome) = check_both(root)?;
    if has(rest, "--list") {
        util::ratchet::print_rows(&outcome.by_file);
    }
    if has(rest, "--report") {
        for (path, found) in &outcome.by_file {
            for f in found {
                println!("check-docs: report: {path}:{}: {}", f.line, f.what);
            }
        }
    }
    Ok(r.print())
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    Ok(check_both(root)?.0)
}

/// [`check`] with what the listed rules found, for the command's lists.
fn check_both(root: &Path) -> Result<(Report, Outcome)> {
    let mut r = Report::new("check-docs");
    let pol = policy::load(root)?;
    let paths = util::tree::paths(root, Source::Worktree)?;
    // the names a crate span may carry
    let mut names: BTreeSet<String> = BTreeSet::new();
    for m in &util::workspace::load(root)?.members {
        names.insert(m.name.clone());
        names.extend(
            m.targets
                .iter()
                .filter(|t| t.kinds.iter().any(|k| k == "bin"))
                .map(|t| t.name.clone()),
        );
    }
    for doc in NAMES_OF_RECORD {
        let text = std::fs::read_to_string(root.join(doc)).with_context(|| format!("cannot read {doc}"))?;
        names.extend(names_in(&text));
    }
    let retired: BTreeSet<String> = pol.retired_names.names.iter().map(|n| n.name.clone()).collect();
    names.extend(retired.iter().cloned());
    let tree = Tree::of(&paths, names, retired);
    let docs: Vec<(&String, String)> = paths
        .iter()
        .filter(|p| p.ends_with(".md"))
        .filter_map(|p| Some((p, std::fs::read_to_string(root.join(p)).ok()?)))
        .collect();
    let read: BTreeSet<String> = docs.iter().map(|(p, _)| (*p).clone()).collect();
    let mut cache: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut anchors_of = |file: &str| -> Option<BTreeSet<String>> {
        cache
            .entry(file.to_owned())
            .or_insert_with(|| std::fs::read_to_string(root.join(file)).ok().map(|t| anchors(&t)))
            .clone()
    };
    // the source files: a pointer at a page's section in any, the paths a Rust source's doc comments write
    let source = |p: &str| p.rsplit_once('.').is_some_and(|(_, ext)| SOURCES.contains(&ext));
    let sources: Vec<(String, String)> = util::tree::files_where(root, Source::Worktree, source)?
        .into_iter()
        .filter(|f| !util::tree::binary(&f.data))
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let documented = |p: &str| p.ends_with(".rs") && crate::checks::residue::scanned(p);
    // the paths the documents and the doc comments write that the tree does not have: those git ignores are builds'
    // outputs
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let written = docs
        .iter()
        .filter(|(p, _)| crate::checks::residue::scanned(p))
        .map(|(p, text)| (p.as_str(), spans(text)))
        .chain(
            sources
                .iter()
                .filter(|(p, _)| documented(p))
                .map(|(p, text)| (p.as_str(), doc_spans(text))),
        );
    for (p, spans) in written {
        missing.extend(
            spans
                .into_iter()
                .filter_map(|(_, span)| path_span(span, &tree))
                .filter(|path| !resolves(path, p, &tree))
                .map(str::to_owned),
        );
    }
    let ignored = ignored(root, &missing);
    let repos = util::repos::Repos::of(root);
    let (mut links_checked, mut spans_read) = (0, 0);
    let mut by_file: BTreeMap<String, Vec<Finding>> = BTreeMap::new();
    for (p, text) in &docs {
        let dir = Path::new(p.as_str())
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let dir_str = p.rsplit_once('/').map_or("", |(d, _)| d);
        let mut crossings = Vec::new();
        for (line, target) in links(text) {
            // one of the three repositories' public pages: the mounted tree's file, and its anchor
            if let Some((local, fragment)) = repos.local_of(&target) {
                links_checked += 1;
                if !tree.has(&local) {
                    r.fail(format!(
                        "{p}:{line}: broken link `{target}`: {local} is no file or folder of the tree"
                    ));
                } else if let Some(f) = fragment.filter(|f| !f.is_empty() && local.ends_with(".md"))
                    && let Some(have) = anchors_of(&local)
                    && !have.contains(&f)
                    && !have.contains(&f.to_lowercase())
                {
                    r.fail(format!(
                        "{p}:{line}: broken link `{target}`: `#{f}` is no heading or anchor of {local}"
                    ));
                }
                continue;
            }
            if is_external(&target) {
                continue;
            }
            links_checked += 1;
            let path_part = target.split('#').next().unwrap_or_default();
            let decoded = path_part.replace("%20", " ");
            let resolved = root.join(&dir).join(&decoded);
            if !resolved.exists() {
                r.fail(format!("{p}:{line}: broken link `{target}`"));
            } else if !path_part.is_empty() {
                let what = match joined(dir_str, &decoded) {
                    Some(to) => repos.crossing(p, &target, to.trim_end_matches('/'), resolved.is_dir()),
                    None => Some(format!("leaves: `{target}` climbs above the repository's root")),
                };
                crossings.extend(what.map(|what| Finding { line, what }));
            }
        }
        let mut found = fragment_findings(p, text, &mut anchors_of);
        found.extend(crossings);
        if crate::checks::residue::scanned(p) {
            spans_read += spans(text).len();
            found.extend(span_findings(p, text, &tree, &ignored));
        }
        found.sort_by_key(|f| f.line);
        if !found.is_empty() {
            by_file.insert((*p).clone(), found);
        }
    }
    // a source file's pointer at a page's section; a Rust source's doc comments' paths
    let (mut sources_read, mut doc_spans_read) = (0, 0);
    for (p, text) in &sources {
        let mut found = Vec::new();
        if documented(p) {
            doc_spans_read += doc_spans(text).len();
            found.extend(doc_comment_findings(p, text, &tree, &ignored));
        }
        if text.contains(".md#") {
            sources_read += 1;
            found.extend(repos::anchor_findings(p, text, &tree.files, &mut anchors_of));
        }
        if !found.is_empty() {
            found.sort_by_key(|f| f.line);
            by_file.entry(p.clone()).or_default().extend(found);
        }
    }
    let outcome = judge(&pol.docs.allow, by_file, &read);
    for f in &outcome.failures {
        r.fail(f.clone());
    }
    r.note(format!(
        "{} living documents, {links_checked} links (relative, or to the three repositories' pages), {spans_read} code \
         spans, {doc_spans_read} code spans of Rust doc comments, {sources_read} source files pointing at a page's \
         section; {} findings (fragments, paths, names, links out of their repository, anchors) left in {} files, \
         each a row of [docs] allow",
        docs.len(),
        outcome.by_file.values().map(Vec::len).sum::<usize>(),
        outcome.by_file.len()
    ));
    Ok((r, outcome))
}

/// Negative controls: a heading's anchor as the renderer makes it, a fragment that is one and one that is not (in
/// another document and in the document itself); a code span that is a path, found where a document writes it from —
/// the root, its own folder, its package, any package — and refused when it is nowhere; what is no path (a
/// placeholder, a glob, an import's specifier, a command); a crate's name known or not; a Rust source's doc comments
/// read for paths and its plain comments and code not; and the list's states.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-docs --self-test");
    for (heading, want) in [
        (
            "3.1 The phone's stage (part R.2, part X.1)",
            "31-the-phones-stage-part-r2-part-x1",
        ),
        ("6. The packages", "6-the-packages"),
        ("`check-layers` and its [rules](a.md)", "check-layers-and-its-rules"),
        ("What a crate is — in one line", "what-a-crate-is--in-one-line"),
        ("Z0001 §2: the_names", "z0001-2-the_names"),
    ] {
        if slug(heading) != want {
            r.fail(format!(
                "the anchor of `{heading}`: {:?}, expected {want:?}",
                slug(heading)
            ));
        }
    }
    let page =
        "# A page\n\n## The rules\n\ntext\n\n## The rules\n\n<a id=\"by-hand\"></a>\n\n```\n## not a heading\n```\n";
    let have: Vec<String> = anchors(page).into_iter().collect();
    if have != ["a-page", "by-hand", "the-rules", "the-rules-1"] {
        r.fail(format!("a page's anchors: {have:?}"));
    }
    let doc = "see [the rules](page.md#the-rules), [again](page.md#the-rules-1), [by hand](page.md#by-hand),\n\
               [gone](page.md#the-rule), [here](#here) and [not here](#there); [a file](a.rs#L10), [out](https://x/#y)\n\
               \n## Here\n";
    let mut anchors_of = |file: &str| match file {
        "docs/page.md" => Some(anchors(page)),
        "docs/doc.md" => Some(anchors(doc)),
        _ => None,
    };
    let got: Vec<(usize, String)> = fragment_findings("docs/doc.md", doc, &mut anchors_of)
        .into_iter()
        .map(|f| (f.line, f.what))
        .collect();
    let want = [
        (
            2,
            "fragment: `page.md#the-rule`: `#the-rule` is no heading or anchor of docs/page.md", // not-a-citation: check-docs' own fixture
        ),
        (2, "fragment: `#there`: `#there` is no heading or anchor of docs/doc.md"), // not-a-citation: check-docs' own fixture
    ];
    if got.len() != want.len() || got.iter().zip(want).any(|(g, w)| g.0 != w.0 || g.1 != w.1) {
        r.fail(format!("the fragments: expected {want:?}, got {got:?}"));
    }
    // the tree: two crates, a web package, the trials' package, a page
    let paths = [
        "Cargo.toml",
        "crates/x/README.md",
        "crates/x/ngfxe-x-one/Cargo.toml",
        "crates/x/ngfxe-x-one/README.md",
        "crates/x/ngfxe-x-one/src/lib.rs",
        "crates/x/ngfxe-x-one/src/modelled.rs",
        "crates/x/ngfxe-x-two/Cargo.toml",
        "crates/x/ngfxe-x-two/src/lib.rs",
        "crates/x/ngfxe-x-two/src/other.rs",
        "docs/architecture/a-page.md",
        "docs/architecture/notes/a.md",
        "tests/Cargo.toml",
        "tests/tests/fw_studio.rs",
        "src/emulator/apps/ngfxe-app-ui/package.json",
        "src/firmware-tools/apps/ngfxe-fw-studio-ui/package.json",
        "src/firmware-tools/apps/ngfxe-fw-studio-ui/src/store.ts",
    ]
    .map(str::to_owned);
    let names: BTreeSet<String> = [
        "ngfxe-x-one",
        "ngfxe-x-two",
        "ngfxe",
        "ngfxe-node-later",
        "ngfxe-old-kit",
    ]
    .map(str::to_owned)
    .into();
    let retired: BTreeSet<String> = ["ngfxe-old-kit", "docs/olds"].map(str::to_owned).into();
    let tree = Tree::of(&paths, names, retired);
    let ignored: BTreeSet<String> = [String::from("src/emulator/apps/ngfxe-app-ui/dist/app")].into();
    let page = "docs/architecture/a-page.md";
    let readme = "crates/x/ngfxe-x-one/README.md";
    let cases: &[(&str, &str, &[&str])] = &[
        // from the root; a folder; a line number is no part of the path
        (
            page,
            "`crates/x/ngfxe-x-one/src/lib.rs`, `crates/x/`, `tests/tests/fw_studio.rs:40-44`",
            &[],
        ),
        (
            page,
            "`crates/x/ngfxe-x-one/src/gone.rs`",
            &["path: `crates/x/ngfxe-x-one/src/gone.rs`"],
        ),
        // inside a package — a crate's, the trials', a web package's —, whichever the text is describing
        (page, "`src/modelled.rs`, `tests/fw_studio.rs`, `src/store.ts`", &[]),
        (
            page,
            "`src/nowhere.rs` and `tests/gone.rs`",
            &["path: `src/nowhere.rs`", "path: `tests/gone.rs`"],
        ),
        (readme, "`src/modelled.rs`, and `ngfxe-x-two`'s `src/other.rs`", &[]),
        (readme, "`src/nowhere.rs`", &["path: `src/nowhere.rs`"]),
        // a path under a retired name is the residue's to count
        (
            page,
            "`crates/x/ngfxe-old-kit/src/lib.rs`, `docs/olds/` and `docs/olds/a.md`", // not-a-citation: check-docs' own fixture
            &[],
        ),
        (page, "`docs/older/a.md`", &["path: `docs/older/a.md`"]), // not-a-citation: check-docs' own fixture
        // from the document's folder
        (page, "`docs/architecture/notes/a.md`", &[]), // not-a-citation: check-docs' own fixture
        (
            "docs/architecture/notes/a.md",
            "`docs/architecture/notes/b.md`", // not-a-citation: check-docs' own fixture
            &["path: `docs/architecture/notes/b.md`"], // not-a-citation: check-docs' own fixture
        ),
        // a build's output git ignores
        (
            page,
            "`src/emulator/apps/ngfxe-app-ui/dist/app` and `src/emulator/apps/ngfxe-app-ui/dist/gone`",
            &["path: `src/emulator/apps/ngfxe-app-ui/dist/gone`"],
        ),
        // no path: a placeholder, a glob, an import's specifier, a command, a word, a URL's tail, another top level
        (
            page,
            "`crates/<group>/`, `tests/tests/lle_*.rs`, `./live`, `../wasm/x.js`, `cargo xtask web`, `lib.rs`, \
             `target/validate`, `a/b.c`, `src/a.rs: the reader`",
            &[],
        ),
        // crate names: the workspace's, a program, a designed one, a retired one (the residue's to count)
        (
            page,
            "`ngfxe-x-one`, `ngfxe`, `ngfxe-node-later`, `ngfxe-old-kit`, `ngfxe-x-*`, `ngfxe-part-`",
            &[],
        ),
        (
            page,
            "`ngfxe-x-three` and `ngfxe-x-on`",
            &["name: `ngfxe-x-three`", "name: `ngfxe-x-on`"],
        ),
        // fenced text is not read
        (page, "```\n`crates/x/gone.rs` `ngfxe-nobody`\n```\n", &[]),
    ];
    for (doc, text, want) in cases {
        let got: Vec<String> = span_findings(doc, text, &tree, &ignored)
            .into_iter()
            .map(|f| f.what)
            .collect();
        if got.len() != want.len() || got.iter().zip(*want).any(|(g, w)| !g.starts_with(w)) {
            r.fail(format!("`{text}` ({doc}): expected {want:?}, got {got:?}"));
        }
    }
    // a Rust source's doc comments: `//!` and `///` read for paths, as a page is; a plain comment, a fourth slash, a
    // fenced block, a crate's name and the code not
    let source = [
        "//! the module: `crates/x/ngfxe-x-one/src/lib.rs`, `src/other.rs` and `src/gone.rs`",
        "// a plain comment's `src/plain.rs`",
        "//// a rule's `src/rule.rs`",
        "    /// an item's `examples/gone.rs`, and `ngfxe-x-three`",
        "    ///",
        "    /// ```",
        "    /// `src/fenced.rs`",
        "    /// ```",
        "    const A: &str = \"`src/code.rs`\";",
    ]
    .join("\n");
    let got: Vec<(usize, String)> = doc_comment_findings("crates/x/ngfxe-x-one/src/lib.rs", &source, &tree, &ignored)
        .into_iter()
        .map(|f| (f.line, f.what))
        .collect();
    let want = [(1, "path: `src/gone.rs`"), (4, "path: `examples/gone.rs`")];
    if got.len() != want.len() || got.iter().zip(want).any(|(g, w)| g.0 != w.0 || !g.1.starts_with(w.1)) {
        r.fail(format!("a Rust source's doc comments: expected {want:?}, got {got:?}"));
    }
    let found = |files: &[(&str, usize)]| -> BTreeMap<String, Vec<Finding>> {
        files
            .iter()
            .map(|(p, n)| {
                let f = (1..=*n)
                    .map(|line| Finding {
                        line,
                        what: String::from("path: `x/y` is no file or folder of the tree"),
                    })
                    .collect();
                ((*p).to_owned(), f)
            })
            .collect()
    };
    let read: BTreeSet<String> = ["docs/a.md", "docs/b.md"].map(str::to_owned).into();
    let row = |path: &str, hits: usize, until: &str| DocAllow {
        path: path.to_owned(),
        hits,
        until: until.to_owned(),
    };
    type Case<'a> = (&'a str, Vec<DocAllow>, Vec<(&'a str, usize)>, Vec<&'a str>);
    let states: Vec<Case<'_>> = vec![
        (
            "as listed",
            vec![row("docs/a.md", 2, "ZZ.0")],
            vec![("docs/a.md", 2)],
            vec![],
        ),
        (
            "a document with no row",
            vec![],
            vec![("docs/a.md", 2)],
            vec![
                "docs/a.md:1: path: `x/y` is no file",
                "docs/a.md:2: path: `x/y` is no file",
            ],
        ),
        (
            "more than its row says",
            vec![row("docs/a.md", 1, "ZZ.0")],
            vec![("docs/a.md", 2)],
            vec!["docs/a.md: 2 dangling references, 1 listed -- a new one (they are at lines 1, 2"],
        ),
        (
            "fewer than its row says",
            vec![row("docs/a.md", 3, "ZZ.0")],
            vec![("docs/a.md", 2)],
            vec!["docs/a.md: 2 dangling references, 3 listed -- lower the row's count"],
        ),
        (
            "a row with none",
            vec![row("docs/b.md", 1, "ZZ.0")],
            vec![],
            vec!["[docs] allow `docs/b.md`: listed with 1 dangling references, has none -- drop the row"], // not-a-citation: check-docs' own fixture
        ),
        (
            "a row for no living document (an empty `until` is the policy's to refuse, when it is read)",
            vec![row("docs/gone.md", 1, "ZZ.0")],
            vec![],
            vec![
                "[docs] allow `docs/gone.md`: no living document", // not-a-citation: check-docs' own fixture
            ],
        ),
        (
            "a row twice",
            vec![row("docs/a.md", 1, "ZZ.0"), row("docs/a.md", 1, "ZZ.0")],
            vec![("docs/a.md", 1)],
            vec!["[docs] allow `docs/a.md`: listed twice"], // not-a-citation: check-docs' own fixture
        ),
    ];
    for (what, allow, files, want) in states {
        let got = judge(&allow, found(&files), &read).failures;
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w)));
        if missed || got.len() != want.len() {
            r.fail(format!("the list, {what}: expected {want:?}, got {got:?}"));
        }
    }
    let written: Vec<String> = names_in("`ngfxe-node-rap`, ngfxe-pmic-<lineage>, ngfxe-part-*, (ngfxe-links): ngfxe-")
        .into_iter()
        .collect();
    if written != ["ngfxe-links", "ngfxe-node-rap", "ngfxe-part", "ngfxe-pmic"] {
        r.fail(format!("the names a document of record writes: {written:?}"));
    }
    repos::self_test(&mut r);
    r
}

#[cfg(test)]
mod tests {
    use super::{links, reference_definition, self_test};

    #[test]
    fn finds_links() {
        let t = "a [x](b.md) and [y](c/d.md#e \"t\") `[no](z.md)` [p](<a b.png>)\n```\n[no](fence.md)\n```\n[z](https://x)\n[r07]: ../data/r07.tsv";
        let l: Vec<String> = links(t).into_iter().map(|(_, s)| s).collect();
        assert_eq!(l, vec!["b.md", "c/d.md#e", "a b.png", "https://x", "../data/r07.tsv"]);
    }

    #[test]
    fn reference_definitions_are_plausible() {
        assert_eq!(
            reference_definition("[d15]: 15-decisions.md").as_deref(),
            Some("15-decisions.md")
        );
        assert_eq!(reference_definition("[1]: a note in prose"), None);
        assert_eq!(reference_definition("[x]: **bold**"), None);
    }

    #[test]
    fn the_self_test_passes() {
        let r = self_test();
        assert!(r.failures.is_empty(), "{:#?}", r.failures);
    }
}
