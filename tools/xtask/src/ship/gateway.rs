// SPDX-License-Identifier: MPL-2.0

//! `gateway image`: `ngfxe-gateway`'s image built (`src/hosting/apps/ngfxe-gateway/Dockerfile`, `linux/amd64`) and its
//! tests run against the built image — nothing pushed (pushing, by digest, is the deploy's).
//!
//! The image carries its notices in `/usr/share/doc/ngfxe-gateway/`: the third-party notices of what its program
//! links (`cargo xtask notices gateway`), ngfxe's `LICENSE.txt` and `NOTICE.txt`, given to the build as its context
//! `notices`.
//!
//! The tests, on four free loopback ports from `--port FIRST` (no default: two runs never share one):
//! - the image: its user is `nonroot`, its platform `linux/amd64`, it has no shell, it holds its notices as written;
//!   a hosted gateway without its gate refuses to start (exit 2);
//! - a local gateway on a canned internet (read-only root, every capability dropped): `/readyz`, Docker's health check
//!   (`ngfxe-gateway health`) healthy, `GET`'s status, the preflight for its origin and not another's, a page fetched
//!   from the canned internet, the log's line naming the host alone;
//! - a local gateway on the network under the hosted policy (the static binary's own resolver and guard) refusing the
//!   metadata service's literal, `localhost` and ngfxe's own domain;
//! - that gateway over real TLS, where this machine reaches the internet (else skipped loudly): a public page fetched
//!   on the image's roots, an expired certificate refused. These are the only requests that leave the host, carrying
//!   the gateway's own `User-Agent` and nothing else.
//!
//! The containers are named with this command's process id and removed at the end whatever happened.
//!
//! **The operator's steps** (`gateway abuse|block-id|block|unblock|blocks`): the gateway's blocks and abuse store
//! (`ngfxe-gateway`'s README, *Blocks and the abuse store*), asked of its admin port at `--admin` (127.0.0.1:8081 by
//! default, through the operator's own `kubectl port-forward`; this command holds no cluster key). The answer is
//! printed as it comes; anything but a 200 fails the run.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ngfxe_emu_proto::payload::{NetAnswer, NetFailure, NetOutcome, RelayAnswer, RelayAsk, RelayFailure};

use crate::linux::engine::capture as docker;
use crate::ship::http_trial::{Checks, Got, addr, fetch_from, header, raw, wait};
use crate::util::args::{has, value};

/// The image's Dockerfile, from the repository's root (one place, for the source tree's move).
const DOCKERFILE: &str = "src/hosting/apps/ngfxe-gateway/Dockerfile";

const USAGE: &str = "usage: cargo xtask gateway image [--tag TAG] (--port FIRST | --no-test) [--builder NAME] | gateway \
                     probe-relay --url ws://HOST:PORT/api/relay/v1 --origin ORIGIN --open IP:PORT --blocked IP:PORT | \
                     gateway abuse [--day YYYY-MM-DD] | gateway block-id (--client HASH | --address IP) | gateway \
                     block ID [--days N] | gateway unblock ID | gateway blocks — the operator's, each [--admin HOST:PORT]";

/// The local gateway's page origin in the tests (a loopback one: the gate off).
const ORIGIN: &str = "http://127.0.0.1:8431";

/// `cargo xtask gateway …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, rest)) if c == "image" => image(root, rest),
        Some((c, rest)) if c == "probe-relay" => probe_relay(rest),
        Some((c, rest)) if matches!(c.as_str(), "abuse" | "block-id" | "block" | "unblock" | "blocks") => {
            operator(c, rest)
        }
        _ => bail!("{USAGE}"),
    }
}

