// SPDX-License-Identifier: MPL-2.0

//! `midlets`: the test MIDlet suites, built from `tests/midlets/` into `<target>/midlets/<suite>/`: each suite's JAR,
//! its classes preverified for CLDC (ProGuard's `-microedition` adds their `StackMap` attributes), and its JAD.
//!
//! A suite is a folder of `tests/midlets/` with its `suite.toml` (its name, vendor, version, configuration, profile,
//! permissions, Nokia category and MIDlets: what its JAD and manifest carry) and its sources under `src/`. They compile
//! against **the repository's stubs** (`tests/midlets/stubs/`: the CLDC 1.1, MIDP 2.0 and Mobile Media API
//! declarations the suites use, written from JSR-139, JSR-118 and JSR-135, never packaged), with no Nokia or Sun SDK,
//! for class version 47 (`-source 1.3 -target 1.3`), which a CLDC 1.1 phone reads.
//!
//! The tools are outside the repository: **a JDK 8** (`NGFXE_JDK`, its home; or one unpacked under
//! `<target>/xtask-tools/` as `jdk*`; or `javac` on `PATH`) — a later JDK cannot write class version 47 — and
//! **ProGuard 7** (`NGFXE_PROGUARD`, its home or its `proguard.jar`; or one unpacked under `<target>/xtask-tools/` as
//! `proguard*`), run by that JDK's `java`; only its preverifier works here (no shrinking, optimisation or renaming).
//! The suites are unsigned: no key or certificate is made here (signing is a step of its own).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::util::tools::{exe, unpacked};

const USAGE: &str = "usage: cargo xtask midlets [SUITE...]";

/// The suites' folder, from the repository's root.
const SOURCE: &str = "tests/midlets";

/// The stubs' folder in [`SOURCE`] (no suite).
const STUBS: &str = "stubs";

/// The Java release the classes are written for: class version 47.
const RELEASE: &str = "1.3";

/// A manifest line's most bytes, its line break left out (the JAR file specification).
const MANIFEST_LINE: usize = 72;

/// A suite's `suite.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suite {
    name: String,
    vendor: String,
    /// `major.minor[.micro]` (MIDP 2.0's `MIDlet-Version`).
    version: String,
    /// `MicroEdition-Configuration`, `CLDC-1.1` say.
    configuration: String,
    /// `MicroEdition-Profile`, `MIDP-2.0` say.
    profile: String,
    #[serde(default)]
    permissions: Vec<String>,
    /// `Nokia-MIDlet-Category`: where a Nokia phone lists the suite (`Game`: under *Games*); none by default.
    #[serde(default)]
    category: Option<String>,
    midlets: Vec<Midlet>,
}

/// One of a suite's MIDlets (its `MIDlet-<n>` attribute).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Midlet {
    name: String,
    /// The icon's path in the JAR; none by default.
    #[serde(default)]
    icon: String,
    class: String,
}

impl Suite {
    fn parse(text: &str) -> Result<Suite> {
        let s: Suite = toml::from_str(text)?;
        ensure!(!s.midlets.is_empty(), "a suite has one MIDlet at least");
        let version_ok = {
            let parts: Vec<&str> = s.version.split('.').collect();
            (2..=3).contains(&parts.len())
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit()))
        };
        ensure!(version_ok, "version `{}` is not major.minor[.micro]", s.version);
        for (key, value) in s.attributes() {
            ensure!(!value.trim().is_empty(), "{key} is empty");
            ensure!(
                value.is_ascii() && !value.contains(['\r', '\n']),
                "{key} is not one line of ASCII"
            );
        }
        Ok(s)
    }

    /// The attributes the JAD and the manifest share, in their order.
    fn attributes(&self) -> Vec<(String, String)> {
        let mut a = vec![
            ("MIDlet-Name".to_owned(), self.name.clone()),
            ("MIDlet-Vendor".to_owned(), self.vendor.clone()),
            ("MIDlet-Version".to_owned(), self.version.clone()),
        ];
        for (i, m) in self.midlets.iter().enumerate() {
            a.push((
                format!("MIDlet-{}", i + 1),
                format!("{}, {}, {}", m.name, m.icon, m.class),
            ));
        }
        if !self.permissions.is_empty() {
            a.push(("MIDlet-Permissions".to_owned(), self.permissions.join(",")));
        }
        a.push(("MicroEdition-Configuration".to_owned(), self.configuration.clone()));
        a.push(("MicroEdition-Profile".to_owned(), self.profile.clone()));
        if let Some(c) = &self.category {
            a.push(("Nokia-MIDlet-Category".to_owned(), c.clone()));
        }
        a
    }
}

