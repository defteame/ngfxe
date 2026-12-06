// SPDX-License-Identifier: MPL-2.0

//! **`cargo xtask deploy check`**: everything of `deploy/`'s chart and the workflows that can be known without an
//! account, its tools fetched by their SHA-256 on first use:
//!
//! 1. **the pins** — the version-age rule and their form ([`super::versions`]);
//! 2. **the gateway's chart** — `helm lint`, then rendered with each of its `ci/` values (a hosted environment's,
//!    a local one's) and with ngfxe's own values for each hosted environment (`values-<env>.yaml`, the image's digest
//!    and a deployment's gate laid over them), held to [`super::lint::chart`]'s rules and to its schemas
//!    (`kubeconform`, strict, the pinned Kubernetes, the schemas at a fixed commit); a tag in place of the digest, and
//!    no origin, each refused; each hosted environment's `origin` the app origin its `deploy/env/<env>.json` names;
//!    and **a relabel restarts nothing**: the chart packaged with a digest at one version, then relabelled at another
//!    (`deploy/publish/gateway.sh`'s `build` and `relabel`), renders the same pod;
//! 3. **the workflows** — `actionlint`, their `run:` blocks through the pinned `shellcheck`, and the rules of
//!    [`super::lint::workflow`]; and **the shell scripts** — every tracked `*.sh` of the repository's own (not a
//!    submodule's) under the same `shellcheck`, every finding a failure;
//! 4. **the deployment's scripts** — every `deploy/**/*.test.mjs` under `node --test` (the publish step's guard, the app
//!    Worker's images): plain Node, nothing installed; the app Worker's `keyOf` is handed the files' bucket's keys as
//!    the Rust that writes them names them ([`store_keys`]), and none of the tests may be skipped;
//! 5. **the site's headers**: `deploy/workers/site/_headers`, the landing's Worker's, is the app's headers
//!    (`ngfxe_site_policy::base_headers`) with the site's policy (`ngfxe_site_policy::SITE_CSP`: its own files only,
//!    framed by no one), byte for byte (`ngfxe_site_policy::site_headers_file`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{lint, tools, versions};
use crate::util::report::Print as _;
use crate::util::report::Report;

/// `cargo xtask deploy check`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    if let Some(a) = args.first() {
        bail!("deploy check: unknown argument {a:?} (usage: cargo xtask deploy check)");
    }
    Ok(check(root)?.print())
}

/// The whole check.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("deploy check");
    let v = versions::Versions::read(root)?;
    r.absorb(v.check(versions::today()));
    let work = crate::util::workspace::target_dir(root)?.join("deploy-check");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    chart(root, &v, &work, &mut r)?;
    workflows(root, &v, &mut r)?;
    shell(root, &v, &mut r)?;
    scripts(root, &mut r)?;
    site_headers(root, &mut r);
    let _ = std::fs::remove_dir_all(&work);
    Ok(r)
}

/// The chart's `ci/` values, by name.
fn ci_values(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = root.join(super::CHART).join("ci");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("no {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "yaml"))
        .collect();
    files.sort();
    Ok(files)
}

/// `helm template` of the chart with `values` (and `set`): its output, or helm's refusal.
fn template(root: &Path, v: &versions::Versions, values: &[&Path], set: &[&str]) -> Result<Result<String, String>> {
    let helm = tools::tool(root, v, "helm")?;
    let mut c = tools::helm_command(root, &helm)?;
    c.args(["template", "ngfxe-gateway"])
        .arg(root.join(super::CHART))
        .args(["--namespace", "ngfxe-check", "--kube-version", v.kubernetes()]);
    for f in values {
        c.arg("--values").arg(f);
    }
    for s in set {
        c.args(["--set-string", s]);
    }
    let o = c.output().with_context(|| format!("cannot run {}", helm.display()))?;
    Ok(if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(crate::util::process::merged(&o))
    })
}

