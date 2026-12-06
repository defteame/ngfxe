// SPDX-License-Identifier: MPL-2.0

//! The workspace as cargo reads it, read once a process.
//!
//! Cargo is asked once for each of its two answers, and the answer is typed:
//!
//! - [`load`]: **the members** (`cargo metadata --no-deps`), each with its directory relative to the root, its group,
//!   its dependencies as written (kind, platform, optionality, features, rename), its targets, its description and
//!   its features; and the target directory ([`target_dir`]).
//! - [`resolved`]: **the resolved graph** (`cargo metadata --locked`: a check never rewrites `Cargo.lock`) — every
//!   package of every platform with its library's name, the members among them, and each package's dependencies with
//!   their kinds.
//!   [`Resolved::closure`] walks it, the edges to follow said by their kinds: the parity and GUI paths and the A/B
//!   tool's own crates follow [`DepKind::normal`] ones, a deployable's inputs [`DepKind::built`] ones.
//!
//! [`lock_entries`] reads a `Cargo.lock`'s text, each package by name with its entries: `parity-path` compares them
//! whole, `affected` by name and version.
//!
//! **A member's directory** is its manifest's folder with the workspace root taken off *without regard to ASCII
//! case* ([`relative`]): Windows spells one drive letter in either case (`d:` from one shell, `D:` from another), and
//! cargo reports a member found by the glob and one found by a path dependency each in its own.
//!
//! [`TOOLCHAIN`] is `rust-toolchain.toml`'s pin, read when xtask is built: the Docker images' tags, the usage text, the
//! Linux leg's step and the map's row take it from here, and a test holds the hand-written copies (the Dockerfiles,
//! `CONTRIBUTING.md`, the hosted app's page) to it (`crate::linux::engine`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::util::{process::cargo_capture, tree::PerRoot, tree::slash};

/// The toolchain pin: `rust-toolchain.toml`'s `channel`. A file that names none does not build.
pub(crate) const TOOLCHAIN: &str = channel(include_str!("../../../../rust-toolchain.toml"));

/// The value of a `rust-toolchain.toml`'s `channel = "…"` line (the first; spaced as taplo formats the file).
const fn channel(text: &str) -> &str {
    const KEY: &[u8] = b"\nchannel = \"";
    let b = text.as_bytes();
    let mut i = 0;
    while i + KEY.len() <= b.len() {
        let mut k = 0;
        while k < KEY.len() && b[i + k] == KEY[k] {
            k += 1;
        }
        if k == KEY.len() {
            let start = i + KEY.len();
            let mut end = start;
            while end < b.len() && b[end] != b'"' {
                end += 1;
            }
            let (_, rest) = b.split_at(start);
            let (value, _) = rest.split_at(end - start);
            return match std::str::from_utf8(value) {
                Ok(s) => s,
                Err(_) => panic!("rust-toolchain.toml: the channel is not text"),
            };
        }
        i += 1;
    }
    panic!("rust-toolchain.toml: no `channel = \"...\"` line")
}

/// How a package depends on another.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DepKind {
    /// `[dependencies]`: cargo's `null`.
    Normal,
    /// `[dev-dependencies]`.
    Dev,
    /// `[build-dependencies]`.
    Build,
}

impl DepKind {
    fn of(raw: Option<DepKind>) -> DepKind {
        raw.unwrap_or(DepKind::Normal)
    }

    /// Whether a dependency of these kinds is a normal one, on some target: what a program links.
    pub(crate) fn normal(kinds: &[DepKind]) -> bool {
        kinds.contains(&DepKind::Normal)
    }

    /// Whether a dependency of these kinds is built for its user: a normal or a build one, a test's never.
    pub(crate) fn built(kinds: &[DepKind]) -> bool {
        kinds.iter().any(|k| *k != DepKind::Dev)
    }
}

