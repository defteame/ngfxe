// SPDX-License-Identifier: MPL-2.0

//! `check-no-chip-names`: the framework, the runtime, the apps and the web sources name no chip (the generic-machine
//! rule, the chip-names rule).
//!
//! A phone family plugs into shared code through neutral seams (the board's time base, roles, `PhoneIo`, `Inspect`,
//! `BoardSurface`, the builder in `ngfxe_emu_core::build`), so shared code that names a SoC, a companion, a megacell or
//! a block is welded to one family. This check counts such words in `[chip_names] scope`'s sources.
//!
//! **The vocabulary is generated**, never listed by hand, from where the tree itself names its chips ([`SOURCES`]):
//! the SoC lines (`ngfxe_desc::SocKind`'s variants and the descriptors' `soc/` modules), the companions (the
//! descriptors' `companion/` modules and the PMIC crates' lineages), the megacells and IP origins (the IP crates'
//! suffixes) and the blocks (the IP crates' modules). `[chip_names] names` adds the names no module carries (a die, the
//! trace transport); `not_names` takes out the modules that are no chip's name (`clock`, `resetpath`).
//!
//! **What is a hit**: a word of code or a string literal (comments are exempt: a comment cannot branch, and provenance
//! comments are the evidence discipline) one of whose parts is a vocabulary word. A word's parts are its snake-case
//! pieces split at camel-case humps, digits staying with the letters before them: `UppNode` names `upp`, `Lead3Mmi`
//! names `lead3`, `"upp.nor"` names `upp`; `supply` and `midi` name nothing.
//!
//! **Against an allow-list**: `[chip_names] allow` holds the tree's hits by file, each row until the change that
//! removes it, and **only shrinks**. A hit in a file the list does not hold, more hits than a row says, fewer (lower
//! it) and a row with none (drop it) each fail, so the change that removes names lowers its rows in the same branch
//! (`--list` prints the rows). A row that names no scanned file, or has no `until`, fails too.
//!
//! **Names of record**: some hits no refactor renames (a saved field's label, a section's name, the phone folder's
//! file). A row all of record says `until = "kept: …"`; a row with some says how many (`kept = n`) beside the change
//! that removes the rest. The summary line gives their sum apart from the count that can reach zero.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_testkit::glob::glob_match;

use crate::util::args::has;
use crate::util::lex::{self, Class};
use crate::util::policy::{self, ChipNames};
use crate::util::ratchet::{Stale, Standing, stale};
use crate::util::report::Print as _;
use crate::util::{self, report::Report, tree::Source, tree::any_glob};

/// The descriptors' SoC lines as an enum: its variants are names.
pub(crate) const SOC_ENUM_FILE: &str = "src/emulator/libs/phones/ngfxe-desc/src/silicon.rs";
/// The enum.
const SOC_ENUM: &str = "SocKind";

/// Where the vocabulary is generated from: (a glob over the tree's paths, which path piece is the name, what kind of
/// name it is). A piece is counted from the glob's start, `/`-separated; a crate's piece gives its suffix after the
/// kind prefix, a file's piece its stem.
pub(crate) const SOURCES: [(&str, usize, &str); 5] = [
    ("src/emulator/libs/phones/ngfxe-desc/src/soc/*.rs", 7, "the SoC line"),
    (
        "src/emulator/libs/phones/ngfxe-desc/src/companion/*.rs",
        7,
        "the companion",
    ),
    (
        "src/emulator/libs/hardware/ngfxe-ip-*/Cargo.toml",
        4,
        "the megacell or IP origin",
    ),
    ("src/emulator/libs/hardware/ngfxe-pmic-*/Cargo.toml", 4, "the companion"),
    ("src/emulator/libs/hardware/ngfxe-ip-*/src/**", 6, "the block"),
];

/// The crate-name prefixes a crate's piece is read past.
const CRATE_PREFIXES: [&str; 2] = ["ngfxe-ip-", "ngfxe-pmic-"];

/// The names: each lower-case word and what it names.
pub(crate) struct Vocab {
    words: BTreeMap<String, &'static str>,
}

impl Vocab {
    /// What `word` (lower case) names, if it is a name.
    fn kind(&self, word: &str) -> Option<&'static str> {
        self.words.get(word).copied()
    }
}

