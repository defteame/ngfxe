// SPDX-License-Identifier: MPL-2.0

//! `affected --base REV [--head REV] [--only NAME] [--outputs]`: **which deployables a change touches** (the gateway,
//! the app, the site, the desktop programs), each one's inputs computed from the dependency graphs:
//!
//! - **its crates**: the packages it builds (`cargo metadata`'s resolve from them, normal and build dependencies; a
//!   test's never), the workspace members among them by their folders, the others by their name and version — a
//!   change of `Cargo.lock` touches a deployable when a package it builds moved;
//! - **its npm packages**: the workspace members it builds and the members they depend on, by their folders; any
//!   change of the npm lock or the workspace's manifest touches every deployable built with npm;
//! - **its own files**: what builds, deploys or configures it beyond the graphs ([`DEPLOYABLES`]' paths: its chart,
//!   environment files, Worker, the toolchain, the submodules it reads, the xtask commands that make it).
//!
//! A change touches a deployable when one of its files changed between the two revisions (`git diff`). With `--base
//! none` (a first release or build) every deployable is touched. The dev workflow compares with what each deployable
//! last deployed; a release with the release before it, rebuilding what is touched and relabelling the rest. A
//! deployable whose source is not in the tree is never touched. `--only NAME` asks of that deployable alone (each of
//! dev's compares with its own base). `--outputs` prints `name=true|false` lines for a workflow, and the words on
//! stderr for its log.
//!
//! `check-scopes` holds every one of those paths to the tree ([`scopes`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::util::args::{has, value};
use crate::util::process::run_capture;
use crate::util::workspace::{DepKind, Resolved, lock_entries};

const USAGE: &str = "usage: cargo xtask affected --base REV|none [--head REV] [--only NAME] [--outputs]";

/// A deployable and what it is built from beyond its graphs.
pub(crate) struct Deployable {
    pub(crate) name: &'static str,
    /// The crates it builds, computed (the web modules' table, the desktop programs').
    crates: fn() -> Vec<&'static str>,
    /// The npm workspace members it builds, by folder.
    npm: &'static [&'static str],
    /// Its own files: a folder (ending `/`) or a file.
    paths: &'static [&'static str],
    /// The folder whose presence says its source is in the tree (`None`: always).
    present: Option<&'static str>,
}

/// What the Rust builds share.
const RUST: [&str; 3] = ["Cargo.toml", "rust-toolchain.toml", ".cargo/"];

/// The gateway's crate.
fn gateway_crates() -> Vec<&'static str> {
    vec!["ngfxe-gateway"]
}

/// No crate: a deployable built with npm alone.
fn no_crates() -> Vec<&'static str> {
    Vec::new()
}

/// The deployables. The toolchain's files ([`RUST`]) are every Rust build's input, added by [`inputs`].
pub(crate) const DEPLOYABLES: [Deployable; 4] = [
    Deployable {
        name: "gateway",
        crates: gateway_crates,
        npm: &[],
        paths: &[
            "deploy/charts/ngfxe-gateway/",
            "tools/xtask/src/ship/gateway.rs",
            "tools/xtask/src/ship/deploy.rs",
            "tools/xtask/src/ship/deploy/",
            "tools/xtask/src/ship/notices.rs",
            "data/licences/",
        ],
        present: None,
    },
    Deployable {
        name: "app",
        crates: crate::ship::web::module_packages,
        npm: &[
            "src/emulator/apps/ngfxe-app-ui",
            "src/firmware-tools/apps/ngfxe-fw-studio-ui",
        ],
        paths: &[
            "deploy/env/",
            "deploy/images/listings.toml",
            "deploy/workers/package.json",
            "deploy/workers/package-lock.json",
            "deploy/workers/app/",
            "modules/ngfxe-assets",
            "tools/xtask/src/ship/web.rs",
            "tools/xtask/src/ship/web/",
            "tools/xtask/src/ship/app.rs",
            "tools/xtask/src/checks/skins.rs",
            "tools/xtask/src/checks/sounds.rs",
            "tools/xtask/src/ship/npm.rs",
            "tools/xtask/src/ship/notices.rs",
            "data/licences/",
            "tools/xtask/src/checks/host_paths.rs",
        ],
        present: None,
    },
    Deployable {
        name: "site",
        crates: no_crates,
        npm: &["src/site/apps/ngfxe-site"],
        paths: &[
            "deploy/env/",
            "deploy/workers/package.json",
            "deploy/workers/package-lock.json",
            "deploy/workers/site/",
            // the app's mark, the page's icons (its build copies them beside the page)
            "src/emulator/apps/ngfxe-app-ui/public/favicon.svg",
            "src/emulator/apps/ngfxe-app-ui/public/apple-touch-icon.png",
            // ngfxe's schemas, served at their `$id`s (its build copies them under schemas/)
            "schemas/ngfxe.assets.attribution-1.schema.json",
            "schemas/ngfxe.device-content.app-1.schema.json",
            "schemas/ngfxe.device-content.cover-1.schema.json",
            "schemas/ngfxe.files.entry-1.schema.json",
            "schemas/ngfxe.registry-1.schema.json",
            "schemas/ngfxe.skin-5.schema.json",
            "schemas/ngfxe.skins.fit-list-1.schema.json",
            "schemas/ngfxe.sounds-1.schema.json",
            "schemas/ngfxe.test-media-1.schema.json",
        ],
        present: Some("src/site/apps/ngfxe-site"),
    },
    Deployable {
        name: "desktop",
        crates: crate::ship::desktop::packages,
        npm: &[
            "src/emulator/apps/ngfxe-app-ui",
            "src/firmware-tools/apps/ngfxe-fw-studio-ui",
        ],
        paths: &[
            ".github/actions/desktop-programs/",
            "modules/ngfxe-assets",
            "tools/xtask/src/ship/desktop.rs",
            "tools/xtask/src/ship/web.rs",
            "tools/xtask/src/ship/web/",
            "tools/xtask/src/ship/counts.rs",
            "tools/xtask/src/ship/counts/",
            "data/counts/",
            "tools/xtask/src/checks/skins.rs",
            "tools/xtask/src/checks/sounds.rs",
            "tools/xtask/src/ship/npm.rs",
            "tools/xtask/src/ship/notices.rs",
            "data/licences/",
            "tools/xtask/src/checks/host_paths.rs",
        ],
        present: None,
    },
];

