// SPDX-License-Identifier: MPL-2.0

//! `check-no-model-names` (the model-names rule): no product name, type designator or HWID in model-agnostic code.
//!
//! The decisions: comments are exempt (a comment cannot branch; provenance comments are the evidence discipline),
//! string literals and identifiers are not; numeric literals are checked as values and then blanked (a decimal literal
//! equal to a marketing number fails only in an identity context — around `==`/`!=` or before `=>`); marketing numbers
//! match with digit boundaries (`fw_6220_entry` fails, `115200` cannot; nor can four digits inside a run of 32 or more
//! hexadecimal digits, a digest's); series names (`N95`, `C7-00`) case-insensitively with an alphanumeric left guard
//! and a digit right guard, the one-digit form only with its `-`/`_`; type designators with an alphanumeric left guard,
//! a digit right guard and an optional `-`/`_` (required for a two-letter prefix with one digit). **A HWID is a model
//! name only in context**: a hex literal equal to one, or a delimited token in a string or an identifier, fails only on
//! a line that names a HWID (`hwid` in code or a string, case ignored: `hwid: 0x1000`, `hwid_0913`, `"HWID 0913"`), and
//! a decimal literal written with its leading zero (`0913`) anywhere — never an arbitrary constant (`0x8000` is a HWID
//! of the catalog's and a page size). A line carrying `not-a-model-name` is silenced. The vocabulary is
//! [`vocabulary`]'s `entries()` — its half generated from the product catalog's three generations, the hardware
//! matrix's beyond it.
//!
//! **TypeScript** (`.ts`, `.tsx`) is read by the same rules. There a number is a literal in code alone: in an element's
//! text (`<b>Nokia 6220</b>`) it is a word, told by the words beside it.
//!
//! **What may name a product** is in the policy: `[model_names] exempt`, the crates and files the rule leaves out (the
//! web's tests among them); `unit_tests`, the crates whose `#[cfg(test)]` items may; and `files`, a file whose work it
//! is, each with why. A row of `files` whose file is gone, names no product any more or says no why fails too.
//!
//! **Does not see**: JSON and other data; what is outside `scope` (the crates' and packages' `src/`, and xtask's), so a
//! build script, a bench or an example passes; in an element's text, a number between two signs (`(6220)`).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result};
use vocabulary::{Entry, Kind};

use crate::util::lex::{self, Class};
use crate::util::policy::{self, ModelNames, ModelNamesFile};
use crate::util::{self, report::Report, tree::Source, tree::any_glob};

use crate::util::report::Check;

/// `check-no-model-names`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-no-model-names", check, self_test);

mod catalog;
mod vocabulary;

/// The compiled vocabulary.
pub(crate) struct Vocab {
    numbers: BTreeSet<String>,
    hwids: BTreeMap<u64, String>,
    hwid_tokens: BTreeSet<String>,
    /// prefix (upper) -> (number digits -> token)
    designators: BTreeMap<String, BTreeMap<String, String>>,
    names: Vec<String>,
    /// The series names: the letter (lower case), the digits, the `-NN` of a one-digit form, the token.
    series: Vec<(u8, String, Option<String>, String)>,
}

/// A series name's parts (`N95`: `n`, `95`; `C7-00`: `c`, `7`, `00`); `None` for a token not of the form.
fn series_parts(token: &str) -> Option<(u8, String, Option<String>)> {
    let letter = token
        .bytes()
        .next()
        .filter(u8::is_ascii_alphabetic)?
        .to_ascii_lowercase();
    let rest = token.get(1..)?;
    let (digits, tail) = rest.split_once('-').map_or((rest, None), |(d, t)| (d, Some(t)));
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match (digits.len(), tail) {
        (2, None) if ok(digits) => Some((letter, digits.to_owned(), None)),
        (1, Some(t)) if ok(digits) && t.len() == 2 && ok(t) => Some((letter, digits.to_owned(), Some(t.to_owned()))),
        _ => None,
    }
}

