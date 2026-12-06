// SPDX-License-Identifier: MPL-2.0

//! Where the records are read from, view by view: its files, whether it is what git stores, its era
//! of the catalog's pictures (a commit's own `.gitattributes`), the rules' file (always the
//! checkout's) and the originals it may hold (`photo-original`).

use super::*;

impl View<'_> {
    /// Whether the view is what git stores (an LFS file is its pointer) rather than a checkout.
    pub(super) fn stored(&self) -> bool {
        match self {
            View::Index(_) | View::Commit(..) | View::History(..) => true,
            View::Worktree(_) => false,
            View::Memory(_, stored) => *stored,
        }
    }

    /// Whether the view is of the Git LFS era of the catalog's pictures: a commit whose
    /// `.gitattributes` stores them with Git LFS ([`catalog_in_lfs`]). The checkout and the index are today's tree,
    /// held to today's rules whatever their `.gitattributes` says.
    pub(super) fn lfs_era(&self) -> Result<bool> {
        let attributes = match self {
            View::Worktree(_) | View::Index(_) => return Ok(false),
            View::Commit(root, c) => cat_file_batch(root, &[format!("{c}:{GITATTRIBUTES}")])?
                .into_iter()
                .next()
                .flatten(),
            View::Memory(m, _) | View::History(m, _) => m.get(GITATTRIBUTES).cloned(),
        };
        Ok(attributes.is_some_and(|a| catalog_in_lfs(&String::from_utf8_lossy(&a))))
    }

    /// The rules' file (`None`: not there): **the checkout's**, whatever is being judged — the tree
    /// whose `[derived]` names them.
    pub(super) fn rules(&self) -> Option<Vec<u8>> {
        match self {
            View::Worktree(root) | View::Index(root) | View::Commit(root, _) => {
                std::fs::read(root.join(RULES_PAGE)).ok()
            }
            View::Memory(m, _) | View::History(_, m) => m.get(RULES_PAGE).cloned(),
        }
    }

    /// The catalog's originals the view may hold (`photo-original`): the objects of those committed before the rule of
    /// the originals — the tree of `until` — or `None` for a commit at or before `until`, judged by the rules of its
    /// day. In memory (the self-test), the tree of `until` is the map's files named `<until>:<path>`, as git names a
    /// commit's file.
    pub(super) fn committed_originals(&self, until: &str) -> Result<Option<BTreeSet<String>>> {
        match self {
            View::Worktree(root) | View::Index(root) => photos::committed_originals(root, until).map(Some),
            View::Commit(root, c) => {
                // `until` unknown to git reads as "not before", and the listing below says why it fails
                let before = crate::util::process::runs(
                    std::process::Command::new("git")
                        .args(["merge-base", "--is-ancestor", c, until])
                        .current_dir(root),
                );
                if before {
                    return Ok(None);
                }
                photos::committed_originals(root, until).map(Some)
            }
            View::Memory(m, _) => {
                let prefix = format!("{until}:");
                Ok(Some(
                    m.iter()
                        .filter(|(p, _)| p.starts_with(&prefix))
                        .map(|(_, d)| object_of(d))
                        .collect(),
                ))
            }
            View::History(..) => Ok(None),
        }
    }

    /// The files at `paths` (`None`: not there).
    pub(super) fn read(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>> {
        match self {
            View::Worktree(root) => Ok(paths.iter().map(|p| std::fs::read(root.join(p)).ok()).collect()),
            View::Memory(m, _) | View::History(m, _) => Ok(paths.iter().map(|p| m.get(p).cloned()).collect()),
            View::Index(root) => cat_file_batch(root, &paths.iter().map(|p| format!(":{p}")).collect::<Vec<_>>()),
            View::Commit(root, c) => {
                cat_file_batch(root, &paths.iter().map(|p| format!("{c}:{p}")).collect::<Vec<_>>())
            }
        }
    }
}
