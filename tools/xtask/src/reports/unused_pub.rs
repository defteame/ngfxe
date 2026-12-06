// SPDX-License-Identifier: MPL-2.0

//! `unused-pub`: the public items nothing names, or only their own crate — a report, never a gate.
//!
//! The compiler's `dead_code` lint sees no `pub` item, and `unreachable_pub` only a `pub` that cannot be reached from
//! its crate's root: nothing finds a reachable `pub` that nobody, or no other crate, uses. This lexical scan does.
//!
//! **What it reads**: every tracked Rust source under `src/`, `tools/` and `tests/`, comments left out (strings are
//! read: a name in a string counts as a use). **A re-export names nothing**: in a `pub use` (any `pub(…) use`) only a
//! segment a path goes through (`a::Inner::…`) and an alias's source (`Inner` of `Inner as Alias`) count, so an item
//! only re-exported is as unused as one never named. A private `use` counts whole: an unused import fails the gate's
//! lints, so what one imports is used there (a trait for its methods too).
//!
//! **A candidate** is a plain `pub` item — `fn`, `struct`, `enum`, `trait`, `type`, `const`, `static`, `union`, or a
//! `macro_rules!` — defined outside test code, whose name
//!
//! - **A** occurs nowhere but at its definition (a re-export aside), or
//! - **B** occurs elsewhere only in test code (a `tests/`, `benches/` or `examples/` folder, the fuzz targets, what
//!   follows a file's first `#[cfg(test)]`), or
//! - **C** occurs only inside its own unit — its crate's library, or its program — and nowhere in another crate, a
//!   re-export included: a candidate for `pub(crate)`. Where the crate's own `tests/`, `benches/` or `examples/` name
//!   it too, the line says so: those are other units, and narrowing it takes them along.
//!
//! A crate is its folder (`src/<product>/apps/<crate>/`, `src/<product>/libs/<group>/<crate>/`,
//! `tools/<kit>/<crate>/`, `tools/xtask/`, `tests/`). Its units: the library (`src/`, its programs aside), the programs
//! (`src/main.rs`, `src/bin/`; all of `src/` where there is no `src/lib.rs`), the build script and the test folders.
//!
//! **A lead, not a finding.** The scan counts names, not paths: a second item of the same name hides a candidate, and
//! an item reached without its name being written (a trait method called through the trait, a `#[wasm_bindgen]` or
//! `#[no_mangle]` export, a macro's expansion, a constant another check reads from the source) is listed though used.
//! In class C, a type another crate reaches through a public signature without naming it must stay `pub`, and a file
//! another package compiles in counts as its own folder's crate's. So the command prints and passes; it has no step in
//! the gate. `--crate NAME` narrows the list; `--self-test` proves every class on planted sources.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::util::report::Print as _;
use crate::util::{self, report::Report, tree::Source};

/// Where the sources are read.
const TOPS: [&str; 3] = ["src/", "tools/", "tests/"];

/// Names too common to count: every type has them.
const COMMON: [&str; 6] = ["main", "new", "default", "fmt", "from", "drop"];

/// A part of a crate that is compiled apart: what one part names of another must be `pub`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    /// `src/`, its programs aside.
    Library,
    /// `src/main.rs` and `src/bin/`, or all of `src/` in a crate without a library.
    Program,
    /// `build.rs`.
    Build,
    /// `tests/`, `benches/` and `examples/`.
    Tests,
}

/// One candidate.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) krate: String,
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) kind: String,
    pub(crate) name: String,
    /// `A`: named nowhere else; `B`: elsewhere only in test code; `C`: only inside its own unit.
    pub(crate) class: char,
    /// For `C`: its crate's own test folders name it too.
    pub(crate) own_tests: bool,
}

