// SPDX-License-Identifier: MPL-2.0

//! `skins take <file.ngfxe-skin | folder>... [--as <id>] [--dry-run]` (`docs/guide/adding-a-skin.md`, Correcting a
//! built-in skin): a package corrected in the skin editor and exported is written back over the built-in it was made
//! from, so the corrections ship as the built-in.
//!
//! - **Read** by the skin crate's reader; a manifest of another schema is refused in the app's words ("made for an
//!   older ngfxe (`ngfxe.skin/4`). …").
//! - **Its built-in.** An exported copy records nothing of its origin (its id is `<id>-copy`), so the built-in is found
//!   by its pictures: the one whose pictures hold every picture of the package byte for byte, else the one built-in
//!   that shares any picture with it. `--as <id>` names it instead. None, or more than one: refused, the candidates
//!   named.
//! - **The pictures stay the built-in's**, by name and byte for byte; one changed, added or removed is refused (a new
//!   picture goes through the licence rule, never through a take).
//! - **Checked** as the format holds any package (`Folder::check`).
//! - **What is taken**: the looks (outlines and placements of keys, caps, displays, lights and moves; frames, scales,
//!   poses; names, colours, parts worn) and a changed description. Kept from the built-in: its id, title, author, the
//!   phones it fits and each picture's record. The version goes up by one where anything changed.
//! - **Held as the built-ins are**: the package as written is held to `skins check`'s whole check beside the other
//!   built-ins ([`check_these`]); an outline the correction brings below the threshold is listed in the fit list, one
//!   it brings above is taken off, each said. Any finding refuses the take, and a take of several packages writes none
//!   unless every one is taken.
//! - **Written** in the manifest's canonical text (`Package::to_json`), so taking an unedited export changes no byte.
//!   Then the assets' `ATTRIBUTION.tsv` and the skins' tap cases (`skin-cases.json`) are made again. `--dry-run` says
//!   the same and writes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_skin::v5::{Folder, Kind, Look, MANIFEST, Package, View};

use crate::checks::skins::fit::{self, FIT_LIST, Low};
use crate::checks::skins::{Builtin, DIR, builtin, check_these};
use crate::util::args::{has, value};
use crate::util::report::{Print as _, Report};

/// The command's usage.
const USAGE: &str = "usage: cargo xtask skins take <file.ngfxe-skin | folder>... [--as <built-in id>] [--dry-run]";

/// The fit list's name in the skins' folder.
const FIT_LIST_NAME: &str = "fit-list.json";

/// `cargo xtask skins take`: `rest` is what follows `take`.
///
/// # Errors
/// The usage is wrong, the built-ins or the fit list cannot be read, a file cannot be written, or the generators
/// cannot be started.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let dry = has(rest, "--dry-run");
    let named = value(rest, "--as");
    if has(rest, "--as") && named.is_none_or(|v| v.starts_with("--")) {
        anyhow::bail!("{USAGE}");
    }
    let mut paths: Vec<&str> = Vec::new();
    let mut words = rest.iter();
    while let Some(w) = words.next() {
        match w.as_str() {
            "--as" => {
                words.next();
            }
            "--dry-run" => {}
            w if w.starts_with("--") => anyhow::bail!("{USAGE}"),
            w => paths.push(w),
        }
    }
    anyhow::ensure!(!paths.is_empty(), "{USAGE}");
    anyhow::ensure!(
        named.is_none() || paths.len() == 1,
        "skins take: --as names the built-in of one package: give it one"
    );
    let mut r = Report::new("skins take");
    let mut inputs = Vec::new();
    for p in &paths {
        match read(Path::new(p)) {
            Ok((folder, notes)) => {
                for n in notes {
                    r.note(format!("{p}: {n}"));
                }
                inputs.push(((*p).to_owned(), folder));
            }
            Err(e) => r.fail(format!("{p}: {e}")),
        }
    }
    if !r.ok() {
        return Ok(r.print());
    }
    let builtins = builtin(root)?;
    let low = fit::low_list(root)?;
    let Some(plan) = plan(root, &builtins, &inputs, named, &low, &mut r)? else {
        return Ok(r.print());
    };
    let written = apply(&root.join(DIR), &plan, dry)?;
    if dry {
        for w in &written {
            r.note(format!("--dry-run: would write {DIR}/{w}"));
        }
        r.note("--dry-run: nothing written".to_owned());
    } else if written.is_empty() {
        r.note("nothing written".to_owned());
    } else {
        for w in &written {
            r.note(format!("written: {DIR}/{w}"));
        }
        // what is made from the built-ins, made again: the attribution, and the skins' tap cases
        r.absorb(super::attribution::write(root)?);
        r.absorb(crate::r#gen::pairs::run(root, &SKIN_CASES, false, &[])?);
    }
    Ok(r.print())
}

