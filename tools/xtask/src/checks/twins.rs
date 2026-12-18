// SPDX-License-Identifier: MPL-2.0

//! `check-twins`: a TypeScript twin of a Rust rule is held to the Rust by cases the Rust writes
//! (`docs/architecture/apps.md`: the images' twin; `cargo xtask gen ts` writes the cases).
//!
//! `repo-policy.toml [twins]` lists each twin: its file, the Rust it follows, its cases (a file, or a folder of them
//! that one module reads) and the test that replays them. A row fails when a file is missing, when the twin's head (its
//! leading comments) does not name its cases, and when neither the test nor a module it imports by a relative path
//! imports them (a folder's by its name: `@ngfxe/core/skin-cases`). A twin no cases hold says
//! why (`uncased`); only the twins [`UNCASED`] holds may, and one with cases now fails until its `uncased` is dropped.
//! A source of the pages whose head calls it a twin and that no row lists fails, unless `mentions` says its head
//! names another file's twin.
//!
//! **Does not see**: a twin whose head does not call it one; whether the test compares every case.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use regex::Regex;

use crate::util::policy::{self, Twins};
use crate::util::report::{Check, Report};
use crate::util::tree::{Source, any_glob, files_where, paths};

/// `check-twins`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-twins", check, self_test);

/// The twins with no cases when the list was closed: `uncased` may only drop entries from it.
pub(crate) const UNCASED: &[&str] = &[
    "src/emulator/libs/app/ngfxe-core/src/audio-ring.ts",
    "src/emulator/libs/app/ngfxe-core/src/audio-worklet.ts",
];

/// The sources whose heads are read for the word: the pages' and the cores' TypeScript and JavaScript.
const SOURCES: [&str; 4] = [".ts", ".tsx", ".js", ".mjs"];

