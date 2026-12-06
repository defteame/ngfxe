// SPDX-License-Identifier: MPL-2.0

//! The snapshot compare, section by section. [`buffers`] says which sections of two registry buffers differ, and where
//! each first differs. [`files`] compares two snapshot files, headers included, and names the field at a differing
//! byte from a schema ([`crate::schema`]), with both values.
//!
//! **One walk** serves both: A's sections in order, then those only B has; for each, presence, version, then the
//! first differing payload byte (the shorter length when one is a prefix of the other). A repeated name is compared at
//! its first.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::VisitError;

use crate::d4sn;
use crate::registry::Framing;
use crate::schema::{Row, Schema, Value, value};

/// One section as the walk compares it.
#[derive(Clone, Copy)]
struct Part<'a> {
    name: &'a [u8],
    version: u32,
    payload: &'a [u8],
}

/// What the walk finds at a section that differs.
enum Found<'a> {
    /// In A alone.
    OnlyInA(&'a [u8]),
    /// In B alone.
    OnlyInB(&'a [u8]),
    /// The versions differ.
    Version { name: &'a [u8], a: u32, b: u32 },
    /// The payloads differ, first at `first`.
    Bytes {
        name: &'a [u8],
        a: &'a [u8],
        b: &'a [u8],
        first: usize,
    },
}

/// The first part named `name`.
fn named<'a>(parts: &[Part<'a>], name: &[u8]) -> Option<Part<'a>> {
    parts.iter().copied().find(|p| p.name == name)
}

/// The walk: calls `found` for each section that differs, in walk order.
fn walk<'a>(a: &[Part<'a>], b: &[Part<'a>], mut found: impl FnMut(Found<'a>)) {
    let extra = b.iter().map(|p| p.name).filter(|n| named(a, n).is_none());
    for name in a.iter().map(|p| p.name).chain(extra) {
        let (pa, pb) = (named(a, name), named(b, name));
        let (Some(pa), Some(pb)) = (pa, pb) else {
            found(if pa.is_some() {
                Found::OnlyInA(name)
            } else {
                Found::OnlyInB(name)
            });
            continue;
        };
        if pa.version != pb.version {
            found(Found::Version {
                name,
                a: pa.version,
                b: pb.version,
            });
            continue;
        }
        let (x, y) = (pa.payload, pb.payload);
        if x != y {
            let first = x
                .iter()
                .zip(y)
                .position(|(p, q)| p != q)
                .unwrap_or(x.len().min(y.len()));
            found(Found::Bytes {
                name,
                a: x,
                b: y,
                first,
            });
        }
    }
}

/// A section name for messages, as [`crate::Framed::name_lossy`] gives it.
fn lossy(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

// ---------------------------------------------------------------------------------------------------------------
// Registry buffers

/// How one section of `a` compares with `b`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SectionDiff {
    /// The section is in `a` only.
    OnlyInA {
        /// Its name.
        name: String,
    },
    /// The section is in `b` only.
    OnlyInB {
        /// Its name.
        name: String,
    },
    /// The versions differ.
    Version {
        /// Its name.
        name: String,
        /// `a`'s version.
        a: u32,
        /// `b`'s version.
        b: u32,
    },
    /// The payloads differ: their lengths, and the first differing byte (the shorter length when one is a prefix
    /// of the other).
    Bytes {
        /// Its name.
        name: String,
        /// `a`'s payload length.
        a_len: usize,
        /// `b`'s payload length.
        b_len: usize,
        /// The first differing offset.
        first: usize,
    },
}

/// A registry buffer's sections, framed.
fn framed(buf: &[u8]) -> Result<Vec<Part<'_>>, VisitError> {
    Framing::new(buf)
        .map(|s| {
            s.map(|s| Part {
                name: s.name,
                version: s.version,
                payload: &buf[s.range],
            })
        })
        .collect()
}

