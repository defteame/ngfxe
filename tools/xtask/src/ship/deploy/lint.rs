// SPDX-License-Identifier: MPL-2.0

//! What `deploy check` holds the rendered chart and the workflows to. Both are read as text (documents split on
//! `---`, keys read where they stand), so a form the reader cannot see through is refused, never passed.
//!
//! - Chart: ConfigMap, Service and Deployment only; images by digest; no service-account token; every container
//!   non-root, read-only, without privilege escalation and with every capability dropped; the gateway's switches
//!   match its values.
//! - Workflows: actions pinned by commit; top-level `permissions: contents: read`, one permission a line; no
//!   `pull_request_target`, `workflow_run` or `issue_comment`; every job guarded by `vars.NGFXE_ACTIONS == 'on'`.
//! - A job naming an environment (`environment: <name>`) is also guarded by `vars.NGFXE_PUBLISH == 'on'`, in a
//!   workflow no pull request starts; `release` only in a workflow of tags alone.
//! - A job that may write (`packages`; `contents` for a GitHub Release or the bump; `actions` for the bump) runs no
//!   build tool of ours and no action but checkout and download-artifact; one writing packages runs `deploy/publish/`.
//! - A job holding a secret (an environment's, any but the submodule's read key, its own token) compiles nothing. An
//!   xtask run out of the tools job's build (`"$RUNNER_TEMP/…/xtask" <command>`) counts as one of xtask's runs, and
//!   as compiling unless its command is one of [`RUNS_NOTHING`].
//! - What a job downloads it holds to the SHA-256 the job that made it gave as an output before anything uses it, and a
//!   program out of it again in each step that runs it ([`unchecked_artifacts`]): any job of a run can replace an
//!   artifact, none can change another job's outputs.
//! - A job holding a signing key (`secrets.NGFXE_REGISTRY_KEY`, `secrets.NGFXE_ANDROID_KEY`) runs no program out of the
//!   runner's temporary folder but the tools job's xtask ([`signing_programs`]): a program fetched in the job shares the
//!   runner with the step that signs.
//! - The Android app's signing key is in the environment `android` and nowhere else ([`android_key_apart`]): a workflow
//!   of tags alone, a job that holds no other secret, writes nothing and uses GitHub's own file actions.
//! - A GitHub Release is looked up first, then edited or made, a new one as a draft; uploads `--clobber`; the job's
//!   last `gh release` command publishes it (`--draft=false`), when its files are there.
//! - A run that publishes the gateway waits on its deployment (`deploy/argocd/wait.mjs`) before any GitHub Release;
//!   that job holds its Argo CD and Access tokens alone, writes nothing, builds nothing and uses only checkout.
//! - The programs are built one way ([`builds_apart`]), by the release, and ahead of its tag by `desktop.yml`: the
//!   desktop programs on the same runner, by the same action, with an xtask made by the same job; the Android app on the
//!   same runner, by the same action.
//! - The landing page is built and deployed one way ([`site_jobs_apart`]): by the release, and between two releases by
//!   `site.yml`, whose jobs take the same steps. `site.yml` and the release are started by tags that can't be mistaken
//!   for each other, and never deploy at once.
//! - Clean logs, which are public: no `vars.CLOUDFLARE_ACCOUNT_ID`; a presigned link masked; no remote log printed
//!   ([`REMOTE_LOGS`]); artifacts kept seven days at most but [`LONG_ARTIFACTS`], none of installers or firmware.
//! - A submodule's own workflows: `permissions: {}`, guarded jobs, no action but the App token's, no build tool, no
//!   secret but the App's key.

use std::path::Path;

use anyhow::Result;

use crate::util::report::Report;

/// A rendered file's documents: each one's text, `kind` and `metadata.name`.
pub(crate) fn documents(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for doc in text.split("\n---") {
        let kind = top(doc, "kind").unwrap_or_default();
        let name = doc
            .lines()
            .skip_while(|l| *l != "metadata:")
            .skip(1)
            .take_while(|l| l.starts_with(' '))
            .find_map(|l| l.strip_prefix("  name: "))
            .unwrap_or_default()
            .trim_matches('"')
            .to_owned();
        if !kind.is_empty() {
            out.push((doc.to_owned(), kind, name));
        }
    }
    out
}

/// A top-level key's value in a document.
fn top(doc: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}: ");
    doc.lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .map(|v| v.trim().trim_matches('"').to_owned())
}

/// A key's value at any indentation (a ConfigMap's data, a values file's).
fn any(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}: ");
    text.lines()
        .find_map(|l| l.trim_start().strip_prefix(&prefix).map(str::to_owned))
        .map(|v| v.trim().trim_matches('"').to_owned())
}

/// The chart rendered with the `ci/` values `name` (`values` their text): its rules.
pub(crate) fn chart(name: &str, text: &str, values: &str, r: &mut Report) {
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start().trim_start_matches("- ");
        if let Some(image) = t.strip_prefix("image: ")
            && !image.contains("@sha256:")
        {
            r.fail(format!(
                "the chart ({name}):{}: an image not named by its digest: {image}",
                i + 1
            ));
        }
    }
    for (_, kind, n) in documents(text) {
        if !["ConfigMap", "Service", "Deployment"].contains(&kind.as_str()) {
            r.fail(format!(
                "the chart ({name}): a {kind} ({n}): an app's three kinds are ConfigMap, Service, Deployment"
            ));
        }
    }
    for must in [
        "readOnlyRootFilesystem: true",
        "automountServiceAccountToken: false",
        "runAsNonRoot: true",
        "allowPrivilegeEscalation: false",
        "drop: [ALL]",
        // a stop that drops nothing in flight: a pause out of the Service before SIGTERM, a grace for the drain
        "terminationGracePeriodSeconds:",
        "preStop:",
        // the public internet's names asked as they are, not through the cluster's search domains first
        "name: ndots",
    ] {
        if !text.contains(must) {
            r.fail(format!("the chart ({name}): no `{must}`"));
        }
    }
    // each container's own settings: one present in any container must not pass for all of them
    let containers = settings(text, "image:");
    for must in [
        "allowPrivilegeEscalation: false",
        "readOnlyRootFilesystem: true",
        "drop: [ALL]",
    ] {
        let n = settings(text, must);
        if n > 0 && n < containers {
            r.fail(format!(
                "the chart ({name}): `{must}` in {n} of its {containers} containers"
            ));
        }
    }
    for never in ["privileged: true", "runAsNonRoot: false"] {
        if settings(text, never) > 0 {
            r.fail(format!("the chart ({name}): `{never}`"));
        }
    }
    let ship = values.contains("  ship: true");
    if ship != text.contains("- name: log-tail") {
        r.fail(format!(
            "the chart ({name}): the log's shipping sidecar is not its values' ({ship})"
        ));
    }
    if cpu_limit(text) {
        r.fail(format!(
            "the chart ({name}): a CPU limit -- its throttling adds latency on a shared node; a request alone"
        ));
    }
    let relay = if any(values, "relay").as_deref() == Some("true") {
        "on"
    } else {
        "off"
    };
    if any(text, "NGFXE_GW_RELAY").as_deref() != Some(relay) {
        r.fail(format!(
            "the chart ({name}): the gateway's relay is not its values' ({relay})"
        ));
    }
    if any(text, "NGFXE_GW_ORIGIN") != any(values, "origin") {
        r.fail(format!("the chart ({name}): the gateway's origin is not its values'"));
    }
    let log = values.contains("log:\n  enabled: true");
    if log != any(text, "NGFXE_GW_LOG_DIR").is_some() || log != any(text, "NGFXE_GW_LOG_MAX_MIB").is_some() {
        r.fail(format!(
            "the chart ({name}): the gateway's own log, and its guard, are not its values' ({log})"
        ));
    }
    // the abusers' addresses: in a folder of their own, never inside the log's (shipped), never mounted into log-tail
    let abuse = values.contains("abuse:\n  enabled: true");
    let dir = any(text, "NGFXE_GW_ABUSE_DIR");
    if abuse != dir.is_some() {
        r.fail(format!(
            "the chart ({name}): the gateway's abuse store is not its values' ({abuse})"
        ));
    }
    if let (Some(d), Some(l)) = (&dir, any(text, "NGFXE_GW_LOG_DIR"))
        && (d == &l || d.starts_with(&format!("{}/", l.trim_end_matches('/'))))
    {
        r.fail(format!(
            "the chart ({name}): the abuse store ({d}) is inside the log's folder ({l}), whose lines are shipped"
        ));
    }
    if let Some(at) = text.find("- name: log-tail")
        && text[at..]
            .split("\n      volumes:")
            .next()
            .is_some_and(|c| c.contains("name: abuse"))
    {
        r.fail(format!(
            "the chart ({name}): log-tail mounts the abuse store: nothing of it is shipped"
        ));
    }
}

/// How many lines of the rendered Deployments set `setting` (a key, or a key and its value).
fn settings(text: &str, setting: &str) -> usize {
    documents(text)
        .iter()
        .filter(|(_, kind, _)| kind == "Deployment")
        .flat_map(|(doc, _, _)| doc.lines())
        .filter(|l| l.trim_start().trim_start_matches("- ").starts_with(setting))
        .count()
}

/// Whether a rendered container's `resources.limits` names `cpu`.
fn cpu_limit(text: &str) -> bool {
    let mut under: Option<usize> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        match under {
            Some(at) if indent > at => {
                if line.trim_start().starts_with("cpu:") {
                    return true;
                }
            }
            _ => under = (line.trim() == "limits:").then_some(indent),
        }
    }
    false
}

/// The workflows under `.github/workflows/`.
pub(crate) fn workflows(root: &Path, r: &mut Report) -> Result<usize> {
    let dir = root.join(".github/workflows");
    let mut names: Vec<_> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "yml"))
        .collect();
    names.sort();
    let pinned = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").expect("a pattern");
    for p in &names {
        let file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(p)?;
        workflow(&file, &text, &pinned, r);
    }
    satellite_workflows(root, &pinned, r)?;
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    for why in builds_apart(&read("release.yml"), &read("desktop.yml")) {
        r.fail(why);
    }
    for why in site_jobs_apart(&read("release.yml"), &read("site.yml")) {
        r.fail(why);
    }
    // the workflows' own composite actions: each action they use pinned by its commit too
    let actions = root.join(".github/actions");
    if actions.is_dir() {
        for e in std::fs::read_dir(&actions)? {
            let e = e?;
            if let Ok(text) = std::fs::read_to_string(e.path().join("action.yml")) {
                let name = format!(".github/actions/{}/action.yml", e.file_name().to_string_lossy());
                unpinned(&name, &text, &pinned, r);
            }
        }
    }
    Ok(names.len())
}

/// The jobs that build what a release attaches, each with the action that does it, the one way it is built, and xtask's
/// command there.
const BUILDS: [(&str, &str, &str); 2] = [
    ("desktop", "uses: ./.github/actions/desktop-programs", "desktop"),
    ("android", "uses: ./.github/actions/android-app", "android build"),
];

/// A job's lines in a workflow's text, its name's line left out; empty where there is none.
fn job_lines<'a>(text: &'a str, job: &str) -> Vec<&'a str> {
    let head = format!("  {job}:");
    text.lines()
        .skip_while(|l| *l != head)
        .skip(1)
        .take_while(|l| l.starts_with("   ") || l.trim().is_empty())
        .collect()
}

