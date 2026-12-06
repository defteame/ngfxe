// SPDX-License-Identifier: MPL-2.0

//! `[layers.users]`: a crate whose direct users are named (`check_users`) — every dependency on it, of any kind, from
//! a crate its row lists, and every listed crate with a dependency behind it.

use super::*;

/// Each `[layers.users]` row: its crate is a workspace crate, listed once, with why; every crate that names it as a
/// dependency of any kind is a listed user (a package's dev-dependency on itself is no edge); and every listed user is
/// a workspace crate, listed once, with why and a dependency on it (else it is stale).
pub(super) fn check_users(layers: &Layers, members: &BTreeMap<String, Member>, r: &mut Report) {
    let mut rows = BTreeSet::new();
    for u in &layers.users.rules {
        let c = &u.krate;
        let at = format!("[layers.users] `{c}`");
        if !rows.insert(c.as_str()) {
            r.fail(format!("{at}: listed twice"));
            continue;
        }
        if u.why.trim().is_empty() {
            r.fail(format!("{at}: say why its users are named"));
        }
        if !members.contains_key(c) {
            r.fail(format!("{at}: not a workspace crate"));
            continue;
        }
        let mut listed = BTreeSet::new();
        for x in &u.only_from {
            let user = &x.krate;
            let at = format!("{at}, user `{user}`");
            if !listed.insert(user.as_str()) {
                r.fail(format!("{at}: listed twice"));
                continue;
            }
            if x.why.trim().is_empty() {
                r.fail(format!("{at}: say why"));
            }
            if !members.contains_key(user) {
                r.fail(format!("{at}: not a workspace crate"));
            } else if user == c || !depends_on(members, user, c) {
                r.fail(format!(
                    "{at}: `{user}` does not depend on `{c}` in its manifest (a stale row: drop it)"
                ));
            }
        }
        for (a, m) in members {
            if a == c || listed.contains(a.as_str()) {
                continue;
            }
            let kinds: Vec<DepKind> = m.deps.iter().filter(|(d, _)| d == c).map(|(_, k)| *k).collect();
            if kinds.is_empty() {
                continue;
            }
            r.fail(format!(
                "{a} -> {c}{}: `{c}`'s direct users are named, and `{a}` is not one: list it in its [layers.users] \
                 row, with why, in the change that adds the dependency",
                kinds_of(&kinds)
            ));
        }
    }
}

/// How a crate depends on another, as a finding writes it: nothing for a normal dependency alone, else the kinds.
fn kinds_of(kinds: &[DepKind]) -> String {
    if kinds.iter().all(|k| *k == DepKind::Normal) {
        return String::new();
    }
    let mut words: Vec<&str> = kinds
        .iter()
        .map(|k| match k {
            DepKind::Normal => "normal",
            DepKind::Dev => "dev",
            DepKind::Build => "build",
        })
        .collect();
    words.sort_unstable();
    words.dedup();
    format!(" ({})", words.join(", "))
}
