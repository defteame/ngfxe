// SPDX-License-Identifier: MPL-2.0

//! The Phoenix `.pm` restore template: text, no header, no checksum.
//!
//! ```text
//! pmfile       := (blank | comment | section)*        ; CRLF (LF and CR tolerated), ASCII
//! comment      := (";" | "#") any-to-EOL
//! section      := "[" decimal "]" EOL entry*           ; decimal = the PM record id ("area")
//! entry        := decimal ws? "=" ws? hex* ws? EOL continuation*   ; decimal = the sub-index
//! continuation := hex+ EOL                             ; a bare hex line continues the entry above it
//! ```
//!
//! Each line is stripped of surrounding whitespace first (the characters Python's `str.strip()` removes from ASCII
//! text: space, `\t`, `\v`, `\f` and the separators `\x1C`–`\x1F`); line ends are CRLF, LF or a lone CR. A repeated
//! section continues the earlier one; a repeated sub-index replaces the earlier value. The value is the entry's hex and
//! its continuations concatenated, an even digit count. The rules are the reference PM importer's (the writer's parity
//! oracle), measured on the corpus's 61 templates: all ASCII and CRLF, one (`1100-RH36.pm`) wrapping a 761-byte record
//! at 1,023 characters \[C\]. A malformed line or an odd digit count makes the whole file malformed, as it does there:
//! [`PmFile::parse`] still returns what it read, with [`PmFile::malformed`] listing every fault in the importer's order
//! (the unparsed lines as they occur, then the odd values in area and first-appearance order).
//!
//! The privacy boundary: a `.pm` is unit data by provenance. Every value is held as a [`Sensitive`] and leaves this
//! crate only through [`Record::value`] under a policy that reveals unit data (an explicit input is consent: the
//! writer's caller grants it for the file it was handed). What is safe to show (ids, counts, lengths, whether a value
//! looks like ASCII) is plain.
//!
//! Numbers wider than 32 bits are malformed here, where Python's unbounded `int` would read them: no corpus file has
//! one, and a record id is 16 bits.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::hex::unhex_vec;
use ngfxe_fw_core::{Error, NodeId, Privacy, PrivacyPolicy, Sensitive};

/// The identity-bearing fields: `(record id, sub-index)` and what the community calls them (\[D\];
/// the reference PM importer's list). Their bytes are never described, even as a shape.
const IDENTITY_FIELDS: [(u16, u16, &str); 8] = [
    (4, 3, "production serial / batch code"),
    (4, 4, "Nokia product code"),
    (4, 5, "basic production code"),
    (4, 6, "module code"),
    (4, 9, "HWID"),
    (4, 18, "original IMEI"),
    (239, 1, "MCU version banner"),
    (308, 5, "security code"),
];

/// The identity-bearing records, every sub-index \[D\].
const IDENTITY_RECORDS: [(u16, &str); 3] = [
    (120, "SIM-lock / security area + counters"),
    (208, "per-unit block, mirrored to flash 0x0100003A"),
    (308, "security code area"),
];

/// The identity label of `(id, sub)`, when it is one.
#[must_use]
fn identity_label(id: u32, sub: u32) -> Option<&'static str> {
    IDENTITY_FIELDS
        .iter()
        .find(|(i, s, _)| u32::from(*i) == id && u32::from(*s) == sub)
        .map(|(_, _, l)| *l)
        .or_else(|| {
            IDENTITY_RECORDS
                .iter()
                .find(|(i, _)| u32::from(*i) == id)
                .map(|(_, l)| *l)
        })
}

/// One fault of a `.pm` file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    /// A line (1-based) that is neither blank, a comment, a section, an entry nor a continuation.
    Unparsed {
        /// The line number.
        line: usize,
    },
    /// An entry whose hex has an odd number of digits (its value reads as empty).
    OddHex {
        /// The area.
        area: u32,
        /// The sub-index.
        sub: u32,
    },
}

impl Fault {
    /// The fault as a tuple's text (`(12, 'unparsed')`, `('[4]/3', 'odd hex digit count')`): the reference PM
    /// importer's words for its first fault (Python's `repr` of its tuple), which `pm-view/1`'s `faults`, the factory's
    /// refusal and `tests/golden/pm-import.tsv` record.
    #[must_use]
    pub fn tuple_text(&self) -> String {
        match self {
            Fault::Unparsed { line } => format!("({line}, 'unparsed')"),
            Fault::OddHex { area, sub } => format!("('[{area}]/{sub}', 'odd hex digit count')"),
        }
    }
}

/// One record of a `.pm` file: an area's sub-index and its value (unit data).
#[derive(Debug)]
pub struct Record {
    /// The area: the PM record id (`.pm [area]/N` is the identity map).
    pub area: u32,
    /// The sub-index.
    pub sub: u32,
    len: usize,
    shape: &'static str,
    value: Sensitive<Vec<u8>>,
}