/// Where the two builds of the programs differ, each in words: `release` (release.yml's, from the tag) and `ahead`
/// (desktop.yml's, from main before the tag), whose desktop files a release attaches as its own, and whose Android app
/// shows that the runner can build it. Alike are the runner each job of [`BUILDS`] names, the action it builds with, the
/// job that makes the desktop one's xtask (from its `runs-on` on) and the workflows' `env`.
pub(crate) fn builds_apart(release: &str, ahead: &str) -> Vec<String> {
    let mut why = Vec::new();
    let env = |text: &str| -> Vec<String> {
        text.lines()
            .skip_while(|l| *l != "env:")
            .skip(1)
            .take_while(|l| l.starts_with("  "))
            .map(str::to_owned)
            .collect()
    };
    if env(release).is_empty() || env(release) != env(ahead) {
        why.push("release.yml and desktop.yml differ in their `env`: both build the programs".to_owned());
    }
    let tools = |text: &str| -> Vec<String> {
        job_lines(text, "tools-windows")
            .into_iter()
            .skip_while(|l| !l.starts_with("    runs-on:"))
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    if tools(release).is_empty() || tools(release) != tools(ahead) {
        why.push(
            "release.yml and desktop.yml differ in their job `tools-windows`, whose xtask builds the desktop programs"
                .to_owned(),
        );
    }
    for (job, action, command) in BUILDS {
        let runner = |text: &str| {
            job_lines(text, job)
                .into_iter()
                .find(|l| l.starts_with("    runs-on:"))
                .map(str::to_owned)
        };
        if runner(release).is_none() || runner(release) != runner(ahead) {
            why.push(format!(
                "release.yml's and desktop.yml's jobs `{job}` run on different runners"
            ));
        }
        for (file, text) in [("release.yml", release), ("desktop.yml", ahead)] {
            if job_lines(text, job).iter().filter(|l| l.contains(action)).count() != 1 {
                why.push(format!(
                    ".github/workflows/{file}: its job `{job}` builds by `{action}`, once"
                ));
            }
            let beside = |c: &String| c == command || c.split(' ').next() == Some(command);
            if text.lines().filter_map(artifact_xtask).any(|c| beside(&c)) {
                why.push(format!(
                    ".github/workflows/{file}: runs xtask's `{command}` beside `{action}`"
                ));
            }
        }
    }
    why
}

/// Where the landing page's deploy on its own (`alone`, site.yml's) differs from the release's (`release`,
/// release.yml's), each in words: the jobs `site-build` and `site` from their `runs-on` on, the tags that start each
/// workflow, and the group that keeps the two from running at once.
pub(crate) fn site_jobs_apart(release: &str, alone: &str) -> Vec<String> {
    let mut why = Vec::new();
    for job in ["site-build", "site"] {
        let steps = |text: &str| -> Vec<String> {
            job_lines(text, job)
                .into_iter()
                .skip_while(|l| !l.starts_with("    runs-on:"))
                .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                .map(str::to_owned)
                .collect()
        };
        if steps(release).is_empty() || steps(release) != steps(alone) {
            why.push(format!(
                "release.yml and site.yml differ in their job `{job}`: both deploy prod's landing page"
            ));
        }
    }
    let block = |text: &str, head: &str| -> Vec<String> {
        text.lines()
            .skip_while(|l| *l != head)
            .skip(1)
            .take_while(|l| l.starts_with("  "))
            .map(|l| l.trim().to_owned())
            .collect()
    };
    for (file, text, tag) in [("release.yml", release, "v*"), ("site.yml", alone, "site-v*")] {
        let on = block(text, "on:");
        if on != ["push:", "tags:", &format!("- {tag}")] {
            why.push(format!(".github/workflows/{file}: started by `{tag}` tags alone"));
        }
    }
    let group = block(release, "concurrency:");
    if group.is_empty() || group != block(alone, "concurrency:") {
        why.push("release.yml and site.yml are of one `concurrency` group: both deploy to prod".to_owned());
    }
    why
}

/// The submodules' own workflows, where the tree holds them.
#[inline(never)]
fn satellite_workflows(root: &Path, pinned: &regex::Regex, r: &mut Report) -> Result<()> {
    let modules = root.join("modules");
    if modules.is_dir() {
        for m in std::fs::read_dir(&modules)? {
            let dir = m?.path().join(".github/workflows");
            if !dir.is_dir() {
                continue;
            }
            for f in std::fs::read_dir(&dir)? {
                let f = f?.path();
                if f.extension().is_some_and(|x| x == "yml") {
                    let label = f.strip_prefix(root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
                    satellite_workflow(&label, &std::fs::read_to_string(&f)?, pinned, r);
                }
            }
        }
    }
    Ok(())
}

/// Each action `text` uses pinned by its commit (a path of this repository's: its own).
fn unpinned(name: &str, text: &str, pinned: &regex::Regex, r: &mut Report) {
    for l in text.lines() {
        if let Some(c) = pinned.captures(l) {
            let uses = &c[1];
            let ok = uses.starts_with("./")
                || uses
                    .split_once('@')
                    .is_some_and(|(_, sha)| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
            if !ok {
                r.fail(format!("{name}: `{uses}` is not pinned by its commit"));
            }
        }
    }
}

/// One job of a workflow: its name, its guards, the environment it names.
#[derive(Default)]
struct Job<'a> {
    name: &'a str,
    actions: bool,
    publish: bool,
    environment: Option<String>,
    /// It runs `cargo xtask`, which refuses a tree without its submodule.
    xtask: bool,
    /// It checks the submodule out (the satellites action), before any `cargo xtask`.
    satellites: bool,
    /// What its token may write (`packages`, `contents`, …).
    writes: Vec<String>,
    /// It runs a build tool of the repository's: cargo, npm, a composite action of ours.
    builds: bool,
    /// It runs the publish step (`deploy/publish/`).
    publishes: bool,
    /// It uses an action other than checkout and download-artifact.
    other_actions: bool,
    /// It holds a secret.
    secret: bool,
    /// The first line of it that compiles.
    compiles: Option<String>,
    /// Its lines, as written.
    lines: Vec<&'a str>,
}

/// The secrets every job may hold, a build too: the submodule's read key.
const READ_KEYS: [&str; 1] = ["secrets.NGFXE_ASSETS_KEY"];

/// Whether `l` holds a secret: an environment, a secret but the read key, the job's token.
fn holds_secret(l: &str) -> bool {
    if l.starts_with("    environment:") || l.contains("github.token") {
        return true;
    }
    let mut rest = l;
    while let Some(at) = rest.find("secrets.") {
        let tail = &rest[at..];
        if !READ_KEYS.iter().any(|k| tail.starts_with(k)) {
            return true;
        }
        rest = &tail["secrets.".len()..];
    }
    false
}

/// A line's value after `key:` (its trailing comment dropped), where the line, its indentation apart, is that key.
fn value_of<'a>(l: &'a str, key: &str) -> Option<&'a str> {
    let v = l.trim_start().strip_prefix(key)?.strip_prefix(':')?;
    if !(v.is_empty() || v.starts_with(' ')) {
        return None;
    }
    Some(v.split(" #").next().unwrap_or_default().trim())
}

/// The `permissions:` the job rules cannot read, each as a refusal: an inline value but `{}` (`write-all`,
/// `read-all`, a flow map), or a line under the key that is not `<scope>: read|write|none`.
fn unreadable_permissions(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut under: Option<usize> = None;
    for l in lines {
        let indent = l.len() - l.trim_start().len();
        let t = l.trim();
        if let Some(at) = under {
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if indent > at {
                let ok = t
                    .split(" #")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .split_once(": ")
                    .is_some_and(|(k, v)| {
                        !k.is_empty()
                            && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                            && matches!(v, "read" | "write" | "none")
                    });
                if !ok {
                    out.push(format!(
                        "`{t}` under `permissions:`: one `<scope>: read|write|none` a line"
                    ));
                }
                continue;
            }
            under = None;
        }
        if let Some(v) = value_of(l, "permissions").filter(|_| indent == 0 || indent == 4) {
            if v.is_empty() {
                under = Some(indent);
            } else if v != "{}" {
                out.push(format!("`permissions: {v}`: one permission a line, or `{{}}`"));
            }
        }
    }
    out
}

/// The commands of xtask a job holding a secret may run out of the tools job's build: they read the tree, the
/// releases and the stores, and compile nothing. Any other (`web build`, `gateway image`, `app stage`, `desktop`, …)
/// starts cargo, npm or a build of its own.
pub(crate) const RUNS_NOTHING: [&str; 13] = [
    "android setup",
    "android sign",
    "android check",
    "release version",
    "release previous",
    "release downloads",
    "release files",
    "release notes",
    "release update-manifest",
    "affected",
    "images catalogue",
    "images due",
    "images links",
];

/// An xtask run out of an artifact (`"$RUNNER_TEMP/…/xtask" <word> [<word>]`, Windows' `xtask.exe` too).
static ARTIFACT_XTASK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#""\$RUNNER_TEMP/[^"]*/xtask(?:\.exe)?"\s+([a-z][a-z0-9-]*)(?:\s+([a-z][a-z0-9-]*))?"#)
        .expect("a pattern")
});

/// The command an xtask run out of an artifact on `l` starts: its first word, and its second where that is no option.
fn artifact_xtask(l: &str) -> Option<String> {
    let c = ARTIFACT_XTASK.captures(l)?;
    Some(match c.get(2) {
        Some(second) => format!("{} {}", &c[1], second.as_str()),
        None => c[1].to_owned(),
    })
}

/// Whether `l` (a step's command) compiles.
fn compiles(l: &str) -> bool {
    let t = l.trim_start().trim_start_matches("- ").trim_start_matches("run: ");
    let words: Vec<&str> = t.split_whitespace().collect();
    words.windows(2).any(|w| {
        (w[0] == crate::util::process::CARGO
            && matches!(
                w[1],
                "build" | "test" | "run" | "xtask" | "nextest" | "install" | "b" | "t" | "r"
            ))
            || (w[0] == "npm" && matches!(w[1], "install" | "i" | "run" | "exec" | "rebuild"))
    }) || (t.contains("npm ci") && !t.contains("--ignore-scripts"))
        || words.contains(&"npx")
        || artifact_xtask(t).is_some_and(|c| !RUNS_NOTHING.iter().any(|r| c == *r || c.split(' ').next() == Some(*r)))
}

/// One workflow.
pub(crate) fn workflow(file: &str, text: &str, pinned: &regex::Regex, r: &mut Report) {
    let lines: Vec<&str> = text.lines().collect();
    let top_permissions = lines.iter().position(|l| *l == "permissions:").is_some_and(|i| {
        lines[i + 1..]
            .iter()
            .take_while(|l| l.starts_with(' '))
            .any(|l| l.trim() == "contents: read")
    });
    if !top_permissions {
        r.fail(format!(
            ".github/workflows/{file}: no `permissions: contents: read` at the top"
        ));
    }
    for why in unreadable_permissions(&lines) {
        r.fail(format!(".github/workflows/{file}: {why}"));
    }
    unpinned(&format!(".github/workflows/{file}"), text, pinned, r);
    clean_logs(file, text, r);
    // the triggers: a pull request's, and whether tags alone start it
    let on_end = lines
        .iter()
        .position(|l| *l == "permissions:" || *l == "jobs:")
        .unwrap_or(lines.len());
    let triggers = lines[..on_end].join("\n");
    for bad in ["pull_request_target", "workflow_run", "issue_comment"] {
        if triggers.contains(bad) {
            r.fail(format!(".github/workflows/{file}: {bad}"));
        }
    }
    let pull_request = triggers.contains("pull_request");
    let tags_alone = triggers.contains("tags:") && !triggers.contains("branches:") && !pull_request;
    let Some(at) = lines.iter().position(|l| *l == "jobs:") else {
        r.fail(format!(".github/workflows/{file}: no jobs"));
        return;
    };
    let mut jobs: Vec<Job<'_>> = Vec::new();
    for l in &lines[at + 1..] {
        if let Some(name) = l.strip_prefix("  ").filter(|n| !n.starts_with(' ') && n.ends_with(':')) {
            jobs.push(Job {
                name: name.trim_end_matches(':'),
                ..Job::default()
            });
        } else if let Some(job) = jobs.last_mut() {
            job.lines.push(*l);
            if l.starts_with("    if:") {
                job.actions |= l.contains("vars.NGFXE_ACTIONS == 'on'");
                job.publish |= l.contains("vars.NGFXE_PUBLISH == 'on'");
            } else if let Some(e) = l.strip_prefix("    environment: ") {
                job.environment = Some(e.trim().to_owned());
            } else if l.starts_with("    environment:") {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{}` names its environment as a mapping: write \
                     `environment: <name>`",
                    job.name
                ));
                job.environment = Some(String::from("(a mapping)"));
            } else if let Some(w) = l
                .strip_prefix("      ")
                .and_then(|w| w.trim_end().strip_suffix(": write"))
            {
                job.writes.push(w.trim().to_owned());
            } else if !l.starts_with(' ') && !l.is_empty() && !l.starts_with('#') {
                break;
            }
            let t = l.trim_start();
            if t.starts_with("- uses: ./.github/actions/satellites") {
                job.satellites |= !job.xtask;
            }
            if l.contains("cargo xtask ") || artifact_xtask(l).is_some() {
                job.xtask = true;
            }
            if l.contains("cargo ")
                || l.contains("npm ")
                || l.contains("npx ")
                || t.starts_with("- uses: ./")
                || t.starts_with("uses: ./")
            {
                job.builds = true;
            }
            if holds_secret(l) {
                job.secret = true;
            }
            if job.compiles.is_none() && !t.starts_with('#') && compiles(l) {
                job.compiles = Some(t.to_owned());
            }
            if l.contains("deploy/publish/") {
                job.publishes = true;
            }
            if let Some(u) = t.strip_prefix("- uses: ").or_else(|| t.strip_prefix("uses: "))
                && !u.starts_with("./")
                && !u.starts_with("actions/checkout@")
                && !u.starts_with("actions/download-artifact@")
            {
                job.other_actions = true;
            }
        }
    }
    for job in &jobs {
        let name = job.name;
        if !job.actions {
            r.fail(format!(
                ".github/workflows/{file}: the job `{name}` is not guarded by `vars.NGFXE_ACTIONS == 'on'`"
            ));
        }
        if job.xtask && !job.satellites {
            r.fail(format!(
                ".github/workflows/{file}: the job `{name}` runs cargo xtask without ngfxe's submodules checked out \
                 before it (./.github/actions/satellites)"
            ));
        }
        if let Some(env) = &job.environment {
            if !job.publish {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` names the environment `{env}` and is not guarded by \
                     `vars.NGFXE_PUBLISH == 'on'`"
                ));
            }
            if pull_request {
                r.fail(format!(
                    ".github/workflows/{file}: a pull request starts it, and the job `{name}` names the environment `{env}`"
                ));
            }
            if env == "release" && !tags_alone {
                r.fail(format!(
                    ".github/workflows/{file}: `release` in a workflow not of tags alone"
                ));
            }
        }
        let bump = job.lines.iter().any(|l| l.contains("deploy/bump/commit.mjs"));
        for w in &job.writes {
            let ok = match w.as_str() {
                "packages" => true,
                "contents" => bump || job.lines.iter().any(|l| l.contains("gh release ")),
                "actions" => bump,
                _ => false,
            };
            if !ok {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` may write {w}: packages (the publish), contents (a GitHub \
                     Release, the bump's commit) and actions (the bump's commit) alone are ever written"
                ));
            }
        }
        if !job.writes.is_empty() {
            if job.builds {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` may write ({}) and runs a build tool of the repository's",
                    job.writes.join(", ")
                ));
            }
            if job.other_actions {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` may write ({}) and uses an action other than checkout and \
                     download-artifact",
                    job.writes.join(", ")
                ));
            }
        }
        let secret = job.secret || !job.writes.is_empty();
        if let (true, Some(line)) = (secret, &job.compiles) {
            r.fail(format!(
                ".github/workflows/{file}: the job `{name}` holds a secret and compiles (`{line}`): a job without one \
                 builds it, and hands it over"
            ));
        }
        if job.writes.iter().any(|w| w == "packages") && !job.publishes {
            r.fail(format!(
                ".github/workflows/{file}: the job `{name}` writes the packages without the publish step (deploy/publish/)"
            ));
        }
        for why in github_release(&job.lines) {
            r.fail(format!(".github/workflows/{file}: the job `{name}` {why}"));
        }
        for why in unchecked_artifacts(&job.lines) {
            r.fail(format!(".github/workflows/{file}: the job `{name}` {why}"));
        }
        for why in signing_programs(&job.lines) {
            r.fail(format!(".github/workflows/{file}: the job `{name}` {why}"));
        }
        for why in hidden_gh_failures(&job.lines) {
            r.fail(format!(".github/workflows/{file}: the job `{name}` {why}"));
        }
        for why in android_key_apart(job, tags_alone) {
            r.fail(format!(".github/workflows/{file}: the job `{name}` {why}"));
        }
        if job.lines.iter().any(|l| l.contains("secrets.ARGOCD_")) {
            if let Some(l) = job.lines.iter().find(|l| secret_besides(l, &["secrets.ARGOCD_"])) {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` holds its Argo CD tokens and another secret (`{}`)",
                    l.trim()
                ));
            }
            if !job.writes.is_empty()
                || job.builds
                || job.other_actions
                || job.lines.iter().any(|l| l.contains("download-artifact@"))
            {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` holds its Argo CD tokens and writes, builds or uses an \
                     action other than checkout"
                ));
            }
            if !job.lines.iter().any(|l| l.contains("deploy/argocd/wait.mjs")) {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{name}` holds Argo CD tokens and runs no deploy/argocd/wait.mjs"
                ));
            }
        }
    }
    // a run that publishes the gateway waits on its deployment after it; a GitHub Release only after that wait
    let runs = |j: &Job<'_>, what: &str| {
        j.lines
            .iter()
            .any(|l| !l.trim_start().starts_with('#') && l.contains(what))
    };
    let waits: Vec<&Job<'_>> = jobs.iter().filter(|j| runs(j, "deploy/argocd/wait.mjs")).collect();
    for p in jobs.iter().filter(|j| runs(j, "deploy/publish/gateway.sh")) {
        if !waits.iter().any(|w| needs(&w.lines).contains(&p.name)) {
            r.fail(format!(
                ".github/workflows/{file}: the job `{}` publishes the gateway, and no job after it waits on its \
                 deployment (deploy/argocd/wait.mjs)",
                p.name
            ));
        }
    }
    for g in jobs.iter().filter(|j| runs(j, "gh release create")) {
        for w in &waits {
            if !needs(&g.lines).contains(&w.name) {
                r.fail(format!(
                    ".github/workflows/{file}: the job `{}` makes the GitHub Release without waiting for `{}` (the \
                     gateway's deployment)",
                    g.name, w.name
                ));
            }
        }
    }
}

