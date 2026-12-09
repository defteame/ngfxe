// SPDX-License-Identifier: MPL-2.0

//! A build's modules used again.
//!
//! **`web pages --from DIR --out DIR2`**, the pages-only form: DIR's modules (the table's files, copied, each held to
//! DIR's module manifest by its SHA-256) with this tree's pages in any shape (`--themes`, `--diag`), made by the pages
//! phase a full build runs ([`super::build::pages_phase`]), so the two forms cannot drift. Refused: a DIR without a
//! manifest, or whose modules another table or other tools made; a DIR whose stamp is not this tree's (another tree's
//! sources, or an edit since); an unoptimised DIR (no wasm-opt, or not the pinned release's own program) without
//! `--allow-unoptimised`, and a named one (`NGFXE_WASM_NAMES`, `NGFXE_WASM_NOINLINE`) without `--allow-named`; an
//! `--out` that is `--from`, or either inside the other.
//!
//! **`web same-modules DIR DIR2`**: the `.wasm` files under each build's `app/` and `studio/` — what `app stage`
//! deploys, the pages' own copies of the modules, named by their content — compared by SHA-256: the same files, the
//! same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::build::{Themes, USAGE, pages_phase};
use super::manifest::{self, Manifest};
use super::modules::MODULES;

/// The folders of a build that `app stage` deploys (`crate::ship::app`'s `stage`).
const DEPLOYED: [&str; 2] = ["app", "studio"];

/// What a pages-only build takes besides the optimised kind of modules that ships.
#[derive(Clone, Copy, Debug, Default)]
struct Allow {
    /// Modules no wasm-opt optimised, or not the pinned release's own program (`--allow-unoptimised`).
    unoptimised: bool,
    /// A named build's modules (`--allow-named`).
    named: bool,
}

/// `web pages`: the pages-only form (module docs).
pub(crate) fn pages_command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut from = None;
    let mut out = None;
    let mut themes = Themes::Default;
    let mut diag = false;
    let mut allow = Allow::default();
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--from" => from = Some(PathBuf::from(it.next().context(USAGE)?)),
            "--out" => out = Some(PathBuf::from(it.next().context(USAGE)?)),
            "--themes" => themes = Themes::parse(it.next().context(USAGE)?)?,
            "--diag" => diag = true,
            "--allow-unoptimised" => allow.unoptimised = true,
            "--allow-named" => allow.named = true,
            other => bail!("web pages: unknown option `{other}`\n{USAGE}"),
        }
    }
    let (Some(from), Some(out)) = (from, out) else {
        bail!(
            "web pages: --from DIR (a build's modules) and --out DIR (the pages-only build) are both needed\n{USAGE}"
        );
    };
    let m = Manifest::read(&from).context("web pages")?;
    let refused = refusals(
        &from,
        &out,
        &m,
        &super::wasm_build::locked_version(root, "wasm-bindgen")?,
        allow,
    );
    if !refused.is_empty() {
        for r in &refused {
            println!("web pages: refused: {r}");
        }
        bail!(
            "web pages: {} reason(s) not to take {}'s modules (above)",
            refused.len(),
            from.display()
        );
    }
    // the modules' sources: the build's stamp is this tree's as it is now
    ngfxe_testkit::web_stamp::check(&from, root).map_err(|e| anyhow::anyhow!("web pages: {e}"))?;
    take_modules(&from, &out, &m)?;
    println!(
        "web: the {} modules of {} ({} files, each held to its manifest by its SHA-256): {}",
        MODULES.len(),
        from.display(),
        m.files.len(),
        kind(&m)
    );
    pages_phase(root, &out, themes, diag)?;
    Ok(true)
}

/// The theme check's folder beside the gate's web build: the development shape over the same modules.
const THEMES_OUT: &str = "web-all";

