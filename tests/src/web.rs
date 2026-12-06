// SPDX-License-Identifier: MPL-2.0

//! The host as the web and desktop trials find it: Node, Chrome, Firefox, WebView2, the tier's programs, the web build,
//! and the build served on a free loopback port, each a loud skip when absent (`crate::skip`).
//!
//! The build is served as a person serves it, by the root's `npm run preview` (`preview.config.mjs`: Vite's preview
//! server with the build's `_headers` applied folder by folder), in a process that ends with the trial ([`preview`]).
//! A build another tree made is refused ([`dist_or_skip`]); a build of this tree that lacks a part a trial takes is a
//! failure, not a skip ([`has_or_fail`]).

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ngfxe_testkit::corpus::repo_root;

use crate::skip::skip;

/// Node: `NGFXE_NODE`, else `node` on `PATH`.
fn node() -> String {
    ngfxe_host::roots::process_env("NGFXE_NODE").map_or_else(|| "node".to_owned(), |v| v.to_string_lossy().into_owned())
}

/// Node (`NGFXE_NODE`, else `node` on `PATH`), when it answers `--version`; else a loud skip of `test`.
#[must_use]
pub fn node_or_skip(test: &str) -> Option<String> {
    let node = node();
    match Command::new(&node).arg("--version").output() {
        Ok(o) if o.status.success() => Some(node),
        _ => {
            skip(test, &format!("no Node ({node}; NGFXE_NODE names another)"));
            None
        }
    }
}

/// The browser `which` (`chrome`, `firefox`) the drivers would start, found as they find it
/// (`tools/browser/find.mjs`); `None` where there is none, or no Node to ask.
fn browser(which: &str) -> Option<String> {
    let out = Command::new(node())
        .arg(repo_root().join("tools/browser/find.mjs"))
        .arg(which)
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !path.is_empty()).then_some(path)
}

/// Whether a Chrome the drivers can start is here (as `tools/browser/find.mjs` finds it: `NGFXE_CHROME`, Puppeteer's
/// cache, an installed one); else a loud skip of `test`.
#[must_use]
pub fn chrome_or_skip(test: &str) -> bool {
    let ok = browser("chrome").is_some();
    if !ok {
        skip(test, "no Chrome (NGFXE_CHROME names one)");
    }
    ok
}

/// Whether a Firefox the drivers can start is here, found as for [`chrome_or_skip`] (`NGFXE_FIREFOX` names one); else
/// a loud skip of `test`.
#[must_use]
pub fn firefox_or_skip(test: &str) -> bool {
    let ok = browser("firefox").is_some();
    if !ok {
        skip(test, "no Firefox (NGFXE_FIREFOX names one)");
    }
    ok
}

/// The WebView2 runtime's version, as Windows registers it; else a loud skip of `test` (and off Windows).
#[must_use]
pub fn webview2_or_skip(test: &str) -> Option<String> {
    if !cfg!(windows) {
        skip(test, "the desktop tier drives WebView2: Windows only");
        return None;
    }
    const CLIENT: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    for key in [
        format!(r"HKLM\SOFTWARE\WOW6432Node\{CLIENT}"),
        format!(r"HKLM\SOFTWARE\{CLIENT}"),
        format!(r"HKCU\Software\{CLIENT}"),
    ] {
        if let Ok(o) = Command::new("reg").args(["query", &key, "/v", "pv"]).output()
            && o.status.success()
        {
            let text = String::from_utf8_lossy(&o.stdout);
            if let Some(v) = text
                .split_whitespace()
                .last()
                .filter(|v| v.contains('.') && !v.starts_with("0.0"))
            {
                return Some(v.to_owned());
            }
        }
    }
    skip(test, "no WebView2 runtime registered (Windows 10 and 11 carry it)");
    None
}

/// The program the variable `var` names (`NGFXE_DESKTOP_EXE`, `NGFXE_STUDIO_EXE`), built with the tier's host; else a
/// loud skip of `test` naming it as `what`.
#[must_use]
pub fn exe_or_skip(test: &str, var: &str, what: &str) -> Option<PathBuf> {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(p) if p.is_file() => Some(p),
        Some(p) => {
            skip(test, &format!("no {what} at {} ({var})", p.display()));
            None
        }
        None => {
            skip(
                test,
                &format!(
                    "no {what} ({var}: `cargo xtask validate --tier default` builds it with the feature test-host)"
                ),
            );
            None
        }
    }
}

