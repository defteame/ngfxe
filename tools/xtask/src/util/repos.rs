// SPDX-License-Identifier: MPL-2.0

//! The three repositories -- ngfxe and its two required submodules, each published on its own: their public
//! addresses (the workspace's `repository` in `Cargo.toml`, each submodule's `url` in `.gitmodules`) and where each
//! one's files are in the tree. `check-docs` holds links to them; `gen crates` writes their pages' addresses. The
//! one reader of `.gitmodules`, with the submodules a checkout needs ([`REQUIRED_SUBMODULES`]) beside it.

use std::path::Path;

/// The product catalog's pictures, in the assets: each display copy at its record's `file` below it.
pub(crate) const CATALOG_PICTURES: &str = "modules/ngfxe-assets/product-catalog";

/// A repository: its public address and where its files are in the tree (`""`: ngfxe's root).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repo {
    pub(crate) url: String,
    pub(crate) at: String,
}

/// The three repositories: ngfxe's first, then each submodule.
#[derive(Clone, Debug, Default)]
pub(crate) struct Repos {
    pub(crate) all: Vec<Repo>,
}

impl Repos {
    /// The repositories of the tree at `root`: the workspace's address, and each `.gitmodules` entry's path and url.
    pub(crate) fn of(root: &Path) -> Repos {
        let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
        let gitmodules = std::fs::read_to_string(root.join(".gitmodules")).unwrap_or_default();
        Repos::from_texts(&cargo, &gitmodules)
    }

    /// [`Repos::of`] from the two files' texts.
    pub(crate) fn from_texts(cargo: &str, gitmodules: &str) -> Repos {
        let value = |line: &str, key: &str| -> Option<String> {
            let rest = line.trim().strip_prefix(key)?.trim_start().strip_prefix('=')?;
            Some(
                rest.trim()
                    .trim_matches('"')
                    .trim_end_matches(".git")
                    .trim_end_matches('/')
                    .to_owned(),
            )
        };
        let mut all = Vec::new();
        if let Some(url) = cargo.lines().find_map(|l| value(l, "repository")) {
            all.push(Repo { url, at: String::new() });
        }
        let mut path: Option<String> = None;
        for line in gitmodules.lines() {
            if line.trim_start().starts_with('[') {
                path = None;
            } else if let Some(p) = value(line, "path") {
                path = Some(p);
            } else if let (Some(url), Some(p)) = (value(line, "url"), path.as_ref()) {
                all.push(Repo { url, at: p.clone() });
            }
        }
        Repos { all }
    }

    /// The repository a path of the tree belongs to: the submodule that holds it, else ngfxe.
    pub(crate) fn of_path(&self, path: &str) -> Option<&Repo> {
        self.all
            .iter()
            .filter(|r| !r.at.is_empty())
            .find(|r| path == r.at || path.starts_with(&format!("{}/", r.at)))
            .or_else(|| self.all.iter().find(|r| r.at.is_empty()))
    }

    /// The public address of a path of the tree (a folder's `tree/`, a file's `blob/`).
    pub(crate) fn url_of(&self, path: &str, folder: bool) -> Option<String> {
        let repo = self.of_path(path)?;
        let rest = if repo.at.is_empty() {
            path
        } else {
            path.strip_prefix(&repo.at)?.trim_start_matches('/')
        };
        let kind = if folder { "tree" } else { "blob" };
        Some(if rest.is_empty() {
            repo.url.clone()
        } else {
            format!("{}/{kind}/main/{rest}", repo.url)
        })
    }

    /// The path of the tree a public address names (its fragment and query off), when it is one of the three
    /// repositories' `blob/main/` or `tree/main/` pages; with the fragment.
    pub(crate) fn local_of(&self, url: &str) -> Option<(String, Option<String>)> {
        let (url, fragment) = match url.split_once('#') {
            Some((u, f)) => (u, Some(f.to_owned())),
            None => (url, None),
        };
        let url = url.split('?').next().unwrap_or_default();
        for repo in &self.all {
            let Some(rest) = url.strip_prefix(&repo.url) else {
                continue;
            };
            let Some(rest) = rest
                .strip_prefix("/blob/main/")
                .or_else(|| rest.strip_prefix("/tree/main/"))
            else {
                continue;
            };
            let rest = rest.trim_end_matches('/');
            let path = if repo.at.is_empty() {
                rest.to_owned()
            } else {
                format!("{}/{rest}", repo.at)
            };
            return Some((path, fragment));
        }
        None
    }
}

/// The submodules ngfxe needs to build and to check (`.gitmodules` lists each), by path, with a file that is there when
/// one is checked out and what it holds.
pub(crate) const REQUIRED_SUBMODULES: [(&str, &str, &str); 1] = [(
    "modules/ngfxe-assets",
    "skins",
    "ngfxe-assets: the skins, the built-in sounds, the device content",
)];

/// A checkout that lacks a required submodule, said in words (`None`: every one is there).
pub(crate) fn missing_submodules(root: &Path) -> Option<String> {
    let missing: Vec<String> = REQUIRED_SUBMODULES
        .iter()
        .filter(|(at, probe, _)| !root.join(at).join(probe).exists())
        .map(|(at, _, what)| format!("`{at}` ({what})"))
        .collect();
    (!missing.is_empty()).then(|| {
        format!(
            "this checkout lacks {}: ngfxe builds and checks only with its submodules -- run `git submodule update \
             --init` (or clone with `--recurse-submodules`)",
            missing.join(" and ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{REQUIRED_SUBMODULES, Repos};

    /// The submodules ngfxe requires are the ones `.gitmodules` lists, read by the one reader of it.
    #[test]
    fn the_required_submodules_are_the_gitmodules() {
        let repos = Repos::of(&crate::util::tree::repo_root());
        let listed: Vec<&str> = repos
            .all
            .iter()
            .map(|r| r.at.as_str())
            .filter(|at| !at.is_empty())
            .collect();
        let required: Vec<&str> = REQUIRED_SUBMODULES.iter().map(|(at, _, _)| *at).collect();
        assert_eq!(listed, required);
    }
}
