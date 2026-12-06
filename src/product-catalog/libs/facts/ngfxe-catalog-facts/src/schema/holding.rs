// SPDX-License-Identifier: MPL-2.0

//! A document held to its schema, value by value (`check`'s walk): a mapping's keys, a value's type,
//! a fact's evidence and value, and a paragraph's text with its findings.

use super::*;

fn check_fact(v: &Value, at: &str, errs: &mut Vec<String>) {
    check_map(v, FACT, at, errs);
    let evidence = v.text("evidence");
    if !evidence.is_empty() && !is_evidence(evidence) {
        errs.push(format!(
            "{at}.evidence: `{evidence}` is not an evidence tag or a list of distinct tags ({})",
            TAGS.join(", ")
        ));
    }
    let unknown = evidence == "[U]";
    match v.get("value") {
        Some(Value::Null) if !unknown => errs.push(format!("{at}: a null value is an unknown: evidence `[U]`")),
        Some(Value::Str(s) | Value::Text(s)) if unknown => errs.push(format!(
            "{at}: an unknown (`[U]`) has a null value; what is unknown goes in `note` (found `{s}`)"
        )),
        Some(Value::Str(s) | Value::Text(s)) if s.trim().is_empty() => errs.push(format!("{at}.value: empty")),
        _ => {}
    }
}

/// The findings of a paragraph's text (its unwrapped text): at most `max` characters, plain text with no line break, no
/// tab, no space at an end or two together, no Markdown, no address (its sources name those), and no word too long for
/// a line of its block.
pub(crate) fn paragraph_findings(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let n = text.chars().count();
    if n > max {
        out.push(format!("{n} characters: a paragraph here holds at most {max}"));
    }
    if text.contains(['\n', '\r', '\t']) {
        out.push("a line break or a tab: a paragraph is one, its block wraps it".to_owned());
    }
    if text.starts_with(' ') || text.ends_with(' ') || text.contains("  ") {
        out.push("a space at an end, or two together".to_owned());
    }
    if let Some(c) = text.chars().find(|c| MARKUP.contains(c)) {
        out.push(format!("`{c}`: plain text, no Markdown or markup"));
    }
    if text.contains("http://") || text.contains("https://") || text.contains("](") {
        out.push("an address: a paragraph's sources name it (`source`, `sources.web`)".to_owned());
    }
    if let Some(w) = text.split(' ').find(|w| w.chars().count() > WORD_MAX) {
        out.push(format!(
            "a word of {} characters: no line of the block could hold it (at most {WORD_MAX})",
            w.chars().count()
        ));
    }
    out
}

/// A paragraph fact: a fact whose value, where known, is a paragraph of at most `max` characters.
fn check_paragraph(v: &Value, at: &str, max: usize, errs: &mut Vec<String>) {
    check_fact(v, at, errs);
    if let Some(text) = v.get("value").and_then(Value::as_str) {
        for finding in paragraph_findings(text, max) {
            errs.push(format!("{at}.value: {finding}"));
        }
    }
}

fn check_scalar(v: &Value, field: &Field, at: &str, errs: &mut Vec<String>) {
    let ok = match (field.ty, v) {
        (Ty::Str, Value::Str(s) | Value::Text(s)) => {
            if s.trim().is_empty() || s.trim() != s {
                errs.push(format!("{at}: empty, or with outer spaces"));
            }
            true
        }
        (Ty::Int, Value::Int(_)) => true,
        (Ty::Enum(set), Value::Str(s) | Value::Text(s)) => {
            if !set.contains(&s.as_str()) {
                errs.push(format!("{at}: `{s}` is not one of {}", set.join(", ")));
            }
            true
        }
        (Ty::Strs, Value::Seq(items)) => {
            for (i, it) in items.iter().enumerate() {
                if it.as_str().is_none_or(|s| s.trim().is_empty()) {
                    errs.push(format!("{at}[{i}]: not a string"));
                }
            }
            true
        }
        (Ty::Enums(set), Value::Seq(items)) => {
            for (i, it) in items.iter().enumerate() {
                match it.as_str() {
                    Some(s) if set.contains(&s) => {}
                    _ => errs.push(format!("{at}[{i}]: not one of {}", set.join(", "))),
                }
            }
            true
        }
        (Ty::Facts, Value::Map(_)) => {
            check_fact(v, at, errs);
            true
        }
        (Ty::Paragraph, Value::Map(_)) => {
            check_paragraph(v, at, PARAGRAPH_MAX, errs);
            true
        }
        (Ty::Facts | Ty::Paragraph, Value::Seq(items)) => {
            if items.len() < 2 {
                errs.push(format!("{at}: a list of facts has two or more (one fact is a mapping)"));
            }
            for (i, it) in items.iter().enumerate() {
                if matches!(field.ty, Ty::Paragraph) {
                    check_paragraph(it, &format!("{at}[{i}]"), PARAGRAPH_MAX, errs);
                } else {
                    check_fact(it, &format!("{at}[{i}]"), errs);
                }
            }
            true
        }
        (Ty::Notable, Value::Seq(items)) => {
            for (i, it) in items.iter().enumerate() {
                let here = format!("{at}[{i}]");
                check_paragraph(it, &here, NOTABLE_MAX, errs);
                if it.get("value").and_then(Value::as_str).is_none() {
                    errs.push(format!(
                        "{here}: a notable fact is known (no `[U]`: a list with none is empty)"
                    ));
                }
            }
            true
        }
        (Ty::Map(fields), Value::Map(_)) => {
            check_map(v, fields, at, errs);
            true
        }
        (Ty::Maps(fields), Value::Seq(items)) => {
            for (i, it) in items.iter().enumerate() {
                check_map(it, fields, &format!("{at}[{i}]"), errs);
            }
            true
        }
        _ => false,
    };
    if !ok {
        errs.push(format!("{at}: not {}", describe(field.ty)));
    }
}

pub(super) fn check_map(v: &Value, fields: &[Field], at: &str, errs: &mut Vec<String>) {
    let Value::Map(entries) = v else {
        errs.push(format!("{at}: not a mapping"));
        return;
    };
    for (k, _) in entries {
        if !fields.iter().any(|x| x.key == k) {
            errs.push(format!(
                "{at}: unknown key `{k}` (its keys: {})",
                fields.iter().map(|x| x.key).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let inherits = v.get("same_as").is_some();
    for field in fields {
        let here = if at.is_empty() {
            field.key.to_owned()
        } else {
            format!("{at}.{}", field.key)
        };
        match (v.get(field.key), field.req) {
            (None, Req::May) | (Some(Value::Null), Req::Null | Req::May) => {}
            (None, Req::Own) if inherits => {}
            (None, Req::Own) => errs.push(format!("{here}: missing (or the section names a `same_as`)")),
            (None, _) => errs.push(format!("{here}: missing")),
            (Some(Value::Null), Req::Must | Req::Own) => errs.push(format!("{here}: null (the key is required)")),
            (Some(x), _) => check_scalar(x, field, &here, errs),
        }
    }
}
