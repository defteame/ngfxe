// SPDX-License-Identifier: MPL-2.0

//! `notices`: the third-party notices of the Rust half of what each build ships (the crates a program links, other
//! projects' code inside ngfxe's crates, and what a program carries that no package declares), rendered from the
//! packages themselves, never kept by hand. The pages' npm packages are their builds' own (`@ngfxe/ui-kit`'s
//! `build/notices.ts`); `web build` adds this half for the WebAssembly modules a page loads.
//!
//! - **The crates** a program links: `cargo tree` of its package for its target and features, normal edges without
//!   procedural macros (nothing of theirs is linked). Each crate with its licence and the texts of its licence files
//!   (`LICENSE*`, `LICENCE*`, `COPYING*`, `NOTICE*`, `UNLICENSE*`, a manifest's `license-file`), each text once,
//!   numbered; an MPL-2.0 crate with where its source is. A crate with no licence file is a row of `repo-policy.toml
//!   [notices] crates`: its licence (the standard text, in [`TEXTS`]) and, where the licence names its holders, the
//!   copyright line read from its repository. A crate with other projects' licence files below its root (`ring`:
//!   fiat-crypto's, once_cell's) is a row of `[notices] nested`, those files listed after its root's
//!   ([`nested_files`]).
//! - **Code from other projects** in ngfxe's crates a program links: every source file whose SPDX expression is more
//!   than MPL-2.0 (`MPL-2.0 AND BSD-3-Clause`, …) with the notice it keeps (its first fenced `text` block that names a
//!   copyright), as that licence asks a binary's documents to carry it.
//! - **The rest** (`[notices] extras`): the Rust standard library in every program, musl in a program built for musl,
//!   the WebView2 SDK's loader where `webview2-com-sys` is linked, in the Android app what the NDK links in and the
//!   library its shell carries — each with its licence's text from [`TEXTS`].
//!
//! `notices check` (the fast tier) holds the records to the shipped programs (the web app's and the studio's modules,
//! the gateway, the two desktop programs, the Android app's library): every crate with a licence file or a row (and no
//! row for a crate none ships), every row's licence one whose text is here, every file of other projects with its
//! notice (in ngfxe's crates and its npm packages' `src/`, [`npm_other_code`]), every extra's text here, every nested
//! row's crate shipped with its files. `notices gateway|web-app|studio|android [--out FILE]` writes a set's notices (the
//! gateway's image takes them).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::util::args::{has, value};
use crate::util::policy::{NoticeExtra, NoticeNested, NoticeRecord};
use crate::util::report::Print as _;
use crate::util::report::Report;

/// The licence texts' folder: the standard texts a row's licence takes, and the extras' (text files: no SPDX line).
/// Every page's build reads them too (`@ngfxe/ui-kit`'s `build/notices.ts`): data the products ship, not xtask's.
pub(crate) const TEXTS: &str = "data/licences";

/// The notices' file, beside a page or in an image.
pub(crate) const FILE: &str = "THIRD-PARTY-NOTICES.txt";

const USAGE: &str = "usage: cargo xtask notices check | notices gateway|web-app|studio|android [--out FILE]";

/// A program: a package built for a target, with cargo's feature flags.
#[derive(Clone, Debug)]
pub(crate) struct LinkTarget {
    pub(crate) package: String,
    pub(crate) target: String,
    pub(crate) features: Vec<String>,
}

impl LinkTarget {
    pub(crate) fn new(package: &str, target: &str, features: &[&str]) -> LinkTarget {
        LinkTarget {
            package: package.to_owned(),
            target: target.to_owned(),
            features: features.iter().map(|f| (*f).to_owned()).collect(),
        }
    }
}

/// The studio's package: its two modules are the studio page's, every other module the app's.
const STUDIO_PACKAGE: &str = "ngfxe-fw-studio";

/// The web app's WebAssembly modules (`crate::ship::web::modules::MODULES` but the studio's).
pub(crate) fn web_app() -> Vec<LinkTarget> {
    web_modules(|p| p != STUDIO_PACKAGE)
}

/// The firmware studio's page's modules.
pub(crate) fn web_studio() -> Vec<LinkTarget> {
    web_modules(|p| p == STUDIO_PACKAGE)
}

fn web_modules(keep: impl Fn(&str) -> bool) -> Vec<LinkTarget> {
    crate::ship::web::modules::MODULES
        .iter()
        .map(|m| &m.module)
        .filter(|m| keep(m.package))
        .map(|m| LinkTarget::new(m.package, "wasm32-unknown-unknown", m.features))
        .collect()
}

/// The gateway's image's one program (its Dockerfile's build: a static musl binary).
pub(crate) fn gateway() -> Vec<LinkTarget> {
    vec![LinkTarget::new("ngfxe-gateway", "x86_64-unknown-linux-musl", &[])]
}

