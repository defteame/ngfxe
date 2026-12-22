// SPDX-License-Identifier: MPL-2.0

//! GitHub as `release close` and `release note-fixed` ask it: `gh api`, one call at a time ([`Hub`]), and the few
//! answers they read ([`Github`]). The tests answer in its place (`fake`).

use std::io::Write as _;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// The milestone of what is finished and not released yet.
pub(super) const NEXT: &str = "Next release";
/// What it says of itself.
const NEXT_SAYS: &str = "Finished; it ships with the next release.";

/// One call to GitHub. Any call may fail with its work done or not: whoever calls reads again before it writes.
pub(super) trait Hub {
    /// What is at `path`; `None` where nothing is.
    fn get(&mut self, path: &str) -> Result<Option<Value>>;
    /// Every page of the list at `path`.
    fn list(&mut self, path: &str) -> Result<Vec<Value>>;
    /// `body` sent to `path` (`POST` makes, `PATCH` changes).
    fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<()>;
}

/// The command line `gh`, logged in by whoever runs it.
pub(super) struct Gh;

impl Gh {
    /// `gh api ARGS`, `body` on its standard input: what it answered, `None` where nothing is (404) or is any more
    /// (410, a deleted issue).
    fn api(args: &[&str], body: Option<&Value>) -> Result<Option<String>> {
        let mut child = Command::new("gh")
            .arg("api")
            .args(args)
            .stdin(if body.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("`gh` did not start (GitHub's command line, logged in)")?;
        if let (Some(body), Some(mut stdin)) = (body, child.stdin.take()) {
            stdin
                .write_all(body.to_string().as_bytes())
                .context("gh's standard input")?;
        }
        let out = child.wait_with_output().context("gh")?;
        if out.status.success() {
            return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
        }
        let said = String::from_utf8_lossy(&out.stderr);
        if said.contains("(HTTP 404)") || said.contains("(HTTP 410)") {
            return Ok(None);
        }
        bail!("gh api {}: {}", args.join(" "), said.trim())
    }
}

impl Hub for Gh {
    fn get(&mut self, path: &str) -> Result<Option<Value>> {
        Gh::api(&[path], None)?
            .map(|t| serde_json::from_str(&t).with_context(|| format!("{path}: not JSON")))
            .transpose()
    }

    fn list(&mut self, path: &str) -> Result<Vec<Value>> {
        let text =
            Gh::api(&["--paginate", "--slurp", path], None)?.with_context(|| format!("{path}: nothing there"))?;
        let pages: Vec<Vec<Value>> = serde_json::from_str(&text).with_context(|| format!("{path}: no list"))?;
        Ok(pages.into_iter().flatten().collect())
    }

    fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<()> {
        Gh::api(&["--method", method, path, "--input", "-"], Some(body))?
            .map(|_| ())
            .with_context(|| format!("{path}: nothing there"))
    }
}

/// What GitHub says of an issue that was closed and is open again.
pub(super) const REOPENED: &str = "reopened";

/// An issue, as far as the two commands look at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Issue {
    pub(super) number: u64,
    pub(super) title: String,
    /// Whether the account the repository is of wrote it (GitHub's `author_association`).
    pub(super) ours: bool,
    pub(super) open: bool,
    /// Why it is as it is, where GitHub says: closed (`completed`, `not_planned`, `duplicate`) or open again
    /// ([`REOPENED`]).
    pub(super) reason: Option<String>,
    /// GitHub's lists of issues hold the pull requests too.
    pub(super) pull: bool,
    pub(super) labels: Vec<String>,
    /// Its milestone's number.
    pub(super) milestone: Option<u64>,
}

/// A milestone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Milestone {
    pub(super) number: u64,
    pub(super) title: String,
    pub(super) open: bool,
    /// When it was made, as GitHub writes a time (UTC, so two compare as text).
    pub(super) created: String,
}

/// A published Release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub(super) link: String,
    pub(super) published: String,
}

/// A comment, and whether a maintainer wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Comment {
    pub(super) ours: bool,
    pub(super) body: String,
}

fn text(v: &Value, key: &str) -> Result<String> {
    v[key]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("GitHub's answer has no `{key}`"))
}

fn number(v: &Value) -> Result<u64> {
    v["number"].as_u64().context("GitHub's answer has no `number`")
}

