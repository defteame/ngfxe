// SPDX-License-Identifier: MPL-2.0

//! `skins fit [--originals DIR] [--only PKG[/LOOK]] [--keys A,B] [--own] [--score] [--write] [--report FILE]`: every
//! built-in picture view's key outlines scored against the caps' edges in its picture and fitted to them
//! (`ngfxe_skin::fit`; `docs/architecture/apps.md#phone-skins`), each outline an `ngfxe.skin/5` ring. The picture is
//! the view's original where `--originals` holds it (read at its cutout's scale), else the package's picture. An SVG
//! view is neither fitted nor scored.
//!
//! Per view: each key fitted alone (its own numbers, or — where its outline wobbles, or its Béziers cannot reach its
//! edge — redrawn as a fair closed spline) onto its cap's edges: along each normal, where the cap ends as its own face
//! shows it (`edges::Band`: the gap darker than a bevel or a shading band beyond the face, or the keymat's colour), not
//! the strongest change near where it started. The keypad's plane found from the middles of the symmetric pairs
//! (`1`/`3`, `4`/`6`, `7`/`9`, `*`/`#`, `send`/`end`, `lsk`/`rsk`, `left`/`right`) and of the middle column's keys
//! (`2`, `5`, `8`, `0`, `up`, `down`, `select`): its axis a fitted line and its keystone across it (`symmetry::frame`;
//! with fewer than two pairs the line alone, the view's row saying so). Then always: each pair fitted again as one
//! shape on both caps' edges, the better its master and the other its mirror image in the plane (where one cap shows no
//! edge, its partner's holds it), and each key of the middle column tied to its own mirror image. A cap of several keys
//! (the view's `caps`) is fitted as one outline — and the hole a centre key sits in, where it has one — redrawn as a
//! fair spline, a pair of caps as one shape mirrored and a cap of the middle its own mirror image; its keys' outlines
//! are then cut from it along the gaps between them as they are, a pair's right key the left's cut mirrored. Two keys
//! that share a pixel are fitted again, each kept clear of the other, a pair still one shape mirrored. A side key
//! (placed where the picture shows only its rim) and a pinned key or cap (set by hand) are scored but never moved. With
//! `--write` the fitted outlines are written into each package's manifest, as `/5`'s canonical text; `--report` writes
//! every key's and cap's score before and after, both outlines' points, the frame and each pair's and middle key's
//! mirror gap before and after, as JSON.

use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_skin::fit::cap;
use ngfxe_skin::fit::curve::{Axis, Curve};
use ngfxe_skin::fit::edges::{self, Band, Luma, Score};
use ngfxe_skin::fit::symmetry::{self, CENTRE, Frame, PAIRS, Part};
use ngfxe_skin::fit::{self as fitting, Job, Member, Model, placed};
use ngfxe_skin::picture;
use ngfxe_skin::v5::{self, Folder, Side, View};
use serde_json::{Value, json};

use crate::checks::skins::DIR;
use crate::checks::skins::originals::Originals;

/// The built-in packages as folders, in their folders' order, each opened from its folder's files
/// (`v5::Folder::from_files`).
///
/// # Errors
/// A folder that cannot be listed or read, or a package that does not open.
pub(crate) fn packages(root: &Path) -> Result<Vec<(std::path::PathBuf, Folder)>> {
    let dir = root.join(DIR);
    let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(v5::MANIFEST).is_file())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|d| {
            let mut files = Vec::new();
            for e in std::fs::read_dir(&d).with_context(|| format!("cannot list {}", d.display()))? {
                let p = e?.path();
                if p.is_file() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    files.push((
                        name,
                        std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?,
                    ));
                }
            }
            let (folder, _) = Folder::from_files(files).map_err(|e| anyhow::anyhow!("{}: {e}", d.display()))?;
            Ok((d, folder))
        })
        .collect()
}

/// The arguments.
struct Args {
    originals: Option<std::path::PathBuf>,
    only: Option<String>,
    write: bool,
    score_only: bool,
    report: Option<std::path::PathBuf>,
    /// Only these outlines fitted (keys by name, a cap as `cap a+b`, its hole as `hole a+b`), the rest kept as they are.
    keys: Option<Vec<String>>,
    /// Keys fitted by their own numbers alone, never redrawn as splines (outlines mapped from another picture of the
    /// phone, their shapes kept).
    own: bool,
}

/// The arguments of `skins fit` (its usage is the command's lines of xtask's usage).
fn args(rest: &[String]) -> Result<Args> {
    let usage = || crate::commands::usage_of("skins");
    let mut a = Args {
        originals: None,
        only: None,
        write: false,
        score_only: false,
        report: None,
        keys: None,
        own: false,
    };
    let mut it = rest.iter().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--originals" => a.originals = Some(it.next().with_context(usage)?.into()),
            "--only" => a.only = Some(it.next().with_context(usage)?.clone()),
            "--report" => a.report = Some(it.next().with_context(usage)?.into()),
            "--write" => a.write = true,
            "--score" => a.score_only = true,
            "--own" => a.own = true,
            "--keys" => a.keys = Some(it.next().with_context(usage)?.split(',').map(str::to_owned).collect()),
            _ => anyhow::bail!("{}", usage()),
        }
    }
    Ok(a)
}

/// `cargo xtask skins fit …`.
///
/// # Errors
/// A package or picture that cannot be read, a manifest that cannot be written.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let a = args(rest)?;
    let originals = a.originals.as_deref().map(Originals::new);
    let mut report = Vec::new();
    let mut failing = 0usize;
    for (dir, folder) in packages(root)? {
        let id = folder.package.id.clone();
        if a.only
            .as_deref()
            .is_some_and(|o| o.split('/').next() != Some(id.as_str()))
        {
            continue;
        }
        let mut m = folder.package.clone();
        for li in 0..m.looks.len() {
            let look_id = m.looks[li].id.clone();
            if let Some(o) = &a.only
                && let Some((_, s)) = o.split_once('/')
                && s != look_id
            {
                continue;
            }
            for vi in 0..m.looks[li].views().len() {
                let view = &m.looks[li].views()[vi];
                if view.picture.is_svg() {
                    continue;
                }
                let (pic, scale, source) = picture_of(&folder, view, originals.as_ref())?;
                let view_id = view.name();
                let run = Run {
                    score_only: a.score_only,
                    only: a.keys.as_deref(),
                    own: a.own,
                    rings: a.report.is_some(),
                };
                let out = fit_view(view, &pic, scale, run);
                failing += out.failing;
                println!("{id}/{look_id}/{view_id} ({source}):");
                if let Some(f) = &out.frame {
                    println!("  frame: {}", f.words());
                }
                for r in out.keys.iter().chain(&out.caps) {
                    println!("  {}", line(r));
                }
                for r in &out.symmetry {
                    let w = |k: &str| r.get(k).and_then(|v| v.get(1)).and_then(Value::as_f64).unwrap_or(0.0);
                    println!(
                        "  mirror gap {:>12} before {:5.2} px after {:5.2} px",
                        r.get("keys").and_then(Value::as_str).unwrap_or("?"),
                        w("before"),
                        w("after")
                    );
                }
                if let Some(views) = m.looks[li].views_mut()
                    && let Some(v) = views.get_mut(vi)
                {
                    apply(v, &out);
                }
                let (keys, caps): (Vec<Value>, Vec<Value>) = (
                    out.keys.iter().map(Row::json).collect(),
                    out.caps.iter().map(Row::json).collect(),
                );
                report.push(json!({
                    "package": id, "look": look_id, "view": view_id, "source": source, "scale": scale,
                    "frame": out.frame.map(|f| json!({
                        "words": f.words(), "plane": f.plane, "at": f.axis.at, "dir": f.axis.dir,
                        "keystone": f.axis.keystone,
                        "skew": f.axis.skew,
                    })),
                    "keys": keys, "caps": caps,
                    "symmetry": out.symmetry,
                }));
            }
        }
        if a.write {
            let text = m.to_json();
            if text != folder.text {
                std::fs::write(dir.join(v5::MANIFEST), &text)
                    .with_context(|| format!("cannot write {DIR}/{id}/{}", v5::MANIFEST))?;
                println!("{id}: written");
            }
        }
    }
    if let Some(f) = &a.report {
        std::fs::write(f, serde_json::to_string(&report)?).with_context(|| format!("cannot write {}", f.display()))?;
    }
    println!("skins fit: {failing} outline(s) below the threshold after the fit");
    Ok(true)
}

/// A view's fitted outlines written into it: each key's outline but a placed one's (a side key's, a pinned one's:
/// never in `fitted`), each cap's outline and hole, each as its ring ([`Curve::ring`]; one that cannot be written as a
/// ring left as it was).
fn apply(view: &mut View, out: &ViewFit) {
    for (i, c) in &out.fitted {
        if let (Some(k), Some(r)) = (view.keys.get_mut(*i), c.ring()) {
            k.outline = r;
        }
    }
    for (i, outer, hole) in &out.fitted_caps {
        if let (Some(c), Some(r)) = (view.caps.get_mut(*i), outer.ring()) {
            c.outline = r;
            c.hole = hole.as_ref().and_then(Curve::ring).or_else(|| c.hole.clone());
        }
    }
}

/// A raster picture of a package decoded by its file's kind.
fn decode(bytes: &[u8], file: &str) -> Result<ngfxe_skin::Picture> {
    let format = v5::format_of(file).with_context(|| format!("{file}: not a picture this tool reads"))?;
    picture::decode(bytes, format).map_err(|e| anyhow::anyhow!("{file}: {e}"))
}

/// A view's picture as luminance's source: its original (from `originals`) where held there, else its own; the scale
/// (picture pixels an outline pixel) and which it was.
fn picture_of(
    folder: &Folder,
    v: &View,
    originals: Option<&Originals<'_>>,
) -> Result<(ngfxe_skin::Picture, f64, String)> {
    let id = &folder.package.id;
    if let (Some(held), Some(o)) = (originals, v.picture.original.as_ref())
        && let Some(bytes) = held.read(id, o)?
    {
        let pic = decode(&bytes, &o.file)?;
        let size = folder.sizes().get(&v.picture.file).copied();
        let scale = size.map_or(1.0, |s| pic.width as f64 / f64::from(s[0]));
        return Ok((pic, scale, format!("original {}", o.file)));
    }
    let bytes = folder
        .file(&v.picture.file)
        .with_context(|| format!("{id}: no {}", v.picture.file))?;
    Ok((
        decode(bytes, &v.picture.file)?,
        1.0,
        format!("picture {}", v.picture.file),
    ))
}

