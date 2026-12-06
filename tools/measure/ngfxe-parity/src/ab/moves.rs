// SPDX-License-Identifier: MPL-2.0

//! The moves a golden move names (`CONTRIBUTING.md#golden-moves`: the A/B proves every deliberate behaviour change
//! too): **what is expected to move**, so that the A/B lists the moved outputs and proves everything else byte-equal. A
//! difference inside a named move is a move, not a failure; a difference outside every move is a failure; an `expect`
//! that nothing moved is a failure too (the move's claimed effect did not happen).
//!
//! | Spelling | Names |
//! |---|---|
//! | `GLOB` | the files whose path (from the run root, `/`-separated: `boot/<build>/s-25000000.snap`) matches, segment by segment (`ngfxe_testkit::glob`, xtask's checks' matcher): `*` and `?` (one byte) within a segment, `**` a whole segment spanning any number of them, none included |
//! | `GLOB#SECTION[,SECTION…]` | in the snapshots `GLOB` matches, these sections only (`header` for the header's fields): a snapshot that differs anywhere else is a failure, the section named. The section moves that match one snapshot are judged together ([`cover`]): each section it differs in named by one of them |
//! | `checkpoint:SCENARIO[/BUILD]:NAME` | a scenario checkpoint (`SCENARIO`, `BUILD` globs; every build by default): its frames (`NAME.png`, `NAME~2.png`, `NAME.FAIL.png`) and, in its runs' stdout, the lines that name it — so it holds when the screen moved and nothing else did (best with `--scenario-mode record`, where the base runs on past a checkpoint whose golden the head re-pinned) |
//!
//! Each is an `expect` (it must move) or an `allow` (it may): `--expect P`, `--allow P`, or `--moves FILE` with one
//! `expect P` or `allow P` a line (`#` a comment).

use std::path::Path;

use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::diff::{self, DiffOptions};
use ngfxe_testkit::glob::glob_match;

use crate::Error;

/// What a move names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Files by a glob.
    Files(String),
    /// Some sections of the snapshots a glob matches.
    Sections {
        /// The snapshots.
        glob: String,
        /// Their sections that may differ (`header`: the header's fields).
        sections: Vec<String>,
    },
    /// A scenario checkpoint.
    Checkpoint {
        /// The scenario (a glob).
        scenario: String,
        /// The build (a glob).
        build: String,
        /// The checkpoint's name.
        name: String,
    },
}

/// One named move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// It must move (`expect`), or may (`allow`).
    pub must: bool,
    /// What it names.
    pub what: What,
    /// As written.
    pub spelling: String,
}

impl Move {
    /// Parses one pattern.
    ///
    /// # Errors
    ///
    /// An empty pattern, a checkpoint without its parts, a section list that is empty.
    pub fn parse(must: bool, p: &str) -> Result<Move, Error> {
        let bad = |why: &str| Error::Usage(format!("move `{p}`: {why}"));
        let p = p.trim();
        if p.is_empty() {
            return Err(bad("empty"));
        }
        let what = if let Some(rest) = p.strip_prefix("checkpoint:") {
            let (sb, name) = rest
                .rsplit_once(':')
                .ok_or_else(|| bad("checkpoint:SCENARIO[/BUILD]:NAME"))?;
            let (scenario, build) = sb.split_once('/').unwrap_or((sb, "*"));
            if scenario.is_empty() || build.is_empty() || name.is_empty() {
                return Err(bad("checkpoint:SCENARIO[/BUILD]:NAME"));
            }
            What::Checkpoint {
                scenario: scenario.to_owned(),
                build: build.to_owned(),
                name: name.to_owned(),
            }
        } else if let Some((glob, secs)) = p.split_once('#') {
            let sections: Vec<String> = secs
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if glob.is_empty() || sections.is_empty() {
                return Err(bad("GLOB#SECTION[,SECTION…]"));
            }
            What::Sections {
                glob: glob.to_owned(),
                sections,
            }
        } else {
            What::Files(p.to_owned())
        };
        Ok(Move {
            must,
            what,
            spelling: format!("{} {p}", if must { "expect" } else { "allow" }),
        })
    }

    /// The moves of a file's text: `expect P` or `allow P` a line; a line starting with `#` is a comment (a `#` inside
    /// a pattern names sections), blank lines are ignored.
    ///
    /// # Errors
    ///
    /// A line that is neither.
    pub fn parse_file(text: &str) -> Result<Vec<Move>, Error> {
        let mut out = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (kind, pat) = line
                .split_once(char::is_whitespace)
                .ok_or_else(|| Error::Usage(format!("moves line {}: `expect PATTERN` or `allow PATTERN`", i + 1)))?;
            match kind {
                "expect" => out.push(Move::parse(true, pat)?),
                "allow" => out.push(Move::parse(false, pat)?),
                _ => {
                    return Err(Error::Usage(format!(
                        "moves line {}: `{kind}` is neither `expect` nor `allow`",
                        i + 1
                    )));
                }
            }
        }
        Ok(out)
    }
}