/// Every deployable's own files and what the Rust builds share, as `check-scopes` holds them to the tree: (pattern,
/// whether it is a glob) — a folder's files, a required submodule's (its gitlink, or its checkout's files), a file.
pub(crate) fn scopes() -> Vec<(String, bool)> {
    let submodules: Vec<&str> = crate::util::repos::REQUIRED_SUBMODULES
        .iter()
        .map(|(p, _, _)| *p)
        .collect();
    let all: BTreeSet<(String, bool)> = DEPLOYABLES
        .iter()
        .flat_map(|d| d.paths.iter())
        .chain(&RUST)
        .map(|p| {
            if p.ends_with('/') {
                (format!("{p}**"), true)
            } else if submodules.contains(p) {
                (format!("{p}/**"), true)
            } else {
                ((*p).to_owned(), false)
            }
        })
        .collect();
    all.into_iter().collect()
}

/// Third-party crates, by name and version.
pub(crate) type Crates = BTreeSet<(String, String)>;

/// A deployable's inputs, computed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Inputs {
    /// Folders and files: a change inside one touches it.
    pub(crate) paths: BTreeSet<String>,
    /// Third-party crates by name and version.
    pub(crate) crates: Crates,
    /// Built with npm: the lock and the workspace's manifest touch it.
    pub(crate) npm: bool,
}

/// The crates `roots` build: the members' folders and the others by name and version (normal and build edges).
pub(crate) fn cargo_closure(g: &Resolved, roots: &[&str]) -> Result<(BTreeSet<String>, Crates)> {
    let (mut dirs, mut third) = (BTreeSet::new(), BTreeSet::new());
    for p in g.closure(roots, DepKind::built)? {
        if p.member {
            dirs.insert(format!("{}/", p.dir));
        } else {
            third.insert((p.name.clone(), p.version.clone()));
        }
    }
    Ok((dirs, third))
}

/// The npm members `roots` (folders) build, with the members they depend on, by folder.
pub(crate) fn npm_closure(members: &BTreeMap<String, (String, Vec<String>)>, roots: &[&str]) -> BTreeSet<String> {
    let by_name: BTreeMap<&str, &str> = members.iter().map(|(d, (n, _))| (n.as_str(), d.as_str())).collect();
    let mut queue: VecDeque<String> = roots.iter().map(|r| (*r).to_owned()).collect();
    let mut seen = BTreeSet::new();
    while let Some(dir) = queue.pop_front() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        if let Some((_, deps)) = members.get(&dir) {
            for d in deps {
                if let Some(other) = by_name.get(d.as_str()) {
                    queue.push_back((*other).to_owned());
                }
            }
        }
    }
    seen.into_iter().map(|d| format!("{d}/")).collect()
}

