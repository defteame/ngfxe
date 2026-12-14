// SPDX-License-Identifier: MPL-2.0

//! The product-type designator grammars: `PREFIX-digits[letters]` after upper-casing and `_` → `-`.
//!
//! One algorithm ([`Grammar`]) over a table of prefixes, the most digits and the longest letter suffix. The kb holds
//! two grammars; [`GRAMMARS`] lists them in the order a spelling is tried:
//!
//! | Grammar | Prefixes | Digits | Suffix | Read by |
//! |---|---|---|---|---|
//! | [`GENERAL`] | [`PREFIXES`]: the prior work's list, the hardware matrix's, the census's two | 1–3 | 0–3 letters | the identity producers at `fw-runtime` and above (`ngfxe-fw-census`, the facade's census): [`normalise`], [`designators`] |
//! | [`DCT3`] | [`crate::dct3::PREFIXES`]: what the DCT-3 collection spells | 1–3 | 0–2 letters | the DCT-3 packages' readers: [`crate::dct3::normalise`] |
//!
//! The prefix tables stay two (a prefix is listed where it was attested; eleven are in both); the prefix type, the
//! normaliser and the compound-field reader are shared. [`normalise_any`] takes whichever grammar fits, for a reader of
//! all three generations.
//!
//! The image layer reads its own. `ngfxe-fw-mcu` never reaches the kb (`repo-policy.toml`'s `[layers.forbidden]`).
//! `ngfxe_fw_mcu::ident` keeps the designator field as the image spells it, and TIKU's second reading,
//! `ngfxe_fw_mcu::tiku::ident::designators`, names the products of a field spelled like the flash files' names, with no
//! prefix table: two or three capitals, one to four digits, every segment between `_` and `-` a number of the same
//! series. The readings differ where the separator is not just before the digits: `RM47_-48` names RM-47 and RM-48
//! there and RM-47 alone in [`designators`]. The emulator's TIKU identity is that reading's; the library census reads
//! the same block with this grammar (`ngfxe-fw-census`'s `probe::identity`).
//!
//! The prefixes, digit count and suffix length are tables because designator families grow. The prior work lists the
//! general grammar; prefixes cited `prior:matrix` are designators of the hardware matrix's DCT-4-family rows outside
//! that list ([`crate::products`]); `DTE` and `PT` are the two product types the census read with no document (the
//! catalog's `dct4/` folders). Callers keep the verbatim value; this only normalises.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A designator prefix of a grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    /// The prefix (`RH`, `RM`, `NHL`, …): one to four upper-case letters.
    pub id: &'static str,
    /// Where it comes from: a cited document, or where a corpus spells it.
    pub src: &'static str,
}

/// A designator grammar: `PREFIX-digits[letters]` over one table of prefixes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grammar {
    /// Its name (`general`, `dct3`), as the kb's digest and messages spell it.
    pub name: &'static str,
    /// Its prefixes.
    pub prefixes: &'static [Prefix],
    /// The most digits after the prefix.
    pub max_digits: usize,
    /// The longest letter suffix after the digits.
    pub max_suffix: usize,
}

/// The most digits after the prefix (the prior work's `\d{1,3}`).
pub const MAX_DIGITS: usize = 3;

/// The longest letter suffix after the digits (the prior work's `[A-Z]{0,3}`).
pub const MAX_SUFFIX: usize = 3;

/// The general grammar: [`PREFIXES`], one to three digits, up to three letters.
pub const GENERAL: Grammar = Grammar {
    name: "general",
    prefixes: PREFIXES,
    max_digits: MAX_DIGITS,
    max_suffix: MAX_SUFFIX,
};

/// DCT-3's grammar: the prefixes the DCT-3 collection spells ([`crate::dct3::PREFIXES`]), one to three digits, up to
/// two letters (`NSM-3D`, `NSD-1AW`).
pub const DCT3: Grammar = Grammar {
    name: "dct3",
    prefixes: crate::dct3::PREFIXES,
    max_digits: MAX_DIGITS,
    max_suffix: crate::dct3::MAX_SUFFIX,
};

/// Every grammar, in the order [`normalise_any`] tries them: the general one first.
pub const GRAMMARS: &[&Grammar] = &[&GENERAL, &DCT3];