/// One line of a member's manifest: a dependency as written, not as resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dep {
    /// The package's name (not what the manifest renames it to).
    pub(crate) name: String,
    /// What the manifest renames it to (`key = { package = "name" }`): its key, and its name in code.
    pub(crate) rename: Option<String>,
    pub(crate) kind: DepKind,
    /// Behind a feature.
    pub(crate) optional: bool,
    /// A path dependency: a crate of this repository.
    pub(crate) path: bool,
    /// The platforms it is for (`[target.'cfg(…)'.dependencies]`); `None`: every one.
    pub(crate) target: Option<String>,
    /// The features it turns on, the workspace row's with the line's own.
    pub(crate) features: Vec<String>,
    /// Whether it keeps the package's default features.
    pub(crate) default_features: bool,
}

/// Cargo's kinds of a library target: what another package depends on, by the target's name.
pub(crate) const LIBRARY_KINDS: [&str; 6] = ["lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"];

/// A target of a member: a library, a binary, a test, an example, a bench, a build script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) name: String,
    /// Cargo's kinds (`lib`, `proc-macro`, `bin`, `test`, `example`, `bench`, `custom-build`).
    pub(crate) kinds: Vec<String>,
    /// Its root file, as cargo spells it (absolute).
    pub(crate) src_path: String,
}

/// One workspace member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) name: String,
    /// Its manifest's `description`, trimmed (empty when it has none).
    pub(crate) description: String,
    /// Its manifest, as cargo spells it (absolute).
    pub(crate) manifest: PathBuf,
    /// Its directory relative to the root, `/`-separated (`src/emulator/libs/dsp/ngfxe-dsp`, `tests`, `xtask`; module docs).
    pub(crate) dir: String,
    /// Its group: the folder that holds it (`src/<product>/apps`, `src/<product>/libs/<group>`, `tools/<kit>`), empty
    /// for the trials and xtask.
    pub(crate) group: String,
    /// Its manifest's dependencies, of every kind.
    pub(crate) deps: Vec<Dep>,
    pub(crate) targets: Vec<Target>,
    /// Its Cargo features (name → what each turns on).
    pub(crate) features: BTreeMap<String, Vec<String>>,
}

impl Member {
    /// Its directory, as cargo spells it (absolute): the manifest's folder.
    pub(crate) fn folder(&self) -> PathBuf {
        self.manifest.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// The workspace's members and where cargo builds (`cargo metadata --no-deps`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Workspace {
    /// The members, in cargo's order.
    pub(crate) members: Vec<Member>,
    /// The target directory (`CARGO_TARGET_DIR` and the configuration counted).
    pub(crate) target_directory: PathBuf,
}

/// A package of the resolved graph: a member or a third-party one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Package {
    /// Cargo's package id (what [`Resolved::edges`] is keyed by).
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    /// A workspace member.
    pub(crate) member: bool,
    /// Its manifest, as cargo spells it (absolute; a third-party package's is among the registry's sources).
    pub(crate) manifest: PathBuf,
    /// A member's directory relative to the root, `/`-separated (empty for a third-party package).
    pub(crate) dir: String,
    /// Where a third-party package comes from (`None`: a path package).
    pub(crate) source: Option<String>,
    pub(crate) license: Option<String>,
    pub(crate) license_file: Option<String>,
    pub(crate) repository: Option<String>,
    /// Its library target's name, the name its users write (`md-5`'s is `md5`); `None` without a library.
    pub(crate) lib: Option<String>,
}

/// The resolved dependency graph (`cargo metadata --locked`): every platform's packages, the features unified over
/// the members.
#[derive(Clone, Debug, Default)]
pub(crate) struct Resolved {
    /// Every package, in cargo's order.
    pub(crate) packages: Vec<Package>,
    /// The members' ids, in cargo's order.
    pub(crate) members: Vec<String>,
    /// By package id: the packages it depends on, each with the kinds of the dependency (one per manifest line and
    /// target that asks for it).
    pub(crate) edges: BTreeMap<String, Vec<(String, Vec<DepKind>)>>,
}

// ---------------------------------------------------------------------------------------------------------------
// cargo's JSON (`cargo metadata --format-version 1`): the fields read, each optional but a name

