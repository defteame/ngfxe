// SPDX-License-Identifier: MPL-2.0

//! **The Android app's file**, made without Gradle, from the tools of [`super::setup`]:
//!
//! 1. the web build (`web build`; `--no-web` takes it as it stands): the page with both cores, the skins, the sounds;
//! 2. the library (`ngfxe-android`, `profile.android`) for 64-bit ARM, this machine's paths remapped
//!    (`crate::checks::host_paths::remap_android`), its symbols taken out into a file beside the app's;
//! 3. the manifest and the resources (`aapt2`), with the app's id, its version and the Android versions set here;
//! 4. the shell (`javac`, against the newest Android and once more against the oldest one the app runs on, so that a
//!    call it does not have fails the build; what newer ones alone have is in a class named for them, `Since30`, called
//!    behind a look at the version), then `d8`. `--no-oldest` leaves that second look out, where the oldest Android is
//!    not among the tools (`android setup --sdk`): the file is the same with and without it;
//! 5. one zip of it all, its entries sorted and stamped 1980-01-01: the same tree makes the same bytes. The library and
//!    the resource table are stored and aligned, as Android 11 and later ask, and the pages of 16 KB that some devices
//!    have;
//! 6. the check ([`super::check`]): a file it refuses is no build.
//!
//! The file is unsigned, `<target>/android-packages/ngfxe-android-unsigned.apk`: the key is not a build's business.
//! `--debug` makes `ngfxe-android-debug.apk` instead, which a computer may look into over the cable, signed with a key
//! made here for this purpose alone (`<target>/xtask-tools/android-debug.jks`). `--debug --x86-64` makes
//! `ngfxe-android-debug-x86-64.apk`, the same app with its library for the virtual devices of a PC with an Intel or AMD
//! processor ([`X86_64`]). It is for tests: no file without `--debug` holds that library.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use ngfxe_update::version::Version;

use super::setup::{TARGET, unpacked};
use crate::ship::desktop::FAMILIES;
use crate::ship::release::{ANDROID_RELEASE, android_code, plain};
use crate::util::process::{clean, merged};

/// The oldest Android the app runs on (Android 10): the platform it is compiled against once more.
pub(crate) const MIN: u32 = 29;
/// The Android it is made for.
pub(crate) const FOR: u32 = 37;
/// The app's id: Android knows the app and its phones by it, so it never changes.
pub(super) const ID: &str = "com.ngfxe.app";
/// A debug build's, which stands beside the app on a device and never in its place.
const DEBUG_ID: &str = "com.ngfxe.dev";
/// The app's folder.
pub(super) const APP: &str = "src/emulator/apps/ngfxe-android";
/// The library in the app's file.
pub(crate) const LIBRARY: &str = "lib/arm64-v8a/libngfxe_android.so";
/// A processor the library is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Processor {
    /// Rust's name for it with Android, and the NDK's.
    target: &'static str,
    /// The library in the app's file: Android looks in its processor's folder alone.
    pub(super) library: &'static str,
    /// Its number in the library's head.
    pub(super) machine: u16,
    /// What people call it.
    pub(super) name: &'static str,
}

/// The app's processor.
pub(super) const ARM: Processor = Processor {
    target: TARGET,
    library: LIBRARY,
    machine: 183,
    name: "64-bit ARM",
};
/// A PC's, for a virtual device on it (`--debug --x86-64`).
pub(super) const X86_64: Processor = Processor {
    target: "x86_64-linux-android",
    library: "lib/x86_64/libngfxe_android.so",
    machine: 62,
    name: "x86-64",
};

impl Processor {
    /// The one a command's words ask for: a PC's only for a debug build, so that no file for people can hold it.
    pub(super) fn of(x86_64: bool, debug: bool) -> Result<Processor> {
        match (x86_64, debug) {
            (true, false) => bail!("android: --x86-64 is for tests on a PC's virtual devices, so only with --debug"),
            (true, true) => Ok(X86_64),
            (false, _) => Ok(ARM),
        }
    }
}

/// The page in the app's file.
pub(crate) const PAGE: &str = "assets/web/app/";
/// The build's folder in the target directory, emptied by each build.
const PACKAGES: &str = "android-packages";

