// SPDX-License-Identifier: MPL-2.0

//! The Docker engine as xtask drives it: every docker call anonymous ([`engine`]: a configuration of xtask's own, no
//! login of the machine's), a buildx builder of one's own ([`builder`]), the daemon's answer within [`PROBE`]
//! ([`daemon`]; [`require_docker`] turns a host without one from a loud skip into a failure), the images of the
//! pinned toolchain ([`linux_image`], [`fuzz_image`]) built from `tools/xtask/docker/Dockerfile`'s stages
//! ([`build_image`]), and a container run with the tree's file list and its steps' lines read as they come
//! ([`run_container`]). The Linux leg (`crate::linux::docker`), the fuzz targets' Docker leg, `gateway image`, the
//! local stack and `images s3-trial` run through it.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::util::workspace::TOOLCHAIN;
use crate::util::{
    process::Timed, process::merged, process::run_timeout, tree::Source, tree::paths, tree::validate_dir,
};

/// `docker`, anonymous (nothing of the machine's user's identity goes out): every docker call
/// xtask makes runs with `DOCKER_CONFIG` a configuration of its own in the target's scratch
/// (`<target>/docker-anonymous/config.json`, [`ANONYMOUS`]), so no login the machine's Docker keeps — Docker
/// Desktop's credential store among them — is ever sent with a pull, a push or a build, and no context or builder of
/// the machine's is used: the daemon is the default one, the builders xtask's own.
pub(crate) fn engine() -> Command {
    let mut cmd = Command::new("docker");
    cmd.env("DOCKER_CONFIG", anonymous_config());
    cmd
}

/// The anonymous configuration's text: no login and no credential store, but one empty entry for a host that cannot
/// exist (`ngfxe.invalid`) — a configuration with no entry at all (`{}`) lets the docker CLI go looking for the
/// platform's own credential store (`docker-credential-wincred` on Windows, where Docker Desktop keeps its logins) and
/// send what it finds there; one that names any host keeps it to the file's (none).
pub(crate) const ANONYMOUS: &str = "{\"auths\": {\"ngfxe.invalid\": {}}}\n";

/// The Docker configuration [`engine`] gives `DOCKER_CONFIG` (written when it is not [`ANONYMOUS`]).
pub(crate) fn anonymous_config() -> PathBuf {
    let root = crate::util::tree::repo_root();
    let base = crate::util::workspace::target_dir(&root).unwrap_or_else(|_| root.join("target"));
    let dir = base.join("docker-anonymous");
    let file = dir.join("config.json");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(ANONYMOUS) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, ANONYMOUS);
    }
    dir
}

/// The buildx builder `name` of xtask's own configuration, made on first use (`docker-container`: a builder of its
/// own, its cache apart from the machine's), so `--builder` names one under the anonymous configuration.
pub(crate) fn builder(name: &str) -> Result<()> {
    let found = engine().args(["buildx", "inspect", name]).output()?;
    if found.status.success() {
        return Ok(());
    }
    let made = engine()
        .args(["buildx", "create", "--name", name, "--driver", "docker-container"])
        .output()?;
    anyhow::ensure!(made.status.success(), "docker buildx create {name}: {}", merged(&made));
    Ok(())
}

/// The Linux leg's image: tagged with the toolchain pin, as its Dockerfile's `FROM rust:` is.
pub(crate) fn linux_image() -> String {
    format!("ngfxe-linux:{TOOLCHAIN}")
}

/// The fuzz stage's image.
pub(crate) fn fuzz_image() -> String {
    format!("ngfxe-fuzz:{TOOLCHAIN}")
}

/// How long the daemon has to answer before the leg is skipped (a stopped Docker Desktop engine hangs the CLI).
const PROBE: Duration = Duration::from_secs(20);

/// The Docker daemon's version, or why there is no usable daemon.
pub(crate) fn daemon() -> std::result::Result<String, String> {
    let mut cmd = engine();
    cmd.args(["version", "--format", "{{.Server.Version}}"]);
    match run_timeout(&mut cmd, PROBE) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err("the docker CLI is not installed".to_owned()),
        Err(e) => Err(format!("cannot run docker: {e}")),
        Ok(Timed::TimedOut) => Err(format!(
            "the Docker daemon did not answer `docker version` within {} s (Docker Desktop installed but its engine \
             not running?)",
            PROBE.as_secs()
        )),
        Ok(Timed::Done(o)) => {
            let out = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            if o.status.success() && !out.is_empty() {
                Ok(out)
            } else {
                let err = String::from_utf8_lossy(&o.stderr);
                let last = err.trim().lines().last().unwrap_or("no server version").to_owned();
                Err(format!("the Docker daemon is not usable: {last}"))
            }
        }
    }
}

