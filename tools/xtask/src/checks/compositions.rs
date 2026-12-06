// SPDX-License-Identifier: MPL-2.0

//! `check-compositions`: one machine composition per family — the hardware's.
//!
//! The DSP mode selects a second machine composition on the UPP8M: the HLE composition, a memory map of its own
//! (`MemoryMap::Hle`), the IP models' LLE-only halves (`Option<LlePart<T>>`, made by `ngfxe_emu_core::lle::part` or
//! `lle::build`) and a register table per DSP mode (`REGS_LLE`). That composition is the UPP's alone, kept until it is
//! converged or retired; a new model, node or family never copies the idiom. This check makes the rule checkable: over
//! `[compositions] scope`'s sources, comments and strings left out, it counts the idiom's forms outside `allow` (the
//! UPP's IP and node crates) and fails on any hit in a file `sites` does not list, on more hits in a listed file than
//! its row says (a new site), and on fewer (lower the count, or drop the row with the change that removed them): the
//! sites only shrink.
//!
//! **Does not see**: the idiom under any other name. It finds four spellings ([`FORMS`]: `Option<LlePart<…>>`,
//! `lle::part` or `lle::build`, `MemoryMap::Hle`, a register table named `…REGS_LLE` or `…REGS_HLE`); a second
//! composition written with other types, or a type alias over these, passes.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::util::lex::code_only;
use crate::util::policy::{self, Compositions};
use crate::util::{ratchet::Standing, report::Report, tree::Source, tree::any_glob, tree::files_where};

use crate::util::report::Check;

/// `check-compositions`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-compositions", check, self_test);