#[derive(Deserialize)]
struct RawMetadata {
    #[serde(default)]
    packages: Vec<RawPackage>,
    #[serde(default)]
    workspace_members: Vec<String>,
    #[serde(default)]
    workspace_root: String,
    #[serde(default)]
    target_directory: String,
    resolve: Option<RawResolve>,
}

#[derive(Deserialize)]
struct RawPackage {
    #[serde(default)]
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    description: Option<String>,
    source: Option<String>,
    license: Option<String>,
    license_file: Option<String>,
    repository: Option<String>,
    #[serde(default)]
    manifest_path: String,
    #[serde(default)]
    dependencies: Vec<RawDep>,
    #[serde(default)]
    targets: Vec<RawTarget>,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct RawDep {
    name: String,
    kind: Option<DepKind>,
    #[serde(default)]
    optional: bool,
    path: Option<String>,
    rename: Option<String>,
    target: Option<String>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default = "always")]
    uses_default_features: bool,
}

/// What cargo means by a field it leaves out of a dependency's line: the default features kept.
fn always() -> bool {
    true
}

#[derive(Deserialize)]
struct RawTarget {
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: Vec<String>,
    #[serde(default)]
    src_path: String,
}

#[derive(Deserialize)]
struct RawResolve {
    #[serde(default)]
    nodes: Vec<RawNode>,
}

#[derive(Deserialize)]
struct RawNode {
    id: String,
    #[serde(default)]
    deps: Vec<RawNodeDep>,
}

#[derive(Deserialize)]
struct RawNodeDep {
    pkg: String,
    #[serde(default)]
    dep_kinds: Vec<RawDepKind>,
}

#[derive(Deserialize)]
struct RawDepKind {
    kind: Option<DepKind>,
}

/// `path` (a folder, as cargo spells it) relative to the workspace `root`, `/`-separated: the root taken off without
/// regard to ASCII case; a path outside the root is returned whole.
pub(crate) fn relative(root: &str, path: &str) -> String {
    let (root, path) = (slash(root), slash(path));
    let root = root.trim_end_matches('/');
    let inside = path
        .get(..root.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(root))
        && matches!(path.as_bytes().get(root.len()), None | Some(b'/'));
    let rest = if inside { &path[root.len()..] } else { path.as_str() };
    rest.trim_start_matches('/').to_owned()
}

/// The folder of a manifest (`…/Cargo.toml`), `/`-separated.
fn folder_of(manifest: &str) -> String {
    slash(manifest).rsplit_once('/').map_or("", |(d, _)| d).to_owned()
}

/// The group of a member's directory: the folder that holds it -- a product's programs (`src/<product>/apps`), a
/// product's library group (`src/<product>/libs/<group>`), a developer kit (`tools/<kit>`) --, empty for the trials
/// (`tests`) and xtask (`tools/xtask`), which sit apart.
pub(crate) fn group_of(dir: &str) -> String {
    match dir.split('/').collect::<Vec<_>>().as_slice() {
        ["src", product, "apps", _] => format!("src/{product}/apps"),
        ["src", product, "libs", group, _] => format!("src/{product}/libs/{group}"),
        ["tools", kit, _] if *kit != "xtask" => format!("tools/{kit}"),
        _ => String::new(),
    }
}

impl Workspace {
    /// The workspace of `cargo metadata --format-version 1 --no-deps`'s output.
    pub(crate) fn from_json(text: &str) -> Result<Workspace> {
        let raw: RawMetadata = serde_json::from_str(text).context("cargo metadata's output does not parse")?;
        let root = raw.workspace_root;
        let members = raw
            .packages
            .into_iter()
            .map(|p| {
                let dir = relative(&root, &folder_of(&p.manifest_path));
                Member {
                    description: p.description.unwrap_or_default().trim().to_owned(),
                    manifest: PathBuf::from(&p.manifest_path),
                    group: group_of(&dir),
                    dir,
                    deps: p
                        .dependencies
                        .into_iter()
                        .map(|d| Dep {
                            name: d.name,
                            rename: d.rename,
                            kind: DepKind::of(d.kind),
                            optional: d.optional,
                            path: d.path.is_some(),
                            target: d.target,
                            features: d.features,
                            default_features: d.uses_default_features,
                        })
                        .collect(),
                    targets: p
                        .targets
                        .into_iter()
                        .map(|t| Target {
                            name: t.name,
                            kinds: t.kind,
                            src_path: t.src_path,
                        })
                        .collect(),
                    features: p.features,
                    name: p.name,
                }
            })
            .collect();
        Ok(Workspace {
            members,
            target_directory: PathBuf::from(raw.target_directory),
        })
    }
}