/// `NGFXE_REQUIRE_DOCKER` is set: a missing daemon fails the step instead of skipping it.
pub(crate) fn require_docker() -> bool {
    std::env::var_os(crate::util::env::REQUIRE_DOCKER).is_some_and(|v| !v.is_empty())
}

/// `<root>/target/validate/<name>/`, created.
pub(crate) fn out_dir(root: &Path, name: &str) -> Result<PathBuf> {
    let d = validate_dir(root).join(name);
    std::fs::create_dir_all(&d).with_context(|| format!("cannot create {}", d.display()))?;
    Ok(d)
}

/// Builds `stage` of `tools/xtask/docker/Dockerfile` as `tag`, the output in `log`.
pub(crate) fn build_image(root: &Path, stage: &str, tag: &str, log: &Path) -> std::result::Result<(), String> {
    let ctx = root.join("tools").join("xtask").join("docker");
    let out = engine()
        .args(["build", "--target", stage, "-t", tag, "-f"])
        .arg(ctx.join("Dockerfile"))
        .arg(&ctx)
        .output()
        .map_err(|e| format!("cannot run docker build: {e}"))?;
    let _ = std::fs::write(log, merged(&out));
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("docker build of {tag} failed: see {}", log.display()))
    }
}

/// Writes the working tree's file list (NUL-separated, the files that exist) to `out/files.lst`; returns the count.
pub(crate) fn write_file_list(root: &Path, out: &Path) -> Result<usize> {
    let list: Vec<String> = paths(root, Source::Worktree)?
        .into_iter()
        .filter(|p| root.join(p).is_file())
        .collect();
    let mut bytes = Vec::new();
    for p in &list {
        bytes.extend_from_slice(p.as_bytes());
        bytes.push(0);
    }
    std::fs::write(out.join("files.lst"), bytes).context("cannot write files.lst")?;
    Ok(list.len())
}

/// One `<step> rc=N secs=S` line of a container script.
pub(crate) struct StepLine {
    pub(crate) name: String,
    pub(crate) rc: i32,
    pub(crate) secs: u64,
}

fn parse_step(line: &str) -> Option<StepLine> {
    let mut it = line.split_whitespace();
    let name = it.next()?.to_owned();
    let rc = it.next()?.strip_prefix("rc=")?.parse().ok()?;
    let secs = it
        .next()
        .and_then(|s| s.strip_prefix("secs="))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some(StepLine { name, rc, secs })
}

/// The container scripts' folder, from the tree's root.
const SCRIPTS: &str = "tools/xtask/docker";

/// Runs `script` (in [`SCRIPTS`]) with `args` in `image`: the tree read-only at `/src`, `out` at `/out`,
/// the named `volumes`; each step line is handed to `on_line` as it arrives. The steps seen, and the exit status. The
/// script is copied out of the mount before it starts: bash reads a script as it runs, and an edit to the tree during a
/// leg would otherwise change the lines still to come (a fuzz run died that way).
pub(crate) fn run_container(
    root: &Path,
    image: &str,
    script: &str,
    args: &[String],
    out: &Path,
    volumes: &[(&str, &str)],
    mut on_line: impl FnMut(&StepLine),
) -> std::result::Result<(Vec<StepLine>, bool), String> {
    let mut cmd = engine();
    cmd.args(["run", "--rm", "-v"])
        .arg(format!("{}:/src:ro", root.display()))
        .arg("-v")
        .arg(format!("{}:/out", out.display()));
    for (vol, at) in volumes {
        cmd.args(["-v", &format!("{vol}:{at}")]);
    }
    if let Some(jobs) = crate::util::roots::jobs_set().ok().flatten() {
        cmd.args(["--cpus", &jobs.to_string()]);
    }
    cmd.arg(image)
        .args([
            "bash",
            "-c",
            &format!(r#"cp "/src/{SCRIPTS}/$0" /tmp/leg.sh && exec bash /tmp/leg.sh "$@""#),
            script,
        ])
        .args(args);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run docker run: {e}"))?;
    let stderr = child.stderr.take();
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = stderr {
            let _ = std::io::Read::read_to_string(&mut e, &mut s);
        }
        s
    });
    let mut steps = Vec::new();
    let mut transcript = String::new();
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(std::result::Result::ok) {
            transcript.push_str(&line);
            transcript.push('\n');
            if let Some(s) = parse_step(&line) {
                on_line(&s);
                steps.push(s);
            }
        }
    }
    let status = child.wait().map_err(|e| format!("docker run: {e}"))?;
    let err = err_reader.join().unwrap_or_default();
    transcript.push_str(&err);
    let _ = std::fs::write(out.join("container.log"), &transcript);
    Ok((steps, status.success()))
}

