// SPDX-License-Identifier: MPL-2.0

//! `images s3-trial --port FIRST`: the pre-built dies' object store tried against a local S3 stand-in — versitygw,
//! pinned here by digest ([`STAND_IN`]), started on `127.0.0.1:FIRST` (the caller's own port: no default, two runs
//! never share one; a port in use runs nothing) with a key made for the run and handed over in the environment (never
//! on a command line, never written down), its data in memory (`tmpfs`). Then, against it: `ngfxe-images-publish`'s
//! trial `objects` (a die content-addressed, the squatted key, the index entry, read back cross-origin, a build
//! server's links) and `ngfxe-cli`'s `publish_s3` (`factory publish --s3`, `--upload`, `--from`, `presign`), built with
//! the WD2 family, whose images bring a translator's profile, and with the UPP-OMAP1 family, whose images have a
//! DiskOnChip beside the die. `publish_s3` takes a real image of each kind the whole way where `NGFXE_CACHE` holds one,
//! and says so where it doesn't. The container is this command's own (named with its
//! process id), removed whatever happened.

use std::hash::{BuildHasher, Hasher};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::util::args::value;

const USAGE: &str = "usage: cargo xtask images s3-trial --port FIRST | images seed|due|links|catalogue …";

/// The tests run against the stand-in: `(package, test target, what else cargo is told)`.
const TRIALS: [(&str, &str, &[&str]); 2] = [
    ("ngfxe-images-publish", "objects", &[]),
    ("ngfxe-cli", "publish_s3", &["--features", "wd2,upp-omap1"]),
];

/// The stand-in's port inside its container.
const INNER: &str = "7070"; // not-a-model-name: a port

/// How long the stand-in has to answer.
const READY: Duration = Duration::from_secs(30);

/// `cargo xtask images …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    if let Some(done) = crate::ship::images_hosted::run(root, args) {
        return done;
    }
    match args.split_first() {
        Some((c, rest)) if c == "s3-trial" => s3_trial(root, rest),
        _ => bail!("{USAGE}"),
    }
}

/// The S3 stand-in's image, by tag and digest (versitygw, Apache-2.0; MinIO's own images are no longer published):
/// `images s3-trial`'s object store (the pin lives here, with its one user).
pub(crate) const STAND_IN: &str =
    "versity/versitygw:v1.8.0@sha256:30292fc2eeacc67a36993b01f7a7a5e3361a19cced0e80c1d71cfa2a4b0a2499";

/// A key for one run: hexadecimal of a SHA-256 over the clock, the process and the standard library's random state.
fn run_key(what: &str, n: usize) -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write(what.as_bytes());
    let seed = format!(
        "{what}:{}:{}:{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
        h.finish()
    );
    let hex = ngfxe_digest::Hex(&ngfxe_digest::sha256(seed.as_bytes())).to_string();
    hex.chars().take(n).collect()
}

fn s3_trial(root: &Path, args: &[String]) -> Result<bool> {
    let port: u16 = match value(args, "--port") {
        Some(p) => p.parse().context("--port: a port")?,
        None => bail!("images s3-trial: --port FIRST: the stand-in's loopback port (your own)"),
    };
    if TcpListener::bind(("127.0.0.1", port)).is_err() {
        bail!("images s3-trial: port {port} is in use: nothing run (another program's)");
    }
    if let Err(why) = crate::linux::engine::daemon() {
        bail!("images s3-trial: no Docker: {why}");
    }
    let image = STAND_IN;
    let name = format!("ngfxe-s3-trial-{}", std::process::id());
    let (key, secret) = (format!("trial{}", run_key("key", 12)), run_key("secret", 40));
    let out = crate::linux::engine::engine()
        .args(["run", "-d", "--rm", "--name", &name, "-p"])
        .arg(format!("127.0.0.1:{port}:{INNER}"))
        .args(["--tmpfs", "/data", "--tmpfs", "/meta"])
        .args(["-e", "ROOT_ACCESS_KEY", "-e", "ROOT_SECRET_KEY"])
        .env("ROOT_ACCESS_KEY", &key)
        .env("ROOT_SECRET_KEY", &secret)
        .arg(image)
        .args(["--port", &format!(":{INNER}"), "posix", "--sidecar", "/meta", "/data"])
        .output()
        .context("cannot run docker")?;
    if !out.status.success() {
        bail!(
            "images s3-trial: the stand-in did not start: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let result = trials(root, port, &key, &secret);
    let _ = crate::linux::engine::engine().args(["rm", "-f", &name]).output();
    result
}

/// The trials against the stand-in on `port`, once it answers.
fn trials(root: &Path, port: u16, key: &str, secret: &str) -> Result<bool> {
    let t0 = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if t0.elapsed() > READY {
            bail!(
                "images s3-trial: the stand-in did not answer on port {port} within {} s",
                READY.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("images s3-trial: the stand-in answers on 127.0.0.1:{port}");
    let mut ok = true;
    for (package, test, more) in TRIALS {
        let status = crate::util::process::cargo()
            .args(["test", "--locked", "-p", package, "--test", test])
            .args(more)
            .env("NGFXE_S3_TRIAL", format!("http://127.0.0.1:{port}"))
            .env("NGFXE_S3_TRIAL_KEY", key)
            .env("NGFXE_S3_TRIAL_SECRET", secret)
            .current_dir(root)
            .status()
            .context("cannot run cargo test")?;
        println!(
            "images s3-trial: {} {package} --test {test}",
            if status.success() { "ok  " } else { "FAIL" }
        );
        ok &= status.success();
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_is_pinned_by_digest() {
        let digest = STAND_IN.split_once("@sha256:").map(|(_, d)| d).unwrap_or_default();
        assert_eq!(digest.len(), 64, "{STAND_IN}");
        assert!(digest.bytes().all(|c| c.is_ascii_hexdigit()), "{STAND_IN}");
    }

    #[test]
    fn a_run_key_is_new_each_time() {
        let (a, b) = (run_key("secret", 40), run_key("secret", 40));
        assert_eq!(a.len(), 40);
        assert_ne!(a, b);
    }
}
