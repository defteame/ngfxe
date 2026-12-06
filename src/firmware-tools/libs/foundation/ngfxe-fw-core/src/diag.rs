// SPDX-License-Identifier: MPL-2.0

//! [`Diagnostic`]s and the stable code registry.
//!
//! Codes are `<FAMILY><4 digits>`, stable forever and never reused. They are declared once with
//! [`diag_codes!`](crate::diag_codes) in [`codes`], one block per family; the macro checks at compile time that every
//! code is unique, that its family is one of [`FAMILIES`] and that its name spells its family and number. A
//! diagnostic's message and notes carry public data only. After 100 diagnostics with the same (code, node) the VFS
//! counts instead of storing.

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use crate::node::NodeId;

pub mod codes;

/// The diagnostic families: each holds the codes of [`codes`] that some reader emits.
pub const FAMILIES: [&str; 16] = [
    "IO", "LIM", "REG", "SET", "PE", "IS", "CAB", "ZIP", "SZ", "RAR", "DP", "FLS", "BT", "APE", "BB5", "CRY",
];

/// How bad a finding is. Scans never abort on warnings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Something asked for could not be done for this node (recorded; a scan continues).
    Error,
    /// An integrity failure or a format quirk.
    Warning,
    /// A normalisation or a choice that was made.
    Info,
    /// Context.
    Note,
}

/// A stable code, rendered `FLS0102`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiagCode {
    family: &'static str,
    number: u16,
}

impl DiagCode {
    /// The code `family` + `number` (checked by the registry, not here).
    #[must_use]
    pub const fn new(family: &'static str, number: u16) -> Self {
        DiagCode { family, number }
    }

    /// The family prefix.
    #[must_use]
    pub const fn family(self) -> &'static str {
        self.family
    }

    /// The number within the family.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.number
    }
}

impl fmt::Display for DiagCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{:04}", self.family, self.number)
    }
}

impl fmt::Debug for DiagCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// A registered code: the code, its severity and its one-line meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeInfo {
    /// The code.
    pub code: DiagCode,
    /// Its fixed severity.
    pub severity: Severity,
    /// What it means (public).
    pub summary: &'static str,
}

impl CodeInfo {
    /// A diagnostic of this code with `message` (public text only).
    #[must_use]
    pub fn diag(self, message: impl Into<Cow<'static, str>>) -> Diagnostic {
        Diagnostic {
            severity: self.severity,
            code: self.code,
            message: message.into(),
            span: None,
            related: Vec::new(),
            notes: Vec::new(),
        }
    }
}

/// A byte range of a node; `NodeId::SELF` in node-free code (rewritten by the VFS).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// The node.
    pub node: NodeId,
    /// The range of the node's bytes.
    pub range: Range<u64>,
}

impl Span {
    /// A range of "the reporting node" (`NodeId::SELF`), for code that does not know node ids.
    #[must_use]
    pub const fn here(range: Range<u64>) -> Self {
        Span {
            node: NodeId::SELF,
            range,
        }
    }
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Severity.
    pub severity: Severity,
    /// Stable code.
    pub code: DiagCode,
    /// Message (public only).
    pub message: Cow<'static, str>,
    /// Where.
    pub span: Option<Span>,
    /// Related places.
    pub related: Vec<Span>,
    /// Notes (public only).
    pub notes: Vec<Cow<'static, str>>,
}