/// The desktop programs, as their portable zips carry them.
pub(crate) fn desktop() -> Vec<LinkTarget> {
    use crate::ship::desktop::FAMILIES;
    [
        ("ngfxe-desktop", FAMILIES),
        ("ngfxe-cli", FAMILIES),
        (STUDIO_PACKAGE, ""),
    ]
    .iter()
    .map(|(p, features)| LinkTarget::new(p, "x86_64-pc-windows-msvc", &["--features", features]))
    .collect()
}

/// The Android app's library (what else the app carries is its page, with the page's own notices).
pub(crate) fn android() -> Vec<LinkTarget> {
    use crate::ship::android::setup::TARGET;
    vec![LinkTarget::new(
        "ngfxe-android",
        TARGET,
        &["--features", crate::ship::desktop::FAMILIES],
    )]
}

/// A set of programs whose notices ship together: the name `notices` takes, the heading its notices start with, its
/// programs.
pub(crate) struct Set {
    pub(crate) name: &'static str,
    pub(crate) heading: &'static str,
    programs: fn() -> Vec<LinkTarget>,
}

impl Set {
    /// The set's notices (its programs' Rust half, under its heading).
    pub(crate) fn render(&self, root: &Path) -> Result<String> {
        render(root, self.heading, &(self.programs)())
    }
}

/// The gateway's image: `gateway image` writes its notices into the image.
pub(crate) const GATEWAY: Set = Set {
    name: "gateway",
    heading: "ngfxe-gateway's image (the program /ngfxe-gateway)",
    programs: gateway,
};
/// The web app's modules: the web build appends their notices to the app's page's (and `@ngfxe/core`'s demo's).
pub(crate) const WEB_APP: Set = Set {
    name: "web-app",
    heading: "ngfxe's web app: its WebAssembly modules",
    programs: web_app,
};
/// The studio's modules: the web build appends their notices to the studio's page's.
pub(crate) const STUDIO: Set = Set {
    name: "studio",
    heading: "ngfxe's firmware studio: its WebAssembly modules",
    programs: web_studio,
};

/// The Android app's library: `android build` appends its notices to the page's in the app's file.
pub(crate) const ANDROID: Set = Set {
    name: "android",
    heading: "ngfxe for Android: its library",
    programs: android,
};

/// The sets, the one table of their headings (`notices gateway|web-app|studio|android` writes what ships).
pub(crate) const SETS: [&Set; 4] = [&GATEWAY, &WEB_APP, &STUDIO, &ANDROID];

pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, _)) if c == "check" => Ok(check(root)?.print()),
        Some((c, rest)) => {
            let Some(set) = SETS.iter().find(|s| s.name == c.as_str()) else {
                bail!("{USAGE}");
            };
            let (what, text) = (set.heading, set.render(root)?);
            match has(rest, "--out").then(|| value(rest, "--out")) {
                Some(out) => {
                    let out = out.context("--out FILE")?;
                    std::fs::write(out, &text).with_context(|| format!("cannot write {out}"))?;
                    println!("notices: {what}: {out} ({} B)", text.len());
                }
                None => print!("{text}"),
            }
            Ok(true)
        }
        None => bail!("{USAGE}"),
    }
}

/// What a set of programs links.
#[derive(Default, Debug)]
pub(crate) struct Linked {
    /// The third-party crates, by name and version, with the programs that link each (`package@target`).
    pub(crate) crates: BTreeMap<(String, String), BTreeSet<String>>,
    /// The workspace's own crates, by name.
    pub(crate) members: BTreeSet<String>,
    /// The programs' targets.
    pub(crate) targets: BTreeSet<String>,
}

/// A line of `cargo tree --prefix none -f {p}`: the package's name, its version, and whether it is a path package
/// (a member: its path in parentheses). `None` for a line of nothing.
fn tree_line(line: &str) -> Option<(String, String, bool)> {
    let mut words = line.split_whitespace();
    let name = words.next()?;
    let version = words.next()?.strip_prefix('v')?;
    let rest = words.collect::<Vec<_>>().join(" ");
    let rest = rest.replace("(*)", "").replace("(proc-macro)", "");
    Some((name.to_owned(), version.to_owned(), rest.trim_start().starts_with('(')))
}

/// What `programs` link: each one's `cargo tree` (normal edges, no procedural macro), run side by side.
pub(crate) fn linked(root: &Path, programs: &[LinkTarget]) -> Result<Linked> {
    let trees: Vec<Result<String>> = std::thread::scope(|s| {
        let handles: Vec<_> = programs
            .iter()
            .map(|p| {
                s.spawn(move || {
                    let mut args = vec![
                        "tree",
                        "--locked",
                        "-p",
                        &p.package,
                        "--target",
                        &p.target,
                        "-e",
                        "normal,no-proc-macro",
                        "--prefix",
                        "none",
                        "-f",
                        "{p}",
                    ];
                    args.extend(p.features.iter().map(String::as_str));
                    crate::util::process::cargo_capture(root, &args)
                        .with_context(|| format!("cargo tree of {} for {}", p.package, p.target))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("cargo tree's thread panicked")))
            })
            .collect()
    });
    let mut out = Linked::default();
    for (p, tree) in programs.iter().zip(trees) {
        let tree = tree?;
        out.targets.insert(p.target.clone());
        for (name, version, member) in tree.lines().filter_map(tree_line) {
            if member {
                out.members.insert(name);
            } else {
                out.crates
                    .entry((name, version))
                    .or_default()
                    .insert(format!("{}@{}", p.package, p.target));
            }
        }
    }
    Ok(out)
}

