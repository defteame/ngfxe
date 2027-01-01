// SPDX-License-Identifier: MPL-2.0

//! **What the Android app's file may hold** ([`file()`]), read from the file itself and with none of Google's tools:
//!
//! - its entries: the manifest, the resources, the classes, the one library for 64-bit ARM (a debug build's may be for
//!   x86-64 instead), the page with every file it names and none of its WebAssembly, every built-in sound byte for byte,
//!   and nothing else;
//! - the library and the resource table stored and aligned, the library's parts fit for pages of 16 KB, and only
//!   Android's own libraries needed;
//! - the manifest as Android reads it equal to [`MANIFEST`], so a permission, an exported part or a setting is changed
//!   there or not at all; its version code following from its version's name;
//! - nothing of the machine it was built on: its paths, its name, the address its commits carry. What is found is said
//!   by its kind, never by its words;
//! - no phone's software: no entry is a flash image this version of ngfxe knows;
//! - the licence, ngfxe's notice, and the third-party notices with the library's after the page's.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ngfxe_bytes::endian::le_u16;

use super::build::{ID, PAGE, Processor, stored};
use super::{elf, manifest, signed};
use crate::checks::host_paths::Words;
use crate::ship::notices;
use crate::ship::release::{ANDROID_RELEASE, android_code, plain};
use crate::util::report::{Print as _, Report};

/// The manifest as the app's file must hold it, [`manifest::text`]'s way: `{id}`, `{code}` and `{version}` stand for
/// the file's own.
const MANIFEST: &str = "deploy/android/manifest.txt";

/// Android's own libraries the app's may need.
const NEEDS: [&str; 6] = [
    "libaaudio.so",
    "libandroid.so",
    "libc.so",
    "libdl.so",
    "liblog.so",
    "libm.so",
];

/// The pages of the newest devices.
const LARGE_PAGE: u64 = 0x4000;

/// What a file is held to.
struct Want {
    manifest: String,
    /// The sounds, by their names below the page's `sounds/`.
    sounds: Vec<(String, Vec<u8>)>,
    /// The SHA-256 of every flash image known.
    images: BTreeSet<String>,
    /// What the build machine is called.
    words: Words,
    /// Whether the file may be looked into over the cable.
    debug: bool,
    /// What its library is for.
    processor: Processor,
}

/// `cargo xtask android check FILE [--debug [--x86-64] | --signed]`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let (mut apk, mut debug, mut x86_64, mut release) = (None, false, false, false);
    for w in rest {
        match w.as_str() {
            "--debug" => debug = true,
            "--x86-64" => x86_64 = true,
            "--signed" => release = true,
            f if !f.starts_with('-') && apk.is_none() => apk = Some(PathBuf::from(f)),
            other => bail!("android check: unknown option `{other}`"),
        }
    }
    if debug && release {
        bail!("android check: a file for a cable carries no release's signature");
    }
    let apk = apk.context("android check: which file?")?;
    let good = file(root, &apk, debug, Processor::of(x86_64, debug)?)?;
    if !release {
        return Ok(good);
    }
    let mut r = Report::new("android check --signed");
    let bytes = read(&apk)?;
    for f in signed::findings(root, &bytes)?.into_iter().chain(released(&bytes)?) {
        r.fail(f);
    }
    Ok(r.print() && good)
}

/// What of `apk` is not a release's: another app's id, or the number of an early build.
fn released(apk: &[u8]) -> Result<Vec<String>> {
    let zip = ngfxe_zip::Zip::read(apk, &crate::util::tools::ZIP).context("the app's file")?;
    let e = zip
        .entries()
        .iter()
        .find(|e| e.name == "AndroidManifest.xml")
        .context("the app's file has no manifest")?;
    let text = manifest::text(&zip.read_entry(e)?)?;
    let (id, code) = (said(&text, "package"), said(&text, "versionCode"));
    let mut out = Vec::new();
    if id != ID {
        out.push(format!("the app is {id}, not {ID}"));
    }
    if code.parse::<u32>().ok().map(|c| c % 100) != Some(ANDROID_RELEASE) {
        out.push(format!("the version code {code} is an early build's"));
    }
    Ok(out)
}

/// What a manifest says of the app itself under `name`.
fn said<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .take_while(|l| !l.starts_with("  "))
        .find_map(|l| l.strip_prefix(' ')?.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_default()
}