/// A path as the moves see it: `/`-separated.
#[must_use]
pub(crate) fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// The sections two snapshots differ in (`header` for a header field), or `None` when either does not frame.
#[must_use]
pub(crate) fn differing_sections(a: &[u8], b: &[u8]) -> Option<Vec<String>> {
    let fa = d4sn::File::parse(a, "A").ok()?;
    let fb = d4sn::File::parse(b, "B").ok()?;
    let mut out: Vec<String> = Vec::new();
    for d in diff::files(
        &fa,
        &fb,
        None,
        &DiffOptions {
            fields: 1,
            header: true,
        },
    ) {
        let name = d.section().map_or_else(|| String::from("header"), str::to_owned);
        if !out.contains(&name) {
            out.push(name);
        }
    }
    // the header's own bytes beyond the identities, the tick and the steps (the payload's length): `header` too
    if out.is_empty() && a != b {
        out.push(String::from("header"));
    }
    Some(out)
}

/// The frame files of checkpoint `name` in a phase's directory: `NAME.png`, `NAME~N.png`, `NAME.FAIL.png`.
fn is_frame_of(file: &str, name: &str) -> bool {
    let Some(stem) = file.strip_suffix(".png") else {
        return false;
    };
    stem == name
        || stem.strip_prefix(name).is_some_and(|r| {
            r == ".FAIL"
                || r.strip_prefix('~')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        })
}

/// Whether a stdout line names checkpoint `name` (the scenario engine's `SCN ok NAME …`, `SCN FAIL NAME …`, `SCN
/// mark NAME …`, `SCN key …` excluded).
fn names_checkpoint(line: &[u8], name: &str) -> bool {
    let l = String::from_utf8_lossy(line);
    let mut w = l.split_whitespace();
    w.next() == Some("SCN") && matches!(w.next(), Some("ok" | "FAIL" | "mark")) && w.next() == Some(name)
}

/// How a differing file stands against the moves: the moves that cover it, or why none does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    /// These moves cover it (their indices, in order; never none): a file move whose glob matches it, a checkpoint
    /// move whose frame or lines it holds, the section moves that name a section it differs in.
    By(Vec<usize>),
    /// No move does (and, for a snapshot a section move names, the sections outside them).
    None(Option<String>),
}

/// A differing file's two sides as read: A's bytes and B's, each `None` where that side has no such file.
type Sides = (Option<Vec<u8>>, Option<Vec<u8>>);

/// The moves that cover a file whole ([`Cover`]): none, or these.
fn whole(by: Vec<usize>) -> Cover {
    if by.is_empty() {
        Cover::None(None)
    } else {
        Cover::By(by)
    }
}

/// Whether checkpoint `name` of scenarios `scenario`, builds `build` covers the file at `path`: a frame of it, or a
/// run's stdout that differs only in the lines that name it.
fn checkpoint_covers(
    (scenario, build, name): (&str, &str, &str),
    path: &str,
    read: &dyn Fn() -> Result<Sides, Error>,
) -> Result<bool, Error> {
    // scenarios/<scenario>/<build>/phase<n>/<file>
    let parts: Vec<&str> = path.split('/').collect();
    let [top, scn, bld, phase, file] = parts.as_slice() else {
        return Ok(false);
    };
    if *top != "scenarios" || !phase.starts_with("phase") || !glob_match(scenario, scn) || !glob_match(build, bld) {
        return Ok(false);
    }
    if is_frame_of(file, name) {
        return Ok(true);
    }
    if *file != "run.out" {
        return Ok(false);
    }
    let (Some(ba), Some(bb)) = read()? else {
        return Ok(false);
    };
    let la: Vec<&[u8]> = ba.split_inclusive(|&c| c == b'\n').collect();
    let lb: Vec<&[u8]> = bb.split_inclusive(|&c| c == b'\n').collect();
    Ok(la.len() == lb.len()
        && la
            .iter()
            .zip(&lb)
            .all(|(x, y)| x == y || (names_checkpoint(x, name) && names_checkpoint(y, name))))
}

