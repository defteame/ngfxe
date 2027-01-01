// SPDX-License-Identifier: MPL-2.0

//! The identity block: which firmware an image is, read from the image, never assumed.
//!
//! Every DCT-4 MCU image carries the string the phone shows at `*#0000#`, `"V <version>\n<DD-MM-YY>\n<type
//! designator>\n…"`, split on `\n` with a variable field count: field 0 is the version (its leading letters kept:
//! `a4.08` is not `4.08`), field 1 the build date, field 2 the type designator as the image spells it (`RH-30/31` for a
//! shared build), everything after it opaque. Measured: exactly one block in each of the 32 decrypted corpus images,
//! none in the two ciphertext controls \[C\]. The modem image of a two-node DCT-4 phone (a UPP modem beside an OMAP1
//! application engine) writes three numbers, the third of one digit or two, and in the later builds the year in full:
//! `V 3.39.0\n30-11-04\nRA-2\n`, `V 4.55.01\n06-10-2005\nRA-2\n` \[C: all eight builds of the 9500 found\]. Those of the
//! 7710 leave the space after the `V` out and write a second number of three digits: `V2.300\n08-06-05\nRM-12\n` \[C:
//! all eight of its builds found, `Vp2.200` to `V2.310`\]; one of the 9300 has the first of the two (`V3.06`) \[C\].
//!
//! Only the MCU span is scanned (the caller passes it, [`crate::span`]): a whole die also carries the language pack's
//! banner at the PPM window's `+0x04`, and a pack from another build must never decide which machine the MCU software
//! runs on.
//!
//! BB5 images carry the same block with a wider version and date ([`Rule::Bb5`], measured on the BB5 corpus \[C\]): an
//! S40 cellular image `V 06.21\n03-04-09\nRM-443\n`, an S60 2nd-edition product's cellular image `V
//! 05wk07v48.6\n19-01-10\nRM-84\n`, and the S60 5th-edition `sw.txt` (UTF-16 in the ROFS, read by the Symbian listing)
//! `V 30.0.011\n29-06-09\nRM-356\n` or, in the earliest builds, a four-digit year (`04-11-2008`); one S60 2nd-edition
//! build's `sw.txt` separates its date with dots (`V 5.0624.2.1.2\n14.06.06\nRM-84\n`).
//!
//! A loose reading ([`loose_blocks`]) takes the same three lines where both grammars refuse them, its field judged by
//! its caller: a version of letters, digits and dots with a dot and a digit in it, then padding spaces; a date
//! (`DD-MM-YY`, `DD-MM-YYYY`, `D-Mon-YY` or `DD-Mon-YY`, the first two with a [`LooseRule`]'s separators); a field of
//! letters, digits and the rule's punctuation. Its two rules are TIKU's second reading ([`LooseRule::TIKU`],
//! [`crate::tiku::ident`]: a designator field spelled as the flash files are named, `RH12_28_-`) and the library
//! census's ([`LooseRule::WIDE`], `ngfxe-fw-census`: also the dotted dates, `/` and `+` in the field).

use alloc::string::String;

/// What the identity block says, verbatim (trimmed of trailing padding only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwIdent {
    /// The address of the leading `V`.
    pub va: u32,
    /// Field 0 without its `V` and the space after it: `a4.08`, `3.10`, `pi3.34`, `4.55.01`, `2.300`.
    pub version: String,
    /// Field 1: `DD-MM-YY`, or `DD-MM-YYYY` where the image writes the year in full.
    pub date: String,
    /// Field 2: the type designator.
    pub product: String,
}

