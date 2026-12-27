// SPDX-License-Identifier: MPL-2.0

//! **What a family's phones share**: an item of a products crate's `src/shared/` is taken by two phones or more
//! (`docs/architecture/phones-as-data.md#products`). One phone's own is in its folder, so that the folder's files say
//! all of that phone.
//!
//! A phone takes an item its folder names, and every shared item the text of one it takes names. Names are read with
//! their paths (`use`, its aliases, groups and globs, `crate`, `super`), in the code alone: comments, strings and what
//! only tests build are left out. An item the crate's own files name (`lib.rs`) is the whole family's.
//!
//! **Does not see**: a name only a macro's caller spells; an item re-exported by a glob. A method goes with its type.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;

use crate::util::lex;
use crate::util::report::Report;
use crate::util::tree::{Source, files_where};

/// The products crates' folders begin so.
const CRATES: &str = "src/emulator/libs/phones/ngfxe-products-";

/// The shared modules, for the gate's scopes.
pub(super) const SCOPE: &str = "src/emulator/libs/phones/ngfxe-products-*/src/shared/**";

/// A path in a crate, by segments.
type Names = Vec<String>;

/// A pattern of this module, compiled.
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// A `use` line's tree.
static USE: LazyLock<Regex> = LazyLock::new(|| re(r"\buse\s+([^;]+);"));

/// A definition at the margin: its name.
static DEFINED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?m)^(?:pub(?:\([a-z: ]+\))? )?",
        r"(?:(?:const |unsafe )*fn|static|const|struct|enum|type|trait|macro_rules!) ([A-Za-z_]\w*)",
    ))
});

/// An `impl` at the margin: its type's name.
static IMPLEMENTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)^(?:unsafe )?impl(?:<[^{]*>)? (?:[^{]* for )?([A-Za-z_]\w*)"));

/// A public `use` at the margin: its tree.
static TAKEN: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^pub(?:\([a-z: ]+\))? use ([^;]+);"));

/// A path in the code, or a bare name.
static PATH: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\$?[A-Za-z_]\w*\s*::\s*)*[A-Za-z_]\w*"));

/// One file of a products crate: its path, its module's path, and its code (comments, strings and tests blanked).
struct File {
    path: String,
    module: Names,
    code: String,
}

/// One shared item: where it is defined, and its text (an `impl` of a type goes with the type).
struct Item {
    path: String,
    line: usize,
    file: usize,
    text: Vec<(usize, usize)>,
}

/// The names a file brings in: each by its local name, and the modules it takes whole.
#[derive(Default)]
struct Scope {
    names: BTreeMap<String, Names>,
    globs: Vec<Names>,
}

/// The crate and the module path of a source in a products crate.
fn module_of(path: &str) -> Option<(String, Names)> {
    let (krate, rel) = path.strip_prefix(CRATES)?.split_once("/src/")?;
    let mut module: Names = rel.strip_suffix(".rs")?.split('/').map(str::to_owned).collect();
    if matches!(module.last().map(String::as_str), Some("lib" | "mod")) {
        module.pop();
    }
    Some((krate.to_owned(), module))
}

/// `path` as the crate's root sees it: `crate`, `self` and `super` resolved from `module`.
fn from_root(path: &[String], module: &[String]) -> Names {
    let mut at: Names = Vec::new();
    for (k, s) in path.iter().enumerate() {
        match s.as_str() {
            "crate" | "$crate" => at.clear(),
            "self" if k == 0 => at = module.to_vec(),
            "super" => {
                if k == 0 {
                    at = module.to_vec();
                }
                at.pop();
            }
            _ => at.push(s.clone()),
        }
    }
    at
}

/// The leaves of a `use` tree: each path, and its local name (`None`: all of a module).
fn leaves(tree: &str, base: &[String], out: &mut Vec<(Names, Option<String>)>) {
    let segments = |s: &str| -> Names {
        s.split("::")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut at = base.to_vec();
    if let (Some(open), Some(close)) = (tree.find('{'), tree.rfind('}')) {
        at.extend(segments(&tree[..open]));
        let (mut depth, mut from) = (0usize, open + 1);
        for (i, c) in tree[..close].char_indices().filter(|(i, _)| *i > open) {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    leaves(&tree[from..i], &at, out);
                    from = i + 1;
                }
                _ => {}
            }
        }
        leaves(&tree[from..close], &at, out);
        return;
    }
    let (path, alias) = match tree.split_once(" as ") {
        Some((path, alias)) => (path, Some(alias.trim().to_owned())),
        None => (tree, None),
    };
    at.extend(segments(path));
    match at.last().map(String::as_str) {
        None => {}
        Some("*") => {
            at.pop();
            out.push((at, None));
        }
        Some(last) => {
            if last == "self" && at.len() > 1 {
                at.pop();
            }
            let local = alias.or_else(|| at.last().cloned());
            out.push((at, local));
        }
    }
}