/// The licence files a package's folder holds (`LICENSE*`, `LICENCE*`, `COPYING*`, `NOTICE*`, `UNLICENSE*`, and a
/// named one), each with its text (line ends made `\n`).
pub(crate) fn licence_files(dir: &Path, named: Option<&str>) -> Vec<(String, String)> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let up = n.to_ascii_uppercase();
            if ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"]
                .iter()
                .any(|p| up.starts_with(p))
                && e.path().is_file()
            {
                names.insert(n);
            }
        }
    }
    if let Some(n) = named {
        names.insert(n.to_owned());
    }
    names
        .into_iter()
        .filter_map(|n| {
            std::fs::read_to_string(dir.join(&n))
                .ok()
                .map(|t| (n, t.replace("\r\n", "\n")))
        })
        .collect()
}

/// The licence files of a crate that carries other projects' code deeper in its package (its `[notices] nested` row,
/// `row`), by their paths in the package (`dir`), each with its text, in the row's order: listed after its root's.
///
/// # Errors
/// A file the row names is not in the package (a new version moved it: the row follows).
fn nested_files(dir: &Path, row: &NoticeNested) -> Result<Vec<(String, String)>> {
    row.files
        .iter()
        .map(|f| {
            std::fs::read_to_string(dir.join(f))
                .map(|t| (f.clone(), t.replace("\r\n", "\n")))
                .with_context(|| {
                    format!(
                        "[notices] nested: `{}`: no {f} in its package ({})",
                        row.package,
                        dir.display()
                    )
                })
        })
        .collect()
}

/// The licence texts, each once (the same Apache-2.0 text is in hundreds of crates), numbered in the order first met
/// (`[C1]`).
pub(crate) struct Texts {
    letter: char,
    texts: Vec<String>,
    index: BTreeMap<String, usize>,
}

impl Texts {
    pub(crate) fn new(letter: char) -> Texts {
        Texts {
            letter,
            texts: Vec::new(),
            index: BTreeMap::new(),
        }
    }

    /// The reference of `body` (added when new): `[C3]`.
    pub(crate) fn number(&mut self, body: &str) -> String {
        let body = body.trim_end().to_owned();
        let n = match self.index.get(&body) {
            Some(n) => *n,
            None => {
                self.texts.push(body.clone());
                self.index.insert(body, self.texts.len());
                self.texts.len()
            }
        };
        format!("[{}{n}]", self.letter)
    }

    /// The texts, each under its reference.
    pub(crate) fn render(&self) -> String {
        let mut s = String::new();
        for (i, t) in self.texts.iter().enumerate() {
            s.push_str(&format!("\n[{}{}]\n{t}\n", self.letter, i + 1));
        }
        s
    }
}

/// A file of [`TEXTS`], its line ends made `\n`.
fn text_file(root: &Path, name: &str) -> Result<String> {
    let p = root.join(TEXTS).join(name);
    Ok(std::fs::read_to_string(&p)
        .with_context(|| format!("cannot read {}", p.display()))?
        .replace("\r\n", "\n"))
}

/// A standard licence text from [`TEXTS`] (or the repository's own `LICENSE`, MPL-2.0's).
fn standard_text(root: &Path, licence: &str) -> Result<String> {
    let read = |name: &str| text_file(root, name);
    match licence {
        "MIT" => read("mit-body.txt"),
        "Apache-2.0" => read("apache-2.0.txt"),
        "Apache-2.0 WITH LLVM-exception" => Ok(format!(
            "{}\n\n--- LLVM Exceptions to the Apache 2.0 License ----\n\n{}",
            read("apache-2.0.txt")?.trim_end(),
            read("llvm-exception.txt")?
        )),
        "MPL-2.0" => Ok(std::fs::read_to_string(root.join("LICENSE"))
            .context("cannot read LICENSE")?
            .replace("\r\n", "\n")),
        other => bail!("no standard text for `{other}` in {TEXTS} (MIT, Apache-2.0, its LLVM exception, MPL-2.0)"),
    }
}

/// A row's text: its licence's standard text, after its copyright line where the licence names its holders.
fn record_text(root: &Path, r: &NoticeRecord) -> Result<String> {
    let body = standard_text(root, &r.licence)?;
    Ok(match &r.copyright {
        Some(c) => format!("{c}\n\n{body}"),
        None => body,
    })
}