/// A score as JSON.
fn score_json(s: &Score) -> Value {
    json!({
        "seen": round(s.seen, 3), "on": round(s.on, 3), "mean": round(s.mean, 3), "worst": round(s.worst, 1),
        "blind": round(s.blind, 1),
        "wobbles": s.wobbles, "pass": s.passes(),
    })
}

fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

fn ring_json(c: &Curve) -> Value {
    Value::Array(
        c.fine(0.5)
            .iter()
            .map(|a| json!([round(a.p[0], 2), round(a.p[1], 2)]))
            .collect(),
    )
}

/// A score's number as the report gives it: rounded to `places`, and 0 where it is no number (JSON's `null`).
fn shown(v: f64, places: i32) -> f64 {
    Some(round(v, places)).filter(|r| r.is_finite()).unwrap_or(0.0)
}

/// A row as `skins fit` prints it: its edge named where it is not its cap's.
fn line(r: &Row) -> String {
    let s = |x: &Score| -> String {
        format!(
            "on {:.0}% mean {:.2} worst {:.1} wob {}",
            shown(x.on, 3) * 100.0,
            shown(x.mean, 3),
            shown(x.worst, 1),
            x.wobbles,
        )
    };
    let edge = Some(r.edge.as_str()).filter(|e| *e != "cap" && !e.is_empty());
    format!(
        "{:>12} {:<9} before [{}] after [{}] {}{}",
        r.name,
        r.how,
        s(&r.before),
        s(&r.after),
        r.note,
        edge.map_or_else(String::new, |e| format!(" [edge: {e}]")),
    )
}

/// One outline's row of a view's fit: what it is, how it was fitted and on which edge, its scores before and after.
struct Row {
    role: Role,
    /// A key's name, a cap's `cap a+b` or its hole's `hole a+b`.
    name: String,
    /// The cap it is part of (a cap's key, outline or hole), by its index in the view's caps.
    cap: Option<usize>,
    /// How it was fitted (`hand-set`: a shape set by hand, never moved).
    how: String,
    /// The edge it was fitted on: its cap's (`cap`), else the strongest, with why.
    edge: String,
    note: String,
    /// Placed rather than traced, or a cap's key: not moved by the fit.
    placed: bool,
    before: Score,
    after: Score,
    /// Whether it passes after the fit (a tied pair's: together, and each its floor), or is not held to the threshold
    /// (a placed outline, a cap's key).
    pass_after: bool,
    /// The outline it is tied to as one shape, mirrored: its name, the two's score together, and whether this one
    /// clears its own floor.
    pair: Option<(String, Score, bool)>,
    /// Its outline before and after, sampled every half pixel: only for the report (`--report`).
    rings: Option<[Value; 2]>,
}

impl Row {
    /// The report's row: its scores, its pair's, and both outlines where the run sampled them.
    fn json(&self) -> Value {
        let mut v = json!({
            "key": self.name, "how": self.how, "edge": self.edge, "note": self.note, "placed": self.placed,
            "before": score_json(&self.before), "after": score_json(&self.after), "pass_after": self.pass_after,
        });
        if let Some(row) = v.as_object_mut() {
            if let Some([before, after]) = &self.rings {
                row.insert("ring_before".to_owned(), before.clone());
                row.insert("ring_after".to_owned(), after.clone());
            }
            if let Some((name, together, floor)) = &self.pair {
                row.insert("pair".to_owned(), json!(name));
                row.insert("together".to_owned(), score_json(together));
                row.insert("floor".to_owned(), json!(floor));
            }
        }
        v
    }
}

/// What an outline of a view is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A key's own outline.
    Key,
    /// A cap's outline.
    Outline,
    /// A cap's hole.
    Hole,
}

/// One outline being fitted: a key's, or a cap's (its outline or its hole).
struct Unit {
    /// The key's index in the view's keys (a key), or none (a cap's).
    index: Option<usize>,
    role: Role,
    name: String,
    before: Curve,
    after: Curve,
    how: String,
    note: String,
    placed: bool,
    /// The cap it is part of (a key of a cap: its outline is cut from the cap's; a cap's outline or hole).
    cap: Option<usize>,
    luma: Luma,
    /// Its edge's direction where it is known: a hole's, its cap's outline's turned round (the groove darker than the
    /// cap); a key's in a hole, its cap's outline's.
    polarity: Option<f64>,
    /// Its edge the outermost strong enough (a hole: the groove's outer wall, beyond a bevel inside it).
    outer: bool,
    /// Held as it is: not on the run's list of outlines to fit (`--keys`).
    held: bool,
    /// The picture's pixels a millimetre over 12, at least 1 (the score's worst stretch and the fit's farthest move
    /// in a reference picture's pixels).
    per: f64,
    /// Its cap's face as its core shows where it starts: its edge where the cap ends, the gap beyond a bevel or a
    /// shading band ([`Band`]); none for a hole (the groove's outer wall) and a key in one (a dish's own edge), and
    /// where too few of its samples see their cap's edge ([`BAND_SEEN`]).
    band: Option<Band>,
    /// The share of its samples that saw their cap's edge where it started, where it has a face to read.
    band_seen: Option<f64>,
    /// Pinned, set by hand from the photo: placed, never moved.
    hand_set: bool,
}

impl Unit {
    fn score(&self, c: &Curve) -> Score {
        let mut s = edges::score_with(&self.luma, c, self.polarity, self.outer, self.band.as_ref()).0;
        s.per = self.per;
        s
    }

    /// Its score as the threshold judges it: the better of its cap's edges' ([`Band`]) and the strongest change's, so
    /// an outline on its cap's edge by either reading of the picture passes and one fitted to nothing fails both.
    fn judged(&self, c: &Curve) -> Score {
        let s = self.score(c);
        if self.band.is_none() {
            return s;
        }
        let mut t = edges::score_as(&self.luma, c, self.polarity, self.outer).0;
        t.per = self.per;
        if better(&t, &s) { t } else { s }
    }

    fn member(&self, clear: &[Curve]) -> Member<'_> {
        Member {
            mirror: None,
            luma: &self.luma,
            clear: clear.to_vec(),
            polarity: self.polarity,
            outer: self.outer,
            band: self.band,
        }
    }

    fn is_cap_key(&self) -> bool {
        self.role == Role::Key && self.cap.is_some()
    }
}

/// A cap: its keys' units, its outline's unit and its hole's.
struct CapUnits {
    index: usize,
    /// Its keys round its middle (or its two keys).
    keys: Vec<usize>,
    /// The key in its middle, where the picture shows no edge of its own (a dish's centre): kept as it is, the
    /// others cut round it a gap away.
    centre: Option<usize>,
    outer: usize,
    hole: Option<usize>,
}

/// The outlines a cap's keys are cut along (the gaps between them as they are), made symmetric about the axis where
/// the cap's keys mirror each other: a key of the middle column its own mirror image, a pair's right key its left's
/// mirrored.
fn cut_keys(us: &[Unit], c: &CapUnits, axis: Option<&Axis>) -> Vec<Curve> {
    let Some(axis) = axis else {
        return c.keys.iter().map(|&i| us[i].before.clone()).collect();
    };
    c.keys
        .iter()
        .map(|&i| {
            let name = us[i].name.as_str();
            let left = PAIRS.iter().find(|(_, b)| *b == name).map(|(a, _)| *a);
            let mate = left.and_then(|a| c.keys.iter().copied().find(|&j| us[j].name == a));
            match (CENTRE.contains(&name), mate) {
                (true, _) => fitting::symmetric(&us[i].before, fitting::spline_points(&us[i].before), axis),
                (false, Some(j)) => us[j].before.mirrored(axis),
                _ => us[i].before.clone(),
            }
        })
        .collect()
}

/// What a cap's keys round its middle are cut round: its hole, or its middle key moved out by the gap between it and
/// them as they are (that key kept as it is, or made its own mirror image about the axis where it is of the middle
/// column).
fn inner(us: &mut [Unit], c: &CapUnits, axis: Option<&Axis>) -> Option<Curve> {
    match c.centre {
        Some(m) => {
            if let Some(axis) = axis
                && CENTRE.contains(&us[m].name.as_str())
                && !us[m].held
            {
                let sym = fitting::symmetric(&us[m].before, fitting::spline_points(&us[m].before), axis);
                if valid(&sym) {
                    us[m].after = sym;
                }
            }
            let mid = us[m].after.clone();
            let mut gaps: Vec<f64> = c
                .keys
                .iter()
                .filter_map(|&k| cap::cut_between(&mid, &us[k].before, 14.0))
                .map(|x| x.gap)
                .collect();
            gaps.sort_by(f64::total_cmp);
            let gap = gaps.get(gaps.len() / 2).copied().unwrap_or(4.0);
            us[m].note = if us[m].after == us[m].before {
                format!("the middle of its cap, kept as it is; the others cut {gap:.1} px round it")
            } else {
                format!("the middle of its cap, made its own mirror image; the others cut {gap:.1} px round it")
            };
            Some(mid.offset(gap))
        }
        None => c.hole.map(|h| us[h].after.clone()),
    }
}

/// The key of several that sits in the middle of the others: its middle inside the polygon of theirs.
fn centre_key(us: &[Unit], members: &[usize]) -> Option<usize> {
    if members.len() < 4 {
        return None;
    }
    members.iter().copied().find(|&k| {
        let at = fitting::centroid(&us[k].before);
        let mut others: Vec<[f64; 2]> = members
            .iter()
            .filter(|&&o| o != k)
            .map(|&o| fitting::centroid(&us[o].before))
            .collect();
        let mx = others.iter().map(|p| p[0]).sum::<f64>() / others.len() as f64;
        let my = others.iter().map(|p| p[1]).sum::<f64>() / others.len() as f64;
        others.sort_by(|a, b| (a[1] - my).atan2(a[0] - mx).total_cmp(&(b[1] - my).atan2(b[0] - mx)));
        ngfxe_skin::geom::ring_contains(&others, at[0], at[1])
    })
}

