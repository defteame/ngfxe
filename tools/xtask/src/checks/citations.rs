// SPDX-License-Identifier: MPL-2.0

//! `check-citations`: what goes public cites no document kept outside the repositories — no research note, plan, work
//! package or section of one, issue list's item, record key, provenance page or path into documents beside the
//! public pages — and does not speak of the work's own people, their decisions or their records.
//!
//! **A private list** (`NGFXE_IDENTIFIERS`, a file kept outside the repository) adds the decisions' names and dated
//! ids and the families of package and row ids. One entry a line: a literal, found in any case, or `re:` and a regular
//! expression, found as written; blank and `#` lines are none. Its entries are matched in a pass of their own, so no
//! kind's non-finding hides one, and none passes as data. The kinds below need no list: their shapes are narrow enough
//! to be written here. A list the variable names that cannot be read fails the check; the notes say what was applied,
//! by counts alone (never an entry), or that no list was given.
//!
//! **A work package's section** is refused in an evidence tag (`[C, 98.76 §1]`) and bare after an opening parenthesis,
//! a comma or `as` (`(98.76 §9)`, `, 98.76 §3`, `as 98.76 §2`), as is the name a private document is given for the
//! citations below it (`cited below as`); a public document's section is none, as it names the document first
//! (`GSM 11.11 §9`, `IrOBEX 1.2 §9.1.2`) and a 3GPP specification's number has three digits past its dot
//! (`TS 26.090 §5`, `(45.003 §3.1)`). A bare section with no number before it (`(§2.1)`) is not judged: a page
//! numbering its own sections reads the same.
//!
//! **A source of ngfxe's own surveys by the prefix `study:`** is refused: the sources say `survey:`.
//!
//! **Nor of how the work is run**: a text says what the code or the phone does and why, never who decided it: no
//! role in running the work, no sign-off, no approval by the work's people or of a date, no design note, no poll, no
//! person's dated choice ("the choice of 2000-01-01"), no "as asked by". The patterns are narrow where the word is
//! ordinary English or the emulator's own: a port's poll, an approval by the FCC, Nokia's design notes and a CPU's
//! agent are no findings.
//!
//! **A path into `docs/`** is a citation unless it is a public page or a folder of one ([`docs_pages`]), in a link
//! (`../../docs/…` too), a code span or bare. A path that is part of a longer one (`src/x/docs/…`, a URL's) is none,
//! nor is a path held as data: a string literal on a line of code that begins with the path (`"docs/y/**"`,
//! `format!("docs/y/{set}/")`).
//!
//! **Strict**: every finding fails, in every file the check reads.
//!
//! **Scope**: every tracked text file of the repository and its required submodules, but a generated file (judged
//! where it is generated) and this file. A line that carries `not-a-citation` is passed over. A **pinned** file
//! ([`PINNED`]) is passed over and named in the note: its bytes are an identity saved data names (the built-in sounds'
//! manifest's digest, which every replay log holds), so no word of it is changed for a citation.
//!
//! **A citation a wrap split** is found too: two lines of one comment block (same indentation and marker) or one
//! Markdown paragraph are joined by a space, and a match across the join is a finding at the first line (shown as
//! `⏎`). Lines of code are never joined; `not-a-citation` on either line covers it.
//!
//! `--staged` judges the staged files (the pre-commit hook); `--self-test`. Any other option is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use regex::Regex;