/// The web build (`NGFXE_WEB_DIST`, else `target/web`) when it holds all of `needs`; else, where there is no build (no
/// stamp) or no Node to make its pages, a loud skip of `test` naming it as `what`.
///
/// # Panics
///
/// When the build's stamp (`ngfxe_testkit::web_stamp`) does not match the working tree, uncommitted edits included
/// (the message gives the command that rebuilds it), and when a build of this tree lacks one of `needs` where Node is
/// ([`has_or_fail`]).
#[must_use]
pub fn dist_or_skip(test: &str, needs: &[&str], what: &str) -> Option<PathBuf> {
    let d = std::env::var_os("NGFXE_WEB_DIST").map_or_else(|| repo_root().join("target/web"), PathBuf::from);
    let all = needs.iter().all(|n| d.join(n).is_file());
    // no build, or one made without Node (the modules alone): an input this host lacks
    if !all && (!d.join(ngfxe_testkit::web_stamp::FILE).is_file() || !have_node()) {
        skip(
            test,
            &format!(
                "no {what} in {} (`cargo xtask web --out DIR` builds it into DIR, where Node is)",
                d.display()
            ),
        );
        return None;
    }
    if let Err(why) = ngfxe_testkit::web_stamp::check(&d, &repo_root()) {
        panic!("{test}: {why}");
    }
    has_or_fail(test, &d, needs, what);
    Some(d)
}

/// Asserts that `dist`, a web build of this tree, holds all of `parts` (`test` takes them as `what`).
///
/// # Panics
///
/// When one is missing: `cargo xtask web` makes every part a trial takes, so a missing part is the build's fault, not
/// an input this host lacks.
pub fn has_or_fail(test: &str, dist: &Path, parts: &[&str], what: &str) {
    let missing: Vec<&str> = parts.iter().copied().filter(|p| !dist.join(p).is_file()).collect();
    assert!(
        missing.is_empty(),
        "{test}: the web build at {} was made from this tree, yet lacks {} (of the {what}): `cargo xtask web` no \
         longer makes it -- the build's fault, not an input this host lacks",
        dist.display(),
        missing.join(", ")
    );
}

/// Whether Node answers, silently: `cargo xtask web` builds the pages only where it does.
fn have_node() -> bool {
    Command::new(node())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A free loopback port (bound and released).
#[must_use]
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("a loopback port")
}

/// A game built in code whose canvas is one colour (`ngfxe_content::fixture::jar`, category Game, so the apps put it in
/// Games), written to `dir/<name>.jar`; returns its path.
///
/// # Panics
///
/// When the file cannot be written.
#[must_use]
pub fn game_jar(dir: &Path, name: &str, rgb: i32) -> PathBuf {
    let jar = dir.join(format!("{name}.jar"));
    std::fs::write(
        &jar,
        ngfxe_content::fixture::jar(name, rgb, "Nokia-MIDlet-Category: Game\r\n"),
    )
    .expect("the JAR written");
    jar
}

/// Whether something answers HTTP at `port` (any status).
fn answers(port: u16) -> bool {
    use std::io::{Read as _, Write as _};
    let Ok(mut s) = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1))
    else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = [0u8; 12];
    s.write_all(b"HEAD / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_ok()
        && s.read_exact(&mut head).is_ok()
        && head.starts_with(b"HTTP/1.1")
}