/// The operator's steps on the admin port.
fn operator(cmd: &str, args: &[String]) -> Result<bool> {
    let admin: SocketAddr = value(args, "--admin")
        .unwrap_or("127.0.0.1:8081")
        .parse()
        .context("--admin: HOST:PORT (the port-forward's)")?;
    let id = || {
        args.first()
            .filter(|a| !a.starts_with("--"))
            .map(String::as_str)
            .with_context(|| format!("gateway {cmd} ID: a block id, 16 hexadecimal digits\n{USAGE}"))
    };
    let (method, path) = match cmd {
        "abuse" => {
            let day = value(args, "--day").map_or_else(
                || {
                    let today = ngfxe_host::clock::unix_now().unwrap_or(0) / 86_400;
                    crate::util::time::date_text(i64::try_from(today).unwrap_or(0))
                },
                str::to_owned,
            );
            ("GET", format!("/abuse/{day}"))
        }
        "block-id" => match (value(args, "--client"), value(args, "--address")) {
            (Some(h), _) => ("GET", format!("/block-id?client={h}")),
            (None, Some(a)) => ("GET", format!("/block-id?address={a}")),
            (None, None) => bail!("gateway block-id: --client HASH (today's log hash) or --address IP\n{USAGE}"),
        },
        "block" => (
            "POST",
            format!("/block?id={}&days={}", id()?, value(args, "--days").unwrap_or("30")),
        ),
        "unblock" => ("POST", format!("/unblock?id={}", id()?)),
        _ => ("GET", String::from("/blocks")),
    };
    let (status, _, body) = raw(
        admin,
        format!("{method} {path} HTTP/1.1\r\nHost: admin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .with_context(|| format!("the admin port at {admin} (is the port-forward up?)"))?;
    print!("{}", String::from_utf8_lossy(&body));
    if status == 200 && body.is_empty() {
        println!("gateway {cmd}: none");
    }
    if status != 200 {
        println!("gateway {cmd}: {status}");
    }
    Ok(status == 200)
}

fn image(root: &Path, args: &[String]) -> Result<bool> {
    let tag = value(args, "--tag").unwrap_or("ngfxe-gateway:local").to_owned();
    let first: u16 = match value(args, "--port") {
        Some(p) => p.parse().context("--port: a port")?,
        None if has(args, "--no-test") => 0,
        None => bail!("gateway image: --port FIRST: the tests' four loopback ports (your own) are FIRST to FIRST + 3"),
    };
    let builder = value(args, "--builder").map(str::to_owned).or_else(|| {
        std::env::var(crate::util::env::DOCKER_BUILDER)
            .ok()
            .filter(|b| !b.is_empty())
    });
    if let Err(why) = crate::linux::engine::daemon() {
        bail!("gateway image: no Docker: {why}");
    }
    if let Some(b) = &builder {
        crate::linux::engine::builder(b).context("gateway image: the builder")?;
    }
    // the image's notices, given to the build as its context `notices` (the Dockerfile's stage of that name)
    let notices = notices_dir(root)?;
    // the build
    let t0 = Instant::now();
    let mut cmd = crate::linux::engine::engine();
    match &builder {
        Some(b) => cmd.args(["buildx", "build", "--builder", b, "--load"]),
        None => cmd.arg("build"),
    };
    cmd.args(["--platform", "linux/amd64", "-f", DOCKERFILE, "-t", &tag])
        .arg("--build-context")
        .arg(format!("notices={}", notices.display()))
        .arg(".")
        .current_dir(root);
    let out = cmd.output().context("cannot run docker build")?;
    if !out.status.success() {
        let text = crate::util::process::merged(&out);
        bail!(
            "gateway image: the build failed:\n{}",
            crate::util::process::tail(&text, 40)
        );
    }
    let facts = docker(&[
        "image",
        "inspect",
        "-f",
        "{{.Id}} {{.Size}} {{.Config.User}} {{.Os}}/{{.Architecture}}",
        &tag,
    ])?;
    let f: Vec<&str> = facts.split_whitespace().collect();
    let size: f64 = f.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    println!(
        "gateway image: built {tag} in {:.0} s: {} ({:.2} MiB uncompressed), user {}, {}",
        t0.elapsed().as_secs_f64(),
        f.first().copied().unwrap_or("?"),
        size / 1_048_576.0,
        f.get(2).copied().unwrap_or("?"),
        f.get(3).copied().unwrap_or("?")
    );
    if has(args, "--no-test") {
        return Ok(true);
    }
    let mut checks = Checks::new("gateway image");
    checks.check(
        "the image runs as nonroot, linux/amd64",
        f.get(2) == Some(&"nonroot:nonroot") && f.get(3) == Some(&"linux/amd64"),
    );
    checks.check(
        "the image carries its notices (/usr/share/doc/ngfxe-gateway/: the third-party notices, LICENSE, NOTICE)",
        image_notices(&tag, &notices)?,
    );
    let ports: Vec<u16> = (0..4).map(|k| first + k).collect();
    for p in &ports {
        if TcpListener::bind(("127.0.0.1", *p)).is_err() {
            bail!("gateway image: port {p} is in use: nothing run (another program's)");
        }
    }
    let names = [
        format!("ngfxe-gw-test-canned-{}", std::process::id()),
        format!("ngfxe-gw-test-net-{}", std::process::id()),
    ];
    let result = container_tests(root, &tag, &ports, &names, &mut checks);
    for n in &names {
        let _ = crate::linux::engine::engine().args(["rm", "-f", n]).output();
    }
    result?;
    checks.report()
}

/// The image's notices' folder (`<target>/gateway-notices/`, emptied first): the third-party notices of what its
/// program links (`crate::ship::notices`) and ngfxe's `LICENSE` and `NOTICE`, as `.txt` files.
fn notices_dir(root: &Path) -> Result<std::path::PathBuf> {
    let dir = crate::util::workspace::target_dir(root)?.join("gateway-notices");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let text = crate::ship::notices::GATEWAY.render(root)?;
    std::fs::write(dir.join(crate::ship::notices::FILE), text).context("cannot write the gateway's notices")?;
    for f in ["LICENSE", "NOTICE"] {
        std::fs::copy(root.join(f), dir.join(format!("{f}.txt"))).with_context(|| format!("cannot copy {f}"))?;
    }
    Ok(dir)
}

/// Whether the image `tag` holds the notices of `dir` byte for byte, read out of a container made and not started.
fn image_notices(tag: &str, dir: &Path) -> Result<bool> {
    let probe = format!("ngfxe-gw-test-notices-{}", std::process::id());
    docker(&["create", "--name", &probe, tag])?;
    let back = dir.join("from-image");
    let _ = std::fs::remove_dir_all(&back);
    std::fs::create_dir_all(&back).with_context(|| format!("cannot create {}", back.display()))?;
    let mut same = true;
    for f in [crate::ship::notices::FILE, "LICENSE.txt", "NOTICE.txt"] {
        let to = back.join(f);
        let copied = docker(&[
            "cp",
            &format!("{probe}:/usr/share/doc/ngfxe-gateway/{f}"),
            &to.to_string_lossy(),
        ]);
        same &= copied.is_ok() && std::fs::read(&to).ok() == std::fs::read(dir.join(f)).ok();
    }
    let _ = crate::linux::engine::engine().args(["rm", "-f", &probe]).output();
    Ok(same)
}

fn container_tests(root: &Path, tag: &str, ports: &[u16], names: &[String; 2], c: &mut Checks) -> Result<()> {
    // no shell, and a hosted gateway refuses to start without its gate
    let sh = crate::linux::engine::engine()
        .args(["run", "--rm", "--entrypoint", "/bin/sh", tag, "-c", "true"])
        .output()?;
    c.check("the image has no shell", !sh.status.success());
    let refused = crate::linux::engine::engine()
        .args([
            "run",
            "--rm",
            "-e",
            "NGFXE_GW_ENV=prod",
            "-e",
            "NGFXE_GW_ORIGIN=https://app.ngfxe.com",
            tag,
        ])
        .output()?;
    c.check(
        "a hosted gateway without its gate does not start (exit 2)",
        refused.status.code() == Some(2) && String::from_utf8_lossy(&refused.stderr).contains("NGFXE_GW_GATE"),
    );
    // the canned internet
    let canned = crate::linux::engine::out_dir(root, "gateway-image")?.join("canned");
    std::fs::create_dir_all(canned.join("wap.example"))?;
    std::fs::write(
        canned.join("wap.example").join("index.wml"),
        b"<?xml version=\"1.0\"?><wml><card><p>canned</p></card></wml>",
    )?;
    let mount = format!("{}:/canned:ro", canned.display());
    let common = |name: &str, api: u16, admin: u16| -> Vec<String> {
        [
            "run",
            "-d",
            "--name",
            name,
            "--read-only",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges:true",
            "-p",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .chain([
            format!("127.0.0.1:{api}:8080"),
            String::from("-p"),
            format!("127.0.0.1:{admin}:8081"),
            String::from("-e"),
            String::from("NGFXE_GW_ENV=local"),
            String::from("-e"),
            format!("NGFXE_GW_ORIGIN={ORIGIN}"),
        ])
        .collect()
    };
    let mut a = common(&names[0], ports[0], ports[1]);
    a.extend(["-e", "NGFXE_GW_INTERNET=canned:/canned", "-v", &mount, tag].map(str::to_owned));
    docker(&a.iter().map(String::as_str).collect::<Vec<_>>())?;
    let mut b = common(&names[1], ports[2], ports[3]);
    b.push(tag.to_owned());
    docker(&b.iter().map(String::as_str).collect::<Vec<_>>())?;
    let (api, admin) = (addr(ports[0]), addr(ports[1]));
    c.check(
        "/readyz answers ready",
        wait(Duration::from_secs(20), || {
            get(admin, "/readyz").is_ok_and(|g| g.0 == 200)
        }),
    );
    c.check(
        "Docker's health check (ngfxe-gateway health) is healthy",
        wait(Duration::from_secs(40), || {
            docker(&["inspect", "-f", "{{.State.Health.Status}}", &names[0]]).is_ok_and(|s| s == "healthy")
        }),
    );
    let status = get(api, "/api/internet/v1")?;
    let json: serde_json::Value = serde_json::from_slice(&status.2).unwrap_or_default();
    c.check(
        "GET: proxy, build local, gate off, wire [1]",
        status.0 == 200
            && json["proxy"] == true
            && json["build"] == "local"
            && json["gate"] == "off"
            && json["wire"] == serde_json::json!([1]),
    );
    let pre = |origin: &str| {
        raw(
            api,
            &format!(
                "OPTIONS /api/internet/v1 HTTP/1.1\r\nHost: gw\r\nOrigin: {origin}\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n"
            )
            .into_bytes(),
        )
    };
    let ok = pre(ORIGIN)?;
    c.check(
        "the preflight of its origin: 204, that origin, credentials",
        ok.0 == 204
            && header(&ok.1, "access-control-allow-origin") == Some(ORIGIN)
            && header(&ok.1, "access-control-allow-credentials") == Some("true"),
    );
    let evil = pre("https://evil.example")?;
    c.check(
        "another origin's preflight: 403, no CORS",
        evil.0 == 403 && header(&evil.1, "access-control-allow-origin").is_none(),
    );
    let page = fetch(api, "http://wap.example/")?;
    c.check(
        "a page from the canned internet",
        matches!(&page.outcome, NetOutcome::Page { status: 200, body, .. } if body.ends_with(b"</wml>")),
    );
    let logs = crate::linux::engine::engine().args(["logs", &names[0]]).output()?;
    let logs = crate::util::process::merged(&logs);
    c.check(
        "the log's line names the host alone",
        logs.lines()
            .any(|l| l.contains("env=local") && l.contains("method=GET host=wap.example outcome=200")),
    );
    // the network, under the hosted policy: nothing here leaves the host
    let net = addr(ports[2]);
    c.check(
        "the networked gateway is ready",
        wait(Duration::from_secs(20), || {
            get(addr(ports[3]), "/readyz").is_ok_and(|g| g.0 == 200)
        }),
    );
    let why = |url: &str| -> Option<NetFailure> {
        match fetch(net, url).ok()?.outcome {
            NetOutcome::Failed { why, .. } => Some(why),
            _ => None,
        }
    };
    c.check(
        "the metadata service's literal: Blocked",
        why("http://169.254.169.254/latest/meta-data/") == Some(NetFailure::Blocked),
    );
    c.check(
        "localhost (the binary's resolver, the guard): no such site",
        why("http://localhost:8080/") == Some(NetFailure::NoSuchName),
    );
    c.check(
        "ngfxe's own domain: Blocked",
        why("https://gw.ngfxe.com/api/internet/v1") == Some(NetFailure::Blocked),
    );
    over_tls(net, c);
    Ok(())
}

/// A failure that says the site was not reached, not that anything was wrong with what answered.
fn not_reached(why: NetFailure) -> bool {
    matches!(
        why,
        NetFailure::NoSuchName | NetFailure::Refused | NetFailure::Timeout | NetFailure::Off
    )
}

/// The gateway at `net` over real TLS: a public page on the image's own roots, then an expired
/// certificate refused. Nothing reached is a loud skip; a certificate refused on the public page is a failure.
fn over_tls(net: SocketAddr, c: &mut Checks) {
    const PAGE: &str = "a public page over TLS, on the image's roots";
    const EXPIRED: &str = "an expired certificate: Tls, never trusted";
    match fetch(net, "https://example.com/").map(|a| a.outcome) {
        Ok(NetOutcome::Page { status, body, .. }) => c.check(PAGE, status == 200 && !body.is_empty()),
        Ok(NetOutcome::Failed { why, detail }) if not_reached(why) => {
            c.skip(PAGE, &detail);
            c.skip(EXPIRED, "the internet is not reached from here");
            return;
        }
        other => {
            println!("gateway image: {PAGE}: {other:?}");
            c.check(PAGE, false);
        }
    }
    match fetch(net, "https://expired.badssl.com/").map(|a| a.outcome) {
        Ok(NetOutcome::Failed { why, detail }) if not_reached(why) => c.skip(EXPIRED, &detail),
        Ok(NetOutcome::Failed {
            why: NetFailure::Tls, ..
        }) => c.check(EXPIRED, true),
        other => {
            println!("gateway image: {EXPIRED}: {other:?}");
            c.check(EXPIRED, false);
        }
    }
}

fn get(to: SocketAddr, path: &str) -> Result<Got> {
    raw(
        to,
        format!("GET {path} HTTP/1.1\r\nHost: gw\r\nConnection: close\r\n\r\n").as_bytes(),
    )
}

/// A page asked of the gateway at `to`, as the web core asks it.
fn fetch(to: SocketAddr, url: &str) -> Result<NetAnswer> {
    fetch_from(to, ORIGIN, url)
}

/// `gateway probe-relay` (the deployment's trial asks it through a port-forward): the relay's
/// WebSocket opened at `--url` from the page of `--origin` (the subprotocol `ngfxe-relay.1`), a link to `--open`
/// asked and opened, one to `--blocked` asked and refused by the guard (`Blocked`), then the socket closed. A line says
/// what happened; the run fails on anything else.
fn probe_relay(args: &[String]) -> Result<bool> {
    let url = value(args, "--url").context(USAGE)?;
    let origin = value(args, "--origin").context(USAGE)?;
    let open: SocketAddr = value(args, "--open")
        .context(USAGE)?
        .parse()
        .context("--open: IP:PORT")?;
    let blocked: SocketAddr = value(args, "--blocked")
        .context(USAGE)?
        .parse()
        .context("--blocked: IP:PORT")?;
    let rest = url
        .strip_prefix("ws://")
        .context("--url: ws://HOST:PORT/PATH (plain, a port-forward's)")?;
    let (hostport, path) = rest.split_once('/').map_or((rest, "/"), |(h, p)| (h, p));
    let path = format!("/{}", path.trim_start_matches('/'));
    let mut s = TcpStream::connect(hostport).with_context(|| format!("cannot reach {hostport}"))?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: {hostport}\r\nOrigin: {origin}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: \
         ngfxe-relay.1\r\n\r\n"
    )?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b)? == 0 {
            bail!("the relay closed its opening");
        }
        head.push(b[0]);
    }
    if !head.starts_with(b"HTTP/1.1 101") {
        bail!(
            "the relay's opening: {}",
            String::from_utf8_lossy(&head).lines().next().unwrap_or_default()
        );
    }
    let v4 = |a: SocketAddr| -> Result<([u8; 4], u16)> {
        match a.ip() {
            std::net::IpAddr::V4(ip) => Ok((ip.octets(), a.port())),
            std::net::IpAddr::V6(_) => bail!("{a}: an IPv4 address (the relay's links are)"),
        }
    };
    let ask = |s: &mut TcpStream, a: &RelayAsk, mask: [u8; 4]| -> Result<()> {
        let body = ngfxe_emu_proto::encode_value(a).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        s.write_all(&ngfxe_ws::client_frame(ngfxe_ws::Opcode::Binary, &body, mask))?;
        Ok(())
    };
    let ((oa, op), (ba, bp)) = (v4(open)?, v4(blocked)?);
    ask(
        &mut s,
        &RelayAsk::Open {
            id: 1,
            addr: oa,
            port: op,
        },
        [7, 7, 7, 7],
    )?;
    ask(
        &mut s,
        &RelayAsk::Open {
            id: 2,
            addr: ba,
            port: bp,
        },
        [9, 9, 9, 9],
    )?;
    let read = |s: &mut TcpStream| -> Result<RelayAnswer> {
        let (op, body) = ngfxe_ws::read_frame(s, 1 << 20)?;
        if op != ngfxe_ws::Opcode::Binary {
            bail!("the relay closed the socket (opcode {:#x})", op.bits());
        }
        ngfxe_emu_proto::decode_value(&body).map_err(|e| anyhow::anyhow!("{e:?}"))
    };
    let mut answers = Vec::new();
    while answers.len() < 2 {
        let a = read(&mut s)?;
        // the far end's octets or its close are not an answer to the asks
        if matches!(a, RelayAnswer::Opened { .. } | RelayAnswer::Failed { .. }) {
            answers.push(a);
        }
    }
    ask(&mut s, &RelayAsk::Close { id: 1 }, [1, 2, 3, 4])?;
    let _ = s.write_all(&ngfxe_ws::client_frame(
        ngfxe_ws::Opcode::Close,
        &1000u16.to_be_bytes(),
        [0, 0, 0, 0],
    ));
    let opened = answers.contains(&RelayAnswer::Opened { id: 1 });
    let refused = answers.iter().any(|a| {
        matches!(
            a,
            RelayAnswer::Failed {
                id: 2,
                why: RelayFailure::Blocked,
                ..
            }
        )
    });
    if opened && refused {
        println!("gateway probe-relay: a link to {open} opened, one to {blocked} refused by the guard");
        Ok(true)
    } else {
        println!("gateway probe-relay: not as asked: {answers:?}");
        Ok(false)
    }
}
