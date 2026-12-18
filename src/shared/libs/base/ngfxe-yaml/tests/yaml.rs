// SPDX-License-Identifier: MPL-2.0

//! The subset read and written: what it reads, what it refuses, a paragraph's block, and the canonical form of both
//! writers ([`emit`], and [`emit_with`] by width).

use ngfxe_yaml::{Strings, Value, WRAP, emit, emit_with, parse};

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
        assert!(l.starts_with("    w") && l.chars().count() <= WRAP, "{l:?}");
        // greedy: the next line's first word would not have fitted
        if let Some(next) = lines.get(i + 1) {
            let first = next.trim_start().split(' ').next().unwrap_or_default();
            assert!(l.chars().count() + 1 + first.len() > WRAP, "{l:?} then {first}");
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

/// By width: a string a paragraph where its quoted line would pass 120 columns, whichever its variant, so a document
/// read and written again is the one form; a sequence's strings and what cannot be folded stay quoted.
#[test]
fn by_width_a_long_string_is_a_paragraph_and_a_short_one_quoted() {
    let long = "word ".repeat(30).trim_end().to_owned();
    let doc = Value::Map(vec![
        ("short".to_owned(), Value::Text("a few words".to_owned())),
        ("long".to_owned(), Value::Str(long.clone())),
        (
            "list".to_owned(),
            Value::Seq(vec![Value::Str(long.clone()), Value::Str("x".to_owned())]),
        ),
        ("url".to_owned(), Value::Str(format!("https://{}", "x".repeat(130)))),
        (
            "items".to_owned(),
            Value::Seq(vec![Value::Map(vec![
                ("first".to_owned(), Value::Str(long.clone())),
                ("next".to_owned(), Value::Str("y".to_owned())),
            ])]),
        ),
    ]);
    let out = emit_with(&doc, Strings::ByWidth);
    assert!(
        out.starts_with("short: \"a few words\"\nlong: >-\n  word word"),
        "{out}"
    );
    assert!(out.contains(&format!("\nlist:\n  - \"{long}\"\n  - \"x\"\n")), "{out}");
    assert!(out.contains("\nurl: \"https://xxx"), "{out}");
    assert!(out.contains("\nitems:\n  - first: >-\n      word word"), "{out}");
    assert!(out.contains("\n    next: \"y\"\n"), "{out}");
    // read back, the strings are the same and the text is the same
    let back = parse(&out).expect("parses");
    assert_eq!(back.get("long").and_then(Value::as_str), Some(long.as_str()));
    assert_eq!(emit_with(&back, Strings::ByWidth), out);
    // a line of exactly 120 columns stays quoted, one of 121 folds
    for (n, folded) in [(120, false), (121, true)] {
        // `k: ""` takes 5 columns; two words, which fold
        let words = format!("{} y", "x".repeat(n - 5 - 2));
        let v = Value::Map(vec![("k".to_owned(), Value::Str(words))]);
        let out = emit_with(&v, Strings::ByWidth);
        assert_eq!(out.starts_with("k: >-"), folded, "{n}: {out}");
    }
    // as given, the same document keeps its variants
    assert!(emit(&doc).starts_with("short: >-\n  a few words\nlong: \""));
}