impl Record {
    fn new(area: u32, sub: u32, value: Vec<u8>) -> Record {
        let shape = if identity_label(area, sub).is_some() {
            "withheld"
        } else {
            shape_of(&value)
        };
        Record {
            area,
            sub,
            len: value.len(),
            shape,
            value: Sensitive::new(Privacy::UnitData, value),
        }
    }

    /// The value's length in bytes (public).
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the value is empty (a zero-length record).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The value, when `policy` reveals unit data on `node` (the writer's caller grants it: an explicit input is
    /// consent).
    ///
    /// # Errors
    /// [`Error::Rejected`] (`Guard::Privacy`) without a grant.
    pub fn value(&self, policy: &PrivacyPolicy, node: Option<NodeId>) -> Result<&[u8], Error> {
        self.value.reveal(policy, node).map(Vec::as_slice)
    }

    /// What may be said of the value without showing it: `withheld` for an identity field, else `empty`, `zeros`, `ff`,
    /// `ascii` (printable, a trailing NUL allowed) or `bin`.
    #[must_use]
    pub fn shape(&self) -> &'static str {
        self.shape
    }
}

/// The shape of a byte string, as the reference PM importer names it.
fn shape_of(v: &[u8]) -> &'static str {
    if v.is_empty() {
        return "empty";
    }
    if v.iter().all(|b| *b == 0) {
        return "zeros";
    }
    if v.iter().all(|b| *b == 0xFF) {
        return "ff";
    }
    let body = match v.split_last() {
        Some((0, rest)) => rest,
        _ => v,
    };
    if !body.is_empty() && body.iter().all(|b| (0x20..0x7F).contains(b)) {
        "ascii"
    } else {
        "bin"
    }
}

/// Whether a template or a full backup (restore templates carry 2–7 areas, full backups 14–70 and
/// the never-erased ids 5/208/217/218).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PmClass {
    /// A restore template: calibration and product identity only.
    Template,
    /// A full backup: user and settings records too.
    FullBackup,
}

impl PmClass {
    /// Its name, as the tools print it (`Template`, `FullBackup`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PmClass::Template => "Template",
            PmClass::FullBackup => "FullBackup",
        }
    }
}

/// A parsed `.pm` file.
#[derive(Debug, Default)]
pub struct PmFile {
    areas: BTreeMap<u32, BTreeMap<u32, Record>>,
    /// The areas in first-appearance order (the importer's dict order, which its fault list follows).
    order: Vec<u32>,
    /// Every fault, in the importer's order; empty for a well-formed file.
    pub malformed: Vec<Fault>,
    /// The lines read (including blanks and comments).
    pub lines: usize,
}

/// Whether `b` is whitespace to Python's `str.strip()` (for ASCII text).
const fn is_py_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C | 0x1C..=0x1F)
}

fn strip(line: &[u8]) -> &[u8] {
    let start = line.iter().position(|b| !is_py_space(*b)).unwrap_or(line.len());
    let end = line
        .iter()
        .rposition(|b| !is_py_space(*b))
        .map_or(start, |e| e.saturating_add(1));
    line.get(start..end).unwrap_or_default()
}

/// The lines of `text`, split at CRLF, LF and a lone CR (Python's universal newlines).
fn lines(text: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while let Some(&b) = text.get(i) {
        if b == b'\n' || b == b'\r' {
            out.push(text.get(start..i).unwrap_or_default());
            let crlf = b == b'\r' && text.get(i.saturating_add(1)) == Some(&b'\n');
            i = i.saturating_add(if crlf { 2 } else { 1 });
            start = i;
        } else {
            i = i.saturating_add(1);
        }
    }
    if start < text.len() {
        out.push(text.get(start..).unwrap_or_default());
    }
    out
}

fn decimal(s: &[u8]) -> Option<u32> {
    if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    s.iter().try_fold(0u32, |acc, d| {
        acc.checked_mul(10)?.checked_add(u32::from(d.wrapping_sub(b'0')))
    })
}

fn is_hex(s: &[u8]) -> bool {
    s.iter().all(u8::is_ascii_hexdigit)
}

/// `^\[(\d+)\]$`
fn section(s: &[u8]) -> Option<u32> {
    decimal(s.strip_prefix(b"[")?.strip_suffix(b"]")?)
}

/// `^(\d+)\s*=\s*([0-9A-Fa-f]*)\s*$` on a stripped line: `(sub, hex)`.
fn entry(s: &[u8]) -> Option<(u32, &[u8])> {
    let eq = s.iter().position(|b| *b == b'=')?;
    let (lhs, rhs) = (s.get(..eq)?, s.get(eq.saturating_add(1)..)?);
    let digits_end = lhs.iter().position(|b| !b.is_ascii_digit()).unwrap_or(lhs.len());
    let (num, gap) = (lhs.get(..digits_end)?, lhs.get(digits_end..)?);
    if !gap.iter().all(|b| is_py_space(*b)) {
        return None;
    }
    let sub = decimal(num)?;
    let rhs = strip(rhs);
    is_hex(rhs).then_some((sub, rhs))
}

