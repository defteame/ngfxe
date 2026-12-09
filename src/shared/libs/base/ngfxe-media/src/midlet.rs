// SPDX-License-Identifier: MPL-2.0

//! A MIDlet suite as its JAR and its descriptor describe it (MIDP 1.0 §2.6): the MIDlets they name, and what a person is
//! shown of it ([`About`]): its name, its maker, its version and its icon.
//!
//! The descriptor (the JAD) speaks first and the JAR's manifest where it says nothing: one of them may be missing, cut short
//! or no list of attributes, and the other still tells. What a phone takes is stricter, and `ngfxe-content`'s to check.
//!
//! No more of a JAR is unpacked than its manifest ([`MAX_TEXT`]) and the icons it names ([`ICON_MAX`] each), and no more
//! of many JARs than the caller allows in all.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_zip::{Entry, Zip};

use crate::header::{PictureFormat, picture_format};
use crate::kind::DIRECTORY;
use crate::manifest::{Attributes, Grammar, MAX_TEXT};

/// The manifest's path in a JAR.
pub const MANIFEST: &str = "META-INF/MANIFEST.MF";

/// The largest icon read, bytes: the phones draw it at 16 to 41 pixels a side \[C\].
pub const ICON_MAX: usize = 64 * 1024;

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

impl MidletEntry {
    /// The MIDlet `number` whose attribute is `value`; `None` where that is not a name, an icon's path or nothing, and a
    /// class.
    #[must_use]
    pub fn parse(number: u32, value: &str) -> Option<MidletEntry> {
        let mut parts = value.split(',').map(|p| String::from(p.trim()));
        let m = MidletEntry {
            number,
            name: parts.next()?,
            icon: parts.next()?,
            class: parts.next()?,
        };
        (parts.next().is_none() && !m.name.is_empty() && !m.class.is_empty()).then_some(m)
    }
}

/// `MIDlet-<n>` → n.
fn number(name: &str) -> Option<u32> {
    let n = name.strip_prefix("MIDlet-")?;
    if n.is_empty() || n.len() > 4 || !n.bytes().all(|b| b.is_ascii_digit()) || n.starts_with('0') {
        return None;
    }
    n.parse().ok()
}

/// The `MIDlet-<n>` attributes of `lists`, by their numbers: each number once, as the first list that has it says.
#[must_use]
pub fn midlets<'a>(lists: &[&'a Attributes]) -> Vec<(u32, &'a str)> {
    let mut out: Vec<(u32, &str)> = lists
        .iter()
        .flat_map(|l| l.iter())
        .filter_map(|(k, v)| Some((number(k)?, v)))
        .collect();
    out.sort_by_key(|(n, _)| *n);
    out.dedup_by_key(|(n, _)| *n);
    out
}

/// The manifest among a JAR's `entries`: by its name, else by its name in another case.
#[must_use]
pub fn manifest_in(entries: &[Entry]) -> Option<&Entry> {
    let exact = entries.iter().find(|e| e.name == MANIFEST);
    exact.or_else(|| entries.iter().find(|e| e.name.eq_ignore_ascii_case(MANIFEST)))
}

/// An app's icon.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Icon {
    /// Its path in the JAR.
    pub path: String,
    /// The picture, a PNG by its first bytes.
    pub png: Vec<u8>,
}

/// What a person is shown of a suite, as far as its files say.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct About {
    /// Its name (`MIDlet-Name`), else its first MIDlet's.
    pub name: Option<String>,
    /// Who made it (`MIDlet-Vendor`).
    pub vendor: Option<String>,
    /// Its version (`MIDlet-Version`).
    pub version: Option<String>,
    /// The picture its `MIDlet-Icon` names, else its first MIDlet's.
    pub icon: Option<Icon>,
}

/// `s` without the spaces around it, where that is something.
fn some(s: &str) -> Option<&str> {
    Some(s.trim()).filter(|s| !s.is_empty())
}

/// `e`'s bytes, where they are at most `max`, and at most `left`, which they are taken from.
fn unpacked(zip: &Zip<'_>, e: &Entry, max: usize, left: &mut usize) -> Option<Vec<u8>> {
    let n = usize::try_from(e.size).ok().filter(|n| *n <= max)?;
    *left = left.checked_sub(n)?;
    zip.read_entry(e).ok()
}

impl About {
    /// The suite of `jar` and `jad`, either of which may be missing. `left` is how many bytes may still be unpacked, what
    /// was taken from it: with none left, the descriptor alone tells.
    #[must_use]
    pub fn read(jar: Option<&[u8]>, jad: Option<&[u8]>, left: &mut usize) -> About {
        let zip = jar.and_then(|j| Zip::read(j, &DIRECTORY).ok());
        let manifest = zip
            .as_ref()
            .and_then(|z| unpacked(z, manifest_in(z.entries())?, MAX_TEXT, left))
            .and_then(|t| Attributes::parse(&t, Grammar::Manifest).ok())
            .unwrap_or_default();
        let jad = jad
            .and_then(|t| Attributes::parse(t, Grammar::Jad).ok())
            .unwrap_or_default();
        let lists = [&jad, &manifest];
        let said = |name: &str| lists.iter().find_map(|l| some(l.get(name)?)).map(String::from);
        // its name and its icon alone: a MIDlet line no phone takes still has them
        let mut first = midlets(&lists).first().map_or("", |(_, v)| *v).split(',');
        let first = [first.next(), first.next()];
        let icons = lists.iter().filter_map(|l| l.get("MIDlet-Icon")).chain(first[1]);
        About {
            name: said("MIDlet-Name").or_else(|| first[0].and_then(some).map(String::from)),
            vendor: said("MIDlet-Vendor"),
            version: said("MIDlet-Version"),
            icon: zip.as_ref().and_then(|z| icon(z, icons, left)),
        }
    }
}