/// What a view's fit gives.
#[derive(Default)]
struct ViewFit {
    keys: Vec<Row>,
    caps: Vec<Row>,
    fitted: Vec<(usize, Curve)>,
    fitted_caps: Vec<(usize, Curve, Option<Curve>)>,
    failing: usize,
    /// The mirror frame, where the view has pairs to find it.
    frame: Option<Frame>,
    /// Each pair's and middle key's mirror gap before and after ([`symmetry_rows`]).
    symmetry: Vec<Value>,
}

/// Whether an outline is all curves and lines, no rounded corner (whose radius a spline would not keep).
fn only_beziers(c: &Curve) -> bool {
    !c.anchors().iter().any(|a| a.is_rounded())
}

fn job<'a>(master: &Curve, model: Model, members: Vec<Member<'a>>, tie: Option<Axis>) -> Job<'a> {
    Job {
        master: master.clone(),
        model,
        members,
        tie,
    }
}

/// An outline redrawn as a spline: the best of a few counts of control points from `k`.
fn spline_fit(u: &Unit, c: &Curve, k: usize, clear: &[Curve], tie: Option<Axis>) -> (Curve, usize) {
    let mut best: Option<(Curve, Score, usize)> = None;
    for k in [k, k + 4, k + 8] {
        let f = fitting::fit(&job(c, Model::Spline(k), vec![u.member(clear)], tie));
        let s = u.score(&f);
        if valid(&f) && best.as_ref().is_none_or(|(_, b, _)| better(&s, b)) {
            best = Some((f, s, k));
        }
        if s.passes() {
            break;
        }
    }
    best.map_or_else(|| (c.clone(), 0), |(f, _, k)| (f, k))
}

/// A key fitted alone from `c`: its own numbers, or redrawn as a spline where it wobbles or its own cannot reach its
/// edge; an outline that passes already moved by its own numbers alone, and kept where that is no better.
fn fit_alone(u: &Unit, c: &Curve, clear: &[Curve]) -> (Curve, String) {
    let k = fitting::spline_points(c);
    let own = fitting::fit(&job(c, Model::Own, vec![u.member(clear)], None));
    let so = u.score(&own);
    let was = u.score(c);
    if was.passes() {
        return if so.passes() && so.mean <= was.mean && valid(&own) {
            (own, "own".to_owned())
        } else {
            (c.clone(), "kept".to_owned())
        };
    }
    if (edges::wobbles(c) > 0 || !so.passes()) && only_beziers(c) {
        let (f, k) = spline_fit(u, c, k, clear, None);
        let sf = u.score(&f);
        if near(c, &f, u.per) && (!near(c, &own, u.per) || edges::wobbles(c) > 0 || better(&sf, &so)) {
            return (f, format!("spline{k}"));
        }
        let why = format!(
            "own (a spline {:.1} px from it at most, it {:.1} px on average from the spline)",
            edges::max_distance(&f, c),
            edges::mean_distance(c, &f)
        );
        if near(c, &own, u.per) && valid(&own) {
            return (own, why);
        }
    }
    if near(c, &own, u.per) && valid(&own) {
        (own, "own".to_owned())
    } else {
        (c.clone(), "kept".to_owned())
    }
}

/// Whether score `a` is better than `b`: passing first, then fewer wobbles, then the mean offset.
fn better(a: &Score, b: &Score) -> bool {
    (a.passes(), std::cmp::Reverse(a.wobbles)) > (b.passes(), std::cmp::Reverse(b.wobbles))
        || ((a.passes(), a.wobbles) == (b.passes(), b.wobbles) && a.mean + (1.0 - a.on) < b.mean + (1.0 - b.on))
}

fn model_of(how: &str) -> Model {
    how.strip_prefix("spline")
        .and_then(|k| k.parse().ok())
        .map_or(Model::Own, Model::Spline)
}

fn valid(c: &Curve) -> bool {
    fitting::valid(c)
}

/// The farthest a fit may move an outline from where it was, pixels: further is a wrong edge taken.
const MOVE_MAX: f64 = 10.0;

/// Whether a fit stayed near where it started: no point of it far from the start, and the start on average near it (a
/// hook of the start's may be left behind).
fn near(before: &Curve, after: &Curve, per: f64) -> bool {
    edges::max_distance(after, before) <= MOVE_MAX * per && edges::mean_distance(before, after) <= MOVE_MAX * per / 3.0
}

/// A cap's spline's control points: one every 20 of a reference picture's pixels of its outline (`per`: this picture's
/// pixels one of those), a multiple of four, 12 to 40.
fn cap_points(c: &Curve, per: f64) -> usize {
    let len = c.samples(1.0).len() as f64 / per;
    // in range: 12 to 40
    ((len / 20.0 / 4.0).round() * 4.0).clamp(12.0, 40.0) as usize
}

/// An outline's bounds, `[x0, y0, x1, y1]`.
fn bounds(c: &Curve) -> [f64; 4] {
    c.fine(1.0).iter().fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |b, a| [b[0].min(a.p[0]), b[1].min(a.p[1]), b[2].max(a.p[0]), b[3].max(a.p[1])],
    )
}

/// Whether an outline is (near) its own mirror image.
fn self_mirror(c: &Curve, axis: &Axis) -> bool {
    edges::mean_distance(&c.mirrored(axis), c) <= 4.0
}

fn inside(ring: &Curve, p: [f64; 2]) -> bool {
    ngfxe_skin::geom::ring_contains(&ring.fine(1.0).iter().map(|a| a.p).collect::<Vec<_>>(), p[0], p[1])
}

/// How a view is fitted: scored only, these outlines alone (`--keys`), keys by their own numbers alone (`--own`); and
/// whether each outline is sampled for the report (`--report`).
#[derive(Clone, Copy, Default)]
pub(crate) struct Run<'a> {
    score_only: bool,
    only: Option<&'a [String]>,
    own: bool,
    rings: bool,
}

/// A view's keys and caps fitted.
#[inline(never)]
fn fit_view(v: &View, pic: &ngfxe_skin::Picture, scale: f64, run: Run<'_>) -> ViewFit {
    if v.keys.is_empty() {
        return ViewFit::default();
    }
    let (mut us, caps) = units(v, pic, scale);
    let before = hold_and_fit(&mut us, run);
    // the frame from the keys fitted alone (scored only: as they are)
    let mut frame = frame_of(&us, &caps, v);
    if !run.score_only {
        // tied in that frame, then again in the frame the tied outlines give, until it stands still: the symmetry
        // test finds the frame from the outlines as stored and holds them to it, and where the plane rests on few
        // pairs (two) the two frames differ
        for round in 1..=FRAME_ROUNDS {
            let axis = frame.map(|f| f.axis);
            if let Some(axis) = &axis {
                tie_all(&mut us, &caps, v, axis);
            }
            fit_holes(&mut us, &caps, axis);
            cut_caps(&mut us, &caps, axis.as_ref());
            if let Some(axis) = &axis {
                mirror_cap_keys(&mut us, axis);
            }
            clear_clashes(&mut us, &caps, axis);
            let again = frame_of(&us, &caps, v);
            let moved = match (&axis, &again) {
                (Some(a), Some(b)) => frame_moved(&us, a, &b.axis),
                _ => 0.0,
            };
            if round == FRAME_ROUNDS || moved <= FRAME_STILL {
                break;
            }
            frame = again;
        }
    }
    let tied = tied_pairs(&us, &caps, v, frame.as_ref().map(|f| &f.axis));
    let mut out = rows(&us, &caps, &before, &tied, run.rings);
    if let Some(f) = frame {
        out.symmetry = symmetry_rows(&us, &f.axis);
    }
    out.frame = frame;
    out
}

/// The most rounds of ties a view's frame is found again for ([`fit_view`]).
const FRAME_ROUNDS: usize = 3;

/// A frame that moves the mirror image of no outline's point by more than this (pixels) stands still.
const FRAME_STILL: f64 = 0.05;

/// How far the mirror image of the view's outlines moves from frame `a` to frame `b`, at most (pixels): over their
/// points a few pixels apart.
fn frame_moved(us: &[Unit], a: &Axis, b: &Axis) -> f64 {
    us.iter()
        .flat_map(|u| u.after.samples(4.0))
        .map(|s| {
            let (x, y) = (a.mirror(s.p), b.mirror(s.p));
            (x[0] - y[0]).hypot(x[1] - y[1])
        })
        .fold(0.0, f64::max)
}

/// Each pair's and middle key's mirror gap in the frame ([`symmetry::gap`]), before the fit and after: `[mean, worst]`.
fn symmetry_rows(us: &[Unit], axis: &Axis) -> Vec<Value> {
    let key = |n: &str| {
        us.iter()
            .position(|u| u.name == n && u.role == Role::Key && (!u.placed || u.held))
    };
    let gap = |a: &Curve, b: &Curve| {
        let (mean, worst) = symmetry::gap(a, b, axis);
        json!([round(mean, 2), round(worst, 2)])
    };
    PAIRS
        .iter()
        .map(|(a, b)| (*a, *b))
        .chain(CENTRE.iter().map(|c| (*c, *c)))
        .filter_map(|(a, b)| {
            let (i, j) = (key(a)?, key(b)?);
            Some(json!({
                "keys": if a == b { a.to_owned() } else { format!("{a}|{b}") },
                "before": gap(&us[i].before, &us[j].before),
                "after": gap(&us[i].after, &us[j].after),
            }))
        })
        .collect()
}