/// Every prefix of the general grammar: the prior work's list, then the hardware matrix's additions (with row numbers),
/// then the census's two.
#[rustfmt::skip]
pub const PREFIXES: &[Prefix] = &[
    Prefix { id: "RH", src: "prior:work" },
    Prefix { id: "RM", src: "prior:work" },
    Prefix { id: "NHL", src: "prior:work" },
    Prefix { id: "NPL", src: "prior:work" },
    Prefix { id: "NHM", src: "prior:work" },
    Prefix { id: "NPM", src: "prior:work" },
    Prefix { id: "NEM", src: "prior:work" },
    Prefix { id: "NAM", src: "prior:work" },
    Prefix { id: "NPW", src: "prior:work" },
    Prefix { id: "NPC", src: "prior:work" },
    Prefix { id: "RAE", src: "prior:work" },
    Prefix { id: "RA", src: "prior:work" },
    Prefix { id: "TME", src: "prior:work" },
    Prefix { id: "TFE", src: "prior:work" },
    Prefix { id: "NKW", src: "prior:work" },
    Prefix { id: "NKC", src: "prior:work" },
    Prefix { id: "NHE", src: "prior:work" },
    Prefix { id: "NSB", src: "prior:work" },
    Prefix { id: "NMM", src: "prior:work" },
    Prefix { id: "RV", src: "prior:work" },
    Prefix { id: "NHC", src: "prior:work" },
    Prefix { id: "NPD", src: "prior:matrix row 180" },
    Prefix { id: "NPE", src: "prior:matrix row 330" },
    Prefix { id: "NHP", src: "prior:matrix row 336; prior:work (the NMPV slot NHP-2AX)" },
    Prefix { id: "NSM", src: "prior:matrix row 346" },
    Prefix { id: "DTX", src: "prior:matrix row 652" },
    Prefix { id: "DTE", src: "census:dct3 (DTE-1); the product catalog's dct4/d211-dte1" },
    Prefix { id: "PT", src: "census:dct3 (PT-6); the product catalog's dct4/remote-camera-pt6" },
];

/// A normalised designator (`RH-20`, `NHL-4U`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Designator(Box<str>);

impl Designator {
    /// The designator.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its prefix (`RH` of `RH-20`).
    #[must_use]
    pub fn prefix(&self) -> &str {
        self.0.split_once('-').map_or(&self.0, |(p, _)| p)
    }
}

impl fmt::Display for Designator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<Designator> for String {
    fn from(d: Designator) -> String {
        d.0.into_string()
    }
}

/// Where the run of bytes from `from` that `pred` takes ends: `from` itself when it takes none, never past `b.len()`.
fn run_end(b: &[u8], from: usize, pred: impl Fn(u8) -> bool) -> usize {
    b.get(from..).map_or(from, |r| {
        from.saturating_add(r.iter().take_while(|&&c| pred(c)).count())
    })
}

/// Where a designator's digits start after its prefix ends at `at`: past one `-` or `_` there.
fn digits_at(b: &[u8], at: usize) -> usize {
    if matches!(b.get(at), Some(b'-' | b'_')) {
        at.saturating_add(1)
    } else {
        at
    }
}

impl Grammar {
    /// Whether `prefix` (upper case) is a prefix of this grammar.
    #[must_use]
    pub fn is_prefix(&self, prefix: &str) -> bool {
        self.prefixes.iter().any(|x| x.id == prefix)
    }

    /// `prefix-digits+suffix` when the parts obey the grammar.
    fn build(&self, prefix: &str, digits: &str, suffix: &str) -> Option<Designator> {
        let ok = self.is_prefix(prefix)
            && (1..=self.max_digits).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
            && suffix.len() <= self.max_suffix
            && suffix.bytes().all(|b| b.is_ascii_uppercase());
        ok.then(|| Designator([prefix, "-", digits, suffix].concat().into_boxed_str()))
    }

    /// Normalises one designator: under the general grammar `RH_20`, `rh-20`, `RH20` and `rh20` all give `RH-20`;
    /// under DCT-3's `nsm3`, `nse-1` and `NSM3D` give `NSM-3`, `NSE-1` and `NSM-3D`. Anything else (a compound, a
    /// prefix the grammar does not list, too many digits or letters) gives `None`.
    #[must_use]
    pub fn normalise(&self, s: &str) -> Option<Designator> {
        let up = s.trim().to_ascii_uppercase();
        let b = up.as_bytes();
        let prefix_end = run_end(b, 0, |c| c.is_ascii_uppercase());
        let digits_from = digits_at(b, prefix_end);
        let digits_end = run_end(b, digits_from, |c| c.is_ascii_digit());
        if run_end(b, digits_end, |c| c.is_ascii_uppercase()) != b.len() {
            return None;
        }
        self.build(
            up.get(..prefix_end)?,
            up.get(digits_from..digits_end)?,
            up.get(digits_end..)?,
        )
    }

