// SPDX-License-Identifier: MPL-2.0

//! `release close --version X.Y.Z [--go]`: the issues a release finishes, closed, and their milestone turned from "Next
//! release" into the version's. An issue somebody else wrote is told so by one comment ("Released in X.Y.Z." and the
//! changelog's words); our own is closed without one, as the milestone says the version.
//!
//! [`plan`] only reads, and says what is to do and what does not fit; [`carry_out`] writes. The network may go at any
//! call, and the answer is always to run the command again:
//!
//! - the milestone is renamed first, so what is finished meanwhile goes to the next one;
//! - an issue is read again just before it is written to, is closed first and told last, so one that is closed and not
//!   told is told, and our own that is closed is done;
//! - an issue that is open and was told, or was closed since the release came out, was opened again by somebody: it is
//!   left alone;
//! - the milestone is closed when every issue is done.
//!
//! `gh issue close --comment` writes the comment first, says nothing to an issue closed by hand, and closes a pull
//! request given its number: it is not used.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};

use super::facts::Facts;
use super::hub::{Comment, Github, Issue, Milestone, NEXT, REOPENED, Release};

/// What is to do about an issue of the milestone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Todo {
    /// Open, by somebody else: closed, then told.
    Close,
    /// Open, our own: closed without a word.
    CloseOnly,
    /// Closed, by hand or before a cut, and by somebody else: told.
    Tell,
    /// Closed, and told where somebody else wrote it.
    Nothing,
    /// Left as it is, and why.
    Leave(String),
}

impl Todo {
    /// Whether it writes to the issue.
    fn writes(&self) -> bool {
        matches!(self, Todo::Close | Todo::CloseOnly | Todo::Tell)
    }
}

/// What is to do about `issue` as it stands; its comments and its past are read where they decide.
fn todo(gh: &mut Github<'_>, facts: &Facts, release: &Release, issue: &Issue) -> Result<Todo> {
    let n = issue.number;
    let told = !issue.ours && told(&gh.comments(n)?, &facts.version);
    let reopened = issue.open && issue.reason.as_deref() == Some(REOPENED);
    if (issue.open && told) || (reopened && gh.closed_since(n, &release.published)?) {
        return Ok(Todo::Leave("somebody opened it again after its release".to_owned()));
    }
    if told {
        return Ok(Todo::Nothing);
    }
    if let Some(why) = facts.phones.hides(issue) {
        return Ok(Todo::Leave(format!("{why}; gh issue edit {n} --remove-milestone")));
    }
    Ok(match (issue.open, issue.reason.as_deref()) {
        (true, _) if issue.ours => Todo::CloseOnly,
        (true, _) => Todo::Close,
        (false, None | Some("completed")) if issue.ours => Todo::Nothing,
        (false, None | Some("completed")) => Todo::Tell,
        (false, Some(r)) => Todo::Leave(format!("closed as {}", r.replace('_', " "))),
    })
}

/// Whether a maintainer's comment says the issue is released in `version`: a line that begins so.
pub(super) fn told(comments: &[Comment], version: &str) -> bool {
    let begins = |l: &str| {
        l.trim_start()
            .strip_prefix("Released in ")
            .and_then(|r| r.strip_prefix(version))
            .is_some_and(|r| {
                // 0.4.7 is not 0.4.70, nor 0.4.7.1
                let mut after = r.chars();
                match after.next() {
                    Some('.') => !after.next().is_some_and(|c| c.is_ascii_digit()),
                    Some(c) => !c.is_ascii_alphanumeric() && c != '-',
                    None => true,
                }
            })
    };
    comments.iter().any(|c| c.ours && c.body.lines().any(begins))
}

/// The comment: the version, the changelog's words for the issue, and the Release.
fn words(version: &str, entry: Option<&String>, link: &str) -> String {
    let entry = entry.map_or_else(String::new, |e| format!("\n\n{e}"));
    format!("Released in {version}.{entry}\n\n{link}")
}