/// The crate a source belongs to, by its path, and the path inside the crate's folder: `src/<product>/apps/<crate>/…`,
/// `src/<product>/libs/<group>/<crate>/…`, `tools/<kit>/<crate>/…` (`tools/xtask/…` is xtask's), else its top-level
/// folder.
fn crate_of(path: &str) -> (&str, &str) {
    let parts: Vec<&str> = path.split('/').collect();
    let (krate, depth) = match parts.as_slice() {
        ["src", _, "apps", krate, _, ..] => (*krate, 4),
        ["src", _, "libs", _, krate, _, ..] => (*krate, 5),
        ["tools", "xtask", _, ..] => ("xtask", 2),
        ["tools", _, krate, _, ..] => (*krate, 3),
        [top, _, ..] => (*top, 1),
        _ => return (path, ""),
    };
    (krate, path.splitn(depth + 1, '/').nth(depth).unwrap_or_default())
}

/// The unit a path inside a crate's folder is of, by the path alone (a crate without a library: [`candidates`]).
fn unit_of(inside: &str) -> Unit {
    match inside.split('/').next() {
        Some("tests" | "benches" | "examples") => Unit::Tests,
        _ if inside == "build.rs" => Unit::Build,
        _ if inside == "src/main.rs" || inside.starts_with("src/bin/") => Unit::Program,
        _ => Unit::Library,
    }
}

/// Whether a whole file is test code.
fn test_path(path: &str) -> bool {
    path.starts_with("tests/")
        || path.starts_with("tools/fuzz/ngfxe-fuzz-targets/")
        || path.contains("/tests/")
        || path.contains("/benches/")
        || path.contains("/examples/")
        || path.ends_with("/tests.rs")
}

/// Whether a byte continues an identifier.
fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The identifiers of a text, each with its offset.
fn identifiers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            if b[i].is_ascii_alphabetic() || b[i] == b'_' {
                let start = i;
                while i < b.len() && ident_byte(b[i]) {
                    i += 1;
                }
                return Some((start, &text[start..i]));
            }
            i += 1;
        }
        None
    })
}

/// The re-exports of a source (`pub use …;`, any `pub(…) use`), as byte ranges, found in its code alone — `code_only`,
/// comments and strings blanked, so a `pub use` in a string is none.
fn reexports(code_only: &str, re: &Regex) -> Vec<(usize, usize)> {
    re.find_iter(code_only)
        .map(|m| {
            let end = code_only[m.end()..]
                .find(';')
                .map_or(code_only.len(), |k| m.end() + k + 1);
            (m.start(), end)
        })
        .collect()
}

/// What one name of a re-export is: a use (`Some(true)`: an alias's source, which exposes the item under another
/// name), a segment a path goes through (`Some(false)`), or nothing (`None`: a name re-exported, an alias, a keyword).
fn in_reexport(code: &str, end: usize) -> Option<bool> {
    let after = code[end..].trim_start();
    if after.starts_with("::") {
        Some(false)
    } else if after
        .strip_prefix("as")
        .is_some_and(|r| !r.as_bytes().first().copied().is_some_and(ident_byte))
    {
        Some(true)
    } else {
        None
    }
}

/// How a name occurs: how often as a use, how often of those in test code, at which crates' units (a re-export's
/// name included), and whether a re-export makes an alias of it.
#[derive(Default)]
struct Uses<'a> {
    all: usize,
    in_tests: usize,
    at: BTreeSet<(&'a str, Unit)>,
    aliased: bool,
}