impl Resolved {
    /// The graph of `cargo metadata --format-version 1`'s output (with its `resolve`).
    pub(crate) fn from_json(text: &str) -> Result<Resolved> {
        let raw: RawMetadata = serde_json::from_str(text).context("cargo metadata's output does not parse")?;
        let resolve = raw
            .resolve
            .context("cargo metadata: no resolve (run it without --no-deps)")?;
        let (root, ids) = (raw.workspace_root, raw.workspace_members);
        let packages = raw
            .packages
            .into_iter()
            .map(|p| {
                let member = ids.contains(&p.id);
                let lib = p
                    .targets
                    .iter()
                    .find(|t| t.kind.iter().any(|k| LIBRARY_KINDS.contains(&k.as_str())))
                    .map(|t| t.name.replace('-', "_"));
                Package {
                    lib,
                    dir: if member {
                        relative(&root, &folder_of(&p.manifest_path))
                    } else {
                        String::new()
                    },
                    manifest: PathBuf::from(&p.manifest_path),
                    id: p.id,
                    name: p.name,
                    version: p.version,
                    member,
                    source: p.source,
                    license: p.license,
                    license_file: p.license_file,
                    repository: p.repository,
                }
            })
            .collect();
        let edges = resolve
            .nodes
            .into_iter()
            .map(|n| {
                let deps = n
                    .deps
                    .into_iter()
                    .map(|d| (d.pkg, d.dep_kinds.into_iter().map(|k| DepKind::of(k.kind)).collect()))
                    .collect();
                (n.id, deps)
            })
            .collect();
        Ok(Resolved {
            packages,
            members: ids,
            edges,
        })
    }

    /// The members named `roots` and all they reach over the edges `follow` takes, given each edge's kinds: the members
    /// first, then the third-party packages, each by name and version. `Err`: a root that is no member.
    pub(crate) fn closure(&self, roots: &[&str], follow: impl Fn(&[DepKind]) -> bool) -> Result<Vec<&Package>> {
        let mut todo: Vec<&str> = Vec::new();
        for r in roots {
            let root = self.packages.iter().find(|p| p.member && p.name == *r);
            todo.push(root.with_context(|| format!("no workspace member `{r}`"))?.id.as_str());
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            for (to, kinds) in self.edges.get(id).map_or(&[][..], Vec::as_slice) {
                if follow(kinds) {
                    todo.push(to);
                }
            }
        }
        let by_id: BTreeMap<&str, &Package> = self.packages.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut out: Vec<&Package> = seen.iter().filter_map(|id| by_id.get(id).copied()).collect();
        out.sort_by(|a, b| (!a.member, &a.name, &a.version).cmp(&(!b.member, &b.name, &b.version)));
        Ok(out)
    }
}

/// A `Cargo.lock` entry's identity: (version, source, checksum; empty where the entry has none).
pub(crate) type LockEntry = (String, String, String);

/// Each package of a `Cargo.lock`'s text by name: its entries.
pub(crate) fn lock_entries(text: &str) -> Result<BTreeMap<String, BTreeSet<LockEntry>>> {
    let doc: toml::Table = toml::from_str(text).context("Cargo.lock does not parse")?;
    let mut out: BTreeMap<String, BTreeSet<LockEntry>> = BTreeMap::new();
    for p in doc
        .get("package")
        .and_then(toml::Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let s = |k: &str| p.get(k).and_then(toml::Value::as_str).unwrap_or_default().to_owned();
        out.entry(s("name"))
            .or_default()
            .insert((s("version"), s("source"), s("checksum")));
    }
    Ok(out)
}

