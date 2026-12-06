// SPDX-License-Identifier: MPL-2.0

//! A crate says what it is once: its manifest's `description` — the map's "Purpose" cell — is the first sentence of its
//! header, the `//!` comment at the top of its `src/lib.rs` (a program's `src/main.rs`). The map, the manifest and the
//! crate's own header then cannot drift apart: the sentence is written where the code is read and reviewed, and `gen
//! crates` fails while the two differ.
//!
//! **The rule.** The header's first paragraph, its Markdown taken off ([`plain`]), begins with the description; the
//! sentence then ends with a full stop, or first cites where the crate comes from in one parenthesis, which a
//! manifest has no use for:
//!
//! ```text
//! description = "The radio boundary: AirL2; below it the GMSK burst modem and the level model"
//! //! The radio boundary: [`AirL2`]; below it the GMSK burst modem and the level model (a source's §9.2 S7).
//! //! What follows is the header's own.
//! ```
//!
//! **Markdown taken off**: a code span is its text (`` `AirL2` `` is `AirL2`), strong emphasis its text, a link its
//! text (``[`AirL2`]``, ``[`AirBurst`](burst::AirBurst)``), an escaped character the character; a line break is a
//! space. The description is plain text and is compared as written; it has no full stop of its own.
//!
//! **A crate has a README.** Its folder holds a [`README`] beside its manifest, in the tree as git lists it (tracked,
//! or new and not ignored) and on disk: what the crate is for, its parts and its tests, for a reader who has not opened
//! the code. `gen crates` fails while one is missing; what the README says is not compared with anything.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};

use crate::util::report::Report;
use crate::util::workspace::{Member, Workspace, relative};

/// The first paragraph of a source's header: its leading `//!` lines up to the first empty one, joined by spaces.
/// `None`: the source begins with something else (blank lines, `//` comments and inner attributes apart).
fn header(src: &str) -> Option<String> {
    let mut lines = src
        .lines()
        .map(str::trim)
        .skip_while(|l| l.is_empty() || (l.starts_with("//") && !l.starts_with("//!")) || l.starts_with("#!["));
    let mut paragraph: Vec<&str> = Vec::new();
    for line in lines.by_ref() {
        let Some(text) = line.strip_prefix("//!").map(str::trim) else {
            break;
        };
        if text.is_empty() {
            if paragraph.is_empty() {
                continue;
            }
            break;
        }
        paragraph.push(text);
    }
    (!paragraph.is_empty()).then(|| paragraph.join(" "))
}