/// The `default` tier's theme check, after its web build (`target/validate/web`): the development shape (`--themes
/// all`) made over the same modules by a pages-only build (`target/validate/web-all`), held by `@ngfxe/ui-tokens`'
/// `test/shapes.mjs` to differ from the build by the themes alone -- the check dev makes after a push, made before
/// landing. The build is taken whatever kind it is (a lane may have no checked wasm-opt): the check is the pages'. The
/// output of both in `target/validate/web-themes.log`.
pub(crate) fn themes_gate(root: &Path) -> Result<crate::util::report::Report> {
    use crate::util::process::{clean, merged};
    let mut r = crate::util::report::Report::new("web-themes");
    let validate = crate::util::tree::validate_dir(root);
    let (web, all) = (validate.join("web"), validate.join(THEMES_OUT));
    let log = validate.join("web-themes.log");
    let exe = std::env::current_exe().context("cannot locate the xtask binary")?;
    let pages = clean(&exe)
        .args([
            "web",
            "pages",
            "--themes",
            "all",
            "--allow-unoptimised",
            "--allow-named",
            "--from",
        ])
        .arg(&web)
        .arg("--out")
        .arg(&all)
        .current_dir(root)
        .output()
        .context("cannot run xtask web pages")?;
    let mut text = merged(&pages);
    if pages.status.success() {
        let shapes = clean("node")
            .arg("src/shared/libs/ui/ngfxe-ui-tokens/test/shapes.mjs")
            .arg(&web)
            .arg(&all)
            .current_dir(root)
            .output()
            .context("cannot run node")?;
        let said = merged(&shapes);
        if let Some(l) = said.lines().find(|l| l.starts_with("shapes: ok")) {
            r.note(l.to_owned());
        }
        if !shapes.status.success() {
            r.fail(format!(
                "the development shape differs beyond the themes: see {}",
                log.display()
            ));
        }
        text.push_str(&said);
    } else {
        r.fail(format!(
            "the development shape's pages-only build failed: see {}",
            log.display()
        ));
    }
    std::fs::write(&log, &text).with_context(|| format!("cannot write {}", log.display()))?;
    Ok(r)
}

/// Why a pages-only build from `from` into `out` of the modules `m` describes is refused, each in words (none: it goes
/// on; the stamp is checked apart); `wasm_bindgen` is the version `Cargo.lock` pins now.
fn refusals(from: &Path, out: &Path, m: &Manifest, wasm_bindgen: &str, allow: Allow) -> Vec<String> {
    let mut why = Vec::new();
    if inside(out, from) {
        why.push(format!(
            "--out {} is --from {} or inside it: the pages would be built over the build they take",
            out.display(),
            from.display()
        ));
    } else if inside(from, out) {
        why.push(format!(
            "--from {} is inside --out {}: the pages phase empties --out's folders",
            from.display(),
            out.display()
        ));
    }
    for r in m.other_recipe(wasm_bindgen) {
        why.push(format!(
            "{}'s modules were made otherwise than this tree makes them: {r}",
            from.display()
        ));
    }
    if !m.optimised() && !allow.unoptimised {
        why.push(match &m.wasm_opt {
            None => String::from(
                "its modules are not optimised (no wasm-opt ran): not the kind that ships (--allow-unoptimised takes them)",
            ),
            Some(o) => format!(
                "its modules were optimised by `{}`, not the pinned release's own program: not the kind that ships \
                 (--allow-unoptimised takes them)",
                o.version
            ),
        });
    }
    if m.named() && !allow.named {
        why.push(String::from(
            "its modules are a named build (NGFXE_WASM_NAMES or NGFXE_WASM_NOINLINE): larger, never shipped \
             (--allow-named takes them)",
        ));
    }
    why
}

/// The table's module files copied from `from` into `out`, each copy held to the manifest `m`, which is written
/// beside them.
fn take_modules(from: &Path, out: &Path, m: &Manifest) -> Result<()> {
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    for f in manifest::file_names() {
        std::fs::copy(from.join(&f), out.join(&f))
            .with_context(|| format!("cannot copy {f} from {}", from.display()))?;
    }
    let differ = m.differences(out);
    if !differ.is_empty() {
        for d in &differ {
            println!("web pages: {d}");
        }
        bail!(
            "web pages: {} module file(s) not as {}'s manifest says (above)",
            differ.len(),
            from.display()
        );
    }
    m.write(out)
}

/// The kind of modules `m` describes, in words.
fn kind(m: &Manifest) -> String {
    let opt = match &m.wasm_opt {
        Some(o) if o.checked => format!("optimised by {}, the pinned release's own", o.version),
        Some(o) => format!("optimised by {}, not the pinned release's own", o.version),
        None => String::from("not optimised"),
    };
    if m.named() { format!("{opt}, named") } else { opt }
}

