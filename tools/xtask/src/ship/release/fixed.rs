// SPDX-License-Identifier: MPL-2.0

//! `release note-fixed ISSUE... [--go]`: for each issue whose work the public gets with the next release, the
//! milestone "Next release", and one comment where somebody else than the repository's own account wrote it: "Fixed,
//! comes with the next release."
//!
//! Each issue is read just before it is written to, and what is there is not written again, so a run cut anywhere is
//! run again. An issue that is closed, a pull request, and a phone the public app hides are left alone and said.

use anyhow::{Context, Result, bail};

use super::facts::Phones;
use super::hub::{Comment, Github, Issue, NEXT};

/// The comment.
const FIXED: &str = "Fixed, comes with the next release.";

/// Whether a maintainer's comment says so already, since the last release the issue was told of: one opened again
/// after it is fixed anew.
fn told(comments: &[Comment]) -> bool {
    comments
        .iter()
        .rev()
        .filter(|c| c.ours)
        .take_while(|c| !c.body.lines().any(|l| l.trim_start().starts_with("Released in ")))
        .any(|c| c.body.contains("comes with the next release"))
}

/// Why `issue` is not one to note, or `None`.
fn refusal(issue: &Issue, phones: &Phones) -> Option<String> {
    if issue.pull {
        Some("a pull request: name its issue".to_owned())
    } else if !issue.open {
        Some(format!(
            "closed already: where its release is still to come, gh issue edit {} --milestone \"{NEXT}\"",
            issue.number
        ))
    } else {
        phones.hides(issue)
    }
}

/// The issues `numbers` noted (`go`), or what would be done said; whether every one could be.
pub(super) fn run(
    gh: &mut Github<'_>,
    phones: &Phones,
    numbers: &[u64],
    go: bool,
    say: &mut dyn FnMut(String),
) -> Result<bool> {
    let Some(next) = gh.milestones()?.into_iter().find(|m| m.title == NEXT && m.open) else {
        bail!(
            "no open milestone is called \"{NEXT}\": gh api repos/{}/milestones -f title=\"{NEXT}\" makes it",
            gh.slug()
        );
    };
    let mut whole = true;
    let mut noted = 0;
    for &n in numbers {
        let Some(issue) = gh.issue(n)? else {
            say(format!("#{n} doesn't exist"));
            whole = false;
            continue;
        };
        if let Some(why) = refusal(&issue, phones) {
            say(format!("#{n} {}: left alone, {why}", issue.title));
            whole = false;
            continue;
        }
        if let Some(phone) = phones.mentions(&issue) {
            say(format!("look: #{n} names the {phone}, which the public app hides"));
        }
        let place = issue.milestone != Some(next.number);
        let tell = !issue.ours && !told(&gh.comments(n)?);
        if go && place {
            gh.put_in(n, next.number).with_context(|| format!("#{n}"))?;
        }
        if go && tell {
            gh.comment(n, FIXED)
                .with_context(|| format!("#{n}: in the milestone, but not told"))?;
        }
        let mut done = Vec::new();
        if place {
            done.push(format!("into the milestone \"{NEXT}\""));
        }
        if tell {
            done.push(format!("told \"{FIXED}\""));
        }
        noted += 1;
        say(match done.as_slice() {
            [] => format!("#{n} {}: noted already", issue.title),
            _ => format!("#{n} {}: {}", issue.title, done.join(", ")),
        });
    }
    if noted > 0 {
        say("the board is by hand: move the card to Waiting for release".to_owned());
    }
    Ok(whole)
}

#[cfg(test)]
mod tests {
    use super::super::facts::tests::phones;
    use super::super::hub::fake::{Fake, OWNER, SLUG};
    use super::*;

    /// A reader's issue (1), the account's own (2), a pull request (3), a closed one (4), a hidden phone (5).
    fn hub() -> Fake {
        let mut f = Fake::default();
        f.milestones
            .push((1, "0.4.6".to_owned(), false, "2026-12-01T10:00:00Z".to_owned()));
        f.milestones
            .push((2, NEXT.to_owned(), true, "2026-12-22T10:00:00Z".to_owned()));
        f.add(1, "reader", None);
        f.add(2, OWNER, None);
        f.add(3, "reader", None).pull = true;
        f.add(4, "reader", None).state = "completed".to_owned();
        let hidden = f.add(5, "reader", None);
        (hidden.title, hidden.phone) = ("Phone 9999 (ZZ-99)".to_owned(), true);
        f
    }

