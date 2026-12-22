// SPDX-License-Identifier: MPL-2.0

//! `check-commits`: the messages of new commits held to the rules of `CONTRIBUTING.md#commits-and-issues`
//! ([`message::judge`]).
//!
//! | Asked | The commits | A refusal |
//! |---|---|---|
//! | `check-commits` | the branch's: `HEAD` without `main` and `origin/main` (`--base REV`: without REV; `--head REV`: REV's) | exit 1 |
//! | `--message FILE` | none: the message in FILE, before it is committed (a squash's) | exit 1 |
//! | `--push URL` (the pre-push hook, git's lines on stdin) | those a push adds to ngfxe's own main | the push |
//! | the gate's first step ([`of_the_gate`]) | the branch's | a warning: the run's result is the same |
//!
//! Only a push to ngfxe's own main is refused, told by the remote's address ([`is_ngfxe`]): a contributor works on the
//! main of a fork, and their commits land as one, whose message a maintainer writes.
//!
//! What is on main already is left out of every range, since nobody can mend it. Where the branch moves a submodule's
//! pointer, the submodule's new commits are held to the closing words and the issue line. A checkout with no main (the
//! Linux leg's copy) has nothing to check.

pub(crate) mod message;

use std::path::Path;

use anyhow::{Context, Result, bail};
use message::{Finding, Home, Level, Way};

use crate::util::args::value;
use crate::util::process::git_capture_in;
use crate::util::report::{Print as _, Report};
use crate::util::repos::{REQUIRED_SUBMODULES, Repos};

const USAGE: &str = "usage: cargo xtask check-commits [--base REV] [--head REV] | check-commits --message FILE | check-commits --push URL";

/// The branch a push is held for.
const MAIN: &str = "refs/heads/main";

/// A commit as `git log` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Commit {
    pub(crate) hash: String,
    pub(crate) parents: usize,
    pub(crate) message: String,
}

/// A commit's id as the check prints it.
pub(crate) fn short(hash: &str) -> &str {
    hash.get(..10).unwrap_or(hash)
}

/// The commits `range` names in the repository at `dir`, oldest first.
pub(crate) fn read(dir: &Path, range: &[String]) -> Result<Vec<Commit>> {
    let mut args = vec![
        "-c",
        "log.showSignature=false",
        "log",
        "-z",
        "--reverse",
        "--format=%H%x01%P%x01%B",
    ];
    args.extend(range.iter().map(String::as_str));
    args.push("--");
    git_capture_in(dir, &args)?
        .split('\0')
        .filter(|r| !r.trim().is_empty())
        .map(|r| {
            let mut f = r.splitn(3, '\u{1}');
            let (Some(hash), Some(parents), Some(message)) = (f.next(), f.next(), f.next()) else {
                bail!("git log gave a commit without its three fields");
            };
            Ok(Commit {
                hash: hash.trim().to_owned(),
                parents: parents.split_whitespace().count(),
                message: message.to_owned(),
            })
        })
        .collect()
}

/// The commit `rev` names in the repository at `dir`, where it is there.
fn commit(dir: &Path, rev: &str) -> Option<String> {
    let c = git_capture_in(dir, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).ok()?;
    Some(c.trim().to_owned())
}

/// What a check looked at and found.
#[derive(Debug, Default)]
pub(crate) struct Judged {
    /// The commits read.
    commits: usize,
    /// Those of them in a submodule.
    elsewhere: usize,
    /// The refused commits, a text each: the commit, what is wrong with it, and the way out.
    refused: Vec<String>,
    /// The warnings, a line each.
    warned: Vec<String>,
    /// What was not read, and why.
    notes: Vec<String>,
}

