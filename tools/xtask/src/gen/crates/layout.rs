// SPDX-License-Identifier: MPL-2.0

//! The map's words that no manifest holds, as data: [`DATA`] — what each crate group is for, and what each folder and
//! file of the described folders is. They are edited there, without a compile; `gen crates` reads them here and writes
//! the map's tables from them.
//!
//! **The file.** `[groups]`: a text per crate group, by its folder. `[folders.<path>]`: a described folder by its
//! path from the root (`"."` the root itself), a text per folder and file in it, a folder's name ending in `/`. A
//! folder's table is a block of the map named by its path, `-` for `/` and `top` for the root ([`Folder::block`]):
//! describing another folder is a table there and two markers in the map, and no code. A text is one line of Markdown,
//! as a table cell shows it; `{toolchain}` in one is the pinned toolchain's version ([`crate::util::workspace::TOOLCHAIN`]).
//!
//! **What is held here** ([`Layout::check`]) is the words alone: every text one line with something in it (a line
//! break would cut the map's row in two: the table of literals this file replaced had one), no place but
//! `{toolchain}`, every crate a text names in backticks (`` `ngfxe-…` ``) a crate or a program of the workspace — a
//! rename passes no text unnoticed —, every folder's path and block well formed. That each folder, file and group of
//! the tree has its text, and each text its entry in the tree, is the generator's to hold: it has the tree.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::util::report::Report;

/// The data file.
pub(crate) const DATA: &str = "docs/architecture/repo-layout.toml";

/// The root's path in `[folders]`.
const ROOT: &str = ".";

/// The place a text may hold: the pinned toolchain's version.
const TOOLCHAIN_PLACE: &str = "{toolchain}";

/// [`DATA`], read.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    /// What each crate group is for, by its folder (`src/<product>/libs/<group>`, `src/<product>/apps`, `tools/<kit>`).
    pub(crate) groups: BTreeMap<String, String>,
    /// The described folders by their path from the root, each with its entries' texts by name.
    folders: BTreeMap<String, BTreeMap<String, String>>,
}

/// One described folder.
pub(crate) struct Folder<'a> {
    /// Its path from the root, `/`-separated; empty for the root.
    pub(crate) dir: &'a str,
    /// Its block's name in the map: the path with `-` for `/`, `top` for the root.
    pub(crate) block: String,
    /// Its entries (a folder's name ends in `/`) with their texts, in the map's order: by name, a folder's without
    /// its `/`.
    pub(crate) entries: Vec<(&'a str, &'a str)>,
}

impl Folder<'_> {
    /// The folder as a finding names it.
    pub(crate) fn at(&self) -> String {
        if self.dir.is_empty() {
            String::from("the top level")
        } else {
            format!("`{}/`", self.dir)
        }
    }

    /// The folder's table in [`DATA`], as a finding names it.
    pub(crate) fn table(&self) -> String {
        let path = if self.dir.is_empty() { ROOT } else { self.dir };
        if path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            format!("[folders.{path}]")
        } else {
            format!("[folders.\"{path}\"]")
        }
    }
}

/// A text as the map shows it: the pinned toolchain's version in its place.
pub(crate) fn fill(text: &str) -> String {
    text.replace(TOOLCHAIN_PLACE, crate::util::workspace::TOOLCHAIN)
}

/// The crates a text names: its code spans that are wholly a name of the workspace's shape (`` `ngfxe-fw-kb` ``).
fn crates_named(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2).filter(|span| {
        span.strip_prefix("ngfxe-").is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
    })
}

/// The findings on one text: `of` is whose it is.
fn check_text(of: &str, text: &str, names: &BTreeSet<String>, r: &mut Report) {
    if text.trim().is_empty() {
        r.fail(format!("{DATA}: {of} has no text"));
    } else if text.trim() != text {
        r.fail(format!("{DATA}: {of}: its text begins or ends with a space"));
    }
    // a table cell is one line: a break in one cuts the map's row in two (a continued line that lost its backslash)
    if text.contains(['\n', '\r']) {
        r.fail(format!(
            "{DATA}: {of}: a line break in its text (a long text's lines each end in ` \\`, the last apart)"
        ));
    }
    if text.replace(TOOLCHAIN_PLACE, "").contains(['{', '}']) {
        r.fail(format!(
            "{DATA}: {of}: a brace in its text ({TOOLCHAIN_PLACE} is the one place a text may hold)"
        ));
    }
    for name in crates_named(text).filter(|n| !names.contains(*n)) {
        r.fail(format!(
            "{DATA}: {of} names `{name}`, which is no crate or program of the workspace"
        ));
    }
}

