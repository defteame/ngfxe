// SPDX-License-Identifier: MPL-2.0

//! A MIDlet suite: a JAR with its manifest, and its JAD when one is given — checked as the phone's Java application
//! manager judges a suite (MIDP 1.0 §2.6), and a JAD made from a lone JAR's manifest in the shape of the phone's own
//! suites' JADs.
//!
//! What the manager needs (measured: a suite that breaks one of these is listed greyed, and only *Delete* is
//! offered): the JAD's `MIDlet-Name`, `MIDlet-Vendor` and `MIDlet-Version` equal to the manifest's, and its
//! `MIDlet-Jar-Size` equal to the JAR's length. A JAR alone is listed under its manifest's name and runs. So a given
//! JAD that disagrees with its JAR is refused here, before anything is sent.
//!
//! What MIDP 1.0 asks, and this reader with it: the manifest names the suite (`MIDlet-Name`, `MIDlet-Vendor`,
//! `MIDlet-Version`); `MIDlet-1` … and `MicroEdition-Profile`, `MicroEdition-Configuration` are in the JAD or the
//! manifest; each MIDlet's class is in the JAR. A suite for a later profile or configuration than the build runs (its
//! [`JavaPlatform`], a fact of each build: MIDP-1.0 and CLDC-1.0 on the first edition, MIDP-2.0 and CLDC-1.1 on the
//! 3220's 06.22) is taken with a warning naming the build ([`Suite::platform_warnings`]): nothing here knows what the
//! suite really calls.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use ngfxe_desc::content::JavaPlatform;

use crate::manifest::{AttrError, Attributes, Grammar};
use crate::zip::{JAR, Zip, ZipError};

/// The manifest's path in a JAR.
pub const MANIFEST: &str = "META-INF/MANIFEST.MF";

/// One MIDlet of a suite: `MIDlet-<n>: name, icon, class`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MidletEntry {
    /// `<n>`.
    pub number: u32,
    /// Its name on the phone's menu.
    pub name: String,
    /// Its icon's path in the JAR (may be empty).
    pub icon: String,
    /// Its class, dotted.
    pub class: String,
}

/// Why a suite was refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SuiteError {
    /// The JAR is not a readable archive.
    Zip(ZipError),
    /// The JAR has no manifest.
    NoManifest,
    /// The manifest cannot be read.
    Manifest(AttrError),
    /// The JAD cannot be read.
    Jad(AttrError),
    /// A required attribute is missing: its name, and where it was wanted.
    Missing(&'static str, &'static str),
    /// The JAD and the manifest disagree on an attribute: its name, the JAD's value, the manifest's.
    Mismatch(&'static str, String, String),
    /// The JAD's `MIDlet-Jar-Size` is not the JAR's length: the declared, the real.
    JarSize(String, usize),
    /// A `MIDlet-<n>` attribute is not `name, icon, class`.
    BadMidlet(String),
    /// A MIDlet's class is not in the JAR.
    NoClass(String),
}

impl fmt::Display for SuiteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SuiteError::Zip(e) => write!(f, "the JAR cannot be read: {e}"),
            SuiteError::NoManifest => write!(f, "the JAR has no manifest ({MANIFEST}): it is not a Java app"),
            SuiteError::Manifest(e) => write!(f, "the JAR's manifest cannot be read: {e}"),
            SuiteError::Jad(e) => write!(f, "the JAD cannot be read: {e}"),
            SuiteError::Missing(a, w) => write!(f, "{w} has no {a}"),
            SuiteError::Mismatch(a, jad, man) => write!(
                f,
                "the JAD says {a} is {jad:?} and the JAR's manifest says {man:?}: the phone would list the suite as \
                 broken"
            ),
            SuiteError::JarSize(d, n) => write!(
                f,
                "the JAD says the JAR is {d} bytes, and it is {n}: the phone would list the suite as broken"
            ),
            SuiteError::BadMidlet(v) => write!(f, "a MIDlet line {v:?} is not \"name, icon, class\""),
            SuiteError::NoClass(c) => write!(f, "the MIDlet class {c} is not in the JAR"),
        }
    }
}

impl core::error::Error for SuiteError {}