impl Judged {
    /// One commit's findings added: its refusals as one text, its warnings a line each.
    fn add(&mut self, c: &Commit, home: Home, at: Option<&str>) {
        self.commits += 1;
        self.elsewhere += usize::from(at.is_some());
        let found = message::judge(&c.message, Some(c.parents), home);
        let id = short(&c.hash);
        let place = at.map_or_else(String::new, |at| format!("{at} "));
        let subject = c.message.lines().next().unwrap_or_default().trim_end();
        let of = |level| -> Vec<&Finding> { found.iter().filter(|f| f.level == level).collect() };
        let refused = of(Level::Refuse);
        if let Some(way) = refused.iter().map(|f| f.way).max() {
            let mut text = format!("{place}{id} \"{subject}\"");
            for f in &refused {
                text.push_str(&format!("\n    {}", f.text));
            }
            text.push_str(&format!("\n    the way out: {}", way_out(way, id, at)));
            self.refused.push(text);
        }
        for f in of(Level::Warn) {
            self.warned.push(format!("{place}{id} {}", f.text));
        }
    }

    /// The check's report: a finding a refused commit, a note a warning.
    fn report(self, name: &str) -> Report {
        let mut r = Report::new(name);
        for n in self.notes {
            r.note(n);
        }
        for w in self.warned {
            r.note(format!("warning: {w}"));
        }
        let of_them = match self.elsewhere {
            0 => String::new(),
            n => format!(", {n} of them in the submodules"),
        };
        r.note(format!("{} read{of_them}", counted(self.commits)));
        for x in self.refused {
            r.fail(x);
        }
        r
    }

    /// Whether main would refuse one of them, said in a line; `None` where it takes them all.
    fn would_be_refused(&self) -> Option<String> {
        (!self.refused.is_empty()).then(|| {
            format!(
                "main would refuse {} of {} for the message (`cargo xtask check-commits`)",
                self.refused.len(),
                counted(self.commits)
            )
        })
    }
}

/// `n` commits, in words.
fn counted(n: usize) -> String {
    format!("{n} commit{}", if n == 1 { "" } else { "s" })
}

/// How the commit `id` is mended: in the submodule `at`, its pointer then moves too.
fn way_out(way: Way, id: &str, at: Option<&str>) -> String {
    let reword = format!("git history reword --update-refs=head {id}");
    match (way, at) {
        (Way::Reword, None) => format!("{reword}, no new gate needed"),
        (Way::Reword, Some(at)) => format!("{reword} in {at}, then the commit that moves the pointer anew"),
        (Way::Fold, _) => "git rebase --autosquash main, then the gate again".to_owned(),
        (Way::Rebase, _) => "git rebase main instead of a merge, then the gate again".to_owned(),
    }
}

/// The refs of main that are here: what is on them is no new commit.
fn mains(root: &Path) -> Vec<String> {
    ["refs/heads/main", "refs/remotes/origin/main"]
        .into_iter()
        .filter(|r| commit(root, r).is_some())
        .map(str::to_owned)
        .collect()
}

/// The commits of `head` that none of `without` has, judged; and those of a submodule whose pointer moved between.
fn judge_range(root: &Path, head: &str, without: &[String]) -> Result<Judged> {
    let mut j = Judged::default();
    let mut range = vec![head.to_owned(), "--not".to_owned()];
    range.extend(without.iter().cloned());
    for c in read(root, &range)? {
        j.add(&c, Home::Ngfxe, None);
    }
    if j.commits == 0 {
        return Ok(j);
    }
    for (at, _, _) in REQUIRED_SUBMODULES {
        let Some(new) = pointer(root, head, at) else { continue };
        let old: Vec<String> = without
            .iter()
            .filter_map(|w| git_capture_in(root, &["merge-base", head, w]).ok())
            .filter_map(|b| pointer(root, b.trim(), at))
            .collect();
        if old.is_empty() || old.contains(&new) {
            continue;
        }
        let dir = root.join(at);
        if commit(&dir, &new).is_none() {
            j.notes.push(format!(
                "{at} moves to {}, which is not in this checkout: its commits are not read",
                short(&new)
            ));
            continue;
        }
        let mut range = vec![new, "--not".to_owned()];
        range.extend(old.into_iter().filter(|o| commit(&dir, o).is_some()));
        range.extend(mains(&dir));
        for c in read(&dir, &range)? {
            j.add(&c, Home::Submodule, Some(at));
        }
    }
    Ok(j)
}