use crate::util::args::has;
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-citations`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-citations", check, self_test);

/// The marker that passes a line over.
const MARKER: &str = "not-a-citation";

/// The variable naming the identifiers' list (kept outside the repository).
const IDENTIFIERS_VAR: &str = util::env::IDENTIFIERS;

/// What begins a pattern's line in the identifiers' list (the rest a regular expression); any other line is a literal.
const PATTERN: &str = "re:";

/// The file the check does not read: this one, whose patterns spell out what they refuse.
fn out_of_scope(path: &str) -> bool {
    path == "tools/xtask/src/checks/citations.rs"
}

/// The pinned files: what each one records is an identity that saved data names, with the digest it feeds. The check
/// passes over them and names them, and nothing edits them for a citation.
pub(crate) const PINNED: [(&str, &str); 1] = [(
    "modules/ngfxe-assets/sounds/sounds.yaml",
    "the built-in sounds' identity, `ngfxe_sounds::SET_SHA256` (the SHA-256 of its records as JSON), which a replay log's \
     header names",
)];

/// Whether a path is a pinned file ([`PINNED`]).
fn pinned(path: &str) -> bool {
    PINNED.iter().any(|(p, _)| *p == path)
}

/// The kinds of citation and their patterns (the `regex` crate: no look-around; a match is a word's).
const KINDS: [(&str, &str); 22] = [
    // the notes are N0001…N0999: a bare N and four digits is also a schematic's part designator (N2200, N7520)
    ("note", r"\bngfxe:N\d{4}\b|\bN0\d{3}\b"),
    ("provenance", r"\bngfxe:prov/[a-z0-9-]+"),
    ("decision", r"\b(?:ngfxe:)?ND-\d{2}\b"),
    ("plan", r"\b(?:ngfxe:P\d{4}|ngfxe:plan-\d{4}|[Pp]lans? \d{4})\b"),
    ("package", r"\bWPs? (?:[A-Z]{1,3}\d*\.\d+[a-z]?\d*|\d+\.\d+[a-z]?\d*)"),
    // a work package's section (the module docs): in an evidence tag, its class too, or bare after `(`, `, ` or `as`;
    // the numbers of one or two digits each side of the dot, so that a 3GPP specification's (`45.003`) is none
    (
        "package section",
        r"\[[CDRSUW](?::[a-z]+)?, \d{1,2}\.\d{1,2} §|(?:\(|, |\bas )\d{1,2}\.\d{1,2} §",
    ),
    // the name a private document is given for the citations below it
    ("cited as", r"\bcited below as\b"),
    // an item of the plans' issue lists: two digits (an `IO` inside a longer word, `GPIO-12`, is none)
    ("issue id", r"\bIO-\d{2}\b"),
    // a record's key: prefixed, or the census's `r99 §9` with its section
    (
        "record",
        r"\b(?:dct4e|nfw):[A-Za-z0-9_./-]+|\bhw-matrix:\d+|\br\d\d\s*§",
    ),
    // any path into docs/: [`Patterns::internal`] passes the public pages, a part of a longer path and data
    ("internal path", r"\bdocs/[A-Za-z0-9_*][A-Za-z0-9_./*-]*"),
    ("the owner", r"\b[Tt]he owner(?:'s)?\b"),
    ("ruling", r"\b[Rr]ulings?\b"),
    ("ledger", r"\b[Ll]edgers?\b"),
    ("research note", r"\b[Rr]esearch notes?\b"),
    // a source of ngfxe's own surveys of particular phones by its former prefix: the sources say `survey:`
    ("study source", r"\bstudy:"),
    // how the work is run (the module docs): narrow where the word is ordinary English or the emulator's own
    (
        "as asked",
        r"\bas (?:asked|requested|agreed|decided|instructed) by (?:the )?(?:owner|coordinator|maintainers?|reviewers?|team)\b|\bat the (?:owner|coordinator|maintainer)'s (?:request|ask|word)\b",
    ),
    ("coordinator", r"\b[Cc]oordinators?\b"),
    ("sign-off", r"\b[Ss]igned[ -]off\b|\b[Ss]ign-offs?\b"),
    (
        "approval",
        r"\b[Aa]pprov(?:ed|al)(?: (?:by|of|on|from))?(?: the)? (?:owner|coordinator|maintainers?|reviewers?|20\d\d-\d\d-\d\d)\b",
    ),
    (
        "design note",
        r"\b[Dd]esign note\b|\b(?:[Oo]ur|[Ii]nternal|the project's) design notes\b",
    ),
    (
        "poll",
        r"\b[Bb]y poll\b|\b(?:Poll|poll)(?:ed)? (?:of|on) 20\d\d-\d\d-\d\d\b|\b(?:Polled|polled) the (?:owner|maintainers?|team)\b|\b(?:owner|coordinator|maintainer)'s poll\b",
    ),
    (
        "dated choice",
        r"\b(?:choice|design|decision|direction|answer|request|word)s? of 20\d\d-\d\d-\d\d\b|\b(?:chosen|decided|agreed|picked) (?:on )?20\d\d-\d\d-\d\d\b",
    ),
];

/// The patterns: the kinds', and the identifiers' list's where it is given (its literals one pattern, each of its
/// patterns one of its own), the list's matched in a pass of their own ([`Patterns::spans`]).
pub(crate) struct Patterns {
    /// The kinds' patterns, each with its kind.
    kinds: Vec<(&'static str, Regex)>,
    /// The kinds' patterns as one.
    any: Regex,
    /// The list's patterns, each with its kind: `identifier` (its literals) or `identifier pattern`.
    listed: Vec<(&'static str, Regex)>,
    /// The list's patterns as one, where it is given.
    listed_any: Option<Regex>,
    /// The paths into `docs/` that are public ([`docs_pages`]).
    public: BTreeSet<String>,
}

impl Patterns {
    pub(crate) fn new(identifiers: &[String], public: BTreeSet<String>) -> Result<Patterns> {
        let mut kinds: Vec<(&'static str, Regex)> = Vec::new();
        for (k, p) in KINDS {
            kinds.push((k, Regex::new(p).with_context(|| format!("the pattern of `{k}`"))?));
        }
        let any = one_of(KINDS.iter().map(|(_, p)| *p))?;
        let (patterns, literals): (Vec<&String>, Vec<&String>) =
            identifiers.iter().partition(|l| l.starts_with(PATTERN));
        let mut listed: Vec<(&'static str, Regex)> = Vec::new();
        let mut alts: Vec<String> = Vec::new();
        if !literals.is_empty() {
            let p = format!(
                "(?i:{})",
                literals.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|")
            );
            listed.push(("identifier", Regex::new(&p)?));
            alts.push(p);
        }
        for line in patterns {
            let p = &line[PATTERN.len()..];
            listed.push((
                "identifier pattern",
                Regex::new(p).with_context(|| format!("the identifiers' pattern `{p}`"))?,
            ));
            alts.push(p.to_owned());
        }
        let listed_any = if alts.is_empty() {
            None
        } else {
            Some(one_of(alts.iter().map(String::as_str))?)
        };
        Ok(Patterns {
            kinds,
            any,
            listed,
            listed_any,
            public,
        })
    }

    /// Every finding of a text that is not Markdown: (line, kind, the text found).
    pub(crate) fn findings(&self, text: &str) -> Vec<Finding> {
        self.findings_of(text, false)
    }

    /// Every finding of a text: (line, kind, the text found); in Markdown no string literal is data.
    fn findings_of(&self, text: &str, markdown: bool) -> Vec<Finding> {
        let lines: Vec<&str> = text.lines().collect();
        // each line's own findings, with their spans
        let mut per: Vec<Vec<(usize, usize, &'static str)>> = lines
            .iter()
            .map(|line| {
                if line.contains(MARKER) {
                    Vec::new()
                } else {
                    self.spans(line, markdown)
                }
            })
            .collect();
        // a citation a wrap split: two lines of one comment block (or one Markdown paragraph) joined by a space, the
        // matches that run across the join found at the first line's number; the lines' own findings they cover go
        let parts = block_parts(&lines, markdown);
        let mut seams: Vec<(usize, &'static str, String)> = Vec::new();
        for i in 0..lines.len().saturating_sub(1) {
            let (Some((key_a, at_a)), Some((key_b, at_b))) = (&parts[i], &parts[i + 1]) else {
                continue;
            };
            if key_a != key_b || lines[i].contains(MARKER) || lines[i + 1].contains(MARKER) {
                continue;
            }
            let (a, b) = (&lines[i][*at_a..], &lines[i + 1][*at_b..]);
            let joined = format!("{a} {b}");
            // a comment or a paragraph is never data: no string literal rule
            for (start, end, kind) in self.spans(&joined, true) {
                if start >= a.len() || end <= a.len() + 1 {
                    continue;
                }
                let (from_a, to_b) = (*at_a + start, *at_b + (end - a.len() - 1));
                per[i].retain(|(_, e, _)| *e <= from_a);
                per[i + 1].retain(|(s, _, _)| *s >= to_b);
                seams.push((
                    i + 1,
                    kind,
                    format!("{}⏎{}", &joined[start..a.len()], &joined[a.len() + 1..end]),
                ));
            }
        }
        let lines = &lines;
        let mut out: Vec<Finding> = per
            .iter()
            .enumerate()
            .flat_map(|(n, found)| {
                found
                    .iter()
                    .map(move |(s, e, k)| (n + 1, *k, lines[n][*s..*e].to_owned()))
            })
            .chain(seams)
            .collect();
        out.sort_by_key(|(n, _, _)| *n);
        out
    }

    /// The findings of a line, or of two lines joined: (start, end, kind). A kind's match is a finding unless it is a
    /// path held as data ([`Patterns::internal`]); the list's entries are then matched in their own pass, never as
    /// data, each a finding where no kind's finding overlaps it. So a kind's non-finding never hides an entry.
    fn spans(&self, line: &str, markdown: bool) -> Vec<(usize, usize, &'static str)> {
        let mut out: Vec<(usize, usize, &'static str)> = self
            .any
            .find_iter(line)
            .filter_map(|m| {
                let kind = kind_in(&self.kinds, m.as_str(), "citation");
                (kind != "internal path" || self.internal(line, m.start(), m.end(), markdown)).then_some((
                    m.start(),
                    m.end(),
                    kind,
                ))
            })
            .collect();
        let kinds = out.len();
        for m in self.listed_any.iter().flat_map(|re| re.find_iter(line)) {
            if !out[..kinds].iter().any(|&(s, e, _)| m.start() < e && s < m.end()) {
                out.push((m.start(), m.end(), kind_in(&self.listed, m.as_str(), "identifier")));
            }
        }
        out.sort_unstable();
        out
    }

    /// Whether the path into `docs/` at `start..end` of `line` cites an internal document: not part of a longer path
    /// (but `../docs/…`), not a public page or folder, not a string literal on a line of code that begins with it.
    fn internal(&self, line: &str, start: usize, end: usize, markdown: bool) -> bool {
        let before = &line[..start];
        match before.chars().next_back() {
            Some('/') if !before.ends_with("../") => return false,
            Some(c) if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') => return false,
            _ => {}
        }
        let path = line[start..end].trim_end_matches(['.', ',', ';', ':', '/']);
        if self.public.contains(path) {
            return false;
        }
        let comment = ["//", "#", "*", "/*", "<!--", "--"]
            .iter()
            .any(|c| line.trim_start().starts_with(c));
        let literal = before.ends_with('"') || before.ends_with('\'');
        markdown || comment || !literal
    }
}

/// Patterns as one, each an alternative of its own.
fn one_of<'a>(patterns: impl Iterator<Item = &'a str>) -> Result<Regex> {
    Ok(Regex::new(
        &patterns.map(|p| format!("(?:{p})")).collect::<Vec<_>>().join("|"),
    )?)
}

/// The kind a match is: the first of `kinds` whose pattern matches it whole (`or` where none does).
fn kind_in(kinds: &[(&'static str, Regex)], found: &str, or: &'static str) -> &'static str {
    kinds
        .iter()
        .find(|(_, re)| re.find(found).is_some_and(|f| f.start() == 0 && f.end() == found.len()))
        .map_or(or, |(k, _)| *k)
}

/// Per line, the block it is a line of and where its words start: a comment line's indentation and marker (`//`,
/// `///`, `//!`, `#`, ` *`, `--`), or in Markdown a paragraph's line (none in a fence, a table row, a heading or a
/// blank line); a line of code is of none, so no string literal is joined to the next.
fn block_parts(lines: &[&str], markdown: bool) -> Vec<Option<(String, usize)>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut fenced = false;
    for line in lines {
        let t = line.trim_start();
        let indent = line.len() - t.len();
        if markdown {
            if t.starts_with("```") || t.starts_with("~~~") {
                fenced = !fenced;
                out.push(None);
            } else if fenced || t.is_empty() || t.starts_with('|') || t.starts_with('#') {
                out.push(None);
            } else {
                out.push(Some((String::new(), indent)));
            }
            continue;
        }
        let marker = ["///", "//!", "//", "#", "*", "--"].into_iter().find(|m| {
            t.strip_prefix(m)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        });
        out.push(marker.map(|m| {
            let words = indent + m.len() + usize::from(t[m.len()..].starts_with(' '));
            (line[..indent + m.len()].to_owned(), words)
        }));
    }
    out
}