/// `docker ARGS` through [`engine`]: its standard output, trimmed; a failure says the command and its standard
/// error.
pub(crate) fn capture(args: &[&str]) -> Result<String> {
    let out = engine().args(args).output().context("cannot run docker")?;
    if !out.status.success() {
        bail!(
            "docker {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scripts the containers run are where they look for them.
    #[test]
    fn the_container_scripts_are_in_their_folder() {
        let dir = crate::util::tree::repo_root().join(SCRIPTS);
        for script in ["linux-leg.sh", "fuzz.sh"] {
            assert!(dir.join(script).is_file(), "{script}");
        }
    }

    /// Every docker call carries the anonymous configuration: `DOCKER_CONFIG` names a folder whose `config.json` holds
    /// no login, credential store, helper, context or builder — and one entry, so no store is looked for.
    #[test]
    fn docker_is_anonymous() {
        let cmd = engine();
        let dir = cmd
            .get_envs()
            .find(|(k, _)| *k == "DOCKER_CONFIG")
            .and_then(|(_, v)| v)
            .map(PathBuf::from)
            .expect("DOCKER_CONFIG set");
        assert_eq!(dir, anonymous_config());
        assert!(dir.ends_with("docker-anonymous"), "{}", dir.display());
        let text = std::fs::read_to_string(dir.join("config.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let auths = v["auths"].as_object().expect("auths");
        assert_eq!(auths.len(), 1, "one entry, so the CLI looks for no credential store");
        assert!(
            auths
                .values()
                .all(|a| a.as_object().is_some_and(serde_json::Map::is_empty)),
            "and no login in it"
        );
        for key in ["credsStore", "credHelpers", "currentContext"] {
            assert!(v.get(key).is_none(), "{key}");
        }
        assert_eq!(cmd.get_program(), "docker");
    }

    /// No other spelling of a docker run in xtask: each goes through [`engine`] (and the phone tools' trial, which
    /// runs docker itself and starts none without it, is given the same configuration).
    #[test]
    fn every_docker_call_goes_through_the_engine() {
        let src = crate::util::tree::repo_root().join("tools").join("xtask").join("src");
        let mut files = Vec::new();
        let mut dirs = vec![src.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        let needle = ["Command::new(", "\"docker\")"].concat();
        let mut found = Vec::new();
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            for (i, line) in text.lines().enumerate() {
                if line.contains(&needle) {
                    found.push(format!(
                        "{}:{}",
                        f.strip_prefix(&src).unwrap().display().to_string().replace('\\', "/"),
                        i + 1
                    ));
                }
            }
        }
        assert_eq!(found.len(), 1, "docker spelled outside engine::engine: {found:?}");
        assert!(found[0].starts_with("linux/engine.rs:"), "{found:?}");
        let leg = std::fs::read_to_string(src.join("phonetools.rs")).unwrap();
        assert!(leg.contains(".env(\"DOCKER_CONFIG\", crate::linux::engine::anonymous_config())"));
    }

    #[test]
    fn step_lines() {
        let s = parse_step("clippy rc=101 secs=42").unwrap();
        assert_eq!((s.name.as_str(), s.rc, s.secs), ("clippy", 101, 42));
        assert!(parse_step("Compiling foo v0.1.0").is_none());
        assert_eq!(parse_step("copy rc=0").unwrap().secs, 0);
    }

    /// The toolchain pin has one home, `rust-toolchain.toml`: what cannot be generated from it is held to it here — the
    /// Dockerfiles' `FROM rust:` (the pin by tag, one digest for all), the tags the Dockerfile's by-hand lines give and
    /// the setup's sentence.
    #[test]
    fn the_images_and_the_setup_name_the_pinned_toolchain() {
        let root = crate::util::tree::repo_root();
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let mut digests = std::collections::BTreeSet::new();
        for file in [
            "tools/xtask/docker/Dockerfile",
            "src/hosting/apps/ngfxe-gateway/Dockerfile",
            "deploy/local/Dockerfile",
        ] {
            let text = read(file);
            let stages: Vec<&str> = text.lines().filter(|l| l.starts_with("FROM rust:")).collect();
            assert!(!stages.is_empty(), "{file}: a stage from the rust image");
            for l in stages {
                let rest = l.trim_start_matches("FROM rust:");
                let (tag, digest) = rest
                    .split_once("@sha256:")
                    .unwrap_or_else(|| panic!("{file}: `{l}` pins no digest"));
                assert_eq!(tag, TOOLCHAIN, "{file}: `{l}` is not rust-toolchain.toml's pin");
                digests.insert(digest.split_whitespace().next().unwrap_or_default().to_owned());
            }
        }
        assert_eq!(digests.len(), 1, "one image, one digest: {digests:?}");
        let by_hand = read("tools/xtask/docker/Dockerfile");
        for image in [linux_image(), fuzz_image()] {
            assert!(by_hand.contains(&format!("docker build -t {image} ")), "{image}");
        }
        assert!(
            read("CONTRIBUTING.md").contains("the pinned toolchain (`rust-toolchain.toml`"),
            "CONTRIBUTING.md's setup names the pin's file"
        );
    }
}