/// A job's steps: each one's lines, from its `- ` line to the next step's.
fn steps<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut out: Vec<Vec<&'a str>> = Vec::new();
    let mut inside = false;
    for l in lines {
        if l.starts_with("    steps:") {
            inside = true;
        } else if inside && l.starts_with("      - ") {
            out.push(vec![*l]);
        } else if inside && !l.trim().is_empty() && !l.starts_with("      ") {
            inside = false;
        } else if let Some(step) = out.last_mut().filter(|_| inside) {
            step.push(*l);
        }
    }
    out
}

/// The check of a downloaded file the rule reads, a line of the step's `run:` of its own: `echo "$VAR  PATH" | sha256sum
/// --strict -c -`, with `VAR: ${{ needs.JOB.outputs.NAME }}` in the step's `env:`, JOB one the job needs.
pub(crate) const CHECK_FORM: &str = r#"echo "$VAR  PATH" | sha256sum --strict -c -"#;

/// The check of a downloaded folder the rule reads, the same way: `.github/scripts/tree-sha256.sh "PATH" "$VAR"` (its
/// files' one SHA-256, as the job that made it gave it).
pub(crate) const TREE_FORM: &str = r#".github/scripts/tree-sha256.sh "PATH" "$VAR""#;

/// The file's check ([`CHECK_FORM`]): its variable and its path.
static CHECK_LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"^\s*echo "\$([A-Z_][A-Z0-9_]*)  ([^"]+)" \| sha256sum --strict -c -\s*$"#).expect("a pattern")
});

/// The folder's check ([`TREE_FORM`]): its path and its variable.
static TREE_LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"^\s*\.github/scripts/tree-sha256\.sh "([^"]+)" "\$([A-Z_][A-Z0-9_]*)"\s*$"#)
        .expect("a pattern")
});

/// A variable of a step's `env:` set to another job's output: its name and that job's.
static FROM_NEEDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"^\s+([A-Z_][A-Z0-9_]*): \$\{\{ needs\.([A-Za-z0-9_-]+)\.outputs\.[A-Za-z0-9_-]+ \}\}\s*$")
        .expect("a pattern")
});

/// A quoted path under the runner's temporary folder.
static TEMP_PATH: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r#""(\$RUNNER_TEMP/[^"]+)""#).expect("a pattern"));

/// Whether a command starts after `before` (the line's text up to a word): at the line's start, after a separator or an
/// opening, or after a word of the shell's that a command follows.
fn starts_command(before: &str) -> bool {
    let before = before.trim_end();
    before.is_empty()
        || ["$(", "|", "&", ";", "(", "!", "{"].iter().any(|s| before.ends_with(s))
        || ["then", "else", "elif", "if", "do", "run:", "time", "exec"]
            .iter()
            .any(|w| before == *w || before.ends_with(&format!(" {w}")))
}

/// Whether `t` (a trimmed line of a `run:`) is the shell's control alone: `if …; then`, `elif …; then`, `then`, `else`,
/// `fi`.
fn control(t: &str) -> bool {
    matches!(t, "then" | "else" | "fi") || ((t.starts_with("if ") || t.starts_with("elif ")) && t.ends_with("then"))
}

/// The lines of a step's `run:`: its block's (`run: |`, `run: >-`, …), or its one command.
fn run_lines<'a>(step: &[&'a str]) -> Vec<&'a str> {
    let Some(at) = step
        .iter()
        .position(|l| l.trim_start().trim_start_matches("- ").starts_with("run:"))
    else {
        return Vec::new();
    };
    let line = step[at];
    let key = line.trim_start().trim_start_matches("- ");
    let value = key["run:".len()..].trim();
    if !(value.is_empty() || value.starts_with('|') || value.starts_with('>')) {
        return vec![value];
    }
    let indent = line.len() - key.len();
    step[at + 1..]
        .iter()
        .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() > indent)
        .copied()
        .collect()
}

/// What a job takes from another unheld: each artifact it downloads is held to the SHA-256 the job that made it gave as
/// an output before anything uses it, each in words. The first step that runs after a download checks it before any
/// other command of its own (a folder by [`TREE_FORM`], a file in it by [`CHECK_FORM`], each a line of its own, the
/// shell's `if`, `else` and `fi` around them allowed); a program out of an artifact is checked again in each step that
/// makes it executable (`chmod +x "PATH"`) or starts it (`"PATH"` where a command starts), since the steps between
/// share the runner. Any job of a run can replace an artifact; none can change another job's outputs.
pub(crate) fn unchecked_artifacts(lines: &[&str]) -> Vec<String> {
    let needed = needs(lines);
    let mut downloaded: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut why = Vec::new();
    for step in steps(lines) {
        if step.iter().any(|l| l.contains("uses: actions/download-artifact@")) {
            if let Some(p) = step.iter().find_map(|l| value_of(l, "path")) {
                let p = p
                    .replace("${{ runner.temp }}", "$RUNNER_TEMP")
                    .trim_end_matches('/')
                    .to_owned();
                downloaded.push(p.clone());
                pending.push(p);
            }
            continue;
        }
        let bound: Vec<(String, String)> = step
            .iter()
            .filter_map(|l| FROM_NEEDS.captures(l))
            .map(|c| (c[1].to_owned(), c[2].to_owned()))
            .collect();
        let held = |var: &str| bound.iter().any(|(v, job)| v == var && needed.contains(&job.as_str()));
        let mut checked: Vec<String> = Vec::new();
        for l in run_lines(&step) {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') || control(t) {
                continue;
            }
            let check = CHECK_LINE
                .captures(l)
                .map(|c| (c[1].to_owned(), c[2].to_owned()))
                .or_else(|| TREE_LINE.captures(l).map(|c| (c[2].to_owned(), c[1].to_owned())));
            if let Some((var, path)) = check {
                if held(&var) {
                    pending.retain(|d| !(path == *d || path.starts_with(&format!("{d}/"))));
                    checked.push(path);
                } else {
                    why.push(format!(
                        "checks `{path}` against ${var}, which is no output of a job it needs (`env:` of the step: \
                         `{var}: ${{{{ needs.JOB.outputs.NAME }}}}`)"
                    ));
                }
                continue;
            }
            // the step's first command of its own: what was downloaded before it is held by now
            for d in pending.drain(..) {
                why.push(format!(
                    "uses what it downloaded into `{d}` before holding it to the SHA-256 the job that made it gave as \
                     an output (first in the step that runs after the download: {TREE_FORM}, or {CHECK_FORM} for a file)"
                ));
            }
            for m in TEMP_PATH.captures_iter(l) {
                let (Some(whole), Some(path)) = (m.get(0), m.get(1)) else {
                    continue;
                };
                let path = path.as_str();
                if !downloaded.iter().any(|d| path.starts_with(&format!("{d}/"))) {
                    continue;
                }
                let before = &l[..whole.start()];
                let words: Vec<&str> = before.split_whitespace().collect();
                let made_executable = words.len() >= 2 && words[words.len() - 2] == "chmod";
                if (made_executable || starts_command(before)) && !checked.iter().any(|c| c == path) {
                    why.push(format!(
                        "runs `{path}`, a downloaded artifact's, unchecked: the step holds it first to the SHA-256 the \
                         job that made it gave as an output ({CHECK_FORM})"
                    ));
                    // one finding a path a step
                    checked.push(path.to_owned());
                }
            }
        }
    }
    for d in pending {
        why.push(format!(
            "downloads `{d}` and never holds it to the SHA-256 the job that made it gave as an output ({TREE_FORM}, or \
             {CHECK_FORM} for a file)"
        ));
    }
    why
}

/// The secret that signs the registry's index and the update manifest.
pub(crate) const SIGNING_KEY: &str = "secrets.NGFXE_REGISTRY_KEY";

/// The Android app's signing key, and with more behind it its password.
pub(crate) const ANDROID_KEY: &str = "secrets.NGFXE_ANDROID_KEY";

/// The environment that holds [`ANDROID_KEY`].
const ANDROID_ENVIRONMENT: &str = "android";

/// What is wrong with a job that holds the Android app's signing key ([`ANDROID_KEY`]) or names its environment. Who has
/// that key can make an update every installed app takes, so it is in reach of as little as can be: the job is in a
/// workflow of tags alone, holds no other secret but the submodule's read key, writes nothing, and uses no action but
/// GitHub's for the checkout and for artifacts, and ours for the submodule.
fn android_key_apart(job: &Job<'_>, tags_alone: bool) -> Vec<String> {
    const ACTIONS: [&str; 4] = [
        "actions/checkout@",
        "actions/download-artifact@",
        "actions/upload-artifact@",
        "./.github/actions/satellites",
    ];
    let named = job.environment.as_deref() == Some(ANDROID_ENVIRONMENT);
    let holds = job.lines.iter().any(|l| l.contains(ANDROID_KEY));
    let mut why = Vec::new();
    if !named && !holds {
        return why;
    }
    if !named || !holds {
        why.push(format!(
            "holds the Android app's signing key or names the environment `{ANDROID_ENVIRONMENT}`, and not both"
        ));
    }
    if !tags_alone {
        why.push("is of the Android app's signing key, in a workflow not of tags alone".to_owned());
    }
    let own = [ANDROID_KEY, READ_KEYS[0]];
    if let Some(l) = job.lines.iter().find(|l| secret_besides(l, &own)) {
        why.push(format!(
            "holds the Android app's signing key and another secret (`{}`)",
            l.trim()
        ));
    }
    if !job.writes.is_empty() {
        why.push(format!(
            "holds the Android app's signing key and may write ({})",
            job.writes.join(", ")
        ));
    }
    for l in &job.lines {
        let t = l.trim_start();
        if let Some(u) = t.strip_prefix("- uses: ").or_else(|| t.strip_prefix("uses: "))
            && !ACTIONS.iter().any(|a| u.starts_with(a))
        {
            why.push(format!(
                "holds the Android app's signing key and uses `{u}`: GitHub's actions for the checkout and for \
                 artifacts alone, and ./.github/actions/satellites"
            ));
        }
    }
    why
}

/// The one program a job holding [`SIGNING_KEY`] may run out of the runner's temporary folder: the tools job's xtask.
static SIGNING_XTASK: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r#"^\$RUNNER_TEMP/[^/"]+/xtask(?:\.exe)?$"#).expect("a pattern"));

/// What a job holding a signing key ([`SIGNING_KEY`], [`ANDROID_KEY`]) runs: no program out of the runner's temporary
/// folder but the tools job's xtask. A program fetched in the job (a build server's binary, a script out of an archive)
/// shares the runner with the step that signs: its files, GITHUB_ENV and GITHUB_PATH, and any process it leaves
/// running, so the key is within its reach whichever step's environment holds it. A program counts as run where a
/// command starts with it, where `chmod` makes it executable, and where a shell is handed it (`bash`, `sh`, `source`,
/// `.`, or `env`, `nohup`, `setsid`, `sudo` before it). The folder is read only as a quoted path (`"$RUNNER_TEMP/…"`)
/// or in a downloaded file's check ([`CHECK_FORM`]); any other form of it in such a job is refused.
pub(crate) fn signing_programs(lines: &[&str]) -> Vec<String> {
    if !lines
        .iter()
        .any(|l| [SIGNING_KEY, ANDROID_KEY].iter().any(|k| l.contains(k)))
    {
        return Vec::new();
    }
    let mut why = Vec::new();
    for step in steps(lines) {
        for l in run_lines(&step) {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let named = l.matches("RUNNER_TEMP").count() + l.matches("runner.temp").count();
            let quoted = TEMP_PATH.captures_iter(l).count();
            let checked = usize::from(CHECK_LINE.is_match(l));
            if named > quoted + checked {
                why.push(format!(
                    "holds the signing key and names the runner's temporary folder in a form this check cannot read \
                     (`{t}`): a quoted \"$RUNNER_TEMP/…\" path only"
                ));
            }
            for m in TEMP_PATH.captures_iter(l) {
                let (Some(whole), Some(path)) = (m.get(0), m.get(1)) else {
                    continue;
                };
                let path = path.as_str();
                if SIGNING_XTASK.is_match(path) {
                    continue;
                }
                let before = &l[..whole.start()];
                let words: Vec<&str> = before.split_whitespace().collect();
                let made_executable = words.len() >= 2 && words[words.len() - 2] == "chmod";
                let handed = words.last().is_some_and(|w| {
                    matches!(*w, "bash" | "sh" | "source" | "." | "env" | "nohup" | "setsid" | "sudo")
                });
                let how = if made_executable {
                    "makes executable"
                } else if handed {
                    "hands a shell"
                } else if starts_command(before) {
                    "runs"
                } else {
                    continue;
                };
                why.push(format!(
                    "holds the signing key and {how} `{path}`: a job holding it runs no program out of the runner's \
                     temporary folder but the tools job's xtask (sign in a job of its own)"
                ));
            }
        }
    }
    why
}

