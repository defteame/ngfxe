// SPDX-License-Identifier: MPL-2.0

//! The HTML applications: each workspace's page built and copied into the build (`app/`, `core/`, `studio/`,
//! `site/`), the pages' notices, and the root's page that sends a visitor to the app.

use std::path::Path;

use anyhow::{Context, Result, bail};

use super::build::{DIAG_VARIABLE, SKINS_VARIABLE, Themes};
use super::modules::MODULES;

/// The npm workspace's packages whose build is a page, the folder of the output each is copied to, and whether the
/// skin packages and the built-in sounds go beside it. Every package whose `build` runs `vite build` is here or in
/// [`BUILT_NOT_SERVED`], with why (the test `every_page_the_workspace_builds_is_in_the_build`).
const SITES: [(&str, &str, bool); 4] = [
    ("src/emulator/apps/ngfxe-app-ui", APP_DIR, true),
    // `@ngfxe/core`'s demo (`vite build demo`): the smallest page over the core's API, driven by `web_core` and
    // `web_live`, with the app's pictures and sounds beside it; served by `npm run preview` alone
    ("src/emulator/libs/app/ngfxe-core", CORE_DIR, true),
    // the firmware studio's page: no skin package or built-in sound beside it
    ("src/firmware-tools/apps/ngfxe-fw-studio-ui", STUDIO_DIR, false),
    // the landing site, built for the local environment (its links go to this build's `/app/`) and served by `npm run
    // preview` alone; each hosted site is built and deployed apart
    ("src/site/apps/ngfxe-site", SITE_DIR, false),
];

/// The workspace's packages whose `build` makes a page that no folder of the build takes, each with why: none.
const BUILT_NOT_SERVED: [(&str, &str); 0] = [];

/// `@ngfxe/core`'s demo's folder in the build: `<out>/core/`.
const CORE_DIR: &str = "core";

/// The firmware studio's page's folder in the build: `<out>/studio/` (its desktop program embeds it).
pub(crate) const STUDIO_DIR: &str = "studio";

/// The landing site's folder in the build: `<out>/site/`.
const SITE_DIR: &str = "site";

/// The web app's folder in the build (`src/emulator/apps/ngfxe-app-ui`'s `dist/`), where the root's page sends a visitor.
const APP_DIR: &str = "app";
/// The local environment's site files beside the build (`<out>/.local-site/app/env.json` and `_headers`), which
/// `npm run preview` lays over it (`preview.config.mjs`). A dot folder: no static server sends it.
const LOCAL_SITE: &str = ".local-site";

