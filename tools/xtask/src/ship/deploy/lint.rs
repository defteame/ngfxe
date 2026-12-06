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
//! - A job holding a secret (an environment's, any but the submodule's read key, its own token) compiles nothing.
//! - A GitHub Release is looked up first, then edited (`--draft=false`) or made, never a draft; uploads `--clobber`.
//! - A run that publishes the gateway waits on its deployment (`deploy/argocd/wait.mjs`) before any GitHub Release;
//!   that job holds its Argo CD and Access tokens alone, writes nothing, builds nothing and uses only checkout.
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
            if l.contains("cargo xtask ") {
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
        if job.lines.iter().any(|l| l.contains("secrets.ARGOCD_")) {
            if let Some(l) = job.lines.iter().find(|l| other_secret(l)) {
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

/// Whether `l` holds a secret other than the Argo CD wait's own (`secrets.ARGOCD_*`): any other, or the job's token.
fn other_secret(l: &str) -> bool {
    if l.contains("github.token") || l.contains("secrets.GITHUB_TOKEN") {
        return true;
    }
    l.match_indices("secrets.")
        .any(|(at, _)| !l[at + "secrets.".len()..].starts_with("ARGOCD_"))
}

/// What a job that makes a GitHub Release does wrong: it makes one without editing the one its tag may
/// have already, it makes or keeps a draft, or it uploads a file a rerun finds there already without `--clobber`.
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
        if (c.contains("gh release create") || c.contains("gh release edit"))
            && words
                .iter()
                .any(|w| *w == "-d" || (w.starts_with("--draft") && *w != "--draft=false"))
        {
            out.push(format!("makes a draft (`{c}`)"));
        }
        if c.contains("gh release edit") && !words.contains(&"--draft=false") {
            out.push(format!("may leave a draft unpublished: no `--draft=false` (`{c}`)"));
        }
        if c.contains("gh release upload") && !words.contains(&"--clobber") {
            out.push(format!(
                "uploads without `--clobber`, which a rerun's upload of the same name refuses (`{c}`)"
            ));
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
    fn a_github_release_found_made_is_edited_never_made_twice_nor_a_draft() {
        let check = |text: &str| github_release(&text.lines().collect::<Vec<_>>());
        let good = "      - run: |\n          if found=$(gh release view \"$TAG\" --json tagName 2>&1); then\n            gh \
                    release edit \"$TAG\" --title t --notes-file n \\\n              --draft=false --prerelease=false\n          \
                    elif [[ \"$found\" == *\"release not found\"* ]]; then\n            gh release create \"$TAG\" \
                    --verify-tag --title t \\\n              --notes-file n\n          fi\n          # gh release \
                    upload, a comment\n          gh release upload \"$TAG\" --clobber f\n";
        assert!(check(good).is_empty(), "{:?}", check(good));
        // made alone: a release its tag has already (GitHub's page, a rerun) fails it
        assert_eq!(
            check("      - run: gh release create \"$TAG\" --verify-tag --title t\n").len(),
            1
        );
        // a draft made, or one left a draft
        assert_eq!(check(&good.replace("--draft=false", "--draft")).len(), 2);
        assert_eq!(check(&good.replace(" --draft=false", "")).len(), 1);
        assert_eq!(check(&good.replace("--verify-tag", "--verify-tag -d")).len(), 1);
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
            &workflow_of("      - run: gh release create v1 --verify-tag\n"),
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
             gh release edit v1 --draft=false\n          gh release create v1 --verify-tag\n"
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