impl Diagnostic {
    /// Attaches a span.
    #[must_use]
    pub fn at(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// Adds a note.
    #[must_use]
    pub fn note(mut self, note: impl Into<Cow<'static, str>>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Rewrites [`NodeId::SELF`] in the span and related spans to `node` (what the VFS does on intake).
    pub fn bind(&mut self, node: NodeId) {
        for s in self.span.iter_mut().chain(self.related.iter_mut()) {
            if s.node.is_self() {
                s.node = node;
            }
        }
    }
}

/// Declares diagnostic codes: `NAME = (FAMILY, number) Severity "summary";`, one per line. Emits one `CodeInfo`
/// constant per code and `ALL`, and fails the build on a duplicate code, an unknown family or a name that does not
/// spell its family and number.
#[macro_export]
macro_rules! diag_codes {
    ($( $(#[$m:meta])* $name:ident = ($fam:ident, $num:literal) $sev:ident $summary:literal ; )*) => {
        $(
            $(#[$m])*
            #[doc = $summary]
            pub const $name: $crate::diag::CodeInfo = $crate::diag::CodeInfo {
                code: $crate::diag::DiagCode::new(stringify!($fam), $num),
                severity: $crate::diag::Severity::$sev,
                summary: $summary,
            };
        )*
        /// Every code of this registry, in declaration order.
        pub const ALL: &[$crate::diag::CodeInfo] = &[$($name),*];
        const _: () = $crate::diag::check_registry(ALL, &[$(stringify!($name)),*]);
    };
}

/// The compile-time checks of [`diag_codes!`](crate::diag_codes): unique codes, known families, names that spell
/// the code.
///
/// # Panics
/// In const evaluation only, which fails the build.
// const-evaluated; every index is below its loop bound
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub const fn check_registry(all: &[CodeInfo], names: &[&str]) {
    assert!(all.len() == names.len(), "diag_codes!: internal length mismatch");
    let mut i = 0;
    while i < all.len() {
        let c = all[i].code;
        assert!(c.number <= 9999, "diag_codes!: a number has at most four digits");
        assert!(known_family(c.family), "diag_codes!: unknown family");
        assert!(
            spells(names[i], c.family, c.number),
            "diag_codes!: the name must spell FAMILY + 4 digits"
        );
        let mut j = i + 1;
        while j < all.len() {
            let d = all[j].code;
            assert!(
                !(same(c.family, d.family) && c.number == d.number),
                "diag_codes!: duplicate code"
            );
            j += 1;
        }
        i += 1;
    }
}

#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // const code; indices bounded by the loop
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // const code; indices bounded by the loop
const fn known_family(f: &str) -> bool {
    let mut i = 0;
    while i < FAMILIES.len() {
        if same(FAMILIES[i], f) {
            return true;
        }
        i += 1;
    }
    false
}

// const code; indices bounded by the checks before them
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn spells(name: &str, family: &str, number: u16) -> bool {
    let (n, f) = (name.as_bytes(), family.as_bytes());
    if n.len() != f.len() + 4 {
        return false;
    }
    let mut i = 0;
    while i < f.len() {
        if n[i] != f[i] {
            return false;
        }
        i += 1;
    }
    let digits = [
        (number / 1000) % 10,
        (number / 100) % 10,
        (number / 10) % 10,
        number % 10,
    ];
    let mut k = 0;
    while k < 4 {
        if n[f.len() + k] != b'0' + digits[k] as u8 {
            return false;
        }
        k += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{CodeInfo, DiagCode, Severity, Span, codes, spells};
    use crate::NodeId;

    #[test]
    fn codes_render_and_the_registry_is_well_formed() {
        assert_eq!(alloc::format!("{}", DiagCode::new("FLS", 102)), "FLS0102");
        assert_eq!(alloc::format!("{}", codes::REG0001.code), "REG0001");
        assert_eq!(codes::REG0001.severity, Severity::Warning);
        assert!(codes::ALL.len() >= 20);
        assert!(spells("CAB0104", "CAB", 104));
        assert!(!spells("CAB0105", "CAB", 104));
        assert!(!spells("CA0104", "CAB", 104));
    }

    // Negative controls: the registry checks can fail (they run at compile time in `diag_codes!`; here at run time).
    #[test]
    #[should_panic(expected = "duplicate code")]
    fn a_duplicate_code_is_refused() {
        let a = CodeInfo {
            code: DiagCode::new("CAB", 104),
            severity: Severity::Warning,
            summary: "a",
        };
        super::check_registry(&[a, a], &["CAB0104", "CAB0104"]);
    }

    #[test]
    #[should_panic(expected = "unknown family")]
    fn an_unknown_family_is_refused() {
        let a = CodeInfo {
            code: DiagCode::new("XYZ", 1),
            severity: Severity::Note,
            summary: "a",
        };
        super::check_registry(&[a], &["XYZ0001"]);
    }

    #[test]
    #[should_panic(expected = "must spell")]
    fn a_misspelt_name_is_refused() {
        let a = CodeInfo {
            code: DiagCode::new("CAB", 104),
            severity: Severity::Note,
            summary: "a",
        };
        super::check_registry(&[a], &["CAB0105"]);
    }

    #[test]
    fn diagnostics_bind_to_their_node() {
        let info: CodeInfo = codes::LIM0001;
        let mut d = info.diag("working set").at(Span::here(0..4)).note("n");
        d.bind(NodeId(9));
        assert_eq!(d.span.as_ref().unwrap().node, NodeId(9));
        assert_eq!(d.notes.len(), 1);
        let mut other = info.diag("x").at(Span {
            node: NodeId(3),
            range: 0..1,
        });
        other.bind(NodeId(9));
        assert_eq!(other.span.unwrap().node, NodeId(3), "an explicit node stays");
    }
}
