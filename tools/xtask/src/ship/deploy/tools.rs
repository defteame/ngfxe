// SPDX-License-Identifier: MPL-2.0

//! **The deployment's tools, fetched by their SHA-256**: each a pinned download of `deploy/tools.toml` for this
//! platform, checked before it is unpacked, into `<target>/xtask-tools/deploy/<tool>-<version>/` — once; a second call
//! finds it there by the marker beside it (the download's digest). An archive's member is read in process (`.zip`'s
//! stored and deflated entries by `ngfxe-zip`, `.tar.gz`'s gzip member by `ngfxe-images` and its ustar here), so nothing
//! of the machine's own `tar` or `unzip` is asked. Nothing is fetched with a credential: these are public release files. `helm` runs with a registry
//! configuration of its own ([`helm_command`]), anonymous: nothing here pushes (ngfxe's workflows publish with
//! `deploy/publish/gateway.sh`, which runs no build tool of the repository's).

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use super::versions::Versions;

/// The folder the tools are kept in.
pub(crate) fn home(root: &Path) -> Result<PathBuf> {
    Ok(crate::util::workspace::target_dir(root)?
        .join("xtask-tools")
        .join("deploy"))
}

/// `name`'s program, fetched and checked on its first use.
pub(crate) fn tool(root: &Path, versions: &Versions, name: &str) -> Result<PathBuf> {
    let t = versions
        .tools
        .get(name)
        .with_context(|| format!("deploy/tools.toml names no tool `{name}`"))?;
    let asset = t.here()?;
    let dir = home(root)?.join(format!("{name}-{}", t.version));
    let file_name = match &asset.member {
        Some(m) => m.rsplit('/').next().unwrap_or(m).to_owned(),
        None => {
            if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_owned()
            }
        }
    };
    let exe = dir.join(&file_name);
    let marker = dir.join(".sha256");
    if exe.is_file() && std::fs::read_to_string(&marker).is_ok_and(|m| m.trim() == asset.sha256) {
        return Ok(exe);
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let bytes = download(&asset.url, &dir.join(".download"))?;
    let got = ngfxe_digest::sha256_hex(&bytes).to_string();
    if got != asset.sha256 {
        bail!(
            "{name} {}: {} has SHA-256 {got}, not the pinned {} -- nothing unpacked",
            t.version,
            asset.url,
            asset.sha256
        );
    }
    let body = match &asset.member {
        None => bytes,
        Some(member) if asset.url.ends_with(".zip") => zip_member(&bytes, member)?,
        Some(member) => tar_member(&gunzip(&bytes)?, member)?,
    };
    std::fs::write(&exe, &body).with_context(|| format!("cannot write {}", exe.display()))?;
    executable(&exe)?;
    std::fs::write(&marker, &asset.sha256)?;
    let _ = std::fs::remove_file(dir.join(".download"));
    println!("deploy: {name} {} fetched and checked ({})", t.version, exe.display());
    Ok(exe)
}

/// `helm` with its caches and settings in the tools' folder, never the user's, and its registry configuration
/// [`crate::linux::engine::ANONYMOUS`] (no login, no credential store looked for).
pub(crate) fn helm_command(root: &Path, helm: &Path) -> Result<Command> {
    let base = home(root)?.join("helm-home");
    let registry = base.join("registry");
    std::fs::create_dir_all(&registry)?;
    let config = registry.join("config.json");
    std::fs::write(&config, crate::linux::engine::ANONYMOUS)?;
    let mut c = crate::util::process::clean(helm);
    c.env("HELM_CACHE_HOME", base.join("cache"))
        .env("HELM_CONFIG_HOME", base.join("config"))
        .env("HELM_DATA_HOME", base.join("data"))
        .env("HELM_REGISTRY_CONFIG", &config)
        .env("DOCKER_CONFIG", crate::linux::engine::anonymous_config());
    Ok(c)
}

/// A public file's bytes (curl: Windows ships it, as Linux does), through `part`.
fn download(url: &str, part: &Path) -> Result<Vec<u8>> {
    let out = crate::util::process::clean("curl")
        .args(["-fsSL", "--retry", "3", "--proto", "=https", "-o"])
        .arg(part)
        .arg(url)
        .output()
        .context("cannot run curl")?;
    if !out.status.success() {
        bail!("cannot download {url}: {}", crate::util::process::merged(&out));
    }
    std::fs::read(part).with_context(|| format!("cannot read {}", part.display()))
}

#[cfg(unix)]
fn executable(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(not(unix))]
fn executable(_: &Path) -> Result<()> {
    Ok(())
}

/// A member's name as the archive has it.
fn as_is(raw: &str) -> Option<String> {
    Some(raw.to_owned())
}

