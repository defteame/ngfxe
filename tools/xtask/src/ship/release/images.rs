// SPDX-License-Identifier: MPL-2.0

//! `release images --zip FILE | --version V`: **ngfxe's public registry through a release's own programs.** The
//! emulator's portable zip, FILE as `cargo xtask desktop --bundle` made it or the one the release `vV` attaches, is
//! unpacked into a scratch folder. Its `ngfxe.exe` and its desktop app must each list every flash image the registry
//! has, and no other, and download each one. Run by hand before a tag and again on what the release attaches
//! (`docs/guide/releasing.md`): it downloads every image twice from the public address, so it is no step of the gate.
//!
//! - What the registry has is read here with curl, not with ngfxe's own client: the index, then each part that may hold
//!   flash images, held to the size and the SHA-256 the index gives. A fault of the client's shows as an image missing.
//! - The programs are asked as a person's: no `NGFXE_` variable reaches them, the command line's cache is in the scratch
//!   folder, and the app's data is beside it (a portable copy's), so nothing of the person's is read or changed.
//! - The app runs on a Windows desktop of its own, driven by `test/desktop-registry.mjs`, and starts no phone: no window
//!   on the screen, no sound.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_update::Version;
use serde_json::Value;

use crate::ship::desktop::APP;
use crate::util::process::{clean, merged, tail};

/// Where a release's files are.
const DOWNLOADS: &str = "https://github.com/defteame/ngfxe/releases/download";
/// A flash image's kinds start so, whatever their major version.
const KIND: &str = "flash-image/";

