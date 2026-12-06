// SPDX-License-Identifier: MPL-2.0

//! The inventory's `code` lists held to the code, both ways.
//!
//! An item of `hardware.yaml` may say what implements it today: its `code` list. An entry is
//!
//! - **a public item of a workspace crate by its path** — `ngfxe-parts::panels::LDS172` (a part literal),
//!   `ngfxe-desc::CoreKind::Arm7tdmiBe32` (a variant), `ngfxe-part-rf::helgo` (a module): the crate's package name,
//!   then modules, then the item, then a variant of it; or
//! - **a model key** — `ModelKey:lds172`: the key by which a part names the model that answers for it
//!   (`ngfxe_desc::ModelKey`), as a registered board's part spells it.
//!
//! The joins were sentences ("PanelPart LDS172 in ngfxe-parts"), and nothing kept them true. Here:
//!
//! - **every entry exists** ([`Sources::resolve`]): the path's crate is a workspace member, its modules are files of
//!   the crate and one of them declares the item `pub`; a model key is one a registered board's part names;
//! - **a `modelled` item has an entry**: "a model of it runs today" names it;
//! - **everything the code has is named**: every `pub static` of the part catalogue (`ngfxe-parts`, outside its
//!   sketches: the literals boards fit and the tables they share) and every model key of the registered boards is in
//!   some item's list — so a part added to the catalogue comes with its row of the inventory, or with its name in
//!   one.
//!
//! The paths are read from the sources, not compiled: a declaration is a line that begins `pub static NAME`,
//! `pub struct NAME` and so on (as `rustfmt` writes one), a variant a line of its `enum`'s body. That is what a
//! renamed or removed item breaks, which is the rot this is here to stop; a path through a re-export is written by
//! where the item is declared.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::hardware::Inventory;
use crate::util::report::Report;

/// The prefix of a model key's entry.
pub(crate) const MODEL_KEY: &str = "ModelKey:";
/// The part catalogue: the crate whose public statics are the literals boards fit.
pub(crate) const PART_CATALOGUE: &str = "ngfxe-parts";
/// The part of the part catalogue no registered board fits: the descriptor sketches' own parts.
const SKETCHES: &str = "sketches";
/// What declares a public item of a module.
const DECLARES: [&str; 9] = [
    "static", "const", "struct", "enum", "union", "type", "trait", "fn", "mod",
];

/// The sources of the workspace's crates, as far as the `code` lists ask.
#[derive(Default)]
pub(crate) struct Sources {
    /// Each crate's `.rs` files under its `src/`, by their path from `src/` with `/` (`panels.rs`, `soc/upp.rs`).
    crates: BTreeMap<String, BTreeMap<String, String>>,
}

/// The `.rs` files under `dir`, by their path from it.
fn rust_files(dir: &Path, prefix: &str, out: &mut BTreeMap<String, String>) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if e.file_type()?.is_dir() {
            rust_files(&e.path(), &rel, out)?;
        } else if name.ends_with(".rs") {
            let text =
                std::fs::read_to_string(e.path()).with_context(|| format!("cannot read {}", e.path().display()))?;
            out.insert(rel, text);
        }
    }
    Ok(())
}

/// Whether `line` declares the public item `name` (`pub static NAME:`, `pub enum NAME {`, `pub fn name(`).
fn declares(line: &str, name: &str) -> bool {
    let Some(rest) = line.strip_prefix("pub ") else {
        return false;
    };
    let words: Vec<&str> = rest.split_whitespace().take(4).collect();
    // the word after the keyword: `static [mut] NAME`, `const NAME`, `[const|unsafe|async] fn name`, `mod name`
    let word = match words.as_slice() {
        ["const" | "unsafe" | "async", "fn", word, ..] | ["static", "mut", word, ..] => word,
        [kind, word, ..] if DECLARES.contains(kind) => word,
        _ => return false,
    };
    let ident: String = word
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    ident == name
}