/// `gen ts`'s pair that makes the skins' tap cases from the built-in packages (`skin-cases.json`), alone.
const SKIN_CASES: crate::r#gen::pairs::Generated = crate::r#gen::pairs::Generated {
    what: "ts",
    pairs: &[crate::r#gen::pairs::Pair {
        package: "ngfxe-app-shell",
        target: "skin_cases",
        current: "the_skin_cases_are_current",
        write: "write_the_skin_cases",
    }],
};

/// A package from a `.ngfxe-skin` or a folder, as the skin crate's reader reads it, with its notes on files it leaves out.
///
/// # Errors
/// The path cannot be read, or the package does not read (another schema in the app's words).
pub(crate) fn read(path: &Path) -> Result<(Folder, Vec<String>), String> {
    if path.is_dir() {
        let mut files = Vec::new();
        let list = std::fs::read_dir(path).map_err(|e| format!("cannot list it: {e}"))?;
        for e in list {
            let p = e.map_err(|e| format!("cannot list it: {e}"))?.path();
            if p.is_file() {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let bytes = std::fs::read(&p).map_err(|e| format!("cannot read {name}: {e}"))?;
                files.push((name, bytes));
            }
        }
        Folder::from_files(files)
    } else {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read it: {e}"))?;
        Folder::from_zip(&bytes)
    }
}

/// One package's take: what it was given as, the built-in it goes over, its version before and after, the built-in as
/// it would be written, whether anything changed, and the summary's lines.
pub(crate) struct Taken {
    pub(crate) from: String,
    pub(crate) target: String,
    pub(crate) old: u32,
    pub(crate) new: u32,
    pub(crate) folder: Folder,
    pub(crate) changed: bool,
    pub(crate) lines: Vec<String>,
}

/// What a take writes: each package taken, and the fit list's text where it changes.
pub(crate) struct Plan {
    pub(crate) taken: Vec<Taken>,
    pub(crate) fit_list: Option<String>,
}

/// Each of `inputs` (what it was given as, the package read) taken over its built-in among `builtins`,
/// `named` the built-in `--as` names, `low` the fit list as it is: the plan, said in `r` package by package; or `None`
/// with each refusal a failure of `r`.
///
/// # Errors
/// `repo-policy.toml` or a picture's records cannot be read.
pub(crate) fn plan(
    root: &Path,
    builtins: &[Builtin],
    inputs: &[(String, Folder)],
    named: Option<&str>,
    low: &Low,
    r: &mut Report,
) -> Result<Option<Plan>> {
    let mut taken: Vec<Taken> = Vec::new();
    for (from, e) in inputs {
        match take_one(builtins, from, e, named) {
            Ok(t) => {
                if let Some(other) = taken.iter().find(|o| o.target == t.target) {
                    r.fail(format!(
                        "{from}: its built-in is {}, which {} is taken over already: one package a built-in at a time",
                        t.target, other.from
                    ));
                } else {
                    taken.push(t);
                }
            }
            Err(words) => r.fail(format!("{from}: {words}")),
        }
    }
    if !r.ok() {
        return Ok(None);
    }
    // the built-ins as they would be, and the fit list's outlines below the threshold made each changed one's own
    let mut packages: Vec<Builtin> = builtins.to_vec();
    let mut names = low.names.clone();
    for t in taken.iter().filter(|t| t.changed) {
        if let Some(b) = packages.iter_mut().find(|b| b.folder.package.id == t.target) {
            b.text.clone_from(&t.folder.text);
            b.folder = t.folder.clone();
        }
        let mut scratch = Report::new("skins take");
        names = relisted(&names, &t.target, &low_entries(&mut scratch, &t.folder));
    }
    let changed: Vec<&str> = taken.iter().filter(|t| t.changed).map(|t| t.target.as_str()).collect();
    let new_low = Low { names: names.clone() };
    if !changed.is_empty() {
        let held = check_these(root, &packages, &changed, &new_low, None)?;
        for f in &held.failures {
            r.fail(format!("as it would be written, it does not pass `skins check`: {f}"));
        }
        // what a reader reads back is what is written
        for t in taken.iter().filter(|t| t.changed) {
            if Package::parse(&t.folder.text).as_ref() != Ok(&t.folder.package) {
                r.fail(format!("{}: its canonical text does not read back as itself", t.target));
            }
        }
    }
    for t in &taken {
        if t.changed {
            r.note(format!(
                "{}: over the built-in {}, version {} to {}",
                t.from, t.target, t.old, t.new
            ));
        } else {
            r.note(format!(
                "{}: over the built-in {}: nothing to take (version {} kept)",
                t.from, t.target, t.old
            ));
        }
        for l in &t.lines {
            r.note(format!("{}: {l}", t.target));
        }
    }
    for id in &changed {
        let before: Vec<&String> = low.names.iter().filter(|n| owns(id, n)).collect();
        let after: Vec<&String> = names.iter().filter(|n| owns(id, n)).collect();
        for n in after.iter().filter(|n| !before.contains(n)) {
            r.note(format!(
                "{id}: {n} now scores below the threshold: listed `low` in {FIT_LIST}"
            ));
        }
        for n in before.iter().filter(|n| !after.contains(n)) {
            r.note(format!(
                "{id}: {n} no longer scores below the threshold: taken off {FIT_LIST}"
            ));
        }
    }
    if !r.ok() {
        return Ok(None);
    }
    let fit_list = (names != low.names).then(|| fit_list_text(&names));
    Ok(Some(Plan { taken, fit_list }))
}

