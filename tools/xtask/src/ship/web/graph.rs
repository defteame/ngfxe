// SPDX-License-Identifier: MPL-2.0

//! Each module's package graph, checked: no GUI crate in any; LLE mode, the field names and the PC each only in
//! the modules they belong to, by crate and by feature.

use std::io::Write as _;
use std::path::Path;

use anyhow::Result;

use super::modules::{
    FACTORY_LLE_FEATURES, FACTORY_TIKU_FEATURES, FACTORY_UPP_OMAP1_FEATURES, FACTORY_WD2_FEATURES, LLE_FEATURES,
    MODULES, PC_FEATURES, STUDIO_ENGINE_FEATURES, STUDIO_FEATURES, TIKU_FEATURES, UPP_OMAP1_FEATURES, WD2_FEATURES,
};
use crate::util::policy;
use crate::util::process::cargo_capture;

/// The GUI crates no web module may link: egui's family (banned by deny.toml, named here too) and the desktop
/// programs' (Tauri's window and web view, winit, wgpu, glow).
const GUI_STACK: &[&str] = &[
    "egui",
    "eframe",
    "egui_glow",
    "egui-wgpu",
    "epaint",
    "tauri",
    "wry",
    "tao",
    "winit",
    "wgpu",
    "glow",
];

/// A package's wasm32 normal dependencies (the package itself left out), by name, sorted and deduplicated, each with
/// the features the build turns on in it.
pub(super) fn wasm_graph(root: &Path, package: &str, features: &[&str]) -> Result<Vec<(String, Vec<String>)>> {
    let mut args = vec![
        "tree",
        "--locked",
        "-p",
        package,
        "--target",
        "wasm32-unknown-unknown",
        "-e",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}|{f}",
    ];
    args.extend_from_slice(features);
    let tree = cargo_capture(root, &args)?;
    Ok(graph_of(&tree, package))
}

/// [`wasm_graph`]'s lines (`{p}|{f}`: the package, then its features, comma-separated) as its list.
fn graph_of(tree: &str, package: &str) -> Vec<(String, Vec<String>)> {
    let mut nodes: Vec<(String, Vec<String>)> = tree
        .lines()
        .filter_map(|l| {
            let (p, f) = l.rsplit_once('|').unwrap_or((l, ""));
            let name = p.split_whitespace().next()?;
            let feats = f.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned);
            Some((name.to_owned(), feats.collect()))
        })
        .filter(|(n, _)| n != package)
        .collect();
    nodes.sort();
    nodes.dedup();
    nodes
}

/// The LLE module's crates, which the machine module leaves out: the DSP translator (engine and C55x front end), its
/// browser executor (on by default in the LLE module) and the MCU translator's ARM front end (the node's
/// `mcu-xlat-wasm`, off until a page turns it on); with the packages' `dsp-lle` ([`LLE_FEATURED`]). The megacell's
/// blocks (`ngfxe-ip-lead3`) are in every module's graph: a build without LLE mode makes none, so its module holds no
/// code of theirs.
const LLE_CRATES: &[&str] = &["ngfxe-xlat", "ngfxe-xlat-arm", "ngfxe-xlat-c55x", "ngfxe-xlat-wasm"];
/// The feature that builds LLE mode into a package.
const LLE_FEATURE: &str = "dsp-lle";
/// The packages LLE mode needs with [`LLE_FEATURE`] on: its parts in the models (`ngfxe_emu_core::lle`) and the Lead3
/// subsystem's agent 1 (`ngfxe_subsys_lead3::agent`). Both are in every module's graph; the feature is on in the LLE
/// module alone.
const LLE_FEATURED: &[&str] = &["ngfxe-emu-core", "ngfxe-subsys-lead3"];
/// The feature that keeps the names visits give their fields, for the schema writer alone: natively only.
const NAMES_FEATURE: &str = "schema-names";
/// The PC's engines and jobs: outside the machine module and its budget, in their own module
/// (`docs/architecture/apps.md#content-install`).
const PC_CRATES: &[&str] = &["ngfxe-pc"];
/// The feature that hosts the virtual PC (`ngfxe-hostlink`'s far end in process): natively only.
const PC_FEATURE: &str = "virtual-pc";
/// The TIKU family's node crate: in the TIKU modules alone, so a UPP visitor downloads none of it.
const TIKU_CRATES: &[&str] = &["ngfxe-node-tiku"];
/// The WD2 family's node crate: in the WD2 modules alone, so a UPP or TIKU visitor downloads none of it.
const WD2_CRATES: &[&str] = &["ngfxe-node-wd2"];
/// The UPP-OMAP1 family's node crate, the application engine's: in the UPP-OMAP1 modules alone, so no other visitor
/// downloads any of it.
const UPP_OMAP1_CRATES: &[&str] = &["ngfxe-node-omap1"];