/// What is asked for.
struct Ask {
    id: String,
    version: Version,
    /// The version was given: the app knows itself by it and looks for newer ones ([`Ask::release`]).
    stamped: bool,
    /// The build's number within its version ([`android_code`]).
    build: u32,
    web: bool,
    debug: bool,
    processor: Processor,
    /// The shell is compiled against the oldest Android too.
    oldest: bool,
    /// The counts of a trial run (`llvm-profdata`'s file) the library is laid out by.
    profile: Option<PathBuf>,
}

impl Ask {
    fn read(root: &Path, rest: &[String]) -> Result<Ask> {
        let (mut version, mut build, mut id) = (None, 1, None);
        let (mut web, mut debug, mut x86_64, mut oldest, mut profile) = (true, false, false, true, None);
        let mut words = rest.iter();
        while let Some(w) = words.next() {
            let mut value = || {
                words
                    .next()
                    .with_context(|| format!("android build: {w} wants a value"))
            };
            match w.as_str() {
                "--no-web" => web = false,
                "--debug" => debug = true,
                "--x86-64" => x86_64 = true,
                "--no-oldest" => oldest = false,
                "--version" => version = Some(value()?.clone()),
                "--build" => build = value()?.parse().context("android build: --build N, a number")?,
                "--id" => id = Some(value()?.clone()),
                "--profile" => profile = Some(PathBuf::from(value()?)),
                other => bail!("android build: unknown option `{other}`"),
            }
        }
        let stamped = version.is_some();
        let version = match version {
            Some(v) => v,
            None => crate::ship::desktop::workspace_version(root)?,
        };
        Ok(Ask {
            id: id.unwrap_or_else(|| String::from(if debug { DEBUG_ID } else { ID })),
            version: plain(&version)
                .with_context(|| format!("android build: --version {version:?}: a SemVer version"))?,
            stamped,
            build,
            web,
            debug,
            processor: Processor::of(x86_64, debug)?,
            oldest,
            profile,
        })
    }

    /// What the app knows itself by (`NGFXE_RELEASE`), as `desktop --version` stamps it: the version, and for an early
    /// build its number behind it, which makes it older than the release. None where no version was given: it then looks
    /// for no newer one.
    fn release(&self) -> Option<String> {
        let (v, n) = (&self.version, self.build);
        self.stamped.then(|| match (n == ANDROID_RELEASE, v.is_release()) {
            (true, _) => v.to_string(),
            (false, true) => format!("{v}-{n}"),
            (false, false) => format!("{v}.{n}"),
        })
    }

    fn code(&self) -> Result<u32> {
        android_code(&self.version, self.build).with_context(|| {
            format!(
                "android build: no version code for {} and --build {}: 1 to 49, or {ANDROID_RELEASE} for the release",
                self.version, self.build
            )
        })
    }
}

/// The tools this build starts.
struct Tools {
    build: PathBuf,
    java: PathBuf,
    ndk: PathBuf,
    platform: PathBuf,
    /// The oldest Android's; none where it is not to be looked at.
    oldest: Option<PathBuf>,
    webkit: PathBuf,
}

/// The programs of the pinned JDK.
pub(super) fn java(root: &Path) -> Result<PathBuf> {
    let jdk = unpacked(root, "jdk")?;
    let mac = jdk.join("Contents").join("Home");
    Ok(if mac.is_dir() { mac } else { jdk }.join("bin"))
}

impl Tools {
    fn here(root: &Path, oldest: bool) -> Result<Tools> {
        let host = if cfg!(target_os = "macos") {
            "darwin-x86_64"
        } else {
            "linux-x86_64"
        };
        Ok(Tools {
            build: unpacked(root, "build-tools")?,
            java: java(root)?,
            ndk: unpacked(root, "ndk")?
                .join("toolchains/llvm/prebuilt")
                .join(host)
                .join("bin"),
            platform: unpacked(root, "platform")?.join("android.jar"),
            oldest: match oldest {
                true => Some(unpacked(root, "platform-oldest")?.join("android.jar")),
                false => None,
            },
            webkit: unpacked(root, "webkit")?.join("classes.jar"),
        })
    }