/// The commit the submodule at `at` is pinned to in `rev`.
pub(crate) fn pointer(root: &Path, rev: &str, at: &str) -> Option<String> {
    let line = git_capture_in(root, &["ls-tree", rev, "--", at]).ok()?;
    let mut f = line.split_whitespace();
    (f.next()? == crate::util::tree::GITLINK_MODE).then_some(())?;
    f.nth(1).map(str::to_owned)
}

/// The branch's new commits judged; `None` where there is no main to tell them by.
fn judge_branch(root: &Path) -> Result<Option<Judged>> {
    let mains = mains(root);
    if mains.is_empty() || commit(root, "HEAD").is_none() {
        return Ok(None);
    }
    judge_range(root, "HEAD", &mains).map(Some)
}

/// The gate's first step: each finding printed as a warning, and the note beside the step. Never a failure: the
/// message is mended without another run, and a contributor's is a maintainer's to write.
pub(crate) fn of_the_gate(root: &Path) -> String {
    let j = match judge_branch(root) {
        Ok(Some(j)) => j,
        Ok(None) => return "no main to tell the new commits by: nothing to check".to_owned(),
        Err(e) => return format!("warning: the commits could not be read ({e:#})"),
    };
    for line in j.refused.iter().chain(&j.warned) {
        println!("  warning {line}");
    }
    match j.would_be_refused() {
        Some(w) => format!("warning: {w}; a pull request may stay as it is: its message is written as it lands"),
        None => counted(j.commits),
    }
}

/// The gate's warning said again at the run's end, where main would refuse a commit.
pub(crate) fn again(root: &Path) -> Option<String> {
    judge_branch(root).ok().flatten()?.would_be_refused()
}

/// Whether `address`, a remote's, is the repository `url` (`https://github.com/owner/name`): by its last two names,
/// whatever the way there (https, ssh, a host's alias in an ssh configuration).
fn is_ngfxe(address: &str, url: &str) -> bool {
    let names = |a: &str| -> Option<(String, String)> {
        let a = a.trim().trim_end_matches('/').to_ascii_lowercase();
        let a = a.strip_suffix(".git").unwrap_or(&a);
        let mut it = a.rsplit(['/', ':']);
        let (name, owner) = (it.next()?, it.next()?);
        (!name.is_empty() && !owner.is_empty()).then(|| (owner.to_owned(), name.to_owned()))
    };
    names(url).is_some_and(|ours| names(address) == Some(ours))
}

/// The pushes to main among the lines git hands the pre-push hook (`<local ref> <local id> <remote ref> <remote id>`):
/// the new commit and the one it replaces (`None`: main is new). A deletion pushes nothing.
fn to_main(lines: &str) -> Vec<(String, Option<String>)> {
    let none = |id: &str| id.bytes().all(|b| b == b'0');
    lines
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let &[_, new, MAIN, old] = f.as_slice() else {
                return None;
            };
            (!none(new)).then(|| (new.to_owned(), (!none(old)).then(|| old.to_owned())))
        })
        .collect()
}

/// `check-commits --push URL`: the commits a push adds to ngfxe's own main; any other push is not held.
fn push(root: &Path, address: &str, lines: &str) -> Result<Report> {
    const NAME: &str = "check-commits --push";
    let repos = Repos::of(root);
    let ours = repos.all.first().context("Cargo.toml names no `repository`")?;
    let pushes = to_main(lines);
    if pushes.is_empty() || !is_ngfxe(address, &ours.url) {
        let mut r = Report::new(NAME);
        r.note("not a push to ngfxe's own main: its messages are not held to the rules");
        return Ok(r);
    }
    let mut all = Report::new(NAME);
    for (new, old) in pushes {
        let without = old.map_or_else(|| vec!["--remotes".to_owned()], |o| vec![o]);
        all.absorb(judge_range(root, &new, &without)?.report(NAME));
    }
    Ok(all)
}