/// The chart: linted, rendered with each `ci/` values file, held to its rules and its schemas; its refusals.
fn chart(root: &Path, v: &versions::Versions, work: &Path, r: &mut Report) -> Result<()> {
    let helm = tools::tool(root, v, "helm")?;
    let files = ci_values(root)?;
    if files.is_empty() {
        r.fail(format!("{}/ci/: no values to render the chart with", super::CHART));
    }
    let mut rendered = Vec::new();
    for f in &files {
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let lint = tools::helm_command(root, &helm)?
            .args(["lint", "--strict", "--kube-version", v.kubernetes()])
            .arg(root.join(super::CHART))
            .arg("--values")
            .arg(f)
            .output()?;
        if !lint.status.success() {
            r.fail(format!("helm lint ({name}): {}", crate::util::process::merged(&lint)));
        }
        match template(root, v, &[f], &[])? {
            Ok(text) => {
                let values = std::fs::read_to_string(f)?;
                lint::chart(&name, &text, &values, r);
                let out = work.join(format!("{name}.yaml"));
                std::fs::write(&out, &text)?;
                rendered.push(out);
            }
            Err(e) => r.fail(format!("helm template ({name}): {e}")),
        }
    }
    // ngfxe's own values for its hosted environments, as a deployment that follows them renders them
    let digest = "image.digest=sha256:1111111111111111111111111111111111111111111111111111111111111111";
    let envs = env_values(root)?;
    if envs.is_empty() {
        r.fail(format!(
            "{}: no values-<env>.yaml: ngfxe's hosted environments' own values",
            super::CHART
        ));
    }
    origins(root, &envs, r)?;
    for f in &envs {
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match template(root, v, &[f], &[digest, "gate.secretName=ngfxe-gateway-gate"])? {
            Ok(text) => {
                let values = std::fs::read_to_string(f)?;
                lint::chart(&name, &text, &values, r);
                let out = work.join(format!("{name}.yaml"));
                std::fs::write(&out, &text)?;
                rendered.push(out);
            }
            Err(e) => r.fail(format!("helm template ({name}): {e}")),
        }
    }
    relabel(root, v, work, envs.first().map(PathBuf::as_path), r)?;
    // what the chart refuses: an image by tag, a gateway with no origin, a stop's grace shorter than its pause and the
    // gateway's drain, a log folder too small for its guard
    let base = files.first().map(PathBuf::as_path);
    for (set, why) in [
        (&["image.digest=latest"][..], "an image by tag"),
        (&["origin="][..], "no origin"),
        (
            &["stop.graceSeconds=20"][..],
            "a grace shorter than the pause and the drain",
        ),
        (
            &["log.enabled=true", "log.sizeLimit=64Mi"][..],
            "a log folder under its guard",
        ),
    ] {
        if let Some(b) = base
            && template(root, v, &[b], set)?.is_ok()
        {
            r.fail(format!("the chart rendered with {why}"));
        }
    }
    kubeconform(root, v, &rendered, r)?;
    r.note(format!(
        "the chart: linted and rendered with {} values file(s)",
        files.len()
    ));
    Ok(())
}

/// ngfxe's own values for its hosted environments: the chart's `values-<env>.yaml`, by name.
fn env_values(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = root.join(super::CHART);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("values-") && n.to_string_lossy().ends_with(".yaml"))
        })
        .collect();
    files.sort();
    Ok(files)
}

/// A hosted environment's values against its environment file: the one origin both name — the values'
/// top-level `origin`, the file's `app` — or why not.
fn same_origin(values: &str, env_file: Option<&str>) -> Result<String, String> {
    let origin = values
        .lines()
        .find_map(|l| l.strip_prefix("origin:"))
        .map(|o| o.split(" #").next().unwrap_or_default().trim().trim_matches('"'))
        .filter(|o| !o.is_empty())
        .ok_or("no `origin`")?;
    let text = env_file.ok_or("no environment file beside it")?;
    let file: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("its environment file: {e}"))?;
    let app = file
        .get("app")
        .and_then(serde_json::Value::as_str)
        .ok_or("its environment file names no `app`")?;
    if origin == app {
        Ok(origin.to_owned())
    } else {
        Err(format!(
            "`origin` {origin}, where its environment file's `app` is {app}"
        ))
    }
}

/// Each hosted environment's `values-<env>.yaml` gives the gateway the origin `deploy/env/<env>.json` serves the app
/// from ([`same_origin`]).
fn origins(root: &Path, envs: &[PathBuf], r: &mut Report) -> Result<()> {
    for f in envs {
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let env = name.trim_start_matches("values-");
        let json = format!("{}/{env}.json", crate::ship::app::ENV_SOURCES);
        let values = std::fs::read_to_string(f)?;
        match same_origin(&values, std::fs::read_to_string(root.join(&json)).ok().as_deref()) {
            Ok(origin) => r.note(format!("{name}.yaml: the origin {origin}, {json}'s app")),
            Err(why) => r.fail(format!("{}/{name}.yaml: {why} ({json})", super::CHART)),
        }
    }
    Ok(())
}