/// Whether `apk` holds what it may, its library for `processor`; what it does not is printed.
///
/// # Errors
/// A file that does not read.
pub(super) fn file(root: &Path, apk: &Path, debug: bool, processor: Processor) -> Result<bool> {
    let want = Want {
        manifest: expected(root)?,
        sounds: crate::checks::sounds::shipped(root)?,
        images: images(root)?,
        words: Words::of_this_machine(root),
        debug,
        processor,
    };
    let bytes = read(apk)?;
    let mut r = Report::new("android check");
    for f in findings(&bytes, &want)? {
        r.fail(f);
    }
    r.note(format!("{}: {} B", apk.display(), bytes.len()));
    let paths = crate::checks::host_paths::check("android check", root, &[apk.to_path_buf()])?;
    Ok(r.print() && paths)
}

fn read(apk: &Path) -> Result<Vec<u8>> {
    std::fs::read(apk).with_context(|| format!("cannot read {}", apk.display()))
}

/// [`MANIFEST`].
fn expected(root: &Path) -> Result<String> {
    std::fs::read_to_string(root.join(MANIFEST)).with_context(|| format!("cannot read {MANIFEST}"))
}

/// What is wrong with the manifest `bytes`, as the app's file holds it.
pub(super) fn manifest(root: &Path, bytes: &[u8], debug: bool) -> Result<Vec<String>> {
    Ok(settings(&manifest::text(bytes)?, &expected(root)?, debug))
}

/// The SHA-256 of every flash image the support tables name.
fn images(root: &Path) -> Result<BTreeSet<String>> {
    fn digests(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(m) => m.values().for_each(|v| digests(v, out)),
            serde_json::Value::Array(a) => a.iter().for_each(|v| digests(v, out)),
            serde_json::Value::String(s) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => {
                out.insert(s.clone());
            }
            _ => {}
        }
    }
    let dir = root.join("src/emulator/libs/app/ngfxe-core/src/generated");
    let mut out = BTreeSet::new();
    for (name, _) in crate::ship::desktop::app_files(&dir) {
        if name.starts_with("firmware") && name.ends_with(".json") {
            let text = std::fs::read(dir.join(&name)).with_context(|| format!("cannot read {name}"))?;
            digests(&serde_json::from_slice(&text).with_context(|| name.clone())?, &mut out);
        }
    }
    if out.is_empty() {
        bail!("no flash image is named in {}", dir.display());
    }
    Ok(out)
}

/// What is wrong with the file `apk`.
fn findings(apk: &[u8], want: &Want) -> Result<Vec<String>> {
    let rules = &crate::util::tools::ZIP;
    let zip = ngfxe_zip::Zip::read(apk, rules).context("the app's file")?;
    let held = want.processor.library;
    let mut out = Vec::new();
    let mut names = BTreeSet::new();
    let mut named = Vec::new();
    for e in zip.entries() {
        let (name, bytes) = (e.name.as_str(), zip.read_entry(e)?);
        if !names.insert(name) {
            out.push(format!("{name} is there twice"));
        }
        let expected = matches!(name, "AndroidManifest.xml" | "resources.arsc" | "classes.dex")
            || name == held
            || name.starts_with("res/")
            || name.starts_with(PAGE);
        if !expected || name.ends_with(".wasm") {
            out.push(format!("{name} has no place in the app"));
        }
        if stored(name) {
            let at = |k: usize| le_u16(apk, e.local as usize + k).map(usize::from);
            let data =
                e.local as usize + 30 + at(26).context("a zip cut short")? + at(28).context("a zip cut short")?;
            let to = if name == held { LARGE_PAGE as usize } else { 4 };
            if e.method != 0 || !data.is_multiple_of(to) {
                out.push(format!("{name} must be stored and start at a multiple of {to}"));
            }
        }
        if name == held {
            out.extend(library(&bytes, want.processor));
        }
        if name == "AndroidManifest.xml" {
            out.extend(settings(&manifest::text(&bytes)?, &want.manifest, want.debug));
        }
        if name.strip_prefix(PAGE) == Some("index.html") {
            named = names_beside(&String::from_utf8_lossy(&bytes));
        }
        if name.strip_prefix(PAGE) == Some(notices::FILE)
            && !String::from_utf8_lossy(&bytes).contains(notices::ANDROID.heading)
        {
            out.push(format!("{name} lacks the library's notices"));
        }
        if let Some(what) = want.words.first_in(&bytes) {
            out.push(format!("{name} holds {what}"));
        }
        if want
            .images
            .contains(ngfxe_digest::sha256_hex(&bytes).to_string().as_str())
        {
            out.push(format!("{name} is a phone's flash image"));
        }
        if let Some(sound) = name.strip_prefix(PAGE).and_then(|n| n.strip_prefix("sounds/"))
            && !want.sounds.iter().any(|(n, b)| n == sound && *b == bytes)
        {
            out.push(format!("{name} is not the sound of the assets"));
        }
    }
    let sounds = want.sounds.iter().map(|(n, _)| format!("{PAGE}sounds/{n}"));
    let needed = ["AndroidManifest.xml", "resources.arsc", "classes.dex", held]
        .map(String::from)
        .into_iter()
        .chain(["index.html", "_headers", "LICENSE.txt", "NOTICE.txt", notices::FILE].map(|n| format!("{PAGE}{n}")))
        .chain(named.into_iter().map(|n| format!("{PAGE}{n}")))
        .chain(sounds);
    out.extend(
        needed
            .filter(|n| !names.contains(n.as_str()))
            .map(|n| format!("{n} is missing")),
    );
    Ok(out)
}

