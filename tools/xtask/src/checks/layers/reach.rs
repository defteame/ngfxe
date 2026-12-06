// SPDX-License-Identifier: MPL-2.0

//! What a crate reaches, transitively: the tools-track rule's allow-list over every tools-track crate's closure
//! (`check_tracks`), and `[layers.forbidden]`'s rows with their exceptions (`check_forbidden`), one walk
//! under both (`walk`), a finding naming the shortest path (`path_to`).

use super::*;

/// The tools-track rule as an allow-list, transitively: every tools-track crate's dependency closure — its own
/// dependencies of every kind, then their normal and build dependencies — holds only tools-track crates, crates of
/// `tools_may`'s layers and `tools_dev`'s crates. A finding names the shortest path; the closure is not followed past a
/// refused crate.
pub(super) fn check_tracks(
    layers: &Layers,
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
    used: &mut BTreeSet<String>,
    r: &mut Report,
) {
    let t = &layers.tracks;
    let tools = |n: &str| policy::name_matches(&t.tools, n);
    let held = |n: &str| {
        tools(n)
            || t.tools_dev.iter().any(|d| d == n)
            || layer_of(crates, n).is_some_and(|l| t.tools_may.iter().any(|m| m == l))
    };
    for a in members.keys().filter(|a| tools(a)) {
        // held crates are followed, a crate reached along a listed exception too (the exception used), anything else
        // is a finding with its path
        let mut refused: Vec<String> = Vec::new();
        let via = walk(members, a, |from, to| {
            let edge = format!("{from} -> {to}");
            if held(to) {
                Step::Follow
            } else if excepted(layers, &edge) {
                used.insert(edge);
                Step::Follow
            } else {
                refused.push(to.to_owned());
                Step::Stop
            }
        });
        for to in &refused {
            r.fail(format!(
                "{}: a tools-track crate reaches `{to}` (layer `{}`), which the tools-track rule's allow-list does not hold — the tools \
                 track, the layers {}, the test support {}",
                path_to(&via, a, to).join(" -> "),
                layer_of(crates, to).unwrap_or("?"),
                t.tools_may.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", "),
                t.tools_dev.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ")
            ));
        }
    }
}

/// Each crate a walk from `a` reached, with the crate it was reached from.
pub(super) type Via = BTreeMap<String, String>;

/// What a walk does at a crate it reached.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// Goes on to the crate's dependencies.
    Follow,
    /// Looks at nothing behind the crate.
    Stop,
}

/// Breadth first from `a` over the tools-track rule's closure (its own dependencies of every kind, then their normal and
/// build ones, optional ones counted as on), workspace crates alone. `decide` is asked once for each crate, when first
/// reached (from where, and the crate).
pub(super) fn walk(members: &BTreeMap<String, Member>, a: &str, mut decide: impl FnMut(&str, &str) -> Step) -> Via {
    let mut via = Via::new();
    let Some(m) = members.get(a) else { return via };
    let mut queue: VecDeque<(String, String)> = m
        .deps
        .iter()
        .filter(|(b, _)| b != a)
        .map(|(b, _)| (a.to_owned(), b.clone()))
        .collect();
    while let Some((from, to)) = queue.pop_front() {
        if to == a || via.contains_key(&to) {
            continue;
        }
        let Some(cm) = members.get(&to) else { continue };
        let step = decide(&from, &to);
        via.insert(to.clone(), from);
        if step == Step::Stop {
            continue;
        }
        for (d, kind) in &cm.deps {
            if *kind != DepKind::Dev && d != &to {
                queue.push_back((to.clone(), d.clone()));
            }
        }
    }
    via
}

/// The path a breadth-first walk from `a` took to `to` (`via`: each crate reached, the crate it was reached from).
fn path_to(via: &Via, a: &str, to: &str) -> Vec<String> {
    let mut path = vec![to.to_owned()];
    let mut at = to.to_owned();
    while let Some(p) = via.get(&at) {
        path.push(p.clone());
        if p == a {
            break;
        }
        at.clone_from(p);
    }
    path.reverse();
    path
}

/// Whether a forbidden crate is behind `from`: its normal and build dependencies' closure holds one.
fn forbidden_behind(members: &BTreeMap<String, Member>, from: &str, forbidden: &dyn Fn(&str) -> bool) -> bool {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::from([from.to_owned()]);
    while let Some(at) = queue.pop_front() {
        let Some(m) = members.get(&at) else { continue };
        for (d, kind) in &m.deps {
            if *kind == DepKind::Dev || !seen.insert(d.clone()) {
                continue;
            }
            if forbidden(d) {
                return true;
            }
            queue.push_back(d.clone());
        }
    }
    false
}

/// `[layers.forbidden]`: each row's crate reaches none of the crates it names over the tools-track rule's closure, not
/// followed past a forbidden crate; a finding names the shortest path. **A row's exceptions** (`except`): the walk is
/// not followed behind a crate the row excuses until its change; each says until when and why, is reached, and has a
/// forbidden crate behind it (else it is spare and the row goes).
pub(super) fn check_forbidden(layers: &Layers, members: &BTreeMap<String, Member>, r: &mut Report) {
    for f in &layers.forbidden.rules {
        let a = &f.krate;
        let at = format!("[layers.forbidden] `{a}`");
        if f.why.trim().is_empty() {
            r.fail(format!("{at}: say why"));
        }
        if !members.contains_key(a) {
            r.fail(format!("{at}: not a workspace crate"));
            continue;
        }
        for n in &f.never {
            if !members.keys().any(|c| policy::name_matches(n, c)) {
                r.fail(format!(
                    "{at}: `{n}` names no workspace crate (a rule over nothing guards nothing)"
                ));
            }
        }
        let forbidden = |c: &str| f.never.iter().any(|n| policy::name_matches(n, c));
        let excused = |c: &str| f.except.iter().any(|x| x.through == c);
        let mut refused: Vec<String> = Vec::new();
        let via = walk(members, a, |_, to| {
            if forbidden(to) {
                refused.push(to.to_owned());
                Step::Stop
            } else if excused(to) {
                // what cannot move yet: nothing behind an excused crate is looked at
                Step::Stop
            } else {
                Step::Follow
            }
        });
        for to in &refused {
            r.fail(format!(
                "{}: `{a}` reaches `{to}`, which [layers.forbidden] refuses ({})",
                path_to(&via, a, to).join(" -> "),
                f.why.trim()
            ));
        }
        for x in &f.except {
            let at = format!("{at}, except through `{}`", x.through);
            if x.until.trim().is_empty() || x.why.trim().is_empty() {
                r.fail(format!("{at}: say until when and why"));
            }
            if !via.contains_key(&x.through) {
                r.fail(format!(
                    "{at}: `{a}` does not reach `{}` (a spare exception: drop it)",
                    x.through
                ));
            } else if !forbidden_behind(members, &x.through, &forbidden) {
                r.fail(format!(
                    "{at}: nothing the row refuses is behind `{}` any more (a spare exception: drop it)",
                    x.through
                ));
            }
        }
    }
}