impl PmFile {
    /// Reads `text` (the bytes of a `.pm` file). Never fails: a malformed file lists its faults in
    /// [`PmFile::malformed`] and holds what could be read (an odd value reads as empty, as the importer leaves it).
    #[must_use]
    pub fn parse(text: &[u8]) -> PmFile {
        let mut hex: BTreeMap<u32, BTreeMap<u32, Vec<u8>>> = BTreeMap::new();
        let mut sub_order: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut order = Vec::new();
        let mut malformed = Vec::new();
        let mut cur: Option<u32> = None;
        let mut last: Option<(u32, u32)> = None;
        let all = lines(text);
        for (n, raw) in all.iter().enumerate() {
            let s = strip(raw);
            if s.is_empty() || s.starts_with(b";") || s.starts_with(b"#") {
                continue;
            }
            if let Some(area) = section(s) {
                if !hex.contains_key(&area) {
                    order.push(area);
                }
                hex.entry(area).or_default();
                cur = Some(area);
                last = None;
                continue;
            }
            if let (Some(area), Some((sub, h))) = (cur, entry(s)) {
                let subs = hex.entry(area).or_default();
                if subs.insert(sub, h.to_vec()).is_none() {
                    sub_order.entry(area).or_default().push(sub);
                }
                last = Some((area, sub));
                continue;
            }
            if let Some((area, sub)) = last
                && is_hex(s)
                && let Some(v) = hex.get_mut(&area).and_then(|m| m.get_mut(&sub))
            {
                v.extend_from_slice(s);
                continue;
            }
            malformed.push(Fault::Unparsed {
                line: n.saturating_add(1),
            });
        }
        let mut areas: BTreeMap<u32, BTreeMap<u32, Record>> = BTreeMap::new();
        for &area in &order {
            let subs = hex.remove(&area).unwrap_or_default();
            let firsts = sub_order.get(&area).cloned().unwrap_or_default();
            let mut recs = BTreeMap::new();
            for sub in firsts {
                let h = subs.get(&sub).map_or(&[][..], Vec::as_slice);
                let value = unhex_vec(h).unwrap_or_else(|| {
                    malformed.push(Fault::OddHex { area, sub });
                    Vec::new()
                });
                recs.insert(sub, Record::new(area, sub, value));
            }
            areas.insert(area, recs);
        }
        PmFile {
            areas,
            order,
            malformed,
            lines: all.len(),
        }
    }