/// What the session's WD2 opener reads a die with, through `ngfxe-fw-facade`: its ROM's layout and identity, its
/// installer's flash files and the places of its stores. In the WD2 machine module for the opener alone; a phone's files
/// are still read in the files module's worker (until the image platforms as plug-ins).
const WD2_OPENER_READERS: &[&str] = &[
    "ngfxe-fw-media",
    "ngfxe-fmt-archive",
    "ngfxe-fmt-cnt",
    "ngfxe-fmt-dp",
    "ngfxe-fmt-fat",
    "ngfxe-fmt-installer",
    "ngfxe-fmt-lffs",
    "ngfxe-fmt-phoenix",
    "ngfxe-fmt-pm",
    "ngfxe-fmt-ppm",
    "ngfxe-fmt-symbian",
];

/// The readers a family's machine module may hold for its session's opener (`family` by its name in the words).
fn opener_readers(family: Option<&str>) -> &'static [&'static str] {
    if family == Some("WD2") { WD2_OPENER_READERS } else { &[] }
}

/// The families whose modules a page loads apart, each by its name in the words and its node crates, which are its
/// modules' alone.
const APART: [(&str, &[&str]); 3] = [
    ("TIKU", TIKU_CRATES),
    ("WD2", WD2_CRATES),
    ("UPP-OMAP1", UPP_OMAP1_CRATES),
];

/// What is wrong with a module's graph by the families apart, `None` when nothing is: each family's node crates in its
/// own modules (`family`, by its name in the words), in no other.
fn family_wrong(names: &[&str], family: Option<&str>) -> Option<String> {
    APART.iter().find_map(|&(name, crates)| {
        let has = crates.iter().all(|c| names.contains(c));
        let any = crates.iter().any(|c| names.contains(c));
        match (family == Some(name), has, any) {
            (true, false, _) => Some(format!("FAILED: the {name} module lacks the family's node crate")),
            (false, _, true) => Some(format!(
                "FAILED: the {name} family's node crate is the {name} modules' alone"
            )),
            _ => None,
        }
    })
}

/// The scopes the graph checks hold in code, for `check-scopes`: the crates the checks name and the modules'
/// packages, then the features.
pub(crate) fn scopes() -> (Vec<&'static str>, Vec<&'static str>) {
    let crates = LLE_CRATES
        .iter()
        .chain(LLE_FEATURED)
        .chain(PC_CRATES)
        .chain(TIKU_CRATES)
        .chain(WD2_CRATES)
        .chain(UPP_OMAP1_CRATES)
        .chain(WD2_OPENER_READERS)
        .chain(NOT_IN_PC)
        .copied()
        .chain(MODULES.iter().map(|m| m.module.package))
        .collect();
    (crates, vec![LLE_FEATURE, NAMES_FEATURE, PC_FEATURE])
}

/// What the machine module leaves out that a graph holds — LLE mode, the field names, the PC: the left-out crates, then
/// each package with one of the left-out features on, as `package/feature`.
fn left_out_found(graph: &[(String, Vec<String>)]) -> Vec<String> {
    let mut found: Vec<String> = graph
        .iter()
        .filter(|(n, _)| LLE_CRATES.contains(&n.as_str()) || PC_CRATES.contains(&n.as_str()))
        .map(|(n, _)| n.clone())
        .collect();
    for (n, fs) in graph {
        for f in fs
            .iter()
            .filter(|f| *f == LLE_FEATURE || *f == NAMES_FEATURE || *f == PC_FEATURE)
        {
            found.push(format!("{n}/{f}"));
        }
    }
    found.dedup();
    found
}

/// Whether a [`left_out_found`] entry is the PC's (its crate, or a package's `virtual-pc`).
fn is_pc(entry: &str) -> bool {
    PC_CRATES.contains(&entry) || entry.ends_with(&format!("/{PC_FEATURE}"))
}

/// Whether every package of [`LLE_FEATURED`] has its `dsp-lle` on in a graph whose [`left_out_found`] is `left_out`.
fn lle_featured(left_out: &[String]) -> bool {
    LLE_FEATURED
        .iter()
        .all(|p| left_out.iter().any(|e| *e == format!("{p}/{LLE_FEATURE}")))
}

/// Whether a [`left_out_found`] entry is LLE mode's (its crates, or a package's `dsp-lle`): what the LLE module holds.
fn is_lle(entry: &str) -> bool {
    LLE_CRATES.contains(&entry) || entry.ends_with(&format!("/{LLE_FEATURE}"))
}

