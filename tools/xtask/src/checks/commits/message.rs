// SPDX-License-Identifier: MPL-2.0

//! A commit message held to the rules of `CONTRIBUTING.md#commits-and-issues`: pure functions over its text.
//!
//! [`judge`] says what is wrong with a message, [`issues`] which issues it is for. They are strict and lenient on
//! purpose: a new message must have the one form (`Issue: #114`, in the last block), and a reader takes the line
//! wherever it stands, since a squash indents it or leaves it in the middle.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// The longest subject, in characters.
pub(crate) const SUBJECT_MAX: usize = 72;

/// The most words an area has: a longer one is a sentence with a colon in it.
const AREA_WORDS: usize = 3;

/// The repository a message is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Home {
    /// ngfxe: every rule.
    Ngfxe,
    /// A submodule's: the closing words and the issue line alone, whose number needs its repository named.
    Submodule,
}

/// What a finding means for a push to main.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    /// Main does not take the commit.
    Refuse,
    /// Said, and passed.
    Warn,
}

/// How a refused commit is mended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Way {
    /// Its message is written anew: its tree stays.
    Reword,
    /// It is folded into the commit it is for.
    Fold,
    /// The branch is rebased instead of merged.
    Rebase,
}

/// One thing a message breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) level: Level,
    pub(crate) way: Way,
    pub(crate) text: String,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// A word GitHub closes an issue by, before its number or address: read over the whole message, since a line may