    fn java(&self, class_path: &str, main: &str) -> Command {
        let mut c = clean(self.java.join("java"));
        c.arg("-cp").arg(self.build.join("lib").join(class_path)).arg(main);
        c
    }
}

/// `c` run to its end, said as `what` where it fails: what it wrote.
fn run(c: &mut Command, what: &str) -> Result<String> {
    let out = c
        .output()
        .with_context(|| format!("android build: cannot start {what}"))?;
    if !out.status.success() {
        bail!("android build: {what} failed:\n{}", merged(&out));
    }
    Ok(merged(&out))
}

/// `cargo xtask android build`.
///
/// # Errors
/// A tool that is missing or fails, or a file the check refuses.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let ask = Ask::read(root, rest)?;
    let code = ask.code()?;
    let tools = Tools::here(root, ask.oldest)?;
    if ask.web && !crate::ship::web::build::command(root, &["build".to_owned()])? {
        bail!("android build: the web build failed");
    }
    let site = root.join(crate::checks::host_paths::DEFAULT_OUT).join("app");
    if !site.join("index.html").is_file() {
        bail!(
            "android build: no page at {} (run `cargo xtask web`, or leave out --no-web)",
            site.display()
        );
    }
    let target = crate::util::workspace::target_dir(root)?;
    let library = library(root, &tools, &target, &ask)?;
    let out = target.join(PACKAGES);
    let work = out.join("work");
    if out.exists() {
        std::fs::remove_dir_all(&out).with_context(|| format!("cannot empty {}", out.display()))?;
    }
    std::fs::create_dir_all(&work).with_context(|| format!("cannot make {}", work.display()))?;

    let (objcopy, strip) = (tools.ndk.join("llvm-objcopy"), tools.ndk.join("llvm-strip"));
    let bare = work.join("library.so");
    run(
        clean(objcopy)
            .arg("--only-keep-debug")
            .arg(&library)
            .arg(out.join("libngfxe_android.symbols")),
        "llvm-objcopy",
    )?;
    run(
        clean(strip).arg("--strip-unneeded").arg("-o").arg(&bare).arg(&library),
        "llvm-strip",
    )?;

    let mut entries = resources(root, &ask, code, &tools, &work)?;
    entries.push(("classes.dex".to_owned(), classes(root, &tools, &work)?));
    entries.push((ask.processor.library.to_owned(), read(&bare)?));
    entries.extend(page(&site)?);
    append_notices(root, &mut entries)?;
    entries.sort();
    let made = out.join(match (ask.debug, ask.processor) {
        (true, X86_64) => "ngfxe-android-debug-x86-64.apk",
        (true, _) => "ngfxe-android-debug.apk",
        (false, _) => "ngfxe-android-unsigned.apk",
    });
    let loose = work.join("loose.apk");
    std::fs::write(&loose, zip(&entries)?).with_context(|| format!("cannot write {}", loose.display()))?;
    run(
        clean(tools.build.join("zipalign"))
            .args(["-P", "16", "4"])
            .arg(&loose)
            .arg(&made),
        "zipalign",
    )?;
    if ask.debug {
        sign(&tools, &target, &made)?;
    }
    std::fs::remove_dir_all(&work).with_context(|| format!("cannot remove {}", work.display()))?;
    let bytes = read(&made)?;
    println!(
        "android build: {} ({} {}, {code}; {} B, SHA-256 {})",
        made.display(),
        ask.id,
        ask.version,
        bytes.len(),
        ngfxe_digest::sha256_hex(&bytes)
    );
    super::check::file(root, &made, ask.debug, ask.processor)
}

fn read(p: &Path) -> Result<Vec<u8>> {
    std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))
}

/// cargo for Android itself: the NDK's compiler for what is not Rust, and its linker.
fn cargo_for_android(tools: &Tools, target: &str) -> Command {
    let clang = tools.ndk.join(format!("{target}{MIN}-clang"));
    let name = target.replace('-', "_");
    let mut c = crate::util::process::cargo();
    c.env(format!("CARGO_TARGET_{}_LINKER", name.to_uppercase()), &clang)
        .env(format!("CC_{name}"), &clang)
        .env(format!("AR_{name}"), tools.ndk.join("llvm-ar"));
    c
}