/// The milestone the release's issues are in: the version's own where a run before this one renamed it, else "Next
/// release", if it was there when the release came out. Whether it is still to be renamed.
fn milestone_of(all: &[Milestone], version: &str, release: &Release, slug: &str) -> Result<(Milestone, bool)> {
    if let Some(m) = all.iter().find(|m| m.title == version) {
        return Ok((m.clone(), false));
    }
    match all.iter().find(|m| m.title == NEXT) {
        Some(m) if m.created <= release.published => Ok((m.clone(), true)),
        Some(_) => bail!(
            "the milestone \"{NEXT}\" was made after {version} came out, so its issues are a later release's, and none \
             is called {version}"
        ),
        None => bail!(
            "no milestone is called \"{NEXT}\" or {version}: gh api repos/{slug}/milestones -f title=\"{NEXT}\" makes \
             the first"
        ),
    }
}

/// An issue of the milestone, and what is to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    issue: Issue,
    todo: Todo,
}

/// The release's issues as they stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    release: Release,
    milestone: Milestone,
    /// It is "Next release" still.
    rename: bool,
    rows: Vec<Row>,
    /// What does not fit, a line each: for a person to look at, none of it a reason to stop.
    pub(super) look: Vec<String>,
    /// What was named and is no matter of this release, a line each.
    aside: Vec<String>,
}

/// The release `facts` is of as GitHub has it, or why nothing can be closed for it.
pub(super) fn published(gh: &mut Github<'_>, version: &str) -> Result<Release> {
    gh.release(&format!("v{version}"))?.with_context(|| {
        format!("{version} is not released: GitHub has no published Release v{version}, so there is nothing to close")
    })
}

/// What is to do for the release, and what does not fit. Only reads.
pub(super) fn plan(gh: &mut Github<'_>, facts: &Facts, release: Release) -> Result<Plan> {
    let version = &facts.version;
    let (milestone, rename) = milestone_of(&gh.milestones()?, version, &release, gh.slug())?;
    let mut look = facts.unread.clone();
    let mut aside = Vec::new();
    let mut rows = Vec::new();
    let entries = facts.changelog.clone().unwrap_or_default();
    if facts.changelog.is_none() {
        look.push(format!("the changelog has no section for {version}"));
    }
    let since = facts.since.as_deref().unwrap_or("the first commit");

    let held = gh.in_milestone(milestone.number)?;
    let numbers: BTreeSet<u64> = held.iter().map(|i| i.number).collect();
    for issue in held {
        let n = issue.number;
        if issue.pull {
            aside.push(format!("#{n} is a pull request: left alone"));
            continue;
        }
        let todo = todo(gh, facts, &release, &issue)?;
        if todo.writes() {
            if !facts.work.named.contains_key(&n) {
                look.push(format!(
                    "#{n} is in the milestone, but no commit since {since} names it"
                ));
            }
            if facts.changelog.is_some() && !entries.contains_key(&n) {
                let so = if issue.ours {
                    ""
                } else {
                    ", so its comment has no more than the version"
                };
                look.push(format!("#{n}: the changelog doesn't name it{so}"));
            }
            if let Some(c) = facts.work.reverted.get(&n) {
                look.push(format!("#{n}: its commit {c} was reverted"));
            }
            if let Some(phone) = facts.phones.mentions(&issue) {
                look.push(format!("#{n} names the {phone}, which the public app hides"));
            }
        }
        rows.push(Row { issue, todo });
    }

    let named: BTreeSet<u64> = facts.work.named.keys().chain(entries.keys()).copied().collect();
    let mut before = Vec::new();
    for n in named.difference(&numbers).copied() {
        let commits = facts.work.named.get(&n);
        let by = match commits.map(|c| (c.len(), c.first())) {
            Some((1, Some(c))) => format!("the commit {c} names it"),
            Some((many, Some(c))) => format!("{many} commits name it, {c} the first"),
            _ => "the changelog names it".to_owned(),
        };
        match gh.issue(n)? {
            None => look.push(format!("#{n} doesn't exist: {by}")),
            // the changelog thanks a contributor by the pull request's number
            Some(i) if i.pull && commits.is_none() => {}
            Some(i) if i.pull => look.push(format!("#{n} is a pull request, no issue: {by}")),
            Some(i) if !i.open => before.push(format!("#{n}")),
            Some(i) => match facts.phones.hides(&i) {
                Some(why) => aside.push(format!("#{n} {} stays open: {why}", i.title)),
                None => look.push(format!("#{n} {} is open and not in the milestone: {by}", i.title)),
            },
        }
    }
    if !before.is_empty() {
        aside.push(format!("closed before, and not in the milestone: {}", before.join(" ")));
    }
    for (n, c) in &facts.work.bare {
        look.push(format!("the assets' commit {c} names #{n} without its repository"));
    }
    Ok(Plan {
        release,
        milestone,
        rename,
        rows,
        look,
        aside,
    })
}

