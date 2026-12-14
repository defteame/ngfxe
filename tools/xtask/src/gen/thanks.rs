// SPDX-License-Identifier: MPL-2.0

//! `gen thanks`: the README's acknowledgements, its tables under *Acknowledgements* (a group each: its heading's words,
//! the words between the heading and its table, and the sources, each its first column's words with their links),
//! written as the app's data ([`OUT`]), which *Credits and notices* lists under *Thanks*, or held to them (`--check`,
//! the fast tier's step): the README stays the one place to edit them.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::util::generated::{FileState, write_or_check};
use crate::util::report::Report;

/// The page the acknowledgements are read from.
const README: &str = "README.md";

/// The data written, beside the core's other generated data (the app reads it as `@ngfxe/core/thanks.json`).
pub(crate) const OUT: &str = "src/emulator/libs/app/ngfxe-core/src/generated/thanks.json";

/// A piece of a source's words: their text, and the address they link to where they are a link.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Piece {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    href: Option<String>,
}

/// A table of the acknowledgements: its heading, the words between the heading and the table (none where it has
/// none: "Read for facts or ideas; no code of theirs is in ngfxe."), and each source's words (its first column's).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Group {
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    note: Vec<Piece>,
    sources: Vec<Vec<Piece>>,
}

/// The file's shape.
#[derive(Serialize)]
struct Thanks {
    groups: Vec<Group>,
}

/// A table cell's words as pieces: each Markdown link (`[words](address)`, an address's own parentheses kept) its
/// words and address, the text between as it is, code marks dropped (a reader sees the words).
fn pieces(cell: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut text = String::new();
    let chars: Vec<char> = cell.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '['
            && let Some((words, href, next)) = link_at(&chars, i)
        {
            if !text.is_empty() {
                out.push(Piece {
                    text: std::mem::take(&mut text),
                    href: None,
                });
            }
            out.push(Piece {
                text: words.replace('`', ""),
                href: Some(href),
            });
            i = next;
            continue;
        }
        if c != '`' {
            text.push(c);
        }
        i += 1;
    }
    if !text.is_empty() {
        out.push(Piece { text, href: None });
    }
    out
}

/// The link starting at `chars[at]` (a `[`): its words, its address and the index after it; none where none starts
/// there.
fn link_at(chars: &[char], at: usize) -> Option<(String, String, usize)> {
    let close = (at + 1..chars.len()).find(|&j| chars.get(j) == Some(&']'))?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut depth = 0_u32;
    let mut end = None;
    for j in close + 2..chars.len() {
        match chars.get(j) {
            Some('(') => depth += 1,
            Some(')') if depth == 0 => {
                end = Some(j);
                break;
            }
            Some(')') => depth -= 1,
            _ => {}
        }
    }
    let end = end?;
    let words: String = chars.get(at + 1..close)?.iter().collect();
    let href: String = chars.get(close + 2..end)?.iter().collect();
    Some((words, href, end + 1))
}

/// Whether a table's line is the rule under its head (`|---|---|`, alignment marks and all).
fn is_rule(line: &str) -> bool {
    line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// The acknowledgements' groups: each `###` heading under `## Acknowledgements` with the words before its table (its
/// note, lines joined) and its table's sources (the rows after its head and the rule under it).
fn groups(readme: &str) -> Result<Vec<Group>> {
    let mut within = false;
    let mut out: Vec<Group> = Vec::new();
    // each group's note as the README has it, its lines joined
    let mut notes: Vec<String> = Vec::new();
    // whether the heading's table has had its head
    let mut headed = false;
    for line in readme.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            within = h.trim() == "Acknowledgements";
            continue;
        }
        if !within {
            continue;
        }
        if let Some(h) = line.strip_prefix("### ") {
            out.push(Group {
                title: h.trim().to_owned(),
                note: Vec::new(),
                sources: Vec::new(),
            });
            notes.push(String::new());
            headed = false;
            continue;
        }
        let Some(group) = out.last_mut() else {
            continue;
        };
        let Some(row) = line.strip_prefix('|') else {
            // the words between the heading and its table
            if let Some(note) = notes.last_mut()
                && !headed
                && !line.trim().is_empty()
            {
                if !note.is_empty() {
                    note.push(' ');
                }
                note.push_str(line.trim());
            }
            continue;
        };
        if is_rule(line) {
            continue;
        }
        // the table's head
        if !headed {
            headed = true;
            continue;
        }
        let first = row.split_once(" | ").map_or(row, |(cell, _)| cell).trim();
        if !first.is_empty() {
            group.sources.push(pieces(first));
        }
    }
    if out.is_empty() || out.iter().any(|g| g.sources.is_empty()) {
        bail!("{README}: under ## Acknowledgements, each ### heading has a table of sources");
    }
    for (group, note) in out.iter_mut().zip(&notes) {
        group.note = pieces(note);
    }
    Ok(out)
}