/// The vocabulary from the tree's paths, the SoC enum's source and the policy's lists.
pub(crate) fn vocab(paths: &[String], soc_enum_src: &str, pol: &ChipNames) -> Vocab {
    let mut words: BTreeMap<String, &'static str> = BTreeMap::new();
    for v in enum_variants(soc_enum_src, SOC_ENUM) {
        for part in parts(&v) {
            words.entry(part).or_insert("the SoC line");
        }
    }
    for (glob, piece, kind) in SOURCES {
        for p in paths.iter().filter(|p| glob_match(glob, p)) {
            let Some(seg) = p.split('/').nth(piece) else {
                continue;
            };
            let name = CRATE_PREFIXES
                .iter()
                .find_map(|pre| seg.strip_prefix(pre))
                .unwrap_or_else(|| seg.strip_suffix(".rs").unwrap_or(seg));
            if name != "lib" && name != "mod" && !name.is_empty() {
                words.entry(name.replace('-', "_").to_ascii_lowercase()).or_insert(kind);
            }
        }
    }
    for n in &pol.names {
        words
            .entry(n.to_ascii_lowercase())
            .or_insert("the chip, die or chip-specific block");
    }
    for n in &pol.not_names {
        words.remove(&n.word.to_ascii_lowercase());
    }
    Vocab { words }
}