/// The files a page names beside itself (`src="./…"`, `href="./…"`): without one of its scripts it stays empty.
fn names_beside(html: &str) -> Vec<String> {
    let named = |attribute: &'static str| {
        html.split(attribute)
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_owned))
    };
    named("src=\"./").chain(named("href=\"./")).collect()
}

/// What is wrong with the library `so` for `processor`.
fn library(so: &[u8], processor: Processor) -> Vec<String> {
    let name = processor.library;
    let l = match elf::library(so) {
        Ok(l) => l,
        Err(e) => return vec![format!("{name}: {e}")],
    };
    let mut out = Vec::new();
    if l.machine != processor.machine {
        out.push(format!(
            "{name} is for the processor {}, not {}",
            l.machine, processor.name
        ));
    }
    if l.aligned < LARGE_PAGE || l.relro_end.is_some_and(|e| !e.is_multiple_of(LARGE_PAGE)) {
        out.push(format!("{name} does not fit pages of 16 KB"));
    }
    for n in l.needs.iter().filter(|n| !NEEDS.contains(&n.as_str())) {
        out.push(format!("{name} needs {n}"));
    }
    out
}

/// What is wrong with the manifest `got`: each line that differs from the `expected` one's.
fn settings(got: &str, expected: &str, debug: bool) -> Vec<String> {
    let of = |name: &str| said(got, name);
    let (id, code, version) = (of("package"), of("versionCode"), of("versionName"));
    let mut out = Vec::new();
    let follows = code
        .parse::<u32>()
        .ok()
        .zip(plain(version))
        .is_some_and(|(c, v)| android_code(&v, c % 100) == Some(c));
    if !follows {
        out.push(format!(
            "the version code {code} does not follow from the version {version}"
        ));
    }
    let mut lines: Vec<String> = expected
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            l.replace("{id}", id)
                .replace("{code}", code)
                .replace("{version}", version)
        })
        .collect();
    if debug {
        let at = lines.iter().position(|l| l == "  application").map_or(0, |i| i + 1);
        lines.insert(at, String::from("   debuggable=true"));
    }
    let (mut left, mut found) = (lines, Vec::new());
    for l in got.lines() {
        match left.iter().position(|w| w == l) {
            Some(i) => drop(left.remove(i)),
            None => found.push(l.trim()),
        }
    }
    if !found.is_empty() || !left.is_empty() {
        let left: Vec<&str> = left.iter().map(|l| l.trim()).collect();
        out.push(format!(
            "the manifest is not {MANIFEST}'s: it has [{}] and lacks [{}]",
            found.join(", "),
            left.join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::build::{ARM, LIBRARY, X86_64};
    use super::*;

    const IMAGE: &[u8] = b"a phone's flash image";

    fn want() -> Want {
        Want {
            manifest: "# as Android reads it\nmanifest\n versionCode={code}\n versionName={version}\n package={id}\n  \
                       uses-permission\n   name=one\n  application\n   label=ngfxe\n"
                .into(),
            sounds: vec![("a.opus".into(), b"tone".to_vec())],
            images: [ngfxe_digest::sha256_hex(IMAGE).to_string()].into(),
            words: Words::of([("the machine's name", "Some-Machine")]),
            debug: false,
            processor: ARM,
        }
    }

    type Files = Vec<(String, Vec<u8>)>;

    fn settings_of(code: &str, more: &[manifest::Element<'_>], app: &[(&str, &str)]) -> Vec<u8> {
        let head = [("versionCode", code), ("versionName", "0.4.7"), ("package", "a.b")];
        let mut all: Vec<manifest::Element<'_>> =
            vec![(0, "manifest", &head), (1, "uses-permission", &[("name", "one")])];
        all.extend_from_slice(more);
        all.push((1, "application", app));
        manifest::made(&all)
    }

    fn good() -> Files {
        let page = |n: &str| format!("{PAGE}{n}");
        vec![
            (
                LIBRARY.into(),
                elf::made(183, LARGE_PAGE, LARGE_PAGE, &["libc.so", "libaaudio.so"]),
            ),
            (
                "AndroidManifest.xml".into(),
                settings_of("400701", &[], &[("label", "ngfxe")]),
            ),
            ("resources.arsc".into(), vec![2; 12]),
            ("classes.dex".into(), vec![3; 9]),
            ("res/icon.xml".into(), vec![4; 9]),
            (
                page("index.html"),
                br#"<link rel="modulepreload" href="./pass/code.js"> <a href="https://ngfxe.com">"#.to_vec(),
            ),
            (page("_headers"), b"/*".to_vec()),
            (page("LICENSE.txt"), b"MPL-2.0".to_vec()),
            (page("NOTICE.txt"), b"ngfxe".to_vec()),
            (page(notices::FILE), notices::ANDROID.heading.into()),
            (page("pass/code.js"), b"export".to_vec()),
            (page("sounds/a.opus"), b"tone".to_vec()),
        ]
    }

    /// The files as a zip, the library's bytes at a multiple of 16 KB where `aligned`.
    fn zipped(files: &Files, aligned: bool) -> Vec<u8> {
        let mut w = ngfxe_zip::Writer::new(true);
        if aligned {
            // what stands before the library: a file of the right length
            let before = 30 + "res/first".len() + 30 + LIBRARY.len();
            let fill = vec![0u8; usize::try_from(LARGE_PAGE).unwrap() - before];
            w.add("res/first", &fill, ngfxe_zip::DosTime::EARLIEST).unwrap();
        }
        let mut len = 0;
        for (n, b) in files {
            w.add(n, b, ngfxe_zip::DosTime::EARLIEST).unwrap();
            len += 30 + n.len() + b.len();
        }
        assert!(len > 0);
        w.finish().unwrap()
    }

    /// What is found with the good file changed by `spoil`.
    fn spoiled(spoil: impl FnOnce(&mut Files, &mut Want)) -> Vec<String> {
        let (mut files, mut want) = (good(), want());
        spoil(&mut files, &mut want);
        // the resource table's place is a multiple of 4 by the length of the manifest's name and bytes
        findings(&zipped(&files, true), &want)
            .unwrap()
            .into_iter()
            .filter(|f| !f.starts_with("resources.arsc must"))
            .collect()
    }

    fn set(files: &mut Files, name: &str, bytes: Vec<u8>) {
        match files.iter_mut().find(|(n, _)| n == name) {
            Some(f) => f.1 = bytes,
            None => files.push((name.to_owned(), bytes)),
        }
    }

    #[test]
    fn a_good_file_passes() {
        assert_eq!(spoiled(|_, _| {}), Vec::<String>::new());
    }

    /// A PC's virtual device takes the file whose one library is for it, and a file for people has no such library.
    #[test]
    fn a_library_for_a_pc_is_held_to_its_own_place_and_processor() {
        let pc = |machine| elf::made(machine, LARGE_PAGE, LARGE_PAGE, &["libc.so"]);
        let swap = |f: &mut Files, machine| {
            f.retain(|(n, _)| n != LIBRARY);
            f.insert(0, (X86_64.library.to_owned(), pc(machine)));
        };
        let found = spoiled(|f, w| {
            swap(f, 62);
            w.processor = X86_64;
        });
        // one letter shorter than the other's name, so the zip's filling ahead of it no longer fits
        let found: Vec<_> = found.iter().filter(|f| !f.contains("must be stored")).collect();
        assert!(found.is_empty(), "{found:?}");
        let found = spoiled(|f, w| {
            swap(f, 183);
            w.processor = X86_64;
        });
        assert!(
            found.iter().any(|f| f.contains("for the processor 183, not x86-64")),
            "{found:?}"
        );
        let found = spoiled(|f, _| set(f, X86_64.library, pc(62)));
        assert!(
            found
                .iter()
                .any(|f| f.contains("lib/x86_64/libngfxe_android.so has no place")),
            "{found:?}"
        );
    }

    #[test]
    fn each_thing_that_is_not_as_it_must_be_is_found() {
        let m = "AndroidManifest.xml";
        let label: &[(&str, &str)] = &[("label", "ngfxe")];
        #[expect(clippy::type_complexity, reason = "a spoiler and the words it brings")]
        let cases: Vec<(&str, Box<dyn Fn(&mut Files, &mut Want)>)> = vec![
            (
                "lib/x86/libngfxe_android.so has no place",
                Box::new(|f, _| set(f, "lib/x86/libngfxe_android.so", vec![1])),
            ),
            (
                "assets/other has no place",
                Box::new(|f, _| set(f, "assets/other", vec![1])),
            ),
            (
                "assets/web/app/pass/core.wasm has no place",
                Box::new(|f, _| set(f, "assets/web/app/pass/core.wasm", vec![1])),
            ),
            (
                "assets/web/app/sounds/a.opus is missing",
                Box::new(|f, _| drop(f.pop())),
            ),
            (
                "THIRD-PARTY-NOTICES.txt lacks the library's notices",
                Box::new(|f, _| set(f, "assets/web/app/THIRD-PARTY-NOTICES.txt", b"the page's".to_vec())),
            ),
            (
                "a.opus is not the sound",
                Box::new(|f, _| set(f, "assets/web/app/sounds/a.opus", b"noise".to_vec())),
            ),
            (
                "for the processor 62",
                Box::new(|f, _| set(f, LIBRARY, elf::made(62, LARGE_PAGE, LARGE_PAGE, &["libc.so"]))),
            ),
            (
                "does not fit pages of 16 KB",
                Box::new(|f, _| set(f, LIBRARY, elf::made(183, 0x1000, LARGE_PAGE, &["libc.so"]))),
            ),
            (
                "does not fit pages of 16 KB",
                Box::new(|f, _| set(f, LIBRARY, elf::made(183, LARGE_PAGE, 0x1000, &["libc.so"]))),
            ),
            (
                "assets/web/app/pass/code.js is missing",
                Box::new(|f, _| f.retain(|(n, _)| !n.ends_with("/code.js"))),
            ),
            (
                "needs libssl.so",
                Box::new(|f, _| set(f, LIBRARY, elf::made(183, LARGE_PAGE, LARGE_PAGE, &["libssl.so"]))),
            ),
            ("not a 64-bit", Box::new(|f, _| set(f, LIBRARY, vec![0; 99]))),
            (
                "it has [uses-permission, name=two] and lacks []",
                Box::new(move |f, _| {
                    let more: [manifest::Element<'_>; 1] = [(1, "uses-permission", &[("name", "two")])];
                    set(f, m, settings_of("400701", &more, label));
                }),
            ),
            (
                "it has [debuggable=true]",
                Box::new(move |f, _| {
                    let app = [("debuggable", "true"), ("label", "ngfxe")];
                    set(f, m, settings_of("400701", &[], &app));
                }),
            ),
            ("lacks [debuggable=true]", Box::new(|_, w| w.debug = true)),
            (
                "the version code 400601 does not follow from the version 0.4.7",
                Box::new(move |f, _| set(f, m, settings_of("400601", &[], label))),
            ),
            (
                "classes.dex holds the machine's name",
                Box::new(|f, _| set(f, "classes.dex", b"..some-machine..".to_vec())),
            ),
            (
                "res/x is a phone's flash image",
                Box::new(|f, _| set(f, "res/x", IMAGE.to_vec())),
            ),
        ];
        for (words, spoil) in cases {
            let found = spoiled(|f, w| spoil(f, w));
            assert_eq!(found.len(), 1, "{words}: {found:?}");
            assert!(found[0].contains(words), "{words}: {found:?}");
        }
        // a release's file is the app's own, with a release's number
        let of = |id: &str, code: &str| {
            let head = [("versionCode", code), ("versionName", "0.4.7"), ("package", id)];
            let files = vec![(m.to_owned(), manifest::made(&[(0, "manifest", &head)]))];
            released(&zipped(&files, false)).unwrap()
        };
        assert_eq!(of(ID, "400790"), Vec::<String>::new());
        assert_eq!(
            of("com.ngfxe.dev", "400790"),
            ["the app is com.ngfxe.dev, not com.ngfxe.app"]
        );
        assert_eq!(of(ID, "400701"), ["the version code 400701 is an early build's"]);
        // the library at another place than a page's start
        let found = findings(&zipped(&good(), false), &want()).unwrap();
        assert!(
            found[0].contains("must be stored and start at a multiple of 16384"),
            "{found:?}"
        );
    }
}