/// `cargo metadata --format-version 1` with `more`, in `root`.
fn metadata(root: &Path, more: &[&str]) -> Result<String> {
    let mut args = vec!["metadata", "--format-version", "1"];
    args.extend_from_slice(more);
    cargo_capture(root, &args)
}

/// The workspace at `root`: asked of cargo once a process.
pub(crate) fn load(root: &Path) -> Result<Arc<Workspace>> {
    static READ: PerRoot<Workspace> = PerRoot::new();
    READ.get(root, || Workspace::from_json(&metadata(root, &["--no-deps"])?))
}

/// The resolved graph of the workspace at `root`: asked of cargo once a process.
pub(crate) fn resolved(root: &Path) -> Result<Arc<Resolved>> {
    static READ: PerRoot<Resolved> = PerRoot::new();
    READ.get(root, || Resolved::from_json(&metadata(root, &["--locked"])?))
}

/// The target directory cargo uses for the repository at `root` (`cargo metadata`'s, so `CARGO_TARGET_DIR` counts).
pub(crate) fn target_dir(root: &Path) -> Result<PathBuf> {
    Ok(load(root)?.target_directory.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_relative_to_the_root_whatever_the_drive_letters_case() {
        assert_eq!(
            relative("C:\\ws", "C:\\ws\\src\\emulator\\libs\\core\\core"),
            "src/emulator/libs/core/core"
        );
        assert_eq!(
            relative("D:\\ws\\", "d:\\ws\\tests"),
            "tests",
            "one drive letter, two spellings"
        );
        assert_eq!(relative("d:/ws", "D:/ws/xtask"), "xtask");
        assert_eq!(
            relative("/home/u/ws", "/home/u/ws/src/firmware-tools/libs/image/fmt"),
            "src/firmware-tools/libs/image/fmt"
        );
        assert_eq!(relative("C:\\ws", "C:\\ws"), "", "the root's own package");
        assert_eq!(relative("C:\\ws", "C:\\wsx\\a"), "C:/wsx/a", "a prefix is not a folder");
        assert_eq!(
            relative("C:\\ws", "C:\\registry\\serde"),
            "C:/registry/serde",
            "outside the root: whole"
        );
    }

    #[test]
    fn groups_from_directories() {
        assert_eq!(
            group_of("src/emulator/libs/core/ngfxe-emu-core"),
            "src/emulator/libs/core"
        );
        assert_eq!(
            group_of("src/firmware-tools/libs/foundation/ngfxe-fw-core"),
            "src/firmware-tools/libs/foundation"
        );
        assert_eq!(group_of("src/emulator/apps/ngfxe-cli"), "src/emulator/apps");
        assert_eq!(group_of("tools/testkits/ngfxe-testkit"), "tools/testkits");
        assert_eq!(group_of("tools/xtask"), "");
        assert_eq!(group_of("tests"), "");
        assert_eq!(
            group_of("src/emulator/ngfxe-flat"),
            "",
            "a crate directly under a product has no group"
        );
        assert_eq!(
            group_of("src/emulator/libs/core/ngfxe-emu-core/derive"),
            "",
            "nor one below a crate"
        );
    }

    #[test]
    fn the_members_are_read_with_their_directories_dependencies_and_targets() {
        let text = r#"{
            "workspace_root": "D:\\ws",
            "target_directory": "D:\\target\\ws",
            "packages": [
                {"id": "a", "name": "ngfxe-a", "version": "0.1.0", "description": " The a crate \n",
                 "manifest_path": "d:\\ws\\src\\emulator\\libs\\core\\ngfxe-a\\Cargo.toml",
                 "dependencies": [
                    {"name": "ngfxe-b", "kind": null, "optional": true, "path": "D:\\ws\\src\\firmware-tools\\libs\\image\\ngfxe-b"},
                    {"name": "serde", "kind": null, "optional": false},
                    {"name": "ngfxe-kit", "kind": "dev", "path": "D:\\ws\\tools\\testkits\\ngfxe-kit"},
                    {"name": "cc", "kind": "build"},
                    {"name": "toml", "rename": "toml-nostd", "target": "cfg(unix)", "features": ["parse"],
                     "uses_default_features": false}],
                 "targets": [
                    {"name": "ngfxe_a", "kind": ["lib"], "src_path": "d:\\ws\\src\\emulator\\libs\\core\\ngfxe-a\\src\\lib.rs"},
                    {"name": "trial", "kind": ["test"], "src_path": "d:\\ws\\src\\emulator\\libs\\core\\ngfxe-a\\tests\\trial.rs"}],
                 "features": {"default": [], "lle": ["dep:ngfxe-b"]}},
                {"id": "x", "name": "xtask", "manifest_path": "D:\\ws\\xtask\\Cargo.toml"}
            ]
        }"#;
        let ws = Workspace::from_json(text).unwrap();
        assert_eq!(ws.target_directory, PathBuf::from("D:\\target\\ws"));
        assert_eq!(
            ws.members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["ngfxe-a", "xtask"]
        );
        let member = |name: &str| ws.members.iter().find(|m| m.name == name);
        let a = member("ngfxe-a").unwrap();
        assert_eq!(
            (a.dir.as_str(), a.group.as_str()),
            ("src/emulator/libs/core/ngfxe-a", "src/emulator/libs/core"),
            "the root off in either case"
        );
        assert_eq!(a.description, "The a crate");
        // `folder` is a path of the host's: cargo spells a manifest with the host's separators, and this fixture is a
        // Windows host's (where `\` separates; elsewhere it is a character of a name) -- so its folder is checked on
        // Windows, and a Unix host's spelling on every host (the Linux leg)
        if cfg!(windows) {
            assert_eq!(a.folder(), PathBuf::from("d:\\ws\\src\\emulator\\libs\\core\\ngfxe-a"));
        }
        let unix = Workspace::from_json(
            r#"{"workspace_root": "/ws", "target_directory": "/t/ws", "packages": [
                {"id": "a", "name": "ngfxe-a", "manifest_path": "/ws/src/emulator/libs/core/ngfxe-a/Cargo.toml"}]}"#,
        )
        .unwrap();
        assert_eq!(
            (unix.members[0].dir.as_str(), unix.members[0].folder()),
            (
                "src/emulator/libs/core/ngfxe-a",
                PathBuf::from("/ws/src/emulator/libs/core/ngfxe-a")
            )
        );
        let deps: Vec<(&str, DepKind, bool, bool)> = a
            .deps
            .iter()
            .map(|d| (d.name.as_str(), d.kind, d.optional, d.path))
            .collect();
        assert_eq!(
            deps,
            [
                ("ngfxe-b", DepKind::Normal, true, true),
                ("serde", DepKind::Normal, false, false),
                ("ngfxe-kit", DepKind::Dev, false, true),
                ("cc", DepKind::Build, false, false),
                ("toml", DepKind::Normal, false, false),
            ]
        );
        let (plain, renamed) = (&a.deps[1], &a.deps[4]);
        assert_eq!(
            (
                plain.rename.as_deref(),
                plain.target.as_deref(),
                plain.features.len(),
                plain.default_features
            ),
            (None, None, 0, true),
            "a line that says nothing more: every platform, no feature, the default ones kept"
        );
        assert_eq!(
            (
                renamed.rename.as_deref(),
                renamed.target.as_deref(),
                renamed.features.as_slice(),
                renamed.default_features
            ),
            (
                Some("toml-nostd"),
                Some("cfg(unix)"),
                &[String::from("parse")][..],
                false
            )
        );
        assert_eq!(a.targets[1].kinds, ["test"]);
        assert_eq!(a.features["lle"], ["dep:ngfxe-b"]);
        let x = member("xtask").unwrap();
        assert_eq!(
            (x.dir.as_str(), x.group.as_str(), x.description.as_str()),
            ("xtask", "", "")
        );
        assert!(Workspace::from_json("{").is_err());
    }

    #[test]
    fn the_resolved_graph_is_read_with_its_members_and_the_kinds_of_each_edge() {
        let text = r#"{
            "workspace_root": "C:\\ws",
            "workspace_members": ["a 0.1.0"],
            "packages": [
                {"id": "a 0.1.0", "name": "a", "version": "0.1.0", "manifest_path": "c:\\ws\\src\\emulator\\libs\\core\\a\\Cargo.toml"},
                {"id": "libc 0.2.0", "name": "libc", "version": "0.2.0", "source": "registry+x", "license": "MIT",
                 "manifest_path": "C:\\registry\\libc\\Cargo.toml",
                 "targets": [{"name": "build-script-build", "kind": ["custom-build"]},
                             {"name": "lib-c", "kind": ["lib"]}]}],
            "resolve": {"nodes": [
                {"id": "a 0.1.0", "deps": [{"pkg": "libc 0.2.0", "dep_kinds": [{"kind": null}, {"kind": "dev"}]}]},
                {"id": "libc 0.2.0", "deps": []}]}
        }"#;
        let g = Resolved::from_json(text).unwrap();
        assert_eq!(g.members, ["a 0.1.0"]);
        assert_eq!(
            (g.packages[0].member, g.packages[0].dir.as_str()),
            (true, "src/emulator/libs/core/a")
        );
        assert_eq!((g.packages[1].member, g.packages[1].dir.as_str()), (false, ""));
        assert_eq!(g.packages[1].license.as_deref(), Some("MIT"));
        assert_eq!(g.packages[0].source, None);
        assert_eq!(
            (g.packages[0].lib.as_deref(), g.packages[1].lib.as_deref()),
            (None, Some("lib_c")),
            "a library's name as its users write it; none without a library target"
        );
        assert_eq!(
            g.edges["a 0.1.0"],
            [(String::from("libc 0.2.0"), vec![DepKind::Normal, DepKind::Dev])]
        );
        assert!(
            Resolved::from_json(r#"{"packages": [], "workspace_members": []}"#).is_err(),
            "the members' answer has no graph"
        );
    }

    #[test]
    fn a_closure_follows_the_edges_its_kinds_allow() {
        let text = r#"{
            "workspace_root": "C:\\ws",
            "workspace_members": ["app 0.1.0", "lib 0.1.0", "kit 0.1.0", "made 0.1.0"],
            "packages": [
                {"id": "app 0.1.0", "name": "app", "version": "0.1.0", "manifest_path": "C:\\ws\\app\\Cargo.toml"},
                {"id": "lib 0.1.0", "name": "lib", "version": "0.1.0", "manifest_path": "C:\\ws\\lib\\Cargo.toml"},
                {"id": "kit 0.1.0", "name": "kit", "version": "0.1.0", "manifest_path": "C:\\ws\\kit\\Cargo.toml"},
                {"id": "made 0.1.0", "name": "made", "version": "0.1.0", "manifest_path": "C:\\ws\\made\\Cargo.toml"},
                {"id": "libc 0.2.0", "name": "libc", "version": "0.2.0", "manifest_path": "C:\\r\\libc\\Cargo.toml"},
                {"id": "cc 1.0.0", "name": "cc", "version": "1.0.0", "manifest_path": "C:\\r\\cc\\Cargo.toml"},
                {"id": "zlib 1.0.0", "name": "zlib", "version": "1.0.0", "manifest_path": "C:\\r\\zlib\\Cargo.toml"},
                {"id": "zlib 2.0.0", "name": "zlib", "version": "2.0.0", "manifest_path": "C:\\r\\zlib2\\Cargo.toml"}],
            "resolve": {"nodes": [
                {"id": "app 0.1.0", "deps": [
                    {"pkg": "lib 0.1.0", "dep_kinds": [{"kind": null}, {"kind": "dev"}]},
                    {"pkg": "kit 0.1.0", "dep_kinds": [{"kind": "dev"}]},
                    {"pkg": "made 0.1.0", "dep_kinds": [{"kind": "build"}]}]},
                {"id": "lib 0.1.0", "deps": [
                    {"pkg": "zlib 2.0.0", "dep_kinds": [{"kind": null}]},
                    {"pkg": "zlib 1.0.0", "dep_kinds": [{"kind": null}]},
                    {"pkg": "libc 0.2.0", "dep_kinds": [{"kind": null}]}]},
                {"id": "made 0.1.0", "deps": [{"pkg": "cc 1.0.0", "dep_kinds": [{"kind": null}]}]},
                {"id": "kit 0.1.0", "deps": [{"pkg": "lib 0.1.0", "dep_kinds": [{"kind": null}]}]}]}
        }"#;
        let g = Resolved::from_json(text).unwrap();
        let names = |c: Vec<&Package>| {
            c.iter()
                .map(|p| format!("{} {}", p.name, p.version))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(g.closure(&["app"], DepKind::normal).unwrap()),
            ["app 0.1.0", "lib 0.1.0", "libc 0.2.0", "zlib 1.0.0", "zlib 2.0.0"],
            "normal edges alone: the members first, then the others, each by name and version"
        );
        assert_eq!(
            names(g.closure(&["app"], DepKind::built).unwrap()),
            [
                "app 0.1.0",
                "lib 0.1.0",
                "made 0.1.0",
                "cc 1.0.0",
                "libc 0.2.0",
                "zlib 1.0.0",
                "zlib 2.0.0"
            ],
            "what is built for it too: a build dependency and what that links; a test's never"
        );
        assert_eq!(
            names(g.closure(&["made", "kit"], DepKind::normal).unwrap()),
            [
                "kit 0.1.0",
                "lib 0.1.0",
                "made 0.1.0",
                "cc 1.0.0",
                "libc 0.2.0",
                "zlib 1.0.0",
                "zlib 2.0.0"
            ],
            "several roots, themselves included"
        );
        assert!(g.closure(&[], DepKind::normal).unwrap().is_empty());
        assert!(g.closure(&["libc"], DepKind::normal).is_err(), "a root is a member");
        assert!(g.closure(&["nope"], DepKind::built).is_err());
    }

    #[test]
    fn a_lock_is_read_by_name_with_each_entry() {
        let lock = "# a comment\nversion = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\n \"zlib 1.0.0\",\n]\n\n\
                    [[package]]\nname = \"zlib\"\nversion = \"1.0.0\"\nsource = \"registry\"\nchecksum = \"a\"\n\n\
                    [[package]]\nname = \"zlib\"\nversion = \"2.0.0\"\nsource = \"registry\"\nchecksum = \"b\"\n";
        let e = lock_entries(lock).unwrap();
        let entry = |v: &str, s: &str, c: &str| (v.to_owned(), s.to_owned(), c.to_owned());
        assert_eq!(e.keys().collect::<Vec<_>>(), ["app", "zlib"]);
        assert_eq!(
            e["app"].iter().collect::<Vec<_>>(),
            [&entry("0.1.0", "", "")],
            "a member has no source and no checksum"
        );
        assert_eq!(
            e["zlib"].iter().collect::<Vec<_>>(),
            [&entry("1.0.0", "registry", "a"), &entry("2.0.0", "registry", "b")]
        );
        assert!(lock_entries("version = 4\n").unwrap().is_empty());
        assert!(lock_entries("[[package]").is_err());
    }

    #[test]
    fn the_pin_is_the_toolchain_files_channel() {
        assert_eq!(
            channel("# a comment\n[toolchain]\nchannel = \"1.2.3\"\nprofile = \"minimal\"\n"),
            "1.2.3"
        );
        // the scan agrees with a TOML parser on the file itself
        let text = include_str!("../../../../rust-toolchain.toml");
        let table: toml::Table = toml::from_str(text).unwrap();
        assert_eq!(table["toolchain"]["channel"].as_str(), Some(TOOLCHAIN));
        let parts: Vec<&str> = TOOLCHAIN.split('.').collect();
        assert!(
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())),
            "an exact stable pin (`docs/decisions.md#toolchain`): {TOOLCHAIN}"
        );
    }
}