/// Whether the body of `pub enum name` in `text` has the variant `variant`.
fn has_variant(text: &str, name: &str, variant: &str) -> bool {
    let mut inside = false;
    for line in text.lines() {
        if !inside {
            inside = declares(line, name) && line.starts_with("pub enum ");
            continue;
        }
        if line.starts_with('}') {
            return false;
        }
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix(variant)
            && rest
                .chars()
                .next()
                .is_none_or(|c| matches!(c, ',' | '(' | '{' | ' ' | '='))
        {
            return true;
        }
    }
    false
}

impl Sources {
    /// Reads the sources of the crates `wanted` among `dirs` (package name to its directory from `root`).
    pub(crate) fn read(root: &Path, dirs: &BTreeMap<String, String>, wanted: &BTreeSet<String>) -> Result<Sources> {
        let mut crates = BTreeMap::new();
        for (name, dir) in dirs.iter().filter(|(name, _)| wanted.contains(*name)) {
            let mut files = BTreeMap::new();
            let src: PathBuf = root.join(dir).join("src");
            rust_files(&src, "", &mut files)?;
            crates.insert(name.clone(), files);
        }
        Ok(Sources { crates })
    }

    /// The sources of crates given as text: a test's.
    #[cfg(test)]
    pub(crate) fn of(crates: &[(&str, &[(&str, &str)])]) -> Sources {
        Sources {
            crates: crates
                .iter()
                .map(|(name, files)| {
                    (
                        (*name).to_owned(),
                        files.iter().map(|(f, t)| ((*f).to_owned(), (*t).to_owned())).collect(),
                    )
                })
                .collect(),
        }
    }