/// `cargo xtask check-commits …`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    const NAME: &str = "check-commits";
    let given = |name: &str| -> Result<Option<&str>> {
        match (crate::util::args::has(rest, name), value(rest, name)) {
            (false, _) => Ok(None),
            (true, Some(v)) if !v.is_empty() && !v.starts_with("--") => Ok(Some(v)),
            (true, _) => bail!("{NAME}: {name} needs its value\n{USAGE}"),
        }
    };
    let (base, head, file, address) = (
        given("--base")?,
        given("--head")?,
        given("--message")?,
        given("--push")?,
    );
    let options = [base, head, file, address].into_iter().flatten().count();
    if rest.len() != options * 2 || (options > 1 && (file.is_some() || address.is_some())) {
        bail!("{USAGE}");
    }
    if let Some(file) = file {
        let text = std::fs::read_to_string(file).with_context(|| file.to_owned())?;
        let mut r = Report::new(NAME);
        for f in message::judge(&text, None, Home::Ngfxe) {
            match f.level {
                Level::Refuse => r.fail(f.text),
                Level::Warn => r.note(format!("warning: {}", f.text)),
            }
        }
        return Ok(r.print());
    }
    if let Some(address) = address {
        let mut lines = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut lines)?;
        return Ok(push(root, address, &lines)?.print());
    }
    let head = head.unwrap_or("HEAD");
    let without = match base {
        Some(b) => vec![b.to_owned()],
        None => mains(root),
    };
    for rev in without.iter().map(String::as_str).chain([head]) {
        if commit(root, rev).is_none() {
            bail!("{NAME}: `{rev}` names no commit");
        }
    }
    if without.is_empty() {
        let mut r = Report::new(NAME);
        r.note("no main to tell the new commits by: nothing to check (--base REV names one)");
        return Ok(r.print());
    }
    Ok(judge_range(root, head, &without)?.report(NAME).print())
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::scratch::TempDir;

    use super::*;

    const OURS: &str = "https://github.com/defteame/ngfxe";
    const ZERO: &str = "0000000000000000000000000000000000000000";
    const ASSETS: &str = REQUIRED_SUBMODULES[0].0;

    #[test]
    fn ngfxe_is_told_by_the_last_two_names_of_the_address() {
        for ours in [
            "https://github.com/defteame/ngfxe",
            "https://github.com/defteame/ngfxe.git",
            "https://github.com/Defteame/ngfxe/",
            "https://token@github.com/defteame/ngfxe.git",
            "git@github.com:defteame/ngfxe.git",
            "ssh://git@github.com/defteame/ngfxe.git",
            "ssh://git@ssh.github.com:443/defteame/ngfxe.git",
            "work:defteame/ngfxe.git",
        ] {
            assert!(is_ngfxe(ours, OURS), "{ours}");
        }
        for other in [
            "https://github.com/reader/ngfxe.git",
            "git@github.com:reader/ngfxe.git",
            "https://github.com/defteame/ngfxe-assets.git",
            "https://github.com/defteame/other",
            "../backup/ngfxe.git",
            "C:/backup/ngfxe.git",
            "ngfxe",
            "",
        ] {
            assert!(!is_ngfxe(other, OURS), "{other}");
        }
        assert!(!is_ngfxe("", ""));
    }

    #[test]
    fn a_push_to_main_is_picked_out_of_gits_lines() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let lines = format!(
            "refs/heads/work {a} refs/heads/main {b}\n\
             HEAD {a} refs/heads/main {ZERO}\n\
             (delete) {ZERO} refs/heads/main {b}\n\
             refs/heads/main {a} refs/heads/other {b}\n\
             refs/heads/main {a} refs/heads/main-2 {b}\n\
             refs/tags/v0.4.7 {a} refs/tags/v0.4.7 {ZERO}\n"
        );
        assert_eq!(to_main(&lines), [(a.clone(), Some(b)), (a, None)]);
        assert_eq!(to_main(""), []);
    }

    #[test]
    fn a_way_out_names_the_commit_and_whether_the_gate_runs_again() {
        let reword = way_out(Way::Reword, "0123456789", None);
        assert!(
            reword.contains("--update-refs=head 0123456789") && reword.contains("no new gate"),
            "{reword}"
        );
        assert!(way_out(Way::Reword, "0123456789", Some(ASSETS)).contains(&format!("in {ASSETS}")));
        for way in [Way::Fold, Way::Rebase] {
            assert!(way_out(way, "0123456789", None).contains("the gate again"));
        }
    }

    /// A repository in a scratch folder.
    struct Scratch(TempDir);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let s = Scratch(TempDir::new(name).unwrap());
            std::fs::create_dir_all(s.root()).unwrap();
            git(s.root(), &["init", "-q", "-b", "main"]);
            std::fs::write(s.root().join("Cargo.toml"), format!("repository = \"{OURS}\"\n")).unwrap();
            git(s.root(), &["add", "."]);
            s.commit("web: the first");
            s
        }

        fn root(&self) -> &Path {
            self.0.path()
        }

        /// An empty commit of `message`; its id.
        fn commit(&self, message: &str) -> String {
            empty(self.root(), message)
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let mut all = vec![
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.org",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=",
        ];
        all.extend(args);
        git_capture_in(dir, &all).unwrap();
    }

    fn empty(dir: &Path, message: &str) -> String {
        git(
            dir,
            &["commit", "-q", "--allow-empty", "--cleanup=verbatim", "-m", message],
        );
        commit(dir, "HEAD").unwrap()
    }

    #[test]
    fn the_new_commits_of_a_branch_are_read_and_mains_are_not() {
        let s = Scratch::new("commits-range");
        s.commit("a subject of main's that no rule would take.");
        assert_eq!(judge_branch(s.root()).unwrap().unwrap().commits, 0);
        assert_eq!(of_the_gate(s.root()), "0 commits");
        assert_eq!(again(s.root()), None);

        git(s.root(), &["switch", "-q", "-c", "work"]);
        s.commit("uem: the first of two\n\nIts body.\n\nIssue: #114");
        let bad = s.commit("uem: the second of two\n\nThis fixes #114.");
        let j = judge_branch(s.root()).unwrap().unwrap();
        assert_eq!((j.commits, j.refused.len()), (2, 1), "{j:?}");
        assert!(
            j.refused[0].starts_with(&format!("{} \"uem: the second of two\"\n", short(&bad))),
            "{j:?}"
        );
        assert!(j.refused[0].contains(&format!("git history reword --update-refs=head {}", short(&bad))));

        // the gate says it, and does not fail by it
        assert!(of_the_gate(s.root()).starts_with("warning: main would refuse 1 of 2 commits"));
        assert!(again(s.root()).unwrap().starts_with("main would refuse 1 "));

        // a merge of main is refused as one commit; the commits it brings are main's
        git(s.root(), &["switch", "-q", "main"]);
        s.commit("web: main went on");
        git(s.root(), &["switch", "-q", "work"]);
        git(s.root(), &["merge", "-q", "--no-edit", "main"]);
        let j = judge_branch(s.root()).unwrap().unwrap();
        assert_eq!((j.commits, j.refused.len()), (3, 2), "{j:?}");
        assert!(j.refused[1].contains("git rebase main"), "{j:?}");
    }

    #[test]
    fn a_checkout_with_no_main_has_nothing_to_check() {
        let s = Scratch::new("commits-no-main");
        git(s.root(), &["branch", "-q", "-m", "other"]);
        assert!(judge_branch(s.root()).unwrap().is_none());
        assert!(of_the_gate(s.root()).contains("no main"));
        assert_eq!(again(s.root()), None);
    }

    #[test]
    fn only_a_push_to_ngfxes_own_main_is_held() {
        let s = Scratch::new("commits-push");
        let old = commit(s.root(), "HEAD").unwrap();
        let new = s.commit("closes #114");
        let to = |remote: &str| format!("refs/heads/main {new} {remote} {old}\n");
        let fork = "https://github.com/reader/ngfxe.git";
        assert!(!push(s.root(), OURS, &to(MAIN)).unwrap().ok());
        assert!(push(s.root(), fork, &to(MAIN)).unwrap().ok());
        assert!(push(s.root(), OURS, &to("refs/heads/work")).unwrap().ok());
        // the commits the remote has are none of the push's
        assert!(
            push(s.root(), OURS, &format!("refs/heads/main {new} {MAIN} {new}\n"))
                .unwrap()
                .ok()
        );
    }

    #[test]
    fn a_moved_submodules_commits_are_held_to_the_issues_rules() {
        let s = Scratch::new("commits-submodule");
        let sub = s.root().join(ASSETS);
        std::fs::create_dir_all(&sub).unwrap();
        git(&sub, &["init", "-q", "-b", "main"]);
        let pin = |to: &str, message: &str| {
            git(
                s.root(),
                &["update-index", "--add", "--cacheinfo", &format!("160000,{to},{ASSETS}")],
            );
            s.commit(message)
        };
        let first = empty(
            &sub,
            "a first commit of the assets, whose form no rule of ngfxe's holds.",
        );
        pin(&first, "web: the assets as they stand");
        git(s.root(), &["switch", "-q", "-c", "work"]);
        git(&sub, &["switch", "-q", "-c", "work"]);

        let second = empty(&sub, "Another whose form is free.");
        pin(&second, "web: the assets moved");
        let j = judge_branch(s.root()).unwrap().unwrap();
        assert_eq!((j.commits, j.elsewhere, j.refused.len()), (2, 1, 0), "{j:?}");

        let third = empty(&sub, "skins: a key\n\nFixes defteame/ngfxe#114.");
        pin(&third, "web: the assets moved again");
        let j = judge_branch(s.root()).unwrap().unwrap();
        assert_eq!((j.commits, j.refused.len()), (4, 1), "{j:?}");
        assert!(
            j.refused[0].starts_with(&format!("{ASSETS} {}", short(&third))),
            "{j:?}"
        );

        // a pointer to a commit that is not here is said, not passed over
        pin(&"c".repeat(40), "web: the assets from elsewhere");
        let j = judge_branch(s.root()).unwrap().unwrap();
        assert!(
            j.refused.is_empty() && j.notes[0].contains("not in this checkout"),
            "{j:?}"
        );
    }

    #[test]
    fn a_message_is_checked_before_it_is_committed() {
        let s = Scratch::new("commits-message");
        let check = |text: &str| {
            let file = s.root().join("message.txt");
            std::fs::write(&file, text).unwrap();
            command(s.root(), &["--message".to_owned(), file.to_str().unwrap().to_owned()]).unwrap()
        };
        assert!(check("uem: a good one\n\nIssue: #114\n"));
        assert!(!check("uem: a bad one\nIssue: #114\n"));
        for bad in [
            &["--base"][..],
            &["--message", "a", "--base", "main"],
            &["rubbish"],
            &["--base", "nowhere"],
        ] {
            let args: Vec<String> = bad.iter().map(|a| (*a).to_owned()).collect();
            assert!(command(s.root(), &args).is_err(), "{bad:?}");
        }
    }
}