/// The matcher's vocabulary from the vocabulary's entries.
pub(crate) fn vocab<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Result<Vocab> {
    let mut v = Vocab {
        numbers: BTreeSet::new(),
        hwids: BTreeMap::new(),
        hwid_tokens: BTreeSet::new(),
        designators: BTreeMap::new(),
        names: Vec::new(),
        series: Vec::new(),
    };
    for e in entries {
        let tok = e.token;
        match e.kind {
            Kind::ModelNumber => {
                v.numbers.insert(tok.to_owned());
            }
            Kind::Hwid => {
                let val = u64::from_str_radix(tok, 16).with_context(|| format!("bad hwid {tok}"))?;
                v.hwids.insert(val, tok.to_owned());
                v.hwid_tokens.insert(tok.to_owned());
            }
            Kind::TypeDesignator => {
                let (p, n) = tok.split_once('-').with_context(|| format!("bad designator {tok}"))?;
                v.designators
                    .entry(p.to_ascii_uppercase())
                    .or_default()
                    .insert(n.to_owned(), tok.to_owned());
            }
            Kind::ModelName => v.names.push(tok.to_owned()),
            Kind::SeriesName => {
                let (letter, digits, tail) = series_parts(tok).with_context(|| format!("bad series name {tok}"))?;
                v.series.push((letter, digits, tail, tok.to_owned()));
            }
        }
    }
    Ok(v)
}

/// One finding: line, column, token, what matched.
pub(crate) struct Hit {
    pub(crate) line: usize,
    pub(crate) col: usize,
    pub(crate) token: String,
    pub(crate) text: String,
}

fn is_alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

/// The shortest run of hexadecimal digits read as a digest (an MD5's 32): four of its digits between two of its
/// letters are no model number.
const DIGEST_HEX: usize = 32;

/// TypeScript's words a number may follow in code. After any other word it is an element's text.
const BEFORE_A_NUMBER: [&str; 17] = [
    "as",
    "await",
    "case",
    "default",
    "delete",
    "do",
    "else",
    "extends",
    "in",
    "instanceof",
    "is",
    "of",
    "return",
    "throw",
    "typeof",
    "void",
    "yield",
];

/// TypeScript's words that may follow a number in code. Before any other word it is an element's text.
const AFTER_A_NUMBER: [&str; 6] = ["as", "extends", "in", "instanceof", "of", "satisfies"];

/// Whether the number at `at` of a TypeScript source (its comments blanked) stands in an element's text, not in code: a
/// word beside it that is none of the language's, letters at its end that no number has (`6610i`), or the element's own
/// `>` and `<` around it.
fn in_text(buf: &[u8], at: Range<usize>) -> bool {
    // a character past ASCII is no code: a word's, or a text's own sign
    let word = |c: &&u8| is_alnum(**c) || matches!(**c, b'_' | b'$') || !c.is_ascii();
    let known = |w: &[u8], words: &[&str]| words.iter().any(|k| k.as_bytes() == w);
    let (before, number, after) = (&buf[..at.start], &buf[at.clone()], &buf[at.end..]);
    let trimmed = before.trim_ascii_end();
    let last = &trimmed[trimmed.len() - trimmed.iter().rev().take_while(word).count()..];
    let trimmed = after.trim_ascii_start();
    let next = &trimmed[..trimmed.iter().take_while(word).count()];
    let digits = number.iter().take_while(|c| c.is_ascii_digit() || **c == b'_').count();
    let suffix = match &number[digits..] {
        [] | b"n" | [b'.', ..] => false,
        [b'x' | b'X' | b'b' | b'B' | b'o' | b'O', ..] => number[0] != b'0',
        [b'e' | b'E', c, ..] => !c.is_ascii_digit(),
        _ => true,
    };
    suffix
        || (!last.is_empty() && !known(last, &BEFORE_A_NUMBER))
        || (!next.is_empty() && !known(next, &AFTER_A_NUMBER))
        || (before.last() == Some(&b'>') && after.first() == Some(&b'<'))
}