/// The public pages: every file of `docs/` (each of them is public), and its folders.
fn docs_pages(root: &Path) -> BTreeSet<String> {
    let mut files = Vec::new();
    walk(&root.join("docs"), "docs", &mut files);
    with_folders(files)
}

/// Paths from the root, with every folder of each.
fn with_folders(files: impl IntoIterator<Item = impl Into<String>>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for f in files {
        let f = f.into();
        let mut at = f.as_str();
        while let Some((dir, _)) = at.rsplit_once('/') {
            out.insert(dir.to_owned());
            at = dir;
        }
        out.insert(f);
    }
    out
}

/// The files of a folder on disk, as paths from the root (`rel`: the folder's).
fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.filter_map(Result::ok) {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = format!("{rel}/{name}");
        if e.path().is_dir() {
            walk(&e.path(), &path, out);
        } else {
            out.push(path);
        }
    }
}

/// The private identifiers, where their list is given (`NGFXE_IDENTIFIERS`: a file outside the repository); none while
/// the variable is unset or empty.
///
/// # Errors
/// A list the variable names that cannot be read: said with its path, never taken for an empty one.
fn identifiers() -> Result<Option<Vec<String>>> {
    std::env::var_os(IDENTIFIERS_VAR)
        .filter(|p| !p.is_empty())
        .map(|p| read_list(Path::new(&p)))
        .transpose()
}