/// The JAR's manifest: its main section, CR LF line breaks, a line longer than [`MANIFEST_LINE`] bytes continued on
/// lines that start with a space.
fn manifest(attributes: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut line = |text: &str| {
        let mut rest = text;
        let mut room = MANIFEST_LINE;
        while rest.len() > room {
            let mut cut = room;
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            out.push_str(&rest[..cut]);
            out.push_str("\r\n ");
            rest = &rest[cut..];
            room = MANIFEST_LINE - 1;
        }
        out.push_str(rest);
        out.push_str("\r\n");
    };
    line("Manifest-Version: 1.0");
    for (k, v) in attributes {
        line(&format!("{k}: {v}"));
    }
    out.push_str("\r\n");
    out
}

/// The JAD: the attributes, then the JAR's URL (beside it) and size; LF line breaks, as a JAD of record has them.
fn jad(attributes: &[(String, String)], jar_name: &str, jar_size: u64) -> String {
    let mut out = String::new();
    for (k, v) in attributes {
        out.push_str(&format!("{k}: {v}\n"));
    }
    out.push_str(&format!("MIDlet-Jar-URL: {jar_name}\nMIDlet-Jar-Size: {jar_size}\n"));
    out
}

/// The tools a build runs.
struct Tools {
    javac: PathBuf,
    java: PathBuf,
    proguard: PathBuf,
}

/// `javac -version`'s release when it is 8 or earlier (`javac 1.8.0_…`): one that writes class version 47.
fn writes_version_47(javac: &Path) -> Option<String> {
    let out = Command::new(javac).arg("-version").output().ok()?;
    let text = crate::util::process::merged(&out);
    let release = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("javac "))?
        .trim()
        .to_owned();
    let minor: u32 = release.strip_prefix("1.")?.split(['.', '_']).next()?.parse().ok()?;
    (minor <= 8).then_some(release)
}

fn find_tools(target: &Path) -> Result<Tools> {
    let jdk = |home: &Path| {
        let bin = home.join("bin");
        (bin.join(exe("javac")), bin.join(exe("java")))
    };
    let (javac, java) = if let Some(home) = std::env::var_os(crate::util::env::JDK) {
        let (javac, java) = jdk(Path::new(&home));
        if writes_version_47(&javac).is_none() {
            bail!(
                "midlets: NGFXE_JDK ({}) is not a JDK 8's home",
                PathBuf::from(home).display()
            );
        }
        (javac, java)
    } else {
        unpacked(target, "jdk")
            .iter()
            .map(|h| jdk(h))
            .chain(std::iter::once((
                PathBuf::from(exe("javac")),
                PathBuf::from(exe("java")),
            )))
            .find(|(javac, _)| writes_version_47(javac).is_some())
            .with_context(|| {
                format!(
                    "midlets: no JDK 8: set NGFXE_JDK to one's home, or unpack one under {} (a later JDK cannot \
                     write class version 47)",
                    target.join("xtask-tools").display()
                )
            })?
    };
    let jar_of = |p: PathBuf| {
        if p.is_file() {
            p
        } else {
            p.join("lib").join("proguard.jar")
        }
    };
    let proguard = match std::env::var_os(crate::util::env::PROGUARD) {
        Some(p) => {
            let jar = jar_of(PathBuf::from(&p));
            ensure!(
                jar.is_file(),
                "midlets: NGFXE_PROGUARD ({}) is neither ProGuard's home nor its proguard.jar",
                PathBuf::from(p).display()
            );
            jar
        }
        None => unpacked(target, "proguard")
            .into_iter()
            .map(jar_of)
            .find(|j| j.is_file())
            .with_context(|| {
                format!(
                    "midlets: no ProGuard: set NGFXE_PROGUARD to its home, or unpack it under {}",
                    target.join("xtask-tools").display()
                )
            })?,
    };
    Ok(Tools { javac, java, proguard })
}