/// `cargo xtask gen thanks [--check]`: [`OUT`] written from the README's acknowledgements, or (`check`) held to them.
///
/// # Errors
/// The README cannot be read, has no acknowledgements' tables, or [`OUT`] cannot be written.
pub(crate) fn generate(root: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check { "gen thanks --check" } else { "gen thanks" });
    let readme = std::fs::read_to_string(root.join(README)).with_context(|| format!("cannot read {README}"))?;
    let groups = groups(&readme)?;
    let sources: usize = groups.iter().map(|g| g.sources.len()).sum();
    let fresh = format!("{}\n", serde_json::to_string_pretty(&Thanks { groups })?);
    match write_or_check(&root.join(OUT), &fresh, check)? {
        FileState::Current => r.note(format!("{OUT}: {sources} sources, up to date")),
        FileState::Stale | FileState::Missing => r.fail(format!(
            "{OUT}: not the README's acknowledgements (`cargo xtask gen thanks` writes it)"
        )),
        FileState::Written => r.note(format!("{OUT}: {sources} sources, written")),
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cells_words_keep_their_links_whole_their_addresses_parentheses_and_all() {
        let link = |text: &str, href: &str| Piece {
            text: text.into(),
            href: Some(href.into()),
        };
        let text = |text: &str| Piece {
            text: text.into(),
            href: None,
        };
        assert_eq!(pieces("[mGBA](https://mgba.io)"), [link("mGBA", "https://mgba.io")]);
        assert_eq!(
            pieces("[miniBAE](https://github.com/heyigor/miniBAE) (Beatnik)"),
            [
                link("miniBAE", "https://github.com/heyigor/miniBAE"),
                text(" (Beatnik)")
            ]
        );
        assert_eq!(
            pieces("[Citra](https://en.wikipedia.org/wiki/Citra_(emulator)), [ares](https://ares-emu.net)"),
            [
                link("Citra", "https://en.wikipedia.org/wiki/Citra_(emulator)"),
                text(", "),
                link("ares", "https://ares-emu.net")
            ]
        );
        assert_eq!(
            pieces("[distroless](https://example.com/d) `static-debian12`"),
            [link("distroless", "https://example.com/d"), text(" static-debian12")]
        );
        assert_eq!(pieces("DCT4Crypt (g3gg0, krisha)"), [text("DCT4Crypt (g3gg0, krisha)")]);
        // a bracket that starts no link is words
        assert_eq!(pieces("[R] a fact"), [text("[R] a fact")]);
    }

    #[test]
    fn the_groups_are_the_headings_under_acknowledgements_each_with_its_tables_first_column() {
        let readme = "## Contributing\n\n| Not | This |\n|---|---|\n| no | no |\n\n## Acknowledgements\n\nIntro.\n\n\
                      ### Code\n\n| Source | How it's used |\n|---|---|\n| [A](https://a) | a use |\n| B (b) | b use |\n\n\
                      After.\n\n### Libraries\n\nEvery build carries `NOTICES.txt`,\nas [D](https://d) says.\n\n\
                      | Library | How it's used |\n|---|---|\n| [C](https://c) | c |\n\n\
                      ## Licence\n\n| X | Y |\n|---|---|\n| x | y |\n";
        let g = groups(readme).expect("groups");
        assert_eq!(
            g.iter()
                .map(|g| (g.title.as_str(), g.sources.len()))
                .collect::<Vec<_>>(),
            [("Code", 2), ("Libraries", 1)]
        );
        // the words between a heading and its table are its note, its lines joined, code marks dropped and links
        // kept; words after the table are none of it
        assert_eq!(g[0].note, []);
        assert_eq!(
            g[1].note,
            [
                Piece {
                    text: "Every build carries NOTICES.txt, as ".into(),
                    href: None
                },
                Piece {
                    text: "D".into(),
                    href: Some("https://d".into())
                },
                Piece {
                    text: " says.".into(),
                    href: None
                }
            ]
        );
        assert_eq!(
            g[0].sources[1],
            [Piece {
                text: "B (b)".into(),
                href: None
            }]
        );
        // a heading with no table says so
        assert!(groups("## Acknowledgements\n\n### Empty\n\nNothing.\n").is_err());
    }

    #[test]
    fn the_file_is_the_readmes_acknowledgements() {
        // the repository's own README and the file written from it: `cargo xtask gen thanks --check` holds them
        let root = crate::util::tree::repo_root();
        let readme = std::fs::read_to_string(root.join(README)).expect("the README");
        let g = groups(&readme).expect("its acknowledgements");
        assert_eq!(
            g.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            [
                "Code and data in ngfxe",
                "Tests and tools",
                "Knowledge and ideas",
                "Libraries"
            ]
        );
        assert!(g.iter().all(|g| g.sources.iter().all(|s| !s.is_empty())));
        // Knowledge and ideas says no code of theirs is in ngfxe, before its table
        let said = |g: &Group| g.note.iter().map(|p| p.text.as_str()).collect::<String>();
        assert_eq!(said(&g[2]), "Read for facts or ideas; no code of theirs is in ngfxe.");
    }
}
