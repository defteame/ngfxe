// SPDX-License-Identifier: MPL-2.0

//! What git knows of a release that its issues are held to: the issues its commits name ([`Work`]), the changelog's
//! entries ([`entries`]) and the phones the public app shows ([`Phones`]), each read at the release's tag.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use ngfxe_update::Version;
use regex::Regex;
use serde_json::Value;

use super::hub::Issue;
use crate::checks::commits::{self, Commit, message};
use crate::util::process::git_capture_in;
use crate::util::repos::{REQUIRED_SUBMODULES, Repos};

/// What prod's app is given, its flags among it.
const PROD: &str = "deploy/env/prod.json";
/// The flag that shows the models of the families with modules of their own.
const EARLY: &str = "models.early";
/// The flag that shows those of a family with no phone in a release yet (`ngfxe_catalogue::held::UNRELEASED`).
const NEXT: &str = "models.next";
/// The folder of the tables of the models the app lists: [`PUBLIC_TABLE`], and `firmware-<family>.json` a family
/// behind its flag ([`flag_of`]).
const TABLES: &str = "src/emulator/libs/app/ngfxe-core/src/generated/";
const PUBLIC_TABLE: &str = "firmware.json";

/// ngfxe's repository as GitHub names it (`owner/name`), from the workspace's `repository`.
pub(super) fn slug(root: &Path) -> Result<String> {
    let repos = Repos::of(root);
    let url = &repos.all.first().context("Cargo.toml names no `repository`")?.url;
    url.strip_prefix("https://github.com/")
        .map(str::to_owned)
        .with_context(|| format!("{url}: no repository on GitHub"))
}

/// The issues a range's commits are for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Work {
    /// Each issue of ngfxe's, with the commits that name it (short ids, oldest first).
    pub(super) named: BTreeMap<u64, Vec<String>>,
    /// The commits of a submodule that name a number and no repository.
    pub(super) bare: Vec<(u64, String)>,
    /// The issues one of whose commits was taken back, with that commit.
    pub(super) reverted: BTreeMap<u64, String>,
}

impl Work {
    /// Of ngfxe's commits `ours` and the submodules' `theirs`, oldest first; ngfxe is `slug`.
    pub(super) fn of(ours: &[Commit], theirs: &[Commit], slug: &str) -> Work {
        static TAKES_BACK: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"This reverts commit ([0-9a-f]{7,40})").expect("a pattern"));
        let mut w = Work::default();
        let in_ngfxe = |repo: &str| repo.eq_ignore_ascii_case(slug);
        for (c, submodule) in ours.iter().map(|c| (c, false)).chain(theirs.iter().map(|c| (c, true))) {
            let id = commits::short(&c.hash).to_owned();
            for i in message::issues(&c.message) {
                match i.repo {
                    Some(repo) if !in_ngfxe(&repo) => {}
                    None if submodule => w.bare.push((i.number, id.clone())),
                    _ => w.named.entry(i.number).or_default().push(id.clone()),
                }
            }
        }
        // a revert taken back itself takes nothing back
        let mut back: BTreeMap<&str, &str> = BTreeMap::new();
        for c in ours {
            for m in TAKES_BACK.captures_iter(&c.message) {
                let of = m.get(1).map_or("", |m| m.as_str());
                if let Some(old) = ours.iter().find(|o| o.hash.starts_with(of)) {
                    back.insert(&c.hash, &old.hash);
                }
            }
        }
        let undone: BTreeSet<&str> = back.values().copied().collect();
        for (by, old) in &back {
            if undone.contains(by) {
                continue;
            }
            let id = commits::short(old);
            for (n, _) in w.named.iter().filter(|(_, by)| by.iter().any(|b| b == id)) {
                w.reverted.insert(*n, id.to_owned());
            }
        }
        w
    }
}

/// The changelog's entries for `version` by the issues they name (`(#114)`): each its text on one line, without the
/// issue's own number. `None`: `text` has no section of that version.
pub(super) fn entries(text: &str, version: &str) -> Option<BTreeMap<u64, String>> {
    let mut lines = text
        .lines()
        .skip_while(|l| l.split_whitespace().take(2).ne(["##", version]));
    lines.next()?;
    let mut blocks: Vec<String> = vec![String::new()];
    for l in lines.take_while(|l| !l.starts_with("## ")) {
        let t = l.trim();
        let item = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "));
        if t.is_empty() || item.is_some() || t.starts_with(['#', '|']) {
            blocks.push(item.unwrap_or(t).to_owned());
        } else if let Some(b) = blocks.last_mut() {
            if !b.is_empty() {
                b.push(' ');
            }
            b.push_str(t);
        }
    }
    let mut out: BTreeMap<u64, String> = BTreeMap::new();
    for b in blocks {
        for n in message::numbers(&b) {
            let said = b.replace(&format!(" (#{n})"), "");
            out.entry(n)
                .and_modify(|t| {
                    t.push_str("\n\n");
                    t.push_str(&said);
                })
                .or_insert(said);
        }
    }
    Some(out)
}

