// SPDX-License-Identifier: MPL-2.0

//! `app render`: the files the emulator app's static site carries per environment beside its one build, written into
//! `--out`, which the deploy lays over the build:
//!
//! - **`env.json`**: `deploy/env/<env>.json` (`--env`), or a deployment's own file (`--env-file`, held to the flag
//!   rules too), once `ngfxe_app_model::env::EnvFile` has read and checked it;
//! - **`_headers`**: `ngfxe_site_policy::headers_file`, the policy every server of the page sends, with the relay's
//!   origin in its `connect-src`, cross-origin isolation, the environment file revalidated on every load and the access
//!   link's folder never kept;
//! - **`pass/gateway.json`** (`ngfxe.gateway/1`), on a hosted environment given one: the gateway image by digest
//!   (`ghcr.io/defteame/ngfxe-gateway@sha256:…`, `--image`), the gate (`--gate`: the code's SHA-256 and the previous
//!   one, or `public`) and the wire versions it serves; it refuses what a follower (systemd's timer or a Kubernetes
//!   one) would;
//! - **`pass/gate.json`** (`ngfxe.gate/1`), where the environment is gated: the cookie the access link's page sets,
//!   its domain and lifetime, which that page reads since it is outside the gate and `env.json` is not;
//! - **`manifest.webmanifest`**, where the environment is gated and `--out` holds the build's: the installed app starts
//!   at the access link's page ([`GATED_START`]), since an app on iOS's home screen keeps cookies apart from Safari's
//!   and would meet the gate's refusal before any of its code ran. An ungated site's manifest starts at the app.
//!
//! The local stack's site (`deploy/local/`) renders `local` with two more: **`--relay URL`**, the relay its gateway
//! answers at (a loopback `http://` URL, replacing the file's `internet.relay` and the policy's `connect-src`), and
//! **`--nginx FILE`**: the policy as the site's nginx server block (`ngfxe_site_policy::nginx_server`), the site from
//! [`NGINX_ROOT`], a published images folder at `/images/` from [`NGINX_IMAGES`], on [`NGINX_PORT`]; the stack's
//! `env.json` then names that folder as its registry where the file names none.
//!
//! `app stage` is what a workflow's app job uploads for its Worker: the web build's app at the root of `site/`, its
//! studio at `site/studio/`, the environment rendered over them, and the Worker's script and configuration beside the
//! folder ([`WORKER_FILES`]).
//!
//! Nothing here is secret: the hashes of a 128-bit random code open nothing, and the image is public.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ngfxe_app_model::env::EnvFile;

use crate::util::args::value;

/// The environments' sources, from the repository's root (one place, for the source tree's move).
pub(crate) const ENV_SOURCES: &str = "deploy/env";

/// The gateway's image repository: the only one a `gateway.json` may name.
pub(crate) const GATEWAY_REPOSITORY: &str = "ghcr.io/defteame/ngfxe-gateway";

/// `gateway.json`'s schema.
pub(crate) const GATEWAY_SCHEMA: &str = "ngfxe.gateway/1";

/// The installable page's manifest, beside the page.
pub(crate) const MANIFEST: &str = "manifest.webmanifest";
/// The installed app's start on a gated site: the access link's page, which goes on to the app.
pub(crate) const GATED_START: &str = "pass/?start";
/// … and as the build writes it.
const BUILT_START: &str = "./";

/// Where the local stack's nginx serves the site from, in its container.
pub(crate) const NGINX_ROOT: &str = "/usr/share/nginx/html";
/// … the images folder it is given (a bind mount).
pub(crate) const NGINX_IMAGES: &str = "/srv/images";
/// … the port it listens on (the stack publishes it on the loopback).
pub(crate) const NGINX_PORT: u16 = 8080;

const USAGE: &str = "usage: cargo xtask app render (--env NAME | --env-file FILE) --out DIR [--image REF --gate \
                     HASHES|public] [--relay URL] [--nginx FILE] | app stage --env NAME --from DIR --out DIR | app \
                     local-trial --port FIRST [--builder NAME] [--keep]";