/// The idiom's forms: what each matches (on code with comments and strings blanked) and its name in a finding.
const FORMS: [(&str, &str); 4] = [
    (
        r"\bOption\s*<\s*(?:[A-Za-z_][A-Za-z0-9_]*\s*::\s*)*LlePart\s*<",
        "an LLE-only half, `Option<LlePart<…>>`",
    ),
    (
        r"\blle\s*::\s*(?:part|build)\b",
        "an LLE-only half made, `lle::part`/`lle::build`",
    ),
    (
        r"\bMemoryMap\s*::\s*Hle\b",
        "the HLE composition's memory map, `MemoryMap::Hle`",
    ),
    (
        r"\b(?:[A-Z0-9_]*_)?REGS_(?:LLE|HLE)\b",
        "a register table per DSP mode, `…REGS_LLE`",
    ),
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
    let mut out: Vec<(usize, usize, &'static str)> = forms
        .iter()
        .flat_map(|(re, what)| re.find_iter(&code).map(move |m| (m.start(), *what)))
        .map(|(at, what)| (at, line_of(at), what))
        .collect();
    out.sort_unstable();
    out.into_iter().map(|(_, line, what)| (line, what)).collect()
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let c = &pol.compositions;
    let forms = forms();
    let mut hits: BTreeMap<String, Vec<(usize, &'static str)>> = BTreeMap::new();
    let mut scanned = 0usize;
    let keep = |p: &str| p.ends_with(".rs") && any_glob(&c.scope, p) && !any_glob(&c.allow, p);
    for f in files_where(root, Source::Worktree, keep)? {
        scanned += 1;
        let found = scan(&forms, &String::from_utf8_lossy(&f.data));
        if !found.is_empty() {
            hits.insert(f.path, found);
        }
    }
    let mut r = Report::new("check-compositions");
    judge(c, &hits, &mut r);
    r.note(format!(
        "{scanned} sources scanned outside the UPP's crates; {} hits in {} files, {} listed",
        hits.values().map(Vec::len).sum::<usize>(),
        hits.len(),
        c.sites.len()
    ));
    Ok(r)
}

/// The findings for the hits found outside `allow`, by file, against the listed sites.
fn judge(c: &Compositions, hits: &BTreeMap<String, Vec<(usize, &'static str)>>, r: &mut Report) {
    for (path, found) in hits {
        let listed = c.sites.iter().find(|s| &s.path == path).map(|s| s.hits);
        match Standing::of(found.len(), listed) {
            Standing::Unlisted => {
                for (line, what) in found {
                    r.fail(format!(
                        "{path}:{line}: {what} outside the UPP's crates — one machine composition per family, the \
                         hardware's: an LLE model has no HLE half, and an HLE replaces a DSP's program inside that \
                         composition"
                    ));
                }
            }
            Standing::Grown(listed) => r.fail(format!(
                "{path}: {} hits, {listed} listed — a new site of the two-composition idiom (lines {})",
                found.len(),
                found.iter().map(|(l, _)| l.to_string()).collect::<Vec<_>>().join(", ")
            )),
            Standing::Shrunk(listed) => r.fail(format!(
                "{path}: {} hits, {listed} listed — lower the row's count in repo-policy.toml [compositions]",
                found.len()
            )),
            Standing::Held => {}
        }
    }
    for s in &c.sites {
        if any_glob(&c.allow, &s.path) {
            r.fail(format!(
                "[compositions] site `{}`: inside the allowed crates (drop the row)",
                s.path
            ));
        } else if !hits.contains_key(&s.path) {
            r.fail(format!(
                "[compositions] site `{}`: listed with {} hits, has none ({} removed them: drop the row)",
                s.path, s.hits, s.until
            ));
        }
        if s.until.trim().is_empty() || s.why.trim().is_empty() {
            r.fail(format!(
                "[compositions] site `{}`: say until when (the change that removes it) and why",
                s.path
            ));
        }
    }
}

/// Negative controls: each form is found at its line and comments, strings and similar names are not; a hit in an
/// unlisted file, a listed file with more or fewer hits, and a row with none are each a finding.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-compositions --self-test");
    let forms = forms();
    let src = "pub lle: Option<LlePart<AccifLle>>,\n\
               // Option<LlePart<T>> in a comment\n\
               const S: &str = \"MemoryMap::Hle in a string\";\n\
               x.lle = ngfxe_emu_core::lle::part(half);\n\
               _ => MemoryMap::Hle,\n\
               fn table() -> RegTable<Ctsi> { if lle { dsp::REGS_LLE } else { REGS } }\n\
               dsp: Option<ngfxe_emu_core::lle::LlePart<DspFabric>>,\n\
               struct A { agent: ngfxe_subsys_lead3::agent::Agent<Bus>, maybe: Option<Box<LlePart2>> }\n\
               const DSP_LLE: bool = true; DspSetup::Hle; MemoryMap::Hlex; lle_part(x);\n";
    let got: Vec<usize> = scan(&forms, src).into_iter().map(|(l, _)| l).collect();
    let want = vec![1, 4, 5, 6, 7];
    if got != want {
        r.fail(format!("expected hits at lines {want:?}, got {got:?}"));
    }
    let policy: Compositions = match toml::from_str(
        r#"
scope = ["src/**/*.rs"]
allow = ["src/emulator/libs/hardware/ngfxe-ip-upp/**"]
sites = [
  { path = "src/emu/a.rs", hits = 2, until = "ZZ.24", why = "x" },
  { path = "src/emu/b.rs", hits = 1, until = "ZZ.18", why = "x" },
  { path = "src/emu/c.rs", hits = 1, until = "ZZ.18", why = "x" },
  { path = "src/emu/d.rs", hits = 1, until = "ZZ.1", why = "x" },
]
"#,
    ) {
        Ok(p) => p,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let hit = |n: usize| (1..=n).map(|l| (l, "f")).collect::<Vec<_>>();
    let hits: BTreeMap<String, Vec<(usize, &'static str)>> = [
        ("src/emu/a.rs", hit(2)), // as listed
        ("src/emu/b.rs", hit(2)), // a new site in a listed file
        ("src/emu/c.rs", hit(1)), // as listed
        ("src/hw/x.rs", hit(1)),  // an unlisted file
                                  // src/emu/d.rs: none, though listed
    ]
    .into_iter()
    .map(|(p, h)| (p.to_owned(), h))
    .collect();
    let mut got = Report::new("x");
    judge(&policy, &hits, &mut got);
    let want = [
        "src/emu/b.rs: 2 hits, 1 listed — a new site",
        "src/hw/x.rs:1: f outside the UPP's crates",
        "[compositions] site `src/emu/d.rs`: listed with 1 hits, has none",
    ];
    for w in want {
        if !got.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if got.failures.len() != want.len() {
        r.fail(format!("expected {} findings, got {:?}", want.len(), got.failures));
    }
    let mut fewer = Report::new("x");
    let one: BTreeMap<String, Vec<(usize, &'static str)>> = [("src/emu/a.rs".to_owned(), hit(1))].into();
    judge(&policy, &one, &mut fewer);
    if !fewer
        .failures
        .iter()
        .any(|f| f.contains("src/emu/a.rs: 1 hits, 2 listed — lower"))
    {
        r.fail(format!("fewer hits than listed not found: {:?}", fewer.failures));
    }
    r
}