/// A rendered chart's pod: the Deployment's `spec.template`, as text.
fn pod(text: &str) -> Option<String> {
    let (doc, _, _) = lint::documents(text).into_iter().find(|(_, k, _)| k == "Deployment")?;
    let lines: Vec<&str> = doc.lines().collect();
    let at = lines.iter().position(|l| *l == "  template:")?;
    Some(
        lines[at..]
            .iter()
            .take_while(|l| l.starts_with("  ") || l.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// What a package of the chart is made from, as the publish step's two modes make it (`deploy/publish/gateway.sh`).
enum Packaging<'a> {
    /// A build: this tree's chart, its values' one blank `image.digest` carrying the image's digest.
    Build(&'a str),
    /// A relabel: a packaged chart unpacked as it is — the same files, values and digest.
    Relabel(&'a Path),
}

/// The chart's files staged in `work` for packaging (as [`Packaging`] says): the staged chart's folder.
fn stage(root: &Path, how: &Packaging<'_>, work: &Path) -> Result<PathBuf> {
    let _ = std::fs::remove_dir_all(work);
    let dir = work.join("ngfxe-gateway");
    match how {
        Packaging::Relabel(from) => {
            let tar = tools::gunzip(&std::fs::read(from).with_context(|| format!("cannot read {}", from.display()))?)?;
            let files = tools::tar_files(&tar)?;
            if !files.iter().any(|(n, _)| n == "ngfxe-gateway/Chart.yaml") {
                bail!("{}: no ngfxe-gateway/Chart.yaml: not ngfxe's chart", from.display());
            }
            for (name, bytes) in files {
                let rel = name
                    .strip_prefix("ngfxe-gateway/")
                    .filter(|r| !r.split('/').any(|c| c == ".." || c.is_empty()))
                    .with_context(|| format!("{}: a member outside the chart: {name}", from.display()))?;
                let to = dir.join(rel);
                std::fs::create_dir_all(to.parent().context("a member's folder")?)?;
                std::fs::write(&to, bytes)?;
            }
        }
        Packaging::Build(digest) => {
            crate::util::tree::copy_tree(&root.join(super::CHART), &dir)?;
            let values = dir.join("values.yaml");
            let text = std::fs::read_to_string(&values)?;
            let blank = "  digest: \"\"\n";
            if text.matches(blank).count() != 1 {
                bail!(
                    "{}/values.yaml: no one blank `image.digest` to carry the image's digest",
                    super::CHART
                );
            }
            std::fs::write(&values, text.replace(blank, &format!("  digest: {digest}\n")))?;
        }
    }
    Ok(dir)
}

/// The chart packaged at `version` (its app version the same) into `out`, as [`Packaging`] says: the archive's path.
fn package(root: &Path, helm: &Path, version: &str, how: &Packaging<'_>, out: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(out)?;
    let staged = stage(root, how, &out.join("stage"))?;
    let o = tools::helm_command(root, helm)?
        .arg("package")
        .arg(&staged)
        .args(["--version", version, "--app-version", version, "--destination"])
        .arg(out)
        .output()
        .with_context(|| format!("cannot run {}", helm.display()))?;
    if !o.status.success() {
        bail!("helm package: {}", crate::util::process::merged(&o));
    }
    let file = out.join(format!("ngfxe-gateway-{version}.tgz"));
    if !file.is_file() {
        bail!("helm package wrote no {}", file.display());
    }
    Ok(file)
}

/// A relabel restarts nothing: the chart packaged at two versions — the second relabelled from the
/// first's package — renders one pod.
fn relabel(root: &Path, v: &versions::Versions, work: &Path, values: Option<&Path>, r: &mut Report) -> Result<()> {
    let Some(values) = values else { return Ok(()) };
    let digest = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
    let out = work.join("relabel");
    let helm = tools::tool(root, v, "helm")?;
    let first = package(root, &helm, "0.4.0", &Packaging::Build(digest), &out)?;
    let second = package(root, &helm, "0.5.0", &Packaging::Relabel(&first), &out)?;
    let render = |chart: &Path| -> Result<Option<String>> {
        let o = tools::helm_command(root, &helm)?
            .args(["template", "ngfxe-gateway"])
            .arg(chart)
            .args([
                "--namespace",
                "ngfxe-check",
                "--kube-version",
                v.kubernetes(),
                "--values",
            ])
            .arg(values)
            .args(["--set-string", "gate.secretName=ngfxe-gateway-gate"])
            .output()?;
        Ok(o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).into_owned()))
    };
    match (render(&first)?, render(&second)?) {
        (Some(a), Some(b)) => {
            if !a.contains(digest) || !b.contains(digest) {
                r.fail("the chart packaged with the image's digest, or relabelled, does not carry the digest");
            }
            if !a.contains("version: \"0.4.0\"") || !b.contains("version: \"0.5.0\"") {
                r.fail("the relabelled chart does not carry its new version");
            }
            match (pod(&a), pod(&b)) {
                (Some(x), Some(y)) if x == y => {
                    r.note("a relabel restarts nothing: the pod renders the same at two versions")
                }
                (Some(_), Some(_)) => {
                    r.fail("a relabel would restart the gateway: its pod differs between two versions of one build")
                }
                _ => r.fail("the chart renders no Deployment's pod"),
            }
        }
        _ => r.fail("the chart packaged and relabelled does not render"),
    }
    Ok(())
}

/// The rendered chart against its schemas.
fn kubeconform(root: &Path, v: &versions::Versions, files: &[PathBuf], r: &mut Report) -> Result<()> {
    let exe = tools::tool(root, v, "kubeconform")?;
    let cache = tools::home(root)?.join("kubeconform-cache");
    std::fs::create_dir_all(&cache)?;
    let mut cmd = crate::util::process::clean(&exe);
    cmd.args([
        "-strict",
        "-summary",
        "-output",
        "text",
        "-kubernetes-version",
        v.kubernetes(),
    ])
    .args(["-schema-location", v.schemas.kubernetes.as_str()])
    .arg("-cache")
    .arg(&cache)
    .args(files);
    let o = cmd.output().with_context(|| format!("cannot run {}", exe.display()))?;
    let text = crate::util::process::merged(&o);
    if o.status.success() {
        if let Some(summary) = text.lines().rev().find(|l| l.starts_with("Summary:")) {
            r.note(format!("kubeconform: {summary}"));
        }
    } else {
        for l in text.lines().filter(|l| !l.trim().is_empty()) {
            r.fail(format!("kubeconform: {l}"));
        }
    }
    Ok(())
}

/// The workflows: the rules and actionlint, their `run:` blocks through the pinned shellcheck.
fn workflows(root: &Path, v: &versions::Versions, r: &mut Report) -> Result<()> {
    let n = lint::workflows(root, r)?;
    let exe = tools::tool(root, v, "actionlint")?;
    let shellcheck = tools::tool(root, v, "shellcheck")?;
    let o = crate::util::process::clean(&exe)
        .args(["-no-color", "-pyflakes="])
        .arg(format!("-shellcheck={}", shellcheck.display()))
        .current_dir(root)
        .output()?;
    if o.status.success() {
        r.note(format!(
            "{n} workflows: actionlint clean, their run: blocks shellcheck clean"
        ));
    } else {
        for l in crate::util::process::merged(&o)
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            r.fail(format!("actionlint: {l}"));
        }
    }
    Ok(())
}

/// The repository's own shell scripts: its tracked `*.sh`, a submodule's left to its own checks.
fn shell_scripts(root: &Path) -> Result<Vec<String>> {
    Ok(crate::util::tree::paths(root, crate::util::tree::Source::Worktree)?
        .into_iter()
        .filter(|p| p.ends_with(".sh") && !p.starts_with("modules/"))
        .collect())
}

/// The shell scripts under the pinned shellcheck: every finding, of any level, a failure.
fn shell(root: &Path, v: &versions::Versions, r: &mut Report) -> Result<()> {
    let scripts = shell_scripts(root)?;
    if scripts.is_empty() {
        r.fail("no tracked *.sh: the shell scripts' check holds nothing".to_owned());
        return Ok(());
    }
    let exe = tools::tool(root, v, "shellcheck")?;
    let o = crate::util::process::clean(&exe)
        .args(["--format=gcc", "--norc"])
        .args(&scripts)
        .current_dir(root)
        .output()?;
    if o.status.success() {
        r.note(format!("{} shell scripts: shellcheck clean", scripts.len()));
    } else {
        for l in crate::util::process::merged(&o)
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            r.fail(format!("shellcheck: {l}"));
        }
    }
    Ok(())
}

