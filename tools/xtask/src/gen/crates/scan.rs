// SPDX-License-Identifier: MPL-2.0

//! The workspace's crates as the map shows them: each read from the workspace as cargo reads it, the
//! policy and the working tree, with its dependencies kind by kind, its sizes and its main modules.

use super::*;

/// The workspace's crates with their sizes, from the workspace as cargo reads it ([`crate::util::workspace`]), the policy
/// and the working tree.
pub(super) fn crates(root: &Path, ws: &Workspace, pol: &Policy, paths: &[String]) -> Vec<Krate> {
    let mut out = Vec::new();
    for m in &ws.members {
        let (layer, class) = match pol.crates.get(&m.name).map(Vec::as_slice) {
            Some([l, c]) => (l.clone(), c.clone()),
            _ => (String::from("?"), String::from("?")),
        };
        // its normal dependencies inside the workspace, itself apart
        let named = |only_optional: bool| -> BTreeSet<String> {
            m.deps
                .iter()
                .filter(|d| d.path && d.kind == DepKind::Normal && d.name != m.name)
                .filter(|d| !only_optional || d.optional)
                .map(|d| d.name.clone())
                .collect()
        };
        // the ones another kind alone takes: its tests', its build script's
        let normal = named(false);
        let only = |kind: DepKind| -> BTreeSet<String> {
            m.deps
                .iter()
                .filter(|d| d.path && d.kind == kind && d.name != m.name && !normal.contains(&d.name))
                .map(|d| d.name.clone())
                .collect()
        };
        out.push(Krate {
            features: m.features.clone(),
            name: m.name.clone(),
            group: m.group.clone(),
            layer,
            class,
            description: m.description.clone(),
            dev: only(DepKind::Dev),
            build: only(DepKind::Build),
            deps: normal,
            optional: named(true),
            lines: 0,
            beside: 0,
            modules: Vec::new(),
            all_modules: BTreeSet::new(),
            dir: m.dir.clone(),
        });
    }
    let lines_of = |p: &String| {
        std::fs::read(root.join(p))
            .map(|b| b.iter().filter(|&&c| c == b'\n').count())
            .unwrap_or(0)
    };
    for k in &mut out {
        let src = format!("{}/src/", k.dir);
        k.beside = BESIDE
            .iter()
            .map(|d| format!("{}/{d}/", k.dir))
            .flat_map(|d| paths.iter().filter(move |p| p.starts_with(&d) && p.ends_with(".rs")))
            .map(lines_of)
            .sum();
        let mut by_module: BTreeMap<String, usize> = BTreeMap::new();
        for p in paths.iter().filter(|p| p.starts_with(&src) && p.ends_with(".rs")) {
            let n = lines_of(p);
            k.lines += n;
            let rest = &p[src.len()..];
            let module = rest
                .split('/')
                .next()
                .unwrap_or(rest)
                .trim_end_matches(".rs")
                .to_owned();
            if module != "lib" && module != "main" {
                *by_module.entry(module).or_default() += n;
            }
        }
        k.all_modules = by_module.keys().cloned().collect();
        if k.lines >= 4000 {
            let mut m: Vec<(String, usize)> = by_module.into_iter().filter(|(_, n)| *n * 10 >= k.lines).collect();
            m.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            m.truncate(6);
            k.modules = m;
        }
    }
    out.sort_by(|a, b| (a.group.is_empty(), &a.group, &a.name).cmp(&(b.group.is_empty(), &b.group, &b.name)));
    out
}