/// Compares two registry buffers section by section; empty when every section agrees (the order may still differ).
///
/// # Errors
///
/// A frame of either buffer that does not parse.
pub fn buffers(a: &[u8], b: &[u8]) -> Result<Vec<SectionDiff>, VisitError> {
    let (fa, fb) = (framed(a)?, framed(b)?);
    let mut out = Vec::new();
    walk(&fa, &fb, |f| {
        out.push(match f {
            Found::OnlyInA(name) => SectionDiff::OnlyInA { name: lossy(name) },
            Found::OnlyInB(name) => SectionDiff::OnlyInB { name: lossy(name) },
            Found::Version { name, a, b } => SectionDiff::Version {
                name: lossy(name),
                a,
                b,
            },
            Found::Bytes { name, a, b, first } => SectionDiff::Bytes {
                name: lossy(name),
                a_len: a.len(),
                b_len: b.len(),
                first,
            },
        });
    });
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Snapshot files, fields named by a schema

/// How two snapshot files differ.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Difference {
    /// A header field: the four identities, the tick or the step count.
    Header {
        /// `machine_config`, `firmware`, `options`, `die`, `tick` or `steps`.
        field: &'static str,
        /// A's.
        a: u64,
        /// B's.
        b: u64,
    },
    /// A section one file has and the other lacks.
    Presence {
        /// The section.
        section: String,
        /// Whether A has it.
        in_a: bool,
        /// Whether B has it.
        in_b: bool,
    },
    /// The section's versions differ.
    Version {
        /// The section.
        section: String,
        /// A's.
        a: u32,
        /// B's.
        b: u32,
    },
    /// The payloads differ at `offset`, and the schema names the field that holds it.
    Field {
        /// The section.
        section: String,
        /// The differing byte's offset in the payload.
        offset: u64,
        /// The row that holds it.
        row: Row,
        /// A's value of the element.
        a: Value,
        /// B's.
        b: Value,
    },
    /// The payloads differ at `offset` and nothing names it: no schema, no row holds it, or it lies past the end of
    /// the shorter payload.
    Bytes {
        /// The section.
        section: String,
        /// The differing byte's offset (the shorter length when one payload is a prefix of the other).
        offset: u64,
        /// A's payload length.
        a_len: u64,
        /// B's.
        b_len: u64,
        /// The row of A's schema at the offset, when it has one.
        row: Option<Row>,
    },
}

impl Difference {
    /// The section it is in (`None` for a header field).
    #[must_use]
    pub fn section(&self) -> Option<&str> {
        match self {
            Difference::Header { .. } => None,
            Difference::Presence { section, .. }
            | Difference::Version { section, .. }
            | Difference::Field { section, .. }
            | Difference::Bytes { section, .. } => Some(section),
        }
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Header { field, a, b } => write!(f, "header {field}: A {a} (0x{a:X}), B {b} (0x{b:X})"),
            Difference::Presence { section, in_a, in_b } => {
                let w = |p: bool| if p { "present" } else { "absent" };
                write!(f, "{section}: {} in A, {} in B", w(*in_a), w(*in_b))
            }
            Difference::Version { section, a, b } => write!(f, "{section}: version {a} in A, version {b} in B"),
            Difference::Field {
                section,
                offset,
                row,
                a,
                b,
            } => write!(f, "{section}+{offset}: {}: A {a}, B {b}", row.describe()),
            Difference::Bytes {
                section,
                offset,
                a_len,
                b_len,
                row,
            } => match row {
                Some(r) => write!(
                    f,
                    "{section}+{offset}: {}: A {a_len} bytes, B {b_len} bytes",
                    r.describe()
                ),
                None => write!(
                    f,
                    "{section}+{offset}: no row -- {a_len} bytes in A, {b_len} bytes in B"
                ),
            },
        }
    }
}

/// What [`files`] reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DiffOptions {
    /// How many differing fields to name per section (at least 1). Past the first, only while the payloads have the
    /// same length: after a length change the offsets do not align.
    pub fields: usize,
    /// Compare the headers too: the identities, the tick and the step count.
    pub header: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        DiffOptions {
            fields: 1,
            header: true,
        }
    }
}

/// A file's sections as the walk compares them.
fn parts<'a>(f: &'a d4sn::File<'_>) -> Vec<Part<'a>> {
    f.sections
        .iter()
        .map(|s| Part {
            name: s.name.as_bytes(),
            version: s.version,
            payload: f.payload(s),
        })
        .collect()
}

