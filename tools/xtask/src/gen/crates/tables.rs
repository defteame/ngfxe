// SPDX-License-Identifier: MPL-2.0

//! The tables of the described folders, held to the tree, and of every crate by group, with its sizes as
//! recorded while they hold and its dependencies both ways, of every kind.

use super::*;

/// A described folder's table from its texts, after holding them to the tree.
pub(super) fn block_folder(paths: &[String], folder: &Folder<'_>, repos: &Repos, r: &mut Report) -> String {
    let real = children(paths, folder.dir);
    let described: BTreeSet<String> = folder.entries.iter().map(|(n, _)| (*n).to_owned()).collect();
    let (at, table) = (folder.at(), folder.table());
    for n in real.difference(&described) {
        r.fail(format!(
            "{at}: `{n}` has no description (add it to {table} in {DATA}, then `cargo xtask gen crates`)"
        ));
    }
    for n in described.difference(&real) {
        r.fail(format!(
            "{at}: `{n}` is described in {DATA} ({table}) but not in the tree"
        ));
    }
    let mut s = String::from("| Entry | What it is |\n|---|---|\n");
    for (n, what) in &folder.entries {
        let link = if folder.dir.is_empty() {
            (*n).to_owned()
        } else {
            format!("{}/{n}", folder.dir)
        };
        // a submodule's entry: its own repository's address (GitHub serves its files from there)
        let path = link.trim_end_matches('/');
        let target = match repos.of_path(path) {
            Some(repo) if !repo.at.is_empty() => repos.url_of(path, link.ends_with('/')).unwrap_or_default(),
            _ => format!("../../{link}"),
        };
        writeln!(s, "| [`{n}`]({target}) | {} |", cell(&layout::fill(what))).ok();
    }
    s
}

/// One direction of a crate's dependency cell: the normal ones (an optional one marked), then the ones tests alone
/// take and a build script's — `a, b (opt.); (dev) c; (build) d`; a dash for none of any kind.
pub(super) fn dependencies(
    normal: &BTreeSet<String>,
    optional: &BTreeSet<String>,
    dev: &BTreeSet<String>,
    build: &BTreeSet<String>,
) -> String {
    let names = |set: &BTreeSet<String>| set.iter().map(|d| short(d)).collect::<Vec<_>>().join(", ");
    let mut parts = Vec::new();
    if !normal.is_empty() {
        let list: Vec<String> = normal
            .iter()
            .map(|d| {
                let opt = if optional.contains(d) { " (opt.)" } else { "" };
                format!("{}{opt}", short(d))
            })
            .collect();
        parts.push(list.join(", "));
    }
    if !dev.is_empty() {
        parts.push(format!("(dev) {}", names(dev)));
    }
    if !build.is_empty() {
        parts.push(format!("(build) {}", names(build)));
    }
    if parts.is_empty() {
        String::from("—")
    } else {
        parts.join("; ")
    }
}

/// Every crate by group, each group under its text; the sizes as recorded (`was`) while they hold.
pub(super) fn block_crates(
    ks: &[Krate],
    texts: &BTreeMap<String, String>,
    was: &BTreeMap<String, Recorded>,
    fresh: bool,
    r: &mut Report,
) -> String {
    let mut s = String::new();
    let groups: BTreeSet<&str> = ks.iter().map(|k| k.group.as_str()).filter(|g| !g.is_empty()).collect();
    let described: BTreeSet<&str> = texts.keys().map(String::as_str).collect();
    for g in groups.difference(&described) {
        r.fail(format!(
            "`{g}/` has no description (add it to [groups] in {DATA}, then `cargo xtask gen crates`)"
        ));
    }
    for g in described.difference(&groups) {
        r.fail(format!("`{g}/` is described in {DATA} ([groups]) but holds no crate"));
    }
    let table = |s: &mut String, members: &[&Krate]| {
        s.push_str("| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |\n");
        s.push_str("|---|---|---|---|---|---|\n");
        for k in members {
            let (lines, modules) = match was.get(&k.name) {
                Some((l, m, n)) if !fresh && lines_still(*n, k) && names_only(m, &k.all_modules) => {
                    (l.clone(), m.clone())
                }
                _ => (
                    lines_cell(k.lines, k.beside),
                    if k.modules.is_empty() {
                        String::from("—")
                    } else {
                        k.modules
                            .iter()
                            .map(|(m, n)| format!("`{m}` {}", size(*n)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                ),
            };
            writeln!(
                s,
                "| [`{}`](../../{}/) | `{}` · {} | {lines} | {} | {} | {modules} |",
                k.name,
                k.dir,
                k.layer,
                k.class,
                cell(&k.description),
                dependencies(&k.deps, &k.optional, &k.dev, &k.build)
            )
            .ok();
        }
    };
    for (g, what) in texts {
        let members: Vec<&Krate> = ks.iter().filter(|k| k.group == *g).collect();
        if members.is_empty() {
            continue;
        }
        let what = layout::fill(what);
        let layers: BTreeSet<&str> = members.iter().map(|k| k.layer.as_str()).collect();
        let layers: Vec<String> = layers.iter().map(|l| format!("`{l}`")).collect();
        writeln!(
            s,
            "### `{g}/` — {} crate{}, layer{} {}\n\n{what}\n",
            members.len(),
            if members.len() == 1 { "" } else { "s" },
            if layers.len() == 1 { "" } else { "s" },
            layers.join(", ")
        )
        .ok();
        table(&mut s, &members);
        s.push('\n');
    }
    let outside: Vec<&Krate> = ks.iter().filter(|k| k.group.is_empty()).collect();
    if !outside.is_empty() {
        s.push_str("### Apart: the trials and xtask\n\n");
        table(&mut s, &outside);
        s.push('\n');
    }
    s.trim_end().to_owned() + "\n"
}