/// Why no identity was read (each with its result code).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdentError {
    /// No identity block: a synthetic image, ciphertext, or a banner this rule does not know (`ERR_FORMAT`).
    #[error("no identity block in the MCU span")]
    NotFound,
    /// Two blocks naming different products: the image does not say which machine it is, so nothing is guessed
    /// (`ERR_MISMATCH`). The first block's designator and the first that disagreed with it.
    #[error("identity blocks naming two products ({first} and {second})")]
    TwoProducts {
        /// The first block's designator.
        first: String,
        /// The designator that disagreed.
        second: String,
    },
}

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}
fn is_upper(c: u8) -> bool {
    c.is_ascii_uppercase()
}
fn is_alpha(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

fn at(p: &[u8], i: usize) -> Option<u8> {
    p.get(i).copied()
}

/// Up to `max` bytes from `i` satisfying `f`; returns the new index and the count.
fn run(p: &[u8], mut i: usize, max: usize, f: impl Fn(u8) -> bool) -> (usize, usize) {
    let mut k = 0usize;
    while k < max && at(p, i).is_some_and(&f) {
        i = i.saturating_add(1);
        k = k.saturating_add(1);
    }
    (i, k)
}

/// `.` and `least` to two digits at `i`; the offset past them.
fn dot_digits(p: &[u8], i: usize, least: usize) -> Option<usize> {
    let (j, k) = run(p, i.checked_add(1)?, 2, is_digit);
    (at(p, i) == Some(b'.') && k >= least).then_some(j)
}

/// Field 0 after its `V` and the space: up to three letters, 1–2 digits, `.`, 2 digits, then in a two-node phone's modem
/// image a third number of one digit or two or a third digit of the second, optional space padding (RH-12 pads inside
/// the field), then `\n`. The offset of the `\n`.
fn parse_version(p: &[u8], i: usize) -> Option<usize> {
    let (i, _) = run(p, i, 3, is_alpha);
    let (i, k) = run(p, i, 2, is_digit);
    if k == 0 {
        return None;
    }
    let i = dot_digits(p, i, 2)?;
    let (third, k) = run(p, i, 1, is_digit);
    let i = if k == 1 {
        third
    } else {
        dot_digits(p, i, 1).unwrap_or(i)
    };
    let (i, _) = run(p, i, usize::MAX, |c| c == b' ');
    (at(p, i) == Some(b'\n')).then_some(i)
}

/// Field 1: exactly `DD-MM-YY\n` or `DD-MM-YYYY\n`. The offset of the `\n`.
fn parse_date(p: &[u8], i: usize) -> Option<usize> {
    for (k, want) in b"99-99-99".iter().enumerate() {
        let c = at(p, i.checked_add(k)?)?;
        let ok = if *want == b'9' { is_digit(c) } else { c == *want };
        if !ok {
            return None;
        }
    }
    year_end(p, i.checked_add(8)?)
}

/// The offset of the `\n` after a date's year, whose first two digits end at `i`: there, or two digits on where the
/// year is written in full.
fn year_end(p: &[u8], i: usize) -> Option<usize> {
    let (nl, k) = run(p, i, 2, is_digit);
    (k != 1 && at(p, nl) == Some(b'\n')).then_some(nl)
}

/// Field 2: 2–4 capitals, `-`, 1–3 digits, up to three capitals, optionally `/` and 1–3 digits (`RH-30/31`), then
/// `\n`. The offset of the `\n`.
fn parse_product(p: &[u8], i: usize) -> Option<usize> {
    let (i, k) = run(p, i, 4, is_upper);
    if k < 2 || at(p, i) != Some(b'-') {
        return None;
    }
    let (i, k) = run(p, i.checked_add(1)?, 3, is_digit);
    if k == 0 {
        return None;
    }
    let (mut i, _) = run(p, i, 3, is_upper);
    if at(p, i) == Some(b'/') {
        let (j, k) = run(p, i.checked_add(1)?, 3, is_digit);
        if k == 0 {
            return None;
        }
        i = j;
    }
    (at(p, i) == Some(b'\n')).then_some(i)
}

/// `p[a..b]` without trailing spaces (a truncation to fixed field sizes would never bite: the grammar bounds every
/// field below them, version ≤ 11, date ≤ 10, designator ≤ 15 characters).
fn take(p: &[u8], a: usize, b: usize) -> String {
    let field = p.get(a..b).unwrap_or_default();
    let end = field
        .iter()
        .rposition(|&c| c != b' ')
        .map_or(0, |e| e.saturating_add(1));
    field
        .get(..end)
        .unwrap_or_default()
        .iter()
        .map(|&c| char::from(c))
        .collect()
}

/// Which grammar an identity block follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// DCT-4's: up to three letters, 1–2 digits, `.`, 2 digits, then in a two-node phone's modem image `.` and 1–2
    /// digits more, or a third digit; `DD-MM-YY` or `DD-MM-YYYY`. The space after the `V` may be missing.
    Dct4,
    /// BB5's: a version of letters, digits and dots, at most 24, with a digit and a dot and a digit or letter first
    /// (`06.21`, `05wk07v48.6`, `30.0.011`); `DD-MM-YY` or `DD-MM-YYYY`, or with dots for both dashes (`DD.MM.YY`). The
    /// designator's grammar is DCT-4's.
    Bb5,
}

/// BB5's field 0 after its `V ` (the space is always there). The offset of the `\n`.
fn parse_version_bb5(p: &[u8], i: usize) -> Option<usize> {
    let ok = |c: u8| c.is_ascii_alphanumeric() || c == b'.';
    let (j, k) = run(p, i, 24, ok);
    let field = p.get(i..j)?;
    if k == 0 || field.first() == Some(&b'.') || !field.contains(&b'.') || !field.iter().any(u8::is_ascii_digit) {
        return None;
    }
    let (j, _) = run(p, j, usize::MAX, |c| c == b' ');
    (at(p, j) == Some(b'\n')).then_some(j)
}