    /// Whether the file is well formed (no fault).
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        self.malformed.is_empty()
    }

    /// The reference PM importer's refusal of a malformed file, after its path: `: <n> malformed entr(y|ies), first
    /// <repr>`.
    #[must_use]
    pub fn malformed_message(&self) -> Option<String> {
        let first = self.malformed.first()?;
        Some(format!(
            ": {} malformed entr(y|ies), first {}",
            self.malformed.len(),
            first.tuple_text()
        ))
    }

    /// The areas, ascending.
    pub fn areas(&self) -> impl Iterator<Item = u32> + '_ {
        self.areas.keys().copied()
    }

    /// The areas in the order the file names them.
    #[must_use]
    pub fn area_order(&self) -> &[u32] {
        &self.order
    }

    /// The records of `area`, by ascending sub-index.
    pub fn area(&self, area: u32) -> impl Iterator<Item = &Record> + '_ {
        self.areas.get(&area).into_iter().flat_map(BTreeMap::values)
    }

    /// Every record, by area then sub-index.
    pub fn records(&self) -> impl Iterator<Item = &Record> + '_ {
        self.areas.values().flat_map(BTreeMap::values)
    }

    /// The record `[area]/sub`.
    #[must_use]
    pub fn get(&self, area: u32, sub: u32) -> Option<&Record> {
        self.areas.get(&area)?.get(&sub)
    }

    /// The number of records.
    #[must_use]
    pub fn record_count(&self) -> usize {
        self.areas.values().map(BTreeMap::len).sum()
    }

    /// The payload bytes of all records (public).
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.records().map(Record::len).sum()
    }

    /// The payload bytes of `area` (public).
    #[must_use]
    pub fn area_bytes(&self, area: u32) -> usize {
        self.area(area).map(Record::len).sum()
    }

    /// Template or full backup, by a heuristic: at most seven areas and none of the never-erased ids 5, 208, 217, 218
    /// → a template.
    #[must_use]
    pub fn class(&self) -> PmClass {
        let never = [5u32, 208, 217, 218];
        if self.areas.len() <= 7 && !never.iter().any(|a| self.areas.contains_key(a)) {
            PmClass::Template
        } else {
            PmClass::FullBackup
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Fault, PmClass, PmFile, identity_label, shape_of};
    use ngfxe_fw_core::PrivacyPolicy;

    fn all() -> PrivacyPolicy {
        PrivacyPolicy::reveal_unit_data_everywhere()
    }

    #[test]
    fn sections_entries_continuations_and_comments() {
        let text = b"; a comment\r\n[1]\r\n0=0A0B\r\n1 = FF\r\n\r\n[4]\r\n  3=41424300  \r\n2=\r\n# x\r\n[1]\r\n5=0102\r\n03\r\n";
        let pm = PmFile::parse(text);
        assert!(pm.is_well_formed(), "{:?}", pm.malformed);
        assert_eq!(pm.area_order(), &[1, 4]);
        assert_eq!(pm.record_count(), 5);
        assert_eq!(pm.get(1, 0).unwrap().value(&all(), None).unwrap(), &[0x0A, 0x0B]);
        assert_eq!(pm.get(1, 5).unwrap().value(&all(), None).unwrap(), &[1, 2, 3]);
        assert!(pm.get(4, 2).unwrap().is_empty());
        assert_eq!(pm.area_bytes(1), 6);
        assert_eq!(pm.payload_bytes(), 10);
        assert_eq!(pm.class(), PmClass::Template);
        // the value never leaves without a grant
        assert!(pm.get(1, 0).unwrap().value(&PrivacyPolicy::redact_all(), None).is_err());
        assert_eq!(pm.get(4, 3).unwrap().shape(), "withheld");
        assert_eq!(pm.get(1, 1).unwrap().shape(), "ff");
    }

    #[test]
    fn faults_come_in_the_pythons_order() {
        // an odd value in area 7, an unparsed line, a repeated sub that replaces the first, a continuation after a
        // section header (no entry yet) that is unparsed
        let text = b"[7]\n0=ABC\n1=00\n[2]\n12\nnot hex\n1=00\n1=0011\n";
        let pm = PmFile::parse(text);
        assert_eq!(
            pm.malformed,
            [
                Fault::Unparsed { line: 5 },
                Fault::Unparsed { line: 6 },
                Fault::OddHex { area: 7, sub: 0 },
            ]
        );
        assert_eq!(
            pm.malformed_message().unwrap(),
            ": 3 malformed entr(y|ies), first (5, 'unparsed')"
        );
        assert!(pm.get(7, 0).unwrap().is_empty());
        assert_eq!(pm.get(2, 1).unwrap().value(&all(), None).unwrap(), &[0x00, 0x11]);
        assert_eq!(
            Fault::OddHex { area: 4, sub: 3 }.tuple_text(),
            "('[4]/3', 'odd hex digit count')"
        );
    }

    #[test]
    fn line_ends_and_python_whitespace() {
        let pm = PmFile::parse(b"[1]\r0=01\n1=02\r\n\x1c2 =\t03\x0b");
        assert!(pm.is_well_formed(), "{:?}", pm.malformed);
        assert_eq!(pm.record_count(), 3);
        // an entry needs its section; a section needs its brackets; the value no spaces
        let pm = PmFile::parse(b"0=01\n[x]\n[3]\n1=0A 0B\n");
        assert_eq!(pm.malformed.len(), 3);
        // a wrapped entry (the 1,023-character wrap of 1100-RH36.pm): odd before the continuation, even after
        let pm = PmFile::parse(b"[1]\n0=ABC\nD\n");
        assert!(pm.is_well_formed());
        assert_eq!(pm.get(1, 0).unwrap().len(), 2);
        // numbers wider than 32 bits are malformed
        assert_eq!(PmFile::parse(b"[99999999999]\n").malformed.len(), 1);
    }

    #[test]
    fn classes_and_shapes() {
        let mut t = Vec::new();
        for a in [1, 2, 4, 5] {
            t.extend_from_slice(alloc::format!("[{a}]\n0=00\n").as_bytes());
        }
        assert_eq!(PmFile::parse(&t).class(), PmClass::FullBackup);
        assert_eq!(shape_of(b""), "empty");
        assert_eq!(shape_of(&[0, 0]), "zeros");
        assert_eq!(shape_of(&[0xFF]), "ff");
        assert_eq!(shape_of(b"AB\0"), "ascii");
        assert_eq!(shape_of(&[0x41, 0x01]), "bin");
        assert_eq!(
            identity_label(208, 9),
            Some("per-unit block, mirrored to flash 0x0100003A")
        );
        assert_eq!(identity_label(4, 18), Some("original IMEI"));
        assert_eq!(identity_label(1, 0), None);
    }
}
