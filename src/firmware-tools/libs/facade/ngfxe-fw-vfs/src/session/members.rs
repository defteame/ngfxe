// SPDX-License-Identifier: MPL-2.0

//! Member resolution for a set format bound to one directory: the scopes, the glob, the members found and listed, their
//! names and bytes.

use super::*;

impl Resolver<'_> {
    fn dirs_for(&self, scope: MemberScope) -> Vec<usize> {
        match scope {
            MemberScope::SameDir => vec![self.dir],
            MemberScope::SiblingDirs => {
                let parent = self.ns.dir(self.dir).map_or(0, |d| d.parent);
                if self.dir == 0 {
                    return Vec::new();
                }
                self.ns
                    .dir(parent)
                    .map(|p| {
                        p.items
                            .iter()
                            .filter_map(|it| match *it {
                                Item::Dir(sd) if sd != self.dir => Some(sd),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            }
            MemberScope::ParentArchive => Vec::new(),
        }
    }

    fn member(&self, d: usize, item: usize) -> Option<MemberId> {
        let node = self.session.item_child(&self.ns, d, item, self.ctx).ok()?;
        let mut m = lock(&self.members);
        let idx = m.iter().position(|x| *x == node).unwrap_or_else(|| {
            m.push(node);
            m.len().saturating_sub(1)
        });
        Some(MemberId(idx as u32))
    }

    fn glob(pattern: &str, name: &str) -> bool {
        fn go(p: &[char], n: &[char]) -> bool {
            match (p.split_first(), n.split_first()) {
                (None, None) => true,
                (Some(('*', rest)), _) => go(rest, n) || n.split_first().is_some_and(|(_, nr)| go(p, nr)),
                (Some(('?', rest)), Some((_, nr))) => go(rest, nr),
                (Some((pc, rest)), Some((nc, nr))) => pc == nc && go(rest, nr),
                _ => false,
            }
        }
        let p: Vec<char> = pattern.to_lowercase().chars().collect();
        let n: Vec<char> = name.to_lowercase().chars().collect();
        go(&p, &n)
    }
}

impl MemberResolver for Resolver<'_> {
    fn find(&self, name: &str, scope: MemberScope) -> Option<MemberId> {
        let entries = self.ns.container.entries();
        for d in self.dirs_for(scope) {
            if let Some((i, _)) = find_leaf(self.ns.dir(d)?, entries, name) {
                return self.member(d, i);
            }
        }
        None
    }

    fn list(&self, pattern: &str, scope: MemberScope) -> Vec<MemberId> {
        let entries = self.ns.container.entries();
        let mut out = Vec::new();
        for d in self.dirs_for(scope) {
            let Some(dir) = self.ns.dir(d) else {
                continue;
            };
            let hits: Vec<usize> = dir
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match *it {
                    Item::Entry(e) if Resolver::glob(pattern, leaf_name(entries.get(e)).display()) => Some(i),
                    _ => None,
                })
                .collect();
            out.extend(hits.into_iter().filter_map(|i| self.member(d, i)));
        }
        out
    }

    fn name(&self, m: MemberId) -> Option<Name> {
        let node = *lock(&self.members).get(m.0 as usize)?;
        self.session.node(node).ok().map(|n| n.name.clone())
    }

    fn open(&self, m: MemberId, _ctx: &OpCtx<'_>) -> Result<Source, Error> {
        let node = *lock(&self.members)
            .get(m.0 as usize)
            .ok_or(Error::InvalidArg { what: "member id" })?;
        self.session.node(node)?.source.clone().ok_or(Error::InvalidArg {
            what: "a set member without bytes",
        })
    }
}
