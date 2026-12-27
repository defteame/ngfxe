// SPDX-License-Identifier: MPL-2.0

//! A small Rust lexer for the lints, and a smaller TypeScript one: each classifies every byte of a source as code,
//! string or comment.
//!
//! The Rust one ([`classify`]) knows line and nested block comments, string and byte-string literals with escapes, raw
//! strings with any number of `#`, and char literals (told apart from lifetimes): enough to say whether a byte is
//! inside a comment or a string. What the TypeScript one knows is said at [`classify_ts`].
//!
//! [`inclusions`] reads with it what a source compiles in from elsewhere: `include_str!`, `include_bytes!`, `include!`
//! and `#[path = …]` with a literal path in its code. `check-layers` holds the ones that leave their package, and the
//! parity and GUI paths and the A/B tool's version count them as the crate's files.

use std::ops::Range;

/// What a byte of the source is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    Code,
    Str,
    Comment,
}

/// One class per byte of `src`.
pub(crate) fn classify(src: &str) -> Vec<Class> {
    let b = src.as_bytes();
    let mut c = vec![Class::Code; b.len()];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    c[i] = Class::Comment;
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 0usize;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        c[i] = Class::Comment;
                        c[i + 1] = Class::Comment;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth = depth.saturating_sub(1);
                        c[i] = Class::Comment;
                        c[i + 1] = Class::Comment;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        c[i] = Class::Comment;
                        i += 1;
                    }
                }
            }
            b'r' if is_raw_start(b, i) => {
                // r"..." / r#"..."# / br"..."
                let mut j = i + 1;
                let mut hashes = 0;
                while b.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                // b[j] == '"'
                j += 1;
                loop {
                    if j >= b.len() {
                        break;
                    }
                    if b[j] == b'"' && (1..=hashes).all(|k| b.get(j + k) == Some(&b'#')) {
                        j += 1 + hashes;
                        break;
                    }
                    j += 1;
                }
                for x in c.iter_mut().take(j.min(b.len())).skip(i) {
                    *x = Class::Str;
                }
                i = j;
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() {
                    if b[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b[j] == b'"' {
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                for x in c.iter_mut().take(j.min(b.len())).skip(i) {
                    *x = Class::Str;
                }
                i = j;
            }
            b'\'' => {
                // a char literal: '\..' or 'x' (one ASCII byte); anything else is a lifetime or a label
                if b.get(i + 1) == Some(&b'\\') {
                    let mut j = i + 2;
                    while j < b.len() && b[j] != b'\'' && b[j] != b'\n' {
                        j += 1;
                    }
                    let end = (j + 1).min(b.len());
                    for x in c.iter_mut().take(end).skip(i) {
                        *x = Class::Str;
                    }
                    i = end;
                } else if b.get(i + 2) == Some(&b'\'') {
                    for x in c.iter_mut().take((i + 3).min(b.len())).skip(i) {
                        *x = Class::Str;
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    c
}

/// One class per byte of a TypeScript source: `//` and `/* … */` comments, strings with their escapes (one in `"` or
/// `'` ends with its line at the latest), and template literals, the code of each `${…}` in them told apart.
///
/// **Does not know** a regular expression or a JSX element's text: both read as code, a quote in them as a string's
/// start.
pub(crate) fn classify_ts(src: &str) -> Vec<Class> {
    /// A template's text from `j`: marked, to its closing backtick or a `${`; the byte after, and whether code follows.
    fn template(b: &[u8], c: &mut [Class], mut j: usize) -> (usize, bool) {
        while j < b.len() {
            let len = match (b[j], b.get(j + 1)) {
                (b'\\', Some(_)) | (b'$', Some(b'{')) => 2,
                _ => 1,
            };
            c[j..j + len].fill(Class::Str);
            match b[j] {
                b'`' => return (j + 1, false),
                b'$' if len == 2 => return (j + 2, true),
                _ => j += len,
            }
        }
        (j, false)
    }
    let b = src.as_bytes();
    let mut c = vec![Class::Code; b.len()];
    // the `${…}` the scan stands in, the innermost last: each its open braces
    let mut within: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let text = match (b[i], within.last_mut()) {
            (b'`', _) => true,
            (b'}', Some(0)) => {
                within.pop();
                true
            }
            (b'{', Some(n)) => {
                *n += 1;
                false
            }
            (b'}', Some(n)) => {
                *n -= 1;
                false
            }
            _ => false,
        };
        if text {
            c[i] = Class::Str;
            let (end, code) = template(b, &mut c, i + 1);
            if code {
                within.push(0);
            }
            i = end;
            continue;
        }
        let end = match (b[i], b.get(i + 1)) {
            (q @ (b'"' | b'\''), _) => {
                let mut j = i + 1;
                while j < b.len() && b[j] != q && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = (j + 1).min(b.len());
                c[i..end].fill(Class::Str);
                end
            }
            (b'/', Some(b'/')) => {
                let end = b[i..].iter().position(|&x| x == b'\n').map_or(b.len(), |k| i + k);
                c[i..end].fill(Class::Comment);
                end
            }
            (b'/', Some(b'*')) => {
                let end = find(b, b"*/", i + 2).map_or(b.len(), |k| k + 2);
                c[i..end].fill(Class::Comment);
                end
            }
            _ => i + 1,
        };
        i = end;
    }
    c
}

/// One class per byte of the source at `path`: a Rust file's by [`classify`], any other's by [`classify_ts`].
pub(crate) fn classify_at(path: &str, src: &str) -> Vec<Class> {
    if path.ends_with(".rs") {
        classify(src)
    } else {
        classify_ts(src)
    }
}

fn is_raw_start(b: &[u8], i: usize) -> bool {
    // the `r` must not end an identifier (`for"..."` is not a thing, but `bar#` is not a raw string either)
    let prev_ident = i
        .checked_sub(1)
        .and_then(|k| b.get(k))
        .is_some_and(|p| p.is_ascii_alphanumeric() && *p != b'b' || *p == b'_');
    if prev_ident {
        // allow `br"..."`
        let is_br = i >= 1 && b[i - 1] == b'b' && !(i >= 2 && (b[i - 2].is_ascii_alphanumeric() || b[i - 2] == b'_'));
        if !is_br {
            return false;
        }
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    b.get(j) == Some(&b'"')
}

/// **Blank what is not wanted**, the one implementation: `src` with a space for every byte whose mark `keep` refuses —
/// one mark a byte: [`classify`]'s classes, or another language's lexer's — and every newline kept, so lines and
/// offsets stay the source's. Bytes, not characters: what is kept is the source's own, a non-ASCII character of a
/// string included.
pub(crate) fn blank_marked<M: Copy>(src: &str, marks: &[M], keep: impl Fn(M) -> bool) -> Vec<u8> {
    src.bytes()
        .zip(marks)
        .map(|(b, m)| if b == b'\n' || keep(*m) { b } else { b' ' })
        .collect()
}

/// [`blank_marked`] over a Rust source's classes.
pub(crate) fn blank(src: &str, keep: impl Fn(Class) -> bool) -> Vec<u8> {
    blank_marked(src, &classify(src), keep)
}

/// A blanked Rust source as text: a class begins and ends at an ASCII delimiter, so no character is cut.
fn text(blanked: Vec<u8>) -> String {
    String::from_utf8(blanked).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// The source with comments blanked (newlines kept, so line numbers stay).
pub(crate) fn without_comments(src: &str) -> String {
    text(blank(src, |k| k != Class::Comment))
}

/// The source with comments and string literals blanked (newlines kept, so line numbers stay): what the source lints
/// match identifiers in.
pub(crate) fn code_only(src: &str) -> String {
    text(blank(src, |k| k == Class::Code))
}

/// `rel` joined to `base` (both `/`-separated, relative to the workspace root), `.` and `..` resolved; `None` when it
/// leaves the root.
fn joined(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for c in rel.split(['/', '\\']) {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some(parts.join("/"))
}

/// The text of a literal (`"…"`, `r"…"`, `r#"…"#`, a `b` before either): its delimiters off.
fn literal(lit: &str) -> &str {
    let t = lit.trim_start_matches('b').trim_start_matches('r');
    t.trim_start_matches('#').trim_end_matches('#').trim_matches('"')
}

/// Where `needle` is in `hay` at or after `from`.
fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|k| k + from)
}

/// One file a source compiles in: `include_str!`, `include_bytes!`, `include!`, or a module by `#[path = …]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Inclusion {
    /// The file, relative to the workspace root.
    pub(crate) target: String,
    /// A module's source (`#[path]`): code, where the macros take text or bytes.
    pub(crate) module: bool,
    /// The 1-based line of the macro or the attribute.
    pub(crate) line: usize,
}

/// The paths a source compiles in (`file` and `dir`, its crate's directory, relative to the workspace root): each
/// relative to the workspace root.
pub(crate) fn included_by(file: &str, dir: &str, src: &str) -> Vec<String> {
    inclusions(file, dir, src).into_iter().map(|i| i.target).collect()
}

/// [`included_by`] with what each inclusion is and where: the macros' in the source's order, then the `#[path]`
/// modules' (`check-layers` holds the ones that leave their package to `[layers.includes]`).
pub(crate) fn inclusions(file: &str, dir: &str, src: &str) -> Vec<Inclusion> {
    let cls = classify(src);
    // the code alone, byte for byte (comments and literals blanked)
    let code = blank_marked(src, &cls, |k| k == Class::Code);
    let here = file.rsplit_once('/').map_or("", |(d, _)| d);
    // the literals between two offsets, in order
    let literals = |from: usize, to: usize| -> Vec<&str> {
        let mut v = Vec::new();
        let mut i = from;
        while i < to {
            if cls[i] == Class::Str {
                let start = i;
                while i < to && cls[i] == Class::Str {
                    i += 1;
                }
                v.push(literal(&src[start..i]));
            } else {
                i += 1;
            }
        }
        v
    };
    let line_of = |at: usize| code[..at].iter().filter(|&&c| c == b'\n').count() + 1;
    let mut out = Vec::new();
    for mac in [&b"include_str!"[..], b"include_bytes!", b"include!"] {
        let mut from = 0;
        while let Some(at) = find(&code, mac, from) {
            from = at + mac.len();
            let in_ident = at
                .checked_sub(1)
                .is_some_and(|k| code[k].is_ascii_alphanumeric() || code[k] == b'_');
            let Some(open) = (from..code.len()).find(|&k| !code[k].is_ascii_whitespace()) else {
                break;
            };
            if in_ident || code[open] != b'(' {
                continue;
            }
            // the matching parenthesis
            let mut depth = 0usize;
            let mut close = None;
            for (k, c) in code.iter().enumerate().skip(open) {
                match c {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(k);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(close) = close else { break };
            let strings = literals(open, close);
            let target = if find(&code[open..close], b"env!", 0).is_some() {
                // `concat!(env!("CARGO_MANIFEST_DIR"), "/…")`: the crate's; any other variable (`OUT_DIR`): a build's
                if strings.first() == Some(&"CARGO_MANIFEST_DIR") {
                    joined(dir, &strings[1..].concat())
                } else {
                    None
                }
            } else {
                strings.first().and_then(|l| joined(here, l))
            };
            out.extend(target.map(|target| Inclusion {
                target,
                module: false,
                line: line_of(at),
            }));
        }
    }
    // `#[path = "…"]` on a module: relative to the including file's directory
    let mut from = 0;
    while let Some(at) = find(&code, b"#[path", from) {
        from = at + 6;
        let Some(end) = find(&code, b"]", from) else { break };
        if let Some(l) = literals(from, end).first() {
            out.extend(joined(here, l).map(|target| Inclusion {
                target,
                module: true,
                line: line_of(at),
            }));
        }
    }
    out
}

/// A byte of an identifier: an ASCII letter or digit, or `_`.
pub(crate) fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The index just past the bracket matching the one at `open` (`(`, `[`, `{` or `<`).
pub(crate) fn matching(b: &[u8], open: usize) -> Option<usize> {
    let (o, c) = match b.get(open)? {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        b'{' => (b'{', b'}'),
        b'<' => (b'<', b'>'),
        _ => return None,
    };
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        // `->` is not a closing angle bracket
        if b[i] == b'>' && c == b'>' && i > 0 && b[i - 1] == b'-' {
            i += 1;
            continue;
        }
        if b[i] == o {
            depth += 1;
        } else if b[i] == c {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
        i += 1;
    }
    None
}

/// Where the `#[cfg(test)]` items of `code` stand (comments and strings already blanked: [`code_only`]), in order: each
/// from the attribute to the end of the item's first body (`{…}`) or its `;`, whichever comes first.
pub(crate) fn test_items(code: &str) -> Vec<Range<usize>> {
    const ATTR: &str = "#[cfg(test)]";
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find(ATTR).map(|k| k + from) {
        let mut j = at + ATTR.len();
        while j < b.len() && !matches!(b[j], b'{' | b';') {
            j += 1;
        }
        let end = if b.get(j) == Some(&b'{') {
            matching(b, j).unwrap_or(b.len())
        } else {
            (j + 1).min(b.len())
        };
        out.push(at..end);
        from = end;
    }
    out
}

/// `code` (comments and strings already blanked: [`code_only`]) with its `#[cfg(test)]` items ([`test_items`]) blanked
/// too, its lines kept.
pub(crate) fn without_test_items(code: &str) -> String {
    let mut out = code.as_bytes().to_vec();
    for item in test_items(code) {
        for c in &mut out[item] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    }
    // the blanked runs begin and end at ASCII bytes, so the text stays UTF-8
    String::from_utf8(out).unwrap_or_else(|_| code.to_owned())
}

/// Blanks every `#[cfg(test)]`-gated `mod … { … }` (brace-matched on code-only text).
pub(crate) fn without_test_modules(code: &str) -> String {
    let mut out: Vec<u8> = code.as_bytes().to_vec();
    let mut from = 0;
    while let Some(at) = code[from..].find("#[cfg(test)]").map(|i| i + from) {
        let after = &code[at..];
        let Some(open_rel) = after.find('{') else { break };
        let head = &after[..open_rel];
        if !head.contains("mod ") || head.contains(';') {
            from = at + 1;
            continue;
        }
        let mut depth = 0usize;
        let mut end = code.len();
        for (i, b) in code.as_bytes().iter().enumerate().skip(at + open_rel) {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        for b in &mut out[at..end] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
        from = end;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        Class, blank, blank_marked, classify, classify_at, classify_ts, code_only, included_by, joined, test_items,
        without_comments,
    };

    #[test]
    fn classes() {
        let s = "let a = '\"'; // c \"x\"\nlet b = \"// no\"; /* c /* n */ c */ x";
        let c = classify(s);
        let at = |needle: &str| s.find(needle).map(|i| c[i]);
        assert_eq!(at("let a"), Some(Class::Code));
        assert_eq!(at("// c"), Some(Class::Comment));
        assert_eq!(at("// no"), Some(Class::Str));
        assert_eq!(at("/* c"), Some(Class::Comment));
        assert_eq!(at("/* n"), Some(Class::Comment));
        assert_eq!(
            at(" c */"),
            Some(Class::Comment),
            "still inside after the nested comment's end"
        );
        assert_eq!(at(" x"), Some(Class::Code), "code again after the outer comment's end");
        assert_eq!(c[s.len() - 1], Class::Code);
        let r = "let r = r#\"a \" // b\"#; fn f<'a>(x: &'a u8) {}";
        let rc = classify(r);
        assert_eq!(rc[r.find("// b").unwrap_or(0)], Class::Str);
        assert_eq!(rc[r.find("fn f").unwrap_or(0)], Class::Code);
    }

    #[test]
    fn typescript_classes() {
        let s = "const a = \"// no\"; // 'c'\nconst b = `t ${f({ x: '}' /* c2 */, y: `u ${1} v` })} /* t2 */ \\` w`; /* c3\n */ z";
        let c = classify_ts(s);
        let at = |needle: &str| s.find(needle).map(|i| c[i]);
        for (needle, class) in [
            ("const a", Class::Code),
            ("// no", Class::Str),
            ("// 'c'", Class::Comment),
            ("const b", Class::Code),
            ("`t ", Class::Str),
            ("f({", Class::Code),
            ("}' /*", Class::Str),
            ("/* c2", Class::Comment),
            ("y: ", Class::Code),
            ("u $", Class::Str),
            ("1}", Class::Code),
            ("} v", Class::Str),
            (")} /*", Class::Code),
            ("/* t2", Class::Str),
            ("w`", Class::Str),
            ("/* c3", Class::Comment),
        ] {
            assert_eq!(at(needle), Some(class), "{needle:?}");
        }
        assert_eq!(c[s.len() - 1], Class::Code);
        // a quote that is none, in an element's text, ends with its line; what never closes ends with the source
        let jsx = "<p>don't</p>\n// c";
        assert_eq!(classify_ts(jsx)[jsx.len() - 1], Class::Comment);
        for open in ["`a", "`a ${b", "\"a\\", "/* a", "`\\", "`a $"] {
            assert_eq!(classify_ts(open).len(), open.len(), "{open:?}");
        }
        assert_eq!(classify_at("a.rs", "'a // b")[3], Class::Comment, "a lifetime in Rust");
        assert_eq!(classify_at("a.tsx", "'a // b")[3], Class::Str, "a string in TypeScript");
    }

    #[test]
    fn test_items_are_found_whole() {
        let s = "fn a() {}\n#[cfg(test)]\nmod tests { fn b() { {} } }\n#[cfg(test)]\nuse c;\nfn d() {}";
        let items: Vec<&str> = test_items(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(
            items,
            ["#[cfg(test)]\nmod tests { fn b() { {} } }", "#[cfg(test)]\nuse c;"]
        );
    }

    #[test]
    fn blanking_keeps_lines_offsets_and_the_sources_own_characters() {
        let sp = |n: usize| " ".repeat(n);
        assert_eq!(without_comments("a // b\nc"), format!("a {}\nc", sp(4)));
        assert_eq!(code_only("a(\"b\"); // c\nd"), format!("a({}); {}\nd", sp(3), sp(4)));
        // a block comment's and a string's newlines stay; what is kept is kept byte for byte (`é` is two bytes, `—`
        // three: each blanked byte is one space)
        let s = "x = \"é\n—\"; /* é\n */ y";
        assert_eq!(without_comments(s), format!("x = \"é\n—\"; {}\n{} y", sp(5), sp(3)));
        assert_eq!(
            code_only(s),
            format!("x = {}\n{}; {}\n{} y", sp(3), sp(4), sp(5), sp(3))
        );
        assert_eq!(
            without_comments(s).len(),
            s.len(),
            "an offset in one is the same offset in the other"
        );
        assert_eq!(code_only(s).len(), s.len());
        assert_eq!(
            blank(s, |k| k == Class::Str),
            format!("{}\"é\n—\"{}\n{}", sp(4), sp(7), sp(5)).into_bytes()
        );
        // another lexer's marks: one a byte
        assert_eq!(
            blank_marked("ab\ncd", &[true, false, true, true, false], |m| !m),
            b" b\n d"
        );
    }

    #[test]
    fn a_crates_includes_are_found_where_they_point() {
        let src = r##"
//! include_str!("../notes/in-a-comment.md") is not code
const MAP: &str = include_str!("../../../../data/keymaps/keymap.ini");
const PINS: &str = include_str!( "../tests/golden/pins.tsv" );
static RAW: &[u8] = include_bytes!(r#"../assets/x.bin"#);
const GEN: &str = include!(concat!(env!("OUT_DIR"), "/gen.rs"));
const DIR: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/y.bin"));
let s = "include_str!(\"../not/this\")";
my_include_str!("../nor/this");
#[path = "../../shared/mod.rs"]
mod shared;
#[path = "inner.rs"]
mod inner;
"##;
        let got = included_by("src/ui/ui-core/src/keymap.rs", "src/ui/ui-core", src);
        assert_eq!(
            got,
            [
                "data/keymaps/keymap.ini",
                "src/ui/ui-core/tests/golden/pins.tsv",
                "src/ui/ui-core/assets/x.bin",
                "data/y.bin",
                "src/ui/shared/mod.rs",
                "src/ui/ui-core/src/inner.rs",
            ]
        );
        assert_eq!(joined("a/b", "../../../c"), None, "out of the root");
    }
}