impl Layout {
    /// [`DATA`] of the repository at `root`.
    pub(crate) fn read(root: &Path) -> Result<Layout> {
        let text = std::fs::read_to_string(root.join(DATA)).with_context(|| format!("cannot read {DATA}"))?;
        Layout::parse(&text)
    }

    /// A layout from its text.
    pub(crate) fn parse(text: &str) -> Result<Layout> {
        toml::from_str(text).with_context(|| format!("{DATA} does not parse"))
    }

    /// The described folders, the root first, then by path.
    pub(crate) fn folders(&self) -> Vec<Folder<'_>> {
        let mut out: Vec<Folder<'_>> = self
            .folders
            .iter()
            .map(|(path, texts)| {
                let dir = if path == ROOT { "" } else { path.as_str() };
                let mut entries: Vec<(&str, &str)> = texts.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
                entries.sort_by_key(|(n, _)| n.trim_end_matches('/'));
                Folder {
                    dir,
                    block: if dir.is_empty() {
                        String::from("top")
                    } else {
                        dir.replace('/', "-")
                    },
                    entries,
                }
            })
            .collect();
        out.sort_by_key(|f| f.dir);
        out
    }

    /// The findings on the words alone. `names`: the workspace's crates and programs.
    pub(crate) fn check(&self, names: &BTreeSet<String>, r: &mut Report) {
        for (group, what) in &self.groups {
            check_text(&format!("[groups] `{group}`"), what, names, r);
        }
        let folders = self.folders();
        for f in &folders {
            for (name, what) in &f.entries {
                check_text(&format!("{} `{name}`", f.table()), what, names, r);
                let stem = name.strip_suffix('/').unwrap_or(name);
                if stem.is_empty() || stem.contains(['/', '\\']) {
                    r.fail(format!(
                        "{DATA}: {} `{name}`: an entry is a file's name, or a folder's with one `/` behind it",
                        f.table()
                    ));
                }
            }
        }
        for path in self.folders.keys().filter(|p| *p != ROOT) {
            let well_formed = path
                .split('/')
                .all(|part| !part.is_empty() && part != ROOT && part != ".." && !part.contains('\\'));
            if !well_formed {
                r.fail(format!(
                    "{DATA}: [folders.\"{path}\"]: a folder is named by its path from the root, `/` between its \
                     parts (\"{ROOT}\" the root)"
                ));
            }
        }
        // two folders, one block: `a/b` and `a-b`, or a folder called `top`
        let mut by_block: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for f in &folders {
            by_block.entry(f.block.as_str()).or_default().push(f.table());
        }
        for (block, tables) in by_block.iter().filter(|(_, t)| t.len() > 1) {
            r.fail(format!(
                "{DATA}: {} would share the map's block `{block}`",
                tables.join(" and ")
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{DATA, Layout, crates_named, fill};
    use crate::util::report::Report;

    fn findings(text: &str, names: &[&str]) -> Vec<String> {
        let names: BTreeSet<String> = names.iter().map(|n| (*n).to_owned()).collect();
        let mut r = Report::new("t");
        Layout::parse(text).expect("it parses").check(&names, &mut r);
        r.failures
    }

    #[test]
    fn folders_are_blocks_and_their_entries_are_in_the_map_s_order() {
        let text = "[groups]\nb = \"B.\"\na = \"A.\"\n[folders.src]\n\"z.json\" = \"z\"\n\"a/\" = \"a\"\n[folders.\".\"]\n\
                    \"compose.yaml\" = \"file\"\n\"compose/\" = \"folder\"\n\"Cargo.toml\" = \"m\"\n\
                    [folders.\"src/emulator\"]\n\"app/\" = \"the app\"\n";
        let layout = Layout::parse(text).expect("it parses");
        assert_eq!(layout.groups.keys().collect::<Vec<_>>(), ["a", "b"]);
        let folders = layout.folders();
        let seen: Vec<(&str, &str, Vec<&str>)> = folders
            .iter()
            .map(|f| (f.dir, f.block.as_str(), f.entries.iter().map(|(n, _)| *n).collect()))
            .collect();
        assert_eq!(
            seen,
            [
                // a folder sorts by its name without the slash: `compose/` before `compose.yaml`
                ("", "top", vec!["Cargo.toml", "compose/", "compose.yaml"]),
                ("src", "src", vec!["a/", "z.json"]),
                ("src/emulator", "src-emulator", vec!["app/"]),
            ]
        );
        assert_eq!(
            folders.iter().map(|f| (f.at(), f.table())).collect::<Vec<_>>(),
            [
                (String::from("the top level"), String::from("[folders.\".\"]")),
                (String::from("`src/`"), String::from("[folders.src]")),
                (
                    String::from("`src/emulator/`"),
                    String::from("[folders.\"src/emulator\"]")
                ),
            ]
        );
        assert_eq!(findings(text, &[]), [] as [&str; 0]);
        // a key the file does not have is refused, not ignored
        assert!(Layout::parse("[groups]\n[folders]\n[other]\n").is_err());
        assert!(Layout::parse("[groups]\n").is_err(), "no [folders]");
    }

    #[test]
    fn the_words_are_held() {
        let ok = "[groups]\na = \"The `ngfxe-a` crates and `ngfxe-tool`, `ngfxe_a` and `ngfxe-<kind>` apart.\"\n\
                  [folders.\".\"]\n\"x.toml\" = \"the pin (Rust {toolchain})\"\n";
        assert_eq!(findings(ok, &["ngfxe-a", "ngfxe-tool"]), [] as [&str; 0]);
        assert_eq!(
            findings(ok, &["ngfxe-a"]),
            [format!(
                "{DATA}: [groups] `a` names `ngfxe-tool`, which is no crate or program of the workspace"
            )]
        );
        assert_eq!(
            crates_named("`ngfxe-a`, ngfxe-b, `ngfxe-`, `ngfxe-C`, `ngfxe-d e`, `x` and `ngfxe-f-2`")
                .collect::<Vec<_>>(),
            ["ngfxe-a", "ngfxe-f-2"]
        );
        assert_eq!(
            fill("Rust {toolchain}, {toolchain}"),
            format!("Rust {0}, {0}", crate::util::workspace::TOOLCHAIN)
        );
        // a long text over several lines, each but the last ending in ` \`: one line; without the backslash, two
        let long = "[groups]\na = \"\"\"\nthe builds the \\\nscenarios walk\"\"\"\n[folders.\".\"]\n";
        assert_eq!(findings(long, &[]), [] as [&str; 0]);
        assert_eq!(
            Layout::parse(long).expect("it parses").groups["a"],
            "the builds the scenarios walk"
        );
        let bad = "[groups]\na = \"\"\nb = \" B\"\nc = \"a {place}\"\nd = \"\"\"\nthe builds the\nscenarios walk\"\"\"\n\
                   [folders.\".\"]\n\"a/b\" = \"x\"\n\"/\" = \"y\"\n\
                   [folders.\"a/\"]\n[folders.\"..\"]\n[folders.top]\n\"f\" = \"z\"\n[folders.\"a-b\"]\n[folders.\"a/b\"]\n";
        let got = findings(bad, &[]);
        for want in [
            "[groups] `a` has no text",
            "[groups] `b`: its text begins or ends with a space",
            "[groups] `c`: a brace in its text ({toolchain} is the one place a text may hold)",
            "[groups] `d`: a line break in its text (a long text's lines each end in ` \\`, the last apart)",
            "[folders.\".\"] `a/b`: an entry is a file's name, or a folder's with one `/` behind it",
            "[folders.\".\"] `/`: an entry is a file's name, or a folder's with one `/` behind it",
            "[folders.\"a/\"]: a folder is named by its path from the root, `/` between its parts (\".\" the root)",
            "[folders.\"..\"]: a folder is named by its path from the root, `/` between its parts (\".\" the root)",
            "[folders.a-b] and [folders.\"a/b\"] would share the map's block `a-b`",
            "[folders.\".\"] and [folders.top] would share the map's block `top`",
        ] {
            assert!(got.iter().any(|f| f == &format!("{DATA}: {want}")), "{want}: {got:#?}");
        }
        assert_eq!(got.len(), 10, "{got:#?}");
    }

    /// The repository's own file reads, and its words hold against the workspace.
    #[test]
    fn the_repository_s_layout_reads() {
        let root = crate::util::tree::repo_root();
        let layout = Layout::read(&root).expect("it reads");
        assert!(layout.groups.len() >= 14 && layout.folders().len() >= 5);
        let ws = crate::util::workspace::load(&root).expect("the workspace");
        let mut r = Report::new("t");
        layout.check(&super::super::names(&ws), &mut r);
        assert_eq!(r.failures, [] as [&str; 0]);
    }
}