/// The `.java` files under `dir`, sorted.
fn sources(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))? {
            let p = e?.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "java") {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// A path as the tools' files read it: forward slashes, quoted.
fn quoted(p: &Path, quote: char) -> String {
    format!("{quote}{}{quote}", p.to_string_lossy().replace('\\', "/"))
}

/// A folder made empty.
fn fresh(dir: &Path) -> Result<()> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).with_context(|| format!("cannot empty {}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).with_context(|| format!("cannot make {}", dir.display()))
}

/// Runs a tool; its output is shown only when it fails.
fn run_tool(cmd: &mut Command, what: &str) -> Result<()> {
    let out = cmd.output().with_context(|| format!("midlets: cannot start {what}"))?;
    if !out.status.success() {
        bail!(
            "midlets: {what} failed:\n{}",
            crate::util::process::tail(&crate::util::process::merged(&out), 40)
        );
    }
    Ok(())
}

/// `javac` over `files` into `out`, against `boot` alone (the stubs: no JDK class is seen).
fn javac(tools: &Tools, files: &[PathBuf], boot: &Path, out: &Path, what: &str) -> Result<()> {
    let list = out.with_extension("files");
    let text: String = files.iter().map(|f| quoted(f, '"') + "\n").collect();
    std::fs::write(&list, text).with_context(|| format!("cannot write {}", list.display()))?;
    run_tool(
        Command::new(&tools.javac)
            .args([
                "-source",
                RELEASE,
                "-target",
                RELEASE,
                "-Xlint:-options",
                "-encoding",
                "UTF-8",
                "-g:none",
            ])
            .arg("-bootclasspath")
            .arg(boot)
            .args(["-extdirs", ""])
            .arg("-d")
            .arg(out)
            .arg(format!("@{}", list.display())),
        what,
    )
}

/// One suite built: its folder's name, the JAR and the JAD written.
fn build_suite(tools: &Tools, dir: &Path, stubs: &Path, out: &Path) -> Result<(PathBuf, PathBuf)> {
    let slug = dir
        .file_name()
        .context("a suite's folder has a name")?
        .to_string_lossy()
        .into_owned();
    let toml_path = dir.join("suite.toml");
    let text = std::fs::read_to_string(&toml_path).with_context(|| format!("cannot read {}", toml_path.display()))?;
    let suite = Suite::parse(&text).with_context(|| format!("midlets: {}", toml_path.display()))?;
    let files = sources(&dir.join("src"))?;
    ensure!(!files.is_empty(), "midlets: {slug} has no sources under src/");
    let build = out.join("build");
    let classes = build.join("classes");
    fresh(&classes)?;
    javac(tools, &files, stubs, &classes, &format!("javac ({slug})"))?;
    let attributes = suite.attributes();
    let meta = classes.join("META-INF");
    std::fs::create_dir_all(&meta)?;
    std::fs::write(meta.join("MANIFEST.MF"), manifest(&attributes))?;
    let jar = out.join(format!("{slug}.jar"));
    if jar.exists() {
        std::fs::remove_file(&jar)?;
    }
    let config = build.join("proguard.pro");
    std::fs::write(
        &config,
        format!(
            "-injars {}\n-outjars {}\n-libraryjars {}\n-microedition\n-dontshrink\n-dontoptimize\n-dontobfuscate\n",
            quoted(&classes, '\''),
            quoted(&jar, '\''),
            quoted(stubs, '\'')
        ),
    )?;
    run_tool(
        Command::new(&tools.java)
            .arg("-jar")
            .arg(&tools.proguard)
            .arg(format!("@{}", config.display())),
        &format!("ProGuard ({slug})"),
    )?;
    let size = std::fs::metadata(&jar)
        .with_context(|| format!("midlets: ProGuard left no {}", jar.display()))?
        .len();
    let jad_path = out.join(format!("{slug}.jad"));
    std::fs::write(&jad_path, jad(&attributes, &format!("{slug}.jar"), size))?;
    Ok((jar, jad_path))
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if rest.iter().any(|a| a.starts_with('-')) {
        bail!("{USAGE}");
    }
    for line in build(root, rest)? {
        println!("{line}");
    }
    Ok(true)
}

/// Whether a JDK 8 and ProGuard are found ([`find_tools`]): `Err` saying what is missing and where it is looked for.
pub(crate) fn tools_found(root: &Path) -> Result<(), String> {
    let target = crate::util::workspace::target_dir(root).map_err(|e| format!("{e:#}"))?;
    find_tools(&target).map(|_| ()).map_err(|e| format!("{e:#}"))
}

/// The suites `rest` names (every suite when none) built into `<target>/midlets/`: the lines saying what was written.
pub(crate) fn build(root: &Path, rest: &[String]) -> Result<Vec<String>> {
    let mut said = Vec::new();
    let start = Instant::now();
    let source = root.join(SOURCE);
    let mut suites: Vec<PathBuf> = std::fs::read_dir(&source)
        .with_context(|| format!("cannot read {}", source.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("suite.toml").is_file())
        .collect();
    suites.sort();
    if !rest.is_empty() {
        for want in rest {
            ensure!(
                suites.iter().any(|s| s.file_name().is_some_and(|n| n == want.as_str())),
                "midlets: no suite `{want}` in {SOURCE}"
            );
        }
        suites.retain(|s| s.file_name().is_some_and(|n| rest.iter().any(|w| n == w.as_str())));
    }
    let target = crate::util::workspace::target_dir(root)?;
    let tools = find_tools(&target)?;
    let out = target.join("midlets");
    let stubs = out.join(STUBS);
    fresh(&stubs)?;
    javac(
        &tools,
        &sources(&source.join(STUBS))?,
        &stubs,
        &stubs,
        "javac (the stubs)",
    )?;
    for dir in &suites {
        let name = dir.file_name().context("a suite's folder has a name")?;
        let (jar, jad) = build_suite(&tools, dir, &stubs, &out.join(name))?;
        said.push(format!(
            "midlets: {} ({} bytes) and {}",
            jar.display(),
            std::fs::metadata(&jar)?.len(),
            jad.display()
        ));
    }
    said.push(format!(
        "midlets: {} built in {:.1} s",
        suites.len(),
        start.elapsed().as_secs_f64()
    ));
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = r#"
name = "probe"
vendor = "ngfxe"
version = "1.0.0"
configuration = "CLDC-1.1"
profile = "MIDP-2.0"
permissions = ["javax.microedition.io.Connector.lcif", "javax.microedition.io.Connector.http"]
midlets = [{ name = "probe", class = "a.b.Probe" }]
"#;

    #[test]
    fn a_suites_attributes_are_its_jads_and_its_manifests() {
        let s = Suite::parse(PROBE).unwrap();
        let a = s.attributes();
        let names: Vec<&str> = a.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "MIDlet-Name",
                "MIDlet-Vendor",
                "MIDlet-Version",
                "MIDlet-1",
                "MIDlet-Permissions",
                "MicroEdition-Configuration",
                "MicroEdition-Profile"
            ]
        );
        assert_eq!(a[3].1, "probe, , a.b.Probe");
        assert_eq!(
            a[4].1,
            "javax.microedition.io.Connector.lcif,javax.microedition.io.Connector.http"
        );
        let j = jad(&a, "probe.jar", 1234);
        assert!(j.ends_with("MIDlet-Jar-URL: probe.jar\nMIDlet-Jar-Size: 1234\n"), "{j}");
        assert!(!j.contains('\r'));
    }

    #[test]
    fn a_long_manifest_line_is_continued_after_72_bytes() {
        let s = Suite::parse(PROBE).unwrap();
        let m = manifest(&s.attributes());
        assert!(m.starts_with("Manifest-Version: 1.0\r\nMIDlet-Name: probe\r\n"), "{m}");
        assert!(m.ends_with("MicroEdition-Profile: MIDP-2.0\r\n\r\n"), "{m}");
        for line in m.split("\r\n") {
            assert!(line.len() <= MANIFEST_LINE, "{line}");
        }
        // the permissions' line is continued, and joins back whole
        let joined = m.replace("\r\n ", "");
        assert!(joined.contains(
            "MIDlet-Permissions: javax.microedition.io.Connector.lcif,javax.microedition.io.Connector.http\r\n"
        ));
        assert!(m.contains("\r\n "), "{m}");
    }

    #[test]
    fn a_suite_with_a_bad_version_or_no_midlet_is_refused() {
        let bad = PROBE.replace("1.0.0", "1.0.0.0");
        assert!(Suite::parse(&bad).unwrap_err().to_string().contains("major.minor"));
        let none = PROBE.replace(r#"midlets = [{ name = "probe", class = "a.b.Probe" }]"#, "midlets = []");
        assert!(Suite::parse(&none).is_err());
        let unknown = format!("{PROBE}colour = \"red\"\n");
        assert!(Suite::parse(&unknown).is_err());
    }

    #[test]
    fn a_category_is_the_last_attribute() {
        let s = Suite::parse(&format!("category = \"Game\"\n{PROBE}")).unwrap();
        let a = s.attributes();
        assert_eq!(a.last(), Some(&("Nokia-MIDlet-Category".to_owned(), "Game".to_owned())));
        assert!(
            !Suite::parse(PROBE)
                .unwrap()
                .attributes()
                .iter()
                .any(|(k, _)| k.starts_with("Nokia"))
        );
    }

    #[test]
    fn the_suites_in_the_repository_read() {
        let source = crate::util::tree::repo_root().join(SOURCE);
        let mut n = 0;
        for e in std::fs::read_dir(&source).unwrap() {
            let toml_path = e.unwrap().path().join("suite.toml");
            if toml_path.is_file() {
                Suite::parse(&std::fs::read_to_string(&toml_path).unwrap()).unwrap();
                n += 1;
            }
        }
        assert!(n >= 1, "tests/midlets holds a suite");
    }
}