/// Scans the source at `path`, Rust or TypeScript; comments are exempt.
pub(crate) fn scan(path: &str, src: &str, v: &Vocab) -> Vec<Hit> {
    let rust = path.ends_with(".rs");
    let cls = lex::classify_at(path, src);
    // blank comments, keep strings and code
    let mut buf = lex::blank_marked(src, &cls, |k| k != Class::Comment);
    let mut hits = Vec::new();
    let line_of = |pos: usize, s: &[u8]| -> (usize, usize) {
        let line = s[..pos].iter().filter(|&&c| c == b'\n').count() + 1;
        let col = pos - s[..pos].iter().rposition(|&c| c == b'\n').map_or(0, |p| p + 1) + 1;
        (line, col)
    };
    let silenced: BTreeSet<usize> = src
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("not-a-model-name"))
        .map(|(i, _)| i + 1)
        .collect();
    // the lines that name a HWID, in code or a string (comments blanked): where a HWID is one
    let hwid_lines: BTreeSet<usize> = String::from_utf8_lossy(&buf)
        .lines()
        .enumerate()
        .filter(|(_, l)| l.to_ascii_lowercase().contains("hwid"))
        .map(|(i, _)| i + 1)
        .collect();

    // 1. numeric literals in code: check as values, then blank
    let mut i = 0;
    while i < buf.len() {
        let c = buf[i];
        let prev = i.checked_sub(1).map(|k| buf[k]);
        let starts =
            c.is_ascii_digit() && cls[i] == Class::Code && !prev.is_some_and(|p| is_alnum(p) || p == b'_' || p == b'.');
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        let hex = c == b'0' && matches!(buf.get(i + 1), Some(b'x' | b'X'));
        if hex {
            j += 2;
        }
        let end_of = |mut j: usize| {
            while j < buf.len() && (buf[j].is_ascii_alphanumeric() || buf[j] == b'_') {
                j += 1;
            }
            j
        };
        j = end_of(j);
        // its fraction with it: `0.2126` holds no 2126
        if !hex && buf.get(j) == Some(&b'.') && buf.get(j + 1).is_some_and(u8::is_ascii_digit) {
            j = end_of(j + 1);
        }
        if !rust && in_text(&buf, i..j) {
            i = j;
            continue;
        }
        let lit = String::from_utf8_lossy(&buf[i..j]).into_owned();
        let digits: String = if hex {
            lit[2..]
                .chars()
                .take_while(|c| c.is_ascii_hexdigit() || *c == '_')
                .filter(|c| *c != '_')
                .collect()
        } else {
            lit.chars()
                .take_while(|c| c.is_ascii_digit() || *c == '_')
                .filter(|c| *c != '_')
                .collect()
        };
        let (line, col) = line_of(i, &buf);
        if hex {
            if let Ok(val) = u64::from_str_radix(&digits, 16)
                && let Some(tok) = v.hwids.get(&val)
                && hwid_lines.contains(&line)
            {
                hits.push(Hit {
                    line,
                    col,
                    token: tok.clone(),
                    text: lit.clone(),
                });
            }
        } else if v.numbers.contains(&digits) || v.hwid_tokens.contains(&digits) {
            let before = String::from_utf8_lossy(&buf[..i]);
            let before = before.trim_end();
            let after = String::from_utf8_lossy(&buf[j..]);
            let after = after.trim_start();
            let identity = before.ends_with("==")
                || before.ends_with("!=")
                || after.starts_with("==")
                || after.starts_with("!=")
                || after.starts_with("=>");
            let number = identity && v.numbers.contains(&digits);
            // a HWID as written, its leading zero kept: `0913`
            let hwid = v.hwid_tokens.contains(&digits) && digits.len() == lit.len() && lit.starts_with('0');
            if number || hwid {
                hits.push(Hit {
                    line,
                    col,
                    token: digits.clone(),
                    text: lit.clone(),
                });
            }
        }
        for x in &mut buf[i..j] {
            *x = b' ';
        }
        i = j;
    }

    // 2. words in code and strings
    let text = buf;
    let n = text.len();
    let mut k = 0;
    while k < n {
        if !is_alnum(text[k]) {
            k += 1;
            continue;
        }
        let prev_alnum = k.checked_sub(1).is_some_and(|p| is_alnum(text[p]));
        // marketing numbers: a 4-digit run with digit boundaries (letters around are allowed)
        if text[k].is_ascii_digit() && !k.checked_sub(1).is_some_and(|p| text[p].is_ascii_digit()) {
            let mut e = k;
            while e < n && text[e].is_ascii_digit() {
                e += 1;
            }
            let run = String::from_utf8_lossy(&text[k..e]).into_owned();
            let hex_before = text[..k].iter().rev().take_while(|c| c.is_ascii_hexdigit()).count();
            let hex_after = text[e..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            let in_digest = hex_before + (e - k) + hex_after >= DIGEST_HEX;
            if v.numbers.contains(&run) && !in_digest {
                let (line, col) = line_of(k, &text);
                hits.push(Hit {
                    line,
                    col,
                    token: run.clone(),
                    text: run.clone(),
                });
            }
            // HWIDs as underscore- or non-alnum-delimited tokens, on a line that names a HWID
            let left_ok = !prev_alnum;
            let right_ok = !(e < n && is_alnum(text[e]));
            let (line, col) = line_of(k, &text);
            if left_ok && right_ok && v.hwid_tokens.contains(&run) && hwid_lines.contains(&line) {
                hits.push(Hit {
                    line,
                    col,
                    token: run.clone(),
                    text: run,
                });
            }
            k = e;
            continue;
        }
        if !prev_alnum && text[k].is_ascii_alphabetic() {
            // type designators: PREFIX [-_]? NUM with a digit right guard
            let mut e = k;
            while e < n && text[e].is_ascii_alphabetic() {
                e += 1;
            }
            let word_end = e;
            // try every prefix length 2..=4 of the letter run that is followed by sep/digits
            for plen in 2..=4usize.min(word_end - k) {
                if k + plen != word_end {
                    continue;
                }
                let prefix = String::from_utf8_lossy(&text[k..k + plen]).to_ascii_uppercase();
                let Some(nums) = v.designators.get(&prefix) else {
                    continue;
                };
                let mut d = k + plen;
                let sep = d < n && (text[d] == b'-' || text[d] == b'_');
                if sep {
                    d += 1;
                }
                let ds = d;
                while d < n && text[d].is_ascii_digit() {
                    d += 1;
                }
                if d == ds {
                    continue;
                }
                let num = String::from_utf8_lossy(&text[ds..d]).into_owned();
                if let Some(tok) = nums.get(&num) {
                    let needs_sep = plen == 2 && num.len() == 1;
                    if !needs_sep || sep {
                        let (line, col) = line_of(k, &text);
                        hits.push(Hit {
                            line,
                            col,
                            token: tok.clone(),
                            text: String::from_utf8_lossy(&text[k..d]).into_owned(),
                        });
                    }
                }
            }
            // series names (e.g. N95, C7-00): the letter alone before the digits, a digit right guard; the one-digit
            // form only with its `-`/`_` and its two digits
            for (letter, digits, tail, token) in &v.series {
                if text[k].to_ascii_lowercase() != *letter || word_end != k + 1 {
                    continue;
                }
                let d = k + 1;
                let mut end = d + digits.len();
                if text.get(d..end) != Some(digits.as_bytes()) {
                    continue;
                }
                if let Some(t) = tail {
                    let sep = text.get(end).is_some_and(|c| *c == b'-' || *c == b'_');
                    if !sep || text.get(end + 1..end + 1 + t.len()) != Some(t.as_bytes()) {
                        continue;
                    }
                    end += 1 + t.len();
                }
                if text.get(end).is_some_and(u8::is_ascii_digit) {
                    continue;
                }
                let (line, col) = line_of(k, &text);
                hits.push(Hit {
                    line,
                    col,
                    token: token.clone(),
                    text: String::from_utf8_lossy(&text[k..end]).into_owned(),
                });
            }
            // model names (e.g. N-Gage, N-Gage QD), whole and case-insensitive: each `-` or space may be `-`, `_`, a
            // space or absent
            for name in &v.names {
                let pat: Vec<u8> = name
                    .bytes()
                    .filter(|c| *c != b'-' && *c != b' ')
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                let mut p = k;
                let mut m = 0;
                while p < n && m < pat.len() {
                    let c = text[p].to_ascii_lowercase();
                    if c == pat[m] {
                        m += 1;
                        p += 1;
                    } else if (c == b'-' || c == b'_' || c == b' ') && m > 0 {
                        p += 1;
                    } else {
                        break;
                    }
                }
                if m == pat.len() && !(p < n && is_alnum(text[p])) {
                    let (line, col) = line_of(k, &text);
                    hits.push(Hit {
                        line,
                        col,
                        token: name.clone(),
                        text: String::from_utf8_lossy(&text[k..p]).into_owned(),
                    });
                }
            }
            k = word_end;
            continue;
        }
        k += 1;
    }
    hits.retain(|h| !silenced.contains(&h.line));
    hits
}

