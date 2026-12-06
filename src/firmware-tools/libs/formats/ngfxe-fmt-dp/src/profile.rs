// SPDX-License-Identifier: MPL-2.0

//! Product profiles (`dp.pp`, `dp.ppu`): the settings a data package writes to a phone's product profile, and the
//! dictionary that names them.
//!
//! ```text
//! .ppu   PRODUCT_PROFILE_PHONE_SETTINGS_V.1.0 (V.1.1, V.2.0)
//!        PHONE / TYPE / Model = "<designator>" / SETS / Count = n / FEATURES
//!        <element> "<name>" COMBOBOX { <value> "<label>" }… | EDITFIELD <min> <max>; | CHECKBOX;
//!        /* … */ comments
//! .pp    [Product Profile #<GUID>] (optional) / SETS n / ELEMENTS m / SET k / <element> <value>…
//! ```
//!
//! Decoding a `.pp` needs the `.ppu` of the same package (the element count changes between packages): [`decode`] names
//! each element's value by the dictionary. Measured on the DCT-3 corpus's DCT-4 packages: the `.ppu` of two product
//! folders (`V.1.0`, `V.1.1`) and their `.pp` files; the DCT-3 packages' `.pp` is a different file, the profile word
//! ([`crate::dct3::profile_word`]).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::bad;
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source};

use crate::ini::decode_text;
use crate::{Leaf, TEXT_MAX, read_text};

/// `dp.pp`.
pub const PP: FormatId = FormatId::new("dp.pp");
/// `dp.ppu`.
pub const PPU: FormatId = FormatId::new("dp.ppu");

/// The dictionary's first line's prefix.
pub const PPU_MAGIC: &str = "PRODUCT_PROFILE_PHONE_SETTINGS_V.";

/// How a feature is edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureKind {
    /// A choice among labelled values.
    ComboBox(Vec<(u64, String)>),
    /// A number in a range.
    EditField(i64, i64),
    /// On or off.
    CheckBox,
    /// A kind this reader does not know (kept verbatim).
    Other(String),
}

/// One feature of a dictionary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feature {
    /// The element index.
    pub element: u32,
    /// The name.
    pub name: String,
    /// How it is edited.
    pub kind: FeatureKind,
}

/// A `.ppu` dictionary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dictionary {
    /// The version (`1.0`).
    pub version: String,
    /// `Model`.
    pub model: Option<String>,
    /// `SETS Count`.
    pub sets: Option<u32>,
    /// The features, in file order.
    pub features: Vec<Feature>,
}

/// Removes `/* … */` comments.
fn strip_comments(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out
}

/// Splits a line into tokens: words and `"quoted strings"` (quotes removed).
fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == ';' {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut s = String::new();
            for d in chars.by_ref() {
                if d == '"' {
                    break;
                }
                s.push(d);
            }
            out.push(s);
        } else {
            let mut s = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_whitespace() || d == '"' || d == ';' {
                    break;
                }
                s.push(d);
                chars.next();
            }
            out.push(s);
        }
    }
    out
}

fn number(t: &str) -> Option<u64> {
    if let Some(b) = t.strip_prefix("0b") {
        u64::from_str_radix(b, 2).ok()
    } else if let Some(h) = t.strip_prefix("0x") {
        u64::from_str_radix(h, 16).ok()
    } else {
        t.parse().ok()
    }
}