/// The identifiers' list in a file ([`listed`]).
fn read_list(path: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("{IDENTIFIERS_VAR} names {}, which cannot be read", path.display()))?;
    Ok(listed(&text))
}

/// What a run applied of the private list, by its counts alone (never an entry), or that none was given.
fn applied(list: Option<&[String]>) -> String {
    let Some(list) = list else {
        return format!("no private list given ({IDENTIFIERS_VAR} unset or empty): the kinds alone");
    };
    let patterns = list.iter().filter(|e| e.starts_with(PATTERN)).count();
    let literals = list.len() - patterns;
    format!(
        "private list: {literals} literal{}, {patterns} pattern{}",
        if literals == 1 { "" } else { "s" },
        if patterns == 1 { "" } else { "s" }
    )
}

/// A list's entries: one a line, trimmed (a literal, or [`PATTERN`] and a pattern); a blank line and a `#` line are
/// none.
fn listed(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Whether a file is generated (its first lines say so): judged where it is generated.
fn generated(text: &str) -> bool {
    let head: String = text.lines().take(6).collect::<Vec<_>>().join("\n").to_lowercase();
    head.contains("@generated") || head.contains("generated by") || head.contains("do not edit")
}

/// One finding: its line, its kind, the text found.
type Finding = (usize, &'static str, String);

/// The findings of the files of a source, by file, with the identifiers' list's entries (none: the kinds alone).
fn scan(root: &Path, source: Source, list: &[String]) -> Result<BTreeMap<String, Vec<Finding>>> {
    let pats = Patterns::new(list, docs_pages(root))?;
    let mut by = BTreeMap::new();
    for f in util::tree::files_where(root, source, |p| !out_of_scope(p) && !pinned(p))? {
        if util::tree::binary(&f.data) {
            continue;
        }
        let text = String::from_utf8_lossy(&f.data);
        if generated(&text) {
            continue;
        }
        let found = pats.findings_of(&text, f.path.ends_with(".md"));
        if !found.is_empty() {
            by.insert(f.path, found);
        }
    }
    Ok(by)
}

/// The check: of the working tree (every file) or of the staged files (theirs only); every finding fails. Its notes
/// say what it applied of the private list ([`applied`]).
///
/// # Errors
/// A list `NGFXE_IDENTIFIERS` names that cannot be read ([`identifiers`]); the listing's, the patterns'.
pub(crate) fn judge(root: &Path, source: Source) -> Result<Report> {
    let mut r = Report::new("check-citations");
    let list = identifiers()?;
    let by = scan(root, source, list.as_deref().unwrap_or_default())?;
    let total: usize = by.values().map(Vec::len).sum();
    r.note(format!("{total} citations in {} files", by.len()));
    r.note(applied(list.as_deref()));
    for (path, why) in PINNED {
        r.note(format!("{path}: pinned, passed over -- what it records is {why}"));
    }
    for (path, found) in &by {
        r.fail(format!(
            "{path}: {} citations, at lines {}",
            found.len(),
            found
                .iter()
                .map(|(l, _, _)| l.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        for (l, kind, text) in found {
            r.fail(format!("  {path}:{l}: {kind}: `{text}`"));
        }
    }
    Ok(r)
}

/// The check over the working tree, for the gate.
///
/// # Errors
/// The private list's ([`identifiers`]), the listing's, the patterns'.
pub(crate) fn check(root: &Path) -> Result<Report> {
    judge(root, Source::Worktree)
}

/// `cargo xtask check-citations [--staged] | --self-test`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if let Some(other) = rest.iter().find(|a| !matches!(a.as_str(), "--staged" | "--self-test")) {
        anyhow::bail!("check-citations: unknown option `{other}` (--staged, --self-test)");
    }
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    let source = if has(rest, "--staged") {
        Source::Staged
    } else {
        Source::Worktree
    };
    Ok(judge(root, source)?.print())
}

/// The self-test's lines of no finding, judged with the private list where it is given ([`identifiers`]): none is a
/// finding with it either (a finding said by the public line's text alone, never by an entry), and the note says what
/// was applied, or that no list was given.
fn judged_with_the_list<'a>(r: &mut Report, lines: impl Iterator<Item = &'a str>, public: BTreeSet<String>) {
    match identifiers() {
        Ok(Some(given)) => match Patterns::new(&given, public) {
            Ok(p) => {
                r.note(format!(
                    "{}: the lines of no finding judged with it too",
                    applied(Some(&given))
                ));
                for line in lines {
                    let found = p.findings(line);
                    if !found.is_empty() {
                        r.fail(format!(
                            "`{line}`, with the private list: found {found:?}, expected none"
                        ));
                    }
                }
            }
            Err(e) => r.fail(format!("the private list's patterns: {e:#}")),
        },
        Ok(None) => r.note("no private list given: the lines judged with the made-up list alone".to_owned()),
        Err(e) => r.fail(format!("{e:#}")),
    }
}

/// The patterns on synthetic lines, and the scope's rules; with the private list too where it is given, every line
/// of no finding (the public names a private pattern could take among them) is none with it
/// ([`judged_with_the_list`]).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-citations --self-test");
    let public = with_folders([
        "docs/README.md",
        "docs/architecture/apps.md",
        "docs/reference/cli-flag-map.md",
        "docs/reference/flags.md",
    ]);
    // a list of the private list's form, made up: literals (a person's, a decision's name, a path) and patterns (a
    // family of ids, a dated id)
    let list = listed(
        "# the identifiers\nsomebody-x\n\n  built-in-tunes-x  \ndocs/x/rules-x.md\n\
         re:\\bXX\\.[A-Z]?\\d+[a-z]?\\b\nre:\\bxx-2000-\\d\\d-\\d\\d-[a-z]+\n",
    );
    let pats = match Patterns::new(&list, public.clone()) {
        Ok(p) => p,
        Err(e) => {
            r.fail(format!("the patterns: {e:#}"));
            return r;
        }
    };
    // each line with the kinds found on it, in order (a constant: the lines take no room of the test's stack)
    const CASES: &[(&str, &[&str])] = &[
        (
            "//! the access itself (plan 9999 §9.9, ND-99; `ngfxe:N0999 X9`)",
            &["plan", "decision", "note"],
        ),
        // a listed family of ids (a pattern): after `WP` a package, bare the list's
        (
            "/// WP XX.1 moved it; XX.2 deleted the rest",
            &["package", "identifier pattern"],
        ),
        (
            "// see ngfxe:prov/x §9 and dct4e:R999, hw-matrix:999",
            &["provenance", "record", "record"],
        ),
        // a listed dated id (a pattern), as written; a listed name (a literal), in any case
        ("// as xx-2000-01-01-x said; XX-2000-01-01-X", &["identifier pattern"]),
        (
            "// as built-in-tunes-x has it; Built-In-Tunes-X too",
            &["identifier", "identifier"],
        ),
        // a listed entry where a kind's match that is no finding starts before it or with it: a listed path held as
        // data, a listed name in a URL's path or in a longer path; a listed path in a comment is the kind's finding
        ("let p = root.join(\"docs/x/rules-x.md\");", &["identifier"]),
        (
            "// https://example.com/docs/a/built-in-tunes-x, src/x/docs/built-in-tunes-x.md",
            &["identifier", "identifier"],
        ),
        ("// the rules in docs/x/rules-x.md", &["internal path"]),
        ("// the owner's ruling", &["the owner", "ruling"]),
        // a survey cited by the prefix it had; the prefix it has, a studio and a study's word pass
        ("// read in study:boards", &["study source"]),
        ("// read in survey:boards; the studio; a 2005 FFT study", &[]),
        ("// in docs/x/N0999-a-page.md", &["internal path"]),
        // an internal page, in a link from a nested file, a code span or bare; a public page and its folders pass; a
        // path that is part of a longer one, and a literal that is a path alone (data)
        (
            "see [the UI](../../docs/architecture/a-design.md#x), `docs/y/` and docs/Z.md.",
            &["internal path", "internal path", "internal path"],
        ),
        (
            "see [apps](../../docs/architecture/apps.md#the-web-app), docs/architecture/apps.md, docs/README.md",
            &[],
        ),
        // a public page in a code span or bare, and its folder; a folder of no public page is none
        (
            "// `docs/reference/cli-flag-map.md`, docs/reference/flags.md and their folder docs/reference/",
            &[],
        ),
        ("// the pages in docs/z/", &["internal path"]),
        (
            "// the pages in docs/architecture/ and docs/reference/; not src/x/docs/y/a.md",
            &[],
        ),
        ("const ROOT: &str = \"docs/x\"; let g = \"docs/y/**\";", &[]),
        ("// const ROOT: &str = \"docs/x\";", &["internal path"]),
        ("let why = \"see docs/y/0099-x.md\";", &["internal path"]),
        ("let p = format!(\"docs/y/{set}/\");", &[]),
        // a page under another folder of `docs/` is none of the public ones
        (
            "// docs/README.md is public; docs/x/README.md is not",
            &["internal path"],
        ),
        (
            "// the ledger and the research notes say so",
            &["ledger", "research note"],
        ),
        ("// Somebody-X wrote it", &["identifier"]),
        (
            "// N12345, ND-123, WP X, AR.x, plan 12, a planned 0001, nfw, nothing here",
            &[],
        ),
        (
            "// N2200 and N7520 are a board's part designators; N0999 is a note",
            &["note"],
        ),
        ("// ngfxe:N1000, a note of a later thousand", &["note"]),
        ("// ngfxe:N0999 not-a-citation", &[]),
        ("let v = a.ruling_bit; // 1.25 MHz, the pipeline's AR stage", &[]),
        // a package id with a letter (the list's family), a record's key with its section; a standard's tables and
        // number, a tuple's field, a variable named like a key are none
        (
            "// the tables, closed by XX.Z9; XX.10b too",
            &["identifier pattern", "identifier pattern"],
        ),
        // a gate's or a product's name with no package number, a version, a part's status bit: none
        ("// a D4SN file, QD0 on the builds, BB5.2's firmware, V2.1, SR.7", &[]),
        ("src: \"r99 §9.9\" },", &["record"]),
        ("// ITU-T T.81 Annex K tables: K.1 and K.2; BT.601's matrix", &[]),
        ("assert_eq!(f(NOR.0, NOR.1), r99.is_none());", &[]),
        // how the work is run: a coordinator, a sign-off, an approval by the work's people or of a date, a design
        // note, a poll of the work's, a person's dated choice, "as asked by"
        (
            "//! the frames (the coordinator's design of 2000-01-01): two sessions",
            &["coordinator", "dated choice"],
        ),
        (
            "  # the fields they fill. Signed off: Coordinator, 2000-01-02; a sign-off",
            &["sign-off", "coordinator", "sign-off"],
        ),
        ("/// (`ngfxe_desc::light`; the approval of 2000-01-03)", &["approval"]),
        (
            "// approved by the maintainers, approval from the reviewer",
            &["approval", "approval"],
        ),
        (
            "// as the design note says; our design notes",
            &["design note", "design note"],
        ),
        ("// decided by poll; the poll of 2000-01-04", &["poll", "poll"]),
        ("// polled the maintainers; the maintainer's poll", &["poll", "poll"]),
        (
            "/// the codecs (the choice of 2000-01-05); the decisions of 2000-01-06; picked 2000-01-07",
            &["dated choice", "dated choice", "dated choice"],
        ),
        (
            "// as asked by the coordinator; at the maintainer's request",
            &["as asked", "as asked"],
        ),
        // ordinary English and the emulator's own words: a port's poll, a CPU's agent, a regulator's approval, a
        // phone's design notes, a signed offset, a fetch as asked, a firm's owners, a design of a register
        (
            "// the poll detector; the DSP's poll of MMR 0x37; a poll every eighth block; the MCU's poll",
            &[],
        ),
        (
            "/// the Lead3 agent's mailbox; a signed offset `L`; a URL fetched as asked",
            &[],
        ),
        (
            "    note: \"Approved by the FCC on 20 September 2001; the design notes call it 'BB5.44'\"",
            &[],
        ),
        (
            "// the owners of small firms; the design of the register; a call of 2000-01-08",
            &[],
        ),
        // a work package's section in an evidence tag, its class too, or bare after `(`, `, ` or `as`; the name a
        // private document is given; an issue list's item -- made-up numbers
        (
            "//! **What it runs** \\[C, 98.76 §1\\]: the checksum (98.76 §9); its globals (the `G`, 98.76 §3)",
            &["package section", "package section", "package section"],
        ),
        (
            "/// laid out as 98.76 §2 describes \\[C:fw, 98.76 §4\\]; the model (cited below as 98.76)",
            &["package section", "package section", "cited as"],
        ),
        (
            "        reason = \"IO-98: one pointer type on both targets\"",
            &["issue id"],
        ),
        // a public document names itself before its section, and a 3GPP specification has three digits past its dot;
        // a version's section, an IO inside a longer word or of one digit are none
        (
            "// TS 26.090 §5, (45.003 §3.1), GSM 11.11 §9.2.1, WAP-224 §5.2, as RFC 4867 §5.3",
            &[],
        ),
        (
            "// IrOBEX 1.2 §9.1.2, (MIDP 1.0 §2.6.1), OTA 7.0 §14.2, SemVer 2.0.0 §11",
            &[],
        ),
        (
            "// GPIO-12, MMIO-40, IO-1 and an I/O-42 pin; the page's own (§2.1)",
            &[],
        ),
    ];
    for (line, want) in CASES {
        let got: Vec<&str> = pats.findings(line).iter().map(|(_, k, _)| *k).collect();
        if &got.as_slice() != want {
            r.fail(format!("`{line}`: found {got:?}, expected {want:?}"));
        }
    }
    // with the private list where it is given, every line of no finding is none with it too: the public names its
    // patterns could take
    let of_none = CASES.iter().filter(|(_, want)| want.is_empty()).map(|(line, _)| *line);
    judged_with_the_list(&mut r, of_none, public.clone());
    // with no list given, the list's names and patterns are no findings
    match Patterns::new(&[], public) {
        Ok(none) => {
            for line in ["// as built-in-tunes-x has it", "// closed by XX.1; xx-2000-01-01-x"] {
                if !none.findings(line).is_empty() {
                    r.fail(format!("`{line}`, no list given: found {:?}", none.findings(line)));
                }
            }
        }
        Err(e) => r.fail(format!("the patterns with no list: {e:#}")),
    }
    if pats.findings_of("the folder \"docs/x\" in prose", true).len() != 1 {
        r.fail("a quoted path in Markdown passed as data".to_owned());
    }
    // a citation a wrap split: across two lines of one comment, or of a Markdown paragraph, found once at its first
    // line; never across two lines of code, two comments of different markers, or a line marked as no citation
    let wrapped: [(&str, bool, usize); 8] = [
        ("// the rule of plan\n// 9999, and the rest", false, 1),
        ("//! the end (LLE mode,\n//! 98.76 §9.3) and the rest", false, 1),
        ("/// see WP\n/// XX.9 for it", false, 1),
        ("    //! as decided by the\n    //! owner's word", false, 1),
        ("as plan\n9999 says", true, 1),
        ("let a = \"the plan\";\nlet b = \"9999 x\";", false, 0),
        ("// the plan\n/// 9999 x", false, 0),
        ("// the plan\n// 9999 x not-a-citation", false, 0),
    ];
    for (text, markdown, want) in wrapped {
        let got = pats.findings_of(text, markdown);
        if got.len() != want || got.iter().any(|(n, _, _)| *n != 1) {
            r.fail(format!("{text:?}: found {got:?}, expected {want} at line 1"));
        }
    }
    for (path, out) in [
        ("docs/x/N0999-x.md", false),
        ("docs/architecture/machine.md", false),
        ("docs/x/architecture/machine.md", false),
        ("README.md", false),
        ("src/emulator/README.md", false),
        ("tools/xtask/src/main.rs", false),
        ("modules/ngfxe-assets/NOTICE.md", false),
        ("tools/xtask/src/checks/citations.rs", true),
    ] {
        if out_of_scope(path) != out {
            r.fail(format!("{path}: out of scope should be {out}"));
        }
    }
    // the sounds' manifest is pinned (its bytes the set's identity); a file beside it is not
    for (path, want) in [
        ("modules/ngfxe-assets/sounds/sounds.yaml", true),
        ("modules/ngfxe-assets/sounds/CREDITS.md", false),
    ] {
        if pinned(path) != want {
            r.fail(format!("{path}: pinned should be {want}"));
        }
    }
    if !generated("// SPDX-License-Identifier: MPL-2.0\n// @generated by `cargo xtask gen ts`: do not edit\n") {
        r.fail("a generated file's header not seen".to_owned());
    }
    r
}

#[cfg(test)]
mod tests {
    use super::{Patterns, applied, command, listed, read_list, with_folders};

    /// A list the variable names that cannot be read is said with its path, never taken for an empty one; what a run
    /// applied of the list is noted by its counts alone.
    #[test]
    fn a_list_that_cannot_be_read_is_said_and_what_was_applied_is_counted() {
        let path = "no-such-folder/no-such-list.txt";
        let e = read_list(std::path::Path::new(path)).err().map(|e| format!("{e:#}"));
        let said = format!("NGFXE_IDENTIFIERS names {path}, which cannot be read: ");
        assert!(e.as_deref().is_some_and(|e| e.starts_with(&said)), "{e:?}");
        assert_eq!(
            applied(None),
            "no private list given (NGFXE_IDENTIFIERS unset or empty): the kinds alone"
        );
        let list = listed("# names\nsomebody-x\nbuilt-in-chimes\nre:\\bQQ-\\d{3}\\b\n");
        assert_eq!(applied(Some(&list)), "private list: 2 literals, 1 pattern");
    }

    /// The identifiers' list: a literal line is refused in any case; a `re:` line is refused where its
    /// pattern matches, as written; comments and blank lines are none; without the list neither is a finding; a
    /// pattern that does not compile is said.
    #[test]
    fn the_lists_literals_and_patterns_are_refused_where_it_is_given() {
        let list = listed("# names\n\n  built-in-chimes  \nre:\\bQQ-\\d{3}\\b\n");
        assert_eq!(list, ["built-in-chimes", "re:\\bQQ-\\d{3}\\b"]);
        let kinds = |p: &Patterns, t: &str| p.findings(t).into_iter().map(|(_, k, _)| k).collect::<Vec<_>>();
        let with = Patterns::new(&list, with_folders(["docs/README.md"])).unwrap();
        assert_eq!(kinds(&with, "// the built-in-chimes decision"), ["identifier"]);
        assert_eq!(kinds(&with, "// BUILT-IN-CHIMES"), ["identifier"]);
        assert_eq!(kinds(&with, "// item QQ-123 holds it"), ["identifier pattern"]);
        assert!(kinds(&with, "// item qq-123, QQ-12, QQ-1234").is_empty());
        let without = Patterns::new(&[], with_folders(["docs/README.md"])).unwrap();
        assert!(kinds(&without, "// the built-in-chimes decision; item QQ-123").is_empty());
        let bad = Patterns::new(&["re:(".to_owned()], with_folders(["docs/README.md"])).err();
        assert!(bad.is_some_and(|e| format!("{e:#}").contains("the identifiers' pattern `(`")));
    }

    /// The check takes `--staged` and `--self-test` alone: any other option is refused.
    #[test]
    fn an_option_it_does_not_take_is_refused() {
        let root = crate::util::tree::repo_root();
        for gone in ["--update", "--raise", "--report", "--root", "--no-such-option"] {
            let e = command(&root, &[gone.to_owned()]).err().map(|e| e.to_string());
            assert!(
                e.as_deref()
                    .is_some_and(|e| e.contains(&format!("unknown option `{gone}`"))),
                "{gone}: {e:?}"
            );
        }
    }
}