fn issue(v: &Value) -> Result<Issue> {
    Ok(Issue {
        number: number(v)?,
        title: text(v, "title")?,
        ours: text(v, "author_association")? == "OWNER",
        open: text(v, "state")? == "open",
        reason: v["state_reason"].as_str().map(str::to_owned),
        pull: !v["pull_request"].is_null(),
        labels: v["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["name"].as_str().map(str::to_owned))
            .collect(),
        milestone: v["milestone"]["number"].as_u64(),
    })
}

/// The repository `slug` (`owner/name`) on GitHub.
pub(super) struct Github<'a> {
    hub: &'a mut dyn Hub,
    slug: String,
}

impl<'a> Github<'a> {
    pub(super) fn new(hub: &'a mut dyn Hub, slug: &str) -> Github<'a> {
        Github {
            hub,
            slug: slug.to_owned(),
        }
    }

    pub(super) fn slug(&self) -> &str {
        &self.slug
    }

    fn at(&self, path: &str) -> String {
        format!("repos/{}/{path}", self.slug)
    }

    /// The Release of `tag`, where it is published.
    pub(super) fn release(&mut self, tag: &str) -> Result<Option<Release>> {
        let Some(v) = self.hub.get(&self.at(&format!("releases/tags/{tag}")))? else {
            return Ok(None);
        };
        if v["draft"].as_bool() != Some(false) || v["published_at"].is_null() {
            return Ok(None);
        }
        Ok(Some(Release {
            link: text(&v, "html_url")?,
            published: text(&v, "published_at")?,
        }))
    }

    /// Every milestone, open and closed.
    pub(super) fn milestones(&mut self) -> Result<Vec<Milestone>> {
        self.hub
            .list(&self.at("milestones?state=all&per_page=100"))?
            .iter()
            .map(|v| {
                Ok(Milestone {
                    number: number(v)?,
                    title: text(v, "title")?,
                    open: text(v, "state")? == "open",
                    created: text(v, "created_at")?,
                })
            })
            .collect()
    }

    /// The issues and pull requests of a milestone, open and closed.
    pub(super) fn in_milestone(&mut self, milestone: u64) -> Result<Vec<Issue>> {
        self.hub
            .list(&self.at(&format!("issues?milestone={milestone}&state=all&per_page=100")))?
            .iter()
            .map(issue)
            .collect()
    }

    pub(super) fn issue(&mut self, n: u64) -> Result<Option<Issue>> {
        let v = self.hub.get(&self.at(&format!("issues/{n}")))?;
        v.as_ref().map(issue).transpose()
    }

    pub(super) fn comments(&mut self, n: u64) -> Result<Vec<Comment>> {
        self.hub
            .list(&self.at(&format!("issues/{n}/comments?per_page=100")))?
            .iter()
            .map(|v| {
                Ok(Comment {
                    ours: matches!(
                        v["author_association"].as_str(),
                        Some("OWNER" | "MEMBER" | "COLLABORATOR")
                    ),
                    body: text(v, "body")?,
                })
            })
            .collect()
    }

    /// Whether the issue `n` was closed at `time` or later, whatever it is now.
    pub(super) fn closed_since(&mut self, n: u64, time: &str) -> Result<bool> {
        let events = self.hub.list(&self.at(&format!("issues/{n}/events?per_page=100")))?;
        Ok(events
            .iter()
            .any(|e| e["event"] == "closed" && e["created_at"].as_str().is_some_and(|at| at >= time)))
    }

    pub(super) fn close(&mut self, n: u64) -> Result<()> {
        let at = self.at(&format!("issues/{n}"));
        self.hub
            .send("PATCH", &at, &json!({"state": "closed", "state_reason": "completed"}))
    }

    pub(super) fn comment(&mut self, n: u64, body: &str) -> Result<()> {
        let at = self.at(&format!("issues/{n}/comments"));
        self.hub.send("POST", &at, &json!({ "body": body }))
    }

    pub(super) fn put_in(&mut self, n: u64, milestone: u64) -> Result<()> {
        let at = self.at(&format!("issues/{n}"));
        self.hub.send("PATCH", &at, &json!({ "milestone": milestone }))
    }

    pub(super) fn rename_milestone(&mut self, m: u64, title: &str, says: &str) -> Result<()> {
        let at = self.at(&format!("milestones/{m}"));
        self.hub
            .send("PATCH", &at, &json!({"title": title, "description": says}))
    }

    pub(super) fn open_milestone(&mut self, m: u64, open: bool) -> Result<()> {
        let at = self.at(&format!("milestones/{m}"));
        self.hub
            .send("PATCH", &at, &json!({"state": if open { "open" } else { "closed" }}))
    }

    pub(super) fn make_next(&mut self) -> Result<()> {
        let at = self.at("milestones");
        self.hub
            .send("POST", &at, &json!({"title": NEXT, "description": NEXT_SAYS}))
    }
}

/// A GitHub of the tests': its state in memory, every call counted, and the network gone at one of them.
#[cfg(test)]
pub(super) mod fake {
    use super::*;
    use std::collections::BTreeMap;