/// A checked suite.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Suite {
    /// The JAR.
    pub jar: Vec<u8>,
    /// The JAD given with it, as given.
    pub jad: Option<Vec<u8>>,
    /// The manifest's main section.
    pub manifest: Attributes,
    /// The given JAD's attributes (empty when none was given).
    pub descriptor: Attributes,
    /// `MIDlet-Name`.
    pub name: String,
    /// `MIDlet-Vendor`.
    pub vendor: String,
    /// `MIDlet-Version`.
    pub version: String,
    /// The MIDlets, in number order.
    pub midlets: Vec<MidletEntry>,
    /// `Nokia-MIDlet-Category` (the JAD's, else the manifest's).
    pub category: Option<String>,
    /// `MIDlet-Data-Size`, when given and a number.
    pub data_size: Option<u32>,
    /// `MicroEdition-Profile` (the JAD's, else the manifest's): one profile or several, space-separated.
    pub profile: String,
    /// `MicroEdition-Configuration` (the JAD's, else the manifest's).
    pub configuration: String,
}

/// A `MIDP-2.0` or `CLDC-1.1`: its name and its version, `None` when it is not one.
fn named_version(s: &str) -> Option<(&str, (u32, u32))> {
    let (name, v) = s.trim().rsplit_once('-')?;
    let (major, minor) = v.split_once('.')?;
    Some((name, (major.parse().ok()?, minor.parse().ok()?)))
}

/// Whether `asked` (one `MIDP-2.0`) is more than `runs` gives: another name, or a later version of the same.
fn asks_more(asked: &str, runs: &str) -> bool {
    match (named_version(asked), named_version(runs)) {
        (Some((a, av)), Some((r, rv))) => a != r || av > rv,
        _ => asked.trim() != runs.trim(),
    }
}

/// A JAR's class entry for a dotted class name.
fn class_path(class: &str) -> String {
    let mut p = class.replace('.', "/");
    p.push_str(".class");
    p
}

/// `MIDlet-<n>` → n.
fn midlet_number(name: &str) -> Option<u32> {
    let n = name.strip_prefix("MIDlet-")?;
    if n.is_empty() || n.len() > 4 || !n.bytes().all(|b| b.is_ascii_digit()) || n.starts_with('0') {
        return None;
    }
    n.parse().ok()
}