/// clippy over the library and the crates in it as Android has them: no build for another system compiles what they
/// hold for it alone.
pub(crate) fn lint(root: &Path) -> Result<Command> {
    let mut c = cargo_for_android(&Tools::here(root, true)?, TARGET);
    c.current_dir(root)
        .args(["clippy", "--locked", "-p", "ngfxe-android", "--lib", "--target", TARGET])
        .args(["--features", FAMILIES])
        .args(["--", "-D", "warnings"]);
    Ok(c)
}

/// The app's file but for its library and its page, made in `work`: the resources and the shell's classes. What is
/// wrong with its manifest.
pub(super) fn shell(root: &Path, work: &Path) -> Result<Vec<String>> {
    let (ask, tools) = (Ask::read(root, &[])?, Tools::here(root, true)?);
    let made = resources(root, &ask, ask.code()?, &tools, work)?;
    classes(root, &tools, work)?;
    let (_, manifest) = made
        .iter()
        .find(|(name, _)| name == "AndroidManifest.xml")
        .context("aapt2's file has no manifest")?;
    super::check::manifest(root, manifest, ask.debug)
}

/// The library, built for others: its path, its symbols still in it. It is made as the app's library and nothing else:
/// as the package has it, for the tests a Rust library as well, Cargo leaves the link-time optimisation out.
fn library(root: &Path, tools: &Tools, target: &Path, ask: &Ask) -> Result<PathBuf> {
    let to = ask.processor.target;
    let mut c = cargo_for_android(tools, to);
    c.current_dir(root)
        .args(["rustc", "--locked", "-p", "ngfxe-android"])
        .args(["--lib", "--crate-type", "cdylib"])
        .args(["--profile", "android", "--target", to])
        .args(["--features", FAMILIES]);
    match ask.release() {
        Some(v) => c.env("NGFXE_RELEASE", v),
        None => c.env_remove("NGFXE_RELEASE"),
    };
    let home = super::setup::home(root)?;
    let (mut more, mut counts) = (Vec::new(), None);
    if let Some(p) = &ask.profile {
        let p = p
            .canonicalize()
            .with_context(|| format!("cannot read {}", p.display()))?;
        let bytes = read(&p)?;
        println!("android build: laid out by {}", ngfxe_digest::sha256_hex(&bytes));
        more.push(format!("-Cprofile-use={}", p.display()));
        counts = Some(bytes);
    }
    let cflags = format!("CFLAGS_{}", to.replace('-', "_"));
    crate::checks::host_paths::remap_android(&mut c, root, &home, &cflags, more);
    let st = c.status().context("cannot run cargo")?;
    if !st.success() {
        bail!("android build: the library did not build");
    }
    let made = target.join(to).join("android").join("libngfxe_android.so");
    let so = read(&made)?;
    if let Some(why) = counts.and_then(|c| of_another(&c, &so)) {
        bail!("android build: {why}. The compiler passes over such counts without a word: make the profile again");
    }
    let apart = apart(&so);
    if let Some(one) = apart.first() {
        bail!(
            "android build: the library is not optimised as a whole: {} crates lie in it apart, {one} for one",
            apart.len()
        );
    }
    Ok(made)
}

/// Why the counts of a trial run (`profile`) are not this library's (its symbols still in it), or none. They are kept
/// under the functions' names, and a name carries its crate's number, which changes with what the crate is built from:
/// each of our crates must have in the library a number that it has in the profile.
fn of_another(profile: &[u8], so: &[u8]) -> Option<String> {
    let (counted, here) = (crate_numbers(profile), crate_numbers(so));
    let both: Vec<_> = counted
        .iter()
        .filter_map(|(krate, numbers)| Some((krate, numbers.is_disjoint(here.get(krate)?))))
        .collect();
    let other: Vec<_> = both
        .iter()
        .filter(|(_, other)| *other)
        .map(|(krate, _)| krate)
        .collect();
    match (both.len(), other.first()) {
        (0, _) => Some("the profile counts nothing that lies in this library".to_owned()),
        (of, Some(one)) => Some(format!(
            "the profile was made of another build: {} of the {of} crates it counts have another number in this \
             library, {one} for one",
            other.len()
        )),
        (_, None) => None,
    }
}