/// The first of `paths` that is a PNG picture in the JAR.
fn icon<'a>(zip: &Zip<'_>, paths: impl Iterator<Item = &'a str>, left: &mut usize) -> Option<Icon> {
    paths.filter_map(some).find_map(|p| {
        // a path from the JAR's top, with or without its slash
        let path = p.trim_start_matches('/');
        let png = unpacked(zip, zip.entry(path)?, ICON_MAX, left)?;
        (picture_format(&png, "") == Some(PictureFormat::Png)).then(|| Icon {
            path: String::from(path),
            png,
        })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use alloc::format;

    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1A\n\0\0\0\x0DIHDR\0\0\0\x10\0\0\0\x10\x08\x02\0\0\0";

    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = ngfxe_zip::Writer::new(false);
        for (n, b) in files {
            w.add(n, b, ngfxe_zip::DosTime::EARLIEST).unwrap();
        }
        w.finish().unwrap()
    }

    fn read(jar: Option<&[u8]>, jad: Option<&[u8]>) -> About {
        About::read(jar, jad, &mut usize::MAX.clone())
    }

    fn facts(a: &About) -> [Option<&str>; 4] {
        let icon = a.icon.as_ref().map(|i| i.path.as_str());
        [a.name.as_deref(), a.vendor.as_deref(), a.version.as_deref(), icon]
    }

    #[test]
    fn a_suite_is_told_by_its_descriptor_then_by_its_manifest() {
        let j = jar(&[
            (
                MANIFEST,
                b"Manifest-Version: 1.0\nMIDlet-Vendor: V\nMIDlet-Version: 0.7.6\nMIDlet-Name: Suite\nMIDlet-1: One, i.png, a.B\n",
            ),
            ("i.png", PNG),
            ("other.png", PNG),
        ]);
        assert_eq!(
            facts(&read(Some(&j), None)),
            [Some("Suite"), Some("V"), Some("0.7.6"), Some("i.png")]
        );
        // what the descriptor says goes before, and what it leaves empty is the manifest's
        let d = b"MIDlet-Name: Other\nMIDlet-Vendor:  \nMIDlet-Icon: /other.png\n";
        let a = read(Some(&j), Some(d));
        assert_eq!(facts(&a), [Some("Other"), Some("V"), Some("0.7.6"), Some("other.png")]);
        assert_eq!(a.icon.unwrap().png, PNG);
        // each alone, and neither
        assert_eq!(facts(&read(None, Some(d))), [Some("Other"), None, None, None]);
        assert_eq!(facts(&read(Some(&j[..40]), Some(b"no list"))), [None; 4]);
        assert_eq!(read(None, None), About::default());
    }

    #[test]
    fn a_suite_without_a_name_of_use_has_its_first_midlet_s() {
        let manifest = |lines: &str| jar(&[(MANIFEST, lines.as_bytes()), ("i.png", PNG), ("text.png", b"none")]);
        let j = manifest("MIDlet-Name: \nMIDlet-2: Two, /i.png, a.C\nMIDlet-1: One, , a.B\n");
        assert_eq!(facts(&read(Some(&j), None)), [Some("One"), None, None, None]);
        // a line no phone takes, and an icon that is missing or no PNG before one that is
        let j = manifest("MIDlet-1: One, i.png\nMIDlet-Icon: text.png\n");
        assert_eq!(
            facts(&read(Some(&j), Some(b"MIDlet-Icon: none.png\n")))[3],
            Some("i.png")
        );
    }

    #[test]
    fn no_more_is_unpacked_than_allowed() {
        let text = b"MIDlet-Name: N\nMIDlet-1: N, big.png, B\n";
        let big = [PNG, &alloc::vec![0; ICON_MAX]].concat();
        let j = jar(&[(MANIFEST, text), ("big.png", &big), ("i.png", PNG)]);
        assert_eq!(
            facts(&read(Some(&j), None)),
            [Some("N"), None, None, None],
            "a picture of no icon's length"
        );
        let d = b"MIDlet-Icon: i.png\n";
        for (allowed, want) in [
            (0, [None; 2]),
            (text.len(), [Some("N"), None]),
            (text.len() + PNG.len(), [Some("N"), Some("i.png")]),
        ] {
            let mut left = allowed;
            let a = About::read(Some(&j), Some(d), &mut left);
            assert_eq!([facts(&a)[0], facts(&a)[3]], want, "{allowed}");
        }
        // a manifest past a manifest's length is none
        let long = format!("MIDlet-Name: N\nA: {}\n", "x".repeat(MAX_TEXT));
        assert_eq!(read(Some(&jar(&[(MANIFEST, long.as_bytes())])), None), About::default());
    }

    #[test]
    fn a_midlet_s_number_is_taken_once_from_the_first_list() {
        let list = |t: &[u8]| Attributes::parse(t, Grammar::Jad).unwrap();
        let (a, b) = (
            list(b"MIDlet-2: b, , B\nMIDlet-01: no\nMIDlet-Name: n\n"),
            list(b"MIDlet-2: z, , Z\nMIDlet-1: a, , A\nMIDlet-12345: no\n"),
        );
        assert_eq!(midlets(&[&a, &b]), [(1, "a, , A"), (2, "b, , B")]);
        let m = MidletEntry::parse(1, " a , /i.png,b.C ").unwrap();
        assert_eq!(
            (m.name.as_str(), m.icon.as_str(), m.class.as_str()),
            ("a", "/i.png", "b.C")
        );
        for bad in ["a, , ", ", i, B", "a, b", "a, b, c, d", ""] {
            assert_eq!(MidletEntry::parse(1, bad), None, "{bad:?}");
        }
    }
}
