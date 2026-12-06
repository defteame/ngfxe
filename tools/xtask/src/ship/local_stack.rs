// SPDX-License-Identifier: MPL-2.0

//! `app local-trial --port FIRST [--builder NAME] [--keep]`: the local stack (`deploy/local/`) built from this
//! checkout and brought up as a Compose project of this command's own (named with its process id) — the site on
//! `127.0.0.1:FIRST`, the gateway on `FIRST + 1`, the caller's own ports (no default: two runs never share one; a
//! port in use runs nothing), a synthetic images folder (a pattern, no firmware) — then tried as a browser meets it:
//!
//! - the site: the page, `env.json` (its relay the stack's gateway, revalidated), `/pass/` (never kept; no `gate.json`,
//!   nothing gated locally), an unknown path a `404` (and the build's `_headers` no answer), the firmware studio's page
//!   at `/studio/` — each answer with every header of the one policy
//!   (`ngfxe_site_policy::base_headers`, the gateway's origin in the CSP's `connect-src`); a folder's redirect
//!   relative; a module and a wasm module by their types (`instantiateStreaming` takes `application/wasm` alone);
//! - the images: the offer, a file's range (`206`, its `Content-Range`, no content coding), the policy's headers;
//! - the gateway: its `GET` for the site's origin (CORS with credentials), the preflight of that origin and not another's,
//!   a page from the trials' canned internet asked as the web core asks it.
//!
//! Then the project is taken down with its images and volumes, whatever happened (`--keep` leaves it up, to look at).

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ngfxe_emu_proto::payload::NetOutcome;

use crate::ship::http_trial::{Checks, Got, addr, fetch_from, header, raw, wait};
use crate::util::args::{has, value};

/// The stack's Compose file, from the repository's root.
const COMPOSE: &str = "deploy/local/compose.yaml";

const USAGE: &str = "usage: cargo xtask app local-trial --port FIRST [--builder NAME] [--keep]";

/// The synthetic images file's size (a pattern: no firmware).
const BLOB: usize = 64 * 1024;

/// `docker compose -p project -f COMPOSE …` with the stack's settings in the environment.
fn compose(root: &Path, project: &str, env: &[(&str, String)], builder: Option<&str>, args: &[&str]) -> Command {
    let mut c = crate::linux::engine::engine();
    c.args(["compose", "-p", project, "-f", COMPOSE])
        .args(args)
        .current_dir(root);
    for (k, v) in env {
        c.env(k, v);
    }
    if let Some(b) = builder {
        c.env("BUILDX_BUILDER", b);
    }
    c
}

/// The trial.
pub(crate) fn trial(root: &Path, args: &[String]) -> Result<bool> {
    let first: u16 = value(args, "--port")
        .context(USAGE)?
        .parse()
        .context("--port: a port")?;
    let (site_port, gw_port) = (first, first.checked_add(1).context("--port: a port below 65535")?);
    for p in [site_port, gw_port] {
        if std::net::TcpListener::bind(("127.0.0.1", p)).is_err() {
            bail!("app local-trial: port {p} is in use: nothing run (another program's)");
        }
    }
    if let Err(why) = crate::linux::engine::daemon() {
        bail!("app local-trial: no Docker: {why}");
    }
    let builder = value(args, "--builder").map(str::to_owned).or_else(|| {
        std::env::var(crate::util::env::DOCKER_BUILDER)
            .ok()
            .filter(|b| !b.is_empty())
    });
    if let Some(b) = &builder {
        crate::linux::engine::builder(b).context("app local-trial: the builder")?;
    }
    // the synthetic images folder
    let images = crate::linux::engine::out_dir(root, "local-stack")?.join("images");
    std::fs::create_dir_all(&images)?;
    std::fs::write(
        images.join("manifest.json"),
        br#"{"schema":"ngfxe.images/1","made":"2026-10-25T00:00:00Z","producer":{"name":"local-trial"},"images":[]}"#,
    )?;
    let blob: Vec<u8> = (0..BLOB).map(|i| (i % 251) as u8).collect();
    std::fs::write(images.join("trial.bin"), &blob)?;
    let project = format!("ngfxe-trial-{}", std::process::id());
    let env = [
        ("NGFXE_PORT", site_port.to_string()),
        ("NGFXE_GW_PORT", gw_port.to_string()),
        ("NGFXE_IMAGES_DIR", images.display().to_string()),
        ("NGFXE_GW_INTERNET", String::from("canned:/internet")),
    ];
    let t0 = Instant::now();
    let up = compose(
        root,
        &project,
        &env,
        builder.as_deref(),
        &["up", "-d", "--build", "--wait", "--wait-timeout", "180"],
    )
    .output()
    .context("cannot run docker compose")?;
    let result = if up.status.success() {
        println!(
            "app local-trial: the stack up as {project} in {:.0} s (site {site_port}, gateway {gw_port})",
            t0.elapsed().as_secs_f64()
        );
        checks(root, &project, &env, site_port, gw_port, &blob)
    } else {
        let text = crate::util::process::merged(&up);
        Err(anyhow::anyhow!(
            "app local-trial: the stack did not come up:\n{}",
            crate::util::process::tail(&text, 40)
        ))
    };
    if has(args, "--keep") {
        println!("app local-trial: kept up: docker compose -p {project} -f {COMPOSE} down --volumes --rmi local");
    } else {
        let _ = compose(
            root,
            &project,
            &env,
            None,
            &["down", "--volumes", "--rmi", "local", "--remove-orphans"],
        )
        .output();
    }
    result
}