/// Whether the check reads the file at `path`: Rust or TypeScript, in the scope and not left out.
fn reads(c: &ModelNames, path: &str) -> bool {
    [".rs", ".ts", ".tsx"].iter().any(|e| path.ends_with(e)) && any_glob(&c.scope, path) && !any_glob(&c.exempt, path)
}

/// A Rust source with its `#[cfg(test)]` items blanked, its lines and offsets kept.
fn without_unit_tests(src: &str) -> String {
    let mut out = src.as_bytes().to_vec();
    for item in lex::test_items(&lex::code_only(src)) {
        for c in &mut out[item] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The findings in `texts` (path, source: what [`reads`] keeps) against the policy's rows, and the rows' own; how many
/// sources there were.
fn judge(c: &ModelNames, v: &Vocab, texts: impl IntoIterator<Item = (String, String)>, r: &mut Report) -> usize {
    let mut read = BTreeSet::new();
    let mut by_file = BTreeMap::new();
    for (path, src) in texts {
        let hits = if any_glob(&c.unit_tests, &path) {
            scan(&path, &without_unit_tests(&src), v)
        } else {
            scan(&path, &src, v)
        };
        if !hits.is_empty() {
            by_file.insert(path.clone(), hits);
        }
        read.insert(path);
    }
    for row in &c.files {
        let at = format!("[model_names] files `{}`", row.path);
        if row.why.trim().is_empty() {
            r.fail(format!("{at}: say why it names a product"));
        }
        if !read.contains(&row.path) {
            r.fail(format!(
                "{at}: not among the sources scanned (moved or gone: drop or move the row)"
            ));
        } else if by_file.remove(&row.path).is_none() {
            r.fail(format!("{at}: names no product any more -- drop the row"));
        }
    }
    for (path, hits) in by_file {
        for h in hits {
            r.fail(format!(
                "{path}:{}:{}: product name `{}` in model-agnostic code (matched `{}`)",
                h.line, h.col, h.token, h.text
            ));
        }
    }
    read.len()
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-no-model-names");
    let pol = policy::load(root)?;
    let c = &pol.model_names;
    let vocab = vocab(vocabulary::entries())?;
    let texts = util::tree::files_where(root, Source::Worktree, |p| reads(c, p))?
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()));
    let n = judge(c, &vocab, texts, &mut r);
    for gap in catalogue_gaps(&vocab, &ngfxe_catalogue::CATALOGUE) {
        r.fail(format!(
            "the vocabulary cannot match {gap}, which the catalogue names: its product catalog folder states it, and `cargo \
             xtask catalog gen` writes the vocabulary's catalog half"
        ));
    }
    r.note(format!(
        "{n} sources scanned against the vocabulary's {} names ({} of them the catalog's)",
        vocabulary::entries().count(),
        vocabulary::CATALOG.len()
    ));
    Ok(r)
}

