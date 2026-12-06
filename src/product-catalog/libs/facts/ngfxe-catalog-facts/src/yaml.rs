// SPDX-License-Identifier: MPL-2.0

//! The YAML the product catalog is written in: a subset of YAML 1.2 that every YAML reader understands, read and
//! written here without a YAML library (the data's `SCHEMA.md` states it).
//!
//! - block mappings and block sequences only, two spaces per level, a sequence one level below its key;
//! - keys are `[a-z][a-z0-9_]*`;
//! - scalars are a double-quoted string (escapes `\\` and `\"` only), an integer, `null`, `true` or `false` -- a
//!   string is always quoted, so a version (`"05.50"`), a designator or a word like `no` is never misread;
//! - an empty sequence is `[]`; nothing else of the flow style, no comment, anchor, tag or tab;
//! - one multi-line scalar, for a paragraph: a folded block with strip chomping, `key: >-`, its lines two
//!   spaces deeper than its key, none blank, none indented otherwise and none over [`WRAP`] columns — read as its lines
//!   joined by one space ([`Value::Text`]).
//!
//! [`emit`] writes the canonical form: [`parse`] followed by [`emit`] of a canonical file is the file, byte for byte,
//! which is how `cargo xtask catalog check` holds the formatting stable. A paragraph is wrapped greedily at [`WRAP`]
//! columns.

use std::fmt::Write as _;

pub(crate) mod cases;

/// The widest line of a paragraph's block, in columns (characters, its indentation counted).
pub const WRAP: usize = 120;
/// The one block scalar header the subset reads: folded, with strip chomping.
const FOLDED: &str = ">-";

/// A value of the subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A double-quoted string.
    Str(String),
    /// A paragraph: a string written as a folded block scalar (`>-`) wrapped at [`WRAP`] columns. The schema says which
    /// strings are paragraphs (`super::schema::canonical` makes them so); a block read anywhere else is written back as
    /// a quoted string.
    Text(String),
    /// A block sequence (or `[]`).
    Seq(Vec<Value>),
    /// A block mapping, in the file's order.
    Map(Vec<(String, Value)>),
}

impl Value {
    /// The value at `key` of a mapping.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The value at a path of keys.
    pub fn at(&self, path: &[&str]) -> Option<&Value> {
        path.iter().try_fold(self, |v, k| v.get(k))
    }

    /// The string, when it is one (a paragraph is one).
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// The integer, when it is one.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// The items of a sequence (none for anything else).
    pub fn items(&self) -> &[Value] {
        match self {
            Value::Seq(s) => s,
            _ => &[],
        }
    }

    /// The entries of a mapping (none for anything else).
    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Map(m) => m,
            _ => &[],
        }
    }

    /// The string at `key`, or the empty string.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    /// The strings of the sequence at `key`.
    pub fn texts(&self, key: &str) -> Vec<&str> {
        self.get(key)
            .map(|v| v.items().iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }

    /// The integer at `key`.
    pub fn int(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(Value::as_int)
    }
}

/// One non-blank line: its number, its indentation and its text after the indentation; for a key whose value is a
/// paragraph's block, the paragraph (its lines are not lines of the structure).
struct Line<'a> {
    no: usize,
    indent: usize,
    text: &'a str,
    folded: Option<String>,
}

struct Parser<'a> {
    lines: Vec<Line<'a>>,
    pos: usize,
}