/// An npm package with no licence file in its folder (`name`): its `[notices] npm` row's licence, that row's text (its
/// copyright line, then the licence's standard text) and where its holders were read (`, its holders as read at …`, or
/// nothing). The desktop programs' notices take it; the pages' builds read the same rows themselves.
///
/// # Errors
/// No row names the package, or its licence has no standard text here.
pub(crate) fn npm_record(root: &Path, name: &str) -> Result<(String, String, String)> {
    let policy = crate::util::policy::load(root)?;
    let Some(r) = policy.notices.npm.iter().find(|r| r.package == name) else {
        bail!("{name}: no licence file in its package and no row in repo-policy.toml [notices] npm");
    };
    let read = r
        .read
        .as_deref()
        .map(|x| format!(", its holders as read at {x}"))
        .unwrap_or_default();
    Ok((r.licence.clone(), record_text(root, r)?, read))
}

/// Whether an extra is in a set of programs that links `linked`.
fn extra_applies(e: &NoticeExtra, linked: &Linked) -> Result<bool> {
    if e.when == "always" {
        return Ok(true);
    }
    if let Some(t) = e.when.strip_prefix("target:") {
        return Ok(linked.targets.iter().any(|x| x.contains(t)));
    }
    if let Some(c) = e.when.strip_prefix("crate:") {
        return Ok(linked.crates.keys().any(|(n, _)| n == c));
    }
    bail!(
        "[notices] extras: `{}`'s when `{}` is none of always, target:…, crate:…",
        e.name,
        e.when
    )
}

/// A source file's SPDX expression, from its first line, when it is more than MPL-2.0.
fn other_licence(text: &str) -> Option<&str> {
    let first = text.lines().next()?;
    let expr = first.split("SPDX-License-Identifier:").nth(1)?.trim();
    let expr = expr.trim_end_matches("*/").trim();
    (expr != "MPL-2.0").then_some(expr)
}

/// Each line of a source file as its comment's words, the markers taken off (`//`, `///`, `//!`; a block comment's
/// `/*`, a line's leading `*`, its `*/`), or `None` for a line that is no comment.
fn comment_words(text: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let mut l = line.trim_start();
        if !open && let Some(b) = l.strip_prefix("//") {
            let b = b.strip_prefix(&['/', '!'][..]).unwrap_or(b);
            out.push(Some(b.strip_prefix(' ').unwrap_or(b).trim_end().to_owned()));
            continue;
        }
        if !open && let Some(b) = l.strip_prefix("/*") {
            open = true;
            l = b;
        }
        if !open {
            out.push(None);
            continue;
        }
        if l.starts_with('*') && !l.starts_with("*/") {
            l = &l[1..];
        }
        if let Some(end) = l.find("*/") {
            open = false;
            l = &l[..end];
        }
        out.push(Some(l.strip_prefix(' ').unwrap_or(l).trim_end().to_owned()));
    }
    out
}

/// The notice a source file keeps: its first fenced `text` block that names a copyright, its comments' markers taken
/// off (a `.rs` file's doc comments; a page's `.ts`, `.tsx` or `.css` file's comments, `@ngfxe/ui-kit`'s
/// `build/notices.ts` reading them alike).
fn notice_block(text: &str) -> Option<String> {
    let mut block: Option<Vec<String>> = None;
    for words in comment_words(text) {
        let Some(body) = words else {
            if block.is_some() {
                return None;
            }
            continue;
        };
        match &mut block {
            None if body.trim() == "```text" => block = Some(Vec::new()),
            None => {}
            Some(lines) if body.trim() == "```" => {
                if lines.iter().any(|x| x.to_ascii_lowercase().contains("copyright")) {
                    return Some(lines.join("\n"));
                }
                block = None;
            }
            Some(lines) => lines.push(body),
        }
    }
    None
}

/// A file of other projects' code: its path (from the root), its SPDX expression and its notice (`None`: it keeps
/// none).
pub(crate) type OtherCode = (String, String, Option<String>);