/// Parses a `.ppu` dictionary.
#[must_use]
pub fn dictionary(b: &[u8]) -> Option<Dictionary> {
    let (text, _) = decode_text(b);
    let first = text.lines().find(|l| !l.trim().is_empty())?.trim();
    let version = String::from(first.strip_prefix(PPU_MAGIC)?);
    let body = strip_comments(&text);
    let mut d = Dictionary {
        version,
        ..Dictionary::default()
    };
    let mut in_features = false;
    for raw in body.lines() {
        let line = raw.trim();
        let t = tokens(line);
        match t.first().map(String::as_str) {
            None => {}
            Some("Model") => d.model = t.get(2).cloned(),
            Some("Count") => d.sets = t.get(2).and_then(|v| v.parse().ok()),
            Some("FEATURES") => in_features = true,
            Some(first) if in_features => {
                // an element line: `<decimal> "<name>" <KIND> …`; an option line: `<value> "<label>"`
                let is_element = first.bytes().all(|c| c.is_ascii_digit())
                    && t.get(2)
                        .is_some_and(|k| !k.is_empty() && k.bytes().all(|c| c.is_ascii_uppercase()));
                if is_element && let Some(element) = first.parse::<u32>().ok() {
                    let name = t.get(1).cloned().unwrap_or_default();
                    let kind = match t.get(2).map(String::as_str) {
                        Some("COMBOBOX") => {
                            // inline pairs after the keyword (`0 "Context" 1 "Attach"`)
                            let mut opts = Vec::new();
                            let mut rest = t.get(3..).unwrap_or_default().iter();
                            while let (Some(v), Some(l)) = (rest.next(), rest.next()) {
                                if let Some(v) = number(v) {
                                    opts.push((v, l.clone()));
                                }
                            }
                            FeatureKind::ComboBox(opts)
                        }
                        Some("EDITFIELD") => FeatureKind::EditField(
                            t.get(3).and_then(|v| v.parse().ok()).unwrap_or(0),
                            t.get(4).and_then(|v| v.parse().ok()).unwrap_or(0),
                        ),
                        Some("CHECKBOX") => FeatureKind::CheckBox,
                        Some(other) => FeatureKind::Other(String::from(other)),
                        None => FeatureKind::Other(String::new()),
                    };
                    d.features.push(Feature { element, name, kind });
                } else if let (Some(v), Some(label), Some(last)) = (number(first), t.get(1), d.features.last_mut())
                    && let FeatureKind::ComboBox(opts) = &mut last.kind
                {
                    // an option line under the last combo box (`0b10100111 "EFR 1st, …"`)
                    opts.push((v, label.clone()));
                }
            }
            Some(_) => {}
        }
    }
    Some(d)
}

/// A `.pp` product profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// The GUID header, when present (`[Product Profile #…]`).
    pub guid: Option<String>,
    /// `SETS`.
    pub sets: u32,
    /// `ELEMENTS`.
    pub elements: u32,
    /// Each `SET`: its number and its `(element, value)` pairs.
    pub values: Vec<(u32, Vec<(u32, u64)>)>,
}

/// Parses a `.pp` profile of the `SETS`/`ELEMENTS`/`SET` form.
#[must_use]
pub fn profile(b: &[u8]) -> Option<Profile> {
    let (text, _) = decode_text(b);
    let mut p = Profile::default();
    let mut seen_sets = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(g) = line.strip_prefix("[Product Profile #") {
            p.guid = Some(String::from(g.trim_end_matches(']')));
            continue;
        }
        let t = tokens(line);
        match (t.first().map(String::as_str), t.get(1)) {
            (Some("SETS"), Some(n)) => {
                p.sets = n.parse().ok()?;
                seen_sets = true;
            }
            (Some("ELEMENTS"), Some(n)) => p.elements = n.parse().ok()?,
            (Some("SET"), Some(n)) => p.values.push((n.parse().ok()?, Vec::new())),
            (Some(e), Some(v)) if seen_sets => {
                let (e, v) = (e.parse().ok()?, number(v)?);
                p.values.last_mut()?.1.push((e, v));
            }
            _ => return None,
        }
    }
    (seen_sets && !p.values.is_empty()).then_some(p)
}

/// One decoded value: the element, its name, its value and the option's label when the dictionary has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The element.
    pub element: u32,
    /// The feature's name (`None` when the dictionary lacks the element).
    pub name: Option<String>,
    /// The value.
    pub value: u64,
    /// The option's label.
    pub label: Option<String>,
}