/// The zip whose programs are asked.
pub(crate) enum Of<'a> {
    /// A portable zip of this computer's.
    File(&'a Path),
    /// The one the release attaches.
    Release(&'a Version),
}

/// `release images`: whether both programs list and fetch everything.
pub(crate) fn run(root: &Path, of: &Of<'_>) -> Result<bool> {
    if !cfg!(windows) {
        bail!("release images: the desktop app runs on Windows");
    }
    let tmp = TempDir::new("release-images").map_err(anyhow::Error::msg)?;
    let (zip, what) = match of {
        Of::File(f) => (
            std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?,
            f.display().to_string(),
        ),
        Of::Release(v) => {
            let url = format!("{DOWNLOADS}/v{v}/{}", APP.portable_zip());
            (get(&url)?, url)
        }
    };
    println!("release images: the programs of {what}");
    let dir = unpacked(&zip, &tmp.path().join("copy"))?;
    let offered = offered(ngfxe_signing::REGISTRY, &get)?;
    println!(
        "release images: {} has {} flash images: {}",
        ngfxe_signing::REGISTRY,
        offered.len(),
        offered.iter().cloned().collect::<Vec<_>>().join(" ")
    );
    let line = command_line(&dir, &tmp.path().join("dies"), &offered)?;
    let app = desktop_app(root, &dir, &offered)?;
    let mut ok = true;
    for (program, wrong) in [("ngfxe.exe", line), ("the desktop app", app)] {
        if wrong.is_empty() {
            println!(
                "release images: {program} lists and downloads all {} images",
                offered.len()
            );
        } else {
            ok = false;
            for w in wrong {
                println!("release images: FAIL: {program}: {w}");
            }
        }
    }
    Ok(ok)
}

/// `url`'s bytes, asked with curl (Windows ships it, as Linux does).
fn get(url: &str) -> Result<Vec<u8>> {
    let out = clean("curl")
        .args(["-fsSL", "--retry", "3", "--proto", "=https"])
        .arg(url)
        .output()
        .context("cannot run curl")?;
    if !out.status.success() {
        bail!("cannot read {url}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

/// The ids of the flash images the registry's index at `url` offers, its own and its parts', each file read by `get`.
fn offered(url: &str, get: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<BTreeSet<String>> {
    let parsed = |bytes: &[u8], at: &str| -> Result<Value> {
        serde_json::from_slice(bytes).with_context(|| format!("{at} is no JSON document"))
    };
    let list = |v: &Value, name: &str| v[name].as_array().cloned().unwrap_or_default();
    let flash = |v: &Value| v.as_str().is_some_and(|k| k.starts_with(KIND));
    let index = parsed(&get(url)?, url)?;
    let mut entries = list(&index, "entries");
    let folder = url.rsplit_once('/').map_or("", |(f, _)| f);
    for part in list(&index, "parts") {
        let kinds = list(&part, "kinds");
        if !kinds.is_empty() && !kinds.iter().any(&flash) {
            continue;
        }
        let name = part["url"].as_str().context("a part without its address")?;
        let at = if name.contains("://") {
            name.to_owned()
        } else {
            format!("{folder}/{name}")
        };
        let bytes = get(&at)?;
        if part["size"] != bytes.len() || part["sha256"] != ngfxe_digest::sha256_hex(&bytes).to_string() {
            bail!("{at} is not the part the index names: {} bytes", bytes.len());
        }
        entries.extend(list(&parsed(&bytes, &at)?, "entries"));
    }
    let ids: BTreeSet<String> = entries
        .iter()
        .filter(|e| flash(&e["kind"]))
        .filter_map(|e| e["id"].as_str().map(str::to_owned))
        .collect();
    if ids.is_empty() {
        bail!("{url} offers no flash image");
    }
    Ok(ids)
}

/// The portable zip `zip` unpacked into `into`: the programs' folder in it.
fn unpacked(zip: &[u8], into: &Path) -> Result<PathBuf> {
    for (name, bytes) in crate::ship::deploy::tools::zip_files(zip)? {
        if name.contains("..") || name.contains(':') || name.starts_with('/') {
            bail!("the zip holds a file outside its folder: {name}");
        }
        let to = into.join(&name);
        std::fs::create_dir_all(to.parent().context("a file in a folder")?)?;
        std::fs::write(&to, bytes).with_context(|| format!("cannot write {}", to.display()))?;
    }
    let dir = into.join(APP.folder);
    if dir.join("data").exists() {
        bail!("the zip brings a data folder: a release never does");
    }
    Ok(dir)
}

/// `program` without a variable that would point it at anything of the person's.
fn as_a_person(mut c: Command) -> Command {
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("NGFXE_")) {
            c.env_remove(k);
        }
    }
    c
}

/// What is wrong with the images `got` beside the ones offered.
fn beside(offered: &BTreeSet<String>, got: &BTreeSet<String>) -> Vec<String> {
    let named = |ids: Vec<&String>, what: &str| {
        (!ids.is_empty()).then(|| {
            let ids: Vec<&str> = ids.into_iter().map(String::as_str).collect();
            format!("{what}: {}", ids.join(" "))
        })
    };
    [
        named(offered.difference(got).collect(), "not listed"),
        named(got.difference(offered).collect(), "listed, and not in the registry"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What is wrong with the registry through `ngfxe.exe images list` and `fetch`, its cache `dies`.
fn command_line(dir: &Path, dies: &Path, offered: &BTreeSet<String>) -> Result<Vec<String>> {
    let exe = dir.join(crate::util::tools::exe("ngfxe"));
    let ask = |what: &[&str]| {
        let mut c = as_a_person(clean(&exe));
        c.arg("images")
            .args(what)
            .args(["--server", "ngfxe", "--json", "--dies"])
            .arg(dies);
        c.output().with_context(|| format!("cannot start {}", exe.display()))
    };
    let mut wrong = Vec::new();
    let out = ask(&["list"])?;
    // a part it cannot read is a line on stderr alone
    let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if !out.status.success() || !said.is_empty() {
        wrong.push(format!("images list: {}: {said}", out.status));
    }
    let list: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let groups = list["groups"].as_array().cloned().unwrap_or_default();
    let got = groups
        .iter()
        .flat_map(|g| g["rows"].as_array().cloned().unwrap_or_default())
        .filter_map(|r| r["id"].as_str().map(str::to_owned))
        .collect();
    wrong.extend(beside(offered, &got));
    let out = ask(&["fetch", "--all"])?;
    if !out.status.success() {
        wrong.push(format!(
            "images fetch --all: {}: {}",
            out.status,
            tail(&merged(&out), 6)
        ));
    }
    let cached = count_files(dies, "final.nor")?;
    if cached != offered.len() {
        wrong.push(format!("{cached} images in its cache, not {}", offered.len()));
    }
    Ok(wrong)
}

/// The files named `name` below `dir`.
fn count_files(dir: &Path, name: &str) -> Result<usize> {
    let mut n = 0;
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        let Ok(files) = std::fs::read_dir(&d) else { continue };
        for f in files {
            let f = f?;
            if f.file_type()?.is_dir() {
                todo.push(f.path());
            } else if f.file_name() == name {
                n += 1;
            }
        }
    }
    Ok(n)
}

/// What is wrong with the registry in the desktop app, by its script's findings.
fn desktop_app(root: &Path, dir: &Path, offered: &BTreeSet<String>) -> Result<Vec<String>> {
    let ids: Vec<&str> = offered.iter().map(String::as_str).collect();
    let mut c = as_a_person(ngfxe_testkit::own_desktop::command(root, "node"));
    c.arg(root.join("src/emulator/apps/ngfxe-app-ui/test/desktop-registry.mjs"))
        .arg("--exe")
        .arg(dir.join(APP.exe()))
        .args(["--ids", &ids.join(",")]);
    let out = c.output().context("cannot start the desktop app's script")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(found) = text
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l).ok().filter(Value::is_object))
    else {
        return Ok(vec![format!("no findings: {}: {}", out.status, tail(&merged(&out), 6))]);
    };
    Ok(if found["ok"] == true {
        Vec::new()
    } else {
        vec![found.to_string()]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index's own flash images and those of its parts that may hold any, by their ids; an entry of another kind
    /// left out, a part of another kind never asked for.
    #[test]
    fn the_images_of_the_index_and_of_its_parts_are_offered() {
        let part = br#"{"schema":"ngfxe.registry-part/1","entries":[{"kind":"flash-image/2","id":"c"}]}"#;
        let named = |size: usize| {
            serde_json::json!({
                "entries": [{"kind": "flash-image/1", "id": "b"}, {"kind": "flash-image/1", "id": "a"},
                            {"kind": "ringtone/1", "id": "r"}],
                "parts": [{"url": "part-1.json", "size": size, "sha256": ngfxe_digest::sha256_hex(part).to_string(),
                           "kinds": ["flash-image/2"]},
                          {"url": "tones.json", "size": 1, "sha256": "", "kinds": ["ringtone/1"]}],
            })
            .to_string()
            .into_bytes()
        };
        let from = |index: Vec<u8>| {
            offered("https://files.example/registry.json", &move |url| match url {
                "https://files.example/registry.json" => Ok(index.clone()),
                "https://files.example/part-1.json" => Ok(part.to_vec()),
                other => bail!("asked for {other}"),
            })
        };
        let ids: Vec<String> = from(named(part.len())).unwrap().into_iter().collect();
        assert_eq!(ids, ["a", "b", "c"]);
        // a part that is not the one the index names is refused, and so is an index of no flash image
        assert!(
            from(named(part.len() + 1))
                .unwrap_err()
                .to_string()
                .contains("not the part")
        );
        assert!(from(br#"{"entries": []}"#.to_vec()).is_err());
    }

    #[test]
    fn an_image_missing_or_not_offered_is_named() {
        let set = |ids: &[&str]| ids.iter().map(|&i| i.to_owned()).collect::<BTreeSet<_>>();
        assert!(beside(&set(&["a", "b"]), &set(&["a", "b"])).is_empty());
        assert_eq!(
            beside(&set(&["a", "b", "c"]), &set(&["a", "z"])),
            ["not listed: b c", "listed, and not in the registry: z"]
        );
    }
}