/// The fit list's entries for `folder`'s outlines below the threshold, each once: a cap whose outline and hole both
/// score below it is one entry, as the check reads the list.
fn low_entries(r: &mut Report, folder: &Folder) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in fit::below(r, folder).into_iter().filter_map(|b| b.entry) {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Whether the fit list's entry `entry` is the package `id`'s.
fn owns(id: &str, entry: &str) -> bool {
    entry.split('/').next() == Some(id)
}

/// The fit list's `names` with the package `id`'s entries made `entries`: in the place its first one had, or among
/// the others by the package's id where it had none.
fn relisted(names: &[String], id: &str, entries: &[String]) -> Vec<String> {
    let at = names.iter().position(|n| owns(id, n)).unwrap_or_else(|| {
        names
            .iter()
            .position(|n| n.split('/').next().is_some_and(|p| p > id))
            .unwrap_or(names.len())
    });
    let mut out: Vec<String> = names[..at].iter().filter(|n| !owns(id, n)).cloned().collect();
    out.extend(entries.iter().cloned());
    out.extend(names[at..].iter().filter(|n| !owns(id, n)).cloned());
    out
}

/// The fit list's text: its `low` entries one a line, as the file holds them.
pub(crate) fn fit_list_text(names: &[String]) -> String {
    let lines: Vec<String> = names
        .iter()
        .map(|n| format!("    {}", serde_json::Value::from(n.as_str())))
        .collect();
    format!("{{\n  \"low\": [\n{}\n  ]\n}}\n", lines.join(",\n"))
}

/// The plan written under `skins` (the built-ins' folder): each changed package's manifest and the fit list where it
/// changes; with `dry`, nothing. What is written (or with `dry` would be), by its path under `skins`.
///
/// # Errors
/// A file cannot be written.
pub(crate) fn apply(skins: &Path, plan: &Plan, dry: bool) -> Result<Vec<String>> {
    let mut written = Vec::new();
    for t in plan.taken.iter().filter(|t| t.changed) {
        written.push(format!("{}/{MANIFEST}", t.target));
    }
    if plan.fit_list.is_some() {
        written.push(FIT_LIST_NAME.to_owned());
    }
    if dry {
        return Ok(written);
    }
    for t in plan.taken.iter().filter(|t| t.changed) {
        let at = skins.join(&t.target).join(MANIFEST);
        std::fs::write(&at, &t.folder.text).with_context(|| format!("cannot write {}", at.display()))?;
    }
    if let Some(text) = &plan.fit_list {
        let at = skins.join(FIT_LIST_NAME);
        std::fs::write(&at, text).with_context(|| format!("cannot write {}", at.display()))?;
    }
    Ok(written)
}

/// One package `e` (given as `from`) taken over its built-in: refused in words.
fn take_one(builtins: &[Builtin], from: &str, e: &Folder, named: Option<&str>) -> Result<Taken, String> {
    let at = target(builtins, e, named)?;
    let b = &builtins[at];
    same_pictures(b, e)?;
    let found = e.check();
    if !found.errors.is_empty() {
        return Err(format!("the skin check refuses it: {}", found.errors.join("; ")));
    }
    let base = &b.folder.package;
    let mut p = e.package.clone();
    // kept from the built-in: who it is, what it fits, and each picture's record
    p.id.clone_from(&base.id);
    p.title.clone_from(&base.title);
    p.author.clone_from(&base.author);
    p.fits.clone_from(&base.fits);
    p.version = base.version;
    let mut lines = Vec::new();
    if e.package.description == base.description {
        p.description.clone_from(&base.description);
    } else {
        lines.push("description: taken, as it was changed".to_owned());
    }
    if e.package.fits != base.fits {
        lines.push(format!(
            "the phones it fits ({}) kept as the built-in's ({})",
            e.package.fits.join(", "),
            base.fits.join(", ")
        ));
    }
    for l in &mut p.looks {
        keep_records(l, base);
    }
    let mut text = p.to_json();
    let changed = text != b.text;
    if changed {
        p.version = base.version.saturating_add(1);
        text = p.to_json();
        lines.extend(changes(base, &p));
    }
    let mut folder = Folder::new(p, b.folder.files.clone());
    folder.dir.clone_from(&b.folder.dir);
    debug_assert_eq!(folder.text, text);
    Ok(Taken {
        from: from.to_owned(),
        target: base.id.clone(),
        old: base.version,
        new: folder.package.version,
        folder,
        changed,
        lines,
    })
}

/// A look's pictures' records (its views', their lights' and a model's) the built-in's, by their files.
fn keep_records(l: &mut Look, base: &Package) {
    match &mut l.kind {
        Kind::Picture { views, .. } => {
            for v in views {
                let lit = v.lights.iter_mut().filter_map(|x| x.lit.as_mut());
                for pic in std::iter::once(&mut v.picture).chain(lit) {
                    if let Some((_, _, theirs)) = base.pictures().find(|(_, _, p)| p.file == pic.file) {
                        pic.clone_from(theirs);
                    }
                }
            }
        }
        Kind::Model { model, .. } => {
            let theirs = base.looks.iter().find_map(|o| match &o.kind {
                Kind::Model { model: m, .. } if m.file == model.file => Some(m),
                _ => None,
            });
            if let Some(m) = theirs {
                model.clone_from(m);
            }
        }
        Kind::Generic { .. } => {}
    }
}

/// The SHA-256 of each file a page loads of `f` (its pictures and models), by name.
fn shipped(f: &Folder) -> BTreeMap<String, String> {
    f.package
        .shipped()
        .into_iter()
        .filter_map(|n| Some((n.to_owned(), f.sha256(n)?)))
        .collect()
}

/// The built-in `e` goes over, by its index in `builtins`: the one `named`, or found by the pictures.
fn target(builtins: &[Builtin], e: &Folder, named: Option<&str>) -> Result<usize, String> {
    let ids = || {
        builtins
            .iter()
            .map(|b| b.folder.package.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some(id) = named {
        return builtins
            .iter()
            .position(|b| b.folder.package.id == id)
            .ok_or_else(|| format!("--as {id}: no built-in package has that id (they are {})", ids()));
    }
    let mine: BTreeSet<String> = shipped(e).into_values().collect();
    if mine.is_empty() {
        return Err("it has no picture to find its built-in package by: name it with --as <id>".to_owned());
    }
    let mut whole = Vec::new();
    let mut some = Vec::new();
    for (i, b) in builtins.iter().enumerate() {
        let theirs: BTreeSet<String> = shipped(&b.folder).into_values().collect();
        let shared = mine.intersection(&theirs).count();
        if shared == mine.len() {
            whole.push(i);
        } else if shared > 0 {
            some.push((i, shared));
        }
    }
    let named_ones = |v: &[usize]| {
        v.iter()
            .map(|i| builtins[*i].folder.package.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (whole.as_slice(), some.as_slice()) {
        ([one], _) => Ok(*one),
        ([], [(one, _)]) => Ok(*one),
        ([], []) => Err(format!(
            "none of its pictures is a built-in package's ({}): a take writes a package back over the built-in it was \
             made from",
            ids()
        )),
        ([], several) => Err(format!(
            "it shares pictures with more than one built-in package ({}): name its own with --as <id>",
            several
                .iter()
                .map(|(i, n)| format!("{}, {n} of its {}", builtins[*i].folder.package.id, mine.len()))
                .collect::<Vec<_>>()
                .join("; ")
        )),
        (several, _) => Err(format!(
            "its pictures are those of more than one built-in package ({}): name its own with --as <id>",
            named_ones(several)
        )),
    }
}

/// `e`'s pictures and models the built-in's own: the same names, byte for byte.
fn same_pictures(b: &Builtin, e: &Folder) -> Result<(), String> {
    let theirs = shipped(&b.folder);
    let mine = shipped(e);
    let id = &b.folder.package.id;
    let mut words = Vec::new();
    for (n, sha) in &mine {
        match theirs.get(n) {
            None => words.push(format!("{n} is no picture of {id} (added)")),
            Some(s) if s != sha => words.push(format!("{n} is not {id}'s picture of that name (changed)")),
            Some(_) => {}
        }
    }
    for n in theirs.keys().filter(|n| !mine.contains_key(*n)) {
        words.push(format!("{id}'s {n} is not in it (removed)"));
    }
    // a file it names but does not hold is the format check's to say
    if words.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "its pictures are not {id}'s, and a take changes outlines and placements only (a picture goes through the \
             licence rule): {}",
            words.join("; ")
        ))
    }
}

/// What changed from the built-in `b` to `t`, in words: each look added, removed or changed, each view's outlines and
/// placements by their ids, and the counts.
fn changes(b: &Package, t: &Package) -> Vec<String> {
    let mut lines = Vec::new();
    let mut counts = Counts::default();
    for l in &t.looks {
        match b.look(&l.id) {
            None => {
                lines.push(format!("look `{}`: added", l.id));
                counts.looks += 1;
            }
            Some(old) if old == l => {}
            Some(old) => {
                counts.looks += 1;
                let mut own = Vec::new();
                if old.title != l.title {
                    own.push("its name");
                }
                if old.swatch != l.swatch {
                    own.push("its swatch");
                }
                if old.wears() != l.wears() || old.kind.name() != l.kind.name() {
                    own.push("what it is or wears");
                }
                if let (Kind::Generic { colours: a }, Kind::Generic { colours: c }) = (&old.kind, &l.kind)
                    && a != c
                {
                    own.push("its colours");
                }
                if !own.is_empty() {
                    lines.push(format!("look `{}`: {} changed", l.id, own.join(", ")));
                }
                view_changes(&l.id, old.views(), l.views(), &mut lines, &mut counts);
            }
        }
    }
    for l in b.looks.iter().filter(|l| t.look(&l.id).is_none()) {
        lines.push(format!("look `{}`: removed", l.id));
        counts.looks += 1;
    }
    fn ids(l: &[Look]) -> Vec<&str> {
        l.iter().map(|l| l.id.as_str()).collect()
    }
    if ids(&b.looks) != ids(&t.looks) && b.looks.len() == t.looks.len() {
        lines.push("the looks reordered".to_owned());
    }
    if b.description != t.description {
        counts.description = true;
    }
    lines.push(counts.words());
    lines
}

/// What a take changed, counted.
#[derive(Default)]
struct Counts {
    looks: usize,
    views: usize,
    keys: usize,
    caps: usize,
    displays: usize,
    lights: usize,
    moves: usize,
    description: bool,
}

impl Counts {
    fn words(&self) -> String {
        format!(
            "changed: {} look(s), {} view(s); {} key(s), {} cap(s), {} display(s), {} light(s), {} move(s){}",
            self.looks,
            self.views,
            self.keys,
            self.caps,
            self.displays,
            self.lights,
            self.moves,
            if self.description { "; the description" } else { "" }
        )
    }
}

/// Each view of a look `look` changed from `a` to `b`, by its name (`front`, `front@open`): its frame, scale and poses,
/// and its keys, caps, displays, lights and moves by their ids.
fn view_changes(look: &str, a: &[View], b: &[View], lines: &mut Vec<String>, counts: &mut Counts) {
    for v in b {
        let name = v.name();
        let Some(old) = a.iter().find(|o| o.name() == name) else {
            lines.push(format!("`{look}` {name}: view added"));
            counts.views += 1;
            continue;
        };
        if old == v {
            continue;
        }
        counts.views += 1;
        let mut parts = Vec::new();
        if old.frame != v.frame {
            parts.push("frame changed".to_owned());
        }
        if old.scale != v.scale {
            parts.push("scale changed".to_owned());
        }
        counts.keys += items("key", &old.keys, &v.keys, |k| k.key.clone(), &mut parts);
        counts.caps += items("cap", &old.caps, &v.caps, |c| c.keys.join("_"), &mut parts);
        counts.displays += items("display", &old.screens, &v.screens, |s| s.display.clone(), &mut parts);
        counts.lights += items("light", &old.lights, &v.lights, |l| l.light.clone(), &mut parts);
        counts.moves += items("move", &old.moves, &v.moves, |m| m.to.clone(), &mut parts);
        if parts.is_empty() {
            parts.push("changed".to_owned());
        }
        lines.push(format!("`{look}` {name}: {}", parts.join("; ")));
    }
    for v in a.iter().filter(|o| !b.iter().any(|v| v.name() == o.name())) {
        lines.push(format!("`{look}` {}: view removed", v.name()));
        counts.views += 1;
    }
}

/// The items of a view changed from `a` to `b` (`what` they are: `key`), by their ids (`id`; a second of one id
/// numbered `#2`), said in `parts`: those whose outline or placement changed, those added, those removed, or that only
/// their order did. How many changed, were added or were removed.
fn items<T: PartialEq>(what: &str, a: &[T], b: &[T], id: impl Fn(&T) -> String, parts: &mut Vec<String>) -> usize {
    let named = |v: &[T]| -> Vec<String> {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        v.iter()
            .map(|x| {
                let n = id(x);
                let k = seen.entry(n.clone()).or_insert(0);
                *k += 1;
                if *k == 1 { n } else { format!("{n}#{k}") }
            })
            .collect()
    };
    let (na, nb) = (named(a), named(b));
    fn find<'a, T>(names: &[String], v: &'a [T], n: &str) -> Option<&'a T> {
        names.iter().position(|x| x == n).map(|i| &v[i])
    }
    let mut changed = Vec::new();
    let mut added = Vec::new();
    for (n, x) in nb.iter().zip(b) {
        match find(&na, a, n) {
            None => added.push(format!("`{n}`")),
            Some(old) if old != x => changed.push(format!("`{n}`")),
            Some(_) => {}
        }
    }
    let removed: Vec<String> = na
        .iter()
        .filter(|n| !nb.contains(n))
        .map(|n| format!("`{n}`"))
        .collect();
    for (words, list) in [("changed", &changed), ("added", &added), ("removed", &removed)] {
        if !list.is_empty() {
            parts.push(format!("{what}(s) {words}: {}", list.join(", ")));
        }
    }
    if changed.is_empty() && added.is_empty() && removed.is_empty() && na != nb {
        parts.push(format!("{what}s reordered"));
    }
    changed.len() + added.len() + removed.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_skin::ring::Point;
    use ngfxe_testkit::scratch::TempDir;

    /// The editor's export of `b`, as it writes a copy of a built-in package: an id and a title of the person's own,
    /// every other field as it is, the manifest in its canonical text, the package zipped with every member stored.
    fn exported(b: &Builtin, edit: impl FnOnce(&mut Package)) -> Folder {
        let mut p = b.folder.package.clone();
        p.id = format!("{}-copy", p.id);
        p.title = format!("{} copy", p.title);
        edit(&mut p);
        let zip = Folder::new(p, b.folder.files.clone()).to_stored_zip().unwrap();
        Folder::from_zip(&zip).unwrap().0
    }

    fn built_ins() -> (std::path::PathBuf, Vec<Builtin>, Low) {
        let root = crate::util::tree::repo_root();
        let b = builtin(&root).unwrap();
        let low = fit::low_list(&root).unwrap();
        (root, b, low)
    }

    /// The first built-in package whose first look's first view has a key of its own (no cap's), and that key: an
    /// outline an editor moves alone.
    fn with_a_key(b: &[Builtin]) -> (&Builtin, String) {
        b.iter()
            .find_map(|x| {
                let v = x.folder.package.looks.first()?.views().first()?;
                let in_cap = |k: &str| v.caps.iter().any(|c| c.keys.iter().any(|n| n == k));
                let k = v.keys.iter().find(|k| !in_cap(&k.key))?;
                Some((x, k.key.clone()))
            })
            .expect("a built-in package whose first view has a key of its own")
    }

    /// The built-in package of the most pictures, which has more than one.
    fn most_pictures(b: &[Builtin]) -> &Builtin {
        b.iter()
            .max_by_key(|x| x.folder.package.shipped().len())
            .filter(|x| x.folder.package.shipped().len() > 1)
            .expect("a built-in package of more than one picture")
    }

    /// Every built-in package exported as the editor exports a copy of it and taken back: its built-in found by its
    /// pictures, nothing to take, the manifest byte for byte the built-in's, version included, and nothing written.
    #[test]
    fn every_built_in_comes_back_unchanged() {
        let (root, builtins, low) = built_ins();
        let (mut looks, mut views, mut keys) = (0, 0, 0);
        for b in &builtins {
            let e = exported(b, |_| {});
            let mut r = Report::new("t");
            let plan = plan(&root, &builtins, &[("export".to_owned(), e)], None, &low, &mut r)
                .unwrap()
                .unwrap_or_else(|| panic!("{}: {:?}", b.folder.package.id, r.failures));
            let t = &plan.taken[0];
            assert_eq!(t.target, b.folder.package.id);
            assert!(!t.changed, "{}: {:?}", t.target, t.lines);
            assert_eq!((t.old, t.new), (b.folder.package.version, b.folder.package.version));
            assert_eq!(t.folder.text, b.text, "{}", t.target);
            assert!(plan.fit_list.is_none());
            assert!(r.notes.iter().any(|n| n.contains("nothing to take")), "{:?}", r.notes);
            let scratch = TempDir::new("take-unchanged").unwrap();
            assert!(apply(scratch.path(), &plan, false).unwrap().is_empty());
            assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
            looks += b.folder.package.looks.len();
            views += b.folder.package.looks.iter().map(|l| l.views().len()).sum::<usize>();
            keys += b
                .folder
                .package
                .looks
                .iter()
                .flat_map(|l| l.views())
                .map(|v| v.keys.len())
                .sum::<usize>();
        }
        assert!(
            builtins.len() >= 6 && views >= 17 && keys >= 250,
            "{looks} {views} {keys}"
        );
        eprintln!(
            "skins take: {} built-in packages, {looks} looks, {views} views, {keys} keys taken back with no change",
            builtins.len()
        );
    }

    /// The fit list's text is the file's, as `fit_list_text` writes it: a take that lists nothing new rewrites it
    /// byte for byte.
    #[test]
    fn the_fit_list_is_written_as_it_is() {
        let root = crate::util::tree::repo_root();
        let low = fit::low_list(&root).unwrap();
        assert_eq!(
            fit_list_text(&low.names),
            std::fs::read_to_string(root.join(FIT_LIST)).unwrap()
        );
        let names: Vec<String> = ["a/x/front/1", "b/x/front/1", "b/x/front/2", "d/x/front/1"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let got = |id: &str, e: &[&str]| relisted(&names, id, &e.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            got("b", &["b/x/front/3"]),
            ["a/x/front/1", "b/x/front/3", "d/x/front/1"]
        );
        assert_eq!(got("b", &[]), ["a/x/front/1", "d/x/front/1"]);
        assert_eq!(
            got("c", &["c/y/front/5"]),
            [
                "a/x/front/1",
                "b/x/front/1",
                "b/x/front/2",
                "c/y/front/5",
                "d/x/front/1"
            ]
        );
        assert_eq!(
            got("e", &["e/y/front/5"]).last().map(String::as_str),
            Some("e/y/front/5")
        );
    }

    /// One key's outline moved by half a pixel in the editor: only that outline's line and the version change, the
    /// summary names the key, and the take writes the manifest (and nothing with `--dry-run`).
    #[test]
    fn one_outline_edited_is_the_one_change() {
        let (root, builtins, low) = built_ins();
        let (b, key) = with_a_key(&builtins);
        let e = exported(b, |p| {
            let Kind::Picture { views, .. } = &mut p.looks[0].kind else {
                panic!("a picture look");
            };
            let k = views[0].keys.iter_mut().find(|k| k.key == key).expect("the key");
            match &mut k.outline.points[0] {
                Point::Corner(at) | Point::Rounded { at, .. } => at[0] += 50,
                Point::Curve(c) => c.at[0] += 50,
            }
        });
        let mut r = Report::new("t");
        let plan = plan(&root, &builtins, &[("edited".to_owned(), e)], None, &low, &mut r)
            .unwrap()
            .unwrap_or_else(|| panic!("{:?}", r.failures));
        let t = &plan.taken[0];
        assert!(t.changed);
        assert_eq!((t.old + 1, &t.target), (t.new, &b.folder.package.id));
        let before: Vec<&str> = b.text.lines().collect();
        let after: Vec<&str> = t.folder.text.lines().collect();
        assert_eq!(before.len(), after.len());
        let differ: Vec<(&str, &str)> = before
            .iter()
            .zip(&after)
            .filter(|(x, y)| x != y)
            .map(|(x, y)| (*x, *y))
            .collect();
        assert_eq!(differ.len(), 2, "the version's line and the point's: {differ:?}");
        assert!(differ[0].0.contains("\"version\""), "{differ:?}");
        assert!(
            t.lines.iter().any(|l| l.contains(&format!("key(s) changed: `{key}`"))),
            "{:?}",
            t.lines
        );
        assert!(t.lines.iter().any(|l| l.contains("1 key(s)")), "{:?}", t.lines);
        // written where it is asked; with --dry-run nothing
        let scratch = TempDir::new("take-edit").unwrap();
        let at = scratch.path();
        let manifest = at.join(&t.target).join(MANIFEST);
        std::fs::create_dir_all(at.join(&t.target)).unwrap();
        std::fs::write(&manifest, &b.text).unwrap();
        std::fs::write(at.join(FIT_LIST_NAME), fit_list_text(&low.names)).unwrap();
        let would = apply(at, &plan, true).unwrap();
        assert!(would.contains(&format!("{}/{MANIFEST}", t.target)), "{would:?}");
        assert_eq!(std::fs::read_to_string(&manifest).unwrap(), b.text);
        assert_eq!(
            std::fs::read_to_string(at.join(FIT_LIST_NAME)).unwrap(),
            fit_list_text(&low.names)
        );
        assert_eq!(apply(at, &plan, false).unwrap(), would);
        assert_eq!(std::fs::read_to_string(&manifest).unwrap(), t.folder.text);
    }

    /// A built-in package holding a cap whose outline and its hole both score below the threshold (a ring round a
    /// middle key): a take that changes the package lists the cap once, as the fit list does, and the list is left as
    /// it is.
    #[test]
    fn a_cap_whose_outline_and_hole_score_low_is_listed_once() {
        let (root, builtins, low) = built_ins();
        let mut scratch = Report::new("t");
        let (b, entry) = builtins
            .iter()
            .find_map(|b| {
                let entries: Vec<String> = fit::below(&mut scratch, &b.folder)
                    .into_iter()
                    .filter_map(|r| r.entry)
                    .collect();
                let twice = entries
                    .iter()
                    .find(|e| entries.iter().filter(|x| x == e).count() == 2)?;
                Some((b, twice.clone()))
            })
            .expect("a built-in cap whose outline and hole both score below the threshold");
        assert_eq!(
            low_entries(&mut scratch, &b.folder)
                .iter()
                .filter(|e| **e == entry)
                .count(),
            1
        );
        let e = exported(b, |p| p.description = Some("Corrected by hand.".to_owned()));
        let mut r = Report::new("t");
        let plan = plan(&root, &builtins, &[("edited".to_owned(), e)], None, &low, &mut r)
            .unwrap()
            .unwrap_or_else(|| panic!("{:?}", r.failures));
        assert!(plan.taken[0].changed);
        assert!(plan.fit_list.is_none(), "{:?}", plan.fit_list);
    }

    /// The refusals, each in its words: no built-in, two, a picture changed, a check's finding, `--as` naming a
    /// built-in whose pictures differ; and a manifest of the format before, refused as the app refuses it.
    #[test]
    fn a_take_is_refused_in_words() {
        let (root, builtins, low) = built_ins();
        let words = |bs: &[Builtin], e: Folder, named: Option<&str>| {
            let mut r = Report::new("t");
            let p = plan(&root, bs, &[("in".to_owned(), e)], named, &low, &mut r).unwrap();
            assert!(p.is_none());
            r.failures.join("\n")
        };
        let (n, _) = with_a_key(&builtins);
        let m = most_pictures(&builtins);
        let other = builtins
            .iter()
            .find(|x| x.folder.package.id != n.folder.package.id)
            .expect("two built-in packages");
        // no built-in: every picture of it changed, none a built-in's
        let mut e = exported(n, |_| {});
        for bytes in e.files.values_mut() {
            bytes.push(0);
        }
        assert!(words(&builtins, e, None).contains("none of its pictures is a built-in package's"));
        // two: a built-in and its twin hold the same pictures
        let mut twin = n.clone();
        twin.folder.package.id = "zz-twin".to_owned();
        let two = [n.clone(), twin];
        let w = words(&two, exported(n, |_| {}), None);
        assert!(
            w.contains(&format!(
                "more than one built-in package ({}, zz-twin)",
                n.folder.package.id
            )),
            "{w}"
        );
        // a picture changed: the one built-in sharing the others, the changed one named
        let mut e = exported(m, |_| {});
        let back = m.folder.package.shipped()[1].to_owned();
        e.files.get_mut(&back).unwrap().push(0);
        let w = words(&builtins, e, None);
        assert!(
            w.contains(&format!(
                "{back} is not {}'s picture of that name (changed)",
                m.folder.package.id
            )),
            "{w}"
        );
        // a check's finding: a key placed twice on a view
        let e = exported(n, |p| {
            let Kind::Picture { views, .. } = &mut p.looks[0].kind else {
                panic!("a picture look");
            };
            let k = views[0].keys[0].clone();
            views[0].keys.push(k);
        });
        let w = words(&builtins, e, None);
        assert!(w.contains("the skin check refuses it"), "{w}");
        // --as naming a built-in whose pictures are not its
        let w = words(&builtins, exported(n, |_| {}), Some(&other.folder.package.id));
        assert!(
            w.contains(&format!("its pictures are not {}'s", other.folder.package.id))
                && w.contains("(added)")
                && w.contains("(removed)"),
            "{w}"
        );
        let w = words(&builtins, exported(n, |_| {}), Some("zz-9"));
        assert!(w.contains("--as zz-9: no built-in package has that id"), "{w}");
        // the format before, in the app's words
        let scratch = TempDir::new("take-four").unwrap();
        std::fs::write(
            scratch.path().join(MANIFEST),
            r#"{"schema": "ngfxe.skin/4", "id": "zz-1-copy", "title": "t", "version": 1, "author": "a"}"#,
        )
        .unwrap();
        let refused = read(scratch.path()).err().unwrap();
        assert_eq!(refused, ngfxe_skin::v5::not_read("ngfxe.skin/4"));
        assert!(
            refused.contains("made for an older ngfxe (`ngfxe.skin/4`)"),
            "{refused}"
        );
    }

    /// The command's words: a package, `--as` with its id and with one package only, `--dry-run`.
    #[test]
    fn the_command_takes_its_words() {
        let root = crate::util::tree::repo_root();
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(command(&root, &[]).is_err());
        assert!(command(&root, &args(&["a.ngfxe-skin", "--as"])).is_err());
        assert!(command(&root, &args(&["a", "b", "--as", "zz-1"])).is_err());
        assert!(command(&root, &args(&["a", "--frob"])).is_err());
        // a path that does not read is a finding, not an error, and nothing is written
        assert!(!command(&root, &args(&["no-such.ngfxe-skin", "--dry-run"])).unwrap());
        // an export, unchanged and edited, read from its file and taken with --dry-run: the tree as it was
        let builtins = builtin(&root).unwrap();
        let b = &builtins[0];
        let on_disk = |b: &Builtin| std::fs::read(b.dir.join(MANIFEST)).unwrap();
        let before = (on_disk(b), std::fs::read(root.join(FIT_LIST)).unwrap());
        let scratch = TempDir::new("take-command").unwrap();
        let file = |name: &str, f: &Folder| {
            let at = scratch.path().join(name);
            std::fs::write(&at, f.to_stored_zip().unwrap()).unwrap();
            at.to_string_lossy().into_owned()
        };
        let same = file("same.ngfxe-skin", &exported(b, |_| {}));
        assert!(command(&root, &args(&[&same, "--dry-run"])).unwrap());
        let edited = file(
            "edited.ngfxe-skin",
            &exported(b, |p| p.description = Some("Corrected by hand.".to_owned())),
        );
        assert!(command(&root, &args(&[&edited, "--as", &b.folder.package.id, "--dry-run"])).unwrap());
        assert_eq!(before, (on_disk(b), std::fs::read(root.join(FIT_LIST)).unwrap()));
    }
}
