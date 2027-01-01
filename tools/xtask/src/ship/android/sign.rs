// SPDX-License-Identifier: MPL-2.0

//! **The release's signature** on the app's file: `android sign FILE OUT`, in the release workflow's job that does
//! nothing else. The key comes in the environment ([`KEY`], [`PASSWORD`]: the workflow's secrets, never a flag, never
//! printed). It lies in a file of this user's alone while Google's `apksigner` reads it, and goes with it, also where the
//! signing fails. The password goes to `apksigner` in the environment.
//!
//! Android installs a newer version over an older one only where the same key signed both. So the file is held to the
//! project's certificate ([`super::signed`]) before it is named OUT: a file signed with another key is no file.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ngfxe_bytes::base64::unbase64;

use super::build::{MIN, java};
use super::setup::unpacked;
use crate::util::env::{ANDROID_KEY as KEY, ANDROID_KEY_PASSWORD as PASSWORD};
use crate::util::process::{clean, merged};

/// The key's file, there for as long as this lives.
struct KeyFile(PathBuf);

impl KeyFile {
    /// `bytes` in a new folder's file below `dir`, which this user alone reads.
    fn new(dir: &Path, bytes: &[u8]) -> Result<KeyFile> {
        let at = dir.join(format!("android-key-{}", std::process::id()));
        std::fs::create_dir(&at).with_context(|| format!("android sign: cannot make {}", at.display()))?;
        let key = KeyFile(at.join("key.p12"));
        let mut how = std::fs::OpenOptions::new();
        how.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o700))?;
            how.mode(0o600);
        }
        how.open(&key.0)
            .and_then(|mut f| f.write_all(bytes))
            .context("android sign: cannot write the key's file")?;
        Ok(key)
    }
}

impl Drop for KeyFile {
    fn drop(&mut self) {
        if let Some(at) = self.0.parent() {
            let _ = std::fs::remove_dir_all(at);
        }
    }
}

/// The key's bytes and its password out of what stands in the environment.
///
/// # Errors
/// One of them is missing or empty, or the key is no base64: what it says names neither's value.
fn key(key: Option<String>, password: Option<String>) -> Result<(Vec<u8>, String)> {
    let there = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
    let (Some(key), Some(password)) = (there(key), there(password)) else {
        bail!(
            "android sign: {KEY} and {PASSWORD} are not both set. They hold the Android app's signing key and its \
             password, and the release workflow has them from its environment `android` (docs/guide/releasing.md, \
             Before tagging)"
        );
    };
    let bytes = unbase64(key.trim())
        .filter(|b| !b.is_empty())
        .with_context(|| format!("android sign: {KEY} is not a file in base64"))?;
    Ok((bytes, password))
}

/// `cargo xtask android sign FILE OUT`.
///
/// # Errors
/// No key, a signature `apksigner` does not make or verify, or one that is not the project's.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let [file, out] = rest else {
        bail!("android sign: which file, and where the signed one goes");
    };
    let (file, out) = (Path::new(file), Path::new(out));
    let var = |name: &str| std::env::var(name).ok();
    let (bytes, password) = key(var(KEY), var(PASSWORD))?;
    let (tools, java) = (unpacked(root, "build-tools")?, java(root)?);
    let apksigner = || {
        let mut c = clean(java.join("java"));
        c.env_remove(KEY).env_remove(PASSWORD);
        c.arg("-cp")
            .arg(tools.join("lib/apksigner.jar"))
            .arg("com.android.apksigner.ApkSignerTool");
        c
    };
    let mut half = out.as_os_str().to_owned();
    half.push(".part");
    let half = PathBuf::from(half);
    let min = MIN.to_string();
    {
        let key = KeyFile::new(&std::env::temp_dir(), &bytes)?;
        let mut c = apksigner();
        c.env(PASSWORD, &password)
            .args(["sign", "--ks-type", "PKCS12", "--ks"])
            .arg(&key.0)
            .args(["--ks-pass", &format!("env:{PASSWORD}")])
            .args(["--min-sdk-version", &min, "--alignment-preserved", "true"])
            .args(["--v1-signing-enabled", "false", "--v4-signing-enabled", "false"])
            .arg("--out")
            .arg(&half)
            .arg(file);
        let made = c.output().context("android sign: cannot start the pinned Java")?;
        if !made.status.success() {
            bail!("android sign: apksigner did not sign it:\n{}", merged(&made));
        }
    }
    let verified = apksigner()
        .args(["verify", "--min-sdk-version", &min])
        .arg(&half)
        .output()?;
    if !verified.status.success() {
        bail!("android sign: apksigner does not verify it:\n{}", merged(&verified));
    }
    let signed = std::fs::read(&half).with_context(|| format!("cannot read {}", half.display()))?;
    let wrong = super::signed::findings(root, &signed)?;
    if !wrong.is_empty() {
        std::fs::remove_file(&half)?;
        bail!("android sign: {}", wrong.join("; "));
    }
    std::fs::rename(&half, out).with_context(|| format!("cannot name {}", out.display()))?;
    println!(
        "android sign: {} ({} B, SHA-256 {}), with {}'s key",
        out.display(),
        signed.len(),
        ngfxe_digest::sha256_hex(&signed),
        super::signed::CERTIFICATE
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_is_said_in_words_and_no_value_is() {
        let of = |k: Option<&str>, p: Option<&str>| key(k.map(str::to_owned), p.map(str::to_owned));
        for (k, p) in [
            (None, None),
            (Some("AAEC"), None),
            (None, Some("word")),
            (Some(""), Some("")),
            (Some("AAEC"), Some(" ")),
        ] {
            let why = format!("{:#}", of(k, p).unwrap_err());
            assert!(why.contains(KEY) && why.contains(PASSWORD), "{why}");
            assert!(
                why.contains("the environment `android`") || why.contains("environment `android`"),
                "{why}"
            );
            assert!(!why.contains("AAEC") && !why.contains("word "), "{why}");
        }
        let why = format!("{:#}", of(Some("?not base64?"), Some("word")).unwrap_err());
        assert!(
            why.contains("is not a file in base64") && !why.contains("?not"),
            "{why}"
        );
        assert_eq!(
            of(Some("AAEC\n"), Some("word")).unwrap(),
            (vec![0, 1, 2], "word".to_owned())
        );
    }

    #[test]
    fn the_keys_file_is_its_users_alone_and_goes_with_it() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("android-key").unwrap();
        let at = {
            let key = KeyFile::new(scratch.path(), b"key").unwrap();
            assert_eq!(std::fs::read(&key.0).unwrap(), b"key");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
                assert_eq!((mode(&key.0), mode(key.0.parent().unwrap())), (0o600, 0o700));
            }
            key.0.clone()
        };
        assert!(!at.exists() && !at.parent().unwrap().exists());
    }
}