/// The app Worker's files `app stage` lays beside the site's folder, from the repository's root.
const WORKER_FILES: [&str; 2] = ["deploy/workers/app/worker.mjs", "deploy/workers/app/wrangler.jsonc"];

/// What `app render` is asked for beyond the environment and the folder.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Extra<'a> {
    /// The gateway's image by digest (hosted).
    pub(crate) image: Option<&'a str>,
    /// The gate's hashes, or `public` (hosted).
    pub(crate) gate: Option<&'a str>,
    /// The relay's URL in place of the file's (local).
    pub(crate) relay: Option<&'a str>,
    /// The nginx server block's file (local).
    pub(crate) nginx: Option<&'a Path>,
}

/// `cargo xtask app …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, rest)) if c == "render" => {
            let out = value(rest, "--out").context(USAGE)?;
            let nginx = value(rest, "--nginx").map(Path::new);
            let extra = Extra {
                image: value(rest, "--image"),
                gate: value(rest, "--gate"),
                relay: value(rest, "--relay"),
                nginx,
            };
            let written = match (value(rest, "--env"), value(rest, "--env-file")) {
                (Some(env), None) => render(root, env, Path::new(out), &extra)?,
                (None, Some(file)) => render_file(Path::new(file), Path::new(out), &extra)?,
                _ => bail!("{USAGE}"),
            };
            for w in written {
                println!("app render: wrote {w}");
            }
            println!("app render: ok");
            Ok(true)
        }
        Some((c, rest)) if c == "stage" => {
            let (Some(env), Some(from), Some(out)) =
                (value(rest, "--env"), value(rest, "--from"), value(rest, "--out"))
            else {
                bail!("{USAGE}");
            };
            for w in stage(root, env, Path::new(from), Path::new(out))? {
                println!("app stage: wrote {w}");
            }
            println!("app stage: ok");
            Ok(true)
        }
        Some((c, rest)) if c == "local-trial" => crate::ship::local_stack::trial(root, rest),
        _ => bail!("{USAGE}"),
    }
}

/// `app stage`: the web build `from` (its `app/` and `studio/`) assembled in `out` for the app Worker of `env` —
/// `out/site/` the app with the studio at `studio/` and `env`'s files rendered over them, the Worker's files beside
/// it. The paths written beyond the build's own files, relative to `out`.
///
/// # Errors
/// A build without its app or studio, an environment [`render`] refuses, a file that cannot be copied.
fn stage(root: &Path, env: &str, from: &Path, out: &Path) -> Result<Vec<String>> {
    let site = out.join("site");
    for (part, to) in [("app", site.clone()), ("studio", site.join("studio"))] {
        let src = from.join(part);
        if !src.is_dir() {
            bail!(
                "{}: no {part} build here (`cargo xtask web build --out` writes one)",
                src.display()
            );
        }
        crate::util::tree::copy_tree(&src, &to)?;
    }
    let mut written: Vec<String> = render(root, env, &site, &Extra::default())?
        .into_iter()
        .map(|w| format!("site/{w}"))
        .collect();
    for file in WORKER_FILES {
        let src = root.join(file);
        let name = src.file_name().context("a Worker file's name")?.to_owned();
        std::fs::copy(&src, out.join(&name)).with_context(|| format!("cannot copy {}", src.display()))?;
        written.push(name.to_string_lossy().into_owned());
    }
    Ok(written)
}

/// Whether `s` is a SHA-256 in lower-case hexadecimal.
fn is_hash(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, 64)
}

/// The `gate` value of `gateway.json` that `--gate` names: `"public"`, or one or two hashes.
fn gate_value(gate: &str) -> Result<serde_json::Value> {
    if gate == "public" {
        return Ok(serde_json::Value::from("public"));
    }
    let hashes: Vec<&str> = gate.split(',').map(str::trim).collect();
    if hashes.is_empty() || hashes.len() > 2 || !hashes.iter().all(|h| is_hash(h)) {
        bail!(
            "--gate {gate:?}: `public`, or the code's SHA-256 and at most the previous one, in lower-case hexadecimal"
        );
    }
    Ok(serde_json::Value::from(hashes))
}