/// What a file's `use` lines bring in.
fn scope_of(f: &File) -> Scope {
    let mut scope = Scope::default();
    let mut found = Vec::new();
    for m in USE.captures_iter(&f.code) {
        leaves(&m[1], &[], &mut found);
    }
    for (path, local) in found {
        let path = from_root(&path, &f.module);
        match local {
            Some(name) => {
                scope.names.insert(name, path);
            }
            None => scope.globs.push(path),
        }
    }
    scope
}

/// The items of the shared file `files[file]`, by their paths in the crate: each definition at the margin, its text up
/// to the next one, and each public `use` of what is defined elsewhere.
fn items_of(files: &[File], file: usize, items: &mut BTreeMap<Names, Item>) {
    let f = &files[file];
    let mut starts: Vec<(usize, Vec<String>)> = Vec::new();
    for re in [&*DEFINED, &*IMPLEMENTED] {
        starts.extend(
            re.captures_iter(&f.code)
                .filter_map(|m| Some((m.get(0)?.start(), vec![m[1].to_owned()]))),
        );
    }
    let own: BTreeSet<String> = starts.iter().flat_map(|(_, names)| names.clone()).collect();
    for m in TAKEN.captures_iter(&f.code) {
        let mut found = Vec::new();
        leaves(&m[1], &[], &mut found);
        let names = found
            .into_iter()
            .filter_map(|(_, local)| local)
            .filter(|n| !own.contains(n))
            .collect();
        starts.extend(m.get(0).map(|whole| (whole.start(), names)));
    }
    starts.sort();
    for (k, (start, names)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(f.code.len(), |(next, _)| *next);
        for name in names {
            let mut key = f.module.clone();
            key.push(name.clone());
            items
                .entry(key)
                .or_insert_with(|| Item {
                    path: f.path.clone(),
                    line: f.code[..*start].matches('\n').count() + 1,
                    file,
                    text: Vec::new(),
                })
                .text
                .push((*start, end));
        }
    }
}

/// The shared items the paths in `code` name, seen from `f`'s module and what it brings in.
fn named<'a>(code: &str, f: &File, scope: &Scope, items: &'a BTreeMap<Names, Item>) -> BTreeSet<&'a Names> {
    let mut out = BTreeSet::new();
    for m in PATH.find_iter(code) {
        let (before, after) = (&code[..m.start()], &code[m.end()..]);
        let field = before.ends_with('.') && !before.ends_with("..");
        let label = after.starts_with(':') && !after.starts_with("::");
        if field || label || before.ends_with('$') {
            continue;
        }
        let path: Names = m.as_str().split("::").map(|s| s.trim().to_owned()).collect();
        let mut seen: Vec<Names> = Vec::new();
        match path[0].as_str() {
            "crate" | "$crate" | "self" | "super" => seen.push(from_root(&path, &f.module)),
            first => {
                let under = |at: &[String], rest: &[String]| at.iter().chain(rest).cloned().collect::<Names>();
                seen.push(under(&f.module, &path));
                seen.extend(scope.names.get(first).map(|at| under(at, &path[1..])));
                seen.extend(scope.globs.iter().map(|at| under(at, &path)));
            }
        }
        for at in &seen {
            out.extend(
                (1..=at.len())
                    .find_map(|n| items.get_key_value(&at[..n]))
                    .map(|(key, _)| key),
            );
        }
    }
    out
}

/// The findings of one crate's files, and how many items it shares.
fn judge_crate(files: &[File], r: &mut Report) -> usize {
    let shared = |f: &File| f.module.first().is_some_and(|m| m == "shared");
    let mut items = BTreeMap::new();
    for k in (0..files.len()).filter(|k| shared(&files[*k])) {
        items_of(files, k, &mut items);
    }
    let scopes: Vec<Scope> = files.iter().map(scope_of).collect();
    // what each shared item's text names
    let names: BTreeMap<&Names, BTreeSet<&Names>> = items
        .iter()
        .map(|(key, item)| {
            let f = &files[item.file];
            let of = |(from, to): &(usize, usize)| named(&f.code[*from..*to], f, &scopes[item.file], &items);
            (key, item.text.iter().flat_map(of).collect())
        })
        .collect();
    // what each phone's folder names, with all that follows from it; the crate's own files are the family's
    let mut takers: BTreeMap<&Names, BTreeSet<Option<&str>>> = BTreeMap::new();
    for (f, scope) in files.iter().zip(&scopes).filter(|(f, _)| !shared(f)) {
        let phone = match f.module.as_slice() {
            [products, slug, ..] if products == "products" => Some(slug.as_str()),
            _ => None,
        };
        let mut next: Vec<&Names> = named(&f.code, f, scope, &items).into_iter().collect();
        while let Some(item) = next.pop() {
            if takers.entry(item).or_default().insert(phone) {
                next.extend(names.get(item).into_iter().flatten());
            }
        }
    }
    for (key, item) in &items {
        let by = takers.get(key).cloned().unwrap_or_default();
        if by.len() >= 2 || by.contains(&None) {
            continue;
        }
        let (at, name) = (format!("{}:{}", item.path, item.line), key.join("::"));
        r.fail(match by.first().copied().flatten() {
            Some(phone) => format!("{at}: `{name}` is taken by {phone} alone -- it belongs in products/{phone}/"),
            None => format!("{at}: `{name}` is taken by no phone -- drop it"),
        });
    }
    items.len()
}