/// BB5's field 1: `DD-MM-YY\n` or `DD-MM-YYYY\n`, or the same with dots for both dashes. The offset of the `\n`.
fn parse_date_bb5(p: &[u8], i: usize) -> Option<usize> {
    let sep = at(p, i.checked_add(2)?)?;
    if sep != b'-' && sep != b'.' {
        return None;
    }
    for (k, want) in b"99-99-99".iter().enumerate() {
        let c = at(p, i.checked_add(k)?)?;
        let ok = if *want == b'9' { is_digit(c) } else { c == sep };
        if !ok {
            return None;
        }
    }
    year_end(p, i.checked_add(8)?)
}

/// Finds the identity block in the MCU span `image` loaded at `base`: exactly one designator (a block repeated with the
/// same designator counts once, the first wins).
///
/// # Errors
/// [`IdentError::NotFound`] when no block matches; [`IdentError::TwoProducts`] when two name different products.
pub fn identify(image: &[u8], base: u32) -> Result<FwIdent, IdentError> {
    identify_with(image, base, Rule::Dct4)
}

/// [`identify`] under `rule`.
///
/// # Errors
/// As [`identify`].
pub fn identify_with(image: &[u8], base: u32, rule: Rule) -> Result<FwIdent, IdentError> {
    let mut found = blocks(image, base, rule);
    let first = found.next().ok_or(IdentError::NotFound)?;
    match found.find(|id| id.product != first.product) {
        Some(other) => Err(IdentError::TwoProducts {
            first: first.product,
            second: other.product,
        }),
        None => Ok(first),
    }
}

/// Every identity block of `image` loaded at `base` under `rule`, in the image's order (a block repeated is each
/// time): the blocks [`identify_with`] judges.
pub fn blocks(image: &[u8], base: u32, rule: Rule) -> impl Iterator<Item = FwIdent> + '_ {
    type Field = fn(&[u8], usize) -> Option<usize>;
    let (version, date): (Field, Field) = match rule {
        Rule::Dct4 => (parse_version, parse_date),
        Rule::Bb5 => (parse_version_bb5, parse_date_bb5),
    };
    let mut i = 0usize;
    core::iter::from_fn(move || {
        // C: for (i = 0; i + 2 < len; i++), past a block's designator line once it is read
        while i.saturating_add(2) < image.len() {
            let v = i;
            i = i.saturating_add(1);
            let spaced = at(image, v.saturating_add(1)) == Some(b' ');
            if at(image, v) == Some(b'V') && (spaced || rule == Rule::Dct4) {
                let v0 = v.saturating_add(if spaced { 2 } else { 1 });
                if let Some(v1) = version(image, v0)
                    && let Some(d1) = date(image, v1.saturating_add(1))
                    && let Some(p1) = parse_product(image, d1.saturating_add(1))
                {
                    i = p1.saturating_add(1);
                    return Some(FwIdent {
                        va: base.wrapping_add(v as u32),
                        version: take(image, v0, v1),
                        date: take(image, v1.saturating_add(1), d1),
                        product: take(image, d1.saturating_add(1), p1),
                    });
                }
            }
        }
        None
    })
}

/// How a loose reading takes an identity block's lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LooseRule {
    /// The separators a numeric date may use (`DD-MM-YY`); a date that names its month uses `-`.
    pub date_seps: &'static [u8],
    /// The punctuation the field may hold besides letters and digits.
    pub field_punct: &'static [u8],
    /// The field's shortest and longest lengths.
    pub field_len: (usize, usize),
}

impl LooseRule {
    /// TIKU's second reading ([`crate::tiku::ident`]): dates with `-`, a field of letters, digits, `_` and `-` of one
    /// to sixteen characters.
    pub const TIKU: LooseRule = LooseRule {
        date_seps: b"-",
        field_punct: b"_-",
        field_len: (1, 16),
    };
    /// The wider reading of the library census (`ngfxe-fw-census`): dates with `-` or `.`, a field of letters, digits,
    /// `_`, `/`, `+` and `-` of three to sixteen characters.
    pub const WIDE: LooseRule = LooseRule {
        date_seps: b"-.",
        field_punct: b"_/+-",
        field_len: (3, 16),
    };
}

/// A block of the loose reading: the address of its `V` and its three lines as the image spells them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LooseBlock {
    /// The address of the leading `V`.
    pub va: u32,
    /// The version, without `"V "` and the padding.
    pub version: String,
    /// The date.
    pub date: String,
    /// The field, as spelled: the caller names what it designates.
    pub field: String,
}