/// The deployment's scripts' own tests: every `*.test.mjs` under `deploy/` (none in an installed tree), `node --test`.
fn scripts(root: &Path, r: &mut Report) -> Result<()> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "node_modules") {
                    walk(&p, out)?;
                }
            } else if p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(".test.mjs"))
            {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut tests = Vec::new();
    walk(&root.join("deploy"), &mut tests)?;
    tests.sort();
    if tests.is_empty() {
        return Ok(());
    }
    let o = match crate::util::process::clean("node")
        .arg("--test")
        .args(&tests)
        .env("NGFXE_STORE_KEYS", store_keys())
        .current_dir(root)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            r.fail(format!(
                "the deployment's scripts: cannot run node ({e}): Node 22.18 or later, as the web build"
            ));
            return Ok(());
        }
    };
    let text = crate::util::process::merged(&o);
    let count = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("# {k} ")))
            .unwrap_or("?")
            .to_owned()
    };
    let skipped = count("skipped");
    if o.status.success() && !matches!(skipped.as_str(), "0" | "?") {
        r.fail(format!(
            "the deployment's scripts: {skipped} test(s) skipped under node --test, where deploy check hands each what it \
             needs:\n{}",
            crate::util::process::tail(&text, 40)
        ));
    } else if o.status.success() {
        r.note(format!(
            "the deployment's scripts: {} test file(s), {} tests passed",
            tests.len(),
            count("pass")
        ));
    } else {
        r.fail(format!(
            "the deployment's scripts: {} failed under node --test:
{}",
            count("fail"),
            crate::util::process::tail(&text, 40)
        ));
    }
    Ok(())
}