/// A word's series token, as the catalog's generator reads one (`N95` of `N95`, `N93` of `N93i`, `C7-00`); `None`
/// for any other word.
fn series_of(word: &str) -> Option<&str> {
    let b = word.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_uppercase) {
        return None;
    }
    let digits = b.iter().skip(1).take_while(|c| c.is_ascii_digit()).count();
    let end = match digits {
        1 if b.get(2) == Some(&b'-') && b.get(3..5).is_some_and(|d| d.iter().all(u8::is_ascii_digit)) => 5,
        2 => 3,
        _ => return None,
    };
    (!b.get(end).is_some_and(u8::is_ascii_digit))
        .then(|| word.get(..end))
        .flatten()
}

/// What the catalogue names that the vocabulary cannot match (the lint catches only what its vocabulary
/// holds): each registered product's designator and aliases (by their `PREFIX-digits` stem, as
/// the matcher reads them), each four-digit model number and series name of its names, and each board's HWIDs.
fn catalogue_gaps(v: &Vocab, catalogue: &ngfxe_catalogue::Catalogue) -> Vec<String> {
    let mut gaps = Vec::new();
    let designator = |d: &str| {
        let (prefix, rest) = d.split_once('-').unwrap_or((d, ""));
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        v.designators
            .get(&prefix.to_ascii_uppercase())
            .is_some_and(|m| m.contains_key(&digits))
    };
    for p in catalogue.products() {
        for d in std::iter::once(p.designator).chain(p.aliases.iter().map(|a| a.designator)) {
            if !designator(d) {
                gaps.push(format!("the designator `{d}`"));
            }
        }
        for name in p.names {
            let b = name.as_bytes();
            for (i, w) in b.windows(4).enumerate() {
                let bounded = !i
                    .checked_sub(1)
                    .is_some_and(|j| b.get(j).is_some_and(u8::is_ascii_digit))
                    && !b.get(i + 4).is_some_and(u8::is_ascii_digit);
                let number = std::str::from_utf8(w).unwrap_or_default();
                if bounded && w.iter().all(u8::is_ascii_digit) && !v.numbers.contains(number) {
                    gaps.push(format!("the model number `{number}` of {}", p.designator));
                }
            }
            for word in name.split_whitespace() {
                if let Some(t) = series_of(word)
                    && !v.series.iter().any(|(.., token)| token == t)
                {
                    gaps.push(format!("the series name `{t}` of {}", p.designator));
                }
            }
        }
        for b in p.boards {
            for hwid in b.hwid.value().iter().flat_map(|h| [h.first, h.last]) {
                if !v.hwid_tokens.contains(hwid) {
                    gaps.push(format!("the HWID `{hwid}` of `{}`", b.id));
                }
            }
        }
    }
    gaps.sort();
    gaps.dedup();
    gaps
}