fn is_key(s: &str) -> bool {
    s.bytes().next().is_some_and(|c| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// `key: rest` or `key:` of a mapping line: the key and what follows it (trimmed; empty when a block follows).
fn split_entry(text: &str) -> Option<(&str, &str)> {
    let colon = text.find(':')?;
    let key = &text[..colon];
    let rest = &text[colon + 1..];
    if !is_key(key) || !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    Some((key, rest.trim_start_matches(' ')))
}

fn scalar(text: &str, no: usize) -> Result<Value, String> {
    match text {
        "null" => return Ok(Value::Null),
        "true" => return Ok(Value::Bool(true)),
        "false" => return Ok(Value::Bool(false)),
        "[]" => return Ok(Value::Seq(Vec::new())),
        _ => {}
    }
    if let Some(body) = text.strip_prefix('"') {
        let mut out = String::with_capacity(body.len());
        let mut chars = body.chars();
        loop {
            match chars.next() {
                None => return Err(format!("line {no}: a string without its closing quote")),
                Some('"') => {
                    return if chars.as_str().is_empty() {
                        Ok(Value::Str(out))
                    } else {
                        Err(format!("line {no}: text after a string's closing quote"))
                    };
                }
                Some('\\') => match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    other => {
                        return Err(format!(
                            "line {no}: escape `\\{}` (only `\\\\` and `\\\"` are written here)",
                            other.map(String::from).unwrap_or_default()
                        ));
                    }
                },
                Some(c) => out.push(c),
            }
        }
    }
    if text.starts_with(['>', '|']) {
        return Err(format!(
            "line {no}: `{text}`: the one block scalar is a paragraph's, `{FOLDED}` alone after its key, its lines two \
             spaces deeper"
        ));
    }
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
        return text
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("line {no}: integer out of range"));
    }
    Err(format!(
        "line {no}: `{text}` is not a quoted string, an integer, null, true, false or [] (strings are always \
         double-quoted)"
    ))
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Line<'a>> {
        self.lines.get(self.pos)
    }

    /// The block that starts at the current line, which is indented by `indent`.
    fn block(&mut self, indent: usize) -> Result<Value, String> {
        match self.peek() {
            Some(l) if l.text == "-" || l.text.starts_with("- ") => self.seq(indent),
            _ => self.map(indent),
        }
    }

    fn map(&mut self, indent: usize) -> Result<Value, String> {
        let mut out: Vec<(String, Value)> = Vec::new();
        while let Some(l) = self.peek() {
            if l.indent < indent {
                break;
            }
            let (no, text) = (l.no, l.text);
            if l.indent > indent {
                return Err(format!(
                    "line {no}: indented by {} where {indent} is expected",
                    l.indent
                ));
            }
            if text == "-" || text.starts_with("- ") {
                break;
            }
            let Some((key, rest)) = split_entry(text) else {
                return Err(format!("line {no}: not a `key: value` line (keys are [a-z][a-z0-9_]*)"));
            };
            if out.iter().any(|(k, _)| k == key) {
                return Err(format!("line {no}: key `{key}` twice"));
            }
            let folded = l.folded.clone();
            self.pos += 1;
            let value = if rest.is_empty() {
                match self.peek() {
                    Some(n) if n.indent == indent + 2 => self.block(indent + 2)?,
                    _ => {
                        return Err(format!(
                            "line {no}: `{key}:` has no value (a block two spaces deeper, or null, or [])"
                        ));
                    }
                }
            } else if let Some(text) = folded {
                Value::Text(text)
            } else {
                scalar(rest, no)?
            };
            out.push((key.to_owned(), value));
        }
        Ok(Value::Map(out))
    }

    fn seq(&mut self, indent: usize) -> Result<Value, String> {
        let mut out = Vec::new();
        while let Some(l) = self.peek() {
            if l.indent != indent || !(l.text == "-" || l.text.starts_with("- ")) {
                if l.indent > indent {
                    return Err(format!(
                        "line {}: indented by {} where {indent} is expected",
                        l.no, l.indent
                    ));
                }
                break;
            }
            let no = l.no;
            let item = l.text.get(2..).unwrap_or_default();
            if item.is_empty() {
                return Err(format!("line {no}: an empty sequence item"));
            }
            if split_entry(item).is_some() {
                // a mapping item: its first entry sits after the dash, the rest two spaces deeper
                if let Some(line) = self.lines.get_mut(self.pos) {
                    line.indent = indent + 2;
                    line.text = item;
                }
                out.push(self.map(indent + 2)?);
            } else {
                self.pos += 1;
                out.push(scalar(item, no)?);
            }
        }
        Ok(Value::Seq(out))
    }
}

/// The column of the key a line holds when its value is a paragraph's block (`key: >-`, or `- key: >-`, the first
/// entry of a sequence's mapping item), or `None`.
fn folded_key(indent: usize, body: &str) -> Option<usize> {
    let (column, entry) = match body.strip_prefix("- ") {
        Some(item) => (indent + 2, item),
        None => (indent, body),
    };
    match split_entry(entry) {
        Some((_, FOLDED)) => Some(column),
        _ => None,
    }
}

/// The columns a line takes: its characters.
fn columns(s: &str) -> usize {
    s.chars().count()
}