/// The app's own path its Worker answers from the files' bucket (`deploy/workers/app/wrangler.jsonc`'s
/// `run_worker_first`).
const IMAGES: &str = "/images/";

/// What the app Worker's `keyOf` must answer (`deploy/workers/app/worker.mjs`), as the Rust that writes the files'
/// bucket names its keys: for each hosted environment, its pointer the Worker's `MANIFEST`, each path the app asks under
/// [`IMAGES`] with the key that answers it — the pointer, the registry's index and its signature by the environment's
/// names (`images catalogue`'s), a member and a stamp (`ngfxe_images_publish::objects`') and an offer's copy by a
/// SHA-256, under its name and under the name such copies had before — as JSON `[path, manifest, key]` triples, which
/// `worker.test.mjs` reads from `NGFXE_STORE_KEYS`.
fn store_keys() -> String {
    use crate::ship::images_hosted::{former_offer_name, index_name, offer_name, pointer_name};
    use ngfxe_images_publish::objects::{member_key, stamp_key};
    let sha = "0123456789abcdef".repeat(4);
    let (index, sig) = (ngfxe_registry::INDEX_NAME, ngfxe_signing::SUFFIX);
    let mut cases = Vec::new();
    for env in crate::checks::listings::ENVIRONMENTS {
        let pointer = pointer_name(env);
        let at = index_name(env);
        for (asked, key) in [
            (ngfxe_images::manifest::MANIFEST_NAME.to_owned(), pointer.to_owned()),
            (index.to_owned(), at.to_owned()),
            (format!("{index}{sig}"), format!("{at}{sig}")),
            (member_key(&sha), member_key(&sha)),
            (stamp_key(&sha), stamp_key(&sha)),
            (offer_name(&sha), offer_name(&sha)),
            (former_offer_name(&sha), former_offer_name(&sha)),
        ] {
            cases.push([format!("{IMAGES}{asked}"), pointer.to_owned(), key]);
        }
    }
    serde_json::to_string(&cases).expect("strings are JSON")
}

/// The site Worker's headers file, from the repository's root.
pub(crate) const SITE_HEADERS: &str = "deploy/workers/site/_headers";

