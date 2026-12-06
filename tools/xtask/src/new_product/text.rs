// SPDX-License-Identifier: MPL-2.0

//! The Rust text the tool writes: string literals and their lists, comment lines wrapped
//! to the repository's width (`doc`, `wrap`), and a field whose value is a call of a string
//! (`call_field`, `call_field_2`), its literal broken as rustfmt leaves it (`wrapped_lit`).

use super::*;

/// A Rust string literal.
pub(super) fn lit(s: &str) -> String {
    format!("{s:?}")
}

/// Rust's list of string literals.
pub(super) fn str_list(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| lit(s)).collect();
    format!("&[{}]", items.join(", "))
}

/// `text` as comment lines behind `prefix` (`//!`, `///`), wrapped at word boundaries to [`WIDTH`] columns.
pub(crate) fn doc(prefix: &str, text: &str) -> String {
    wrap(prefix, prefix, text)
}

/// `text` wrapped to [`WIDTH`] columns, its first line behind `first`, the others behind `rest`.
fn wrap(first: &str, rest: &str, text: &str) -> String {
    let mut out = String::new();
    let mut line = String::from(first);
    let mut lead = first.len();
    for w in text.split_whitespace() {
        if line.len() > lead && line.chars().count() + 1 + w.chars().count() > WIDTH {
            out.push_str(&line);
            out.push('\n');
            line = String::from(rest);
            lead = rest.len();
        }
        line.push(' ');
        line.push_str(w);
    }
    out.push_str(&line);
    out.push('\n');
    out
}

/// A string literal that starts at column `col`, broken with `\` continuations at word boundaries so that no line
/// passes [`WIDTH`] (the continuation lines one column past the opening quote, as rustfmt leaves them); `tail` is the
/// count of characters that follow its closing quote on its last line.
fn wrapped_lit(text: &str, col: usize, tail: usize) -> String {
    let one = lit(text);
    if col + one.chars().count() + tail <= WIDTH {
        return one;
    }
    let pad = " ".repeat(col + 1);
    let mut out = String::from("\"");
    let mut line_len = col + 1;
    let words: Vec<&str> = text.split(' ').collect();
    for (i, w) in words.iter().enumerate() {
        let quoted = lit(w);
        let piece = &quoted[1..quoted.len() - 1];
        let last = i + 1 == words.len();
        let need = piece.chars().count() + if last { 1 + tail } else { 2 };
        if line_len > col + 1 && line_len + need > WIDTH {
            out.push_str("\\\n");
            out.push_str(&pad);
            line_len = col + 1;
        }
        out.push_str(piece);
        line_len += piece.chars().count();
        if !last {
            out.push(' ');
            line_len += 1;
        }
    }
    out.push('"');
    out
}

/// A field whose value is a call of one string argument, at `indent`: on one line where it fits, else the argument
/// on lines of its own.
pub(super) fn call_field(indent: usize, field: &str, call: &str, text: &str) -> String {
    let pad = " ".repeat(indent);
    let one = format!("{pad}{field}: {call}({}),", lit(text));
    if one.chars().count() <= WIDTH {
        return format!("{one}\n");
    }
    format!(
        "{pad}{field}: {call}(\n{pad}    {},\n{pad}),\n",
        wrapped_lit(text, indent + 4, 1)
    )
}

/// A field whose value is a call of a value and a string argument (`Fact::c(value, "…")`), at `indent`.
pub(super) fn call_field_2(indent: usize, field: &str, call: &str, value: &str, text: &str) -> String {
    let pad = " ".repeat(indent);
    let one = format!("{pad}{field}: {call}({value}, {}),", lit(text));
    if one.chars().count() <= WIDTH {
        return format!("{one}\n");
    }
    format!(
        "{pad}{field}: {call}(\n{pad}    {value},\n{pad}    {},\n{pad}),\n",
        wrapped_lit(text, indent + 4, 1)
    )
}