impl Plan {
    /// The plan in words, a line each.
    pub(super) fn said(&self, facts: &Facts) -> Vec<String> {
        let version = &facts.version;
        let mut out = vec![format!(
            "{version} is public: {}. Its issues are in the milestone \"{}\", {} of them.",
            self.release.link,
            self.milestone.title,
            self.rows.len()
        )];
        for r in &self.rows {
            let (n, title) = (r.issue.number, &r.issue.title);
            let words = || {
                let entry = facts.changelog.as_ref().and_then(|c| c.get(&n));
                words(version, entry, &self.release.link).replace("\n\n", " / ")
            };
            out.push(match &r.todo {
                Todo::Close => format!("  close, then comment  #{n} {title}: \"{}\"", words()),
                Todo::CloseOnly => format!("  close, no comment    #{n} {title}"),
                Todo::Tell => format!("  comment (is closed)  #{n} {title}: \"{}\"", words()),
                Todo::Nothing => format!("  done already         #{n} {title}"),
                Todo::Leave(why) => format!("  left alone           #{n} {title}: {why}"),
            });
        }
        if self.rename {
            out.push(format!(
                "  the milestone becomes \"{version}\", a new \"{NEXT}\" is made"
            ));
        }
        if self.milestone.open {
            out.push(format!("  the milestone \"{version}\" is closed at the end"));
        }
        out.extend(self.aside.iter().map(|a| format!("  {a}")));
        if !self.look.is_empty() {
            out.push("Look at these first:".to_owned());
            out.extend(self.look.iter().map(|l| format!("  {l}")));
        }
        out
    }
}

/// The plan carried out, each write said as it is done. An error leaves the rest undone: another run goes on from
/// there.
pub(super) fn carry_out(gh: &mut Github<'_>, facts: &Facts, plan: &Plan, say: &mut dyn FnMut(String)) -> Result<()> {
    let version = &facts.version;
    let m = plan.milestone.number;
    if plan.rename {
        gh.rename_milestone(m, version, &format!("Released in {version}: {}", plan.release.link))
            .context("the milestone's new name")?;
        say(format!("the milestone \"{NEXT}\" is called \"{version}\" now"));
    }
    match gh.milestones()?.iter().find(|x| x.title == NEXT) {
        None => {
            gh.make_next().with_context(|| format!("a new milestone \"{NEXT}\""))?;
            say(format!("a new milestone \"{NEXT}\" is made"));
        }
        Some(x) if !x.open => {
            gh.open_milestone(x.number, true)
                .with_context(|| format!("the milestone \"{NEXT}\" opened"))?;
            say(format!("the milestone \"{NEXT}\" is open again"));
        }
        Some(_) => {}
    }
    for r in plan.rows.iter().filter(|r| r.todo.writes()) {
        let n = r.issue.number;
        one(gh, facts, plan, n, say).with_context(|| format!("#{n}"))?;
    }
    if plan.milestone.open {
        gh.open_milestone(m, false).context("the milestone closed")?;
        say(format!("the milestone \"{version}\" is closed"));
    }
    Ok(())
}