impl Suite {
    /// Checks `jar`, with `jad` when one is given.
    ///
    /// # Errors
    ///
    /// A [`SuiteError`] with the first thing the phone would not take.
    pub fn check(jar: &[u8], jad: Option<&[u8]>) -> Result<Suite, SuiteError> {
        let zip = Zip::read(jar, JAR).map_err(SuiteError::Zip)?;
        let entry = zip
            .entry(MANIFEST)
            .or_else(|| zip.entries().iter().find(|e| e.name.eq_ignore_ascii_case(MANIFEST)))
            .ok_or(SuiteError::NoManifest)?;
        let text = zip.read_entry(entry).map_err(SuiteError::Zip)?;
        let manifest = Attributes::parse(&text, Grammar::Manifest).map_err(SuiteError::Manifest)?;
        let descriptor = match jad {
            Some(j) => Attributes::parse(j, Grammar::Jad).map_err(SuiteError::Jad)?,
            None => Attributes::default(),
        };
        let req = |a: &'static str| -> Result<String, SuiteError> {
            let m = manifest.get(a).ok_or(SuiteError::Missing(a, "the JAR's manifest"))?;
            if jad.is_some() {
                let d = descriptor.get(a).ok_or(SuiteError::Missing(a, "the JAD"))?;
                if d != m {
                    return Err(SuiteError::Mismatch(a, String::from(d), String::from(m)));
                }
            }
            Ok(String::from(m))
        };
        let name = req("MIDlet-Name")?;
        let vendor = req("MIDlet-Vendor")?;
        let version = req("MIDlet-Version")?;
        if jad.is_some() {
            let declared = descriptor
                .get("MIDlet-Jar-Size")
                .ok_or(SuiteError::Missing("MIDlet-Jar-Size", "the JAD"))?;
            if declared.parse::<usize>().ok() != Some(jar.len()) {
                return Err(SuiteError::JarSize(String::from(declared), jar.len()));
            }
            descriptor
                .get("MIDlet-Jar-URL")
                .ok_or(SuiteError::Missing("MIDlet-Jar-URL", "the JAD"))?;
        }
        // either list: the JAD's first
        let either = |a: &str| descriptor.get(a).or_else(|| manifest.get(a));
        let mut midlets = Vec::new();
        for list in [&descriptor, &manifest] {
            for (k, v) in list.iter() {
                let Some(number) = midlet_number(k) else { continue };
                if midlets.iter().any(|m: &MidletEntry| m.number == number) {
                    continue;
                }
                let parts: Vec<&str> = v.split(',').map(str::trim).collect();
                if parts.len() != 3 || parts[0].is_empty() || parts[2].is_empty() {
                    return Err(SuiteError::BadMidlet(String::from(v)));
                }
                midlets.push(MidletEntry {
                    number,
                    name: String::from(parts[0]),
                    icon: String::from(parts[1]),
                    class: String::from(parts[2]),
                });
            }
        }
        midlets.sort_by_key(|m| m.number);
        if !midlets.iter().any(|m| m.number == 1) {
            return Err(SuiteError::Missing("MIDlet-1", "the suite (JAD or manifest)"));
        }
        for m in &midlets {
            if zip.entry(&class_path(&m.class)).is_none() {
                return Err(SuiteError::NoClass(m.class.clone()));
            }
        }
        let profile = String::from(
            either("MicroEdition-Profile")
                .ok_or(SuiteError::Missing(
                    "MicroEdition-Profile",
                    "the suite (JAD or manifest)",
                ))?
                .trim(),
        );
        let configuration = String::from(
            either("MicroEdition-Configuration")
                .ok_or(SuiteError::Missing(
                    "MicroEdition-Configuration",
                    "the suite (JAD or manifest)",
                ))?
                .trim(),
        );
        let category = either("Nokia-MIDlet-Category").map(String::from);
        let data_size = either("MIDlet-Data-Size").and_then(|v| v.trim().parse().ok());
        Ok(Suite {
            jar: jar.to_vec(),
            jad: jad.map(<[u8]>::to_vec),
            manifest,
            descriptor,
            name,
            vendor,
            version,
            midlets,
            category,
            data_size,
            profile,
            configuration,
        })
    }

    /// What the suite asks for that the build `title` may not give, against its Java platform `java` (a later profile
    /// or configuration than it runs), each naming the build; none when it asks for no more. A profile list asks for no
    /// more when one of its profiles is the build's or earlier. A build whose platform is unknown is reported as such.
    pub fn platform_warnings(&self, java: &JavaPlatform, title: &str) -> Vec<String> {
        let mut out = Vec::new();
        let profile = self.profile.as_str();
        match java.profile.value() {
            Some(runs) if self.profile.split_whitespace().all(|p| asks_more(p, runs)) => out.push(format!(
                "the suite asks for {profile}; {title} runs {runs}, and may refuse it or fail to run it"
            )),
            Some(_) => {}
            None => out.push(format!(
                "the suite asks for {profile}; which profile {title} runs is not known"
            )),
        }
        let configuration = self.configuration.as_str();
        match java.configuration.value() {
            Some(runs) if asks_more(configuration, runs) => out.push(format!(
                "the suite asks for {configuration}; {title} runs {runs}, and may refuse it or fail to run it"
            )),
            Some(_) => {}
            None => out.push(format!(
                "the suite asks for {configuration}; which configuration {title} runs is not known"
            )),
        }
        out
    }

    /// Whether the suite is a game (`Nokia-MIDlet-Category: Game`): the phone files a downloaded suite into Games
    /// when it is and into Applications otherwise \[C\].
    pub fn is_game(&self) -> bool {
        self.category.as_deref().is_some_and(|c| c.trim() == "Game")
    }

    /// The JAR's file name a given JAD points at, when its `MIDlet-Jar-URL` is a bare file name.
    pub fn jad_jar_name(&self) -> Option<&str> {
        let url = self.descriptor.get("MIDlet-Jar-URL")?;
        let bare = !url.contains(['/', '\\', ':', '?', '#']) && !url.is_empty();
        bare.then_some(url)
    }

    /// The JAD to write beside a JAR named `jar_name`: the given one, as given; else one made from the manifest in
    /// the shape of the phone's own suites' JADs — `MIDlet-<n>`, the name, the vendor, the version, the category,
    /// the size and the JAR's name \[C\], with the manifest's description, icon, info URL and data size.
    pub fn jad_for(&self, jar_name: &str) -> Vec<u8> {
        if let Some(j) = &self.jad {
            return j.clone();
        }
        let mut a = Attributes::default();
        for m in &self.midlets {
            a.set(
                &format!("MIDlet-{}", m.number),
                &format!("{}, {}, {}", m.name, m.icon, m.class),
            );
        }
        a.set("MIDlet-Name", &self.name);
        a.set("MIDlet-Vendor", &self.vendor);
        a.set("MIDlet-Version", &self.version);
        for opt in [
            "MIDlet-Description",
            "MIDlet-Icon",
            "MIDlet-Info-URL",
            "MIDlet-Data-Size",
        ] {
            if let Some(v) = self.manifest.get(opt) {
                a.set(opt, v);
            }
        }
        if let Some(c) = &self.category {
            a.set("Nokia-MIDlet-Category", c);
        }
        a.set("MIDlet-Jar-Size", &self.jar.len().to_string());
        a.set("MIDlet-Jar-URL", jar_name);
        a.to_jad()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::build_stored;

    const MANIFEST_TEXT: &[u8] =
        b"Manifest-Version: 1.0\r\nMIDlet-Name: T\r\nMIDlet-Vendor: V\r\nMIDlet-Version: 1.0\r\n\
MIDlet-1: T, , a.M\r\nMicroEdition-Profile: MIDP-1.0\r\nMicroEdition-Configuration: CLDC-1.0\r\n";

    fn jar() -> Vec<u8> {
        build_stored(&[(MANIFEST, MANIFEST_TEXT), ("a/M.class", &[0xCA, 0xFE, 0xBA, 0xBE])])
    }

    #[test]
    fn a_lone_jar_gets_a_jad_in_the_phone_s_shape() {
        let j = jar();
        let s = Suite::check(&j, None).unwrap();
        assert!(!s.is_game());
        let jad = s.jad_for("T.jar");
        let text = core::str::from_utf8(&jad).unwrap();
        assert_eq!(
            text,
            format!(
                "MIDlet-1: T, , a.M\r\nMIDlet-Name: T\r\nMIDlet-Vendor: V\r\nMIDlet-Version: 1.0\r\nMIDlet-Jar-Size: {}\r\n\
                 MIDlet-Jar-URL: T.jar\r\n",
                j.len()
            )
        );
        // the made JAD checks with its JAR
        assert!(Suite::check(&j, Some(&jad)).is_ok());
    }

    #[test]
    fn a_jad_that_disagrees_is_refused_in_words() {
        let j = jar();
        let good = format!(
            "MIDlet-Name: T\nMIDlet-Vendor: V\nMIDlet-Version: 1.0\nMIDlet-Jar-URL: T.jar\nMIDlet-Jar-Size: {}\n",
            j.len()
        );
        assert!(Suite::check(&j, Some(good.as_bytes())).is_ok());
        let bad = good.replace("MIDlet-Name: T", "MIDlet-Name: U");
        assert!(matches!(
            Suite::check(&j, Some(bad.as_bytes())),
            Err(SuiteError::Mismatch("MIDlet-Name", _, _))
        ));
        let size = good.replace(&format!("Size: {}", j.len()), &format!("Size: {}", j.len() + 10));
        let e = Suite::check(&j, Some(size.as_bytes())).unwrap_err();
        assert!(matches!(e, SuiteError::JarSize(..)));
        assert!(e.to_string().contains("broken"));
    }

    #[test]
    fn a_missing_class_or_manifest_is_refused() {
        let j = build_stored(&[(MANIFEST, MANIFEST_TEXT)]);
        assert_eq!(Suite::check(&j, None), Err(SuiteError::NoClass(String::from("a.M"))));
        let j = build_stored(&[("a/M.class", b"x")]);
        assert_eq!(Suite::check(&j, None), Err(SuiteError::NoManifest));
    }
}