/// The pages' side of the build (module docs of `web`): each module where its client imports it, the protocol's
/// TypeScript and, where Node is, the workspace's builds in the asked themes (the app's with the diagnostics collector
/// where `diag` asks), each `dist/` in its folder of `out`, and the root's page.
pub(super) fn html_app(root: &Path, out: &Path, themes: Themes, diag: bool) -> Result<()> {
    for m in &MODULES {
        let pkg = root.join(m.wasm_dir);
        std::fs::create_dir_all(&pkg).with_context(|| format!("cannot create {}", pkg.display()))?;
        for f in [
            format!("{}.js", m.module.out_name),
            format!("{}_bg.wasm", m.module.out_name),
        ] {
            std::fs::copy(out.join(&f), pkg.join(&f))
                .with_context(|| format!("cannot copy {f} to {}", pkg.display()))?;
        }
    }
    let mut dirs: Vec<&str> = Vec::new();
    for m in &MODULES {
        if !dirs.contains(&m.wasm_dir) {
            dirs.push(m.wasm_dir);
        }
    }
    println!(
        "web: the modules where their clients import them: {}/",
        dirs.join("/, ")
    );
    let r = crate::r#gen::pairs::run(root, &crate::r#gen::pairs::TS, false, &[])?;
    anyhow::ensure!(r.ok(), "gen ts: {}", r.failures.join("; "));
    for n in &r.notes {
        println!("web: gen ts: {n}");
    }
    if !crate::ship::npm::have_node() {
        println!("web: Node and npm are not installed here: the web workspace's apps are not built");
        return Ok(());
    }
    crate::ship::npm::ci(root)?;
    println!(
        "web: the pages' themes: {}",
        match themes {
            Themes::Default => "the default alone (a release's build)",
            Themes::All => "every theme beside each page (a development build's)",
        }
    );
    if diag {
        println!("web: the diagnostics collector: beside the app's page (--diag)");
    }
    let skins = std::path::absolute(out.join("skins")).context("the skin packages' folder")?;
    let skins = skins
        .to_str()
        .with_context(|| format!("{}: no UTF-8 path", skins.display()))?;
    let (ok, text) = crate::ship::npm::run_script_with(
        root,
        "build",
        &[
            (Themes::VARIABLE, themes.as_str()),
            (DIAG_VARIABLE, if diag { "on" } else { "" }),
            (SKINS_VARIABLE, skins),
        ],
    )?;
    if !ok {
        bail!("web: `npm run build --workspaces` failed:\n{text}");
    }
    let mut apps = Vec::new();
    for (dir, name, skins) in SITES {
        let dist = root.join(dir).join("dist");
        let name = name.to_owned();
        if !dist.join("index.html").is_file() {
            continue;
        }
        let to = out.join(&name);
        if to.exists() {
            std::fs::remove_dir_all(&to).with_context(|| format!("cannot empty {}", to.display()))?;
        }
        crate::util::tree::copy_tree(&dist, &to)?;
        // the app's packages beside it; the studio's page has none
        if skins {
            // the skin packages beside the app: `@ngfxe/core`'s `skinImageUrl` names their pictures under `skins/<id>/`
            crate::util::tree::copy_tree(&out.join("skins"), &to.join("skins"))?;
            // the built-in sounds beside the app: the worker's sounds layer fetches them from `sounds/`
            crate::util::tree::copy_tree(&out.join("sounds"), &to.join("sounds"))?;
        }
        apps.push(name);
    }
    if apps.is_empty() {
        println!("web: no web app built yet (a workspace package with a `build` script and a dist/index.html)");
    }
    page_notices(root, out, &apps)?;
    for (dir, why) in BUILT_NOT_SERVED {
        println!("web: {dir}'s page is built and in no folder of the build: {why}");
    }
    if apps.iter().any(|a| a == APP_DIR) {
        std::fs::write(out.join("index.html"), ROOT_PAGE).context("cannot write the root's index.html")?;
        // The site as the hosted site serves it: the policy's `_headers` beside each page and at the root (`npm run
        // preview` applies them per folder), and the local environment's files apart in `LOCAL_SITE`, laid over the
        // build by the preview. The build itself holds no environment: one build is promoted unchanged and each site
        // renders its own. A build served with no environment file reads ngfxe's public registry.
        let bare = ngfxe_app_model::env::no_file_connect();
        std::fs::write(out.join("_headers"), ngfxe_site_policy::headers_file(&bare))?;
        let local = out.join(LOCAL_SITE);
        if local.exists() {
            std::fs::remove_dir_all(&local).with_context(|| format!("cannot empty {}", local.display()))?;
        }
        crate::ship::app::render(root, "local", &local.join(APP_DIR), &crate::ship::app::Extra::default())?;
    }
    for a in &apps {
        // the landing's own policy (its Worker's `_headers`, `deploy check`'s), the app's for the rest
        let headers = if a == SITE_DIR {
            ngfxe_site_policy::site_headers_file()
        } else {
            ngfxe_site_policy::headers_file(&ngfxe_app_model::env::no_file_connect())
        };
        std::fs::write(out.join(a).join("_headers"), headers)?;
    }
    for a in apps {
        println!(
            "web: the app `{a}` in {} (`npm run preview` serves it at http://127.0.0.1:{}/{a}/; NGFXE_WEB_DIST={})",
            out.join(&a).display(),
            ngfxe_site_policy::PREVIEW_PORT,
            out.display()
        );
    }
    Ok(())
}