/// The issue `n` read again, then closed and told as it now stands.
fn one(gh: &mut Github<'_>, facts: &Facts, plan: &Plan, n: u64, say: &mut dyn FnMut(String)) -> Result<()> {
    let version = &facts.version;
    let now = gh.issue(n)?.context("it is gone")?;
    if now.milestone != Some(plan.milestone.number) {
        say(format!("#{n} was taken out of the milestone meanwhile: left alone"));
        return Ok(());
    }
    let text = words(
        version,
        facts.changelog.as_ref().and_then(|c| c.get(&n)),
        &plan.release.link,
    );
    match todo(gh, facts, &plan.release, &now)? {
        Todo::Close => {
            gh.close(n)?;
            gh.comment(n, &text).context("closed, but not told")?;
            say(format!("#{n} is closed and told"));
        }
        Todo::CloseOnly => {
            gh.close(n)?;
            say(format!("#{n} is closed"));
        }
        Todo::Tell => {
            gh.comment(n, &text)?;
            say(format!("#{n} is told (it was closed)"));
        }
        Todo::Nothing => say(format!("#{n} is done already")),
        Todo::Leave(why) => say(format!("#{n} is left alone: {why}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::facts::{Work, tests::phones};
    use super::super::hub::fake::{Fake, OWNER, SLUG};
    use super::*;

    const V: &str = "0.4.7";

    fn facts() -> Facts {
        Facts {
            version: V.to_owned(),
            since: Some("v0.4.6".to_owned()),
            work: Work {
                named: BTreeMap::from([
                    (1, vec!["a1".to_owned(), "a2".to_owned()]),
                    (2, vec!["a3".to_owned()]),
                    (5, vec!["a5".to_owned()]),
                ]),
                ..Work::default()
            },
            changelog: Some(BTreeMap::from([
                (1, "The first works.".to_owned()),
                (2, "The second works.".to_owned()),
                (5, "The fifth works.".to_owned()),
            ])),
            phones: phones("{}"),
            unread: Vec::new(),
        }
    }

    /// The milestone "Next release" with a reader's open issue (1), a reader's closed by hand (2), a pull request (3),
    /// one closed as not planned (4), an open one of our own (5), a phone the public app hides (6), one of our own
    /// closed by hand (20); and an issue in no milestone (7).
    fn hub() -> Fake {
        let mut f = Fake::default();
        f.milestones
            .push((1, NEXT.to_owned(), true, "2026-12-22T10:00:00Z".to_owned()));
        f.releases.insert("v0.4.7".to_owned(), false);
        f.add(1, "reader", Some(1));
        f.add(2, "reader", Some(1)).state = "completed".to_owned();
        f.add(3, "reader", Some(1)).pull = true;
        f.add(4, "reader", Some(1)).state = "not_planned".to_owned();
        f.add(5, OWNER, Some(1));
        let hidden = f.add(6, OWNER, Some(1));
        (hidden.title, hidden.phone) = ("Phone 9999 (ZZ-99)".to_owned(), true);
        f.add(7, "reader", None);
        f.add(20, OWNER, Some(1)).state = "completed".to_owned();
        f
    }

    /// The whole command against `f`: what it said, or where it stopped.
    fn run(f: &mut Fake, facts: &Facts) -> Result<Vec<String>> {
        let mut gh = Github::new(f, SLUG);
        let release = published(&mut gh, &facts.version)?;
        let plan = plan(&mut gh, facts, release)?;
        let mut said = Vec::new();
        carry_out(&mut gh, facts, &plan, &mut |l| said.push(l))?;
        Ok(said)
    }

    fn planned(f: &mut Fake, facts: &Facts) -> Result<Plan> {
        let mut gh = Github::new(f, SLUG);
        let release = published(&mut gh, &facts.version)?;
        plan(&mut gh, facts, release)
    }

    fn refusal(r: Result<impl std::fmt::Debug>) -> String {
        format!("{:#}", r.unwrap_err())
    }

    /// How a `Fake` is once the release is closed: what each issue is, and how many comments it has.
    fn state(f: &Fake) -> Vec<(u64, String, usize)> {
        f.issues
            .iter()
            .map(|(n, i)| (*n, i.state.clone(), i.comments.len()))
            .collect()
    }

    fn done() -> Vec<(u64, String, usize)> {
        [
            (1, "completed", 1),
            (2, "completed", 1),
            (3, "open", 0),
            (4, "not_planned", 0),
            (5, "completed", 0),
            (6, "open", 0),
            (7, "open", 0),
            (20, "completed", 0),
        ]
        .map(|(n, s, c)| (n, s.to_owned(), c))
        .to_vec()
    }

    fn titles(f: &Fake) -> Vec<(&str, bool)> {
        f.milestones.iter().map(|m| (m.1.as_str(), m.2)).collect()
    }

    #[test]
    fn the_plan_only_reads() {
        let mut f = hub();
        let p = planned(&mut f, &facts()).unwrap();
        assert_eq!(f.written, [""; 0]);
        let todo: Vec<(u64, &Todo)> = p.rows.iter().map(|r| (r.issue.number, &r.todo)).collect();
        assert_eq!(todo[0], (1, &Todo::Close));
        assert_eq!(todo[1], (2, &Todo::Tell));
        assert_eq!(todo[2], (4, &Todo::Leave("closed as not planned".to_owned())));
        assert_eq!(todo[3], (5, &Todo::CloseOnly));
        assert!(
            matches!(todo[4], (6, Todo::Leave(why)) if why.contains("hides this phone") && why.contains("--remove-milestone"))
        );
        assert_eq!(todo[5], (20, &Todo::Nothing));
        assert_eq!(todo.len(), 6, "the pull request is none of them");
        assert_eq!(p.look, [""; 0]);
        let said = p.said(&facts()).join("\n");
        assert!(said.contains("close, then comment  #1 The issue 1: \"Released in 0.4.7. / The first works. / https"));
        assert!(said.contains("close, no comment    #5 The issue 5\n"));
        assert!(said.contains("the milestone becomes \"0.4.7\""));
        assert!(!said.contains("Look at these"));
    }

    #[test]
    fn a_run_closes_tells_and_leaves() {
        let mut f = hub();
        run(&mut f, &facts()).unwrap();
        assert_eq!(state(&f), done());
        assert_eq!(titles(&f), [(V, false), (NEXT, true)]);
        assert_eq!(
            f.issues[&1].comments[0].1,
            "Released in 0.4.7.\n\nThe first works.\n\nhttps://example.org/v0.4.7"
        );
        // closed first, told last
        let of_1: Vec<&String> = f.written.iter().filter(|w| w.contains("issues/1")).collect();
        assert!(
            of_1.len() == 2 && of_1[0].starts_with("PATCH") && of_1[1].starts_with("POST"),
            "{of_1:?}"
        );
    }

    /// Only somebody else's issue is told: ours is closed in silence, and one of ours that is closed is not touched.
    #[test]
    fn our_own_issues_are_closed_without_a_comment() {
        let mut f = hub();
        run(&mut f, &facts()).unwrap();
        // the calls that write to the issue `n`, by their method
        let of = |n: u64| -> Vec<&str> {
            let places = [format!("issues/{n}"), format!("issues/{n}/comments")];
            let calls = f.written.iter().map(|w| w.split(' ').collect::<Vec<_>>());
            calls
                .filter(|w| places.iter().any(|p| p == w[1]))
                .map(|w| w[0])
                .collect()
        };
        assert_eq!(of(1), ["PATCH", "POST"], "a reader's");
        assert_eq!(of(2), ["POST"], "a reader's, closed by hand");
        assert_eq!(of(5), ["PATCH"], "ours");
        assert_eq!(of(20), [""; 0], "ours, closed by hand");
    }

    /// The network gone at any call, its work done or not: the command run again until it ends well leaves what one
    /// whole run leaves, no issue told twice.
    #[test]
    fn a_cut_at_any_call_and_another_run() {
        let whole = {
            let mut f = hub();
            run(&mut f, &facts()).unwrap();
            f.calls
        };
        assert!(whole > 15, "{whole}");
        for at in 1..=whole {
            for after in [false, true] {
                let mut f = hub();
                f.cut = Some((at, after));
                assert!(run(&mut f, &facts()).is_err(), "cut at {at}");
                run(&mut f, &facts()).unwrap();
                assert_eq!(state(&f), done(), "cut at {at}, after: {after}");
                assert_eq!(titles(&f), [(V, false), (NEXT, true)], "cut at {at}, after: {after}");
            }
        }
    }

    #[test]
    fn a_second_run_writes_nothing() {
        let mut f = hub();
        run(&mut f, &facts()).unwrap();
        f.written.clear();
        assert_eq!(run(&mut f, &facts()).unwrap(), [""; 0]);
        assert_eq!(f.written, [""; 0]);
    }

    /// A reader's (1), and our own (5), which no comment tells of.
    #[test]
    fn an_issue_opened_again_is_left_alone() {
        for (n, comments) in [(1, 1), (5, 0)] {
            let mut f = hub();
            run(&mut f, &facts()).unwrap();
            f.issues.get_mut(&n).unwrap().state = REOPENED.to_owned();
            f.written.clear();
            let p = planned(&mut f, &facts()).unwrap();
            let left = format!("left alone           #{n} ");
            assert!(
                p.said(&facts())
                    .iter()
                    .any(|l| l.contains(&left) && l.contains("opened it again")),
                "#{n}"
            );
            run(&mut f, &facts()).unwrap();
            assert_eq!(f.written, [""; 0], "#{n}");
            assert_eq!(f.issues[&n].comments.len(), comments);
        }
    }

    /// Closed for an older release, opened again and fixed anew: this release closes it as any other.
    #[test]
    fn an_issue_opened_again_before_the_release_is_closed() {
        let mut f = hub();
        for n in [1, 5] {
            let i = f.issues.get_mut(&n).unwrap();
            i.state = REOPENED.to_owned();
            i.closed.push("2026-12-20T12:35:06Z".to_owned());
        }
        run(&mut f, &facts()).unwrap();
        assert_eq!(state(&f), done());
        f.written.clear();
        run(&mut f, &facts()).unwrap();
        assert_eq!(f.written, [""; 0]);
    }

    /// Somebody writes, closes or takes an issue out between the plan and its carrying out: what counts is how it is
    /// then.
    #[test]
    fn an_issue_is_read_again_before_it_is_written_to() {
        let mut f = hub();
        let p = planned(&mut f, &facts()).unwrap();
        f.issues.get_mut(&1).unwrap().state = "not_planned".to_owned();
        f.issues.get_mut(&5).unwrap().milestone = None;
        let mut said = Vec::new();
        carry_out(&mut Github::new(&mut f, SLUG), &facts(), &p, &mut |l| said.push(l)).unwrap();
        assert_eq!(f.issues[&1].comments.len(), 0);
        assert_eq!((f.issues[&5].state.as_str(), f.issues[&5].comments.len()), ("open", 0));
        assert_eq!(f.issues[&2].comments.len(), 1);
    }

    #[test]
    fn a_release_that_is_not_public_closes_nothing() {
        let mut f = hub();
        f.releases.clear();
        assert!(refusal(run(&mut f, &facts())).contains("0.4.7 is not released"));
        f.releases.insert("v0.4.7".to_owned(), true);
        assert!(
            refusal(run(&mut f, &facts())).contains("0.4.7 is not released"),
            "a draft"
        );
        assert_eq!(f.written, [""; 0]);
    }

    /// "Next release" made after a release came out holds a later one's issues: an old version typed by mistake closes
    /// none of them.
    #[test]
    fn an_older_releases_milestone_is_not_the_next_one() {
        let mut f = hub();
        f.milestones[0].3 = "2026-12-30T10:00:00Z".to_owned();
        assert!(refusal(run(&mut f, &facts())).contains("made after 0.4.7 came out"));
        f.milestones.clear();
        assert!(refusal(run(&mut f, &facts())).contains("gh api repos/owner/ngfxe/milestones"));
        assert_eq!(f.written, [""; 0]);
    }

    #[test]
    fn what_does_not_fit_is_said() {
        let mut f = hub();
        f.add(8, "reader", None).state = "completed".to_owned();
        f.add(9, "reader", None).pull = true;
        f.add(10, "reader", None).pull = true;
        let hidden = f.add(11, OWNER, None);
        (hidden.title, hidden.phone) = ("Phone 9999 (ZZ-99)".to_owned(), true);
        f.add(12, "reader", Some(1)).title = "The 9999 is silent".to_owned();
        let mut facts = facts();
        for n in [7, 8, 9, 11, 13] {
            facts.work.named.insert(n, vec!["c1".to_owned()]);
        }
        facts.work.named.remove(&5);
        facts.work.reverted.insert(1, "a2".to_owned());
        facts.work.bare.push((3, "b2".to_owned()));
        facts.changelog.as_mut().unwrap().insert(10, "Thanks (#10).".to_owned());
        for n in [1, 5] {
            facts.changelog.as_mut().unwrap().remove(&n);
        }
        let p = planned(&mut f, &facts).unwrap();
        assert_eq!(
            p.look,
            [
                "#1: the changelog doesn't name it, so its comment has no more than the version",
                "#1: its commit a2 was reverted",
                "#5 is in the milestone, but no commit since v0.4.6 names it",
                "#5: the changelog doesn't name it",
                "#12 is in the milestone, but no commit since v0.4.6 names it",
                "#12: the changelog doesn't name it, so its comment has no more than the version",
                "#12 names the Phone 9999, which the public app hides",
                "#7 The issue 7 is open and not in the milestone: the commit c1 names it",
                "#9 is a pull request, no issue: the commit c1 names it",
                "#13 doesn't exist: the commit c1 names it",
                "the assets' commit b2 names #3 without its repository",
            ]
        );
        assert_eq!(
            p.aside,
            [
                "#3 is a pull request: left alone",
                "#11 Phone 9999 (ZZ-99) stays open: the public app hides this phone (models.early is off there)",
                "closed before, and not in the milestone: #8",
            ]
        );
        facts.changelog = None;
        assert!(planned(&mut f, &facts).unwrap().look[0].contains("no section for 0.4.7"));
        // with the flag on for prod, the phone is closed as any other issue
        facts.phones = phones(r#"{"flags": {"models.early": true}}"#);
        let p = planned(&mut f, &facts).unwrap();
        assert_eq!(
            p.rows.iter().find(|r| r.issue.number == 6).unwrap().todo,
            Todo::CloseOnly
        );
    }

    #[test]
    fn the_comment_is_a_maintainers_line() {
        let c = |ours, body: &str| {
            told(
                &[Comment {
                    ours,
                    body: body.to_owned(),
                }],
                V,
            )
        };
        for yes in [
            "Released in 0.4.7.",
            "Thanks.\r\n\r\nReleased in 0.4.7",
            "Released in 0.4.7, at last",
        ] {
            assert!(c(true, yes), "{yes}");
        }
        assert!(!c(false, "Released in 0.4.7."), "a reader's own words");
        for no in [
            "Released in 0.4.70.",
            "Released in 0.4.7.1.",
            "Released in 0.4.7-dev.3",
            "Released in 0.4.6.",
            "It will be Released in 0.4.7.",
            "> Released in 0.4.7.",
        ] {
            assert!(!c(true, no), "{no}");
        }
    }
}
