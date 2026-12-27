// SPDX-License-Identifier: MPL-2.0

//! `web`, `web build` and the default tier's step: the build's parts in order (the modules, the pages, the skins and
//! the sounds), the stamp's inputs, and the gate's notes over a build.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::graph::{check_graphs, wasm_graph};
use super::manifest::Manifest;
use super::modules::MODULES;
use super::pages::html_app;
use super::size::size;
use super::staging::{copy_skins, copy_sounds};
use super::wasm_build::{Tools, build_module};
use crate::util::{process::clean, process::merged, report::Report, tree::validate_dir};

pub(super) const USAGE: &str = "usage: cargo xtask web [build|size] [--out DIR] [--no-opt] [--themes default|all] \
                                [--diag]\n       cargo xtask web pages --from DIR --out DIR [--themes default|all] \
                                [--diag] [--allow-unoptimised] [--allow-named]\n       cargo xtask web same-modules \
                                DIR DIR";

/// The variable the web app's build reads its diagnostics collector's switch from (`--diag`: `on`; else empty, the
/// shape's own: `src/emulator/apps/ngfxe-app-ui/build/diag.ts`'s `diagOn`).
pub(super) const DIAG_VARIABLE: &str = "NGFXE_UI_DIAG";

/// The variable the web app's build reads the folder of the skin packages laid beside its page from: the page asks each
/// package's files with a sum of their bytes (`src/emulator/apps/ngfxe-app-ui/build/skins.ts`).
pub(super) const SKINS_VARIABLE: &str = "NGFXE_UI_SKINS";

/// The UI themes a build carries: the default alone (a release's) or every one (a development build's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Themes {
    Default,
    All,
}

impl Themes {
    /// The variable the pages' builds read the shape from (`@ngfxe/ui-tokens`'s Vite plugin).
    pub(super) const VARIABLE: &'static str = "NGFXE_UI_THEMES";

    pub(super) fn parse(s: &str) -> Result<Self> {
        match s {
            "default" => Ok(Self::Default),
            "all" => Ok(Self::All),
            other => bail!("web: --themes {other}: the shapes are default (a release's) and all\n{USAGE}"),
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::All => "all",
        }
    }
}

/// What `build` did, for `size`: each module as wasm-bindgen left it (kept for `size` alone, which measures it where
/// wasm-opt then changed it) and the size of cargo's `.wasm`, by file.
#[derive(Default)]
pub(super) struct Built {
    pub(super) bound: Vec<(String, Option<Vec<u8>>, u64)>,
    pub(super) wasm_opt: Option<String>,
    pub(super) graphs_ok: bool,
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.first().map(String::as_str) {
        Some("pages") => return super::reuse::pages_command(root, &rest[1..]),
        Some("same-modules") => return super::reuse::same_modules_command(&rest[1..]),
        _ => {}
    }
    let mut out = root.join(crate::checks::host_paths::DEFAULT_OUT);
    let mut optimise = true;
    let mut themes = Themes::Default;
    let mut diag = false;
    let mut what = "all";
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "build" | "size" if what == "all" => what = if a == "build" { "build" } else { "size" },
            "--out" => out = PathBuf::from(it.next().context(USAGE)?),
            "--no-opt" => optimise = false,
            "--themes" => themes = Themes::parse(it.next().context(USAGE)?)?,
            "--diag" => diag = true,
            other => bail!("web: unknown option `{other}`\n{USAGE}"),
        }
    }
    let built = if what == "size" {
        None
    } else {
        // the modules as wasm-bindgen left them are kept only where `size` follows
        Some(build(root, &out, optimise, themes, diag, what == "all")?)
    };
    if what == "build" {
        return Ok(built.is_some_and(|b| b.graphs_ok));
    }
    size(&out, built.as_ref())
}

/// A full build into `out`: its module phase (`keep`: each module as wasm-bindgen left it kept, for `size`), then its
/// pages phase.
pub(super) fn build(root: &Path, out: &Path, optimise: bool, themes: Themes, diag: bool, keep: bool) -> Result<Built> {
    let built = module_phase(root, out, optimise, keep)?;
    pages_phase(root, out, themes, diag)?;
    Ok(built)
}