/// The flag that shows the models of the family `family`.
fn flag_of(family: &str) -> &'static str {
    if ngfxe_catalogue::held::UNRELEASED.contains(&family) {
        NEXT
    } else {
        EARLY
    }
}

/// A family's table of models, as [`Phones::from`] reads it.
pub(super) struct OfFamily {
    /// The flag that shows them ([`flag_of`]).
    flag: &'static str,
    /// Whether that flag is on where an environment does not name it.
    default: bool,
    /// The table's text.
    table: String,
}

/// The phones the public app shows, and those it keeps back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Phones {
    /// The type designators it lists (`ZZ-37`).
    shown: BTreeSet<String>,
    /// Those of a family whose flag prod leaves off, each with the model's name and that flag.
    hidden: BTreeMap<String, (String, &'static str)>,
}

impl Phones {
    /// From prod's environment, the public table and the families' tables.
    pub(super) fn from(prod: &str, public: &str, families: &[OfFamily]) -> Result<Phones> {
        let models = |t: &str| -> Result<Vec<(String, String)>> {
            let v: Value = serde_json::from_str(t).context("a table of models")?;
            v["models"]
                .as_array()
                .context("a table without `models`")?
                .iter()
                .map(|m| {
                    let of = |k: &str| {
                        m[k].as_str()
                            .map(str::to_owned)
                            .with_context(|| format!("a model without `{k}`"))
                    };
                    Ok((of("product")?, of("model")?))
                })
                .collect()
        };
        let env: Value = serde_json::from_str(prod).context(PROD)?;
        let mut p = Phones::default();
        p.shown.extend(models(public)?.into_iter().map(|(product, _)| product));
        for f in families {
            let on = env["flags"][f.flag].as_bool().unwrap_or(f.default);
            for (product, model) in models(&f.table)? {
                if on {
                    p.shown.insert(product);
                } else {
                    p.hidden.insert(product, (model, f.flag));
                }
            }
        }
        Ok(p)
    }

    /// As they are in the commit `rev`.
    pub(super) fn at(root: &Path, rev: &str) -> Result<Phones> {
        let show = |path: &str| git_capture_in(root, &["show", &format!("{rev}:{path}")]);
        let families: Vec<OfFamily> = git_capture_in(root, &["ls-tree", "--name-only", rev, "--", TABLES])?
            .lines()
            .filter_map(|p| Some((p, p.strip_prefix(&format!("{TABLES}firmware-"))?.strip_suffix(".json")?)))
            .map(|(path, family)| {
                let flag = flag_of(family);
                Ok(OfFamily {
                    flag,
                    default: ngfxe_app_model::flags::find(flag).is_none_or(|f| f.default_value() == Value::Bool(true)),
                    table: show(path)?,
                })
            })
            .collect::<Result<_>>()?;
        Phones::from(&show(PROD)?, &show(&format!("{TABLES}{PUBLIC_TABLE}"))?, &families)
    }

    /// Why the phone `issue` is for is not in the public app; `None` for one that is, and for an issue that is not a
    /// phone's (the label `phone`, its type designators in the title).
    pub(super) fn hides(&self, issue: &Issue) -> Option<String> {
        static DESIGNATOR: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\b[A-Z]{2,3}-[0-9]+[A-Z]*\b").expect("a pattern"));
        if !issue.labels.iter().any(|l| l == "phone") {
            return None;
        }
        let named: Vec<&str> = DESIGNATOR.find_iter(&issue.title).map(|m| m.as_str()).collect();
        if named.is_empty() || named.iter().any(|d| self.shown.contains(*d)) {
            return None;
        }
        Some(match named.iter().find_map(|d| self.hidden.get(*d)) {
            Some((_, flag)) => format!("the public app hides this phone ({flag} is off there)"),
            None => "the public app doesn't have this phone".to_owned(),
        })
    }