/// What is wrong with a core graph, `None` when nothing is: the machine module (`lle` false) holds nothing
/// [`left_out_found`] names; the LLE module (`lle` true) holds all of LLE mode ([`LLE_FEATURED`] with `dsp-lle`) and
/// nothing else left out; both hold the session and no GUI crate, and no reader of a phone's files but `readers`, those
/// its family's opener reads a die with ([`opener_readers`]).
fn core_graph_wrong(names: &[&str], left_out: &[String], lle: bool, readers: &[&str]) -> Option<&'static str> {
    if names.iter().any(|n| GUI_STACK.contains(n)) {
        return Some("FAILED: the worker may link no GUI crate");
    }
    if names.iter().any(|n| DECODER_CRATES.contains(n)) {
        return Some(
            "FAILED: the built-in sounds' decoder is the sounds module's: the machine modules take their sounds \
             decoded",
        );
    }
    if names.iter().any(|n| reads_files(n) && !readers.contains(n)) {
        return Some(
            "FAILED: a phone's files are read in the files module's worker: the machine modules hand it the flash",
        );
    }
    if !names.contains(&"ngfxe-emu-session") {
        return Some("FAILED: the session is not in the core's graph");
    }
    if left_out.iter().any(|e| is_pc(e)) {
        return Some(
            "FAILED: the PC is outside the machine module: in the browser the virtual PC is a module of its own",
        );
    }
    if left_out.iter().any(|e| e.ends_with(&format!("/{NAMES_FEATURE}"))) {
        return Some("FAILED: the field names are native only (the schema writer's)");
    }
    if lle {
        let whole = LLE_CRATES.iter().all(|c| names.contains(c)) && lle_featured(left_out);
        return (!whole)
            .then_some("FAILED: LLE mode is not whole in the LLE module (its crates and the models' parts)");
    }
    left_out
        .iter()
        .any(|e| is_lle(e))
        .then_some("FAILED: LLE mode is the LLE module's: the machine module every visitor loads leaves it out")
}

/// LLE mode's DSP translator's browser executor: the core's LLE module's alone (the factory's LLE module interprets the
/// DSP's own code).
const XLAT_EXECUTOR: &str = "ngfxe-xlat-wasm";

/// What is wrong with a factory module's graph, `None` when nothing is: the factory and the session in it, no GUI
/// crate, PC or field names; no LLE mode in the factory module (`lle` false); in its LLE module (`lle` true) the
/// packages' `dsp-lle` ([`LLE_FEATURED`]) and no translator browser executor.
fn factory_graph_wrong(names: &[&str], left_out: &[String], lle: bool) -> Option<&'static str> {
    if names.iter().any(|n| GUI_STACK.contains(n)) {
        return Some("FAILED: the factory's modules may link no GUI crate");
    }
    if !names.contains(&"ngfxe-emu-factory") || !names.contains(&"ngfxe-emu-session") {
        return Some("FAILED: the factory and the session its stages run are not in the factory's module");
    }
    if left_out
        .iter()
        .any(|e| is_pc(e) || e.ends_with(&format!("/{NAMES_FEATURE}")))
    {
        return Some("FAILED: the factory's modules hold no virtual PC and no field names");
    }
    if !lle {
        return left_out.iter().any(|e| is_lle(e)).then_some(
            "FAILED: the factory module every build under the stand-in loads leaves LLE mode out: it is the factory's \
             LLE module's",
        );
    }
    if !lle_featured(left_out) {
        return Some("FAILED: LLE mode is not whole in the factory's LLE module (its crates and the models' parts)");
    }
    names.contains(&XLAT_EXECUTOR).then_some(
        "FAILED: the factory's LLE module interprets the DSP's code: the translator's browser executor is the core's LLE \
         module's",
    )
}