/// A deployable's inputs, from the two graphs.
pub(crate) fn inputs(d: &Deployable, g: &Resolved, npm: &BTreeMap<String, (String, Vec<String>)>) -> Result<Inputs> {
    let roots = (d.crates)();
    let (dirs, crates) = cargo_closure(g, &roots)?;
    let mut paths: BTreeSet<String> = d.paths.iter().map(|p| (*p).to_owned()).collect();
    paths.extend(dirs);
    if !d.npm.is_empty() {
        paths.extend(npm_closure(npm, d.npm));
    }
    if !roots.is_empty() {
        paths.extend(RUST.iter().map(|p| (*p).to_owned()));
    }
    Ok(Inputs {
        paths,
        crates,
        npm: !d.npm.is_empty(),
    })
}

/// A `Cargo.lock`'s packages, by name and version.
pub(crate) fn lock_packages(text: &str) -> Result<Crates> {
    let mut out = BTreeSet::new();
    for (name, entries) in lock_entries(text)? {
        out.extend(entries.into_iter().map(|(version, _, _)| (name.clone(), version)));
    }
    Ok(out)
}

/// What touched a deployable, if anything: the first file or package that did.
pub(crate) fn touched(i: &Inputs, changed: &[String], lock: Option<(&Crates, &Crates)>) -> Option<String> {
    for f in changed {
        if i.paths.iter().any(|p| {
            if p.ends_with('/') {
                f.starts_with(p.as_str())
            } else {
                f == p
            }
        }) {
            return Some(f.clone());
        }
        if i.npm && matches!(f.as_str(), "package.json" | "package-lock.json") {
            return Some(f.clone());
        }
    }
    if let Some((before, after)) = lock {
        let moved: BTreeSet<_> = after.symmetric_difference(before).collect();
        if let Some((n, v)) = i.crates.iter().find(|c| moved.contains(c)) {
            return Some(format!("Cargo.lock: {n} {v}"));
        }
    }
    None
}