    /// The hidden phone another issue's title names, by its designator or its number (`the 9999 is silent`).
    pub(super) fn mentions(&self, issue: &Issue) -> Option<&str> {
        let words: BTreeSet<&str> = issue
            .title
            .split(|c: char| !(c.is_alphanumeric() || c == '-'))
            .collect();
        // its number, which a word may follow (`Nokia 9999 Communicator`)
        let number = |model: &str| {
            let mut w = model.split(' ').filter(|w| w.starts_with(|c: char| c.is_ascii_digit()));
            w.next().map(str::to_owned)
        };
        self.hidden
            .iter()
            .find(|(product, (model, _))| {
                words.contains(product.as_str()) || number(model).is_some_and(|n| words.contains(n.as_str()))
            })
            .map(|(_, (model, _))| model.as_str())
    }
}

/// What git says of a release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Facts {
    pub(super) version: String,
    /// The release before it, where there is one.
    pub(super) since: Option<String>,
    pub(super) work: Work,
    /// The changelog's entries by issue ([`entries`]).
    pub(super) changelog: Option<BTreeMap<u64, String>>,
    pub(super) phones: Phones,
    /// What could not be read.
    pub(super) unread: Vec<String>,
}

impl Facts {
    /// The release `v`'s, at its tag in the checkout at `root`.
    pub(super) fn of(root: &Path, v: &Version) -> Result<Facts> {
        let tag = format!("v{v}");
        git_capture_in(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/tags/{tag}^{{commit}}"),
            ],
        )
        .map_err(|_| anyhow::anyhow!("the tag {tag} is not in this checkout: git fetch --tags"))?;
        let since = super::previous(&super::releases(root)?, v).map(|p| format!("v{p}"));
        let range = |new: String, old: Option<String>| -> Vec<String> {
            std::iter::once(new)
                .chain(old.into_iter().flat_map(|o| ["--not".to_owned(), o]))
                .collect()
        };
        let ours = commits::read(root, &range(tag.clone(), since.clone()))?;
        let mut unread = Vec::new();
        let mut theirs = Vec::new();
        for (at, _, _) in REQUIRED_SUBMODULES {
            let old = since.as_deref().and_then(|s| commits::pointer(root, s, at));
            let Some(new) = commits::pointer(root, &tag, at).filter(|n| old.as_ref() != Some(n)) else {
                continue;
            };
            match commits::read(&root.join(at), &range(new, old)) {
                Ok(c) => theirs.extend(c),
                Err(_) => unread.push(format!(
                    "{at}'s commits of this release are not in this checkout: the issues they name are not known"
                )),
            }
        }
        let changelog = git_capture_in(root, &["show", &format!("{tag}:CHANGELOG.md")])?;
        Ok(Facts {
            version: v.to_string(),
            since,
            work: Work::of(&ours, &theirs, &slug(root)?),
            changelog: entries(&changelog, &v.to_string()),
            phones: Phones::at(root, &tag)?,
            unread,
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A table of models as `gen ts` writes it, as far as it is read.
    fn table(models: &[(&str, &str)]) -> String {
        let m: Vec<Value> = models
            .iter()
            .map(|(p, m)| serde_json::json!({"product": p, "model": m, "builds": []}))
            .collect();
        serde_json::json!({ "models": m }).to_string()
    }

    /// The public app has the Phone 37 (ZZ-37) and keeps back the Phone 9999 (ZZ-99) and, of a family with no phone in
    /// a release yet, the Phone 7777 Wide (ZZ-77).
    pub(in crate::ship::release) fn phones(prod: &str) -> Phones {
        let family = |flag, product, model| OfFamily {
            flag,
            default: false,
            table: table(&[(product, model)]),
        };
        Phones::from(
            prod,
            &table(&[("ZZ-37", "Phone 37")]),
            &[
                family(EARLY, "ZZ-99", "Phone 9999"),
                family(NEXT, "ZZ-77", "Phone 7777 Wide"),
            ],
        )
        .unwrap()
    }

    fn issue(title: &str, phone: bool) -> Issue {
        Issue {
            number: 1,
            title: title.to_owned(),
            ours: true,
            open: true,
            reason: None,
            pull: false,
            labels: if phone { vec!["phone".to_owned()] } else { Vec::new() },
            milestone: None,
        }
    }

    #[test]
    fn a_phone_the_public_app_keeps_back() {
        let p = phones("{}");
        let hides = |title: &str, phone| p.hides(&issue(title, phone));
        assert_eq!(hides("Phone 37 (ZZ-37)", true), None);
        assert_eq!(
            hides("Phone 37 / 38 (ZZ-36, ZZ-37)", true),
            None,
            "one of them is enough"
        );
        assert!(hides("Phone 9999 (ZZ-99)", true).is_some_and(|w| w.contains("models.early")));
        assert!(hides("Phone 7777 Wide (ZZ-77)", true).is_some_and(|w| w.contains("models.next")));
        assert!(hides("Phone 5 (ZZ-5)", true).is_some_and(|w| w.contains("doesn't have")));
        assert_eq!(hides("The 9999 is silent", false), None, "no phone's own issue");
        assert_eq!(hides("Messages in UTF-8", false), None);
        assert_eq!(p.mentions(&issue("The 9999 is silent", false)), Some("Phone 9999"));
        assert_eq!(p.mentions(&issue("ZZ-99: silent", false)), Some("Phone 9999"));
        assert_eq!(p.mentions(&issue("The 99999 is silent", false)), None);
        assert_eq!(p.mentions(&issue("The 7777 is silent", false)), Some("Phone 7777 Wide"));
        assert_eq!(p.mentions(&issue("A wide window", false)), None);
        // prod with the flag on shows it, whatever its default
        let on = phones(r#"{"flags": {"models.early": true}}"#);
        assert_eq!(on.hides(&issue("Phone 9999 (ZZ-99)", true)), None);
        assert_eq!(on.mentions(&issue("The 9999 is silent", false)), None);
        assert!(
            on.hides(&issue("Phone 7777 Wide (ZZ-77)", true)).is_some(),
            "each family by its own flag"
        );
    }

    /// The files the phones are read from are where they are looked for, and the public table names some.
    #[test]
    fn the_trees_own_phones_are_read() {
        let root = crate::util::tree::repo_root();
        let p = Phones::at(&root, "HEAD").unwrap();
        assert!(p.shown.len() > 5, "{p:?}");
        assert!(p.hidden.keys().all(|d| !p.shown.contains(d)), "{p:?}");
        assert_eq!(slug(&root).unwrap().split('/').count(), 2);
    }

    #[test]
    fn the_changelogs_entries_by_issue() {
        let text = "# Changelog\n\n## 0.4.10 — a\n\n- Not this (#1).\n\n## 0.4.1 — 2026-12-29\n\nA start (#2).\n\n\
                    - One line\n  and its second, with `*#7220#` (#3).\n- Two at once (#4, #3)\n\n### More\n\n\
                    | a | (#5) |\n| b | none |\n\n## 0.4.0 — b\n\n- Nor this (#6).\n";
        let e = entries(text, "0.4.1").unwrap();
        assert_eq!(e.keys().copied().collect::<Vec<_>>(), [2, 3, 4, 5]);
        assert_eq!(e[&2], "A start.");
        assert_eq!(
            e[&3],
            "One line and its second, with `*#7220#`.\n\nTwo at once (#4, #3)"
        );
        assert_eq!(e[&4], "Two at once (#4, #3)");
        assert_eq!(entries(text, "0.4.2"), None);
        assert_eq!(entries(text, "0.4"), None);
    }

    fn commit(hash: &str, message: &str) -> Commit {
        Commit {
            hash: format!("{hash:0<40}"),
            parents: 1,
            message: message.to_owned(),
        }
    }

    #[test]
    fn the_issues_the_commits_name() {
        let ours = [
            commit("a1", "web: one\n\nIssue: #4\n"),
            commit("a2", "web: two, of a squash\n\n    Issue: #4\n    Issue: #7\n"),
            commit("a3", "web: another repository's\n\nIssue: owner/other#9\n"),
            commit("a4", "web: a mention (#8)\n"),
            commit(
                "a5",
                &format!("Revert \"web: one\"\n\nThis reverts commit {:0<40}.\n", "a1"),
            ),
            commit("a6", "web: three\n\nIssue: #5\n"),
            commit(
                "a7",
                &format!("Revert \"web: three\"\n\nThis reverts commit {:0<40}.\n", "a6"),
            ),
            commit(
                "a8",
                &format!("Reapply \"web: three\"\n\nThis reverts commit {:0<40}.\n", "a7"),
            ),
        ];
        let theirs = [
            commit("b1", "skins: one\n\nIssue: Owner/ngfxe#4\n"),
            commit("b2", "skins: two\n\nIssue: #3\n"),
        ];
        let w = Work::of(&ours, &theirs, "owner/ngfxe");
        let ids = |v: &[&str]| -> Vec<String> { v.iter().map(|h| format!("{h:0<10}")).collect() };
        assert_eq!(
            w.named,
            BTreeMap::from([(4, ids(&["a1", "a2", "b1"])), (5, ids(&["a6"])), (7, ids(&["a2"]))])
        );
        assert_eq!(w.bare, [(3, "b200000000".to_owned())]);
        assert_eq!(
            w.reverted,
            BTreeMap::from([(4, "a100000000".to_owned())]),
            "the third was put back"
        );
    }
}