/// `pass/gateway.json`'s text.
pub(crate) fn gateway_json(image: &str, gate: &str, wire: u16) -> Result<String> {
    let digest = image
        .strip_prefix(GATEWAY_REPOSITORY)
        .and_then(|r| r.strip_prefix("@sha256:"))
        .filter(|d| is_hash(d));
    if digest.is_none() {
        bail!(
            "--image {image:?}: {GATEWAY_REPOSITORY}@sha256: and 64 lower-case hexadecimal digits (a digest, never a tag)"
        );
    }
    let v = serde_json::json!({
        "schema": GATEWAY_SCHEMA,
        "image": image,
        "gate": gate_value(gate)?,
        "wire": [wire],
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&v)?))
}

/// `text` (the local environment's file) with its relay at `relay` — an `http://` loopback URL of this build's wire —
/// checked again.
fn with_relay(text: &str, relay: &str) -> Result<(String, EnvFile)> {
    let mut v: serde_json::Value = serde_json::from_str(text)?;
    let r = v
        .get_mut("internet")
        .and_then(serde_json::Value::as_object_mut)
        .context("--relay: the environment names no relay to move")?;
    r.insert(String::from("relay"), serde_json::Value::from(relay));
    let text = format!("{}\n", serde_json::to_string_pretty(&v)?);
    let file = EnvFile::parse(&text).map_err(|e| anyhow::anyhow!("--relay {relay:?}: {e}"))?;
    let loopback = file
        .internet
        .as_ref()
        .and_then(|r| ngfxe_app_model::env::origin_of(&r.relay))
        .is_some_and(|(o, _)| o.starts_with("http://127.0.0.1:") || o.starts_with("http://localhost:"));
    if !loopback {
        bail!("--relay {relay:?}: the local stack's relay is an http:// loopback URL with its port");
    }
    Ok((text, file))
}

/// Writes `env`'s files into `out`: the paths written, relative to `out` (the nginx block's file, which
/// is outside the site's, by its own path).
pub(crate) fn render(root: &Path, env: &str, out: &Path, extra: &Extra<'_>) -> Result<Vec<String>> {
    if env.is_empty() || !env.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
        bail!("--env {env:?}: an environment's name (a file of {ENV_SOURCES}/)");
    }
    let src = root.join(ENV_SOURCES).join(format!("{env}.json"));
    let text = std::fs::read_to_string(&src).with_context(|| format!("{}: no such environment", src.display()))?;
    let file = EnvFile::parse(&text).map_err(|e| anyhow::anyhow!("{}: {e}", src.display()))?;
    if file.env != env {
        bail!("{}: its `env` is {:?}, not {env:?}", src.display(), file.env);
    }
    write(text, file, out, extra)
}

/// A deployment's own environment file (`--env-file`, outside the repository) rendered as [`render`] renders one of
/// `deploy/env/`, once held to the environments' rules (`check-flags`' F4: its flags registered and typed, no
/// Diagnostic one, no Experimental one outside `local`, prod's overrides `listed` — refused; F5's warnings said).
pub(crate) fn render_file(src: &Path, out: &Path, extra: &Extra<'_>) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(src).with_context(|| format!("cannot read {}", src.display()))?;
    let file = EnvFile::parse(&text).map_err(|e| anyhow::anyhow!("{}: {e}", src.display()))?;
    let mut refused = Vec::new();
    for f in crate::checks::flags::check_env(&file) {
        let said = format!("{}: {}: {}", src.display(), f.rule, f.what);
        if f.error {
            refused.push(said);
        } else {
            println!("app render: warning: {said}");
        }
    }
    if !refused.is_empty() {
        bail!("{}", refused.join("; "));
    }
    write(text, file, out, extra)
}