/// Our crates, each with the numbers that the functions' names among `bytes` give it. The compiler writes a crate into
/// a name as `Cs`, its number in letters and digits, `_`, its own name's length and that name.
fn crate_numbers(bytes: &[u8]) -> BTreeMap<&str, BTreeSet<&[u8]>> {
    let mut all = BTreeMap::<_, BTreeSet<_>>::new();
    for (at, _) in bytes.windows(2).enumerate().filter(|(_, w)| *w == b"Cs") {
        let rest = &bytes[at + 2..];
        // a number of 64 bits has eleven letters at the most
        let end = rest.iter().take(12).take_while(|b| b.is_ascii_alphanumeric()).count();
        let (number, rest) = rest.split_at(end);
        let Some(rest) = rest.strip_prefix(b"_") else { continue };
        let digits = rest.iter().take(3).take_while(|b| b.is_ascii_digit()).count();
        let name = std::str::from_utf8(&rest[..digits])
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| rest.get(digits..digits + n))
            .and_then(|n| std::str::from_utf8(n).ok());
        if let Some(name) = name.filter(|n| n.starts_with("ngfxe_")) {
            all.entry(name).or_default().insert(number);
        }
    }
    all
}

/// Our crates that lie in a library (its symbols still in it) as pieces of their own. Link-time optimisation makes one
/// piece of them all, named for the library's own crate; the compiler's pieces are `CRATE.HASH-cgu.N` among the names.
fn apart(so: &[u8]) -> BTreeSet<String> {
    so.split(|&b| b == 0)
        .filter_map(|name| std::str::from_utf8(name).ok())
        .filter(|name| name.contains("-cgu."))
        .filter_map(|name| name.split('.').next())
        .filter(|krate| krate.starts_with("ngfxe_") && *krate != "ngfxe_android")
        .map(str::to_owned)
        .collect()
}

/// The app's manifest with the name other apps reach its folders by, which no two apps on a device may share: it goes
/// by the app's id.
fn manifest_for(source: &str, id: &str) -> Result<String> {
    const FOLDERS: &str = "android:authorities=\"com.ngfxe.folders\"";
    if source.matches("android:authorities=").count() != 1 || !source.contains(FOLDERS) {
        bail!("android build: the manifest names its folders otherwise than {FOLDERS}");
    }
    Ok(source.replace(FOLDERS, &format!("android:authorities=\"{id}.folders\"")))
}

/// The manifest and the resources, as the file holds them.
fn resources(root: &Path, ask: &Ask, code: u32, tools: &Tools, work: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let res = work.join("res");
    for (rel, _) in crate::ship::desktop::app_files(&root.join(APP).join("res")) {
        copy(&root.join(APP).join("res").join(&rel), &res.join(&rel))?;
    }
    let aapt2 = tools.build.join("aapt2");
    let compiled = work.join("res.zip");
    run(
        clean(&aapt2)
            .arg("compile")
            .arg("--dir")
            .arg(&res)
            .arg("-o")
            .arg(&compiled),
        "aapt2 compile",
    )?;
    let source = root.join(APP).join("AndroidManifest.xml");
    let text = std::fs::read_to_string(&source).with_context(|| format!("cannot read {}", source.display()))?;
    let manifest = work.join("AndroidManifest.xml");
    std::fs::write(&manifest, manifest_for(&text, &ask.id)?)
        .with_context(|| format!("cannot write {}", manifest.display()))?;
    let linked = work.join("resources.apk");
    let mut c = clean(&aapt2);
    c.arg("link").arg("-o").arg(&linked);
    c.arg("--manifest").arg(&manifest);
    c.arg("-I").arg(&tools.platform);
    c.args([
        "--min-sdk-version",
        &MIN.to_string(),
        "--target-sdk-version",
        &FOR.to_string(),
    ]);
    c.args([
        "--version-code",
        &code.to_string(),
        "--version-name",
        &ask.version.to_string(),
    ]);
    c.args(["--rename-manifest-package", &ask.id]);
    if ask.debug {
        c.arg("--debug-mode");
    }
    run(c.arg(&compiled), "aapt2 link")?;
    ngfxe_zip::members(&read(&linked)?, &crate::util::tools::ZIP).context("aapt2's file")
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot make {}", dir.display()))?;
    }
    std::fs::copy(from, to).with_context(|| format!("cannot copy {}", from.display()))?;
    Ok(())
}