/// The candidates of `sources` (path, text): module docs.
pub(crate) fn candidates<'a>(sources: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Candidate> {
    let def = Regex::new(
        r#"^\s*pub\s+(?:(?:const|async|unsafe|extern\s+"C")\s+)*(fn|struct|enum|trait|type|const|static|union)\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)"#,
    )
    .expect("the definition's pattern compiles");
    let mac = Regex::new(r"^\s*macro_rules!\s+([A-Za-z_][A-Za-z0-9_]*)").expect("the macro's pattern compiles");
    let reexport = Regex::new(r"\bpub(?:\s*\([^)]*\))?\s+use\b").expect("the re-export's pattern compiles");
    let sources: Vec<(&str, &str)> = sources.collect();
    // a crate with no library: its `src/` is its programs'
    let libraries: BTreeSet<&str> = sources
        .iter()
        .map(|(p, _)| crate_of(p))
        .filter(|(_, inside)| *inside == "src/lib.rs")
        .map(|(k, _)| k)
        .collect();
    let place = |path: &'a str| {
        let (krate, inside) = crate_of(path);
        match unit_of(inside) {
            Unit::Library if !libraries.contains(krate) => (krate, Unit::Program),
            unit => (krate, unit),
        }
    };
    // every name's occurrences
    let mut names: BTreeMap<&str, Uses> = BTreeMap::new();
    let mut read: Vec<(&str, String, usize)> = Vec::new();
    for (path, text) in sources {
        let code = util::lex::without_comments(text);
        let at = place(path);
        // a source's own test code begins at its first `#[cfg(test)]`
        let cut = if test_path(path) {
            0
        } else {
            code.find("#[cfg(test)]").unwrap_or(code.len())
        };
        let spans = reexports(&util::lex::code_only(text), &reexport);
        let mut span = spans.iter().peekable();
        for (start, name) in identifiers(&code) {
            while span.next_if(|(_, end)| *end <= start).is_some() {}
            // a use (whether it is an alias's source), or a name a re-export only re-exports
            let counted = match span.peek() {
                Some((from, _)) if *from <= start => in_reexport(&code, start + name.len()),
                _ => Some(false),
            };
            // the source's own bytes: blanking changed comments alone, and no identifier is in one
            let uses = names.entry(&text[start..start + name.len()]).or_default();
            uses.at.insert(at);
            if let Some(aliased) = counted {
                uses.all += 1;
                uses.in_tests += usize::from(start >= cut);
                uses.aliased |= aliased;
            }
        }
        read.push((path, code, cut));
    }
    let mut out = Vec::new();
    for (path, code, cut) in &read {
        let (krate, unit) = place(path);
        for (no, line) in code[..*cut].lines().enumerate() {
            let found = def
                .captures(line)
                .map(|c| (c[1].to_owned(), c[2].to_owned()))
                .or_else(|| mac.captures(line).map(|c| (String::from("macro"), c[1].to_owned())));
            let Some((kind, name)) = found else { continue };
            if COMMON.contains(&name.as_str()) {
                continue;
            }
            let Some(uses) = names.get(name.as_str()) else { continue };
            let own_tests = uses.at.contains(&(krate, Unit::Tests));
            let class = if uses.all <= 1 {
                'A'
            } else if uses.all - uses.in_tests <= 1 {
                'B'
            } else if !uses.aliased
                && uses
                    .at
                    .iter()
                    .all(|&(k, u)| k == krate && (u == unit || u == Unit::Tests))
            {
                'C'
            } else {
                continue;
            };
            out.push(Candidate {
                krate: krate.to_owned(),
                path: (*path).to_owned(),
                line: no + 1,
                kind,
                name,
                class,
                own_tests: class == 'C' && own_tests,
            });
        }
    }
    out.sort_by(|a, b| (&a.krate, &a.path, a.line).cmp(&(&b.krate, &b.path, b.line)));
    out
}

/// What a class's line says.
fn says(c: &Candidate) -> &'static str {
    match (c.class, c.own_tests) {
        ('A', _) => "named nowhere else",
        ('B', _) => "named elsewhere only in test code",
        (_, false) => "named only inside its own crate's unit",
        (_, true) => "named only inside its own crate's unit and its own test folders",
    }
}