/// Every module's graph checked.
pub(super) fn check_graphs(root: &Path) -> Result<bool> {
    let mut cores_ok = true;
    for (features, lle, family, what) in [
        (&[][..], false, None, "the core's graph (ngfxe-app-driver)"),
        (
            LLE_FEATURES,
            true,
            None,
            "the LLE module's graph (ngfxe-app-driver, dsp-lle)",
        ),
        (
            TIKU_FEATURES,
            true,
            Some("TIKU"),
            "the TIKU machine module's graph (ngfxe-app-driver, tiku, dsp-lle)",
        ),
        (
            WD2_FEATURES,
            true,
            Some("WD2"),
            "the WD2 machine module's graph (ngfxe-app-driver, wd2, dsp-lle)",
        ),
        (
            UPP_OMAP1_FEATURES,
            true,
            Some("UPP-OMAP1"),
            "the UPP-OMAP1 machine module's graph (ngfxe-app-driver, upp-omap1, dsp-lle)",
        ),
    ] {
        let graph = wasm_graph(root, "ngfxe-app-driver", features)?;
        let names: Vec<&str> = {
            let mut v: Vec<&str> = graph.iter().map(|(n, _)| n.as_str()).collect();
            v.dedup();
            v
        };
        let egui: Vec<&str> = names.iter().copied().filter(|n| GUI_STACK.contains(n)).collect();
        let left_out = left_out_found(&graph);
        let wrong = core_graph_wrong(&names, &left_out, lle, opener_readers(family))
            .map(str::to_owned)
            .or_else(|| family_wrong(&names, family));
        cores_ok &= wrong.is_none();
        let held: Vec<&str> = left_out
            .iter()
            .map(String::as_str)
            .filter(|e| !lle || !is_lle(e))
            .collect();
        println!(
            "web: {what}: {} crates, the session in it, {}, {} ({})",
            names.len(),
            if egui.is_empty() {
                "no GUI crate".to_owned()
            } else {
                format!("a GUI crate in it: {}", egui.join(", "))
            },
            match (lle, held.is_empty()) {
                (false, true) => "no LLE mode, field names nor virtual PC".to_owned(),
                (true, true) => "LLE mode, no field names nor virtual PC".to_owned(),
                (_, false) => format!("in it, which the module leaves out: {}", held.join(", ")),
            },
            wrong.unwrap_or_else(|| match (lle, family) {
                (_, Some(f)) => format!("ok: the {f} family's node crate in the {f} module alone"),
                (true, None) => "ok: LLE mode in the LLE module alone".to_owned(),
                (false, None) => "ok: the machine module every visitor loads".to_owned(),
            })
        );
    }
    // the PC's own module: the PC's engines and the install flow — no session nor machine (the other module's), no GUI
    // crate
    let pc_graph = wasm_graph(root, "ngfxe-web-pc", PC_FEATURES)?;
    let pc_names: Vec<&str> = pc_graph.iter().map(|(n, _)| n.as_str()).collect();
    let pc_egui: Vec<&str> = pc_names.iter().copied().filter(|n| GUI_STACK.contains(n)).collect();
    let machine_in: Vec<&str> = pc_names
        .iter()
        .copied()
        .filter(|n| NOT_IN_PC.contains(n) || reads_files(n))
        .collect();
    let pc_ok = pc_egui.is_empty() && machine_in.is_empty() && pc_names.contains(&"ngfxe-pc");
    println!(
        "web: the PC module's graph (ngfxe-web-pc): {} crates, the PC's engines in it, {} ({})",
        pc_names.len(),
        if pc_egui.is_empty() && machine_in.is_empty() {
            "no session, machine nor GUI crate".to_owned()
        } else {
            format!(
                "in it, which it leaves out: {}",
                [pc_egui, machine_in].concat().join(", ")
            )
        },
        if pc_ok {
            "ok"
        } else if !pc_names.contains(&"ngfxe-pc") {
            "FAILED: the PC's engines are not in the PC module's graph"
        } else {
            "FAILED: the PC module holds the PC alone: the machine is the other module's"
        }
    );
    // the factory's own module: the factory and the session its stages run — no GUI crate, no PC, no
    // LLE; and its LLE module: the same with LLE mode, the DSP's code interpreted
    let mut factory_ok = true;
    for (features, lle, family, what) in [
        (&[][..], false, None, "the factory module's graph (ngfxe-web-factory)"),
        (
            FACTORY_LLE_FEATURES,
            true,
            None,
            "the factory's LLE module's graph (ngfxe-web-factory, dsp-lle)",
        ),
        (
            FACTORY_TIKU_FEATURES,
            true,
            Some("TIKU"),
            "the TIKU factory module's graph (ngfxe-web-factory, tiku, dsp-lle)",
        ),
        (
            FACTORY_WD2_FEATURES,
            true,
            Some("WD2"),
            "the WD2 factory module's graph (ngfxe-web-factory, wd2, dsp-lle)",
        ),
        (
            FACTORY_UPP_OMAP1_FEATURES,
            true,
            Some("UPP-OMAP1"),
            "the UPP-OMAP1 factory module's graph (ngfxe-web-factory, upp-omap1, dsp-lle)",
        ),
    ] {
        let graph = wasm_graph(root, "ngfxe-web-factory", features)?;
        let mut names: Vec<&str> = graph.iter().map(|(n, _)| n.as_str()).collect();
        names.dedup();
        let egui: Vec<&str> = names.iter().copied().filter(|n| GUI_STACK.contains(n)).collect();
        let left_out = left_out_found(&graph);
        let wrong = factory_graph_wrong(&names, &left_out, lle)
            .map(str::to_owned)
            .or_else(|| family_wrong(&names, family));
        factory_ok &= wrong.is_none();
        let held: Vec<&str> = left_out
            .iter()
            .map(String::as_str)
            .chain(egui)
            .filter(|e| !lle || !is_lle(e))
            .collect();
        println!(
            "web: {what}: {} crates, the factory and the session in it, {} ({})",
            names.len(),
            match (lle, held.is_empty()) {
                (false, true) => "no GUI crate, LLE mode, field names nor virtual PC".to_owned(),
                (true, true) =>
                    "LLE mode (the DSP's code interpreted), no GUI crate, field names nor virtual PC".to_owned(),
                (_, false) => format!("in it, which it leaves out: {}", held.join(", ")),
            },
            wrong.unwrap_or_else(|| match (lle, family) {
                (_, Some(f)) => format!("ok: the DSP's code interpreted, the {f} family's node crate in it alone"),
                (true, None) => "ok: the DSP's code interpreted".to_owned(),
                (false, None) => "ok: no LLE mode".to_owned(),
            })
        );
    }
    let sounds_ok = check_sounds_graph(root)?;
    let files_ok = check_files_graph(root)?;
    let preview_ok = check_preview_graph(root)?;
    let studio_ok = check_studio_graphs(root)?;
    let _ = std::io::stdout().flush();
    Ok(cores_ok && pc_ok && factory_ok && sounds_ok && files_ok && preview_ok && studio_ok)
}