/// A source's head: its leading comment lines, up to its first line of code.
pub(crate) fn head(src: &str) -> String {
    let mut out = String::new();
    let mut block = false;
    for line in src.lines() {
        let t = line.trim_start();
        let comment = block || t.starts_with("//") || t.starts_with("/*") || t.is_empty();
        if !comment {
            break;
        }
        if t.starts_with("/*") {
            block = true;
        }
        if block && t.contains("*/") {
            block = false;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Whether `src` imports a file named `name` (a string ending in it: an `import`, a URL, a path read).
pub(crate) fn imports(src: &str, name: &str) -> bool {
    let Ok(re) = Regex::new(&format!(r#"["'`][^"'`\n]*\b{}["'`]"#, regex::escape(name))) else {
        return false;
    };
    re.is_match(src)
}

/// The files a source imports by a relative path (`./x`, `../x`), resolved against its folder: the path as written
/// and with each source extension.
pub(crate) fn relative_imports(path: &str, src: &str) -> Vec<String> {
    let re = Regex::new(r#"from\s+["'](\.\.?/[^"']+)["']"#).expect("a valid pattern");
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = Vec::new();
    for c in re.captures_iter(src) {
        let Some(spec) = c.get(1).map(|m| m.as_str()) else {
            continue;
        };
        let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
        for seg in spec.split('/') {
            match seg {
                "." => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s),
            }
        }
        let base = parts.join("/");
        out.push(base.clone());
        out.extend(SOURCES.iter().map(|e| format!("{base}{e}")));
    }
    out
}

/// The file name of a path.
fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, n)| n)
}

/// The findings: each row against the tree (`all`, the paths; `texts`, the sources read), the heads that call a file
/// a twin against the rows; `closed` the twins that may say they have no cases.
fn judge(t: &Twins, all: &BTreeSet<String>, texts: &BTreeMap<String, String>, closed: &[&str], r: &mut Report) {
    let word = Regex::new(r"(?i)\btwins?\b").expect("a valid pattern");
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    // a file of the tree, or a folder with one in it
    let there = |at: &str| all.contains(at) || all.iter().any(|p| p.starts_with(&format!("{at}/")));
    for row in &t.rows {
        let at = format!("[twins] `{}`", row.twin);
        listed.insert(row.twin.as_str());
        if !there(&row.rust) {
            r.fail(format!(
                "{at}: no Rust at `{}` (moved or gone: update the row)",
                row.rust
            ));
        }
        let Some(src) = texts.get(&row.twin) else {
            r.fail(format!("{at}: no such source"));
            continue;
        };
        let why = row.uncased.as_deref().map(str::trim).filter(|w| !w.is_empty());
        if why.is_some() && !closed.contains(&row.twin.as_str()) {
            r.fail(format!(
                "{at}: `uncased` names a new exception -- a twin comes with the cases the Rust writes"
            ));
        }
        match (row.cases.as_deref(), row.test.as_deref(), why) {
            (Some(cases), Some(test), None) => {
                let name = file_name(cases);
                if !there(cases) {
                    r.fail(format!("{at}: no cases `{cases}`"));
                }
                if !head(src).contains(name) {
                    r.fail(format!("{at}: its head names no `{name}` (the cases that hold it)"));
                }
                match texts.get(test) {
                    None => r.fail(format!("{at}: no test `{test}`")),
                    Some(tsrc) => {
                        let through = relative_imports(test, tsrc)
                            .iter()
                            .filter_map(|p| texts.get(p))
                            .any(|m| imports(m, name));
                        if !imports(tsrc, name) && !through {
                            r.fail(format!(
                                "{at}: `{test}` imports no `{name}`, nor does a module it imports -- the twin's cases \
                                 go unreplayed"
                            ));
                        }
                    }
                }
            }
            (Some(_), Some(_), Some(_)) => {
                r.fail(format!("{at}: has its cases now -- drop its `uncased`"));
            }
            (None, None, Some(_)) => {}
            _ => r.fail(format!(
                "{at}: name its `cases` and `test`, or say why it has none (`uncased`)"
            )),
        }
    }
    for (path, src) in texts {
        let page = !path.contains(".test.") && !path.contains("/test/") && !path.contains("/generated/");
        if !page || listed.contains(path.as_str()) || !word.is_match(&head(src)) {
            continue;
        }
        if !t.mentions.iter().any(|m| &m.path == path) {
            r.fail(format!(
                "{path}: its head calls it a twin and no [twins] row lists it -- a twin of a Rust rule is a row with \
                 its cases; a head naming another file's twin is a `mentions` row"
            ));
        }
    }
    for m in &t.mentions {
        if !texts.contains_key(&m.path) {
            r.fail(format!("[twins] mentions `{}`: no such source", m.path));
        }
    }
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let all: BTreeSet<String> = paths(root, Source::Worktree)?.into_iter().collect();
    let read = |p: &str| p.starts_with("src/") && SOURCES.iter().any(|e| p.ends_with(e));
    let texts: BTreeMap<String, String> = files_where(root, Source::Worktree, read)?
        .into_iter()
        .filter(|f| !any_glob(&["**/node_modules/**".to_owned()], &f.path))
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let mut r = Report::new("check-twins");
    judge(&pol.twins, &all, &texts, UNCASED, &mut r);
    r.note(format!(
        "{} twins ({} with no cases yet), {} heads naming another's",
        pol.twins.rows.len(),
        pol.twins.rows.iter().filter(|x| x.uncased.is_some()).count(),
        pol.twins.mentions.len()
    ));
    Ok(r)
}

/// The scopes `check-twins` holds to the tree: each row's files and Rust, each mention.
pub(crate) fn scopes(t: &Twins) -> Vec<(String, bool)> {
    // a path without a dot is a folder
    let whole = |p: &str| format!("{p}{}", if p.contains('.') { "" } else { "/**" });
    let mut v = Vec::new();
    for row in &t.rows {
        v.push((row.twin.clone(), false));
        v.push((whole(&row.rust), true));
        v.extend(row.cases.iter().map(|p| (whole(p), true)));
        v.extend(row.test.iter().map(|p| (p.clone(), false)));
    }
    v.extend(t.mentions.iter().map(|m| (m.path.clone(), false)));
    v
}

/// Negative controls: a head read to its first line of code; an import found as a string and not in prose; a twin held
/// by its test, by a module its test imports, by a folder of cases, and an excused one each pass; a head that names no
/// cases, a test that imports none, a missing file, a folder with no cases in it, a new `uncased`, an `uncased` with cases now and an unlisted head calling its file a
/// twin each fail; a mention passes.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-twins --self-test");
    let src = "// SPDX\n// the twin of the rule (a-cases.json)\n\n/** more */\nimport x from \"./y\";\n\
               // later: b-cases.json\n";
    if !head(src).contains("a-cases.json") || head(src).contains("b-cases.json") {
        r.fail(format!("the head: {:?}", head(src)));
    }
    if !imports(
        "import c from \"@ngfxe/core/a-cases.json\" with { type: \"json\" };",
        "a-cases.json",
    ) || imports("// replays a-cases.json", "a-cases.json")
        || imports("import c from \"./aa-cases.json\";", "a-cases.json")
    {
        r.fail("an import by its file name");
    }
    let want = vec!["web/m/x".to_owned(), "web/m/x.ts".to_owned()];
    let got = relative_imports("web/t/one.test.ts", "import { a } from \"../m/x\";\n");
    if got.iter().take(2).cloned().collect::<Vec<_>>() != want {
        r.fail(format!("a relative import resolved: {got:?}"));
    }
    let t: Twins = match toml::from_str(
        r#"
rows = [
  { twin = "web/held.ts", rust = "rust/a.rs", cases = "gen/a-cases.json", test = "web/held.test.ts" },
  { twin = "web/through.ts", rust = "rust", cases = "gen/a-cases.json", test = "web/through.test.ts" },
  { twin = "web/many.ts", rust = "rust/a.rs", cases = "gen/b-cases", test = "web/many.test.ts" },
  { twin = "web/none.ts", rust = "rust/a.rs", cases = "gen/c-cases", test = "web/none.test.ts" },
  { twin = "web/blind.ts", rust = "rust/a.rs", cases = "gen/a-cases.json", test = "web/blind.test.ts" },
  { twin = "web/unread.ts", rust = "rust/a.rs", cases = "gen/a-cases.json", test = "web/held.ts" },
  { twin = "web/excused.ts", rust = "rust/a.rs", uncased = "x" },
  { twin = "web/new-excuse.ts", rust = "rust/a.rs", uncased = "x" },
  { twin = "web/cased-excuse.ts", rust = "rust/a.rs", cases = "gen/a-cases.json", test = "web/held.test.ts", uncased = "x" },
  { twin = "web/gone.ts", rust = "rust/gone.rs" },
]
mentions = [{ path = "web/mention.ts", why = "x" }]
"#,
    ) {
        Ok(t) => t,
        Err(e) => {
            r.fail(format!("the fixture does not parse: {e}"));
            return r;
        }
    };
    let texts: BTreeMap<String, String> = [
        ("web/held.ts", "// the twin of a (a-cases.json)\nexport const a = 1;\n"),
        (
            "web/held.test.ts",
            "import c from \"../gen/a-cases.json\";\nimport { a } from \"./held\";\n",
        ),
        (
            "web/through.ts",
            "// the twin, held by gen/a-cases.json\nexport const b = 1;\n",
        ),
        ("web/through.test.ts", "import { k } from \"./kit\";\n"),
        (
            "web/kit.ts",
            "import c from \"../gen/a-cases.json\";\nexport const k = c;\n",
        ),
        ("web/many.ts", "// the twin of a (gen/b-cases)\nexport const m = 1;\n"),
        ("web/many.test.ts", "import { B } from \"@x/core/b-cases\";\n"),
        ("web/none.ts", "// the twin of a (gen/c-cases)\nexport const n = 1;\n"),
        ("web/none.test.ts", "import { C } from \"@x/core/c-cases\";\n"),
        ("web/blind.ts", "// the twin of a\nexport const c = 1;\n"),
        ("web/blind.test.ts", "import { c } from \"./blind\";\n"),
        ("web/unread.ts", "// the twin (a-cases.json)\nexport const d = 1;\n"),
        ("web/excused.ts", "// a twin of rust/a.rs\nexport const e = 1;\n"),
        ("web/new-excuse.ts", "// a twin\nexport const f = 1;\n"),
        ("web/cased-excuse.ts", "// a twin (a-cases.json)\nexport const g = 1;\n"),
        (
            "web/stray.ts",
            "// the page's twin of the Rust rule\nexport const h = 1;\n",
        ),
        (
            "web/mention.ts",
            "// reads through ./held.ts, the twin of a\nexport const i = 1;\n",
        ),
        ("web/plain.ts", "// nothing\nconst twin = 1;\n"),
    ]
    .into_iter()
    .map(|(p, s)| (p.to_owned(), s.to_owned()))
    .collect();
    let mut all: BTreeSet<String> = texts.keys().cloned().collect();
    all.extend(["rust/a.rs", "gen/a-cases.json", "gen/b-cases/one.json"].map(str::to_owned));
    let mut got = Report::new("x");
    judge(&t, &all, &texts, &["web/excused.ts", "web/cased-excuse.ts"], &mut got);
    let want = [
        "[twins] `web/none.ts`: no cases `gen/c-cases`",
        "[twins] `web/blind.ts`: its head names no `a-cases.json`",
        "[twins] `web/blind.ts`: `web/blind.test.ts` imports no `a-cases.json`",
        "[twins] `web/unread.ts`: `web/held.ts` imports no `a-cases.json`",
        "[twins] `web/new-excuse.ts`: `uncased` names a new exception",
        "[twins] `web/cased-excuse.ts`: has its cases now",
        "[twins] `web/gone.ts`: no Rust at `rust/gone.rs`",
        "[twins] `web/gone.ts`: no such source",
        "web/stray.ts: its head calls it a twin and no [twins] row lists it",
    ];
    for w in want {
        if !got.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if got.failures.len() != want.len() {
        r.fail(format!("expected {} findings, got {:?}", want.len(), got.failures));
    }
    r
}