/// A view's outlines as units to fit: its keys', and each cap's outline and hole, each with its picture's window.
#[inline(never)]
fn units(v: &View, pic: &ngfxe_skin::Picture, scale: f64) -> (Vec<Unit>, Vec<CapUnits>) {
    let per = per_of(v);
    let window = |c: &Curve| Luma::of(pic, scale, bounds(c), 16.0 * per).with_unit(per);
    let unit = |index: Option<usize>, role: Role, name: String, c: Curve, cap: Option<usize>, placed: bool| Unit {
        index,
        role,
        name,
        luma: window(&c),
        before: c.clone(),
        after: c,
        how: String::new(),
        note: String::new(),
        placed,
        cap,
        polarity: None,
        outer: false,
        held: false,
        per,
        band: None,
        band_seen: None,
        hand_set: false,
    };
    let mut us: Vec<Unit> = Vec::new();
    for (i, k) in v.keys.iter().enumerate() {
        let cap = v.caps.iter().position(|c| c.keys.contains(&k.key));
        let is_placed = placed(&k.key, k.pinned);
        us.push(unit(
            Some(i),
            Role::Key,
            k.key.clone(),
            Curve::of_ring(&k.outline),
            cap,
            is_placed,
        ));
        if let Some(u) = us.last_mut() {
            u.hand_set = k.pinned;
        }
    }
    // the caps, their outlines as they are
    let mut caps: Vec<CapUnits> = Vec::new();
    for (ci, c) in v.caps.iter().enumerate() {
        let members: Vec<usize> = c
            .keys
            .iter()
            .filter_map(|n| us.iter().position(|u| &u.name == n && u.role == Role::Key))
            .collect();
        if members.len() < 2 {
            continue;
        }
        let (outer, hole) = (Curve::of_ring(&c.outline), c.hole.as_ref().map(Curve::of_ring));
        let joined = c.keys.join("+");
        us.push(unit(
            None,
            Role::Outline,
            format!("cap {joined}"),
            outer,
            Some(ci),
            false,
        ));
        let oi = us.len() - 1;
        let hi = hole.map(|h| {
            us.push(unit(None, Role::Hole, format!("hole {joined}"), h, Some(ci), false));
            us.len() - 1
        });
        // the hole's edge runs the other way from the cap's outline's, the groove's outer wall; a key in the hole has
        // the cap's own
        if let Some(h) = hi {
            let pol = edges::score(&us[oi].luma, &us[oi].before).0.polarity;
            us[h].polarity = Some(-pol);
            us[h].outer = true;
            for k in 0..us.len() {
                if us[k].role == Role::Key
                    && us[k].cap.is_none()
                    && inside(&us[h].before, fitting::centroid(&us[k].before))
                {
                    us[k].polarity = Some(pol);
                }
            }
        }
        // a cap set by hand: its outline and its hole placed as they are, never fitted again; its keys cut from it
        if c.pinned {
            for i in std::iter::once(oi).chain(hi) {
                us[i].placed = true;
                us[i].hand_set = true;
            }
        }
        let centre = if hi.is_none() { centre_key(&us, &members) } else { None };
        caps.push(CapUnits {
            index: ci,
            keys: members.iter().copied().filter(|&k| Some(k) != centre).collect(),
            centre,
            outer: oi,
            hole: hi,
        });
    }
    // each key's and cap's face, from where it starts (not a hole's, nor a key's in one: their polarity is known; not
    // a cap's key's, cut from its cap),
    // where its cap's edges are seen round most of it (else the strongest change near it, as a dark cap on a lit
    // frame shows its edges)
    for u in &mut us {
        if u.role == Role::Outline || (u.role == Role::Key && !u.placed && u.cap.is_none() && u.polarity.is_none()) {
            let band = Band::of(&u.luma, &u.before);
            u.band_seen = band.as_ref().map(|b| band_seen(&u.luma, &u.before, b));
            // its cap's edges near where it starts, on average (else the rule took another line of the picture)
            let near = band.as_ref().is_some_and(|b| {
                edges::score_with(&u.luma, &u.before, None, false, Some(b)).0.mean <= BAND_MEAN * u.per
            });
            u.band = band.filter(|_| near && u.band_seen.is_some_and(|s| s >= BAND_SEEN));
        }
    }
    (us, caps)
}

/// A view's picture's pixels a millimetre over 12, at least 1 (its scale is pixels a millimetre in hundredths): the
/// score's worst stretch and the fit's farthest move are in a reference picture's pixels, this many of the view's.
fn per_of(v: &View) -> f64 {
    v.scale.map_or(1.0, |s| (f64::from(s) / 100.0 / 12.0).max(1.0))
}

/// The share of an outline's samples, where it starts, whose cap's edge shows ([`Band`]) for the band to be its edge's
/// rule.
const BAND_SEEN: f64 = 0.6;

/// How far, on average, an outline may start from its cap's edges for the band to be its edge's rule, a reference
/// picture's pixels: further, the rule has taken another line of the picture than the cap the outline was placed on.
const BAND_MEAN: f64 = 2.5;

/// The share of an outline's samples with a cap's edge in reach, as the fit's first round looks for it.
fn band_seen(luma: &Luma, c: &Curve, band: &Band) -> f64 {
    let p = edges::probes_band(
        luma,
        c,
        1.0,
        2.0 * edges::REACH * luma.unit(),
        edges::BAND_OUT * luma.unit(),
        band,
    );
    p.iter().filter(|q| q.edge.is_some()).count() as f64 / p.len().max(1) as f64
}

/// The outlines not on the run's list held as they are; every other fitted alone (not with `score_only`); each
/// outline's score as it was.
#[inline(never)]
fn hold_and_fit(us: &mut [Unit], run: Run<'_>) -> Vec<Score> {
    let (score_only, only, own) = (run.score_only, run.only, run.own);
    // with a list, every other outline held as it is (scored, not fitted; a cap's keys cut again only where its
    // outline or hole is on the list)
    let fixed: Vec<bool> = us.iter().map(|u| only.is_some_and(|o| !o.contains(&u.name))).collect();
    for (u, f) in us.iter_mut().zip(&fixed) {
        if *f && !u.placed {
            u.held = true;
            u.placed = true;
        }
    }
    let before: Vec<Score> = us.iter().map(|u| u.score(&u.before)).collect();
    if score_only {
        for u in us.iter_mut() {
            u.how = "scored".to_owned();
        }
    } else {
        // alone
        for (u, fixed) in us.iter_mut().zip(&fixed) {
            if u.placed || u.is_cap_key() || *fixed {
                u.how = if u.held {
                    "held"
                } else if u.placed {
                    "placed"
                } else {
                    "cut"
                }
                .to_owned();
                continue;
            }
            let (c, how) = if u.role == Role::Key && own {
                let f = fitting::fit(&job(&u.before, Model::Own, vec![u.member(&[])], None));
                if near(&u.before, &f, u.per) && valid(&f) {
                    (f, "own".to_owned())
                } else {
                    (u.before.clone(), "kept".to_owned())
                }
            } else if u.role == Role::Key {
                fit_alone(u, &u.before, &[])
            } else {
                let was = u.score(&u.before);
                let (f, k) = spline_fit(u, &u.before, cap_points(&u.before, u.per), &[], None);
                if near(&u.before, &f, u.per) && better(&u.score(&f), &was) {
                    (f, format!("spline{k}"))
                } else {
                    (u.before.clone(), "kept".to_owned())
                }
            };
            u.after = c;
            u.how = how;
        }
    }
    before
}

/// A cap's mirror partner among the view's caps (the index of the cap whose keys are its keys' partners), if it has one
/// ([`symmetry::cap_partner`]).
fn cap_partner(caps: &[CapUnits], v: &View, ci: usize) -> Option<usize> {
    symmetry::cap_partner(v, ci, |cj| caps.iter().any(|c| c.index == cj))
}

/// A key alone (not of a cap, not placed) by its name.
fn free_key(us: &[Unit], n: &str) -> Option<usize> {
    us.iter()
        .position(|u| u.name == n && u.role == Role::Key && !u.placed && u.cap.is_none())
}

/// The view's mirror frame ([`symmetry::frame`]) from the middles of the outlines the crate's rule takes
/// ([`symmetry::parts`]: the pairs' and the middle column's keys, then the caps), as they are now.
fn frame_of(us: &[Unit], caps: &[CapUnits], v: &View) -> Option<Frame> {
    let parts = symmetry::parts(v, |ci| caps.iter().any(|c| c.index == ci));
    let middle = |p: Part| match p {
        Part::Key(i) => us
            .iter()
            .find(|u| u.index == Some(i) && u.role == Role::Key)
            .map(|u| fitting::centroid(&u.after)),
        Part::Cap(ci) => caps
            .iter()
            .find(|c| c.index == ci)
            .map(|c| fitting::centroid(&us[c.outer].after)),
    };
    let pairs: Vec<([f64; 2], [f64; 2])> = parts
        .pairs
        .iter()
        .filter_map(|(a, b)| Some((middle(*a)?, middle(*b)?)))
        .collect();
    let centres: Vec<[f64; 2]> = parts.centres.iter().filter_map(|c| middle(*c)).collect();
    symmetry::frame(&pairs, &centres)
}

/// Every symmetric pair and pair of caps tied as one shape about the frame's axis, and every key of the middle column
/// and cap that is its own mirror image tied to itself: the eye sees a keypad's symmetry, so a fit keeps it always,
/// on both caps' edges at once (where one shows no edge, its partner's holds it).
#[inline(never)]
fn tie_all(us: &mut [Unit], caps: &[CapUnits], v: &View, axis: &Axis) {
    for (a, b) in PAIRS {
        if let (Some(i), Some(j)) = (free_key(us, a), free_key(us, b))
            && !us[i].held
            && !us[j].held
        {
            tie_two(us, i, j, axis);
        }
    }
    let mut done = vec![false; us.len()];
    for c in caps {
        let Some(cj) = cap_partner(caps, v, c.index) else {
            continue;
        };
        let Some(j) = caps.iter().find(|x| x.index == cj).map(|x| x.outer) else {
            continue;
        };
        let i = c.outer;
        if done[i] || done[j] || us[i].held || us[j].held || us[i].hand_set || us[j].hand_set {
            continue;
        }
        done[i] = true;
        done[j] = true;
        tie_two(us, i, j, axis);
    }
    for c in caps {
        if !symmetry::self_cap(v, c.index) {
            continue;
        }
        for i in std::iter::once(c.outer).chain(c.hole) {
            if !done[i] && !us[i].held && !us[i].hand_set {
                tie_self(&mut us[i], axis);
            }
        }
    }
    for n in CENTRE {
        if let Some(i) = free_key(us, n)
            && !us[i].held
        {
            // a key of the middle column the photo shows off the pairs' axis: its own mirror image about its own axis
            let own = symmetry::middle_axis(axis, fitting::centroid(&us[i].after), us[i].per);
            tie_self(&mut us[i], &own);
            if own != *axis {
                let off = axis.side(own.at);
                us[i].note = format!(
                    "{} about its own axis, {off:+.1} px off the pairs' (the photo's middle column stands off it)",
                    us[i].note
                );
            }
        }
    }
}