/// `cargo xtask affected …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    let base = value(args, "--base").context(USAGE)?.to_owned();
    let head = value(args, "--head").unwrap_or("HEAD").to_owned();
    let outputs = has(args, "--outputs");
    for a in args.iter().filter(|a| a.starts_with("--")) {
        if !["--base", "--head", "--only", "--outputs"].contains(&a.as_str()) {
            bail!("affected: unknown option {a}\n{USAGE}");
        }
    }
    let only = value(args, "--only").map(str::to_owned);
    if only.is_none() && has(args, "--only") {
        bail!("affected: --only names a deployable ({USAGE})");
    }
    if let Some(o) = &only
        && !DEPLOYABLES.iter().any(|d| d.name == o)
    {
        bail!("affected: no deployable `{o}` ({USAGE})");
    }
    let g = crate::util::workspace::resolved(root)?;
    let npm = crate::ship::npm::members(root)?;
    let (changed, lock) = if base == "none" {
        (None, None)
    } else {
        let names = run_capture(root, "git", &["diff", "--name-only", &format!("{base}..{head}")])?;
        let changed: Vec<String> = names.lines().map(str::to_owned).collect();
        let lock = if changed.iter().any(|f| f == "Cargo.lock") {
            let before = run_capture(root, "git", &["show", &format!("{base}:Cargo.lock")])?;
            let after = run_capture(root, "git", &["show", &format!("{head}:Cargo.lock")])?;
            Some((lock_packages(&before)?, lock_packages(&after)?))
        } else {
            None
        };
        (Some(changed), lock)
    };
    for d in DEPLOYABLES
        .iter()
        .filter(|d| only.as_deref().is_none_or(|o| o == d.name))
    {
        let present = d.present.is_none_or(|p| root.join(p).join("package.json").is_file());
        let why = if !present {
            None
        } else if let Some(changed) = &changed {
            let i = inputs(d, &g, &npm)?;
            touched(&i, changed, lock.as_ref().map(|(a, b)| (a, b)))
        } else {
            Some("nothing to compare with".to_owned())
        };
        let words = match (present, &why) {
            (false, _) => format!("affected: {}: no source in the tree", d.name),
            (true, Some(w)) => format!("affected: {}: touched ({w})", d.name),
            (true, None) => format!("affected: {}: unchanged", d.name),
        };
        if outputs {
            println!("{}={}", d.name, why.is_some());
            eprintln!("{words}");
        } else {
            println!("{words}");
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::workspace::Package;

    fn pkg(id: &str, name: &str, member: bool, dir: &str) -> Package {
        Package {
            id: id.to_owned(),
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            member,
            manifest: std::path::PathBuf::new(),
            dir: dir.to_owned(),
            source: None,
            license: None,
            license_file: None,
            repository: None,
            lib: None,
        }
    }

    /// gw → lib (normal) → serde (normal); gw → testkit (dev); app → ui (normal); a crate apart.
    fn graph() -> Resolved {
        let mut g = Resolved {
            packages: vec![
                pkg("gw", "ngfxe-gateway", true, "src/hosting/apps/ngfxe-gateway"),
                pkg("lib", "ngfxe-host", true, "src/shared/libs/host/ngfxe-host"),
                pkg("tk", "ngfxe-testkit", true, "tools/testkits/ngfxe-testkit"),
                pkg("apart", "ngfxe-cpu-arm", true, "src/emulator/libs/cpu/ngfxe-cpu-arm"),
                pkg("serde", "serde", false, ""),
            ],
            ..Resolved::default()
        };
        g.edges.insert(
            "gw".to_owned(),
            vec![
                ("lib".to_owned(), vec![DepKind::Normal]),
                ("tk".to_owned(), vec![DepKind::Dev]),
            ],
        );
        g.edges
            .insert("lib".to_owned(), vec![("serde".to_owned(), vec![DepKind::Build])]);
        g
    }

    #[test]
    fn a_deployables_crates_are_what_it_builds_never_its_tests() {
        let (dirs, third) = cargo_closure(&graph(), &["ngfxe-gateway"]).unwrap();
        assert_eq!(
            dirs.into_iter().collect::<Vec<_>>(),
            ["src/hosting/apps/ngfxe-gateway/", "src/shared/libs/host/ngfxe-host/"]
        );
        assert_eq!(
            third.into_iter().collect::<Vec<_>>(),
            [("serde".to_owned(), "1.0.0".to_owned())]
        );
        assert!(cargo_closure(&graph(), &["no-such"]).is_err());
    }

    #[test]
    fn an_npm_member_brings_the_members_it_depends_on() {
        let mut m = BTreeMap::new();
        m.insert(
            "a/app".to_owned(),
            ("@x/app".to_owned(), vec!["@x/kit".to_owned(), "react".to_owned()]),
        );
        m.insert("a/kit".to_owned(), ("@x/kit".to_owned(), vec![]));
        m.insert("a/other".to_owned(), ("@x/other".to_owned(), vec![]));
        assert_eq!(
            npm_closure(&m, &["a/app"]).into_iter().collect::<Vec<_>>(),
            ["a/app/", "a/kit/"]
        );
    }

    #[test]
    fn a_change_touches_a_deployable_through_its_files_its_crates_or_its_lock() {
        let (dirs, crates) = cargo_closure(&graph(), &["ngfxe-gateway"]).unwrap();
        let mut paths: BTreeSet<String> = dirs;
        paths.insert("deploy/charts/ngfxe-gateway/".to_owned());
        paths.insert("Cargo.toml".to_owned());
        let i = Inputs {
            paths,
            crates,
            npm: false,
        };
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            touched(&i, &s(&["src/shared/libs/host/ngfxe-host/src/lib.rs"]), None).as_deref(),
            Some("src/shared/libs/host/ngfxe-host/src/lib.rs")
        );
        assert!(touched(&i, &s(&["deploy/charts/ngfxe-gateway/values.yaml"]), None).is_some());
        assert!(touched(&i, &s(&["Cargo.toml"]), None).is_some());
        assert!(
            touched(&i, &s(&["Cargo.tomlx", "deploy/charts/other/x"]), None).is_none(),
            "a file is matched whole"
        );
        assert!(
            touched(&i, &s(&["tools/testkits/ngfxe-testkit/src/lib.rs"]), None).is_none(),
            "a test's crate"
        );
        assert!(touched(&i, &s(&["src/emulator/libs/cpu/ngfxe-cpu-arm/src/lib.rs"]), None).is_none());
        assert!(
            touched(&i, &s(&["package-lock.json"]), None).is_none(),
            "not built with npm"
        );
        let before = lock_packages(
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"zip\"\nversion = \"2.0.0\"\n",
        )
        .unwrap();
        let after = lock_packages(
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"zip\"\nversion = \"2.1.0\"\n",
        )
        .unwrap();
        assert!(
            touched(&i, &s(&["Cargo.lock"]), Some((&before, &after))).is_none(),
            "a crate it does not build moved"
        );
        let moved = lock_packages("[[package]]\nname = \"serde\"\nversion = \"1.0.1\"\n").unwrap();
        let i2 = Inputs {
            crates: [("serde".to_owned(), "1.0.1".to_owned())].into(),
            ..Inputs::default()
        };
        assert_eq!(
            touched(&i2, &s(&["Cargo.lock"]), Some((&before, &moved))).as_deref(),
            Some("Cargo.lock: serde 1.0.1")
        );
        let npm = Inputs {
            npm: true,
            ..Inputs::default()
        };
        assert!(touched(&npm, &s(&["package-lock.json"]), None).is_some());
    }

    #[test]
    fn a_deployables_own_files_are_held_as_files_folders_or_submodules() {
        let s = scopes();
        assert!(
            s.contains(&("deploy/charts/ngfxe-gateway/**".to_owned(), true)),
            "a folder: its files"
        );
        assert!(
            s.contains(&("modules/ngfxe-assets/**".to_owned(), true)),
            "a submodule: its gitlink or its files"
        );
        assert!(s.contains(&("deploy/images/listings.toml".to_owned(), false)), "a file");
        assert!(
            s.contains(&(".cargo/**".to_owned(), true)),
            "what the Rust builds share"
        );
        assert_eq!(s.iter().filter(|(p, _)| p == "Cargo.toml").count(), 1, "each once");
    }

    /// What a change deploys, on this workspace's graphs: the deployables each file touches. The xtask code that writes
    /// what they ship is theirs too: the notices beside every page, in the desktop programs and in the gateway's image,
    /// and the remap of the build machine's paths in the web modules and the desktop programs.
    #[test]
    fn a_change_deploys_what_ships_it() {
        let root = crate::util::tree::repo_root();
        let g = crate::util::workspace::resolved(&root).unwrap();
        let npm = crate::ship::npm::members(&root).unwrap();
        let all: Vec<(&str, Inputs)> = DEPLOYABLES
            .iter()
            .map(|d| (d.name, inputs(d, &g, &npm).unwrap()))
            .collect();
        for (file, want) in [
            ("tools/xtask/src/ship/notices.rs", &["gateway", "app", "desktop"][..]),
            ("data/licences/mit-body.txt", &["gateway", "app", "desktop"]),
            ("tools/xtask/src/checks/host_paths.rs", &["app", "desktop"]),
            ("tools/xtask/src/ship/web.rs", &["app", "desktop"]),
            ("tools/xtask/src/ship/web/modules.rs", &["app", "desktop"]),
            ("tools/xtask/src/ship/gateway.rs", &["gateway"]),
            ("tools/xtask/src/gate/scopes.rs", &[]),
            ("src/hosting/apps/ngfxe-gateway/src/config.rs", &["gateway"]),
            ("src/emulator/apps/ngfxe-app-ui/src/main.tsx", &["app", "desktop"]),
            ("deploy/workers/site/_headers", &["site"]),
            ("schemas/ngfxe.skin-5.schema.json", &["site"]),
            ("schemas/examples/registry.json", &[]),
            ("deploy/env/dev.json", &["app", "site"]),
            ("Cargo.toml", &["gateway", "app", "desktop"]),
            ("package-lock.json", &["app", "site", "desktop"]),
            ("docs/README.md", &[]),
        ] {
            let got: Vec<&str> = all
                .iter()
                .filter(|(_, i)| touched(i, &[file.to_owned()], None).is_some())
                .map(|(n, _)| *n)
                .collect();
            assert_eq!(got, want, "{file}");
        }
    }

    #[test]
    fn the_workspace_holds_every_deployables_crates_and_packages() {
        let root = crate::util::tree::repo_root();
        let g = crate::util::workspace::resolved(&root).unwrap();
        let npm = crate::ship::npm::members(&root).unwrap();
        for d in &DEPLOYABLES {
            let i = inputs(d, &g, &npm).unwrap();
            for p in d.npm {
                let present = d.present.is_none_or(|f| root.join(f).join("package.json").is_file());
                assert!(
                    !present || npm.contains_key(*p),
                    "{}: the npm workspace has no {p}",
                    d.name
                );
            }
            assert!(!i.paths.is_empty(), "{}", d.name);
        }
    }

    /// `--only` takes a deployable's name, and is refused before anything is read otherwise — with no name too, which
    /// would have asked of every deployable.
    #[test]
    fn only_names_a_deployable() {
        let root = crate::util::tree::repo_root();
        let args = |only: &str| ["--base", "none", "--only", only].map(str::to_owned);
        let e = command(&root, &args("nope")).unwrap_err().to_string();
        assert!(e.starts_with("affected: no deployable `nope`"), "{e}");
        let bare = ["--base", "none", "--only"].map(str::to_owned);
        let e = command(&root, &bare).unwrap_err().to_string();
        assert!(e.starts_with("affected: --only names a deployable"), "{e}");
        assert!(DEPLOYABLES.iter().any(|d| d.name == "site"));
    }
}