/// **The module phase**: the graphs checked, the tools found (wasm-opt held to its pin), each module built into `out`
/// by the pipeline and its committed declarations held to its exports, and the module manifest written beside them
/// ([`super::manifest`]).
fn module_phase(root: &Path, out: &Path, optimise: bool, keep: bool) -> Result<Built> {
    let target = crate::util::workspace::target_dir(root)?;
    let mut built = Built {
        graphs_ok: check_graphs(root)?,
        ..Built::default()
    };
    let tools = Tools::find(root, &target, optimise)?;
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    println!("web: wasm-bindgen {} ({})", tools.version, tools.bindgen.display());
    // the wasm-opt found, held to its pin: anything but the release's own program is named, and fails the firmware
    // profile before any module is built
    let (line, named) = tools.wasm_opt_check.line(tools.wasm_opt.as_ref());
    println!("web: {line}");
    refuse_unchecked(named, ngfxe_host::roots::require_inputs())?;
    built.wasm_opt = tools.wasm_opt.as_ref().map(|(_, v)| v.clone());
    let mut drifted = Vec::new();
    for m in &MODULES {
        let made = build_module(root, &target, &m.module, out, &tools).context("web")?;
        built.bound.push((
            format!("{}_bg.wasm", m.module.out_name),
            keep.then_some(made.bound),
            made.cargo_raw,
        ));
        // the module's committed declarations held to its exports (`super::dts`)
        let committed = root.join(m.wasm_dir).join(format!("{}.d.ts", m.module.out_name));
        let scratch = target.join("web-dts").join(m.module.out_name);
        drifted.extend(super::dts::drift(
            &tools.bindgen,
            &made.input,
            m.module.out_name,
            &scratch,
            &committed,
        )?);
    }
    if !drifted.is_empty() {
        for d in &drifted {
            println!("web: {d}");
        }
        bail!(
            "web: {} difference(s) between the modules' exports and their committed declarations (above)",
            drifted.len()
        );
    }
    println!("web: the {} modules' declarations hold their exports", MODULES.len());
    let manifest = Manifest::of(out, &tools)?;
    manifest.write(out)?;
    println!(
        "web: the modules' manifest beside them: {} ({} files, each by its SHA-256)",
        super::manifest::FILE,
        manifest.files.len()
    );
    Ok(built)
}

/// **The pages phase**, one for a full build and a pages-only one (`web pages`, [`super::reuse`]): the skin packages
/// and the sounds from the tree, the pages over the modules in `out` in the asked shape ([`html_app`]), the host-path
/// check over everything in `out`, and the stamp.
pub(super) fn pages_phase(root: &Path, out: &Path, themes: Themes, diag: bool) -> Result<()> {
    copy_skins(root, out)?;
    copy_sounds(root, out)?;
    html_app(root, out, themes, diag)?;
    // nothing of the build machine's paths in what the build made (`crate::checks::host_paths`)
    if !crate::checks::host_paths::check("web", root, &[out.to_path_buf()])? {
        bail!("web: the build keeps the build machine's paths (above): it is not for others");
    }
    // the stamp: the GUI suites refuse a build another tree made; a tree that is not a git work tree (the local
    // stack's image) is not stamped, and no suite takes it
    if root.join(".git").exists() {
        let inputs = stamp_inputs(root)?;
        let tree =
            ngfxe_testkit::web_stamp::write(out, root, &inputs).map_err(|e| anyhow::anyhow!("web: the stamp: {e}"))?;
        println!(
            "web: stamped {} ({}: {} inputs, {}…)",
            ngfxe_testkit::web_stamp::FILE,
            ngfxe_testkit::web_stamp::SCHEMA,
            inputs.len(),
            &tree[..12]
        );
    } else {
        let _ = std::fs::remove_file(out.join(ngfxe_testkit::web_stamp::FILE));
        println!(
            "web: not stamped: {} is no git work tree (the GUI suites take no such build)",
            root.display()
        );
    }
    println!("web: built into {}", out.display());
    Ok(())
}