/// `cargo xtask unused-pub [--crate NAME]... | --self-test`: the report printed; it passes whatever it lists.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if rest.iter().any(|a| a == "--self-test") {
        return Ok(self_test().print());
    }
    let mut only: Vec<&str> = Vec::new();
    let mut args = rest.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--crate" => only.push(
                args.next()
                    .map(String::as_str)
                    .ok_or_else(|| anyhow::anyhow!("unused-pub: --crate takes a crate's name"))?,
            ),
            other => anyhow::bail!("unused-pub: unknown option `{other}` (--crate NAME, --self-test)"),
        }
    }
    let files: Vec<(String, String)> = util::tree::files_where(root, Source::Worktree, |p| p.ends_with(".rs"))?
        .into_iter()
        .filter(|f| f.path.ends_with(".rs") && TOPS.iter().any(|t| f.path.starts_with(t)))
        .map(|f| {
            let text = String::from_utf8_lossy(&f.data).into_owned();
            (f.path, text)
        })
        .collect();
    let all = candidates(files.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut r = Report::new("unused-pub");
    let (mut a, mut b, mut c, mut with_tests) = (0, 0, 0, 0);
    let mut crates = BTreeSet::new();
    for x in all
        .iter()
        .filter(|x| only.is_empty() || only.contains(&x.krate.as_str()))
    {
        match x.class {
            'A' => a += 1,
            'B' => b += 1,
            _ => {
                c += 1;
                with_tests += usize::from(x.own_tests);
            }
        }
        crates.insert(x.krate.as_str());
        println!(
            "unused-pub: {}: {}:{}: {} `{}` ({})",
            x.class,
            x.path,
            x.line,
            x.kind,
            x.name,
            says(x)
        );
    }
    r.note(format!(
        "{} sources read; {} candidates in {} crates: {a} named nowhere else (A), {b} named only in test code (B), \
         {c} named only inside their own crate's unit (C, {with_tests} of them also in their crate's test folders) \
         -- leads, not findings: a name is counted, not a path (module docs)",
        files.len(),
        a + b + c,
        crates.len()
    ));
    Ok(r.print())
}