    /// The account the repository is of, in the tests.
    pub(in crate::ship::release) const OWNER: &str = "owner";
    /// The repository, in the tests.
    pub(in crate::ship::release) const SLUG: &str = "owner/ngfxe";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(in crate::ship::release) struct FakeIssue {
        pub(in crate::ship::release) title: String,
        pub(in crate::ship::release) author: String,
        /// `open`, `reopened`, or why it is closed.
        pub(in crate::ship::release) state: String,
        /// When it was closed, each time.
        pub(in crate::ship::release) closed: Vec<String>,
        pub(in crate::ship::release) pull: bool,
        pub(in crate::ship::release) phone: bool,
        pub(in crate::ship::release) milestone: Option<u64>,
        /// Who wrote each, and what.
        pub(in crate::ship::release) comments: Vec<(String, String)>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub(in crate::ship::release) struct Fake {
        pub(in crate::ship::release) issues: BTreeMap<u64, FakeIssue>,
        /// Number, title, whether open, when made.
        pub(in crate::ship::release) milestones: Vec<(u64, String, bool, String)>,
        /// The Releases by tag, and whether each is a draft.
        pub(in crate::ship::release) releases: BTreeMap<String, bool>,
        pub(in crate::ship::release) calls: usize,
        /// The call the network goes at, and whether its work was done by then.
        pub(in crate::ship::release) cut: Option<(usize, bool)>,
        /// What was written, a line a call.
        pub(in crate::ship::release) written: Vec<String>,
    }

    impl Fake {
        /// An open issue of `author`'s added, in the milestone `milestone`.
        pub(in crate::ship::release) fn add(&mut self, n: u64, author: &str, milestone: Option<u64>) -> &mut FakeIssue {
            self.issues.entry(n).or_insert(FakeIssue {
                title: format!("The issue {n}"),
                author: author.to_owned(),
                state: "open".to_owned(),
                closed: Vec::new(),
                pull: false,
                phone: false,
                milestone,
                comments: Vec::new(),
            })
        }

        /// `act` as one call: the network gone before it or after it where the cut says so, once.
        fn call<T>(&mut self, act: impl FnOnce(&mut Fake) -> Result<T>) -> Result<T> {
            self.calls += 1;
            let cut = self.cut.filter(|(n, _)| *n == self.calls);
            if cut.is_some() {
                self.cut = None;
            }
            if let Some((_, false)) = cut {
                bail!("the network is gone");
            }
            let done = act(self);
            if cut.is_some() {
                bail!("the network is gone");
            }
            done
        }

        fn issue(&self, n: u64) -> Option<Value> {
            let i = self.issues.get(&n)?;
            let open = ["open", REOPENED].contains(&i.state.as_str());
            let mut v = json!({
                "number": n, "title": i.title, "author_association": association(&i.author),
                "state": if open { "open" } else { "closed" },
                "state_reason": if i.state == "open" { Value::Null } else { json!(i.state) },
                "labels": if i.phone { json!([{"name": "phone"}]) } else { json!([]) },
                "milestone": i.milestone.map(|m| json!({"number": m})),
            });
            if i.pull {
                v["pull_request"] = json!({"url": "x"});
            }
            Some(v)
        }
    }

    /// How GitHub says who `who` is to the repository.
    fn association(who: &str) -> &'static str {
        if who == OWNER { "OWNER" } else { "NONE" }
    }