/// The build refused where its wasm-opt is the named outcome (`named`: not the pinned release's own program, where one
/// was asked for) and `require` (`NGFXE_REQUIRE_CORPUS`, the firmware profile): there the gate builds the optimised
/// kind of module that ships, or fails. Elsewhere the named line alone says it.
fn refuse_unchecked(named: bool, require: bool) -> Result<()> {
    if named && require {
        bail!(
            "web: no checked wasm-opt (above), and {} is set: the firmware profile builds the optimised kind of module \
             that ships, or fails",
            ngfxe_host::roots::REQUIRE_INPUTS_VAR
        );
    }
    Ok(())
}

/// What a web build is made from besides the workspace crates its modules link: the UI packages, the core, the UI kit,
/// the locks and the toolchain, the data it copies, the local environment it renders, and the assets (a submodule,
/// stamped by its own working tree: the skins the cores compile in and the pages copy, and the sounds).
const STAMP_INPUTS: [&str; 16] = [
    "src/emulator/apps/ngfxe-app-ui",
    "src/firmware-tools/apps/ngfxe-fw-studio-ui",
    "src/emulator/libs/app/ngfxe-core",
    "src/shared/libs/host/ngfxe-host-web",
    "src/firmware-tools/libs/facade/ngfxe-fw-studio-client",
    "src/shared/libs/ui/ngfxe-ui-kit",
    "src/shared/libs/ui/ngfxe-preview",
    "package.json",
    "package-lock.json",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    "data",
    "deploy/env",
    "modules/ngfxe-assets",
];

/// The build's inputs (`ngfxe_testkit::web_stamp`): [`STAMP_INPUTS`] and the folder of every workspace crate a module
/// links for wasm32, the modules' own among them.
fn stamp_inputs(root: &Path) -> Result<Vec<String>> {
    let mut names: std::collections::BTreeSet<String> = MODULES.iter().map(|m| m.module.package.to_owned()).collect();
    for m in &MODULES {
        for (n, _) in wasm_graph(root, m.module.package, m.module.features)? {
            names.insert(n);
        }
    }
    let ws = crate::util::workspace::load(root)?;
    let mut inputs: std::collections::BTreeSet<String> = ws
        .members
        .iter()
        .filter(|m| names.contains(&m.name))
        .map(|m| m.dir.clone())
        .collect();
    inputs.extend(STAMP_INPUTS.iter().map(|s| (*s).to_owned()));
    Ok(inputs.into_iter().collect())
}

/// Whether the gate's report notes a line of `web`'s output (without its `web: `): a module's size line (matched by
/// [`MODULES`]' labels), any graph's line, the skin packages', an app's and wasm-opt's.
fn noted(line: &str) -> bool {
    MODULES.iter().any(|m| line.starts_with(m.label))
        || line.contains("'s graph (")
        || line.starts_with("the skin packages")
        || line.starts_with("the app `")
        || line.contains("wasm-opt")
}