/// Two outlines that mirror each other (a pair of keys, a pair of caps) fitted as one shape on both caps' edges, the
/// better of the two the master and the other its mirror image; where that shape is not simple, the master's own
/// mirrored.
fn tie_two(us: &mut [Unit], i: usize, j: usize, axis: &Axis) {
    let (si, sj) = (us[i].score(&us[i].after), us[j].score(&us[j].after));
    let (m, o) = if better(&sj, &si) { (j, i) } else { (i, j) };
    let (nm, no) = (us[m].name.clone(), us[o].name.clone());
    // its own model, and a fair spline where that is its own numbers (a traced outline's many short curves, made to
    // fit two caps at once, wobble): the better pair kept
    let mut best: Option<(Curve, Curve, Score, Score, String)> = None;
    for (model, how) in models_of(&us[m]) {
        let tied = fitting::fit(&job(
            &us[m].after,
            model,
            vec![
                us[m].member(&[]),
                Member {
                    mirror: Some(*axis),
                    ..us[o].member(&[])
                },
            ],
            None,
        ));
        let to = tied.mirrored(axis);
        if !valid(&tied) || !valid(&to) {
            continue;
        }
        let (a, b) = (us[m].score(&tied), us[o].score(&to));
        if best.as_ref().is_none_or(|x| pair_better((&a, &b), (&x.2, &x.3))) {
            best = Some((tied, to, a, b, how));
        }
    }
    if let Some((tied, to, a, b, how)) = best {
        us[m].after = tied;
        us[o].after = to;
        us[m].how.clone_from(&how);
        us[o].how = how;
        us[m].note = tied_note(&format!("tied to {no}"), &a);
        us[o].note = tied_note(&format!("tied to {nm}"), &b);
        return;
    }
    let to = us[m].after.mirrored(axis);
    if valid(&to) {
        let s = us[o].score(&to);
        us[o].after = to;
        let how = us[m].how.clone();
        us[o].how = how;
        us[o].note = tied_note(
            &format!("{nm}'s mirror image (one shape on both edges was not simple)"),
            &s,
        );
        us[m].note = format!("{no} its mirror image");
    } else {
        us[m].note = format!("not tied to {no}: neither shape is simple mirrored");
    }
}

/// The models a tie tries for an outline, each with its name: its own, and — where that is its own numbers — a fair
/// spline of a key's or a cap's count of points.
fn models_of(u: &Unit) -> Vec<(Model, String)> {
    let own = model_of(&u.how);
    let mut out = vec![(own.clone(), u.how.clone())];
    if own == Model::Own {
        let k = if u.role == Role::Key {
            fitting::spline_points(&u.after)
        } else {
            cap_points(&u.after, u.per)
        };
        out.push((Model::Spline(k), format!("spline{k}")));
    }
    out
}

/// Whether a tied pair's scores are better than another's: more of the two passing, then fewer wobbles, then the
/// two's mean offset and share off their edges.
fn pair_better(a: (&Score, &Score), b: (&Score, &Score)) -> bool {
    let key = |x: (&Score, &Score)| {
        (
            usize::from(x.0.passes()) + usize::from(x.1.passes()),
            std::cmp::Reverse(x.0.wobbles + x.1.wobbles),
        )
    };
    let cost = |x: (&Score, &Score)| x.0.mean + x.1.mean + (1.0 - x.0.on) + (1.0 - x.1.on);
    key(a) > key(b) || (key(a) == key(b) && cost(a) < cost(b))
}

/// A tie's note, and what its score misses where it is below the threshold so.
fn tied_note(what: &str, s: &Score) -> String {
    if s.passes() {
        what.to_owned()
    } else {
        format!("{what}; so {}", s.faults().join(", "))
    }
}

/// How far a symmetric outline may be from its own mirror image, pixels (a fit's ties held near enough).
const SYMMETRIC: f64 = 0.3;

/// An outline tied to its own mirror image about the axis, always: its own numbers where they make one symmetric
/// shape, else a spline of its points (a cap's outline or hole: of its cap's), its control points mirror pairs.
fn tie_self(u: &mut Unit, axis: &Axis) {
    let c = u.after.clone();
    let mut tried: Vec<(Curve, String)> = Vec::new();
    if u.role == Role::Key && model_of(&u.how) == Model::Own && self_mirror(&c, axis) {
        let t = fitting::fit(&job(&c, Model::Own, vec![u.member(&[])], Some(*axis)));
        if valid(&t) && symmetry::gap(&t, &t, axis).1 <= SYMMETRIC {
            tried.push((t, u.how.clone()));
        }
    }
    let (start, k) = if u.role == Role::Key {
        (c.clone(), fitting::spline_points(&c))
    } else {
        (u.before.clone(), cap_points(&u.before, u.per))
    };
    let (t, k) = spline_fit(u, &start, k, &[], Some(*axis));
    if k > 0 && valid(&t) && symmetry::gap(&t, &t, axis).1 <= SYMMETRIC {
        tried.push((t, format!("spline{k}")));
    }
    let best = tried
        .into_iter()
        .map(|(t, how)| (u.score(&t), t, how))
        .reduce(|x, y| if better(&y.0, &x.0) { y } else { x });
    match best {
        Some((s, t, how)) => {
            u.after = t;
            u.how = how;
            u.note = tied_note("symmetric", &s);
        }
        None => u.note = "not symmetric: no simple symmetric outline found".to_owned(),
    }
}

/// The keys cut from caps that mirror each other (a pair's two in one cap or in a pair of caps): each right key the
/// left's cut mirrored, all at once (a cap's keys stay clear of each other as the mirrored cap's do); one that then
/// shares a pixel with a key of another cap, or one alone, keeps its own cut.
fn mirror_cap_keys(us: &mut [Unit], axis: &Axis) {
    let cut = |us: &[Unit], n: &str| {
        us.iter()
            .position(|u| u.name == n && u.role == Role::Key && !u.placed && u.cap.is_some())
    };
    let mut done: Vec<(usize, Curve, String)> = Vec::new();
    for (a, b) in PAIRS {
        let (Some(i), Some(j)) = (cut(us, a), cut(us, b)) else {
            continue;
        };
        if us[i].held || us[j].held {
            continue;
        }
        let m = us[i].after.mirrored(axis);
        if valid(&m) {
            done.push((j, std::mem::replace(&mut us[j].after, m), a.to_owned()));
        }
    }
    let replaced: Vec<usize> = done.iter().map(|d| d.0).collect();
    for (j, own, a) in done {
        let clash = (0..us.len()).any(|k| {
            k != j
                && us[k].role == Role::Key
                && !(us[k].cap == us[j].cap && replaced.contains(&k))
                && fitting::shared_pixel(&us[j].after, &us[k].after).is_some()
        });
        if clash {
            us[j].after = own;
            us[j].note = format!("its own cut ({a}'s mirrored shares a pixel with a key beside it)");
        } else {
            us[j].note = format!("{a}'s cut mirrored");
        }
    }
}

/// A key in a cap's hole: a spline on its own edge, symmetric where it is; the hole its outline moved out to the
/// groove's outer wall (the one width all round).
#[inline(never)]
fn fit_holes(us: &mut [Unit], caps: &[CapUnits], axis: Option<Axis>) {
    // a key in a cap's hole: a spline on its own edge, symmetric where it is; the hole its outline moved out to
    // the groove's outer wall (the one width all round)
    for c in caps {
        let Some(h) = c.hole else { continue };
        if us[h].hand_set {
            continue;
        }
        for k in 0..us.len() {
            if us[k].role != Role::Key || us[k].cap.is_some() || us[k].placed || us[k].polarity.is_none() {
                continue;
            }
            // the smallest hole it sits in (a hole round a cap round it holds it too)
            let at = fitting::centroid(&us[k].before);
            let area = |i: usize| us[i].before.area2().abs();
            let smallest = caps
                .iter()
                .filter_map(|c| c.hole)
                .filter(|&i| inside(&us[i].before, at))
                .min_by(|&a, &b| area(a).total_cmp(&area(b)));
            if smallest != Some(h) {
                continue;
            }
            let start = us[k].before.clone();
            let (mut f, kk) = spline_fit(&us[k], &start, fitting::spline_points(&start), &[], None);
            let mut note = String::new();
            if let Some(axis) = axis
                && axis.side(fitting::centroid(&f)).abs() <= 6.0
            {
                // a key of the middle: its own mirror image about the phone's axis, always (the eye sees the keypad's
                // symmetry)
                let (t, _) = spline_fit(&us[k], &start, kk.max(8), &[], Some(axis));
                let st = us[k].score(&t);
                if valid(&t) && symmetry::gap(&t, &t, &axis).1 <= SYMMETRIC {
                    f = t;
                    note = tied_note("symmetric", &st);
                } else {
                    note = "not symmetric: no simple symmetric outline found".to_owned();
                }
            }
            us[k].after = f.clone();
            us[k].how = format!("spline{kk}");
            us[k].note = note;
            let pol = us[h].polarity.unwrap_or(1.0);
            let response = |w: f64| -> f64 {
                let o = f.offset(w);
                let cw = o.area2() > 0.0;
                let s = o.samples(1.0);
                let n = s.len().max(1) as f64;
                s.iter()
                    .map(|a| pol * us[h].luma.slope(a.p, o.normal(a.seg, a.t, cw)))
                    .sum::<f64>()
                    / n
            };
            let best = (4..=48)
                .map(|i| f64::from(i) * 0.25)
                .map(|w| (w, response(w)))
                .max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((w, _)) = best {
                let hole = f.offset(w);
                if valid(&hole) {
                    us[h].after = hole;
                    us[h].how = format!("offset {w:.2}");
                    us[h].note = format!(
                        "{}'s outline moved out {w:.2} px to the groove's outer wall",
                        us[k].name
                    );
                }
            }
        }
    }
}