/// Compares two snapshot files section by section. Where payloads differ, `schema` (A's, or one written at the same
/// point) names the field that holds the first differing byte, with both values. Empty when the files agree, headers
/// included with [`DiffOptions::header`].
#[must_use]
pub fn files(a: &d4sn::File<'_>, b: &d4sn::File<'_>, schema: Option<&Schema>, opts: &DiffOptions) -> Vec<Difference> {
    let mut out = Vec::new();
    if opts.header {
        let (x, y) = (&a.info, &b.info);
        let fields: [(&'static str, u64, u64); 6] = [
            ("machine_config", x.id.machine_config, y.id.machine_config),
            ("firmware", x.id.firmware, y.id.firmware),
            ("options", x.id.options, y.id.options),
            ("die", x.id.die, y.id.die),
            ("tick", x.tick, y.tick),
            ("steps", x.steps, y.steps),
        ];
        for (field, va, vb) in fields {
            if va != vb {
                out.push(Difference::Header { field, a: va, b: vb });
            }
        }
    }
    walk(&parts(a), &parts(b), |f| match f {
        Found::OnlyInA(name) => out.push(Difference::Presence {
            section: lossy(name),
            in_a: true,
            in_b: false,
        }),
        Found::OnlyInB(name) => out.push(Difference::Presence {
            section: lossy(name),
            in_a: false,
            in_b: true,
        }),
        Found::Version { name, a, b } => out.push(Difference::Version {
            section: lossy(name),
            a,
            b,
        }),
        Found::Bytes { name, a, b, first } => name_fields(&mut out, &lossy(name), (a, b), first, schema, opts),
    });
    out
}

/// Names the differing fields of one section from `first` on, up to [`DiffOptions::fields`]. It walks past a named
/// field only while the payloads have the same length; a byte no row names ends the section.
fn name_fields(
    out: &mut Vec<Difference>,
    section: &str,
    (pa, pb): (&[u8], &[u8]),
    first: usize,
    schema: Option<&Schema>,
    opts: &DiffOptions,
) {
    let n = pa.len().min(pb.len());
    let mut off = first;
    let mut named = 0usize;
    loop {
        let row = schema.and_then(|s| s.field(section, off as u64));
        match row {
            Some(r) if off < n => {
                out.push(Difference::Field {
                    section: section.to_owned(),
                    offset: off as u64,
                    row: r.clone(),
                    a: value(pa, r, off as u64),
                    b: value(pb, r, off as u64),
                });
                named += 1;
                if pa.len() != pb.len() {
                    return;
                }
                let from = usize::try_from(r.offset + r.length).unwrap_or(n).clamp(off + 1, n);
                if from >= n || named >= opts.fields.max(1) {
                    return;
                }
                // the next differing byte past the field; none: the section is named whole
                match pa[from..n].iter().zip(&pb[from..n]).position(|(x, y)| x != y) {
                    Some(p) => off = p + from,
                    None => return,
                }
            }
            _ => {
                out.push(Difference::Bytes {
                    section: section.to_owned(),
                    offset: off as u64,
                    a_len: pa.len() as u64,
                    b_len: pb.len() as u64,
                    row: row.cloned(),
                });
                return;
            }
        }
    }
}

/// How many sections [`files`]' differences are in (a section named more than once counts once).
#[must_use]
pub fn sections_differing(ds: &[Difference]) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for d in ds {
        if let Some(s) = d.section()
            && !seen.contains(&s)
        {
            seen.push(s);
        }
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;
    use crate::schema::tests::{ats, dev, file, schema_text};

    #[test]
    fn diff_names_the_first_differing_field_and_more() {
        let (da, ca) = ats();
        let sch = Schema::parse(&schema_text(da, ca)).unwrap();
        let c = 5u64.to_le_bytes();
        let a = file(10, &[("dev", 1, &dev(7, [1, 2, 3], *b"abcdefgh")), ("cpu", 4, &c)]);
        let b = file(10, &[("dev", 1, &dev(7, [1, -2, 3], *b"abcdefgX")), ("cpu", 4, &c)]);
        let (sa, sb) = (d4sn::File::parse(&a, "a").unwrap(), d4sn::File::parse(&b, "b").unwrap());
        assert!(files(&sa, &sa, Some(&sch), &DiffOptions::default()).is_empty());
        let ds = files(&sa, &sb, Some(&sch), &DiffOptions::default());
        assert_eq!(ds.len(), 1);
        assert_eq!(
            ds[0].to_string(),
            "dev+6: d->level (i16s, src/dev.c:12, dev_state): A [1] 2 (0x2), B [1] -2 (0xFFFE)"
        );
        let all = files(
            &sa,
            &sb,
            Some(&sch),
            &DiffOptions {
                fields: 8,
                header: true,
            },
        );
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(
            all[1].to_string(),
            "dev+17: d->fifo (bytes, src/dev.c:13, dev_state): A [7] 68, B [7] 58"
        );
        assert_eq!(sections_differing(&all), 1);
        // without a schema: the byte and the lengths
        let ds = files(&sa, &sb, None, &DiffOptions::default());
        assert_eq!(ds[0].to_string(), "dev+6: no row -- 18 bytes in A, 18 bytes in B");
    }

    #[test]
    fn diff_reports_presence_versions_lengths_and_headers() {
        let (da, ca) = ats();
        let sch = Schema::parse(&schema_text(da, ca)).unwrap();
        let d = dev(7, [1, 2, 3], [0; 8]);
        let c = 5u64.to_le_bytes();
        let a = file(10, &[("dev", 1, &d), ("cpu", 4, &c)]);
        let b = file(11, &[("dev", 2, &d), ("net", 1, &[1u8])]);
        let (sa, sb) = (d4sn::File::parse(&a, "a").unwrap(), d4sn::File::parse(&b, "b").unwrap());
        let ds: Vec<String> = files(&sa, &sb, Some(&sch), &DiffOptions::default())
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            ds,
            [
                "header tick: A 26 (0x1A), B 27 (0x1B)",
                "header steps: A 10 (0xA), B 11 (0xB)",
                "dev: version 1 in A, version 2 in B",
                "cpu: present in A, absent in B",
                "net: absent in A, present in B",
            ]
        );
        // a payload that is a prefix of the other: the shorter length, named by A's schema
        let short = file(10, &[("dev", 1, &d[..17]), ("cpu", 4, &c)]);
        let ss = d4sn::File::parse(&short, "s").unwrap();
        let ds = files(&sa, &ss, Some(&sch), &DiffOptions::default());
        assert_eq!(
            ds[0].to_string(),
            "dev+17: d->fifo (bytes, src/dev.c:13, dev_state): A 18 bytes, B 17 bytes"
        );
    }
}