/// Names set `set`'s values by `dict` (the `.ppu` of the same package).
#[must_use]
pub fn decode(p: &Profile, set: u32, dict: &Dictionary) -> Vec<Decoded> {
    let Some((_, values)) = p.values.iter().find(|(n, _)| *n == set) else {
        return Vec::new();
    };
    values
        .iter()
        .map(|&(element, value)| {
            let f = dict.features.iter().find(|f| f.element == element);
            let label = f.and_then(|f| match &f.kind {
                FeatureKind::ComboBox(o) => o.iter().find(|(v, _)| *v == value).map(|(_, l)| l.clone()),
                _ => None,
            });
            Decoded {
                element,
                name: f.map(|f| f.name.clone()),
                value,
                label,
            }
        })
        .collect()
}

/// The `dp.ppu` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct PpuFormat;

impl Format for PpuFormat {
    fn id(&self) -> FormatId {
        PPU
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.head.starts_with(PPU_MAGIC.as_bytes()) {
            out.push(
                Candidate::new(PPU, 90, ProbeFit::Exact).because("PRODUCT_PROFILE_PHONE_SETTINGS_V.", Some(0..33)),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        dictionary(&read_text(src, "profile dictionary size")?).ok_or_else(|| bad(PPU, 0, "profile dictionary"))?;
        Ok(Box::new(Leaf::default()))
    }
}

/// The `dp.pp` format (the `SETS`/`ELEMENTS`/`SET` form).
#[derive(Clone, Copy, Debug, Default)]
pub struct PpFormat;

impl Format for PpFormat {
    fn id(&self) -> FormatId {
        PP
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len <= TEXT_MAX
            && (p.head.starts_with(b"SETS ") || p.head.starts_with(b"[Product Profile #"))
            && profile(p.head).is_some()
        {
            out.push(Candidate::new(PP, 85, ProbeFit::Exact).because("SETS / ELEMENTS / SET", None));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        profile(&read_text(src, "product profile size")?).ok_or_else(|| bad(PP, 0, "product profile"))?;
        Ok(Box::new(Leaf::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::{FeatureKind, decode, dictionary, profile};

    const PPU: &[u8] = b"PRODUCT_PROFILE_PHONE_SETTINGS_V.1.1\r\n\r\nPHONE\r\n  TYPE \r\n    Model = \"ABC-91\"\r\n\r\n  SETS\r\n    Count = 1\r\n  \r\n  FEATURES\r\n\
/*    0   \"Codec order\" COMBOBOX\r\n        0b1 \"one\"*/\r\n\
    0   \"Codec order\" COMBOBOX\r\n        0b10100111 \"EFR 1st\"\r\n        0b10000011 \"EFR only\"\r\n\
    2   \"Multislot class\" EDITFIELD 0 18;\r\n    3   \"A52\" CHECKBOX;\r\n    18  \"Online type\" COMBOBOX 0 \"Context\" 1 \"Attach\";\r\n";

    #[test]
    fn dictionaries_and_profiles() {
        let d = dictionary(PPU).unwrap();
        assert_eq!(
            (d.version.as_str(), d.model.as_deref(), d.sets),
            ("1.1", Some("ABC-91"), Some(1))
        );
        assert_eq!(d.features.len(), 4);
        assert_eq!(
            d.features[0].kind,
            FeatureKind::ComboBox(alloc::vec![(0xA7, "EFR 1st".into()), (0x83, "EFR only".into())])
        );
        assert_eq!(d.features[1].kind, FeatureKind::EditField(0, 18));
        assert_eq!(
            d.features[3].kind,
            FeatureKind::ComboBox(alloc::vec![(0, "Context".into()), (1, "Attach".into())])
        );
        let p = profile(b"SETS 1\r\nELEMENTS 3\r\n\r\nSET 1\r\n0 167\r\n2 6\r\n18 1\r\n").unwrap();
        assert_eq!((p.sets, p.elements, p.values[0].1.len()), (1, 3, 3));
        let dec = decode(&p, 1, &d);
        assert_eq!(dec[0].label.as_deref(), Some("EFR 1st"));
        assert_eq!(dec[2].label.as_deref(), Some("Attach"));
        assert!(profile(b"not a profile").is_none());
        assert!(dictionary(b"PRODUCT_PROFILE").is_none());
    }
}