/// Negative controls over planted sources of three crates and a trial: an item nobody names is A, and so is one only
/// re-exported; one only a test names (in the crate's own test module, or in a tests' folder) is B; one only its own
/// unit names is C, said apart when its crate's own test folder names it too; one another crate names — by its name,
/// through a public alias, in a re-export, or in a private `use` that imports a trait for its methods — or that its
/// crate's program names from its library is none of them. A `pub(crate)` item, a common name and a definition inside
/// test code are not candidates; a name written only in a comment is no use, and a re-export written in a string is
/// none (the names in it count, as a string's do).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("unused-pub --self-test");
    let lib = "//! the crate\n\
               pub fn used_by_another() {}\n\
               pub fn never_named() {}\n\
               pub fn tested_here() {}\n\
               pub fn tested_in_a_trial() {}\n\
               pub struct Seen;\n\
               pub struct OnlyInAComment; // see `OnlyInAComment`\n\
               pub const fn used_inside() -> u8 { 1 }\n\
               pub(crate) fn inner() -> u8 { used_inside() + REEXPORTED_ELSEWHERE + checked_by_its_tests() }\n\
               pub fn new() {}\n\
               pub unsafe extern \"C\" fn exported_by_name() {}\n\
               macro_rules! lonely_macro { () => {}; }\n\
               pub static mut COUNTER: u8 = 0;\n\
               pub use state::ONLY_REEXPORTED;\n\
               pub use state::{REACHED_BY_ALIAS as ALIASED, REEXPORTED_ELSEWHERE};\n\
               pub trait ForItsMethods { fn m(&self) {} }\n\
               impl ForItsMethods for Seen {}\n\
               pub fn checked_by_its_tests() -> u8 { 1 }\n\
               pub fn for_its_program() {}\n\
               fn quoted() -> &'static str { \"pub use state::NAMED_IN_A_STRING;\" }\n\
               #[cfg(test)]\n\
               mod tests {\n\
                   pub fn a_test_helper() {}\n\
                   #[test]\n\
                   fn t() { super::tested_here(); }\n\
               }\n";
    let state = "pub const ONLY_REEXPORTED: u8 = 1;\n\
                 pub const REACHED_BY_ALIAS: u8 = 2;\n\
                 pub const REEXPORTED_ELSEWHERE: u8 = 3;\n\
                 pub const NAMED_IN_A_STRING: u8 = 4;\n";
    let its_program = "fn main() { ngfxe_x_one::for_its_program() }\n";
    let its_test = "#[test]\nfn it() { assert_eq!(ngfxe_x_one::checked_by_its_tests(), 1); }\n";
    let other = "use ngfxe_x_one::{ForItsMethods, Seen, used_by_another};\n\
                 pub fn glue(_: Seen) { used_by_another(); Seen.m(); }\n\
                 fn main() { glue(Seen); let _ = ngfxe_x_one::ALIASED; }\n";
    let facade = "pub use ngfxe_x_one::REEXPORTED_ELSEWHERE;\n";
    let trial = "#[test]\nfn it() { ngfxe_x_one::tested_in_a_trial(); }\n";
    let one = "src/x/libs/y/ngfxe-x-one";
    let sources = [
        (format!("{one}/src/lib.rs"), lib),
        (format!("{one}/src/state.rs"), state),
        (format!("{one}/src/main.rs"), its_program),
        (format!("{one}/tests/it.rs"), its_test),
        ("src/x/apps/ngfxe-x-two/src/main.rs".to_owned(), other),
        ("src/x/libs/y/ngfxe-x-facade/src/lib.rs".to_owned(), facade),
        ("tests/tests/a_trial.rs".to_owned(), trial),
    ];
    let got: Vec<(char, String, usize, bool)> = candidates(sources.iter().map(|(p, t)| (p.as_str(), *t)))
        .into_iter()
        .map(|c| (c.class, c.name, c.line, c.own_tests))
        .collect();
    let want: Vec<(char, String, usize, bool)> = [
        ('A', "never_named", 3, false),
        ('B', "tested_here", 4, false),
        ('B', "tested_in_a_trial", 5, false),
        ('A', "OnlyInAComment", 7, false),
        ('C', "used_inside", 8, false),
        ('A', "exported_by_name", 11, false),
        ('A', "lonely_macro", 12, false),
        ('A', "COUNTER", 13, false),
        ('C', "checked_by_its_tests", 18, true),
        ('A', "ONLY_REEXPORTED", 1, false),
        ('C', "NAMED_IN_A_STRING", 4, false),
        ('C', "glue", 2, false),
    ]
    .map(|(class, name, line, own)| (class, name.to_owned(), line, own))
    .into();
    if got != want {
        r.fail(format!("expected {want:?}, got {got:?}"));
    }
    for (path, want) in [
        ("src/x/libs/y/ngfxe-x-one/src/lib.rs", ("ngfxe-x-one", "src/lib.rs")),
        ("src/x/apps/ngfxe-x-two/src/main.rs", ("ngfxe-x-two", "src/main.rs")),
        ("tools/kit/ngfxe-x-kit/src/lib.rs", ("ngfxe-x-kit", "src/lib.rs")),
        ("tests/tests/a_trial.rs", ("tests", "tests/a_trial.rs")),
        ("tools/xtask/src/main.rs", ("xtask", "src/main.rs")),
    ] {
        if crate_of(path) != want {
            r.fail(format!("the crate of {path}: {:?}, expected {want:?}", crate_of(path)));
        }
    }
    for (inside, want) in [
        ("src/lib.rs", Unit::Library),
        ("src/a/b.rs", Unit::Library),
        ("src/main.rs", Unit::Program),
        ("src/bin/tool.rs", Unit::Program),
        ("build.rs", Unit::Build),
        ("tests/it.rs", Unit::Tests),
        ("benches/b.rs", Unit::Tests),
        ("examples/e.rs", Unit::Tests),
    ] {
        if unit_of(inside) != want {
            r.fail(format!(
                "the unit of {inside}: {:?}, expected {want:?}",
                unit_of(inside)
            ));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::self_test;

    #[test]
    fn the_self_test_passes() {
        let r = self_test();
        assert!(r.failures.is_empty(), "{:#?}", r.failures);
    }
}