/// Each cap's keys cut from its outline (round its hole or its middle key).
#[inline(never)]
fn cut_caps(us: &mut [Unit], caps: &[CapUnits], axis: Option<&Axis>) {
    // each cap's keys cut from it
    for c in caps {
        if us[c.outer].held && c.hole.is_none_or(|h| us[h].held) {
            continue;
        }
        let keys = cut_keys(us, c, axis);
        let outer = us[c.outer].after.clone();
        // a middle key kept as it is, the others cut round it as far from it as they are now
        let hole = inner(us, c, axis);
        match cap::parts(&outer, hole.as_ref(), &keys) {
            Some(parts) if parts.iter().all(valid) => {
                for (&i, p) in c.keys.iter().zip(parts) {
                    us[i].after = p;
                }
            }
            _ => {
                for &i in &c.keys {
                    us[i].note = "its cap could not be cut: kept".to_owned();
                }
            }
        }
    }
}

/// The report's rows (each outline's score before and after, and with `rings` both outlines sampled), the fitted
/// outlines, the count below the threshold.
#[inline(never)]
fn rows(us: &[Unit], caps: &[CapUnits], before: &[Score], tied: &[(usize, usize)], rings: bool) -> ViewFit {
    let mut out = ViewFit::default();
    let scores: Vec<Score> = us.iter().map(|u| u.judged(&u.after)).collect();
    let partner = |i: usize| {
        tied.iter().find_map(|&(x, y)| {
            if x == i {
                Some(y)
            } else if y == i {
                Some(x)
            } else {
                None
            }
        })
    };
    for (i, (u, b)) in us.iter().zip(before).enumerate() {
        let a = scores[i];
        // what the threshold holds: every outline but a placed one and a cap's key (its cap's outline is held); a
        // pair's, its two caps' together and each its floor
        let held = (!u.placed || u.held) && !u.is_cap_key();
        let pair = partner(i);
        let pass = match pair {
            Some(j) => pair_passes(&a, &scores[j]),
            None => a.passes(),
        };
        if held && !pass {
            out.failing += 1;
        }
        let edge = match (&u.band, u.band_seen) {
            (Some(_), _) => "cap".to_owned(),
            (None, Some(s)) => format!("strongest (its cap's edges seen at {:.0} %, or far from it)", s * 100.0),
            (None, None) => "strongest".to_owned(),
        };
        let how = if u.hand_set { "hand-set" } else { u.how.as_str() };
        let row = Row {
            role: u.role,
            name: u.name.clone(),
            cap: u.cap,
            how: how.to_owned(),
            edge,
            note: u.note.clone(),
            placed: (u.placed && !u.held) || u.is_cap_key(),
            before: *b,
            after: a,
            pass_after: pass || !held,
            pair: pair.map(|j| (us[j].name.clone(), together(&a, &scores[j]), above_floor(&a))),
            rings: rings.then(|| [ring_json(&u.before), ring_json(&u.after)]),
        };
        if u.role == Role::Key {
            out.keys.push(row);
        } else {
            out.caps.push(row);
        }
    }
    for u in us {
        if let (Some(i), false) = (u.index, u.placed && !u.held) {
            out.fitted.push((i, u.after.clone()));
        }
    }
    for c in caps {
        out.fitted_caps
            .push((c.index, us[c.outer].after.clone(), c.hole.map(|h| us[h].after.clone())));
    }
    out
}

/// How far apart two outlines may be, mirrored, and still be one shape tied as a pair (the frame found again from the
/// outlines as written: a fraction of a pixel off the fit's own across a wide cap), pixels.
const TIED: f64 = 1.0;

/// The pairs of a view's outlines tied as one shape: each symmetric pair of keys alone, and each pair of caps, that
/// are each other's mirror image in the frame (within [`TIED`]).
fn tied_pairs(us: &[Unit], caps: &[CapUnits], v: &View, axis: Option<&Axis>) -> Vec<(usize, usize)> {
    let Some(axis) = axis else {
        return Vec::new();
    };
    let mut out: Vec<(usize, usize)> = PAIRS
        .iter()
        .filter_map(|(a, b)| Some((free_key(us, a)?, free_key(us, b)?)))
        .collect();
    for c in caps {
        if let Some(cj) = cap_partner(caps, v, c.index)
            && cj > c.index
            && let Some(o) = caps.iter().find(|x| x.index == cj)
        {
            out.push((c.outer, o.outer));
        }
    }
    out.retain(|&(i, j)| symmetry::gap(&us[i].after, &us[j].after, axis).1 <= TIED);
    out
}

/// A pair's two caps' score together: their samples pooled (the share on their edges and the mean offset over both),
/// their longest stretches off their edges averaged, their wobbles summed.
fn together(a: &Score, b: &Score) -> Score {
    let (na, nb) = (a.seen * a.samples as f64, b.seen * b.samples as f64);
    let n = (na + nb).max(1.0);
    let samples = (a.samples + b.samples).max(1) as f64;
    Score {
        samples: a.samples + b.samples,
        seen: (na + nb) / samples,
        on: (a.on * na + b.on * nb) / n,
        mean: (a.mean * na + b.mean * nb) / n,
        worst: f64::midpoint(a.worst, b.worst),
        blind: a.blind.max(b.blind),
        wobbles: a.wobbles + b.wobbles,
        polarity: a.polarity,
        per: a.per.max(b.per),
    }
}

/// The least share of a tied cap's samples on its edge: a cap whose mirrored shape lies on its partner's edges but
/// nowhere near its own (a key off by one, a shape on the bezel) falls below it.
const FLOOR_ON: f64 = 0.5;

/// The most a tied cap's samples may lie off their edge on average, pixels (the floor's).
const FLOOR_MEAN: f64 = 2.0;

/// Whether one cap of a tied pair clears its own floor ([`FLOOR_ON`], [`FLOOR_MEAN`], no wobble).
fn above_floor(s: &Score) -> bool {
    s.seen > 0.0 && s.on >= FLOOR_ON && s.mean <= FLOOR_MEAN && s.wobbles == 0
}

/// Whether a tied pair passes: its two caps' score together clears the threshold, and each cap its floor — the
/// photo's two caps differ by perspective and light, and one mirrored shape is the truth for both.
fn pair_passes(a: &Score, b: &Score) -> bool {
    together(a, b).passes() && above_floor(a) && above_floor(b)
}

/// The outlines of the keys near a key's (their bounds within 4 pixels of its), but for `but`: what a fit of it keeps
/// clear of.
fn neighbours(us: &[Unit], k: usize, but: &[usize]) -> Vec<Curve> {
    let b = bounds(&us[k].after);
    (0..us.len())
        .filter(|&i| i != k && !but.contains(&i) && us[i].role == Role::Key)
        .filter(|&i| {
            let o = bounds(&us[i].after);
            o[0] <= b[2] + 4.0 && o[2] >= b[0] - 4.0 && o[1] <= b[3] + 4.0 && o[3] >= b[1] - 4.0
        })
        .map(|i| us[i].after.clone())
        .collect()
}

/// A key alone fitted again clear of its neighbours, its symmetry kept: a pair's two as one shape (each clear of its
/// own neighbours), a middle key tied to itself; any other alone. Whether it moved.
fn refit_clear(us: &mut [Unit], x: usize, axis: Option<&Axis>) -> bool {
    let partner = axis
        .and_then(|_| symmetry::partner(&us[x].name))
        .and_then(|p| free_key(us, p));
    let model = model_of(&us[x].how);
    match (axis, partner) {
        (Some(axis), Some(p)) if p != x => {
            let (cx, cp) = (neighbours(us, x, &[p]), neighbours(us, p, &[x]));
            let f = fitting::fit(&job(
                &us[x].after,
                model,
                vec![
                    us[x].member(&cx),
                    Member {
                        mirror: Some(*axis),
                        ..us[p].member(&cp)
                    },
                ],
                None,
            ));
            let fp = f.mirrored(axis);
            if valid(&f) && valid(&fp) {
                us[x].after = f;
                us[p].after = fp;
                return true;
            }
            false
        }
        (Some(axis), Some(_)) => {
            let f = fitting::fit(&job(
                &us[x].after,
                model,
                vec![us[x].member(&neighbours(us, x, &[]))],
                Some(*axis),
            ));
            if valid(&f) && symmetry::gap(&f, &f, axis).1 <= SYMMETRIC {
                us[x].after = f;
                return true;
            }
            false
        }
        _ => {
            let f = fitting::fit(&job(
                &us[x].after,
                model,
                vec![us[x].member(&neighbours(us, x, &[]))],
                None,
            ));
            if valid(&f) {
                us[x].after = f;
                return true;
            }
            false
        }
    }
}