    fn note(f: &mut Fake, numbers: &[u64], go: bool) -> Result<(bool, Vec<String>)> {
        let mut said = Vec::new();
        let whole = run(&mut Github::new(f, SLUG), &phones("{}"), numbers, go, &mut |l| {
            said.push(l)
        })?;
        Ok((whole, said))
    }

    #[test]
    fn a_dry_run_writes_nothing_and_says_what_it_would() {
        let mut f = hub();
        let (whole, said) = note(&mut f, &[1, 2], false).unwrap();
        assert!(whole);
        assert_eq!(f.written, [""; 0]);
        assert_eq!(
            said,
            [
                "#1 The issue 1: into the milestone \"Next release\", told \"Fixed, comes with the next release.\"",
                "#2 The issue 2: into the milestone \"Next release\"",
                "the board is by hand: move the card to Waiting for release",
            ]
        );
    }

    #[test]
    fn a_readers_issue_is_told_and_the_owners_is_not() {
        let mut f = hub();
        assert!(note(&mut f, &[1, 2], true).unwrap().0);
        assert_eq!((f.issues[&1].milestone, f.issues[&2].milestone), (Some(2), Some(2)));
        assert_eq!(f.issues[&1].comments, [(OWNER.to_owned(), FIXED.to_owned())]);
        assert_eq!(f.issues[&2].comments.len(), 0);
        assert!(
            f.issues.values().take(2).all(|i| i.state == "open"),
            "the release closes them"
        );
    }

    #[test]
    fn what_is_not_finished_for_the_public_is_left_alone() {
        let mut f = hub();
        let (whole, said) = note(&mut f, &[3, 4, 5, 6], true).unwrap();
        assert!(!whole);
        assert_eq!(f.written, [""; 0]);
        for (l, of) in said
            .iter()
            .zip(["a pull request", "closed already", "hides this phone", "doesn't exist"])
        {
            assert!(l.contains(of), "{l}");
        }
        assert_eq!(said.len(), 4);
    }

    #[test]
    fn a_cut_at_any_call_and_another_run() {
        let whole = {
            let mut f = hub();
            note(&mut f, &[1, 2], true).unwrap();
            f.calls
        };
        for at in 1..=whole {
            for after in [false, true] {
                let mut f = hub();
                f.cut = Some((at, after));
                assert!(note(&mut f, &[1, 2], true).is_err(), "cut at {at}");
                note(&mut f, &[1, 2], true).unwrap();
                assert_eq!(f.issues[&1].comments.len(), 1, "cut at {at}, after: {after}");
                assert_eq!((f.issues[&1].milestone, f.issues[&2].milestone), (Some(2), Some(2)));
                f.written.clear();
                note(&mut f, &[1, 2], true).unwrap();
                assert_eq!(f.written, [""; 0], "a second run writes nothing");
            }
        }
    }

    /// An issue opened again after its release and fixed anew: into the next milestone, and told once more.
    #[test]
    fn an_issue_fixed_a_second_time() {
        let mut f = hub();
        let i = f.issues.get_mut(&1).unwrap();
        i.milestone = Some(1);
        for (who, body) in [
            (OWNER, FIXED),
            (OWNER, "Released in 0.4.6."),
            ("reader", "It's still there."),
        ] {
            i.comments.push((who.to_owned(), body.to_owned()));
        }
        note(&mut f, &[1], true).unwrap();
        note(&mut f, &[1], true).unwrap();
        assert_eq!(f.issues[&1].milestone, Some(2));
        assert_eq!(f.issues[&1].comments.len(), 4);
        // a reader who quotes it has not said it for us
        let mut f = hub();
        f.issues
            .get_mut(&1)
            .unwrap()
            .comments
            .push(("reader".to_owned(), FIXED.to_owned()));
        note(&mut f, &[1], true).unwrap();
        assert_eq!(f.issues[&1].comments.len(), 2);
    }

    #[test]
    fn without_the_milestone_nothing_is_noted() {
        let mut f = hub();
        f.milestones[1].2 = false;
        let e = note(&mut f, &[1], true).unwrap_err().to_string();
        assert!(e.contains("no open milestone is called \"Next release\""), "{e}");
        assert_eq!(f.written, [""; 0]);
    }
}