/// The decoder of the built-in sounds: the sounds module's alone — the machine modules' sounds come from the worker's
/// sounds layer, decoded there.
const DECODER_CRATES: &[&str] = &["ropus"];

/// The sounds module: the set and its decoder, no session, machine or GUI crate.
fn check_sounds_graph(root: &Path) -> Result<bool> {
    let graph = wasm_graph(root, "ngfxe-web-sounds", &[])?;
    let names: Vec<&str> = graph.iter().map(|(n, _)| n.as_str()).collect();
    let wrong: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| GUI_STACK.contains(n) || NOT_IN_PC.contains(n))
        .collect();
    let whole = names.contains(&"ngfxe-sounds") && DECODER_CRATES.iter().all(|c| names.contains(c));
    let ok = wrong.is_empty() && whole;
    println!(
        "web: the sounds module's graph (ngfxe-web-sounds): {} crates, the set and its decoder in it, {} ({})",
        names.len(),
        if wrong.is_empty() {
            "no session, machine nor GUI crate".to_owned()
        } else {
            format!("in it, which it leaves out: {}", wrong.join(", "))
        },
        if ok {
            "ok"
        } else if !whole {
            "FAILED: the set and its decoder are not in the sounds module's graph"
        } else {
            "FAILED: the sounds module holds the decoder alone: the machine is the core's module's"
        }
    );
    Ok(ok)
}

/// Whether `crate_name` is a reader of a phone's files: the files module's (and the firmware studio's engine's) alone.
fn reads_files(crate_name: &str) -> bool {
    matches!(crate_name, "ngfxe-app-files" | "ngfxe-fw-media") || crate_name.starts_with("ngfxe-fmt-")
}

/// What reads a store's older copies and deleted files: the firmware studio's alone.
const ANALYSIS_FEATURE: &str = "analysis";

/// The files module: the readers and the apps' policy over them, no session, machine or GUI crate, and nothing that
/// reads deleted files.
fn check_files_graph(root: &Path) -> Result<bool> {
    let graph = wasm_graph(root, "ngfxe-web-files", &[])?;
    let mut names: Vec<&str> = graph.iter().map(|(n, _)| n.as_str()).collect();
    names.dedup();
    let wrong: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| GUI_STACK.contains(n) || NOT_IN_PC.contains(n))
        .collect();
    let deleted = graph
        .iter()
        .any(|(n, fs)| n == "ngfxe-fw-media" && fs.iter().any(|f| f == ANALYSIS_FEATURE));
    let whole = names.contains(&"ngfxe-app-files");
    let ok = wrong.is_empty() && whole && !deleted;
    println!(
        "web: the files module's graph (ngfxe-web-files): {} crates, the readers of a phone's files in it, {} ({})",
        names.len(),
        if wrong.is_empty() {
            "no session, machine nor GUI crate".to_owned()
        } else {
            format!("in it, which it leaves out: {}", wrong.join(", "))
        },
        if ok {
            "ok"
        } else if deleted {
            "FAILED: deleted files are the firmware studio's alone"
        } else if !whole {
            "FAILED: the readers are not in the files module's graph"
        } else {
            "FAILED: the files module holds the readers alone: the machine is the core's module's"
        }
    );
    Ok(ok)
}

/// The preview module: the picture decoders over base crates alone (both products' pages have it), so of the workspace
/// nothing else is in its graph.
fn check_preview_graph(root: &Path) -> Result<bool> {
    const OURS: [&str; 6] = [
        "ngfxe-web-preview",
        "ngfxe-media-image",
        "ngfxe-media",
        "ngfxe-zip",
        "ngfxe-digest",
        "ngfxe-bytes",
    ];
    let graph = wasm_graph(root, "ngfxe-web-preview", &[])?;
    let mut names: Vec<&str> = graph.iter().map(|(n, _)| n.as_str()).collect();
    names.dedup();
    let wrong: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| n.starts_with("ngfxe-") && !OURS.contains(n))
        .collect();
    let ok = wrong.is_empty() && names.contains(&"ngfxe-media-image");
    println!(
        "web: the preview module's graph (ngfxe-web-preview): {} crates, the picture decoders in it, {} ({})",
        names.len(),
        if wrong.is_empty() {
            "base crates alone".to_owned()
        } else {
            format!("in it, which it leaves out: {}", wrong.join(", "))
        },
        if ok {
            "ok"
        } else {
            "FAILED: the preview module holds the decoders over base crates, for every product's pages"
        }
    );
    Ok(ok)
}

