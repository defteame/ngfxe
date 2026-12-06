// SPDX-License-Identifier: MPL-2.0

//! The three repositories' links: ngfxe and its two required submodules, each published on its own.
//!
//! | Rule | What it holds |
//! |---|---|
//! | `leaves` | a relative link in a submodule's file stays inside that submodule: published alone, the submodule has no `../` above its root |
//! | `submodule` | a relative link in ngfxe's own file does not go into a submodule: GitHub serves a submodule's files from its own repository, never under ngfxe's paths |
//! | `url` | a link to one of the three repositories' public pages (`<repository>/blob/main/<path>`, `/tree/main/`) names a file or folder of the mounted tree, and a heading or anchor of it when it is Markdown |
//! | `anchor` | a source file's `<page>.md#<anchor>` (a comment pointing at a page's section) names a heading or anchor of that page |
//!
//! The repositories' addresses are the workspace's `repository` (`Cargo.toml`) and the submodules' `url`s
//! (`.gitmodules`). `leaves` and `submodule` say the public address to write instead.

use std::collections::BTreeSet;

use super::Finding;
use crate::util::repos::Repos;

impl Repos {
    /// The `leaves` or `submodule` finding of a relative link of `doc` that resolves to `to` (a path of the tree,
    /// `folder` when it names one).
    pub(crate) fn crossing(&self, doc: &str, target: &str, to: &str, folder: bool) -> Option<String> {
        let from = self.of_path(doc)?;
        let into = self.of_path(to)?;
        if from == into {
            return None;
        }
        let mut url = self.url_of(to, folder).unwrap_or_default();
        if let Some((_, fragment)) = target.split_once('#') {
            url = format!("{url}#{fragment}");
        }
        Some(if from.at.is_empty() {
            format!(
                "submodule: `{target}` is in {}, whose files GitHub serves from its own repository: link {url}",
                into.at
            )
        } else {
            format!(
                "leaves: `{target}` leaves {}, which is published alone: link {url}",
                from.at
            )
        })
    }
}

/// The `anchor` findings of a source file (not Markdown): each `<page>.md#<anchor>` whose page is a Markdown file of
/// the tree — from the root, else from the file's folder — and whose anchor is none of its headings or anchors. A
/// page the tree does not have is passed over (a fixture's, an example's).
pub(crate) fn anchor_findings(
    path: &str,
    text: &str,
    files: &BTreeSet<String>,
    anchors_of: &mut dyn FnMut(&str) -> Option<BTreeSet<String>>,
) -> Vec<Finding> {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = Vec::new();
    for (no, line) in text.lines().enumerate() {
        let mut rest = line;
        while let Some(at) = rest.find(".md#") {
            let start = rest[..at]
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-')))
                .map_or(0, |k| k + 1);
            let page = &rest[start..at + 3];
            let tail = &rest[at + 4..];
            let end = tail
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
                .unwrap_or(tail.len());
            let anchor = &tail[..end];
            rest = &tail[end..];
            if page.is_empty() || anchor.is_empty() || page.starts_with("../") || page.starts_with("./") {
                continue;
            }
            let file = if files.contains(page) {
                page.to_owned()
            } else {
                let joined = if dir.is_empty() {
                    page.to_owned()
                } else {
                    format!("{dir}/{page}")
                };
                if !files.contains(&joined) {
                    continue;
                }
                joined
            };
            let Some(have) = anchors_of(&file) else { continue };
            if !have.contains(anchor) && !have.contains(&anchor.to_lowercase()) {
                out.push(Finding {
                    line: no + 1,
                    what: format!("anchor: `{page}#{anchor}`: `#{anchor}` is no heading or anchor of {file}"),
                });
            }
        }
    }
    out
}