/// A `GET` of the site at `port` (`range`: its `Range`).
fn site_get(port: u16, path: &str, range: Option<&str>) -> Result<Got> {
    let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
    raw(
        addr(port),
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{range}Connection: close\r\n\r\n").as_bytes(),
    )
}

/// Whether `g` carries every header of the policy, as it is.
fn has_policy(g: &Got, policy: &str) -> bool {
    ngfxe_site_policy::base_headers(policy)
        .iter()
        .all(|(name, value)| header(&g.1, &name.to_ascii_lowercase()) == Some(value))
}

fn checks(root: &Path, project: &str, env: &[(&str, String)], site: u16, gw: u16, blob: &[u8]) -> Result<bool> {
    let mut c = Checks::new("app local-trial");
    let origin = format!("http://127.0.0.1:{site}");
    let gw_origin = format!("http://127.0.0.1:{gw}");
    // the local environment's origins, as its env.json's `connect_origins` sorts them: the stack's gateway and its relay
    // WebSocket's, and `ngfxe bridge` at its own port (the PC tools' links of a page on this
    // machine)
    let bridge = format!("ws://127.0.0.1:{}", ngfxe_site_policy::BRIDGE_PORT);
    let mut connect = vec![
        gw_origin.clone(),
        bridge.clone(),
        gw_origin.replacen("http://", "ws://", 1),
    ];
    connect.sort();
    let policy = ngfxe_site_policy::csp(&connect);
    // the site
    let page = site_get(site, "/", None)?;
    c.check(
        "the page: 200, HTML, every header of the one policy",
        page.0 == 200
            && header(&page.1, "content-type").is_some_and(|t| t.starts_with("text/html"))
            && has_policy(&page, &policy),
    );
    let envj = site_get(site, "/env.json", None)?;
    let file = ngfxe_app_model::env::EnvFile::parse(&String::from_utf8_lossy(&envj.2)).ok();
    c.check(
        "env.json: the stack's gateway as its relay, the links ngfxe bridge's, revalidated on every load",
        envj.0 == 200
            && has_policy(&envj, &policy)
            && header(&envj.1, "cache-control") == Some("public, max-age=0, must-revalidate")
            && file
                .as_ref()
                .and_then(|f| f.internet.as_ref())
                .is_some_and(|r| r.relay == format!("{gw_origin}/api/internet/v1"))
            && file.as_ref().is_some_and(|f| f.links == Some(Some(bridge.clone()))),
    );
    let pass = site_get(site, "/pass/", None)?;
    let script = site_get(site, "/pass/pass.js", None)?;
    let gate = site_get(site, "/pass/gate.json", None)?;
    c.check(
        "/pass/: the access link's page and its own script, never kept; no gate.json (nothing gated locally)",
        pass.0 == 200
            && has_policy(&pass, &policy)
            && header(&pass.1, "cache-control") == Some("no-store")
            && script.0 == 200
            && header(&script.1, "content-type").is_some_and(|t| t.contains("javascript"))
            && gate.0 == 404,
    );
    let folder = site_get(site, "/pass", None)?;
    c.check(
        "a folder's redirect is relative (the container's port in no Location)",
        folder.0 == 301 && header(&folder.1, "location") == Some("/pass/"),
    );
    let none = site_get(site, "/no-such-file", None)?;
    let own = site_get(site, "/_headers", None)?;
    c.check(
        "an unknown path: 404 (never the page), with the policy; the static host's _headers no answer",
        none.0 == 404 && has_policy(&none, &policy) && own.0 == 404,
    );
    let studio = site_get(site, "/studio/", None)?;
    c.check(
        "the firmware studio's page at /studio/ (one origin with the app), with the policy",
        studio.0 == 200
            && header(&studio.1, "content-type").is_some_and(|t| t.starts_with("text/html"))
            && has_policy(&studio, &policy),
    );
    let files = crate::linux::engine::engine()
        .args(["compose", "-p", project, "-f", COMPOSE, "exec", "-T", "site"])
        .args(["find", "/usr/share/nginx/html/assets", "-name", "*.wasm"])
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .current_dir(root)
        .output()?;
    let wasm = String::from_utf8_lossy(&files.stdout)
        .lines()
        .next()
        .map(|l| l.trim_start_matches("/usr/share/nginx/html").to_owned());
    let module = match &wasm {
        Some(path) => site_get(site, path, None).ok(),
        None => None,
    };
    c.check(
        "a wasm module as application/wasm (instantiateStreaming takes no other)",
        module.is_some_and(|m| m.0 == 200 && header(&m.1, "content-type") == Some("application/wasm")),
    );
    // the images
    let cat = site_get(site, "/images/manifest.json", None)?;
    c.check(
        "the images' catalogue at /images/, with the policy",
        cat.0 == 200 && header(&cat.1, "content-type") == Some("application/json") && has_policy(&cat, &policy),
    );
    let part = site_get(site, "/images/trial.bin", Some("bytes=4-"))?;
    c.check(
        "a file's range: 206, its Content-Range, the bytes as they are (no content coding)",
        part.0 == 206
            && header(&part.1, "content-range") == Some(&format!("bytes 4-{}/{}", blob.len() - 1, blob.len()))
            && header(&part.1, "content-encoding").is_none()
            && part.2 == blob[4..],
    );
    // the gateway
    let api = addr(gw);
    let status = raw(
        api,
        format!("GET /api/internet/v1 HTTP/1.1\r\nHost: gw\r\nOrigin: {origin}\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )?;
    let json: serde_json::Value = serde_json::from_slice(&status.2).unwrap_or_default();
    c.check(
        "the gateway's GET for the site's origin: proxy, gate off, CORS with credentials",
        status.0 == 200
            && json["proxy"] == true
            && json["gate"] == "off"
            && header(&status.1, "access-control-allow-origin") == Some(origin.as_str())
            && header(&status.1, "access-control-allow-credentials") == Some("true"),
    );
    let pre = |from: &str| {
        raw(
            api,
            format!(
                "OPTIONS /api/internet/v1 HTTP/1.1\r\nHost: gw\r\nOrigin: {from}\r\nAccess-Control-Request-Method: \
                 POST\r\nAccess-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
    };
    let ok = pre(&origin)?;
    let evil = pre("http://127.0.0.1:1")?;
    c.check(
        "the preflight of the site's origin (204), and not another's (403)",
        ok.0 == 204 && evil.0 == 403 && header(&evil.1, "access-control-allow-origin").is_none(),
    );
    let got = wait(Duration::from_secs(10), || {
        fetch_from(api, &origin, "http://wap.test/")
            .is_ok_and(|a| matches!(a.outcome, NetOutcome::Page { status: 200, .. }))
    });
    c.check("a page of the canned internet, asked as the web core asks it", got);
    c.report()
}