/// The source files of other projects under `dir` (from the root) whose extension is one of `kinds`, a dependency's
/// own folder (`node_modules`) passed over: each one whose SPDX expression is more than MPL-2.0, sorted.
fn other_code_in(root: &Path, dir: &str, kinds: &[&str]) -> Result<Vec<OtherCode>> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(dir)];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if e.file_name() != "node_modules" {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| kinds.iter().any(|k| x == *k)) {
                let text = std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?;
                if let Some(expr) = other_licence(&text) {
                    let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    out.push((rel, expr.to_owned(), notice_block(&text)));
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The source files of other projects in a member's `src/`: each one's path (from the root), its SPDX expression and
/// its notice (`None`: it keeps none).
fn other_code(root: &Path, member_dir: &str) -> Result<Vec<OtherCode>> {
    other_code_in(root, &format!("{member_dir}/src"), &["rs"])
}

/// The code of other projects in one of the workspace's own npm packages (`package_dir`, its folder from the root):
/// each `.ts`, `.tsx` or `.css` file under its `src/` whose SPDX expression is more than MPL-2.0, with its notice
/// (`@ngfxe/ui-kit`'s `build/notices.ts` lists them in a page's notices; the desktop programs' notices list their
/// page's).
pub(crate) fn npm_other_code(root: &Path, package_dir: &str) -> Result<Vec<OtherCode>> {
    other_code_in(root, &format!("{package_dir}/src"), &["ts", "tsx", "css"])
}

/// What the web build writes into a page's scripts though no dependency of the page names it: each npm package whose
/// own code it is, what that code is, and a licence file of the package's that its licence names, read beside its
/// `LICENSE*` — Vite's module-preload helper; Rolldown's runtime helpers, which Rolldown, Vite's bundler, writes where a
/// page's modules need them (a CommonJS package's interop, a module's namespace), its licence naming
/// `THIRD-PARTY-LICENSE` for the parts it derives from other projects (`@ngfxe/ui-kit`'s `build/notices.ts`'s
/// `BUILD_WRITES`, the same rows).
pub(crate) const BUILD_WRITES: [(&str, &str, Option<&str>); 2] = [
    ("vite", "its module-preload helper", None),
    (
        "rolldown",
        "its runtime helpers (CommonJS interop, module namespaces)",
        Some("THIRD-PARTY-LICENSE"),
    ),
];

/// A third-party crate's package folder and its manifest's facts, from the resolved graph.
struct CrateFacts {
    dir: PathBuf,
    licence: String,
    licence_file: Option<String>,
    repository: String,
}

fn crate_facts(root: &Path) -> Result<BTreeMap<(String, String), CrateFacts>> {
    let resolved = crate::util::workspace::resolved(root)?;
    Ok(resolved
        .packages
        .iter()
        .filter(|p| p.source.is_some())
        .map(|p| {
            (
                (p.name.clone(), p.version.clone()),
                CrateFacts {
                    dir: p.manifest.parent().map(Path::to_path_buf).unwrap_or_default(),
                    licence: p.license.clone().unwrap_or_else(|| "(see its licence file)".to_owned()),
                    licence_file: p.license_file.clone(),
                    repository: p.repository.clone().unwrap_or_default(),
                },
            )
        })
        .collect())
}

/// The members' folders by name.
fn member_dirs(root: &Path) -> Result<BTreeMap<String, String>> {
    Ok(crate::util::workspace::load(root)?
        .members
        .iter()
        .map(|m| (m.name.clone(), m.dir.clone()))
        .collect())
}

/// A section's heading: a blank line, the words, a line of dashes as long as they are.
pub(crate) fn heading(words: &str) -> String {
    format!("\n{words}\n{}\n", "-".repeat(words.chars().count()))
}

/// The notices of what `programs` link, under a head that says they are `what`'s.
pub(crate) fn render(root: &Path, what: &str, programs: &[LinkTarget]) -> Result<String> {
    let policy = crate::util::policy::load(root)?;
    let linked = linked(root, programs)?;
    let facts = crate_facts(root)?;
    let members = member_dirs(root)?;
    let mut texts = Texts::new('C');
    let mut s = String::new();
    let head = format!("{what}: the Rust crates and code they carry");
    s.push_str(&format!("{head}\n{}\n\n", "=".repeat(head.chars().count())));
    s.push_str(
        "ngfxe itself is MPL-2.0 (LICENSE.txt; NOTICE.txt). What follows is what it is built with, each under its own\n\
         licence: the crates, then code of other projects inside ngfxe's own crates, then what the toolchain links\n\
         in. Each names its licence files; their texts follow, numbered, each text once.\n",
    );
    s.push_str(&heading(&format!("Crates ({})", linked.crates.len())));
    s.push('\n');
    for (name, version) in linked.crates.keys() {
        let Some(f) = facts.get(&(name.clone(), version.clone())) else {
            bail!("{name} {version}: not in the resolved graph (cargo metadata)");
        };
        let repo = if f.repository.is_empty() {
            String::new()
        } else {
            format!(" <{}>", f.repository)
        };
        s.push_str(&format!("- {name} {version} -- {}{repo}\n", f.licence));
        let mut files = licence_files(&f.dir, f.licence_file.as_deref());
        if let Some(row) = policy.notices.nested.iter().find(|r| &r.package == name) {
            files.extend(nested_files(&f.dir, row)?);
        }
        if files.is_empty() {
            let Some(r) = policy.notices.crates.iter().find(|r| &r.package == name) else {
                bail!(
                    "{name} {version}: no licence file in its package and no row in repo-policy.toml [notices] crates"
                );
            };
            let read = r
                .read
                .as_deref()
                .map(|x| format!(", its holders as read at {x}"))
                .unwrap_or_default();
            s.push_str(&format!(
                "  no licence file in its package: {} {}{read}\n",
                r.licence,
                texts.number(&record_text(root, r)?)
            ));
        } else {
            let refs: Vec<String> = files
                .iter()
                .map(|(file, body)| format!("{file} {}", texts.number(body)))
                .collect();
            s.push_str(&format!("  {}\n", refs.join(", ")));
        }
        if f.licence.contains("MPL-2.0") {
            s.push_str(&format!("  its source: https://crates.io/crates/{name}/{version}\n"));
        }
    }
    let mut code = Vec::new();
    for m in &linked.members {
        if let Some(dir) = members.get(m) {
            code.extend(other_code(root, dir)?);
        }
    }
    s.push_str(&heading(&format!(
        "Code of other projects in ngfxe's own crates ({})",
        code.len()
    )));
    for (path, expr, notice) in &code {
        let Some(notice) = notice else {
            bail!("{path} ({expr}): keeps no notice (a fenced `text` block naming the copyright)");
        };
        s.push_str(&format!("\n- {path} ({expr}):\n\n"));
        for l in notice.lines() {
            s.push_str(&format!("    {l}\n").replace("    \n", "\n"));
        }
    }
    let mut extras = Vec::new();
    for e in &policy.notices.extras {
        if extra_applies(e, &linked)? {
            extras.push(e);
        }
    }
    s.push_str(&heading(&format!("Linked in besides ({})", extras.len())));
    s.push('\n');
    for e in extras {
        let (body, read) = match &e.text {
            Some(file) => (text_file(root, file)?, "its text as read at"),
            None => (standard_text(root, &e.licence)?, "its licence as read at"),
        };
        s.push_str(&format!(
            "- {} -- {} {} ({read} {})\n",
            e.name,
            e.licence,
            texts.number(&body),
            e.read
        ));
    }
    s.push_str(&heading("The licence texts"));
    s.push_str(&texts.render());
    Ok(s)
}

/// `notices check`.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("notices check");
    let policy = crate::util::policy::load(root)?;
    let facts = crate_facts(root)?;
    let members = member_dirs(root)?;
    let sets: [(&str, Vec<LinkTarget>); 5] = [
        ("the web app's modules", web_app()),
        ("the studio's modules", web_studio()),
        ("the gateway", gateway()),
        ("the desktop programs", desktop()),
        ("the Android app", android()),
    ];
    // every set's trees side by side, then each set's crates by the programs that link them
    let all: Vec<LinkTarget> = sets.iter().flat_map(|(_, p)| p.iter().cloned()).collect();
    let everything = linked(root, &all)?;
    let mut counts = Vec::new();
    for (what, programs) in &sets {
        let keys: BTreeSet<String> = programs.iter().map(|p| format!("{}@{}", p.package, p.target)).collect();
        let linked = Linked {
            crates: everything
                .crates
                .iter()
                .filter(|(_, by)| by.iter().any(|b| keys.contains(b)))
                .map(|(k, by)| (k.clone(), by.clone()))
                .collect(),
            members: BTreeSet::new(),
            targets: programs.iter().map(|p| p.target.clone()).collect(),
        };
        counts.push(format!("{what} {}", linked.crates.len()));
        for e in &policy.notices.extras {
            if let Err(e) = extra_applies(e, &linked) {
                r.fail(format!("{e:#}"));
            }
        }
    }
    for ((name, version), by) in &everything.crates {
        let Some(f) = facts.get(&(name.clone(), version.clone())) else {
            r.fail(format!("{name} {version}: not in the resolved graph"));
            continue;
        };
        if licence_files(&f.dir, f.licence_file.as_deref()).is_empty()
            && !policy.notices.crates.iter().any(|x| &x.package == name)
        {
            let by: Vec<&str> = by.iter().map(String::as_str).collect();
            r.fail(format!(
                "{name} {version} ({}, in {}): no licence file in its package — a row in repo-policy.toml [notices] \
                 crates: the licence its notices give it and, for one that names its holders, the copyright line \
                 its repository reads",
                f.licence,
                by.join(", ")
            ));
        }
    }
    let mut other = 0;
    for m in &everything.members {
        if let Some(dir) = members.get(m) {
            for (path, expr, notice) in other_code(root, dir)? {
                other += 1;
                if notice.is_none() {
                    r.fail(format!(
                        "{path} ({expr}): keeps no notice — a fenced `text` block naming the copyright, as the other \
                         project's licence asks"
                    ));
                }
            }
        }
    }
    // the code of other projects in the workspace's own npm packages, which the pages' and the desktop programs'
    // notices list: each file with its notice, as their builds require
    let mut npm_other = 0;
    for dir in npm_workspaces(root)? {
        for (path, expr, notice) in npm_other_code(root, &dir)? {
            npm_other += 1;
            if notice.is_none() {
                r.fail(format!(
                    "{path} ({expr}): keeps no notice — a fenced `text` block naming the copyright, as the other \
                     project's licence asks"
                ));
            }
        }
    }
    for x in &policy.notices.npm {
        if let Err(e) = record_text(root, x) {
            r.fail(format!("[notices] npm: `{}`: {e:#}", x.package));
        }
        if x.licence == "MIT" && x.copyright.is_none() {
            r.fail(format!(
                "[notices] npm: `{}`: MIT names its holders — the copyright line its repository reads",
                x.package
            ));
        }
    }
    for x in &policy.notices.crates {
        if !everything.crates.keys().any(|(n, _)| n == &x.package) {
            r.fail(format!(
                "[notices] crates: `{}` is in no shipped program: its row goes",
                x.package
            ));
        }
        if let Err(e) = record_text(root, x) {
            r.fail(format!("[notices] crates: `{}`: {e:#}", x.package));
        }
        if x.licence == "MIT" && x.copyright.is_none() {
            r.fail(format!(
                "[notices] crates: `{}`: MIT names its holders — the copyright line its repository reads",
                x.package
            ));
        }
    }
    for e in &policy.notices.extras {
        let text = match &e.text {
            Some(file) => text_file(root, file),
            None => standard_text(root, &e.licence),
        };
        if let Err(why) = text {
            r.fail(format!("[notices] extras: `{}`: {why:#}", e.name));
        }
    }
    // a nested row: why it is there, its crate shipped, and every file it names in each shipped version's package
    for x in &policy.notices.nested {
        if x.why.trim().is_empty() || x.files.is_empty() {
            r.fail(format!(
                "[notices] nested: `{}`: a row names its files and says why (whose code they cover)",
                x.package
            ));
        }
        let shipped: Vec<&(String, String)> = everything.crates.keys().filter(|(n, _)| n == &x.package).collect();
        if shipped.is_empty() {
            r.fail(format!(
                "[notices] nested: `{}` is in no shipped program: its row goes",
                x.package
            ));
        }
        for key in shipped {
            match facts.get(key) {
                Some(f) => {
                    if let Err(e) = nested_files(&f.dir, x) {
                        r.fail(format!("{} {}: {e:#}", key.0, key.1));
                    }
                }
                None => r.fail(format!("{} {}: not in the resolved graph", key.0, key.1)),
            }
        }
    }
    r.note(format!(
        "third-party crates shipped: {}; {other} file(s) of other projects in ngfxe's crates, {npm_other} in its npm \
         packages; {} row(s) for a package with no licence file, {} extra(s), {} crate(s) with nested licence files",
        counts.join(", "),
        policy.notices.crates.len(),
        policy.notices.extras.len(),
        policy.notices.nested.len()
    ));
    Ok(r)
}

/// The workspace's own npm packages: their folders, from the npm lock (every package of it that no `node_modules/`
/// holds, the root's own entry aside).
fn npm_workspaces(root: &Path) -> Result<Vec<String>> {
    let lock: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join(crate::ship::npm::LOCK)).context("cannot read the npm lock")?,
    )
    .context("the npm lock's JSON")?;
    let packages = lock["packages"].as_object().context("the npm lock's packages")?;
    Ok(packages
        .keys()
        .filter(|k| !k.is_empty() && !k.starts_with("node_modules/") && !k.contains("/node_modules/"))
        .cloned()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_line_says_a_crate_or_a_member() {
        assert_eq!(
            tree_line("anyhow v1.0.98"),
            Some(("anyhow".to_owned(), "1.0.98".to_owned(), false))
        );
        assert_eq!(
            tree_line("anyhow v1.0.98 (*)"),
            Some(("anyhow".to_owned(), "1.0.98".to_owned(), false))
        );
        assert_eq!(
            tree_line(r"ngfxe-gateway v0.1.0 (D:\a b\src\hosting\apps\ngfxe-gateway)"),
            Some(("ngfxe-gateway".to_owned(), "0.1.0".to_owned(), true))
        );
        assert_eq!(tree_line(""), None);
    }

    #[test]
    fn the_notice_is_the_first_text_block_that_names_a_copyright() {
        let file = "// SPDX-License-Identifier: MPL-2.0 AND BSD-2-Clause\n\n//! A format.\n//!\n//! ```text\n//! \
                    block  a ‖ b\n//! ```\n//!\n//! ```text\n//! Copyright (c) 2011 Someone\n//! All rights \
                    reserved.\n//!\n//! THE SOFTWARE IS PROVIDED AS IS.\n//! ```\n\nfn f() {}\n";
        assert_eq!(other_licence(file), Some("MPL-2.0 AND BSD-2-Clause"));
        assert_eq!(
            notice_block(file).as_deref(),
            Some("Copyright (c) 2011 Someone\nAll rights reserved.\n\nTHE SOFTWARE IS PROVIDED AS IS.")
        );
        assert_eq!(other_licence("// SPDX-License-Identifier: MPL-2.0\n"), None);
        assert_eq!(notice_block("//! ```text\n//! a diagram\n//! ```\nfn f() {}\n"), None);
        // a page's file: its line comments, or a stylesheet's block comment, read alike (`build/notices.ts`'s)
        let ts = "// SPDX-License-Identifier: MPL-2.0 AND MIT\n// A component, adapted.\n//\n// ```text\n// Copyright \
                  (c) 2023 Someone\n//\n// Permission is hereby granted.\n// ```\n\nexport {};\n";
        assert_eq!(other_licence(ts), Some("MPL-2.0 AND MIT"));
        assert_eq!(
            notice_block(ts).as_deref(),
            Some("Copyright (c) 2023 Someone\n\nPermission is hereby granted.")
        );
        let css = "/* SPDX-License-Identifier: MPL-2.0 AND MIT */\n/*\n * ```text\n * Copyright (c) 2023 Someone\n \
                   *\n * Permission is hereby granted.\n * ```\n */\n.a {}\n";
        assert_eq!(other_licence(css), Some("MPL-2.0 AND MIT"));
        assert_eq!(
            notice_block(css).as_deref(),
            Some("Copyright (c) 2023 Someone\n\nPermission is hereby granted.")
        );
        assert_eq!(other_licence("/* SPDX-License-Identifier: MPL-2.0 */\n"), None);
        // a block left open by code is none
        assert_eq!(
            notice_block("// ```text\n// Copyright (c) X\nexport {};\n// ```\n"),
            None
        );
    }

    #[test]
    fn an_npm_packages_other_code_is_its_pages_files_alone() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("xtask-notices-npm").unwrap();
        let root = scratch.path();
        let put = |path: &str, text: &str| {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let theirs = "// SPDX-License-Identifier: MPL-2.0 AND MIT\n// ```text\n// Copyright (c) 2023 Someone\n// ```\n";
        put("kit/src/components/theirs.tsx", theirs);
        put(
            "kit/src/bare.css",
            "/* SPDX-License-Identifier: MPL-2.0 AND BSD-3-Clause */\n.a {}\n",
        );
        put("kit/src/own.ts", "// SPDX-License-Identifier: MPL-2.0\n");
        put("kit/src/node_modules/x/index.ts", "// SPDX-License-Identifier: MIT\n");
        put(
            "kit/src/tables.rs",
            "// SPDX-License-Identifier: MPL-2.0 AND BSD-3-Clause\n",
        );
        put("kit/build/tool.ts", "// SPDX-License-Identifier: MIT\n");
        assert_eq!(
            npm_other_code(root, "kit").unwrap(),
            [
                (
                    "kit/src/bare.css".to_owned(),
                    "MPL-2.0 AND BSD-3-Clause".to_owned(),
                    None
                ),
                (
                    "kit/src/components/theirs.tsx".to_owned(),
                    "MPL-2.0 AND MIT".to_owned(),
                    Some("Copyright (c) 2023 Someone".to_owned())
                ),
            ],
            "its src/'s .ts, .tsx and .css files alone: no dependency's folder, no Rust, nothing outside src/"
        );
    }

    /// The Rust standard library's notice is the pinned toolchain's (its `share/doc/rust/COPYRIGHT-library.html`, its
    /// dependencies' texts in it, and Unicode-3.0's, which `core`'s Unicode tables are under): a pin that moves takes
    /// it again.
    #[test]
    fn the_standard_library_notice_is_the_pinned_toolchains() {
        let root = crate::util::tree::repo_root();
        let policy = crate::util::policy::load(&root).unwrap();
        let row = policy
            .notices
            .extras
            .iter()
            .find(|e| e.text.as_deref() == Some("rust-std-library.txt"))
            .expect("the Rust standard library's row");
        let pin = crate::util::workspace::TOOLCHAIN;
        assert!(
            row.read.starts_with(&format!("rust {pin} ")),
            "`{}`: not read at rust-toolchain.toml's pin, {pin}",
            row.read
        );
        let text = std::fs::read_to_string(root.join(TEXTS).join("rust-std-library.txt")).unwrap();
        assert!(text.starts_with("Copyright notices for The Rust Standard Library\n"));
        assert!(text.contains("\nUNICODE LICENSE V3\n"), "Unicode-3.0's text");
    }

    #[test]
    fn a_text_is_numbered_once() {
        let mut t = Texts::new('C');
        assert_eq!(t.number("MIT text\n"), "[C1]");
        assert_eq!(t.number("Apache text"), "[C2]");
        assert_eq!(t.number("MIT text"), "[C1]");
        assert_eq!(t.render(), "\n[C1]\nMIT text\n\n[C2]\nApache text\n");
    }

    #[test]
    fn a_nested_rows_files_are_read_in_its_order_and_a_missing_one_is_named() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("xtask-notices-nested").unwrap();
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("third_party/x")).unwrap();
        std::fs::create_dir_all(dir.join("src/y")).unwrap();
        std::fs::write(dir.join("LICENSE"), "the crate's own\n").unwrap();
        std::fs::write(dir.join("third_party/x/LICENSE"), "x's\r\n").unwrap();
        std::fs::write(dir.join("src/y/LICENSE-MIT"), "y's\n").unwrap();
        let row = |files: &[&str]| NoticeNested {
            package: "c".to_owned(),
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            why: String::new(),
        };
        // the root's files are the root's alone; the row's follow, in its order, line ends made `\n`
        assert_eq!(
            licence_files(dir, None),
            vec![("LICENSE".to_owned(), "the crate's own\n".to_owned())]
        );
        assert_eq!(
            nested_files(dir, &row(&["third_party/x/LICENSE", "src/y/LICENSE-MIT"])).unwrap(),
            vec![
                ("third_party/x/LICENSE".to_owned(), "x's\n".to_owned()),
                ("src/y/LICENSE-MIT".to_owned(), "y's\n".to_owned())
            ]
        );
        let e = nested_files(dir, &row(&["src/y/LICENSE-APACHE"])).unwrap_err();
        assert!(
            format!("{e:#}").contains("[notices] nested: `c`: no src/y/LICENSE-APACHE in its package"),
            "{e:#}"
        );
    }
}