/// **The notices beside each page**: its build writes `THIRD-PARTY-NOTICES.txt` (its npm packages), `LICENSE.txt` and
/// `NOTICE.txt` (`@ngfxe/ui-kit`'s `build/notices.ts`), and a page without them is refused. A page that loads the
/// WebAssembly modules gets their Rust half appended (`crate::ship::notices`): the web app and `@ngfxe/core`'s demo the
/// app's modules', the studio its own.
fn page_notices(root: &Path, out: &Path, apps: &[String]) -> Result<()> {
    let mut rendered: Vec<(&str, String)> = Vec::new();
    for a in apps {
        let dir = out.join(a);
        for f in [crate::ship::notices::FILE, "LICENSE.txt", "NOTICE.txt"] {
            if !dir.join(f).is_file() {
                bail!(
                    "web: {a}/ has no {f}: its page's build writes its notices (its vite.config.ts lists \
                     @ngfxe/ui-kit's build/notices.ts)"
                );
            }
        }
        let set = match a.as_str() {
            SITE_DIR => continue,
            STUDIO_DIR => &crate::ship::notices::STUDIO,
            _ => &crate::ship::notices::WEB_APP,
        };
        let text = match rendered.iter().find(|(s, _)| *s == set.name) {
            Some((_, t)) => t.clone(),
            None => {
                let t = set.render(root)?;
                rendered.push((set.name, t.clone()));
                t
            }
        };
        let file = dir.join(crate::ship::notices::FILE);
        let mut notices = std::fs::read_to_string(&file).with_context(|| format!("cannot read {}", file.display()))?;
        notices.push_str("\n\n");
        notices.push_str(&text);
        std::fs::write(&file, notices).with_context(|| format!("cannot write {}", file.display()))?;
    }
    println!(
        "web: the notices beside each page ({}): its npm packages', its modules' crates where it loads them",
        apps.join(", ")
    );
    Ok(())
}

/// The build's root page: a visitor of the site's root goes to the web app (no script: the page's CSP is the site's;
/// a link for a browser that does not follow the refresh). Dark, as every page is with nothing chosen, whatever the
/// system's mode: its one frame on the way to the app is the dark ground, not the browser's white.
const ROOT_PAGE: &str = "<!doctype html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"color-scheme\" content=\"dark\">
<meta http-equiv=\"refresh\" content=\"0; url=app/\">
<title>ngfxe</title>
</head>
<body>
<p>The emulator is the web app: <a href=\"app/\">app/</a>.</p>
</body>
</html>
";

#[cfg(test)]
mod tests {
    use super::*;

    /// The root page is dark from its first frame: the browser's ground dark, whatever the system's mode.
    #[test]
    fn the_root_page_is_dark_first() {
        assert!(ROOT_PAGE.contains("<meta name=\"color-scheme\" content=\"dark\">"));
        assert!(!ROOT_PAGE.contains("prefers-color-scheme"));
    }

    /// Every workspace package whose `build` runs `vite build` has a folder in the build ([`SITES`]) or is listed as
    /// left out, with why ([`BUILT_NOT_SERVED`]).
    #[test]
    fn every_page_the_workspace_builds_is_in_the_build() {
        let root = crate::util::tree::repo_root();
        let text = |p: &Path| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let manifest: serde_json::Value = serde_json::from_str(&text(&root.join("package.json"))).expect("JSON");
        let workspaces: Vec<&str> = manifest["workspaces"]
            .as_array()
            .expect("the workspace's packages")
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        let named = |dir: &str| SITES.iter().any(|s| s.0 == dir) || BUILT_NOT_SERVED.iter().any(|b| b.0 == dir);
        let mut pages = 0;
        for dir in &workspaces {
            let package: serde_json::Value =
                serde_json::from_str(&text(&root.join(dir).join("package.json"))).expect("JSON");
            let build = package["scripts"]["build"].as_str().unwrap_or_default();
            if build.contains("vite build") {
                pages += 1;
                assert!(
                    named(dir),
                    "{dir}: its build (`{build}`) makes a page that no folder of the build takes: add it to SITES, or \
                     to BUILT_NOT_SERVED with why"
                );
            }
        }
        for (dir, folder, _) in SITES {
            assert!(
                workspaces.contains(&dir),
                "SITES' {dir} (`{folder}/`) is no package of the workspace"
            );
        }
        assert_eq!(
            pages,
            SITES.len() + BUILT_NOT_SERVED.len(),
            "a package named twice, or one with no page"
        );
    }
}
