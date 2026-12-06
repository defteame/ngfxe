// SPDX-License-Identifier: MPL-2.0

//! Facts with evidence (`docs/architecture/phones-as-data.md#facts-with-evidence`).
//!
//! Every hardware value a descriptor holds is a [`Fact`]: [`Fact::Known`] with its evidence, [`Fact::Candidates`]
//! when sources disagree (each with its evidence, one chosen), or [`Fact::Unknown`] with the reason. A machine that
//! needs an unknown value refuses ([`Fact::require`]); it never invents one.
//!
//! A fact holds a *value type*, one implementing [`FactValue`]: the primitives and this crate's plain value structs (a
//! JEDEC triple, a memory window, an entry rule …). A *descriptor type*, whose fields are facts, never implements it.
//! `cargo xtask check-facts` tells the two apart by the `impl FactValue` lines (the rule: this crate's README).

use core::fmt;

/// An evidence tag (`CONTRIBUTING.md#evidence-tags`); the framework's type, which models' notes use too.
pub use ngfxe_emu_core::evidence::Tag;

/// A citation: where a value was established, as namespaced keys, `; `-separated.
///
/// Every citation is compiled in: some are shown to a person (a legality rule's bulletin, in the resolver's refusals
/// and `--board list`); the rest document their values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cite(&'static str);

/// `{:?}` prints `Cite(..)`, so a failure message names the value, not its source. The machine digest never reads
/// `{:?}` (`crate::digest`).
impl fmt::Debug for Cite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cite(..)")
    }
}

/// A citation serialises as its text.
#[cfg(feature = "serde")]
impl serde::Serialize for Cite {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

/// The citation namespaces: a source id of the product catalog's `sources.yaml` (`survey:boards`, `doc:<set>/...`),
/// ngfxe's own code and tests (`ngfxe:tests/...`), or the catalog itself.
const NAMESPACES: [&str; 11] = [
    "census:",
    "prior:",
    "doc:",
    "reading:",
    "design:",
    "scope:",
    "survey:",
    "listing:",
    "web:",
    "ngfxe:",
    "product catalog",
];

impl Cite {
    /// A citation that documents a value.
    pub const fn doc(text: &'static str) -> Self {
        Cite(text)
    }

    /// Its text.
    pub const fn text(&self) -> &'static str {
        self.0
    }

    /// Whether it names its source: one of its keys is in a citation namespace (`NAMESPACES`). Every citation the
    /// descriptors hold must; `ngfxe-catalogue`'s `tests/descriptors.rs` and the content caps' tests check it.
    pub fn names_source(&self) -> bool {
        NAMESPACES.iter().any(|ns| self.0.contains(ns))
    }
}

/// The evidence behind one value: its tag and its [`Cite`]ation ([`Ev::src`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Ev {
    /// How the value is known.
    #[cfg_attr(feature = "serde", serde(serialize_with = "serialize_tag"))]
    pub tag: Tag,
    /// Where.
    cite: Cite,
}

/// Serialises a tag as a unit variant, by name (`C` … `R`); the framework's `Tag` has no serde impl.
#[cfg(feature = "serde")]
fn serialize_tag<S: serde::Serializer>(tag: &Tag, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_unit_variant("Tag", *tag as u32, tag.name())
}

impl Ev {
    /// Evidence with an explicit tag and a documenting citation ([`Cite::doc`]).
    pub const fn new(tag: Tag, src: &'static str) -> Self {
        Ev {
            tag,
            cite: Cite::doc(src),
        }
    }

    /// Where: one or more citations, `; `-separated.
    pub const fn src(&self) -> &'static str {
        self.cite.text()
    }

    /// The citation.
    pub const fn cite(&self) -> Cite {
        self.cite
    }

    /// `\[C\]`: measured or read directly.
    pub const fn c(src: &'static str) -> Self {
        Ev::new(Tag::C, src)
    }

    /// `\[D\]`: derived, the reasoning at the source.
    pub const fn d(src: &'static str) -> Self {
        Ev::new(Tag::D, src)
    }

    /// `\[S\]`: plausible and chosen.
    pub const fn s(src: &'static str) -> Self {
        Ev::new(Tag::S, src)
    }

    /// `\[U\]`: unknown, a hypothesis kept live.
    pub const fn u(src: &'static str) -> Self {
        Ev::new(Tag::U, src)
    }

    /// `\[R\]`: a facts-only source.
    pub const fn r(src: &'static str) -> Self {
        Ev::new(Tag::R, src)
    }
}

impl fmt::Display for Ev {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.tag.bracketed(), self.src())
    }
}

/// A plain value a [`Fact`] may hold.
///
/// Implemented for the primitives, their slices, arrays and options, and this crate's value types. A descriptor type
/// (one that holds facts or references descriptors) never implements it; `cargo xtask check-facts` relies on that to
/// find a bare hardware value in a descriptor.
pub trait FactValue: Copy + fmt::Debug + 'static {}

impl FactValue for u8 {}
impl FactValue for u16 {}
impl FactValue for u32 {}
impl FactValue for u64 {}
impl FactValue for bool {}
impl FactValue for &'static str {}
impl<T: FactValue> FactValue for Option<T> {}
impl<T: FactValue> FactValue for &'static [T] {}
impl<T: FactValue, const N: usize> FactValue for [T; N] {}