/// The site's headers held to `ngfxe_site_policy::site_headers_file`, its comments aside (its licence's line, its
/// words).
fn site_headers(root: &Path, r: &mut Report) {
    let want = ngfxe_site_policy::site_headers_file();
    match std::fs::read_to_string(root.join(SITE_HEADERS)) {
        Ok(got)
            if got
                .lines()
                .filter(|l| !l.starts_with('#'))
                .map(|l| format!("{l}\n"))
                .collect::<String>()
                == want =>
        {
            r.note(format!("{SITE_HEADERS}: the app's headers, the site's policy"));
        }
        Ok(_) => r.fail(format!(
            "{SITE_HEADERS}: not the site's headers; it holds exactly:\n{want}"
        )),
        Err(e) => r.fail(format!("{SITE_HEADERS}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_has_the_apps_headers_and_a_policy_of_its_own() {
        let t = ngfxe_site_policy::site_headers_file();
        assert!(t.starts_with("/*\n"));
        for must in [
            "Content-Security-Policy: default-src 'self';",
            "frame-ancestors 'none'",
            "X-Content-Type-Options: nosniff",
            "Referrer-Policy: no-referrer",
            "Cross-Origin-Opener-Policy: same-origin",
            "Cross-Origin-Resource-Policy: same-origin",
        ] {
            assert!(t.contains(must), "{must}");
        }
        assert!(
            !t.contains("wasm-unsafe-eval"),
            "the site runs no wasm: the app's script policy is not its own"
        );
        let mut r = Report::new("t");
        site_headers(&crate::util::tree::repo_root(), &mut r);
        assert!(r.ok(), "the committed file: {:?}", r.failures);
    }

    #[test]
    fn the_workers_keys_are_the_publishers() {
        let cases: Vec<[String; 3]> = serde_json::from_str(&store_keys()).unwrap();
        assert_eq!(cases.len(), 2 * 7, "seven paths an environment");
        let sha = "0123456789abcdef".repeat(4);
        for want in [
            ["/images/manifest.json", "manifest.json", "manifest.json"],
            ["/images/manifest.json", "manifest-dev.json", "manifest-dev.json"],
            ["/images/registry.json", "manifest-dev.json", "registry-dev.json"],
            ["/images/registry.json.sig", "manifest.json", "registry.json.sig"],
            [
                &format!("/images/files/{sha}.nor.gz"),
                "manifest.json",
                &format!("files/{sha}.nor.gz"),
            ],
            [
                &format!("/images/files/{sha}.stamp.json"),
                "manifest-dev.json",
                &format!("files/{sha}.stamp.json"),
            ],
            [
                &format!("/images/offer-{sha}.json"),
                "manifest-dev.json",
                &format!("offer-{sha}.json"),
            ],
            [
                &format!("/images/catalogue-{sha}.json"),
                "manifest.json",
                &format!("catalogue-{sha}.json"),
            ],
        ] {
            assert!(cases.iter().any(|c| c == &want), "{want:?}");
        }
    }

    #[test]
    fn a_hosted_environments_values_give_the_gateway_its_apps_origin() {
        let env = r#"{ "schema": "ngfxe.env/1", "env": "dev", "app": "https://app.example" }"#;
        assert_eq!(
            same_origin("env: dev\norigin: https://app.example\n", Some(env)).as_deref(),
            Ok("https://app.example")
        );
        assert_eq!(
            same_origin("origin: \"https://app.example\" # the app's\n", Some(env)).as_deref(),
            Ok("https://app.example")
        );
        let refused = [
            (
                "origin: https://other.example\n",
                Some(env),
                "where its environment file's `app` is",
            ),
            ("env: dev\n  origin: https://app.example\n", Some(env), "no `origin`"),
            ("origin: https://app.example\n", None, "no environment file"),
            (
                "origin: https://app.example\n",
                Some("{ \"env\": \"dev\" }"),
                "names no `app`",
            ),
        ];
        for (values, file, why) in refused {
            let e = same_origin(values, file).unwrap_err();
            assert!(e.contains(why), "{values:?}: {e}");
        }
        // the committed ones
        let root = crate::util::tree::repo_root();
        let mut r = Report::new("t");
        origins(&root, &env_values(&root).unwrap(), &mut r).unwrap();
        assert!(r.ok(), "the committed values: {:?}", r.failures);
    }
}