/// A step's commands, each whole: the lines of its `run:` with their `\` continuations joined, comments and blank lines
/// left out.
fn commands(run: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<String> = None;
    for l in run {
        let t = l.trim();
        if open.is_none() && (t.is_empty() || t.starts_with('#')) {
            continue;
        }
        let (text, more) = t.strip_suffix('\\').map_or((t, false), |s| (s.trim_end(), true));
        let whole = match open.take() {
            Some(mut c) => {
                c.push(' ');
                c.push_str(text);
                c
            }
            None => text.to_owned(),
        };
        if more {
            open = Some(whole);
        } else {
            out.push(whole);
        }
    }
    out.extend(open);
    out
}

/// The text of a simple command as [`simple_commands`] gives it: from its command's name (past the shell's words before a
/// command, `if`, `then`, `!`, …, and a variable's assignment for it alone), its words one space apart.
fn simple_command(text: &str) -> String {
    const BEFORE: [&str; 11] = [
        "if", "then", "elif", "else", "do", "while", "until", "!", "time", "exec", "{",
    ];
    let assignment = |w: &str| {
        w.split_once('=')
            .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let start = words
        .iter()
        .position(|w| !BEFORE.contains(w) && !assignment(w))
        .unwrap_or(words.len());
    words[start..].join(" ")
}

/// A command's simple commands, outside quotes: each one's text ([`simple_command`]) and whether its output is piped on
/// (`|` or `|&`, not `||`). A list's separators (`;`, `&&`, `||`, `&`), a command substitution and a subshell start a
/// new one; a redirection's `&` (`2>&1`, `&>`) does not.
fn simple_commands(command: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    let end = |current: &mut String, piped: bool, out: &mut Vec<(String, bool)>| {
        let text = simple_command(current);
        if !text.is_empty() {
            out.push((text, piped));
        }
        current.clear();
    };
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => {
                quote = None;
                current.push(c);
            }
            (Some('"'), '\\') => {
                current.push(c);
                current.extend(chars.next());
            }
            (Some(_), _) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                current.push(c);
            }
            (None, '\\') => {
                current.push(c);
                current.extend(chars.next());
            }
            // `>|`: a redirection's, over the shell's noclobber
            (None, '|') if current.ends_with('>') => current.push(c),
            (None, '|') => {
                let piped = chars.peek() != Some(&'|');
                if !piped || chars.peek() == Some(&'&') {
                    chars.next();
                }
                end(&mut current, piped, &mut out);
            }
            (None, '&') if current.ends_with(['>', '<']) || chars.peek() == Some(&'>') => current.push(c),
            (None, '&' | ';' | '(' | ')' | '`') => {
                if c == '&' && chars.peek() == Some(&'&') {
                    chars.next();
                }
                end(&mut current, false, &mut out);
            }
            (None, '$') if chars.peek() == Some(&'(') => {
                chars.next();
                end(&mut current, false, &mut out);
            }
            _ => current.push(c),
        }
    }
    end(&mut current, false, &mut out);
    out
}

/// A `gh api` call's path that names a job's or a run's log.
static LOG_PATH: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r#"/logs(?:["'?\s]|$)"#).expect("the log path's pattern"));

/// What hides a failure of gh's in a job's steps, each in words: a job's log fetched by `gh api` without
/// `--allow-escape-sequences` (gh gives nothing for a response holding terminal escape sequences, a log's colours, even
/// into a pipe or a file), and gh's output piped on in a step whose shell is not held to `pipefail` (`set -o pipefail`
/// before it, or `shell: bash`): a runner's default `bash -e` reads a pipe's last command alone, so gh's failure passes
/// unseen and what follows reads nothing.
pub(crate) fn hidden_gh_failures(lines: &[&str]) -> Vec<String> {
    let mut why = Vec::new();
    for step in steps(lines) {
        let mut pipefail = step.iter().any(|l| l.trim() == "shell: bash");
        for command in commands(&run_lines(&step)) {
            for (simple, piped) in simple_commands(&command) {
                let words: Vec<&str> = simple.split_whitespace().collect();
                if words.first() == Some(&"set") && words.contains(&"pipefail") {
                    pipefail = true;
                }
                if words.first() != Some(&"gh") {
                    continue;
                }
                if words.get(1) == Some(&"api")
                    && LOG_PATH.is_match(&simple)
                    && !words.contains(&"--allow-escape-sequences")
                {
                    why.push(format!(
                        "fetches a log without --allow-escape-sequences (`{simple}`): a log holds terminal colour codes, \
                         and gh then gives nothing"
                    ));
                }
                if piped && !pipefail {
                    why.push(format!(
                        "pipes gh's output on with no `set -o pipefail` before it in the step (`{simple}`): bash's -e \
                         reads a pipe's last command alone, so a failure of gh's passes unseen"
                    ));
                }
            }
        }
    }
    why
}

/// One of the submodules' own workflows: `label` its path from ngfxe's root.
#[inline(never)]
pub(crate) fn satellite_workflow(label: &str, text: &str, pinned: &regex::Regex, r: &mut Report) {
    let lines: Vec<&str> = text.lines().collect();
    if !lines.iter().any(|l| l.trim_end() == "permissions: {}") {
        r.fail(format!("{label}: no `permissions: {{}}` at the top"));
    }
    unpinned(label, text, pinned, r);
    let Some(at) = lines.iter().position(|l| *l == "jobs:") else {
        r.fail(format!("{label}: no jobs"));
        return;
    };
    let mut job: Option<(&str, bool)> = None;
    let check = |name: &str, guarded: bool, r: &mut Report| {
        if !guarded {
            r.fail(format!(
                "{label}: the job `{name}` is not guarded by `vars.NGFXE_ACTIONS == 'on'`"
            ));
        }
    };
    for l in &lines[at + 1..] {
        if let Some(name) = l.strip_prefix("  ").filter(|n| !n.starts_with(' ') && n.ends_with(':')) {
            if let Some((n, g)) = job.take() {
                check(n, g, r);
            }
            job = Some((name.trim_end_matches(':'), false));
            continue;
        }
        if let Some((_, g)) = job.as_mut()
            && l.starts_with("    if:")
        {
            *g |= l.contains("vars.NGFXE_ACTIONS == 'on'");
        }
        let t = l.trim_start();
        if let Some(u) = t.strip_prefix("- uses: ").or_else(|| t.strip_prefix("uses: "))
            && !u.starts_with("actions/create-github-app-token@")
        {
            r.fail(format!("{label}: `{u}`: no action but the App's token's (no checkout)"));
        }
        if l.contains("cargo ") || l.contains("npm ") || l.contains("npx ") {
            r.fail(format!("{label}: a build tool (`{}`)", t));
        }
        let mut rest = *l;
        while let Some(i) = rest.find("secrets.") {
            let tail = &rest[i + "secrets.".len()..];
            if !tail.starts_with("NGFXE_BUMP_APP_KEY") {
                r.fail(format!("{label}: a secret but the App's key (`{}`)", t));
            }
            rest = tail;
        }
        if l.contains("github.token") || l.contains("GITHUB_TOKEN") {
            r.fail(format!("{label}: the job's own token (`{t}`): the App's alone"));
        }
    }
    if let Some((n, g)) = job {
        check(n, g, r);
    }
}

/// The logs a remote machine writes, which no workflow prints: the images build server's.
pub(crate) const REMOTE_LOGS: [&str; 1] = ["build.log"];
/// The artifacts kept longer than a week, and how long: the app's build, which a release takes from dev's run.
pub(crate) const LONG_ARTIFACTS: [(&str, u32); 1] = [("app-build", 90)];

/// A workflow's logs and artifacts held clean: each finding a line of `r`.
pub(crate) fn clean_logs(file: &str, text: &str, r: &mut Report) {
    let lines: Vec<&str> = text.lines().collect();
    for l in &lines {
        let t = l.trim_start();
        if t.starts_with('#') {
            continue;
        }
        if l.contains("vars.CLOUDFLARE_ACCOUNT_ID") {
            r.fail(format!(
                ".github/workflows/{file}: vars.CLOUDFLARE_ACCOUNT_ID -- a variable is printed in its step's log: the \
                 account's ID is a secret"
            ));
        }
        let words: Vec<&str> = t
            .split(|c: char| c.is_whitespace() || c == ';' || c == '|' || c == '&')
            .collect();
        let prints = words
            .iter()
            .any(|w| ["tail", "cat", "head", "less", "more"].contains(w));
        if prints && REMOTE_LOGS.iter().any(|log| t.contains(log)) {
            r.fail(format!(
                ".github/workflows/{file}: `{t}` prints a remote machine's log (kept for the maintainer instead)"
            ));
        }
    }
    // a presigned link masked in its job; every artifact's retention
    let mut job_presigns = false;
    let mut job_masks = false;
    let mut job = "";
    let flush = |job: &str, presigns: bool, masks: bool, r: &mut Report| {
        if presigns && !masks {
            r.fail(format!(
                ".github/workflows/{file}: the job `{job}` makes a presigned link and masks none (::add-mask::)"
            ));
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if let Some(name) = l.strip_prefix("  ").filter(|n| !n.starts_with(' ') && n.ends_with(':')) {
            flush(job, job_presigns, job_masks, r);
            job = name.trim_end_matches(':');
            job_presigns = false;
            job_masks = false;
        }
        job_presigns |= l.contains("s3 presign");
        job_masks |= l.contains("::add-mask::");
        if l.contains("uses: actions/upload-artifact@") {
            let indent = l.len() - l.trim_start().len();
            let step: Vec<&str> = lines[i + 1..]
                .iter()
                .take_while(|x| x.trim().is_empty() || x.len() - x.trim_start().len() > indent)
                .copied()
                .collect();
            let field = |k: &str| {
                step.iter()
                    .find_map(|x| x.trim().strip_prefix(&format!("{k}: ")).map(str::trim))
            };
            let name = field("name").unwrap_or("?");
            let longest = LONG_ARTIFACTS.iter().find(|(n, _)| *n == name).map_or(7, |(_, d)| *d);
            match field("retention-days").and_then(|d| d.parse::<u32>().ok()) {
                Some(d) if d <= longest => {}
                Some(d) => r.fail(format!(
                    ".github/workflows/{file}: the artifact `{name}` kept {d} days: {longest} at most"
                )),
                None => r.fail(format!(
                    ".github/workflows/{file}: the artifact `{name}` names no retention-days"
                )),
            }
            let path = field("path").unwrap_or_default();
            if ["installers", "firmware"].iter().any(|w| path.contains(w)) {
                r.fail(format!(
                    ".github/workflows/{file}: the artifact `{name}` holds `{path}`: no installer, no firmware"
                ));
            }
        }
        i += 1;
    }
    flush(job, job_presigns, job_masks, r);
}

/// A job's `needs:` (one name, or a list): on its line, or over the lines below it -- a list in brackets a formatter
/// wrapped (to its closing bracket), or one name a line (`- name`).
fn needs<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let Some(at) = lines.iter().position(|l| l.starts_with("    needs:")) else {
        return Vec::new();
    };
    let names = |v: &'a str| {
        v.split(',')
            .map(|n| n.trim().trim_start_matches('[').trim_end_matches(']').trim())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
    };
    let first = lines[at]["    needs:".len()..].trim();
    let below = &lines[at + 1..];
    let wrapped = first.starts_with('[') && !first.contains(']');
    if wrapped || (first.is_empty() && below.first().is_some_and(|l| l.trim() == "[")) {
        let mut out = names(first);
        for l in below {
            out.extend(names(l));
            if l.contains(']') {
                break;
            }
        }
        return out;
    }
    if first.is_empty() {
        return below
            .iter()
            .map_while(|l| l.trim_start().strip_prefix("- ").filter(|_| l.starts_with("      -")))
            .map(str::trim)
            .collect();
    }
    names(first)
}

/// Whether `l` holds a secret whose name begins as none of a job's `own` (`secrets.NAME`): any other, or the job's token.
fn secret_besides(l: &str, own: &[&str]) -> bool {
    l.contains("github.token")
        || l.match_indices("secrets.")
            .any(|(at, _)| !own.iter().any(|k| l[at..].starts_with(k)))
}