/// A hardware value with its evidence.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Fact<T: FactValue> {
    /// The value, and how it is known.
    Known(T, Ev),
    /// Sources disagree: every candidate with its own evidence, and the one a machine uses.
    Candidates {
        /// The candidates, each with the evidence for it.
        values: &'static [(T, Ev)],
        /// The index in `values` a machine uses.
        chosen: usize,
    },
    /// Not known, with the reason. A machine that needs the value refuses.
    Unknown(&'static str),
}

impl<T: FactValue> Fact<T> {
    /// `\[C\]`: a value measured or read directly.
    pub const fn c(value: T, src: &'static str) -> Self {
        Fact::Known(value, Ev::c(src))
    }

    /// `\[D\]`: a derived value.
    pub const fn d(value: T, src: &'static str) -> Self {
        Fact::Known(value, Ev::d(src))
    }

    /// `\[S\]`: a plausible, chosen value.
    pub const fn s(value: T, src: &'static str) -> Self {
        Fact::Known(value, Ev::s(src))
    }

    /// `\[U\]`: a value kept only as a placeholder whose evidence says why.
    pub const fn u(value: T, src: &'static str) -> Self {
        Fact::Known(value, Ev::u(src))
    }

    /// `\[R\]`: a value from a facts-only source.
    pub const fn r(value: T, src: &'static str) -> Self {
        Fact::Known(value, Ev::r(src))
    }

    /// The value a machine uses (known or chosen); `None` when unknown or when `chosen` is out of range (the
    /// catalogue's tests refuse that).
    pub const fn value(&self) -> Option<T> {
        match self {
            Fact::Known(v, _) => Some(*v),
            Fact::Candidates { values, chosen } => {
                if *chosen < values.len() {
                    Some(values[*chosen].0)
                } else {
                    None
                }
            }
            Fact::Unknown(_) => None,
        }
    }

    /// The evidence of the value a machine uses; `None` when unknown.
    pub const fn ev(&self) -> Option<&Ev> {
        match self {
            Fact::Known(_, ev) => Some(ev),
            Fact::Candidates { values, chosen } => {
                if *chosen < values.len() {
                    Some(&values[*chosen].1)
                } else {
                    None
                }
            }
            Fact::Unknown(_) => None,
        }
    }

    /// The tag of the value a machine uses; `U` when unknown.
    pub const fn tag(&self) -> Tag {
        match self.ev() {
            Some(ev) => ev.tag,
            None => Tag::U,
        }
    }

    /// Whether exactly one value is known (not contested, not unknown).
    pub const fn is_known(&self) -> bool {
        matches!(self, Fact::Known(..))
    }

    /// The value, or the refusal a machine that needs it reports: `what` names the value (`"asic id"`).
    pub fn require(&self, what: &'static str) -> Result<T, Missing> {
        match self {
            Fact::Unknown(why) => Err(Missing { what, why }),
            _ => self.value().ok_or(Missing {
                what,
                why: "the chosen candidate is out of range",
            }),
        }
    }

    /// Every value with its evidence: the known value, or all candidates in order; nothing when unknown.
    pub fn candidates(&self) -> impl Iterator<Item = (T, &Ev)> + '_ {
        let one = match self {
            Fact::Known(v, ev) => Some((*v, ev)),
            _ => None,
        };
        let many: &[(T, Ev)] = match self {
            Fact::Candidates { values, .. } => values,
            _ => &[],
        };
        one.into_iter().chain(many.iter().map(|(v, ev)| (*v, ev)))
    }
}

/// A value a machine needed and the catalogue does not know.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Missing {
    /// The value's name (`"asic id"`).
    pub what: &'static str,
    /// Why it is unknown (the [`Fact::Unknown`] reason).
    pub why: &'static str,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is unknown: {}", self.what, self.why)
    }
}

impl core::error::Error for Missing {}

#[cfg(test)]
mod tests {
    use super::{Cite, Ev, Fact, Tag};

    const CANDIDATES: &[(u16, Ev)] = &[(0x10, Ev::s("a")), (0x20, Ev::u("b"))];

    #[test]
    fn a_citation_names_its_source_by_a_namespace() {
        for named in [
            "survey:boards",
            "prior:work; a parts list",
            "a run (ngfxe:tests/dct4_chain.rs)",
            "the product catalog's folder",
        ] {
            assert!(Cite::doc(named).names_source(), "{named}");
        }
        for unnamed in ["", "a data sheet", "survey boards", "ngfxe"] {
            assert!(!Cite::doc(unnamed).names_source(), "{unnamed}");
        }
    }

    #[test]
    fn values_and_evidence() {
        let k: Fact<u16> = Fact::c(7, "x");
        assert_eq!(k.value(), Some(7));
        assert_eq!(k.tag(), Tag::C);
        assert!(k.is_known());
        let c: Fact<u16> = Fact::Candidates {
            values: CANDIDATES,
            chosen: 1,
        };
        assert_eq!(c.value(), Some(0x20));
        assert_eq!(c.tag(), Tag::U);
        assert!(c.candidates().map(|(v, _)| v).eq([0x10, 0x20]));
        let bad: Fact<u16> = Fact::Candidates {
            values: CANDIDATES,
            chosen: 2,
        };
        assert_eq!(bad.value(), None);
        assert!(bad.require("x").is_err());
        let u: Fact<u16> = Fact::Unknown("never read");
        assert_eq!(u.value(), None);
        assert_eq!(u.tag(), Tag::U);
        let e = u.require("the id").err();
        assert_eq!(e.map(|m| m.why), Some("never read"));
    }
}