/// Whether `d` is a build date as a loose reading spells one: `DD-MM-YY` or `DD-MM-YYYY` with `seps` for either dash,
/// `D-Mon-YY` or `DD-Mon-YY`.
fn date_like(d: &[u8], seps: &[u8]) -> bool {
    let digits = |r: &[u8]| !r.is_empty() && r.iter().all(u8::is_ascii_digit);
    let sep = |c: u8| seps.contains(&c);
    match d {
        [a, b, s1, m1, m2, s2, year @ ..] if matches!(year.len(), 2 | 4) && sep(*s1) && sep(*s2) => {
            digits(&[*a, *b, *m1, *m2]) && digits(year)
        }
        [day @ .., b'-', m1, m2, m3, b'-', y1, y2] if matches!(day.len(), 1 | 2) => {
            digits(day)
                && digits(&[*y1, *y2])
                && m1.is_ascii_uppercase()
                && m2.is_ascii_lowercase()
                && m3.is_ascii_lowercase()
        }
        _ => false,
    }
}

/// Every block of `image` loaded at `base` that the loose reading `rule` takes and whose field `accept` takes, in the
/// image's order.
pub fn loose_blocks<'a>(
    image: &'a [u8],
    base: u32,
    rule: &'a LooseRule,
    accept: impl Fn(&str) -> bool + 'a,
) -> impl Iterator<Item = LooseBlock> + 'a {
    let text = |a: usize, z: usize| -> String {
        image
            .get(a..z)
            .unwrap_or_default()
            .iter()
            .map(|c| char::from(*c))
            .collect()
    };
    let nl = |at: usize| image.get(at) == Some(&b'\n');
    let (field_min, field_max) = rule.field_len;
    let mut i = 0usize;
    core::iter::from_fn(move || {
        while i.saturating_add(2) < image.len() {
            let v = i;
            i = i.saturating_add(1);
            if image.get(v..v.saturating_add(2)) != Some(&b"V "[..]) {
                continue;
            }
            let v0 = v.saturating_add(2);
            let (_, n) = run(image, v0, 25, |c| c.is_ascii_alphanumeric() || c == b'.');
            let (_, pad) = run(image, v0.saturating_add(n), 8, |c| c == b' ');
            let d0 = v0.saturating_add(n).saturating_add(pad).saturating_add(1);
            let (_, d) = run(image, d0, 11, |c| {
                c.is_ascii_alphanumeric() || rule.date_seps.contains(&c)
            });
            let p0 = d0.saturating_add(d).saturating_add(1);
            let (_, p) = run(image, p0, field_max.saturating_add(1), |c| {
                c.is_ascii_alphanumeric() || rule.field_punct.contains(&c)
            });
            let version = image.get(v0..v0.saturating_add(n)).unwrap_or_default();
            let ok = (3..=24).contains(&n)
                && version.contains(&b'.')
                && version.iter().any(u8::is_ascii_digit)
                && nl(d0.saturating_sub(1))
                && date_like(image.get(d0..d0.saturating_add(d)).unwrap_or_default(), rule.date_seps)
                && nl(p0.saturating_sub(1))
                && (field_min..=field_max).contains(&p)
                && nl(p0.saturating_add(p));
            if !ok {
                continue;
            }
            let field = text(p0, p0.saturating_add(p));
            if accept(&field) {
                return Some(LooseBlock {
                    va: base.wrapping_add(u32::try_from(v).unwrap_or(u32::MAX)),
                    version: text(v0, v0.saturating_add(n)),
                    date: text(d0, d0.saturating_add(d)),
                    field,
                });
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::{LooseRule, date_like};

    /// The loose readings' dates: the numeric ones with each rule's separators, the month's name with dashes only.
    #[test]
    fn a_loose_date_takes_its_rules_separators() {
        for (text, wide, tiku) in [
            (&b"03-02-05"[..], true, true),
            (b"03.02.2005", true, false),
            (b"03-02.05", true, false),
            (b"03-02-2005", true, true),
            (b"12-Aug-05", true, true),
            (b"12-AUG-05", false, false),
            (b"12-Aug-2005", false, false),
            (b"12.Aug.05", false, false),
            (b"7-Mar-07", true, true),
            (b"-Mar-07", false, false),
            (b"03-02-5", false, false),
            (b"ab-cd-ef", false, false),
            (b"", false, false),
        ] {
            let shown = String::from_utf8_lossy(text);
            assert_eq!(date_like(text, LooseRule::WIDE.date_seps), wide, "{shown}");
            assert_eq!(date_like(text, LooseRule::TIKU.date_seps), tiku, "{shown}");
        }
    }
}