/// The variants of `pub enum NAME { … }` in a Rust source (unit, tuple and struct variants; attributes and comments
/// passed over).
fn enum_variants(src: &str, name: &str) -> Vec<String> {
    let code = lex::code_only(src);
    let Some(at) = code.find(&format!("enum {name}")) else {
        return Vec::new();
    };
    let Some(open) = code[at..].find('{').map(|i| at + i) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let (mut depth, mut expect) = (0usize, true);
    let b = code.as_bytes();
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            b',' if depth == 1 => expect = true,
            b'#' if depth == 1 => {
                // an attribute: skip to its closing bracket
                while i < b.len() && b[i] != b']' {
                    i += 1;
                }
            }
            c if depth == 1 && expect && c.is_ascii_uppercase() => {
                let end = (i..b.len())
                    .find(|&j| !(b[j].is_ascii_alphanumeric() || b[j] == b'_'))
                    .unwrap_or(b.len());
                out.push(code[i..end].to_owned());
                expect = false;
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// A word's parts, lower case: its snake-case pieces, each split at its camel-case humps (`UppNode`: `upp`, `node`;
/// `UPPNode` the same; `Lead3Mmi`: `lead3`, `mmi`); digits stay with the letters before them.
pub(crate) fn parts(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in word.split('_').filter(|p| !p.is_empty()) {
        let c: Vec<char> = piece.chars().collect();
        let mut start = 0;
        for i in 1..c.len() {
            let (prev, cur) = (c[i - 1], c[i]);
            let next_lower = c.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            let hump = cur.is_ascii_uppercase()
                && (prev.is_ascii_lowercase() || prev.is_ascii_digit() || (prev.is_ascii_uppercase() && next_lower));
            if hump {
                out.push(c[start..i].iter().collect::<String>().to_ascii_lowercase());
                start = i;
            }
        }
        out.push(c[start..].iter().collect::<String>().to_ascii_lowercase());
    }
    out
}

/// One hit: the line, the word and the name it carries, with the name's kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) line: usize,
    pub(crate) word: String,
    pub(crate) name: String,
    pub(crate) kind: &'static str,
}

/// A source with its comments blanked: Rust by the lints' lexer, TypeScript by [`ts_comments`].
fn blanked(path: &str, src: &str) -> Vec<u8> {
    if path.ends_with(".rs") {
        lex::blank(src, |c| c != Class::Comment)
    } else {
        lex::blank_marked(src, &ts_comments(src), |comment| !comment)
    }
}

/// Which bytes of a TypeScript source are comments: `//` to the line's end and `/* … */`, outside the three string
/// forms (escapes passed over; a template literal is taken whole).
pub(crate) fn ts_comments(src: &str) -> Vec<bool> {
    let b = src.as_bytes();
    let mut c = vec![false; b.len()];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < b.len() && b[i] != q && (q == b'`' || b[i] != b'\n') {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    c[i] = true;
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = src[i + 2..].find("*/").map_or(b.len(), |k| i + 2 + k + 2);
                for x in c.iter_mut().take(end).skip(i) {
                    *x = true;
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    c
}

/// The hits of one source: every word of its code and strings one of whose parts is a name (the first such part
/// reported), in order.
pub(crate) fn scan(path: &str, src: &str, v: &Vocab) -> Vec<Hit> {
    let text = blanked(path, src);
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut hits = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < text.len() {
        if text[i] == b'\n' {
            line += 1;
        }
        if !is_word(text[i]) {
            i += 1;
            continue;
        }
        let end = (i..text.len()).find(|&j| !is_word(text[j])).unwrap_or(text.len());
        let word = String::from_utf8_lossy(&text[i..end]).into_owned();
        if let Some((name, kind)) = parts(&word).into_iter().find_map(|p| v.kind(&p).map(|k| (p, k))) {
            hits.push(Hit { line, word, name, kind });
        }
        i = end;
    }
    hits
}

/// What a run found: the report, whose failures are the findings (beyond the list, or behind it) and the policy's own
/// mistakes, and the counts.
pub(crate) struct Verdict {
    /// The report: a finding fails it, and so does a mistake of the policy.
    pub(crate) report: Report,
    /// Of its failures, the findings beyond the allow-list or behind it (the rest are the policy's mistakes).
    pub(crate) findings: usize,
    /// Sources scanned.
    pub(crate) scanned: usize,
    /// Hits found, and the files they are in.
    pub(crate) hits: usize,
    pub(crate) files: usize,
    /// The vocabulary's size.
    pub(crate) names: usize,
    /// Of the hits, the allow-list's names of record (`kept`): the rest are the count that can reach zero.
    pub(crate) of_record: usize,
    /// Every file's hits (for `--list`).
    pub(crate) by_file: BTreeMap<String, Vec<Hit>>,
}

impl Verdict {
    /// The one line a gate prints.
    pub(crate) fn summary(&self) -> String {
        format!(
            "{} finding(s) beyond or behind the allow-list; {} name(s) in {} of {} sources, {} of them names of \
             record (a vocabulary of {} names)",
            self.findings, self.hits, self.files, self.scanned, self.of_record, self.names
        )
    }
}

/// The check over the working tree.
pub(crate) fn check(root: &Path) -> Result<Verdict> {
    let pol = policy::load(root)?;
    let c = &pol.chip_names;
    // the vocabulary is read from every path; only the scanned sources and the SoC lines' enum are read
    let paths: Vec<String> = util::tree::paths(root, Source::Worktree)?
        .into_iter()
        .filter(|p| root.join(p).is_file())
        .collect();
    let all = util::tree::files_where(root, Source::Worktree, |p| {
        p == SOC_ENUM_FILE || (any_glob(&c.scope, p) && !any_glob(&c.exempt, p))
    })?;
    let soc_enum = all
        .iter()
        .find(|f| f.path == SOC_ENUM_FILE)
        .map(|f| String::from_utf8_lossy(&f.data).into_owned())
        .with_context(|| format!("{SOC_ENUM_FILE}: the SoC lines' enum is not in the tree"))?;
    let v = vocab(&paths, &soc_enum, c);
    let mut report = Report::new("check-no-chip-names");
    for n in &c.not_names {
        if n.why.trim().is_empty() {
            report.fail(format!("[chip_names] not_names `{}`: say why it names no chip", n.word));
        }
    }
    if enum_variants(&soc_enum, SOC_ENUM).is_empty() {
        report.fail(format!(
            "{SOC_ENUM_FILE}: no `enum {SOC_ENUM}` with variants -- the SoC lines' names come from it"
        ));
    }
    let mut by_file: BTreeMap<String, Vec<Hit>> = BTreeMap::new();
    let mut scanned = BTreeSet::new();
    for f in &all {
        if !any_glob(&c.scope, &f.path) || any_glob(&c.exempt, &f.path) {
            continue;
        }
        scanned.insert(f.path.clone());
        let found = scan(&f.path, &String::from_utf8_lossy(&f.data), &v);
        if !found.is_empty() {
            by_file.insert(f.path.clone(), found);
        }
    }
    let findings = judge(c, &by_file, &scanned, &mut report);
    Ok(Verdict {
        report,
        findings,
        scanned: scanned.len(),
        hits: by_file.values().map(Vec::len).sum(),
        files: by_file.len(),
        names: v.words.len(),
        of_record: c.allow.iter().map(policy::ChipNameAllow::of_record).sum(),
        by_file,
    })
}

/// The hits found, by file, judged against the allow-list: each finding and each mistake of the policy a failure of
/// `report`; the count of the findings among them.
fn judge(
    c: &ChipNames,
    by_file: &BTreeMap<String, Vec<Hit>>,
    scanned: &BTreeSet<String>,
    report: &mut Report,
) -> usize {
    let mut findings = Vec::new();
    let lines = |h: &[Hit]| {
        let mut l: Vec<usize> = h.iter().map(|x| x.line).collect();
        l.dedup();
        l.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    };
    for (path, found) in by_file {
        let listed = c.allow.iter().find(|a| &a.path == path).map(|a| a.hits);
        match Standing::of(found.len(), listed) {
            Standing::Unlisted => {
                for h in found {
                    findings.push(format!(
                        "{path}:{}: `{}` names {} `{}` -- shared code names no chip (the chip-names rule): take it from the \
                         board, a role or a seam",
                        h.line, h.word, h.kind, h.name
                    ));
                }
            }
            Standing::Grown(listed) => findings.push(format!(
                "{path}: {} names, {listed} listed -- a new chip name (the names are at lines {}; the chip-names rule)",
                found.len(),
                lines(found)
            )),
            Standing::Shrunk(listed) => findings.push(format!(
                "{path}: {} names, {listed} listed -- lower the row's count in repo-policy.toml [chip_names] (the list \
                 only shrinks)",
                found.len()
            )),
            Standing::Held => {}
        }
    }
    let mut seen = BTreeSet::new();
    for a in &c.allow {
        if !seen.insert(&a.path) {
            report.fail(format!("[chip_names] allow `{}`: listed twice", a.path));
        }
        match a.kept {
            Some(_) if a.until.starts_with("kept:") => report.fail(format!(
                "[chip_names] allow `{}`: a `kept: …` row is all of record -- it says no `kept` count",
                a.path
            )),
            Some(k) if k == 0 || k >= a.hits => report.fail(format!(
                "[chip_names] allow `{}`: `kept = {k}` of {} names -- a count of record between none and all (all: \
                 `until = \"kept: …\"`)",
                a.path, a.hits
            )),
            _ => {}
        }
        let at = format!("[chip_names] allow `{}`", a.path);
        match stale(
            &at,
            &a.path,
            a.hits,
            scanned,
            by_file,
            ("no source in the check's scope", "names"),
        ) {
            // the policy's mistake, not a finding of the code's
            Some(Stale::Gone(s)) => report.fail(s),
            Some(Stale::Spent(s)) => findings.push(s),
            None => {}
        }
    }
    let n = findings.len();
    for f in findings {
        report.fail(f);
    }
    n
}

/// The scopes this check holds, for `check-scopes`: (a glob or a file, whether it is a glob).
pub(crate) fn scopes(c: &ChipNames) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = c.scope.iter().chain(&c.exempt).map(|g| (g.clone(), true)).collect();
    v.extend(c.allow.iter().map(|a| (a.path.clone(), false)));
    v.push((SOC_ENUM_FILE.to_owned(), false));
    v.extend(SOURCES.iter().map(|(g, _, _)| ((*g).to_owned(), true)));
    v
}

/// `cargo xtask check-no-chip-names [--list] [--self-test]`: the report printed, its summary a note; whether it passes:
/// no finding and no mistake of the policy.
///
/// # Errors
/// An option it does not take, or a tree it cannot read.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if let Some(other) = rest.iter().find(|a| !matches!(a.as_str(), "--list" | "--self-test")) {
        anyhow::bail!("check-no-chip-names: unknown option `{other}` (--list, --self-test)");
    }
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    let o = check(root)?;
    if has(rest, "--list") {
        // the tree's hits as allow-list rows, for lowering the list
        util::ratchet::print_rows(&o.by_file);
    }
    let summary = o.summary();
    let mut r = o.report;
    r.note(summary);
    Ok(r.print())
}