/// Where the delimiter that closes the one opened before `from` is: `open` and `close` nest, a code span hides both.
fn closing(text: &[char], from: usize, open: char, close: char) -> Option<usize> {
    let (mut depth, mut i) = (1_usize, from);
    while i < text.len() {
        match text[i] {
            '\\' => i += 1,
            '`' => {
                let run = text[i..].iter().take_while(|c| **c == '`').count();
                i = code_span(text, i, run).map_or(i + run - 1, |(_, end)| end - 1);
            }
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            c if c == open => depth += 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The code span that opens at `at` with `run` backticks: its text's range and where the span ends. `None`: nothing
/// closes it, and the backticks are text.
fn code_span(text: &[char], at: usize, run: usize) -> Option<(std::ops::Range<usize>, usize)> {
    let mut i = at + run;
    while i < text.len() {
        if text[i] == '`' {
            let n = text[i..].iter().take_while(|c| **c == '`').count();
            if n == run {
                return Some((at + run..i, i + n));
            }
            i += n;
        } else {
            i += 1;
        }
    }
    None
}

/// A header's Markdown as plain text.
fn plain(markdown: &str) -> String {
    let text: Vec<char> = markdown.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            '`' => {
                let run = text[i..].iter().take_while(|c| **c == '`').count();
                if let Some((inside, end)) = code_span(&text, i, run) {
                    let span: String = text[inside].iter().collect();
                    // a span fenced by several backticks is padded by a space on each side
                    let span = match (run > 1, span.strip_prefix(' ').and_then(|s| s.strip_suffix(' '))) {
                        (true, Some(inner)) if !inner.trim().is_empty() => inner.to_owned(),
                        _ => span,
                    };
                    out.push_str(&span);
                    i = end;
                } else {
                    out.extend(std::iter::repeat_n('`', run));
                    i += run;
                }
            }
            '*' if text.get(i + 1) == Some(&'*') => i += 2,
            '\\' if text.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                out.push(text[i + 1]);
                i += 2;
            }
            '[' => match closing(&text, i + 1, '[', ']') {
                Some(end) => {
                    let label: String = text[i + 1..end].iter().collect();
                    out.push_str(&plain(&label));
                    // its target, inline or by reference, is no text
                    i = match text.get(end + 1) {
                        Some('(') => closing(&text, end + 2, '(', ')').map_or(end + 1, |c| c + 1),
                        Some('[') => closing(&text, end + 2, '[', ']').map_or(end + 1, |c| c + 1),
                        _ => end + 1,
                    };
                }
                None => {
                    out.push('[');
                    i += 1;
                }
            },
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Whether `header` — a header's first paragraph as plain text — begins with the sentence `description`: the words,
/// then at most one parenthesis, then a full stop that ends the paragraph or is followed by a space.
fn begins_with(header: &str, description: &str) -> bool {
    let Some(rest) = header.strip_prefix(description) else {
        return false;
    };
    let rest = rest
        .strip_prefix(" (")
        .and_then(|cited| {
            let cited: Vec<char> = cited.chars().collect();
            let end = closing(&cited, 0, '(', ')')?;
            Some(cited[end + 1..].iter().collect::<String>())
        })
        .unwrap_or_else(|| rest.to_owned());
    rest.strip_prefix('.')
        .is_some_and(|after| after.is_empty() || after.starts_with(' '))
}

/// A text's beginning, for a finding: at most `max` characters, cut at a character.
fn start(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        format!("{}...", text.chars().take(max).collect::<String>())
    }
}

/// What is wrong between a crate's description and its header source, if anything: the finding's text behind the
/// crate's name.
fn finding(description: &str, src: &str, source: &str) -> Option<String> {
    if description.is_empty() {
        return Some(String::from("its manifest has no `description`"));
    }
    if description.ends_with('.') {
        return Some(format!(
            "its `description` ends with a full stop (it is a sentence's words; the header closes it): \"{description}\""
        ));
    }
    let Some(header) = header(src) else {
        return Some(format!(
            "{source} has no `//!` header: its first sentence is the crate's `description`"
        ));
    };
    let header = plain(&header);
    if begins_with(&header, description) {
        return None;
    }
    Some(format!(
        "its `description` is not the first sentence of its header ({source}): the manifest says \"{description}\", \
         the header begins \"{}\" (write one sentence in both; the header's ends with `.` or with ` (its \
         citations).`)",
        start(&header, description.chars().count() + 40)
    ))
}

/// The source whose header says what a crate is: its library's root, else its program's (the one named as the
/// package, else the first). As cargo spells it (absolute).
fn header_source(m: &Member) -> Option<&str> {
    let is = |kinds: &[String], what: &[&str]| kinds.iter().any(|k| what.contains(&k.as_str()));
    let programs = || m.targets.iter().filter(|t| is(&t.kinds, &["bin"]));
    m.targets
        .iter()
        .find(|t| is(&t.kinds, &crate::util::workspace::LIBRARY_KINDS))
        .or_else(|| programs().find(|t| t.name == m.name))
        .or_else(|| programs().next())
        .map(|t| t.src_path.as_str())
}

/// The file every crate's folder holds beside its manifest.
const README: &str = "README.md";

/// The README a crate in `dir` (`/`-separated from the root; empty: the root) lacks: its path, `None` when `paths`
/// list it and it is on disk (`on_disk`: git lists a deleted tracked file until the deletion is committed).
fn missing_readme(dir: &str, paths: &BTreeSet<&str>, on_disk: impl Fn(&str) -> bool) -> Option<String> {
    let want = if dir.is_empty() {
        README.to_owned()
    } else {
        format!("{}/{README}", dir.trim_end_matches('/'))
    };
    (!(paths.contains(want.as_str()) && on_disk(&want))).then_some(want)
}

/// Holds every crate to its README and its description to its header's first sentence: a finding per
/// crate without a README in the tree (`paths`, as git lists it, and on disk), and one per crate whose description
/// differs.
pub(crate) fn check(root: &Path, ws: &Workspace, paths: &[String], r: &mut Report) -> Result<()> {
    let tree: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    for m in &ws.members {
        if let Some(want) = missing_readme(&m.dir, &tree, |p| root.join(p).is_file()) {
            r.fail(format!(
                "`{}`: it has no {want} (every crate has a README: what it is for, its parts, its tests)",
                m.name
            ));
        }
        let Some(path) = header_source(m) else {
            r.fail(format!(
                "`{}`: it has no library and no program to say what it is",
                m.name
            ));
            continue;
        };
        let source = relative(&root.to_string_lossy(), path);
        let src = std::fs::read_to_string(path).with_context(|| format!("cannot read {source}"))?;
        if let Some(what) = finding(&m.description, &src, &source) {
            r.fail(format!("`{}`: {what}", m.name));
        }
    }
    Ok(())
}

/// `gen crates --self-test`: the rule on planted crates — each that agrees passes, each planted mismatch is refused.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("gen crates --self-test");
    let d = "The radio boundary: AirL2; below it the burst modem (GMSK) and the level model";
    // (the description, the source, whether they agree, what the case is)
    let cases: &[(&str, &str, bool, &str)] = &[
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model.\n",
            true,
            "the words and a full stop",
        ),
        (
            d,
            "// SPDX-License-Identifier: MPL-2.0\n\n#![no_std]\n//! The radio boundary: [`AirL2`]; below it the **burst \
             modem** (GMSK)\n//! and the [level model](level::Model) (a source's §9.2 S7, `src:S7`). The rest \
             is the header's.\n//!\n//! Another paragraph.\n\npub mod a;\n",
            true,
            "Markdown, a line break, a parenthesis of citations, a sentence behind it",
        ),
        (
            "#[derive(Visit)] with a classification on every field",
            "//! `#[derive(Visit)]` with a classification on every field (its source).\n",
            true,
            "a code span holds brackets",
        ),
        (
            "The tags [S] and [U], and `*`",
            "//! The tags \\[S\\] and \\[U\\], and `` `*` ``.\n",
            true,
            "escaped brackets, a span fenced twice",
        ),
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and a level model.\n",
            false,
            "a word differs",
        ),
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model — and more.\n",
            false,
            "the header's sentence goes on",
        ),
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model (a source's §9.2)\n",
            false,
            "no full stop behind the citations",
        ),
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model (a) (b).\n",
            false,
            "two parentheses",
        ),
        (
            d,
            "//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model.Next\n",
            false,
            "a full stop inside a word",
        ),
        (
            d,
            "//! `ngfxe-um`: the radio boundary: AirL2; below it the burst modem (GMSK) and the level model.\n",
            false,
            "the header begins with something else",
        ),
        (
            d,
            "//! Notes first.\n//!\n//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model.\n",
            false,
            "the sentence is in the second paragraph",
        ),
        (
            d,
            "/// The radio boundary: AirL2; below it the burst modem (GMSK) and the level model.\nmod a;\n",
            false,
            "no `//!` header",
        ),
        (
            d,
            "pub mod a;\n//! The radio boundary: AirL2; below it the burst modem (GMSK) and the level model.\n",
            false,
            "the header is not at the top",
        ),
        ("", "//! The radio boundary.\n", false, "no description"),
        (
            "The radio boundary.",
            "//! The radio boundary.\n",
            false,
            "a description with a full stop",
        ),
        (
            "The radio boundary",
            "//! The radio boundary\n",
            false,
            "a header with no full stop",
        ),
    ];
    for (description, src, agree, what) in cases {
        match (*agree, finding(description, src, "src/lib.rs")) {
            (true, Some(f)) => r.fail(format!("{what}: refused — {f}")),
            (false, None) => r.fail(format!("{what}: a planted mismatch passed")),
            _ => {}
        }
    }
    // the README beside the manifest, in the tree as git lists it (`tree`) and on disk (not `gone`): (the crate's
    // folder, the README it lacks, what the case is)
    let tree: BTreeSet<&str> = [
        "src/a/ngfxe-a/Cargo.toml",
        "src/a/ngfxe-a/README.md",
        "src/a/ngfxe-b/Cargo.toml",
        "src/a/ngfxe-b/docs/README.md",
        "src/a/ngfxe-c/Cargo.toml",
        "src/a/ngfxe-c/readme.md",
        "src/a/ngfxe-d/Cargo.toml",
        "src/a/ngfxe-d/README.md",
        "src/a/README.md",
        "tests/Cargo.toml",
        "Cargo.toml",
        "README.md",
    ]
    .into();
    let gone: BTreeSet<&str> = ["src/a/ngfxe-d/README.md"].into();
    let readmes: &[(&str, Option<&str>, &str)] = &[
        ("src/a/ngfxe-a", None, "a README beside the manifest"),
        (
            "src/a/ngfxe-b",
            Some("src/a/ngfxe-b/README.md"),
            "a README only in a folder below",
        ),
        (
            "src/a/ngfxe-c",
            Some("src/a/ngfxe-c/README.md"),
            "a README spelt otherwise",
        ),
        (
            "src/a/ngfxe-d",
            Some("src/a/ngfxe-d/README.md"),
            "a README git lists that is deleted from the work tree",
        ),
        ("tests", Some("tests/README.md"), "none at all"),
        ("", None, "a crate at the root, the root's README"),
    ];
    for (dir, lacks, what) in readmes {
        let got = missing_readme(dir, &tree, |p| !gone.contains(p));
        if got.as_deref() != *lacks {
            r.fail(format!("a README: {what}: {got:?}, not {lacks:?}"));
        }
    }
    r.note(format!(
        "{} planted crates, {} planted READMEs",
        cases.len(),
        readmes.len()
    ));
    r
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{begins_with, finding, header, missing_readme, plain, self_test};

    #[test]
    fn the_planted_crates_are_judged() {
        let r = self_test();
        assert_eq!(r.failures, [] as [&str; 0]);
    }

    /// A crate's README is the file beside its manifest, by that name, listed by git and on disk: one in a folder
    /// below, spelt otherwise, or deleted from the work tree is not it; the finding names the path it lacks.
    #[test]
    fn a_crate_s_readme_is_beside_its_manifest() {
        let tree: BTreeSet<&str> = ["x/a/README.md", "x/b/docs/README.md", "x/c/Readme.md", "README.md"].into();
        let here = |_: &str| true;
        assert_eq!(missing_readme("x/a", &tree, here), None);
        assert_eq!(missing_readme("x/a/", &tree, here), None);
        assert_eq!(missing_readme("x/b", &tree, here).as_deref(), Some("x/b/README.md"));
        assert_eq!(missing_readme("x/c", &tree, here).as_deref(), Some("x/c/README.md"));
        assert_eq!(missing_readme("", &tree, here), None);
        assert_eq!(missing_readme("", &BTreeSet::new(), here).as_deref(), Some("README.md"));
        assert_eq!(
            missing_readme("x/a", &tree, |p| p != "x/a/README.md").as_deref(),
            Some("x/a/README.md")
        );
    }

    #[test]
    fn a_header_is_its_first_paragraph() {
        assert_eq!(
            header("// SPDX\n\n//! One\n//! two.\n//!\n//! Three.\n").as_deref(),
            Some("One two.")
        );
        assert_eq!(header("//!\n//! Late.\n").as_deref(), Some("Late."));
        assert_eq!(
            header("#![allow(x)]\n//!   Padded.  \nfn a() {}\n").as_deref(),
            Some("Padded.")
        );
        assert_eq!(header("fn a() {}\n//! Not a header.\n"), None);
        assert_eq!(header("/// An item's.\nfn a() {}\n"), None);
        assert_eq!(header(""), None);
    }

    #[test]
    fn markdown_is_taken_off() {
        for (markdown, text) in [
            (
                "The [`AirL2`]; [`AirBurst`](burst::AirBurst) and [the level][lvl].",
                "The AirL2; AirBurst and the level.",
            ),
            ("**Strong** `code **kept**` and `a[0]`", "Strong code **kept** and a[0]"),
            (
                "a \\[S\\] tag, a lone ` tick, a lone [ bracket",
                "a [S] tag, a lone ` tick, a lone [ bracket",
            ),
            ("`` `ticks` `` and ``plain``", "`ticks` and plain"),
            ("[`f(a)`](mod::f) (see [x](y(z)))", "f(a) (see x)"),
            ("§6.4–§6.5 — MCU↔DSP", "§6.4–§6.5 — MCU↔DSP"),
        ] {
            assert_eq!(plain(markdown), text, "{markdown}");
        }
    }

    #[test]
    fn a_sentence_ends_with_a_full_stop_or_cites_first() {
        assert!(begins_with("A b.", "A b"));
        assert!(begins_with("A b. More.", "A b"));
        assert!(begins_with("A b (c (d), e). More.", "A b"));
        assert!(begins_with("A b (c).", "A b (c)"));
        assert!(!begins_with("A b", "A b"));
        assert!(!begins_with("A b, more.", "A b"));
        assert!(!begins_with("A b (c", "A b"));
        assert!(!begins_with("A b (c) more.", "A b"));
        assert!(!begins_with("A b.More", "A b"));
        assert!(!begins_with("a b.", "A b"));
    }

    #[test]
    fn a_finding_says_both_texts() {
        let f = finding(
            "A crate of things",
            "//! `x`: a crate of other things, and a long tail of words.\n",
            "x/src/lib.rs",
        )
        .expect("they differ");
        assert_eq!(
            f,
            "its `description` is not the first sentence of its header (x/src/lib.rs): the manifest says \"A crate of \
             things\", the header begins \"x: a crate of other things, and a long tail of words.\" (write one \
             sentence in both; the header's ends with `.` or with ` (its citations).`)"
        );
        let long = finding("A", &format!("//! B{}.\n", "c".repeat(80)), "s").expect("they differ");
        assert!(long.contains(&format!("begins \"B{}...\"", "c".repeat(40))), "{long}");
    }
}