/// [`preview`] on `port`, once it answers; `false` when it did not start.
#[allow(
    clippy::zombie_processes,
    reason = "the server runs for the trial's life and stops when its process has gone (NGFXE_PREVIEW_PARENT)"
)]
fn preview_on(port: u16, dist: &Path, overlay: Option<&Path>, images: Option<&Path>) -> bool {
    let mut c = Command::new(node());
    c.arg(repo_root().join("node_modules/vite/bin/vite.js"))
        .args(["preview", "--config"])
        .arg(repo_root().join("preview.config.mjs"))
        .current_dir(repo_root())
        .env("NGFXE_WEB_DIST", dist)
        .env("NGFXE_PREVIEW_PORT", port.to_string())
        // the server stops when this trial's process has gone
        .env("NGFXE_PREVIEW_PARENT", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match overlay {
        Some(o) => c.env("NGFXE_SITE_OVERLAY", o),
        None => c.env("NGFXE_SITE_OVERLAY", "none"),
    };
    if let Some(i) = images {
        c.env("NGFXE_IMAGES_DIR", i);
    }
    let mut child = c.spawn().expect("node starts vite preview");
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        if answers(port) {
            return true;
        }
        if child.try_wait().is_ok_and(|s| s.is_some()) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    false
}

/// `dist` served by `npm run preview` on a free loopback port, with `overlay` laid over it (`None`: without the local
/// `env.json`) and `images` at `/images/`: its origin (`http://127.0.0.1:N`).
///
/// # Panics
///
/// When the server does not start (no Node, no `npm ci` of the workspace).
#[must_use]
pub fn preview(dist: &Path, overlay: Option<&Path>, images: Option<&Path>) -> String {
    for _ in 0..3 {
        let port = free_port();
        if preview_on(port, dist, overlay, images) {
            return format!("http://127.0.0.1:{port}");
        }
    }
    panic!(
        "`npm run preview` did not start over {} (Node, and the workspace's packages: `npm ci` at the root)",
        dist.display()
    );
}

/// [`preview`] of `dist` alone: its URL (`http://127.0.0.1:N/`).
#[must_use]
pub fn serve(dist: &Path) -> String {
    format!("{}/", preview(dist, None, None))
}

/// The app's build on a free loopback port, with `env`'s `env.json` and a policy allowing its origins in `connect-src`
/// (`ngfxe_site_policy::headers_file`) laid over the build's. `env` gets the page's origin, so it can name a relay for
/// it. Returns the page's URL (`…/app/`).
///
/// # Panics
///
/// When the files cannot be written or the server does not start.
#[must_use]
pub fn serve_with_env(dist: &Path, env: impl FnOnce(&str) -> (String, Vec<String>)) -> String {
    // one port: `env` names a relay for that origin, which cannot be told another
    let port = free_port();
    let origin = format!("http://127.0.0.1:{port}");
    let (text, connect) = env(&origin);
    // kept: the server reads it until this trial's process has gone
    let overlay = ngfxe_testkit::scratch::fresh_dir(&format!("site-{port}")).expect("the overlay's folder");
    let app = overlay.join("app");
    std::fs::create_dir_all(&app).expect("the overlay");
    std::fs::write(app.join("env.json"), text).expect("the environment file");
    std::fs::write(app.join("_headers"), ngfxe_site_policy::headers_file(&connect)).expect("the policy");
    assert!(
        preview_on(port, dist, Some(&overlay), None),
        "`npm run preview` did not start on {port} over {}",
        dist.display()
    );
    format!("{origin}/app/")
}

/// A local relay (`ngfxe-gateway` at `NGFXE_GATEWAY_EXE`, which the web tier builds) for pages of one origin, over the
/// scenarios' canned internet (no network). Killed when dropped.
pub struct LocalRelay {
    child: std::process::Child,
    /// The API's origin (`http://127.0.0.1:N`).
    pub origin: String,
    lines: Arc<std::sync::Mutex<Vec<String>>>,
}

impl LocalRelay {
    /// The relay for `origin`, gated by a code's SHA-256 `gate` if given; `None`, with a loud skip of `test`, without
    /// its program.
    ///
    /// # Panics
    ///
    /// When the program does not start or never says where it listens.
    #[must_use]
    pub fn start(test: &str, origin: &str, gate: Option<&str>, cookie: &str) -> Option<LocalRelay> {
        LocalRelay::start_with(test, origin, gate, cookie, &[])
    }

    /// [`LocalRelay::start`] with more variables (`NGFXE_GW_RELAY=on`: the relay of a phone's own connections, the
    /// canned relay's echo).
    ///
    /// # Panics
    ///
    /// When the program does not start or never says where it listens.
    #[must_use]
    pub fn start_with(
        test: &str,
        origin: &str,
        gate: Option<&str>,
        cookie: &str,
        vars: &[(&str, &str)],
    ) -> Option<LocalRelay> {
        use std::io::BufRead as _;
        let exe = exe_or_skip(test, "NGFXE_GATEWAY_EXE", "relay (ngfxe-gateway)")?;
        let canned = repo_root().join("tests/scenarios/internet");
        let mut cmd = Command::new(exe);
        cmd.env("NGFXE_GW_ENV", "local")
            .env("NGFXE_GW_ORIGIN", origin)
            .env("NGFXE_GW_LISTEN", "127.0.0.1:0")
            .env("NGFXE_GW_ADMIN", "127.0.0.1:0")
            .env("NGFXE_GW_METRICS_PORT", "0")
            .env("NGFXE_GW_COOKIE", cookie)
            .env("NGFXE_GW_INTERNET", format!("canned:{}", canned.display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(g) = gate {
            cmd.env("NGFXE_GW_GATE", g);
        }
        for (k, v) in vars {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("the relay starts");
        let err = child.stderr.take().expect("its stderr");
        let mut first = String::new();
        std::io::BufReader::new(err)
            .read_line(&mut first)
            .expect("its start line");
        // `… /api/internet/v1 on 127.0.0.1:N, health on …`
        let at = first
            .split(" on ")
            .nth(1)
            .and_then(|r| r.split(',').next())
            .unwrap_or_else(|| panic!("the relay's start line: {first}"))
            .trim()
            .to_owned();
        let lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let out = child.stdout.take().expect("its stdout");
        let l2 = Arc::clone(&lines);
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                l2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(l);
            }
        });
        Some(LocalRelay {
            child,
            origin: format!("http://{at}"),
            lines,
        })
    }

    /// The log's lines so far (one a request: the host, never the path).
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Drop for LocalRelay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