/// The build's manifest in `out` with the installed app's start at [`GATED_START`]: written, or `None`
/// where `out` holds no build's manifest (the render laid elsewhere than over the build).
fn gated_manifest(out: &Path) -> Result<Option<String>> {
    let path = out.join(MANIFEST);
    let Ok(text) = std::fs::read_to_string(&path) else {
        println!(
            "app render: no {MANIFEST} in {}: the installed app's start is the build's (render over the build to \
             move it to {GATED_START})",
            out.display()
        );
        return Ok(None);
    };
    let start = |t: &str| -> Result<String> {
        let v: serde_json::Value = serde_json::from_str(t).with_context(|| format!("{}: not JSON", path.display()))?;
        Ok(v.get("start_url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned())
    };
    match start(&text)?.as_str() {
        GATED_START => return Ok(Some(String::from(MANIFEST))),
        BUILT_START => {}
        other => bail!(
            "{}: its start_url is {other:?}, where the build writes {BUILT_START:?}",
            path.display()
        ),
    }
    let from = format!("\"start_url\": \"{BUILT_START}\"");
    if text.matches(&from).count() != 1 {
        bail!("{}: {from} once, as the build writes it", path.display());
    }
    let moved = text.replacen(&from, &format!("\"start_url\": \"{GATED_START}\""), 1);
    if start(&moved)? != GATED_START {
        bail!("{}: the start not moved", path.display());
    }
    std::fs::write(&path, moved)?;
    Ok(Some(String::from(MANIFEST)))
}

/// Writes a read environment's files into `out`.
fn write(text: String, file: EnvFile, out: &Path, extra: &Extra<'_>) -> Result<Vec<String>> {
    let mut file = file;
    let env = file.env.clone();
    let env = env.as_str();
    let hosted = env != "local";
    let mut text = text;
    match (hosted, extra.relay, extra.nginx) {
        (true, Some(_), _) | (true, _, Some(_)) => {
            bail!("{env}: --relay and --nginx are the local stack's (a hosted site is static files on its host)")
        }
        (false, Some(relay), _) => (text, file) = with_relay(&text, relay)?,
        _ => {}
    }
    if extra.nginx.is_some() && file.registry.is_none() {
        // the local stack serves its own images folder at /images/: its registry
        let mut v: serde_json::Value = serde_json::from_str(&text)?;
        if let Some(o) = v.as_object_mut() {
            o.insert(String::from("registry"), serde_json::Value::from("/images/"));
        }
        text = format!("{}\n", serde_json::to_string_pretty(&v)?);
        file = EnvFile::parse(&text).map_err(|e| anyhow::anyhow!("the local stack's environment: {e}"))?;
    }
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    let mut written = Vec::new();
    std::fs::write(out.join(ngfxe_app_model::env::ENV_JSON), &text)?;
    written.push(String::from(ngfxe_app_model::env::ENV_JSON));
    let connect = file.connect_origins();
    std::fs::write(out.join("_headers"), ngfxe_site_policy::headers_file(&connect))?;
    written.push(String::from("_headers"));
    if let Some(g) = &file.gate {
        std::fs::create_dir_all(out.join("pass"))?;
        std::fs::write(out.join("pass").join("gate.json"), g.json(env)?)?;
        written.push(String::from("pass/gate.json"));
        if let Some(m) = gated_manifest(out)? {
            written.push(m);
        }
    }
    if let Some(conf) = extra.nginx {
        let site = ngfxe_site_policy::NginxSite {
            listen: NGINX_PORT,
            root: NGINX_ROOT,
            images: Some(NGINX_IMAGES),
        };
        if let Some(dir) = conf.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(conf, ngfxe_site_policy::nginx_server(&connect, &site))?;
        written.push(conf.display().to_string());
    }
    match (hosted, extra.image, extra.gate) {
        (true, Some(i), Some(g)) => {
            let wire = file.internet.as_ref().map_or(ngfxe_app_model::env::WIRE, |r| r.wire);
            let json = gateway_json(i, g, wire)?;
            std::fs::create_dir_all(out.join("pass"))?;
            std::fs::write(out.join("pass").join("gateway.json"), json)?;
            written.push(String::from("pass/gateway.json"));
        }
        // a deployment that pins its gateway itself (the chart's, by digest) carries none
        (true, None, None) => {}
        (true, _, _) => bail!(
            "{env}: pass/gateway.json takes both --image (the gateway's digest) and --gate (the code's hashes, or \
             public), or neither"
        ),
        (false, None, None) => {}
        (false, _, _) => bail!("local: no pass/gateway.json (the local gateway is started by hand)"),
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    const DIGEST: &str =
        "ghcr.io/defteame/ngfxe-gateway@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn hash(c: char) -> String {
        std::iter::repeat_n(c, 64).collect()
    }

    /// A hosted environment's render: the gateway's digest and `gate`.
    fn hosted(gate: &str) -> Extra<'_> {
        Extra {
            image: Some(DIGEST),
            gate: Some(gate),
            ..Extra::default()
        }
    }

    #[test]
    fn a_build_with_no_environment_file_reads_ngfxes_public_registry_and_its_policy_allows_it() {
        // what a static host serves of a bare build (`cargo xtask web`'s own `_headers`), and a site's own file that
        // names no registry: ngfxe's public registry, its origin in connect-src
        let bare = ngfxe_site_policy::headers_file(&ngfxe_app_model::env::no_file_connect());
        assert!(bare.contains("connect-src 'self' https://files.ngfxe.com;"), "{bare}");
        let mine = EnvFile::parse(r#"{"schema": "ngfxe.env/1", "env": "mine"}"#).unwrap();
        assert_eq!(mine.registry_of(), ngfxe_app_model::env::RegistryOf::Ngfxe);
        assert_eq!(
            ngfxe_app_model::env::NGFXE_REGISTRY,
            "https://files.ngfxe.com/registry.json"
        );
        let theirs = ngfxe_site_policy::headers_file(&mine.connect_origins());
        assert!(
            theirs.contains("connect-src 'self' https://files.ngfxe.com;"),
            "{theirs}"
        );
    }

    #[test]
    fn a_build_is_staged_for_its_worker() {
        let root = crate::util::tree::repo_root();
        let scratch = TempDir::new("app-stage").unwrap();
        let (from, out) = (scratch.path().join("web"), scratch.path().join("app"));
        for (file, text) in [
            ("app/index.html", "app"),
            ("app/.well-known/x", "hidden"),
            ("app/assets/a.js", "a"),
            ("studio/index.html", "studio"),
        ] {
            std::fs::create_dir_all(from.join(file).parent().unwrap()).unwrap();
            std::fs::write(from.join(file), text).unwrap();
        }
        let w = stage(&root, "dev", &from, &out).unwrap();
        assert_eq!(w[..2], ["site/env.json", "site/_headers"]);
        assert_eq!(w[w.len() - 2..], ["worker.mjs", "wrangler.jsonc"]);
        let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
        assert_eq!(read("site/index.html"), "app");
        assert_eq!(read("site/.well-known/x"), "hidden", "the build's hidden files with it");
        assert_eq!(read("site/assets/a.js"), "a");
        assert_eq!(read("site/studio/index.html"), "studio");
        assert_eq!(
            read("site/env.json"),
            std::fs::read_to_string(root.join("deploy/env/dev.json")).unwrap()
        );
        for f in WORKER_FILES {
            let name = Path::new(f).file_name().unwrap().to_str().unwrap();
            assert_eq!(read(name), std::fs::read_to_string(root.join(f)).unwrap(), "{f}");
        }
        std::fs::remove_dir_all(from.join("studio")).unwrap();
        let e = stage(&root, "dev", &from, &scratch.path().join("again")).unwrap_err();
        assert!(e.to_string().contains("no studio build here"), "{e}");
        assert!(stage(&root, "nowhere", &from, &out).is_err());
    }

    #[test]
    fn each_environment_renders_its_files() {
        let root = crate::util::tree::repo_root();
        let scratch = TempDir::new("site-render").unwrap();
        let out = scratch.path();
        // prod, the public release: no gate in front (nothing under pass/ but its gateway's file), its gateway public
        let w = render(&root, "prod", &out.join("prod"), &hosted("public")).unwrap();
        assert_eq!(w, ["env.json", "_headers", "pass/gateway.json"]);
        assert!(
            !out.join("prod/pass/gate.json").exists(),
            "no access link's gate on a public site"
        );
        let headers = std::fs::read_to_string(out.join("prod/_headers")).unwrap();
        assert!(
            headers.contains(
                "connect-src 'self' https://files.ngfxe.com https://gw.ngfxe.com ws://127.0.0.1:18432 \
                 ws://127.0.0.1:28432 ws://127.0.0.1:8432 ws://127.0.0.1:8532 wss://gw.ngfxe.com;"
            ),
            "prod's registry on files., its relay, and ngfxe bridge's ports on the visitor's computer: {headers}"
        );
        assert_eq!(
            headers.matches("127.0.0.1").count(),
            ngfxe_site_policy::BRIDGE_PORTS.len(),
            "no other address there"
        );
        assert!(
            headers.contains("Cross-Origin-Embedder-Policy: require-corp"),
            "{headers}"
        );
        let g: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("prod/pass/gateway.json")).unwrap()).unwrap();
        assert_eq!(g["schema"], GATEWAY_SCHEMA);
        assert_eq!(g["image"], DIGEST);
        assert_eq!(g["gate"], serde_json::json!("public"));
        assert_eq!(g["wire"], serde_json::json!([1]));
        let env = EnvFile::parse(&std::fs::read_to_string(out.join("prod/env.json")).unwrap()).unwrap();
        assert!(env.public && env.gate.is_none(), "the public site: no gate");
        assert_eq!(env.links, Some(Some(String::from(ngfxe_app_model::env::BRIDGE))));
        assert_eq!(
            env.app.as_deref(),
            Some(ngfxe_site_policy::HOSTED_APP),
            "the page ngfxe bridge serves without being told to"
        );
        assert_eq!(
            env.internet.as_ref().map(|r| r.cookie.as_deref()),
            Some(None),
            "its relay asks for no code's cookie"
        );
        // dev, gated: the access link's gate beside the gateway's, the gateway given the code's hashes
        let gate = format!("{},{}", hash('a'), hash('b'));
        let w = render(&root, "dev", &out.join("dev"), &hosted(&gate)).unwrap();
        assert_eq!(w, ["env.json", "_headers", "pass/gate.json", "pass/gateway.json"]);
        let g: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("dev/pass/gate.json")).unwrap()).unwrap();
        assert_eq!(g["schema"], ngfxe_app_model::env::GATE_SCHEMA);
        assert_eq!(
            (&g["cookie"], &g["domain"], &g["days"]),
            (
                &serde_json::json!("__Secure-ngfxe_code_dev"),
                &serde_json::json!("ngfxe.com"),
                &serde_json::json!(90)
            )
        );
        let g: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("dev/pass/gateway.json")).unwrap()).unwrap();
        assert_eq!(g["gate"], serde_json::json!([hash('a'), hash('b')]));
        let dev = std::fs::read_to_string(out.join("dev/_headers")).unwrap();
        assert!(
            dev.contains(
                "connect-src 'self' https://files.ngfxe.com https://gw-dev.ngfxe.com ws://127.0.0.1:18432 \
                     ws://127.0.0.1:28432 ws://127.0.0.1:8432 ws://127.0.0.1:8532 wss://gw-dev.ngfxe.com;"
            ),
            "dev's registry on files., its relay: {dev}"
        );
        let dev_env = EnvFile::parse(&std::fs::read_to_string(out.join("dev/env.json")).unwrap()).unwrap();
        assert_eq!(
            dev_env.registry_of(),
            ngfxe_app_model::env::RegistryOf::Named(String::from("https://files.ngfxe.com/registry-dev.json"))
        );
        let prod_env = EnvFile::parse(&std::fs::read_to_string(out.join("prod/env.json")).unwrap()).unwrap();
        assert_eq!(
            prod_env.registry_of(),
            ngfxe_app_model::env::RegistryOf::Named(String::from(ngfxe_app_model::env::NGFXE_REGISTRY)),
            "prod's registry ngfxe's public one on files., read straight from the files' host"
        );
        let local = render(&root, "local", &out.join("local"), &Extra::default()).unwrap();
        assert_eq!(local, ["env.json", "_headers"], "nothing gated locally");
        // the local environment's relay, and its links `ngfxe bridge`'s at its own ports
        let bridge = String::from(ngfxe_app_model::env::BRIDGE);
        let env = EnvFile::parse(&std::fs::read_to_string(out.join("local/env.json")).unwrap()).unwrap();
        assert_eq!(env.links, Some(Some(bridge.clone())));
        assert!(
            std::fs::read_to_string(out.join("local/_headers")).unwrap().contains(
                "connect-src 'self' http://127.0.0.1:8434 https://files.ngfxe.com ws://127.0.0.1:18432 \
                     ws://127.0.0.1:28432 ws://127.0.0.1:8432 ws://127.0.0.1:8434 ws://127.0.0.1:8532;"
            ),
            "a preview of one's own reads ngfxe's public registry"
        );
        // the local stack's: its gateway's port, and the policy as nginx's block
        let conf = out.join("nginx").join("site.conf");
        let stack = Extra {
            relay: Some("http://127.0.0.1:8441/api/internet/v1"),
            nginx: Some(&conf),
            ..Extra::default()
        };
        render(&root, "local", &out.join("stack"), &stack).unwrap();
        let env = EnvFile::parse(&std::fs::read_to_string(out.join("stack/env.json")).unwrap()).unwrap();
        assert_eq!(
            env.connect_origins(),
            [
                "http://127.0.0.1:8441",
                "ws://127.0.0.1:18432",
                "ws://127.0.0.1:28432",
                "ws://127.0.0.1:8432",
                "ws://127.0.0.1:8441",
                "ws://127.0.0.1:8532"
            ],
            "the stack's registry its own /images/"
        );
        assert_eq!(env.registry, Some(Some(String::from("/images/"))));
        let nginx = std::fs::read_to_string(&conf).unwrap();
        assert!(
            nginx.contains(
                "connect-src 'self' http://127.0.0.1:8441 ws://127.0.0.1:18432 ws://127.0.0.1:28432 \
                 ws://127.0.0.1:8432 ws://127.0.0.1:8441 ws://127.0.0.1:8532;"
            ),
            "{nginx}"
        );
        assert!(nginx.contains(&format!("alias {NGINX_IMAGES}/;")), "{nginx}");
        assert!(
            !out.join("stack/site.conf").exists(),
            "the block outside the site's files"
        );
    }

    /// Over the build (as the deploy lays it): a gated environment's installed app (dev's) starts at the access link's
    /// page, an ungated one's (prod's, the public release; local's) at the app, the rest of the manifest as built.
    #[test]
    fn a_gated_sites_installed_app_starts_at_the_access_link() {
        let root = crate::util::tree::repo_root();
        let built = std::fs::read_to_string(root.join("src/emulator/apps/ngfxe-app-ui/public").join(MANIFEST)).unwrap();
        let scratch = TempDir::new("site-manifest").unwrap();
        let out = scratch.path();
        for env in ["prod", "dev", "local"] {
            std::fs::create_dir_all(out.join(env)).unwrap();
            std::fs::write(out.join(env).join(MANIFEST), &built).unwrap();
        }
        let w = render(&root, "dev", &out.join("dev"), &hosted("public")).unwrap();
        assert_eq!(
            w,
            ["env.json", "_headers", "pass/gate.json", MANIFEST, "pass/gateway.json"]
        );
        let read = |env: &str| -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(out.join(env).join(MANIFEST)).unwrap()).unwrap()
        };
        let (dev, mut was): (serde_json::Value, serde_json::Value) =
            (read("dev"), serde_json::from_str(&built).unwrap());
        assert_eq!(dev["start_url"], GATED_START);
        // nothing else moved: the app's identity and scope are the build's
        was["start_url"] = serde_json::json!(GATED_START);
        assert_eq!(dev, was);
        assert_eq!(
            (&dev["id"], &dev["scope"]),
            (&serde_json::json!("./"), &serde_json::json!("./"))
        );
        // again over the same folder: the same
        render(&root, "dev", &out.join("dev"), &hosted("public")).unwrap();
        assert_eq!(read("dev")["start_url"], GATED_START);
        // the public release's: its manifest as built, the app its start
        let prod = render(&root, "prod", &out.join("prod"), &hosted("public")).unwrap();
        assert_eq!(prod, ["env.json", "_headers", "pass/gateway.json"]);
        assert_eq!(
            read("prod"),
            serde_json::from_str::<serde_json::Value>(&built).unwrap(),
            "a public site's manifest as built"
        );
        assert_eq!(read("prod")["start_url"], "./", "a public site's app starts at itself");
        let local = render(&root, "local", &out.join("local"), &Extra::default()).unwrap();
        assert_eq!(local, ["env.json", "_headers"]);
        assert_eq!(
            read("local")["start_url"],
            "./",
            "an ungated site's app starts at itself"
        );
    }

    #[test]
    fn what_a_follower_would_refuse_is_refused() {
        let root = crate::util::tree::repo_root();
        let scratch = TempDir::new("site-refuse").unwrap();
        let out = scratch.path();
        let one = hash('c');
        for (image, gate, why) in [
            ("ghcr.io/defteame/ngfxe-gateway:latest", one.as_str(), "a tag"),
            (
                "docker.io/other/ngfxe-gateway@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                one.as_str(),
                "another repository",
            ),
            (DIGEST, "", "no gate"),
            (DIGEST, "ABC", "not a hash"),
            (DIGEST, &format!("{one},{one},{one}"), "three hashes"),
        ] {
            assert!(gateway_json(image, gate, 1).is_err(), "{why}");
        }
        let none = Extra::default();
        assert!(
            render(&root, "prod", &out.join("bare"), &none).is_ok(),
            "a hosted site whose deployment pins its gateway itself carries no gateway.json"
        );
        assert!(!out.join("bare/pass/gateway.json").exists());
        let half = Extra {
            image: Some(DIGEST),
            ..Extra::default()
        };
        assert!(render(&root, "prod", out, &half).is_err(), "--image without --gate");
        let hosted = Extra {
            image: Some(DIGEST),
            gate: Some("public"),
            ..Extra::default()
        };
        assert!(render(&root, "local", out, &hosted).is_err());
        for relay in [
            "https://gw.ngfxe.com/api/internet/v1",
            "http://10.0.0.1:8441/api/internet/v1",
            "http://127.0.0.1:8441/x",
        ] {
            let local = Extra {
                relay: Some(relay),
                ..Extra::default()
            };
            assert!(render(&root, "local", out, &local).is_err(), "{relay}");
        }
        let moved = Extra {
            relay: Some("http://127.0.0.1:8441/api/internet/v1"),
            ..hosted
        };
        assert!(
            render(&root, "prod", out, &moved).is_err(),
            "--relay is the local stack's"
        );
        assert!(render(&root, "staging", out, &none).is_err(), "no such environment");
        assert!(render(&root, "../x", out, &none).is_err());
    }

    /// A deployment's own environment file: rendered as one of deploy/env/ is, and held to the environments' flag
    /// rules (prod's overrides `listed`).
    #[test]
    fn a_deployments_own_file_renders_once_held_to_the_rules() {
        let scratch = TempDir::new("site-env-file").unwrap();
        let out = scratch.path();
        let own = r#"{"schema": "ngfxe.env/1", "env": "prod", "public": false, "overrides": "listed",
            "internet": {"relay": "https://gw.example.com/api/internet/v1", "wire": 1, "cookie": "__Secure-c_prod"},
            "links": null, "gate": {"cookie": "__Secure-c_prod", "domain": "example.com", "days": 30}}"#;
        let file = out.join("own.json");
        std::fs::write(&file, own).unwrap();
        let w = render_file(&file, &out.join("site"), &Extra::default()).unwrap();
        assert_eq!(w, ["env.json", "_headers", "pass/gate.json"]);
        let headers = std::fs::read_to_string(out.join("site/_headers")).unwrap();
        assert!(
            headers.contains("https://gw.example.com wss://gw.example.com;"),
            "{headers}"
        );
        std::fs::write(&file, own.replace("\"listed\"", "\"any\"")).unwrap();
        let e = render_file(&file, &out.join("refused"), &Extra::default())
            .unwrap_err()
            .to_string();
        assert!(e.contains("F4"), "{e}");
    }
}