/// Negative controls: a word's parts; the vocabulary from paths, an enum and the policy's two lists; code and strings
/// scanned and comments not, in Rust and in TypeScript; an unlisted file, a listed file with more or fewer names, a
/// row with none and a row outside the scope each found, each a failure.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-no-chip-names --self-test");
    for (word, want) in [
        ("UppNode", &["upp", "node"][..]),
        ("UPPNode", &["upp", "node"]),
        ("UPP_MASTER_HZ", &["upp", "master", "hz"]),
        ("uem_regs", &["uem", "regs"]),
        ("Lead3Mmi", &["lead3", "mmi"]),
        ("lead3mmi", &["lead3mmi"]),
        ("xyz9", &["xyz9"]),
        ("Wd2Thing", &["wd2", "thing"]),
        ("supply", &["supply"]),
        ("__x__", &["x"]),
    ] {
        let got = parts(word);
        if got != want {
            r.fail(format!("parts of `{word}`: expected {want:?}, got {got:?}"));
        }
    }
    let pol: ChipNames = match toml::from_str(
        r#"
scope = ["src/emu/**/*.rs", "web/**/*.ts"]
exempt = ["web/generated/**"]
names = ["osmo", "Xyz9"]
not_names = [{ word = "clock", why = "the tick, not a block" }]
allow = [
  { path = "src/emu/a.rs", hits = 2, until = "ZZ.17", kept = 1 },
  { path = "src/emu/b.rs", hits = 1, until = "ZZ.18" },
  { path = "src/emu/c.rs", hits = 3, until = "ZZ.18" },
  { path = "src/emu/d.rs", hits = 1, until = "ZZ.18" },
  { path = "src/gone/e.rs", hits = 1, until = "ZZ.18" },
  { path = "src/emu/f.rs", hits = 1, until = "ZZ.18", kept = 1 },
  { path = "src/emu/g.rs", hits = 1, until = "kept: a saved name", kept = 1 },
  { path = "src/emu/h.rs", hits = 2, until = "kept: a section's name" },
]
"#,
    ) {
        Ok(p) => p,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let paths: Vec<String> = [
        "src/emulator/libs/phones/ngfxe-desc/src/soc/tiku.rs",
        "src/emulator/libs/phones/ngfxe-desc/src/companion/uem.rs",
        "src/emulator/libs/hardware/ngfxe-ip-lead3/Cargo.toml",
        "src/emulator/libs/hardware/ngfxe-ip-upp/src/lib.rs",
        "src/emulator/libs/hardware/ngfxe-ip-upp/src/ctsi.rs",
        "src/emulator/libs/hardware/ngfxe-ip-upp/src/ctsi/tdma.rs",
        "src/emulator/libs/hardware/ngfxe-ip-upp/src/clock.rs",
        "src/emulator/libs/hardware/ngfxe-pmic-retu/Cargo.toml",
        "src/emulator/libs/hardware/ngfxe-part-mem/src/nor.rs",
    ]
    .iter()
    .map(|p| (*p).to_owned())
    .collect();
    let en = "/// The lines.\n#[derive(Clone)]\npub enum SocKind {\n    /// One.\n    Upp,\n    #[allow(x)]\n    \
              Wd2,\n    Omap1(u8),\n    Rap { a: Vec<Tiny> },\n}\npub enum Other { Mfi }\n";
    let v = vocab(&paths, en, &pol);
    let got: Vec<&str> = v.words.keys().map(String::as_str).collect();
    let want = [
        "ctsi", "lead3", "omap1", "osmo", "rap", "retu", "tiku", "uem", "upp", "wd2", "xyz9",
    ];
    if got != want {
        r.fail(format!("the vocabulary: expected {want:?}, got {got:?}"));
    }
    let rs = "use ngfxe_node_upp::UppNode; // the UPP node, in a comment\n\
              /* ctsi in a block comment */ let s = \"media/upp.nor\";\n\
              fn clock(supply: Midi) -> Lead3Agent { uem_regs.osmo_line() }\n\
              let tikus = Retu::new(); // tiku\n";
    let got: Vec<(usize, String, String)> = scan("x.rs", rs, &v)
        .into_iter()
        .map(|h| (h.line, h.word, h.name))
        .collect();
    let want: Vec<(usize, String, String)> = [
        (1, "ngfxe_node_upp", "upp"),
        (1, "UppNode", "upp"),
        (2, "upp", "upp"),
        (3, "Lead3Agent", "lead3"),
        (3, "uem_regs", "uem"),
        (3, "osmo_line", "osmo"),
        (4, "Retu", "retu"),
    ]
    .iter()
    .map(|(l, w, n)| (*l, (*w).to_owned(), (*n).to_owned()))
    .collect();
    if got != want {
        r.fail(format!("the Rust scan: expected {want:?}, got {got:?}"));
    }
    let ts = "const a = 'x // not a comment: upp'; // uem\n/* ctsi */ const b = `tiku ${a}`; const c = \"lead3\";\n";
    let got: Vec<(usize, String)> = scan("x.ts", ts, &v).into_iter().map(|h| (h.line, h.name)).collect();
    let want: Vec<(usize, String)> = [(1, "upp"), (2, "tiku"), (2, "lead3")]
        .iter()
        .map(|(l, n)| (*l, (*n).to_owned()))
        .collect();
    if got != want {
        r.fail(format!("the TypeScript scan: expected {want:?}, got {got:?}"));
    }
    let hit = |n: usize| {
        (1..=n)
            .map(|line| Hit {
                line,
                word: "UppNode".to_owned(),
                name: "upp".to_owned(),
                kind: "the SoC line",
            })
            .collect::<Vec<_>>()
    };
    let by_file: BTreeMap<String, Vec<Hit>> = [
        ("src/emu/a.rs", hit(2)), // as listed
        ("src/emu/b.rs", hit(2)), // a new name in a listed file
        ("src/emu/c.rs", hit(1)), // fewer than listed
        ("src/emu/x.rs", hit(1)), // an unlisted file
        ("src/emu/f.rs", hit(1)), // as listed, all of record by a count: the policy's mistake
        ("src/emu/g.rs", hit(1)), // as listed, a `kept:` row with a count: the policy's mistake
        ("src/emu/h.rs", hit(2)), // as listed, all of record
                                  // src/emu/d.rs: none, though listed; src/gone/e.rs: not scanned
    ]
    .into_iter()
    .map(|(p, h)| (p.to_owned(), h))
    .collect();
    let scanned: BTreeSet<String> = ["a", "b", "c", "d", "f", "g", "h", "x"]
        .iter()
        .map(|n| format!("src/emu/{n}.rs"))
        .collect();
    let mut judged = Report::new("x");
    let findings = judge(&pol, &by_file, &scanned, &mut judged);
    let want = [
        "src/emu/b.rs: 2 names, 1 listed -- a new chip name",
        "src/emu/c.rs: 1 names, 3 listed -- lower the row's count",
        "src/emu/x.rs:1: `UppNode` names the SoC line `upp`",
        "[chip_names] allow `src/emu/d.rs`: listed with 1 names, has none",
    ];
    for w in want {
        if !judged.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed (a finding fails): {w}"));
        }
    }
    if findings != want.len() {
        r.fail(format!("expected {} findings, got {findings}", want.len()));
    }
    // (a row's empty `until` is the policy's to refuse, when it is read: `crate::util::policy`)
    let want_hard = [
        "[chip_names] allow `src/gone/e.rs`: no source in the check's scope",
        "[chip_names] allow `src/emu/f.rs`: `kept = 1` of 1 names",
        "[chip_names] allow `src/emu/g.rs`: a `kept: …` row is all of record",
    ];
    for w in want_hard {
        if !judged.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed (the policy's mistake): {w}"));
        }
    }
    if judged.failures.len() != want.len() + want_hard.len() {
        r.fail(format!(
            "expected {} findings and {} policy mistakes, got {:?}",
            want.len(),
            want_hard.len(),
            judged.failures
        ));
    }
    // the names of record: a row's count, a `kept:` row's every name, none when the row says no count
    let of_record: Vec<usize> = pol.allow.iter().map(policy::ChipNameAllow::of_record).collect();
    if of_record != [1, 0, 0, 0, 0, 1, 1, 2] {
        r.fail(format!(
            "the names of record by row: expected [1, 0, 0, 0, 0, 1, 1, 2], got {of_record:?}"
        ));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::command;

    #[test]
    fn an_option_it_does_not_take_is_refused() {
        let root = crate::util::tree::repo_root();
        for gone in ["--strict", "--no-such-option"] {
            let e = command(&root, &[gone.to_owned()]).err().map(|e| e.to_string());
            assert!(
                e.as_deref()
                    .is_some_and(|e| e.contains(&format!("unknown option `{gone}`"))),
                "{gone}: {e:?}"
            );
        }
    }
}