/// What the firmware studio's core links of the workspace: the protocol, and the kinds of a phone's files it names with what
/// that crate rests on.
const STUDIO_CORE: &[&str] = &[
    "ngfxe-fw-proto",
    "ngfxe-media",
    "ngfxe-bytes",
    "ngfxe-digest",
    "ngfxe-zip",
];

/// The firmware studio's modules: the core links the protocol and no reader ([`STUDIO_CORE`]: it never parses firmware); the
/// engine links the tools track and the layers the tools-track rule allows; neither links a GUI crate.
fn check_studio_graphs(root: &Path) -> Result<bool> {
    let pol = policy::load(root)?;
    let allowed = |n: &str| {
        policy::name_matches(&pol.layers.tracks.tools, n)
            || pol
                .crates
                .get(n)
                .and_then(|v| v.first())
                .is_some_and(|l| pol.layers.tracks.tools_may.contains(l))
    };
    let mut ok = true;
    for (features, engine, what) in [
        (
            STUDIO_FEATURES,
            false,
            "the studio core's graph (ngfxe-fw-studio, no engine)",
        ),
        (
            STUDIO_ENGINE_FEATURES,
            true,
            "the studio engine's graph (ngfxe-fw-studio, engine)",
        ),
    ] {
        let graph = wasm_graph(root, "ngfxe-fw-studio", features)?;
        let mut ours: Vec<&str> = graph
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| n.starts_with("ngfxe-"))
            .collect();
        ours.dedup();
        let gui: Vec<&str> = graph
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| GUI_STACK.contains(n))
            .collect();
        let wrong: Vec<&str> = if engine {
            ours.iter().copied().filter(|n| !allowed(n)).collect()
        } else {
            ours.iter().copied().filter(|n| !STUDIO_CORE.contains(n)).collect()
        };
        let good = gui.is_empty() && wrong.is_empty() && (engine || ours.contains(&"ngfxe-fw-proto"));
        ok &= good;
        println!(
            "web: {what}: {} of the workspace ({}){} ({})",
            ours.len(),
            ours.join(", "),
            if gui.is_empty() {
                String::from(", no GUI crate")
            } else {
                format!(", a GUI crate: {}", gui.join(", "))
            },
            if good {
                "ok"
            } else if engine {
                "FAILED: the engine links the tools track and the tools-track rule's layers alone"
            } else {
                "FAILED: the studio's core links the protocol alone, never the engine"
            }
        );
    }
    Ok(ok)
}