/// No two keys sharing a pixel: a key alone gives way to a cap's key (fitted again, kept clear of it, its symmetry
/// kept: [`refit_clear`]); two caps' keys, each cap's outline (or the hole the other sits in) fitted again and cut
/// again.
fn clear_clashes(us: &mut [Unit], caps: &[CapUnits], axis: Option<Axis>) {
    for _ in 0..3 {
        let keys: Vec<usize> = (0..us.len()).filter(|&i| us[i].role == Role::Key).collect();
        let mut clash = Vec::new();
        for (x, &i) in keys.iter().enumerate() {
            for &j in keys.iter().skip(x + 1) {
                if us[i].cap.is_some() && us[i].cap == us[j].cap {
                    continue;
                }
                if fitting::shared_pixel(&us[i].after, &us[j].after).is_some() {
                    clash.push((i, j));
                }
            }
        }
        if clash.is_empty() {
            return;
        }
        for (i, j) in clash {
            let order: Vec<(usize, usize)> = match (us[i].cap.is_some(), us[j].cap.is_some()) {
                (true, false) if !us[j].placed => vec![(j, i)],
                (false, true) if !us[i].placed => vec![(i, j)],
                _ => vec![(i, j), (j, i)],
            };
            for (x, y) in order {
                if us[x].placed {
                    continue;
                }
                let clear = vec![us[y].after.clone()];
                match us[x].cap.and_then(|ci| caps.iter().find(|c| c.index == ci)) {
                    None => {
                        if refit_clear(us, x, axis.as_ref()) {
                            us[x].note = format!("{} kept clear of {}", us[x].note, us[y].name).trim().to_owned();
                        }
                    }
                    Some(c) => {
                        let in_hole = c
                            .hole
                            .is_some_and(|h| inside(&us[h].after, fitting::centroid(&us[y].after)));
                        let o = if in_hole { c.hole.unwrap_or(c.outer) } else { c.outer };
                        let f = fitting::fit(&job(
                            &us[o].after,
                            model_of(&us[o].how),
                            vec![us[o].member(&clear)],
                            None,
                        ));
                        let keys = cut_keys(us, c, axis.as_ref());
                        let (outer, hole) = if in_hole {
                            (us[c.outer].after.clone(), Some(f.clone()))
                        } else {
                            (f.clone(), inner(us, c, axis.as_ref()))
                        };
                        if valid(&f)
                            && let Some(parts) = cap::parts(&outer, hole.as_ref(), &keys)
                            && parts.iter().all(valid)
                        {
                            us[o].after = f;
                            us[o].note = format!("{} kept clear of {}", us[o].note, us[y].name).trim().to_owned();
                            for (&i, p) in c.keys.iter().zip(parts) {
                                us[i].after = p;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The built-in packages' fit list, from the workspace's root (`docs/formats/skin.md`, The built-in packages): YAML in
/// ngfxe-yaml's subset, `low:` and its entries.
pub(crate) const FIT_LIST: &str = super::skins!("/fit-list.yaml");
/// The fit list's schema, in `schemas/`.
pub(crate) const FIT_LIST_SCHEMA: &str = "ngfxe.skins.fit-list-1.schema.json";

/// The outlines whose score the check takes below its threshold ([`low_list`]).
pub(crate) struct Low {
    /// Each outline `<package>/<look>/<view>/<key>`, a cap by its keys joined by `_`.
    pub(crate) names: Vec<String>,
}

/// The fit list's `low` ([`FIT_LIST`]), whose stale entries the check refuses.
///
/// # Errors
/// A list that cannot be read, or is not of the list's form.
pub(crate) fn low_list(root: &Path) -> Result<Low> {
    let f = root.join(FIT_LIST);
    let text = std::fs::read_to_string(&f).with_context(|| format!("cannot read {}", f.display()))?;
    let v = ngfxe_yaml::parse(&text).map_err(|e| anyhow::anyhow!("{FIT_LIST}: not ngfxe-yaml's subset: {e}"))?;
    let list = v.get("low").with_context(|| format!("{FIT_LIST}: no `low` list"))?;
    let names = list
        .items()
        .iter()
        .map(|e| {
            e.as_str()
                .map(str::to_owned)
                .with_context(|| format!("{FIT_LIST}: an entry that is no name: {e:?}"))
        })
        .collect::<Result<_>>()?;
    Ok(Low { names })
}

/// The fit list's text: its `low` entries one a line, in ngfxe-yaml's subset as the file holds them.
pub(crate) fn fit_list_text(names: &[String]) -> String {
    let low = names.iter().map(|n| ngfxe_yaml::Value::Str(n.clone())).collect();
    ngfxe_yaml::emit_with(
        &ngfxe_yaml::Value::Map(vec![("low".to_owned(), ngfxe_yaml::Value::Seq(low))]),
        ngfxe_yaml::Strings::ByWidth,
    )
}

/// What is wrong with the fit list's text, apart from its entries ([`low_list`] reads those): what its schema refuses,
/// and a text not in its canonical form ([`fit_list_text`]).
///
/// # Errors
/// The list or its schema cannot be read.
pub(crate) fn fit_list_problems(root: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(root.join(FIT_LIST)).with_context(|| format!("cannot read {FIT_LIST}"))?;
    Ok(list_findings(&crate::util::schema::load(root, FIT_LIST_SCHEMA)?, &text))
}

/// What the schema `schema` refuses in a fit list's text `text`, and whether it is not in its canonical form.
fn list_findings(schema: &Value, text: &str) -> Vec<String> {
    let v = match ngfxe_yaml::parse(text) {
        Ok(v) => v,
        Err(e) => return vec![format!("{FIT_LIST}: not ngfxe-yaml's subset: {e}")],
    };
    let mut out: Vec<String> = crate::util::schema::validate(schema, &crate::util::schema::json_of(&v))
        .into_iter()
        .map(|p| format!("{FIT_LIST}: {p} ({}/{FIT_LIST_SCHEMA})", crate::util::schema::DIR))
        .collect();
    if ngfxe_yaml::emit_with(&v, ngfxe_yaml::Strings::ByWidth) != text {
        out.push(format!(
            "{FIT_LIST}: not in its canonical form (each entry a line `  - \"<package>/<look>/<view>/<key>\"` below \
             `low:`; `cargo xtask assets attribution` writes it so)"
        ));
    }
    out
}

/// `skins check`'s scores: every built-in picture view's keys and caps scored against the package's own picture (so a
/// clone without the originals checks them the same), by `Unit::judged`; an outline below the threshold is refused
/// unless it is placed (a side key, a pinned one), a cap's key (its cap is scored), or listed `low` in the fit list
/// ([`low_list`]). A `low` entry that names no outline below the threshold is refused as stale. An SVG view is not
/// scored.
///
/// The outline is the cap's face, not its silhouette. A raised cap photographed in slight perspective shows its side
/// wall on the camera's side, so a face outline mirrored onto its partner scores lower on that side by design. So a
/// pair tied as one shape (two keys, or two caps, each other's mirror image in the view's frame: [`tied_pairs`]) is
/// held to its two caps' score together and each cap to a floor of its own ([`pair_passes`]); a pair that fails
/// because its faces differ from their silhouettes is listed `low`, the difference its 3x look shows said in the commit
/// that lists it; a shape that is wrong is set by hand (`pinned`) and never moved by a fit again; and the before/after
/// sheets are the final judge. The floor kept (50 %, 2.0 px) passes 93 of 100 tied caps and 30 of 300 outlines shifted
/// 3, 5 and 8 px; a floor tight enough to pass only 3 of those shifted (87 %, 0.70 px) passes 43 of the tied caps. The
/// report names each tied pair with its two scores and theirs together, so a weak side stays seen.
pub(crate) fn check_scores(r: &mut crate::util::report::Report, folder: &Folder, low: &Low) {
    let m = &folder.package;
    let mut held: Vec<String> = Vec::new();
    for b in below(r, folder) {
        match b.entry {
            Some(e) if low.names.contains(&e) => held.push(e),
            _ => r.fail(format!(
                "{}: `{}` scores below the threshold on its picture ({}) and the fit list does not hold it (`low` in \
                 {FIT_LIST})",
                b.at, b.name, b.words
            )),
        }
    }
    let mine = format!("{}/", m.id);
    for e in low.names.iter().filter(|e| e.starts_with(&mine) && !held.contains(e)) {
        r.fail(format!(
            "{e}: the fit list holds it below the threshold (`low` in {}), and no outline of that name \
             scores below it: a stale entry",
            FIT_LIST
        ));
    }
}

/// An outline that scores below the threshold on its picture: where (`<package>/<look>/<view>`), its entry in the fit
/// list (`<at>/<key>`, a cap's keys joined by `_`; none for a row no entry names), its name and its score in words.
pub(crate) struct Below {
    pub(crate) at: String,
    pub(crate) entry: Option<String>,
    pub(crate) name: String,
    pub(crate) words: String,
}

/// Every outline of `folder`'s picture views that scores below the threshold ([`check_scores`]), in the views' order,
/// each view's keys then its caps; a picture that does not decode a failure in `r`, and each view's count of them and
/// its tied pairs a note.
pub(crate) fn below(r: &mut crate::util::report::Report, folder: &Folder) -> Vec<Below> {
    let m = &folder.package;
    let mut out_rows: Vec<Below> = Vec::new();
    for look in &m.looks {
        for v in look.views() {
            if v.keys.is_empty() || v.picture.is_svg() {
                continue;
            }
            let at = format!("{}/{}/{}", m.id, look.id, v.name());
            let Some(bytes) = folder.file(&v.picture.file) else {
                continue;
            };
            let pic = match decode(bytes, &v.picture.file) {
                Ok(p) => p,
                Err(e) => {
                    r.fail(format!("{at}: {e:#}"));
                    continue;
                }
            };
            let out = fit_view(
                v,
                &pic,
                1.0,
                Run {
                    score_only: true,
                    ..Run::default()
                },
            );
            let mut below = 0;
            for row in out.keys.iter().chain(&out.caps) {
                if row.pass_after {
                    continue;
                }
                let name = row.name.as_str();
                let entry = match row.role {
                    Role::Outline | Role::Hole => row.cap.and_then(|ci| v.caps.get(ci)).map(|c| c.keys.join("_")),
                    Role::Key => Some(name.to_owned()),
                }
                .map(|e| format!("{at}/{e}"));
                let a = &row.after;
                let words = format!(
                    "{:.0} % on its edge, {:.2} px off on average, {:.1} px off in one stretch, {} wobble(s)",
                    shown(a.on, 3) * 100.0,
                    shown(a.mean, 3),
                    shown(a.worst, 1),
                    a.wobbles
                );
                below += 1;
                out_rows.push(Below {
                    at: at.clone(),
                    entry,
                    name: name.to_owned(),
                    words,
                });
            }
            if below > 0 {
                r.note(format!("{at}: {below} outline(s) below the threshold"));
            }
            let tied = tied_rows(&out);
            if !tied.is_empty() {
                r.note(format!(
                    "{at}: pairs tied as one shape, held together (each cap's floor: {:.0} % on its edge, {} px off on \
                     average): {}",
                    FLOOR_ON * 100.0,
                    FLOOR_MEAN,
                    tied.join("; ")
                ));
            }
        }
    }
    out_rows
}

/// Each tied pair of a view's rows once (its left key's or its first cap's row): its two caps' scores and theirs
/// together.
fn tied_rows(out: &ViewFit) -> Vec<String> {
    let s = |x: &Score| format!("on {:.0} % mean {:.2}", shown(x.on, 3) * 100.0, shown(x.mean, 3));
    let rows: Vec<&Row> = out.keys.iter().chain(&out.caps).collect();
    rows.iter()
        .filter_map(|row| {
            let (k, (p, together, _)) = (row.name.as_str(), row.pair.as_ref()?);
            let first = PAIRS.iter().any(|(a, b)| *a == k && *b == p) || (k.starts_with("cap ") && k < p.as_str());
            if !first {
                return None;
            }
            let other = rows.iter().find(|r| r.name == *p)?;
            Some(format!(
                "{k}|{p} {} / {}, together {}{}",
                s(&row.after),
                s(&other.after),
                s(together),
                if row.pass_after { "" } else { " (below)" }
            ))
        })
        .collect()
}

/// The side keys of each product type the catalog states them for, by designator, as the face's keys and their sides:
/// `spec.side_keys` (`power top; volume left`) read, `volume` the face's `volup` and `voldown`, `push-to-talk` its `ptt`.
pub(crate) type Sides = Vec<(String, Vec<(&'static str, &'static str)>)>;

/// The face's keys and their sides a `spec.side_keys` statement names; a pair that does not read is passed over (the
/// catalog's check refuses it).
fn side_keys(text: &str) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for pair in text.split("; ") {
        let Some((key, side)) = pair.split_once(' ') else {
            continue;
        };
        let side: &'static str = match side {
            "left" => "left",
            "right" => "right",
            "top" => "top",
            _ => continue,
        };
        let keys: &[&'static str] = match key {
            "volume" => &["volup", "voldown"],
            "push-to-talk" => &["ptt"],
            "power" => &["power"],
            _ => continue,
        };
        out.extend(keys.iter().map(|k| (*k, side)));
    }
    out
}

/// [`Sides`] of the catalog's facts, in the catalog's order.
pub(crate) fn catalog_sides(facts: &ngfxe_catalog_facts::Facts) -> Sides {
    facts
        .folders
        .iter()
        .filter_map(|f| {
            let designator = f.facts.at(&["summary", "designator"])?.as_str()?;
            let text = f.facts.at(&["spec", "side_keys", "value"])?.as_str()?;
            Some((designator.to_owned(), side_keys(text)))
        })
        .collect()
}

/// `skins check`'s side keys: a side key's side on a front view (mirrored on a back view) — where its
/// outline lies against the view's frame — agreeing with the catalog's side keys ([`catalog_sides`]) of each product
/// the package fits.
pub(crate) fn check_sides(r: &mut crate::util::report::Report, sides: &Sides, folder: &Folder) {
    let m = &folder.package;
    let facts: Vec<&(String, Vec<(&'static str, &'static str)>)> =
        sides.iter().filter(|(d, _)| m.fits.iter().any(|p| p == d)).collect();
    for look in &m.looks {
        for v in look.views() {
            let back = match v.side {
                Side::Front => false,
                Side::Back => true,
                _ => continue,
            };
            let [fx, fy, fw, fh] = v.frame.map(f64::from);
            for k in &v.keys {
                let name = k.key.as_str();
                let c = fitting::centroid(&Curve::of_ring(&k.outline));
                let (dx, dy) = ((c[0] - fx) / fw.max(1.0), (c[1] - fy) / fh.max(1.0));
                let at = if dy < 0.1 {
                    "top"
                } else if dx < 0.3 {
                    if back { "right" } else { "left" }
                } else if dx > 0.7 {
                    if back { "left" } else { "right" }
                } else {
                    "front"
                };
                for (product, fs) in &facts {
                    for (_, side) in fs.iter().filter(|(key, _)| *key == name) {
                        if *side != at {
                            let where_ = if *side == "top" {
                                "top".to_owned()
                            } else {
                                format!("{side} side")
                            };
                            r.fail(format!(
                                "{}/{}/{}: `{name}` is placed on the phone's {at}, where {product}'s side keys put it \
                                 on its {where_} (the product catalog)",
                                m.id,
                                look.id,
                                v.name()
                            ));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FIT_LIST_SCHEMA, Score, above_floor, fit_list_text, list_findings, pair_passes, side_keys, together};

    /// The fit list is held to its schema and its canonical form: as `skins take` writes it, nothing; a key the schema
    /// has not, an entry that is no outline, or the text laid out otherwise, a finding.
    #[test]
    fn the_fit_list_is_held_to_its_schema_and_its_form() {
        let root = crate::util::tree::repo_root();
        let schema = crate::util::schema::load(&root, FIT_LIST_SCHEMA).unwrap();
        let names = vec!["zz-1/blue/front/1".to_owned(), "zz-1/blue/front/up_down".to_owned()];
        let text = fit_list_text(&names);
        assert_eq!(
            text,
            "low:\n  - \"zz-1/blue/front/1\"\n  - \"zz-1/blue/front/up_down\"\n"
        );
        assert_eq!(list_findings(&schema, &text), Vec::<String>::new());
        assert_eq!(fit_list_text(&[]), "low: []\n");
        for bad in [
            format!("{text}\nmore: 1\n"),
            text.replace("zz-1/blue/front/1", "zz-1 front"),
            text.replace("  - ", "    - "),
        ] {
            assert!(!list_findings(&schema, &bad).is_empty(), "{bad}");
        }
    }

    fn score(samples: usize, on: f64, mean: f64, worst: f64) -> Score {
        Score {
            samples,
            seen: 1.0,
            on,
            mean,
            worst,
            blind: 0.0,
            wobbles: 0,
            polarity: -1.0,
            per: 1.0,
        }
    }

    /// Of the built-in packages whose first picture view holds each of `keys`, none of them pinned, the one whose
    /// picture has the fewest pixels (a fit's time is its picture's) — any keypad that has them, the test naming no
    /// model —: its folder and that view's picture, as the repository holds them.
    fn built_in_with(keys: &[&str]) -> (ngfxe_skin::v5::Folder, ngfxe_skin::Picture) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let first = |f: &ngfxe_skin::v5::Folder| -> Option<ngfxe_skin::v5::View> {
            f.package.looks.first().and_then(|l| l.views().first()).cloned()
        };
        let fitted = |v: &ngfxe_skin::v5::View, name: &str| v.keys.iter().any(|k| k.key == name && !k.pinned);
        let pixels = |f: &ngfxe_skin::v5::Folder| {
            first(f)
                .and_then(|v| f.sizes().get(&v.picture.file).copied())
                .map_or(u32::MAX, |[w, h]| u32::from(w) * u32::from(h))
        };
        let (_, folder) = super::packages(&root)
            .expect("the built-in packages")
            .into_iter()
            .filter(|(_, f)| first(f).is_some_and(|v| keys.iter().all(|k| fitted(&v, k))))
            .min_by_key(|(_, f)| pixels(f))
            .expect("a built-in package with those keys");
        let v = first(&folder).expect("its first view");
        let bytes = folder.file(&v.picture.file).expect("its picture");
        let pic = super::decode(bytes, &v.picture.file).expect("its picture decoded");
        (folder, pic)
    }

    #[test]
    fn a_pinned_outline_is_never_moved_by_a_fit() {
        let (folder, pic) = built_in_with(&["4", "6"]);
        let mut v = folder.package.looks[0].views()[0].clone();
        let at = v.keys.iter().position(|k| k.key == "4").expect("the 4 key");
        // a pinned outline a little off its cap: a fit would move it
        let moved = super::Curve::of_ring(&v.keys[at].outline).offset(2.0);
        v.keys[at].outline = moved.ring().expect("a ring");
        v.keys[at].pinned = true;
        let before = v.keys[at].clone();
        // the fit asked for the pair alone, the pinned key named on its list (so only its pin keeps it), every other
        // outline held as it is: a fit's time is the outlines it fits, and the test needs these two
        let pair = ["4".to_owned(), "6".to_owned()];
        let run = super::Run {
            only: Some(pair.as_slice()),
            ..super::Run::default()
        };
        let out = super::fit_view(&v, &pic, 1.0, run);
        assert!(
            out.fitted.iter().all(|(i, _)| *i != at),
            "the pinned key is not among the fitted"
        );
        let mut after = v.clone();
        super::apply(&mut after, &out);
        assert_eq!(after.keys[at], before, "the pinned key as it was");
        let row = out.keys.iter().find(|r| r.name == "4").expect("its row");
        assert_eq!(row.how, "hand-set");
        // its partner is fitted as ever
        assert!(out.fitted.iter().any(|(i, _)| v.keys[*i].key == "6"));
    }

    #[test]
    fn a_tied_pair_is_held_together_and_each_cap_to_its_floor() {
        // the photo's two caps a little apart: one below the threshold alone, the pair together above it
        let (a, b) = (score(600, 0.95, 0.5, 4.0), score(600, 0.80, 0.95, 14.0));
        assert!(!b.passes() && together(&a, &b).passes() && pair_passes(&a, &b));
        // one cap off: the pair passes together on its other cap's many samples, and fails on the off cap's floor
        let (a, b) = (score(1000, 1.0, 0.2, 0.0), score(100, 0.45, 1.9, 10.0));
        assert!(together(&a, &b).passes(), "{:?}", together(&a, &b));
        assert!(!above_floor(&b) && !pair_passes(&a, &b));
        // both caps below together: no floor saves it
        let (a, b) = (score(600, 0.7, 1.1, 30.0), score(600, 0.75, 1.0, 20.0));
        assert!(!pair_passes(&a, &b));
    }

    #[test]
    fn the_catalog_says_where_the_side_keys_are() {
        assert_eq!(
            side_keys("power top; push-to-talk right"),
            [("power", "top"), ("ptt", "right")]
        );
        assert_eq!(
            side_keys("volume left; power top"),
            [("volup", "left"), ("voldown", "left"), ("power", "top")]
        );
        assert!(side_keys("power bottom; camera left").is_empty());
    }
}