/// How a tool's release zip is read: its SHA-256 already checked, so no bound but the format's; its names as they are;
/// the archive taken as a release's zip is made.
const ZIP: ngfxe_zip::Rules = ngfxe_zip::Rules {
    limits: ngfxe_zip::Limits::total(u64::MAX),
    names: ngfxe_zip::Names::Lossy(as_is),
    form: ngfxe_zip::Form::Loose,
};

/// A `.zip`'s member, by its name: stored or deflated, its CRC-32 checked (`ngfxe-zip`).
pub(crate) fn zip_member(zip: &[u8], name: &str) -> Result<Vec<u8>> {
    let z = ngfxe_zip::Zip::read(zip, &ZIP)?;
    let entry = z.entry(name).with_context(|| format!("no `{name}` in the zip"))?;
    Ok(z.read_entry(entry)?)
}

/// A `.zip`'s files, each by its name, in order.
pub(crate) fn zip_files(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let z = ngfxe_zip::Zip::read(zip, &ZIP)?;
    let files = z.entries().iter().filter(|e| !e.is_dir());
    files.map(|e| Ok((e.name.clone(), z.read_entry(e)?))).collect()
}

/// The most a `.tar.gz` here may inflate to: a tool's release archive or the chart's package, each far below it.
const GUNZIP_LIMIT: u64 = 1 << 30;

/// A `.tar.gz`'s tar: its one gzip member, read by `ngfxe-images` (the header's optional fields skipped, at most
/// [`GUNZIP_LIMIT`] bytes, the trailer's CRC-32 and length checked; a second member or bytes after it refused).
pub(crate) fn gunzip(gz: &[u8]) -> Result<Vec<u8>> {
    ngfxe_images::gzip::gunzip(gz, GUNZIP_LIMIT).map_err(|e| anyhow::anyhow!("gzip: {e}"))
}

/// A tar's regular files, each by its name (ustar: the prefix and the name joined; `./` dropped), in order.
pub(crate) fn tar_files(tar: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 512 <= tar.len() {
        let h = &tar[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let field = |from: usize, len: usize| {
            let f = &h[from..from + len];
            String::from_utf8_lossy(&f[..f.iter().position(|&b| b == 0).unwrap_or(len)]).into_owned()
        };
        let size = usize::from_str_radix(field(124, 12).trim(), 8).context("a tar member's size")?;
        let prefix = field(345, 155);
        let full = if prefix.is_empty() {
            field(0, 100)
        } else {
            format!("{prefix}/{}", field(0, 100))
        };
        let data = at + 512;
        if matches!(h[156], b'0' | 0) {
            let body = tar.get(data..data + size).context("a truncated tar member")?;
            out.push((full.trim_start_matches("./").to_owned(), body.to_vec()));
        }
        at = data + size.div_ceil(512) * 512;
    }
    Ok(out)
}

/// A tar's regular file, by its name (ustar: the prefix and the name joined; `./` dropped): the first of [`tar_files`]'s.
pub(crate) fn tar_member(tar: &[u8], name: &str) -> Result<Vec<u8>> {
    tar_files(tar)?
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, body)| body)
        .with_context(|| format!("no `{name}` in the tar"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zip_and_a_tar_give_their_members() {
        // a zip of one deflated member beside a folder, as a release's is
        let body = b"hello, tools; ".repeat(20);
        let deflated = ngfxe_zip::Options {
            method: ngfxe_zip::Method::DeflateIfSmaller,
            utf8: true,
        };
        let mut z = ngfxe_zip::write(
            &[("dir/", b""), ("dir/tool.exe", &body)],
            deflated,
            ngfxe_zip::DosTime::EARLIEST,
        )
        .unwrap();
        assert_eq!(zip_member(&z, "dir/tool.exe").unwrap(), body);
        assert!(
            zip_member(&z, "other")
                .unwrap_err()
                .to_string()
                .contains("no `other` in the zip")
        );
        // a byte of its data changed: refused
        let at = z.windows(8).position(|w| w == b"tool.exe").unwrap() + 8;
        z[at] ^= 1;
        assert!(zip_member(&z, "dir/tool.exe").is_err());
        // a tar of one member, gzipped
        let mut t = vec![0u8; 512];
        t[..9].copy_from_slice(b"bin/tool2");
        t[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        t[257..262].copy_from_slice(b"ustar");
        t.extend_from_slice(&body);
        t.resize(512 + 512 + 1024, 0);
        let gz = ngfxe_images::gzip::gzip(&t);
        assert_eq!(tar_member(&gunzip(&gz).unwrap(), "bin/tool2").unwrap(), body);
    }

    #[test]
    fn a_gzip_of_two_members_is_refused() {
        let one = ngfxe_images::gzip::gzip(b"one");
        assert_eq!(gunzip(&one).unwrap(), b"one");
        let mut two = one;
        two.extend_from_slice(&ngfxe_images::gzip::gzip(b"two"));
        assert!(gunzip(&two).is_err(), "a second member: refused, never the first alone");
    }
}