/// Reads a paragraph's block: the raw lines after its header (`after`, the header's line number), every one at
/// `indent`, none blank between two of them, none over [`WRAP`] columns. The paragraph and how many raw lines it took.
fn read_folded(raw: &[&str], after: usize, indent: usize) -> Result<(String, usize), String> {
    let mut words: Vec<&str> = Vec::new();
    let mut taken = 0;
    let mut blank = None;
    for (i, line) in raw.iter().enumerate() {
        let no = after + 1 + i;
        let body = line.trim_start_matches(' ');
        let at = line.len() - body.len();
        if body.is_empty() {
            blank.get_or_insert(no);
            continue;
        }
        if at < indent {
            break;
        }
        if let Some(b) = blank {
            return Err(format!(
                "line {b}: a blank line inside a paragraph's block (a paragraph is one)"
            ));
        }
        if at > indent {
            return Err(format!(
                "line {no}: indented by {at} in a paragraph's block indented by {indent} (no line is indented more)"
            ));
        }
        if line.contains('\t') {
            return Err(format!("line {no}: a tab"));
        }
        if line.ends_with('\r') {
            return Err(format!("line {no}: a CR line ending (LF only)"));
        }
        if line.ends_with(' ') {
            return Err(format!("line {no}: trailing space"));
        }
        if columns(line) > WRAP {
            return Err(format!(
                "line {no}: {} columns: a paragraph's block is wrapped at {WRAP}",
                columns(line)
            ));
        }
        words.push(body);
        taken = i + 1;
    }
    if words.is_empty() {
        return Err(format!(
            "line {after}: `{FOLDED}` with no line after it (a paragraph's lines are two spaces deeper than its key)"
        ));
    }
    Ok((words.join(" "), taken))
}

/// Reads a document of the subset: a mapping.
pub fn parse(text: &str) -> Result<Value, String> {
    let raw: Vec<&str> = text.split('\n').collect();
    let mut lines = Vec::new();
    let mut i = 0;
    while let Some(&line) = raw.get(i) {
        let no = i + 1;
        i += 1;
        if line.contains('\t') {
            return Err(format!("line {no}: a tab"));
        }
        if line.ends_with('\r') {
            return Err(format!("line {no}: a CR line ending (LF only)"));
        }
        let body = line.trim_start_matches(' ');
        if body.is_empty() {
            continue;
        }
        if body.starts_with('#') {
            return Err(format!("line {no}: a comment (notes go in `note:` fields)"));
        }
        if line.ends_with(' ') {
            return Err(format!("line {no}: trailing space"));
        }
        let indent = line.len() - body.len();
        let folded = match folded_key(indent, body) {
            Some(key) => {
                let (paragraph, taken) = read_folded(raw.get(i..).unwrap_or_default(), no, key + 2)?;
                i += taken;
                Some(paragraph)
            }
            None => None,
        };
        lines.push(Line {
            no,
            indent,
            text: body,
            folded,
        });
    }
    let mut p = Parser { lines, pos: 0 };
    let v = p.map(0)?;
    match p.peek() {
        Some(l) => Err(format!("line {}: unexpected `{}`", l.no, l.text)),
        None => Ok(v),
    }
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn emit_scalar(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(n) => {
            let _ = write!(out, "{n}");
        }
        Value::Str(s) | Value::Text(s) => quote(s, out),
        Value::Seq(_) | Value::Map(_) => out.push_str("[]"),
    }
}