/// `p` made absolute, its `.` and `..` resolved by their names and spelt with `/` (in any case on Windows), so one
/// folder is told inside another however each is written.
fn spelt(p: &Path) -> String {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut prefix = String::new();
    let mut parts: Vec<String> = Vec::new();
    for c in abs.components() {
        match c {
            Component::Prefix(x) => {
                x.as_os_str()
                    .to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .clone_into(&mut prefix);
            }
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(n) => parts.push(n.to_string_lossy().into_owned()),
        }
    }
    let s = format!("{prefix}/{}", parts.join("/"));
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// Whether `inner` is `outer` or a folder inside it.
fn inside(inner: &Path, outer: &Path) -> bool {
    let (i, o) = (spelt(inner), spelt(outer));
    i == o || i.starts_with(&format!("{}/", o.trim_end_matches('/')))
}

/// `web same-modules`: two builds' deployed modules compared (module docs).
pub(crate) fn same_modules_command(rest: &[String]) -> Result<bool> {
    let [a, b] = rest else {
        bail!("web same-modules: two builds' folders\n{USAGE}");
    };
    let (a, b) = (Path::new(a), Path::new(b));
    let left = deployed_modules(a)?;
    let right = deployed_modules(b)?;
    if left.is_empty() {
        bail!(
            "web same-modules: no .wasm file under {}'s {}/",
            a.display(),
            DEPLOYED.join("/ or ")
        );
    }
    let differ = compare(&left, &right, a, b);
    for d in &differ {
        println!("web same-modules: {d}");
    }
    if differ.is_empty() {
        println!(
            "web same-modules: the {} .wasm files under {}/ are the same in both, by SHA-256",
            left.len(),
            DEPLOYED.join("/ and ")
        );
    }
    Ok(differ.is_empty())
}

/// What differs between two builds' deployed modules (`a`'s `left`, `b`'s `right`), each in words.
fn compare(left: &BTreeMap<String, String>, right: &BTreeMap<String, String>, a: &Path, b: &Path) -> Vec<String> {
    let names: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
    names
        .into_iter()
        .filter_map(|n| match (left.get(n), right.get(n)) {
            (Some(x), Some(y)) if x == y => None,
            (Some(_), Some(_)) => Some(format!("{n}: other bytes (SHA-256)")),
            (Some(_), None) => Some(format!("{n}: in {} alone", a.display())),
            (None, _) => Some(format!("{n}: in {} alone", b.display())),
        })
        .collect()
}

/// Every `.wasm` file under `dir`'s deployed folders, by its path from `dir` (spelt with `/`), with its SHA-256.
fn deployed_modules(dir: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(d: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(d)
            .with_context(|| format!("cannot list {}", d.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, dir, out)?;
            } else if p.extension().is_some_and(|x| x == "wasm") {
                let bytes = std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?;
                let rel = p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.insert(rel, ngfxe_digest::sha256_hex(&bytes).to_string());
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    for part in DEPLOYED {
        let top = dir.join(part);
        if !top.is_dir() {
            bail!(
                "{}: no {part}/ here (a build by `cargo xtask web` has one)",
                dir.display()
            );
        }
        walk(&top, dir, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// The refusals: the folders' nesting either way, another recipe, an unoptimised or named build unless allowed.
    #[test]
    fn a_pages_only_build_refuses_what_it_must_not_take() {
        let scratch = TempDir::new("web-pages-refusals").unwrap();
        let from = scratch.path().join("web");
        let m = manifest::sample(&from);
        let ok = |out: &Path, m: &Manifest, allow: Allow| refusals(&from, out, m, "0.2.128", allow);
        let sibling = scratch.path().join("web-all");
        assert!(
            ok(&sibling, &m, Allow::default()).is_empty(),
            "{:?}",
            ok(&sibling, &m, Allow::default())
        );
        for nested in [
            from.clone(),
            from.join("pages"),
            from.join("x").join("..").join("pages"),
            scratch.path().to_path_buf(),
        ] {
            assert_eq!(ok(&nested, &m, Allow::default()).len(), 1, "{}", nested.display());
        }
        if cfg!(windows) {
            let upper = PathBuf::from(from.display().to_string().to_uppercase()).join("x");
            assert_eq!(ok(&upper, &m, Allow::default()).len(), 1, "case on Windows");
        }
        assert_eq!(refusals(&from, &sibling, &m, "0.2.129", Allow::default()).len(), 1);
        let none = Manifest {
            wasm_opt: None,
            ..m.clone()
        };
        assert_eq!(ok(&sibling, &none, Allow::default()).len(), 1);
        let allowed = Allow {
            unoptimised: true,
            ..Allow::default()
        };
        assert!(ok(&sibling, &none, allowed).is_empty());
        let mut unchecked = m.clone();
        if let Some(o) = unchecked.wasm_opt.as_mut() {
            o.checked = false;
        }
        assert!(ok(&sibling, &unchecked, Allow::default())[0].contains("not the pinned release's own program"));
        assert!(ok(&sibling, &unchecked, allowed).is_empty());
        let named = Manifest {
            names: true,
            ..m.clone()
        };
        assert_eq!(ok(&sibling, &named, Allow::default()).len(), 1);
        assert!(
            ok(
                &sibling,
                &named,
                Allow {
                    named: true,
                    ..Allow::default()
                }
            )
            .is_empty()
        );
        assert_eq!(
            kind(&named),
            "optimised by wasm-opt version 133 (version_133), the pinned release's own, named"
        );
    }

    /// The modules are copied and held to the manifest: a copy of a changed file is refused, a good one taken with the
    /// manifest beside it.
    #[test]
    fn the_modules_taken_are_held_to_the_manifest() {
        let scratch = TempDir::new("web-pages-take").unwrap();
        let from = scratch.path().join("web");
        let m = manifest::sample(&from);
        let out = scratch.path().join("web-dev");
        take_modules(&from, &out, &m).unwrap();
        assert_eq!(Manifest::read(&out).unwrap(), m);
        assert!(m.differences(&out).is_empty());
        let names = manifest::file_names();
        std::fs::write(from.join(&names[5]), "changed after its build").unwrap();
        let again = scratch.path().join("web-dev-2");
        assert!(take_modules(&from, &again, &m).is_err());
    }

    /// `web pages` names what it needs, before it reads anything.
    #[test]
    fn a_pages_only_build_needs_both_folders() {
        let root = crate::util::tree::repo_root();
        for args in [&["--from", "x"][..], &["--out", "y"], &[]] {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            let e = pages_command(&root, &args).unwrap_err();
            assert!(format!("{e:#}").contains("are both needed"), "{e:#}");
        }
        let odd: Vec<String> = ["--from", "x", "--out", "y", "--theme", "all"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        assert!(format!("{:#}", pages_command(&root, &odd).unwrap_err()).contains("unknown option"));
    }

    /// Two builds' deployed modules: the same, a byte changed, a file in one alone; another folder is not read.
    #[test]
    fn the_deployed_modules_are_compared_by_their_bytes() {
        let scratch = TempDir::new("web-same-modules").unwrap();
        let (a, b) = (scratch.path().join("a"), scratch.path().join("b"));
        for d in [&a, &b] {
            for (f, bytes) in [
                ("app/assets/ngfxe_web_core_bg-0a1b.wasm", "core"),
                ("app/assets/worker-9f.js", "js"),
                ("studio/assets/ngfxe_fw_studio_bg-77.wasm", "studio"),
                ("core/assets/ngfxe_web_core_bg-0a1b.wasm", "the demo's"),
            ] {
                let p = d.join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, bytes).unwrap();
            }
        }
        let (l, r) = (deployed_modules(&a).unwrap(), deployed_modules(&b).unwrap());
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(compare(&l, &r, &a, &b).is_empty());
        std::fs::write(b.join("core/assets/ngfxe_web_core_bg-0a1b.wasm"), "another demo").unwrap();
        assert!(
            compare(&l, &deployed_modules(&b).unwrap(), &a, &b).is_empty(),
            "core/ is not deployed"
        );
        std::fs::write(b.join("studio/assets/ngfxe_fw_studio_bg-77.wasm"), "studio, changed").unwrap();
        std::fs::write(b.join("app/assets/extra_bg-1.wasm"), "extra").unwrap();
        let d = compare(&l, &deployed_modules(&b).unwrap(), &a, &b);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d.iter().any(|x| x.contains("other bytes")) && d.iter().any(|x| x.contains("alone")));
        std::fs::remove_dir_all(b.join("studio")).unwrap();
        assert!(deployed_modules(&b).is_err(), "a build without its studio");
    }

    /// The deployed folders are the two `app stage` copies.
    #[test]
    fn the_deployed_folders_are_app_stages() {
        let app = std::fs::read_to_string(crate::util::tree::repo_root().join("tools/xtask/src/ship/app.rs")).unwrap();
        let stage = &app[app.find("fn stage(").expect("app stage")..];
        assert!(
            stage.contains(&format!(
                "for (part, to) in [(\"{}\", site.clone()), (\"{}\", site.join(\"studio\"))]",
                DEPLOYED[0], DEPLOYED[1]
            )),
            "app stage deploys other folders than {DEPLOYED:?}"
        );
    }
}