/// The findings over `sources` (path, source), each products crate by itself, and how many items they share.
fn judge<'a>(sources: impl Iterator<Item = (&'a str, &'a str)>, r: &mut Report) -> usize {
    let mut crates: BTreeMap<String, Vec<File>> = BTreeMap::new();
    for (path, src) in sources {
        if let Some((krate, module)) = module_of(path) {
            crates.entry(krate).or_default().push(File {
                path: path.to_owned(),
                module,
                code: lex::without_test_items(&lex::code_only(src)),
            });
        }
    }
    crates.values().map(|files| judge_crate(files, r)).sum()
}

/// The tree's findings: a shared item fewer than two phones take.
pub(super) fn check(root: &Path, r: &mut Report) -> Result<()> {
    let sources: Vec<(String, String)> = files_where(root, Source::Worktree, |p| module_of(p).is_some())?
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let items = judge(sources.iter().map(|(p, s)| (p.as_str(), s.as_str())), r);
    r.note(format!("{items} items in the products crates' src/shared/"));
    Ok(())
}

/// Negative controls: an item one phone takes and one no phone takes are findings, though a comment, a string, a test,
/// a field's name or another module's item of the same name spells it; an item two phones take is none, by its path,
/// an alias, a group, a glob, a macro, a type's method, a re-export or another shared item, nor one the crate names.
pub(super) fn self_test(r: &mut Report) {
    let sources = [
        (
            "lib.rs",
            "pub mod products;\npub mod shared;\npub static ALL: [u8; 1] = [shared::a::FAMILY];\n",
        ),
        (
            "shared.rs",
            "pub mod a;\npub mod b;\npub use other::tuning as tuned;\npub use other::spare;\n",
        ),
        (
            "shared/a.rs",
            "use super::b as bee;\nconst HELPER: u8 = 1;\npub static BOTH: u8 = HELPER + bee::DEEP;\n\
             pub const SAME: u8 = 2;\npub const FAMILY: u8 = 3;\npub struct Kind {\n    pub lonely: u8,\n}\n\
             impl Kind {\n    pub const fn make() -> u8 {\n        INNER\n    }\n}\nconst INNER: u8 = 4;\n\
             macro_rules! row {\n    ($n:literal) => {\n        $crate::shared::b::IN_MACRO + $n\n    };\n}\n\
             pub(crate) use row;\n#[cfg(test)]\npub(crate) fn checked() -> u8 {\n    bee::UNUSED\n}\n",
        ),
        (
            "shared/b.rs",
            "pub const DEEP: u8 = 5;\npub(crate) const IN_MACRO: u8 = 6;\npub const SAME: u8 = 7;\n\
             // UNUSED, in a comment\npub const UNUSED: u8 = 8;\npub const lonely: u8 = 9;\npub const GLOBBED: u8 = 10;\n",
        ),
        (
            "products/one/mod.rs",
            "use crate::shared::a::{self, Kind, row};\nuse crate::shared::b::*;\nuse crate::shared;\n\
             static A: u8 = a::BOTH + a::SAME + Kind::make() + row!(1) + GLOBBED + shared::tuned::X;\n\
             static B: u8 = shared::b::SAME;\nstatic T: &str = \"shared::b::UNUSED\";\nstatic C: u8 = lonely;\n",
        ),
        (
            "products/two/mod.rs",
            "use crate::shared::{a as alias, b::GLOBBED as G, tuned};\n\
             static A: u8 = alias::BOTH + alias::SAME + crate::shared::a::Kind::make() + alias::row!(1) + G + tuned::X;\n\
             static K: alias::Kind = alias::Kind { lonely: 1 };\nstatic L: u8 = K.lonely;\n\
             #[cfg(test)]\nmod tests {\n    use crate::shared::b::{SAME, UNUSED};\n}\n",
        ),
    ];
    let paths: Vec<(String, &str)> = sources
        .iter()
        .map(|(p, s)| (format!("{CRATES}x/src/{p}"), *s))
        .collect();
    let mut found = Report::new("x");
    let items = judge(paths.iter().map(|(p, s)| (p.as_str(), *s)), &mut found);
    let want = [
        "x/src/shared.rs:4: `shared::spare` is taken by no phone",
        "x/src/shared/b.rs:3: `shared::b::SAME` is taken by one alone -- it belongs in products/one/",
        "x/src/shared/b.rs:5: `shared::b::UNUSED` is taken by no phone",
        "x/src/shared/b.rs:6: `shared::b::lonely` is taken by one alone",
    ];
    for w in want {
        if !found.failures.iter().any(|f| f.contains(w)) {
            r.fail(format!("missed: {w}"));
        }
    }
    if found.failures.len() != want.len() || items != 15 {
        r.fail(format!(
            "the shared items: expected {} findings of 15 items, got {items} items and {:?}",
            want.len(),
            found.failures
        ));
    }
}