/// The `default` tier's step: this command in a child process into `target/validate/web/`, its output in
/// `target/validate/web.log`; the size and graph lines become the report's notes.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    let mut r = Report::new("web");
    let exe = std::env::current_exe().context("cannot locate the xtask binary")?;
    let validate = validate_dir(root);
    std::fs::create_dir_all(&validate).with_context(|| format!("cannot create {}", validate.display()))?;
    let log = validate.join("web.log");
    let out = clean(exe)
        .arg("web")
        .arg("--out")
        .arg(validate.join("web"))
        .current_dir(root)
        .output()
        .context("cannot run xtask web")?;
    let text = merged(&out);
    std::fs::write(&log, &text).with_context(|| format!("cannot write {}", log.display()))?;
    for l in text.lines() {
        if let Some(n) = l.strip_prefix("web: ")
            && noted(n)
        {
            r.note(n.to_owned());
        }
    }
    if !out.status.success() {
        r.fail(format!("cargo xtask web failed: see {}", log.display()));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::web::modules::MODULES;

    /// The themes' shapes are the two the pages' Vite plugin reads, a release's unless asked.
    #[test]
    fn the_themes_shapes() {
        assert_eq!(Themes::parse("default").expect("a shape"), Themes::Default);
        assert_eq!(Themes::parse("all").expect("a shape"), Themes::All);
        assert!(Themes::parse("odd").is_err());
        assert_eq!(Themes::All.as_str(), "all");
        assert_eq!(Themes::VARIABLE, "NGFXE_UI_THEMES");
        // the plugin reads the same variable and the same two words
        let vite = std::fs::read_to_string(
            crate::util::tree::repo_root().join("src/shared/libs/ui/ngfxe-ui-tokens/src/vite.ts"),
        )
        .expect("the themes' Vite plugin");
        assert!(vite.contains(r#"THEMES_VARIABLE = "NGFXE_UI_THEMES""#));
        assert!(vite.contains(r#"v === "default" || v === "all""#));
    }

    /// The assets are an input of the stamp, the folder that holds the skins the cores compile in and the pages copy
    /// and the sounds the pages copy, a submodule of its own: a skin or a sound changed makes a build stale. Read from
    /// `.gitmodules`, which every copy of the tree holds: the Linux leg's copy is one git work tree, with no `.git` of
    /// the submodule's own.
    #[test]
    fn the_stamp_takes_the_assets() {
        let root = crate::util::tree::repo_root();
        let gitmodules = std::fs::read_to_string(root.join(".gitmodules")).expect(".gitmodules");
        for dir in [crate::checks::skins::DIR, ngfxe_sounds::DIR] {
            let input = STAMP_INPUTS
                .iter()
                .find(|i| dir.starts_with(&format!("{i}/")))
                .unwrap_or_else(|| panic!("{dir}: in no input of the stamp"));
            assert!(
                gitmodules.lines().any(|l| l.trim() == format!("path = {input}")),
                "{input}: a submodule, stamped by its own working tree\n{gitmodules}"
            );
        }
    }

    /// A build without the checked wasm-opt goes on with its named line, and is refused under the firmware profile.
    #[test]
    fn an_unchecked_wasm_opt_fails_the_firmware_profile_alone() {
        assert!(refuse_unchecked(true, true).is_err());
        assert!(refuse_unchecked(true, false).is_ok());
        assert!(refuse_unchecked(false, true).is_ok());
        assert!(refuse_unchecked(false, false).is_ok());
    }

    /// The diagnostics collector's switch is the variable the app's build reads, and `on` the word it takes; `--diag`
    /// is a flag of `web` alone, taken anywhere among its options.
    #[test]
    fn the_diagnostics_switch() {
        assert_eq!(DIAG_VARIABLE, "NGFXE_UI_DIAG");
        let diag = std::fs::read_to_string(
            crate::util::tree::repo_root().join("src/emulator/apps/ngfxe-app-ui/build/diag.ts"),
        )
        .expect("the app's diagnostics plugin");
        assert!(diag.contains(r#"DIAG_VARIABLE = "NGFXE_UI_DIAG""#));
        assert!(diag.contains(r#"v === "on""#));
        assert!(USAGE.contains("[--diag]"));
    }

    /// The skin packages' folder is the variable the app's build reads.
    #[test]
    fn the_skins_folder_s_variable() {
        let skins = std::fs::read_to_string(
            crate::util::tree::repo_root().join("src/emulator/apps/ngfxe-app-ui/build/skins.ts"),
        )
        .expect("the app's sums of the skin packages");
        assert!(skins.contains(&format!("SKINS_VARIABLE = \"{SKINS_VARIABLE}\"")));
    }

    /// The gate notes each module's size line and each graph's line, as `size` and the graph check print them, and no
    /// other of the build's lines.
    #[test]
    fn the_gate_notes_every_modules_line_and_every_graphs() {
        for l in [
            "the machine module 922787 B brotli: within the 940000 B budget (loaded when a page runs a phone)",
            "the PC module 172308 B brotli: within its own 200000 B budget (loaded when a page first installs content)",
            "the sounds module 103000 B brotli: within its own 114000 B budget (loaded when a phone first needs)",
            "the sounds module's graph (ngfxe-web-sounds): 9 crates, the set and its decoder in it",
            "the files module 90000 B brotli: within its own 100000 B budget (run in a worker of its own when)",
            "the files module's graph (ngfxe-web-files): 60 crates, the readers of a phone's files in it",
            "the preview module 11300 B brotli: within its own 13000 B budget (run in a worker of its own when)",
            "the preview module's graph (ngfxe-web-preview): 12 crates, the picture decoders in it, base crates alone",
            "the LLE module 1417789 B brotli: within its own 1420000 B budget (loaded instead of)",
            "the factory module 1007059 B brotli: within its own 1066000 B budget (run in)",
            "the factory's LLE module 1263676 B brotli: within its own 1391000 B budget (loaded)",
            "the studio's core module 142107 B brotli: within its own 157000 B budget (the)",
            "the studio's engine module 442319 B brotli: OVER its own 485000 B budget (the)",
            "the core's graph (ngfxe-app-driver): 100 crates, the session in it, no GUI crate",
            "the LLE module's graph (ngfxe-app-driver, dsp-lle): 108 crates, the session in it, no GUI crate, LLE mode",
            "the PC module's graph (ngfxe-web-pc): 73 crates, the PC's engines in it",
            "the factory module's graph (ngfxe-web-factory): 153 crates, the factory and the session in it",
            "the factory's LLE module's graph (ngfxe-web-factory, dsp-lle): 160 crates, the factory and the session",
            "the studio core's graph (ngfxe-fw-studio, no engine): 1 of the workspace (ngfxe-fw-proto)",
            "the studio engine's graph (ngfxe-fw-studio, engine): 22 of the workspace (ngfxe-bytes)",
            "the skin packages (their pictures fetched when shown; outside the module): 7 files, 1508099 B",
            "the app `app` in out/app (`npm run preview` serves it at http://127.0.0.1:8431/app/; NGFXE_WEB_DIST=out)",
            "wasm-opt version 133 (version_133) (target/xtask-tools/binaryen-version_133/bin/wasm-opt): binaryen \
             version_133's own for linux-x86_64, checked by its SHA-256 (8f25e9fd5db0…)",
            "no checked wasm-opt version_133: these modules are not the optimised kind that ships (none found: \
             NGFXE_WASM_OPT, <target>/xtask-tools, PATH; sizes are before wasm-opt)",
            "--no-opt: sizes are before wasm-opt",
            "file   profile   raw   gzip -9   brotli 11   before wasm-opt (raw / br)   cargo's .wasm",
        ] {
            assert!(noted(l), "{l}");
        }
        for l in [
            "wasm-bindgen 0.2.128 (target/xtask-tools/wasm-bindgen-cli-0.2.128/bin/wasm-bindgen)",
            "the modules where their clients import them: src/emulator/libs/app/ngfxe-core/wasm/, \
             src/firmware-tools/libs/facade/ngfxe-fw-studio-client/wasm/",
            "the built-in sounds (each fetched when a phone first needs it; outside the modules and their budgets): 32 \
             files, 7797245 B",
            "ngfxe_web_core_bg.wasm   wasm-machine   3277138   1215270   922787",
            "gen ts: src/emulator/libs/app/ngfxe-core/src/generated: up to date",
            "built into out",
            "ok (out)",
        ] {
            assert!(!noted(l), "{l}");
        }
        // `size`'s line of a module begins with its label, whatever the table holds
        assert!(
            MODULES
                .iter()
                .all(|m| noted(&format!("{} 1 B brotli: within", m.label)))
        );
    }
}