/// Whether `source` is a class of calls that only a newer Android has (`Since30.java`: Android's number 30 and later).
fn for_newer(source: &Path) -> bool {
    source
        .file_stem()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("Since"))
        .is_some_and(|n| n.parse::<u32>().is_ok())
}

/// The shell and the library it takes along (androidx.webkit), as Android runs them.
fn classes(root: &Path, tools: &Tools, work: &Path) -> Result<Vec<u8>> {
    let java = root.join(APP).join("java");
    let mut sources: Vec<PathBuf> = crate::ship::desktop::app_files(&java)
        .into_iter()
        .map(|(rel, _)| java.join(rel))
        .collect();
    sources.sort();
    let compile = |platform: &Path, to: &Path, sources: &[PathBuf], known: &Path| -> Result<()> {
        std::fs::create_dir_all(to)?;
        let mut c = clean(tools.java.join("javac"));
        // what is old in the newest Android is what the oldest one has
        c.args(["-source", "8", "-target", "8"]);
        c.arg("-Xlint:all,-options,-serial,-deprecation");
        c.arg("-bootclasspath").arg(platform);
        let lambdas = tools.build.join("core-lambda-stubs.jar");
        c.arg("-classpath")
            .arg(std::env::join_paths([
                lambdas.as_path(),
                tools.webkit.as_path(),
                known,
            ])?)
            .arg("-d")
            .arg(to);
        let what = format!("javac against {}", platform.display());
        let said = run(c.args(sources), &what)?;
        // not `-Werror`: webkit's classes name annotations that are left out here, which is a warning of no lint's
        if let Some(w) = said.lines().find(|l| l.contains(": warning: [")) {
            bail!("android build: {what}: {w}");
        }
        Ok(())
    };
    let made = work.join("classes");
    compile(&tools.platform, &made, &sources, &made)?;
    // the oldest Android's own look: everything but the classes for newer ones, which are known by name alone
    sources.retain(|s| !for_newer(s));
    match &tools.oldest {
        Some(oldest) => compile(oldest, &work.join("classes-oldest"), &sources, &made)?,
        None => println!("android build: calls that the oldest Android lacks are not looked for (--no-oldest)"),
    }
    let mut classes: Vec<PathBuf> = crate::ship::desktop::app_files(&made)
        .into_iter()
        .map(|(rel, _)| made.join(rel))
        .collect();
    classes.sort();
    let dex = work.join("dex");
    std::fs::create_dir_all(&dex)?;
    let mut c = tools.java("d8.jar", "com.android.tools.r8.D8");
    c.args(["--release", "--min-api", &MIN.to_string(), "--lib"])
        .arg(&tools.platform)
        .arg("--output")
        .arg(&dex)
        .args(&classes)
        .arg(&tools.webkit);
    run(&mut c, "d8")?;
    read(&dex.join("classes.dex"))
}

/// The page's files as the app carries them: the site's own, but for its other pages (their scripts stay: the page
/// takes from them), its service worker and what a skin package keeps for its makers.
pub(crate) fn page(site: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let skins = crate::ship::desktop::shipped_skins(site);
    crate::ship::desktop::app_files(site)
        .into_iter()
        .map(|(rel, _)| rel)
        .filter(|rel| {
            let hidden = rel.split('/').any(|s| s.starts_with('.'));
            // the core is the library: none of the page's modules, no worker of a site's
            let other = rel == "sw.js" || rel.ends_with("/index.html") || rel.ends_with(".wasm");
            !hidden && !other && rel.strip_prefix("skins/").is_none_or(|s| skins.contains(s))
        })
        .map(|rel| Ok((format!("{PAGE}{rel}"), read(&site.join(&rel))?)))
        .collect()
}

/// The page's third-party notices, with those of the library and the shell in the place of its modules', which the app
/// does not have: the app shows one file.
fn append_notices(root: &Path, entries: &mut [(String, Vec<u8>)]) -> Result<()> {
    use crate::ship::notices::{ANDROID, FILE, WEB_APP};
    let name = format!("{PAGE}{FILE}");
    let Some((_, page)) = entries.iter_mut().find(|(n, _)| *n == name) else {
        bail!("android build: the page has no {FILE}");
    };
    let all = String::from_utf8(std::mem::take(page)).context("the page's notices")?;
    let Some((npm, _)) = all.split_once(WEB_APP.heading) else {
        bail!("android build: the page's {FILE} has no part of its modules");
    };
    *page = format!("{npm}{}", ANDROID.render(root)?).into_bytes();
    Ok(())
}