    /// Every designator in a compound field: `RH-30/31` → {RH-30, RH-31}; `RH-86_87` → {RH-86, RH-87}; `RH12_28_-` →
    /// {RH-12, RH-28}; `RH40+42` → {RH-40, RH-42}. A bare number continues the previous designator's prefix only when a
    /// separator (`/ _ + , &`) joins them with no space; duplicates are dropped, order kept.
    #[must_use]
    pub fn designators(&self, s: &str) -> Vec<Designator> {
        let up = s.to_ascii_uppercase();
        let b = up.as_bytes();
        let mut out: Vec<Designator> = Vec::new();
        let push = |t: Designator, out: &mut Vec<Designator>| {
            if !out.contains(&t) {
                out.push(t);
            }
        };
        let mut chain: Option<(String, usize)> = None; // (prefix, end of the last designator)
        let mut i = 0usize;
        while i < b.len() {
            let c = b.get(i).copied().unwrap_or(0);
            if c.is_ascii_uppercase() {
                // the letters run from `i`, and `b[i]` is one of them, so `prefix_end` is past `i`
                let prefix_end = run_end(b, i, |c| c.is_ascii_uppercase());
                let prev_alpha = i
                    .checked_sub(1)
                    .and_then(|k| b.get(k))
                    .is_some_and(u8::is_ascii_alphanumeric);
                let digits_from = digits_at(b, prefix_end);
                let digits_end = run_end(b, digits_from, |c| c.is_ascii_digit());
                let end = run_end(b, digits_end, |c| c.is_ascii_uppercase());
                let found = if prev_alpha || digits_end == digits_from {
                    None
                } else {
                    up.get(i..prefix_end).and_then(|p| {
                        let t = self.build(p, up.get(digits_from..digits_end)?, up.get(digits_end..end)?)?;
                        Some((p, t))
                    })
                };
                match found {
                    Some((p, t)) => {
                        chain = Some((String::from(p), end));
                        push(t, &mut out);
                        i = end;
                    }
                    None => {
                        chain = None;
                        i = prefix_end;
                    }
                }
            } else if c.is_ascii_digit() {
                let digits_end = run_end(b, i, |c| c.is_ascii_digit());
                let end = run_end(b, digits_end, |c| c.is_ascii_uppercase());
                let joined = chain.as_ref().filter(|(_, last)| {
                    i.checked_sub(1) == Some(*last)
                        && b.get(*last)
                            .is_some_and(|s| matches!(s, b'/' | b'_' | b'+' | b',' | b'&'))
                });
                match joined.and_then(|(p, _)| {
                    self.build(p, up.get(i..digits_end)?, up.get(digits_end..end)?)
                        .map(|t| (p.clone(), t))
                }) {
                    Some((p, t)) => {
                        chain = Some((p, end));
                        push(t, &mut out);
                    }
                    None => chain = None,
                }
                i = end;
            } else {
                i = i.saturating_add(1);
            }
        }
        out
    }
}

/// Normalises one designator of the general grammar ([`Grammar::normalise`] of [`GENERAL`]): `RH_20`, `rh-20`, `RH20`
/// and `rh20` all give `RH-20`.
#[must_use]
pub fn normalise(s: &str) -> Option<Designator> {
    GENERAL.normalise(s)
}

/// Normalises one designator by the first grammar of [`GRAMMARS`] that takes it: `rh20` gives `RH-20` (the general
/// grammar), `nse1` gives `NSE-1` (DCT-3's alone lists `NSE`).
#[must_use]
pub fn normalise_any(s: &str) -> Option<Designator> {
    GRAMMARS.iter().find_map(|g| g.normalise(s))
}

/// Every designator of the general grammar in a compound field ([`Grammar::designators`] of [`GENERAL`]).
#[must_use]
pub fn designators(s: &str) -> Vec<Designator> {
    GENERAL.designators(s)
}