/// What a job that makes a GitHub Release does wrong: it makes one without editing the one its tag may
/// have already, it shows one before its files are there or leaves it a draft, or it uploads a file a rerun finds there
/// already without `--clobber`.
fn github_release(lines: &[&str]) -> Vec<String> {
    // a command continued over lines (`\` at a line's end) read as one
    let text = lines.join("\n").replace("\\\n", " ");
    let commands: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && l.contains("gh release "))
        .collect();
    let has = |what: &str| commands.iter().any(|l| l.contains(what));
    let mut out = Vec::new();
    if has("gh release create") && !(has("gh release view") && has("gh release edit")) {
        out.push(
            "makes a GitHub Release without editing the one its tag may have already (made with the tag on GitHub's \
             page, or by a run before): `gh release view`, then `edit` or `create`"
                .to_owned(),
        );
    }
    for c in &commands {
        let words: Vec<&str> = c.split_whitespace().collect();
        if c.contains("gh release create") && !words.iter().any(|w| matches!(*w, "-d" | "--draft")) {
            out.push(format!(
                "shows a GitHub Release before its files are there: no `--draft` (`{c}`)"
            ));
        }
        if c.contains("gh release upload") && !words.contains(&"--clobber") {
            out.push(format!(
                "uploads without `--clobber`, which a rerun's upload of the same name refuses (`{c}`)"
            ));
        }
    }
    let publishes = |c: &str| c.contains("gh release edit") && c.split_whitespace().any(|w| w == "--draft=false");
    if has("gh release create") {
        let last = commands.last().is_some_and(|c| publishes(c));
        if !last || commands.iter().filter(|c| publishes(c)).count() != 1 {
            out.push(
                "publishes its GitHub Release before its files are up, or leaves it a draft: its last `gh release` \
                 command, and no other, is the `edit` with `--draft=false`"
                    .to_owned(),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_told_by_their_kind_and_name() {
        let docs =
            documents("kind: A\nmetadata:\n  name: one\n---\n# c\nkind: B\nmetadata:\n  labels: {}\n  name: two\n");
        let got: Vec<_> = docs.iter().map(|(_, k, n)| (k.as_str(), n.as_str())).collect();
        assert_eq!(got, [("A", "one"), ("B", "two")]);
    }

    /// The tree's own two builds of the programs are alike, and each way apart is told.
    #[test]
    fn the_programs_are_built_one_way() {
        let root = crate::util::tree::repo_root();
        let read = |p: &str| std::fs::read_to_string(root.join(".github/workflows").join(p)).unwrap();
        let (release, ahead) = (read("release.yml"), read("desktop.yml"));
        assert_eq!(builds_apart(&release, &ahead), Vec::<String>::new());
        let apart = |ahead: &str| builds_apart(&release, ahead).len();
        // another runner is another in both of its Windows jobs
        assert_eq!(apart(&ahead.replace("windows-2025", "windows-2022")), 2);
        assert_eq!(apart(&ahead.replace("--quiet -p xtask", "--release -p xtask")), 1);
        assert_eq!(
            apart(&ahead.replace("CARGO_INCREMENTAL: \"0\"", "CARGO_INCREMENTAL: \"1\"")),
            1
        );
        assert_eq!(apart(&ahead.replace("actions/desktop-programs", "actions/other")), 1);
        assert_eq!(apart(&ahead.replace("actions/android-app", "actions/other")), 1);
        for beside in [
            "xtask-windows/xtask.exe\" desktop --bundle",
            "xtask/xtask\" android build --no-web",
        ] {
            let beside = format!("        run: |\n          \"$RUNNER_TEMP/{beside}\n");
            assert_eq!(apart(&format!("{ahead}{beside}")), 1, "{beside}");
        }
        // no such workflow, or none of its jobs
        assert_eq!(apart(""), 6);
    }

    /// The tree's own two deploys of the landing page are alike, and each way apart is told.
    #[test]
    fn the_landing_page_is_deployed_one_way() {
        let root = crate::util::tree::repo_root();
        let read = |p: &str| std::fs::read_to_string(root.join(".github/workflows").join(p)).unwrap();
        let (release, alone) = (read("release.yml"), read("site.yml"));
        assert_eq!(site_jobs_apart(&release, &alone), Vec::<String>::new());
        for (is, was) in [
            // the build's, the deploy's
            ("NGFXE_ENV: prod", "NGFXE_ENV: dev"),
            (
                "run: .github/scripts/tree-sha256.sh \"$RUNNER_TEMP/site\" \"$SITE_SHA256\"",
                "run: true",
            ),
            ("environment: release", "environment: dev"),
            // its tag, and the group
            ("      - site-v*", "      - v*"),
            ("  group: release", "  group: site"),
        ] {
            assert!(alone.contains(is), "{is}");
            assert_eq!(site_jobs_apart(&release, &alone.replace(is, was)).len(), 1, "{was}");
        }
        // a release on the page's tag too; no such workflow, or none of its jobs
        let both = release.replacen("      - v*\n", "      - v*\n      - site-v*\n", 1);
        assert_eq!(site_jobs_apart(&both, &alone).len(), 1);
        assert_eq!(site_jobs_apart(&release, "").len(), 4);
    }

    #[test]
    fn a_jobs_needs_are_read_on_its_line_or_over_the_lines_below_it() {
        assert_eq!(needs(&["    needs: p", "    if: x"]), ["p"]);
        assert_eq!(needs(&["  g:", "    needs: [p, w]", "    if: x"]), ["p", "w"]);
        // a list a formatter wrapped, its bracket on the line or on the next
        let wrapped = [
            "    needs:",
            "      [",
            "        p,",
            "        w,",
            "      ]",
            "    if: x",
        ];
        assert_eq!(needs(&wrapped), ["p", "w"]);
        assert_eq!(needs(&["    needs: [p,", "      w]", "    if: x"]), ["p", "w"]);
        // one name a line
        assert_eq!(
            needs(&["    needs:", "      - p", "      - w", "    if: x"]),
            ["p", "w"]
        );
        assert!(needs(&["    if: x"]).is_empty());
    }

    #[test]
    fn a_workflow_is_held_to_the_rules() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let good = "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  a:\n    if: vars.NGFXE_ACTIONS \
                    == 'on' && vars.NGFXE_PUBLISH == 'on'\n    environment: release\n    runs-on: ubuntu-24.04\n    \
                    steps:\n      - uses: actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955\n";
        let mut r = Report::new("t");
        workflow("release.yml", good, &re, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        let bad = good
            .replace(" && vars.NGFXE_PUBLISH == 'on'", "")
            .replace("@08eba0b27e820071cde6df949e0beb9ba4906955", "@v4")
            .replace("  push:\n    tags: [v*]\n", "  pull_request:\n");
        let mut r = Report::new("t");
        workflow("release.yml", &bad, &re, &mut r);
        // not pinned; no NGFXE_PUBLISH; a pull request reaches the environment; release not of tags alone
        assert_eq!(r.failures.len(), 4, "{:?}", r.failures);
        // a job running xtask takes the submodules first (one of no environment: a job holding a secret compiles nothing)
        let plain = good.replace("    environment: release\n", "");
        let xtask = format!("{plain}      - run: cargo xtask deploy check\n");
        let mut r = Report::new("t");
        workflow("release.yml", &xtask, &re, &mut r);
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        let with =
            format!("{plain}      - uses: ./.github/actions/satellites\n      - run: cargo xtask deploy check\n");
        let mut r = Report::new("t");
        workflow("release.yml", &with, &re, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        // a job that writes the packages: the publish step alone, no build tool, no other action
        let publish = "on:\n  push:\n    branches: [main]\npermissions:\n  contents: read\njobs:\n  p:\n    if: \
                       vars.NGFXE_ACTIONS == 'on'\n    permissions:\n      contents: read\n      packages: write\n    \
                       steps:\n      - uses: actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955\n      - run: \
                       deploy/publish/push.sh x\n";
        let mut r = Report::new("t");
        workflow("dev.yml", publish, &re, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        for (bad, why) in [
            ("deploy/publish/push.sh x", "cargo build"),
            ("deploy/publish/push.sh x", "npm ci"),
        ] {
            let mut r = Report::new("t");
            workflow("dev.yml", &publish.replace(bad, why), &re, &mut r);
            assert_eq!(
                r.failures.len(),
                3,
                "{why}: a build tool, a secret's holder compiling, and no publish step: {:?}",
                r.failures
            );
        }
        let other = format!("{publish}      - uses: docker/login-action@08eba0b27e820071cde6df949e0beb9ba4906955\n");
        let mut r = Report::new("t");
        workflow("dev.yml", &other, &re, &mut r);
        assert_eq!(r.failures.len(), 1, "another action: {:?}", r.failures);
        let mut r = Report::new("t");
        workflow(
            "dev.yml",
            &publish.replace("packages: write", "id-token: write"),
            &re,
            &mut r,
        );
        assert_eq!(
            r.failures.len(),
            1,
            "only packages and contents are written: {:?}",
            r.failures
        );
        // a job that holds a secret compiles nothing; the submodule's read key alone is no secret of that kind
        let held = "on:\n  push:\n    branches: [main]\npermissions:\n  contents: read\njobs:\n  c:\n    if: \
                    vars.NGFXE_ACTIONS == 'on' && vars.NGFXE_PUBLISH == 'on'\n    environment: dev\n    steps:\n      - uses: \
                    ./.github/actions/satellites\n      - run: ./xtask images catalogue\n";
        let mut r = Report::new("t");
        workflow("dev.yml", held, &re, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        for compiling in [
            "cargo xtask images catalogue",
            "cargo build -p xtask",
            "npm ci",
            "npm run build",
            "npx tsc",
        ] {
            let mut r = Report::new("t");
            workflow(
                "dev.yml",
                &held.replace("./xtask images catalogue", compiling),
                &re,
                &mut r,
            );
            assert_eq!(r.failures.len(), 1, "{compiling}: {:?}", r.failures);
        }
        let mut r = Report::new("t");
        workflow(
            "dev.yml",
            &held.replace("./xtask images catalogue", "npm ci --ignore-scripts"),
            &re,
            &mut r,
        );
        assert!(r.ok(), "npm ci with no scripts compiles nothing: {:?}", r.failures);
        let token = held.replace("    environment: dev\n", "").replace(
            "      - run: ./xtask images catalogue\n",
            "      - env:\n          GH_TOKEN: ${{ github.token }}\n        run: cargo xtask affected\n",
        );
        let mut r = Report::new("t");
        workflow("dev.yml", &token, &re, &mut r);
        assert_eq!(r.failures.len(), 1, "the job's own token: {:?}", r.failures);
        let build = held.replace("    environment: dev\n", "").replace(
            "      - run: ./xtask images catalogue\n",
            "      - with:\n          assets-key: ${{ secrets.NGFXE_ASSETS_KEY }}\n      - run: cargo xtask web build\n",
        );
        let mut r = Report::new("t");
        workflow("dev.yml", &build, &re, &mut r);
        assert!(r.ok(), "a build holds the read key alone: {:?}", r.failures);
        // a composite action's own actions pinned too
        let mut r = Report::new("t");
        unpinned(
            "a/action.yml",
            "    - uses: actions/checkout@v4\n    - uses: ./x\n",
            &re,
            &mut r,
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    }

    #[test]
    fn a_github_release_found_made_is_edited_and_a_new_one_shown_with_its_files() {
        let check = |text: &str| github_release(&text.lines().collect::<Vec<_>>());
        let good = "      - run: |\n          if found=$(gh release view \"$TAG\" --json tagName 2>&1); then\n            gh \
                    release edit \"$TAG\" --title t --notes-file n\n          \
                    elif [[ \"$found\" == *\"release not found\"* ]]; then\n            gh release create \"$TAG\" \
                    --draft --verify-tag --title t \\\n              --notes-file n\n          fi\n          # gh release \
                    upload, a comment\n          gh release upload \"$TAG\" --clobber f\n          gh release edit \
                    \"$TAG\" --draft=false --prerelease=false\n";
        assert!(check(good).is_empty(), "{:?}", check(good));
        // made alone: a release its tag has already (GitHub's page, a rerun) fails it
        assert_eq!(
            check(
                "      - run: |\n          gh release create \"$TAG\" --draft --verify-tag --title t\n          gh release \
                 edit \"$TAG\" --draft=false\n"
            )
            .len(),
            1
        );
        // shown at once, left a draft, or published before its files are up
        assert_eq!(check(&good.replace("--draft --verify-tag", "--verify-tag")).len(), 1);
        assert_eq!(check(&good.replace(" --draft=false", "")).len(), 1);
        assert_eq!(
            check(&good.replace("--notes-file n\n          elif", "--draft=false\n          elif")).len(),
            1
        );
        let (files, publish) = good.split_at(good.find("          gh release upload").unwrap());
        let (upload, publish) = publish.split_at(publish.find("          gh release edit").unwrap());
        assert_eq!(check(&format!("{files}{publish}{upload}")).len(), 1);
        // an upload a rerun's same names refuse
        assert_eq!(check(&good.replace("--clobber ", "")).len(), 1);
        // read from the workflow, by the job that holds the lines
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let workflow_of = |steps: &str| {
            format!(
                "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  g:\n    if: vars.NGFXE_ACTIONS \
                 == 'on'\n    permissions:\n      contents: write\n    steps:\n{steps}"
            )
        };
        let mut r = Report::new("t");
        workflow("release.yml", &workflow_of(good), &re, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        let mut r = Report::new("t");
        workflow(
            "release.yml",
            &workflow_of(
                "      - run: |\n          gh release create v1 --draft --verify-tag\n          gh release edit v1 \
                 --draft=false\n",
            ),
            &re,
            &mut r,
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        assert!(
            r.failures[0].contains("the job `g` makes a GitHub Release without editing"),
            "{:?}",
            r.failures
        );
    }

    /// The wait on Argo CD: after the gateway's publish, before the GitHub Release, holding its tokens alone.
    #[test]
    fn the_wait_on_argocd_follows_the_publish_and_holds_its_tokens_alone() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let checkout = "actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955";
        let good = format!(
            "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  p:\n    if: vars.NGFXE_ACTIONS == 'on'\n    \
             permissions:\n      contents: read\n      packages: write\n    steps:\n      - uses: {checkout}\n      - run: \
             deploy/publish/gateway.sh build x\n  w:\n    needs: [p]\n    if: vars.NGFXE_ACTIONS == 'on' && \
             vars.NGFXE_PUBLISH == 'on'\n    environment: release\n    steps:\n      - uses: {checkout}\n      - env:\n          \
             ARGOCD_TOKEN: ${{{{ secrets.ARGOCD_TOKEN }}}}\n          ARGOCD_ACCESS_ID: ${{{{ secrets.ARGOCD_ACCESS_ID }}}}\n        \
             run: node deploy/argocd/wait.mjs\n  g:\n    needs: [p, w]\n    if: vars.NGFXE_ACTIONS == 'on'\n    \
             permissions:\n      contents: write\n    steps:\n      - run: |\n          gh release view v1 || true\n          \
             gh release create v1 --draft --verify-tag\n          gh release edit v1 --draft=false\n"
        );
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("release.yml", text, &re, &mut r);
            r.failures
        };
        assert!(check(&good).is_empty(), "{:?}", check(&good));
        for (from, to, why) in [
            (
                "          ARGOCD_ACCESS_ID: ${{ secrets.ARGOCD_ACCESS_ID }}\n",
                "          ARGOCD_ACCESS_ID: ${{ secrets.ARGOCD_ACCESS_ID }}\n          K: ${{ secrets.NGFXE_ASSETS_KEY }}\n",
                "another secret",
            ),
            (
                "          ARGOCD_ACCESS_ID: ${{ secrets.ARGOCD_ACCESS_ID }}\n",
                "          ARGOCD_ACCESS_ID: ${{ secrets.ARGOCD_ACCESS_ID }}\n          T: ${{ github.token }}\n",
                "the job's own token",
            ),
            ("    needs: [p, w]\n", "    needs: [p]\n", "a Release not waiting"),
            (
                "  w:\n    needs: [p]\n",
                "  w:\n    needs: [x]\n",
                "a wait not after the publish",
            ),
            (
                "        run: node deploy/argocd/wait.mjs\n",
                "        run: node other.mjs\n",
                "no wait run",
            ),
        ] {
            let bad = good.replace(from, to);
            assert_ne!(bad, good, "{why}");
            assert!(!check(&bad).is_empty(), "{why}: not told");
        }
        let built = good.replace(
            "        run: node deploy/argocd/wait.mjs\n",
            "        run: npm ci && node deploy/argocd/wait.mjs\n",
        );
        assert!(
            check(&built).len() >= 2,
            "a build tool, and compiling with a secret: {:?}",
            check(&built)
        );
    }

    /// A program out of a downloaded artifact runs only after the step that runs it has held it to the SHA-256 the job
    /// that made it gave as an output: no check, a check after it runs, a digest any job could set, a job not needed,
    /// another file checked, a later step's run unchecked -- each told; a path given to a command is no run.
    #[test]
    fn a_downloaded_program_is_held_to_its_digest_first() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let check_line = "          echo \"$XTASK_SHA256  $RUNNER_TEMP/xtask/xtask\" | sha256sum --strict -c -\n";
        let chmod = "          chmod +x \"$RUNNER_TEMP/xtask/xtask\"\n";
        let good = format!(
            "on:\n  push:\n    branches: [main]\npermissions:\n  contents: read\njobs:\n  c:\n    needs: [tools, plan]\n    \
             if: vars.NGFXE_ACTIONS == 'on' && vars.NGFXE_PUBLISH == 'on'\n    environment: dev\n    steps:\n      - uses: \
             ./.github/actions/satellites\n      - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333\n        \
             with:\n          name: xtask\n          path: ${{{{ runner.temp }}}}/xtask\n      - name: run it\n        env:\n          \
             XTASK_SHA256: ${{{{ needs.tools.outputs.xtask }}}}\n        run: |\n{check_line}{chmod}          \"$RUNNER_TEMP/xtask/xtask\" \
             images catalogue --env dev\n"
        );
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("dev.yml", text, &re, &mut r);
            r.failures
        };
        assert!(check(&good).is_empty(), "{:?}", check(&good));
        for (from, to, why) in [
            (check_line.to_owned(), String::new(), "no check"),
            (
                format!("{check_line}{chmod}"),
                format!("{chmod}{check_line}"),
                "the check after the program is made executable",
            ),
            (
                String::from("needs.tools.outputs.xtask"),
                String::from("vars.XTASK"),
                "a digest any job could set",
            ),
            (
                String::from("needs: [tools, plan]"),
                String::from("needs: [plan]"),
                "the output of a job it does not need",
            ),
            (
                String::from("  $RUNNER_TEMP/xtask/xtask\" | sha256sum"),
                String::from("  $RUNNER_TEMP/xtask/other\" | sha256sum"),
                "another file checked",
            ),
        ] {
            let bad = good.replace(&from, &to);
            assert_ne!(bad, good, "{why}");
            assert!(!check(&bad).is_empty(), "{why}: not told");
        }
        let again = format!("{good}      - name: again\n        run: \"$RUNNER_TEMP/xtask/xtask\" images due\n");
        assert_eq!(check(&again).len(), 1, "a later step's run: {:?}", check(&again));
        let checked_again = format!(
            "{good}      - name: again\n        env:\n          XTASK_SHA256: ${{{{ needs.tools.outputs.xtask }}}}\n        run: \
             |\n{check_line}          \"$RUNNER_TEMP/xtask/xtask\" images due\n"
        );
        assert!(check(&checked_again).is_empty(), "{:?}", check(&checked_again));
        let argument = good.replace(
            "          \"$RUNNER_TEMP/xtask/xtask\" images catalogue --env dev\n",
            "          ls -l \"$RUNNER_TEMP/xtask/xtask\"\n",
        );
        assert!(check(&argument).is_empty(), "{:?}", check(&argument));
        let own = good.replace(
            &format!("{chmod}          \"$RUNNER_TEMP/xtask/xtask\" images catalogue --env dev\n"),
            "          chmod +x \"$RUNNER_TEMP/built/xtask\"\n          \"$RUNNER_TEMP/built/xtask\" images catalogue\n",
        );
        assert!(check(&own).is_empty(), "a program of the job's own: {:?}", check(&own));
        for (form, starts) in [
            ("", true),
            ("   ", true),
            ("x", false),
            ("echo \"v=$(", true),
            ("elif", true),
            ("a |", true),
            ("cp", false),
            ("--from", false),
        ] {
            assert_eq!(starts_command(form), starts, "{form}");
        }
    }

    /// What a job downloads is held to the SHA-256 the job that made it gave before anything uses it: first in the step
    /// that runs after the download, a folder by the script and a file by sha256sum; told when missing, late in the step,
    /// in a later step, against a value any job could set, or never.
    #[test]
    fn a_downloaded_artifact_is_held_to_its_digest_before_any_use() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let job = |steps: &str| {
            format!(
                "on:\n  push:\n    branches: [main]\npermissions:\n  contents: read\njobs:\n  d:\n    needs: [plan, b]\n    if: \
                 vars.NGFXE_ACTIONS == 'on' && vars.NGFXE_PUBLISH == 'on'\n    environment: dev\n    steps:\n      - uses: \
                 actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1\n      - uses: \
                 actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333\n        with:\n          name: app-dev\n          \
                 path: ${{{{ runner.temp }}}}/app\n{steps}"
            )
        };
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("dev.yml", text, &re, &mut r);
            r.failures
        };
        let held = "      - name: held\n        env:\n          APP_SHA256: ${{ needs.b.outputs.app }}\n        run: \
                    .github/scripts/tree-sha256.sh \"$RUNNER_TEMP/app\" \"$APP_SHA256\"\n";
        let deploy =
            "      - name: deployed\n        run: wrangler deploy --config \"$RUNNER_TEMP/app/wrangler.jsonc\"\n";
        let good = job(&format!("{held}{deploy}"));
        assert!(check(&good).is_empty(), "{:?}", check(&good));
        assert_eq!(check(&job(deploy)).len(), 1, "none: {:?}", check(&job(deploy)));
        let after = job(&format!("{deploy}{held}"));
        assert_eq!(check(&after).len(), 1, "a step that runs first: {:?}", check(&after));
        let any = job(&format!("{}{deploy}", held.replace("needs.b.outputs.app", "vars.APP")));
        assert!(!check(&any).is_empty(), "a value any job could set");
        let late = job(
            "      - name: late\n        env:\n          APP_SHA256: ${{ needs.b.outputs.app }}\n        run: |\n          ls\n          \
             .github/scripts/tree-sha256.sh \"$RUNNER_TEMP/app\" \"$APP_SHA256\"\n",
        );
        assert_eq!(check(&late).len(), 1, "a command before the check: {:?}", check(&late));
        let within_if = job(
            "      - name: if\n        env:\n          APP_SHA256: ${{ needs.b.outputs.app }}\n          DONE: x\n        run: |\n          \
             if [ \"$DONE\" = success ]; then\n            .github/scripts/tree-sha256.sh \"$RUNNER_TEMP/app\" \"$APP_SHA256\"\n          \
             fi\n          wrangler deploy --config \"$RUNNER_TEMP/app/wrangler.jsonc\"\n",
        );
        assert!(check(&within_if).is_empty(), "{:?}", check(&within_if));
        let file = job(
            "      - name: file\n        env:\n          TAR_SHA256: ${{ needs.b.outputs.tar }}\n        run: |\n          echo \
             \"$TAR_SHA256  $RUNNER_TEMP/app/gateway.tar\" | sha256sum --strict -c -\n          wrangler deploy --config \
             \"$RUNNER_TEMP/app/wrangler.jsonc\"\n",
        );
        assert!(check(&file).is_empty(), "{:?}", check(&file));
        assert_eq!(
            check(&job("")).len(),
            1,
            "downloaded and never held: {:?}",
            check(&job(""))
        );
        for (t, is) in [
            ("if [ \"$X\" = y ]; then", true),
            ("elif [ \"$X\" = z ]; then", true),
            ("else", true),
            ("fi", true),
            ("iffy", false),
            ("echo then", false),
        ] {
            assert_eq!(control(t), is, "{t}");
        }
    }

    /// A job holding the signing key runs no program out of the runner's temporary folder but the tools job's xtask:
    /// the images workflow once ran the build server's binary in the job whose next step signed.
    #[test]
    fn a_job_holding_the_signing_key_runs_xtask_alone() {
        let step = |env: &str, run: &str| {
            let run: String = run.lines().map(|l| format!("          {l}\n")).collect();
            format!("      - name: s\n        env:\n{env}        run: |\n{run}")
        };
        let job = |steps: &[String]| format!("    environment: images\n    steps:\n{}", steps.concat());
        let check = |text: &str| signing_programs(&text.lines().collect::<Vec<_>>());
        let key = "          NGFXE_REGISTRY_KEY: ${{ secrets.NGFXE_REGISTRY_KEY }}\n          XTASK_SHA256: x\n";
        let store = "          AWS_ACCESS_KEY_ID: ${{ secrets.NGFXE_S3_ACCESS_KEY_ID }}\n";
        let sign = step(
            key,
            "echo \"$XTASK_SHA256  $RUNNER_TEMP/xtask/xtask\" | sha256sum --strict -c -\nchmod +x \
             \"$RUNNER_TEMP/xtask/xtask\"\n\"$RUNNER_TEMP/xtask/xtask\" images catalogue --env dev \\\n  --files \
             \"https://$ACCOUNT.r2.cloudflarestorage.com/ngfxe-files\"",
        );
        let alone = job(std::slice::from_ref(&sign));
        assert!(check(&alone).is_empty(), "{:?}", check(&alone));
        // the build server's binary fetched, made executable and run, a step before the one that signs
        let binary = step(
            store,
            "aws s3 cp --only-show-errors \"s3://ngfxe-ci/staging/$RUN/ngfxe\" \"$RUNNER_TEMP/ngfxe\" --endpoint-url \
             \"$eu\"\nchmod +x \"$RUNNER_TEMP/ngfxe\"\n\"$RUNNER_TEMP/ngfxe\" factory publish --from \"$eu\"",
        );
        let unkeyed = job(std::slice::from_ref(&binary));
        let both = job(&[binary, sign]);
        assert_eq!(check(&both).len(), 2, "{:?}", check(&both));
        assert!(
            check(&both)[0].contains("makes executable `$RUNNER_TEMP/ngfxe`"),
            "{:?}",
            check(&both)
        );
        assert!(
            check(&both)[1].contains("runs `$RUNNER_TEMP/ngfxe`"),
            "{:?}",
            check(&both)
        );
        assert!(check(&unkeyed).is_empty(), "a job without the key");
        for (run, what) in [
            ("bash \"$RUNNER_TEMP/x.sh\"", "a script handed to a shell"),
            ("ls && \"$RUNNER_TEMP/bin/tool\" --version", "a program after &&"),
            ("$RUNNER_TEMP/x/run", "an unquoted path"),
            ("\"${RUNNER_TEMP}/x/run\"", "a braced name"),
        ] {
            let one = job(&[step(key, run)]);
            assert_eq!(check(&one).len(), 1, "{what}: {:?}", check(&one));
        }
        // release.yml's update manifest: its folders read and written, only xtask run
        let manifest = step(
            key,
            ".github/scripts/tree-sha256.sh \"$RUNNER_TEMP/desktop\" \"$DESKTOP_SHA256\"\ngh release download \
             \"$PREVIOUS\" --repo \"$GITHUB_REPOSITORY\" --pattern \"$f\" --dir \"$RUNNER_TEMP/desktop\"\nchmod +x \
             \"$RUNNER_TEMP/xtask/xtask\"\n\"$RUNNER_TEMP/xtask/xtask\" release update-manifest --version \"$VERSION\" \
             --dir \"$RUNNER_TEMP/desktop\"\nmkdir -p \"$RUNNER_TEMP/update-manifest\"\ncp \
             \"$RUNNER_TEMP/desktop/ngfxe-update.json\" \"$RUNNER_TEMP/update-manifest/\"\necho \
             \"sha256=$(.github/scripts/tree-sha256.sh \"$RUNNER_TEMP/update-manifest\")\" >> \"$GITHUB_OUTPUT\"",
        );
        let manifest = job(&[manifest]);
        assert!(check(&manifest).is_empty(), "{:?}", check(&manifest));
    }

    /// The Android app's signing key: in the tree's release, in its own environment, and each way out of its bounds told.
    #[test]
    fn the_android_key_is_in_a_job_of_its_own() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let checkout = "actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955";
        let good = format!(
            "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  s:\n    if: vars.NGFXE_ACTIONS == 'on' \
             && vars.NGFXE_PUBLISH == 'on'\n    environment: android\n    steps:\n      - uses: {checkout}\n      - uses: \
             ./.github/actions/satellites\n        with:\n          assets-key: ${{{{ secrets.NGFXE_ASSETS_KEY }}}}\n      \
             - env:\n          NGFXE_ANDROID_KEY: ${{{{ secrets.NGFXE_ANDROID_KEY }}}}\n          \
             NGFXE_ANDROID_KEY_PASSWORD: ${{{{ secrets.NGFXE_ANDROID_KEY_PASSWORD }}}}\n        run: |\n          \
             \"$RUNNER_TEMP/xtask/xtask\" android sign a b\n"
        );
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("release.yml", text, &re, &mut r);
            r.failures
        };
        assert!(check(&good).is_empty(), "{:?}", check(&good));
        for (from, to, why) in [
            ("    tags: [v*]\n", "    branches: [main]\n", "a push to main"),
            ("environment: android", "environment: images", "another environment"),
            (
                "secrets.NGFXE_ANDROID_KEY",
                "secrets.NGFXE_ASSETS_KEY",
                "an environment without its key",
            ),
            (
                "    steps:\n",
                "    env:\n      T: ${{ secrets.NGFXE_REGISTRY_KEY }}\n    steps:\n",
                "another secret",
            ),
            (
                "    steps:\n",
                "    env:\n      T: ${{ github.token }}\n    steps:\n",
                "its token",
            ),
            (
                "      - uses: ./.github/actions/satellites\n",
                "      - uses: ./.github/actions/satellites\n      - uses: \
                 actions/setup-java@08eba0b27e820071cde6df949e0beb9ba4906955\n",
                "another action",
            ),
            ("android sign a b", "android build", "a build beside the key"),
            (
                "$RUNNER_TEMP/xtask/xtask",
                "$RUNNER_TEMP/tools/apksigner",
                "another program",
            ),
        ] {
            let bad = good.replace(from, to);
            assert_ne!(bad, good, "{why}");
            assert!(!check(&bad).is_empty(), "{why}: not told");
        }
        let writes = good.replace("    steps:\n", "    permissions:\n      packages: write\n    steps:\n");
        assert!(
            check(&writes).iter().any(|w| w.contains("signing key and may write")),
            "{:?}",
            check(&writes)
        );
    }

    /// A failure of gh's is never hidden: a log is fetched with --allow-escape-sequences (gh gives nothing for a response
    /// holding terminal colour codes, a log's), and gh's output is piped on only where the step's shell keeps a pipe's
    /// failure (`set -o pipefail`, or `shell: bash`). A release's plan once read an empty log so, under the runner's
    /// `bash -e`, and said its dev build lacked the digest it held.
    #[test]
    fn a_failure_of_gh_is_never_hidden() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let job = |shell: &str, run: &str| {
            let run: String = run.lines().map(|l| format!("          {l}\n")).collect();
            format!(
                "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  plan:\n    if: vars.NGFXE_ACTIONS \
                 == 'on'\n    steps:\n      - name: the digest\n{shell}        run: |\n{run}"
            )
        };
        let check = |shell: &str, run: &str| {
            let mut r = Report::new("t");
            workflow("release.yml", &job(shell, run), &re, &mut r);
            r.failures
        };
        let fetch = "gh api \"repos/$GITHUB_REPOSITORY/actions/jobs/$job/logs\"";
        let fixed = "gh api --allow-escape-sequences \"repos/$GITHUB_REPOSITORY/actions/jobs/$job/logs\"";
        let into = "| tr -d '\\r' > \"$RUNNER_TEMP/app-build.log\"";
        let found = check("", &format!("{fetch} {into}"));
        assert_eq!(
            found.len(),
            2,
            "the form that failed: no flag, and a pipe under bash -e: {found:?}"
        );
        assert!(found[0].contains("--allow-escape-sequences"), "{found:?}");
        assert!(found[1].contains("set -o pipefail"), "{found:?}");
        let good = format!("set -o pipefail\nif ! {fixed} \\\n  {into}; then\n  exit 1\nfi");
        assert!(check("", &good).is_empty(), "{:?}", check("", &good));
        assert_eq!(check("", &format!("{fixed} {into}")).len(), 1, "the flag alone");
        assert_eq!(
            check("", &format!("set -o pipefail\n{fetch} {into}")).len(),
            1,
            "pipefail alone"
        );
        assert!(
            check("        shell: bash\n", &format!("{fixed} {into}")).is_empty(),
            "shell: bash keeps pipefail"
        );
        for (run, n) in [
            // a pipe within jq's quotes is jq's, not the shell's; `||` is no pipe; a file is no pipe
            (
                "have=$(gh release view \"$P\" --json assets --jq '.assets[] | .name')",
                0,
            ),
            ("gh api \"repos/x/actions/runs/1/jobs\" > jobs.json || exit 1", 0),
            ("found=$(gh release view \"$TAG\" --json tagName --jq .tagName 2>&1)", 0),
            (
                "gh api --allow-escape-sequences \"repos/x/actions/runs/1/logs\" > logs.zip",
                0,
            ),
            ("echo \"$(date) gh api x\" | cat", 0),
            ("set -euo pipefail\ngh api x | cat", 0),
            ("pwd -P >| here.txt", 0),
            ("gh api \"repos/x/actions/jobs/2/logs\" > job.log", 1),
            ("n=$(gh api \"repos/x/actions/runs/1/jobs\" | jq length)", 1),
            ("gh api x 2>&1 | tr -d '\\r'", 1),
            ("gh api x |& cat", 1),
            ("GH_PAGER= gh api x | cat", 1),
            ("if gh api x | grep -q y; then\n  echo y\nfi", 1),
            ("gh api x | cat\nset -o pipefail", 1),
        ] {
            assert_eq!(check("", run).len(), n, "{run}: {:?}", check("", run));
        }
        // the repository's workflows, as the deploy check reads them
        let mut r = Report::new("t");
        workflows(&crate::util::tree::repo_root(), &mut r).expect("the workflows read");
        let gh: Vec<&String> = r
            .failures
            .iter()
            .filter(|f| f.contains("--allow-escape-sequences") || f.contains("pipefail"))
            .collect();
        assert!(gh.is_empty(), "{gh:?}");
    }

    /// The tools job's xtask, run out of its artifact: one of xtask's runs (the submodules first), and compiling unless
    /// its command reads alone ([`RUNS_NOTHING`]) -- so a job holding a secret runs no build through it.
    #[test]
    fn an_xtask_out_of_its_artifact_is_held_as_cargo_xtask_is() {
        for (line, command, compiling) in [
            (
                "\"$RUNNER_TEMP/xtask/xtask\" images catalogue --env dev \\",
                "images catalogue",
                false,
            ),
            (
                "  \"$RUNNER_TEMP/xtask/xtask\" affected --base \"$base\" --outputs",
                "affected",
                false,
            ),
            (
                "echo \"v=$(\"$RUNNER_TEMP/xtask/xtask\" release version)\"",
                "release version",
                false,
            ),
            (
                "\"$RUNNER_TEMP/xtask/xtask\" release update-manifest --dir d",
                "release update-manifest",
                false,
            ),
            (
                "\"$RUNNER_TEMP/xtask/xtask\" web build --themes default",
                "web build",
                true,
            ),
            (
                "\"$RUNNER_TEMP/xtask/xtask\" gateway image --port 1",
                "gateway image",
                true,
            ),
            ("\"$RUNNER_TEMP/xtask/xtask\" app stage --env dev", "app stage", true),
            (
                "\"$RUNNER_TEMP/xtask-windows/xtask.exe\" desktop --bundle",
                "desktop",
                true,
            ),
            ("\"$RUNNER_TEMP/xtask/xtask\" images build", "images build", true),
        ] {
            assert_eq!(artifact_xtask(line).as_deref(), Some(command), "{line}");
            assert_eq!(compiles(line), compiling, "{line}");
        }
        assert_eq!(artifact_xtask("chmod +x \"$RUNNER_TEMP/xtask/xtask\""), None);
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let job = |run: &str, secret: bool, satellites: bool| {
            format!(
                "on:\n  push:\n    branches: [main]\npermissions:\n  contents: read\njobs:\n  a:\n    needs: [tools]\n    if: \
                 vars.NGFXE_ACTIONS == 'on' && vars.NGFXE_PUBLISH == 'on'\n{}    steps:\n{}      - uses: \
                 actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333\n        with:\n          name: xtask\n          \
                 path: ${{{{ runner.temp }}}}/xtask\n      - env:\n          XTASK_SHA256: ${{{{ needs.tools.outputs.xtask }}}}\n        \
                 run: |\n          echo \"$XTASK_SHA256  $RUNNER_TEMP/xtask/xtask\" | sha256sum --strict -c -\n          {run}\n",
                if secret { "    environment: dev\n" } else { "" },
                if satellites {
                    "      - uses: ./.github/actions/satellites\n"
                } else {
                    ""
                }
            )
        };
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("dev.yml", text, &re, &mut r);
            r.failures
        };
        let build = "\"$RUNNER_TEMP/xtask/xtask\" web build --out \"$RUNNER_TEMP/web\"";
        let reads = "\"$RUNNER_TEMP/xtask/xtask\" images catalogue --env dev";
        assert!(
            check(&job(build, false, true)).is_empty(),
            "{:?}",
            check(&job(build, false, true))
        );
        assert!(
            check(&job(reads, true, true)).is_empty(),
            "{:?}",
            check(&job(reads, true, true))
        );
        assert_eq!(
            check(&job(build, true, true)).len(),
            1,
            "a build with a secret: {:?}",
            check(&job(build, true, true))
        );
        assert_eq!(
            check(&job(build, false, false)).len(),
            1,
            "no submodules: {:?}",
            check(&job(build, false, false))
        );
    }

    /// Git's bash, which runs the workflows' lines here as a runner's bash runs them: Git for Windows' beside git, else
    /// `bash` on PATH.
    fn bash() -> std::path::PathBuf {
        if cfg!(windows) {
            let out =
                crate::util::process::git_capture_in(&crate::util::tree::repo_root(), &["--exec-path"]).expect("git");
            let exec = std::path::PathBuf::from(out.trim());
            return exec
                .ancestors()
                .map(|a| a.join("bin").join("bash.exe"))
                .find(|b| b.is_file())
                .unwrap_or_else(|| panic!("no bash.exe beside git ({}): Git for Windows has one", exec.display()));
        }
        std::path::PathBuf::from("bash")
    }

    /// `script` run by bash as a runner runs a step's (`-eo pipefail`), with `env`: whether it passed.
    fn passes(script: &str, env: &[(&str, &str)]) -> bool {
        let mut c = std::process::Command::new(bash());
        c.args(["--noprofile", "--norc", "-eo", "pipefail", "-c", script]);
        for (k, v) in env {
            c.env(k, v);
        }
        c.output().expect("bash runs").status.success()
    }

    /// The checks as the workflows write them, run as a runner runs them: the program `tools` built passes, and a byte
    /// changed in it, or no digest, fails; a folder as its job made it passes, and a changed, extra or missing file in
    /// it fails, a hidden one (which no artifact keeps) not.
    #[test]
    fn a_changed_file_fails_the_check() {
        let root = crate::util::tree::repo_root();
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let scratch = ngfxe_testkit::scratch::TempDir::new("digest-check").unwrap();
        let temp = scratch.path().display().to_string().replace('\\', "/");
        // the program, by dev.yml's own line
        let dev = read(".github/workflows/dev.yml");
        let line = dev
            .lines()
            .find(|l| CHECK_LINE.is_match(l))
            .expect("dev.yml checks xtask")
            .trim()
            .to_owned();
        std::fs::create_dir_all(scratch.path().join("xtask")).unwrap();
        let exe = scratch.path().join("xtask").join("xtask");
        std::fs::write(&exe, b"the program tools built").unwrap();
        let sum = ngfxe_digest::sha256_hex(b"the program tools built").to_string();
        assert!(
            passes(&line, &[("RUNNER_TEMP", &temp), ("XTASK_SHA256", &sum)]),
            "{line}"
        );
        assert!(
            !passes(&line, &[("RUNNER_TEMP", &temp), ("XTASK_SHA256", "")]),
            "no digest passed"
        );
        std::fs::write(&exe, b"the program tools built, then changed").unwrap();
        assert!(
            !passes(&line, &[("RUNNER_TEMP", &temp), ("XTASK_SHA256", &sum)]),
            "a changed program passed"
        );
        // a folder, by the script each handed-over folder is held with: the job's output, then the download held to it
        let script = root
            .join(".github/scripts/tree-sha256.sh")
            .display()
            .to_string()
            .replace('\\', "/");
        let desktop = scratch.path().join("desktop");
        let dir = desktop.display().to_string().replace('\\', "/");
        let lay = |files: &[(&str, &str)]| {
            if desktop.exists() {
                std::fs::remove_dir_all(&desktop).unwrap();
            }
            std::fs::create_dir_all(&desktop).unwrap();
            for (f, bytes) in files {
                std::fs::write(desktop.join(f), bytes).unwrap();
            }
        };
        let files = [("ngfxe-x-portable.zip", "one"), ("ngfxe-x-setup.exe", "two")];
        lay(&files);
        let made = tree_digest(&script, &dir);
        let held = |want: &str| passes(&format!("\"{script}\" \"{dir}\" \"{want}\""), &[]);
        assert!(held(&made), "the folder as made");
        assert!(!held(""), "no digest passed");
        lay(&[files[0], ("ngfxe-x-setup.exe", "two, changed")]);
        assert!(!held(&made), "a changed file passed");
        lay(&[files[0], files[1], ("extra.zip", "three")]);
        assert!(!held(&made), "an extra file passed");
        lay(&files[..1]);
        assert!(!held(&made), "a missing file passed");
        lay(&[files[0], files[1], (".hidden", "no artifact keeps it")]);
        assert!(held(&made), "a hidden file, which no artifact keeps");
    }

    /// The folder's one SHA-256 that `.github/scripts/tree-sha256.sh` prints.
    fn tree_digest(script: &str, dir: &str) -> String {
        let out = std::process::Command::new(bash())
            .args(["--noprofile", "--norc", script, dir])
            .output()
            .expect("bash runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// The folder's SHA-256 is each file's `sha256sum -b` line in byte order of their paths, digested once more: the
    /// lines GNU's sha256sum writes the same on Linux and in Git for Windows' bash, so a folder a Windows job hands over
    /// is held by a Linux job (and the other way) to the same SHA-256.
    #[test]
    fn the_folder_digest_is_each_files_line_in_byte_order() {
        let root = crate::util::tree::repo_root();
        let script = root
            .join(".github/scripts/tree-sha256.sh")
            .display()
            .to_string()
            .replace('\\', "/");
        let scratch = ngfxe_testkit::scratch::TempDir::new("tree-sha256-lines").unwrap();
        let files = [
            ("a.txt", "a"),
            ("B.txt", "b"),
            ("_x/z.bin", "z"),
            ("sub/deeper/m_bg-1.wasm", "m"),
            ("sub/ä.json", "{}"),
        ];
        for (f, bytes) in files {
            let p = scratch.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
        let mut lines: Vec<(String, String)> = files
            .iter()
            .map(|(f, bytes)| (format!("./{f}"), ngfxe_digest::sha256_hex(bytes.as_bytes()).to_string()))
            .collect();
        lines.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let listing: String = lines.iter().map(|(p, h)| format!("{h} *{p}\n")).collect();
        let want = ngfxe_digest::sha256_hex(listing.as_bytes()).to_string();
        let dir = scratch.path().display().to_string().replace('\\', "/");
        assert_eq!(tree_digest(&script, &dir), want, "{listing}");
    }

    /// The app build's one SHA-256 (`.github/scripts/tree-sha256.sh`): another for a changed byte or a renamed file, the
    /// same where only a hidden file or folder (which no artifact keeps) differs; dev's app-build gives it in its own
    /// log before its upload, and the release's `app from dev` holds its download to it.
    #[test]
    fn the_app_build_is_bound_to_its_job() {
        let root = crate::util::tree::repo_root();
        let script = root
            .join(".github/scripts/tree-sha256.sh")
            .display()
            .to_string()
            .replace('\\', "/");
        let scratch = ngfxe_testkit::scratch::TempDir::new("tree-sha256").unwrap();
        let dir = scratch.path().join("web");
        std::fs::create_dir_all(dir.join("app/assets")).unwrap();
        std::fs::write(dir.join("app/index.html"), "page").unwrap();
        std::fs::write(dir.join("app/assets/m_bg-1.wasm"), "module").unwrap();
        let digest = || {
            let out = std::process::Command::new(bash())
                .args([
                    "--noprofile",
                    "--norc",
                    &script,
                    &dir.display().to_string().replace('\\', "/"),
                ])
                .output()
                .expect("bash runs");
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let first = digest();
        assert!(crate::ship::deploy::versions::is_sha256(&first), "{first}");
        std::fs::create_dir_all(dir.join(".local-site/app")).unwrap();
        std::fs::write(dir.join(".local-site/app/env.json"), "{}").unwrap();
        std::fs::write(dir.join("app/.hidden"), "x").unwrap();
        assert_eq!(digest(), first, "a hidden file or folder");
        std::fs::write(dir.join("app/assets/m_bg-1.wasm"), "module, changed").unwrap();
        let changed = digest();
        assert_ne!(changed, first, "a changed byte");
        std::fs::rename(dir.join("app/index.html"), dir.join("app/other.html")).unwrap();
        assert_ne!(digest(), changed, "a renamed file");
        // a workflow runs the scripts themselves: git keeps them executable
        let index = crate::util::process::run_capture(&root, "git", &["ls-files", "-s", "--", ".github/scripts"])
            .expect("git ls-files");
        assert!(index.contains("\t.github/scripts/tree-sha256.sh"), "{index}");
        for l in index.lines() {
            assert!(
                l.starts_with("100755 "),
                "{l}: a workflow runs it, so git keeps it executable"
            );
        }
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let dev = read(".github/workflows/dev.yml");
        let given = dev
            .find(
                "echo \"app-build: the build's files, SHA-256 $(.github/scripts/tree-sha256.sh \"$RUNNER_TEMP/web\")\"",
            )
            .expect("app-build gives its build's SHA-256 in its log");
        let uploaded = dev.find("name: app-build\n").expect("app-build's upload");
        assert!(given < uploaded, "the SHA-256 is given before the upload");
        let release = read(".github/workflows/release.yml");
        assert!(release.contains(".github/scripts/tree-sha256.sh \"$RUNNER_TEMP/web\" \"$WANT\""));
        assert!(release.contains("WANT: ${{ needs.plan.outputs.app-sha256 }}"));
        assert!(release.contains("grep -oE \"app-build: the build's files, SHA-256 [0-9a-f]{64}$\""));
    }

    /// The bump: its commit job alone writes actions and main's contents; the submodules' workflows ask with the App's
    /// token alone.
    #[test]
    fn the_bump_writes_through_its_commit_alone() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let checkout = "actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955";
        let good = format!(
            "on:\n  workflow_dispatch:\npermissions:\n  contents: read\njobs:\n  commit:\n    if: vars.NGFXE_ACTIONS == \
             'on'\n    permissions:\n      contents: write\n      actions: write\n    steps:\n      - uses: {checkout}\n      \
             - run: node deploy/bump/commit.mjs --satellite x --commit y --patch z\n"
        );
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("bump.yml", text, &re, &mut r);
            r.failures
        };
        assert!(check(&good).is_empty(), "{:?}", check(&good));
        let other = good.replace("node deploy/bump/commit.mjs", "node deploy/other.mjs");
        assert_eq!(
            check(&other).len(),
            2,
            "contents and actions written by another: {:?}",
            check(&other)
        );
        let built = good.replace(
            "node deploy/bump/commit.mjs",
            "cargo xtask x && node deploy/bump/commit.mjs",
        );
        assert!(!check(&built).is_empty(), "a build tool in the writing job");
        let sat = "permissions: {}\njobs:\n  ask:\n    if: vars.NGFXE_ACTIONS == 'on'\n    steps:\n      - uses: \
                   actions/create-github-app-token@64ab729a6294000f5aa4a4bc0b73d1f32bc45510\n        with:\n          \
                   private-key: ${{ secrets.NGFXE_BUMP_APP_KEY }}\n      - run: gh workflow run bump.yml\n";
        let sat_check = |text: &str| {
            let mut r = Report::new("t");
            satellite_workflow("modules/x/.github/workflows/bump.yml", text, &re, &mut r);
            r.failures
        };
        assert!(sat_check(sat).is_empty(), "{:?}", sat_check(sat));
        for (from, to, why) in [
            ("permissions: {}\n", "permissions:\n  contents: read\n", "a permission"),
            ("    if: vars.NGFXE_ACTIONS == 'on'\n", "", "unguarded"),
            (
                "      - run: gh",
                "      - uses: actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955\n      - run: gh",
                "a checkout",
            ),
            ("secrets.NGFXE_BUMP_APP_KEY", "secrets.OTHER", "another secret"),
            ("@64ab729a6294000f5aa4a4bc0b73d1f32bc45510", "@v3", "unpinned"),
            ("gh workflow run bump.yml", "cargo xtask x", "a build tool"),
        ] {
            assert!(!sat_check(&sat.replace(from, to)).is_empty(), "{why}: not told");
        }
    }

    /// A form the text reader cannot see through is refused: an environment as a mapping, permissions inline.
    #[test]
    fn forms_the_reader_cannot_see_through_are_refused() {
        let re = regex::Regex::new(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)").unwrap();
        let good = "on:\n  push:\n    tags: [v*]\npermissions:\n  contents: read\njobs:\n  a:\n    if: vars.NGFXE_ACTIONS \
                    == 'on' && vars.NGFXE_PUBLISH == 'on'\n    environment: release\n    runs-on: ubuntu-24.04\n    \
                    steps:\n      - uses: actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955\n";
        let check = |text: &str| {
            let mut r = Report::new("t");
            workflow("release.yml", text, &re, &mut r);
            r.failures
        };
        assert!(check(good).is_empty(), "{:?}", check(good));
        let nothing = good.replace("    runs-on:", "    permissions: {}\n    runs-on:");
        assert!(check(&nothing).is_empty(), "{:?}", check(&nothing));
        for (from, to, why) in [
            (
                "    environment: release\n",
                "    environment:\n      name: release\n",
                "an environment as a mapping",
            ),
            (
                "    runs-on:",
                "    permissions: write-all\n    runs-on:",
                "a job's write-all",
            ),
            (
                "    runs-on:",
                "    permissions: { contents: write }\n    runs-on:",
                "a job's flow map",
            ),
            (
                "    runs-on:",
                "    permissions:\n      { contents: write }\n    runs-on:",
                "a flow map under the key",
            ),
            (
                "permissions:\n  contents: read\n",
                "permissions: read-all\n",
                "the top's read-all",
            ),
        ] {
            let bad = good.replace(from, to);
            assert_ne!(bad, good, "{why}");
            assert!(!check(&bad).is_empty(), "{why}: not told");
        }
    }

    /// Clean logs: the account's ID no variable, a presigned link masked, no remote log printed, artifacts short-lived.
    #[test]
    fn the_logs_stay_clean() {
        let check = |text: &str| {
            let mut r = Report::new("t");
            clean_logs("x.yml", text, &mut r);
            r.failures
        };
        let good = "jobs:\n  a:\n    steps:\n      - run: |\n          url=$(aws s3 presign s3://b/k)\n          echo \
                    \"::add-mask::$url\"\n          cat \"$RUNNER_TEMP/local.txt\"\n      - uses: \
                    actions/upload-artifact@x\n        with:\n          name: xtask\n          path: x\n          \
                    retention-days: 1\n      - uses: actions/upload-artifact@x\n        with:\n          name: app-build\n          \
                    path: w\n          retention-days: 90\n";
        assert!(check(good).is_empty(), "{:?}", check(good));
        for (from, to, why) in [
            ("          echo \"::add-mask::$url\"\n", "", "a presigned link unmasked"),
            (
                "cat \"$RUNNER_TEMP/local.txt\"",
                "tail -n 60 \"$RUNNER_TEMP/build.log\"",
                "the server's log printed",
            ),
            ("retention-days: 1\n", "retention-days: 30\n", "an artifact a month"),
            ("          retention-days: 1\n", "", "no retention"),
            ("path: x\n", "path: installers/x\n", "an installer"),
            (
                "url=$(aws",
                "id=${{ vars.CLOUDFLARE_ACCOUNT_ID }}; url=$(aws",
                "the account's ID a variable",
            ),
        ] {
            let bad = good.replace(from, to);
            assert_ne!(bad, good, "{why}");
            assert!(!check(&bad).is_empty(), "{why}: not told");
        }
    }

    #[test]
    fn the_chart_is_held_to_its_values() {
        let values = "relay: true\norigin: https://app.example.com\nlog:\n  enabled: true\n";
        let text = "kind: ConfigMap\nmetadata:\n  name: g\ndata:\n  NGFXE_GW_ORIGIN: \"https://app.example.com\"\n  \
                    NGFXE_GW_RELAY: \"on\"\n  NGFXE_GW_LOG_DIR: /log\n---\nkind: Deployment\nmetadata:\n  name: g\n\
                    spec:\n  template:\n    spec:\n      automountServiceAccountToken: false\n      securityContext:\n        \
                    runAsNonRoot: true\n      containers:\n        - image: x@sha256:00\n          securityContext:\n            \
                    allowPrivilegeEscalation: false\n            readOnlyRootFilesystem: true\n            capabilities:\n              \
                    drop: [ALL]\n          lifecycle:\n            preStop:\n              sleep:\n                \
                    seconds: 5\n          resources:\n            limits:\n              memory: 96Mi\n            \
                    requests:\n              cpu: 250m\n      terminationGracePeriodSeconds: 30\n      dnsConfig:\n        \
                    options:\n          - name: ndots\n";
        let text = &text.replace(
            "NGFXE_GW_LOG_DIR: /log\n",
            "NGFXE_GW_LOG_DIR: /log\n  NGFXE_GW_LOG_MAX_MIB: \"200\"\n",
        );
        let mut r = Report::new("t");
        chart("hosted", text, values, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        // a CPU limit, a stop without its pause, the log's guard missing: each named
        let mut r = Report::new("t");
        chart(
            "hosted",
            &text
                .replace("memory: 96Mi\n", "memory: 96Mi\n              cpu: \"1\"\n")
                .replace("preStop:", "postStart:")
                .replace("  NGFXE_GW_LOG_MAX_MIB: \"200\"\n", ""),
            values,
            &mut r,
        );
        assert_eq!(r.failures.len(), 3, "{:?}", r.failures);
        // the log shipped by its values and no sidecar rendered, then the sidecar there
        let shipped = values.replace("  enabled: true\n", "  enabled: true\n  ship: true\n");
        let mut r = Report::new("t");
        chart("hosted", text, &shipped, &mut r);
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        let mut r = Report::new("t");
        chart("hosted", &format!("{text}        - name: log-tail\n"), &shipped, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        let mut r = Report::new("t");
        chart(
            "hosted",
            &text.replace("x@sha256:00", "x:1").replace("\"on\"", "\"off\""),
            values,
            &mut r,
        );
        assert_eq!(r.failures.len(), 2, "{:?}", r.failures);
        // the abuse store: its values' and its own; inside the log's folder, or in log-tail, each named
        let with_abuse = format!("{values}abuse:\n  enabled: true\n");
        let stored = text.replace(
            "NGFXE_GW_LOG_DIR: /log\n",
            "NGFXE_GW_LOG_DIR: /log\n  NGFXE_GW_ABUSE_DIR: /abuse\n",
        );
        let mut r = Report::new("t");
        chart("hosted", &stored, &with_abuse, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        let mut r = Report::new("t");
        chart("hosted", text, &with_abuse, &mut r);
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        let mut r = Report::new("t");
        chart(
            "hosted",
            &stored.replace("ABUSE_DIR: /abuse", "ABUSE_DIR: /log/abuse"),
            &with_abuse,
            &mut r,
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        // every container its own settings: the log's sidecar without `drop: [ALL]` is told
        let tail = "        - name: log-tail\n          image: y@sha256:11\n          securityContext:\n            \
                    allowPrivilegeEscalation: false\n            readOnlyRootFilesystem: true\n            capabilities:\n\
                    \x20             drop: [ALL]\n";
        let mut r = Report::new("t");
        chart("hosted", &format!("{text}{tail}"), &shipped, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        for (from, to) in [
            ("              drop: [ALL]\n", ""),
            (
                "readOnlyRootFilesystem: true\n            capabilities",
                "privileged: true\n            capabilities",
            ),
            (
                "allowPrivilegeEscalation: false\n            readOnly",
                "runAsNonRoot: false\n            readOnly",
            ),
        ] {
            let sidecar = tail.replace(from, to);
            assert_ne!(sidecar, tail, "{to}");
            let mut r = Report::new("t");
            chart("hosted", &format!("{text}{sidecar}"), &shipped, &mut r);
            assert_eq!(r.failures.len(), if to.is_empty() { 1 } else { 2 }, "{:?}", r.failures);
        }
        let shipped_abuse = with_abuse.replace("  enabled: true\n", "  enabled: true\n  ship: true\n");
        let mut r = Report::new("t");
        chart(
            "hosted",
            &format!("{stored}        - name: log-tail\n          volumeMounts:\n            - name: abuse\n"),
            &shipped_abuse,
            &mut r,
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    }
}