/// The rules on synthetic repositories and pages.
pub(crate) fn self_test(r: &mut crate::util::report::Report) {
    let repos = Repos::from_texts(
        "[workspace.package]\nversion = \"0.1.0\"\nrepository = \"https://github.com/o/ngfxe\"\n",
        "# the two\n[submodule \"reg\"]\n\tpath = modules/reg\n\turl = https://github.com/o/reg.git\n\
         [submodule \"assets\"]\n\tpath = modules/assets\n\turl = https://github.com/o/assets.git\n",
    );
    let at: Vec<&str> = repos.all.iter().map(|r| r.at.as_str()).collect();
    if at != ["", "modules/reg", "modules/assets"] || repos.all[1].url != "https://github.com/o/reg" {
        r.fail(format!("the repositories: {:?}", repos.all));
    }
    let crossing = [
        // inside one repository: nothing
        (
            "modules/assets/skins/a/README.md",
            "../b/x.webp",
            "modules/assets/skins/b/x.webp",
            false,
            None,
        ),
        ("pages/a.md", "../src/x/", "src/x", true, None),
        // a submodule's page climbing into ngfxe
        (
            "modules/assets/skins/a/README.md",
            "../../../../pages/a.md#b",
            "pages/a.md",
            false,
            Some(
                "leaves: `../../../../pages/a.md#b` leaves modules/assets, which is published alone: link https://github.com/o/ngfxe/blob/main/pages/a.md#b",
            ),
        ),
        // ngfxe's page into a submodule's file, and its folder
        (
            "README.md",
            "modules/assets/NOTICE.md",
            "modules/assets/NOTICE.md",
            false,
            Some(
                "submodule: `modules/assets/NOTICE.md` is in modules/assets, whose files GitHub serves from its own repository: link https://github.com/o/assets/blob/main/NOTICE.md",
            ),
        ),
        (
            "pages/a.md",
            "../modules/reg/",
            "modules/reg",
            true,
            Some(
                "submodule: `../modules/reg/` is in modules/reg, whose files GitHub serves from its own repository: link https://github.com/o/reg",
            ),
        ),
        // one submodule's page into the other's
        (
            "modules/reg/a.md",
            "../assets/x.md",
            "modules/assets/x.md",
            false,
            Some(
                "leaves: `../assets/x.md` leaves modules/reg, which is published alone: link https://github.com/o/assets/blob/main/x.md",
            ),
        ),
    ];
    for (doc, target, to, folder, want) in crossing {
        let got = repos.crossing(doc, target, to, folder);
        if got.as_deref() != want {
            r.fail(format!("{doc} -> {target}: expected {want:?}, got {got:?}"));
        }
    }
    for (url, want) in [
        (
            "https://github.com/o/ngfxe/blob/main/pages/a.md#b",
            Some(("pages/a.md", Some("b"))),
        ),
        (
            "https://github.com/o/assets/tree/main/skins/",
            Some(("modules/assets/skins", None)),
        ),
        (
            "https://github.com/o/reg/blob/main/data/SCHEMA.md",
            Some(("modules/reg/data/SCHEMA.md", None)),
        ),
        ("https://github.com/o/ngfxe/releases/latest", None),
        ("https://github.com/o/ngfxe/blob/v0.1/pages/a.md", None),
        ("https://github.com/other/ngfxe/blob/main/pages/a.md", None),
    ] {
        let got = repos.local_of(url);
        let want = want.map(|(p, f)| (p.to_owned(), f.map(str::to_owned)));
        if got != want {
            r.fail(format!("{url}: expected {want:?}, got {got:?}"));
        }
    }
    let files: BTreeSet<String> = ["pages/a.md", "src/x/NOTES.md", "src/x/src/lib.rs"]
        .map(str::to_owned)
        .into();
    let mut anchors_of = |file: &str| match file {
        "pages/a.md" => Some(BTreeSet::from([String::from("ports"), String::from("the-step")])),
        "src/x/NOTES.md" => Some(BTreeSet::from([String::from("tests")])),
        _ => None,
    };
    let text = "//! see `pages/a.md#ports`, (pages/a.md#the-step) and pages/a.md#gone;\n\
                //! NOTES.md#tests and NOTES.md#none; pages/gone.md#x, a.md#x, ../pages/a.md#gone\n";
    let got: Vec<(usize, String)> = anchor_findings("src/x/src/lib.rs", text, &files, &mut anchors_of)
        .into_iter()
        .map(|f| (f.line, f.what))
        .collect();
    let want = [(
        1,
        "anchor: `pages/a.md#gone`: `#gone` is no heading or anchor of pages/a.md",
    )];
    if got.len() != want.len() || got.iter().zip(want).any(|(g, w)| g.0 != w.0 || g.1 != w.1) {
        r.fail(format!("the anchors: expected {want:?}, got {got:?}"));
    }
    // a page beside the file: NOTES.md from src/x/src/ is not src/x/NOTES.md; from src/x/ it is
    let got = anchor_findings("src/x/lib.rs", "// NOTES.md#none\n", &files, &mut anchors_of);
    if got.len() != 1 {
        r.fail(format!(
            "a page beside the file: {:?}",
            got.iter().map(|f| &f.what).collect::<Vec<_>>()
        ));
    }
}