/// What the PC's own module never links: the session and the machine — the core's module has them.
const NOT_IN_PC: &[&str] = &["ngfxe-emu-session", "ngfxe-emu-machine", "ngfxe-assembly"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_check_finds_lle_mode_the_field_names_and_the_pc_by_crate_and_by_feature() {
        // `cargo tree --format {p}|{f}`: a path package, a registry one, one twice, the package itself
        let tree = [
            r"ngfxe-app-driver v0.1.0 (D:\r\crates\ui\ngfxe-app-driver)|",
            r"ngfxe-emu-core v0.1.0 (D:\r\crates\emu\ngfxe-emu-core)|",
            "serde v1.0.228|alloc,default,derive,std",
            r"ngfxe-emu-core v0.1.0 (D:\r\crates\emu\ngfxe-emu-core)|",
            r"ngfxe-emu-session v0.1.0 (D:\r\crates\emu\ngfxe-emu-session)|",
        ]
        .join("\n");
        let graph = graph_of(&tree, "ngfxe-app-driver");
        assert_eq!(
            graph.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["ngfxe-emu-core", "ngfxe-emu-session", "serde"]
        );
        assert_eq!(graph[2].1, ["alloc", "default", "derive", "std"]);
        assert!(left_out_found(&graph).is_empty(), "the web module as it must be");
        // the native graph's features, or an LLE crate, are named
        let native = graph_of(
            &[
                r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle,schema-names",
                r"ngfxe-xlat v0.1.0 (D:\s)|",
                r"ngfxe-ip-lead3 v0.1.0 (D:\s)|",
            ]
            .join("\n"),
            "x",
        );
        assert_eq!(
            left_out_found(&native),
            ["ngfxe-xlat", "ngfxe-emu-core/dsp-lle", "ngfxe-emu-core/schema-names"]
        );
        assert!(!left_out_found(&native).iter().any(|e| is_pc(e)));
        // and the PC: its engines' crate, and the feature that hosts them, wherever it is on
        let pc = graph_of(
            &[
                r"ngfxe-hostlink v0.1.0 (D:\h)|virtual-pc",
                r"ngfxe-pc v0.1.0 (D:\p)|",
                r"ngfxe-some-host v0.1.0 (D:\w)|virtual-pc",
            ]
            .join("\n"),
            "x",
        );
        let found = left_out_found(&pc);
        assert_eq!(
            found,
            ["ngfxe-pc", "ngfxe-hostlink/virtual-pc", "ngfxe-some-host/virtual-pc"]
        );
        assert!(found.iter().all(|e| is_pc(e)), "each named as the PC's");
    }

    #[test]
    fn lle_mode_is_the_lle_modules_whole_and_the_machine_modules_not_at_all() {
        // The machine module every visitor loads has no LLE mode; the LLE module has all of it and nothing else the
        // machine module leaves out
        let of = |lines: &[&str]| {
            let g = graph_of(&lines.join("\n"), "ngfxe-app-driver");
            let names: Vec<String> = g.iter().map(|(n, _)| n.clone()).collect();
            (names, left_out_found(&g))
        };
        let wrong = |(names, left): &(Vec<String>, Vec<String>), lle: bool| {
            let n: Vec<&str> = names.iter().map(String::as_str).collect();
            core_graph_wrong(&n, left, lle, &[])
        };
        let session = r"ngfxe-emu-session v0.1.0 (D:\r)|";
        // the megacell's blocks are in every module (a build without LLE mode makes none)
        let hle = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
        ]);
        let lle = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat v0.1.0 (D:\r)|",
            r"ngfxe-xlat-arm v0.1.0 (D:\r)|",
            r"ngfxe-xlat-c55x v0.1.0 (D:\r)|",
            r"ngfxe-xlat-wasm v0.1.0 (D:\r)|",
            r"ngfxe-node-upp v0.1.0 (D:\r)|dsp-lle,mcu-xlat-wasm,xlat-wasm",
        ]);
        assert_eq!(wrong(&hle, false), None, "the machine module as it must be");
        assert_eq!(wrong(&lle, true), None, "the LLE module as it must be");
        assert!(
            wrong(&lle, false).is_some_and(|w| w.contains("LLE module's")),
            "LLE mode in the machine module"
        );
        assert!(
            wrong(&hle, true).is_some_and(|w| w.contains("not whole")),
            "no LLE mode in the LLE module"
        );
        let half = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
        ]);
        assert!(wrong(&half, true).is_some(), "the translators missing");
        let no_agent = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat v0.1.0 (D:\r)|",
            r"ngfxe-xlat-arm v0.1.0 (D:\r)|",
            r"ngfxe-xlat-c55x v0.1.0 (D:\r)|",
            r"ngfxe-xlat-wasm v0.1.0 (D:\r)|",
        ]);
        assert!(
            wrong(&no_agent, true).is_some_and(|w| w.contains("not whole")),
            "the subsystem's agent missing from the LLE module"
        );
        // The DSP translator and its browser executor are the LLE module's, on by default there
        let interpreted = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
        ]);
        assert!(
            wrong(&interpreted, true).is_some_and(|w| w.contains("not whole")),
            "the translator missing from the LLE module"
        );
        let translator = of(&[session, r"ngfxe-xlat-wasm v0.1.0 (D:\r)|"]);
        assert!(
            wrong(&translator, false).is_some_and(|w| w.contains("LLE module's")),
            "the translator in the machine module"
        );
        // the MCU's translator is the LLE module's too
        let no_mcu = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat v0.1.0 (D:\r)|",
            r"ngfxe-xlat-c55x v0.1.0 (D:\r)|",
            r"ngfxe-xlat-wasm v0.1.0 (D:\r)|",
        ]);
        assert!(
            wrong(&no_mcu, true).is_some_and(|w| w.contains("not whole")),
            "the MCU's translator missing from the LLE module"
        );
        let mcu = of(&[session, r"ngfxe-xlat-arm v0.1.0 (D:\r)|"]);
        assert!(
            wrong(&mcu, false).is_some_and(|w| w.contains("LLE module's")),
            "the MCU's translator in the machine module"
        );
        // the field names and the PC stay out of both
        let names = of(&[
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle,schema-names",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat v0.1.0 (D:\r)|",
            r"ngfxe-xlat-c55x v0.1.0 (D:\r)|",
            r"ngfxe-xlat-wasm v0.1.0 (D:\r)|",
        ]);
        assert!(wrong(&names, true).is_some_and(|w| w.contains("field names")));
        let pc = of(&[session, r"ngfxe-pc v0.1.0 (D:\p)|"]);
        assert!(wrong(&pc, false).is_some_and(|w| w.contains("PC")));
        assert!(
            wrong(&of(&[r"ngfxe-emu-core v0.1.0 (D:\r)|"]), false).is_some(),
            "no session"
        );
        assert!(wrong(&of(&[session, "egui v0.33.0|default"]), false).is_some(), "egui");
    }

    #[test]
    fn lle_mode_is_interpreted_in_the_factory_lle_module_and_absent_from_the_factory_module() {
        // The factory module a build under the stand-in loads has no LLE mode; the factory's LLE module has the LLE's
        // crates and the models' parts, and not the translator's browser executor
        let of = |lines: &[&str]| {
            let g = graph_of(&lines.join("\n"), "ngfxe-web-factory");
            let names: Vec<String> = g.iter().map(|(n, _)| n.clone()).collect();
            (names, left_out_found(&g))
        };
        let wrong = |(names, left): &(Vec<String>, Vec<String>), lle: bool| {
            let n: Vec<&str> = names.iter().map(String::as_str).collect();
            factory_graph_wrong(&n, left, lle)
        };
        let factory = r"ngfxe-emu-factory v0.1.0 (D:\r)|";
        let session = r"ngfxe-emu-session v0.1.0 (D:\r)|";
        let hle = of(&[
            factory,
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
        ]);
        let lle = of(&[
            factory,
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat v0.1.0 (D:\r)|",
            r"ngfxe-xlat-c55x v0.1.0 (D:\r)|",
            r"ngfxe-node-upp v0.1.0 (D:\r)|dsp-lle",
        ]);
        assert_eq!(wrong(&hle, false), None, "the factory module as it must be");
        assert_eq!(wrong(&lle, true), None, "the factory's LLE module as it must be");
        assert!(
            wrong(&lle, false).is_some_and(|w| w.contains("factory's LLE module's")),
            "LLE mode in the factory module"
        );
        assert!(
            wrong(&hle, true).is_some_and(|w| w.contains("not whole")),
            "no LLE mode in the factory's LLE module"
        );
        let translated = of(&[
            factory,
            session,
            r"ngfxe-emu-core v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-subsys-lead3 v0.1.0 (D:\r)|dsp-lle",
            r"ngfxe-ip-lead3 v0.1.0 (D:\r)|",
            r"ngfxe-xlat-wasm v0.1.0 (D:\r)|",
        ]);
        assert!(
            wrong(&translated, true).is_some_and(|w| w.contains("interprets")),
            "the translator's browser executor in the factory's LLE module"
        );
        let pc = of(&[factory, session, r"ngfxe-hostlink v0.1.0 (D:\h)|virtual-pc"]);
        assert!(wrong(&pc, false).is_some_and(|w| w.contains("virtual PC")));
        assert!(wrong(&pc, true).is_some_and(|w| w.contains("virtual PC")));
        assert!(wrong(&of(&[session]), false).is_some(), "no factory");
        assert!(
            wrong(&of(&[factory, session, "egui v0.33.0|default"]), true).is_some(),
            "egui"
        );
    }

    #[test]
    fn a_family_s_machine_module_holds_the_readers_of_its_opener_alone() {
        let wd2 = [
            "ngfxe-emu-session",
            "ngfxe-node-wd2",
            "ngfxe-fw-facade",
            "ngfxe-fmt-symbian",
            "ngfxe-fw-media",
        ];
        assert_eq!(
            core_graph_wrong(&wd2, &[], false, opener_readers(Some("WD2"))),
            None,
            "the WD2 opener's readers in the WD2 module"
        );
        assert!(
            core_graph_wrong(&wd2, &[], false, opener_readers(Some("TIKU")))
                .is_some_and(|w| w.contains("files module's worker")),
            "the same readers in another module"
        );
        let files = [wd2.as_slice(), &["ngfxe-app-files"]].concat();
        assert!(
            core_graph_wrong(&files, &[], false, opener_readers(Some("WD2")))
                .is_some_and(|w| w.contains("files module's worker")),
            "the files module's own reader in the WD2 module"
        );
    }

    #[test]
    fn each_family_s_node_crate_is_its_modules_alone() {
        let upp = ["ngfxe-emu-session", "ngfxe-node-upp"];
        let tiku = ["ngfxe-emu-session", "ngfxe-node-upp", "ngfxe-node-tiku"];
        let wd2 = ["ngfxe-emu-session", "ngfxe-node-upp", "ngfxe-node-wd2"];
        assert_eq!(family_wrong(&upp, None), None, "today's modules as they must be");
        assert_eq!(
            family_wrong(&tiku, Some("TIKU")),
            None,
            "the TIKU modules as they must be"
        );
        assert_eq!(family_wrong(&wd2, Some("WD2")), None, "the WD2 modules as they must be");
        let two = ["ngfxe-emu-session", "ngfxe-node-upp", "ngfxe-node-omap1"];
        assert_eq!(
            family_wrong(&two, Some("UPP-OMAP1")),
            None,
            "the UPP-OMAP1 modules as they must be"
        );
        assert!(
            family_wrong(&two, None).is_some_and(|w| w.contains("UPP-OMAP1 family's node crate")),
            "the application engine in a UPP module"
        );
        assert!(
            family_wrong(&tiku, None).is_some_and(|w| w.contains("TIKU family's node crate") && w.contains("alone")),
            "in a UPP module"
        );
        assert!(
            family_wrong(&wd2, Some("TIKU")).is_some_and(|w| w.contains("lacks")),
            "missing from its module"
        );
        assert!(
            family_wrong(&[tiku.as_slice(), &["ngfxe-node-wd2"]].concat(), Some("TIKU"))
                .is_some_and(|w| w.contains("WD2 family's node crate")),
            "the other family's in a module"
        );
    }
}