    /// The files of a crate that are the module `modules` (`a::b`: `a/b.rs` or `a/b/mod.rs`); every file of the crate
    /// for the crate's root, where an item may be declared in any module and exported from the root.
    fn module_files<'a>(&'a self, krate: &str, modules: &[&str]) -> Vec<&'a str> {
        let Some(files) = self.crates.get(krate) else {
            return Vec::new();
        };
        if modules.is_empty() {
            return files.values().map(String::as_str).collect();
        }
        let path = modules.join("/");
        [format!("{path}.rs"), format!("{path}/mod.rs")]
            .iter()
            .filter_map(|f| files.get(f).map(String::as_str))
            .collect()
    }

    /// Whether the path `crate::module::...::Item[::Variant]` names something the sources declare; else why not.
    pub(crate) fn resolve(&self, path: &str) -> Result<(), String> {
        let mut parts = path.split("::");
        let krate = parts.next().unwrap_or_default();
        if !self.crates.contains_key(krate) {
            return Err(format!("`{krate}` is not a crate of the workspace"));
        }
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty()
            || rest
                .iter()
                .any(|s| s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        {
            return Err("a path is `<crate>::<module>::...::<Item>`, the item's name last".to_owned());
        }
        // the modules are the leading lower-case segments; the item follows, then at most a variant
        let split = rest
            .iter()
            .position(|s| s.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            .unwrap_or(rest.len() - 1);
        let (modules, item) = rest.split_at(split);
        let files = self.module_files(krate, modules);
        if files.is_empty() {
            return Err(format!("`{krate}` has no module `{}`", modules.join("::")));
        }
        match item {
            [name] => {
                if files.iter().any(|t| t.lines().any(|l| declares(l, name))) {
                    Ok(())
                } else {
                    Err(format!("no `pub` item `{name}` is declared there"))
                }
            }
            [name, variant] => {
                if files.iter().any(|t| has_variant(t, name, variant)) {
                    Ok(())
                } else {
                    Err(format!(
                        "no `pub enum {name}` with a variant `{variant}` is declared there"
                    ))
                }
            }
            _ => Err("a path ends in an item, or an item and its variant".to_owned()),
        }
    }

    /// The public statics of the part catalogue outside its sketches, as paths (`ngfxe-parts::panels::LDS172`).
    pub(crate) fn part_literals(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (file, text) in self.crates.get(PART_CATALOGUE).into_iter().flatten() {
            let module = file.trim_end_matches(".rs").trim_end_matches("/mod");
            if module.split('/').any(|m| m == SKETCHES) {
                continue;
            }
            for line in text.lines() {
                let Some(rest) = line.strip_prefix("pub static ") else {
                    continue;
                };
                let name: String = rest
                    .trim_start_matches("mut ")
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if module == "lib" {
                    out.push(format!("{PART_CATALOGUE}::{name}"));
                } else {
                    out.push(format!("{PART_CATALOGUE}::{}::{name}", module.replace('/', "::")));
                }
            }
        }
        out.sort();
        out
    }
}

impl Inventory {
    /// The crates whose sources the `code` lists ask for: those their paths name, and the part catalogue.
    pub(crate) fn code_crates(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = [PART_CATALOGUE.to_owned()].into();
        for item in self.items() {
            for entry in item.texts("code") {
                if !entry.starts_with(MODEL_KEY)
                    && let Some((krate, _)) = entry.split_once("::")
                {
                    out.insert(krate.to_owned());
                }
            }
        }
        out
    }

    /// Holds the items' `code` lists to the code, both ways (the module's): `keys` are the model keys the registered
    /// boards' parts name.
    pub(crate) fn check_code(&self, rel: &str, sources: &Sources, keys: &BTreeSet<String>, r: &mut Report) {
        let mut claimed: BTreeSet<&str> = BTreeSet::new();
        for item in self.items() {
            let who = format!("item `{}`", item.text("id"));
            let list = item.texts("code");
            if item.get("code").is_some() && list.is_empty() {
                r.fail(format!("{rel}: {who}: an empty `code` list is left out"));
            }
            if item.text("status") == "modelled" && list.is_empty() {
                r.fail(format!(
                    "{rel}: {who} is `modelled`: its `code` list names what models it (a part literal, a model key, \
                     a type of the model crate)"
                ));
            }
            for (i, entry) in list.iter().enumerate() {
                if list[..i].contains(entry) {
                    r.fail(format!("{rel}: {who}: `code` names `{entry}` twice"));
                }
                claimed.insert(entry);
                if let Some(key) = entry.strip_prefix(MODEL_KEY) {
                    if !keys.contains(key) {
                        r.fail(format!(
                            "{rel}: {who}: `code` names the model key `{key}`, which no registered board's part names"
                        ));
                    }
                } else if let Err(why) = sources.resolve(entry) {
                    r.fail(format!("{rel}: {who}: `code` names `{entry}`: {why}"));
                }
            }
        }
        for literal in sources.part_literals() {
            if !claimed.contains(literal.as_str()) {
                r.fail(format!(
                    "{rel}: no item's `code` list names `{literal}`, a literal of the part catalogue: name it in the \
                     item it implements, or add the item"
                ));
            }
        }
        for key in keys {
            if !claimed.contains(format!("{MODEL_KEY}{key}").as_str()) {
                r.fail(format!(
                    "{rel}: no item's `code` list names the model key `{key}` (`{MODEL_KEY}{key}`), which a \
                     registered board's part names"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::hardware::Inventory;
    use super::Sources;
    use crate::util::report::Report;
    use ngfxe_catalog_facts::yaml::parse;

    const PANELS: &str = "//! Panels.\n\n/// One.\npub static LDS172: PanelPart = PanelPart {\n    id: \"lds172\",\n};\n\nstatic \
                          HIDDEN: u8 = 0;\npub const LEVEL: u8 = 1;\n";
    const SILICON: &str = "pub enum CoreKind {\n    /// One.\n    Arm7tdmiBe32,\n    Other(u8),\n}\n\npub enum Second \
                           {\n    B,\n}\n\npub struct Rev {\n    pub id: u8,\n}\n\npub const fn make() -> u8 {\n    0\n}\n";
    const SKETCH: &str = "pub static TIMING_UNREAD: u8 = 0;\n";

    fn sources() -> Sources {
        Sources::of(&[
            (
                "ngfxe-parts",
                &[
                    ("lib.rs", "pub mod panels;\n"),
                    ("panels.rs", PANELS),
                    ("sketches.rs", SKETCH),
                    ("sketches/rap.rs", "pub static RAP_PART: u8 = 0;\n"),
                ],
            ),
            (
                "ngfxe-desc",
                &[("lib.rs", "pub use silicon::*;\n"), ("silicon.rs", SILICON)],
            ),
        ])
    }

    #[test]
    fn a_path_is_resolved_in_the_sources() {
        let s = sources();
        for ok in [
            "ngfxe-parts::panels::LDS172",
            "ngfxe-parts::panels::LEVEL",
            "ngfxe-parts::panels",
            // from the crate's root: declared in any module
            "ngfxe-desc::CoreKind",
            "ngfxe-desc::CoreKind::Arm7tdmiBe32",
            "ngfxe-desc::CoreKind::Other",
            "ngfxe-desc::silicon::Rev",
            "ngfxe-desc::silicon::make",
        ] {
            assert_eq!(s.resolve(ok), Ok(()), "{ok}");
        }
        for (bad, why) in [
            ("ngfxe-gone::X", "not a crate of the workspace"),
            ("ngfxe-parts::panels::HIDDEN", "no `pub` item `HIDDEN`"),
            ("ngfxe-parts::panels::X4", "no `pub` item `X4`"),
            ("ngfxe-parts::fm::TEA", "has no module `fm`"),
            ("ngfxe-desc::CoreKind::B", "no `pub enum CoreKind` with a variant `B`"),
            ("ngfxe-desc::CoreKind::Arm", "with a variant `Arm`"),
            ("ngfxe-desc", "a path is"),
            ("ngfxe-desc::A::B::C", "ends in an item"),
        ] {
            let got = s.resolve(bad);
            assert!(got.as_ref().is_err_and(|e| e.contains(why)), "{bad}: {got:?}");
        }
        // the literals boards fit: the catalogue's public statics, the sketches' left out
        assert_eq!(s.part_literals(), ["ngfxe-parts::panels::LDS172"]);
    }

    fn findings(items: &str, keys: &[&str]) -> Vec<String> {
        let inv = Inventory {
            doc: parse(&format!("items:\n{items}")).expect("inventory"),
        };
        let keys: BTreeSet<String> = keys.iter().map(|k| (*k).to_owned()).collect();
        let mut r = Report::new("t");
        inv.check_code("h", &sources(), &keys, &mut r);
        r.failures
    }

    fn item(id: &str, status: &str, code: &[&str]) -> String {
        let mut s = format!("  - id: \"{id}\"\n    status: \"{status}\"\n");
        if !code.is_empty() {
            s.push_str("    code:\n");
            for c in code {
                s.push_str(&format!("      - \"{c}\"\n"));
            }
        }
        s
    }

    #[test]
    fn the_code_lists_and_the_code_hold_each_other() {
        let good = item("panel", "modelled", &["ngfxe-parts::panels::LDS172", "ModelKey:lds172"])
            + &item("core", "modelled", &["ngfxe-desc::CoreKind::Arm7tdmiBe32"])
            + &item("later", "part-model", &[]);
        assert_eq!(findings(&good, &["lds172"]), Vec::<String>::new());
        // a literal of the catalogue and a model key nobody names
        let all = findings(&item("core", "modelled", &["ngfxe-desc::CoreKind"]), &["lds172"]).join("\n");
        assert!(
            all.contains("no item's `code` list names `ngfxe-parts::panels::LDS172`"),
            "{all}"
        );
        assert!(
            all.contains("no item's `code` list names the model key `lds172`"),
            "{all}"
        );
        // an entry that names nothing; a key no board uses; a modelled item with no entry; an entry twice
        let bad = item(
            "panel",
            "modelled",
            &[
                "ngfxe-parts::panels::LDS172",
                "ngfxe-parts::panels::GONE",
                "ModelKey:x9",
                "ngfxe-parts::panels::LDS172",
            ],
        ) + &item("core", "modelled", &[]);
        let all = findings(&bad, &[]).join("\n");
        assert!(
            all.contains("item `panel`: `code` names `ngfxe-parts::panels::GONE`: no `pub` item `GONE`"),
            "{all}"
        );
        assert!(
            all.contains("the model key `x9`, which no registered board's part names"),
            "{all}"
        );
        assert!(
            all.contains("item `core` is `modelled`: its `code` list names what models it"),
            "{all}"
        );
        assert!(
            all.contains("`code` names `ngfxe-parts::panels::LDS172` twice"),
            "{all}"
        );
    }
}