/// The entries as one zip: what Android maps from the file stored, the rest deflated where that is smaller.
fn zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut w = ngfxe_zip::Writer::new(true);
    for (name, bytes) in entries {
        let at = ngfxe_zip::DosTime::EARLIEST;
        if stored(name) {
            w.add(name, bytes, at)
        } else {
            w.add_smallest(name, bytes, at)
        }
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    }
    w.finish().map_err(|e| anyhow::anyhow!("the app's file: {e}"))
}

/// Whether Android maps `name` from the file as it is.
pub(crate) fn stored(name: &str) -> bool {
    name == "resources.arsc" || [ARM, X86_64].iter().any(|p| p.library == name)
}

/// `apk` signed in its place with the debug key, which is made where there is none.
fn sign(tools: &Tools, target: &Path, apk: &Path) -> Result<()> {
    const PASS: &str = "throwaway";
    let key = target.join("xtask-tools").join("android-debug.jks");
    if !key.is_file() {
        std::fs::create_dir_all(target.join("xtask-tools"))?;
        run(
            clean(tools.java.join("keytool"))
                .args(["-genkeypair", "-keystore"])
                .arg(&key)
                .args(["-storepass", PASS, "-alias", "debug", "-dname", "CN=debug"])
                .args(["-keyalg", "RSA", "-keysize", "2048", "-validity", "10950"]),
            "keytool",
        )?;
    }
    let mut c = tools.java("apksigner.jar", "com.android.apksigner.ApkSignerTool");
    c.arg("sign")
        .arg("--ks")
        .arg(&key)
        .args(["--ks-pass", &format!("pass:{PASS}")]);
    c.args(["--min-sdk-version", &MIN.to_string(), "--alignment-preserved", "true"]);
    c.args(["--v1-signing-enabled", "false", "--v4-signing-enabled", "false"]);
    run(c.arg(apk), "apksigner")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An early build is told of its release, and a file whose maker gave no version of nothing.
    #[test]
    fn a_build_knows_itself_by_the_version_it_was_given() -> Result<()> {
        let of = |words: &[&str]| -> Result<Option<Version>> {
            let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
            let ask = Ask::read(&crate::util::tree::repo_root(), &words)?;
            Ok(ask.release().as_deref().and_then(Version::parse))
        };
        let release = of(&["--version", "0.5.0", "--build", "90"])?.context("a release's")?;
        assert_eq!(release.to_string(), "0.5.0");
        let early = of(&["--version", "0.5.0", "--build", "2"])?.context("an early build's")?;
        assert!(
            Version::parse("0.4.9") < Some(early.clone()) && early < release,
            "{early}"
        );
        assert!(early < of(&["--version", "0.5.0", "--build", "10"])?.context("a later one's")?);
        let first = of(&["--version", "0.6.0-rc.1", "--build", "2"])?.context("a first look's")?;
        assert!(first < Version::parse("0.6.0-rc.2").context("the next")?, "{first}");
        assert_eq!(of(&["--build", "90"])?, None);
        Ok(())
    }

    /// What people get is for the devices people have: the library for a PC's virtual device is a debug build's alone.
    #[test]
    fn a_library_for_a_pc_is_a_debug_builds_alone() -> Result<()> {
        let of = |words: &[&str]| -> Result<Processor> {
            let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
            Ok(Ask::read(&crate::util::tree::repo_root(), &words)?.processor)
        };
        assert_eq!(of(&["--x86-64", "--debug"])?, X86_64);
        assert_eq!(of(&["--debug"])?, ARM);
        assert_eq!(of(&["--version", "0.5.0", "--build", "90"])?, ARM);
        assert!(of(&["--x86-64"]).is_err());
        assert!(of(&["--x86-64", "--version", "0.5.0", "--build", "90"]).is_err());
        Ok(())
    }

    /// Two apps of one name there, and Android installs only the first: a debug build must stand beside the app.
    #[test]
    fn the_folders_go_by_the_apps_id() -> Result<()> {
        let source = std::fs::read_to_string(crate::util::tree::repo_root().join(APP).join("AndroidManifest.xml"))?;
        for id in [ID, DEBUG_ID] {
            let made = manifest_for(&source, id)?;
            assert!(
                made.contains(&format!("android:authorities=\"{id}.folders\"")),
                "{made}"
            );
            assert!(!made.contains("com.ngfxe.folders"), "{made}");
        }
        assert!(manifest_for("<provider android:authorities=\"a.b\" />", ID).is_err());
        Ok(())
    }

    #[test]
    fn a_class_for_newer_androids_says_so_in_its_name() {
        for (name, newer) in [
            ("java/com/ngfxe/Since30.java", true),
            ("java/com/ngfxe/Since.java", false),
            ("java/com/ngfxe/SinceThen.java", false),
            ("java/com/ngfxe/MainActivity.java", false),
        ] {
            assert_eq!(for_newer(Path::new(name)), newer, "{name}");
        }
    }

    /// The compiler takes a profile of another build and passes over what it doesn't know, so the build looks itself.
    #[test]
    fn a_profile_of_another_build_is_told_from_this_ones() {
        let so = b"\0_RNvCs1aB_9ngfxe_mcu4step\0_RINvNtCskZ9_9ngfxe_dsp3xlat3runNtCs1aB_9ngfxe_mcu3ArmE\0Cs_4\0";
        assert_eq!(
            crate_numbers(so),
            BTreeMap::from([
                ("ngfxe_dsp", BTreeSet::from([b"kZ9".as_slice()])),
                ("ngfxe_mcu", BTreeSet::from([b"1aB".as_slice()])),
            ])
        );
        // a crate that only the counting program has is no matter
        let same = b"\x81_RNvCs1aB_9ngfxe_mcu4step\x07_RNvCsq_9ngfxe_cli4main";
        assert_eq!(of_another(same, so), None);
        let other = b"\x81_RNvCs1aB_9ngfxe_mcu4step\x07_RNvCskZ8_9ngfxe_dsp3run";
        let why = of_another(other, so).unwrap_or_default();
        assert!(why.contains("1 of the 2 crates") && why.contains("ngfxe_dsp"), "{why}");
        assert!(of_another(b"_RNvCs1aB_4core3run", so).is_some());
    }

    #[test]
    fn a_library_in_pieces_is_told_from_one_optimised_as_a_whole() {
        let whole = b"\x7fELF\0\xff\xfe\0ngfxe_android.1f6c2b7d-cgu.0\0std.51d0c4be-cgu.0\0ngfxe_core\0";
        assert_eq!(apart(whole), BTreeSet::new());
        let pieces = b"ngfxe_android.1f6c-cgu.0\0ngfxe_xlat.a7-cgu.0\0ngfxe_xlat.a7-cgu.1\0ngfxe_dsp.b2-cgu.0";
        let apart: Vec<String> = apart(pieces).into_iter().collect();
        assert_eq!(apart, ["ngfxe_dsp", "ngfxe_xlat"]);
    }

    /// Without it Android hands our sound over in pieces of 43 ms and plays them a fifth of a second late; with it
    /// elsewhere, the desktop app's sound would change too.
    #[test]
    fn the_sound_asks_android_alone_for_its_fast_way_out() -> Result<()> {
        let path = crate::util::tree::repo_root().join("src/emulator/libs/app/ngfxe-app-driver/Cargo.toml");
        let driver: toml::Table = std::fs::read_to_string(path)?.parse()?;
        let targets = driver["target"].as_table().context("the driver's tables by target")?;
        let fast: Vec<&str> = targets
            .iter()
            .filter(|(_, table)| {
                let features = table
                    .get("dependencies")
                    .and_then(|d| d.get("cpal")?.get("features")?.as_array());
                features.is_some_and(|f| f.iter().any(|x| x.as_str() == Some("realtime")))
            })
            .map(|(target, _)| target.as_str())
            .collect();
        assert_eq!(fast, [r#"cfg(target_os = "android")"#]);
        Ok(())
    }
}