/// break between the two, and in a quoted title too (a revert's).
static CLOSING: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\s*:?\s*(?:(?:[\w.-]+/[\w.-]+)?#\d+|\bGH-\d+|https?://github\.com/[\w.-]+/[\w.-]+/(?:issues|pull|discussions)/\d+)",
    )
});
/// `area: what`.
static AREA: LazyLock<Regex> = LazyLock::new(|| re(r#"^([^\s:"][^:"]*): \S"#));
/// A type where the area belongs (`feat`, `fix(web)`).
static TYPE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:feat|fix|chore|refactor|perf|style)(?:\(.*\))?!?$"));
/// The issue line: ngfxe's own, and a submodule's.
static ISSUE: LazyLock<Regex> = LazyLock::new(|| re(r"^Issue: (?:[\w.-]+/[\w.-]+)?#[1-9]\d*$"));
static ISSUE_ELSEWHERE: LazyLock<Regex> = LazyLock::new(|| re(r"^Issue: [\w.-]+/[\w.-]+#[1-9]\d*$"));
/// A line that is only a word for "this is about" and numbers.
static NEAR: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)^\s*(?:[*-]\s*)?(?:issues?|refs?|for|see|updates?|related|part of)\s*:?\s*(?:(?:[\w.-]+/[\w.-]+)?#?\d+[\s,.]*(?:and\s+)?)+$",
    )
});
/// An issue line with more than numbers on it.
static NEAR_WORDS: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\s*(?:[*-]\s*)?issues?\s*:.*#\d"));
/// The issue line as a reader takes it, wherever it stands: its numbers are [`NUMBER`]'s.
static LENIENT: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^\s*(?:[*-]\s*)?issues?\s*:?\s*((?:(?:[\w.-]+/[\w.-]+)?#\d+[\s,.]*(?:and\s+)?)+)$"));
/// An issue's number, with its repository where it is named.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"([\w.-]+/[\w.-]+)?#(\d+)"));
/// A number after `#`, anywhere (its neighbours are looked at apart).
static HASH: LazyLock<Regex> = LazyLock::new(|| re(r"#(\d+)"));
/// What makes GitHub skip a push's workflows, the dev deployment among them.
static SKIP: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?im)\[(?:skip ci|ci skip|no ci|skip actions|actions skip)\]|^skip-checks:"));
/// `@name` (its neighbour is looked at apart).
static AT: LazyLock<Regex> = LazyLock::new(|| re(r"@[A-Za-z][\w-]*"));

/// What is wrong with `message`, written in `home`, of a commit with `parents` parents (`None`: no commit yet).
pub(crate) fn judge(message: &str, parents: Option<usize>, home: Home) -> Vec<Finding> {
    let mut out = Vec::new();
    let text = message.trim_end_matches(['\n', '\r']);
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let subject = lines.first().copied().unwrap_or_default();
    let mut refuse = |way: Way, text: String| {
        out.push(Finding {
            level: Level::Refuse,
            way,
            text,
        });
    };

    if home == Home::Ngfxe {
        // a commit that is not for main at all: what else its message breaks goes with it
        if parents.is_some_and(|n| n > 1) {
            refuse(Way::Rebase, "not for main: a merge commit".to_owned());
            return out;
        }
        if let Some(word) = ["fixup!", "squash!", "amend!"]
            .iter()
            .find(|w| subject.starts_with(**w))
        {
            refuse(Way::Fold, format!("not for main: {word}"));
            return out;
        }
        // a revert's subject is git's, made of the other commit's
        if !subject.starts_with("Revert \"") && !subject.starts_with("Reapply \"") {
            let long = subject.chars().count();
            if long > SUBJECT_MAX {
                refuse(
                    Way::Reword,
                    format!("subject is {long} characters, {SUBJECT_MAX} at most"),
                );
            }
            match AREA.captures(subject).and_then(|c| c.get(1)).map(|a| a.as_str()) {
                Some(area) if TYPE.is_match(area) => refuse(
                    Way::Reword,
                    format!("`{area}` is a type, not an area: write \"area: what changed\""),
                ),
                Some(area) if area.split_whitespace().count() <= AREA_WORDS => {}
                _ => refuse(
                    Way::Reword,
                    "subject has no area: write \"area: what changed\"".to_owned(),
                ),
            }
            if subject.ends_with('.') {
                refuse(Way::Reword, "subject ends with a full stop".to_owned());
            }
        }
        if lines.get(1).is_some_and(|l| !l.trim().is_empty()) {
            refuse(
                Way::Reword,
                "leave the second line empty: git reads it as part of the subject".to_owned(),
            );
        }
    }

    let form = match home {
        Home::Ngfxe => "Issue: #114",
        Home::Submodule => "Issue: defteame/ngfxe#114",
    };
    if let Some(m) = CLOSING.find(message) {
        let said = m.as_str().split_whitespace().collect::<Vec<_>>().join(" ");
        refuse(
            Way::Reword,
            format!("\"{said}\" closes the issue before its release: write \"{form}\" as the last line"),
        );
    }
    let right = |l: &str| match home {
        Home::Ngfxe => ISSUE.is_match(l),
        Home::Submodule => ISSUE_ELSEWHERE.is_match(l),
    };
    let near = lines.iter().skip(1).any(|l| !right(l) && near(l));
    if near {
        refuse(Way::Reword, format!("write \"{form}\", one line for each issue"));
    }

    if home == Home::Submodule {
        return out;
    }
    let block = trailers(&lines);
    let misplaced = |i: usize| !block.as_ref().is_some_and(|b| b.contains(&i));
    if let Some((_, l)) = lines.iter().enumerate().find(|(i, l)| right(l) && misplaced(*i)) {
        refuse(
            Way::Reword,
            format!("put \"{l}\" in the last block, after an empty line"),
        );
    }
    if lines.iter().any(|l| l.starts_with('#')) {
        refuse(
            Way::Reword,
            "git drops a line that starts with # when the message is edited".to_owned(),
        );
    }
    if message.contains('\r') {
        refuse(Way::Reword, "not for main: Windows line ends in the message".to_owned());
    }
    if let Some(m) = SKIP.find(message) {
        refuse(
            Way::Reword,
            format!("not for main: `{}` stops dev's deployment", m.as_str()),
        );
    }
    for x in crate::checks::guard::message_findings(message) {
        refuse(Way::Reword, x);
    }

    let mut warn = |text: String| {
        out.push(Finding {
            level: Level::Warn,
            way: Way::Reword,
            text,
        });
    };
    if !near {
        let held: BTreeSet<u64> = lines
            .iter()
            .filter(|l| right(l))
            .filter_map(|l| l.rsplit_once('#')?.1.parse().ok())
            .collect();
        for n in numbers(message).difference(&held) {
            warn(format!(
                "names #{n} without \"Issue: #{n}\": GitHub links it, the release won't count it"
            ));
        }
    }
    let names: BTreeSet<&str> = AT
        .find_iter(message)
        .filter(|m| !before(message, m.start()).is_some_and(|c| word(c) || ".`/".contains(c)))
        .map(|m| m.as_str())
        .collect();
    for name in names {
        warn(format!("{name} can call a stranger on GitHub"));
    }
    out
}

/// Whether `line` is an issue line in another form: only a word for "this is about" and numbers, or `Issue:` with more
/// than a number. "for 5140" with neither a colon nor a `#` is a wrapped line of prose about a phone.
fn near(line: &str) -> bool {
    let t = line.trim_start_matches(['*', '-', ' ', '\t']).to_ascii_lowercase();
    NEAR_WORDS.is_match(line) || (NEAR.is_match(line) && (line.contains(['#', ':']) || t.starts_with("issue")))
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn before(text: &str, at: usize) -> Option<char> {
    text.get(..at)?.chars().next_back()
}

/// The numbers `text` names as `#n` the way GitHub links them: not within a word, a path or a phone's service code
/// (`*#06#`), nor one of another repository's (`owner/name#5`).
pub(crate) fn numbers(text: &str) -> BTreeSet<u64> {
    HASH.captures_iter(text)
        .filter_map(|c| {
            let (all, digits) = (c.get(0)?, c.get(1)?);
            let after = text.get(all.end()..)?.chars().next();
            let apart = !before(text, all.start()).is_some_and(|c| word(c) || "/&#*".contains(c))
                && !after.is_some_and(|c| word(c) || c == '#');
            if apart { digits.as_str().parse().ok() } else { None }
        })
        .collect()
}

/// An issue a message's line names: its number, and its repository where the line says one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Named {
    pub(crate) repo: Option<String>,
    pub(crate) number: u64,
}

/// The issues `message` is for: every issue line's, wherever it stands and however a squash left it.
pub(crate) fn issues(message: &str) -> BTreeSet<Named> {
    message
        .lines()
        .filter_map(|l| LENIENT.captures(l)?.get(1))
        .flat_map(|m| NUMBER.captures_iter(m.as_str()))
        .filter_map(|c| {
            Some(Named {
                repo: c.get(1).map(|r| r.as_str().to_owned()),
                number: c.get(2)?.as_str().parse().ok()?,
            })
        })
        .collect()
}

/// The place of git's `Key:` separator in `line`: after letters, digits and hyphens, and spaces before it at most.
fn separator(line: &str) -> Option<usize> {
    let mut spaced = false;
    for (i, c) in line.char_indices() {
        match c {
            ':' => return Some(i),
            c if !spaced && (c.is_ascii_alphanumeric() || c == '-') => {}
            ' ' | '\t' if i != 0 => spaced = true,
            _ => return None,
        }
    }
    None
}

/// How the lines begin that git itself adds to a message's last block.
const GITS_OWN: [&str; 2] = [
    "Signed-off-by: ", // not-a-citation: git's own trailer
    "(cherry picked from commit ",
];

/// The lines of the block git reads a message's trailers from (`%(trailers)`, git's trailer.c): the last block, not
/// the first, all of it trailers and their continuations, or a quarter of it and one of them git's own
/// ([`GITS_OWN`]). Empty lines, comments and an old `Conflicts:` list at the message's end are passed over.
fn trailers(lines: &[&str]) -> Option<Range<usize>> {
    let blank = |l: &str| l.trim().is_empty();
    let mut tail = None;
    let mut conflicts = false;
    for (i, l) in lines.iter().enumerate() {
        if l.is_empty() || l.starts_with('#') {
            tail.get_or_insert(i);
        } else if *l == "Conflicts:" {
            conflicts = true;
            tail.get_or_insert(i);
        } else if !(conflicts && l.starts_with('\t')) {
            (tail, conflicts) = (None, false);
        }
    }
    let end = tail.unwrap_or(lines.len());
    let title = lines
        .iter()
        .position(|l| !l.starts_with('#') && blank(l))
        .unwrap_or(lines.len());
    let (mut ours, mut others, mut indented) = (0_usize, 0_usize, 0_usize);
    let (mut gits, mut begun) = (false, false);
    for i in (title..end).rev() {
        let l = lines[i];
        if l.starts_with('#') {
            others += std::mem::take(&mut indented);
        } else if blank(l) {
            if !begun {
                continue;
            }
            others += indented;
            let whole = (gits && ours * 3 >= others) || (ours > 0 && others == 0);
            return whole.then_some(i + 1..end);
        } else {
            begun = true;
            let gits_own = GITS_OWN.iter().any(|g| l.starts_with(g));
            if gits_own || separator(l).is_some_and(|at| at > 0) {
                gits |= gits_own;
                ours += 1;
                indented = 0;
            } else if l.starts_with([' ', '\t']) {
                indented += 1;
            } else {
                others += 1 + std::mem::take(&mut indented);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusals of a message in ngfxe, a line each.
    fn refused(message: &str) -> Vec<String> {
        said(message, Level::Refuse)
    }

    fn warned(message: &str) -> Vec<String> {
        said(message, Level::Warn)
    }

    fn said(message: &str, level: Level) -> Vec<String> {
        judge(message, Some(1), Home::Ngfxe)
            .into_iter()
            .filter(|f| f.level == level)
            .map(|f| f.text)
            .collect()
    }

    const GOOD: &str = "factory: a phone builds from its loose files\n\nThe package lays a third file beside its \
                        language pack.\nGiven loose it was not known.\n\nIssue: #114\n";

    #[test]
    fn a_good_message_passes() {
        for m in [
            GOOD,
            "docs: the credits",
            "release: 0.4.7\n",
            "9999: the keys named as the documents name them\n",
            "modules: ngfxe-assets at 0a1b2c3d\n",
            "web: two reports\n\nWhy.\n\nIssue: #4\nIssue: #7\n",
            "web: one of another repository\n\nIssue: defteame/ngfxe-assets#3\n",
            "web: a list, then the line\n\n- one\n- two\n\nIssue: #114\n",
            "web: beside another trailer\n\nWhy.\n\nReported-by: A <a@example.org>\nIssue: #114\n",
        ] {
            assert_eq!(judge(m, Some(1), Home::Ngfxe), [], "{m}");
        }
    }

    #[test]
    fn the_subject() {
        let of = |n: usize| format!("web: {}", "x".repeat(n - 5));
        assert_eq!(refused(&of(72)), [""; 0]);
        assert_eq!(refused(&of(73)), ["subject is 73 characters, 72 at most"]);
        assert_eq!(
            refused(&format!("web: {}", "é".repeat(67))),
            [""; 0],
            "characters, not bytes"
        );
        let area = "subject has no area: write \"area: what changed\"";
        for m in [
            "Fixed the keypad",
            "web:no space",
            ": nothing",
            " web: a space first",
            "\"web\": quoted",
            "Keys on their caps: four words before the colon",
            "",
        ] {
            assert_eq!(refused(m), [area], "{m:?}");
        }
        assert_eq!(
            refused("fix: the keypad"),
            ["`fix` is a type, not an area: write \"area: what changed\""]
        );
        assert_eq!(
            refused("feat(web)!: the keypad"),
            ["`feat(web)!` is a type, not an area: write \"area: what changed\""]
        );
        assert_eq!(refused("web: the keypad."), ["subject ends with a full stop"]);
        assert_eq!(
            refused("web: the keypad\nand the screen\n"),
            ["leave the second line empty: git reads it as part of the subject"]
        );
    }

    /// Every form GitHub closes an issue by, or may.
    #[test]
    fn the_closing_forms_are_refused() {
        for text in [
            "fix #114",
            "Fixes: #114",
            "CLOSES #114",
            "closed: #114",
            "resolves  #114",
            "fixes:\t#114",
            "Resolved:\n#114",
            "fixes\nhttps://github.com/o/r/issues/114#issuecomment-1",
            "fixes o/r#114",
            "Closes: o-x/r.y#114",
            "fix GH-114",
            "fixes gh-114",
            "fixes https://github.com/o/r/issues/114",
            "closes https://github.com/o/r/pull/110",
            "Fixes #1, #2, #3",
            "closes #1 #2",
            "does not fix #88 at all",
            "Revert \"web: files (closes #114)\"",
            "web: the keypad fix #114",
            "bug-fix #114",
            "the \"fixes #114\" of old",
            "`fixes #114`",
            "Fixes: #114\r\n",
            "fixes#114",
            "fixes : #114",
            "fix #1 of the immediates",
        ] {
            for home in [Home::Ngfxe, Home::Submodule] {
                let m = format!("web: a subject\n\n{text}\n");
                let r = judge(&m, Some(1), home);
                assert!(
                    r.iter()
                        .any(|f| f.level == Level::Refuse && f.text.contains("closes the issue before its release")),
                    "{text:?} in {home:?}: {r:?}"
                );
            }
        }
        assert_eq!(
            refused("web: the keypad\n\nIt fixes\nGH-114"),
            ["\"fixes GH-114\" closes the issue before its release: write \"Issue: #114\" as the last line"]
        );
    }

    #[test]
    fn the_harmless_forms_are_not() {
        for text in [
            "the fix 9999 #3",
            "close to #5",
            "resolved 114 cases",
            "fixes issue #114",
            "fixes for #114",
            "Issue: #114",
            "For #114",
            "Refs: #114",
            "hotfix #114",
            "prefix #114",
            "fixing #114",
            "fixture #3",
            "Golden move: the UEM closes at its level",
            "fix (#114)",
            "fix-#114",
            "closes the gap (#114)",
            "fixes the 9999",
            "Updates #114",
            "see #114, fixed since",
            "fixed\n\nIssue: #114",
            "close *#0000#",
            "closest #3",
            "SFTL AC0, #1",
            "resolution #3",
            "https://github.com/o/r/issues/114 fixed",
            "enclosed #4",
        ] {
            let r = refused(&format!("web: a subject\n\n{text}\n"));
            assert!(!r.iter().any(|t| t.contains("closes the issue")), "{text:?}: {r:?}");
        }
    }

    #[test]
    fn an_issue_line_in_another_form_is_refused() {
        let form = "write \"Issue: #114\", one line for each issue";
        for l in [
            "Issues: #114",
            "Issue #114",
            "issue: #114",
            "Issue: 114",
            "Issue:#114",
            "Issue: #114, #115",
            "Issue: #114 and #115",
            "Issue: #0",
            " Issue: #114",
            "* Issue: #114",
            "Issue: #114 (the loose files)",
            "Refs: #114",
            "Refs: 114",
            "For #114",
            "See #114.",
            "Updates #114",
            "Part of #114",
        ] {
            let r = refused(&format!("web: a subject\n\nWhy.\n\n{l}\n"));
            assert_eq!(r, [form], "{l:?}");
        }
        for l in [
            "for 9999",
            "see 114",
            "Issue: none",
            "the issue #114 has more",
            "see #114, which has more",
        ] {
            let r = refused(&format!("web: a subject\n\nWhy.\n\n{l}\n"));
            assert_eq!(r, [""; 0], "{l:?}");
        }
    }

    #[test]
    fn an_issue_line_git_does_not_read_is_refused() {
        let place = "put \"Issue: #114\" in the last block, after an empty line";
        for body in [
            "Why.\nIssue: #114\n",
            "Issue: #114\nand prose directly after it.\n",
            "Issue: #114\n\nWhy.\n",
            "- one\n- two\nIssue: #114\n",
            "Why.\n\nGolden move: x\nIssue: #114\n",
            "Issue: #114\n\nReported-by: A <a@example.org>\n",
        ] {
            assert_eq!(refused(&format!("web: a subject\n\n{body}")), [place], "{body:?}");
        }
        // right under the subject it is the subject's second line as well
        assert_eq!(
            refused("web: a subject\nIssue: #114\n"),
            [
                "leave the second line empty: git reads it as part of the subject",
                place
            ]
        );
    }

    /// What git reads as the last block's trailers is what [`trailers`] does, message by message.
    #[test]
    fn the_last_block_is_gits() {
        let root = crate::util::tree::repo_root();
        let subject = "web: a subject";
        for body in [
            "Why.\n\nIssue: #114\n",
            "Why.\nIssue: #114\n",
            "Issue: #114\n",
            "Issue: #114\n\nWhy.\n",
            "Issue: #114\n\nReported-by: A <a@example.org>\n",
            "Why.\n\nReported-by: A <a@example.org>\nIssue: #114\n",
            "- one\n- two\nIssue: #114\n",
            "- one\n\nIssue: #114\nIssue: #7\n",
            "Why.\n\nGolden move: x\nIssue: #114\n",
            "Why.\n\nGolden move: x\nIssue: #114\nSigned-off-by: A <a@example.org>\n",
            "Why.\n\na\nb\nc\nd\ne\nf\ng\nIssue: #114\nSigned-off-by: A <a@example.org>\n",
            "Why.\n\nIssue: #114\n(cherry picked from commit 0a1b2c3d)\n",
            "Why.\n\nIssue: #114\n  and more of it\n",
            "Why.\n\n  indented\nIssue: #114\n",
            "Why.\n\nprose\n  indented\nIssue: #114\n",
            "Why.\n\nIssue: #114\n\n# Conflicts:\n#\ta.rs\n",
            "Why.\n\nIssue: #114\n\nConflicts:\n\ta.rs\n",
            "Why.\n\nIssue: #114\n# a comment\nIssue: #7\n",
            "Why.\n\nA key : a\nIssue: #114\n",
            "Why.\n\nKey : a\nIssue: #114\n",
            "Why.\n\nIssue: #114\n\n\n\n",
            "Why.\n   \nIssue: #114\n",
            "Why.\n\nIssue: 114\nIssue: #114, #115\n",
        ] {
            let message = format!("{subject}\n\n{body}");
            let lines: Vec<&str> = message.trim_end_matches('\n').split('\n').collect();
            let ours: Vec<&str> = trailers(&lines)
                .into_iter()
                .flatten()
                .map(|i| lines[i])
                .filter(|l| l.starts_with("Issue: "))
                .collect();
            let gits = git_trailers(&root, &message);
            let gits: Vec<&str> = gits
                .lines()
                .map(|l| l.strip_suffix(" and more of it").unwrap_or(l))
                .filter(|l| l.starts_with("Issue: "))
                .collect();
            assert_eq!(ours, gits, "{body:?}");
        }
    }

    fn git_trailers(root: &std::path::Path, message: &str) -> String {
        use std::io::Write as _;
        use std::process::Stdio;
        let mut child = crate::util::process::git_in(root)
            .args(["interpret-trailers", "--parse", "--no-divider"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("git");
        child.stdin.take().unwrap().write_all(message.as_bytes()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    }

    #[test]
    fn what_is_not_for_main() {
        for word in ["fixup!", "squash!", "amend!"] {
            let r = judge(&format!("{word} web: the keypad."), Some(1), Home::Ngfxe);
            assert_eq!(r.len(), 1, "{r:?}");
            assert_eq!(
                (r[0].way, r[0].text.as_str()),
                (Way::Fold, &*format!("not for main: {word}"))
            );
        }
        let r = judge("Merge branch 'main' into web", Some(2), Home::Ngfxe);
        assert_eq!(r.len(), 1);
        assert_eq!(
            (r[0].way, r[0].text.as_str()),
            (Way::Rebase, "not for main: a merge commit")
        );
        for skip in [
            "[skip ci]",
            "[CI skip]",
            "[no ci]",
            "[skip actions]",
            "[actions skip]",
            "skip-checks: true",
        ] {
            let r = refused(&format!("web: the keypad\n\nWhy.\n\n{skip}\n"));
            assert!(r.len() == 1 && r[0].starts_with("not for main: `"), "{skip}: {r:?}");
        }
        assert_eq!(refused("web: the keypad\n\nNothing skips ci here.\n"), [""; 0]);
    }

    /// Windows line ends are said once, and hide nothing: not a full stop, not a good issue line's place.
    #[test]
    fn windows_line_ends() {
        let ends = "not for main: Windows line ends in the message";
        assert_eq!(refused(&GOOD.replace('\n', "\r\n")), [ends]);
        assert_eq!(
            refused("web: the keypad.\r\n\r\nWhy.\r\n"),
            ["subject ends with a full stop", ends]
        );
        let long = format!("web: {}\r\n", "x".repeat(67));
        assert_eq!(refused(&long), [ends], "the line end is no character of the subject");
    }

    #[test]
    fn a_line_git_takes_for_a_comment_is_refused() {
        let hash = "git drops a line that starts with # when the message is edited";
        assert_eq!(refused(&format!("{GOOD}\n# Conflicts:\n#\ta.rs\n")), [hash]);
        assert_eq!(refused("web: a subject\n\n#114 is why.\n"), [hash]);
        assert_eq!(refused("web: a subject\n\nIt is why: #114.\n"), [""; 0]);
    }

    /// A revert's subject is git's own: no length, area or full stop asked of it, but a closing word in what it quotes
    /// closes the issue again.
    #[test]
    fn a_revert() {
        let long = format!("Revert \"web: {}\"\n\nThis reverts commit 0a1b2c3d.\n", "x".repeat(67));
        assert_eq!(refused(&long), [""; 0]);
        assert_eq!(refused("Reapply \"web: the keypad\"\n"), [""; 0]);
        assert_eq!(
            refused("Revert \"web: files (closes #114)\"\n"),
            ["\"closes #114\" closes the issue before its release: write \"Issue: #114\" as the last line"]
        );
        assert_eq!(refused("Reverted the keypad").len(), 1, "only git's own form");
    }

    #[test]
    fn private_data_is_refused() {
        // made here, so that this file holds no such number
        let mut digits: Vec<u8> = b"35000000000000".iter().map(|c| c - b'0').collect();
        digits.push(ngfxe_testkit::imei::luhn_digit(&digits));
        let number: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
        let r = refused(&format!("web: a subject\n\nThe phone says {number}.\n"));
        assert!(r.len() == 1 && r[0].starts_with("imei-number: line 3"), "{r:?}");
        assert!(!r[0].contains(&number), "the number itself is not printed");
    }

    #[test]
    fn a_number_without_its_line_warns() {
        assert_eq!(
            warned("web: a subject\n\nThe loose files (#114), and #7 with them.\n\nIssue: #7\n"),
            ["names #114 without \"Issue: #114\": GitHub links it, the release won't count it"]
        );
        for quiet in ["*#06# and *#7220#", "a colour &#39;", "o/r#5", "x#5", "#5a", "#0000#"] {
            assert_eq!(
                warned(&format!("web: a subject\n\nIt is {quiet} here.\n")),
                [""; 0],
                "{quiet}"
            );
        }
        assert_eq!(numbers("(#4, #7) and #7, SFTL AC0, #1"), BTreeSet::from([1, 4, 7]));
    }

    #[test]
    fn a_name_warns() {
        assert_eq!(
            warned("web: a subject\n\nAs @someone said, @someone.\n"),
            ["@someone can call a stranger on GitHub"]
        );
        for quiet in ["a@example.org", "`@human`", "node/@types", "2 @ 5"] {
            assert_eq!(
                warned(&format!("web: a subject\n\nIt is {quiet} here.\n")),
                [""; 0],
                "{quiet}"
            );
        }
    }

    /// A submodule's messages are held to the closing words and the issue line alone, and a bare number there is
    /// another repository's issue.
    #[test]
    fn a_submodules_messages() {
        let of = |m: &str| -> Vec<String> { judge(m, Some(1), Home::Submodule).into_iter().map(|f| f.text).collect() };
        assert_eq!(
            of("The keypad of the phone, a very long subject indeed that ends with a full stop."),
            [""; 0]
        );
        assert_eq!(of("skins: the keypad\n\nIssue: defteame/ngfxe#114\n"), [""; 0]);
        assert_eq!(
            of("skins: the keypad\n\nIssue: #114\n"),
            ["write \"Issue: defteame/ngfxe#114\", one line for each issue"]
        );
        assert_eq!(
            of("skins: the keypad\n\nfixes defteame/ngfxe#114\n"),
            [
                "\"fixes defteame/ngfxe#114\" closes the issue before its release: write \"Issue: defteame/ngfxe#114\" \
                 as the last line"
            ]
        );
    }

    /// A reader takes the line wherever a squash or an edit left it.
    #[test]
    fn the_issues_are_read_leniently() {
        let own = |n| Named { repo: None, number: n };
        for (m, want) in [
            (GOOD, vec![own(114)]),
            (
                "a\n\n    b: c\n\n    Issue: #114\n    \n    d: e\n\n    Issue: #7\n",
                vec![own(7), own(114)],
            ),
            (
                "a (#110)\n\n* b\n\nIssue: #114\n\n* c\n\nIssue: #7\n\nReported-by: A <a@example.org>\n",
                vec![own(7), own(114)],
            ),
            ("a\nIssue: #114\n", vec![own(114)]),
            ("a\r\n\r\nIssue: #114\r\n", vec![own(114)]),
            ("a\n\nissues: #114, #115 and #7\n", vec![own(7), own(114), own(115)]),
            ("a\n\nRefs: #114\nThe issue #115 is another.\nIssue: 5\n", vec![]),
            (
                "a\n\nIssue: defteame/ngfxe#114\n",
                vec![Named {
                    repo: Some("defteame/ngfxe".to_owned()),
                    number: 114,
                }],
            ),
        ] {
            assert_eq!(issues(m).into_iter().collect::<Vec<_>>(), want, "{m:?}");
        }
    }
}