/// A paragraph's lines at `indent`, wrapped greedily at [`WRAP`] columns, or `None` when the text cannot be folded
/// back to itself: empty, a line break or a tab in it, a space at an end or two together, or a word too long for a
/// line.
pub(crate) fn wrap(text: &str, indent: usize) -> Option<Vec<String>> {
    let width = WRAP.checked_sub(indent)?;
    if text.is_empty()
        || text.contains(['\n', '\r', '\t'])
        || text.starts_with(' ')
        || text.ends_with(' ')
        || text.contains("  ")
    {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let n = columns(word);
        if n > width {
            return None;
        }
        if !line.is_empty() && columns(&line) + 1 + n > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    Some(lines)
}

/// A paragraph after its key (`key:` written): ` >-` and its lines two spaces deeper than the key at `indent`, or the
/// quoted string where it cannot be folded.
fn emit_text(s: &str, indent: usize, out: &mut String) {
    match wrap(s, indent + 2) {
        Some(lines) => {
            out.push(' ');
            out.push_str(FOLDED);
            out.push('\n');
            for line in lines {
                out.push_str(&" ".repeat(indent + 2));
                out.push_str(&line);
                out.push('\n');
            }
        }
        None => {
            out.push(' ');
            quote(s, out);
            out.push('\n');
        }
    }
}

fn is_block(v: &Value) -> bool {
    match v {
        Value::Seq(s) => !s.is_empty(),
        Value::Map(_) => true,
        _ => false,
    }
}

fn emit_map(entries: &[(String, Value)], indent: usize, first_inline: bool, out: &mut String) {
    for (i, (k, v)) in entries.iter().enumerate() {
        if !(first_inline && i == 0) {
            out.push_str(&" ".repeat(indent));
        }
        out.push_str(k);
        out.push(':');
        if let Value::Text(s) = v {
            emit_text(s, indent, out);
        } else if is_block(v) {
            out.push('\n');
            emit_block(v, indent + 2, out);
        } else {
            out.push(' ');
            emit_scalar(v, out);
            out.push('\n');
        }
    }
}

fn emit_block(v: &Value, indent: usize, out: &mut String) {
    match v {
        Value::Map(m) => emit_map(m, indent, false, out),
        Value::Seq(s) => {
            for item in s {
                out.push_str(&" ".repeat(indent));
                out.push_str("- ");
                match item {
                    Value::Map(m) if !m.is_empty() => emit_map(m, indent + 2, true, out),
                    other => {
                        emit_scalar(other, out);
                        out.push('\n');
                    }
                }
            }
        }
        other => {
            emit_scalar(other, out);
            out.push('\n');
        }
    }
}

/// Writes a document in the canonical form: a blank line before every top-level block but the first key.
pub fn emit(v: &Value) -> String {
    let mut out = String::new();
    for (i, entry) in v.entries().iter().enumerate() {
        if i > 0 && matches!(entry.1, Value::Map(_) | Value::Seq(_)) {
            out.push('\n');
        }
        emit_map(std::slice::from_ref(entry), 0, false, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Value, emit, parse};

    const DOC: &str = "schema: 1\n\nsummary:\n  name: \"a \\\"b\\\" \\\\ c\"\n  empty: []\n  none: null\n  list:\n    \
                       - \"05.50\"\n    - \"no\"\n\nfacts:\n  - value: \"x\"\n    evidence: \"[D]\"\n  - value: null\n    \
                       nested:\n      deep: true\n      n: -3\n";

    #[test]
    fn canonical_text_round_trips() {
        let v = parse(DOC).expect("parses");
        assert_eq!(emit(&v), DOC);
        assert_eq!(v.at(&["summary", "name"]).and_then(Value::as_str), Some("a \"b\" \\ c"));
        assert_eq!(v.at(&["summary", "list"]).map(|l| l.items().len()), Some(2));
        assert_eq!(v.get("summary").map(|s| s.texts("list")), Some(vec!["05.50", "no"]));
        assert_eq!(v.at(&["summary", "empty"]), Some(&Value::Seq(Vec::new())));
        let facts = v.get("facts").map(Value::items).unwrap_or_default();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[1].at(&["nested", "n"]).and_then(Value::as_int), Some(-3));
    }

    #[test]
    fn what_is_outside_the_subset_is_refused() {
        for (text, why) in [
            ("a: b\n", "double-quoted"),
            ("a: \"x\n", "closing quote"),
            ("a: \"x\" y\n", "after a string"),
            ("a: \"\\n\"\n", "escape"),
            ("# c\n", "comment"),
            ("a:\n", "no value"),
            ("a:\n   b: 1\n", "no value"),
            ("a:\n  b: 1\n   c: 2\n", "indented"),
            ("a: 1\na: 2\n", "twice"),
            ("A: 1\n", "key"),
            ("a:\t1\n", "tab"),
            ("a: 1 \n", "trailing"),
            ("a: 1\r\n", "CR"),
            ("- 1\n", "unexpected"),
            ("a:\n  - \n", "trailing"),
        ] {
            let e = parse(text).expect_err(text);
            assert!(e.contains(why), "{text:?}: {e}");
        }
    }

    /// A paragraph: a folded block read as its lines joined by one space — as a mapping's value and as a sequence
    /// item's first key, a line that looks like a comment, a key or an item being words of it — and written back
    /// wrapped greedily at 120 columns, a quoted paragraph included.
    #[test]
    fn a_paragraph_is_a_folded_block_wrapped_at_120_columns() {
        let doc = "about:\n  overview:\n    value: >-\n      # not a comment, - not an item, key: not a key\n      \
                   and \"quoted\" \\ words\n    evidence: \"[W]\"\n  notable:\n    - value: >-\n        short\n      \
                   evidence: \"[D]\"\n";
        let v = parse(doc).expect("parses");
        assert_eq!(
            v.at(&["about", "overview", "value"]),
            Some(&Value::Text(
                "# not a comment, - not an item, key: not a key and \"quoted\" \\ words".to_owned()
            ))
        );
        let notable = v.at(&["about", "notable"]).map(Value::items).unwrap_or_default();
        assert_eq!(notable[0].get("value").and_then(Value::as_str), Some("short"));
        // written back: one line each (they fit), the canonical form
        let canonical = "about:\n  overview:\n    value: >-\n      # not a comment, - not an item, key: not a key and \
                         \"quoted\" \\ words\n    evidence: \"[W]\"\n  notable:\n    - value: >-\n        short\n      \
                         evidence: \"[D]\"\n";
        assert_eq!(emit(&v), canonical);
        assert_eq!(parse(canonical).expect("canonical"), v);
        // a long paragraph wraps at 120 columns, every line as full as it can be, and folds back to itself
        let words: Vec<String> = (0..60).map(|i| format!("word{i}")).collect();
        let text = words.join(" ");
        let long = Value::Map(vec![(
            "a".to_owned(),
            Value::Map(vec![("value".to_owned(), Value::Text(text.clone()))]),
        )]);
        let out = emit(&long);
        let lines: Vec<&str> = out.lines().skip(2).collect();
        assert!(lines.len() > 3, "{out}");
        for (i, l) in lines.iter().enumerate() {
            assert!(l.starts_with("    w") && l.chars().count() <= super::WRAP, "{l:?}");
            // greedy: the next line's first word would not have fitted
            if let Some(next) = lines.get(i + 1) {
                let first = next.trim_start().split(' ').next().unwrap_or_default();
                assert!(l.chars().count() + 1 + first.len() > super::WRAP, "{l:?} then {first}");
            }
        }
        assert_eq!(
            parse(&out).expect("parses").at(&["a", "value"]).and_then(Value::as_str),
            Some(text.as_str())
        );
        // wrapped another way, it reads the same and is written back the canonical way
        let narrow = format!("a:\n  value: >-\n    {}\n", words.join("\n    "));
        assert_eq!(emit(&parse(&narrow).expect("narrow")), out);
        // what cannot be folded back to itself stays a quoted string
        for odd in ["two  spaces", " outer", "a\nbreak", &"x".repeat(130)] {
            let v = Value::Map(vec![("value".to_owned(), Value::Text(odd.to_owned()))]);
            assert!(emit(&v).starts_with("value: \""), "{odd:?}");
        }
    }

    #[test]
    fn a_paragraph_outside_the_subset_is_refused() {
        let long = format!("a: >-\n  {}\n", "x ".repeat(60).trim_end());
        for (text, why) in [
            ("a: >\n  x\n", "`>-` alone"),
            ("a: |\n  x\n", "`>-` alone"),
            ("a: >+\n  x\n", "`>-` alone"),
            ("a: >2-\n  x\n", "`>-` alone"),
            ("a: >-\n", "no line after it"),
            ("a: >-\nb: 1\n", "no line after it"),
            ("a: >-\n  x\n\n  y\n", "blank line inside"),
            ("a: >-\n  x\n   y\n", "indented by 3"),
            ("a: >-\n  x \n", "trailing space"),
            ("- >-\n  x\n", "unexpected"),
            (long.as_str(), "wrapped at 120"),
        ] {
            let e = parse(text).expect_err(text);
            assert!(e.contains(why), "{text:?}: {e}");
        }
        // a blank line after the block, before the next key, is no part of it
        let v = parse("a: >-\n  x y\n\nb: 1\n").expect("parses");
        assert_eq!(v.get("a").and_then(Value::as_str), Some("x y"));
        assert_eq!(v.get("b").and_then(Value::as_int), Some(1));
    }

    #[test]
    fn a_non_canonical_file_parses_and_is_rewritten() {
        // blank lines anywhere, no blank line before a block: read, and written back in the one form
        let v = parse("a: 1\nb:\n  c: \"x\"\n\n  d: 2\ne: []\n").expect("parses");
        assert_eq!(emit(&v), "a: 1\n\nb:\n  c: \"x\"\n  d: 2\n\ne: []\n");
    }
}