/// The rule can fail, and its boundaries hold; the vocabulary loads, and a malformed entry does not.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-no-model-names --self-test");
    let entry = |token, kind| Entry {
        token,
        kind,
        sources: &[],
    };
    let table = [
        entry("0913", Kind::Hwid),
        entry("1000", Kind::Hwid),
        entry("8000", Kind::Hwid),
        entry("N95", Kind::SeriesName),
        entry("E90", Kind::SeriesName),
        entry("C7-00", Kind::SeriesName),
        entry("6220", Kind::ModelNumber),
        entry("3300", Kind::ModelNumber),
        entry("RH-20", Kind::TypeDesignator),
        entry("RM-2", Kind::TypeDesignator),
        entry("RM-25", Kind::TypeDesignator),
        entry("N-Gage", Kind::ModelName),
        entry("Remote Camera", Kind::ModelName),
    ];
    let v = match vocab(&table) {
        Ok(v) => v,
        Err(e) => {
            r.fail(format!("vocabulary does not load: {e}"));
            return r;
        }
    };
    match vocab(vocabulary::entries()) {
        Ok(full)
            if !full.numbers.is_empty()
                && !full.hwids.is_empty()
                && !full.designators.is_empty()
                && !full.names.is_empty()
                && !full.series.is_empty() =>
        {
            // the catalogue's products, all named; and the small table above misses the 6610i's
            let gaps = catalogue_gaps(&full, &ngfxe_catalogue::CATALOGUE);
            if !gaps.is_empty() {
                r.fail(format!("the vocabulary misses {gaps:?}"));
            }
            if !catalogue_gaps(&v, &ngfxe_catalogue::CATALOGUE)
                .iter()
                .any(|g| g.contains("RM-37"))
            {
                r.fail("a registered designator missing from the vocabulary is not found");
            }
        }
        Ok(_) => r.fail("the vocabulary lacks a kind the matcher uses"),
        Err(e) => r.fail(format!("the vocabulary does not load: {e}")),
    }
    for bad in [
        entry("09x3", Kind::Hwid),
        entry("RH20", Kind::TypeDesignator),
        entry("N9", Kind::SeriesName),
        entry("C7-0", Kind::SeriesName),
        entry("7N9", Kind::SeriesName),
    ] {
        if vocab(&[bad]).is_ok() {
            r.fail(format!("a malformed {:?} loads: {}", bad.kind, bad.token));
        }
    }
    let bad = [
        "fn rh20_reset() {}",
        "let fw_6220_entry = 1;",
        "let s = \"Nokia 6220\";",
        "if hwid == 0x0913 {}",
        "match m { 3300 => {} }",
        "struct Rh20Board;",
        "let x = RM_2;",
        "let n = \"N-Gage\";",
        // a name of several words, whole: in a string, in snake and camel case
        "let s = \"Nokia Remote Camera\";",
        "fn remote_camera() {}",
        "struct RemoteCamera;",
        "const B: &str = \"RH-20\";",
        "let s = \"abc6220def\";",
        // a HWID where a line names one, as a hex literal, a token or in a string; as written, its leading zero kept
        "let hwid = 0x1000;",
        "board.hwid == 0x8000",
        "let hwid_0913 = 1;",
        "let s = \"HWID 1000\";",
        "const C: u16 = 0913;",
        // series names, in snake and camel case, in strings, the one-digit form with its separator
        "let n95_board = 1;",
        "struct E90Board;",
        "let s = \"Nokia e90\";",
        "let s = \"c7-00\";",
        "fn c7_00() {}",
    ];
    let good = [
        "// the 6220 RH-20 writes EBUSC+0x08",
        "let baud = 115200;",
        "let top = 0x03100000;",
        "let poll_ms = 3300;",
        "let arm925t = 1;",
        "let rm2 = 3;",
        "let stv0900 = 1;",
        "let x = 6220; // not-a-model-name: a count",
        "/* RM-25 */ let y = 1;",
        // a HWID's value as an arbitrary constant, a token where no HWID is named
        "let page = 0x1000;",
        "if mask == 0x8000 {}",
        "let x = 0x0913;",
        "let s = \"1000 ms\";",
        "let rate_8000 = 1;",
        // four digits of a digest
        "let d = \"bb9f929b1471be102cc3708d5c2c8f15d7440d6220d640ec64d2097e71d943f4\";",
        // not a series name: a bare one-digit form, a letter inside a word, a longer number
        "let c7 = 1;",
        "let xn95 = 1;",
        "let e900 = 2;",
        "let s = \"c700\";",
        // a name of several words is not its first word alone
        "let remote = 1;",
        "let s = \"a remote host\";",
    ];
    let bad_ts = [
        "const TRY = \"try/6220\";",
        "const lights = ['RH-20'];",
        "const s = `Nokia ${n} RH-20`;",
        "const t = { rh20: 1 };",
        "if (model === 6220) return;",
        "const board = { hwid: 0x0913 };",
        // an element's text: a number is a word there
        "<p>Nokia 6220</p>",
        "<b>6220</b>",
        "<p>the 6220 and more</p>",
        "<p>\n  6220 phones\n</p>",
        "<p>like the 3300i, a</p>",
    ];
    let good_ts = [
        "// the 6220",
        "const s = \"a\"; /* RH-20 */",
        "const MAX = 3300;",
        "const max = 3300 as number;",
        "const f = () => { return 3300; };",
        "const s = `${two(Math.floor(t / 3300))}`;",
        "const n = 3300n + 3300e1 + 0.6220 + 1.3300;",
        "type T = 3300 | 6220;",
        "const s = \"6220\"; // not-a-model-name: a count",
        "const x = 0x6220;",
    ];
    let cases = [("a.rs", &bad[..], &good[..]), ("a.tsx", &bad_ts[..], &good_ts[..])];
    for (path, bad, good) in cases {
        for s in bad {
            if scan(path, s, &v).is_empty() {
                r.fail(format!("{path}: not caught: {s:?}"));
            }
        }
        for s in good {
            let hits = scan(path, s, &v);
            if !hits.is_empty() {
                r.fail(format!(
                    "{path}: false positive on {s:?}: {}",
                    hits.iter().map(|h| h.text.clone()).collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    rows_hold(&v, &mut r);
    r
}

/// The policy's rows: what each leaves out, and the ways a row of `files` fails.
fn rows_hold(v: &Vocab, r: &mut Report) {
    let row = |path: &str, why: &str| ModelNamesFile {
        path: path.to_owned(),
        why: why.to_owned(),
    };
    let globs = |g: &[&str]| g.iter().map(|&g| g.to_owned()).collect();
    let policy = |files| ModelNames {
        scope: globs(&["src/**"]),
        exempt: globs(&["src/**/*.test.ts"]),
        unit_tests: globs(&["src/table/**"]),
        files,
    };
    let of = |files| {
        let c = policy(files);
        let mut found = Report::new("rows");
        let named = "const A: &str = \"RH-20\";\n";
        let tests = "#[cfg(test)]\nmod tests {\n    // é\n    const A: &str = \"RH-20\";\n}\n";
        let texts = [
            ("src/a.rs", named.to_owned()),
            ("src/b.ts", "const b = \"RH-20\";".to_owned()),
            ("src/b.test.ts", "const b = \"RH-20\";".to_owned()),
            ("src/c.json", "\"RH-20\"".to_owned()),
            ("src/d.rs", tests.to_owned()),
            ("src/plain.rs", "const N: u8 = 1;".to_owned()),
            ("src/table/a.rs", tests.to_owned()),
            ("src/table/b.rs", format!("{tests}{named}")),
        ];
        let texts = texts
            .into_iter()
            .filter(|(p, _)| reads(&c, p))
            .map(|(p, s)| (p.to_owned(), s));
        judge(&c, v, texts, &mut found);
        found.failures
    };
    let hold = |got: Vec<String>, want: &[&str], what: &str, r: &mut Report| {
        if got.len() != want.len() || got.iter().zip(want).any(|(g, w)| !g.contains(w)) {
            r.fail(format!("{what}: {got:?}, not {want:?}"));
        }
    };
    hold(
        of(Vec::new()),
        &["src/a.rs:1:", "src/b.ts:1:", "src/d.rs:4:", "src/table/b.rs:6:"],
        "a source, a web source, a crate's unit test and a table beside a unit test that may",
        r,
    );
    hold(
        of(vec![
            row("src/a.rs", "its work"),
            row("src/b.ts", " "),
            row("src/d.rs", "its work"),
            row("src/table/b.rs", "its work"),
            row("src/plain.rs", "its work"),
            row("src/gone.rs", "its work"),
        ]),
        &[
            "`src/b.ts`: say why",
            "`src/plain.rs`: names no",
            "`src/gone.rs`: not among",
        ],
        "rows of `files`",
        r,
    );
}
