// SPDX-License-Identifier: MPL-2.0

//! `check-headless` (the headless rule): no crate below the `app-lib` layer, and neither command line (`ngfxe-cli`,
//! `ngfxe-fw-cli`), reaches a GUI or audio-device crate through its normal dependencies, transitively.
//!
//! The graph is cargo's resolve over every platform ([`crate::util::workspace::resolved`]). Dev-dependencies are not followed
//! (a test may drive the GUI kit), build-dependencies are (a build script that links a windowing crate still ships it).
//! The GUI/CLI decoupling is the reason: the headless paths — the CLI and the machine the web worker runs —
//! must build without a window system.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;

use crate::util::policy;
use crate::util::report::Report;
use crate::util::workspace::{self, DepKind, Resolved};

use crate::util::report::Check;

/// `check-headless`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-headless", check, self_test);

/// The crates the headless rule bans, by package name: the desktop shell's window and web view (Tauri: `tauri`, `wry`,
/// `tao`), a native window and its graphics (`winit`, `wgpu`, `glow`) and the audio devices (`cpal`). egui and eframe
/// are not here: deny.toml bans them from every crate.
const BANNED: &[&str] = &["tauri", "wry", "tao", "wgpu", "winit", "glow", "cpal"];

/// The app libraries, the apps (and the dev layer) are allowed to reach the GUI kit and an audio device (the desktop's
/// core, `ngfxe-app-driver`'s `native`, plays the phone's sound with `cpal`).
pub(crate) const GUI_LAYERS: &[&str] = &["app-lib", "apps", "dev"];

/// Apps that must stay headless even though their layer may reach the GUI: the two command lines, the emulator's and
/// the tools' (the firmware studio, `ngfxe-fw-studio`, is the tools' windowed program).
pub(crate) const HEADLESS_APPS: &[&str] = &["ngfxe-cli", "ngfxe-fw-cli"];

/// A resolved graph: package name → the names of its normal and build dependencies.
type Graph = BTreeMap<String, BTreeSet<String>>;

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let resolved = workspace::resolved(root)?;
    let (graph, members) = graph(&resolved);
    let scope: Vec<String> = members
        .iter()
        .filter(|m| {
            HEADLESS_APPS.contains(&m.as_str())
                || pol
                    .crates
                    .get(*m)
                    .and_then(|v| v.first())
                    .is_some_and(|layer| !GUI_LAYERS.contains(&layer.as_str()))
        })
        .cloned()
        .collect();
    let mut r = scan(&graph, &scope);
    r.note(format!("{} packages must stay headless", scope.len()));
    Ok(r)
}

/// The findings for a graph and the packages that must stay headless: one per (package, banned crate), with the path.
fn scan(graph: &Graph, scope: &[String]) -> Report {
    let mut r = Report::new("check-headless");
    for start in scope {
        // breadth-first, remembering the parent so the finding can print the path
        let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([start.as_str()]);
        let mut seen = BTreeSet::from([start.as_str()]);
        while let Some(p) = queue.pop_front() {
            for d in graph.get(p).into_iter().flatten() {
                if seen.insert(d.as_str()) {
                    parent.insert(d.as_str(), p);
                    queue.push_back(d.as_str());
                }
            }
        }
        for b in BANNED {
            if seen.contains(b) && start != b {
                let mut path = vec![*b];
                let mut at = *b;
                while let Some(p) = parent.get(at) {
                    path.push(p);
                    at = p;
                }
                path.reverse();
                r.fail(format!(
                    "{start} reaches `{b}` (the headless rule): {}",
                    path.join(" -> ")
                ));
            }
        }
    }
    r
}

/// The resolved graph by package name (normal and build edges, any target) and the workspace members' names.
fn graph(resolved: &Resolved) -> (Graph, Vec<String>) {
    let names: BTreeMap<&str, &str> = resolved
        .packages
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    let members: Vec<String> = resolved
        .members
        .iter()
        .filter_map(|id| names.get(id.as_str()).map(|n| (*n).to_owned()))
        .collect();
    let mut g = Graph::new();
    for (id, deps) in &resolved.edges {
        let Some(from) = names.get(id.as_str()) else {
            continue;
        };
        let entry = g.entry((*from).to_owned()).or_default();
        for (to, kinds) in deps {
            let followed = kinds.iter().any(|k| *k != DepKind::Dev);
            if followed && let Some(to) = names.get(to.as_str()) {
                entry.insert((*to).to_owned());
            }
        }
    }
    (g, members)
}

/// Negative controls: a direct and a transitive GUI edge are found, a GUI crate reached only by an allowed crate is
/// not, and the path is printed.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-headless --self-test");
    let mut g = Graph::new();
    let mut edge = |a: &str, b: &str| {
        g.entry(a.to_owned()).or_default().insert(b.to_owned());
    };
    edge("ngfxe-emu-session", "ngfxe-helper");
    edge("ngfxe-helper", "cpal");
    edge("ngfxe-cli", "winit");
    edge("ngfxe-fw-studio", "tauri");
    edge("ngfxe-emu-core", "serde");
    let scope: Vec<String> = ["ngfxe-emu-session", "ngfxe-cli", "ngfxe-emu-core"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let got = scan(&g, &scope);
    let want = [
        "ngfxe-emu-session reaches `cpal` (the headless rule): ngfxe-emu-session -> ngfxe-helper -> cpal",
        "ngfxe-cli reaches `winit` (the headless rule): ngfxe-cli -> winit",
    ];
    for w in want {
        if !got.failures.iter().any(|f| f == w) {
            r.fail(format!("missed: {w}"));
        }
    }
    if got.failures.len() != want.len() {
        r.fail(format!("expected {} findings, got {:?}", want.len(), got.failures));
    }
    r
}