/// Judges one differing file: `rel` its path from the run root; `a`, `b` the two files (either may be absent).
///
/// A file move whose glob matches the file covers it, and so does a checkpoint move that names it. A snapshot is
/// judged against **the section moves whose glob matches it, together**: it is covered when each section it differs
/// in is named by one of them, so that the moves of several golden moves judged at once (the A/B of a range that adds
/// more than one moves file) cover a snapshot each of them moves a part of. Every move that takes part is named, and
/// an `expect` is met by each file it covers a part of.
///
/// # Errors
///
/// A file that does not read.
pub(crate) fn cover(moves: &[Move], rel: &Path, a: &Path, b: &Path) -> Result<Cover, Error> {
    let path = slash(rel);
    let one = |p: &Path| -> Result<Option<Vec<u8>>, Error> {
        if p.is_file() {
            std::fs::read(p).map(Some).map_err(|e| Error::io("read", p, &e))
        } else {
            Ok(None)
        }
    };
    let read = || -> Result<Sides, Error> { Ok((one(a)?, one(b)?)) };
    // the moves that cover the whole file, and the section moves whose glob matches it
    let (mut by, mut sectioned) = (Vec::new(), Vec::new());
    for (i, m) in moves.iter().enumerate() {
        match &m.what {
            What::Files(g) => {
                if glob_match(g, &path) {
                    by.push(i);
                }
            }
            What::Sections { glob, .. } => {
                if glob_match(glob, &path) {
                    sectioned.push(i);
                }
            }
            What::Checkpoint { scenario, build, name } => {
                if checkpoint_covers((scenario, build, name), &path, &read)? {
                    by.push(i);
                }
            }
        }
    }
    if sectioned.is_empty() {
        return Ok(whole(by));
    }
    // the sections the snapshot differs in, when both sides frame
    let differ = match read()? {
        (Some(ba), Some(bb)) => differing_sections(&ba, &bb),
        _ => None,
    };
    let Some(differ) = differ else {
        return Ok(whole(by));
    };
    let names = |i: usize, s: &String| {
        moves
            .get(i)
            .is_some_and(|m| matches!(&m.what, What::Sections { sections, .. } if sections.contains(s)))
    };
    // the section moves that name a section the snapshot differs in
    let naming: Vec<usize> = sectioned
        .iter()
        .copied()
        .filter(|&i| differ.iter().any(|s| names(i, s)))
        .collect();
    let beyond: Vec<&String> = differ
        .iter()
        .filter(|s| !sectioned.iter().any(|&i| names(i, s)))
        .collect();
    if !by.is_empty() || beyond.is_empty() {
        by.extend(naming);
        if by.is_empty() {
            // nothing differs in a section: the first section move that matches, as one alone would
            by.extend(sectioned.first());
        }
        by.sort_unstable();
        by.dedup();
        return Ok(Cover::By(by));
    }
    Ok(Cover::None(Some(format!(
        "{} differs outside {} too: {}",
        path,
        sectioned
            .iter()
            .filter_map(|&i| moves.get(i))
            .map(|m| format!("`{}`", m.spelling))
            .collect::<Vec<_>>()
            .join(", "),
        beyond.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings() {
        let m = Move::parse(true, "boot/*/s-*.snap#upp.ctsi, header").unwrap();
        assert_eq!(
            m.what,
            What::Sections {
                glob: String::from("boot/*/s-*.snap"),
                sections: vec![String::from("upp.ctsi"), String::from("header")],
            }
        );
        assert_eq!(m.spelling, "expect boot/*/s-*.snap#upp.ctsi, header");
        let c = Move::parse(false, "checkpoint:call-in:ringing").unwrap();
        assert_eq!(
            c.what,
            What::Checkpoint {
                scenario: String::from("call-in"),
                build: String::from("*"),
                name: String::from("ringing"),
            }
        );
        assert!(Move::parse(true, "checkpoint:x").is_err());
        assert!(Move::parse(true, "a#").is_err());
        let f = Move::parse_file(
            "# a golden move\nexpect boot/*/s-*.snap#upp.ctsi\n\nallow scenarios/*/*/phase1/run.out  \n",
        )
        .unwrap();
        assert_eq!(f.len(), 2);
        assert!(f[0].must && !f[1].must);
        assert!(Move::parse_file("maybe x\n").is_err());
    }

    #[test]
    fn frames_and_checkpoint_lines() {
        assert!(is_frame_of("ringing.png", "ringing"));
        assert!(is_frame_of("ringing~2.png", "ringing"));
        assert!(is_frame_of("ringing.FAIL.png", "ringing"));
        assert!(!is_frame_of("ringing-2.png", "ringing"));
        assert!(!is_frame_of("ringingx.png", "ringing"));
        assert!(names_checkpoint(
            b"SCN ok     ringing step=5 hash=00 region=0,0,1,1\n",
            "ringing"
        ));
        assert!(!names_checkpoint(b"SCN key    lsk step=5 down\n", "lsk"));
        assert!(!names_checkpoint(b"SCN ok     idle step=5\n", "ringing"));
    }
}