    impl Hub for Fake {
        fn get(&mut self, path: &str) -> Result<Option<Value>> {
            let rest = path.strip_prefix("repos/owner/ngfxe/").expect(path).to_owned();
            self.call(|f| {
                if let Some(tag) = rest.strip_prefix("releases/tags/") {
                    return Ok(f.releases.get(tag).map(|draft| {
                        json!({
                            "draft": draft, "html_url": format!("https://example.org/{tag}"),
                            "published_at": if *draft { Value::Null } else { json!("2026-12-29T12:00:00Z") },
                        })
                    }));
                }
                let n = rest.strip_prefix("issues/").expect(&rest).parse().expect(&rest);
                Ok(f.issue(n))
            })
        }

        fn list(&mut self, path: &str) -> Result<Vec<Value>> {
            let rest = path.strip_prefix("repos/owner/ngfxe/").expect(path).to_owned();
            self.call(|f| {
                if rest == "milestones?state=all&per_page=100" {
                    return Ok(f
                        .milestones
                        .iter()
                        .map(|(n, title, open, made)| {
                            json!({
                                "number": n, "title": title, "state": if *open { "open" } else { "closed" },
                                "created_at": made,
                            })
                        })
                        .collect());
                }
                if let Some(q) = rest.strip_prefix("issues?milestone=") {
                    let m: u64 = q.strip_suffix("&state=all&per_page=100").expect(q).parse().expect(q);
                    let of: Vec<u64> = f
                        .issues
                        .iter()
                        .filter(|(_, i)| i.milestone == Some(m))
                        .map(|(n, _)| *n)
                        .collect();
                    return Ok(of.into_iter().filter_map(|n| f.issue(n)).collect());
                }
                let (n, what) = rest
                    .strip_prefix("issues/")
                    .and_then(|r| r.split_once('/'))
                    .expect(&rest);
                let n: u64 = n.parse().expect(&rest);
                if what == "events?per_page=100" {
                    let closed = f.issues[&n].closed.iter();
                    return Ok(
                        std::iter::once(json!({"event": "labeled", "created_at": "2026-12-31T12:00:00Z"}))
                            .chain(closed.map(|at| json!({"event": "closed", "created_at": at})))
                            .collect(),
                    );
                }
                assert_eq!(what, "comments?per_page=100");
                Ok(f.issues[&n]
                    .comments
                    .iter()
                    .map(|(who, body)| json!({"author_association": association(who), "body": body}))
                    .collect())
            })
        }

        fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<()> {
            let rest = path.strip_prefix("repos/owner/ngfxe/").expect(path).to_owned();
            let line = format!("{method} {rest} {body}");
            let body = body.clone();
            let post = method == "POST";
            self.call(|f| {
                f.written.push(line);
                if rest == "milestones" {
                    assert!(post);
                    let title = body["title"].as_str().unwrap().to_owned();
                    assert!(
                        f.milestones.iter().all(|m| m.1 != title),
                        "GitHub refuses a title twice"
                    );
                    let n = f.milestones.len() as u64 + 1;
                    f.milestones.push((n, title, true, "2026-12-29T13:00:00Z".to_owned()));
                } else if let Some(m) = rest.strip_prefix("milestones/") {
                    let m: u64 = m.parse().unwrap();
                    let m = f.milestones.iter_mut().find(|x| x.0 == m).unwrap();
                    if let Some(t) = body["title"].as_str() {
                        m.1 = t.to_owned();
                    }
                    if let Some(s) = body["state"].as_str() {
                        m.2 = s == "open";
                    }
                } else if let Some(n) = rest.strip_prefix("issues/").and_then(|r| r.strip_suffix("/comments")) {
                    assert!(post);
                    let i = f.issues.get_mut(&n.parse().unwrap()).unwrap();
                    i.comments
                        .push((OWNER.to_owned(), body["body"].as_str().unwrap().to_owned()));
                } else {
                    let n: u64 = rest.strip_prefix("issues/").unwrap().parse().unwrap();
                    let i = f.issues.get_mut(&n).unwrap();
                    if let Some(m) = body["milestone"].as_u64() {
                        i.milestone = Some(m);
                    }
                    if body["state"].as_str() == Some("closed") {
                        i.state = body["state_reason"].as_str().unwrap().to_owned();
                        i.closed.push("2026-12-29T13:00:00Z".to_owned());
                    }
                }
                Ok(())
            })
        }
    }
}
