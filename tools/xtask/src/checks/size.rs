// SPDX-License-Identifier: MPL-2.0

//! check-size: per-file caps by zone (first match wins), measured on the bytes git stores; the object store (size-pack +
//! loose) under its budget, and each submodule's checked out under its repository's (`[size].satellites`). A file over
//! its zone's cap passes by a hand row of `[size].allow`, or by its record (`[derived]`) — but not in a binding zone
//! (the catalog's display copies), whose cap a record does not lift.

use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::util::policy;
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-size`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-size", |root| check_size(root, Source::Worktree));

/// What the size zones make of a file of `bytes` at `path`.
#[derive(Debug, PartialEq, Eq)]
enum ZoneFinding<'a> {
    /// No zone matches it.
    NoZone,
    /// Under its zone's cap, or over it with a hand row of `[size].allow`.
    Within,
    /// Over the cap of a zone that binds a recorded file too: refused whatever its record says.
    Binding(&'a policy::Zone),
    /// Over its zone's cap: its record may still allow it (`[derived]`).
    Over(&'a policy::Zone),
}

/// One file against the zones (first match wins) and the hand rows.
fn zone_finding<'a>(size: &'a policy::Size, path: &str, bytes: u64) -> ZoneFinding<'a> {
    let Some(zone) = size.zones.iter().find(|z| glob_match(&z.path, path)) else {
        return ZoneFinding::NoZone;
    };
    if bytes <= zone.max_kib * 1024 || size.allow.iter().any(|a| a.path == path && a.bytes == bytes) {
        ZoneFinding::Within
    } else if zone.binding {
        ZoneFinding::Binding(zone)
    } else {
        ZoneFinding::Over(zone)
    }
}

/// An object store against its budget.
#[derive(Debug, PartialEq, Eq)]
enum Store {
    /// At or under its warning line.
    Within,
    /// Over its warning line, at or under its cap.
    Warning,
    /// Over its cap.
    Over,
}

/// An object store of `mib` against its cap and its warning line.
fn store_finding(mib: u64, max_mib: u64, warn_mib: u64) -> Store {
    if mib > max_mib {
        Store::Over
    } else if mib > warn_mib {
        Store::Warning
    } else {
        Store::Within
    }
}

/// The object store of the repository checked out at `dir` in MiB: its packs and its loose objects, as
/// `git count-objects -v` counts them -- the repository's own, a submodule's too, run from a hook as well.
fn store_mib(dir: &Path) -> Result<u64> {
    let counts = util::process::git_capture_in(dir, &["count-objects", "-v"])?;
    let kib = |key: &str| -> u64 {
        counts
            .lines()
            .find_map(|l| l.strip_prefix(key).and_then(|v| v.trim().parse().ok()))
            .unwrap_or(0)
    };
    Ok((kib("size-pack:") + kib("size:")) / 1024)
}

/// One repository's object store (`name`: empty for this one) held to its budget, said in the report.
fn hold_store(r: &mut Report, name: &str, mib: u64, max_mib: u64, warn_mib: u64) {
    let of = if name.is_empty() {
        String::new()
    } else {
        format!("{name}: ")
    };
    match store_finding(mib, max_mib, warn_mib) {
        Store::Over => r.fail(format!("{of}object store {mib} MiB > {max_mib} MiB budget")),
        Store::Warning => r.note(format!(
            "WARNING: {of}object store {mib} MiB > {warn_mib} MiB warning line"
        )),
        Store::Within => {}
    }
}

/// `cargo xtask check-size [--staged]`: the report printed, whether it is clean.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    Ok(check_size(root, Source::of(rest))?.print())
}

pub(crate) fn check_size(root: &Path, source: Source) -> Result<Report> {
    let mut r = Report::new("check-size");
    let pol = policy::load(root)?;
    for a in &pol.size.allow {
        if a.reason.trim().is_empty() {
            r.fail(format!("[size].allow `{}`: say why it may pass its zone's cap", a.path));
        }
    }
    let files = util::tree::files(root, source)?;
    let n = files.len();
    // the files over their zone's cap with no hand row: a record may still allow them, but not in a binding zone
    let mut over = Vec::new();
    for f in &files {
        match zone_finding(&pol.size, &f.path, f.data.len() as u64) {
            ZoneFinding::NoZone => r.fail(format!("{}: no size zone matches", f.path)),
            ZoneFinding::Within => {}
            ZoneFinding::Binding(zone) => r.fail(format!(
                "{}: {} bytes > {} KiB cap of zone `{}`, which binds a recorded file too (a record does not lift \
                 it) — make it smaller (a display copy: displaycopy.py's settings)",
                f.path,
                f.data.len(),
                zone.max_kib,
                zone.path
            )),
            ZoneFinding::Over(zone) => over.push((f, zone)),
        }
    }
    let view = if source == Source::Staged {
        crate::checks::derived_allow::View::Index(root)
    } else {
        crate::checks::derived_allow::View::Worktree(root)
    };
    let entries: Vec<(&str, &[u8])> = over.iter().map(|(f, _)| (f.path.as_str(), f.data.as_slice())).collect();
    let verdicts = crate::checks::derived_allow::judge(&view, &pol.derived, &entries)?;
    let mut allowed = 0;
    for ((f, zone), verdict) in over.iter().zip(verdicts) {
        let why = match verdict {
            crate::checks::derived_allow::Verdict::Allowed(_) => {
                allowed += 1;
                continue;
            }
            crate::checks::derived_allow::Verdict::Refused(why) => format!(": {why}"),
            crate::checks::derived_allow::Verdict::Unrecorded => String::new(),
        };
        r.fail(format!(
            "{}: {} bytes > {} KiB cap of zone `{}` (list it in EXTERNAL.tsv or [size].allow, or record it: \
             [derived]){why}",
            f.path,
            f.data.len(),
            zone.max_kib,
            zone.path
        ));
    }
    if allowed > 0 {
        r.note(format!(
            "{allowed} files over their zone's cap allowed by their records ([derived])"
        ));
    }
    let mib = store_mib(root)?;
    hold_store(
        &mut r,
        "",
        mib,
        pol.size.object_store_max_mib,
        pol.size.object_store_warn_mib,
    );
    r.note(format!(
        "{n} files checked; object store {mib} MiB of {} MiB",
        pol.size.object_store_max_mib
    ));
    // each submodule's own store, where it is checked out (a checkout without one is refused elsewhere, in words)
    for s in &pol.size.satellites {
        let dir = root.join(&s.path);
        if !dir.join(".git").exists() {
            r.note(format!(
                "{}: not checked out -- its object store is not measured",
                s.path
            ));
            continue;
        }
        let mib = store_mib(&dir)?;
        hold_store(&mut r, &s.path, mib, s.max_mib, s.warn_mib);
        r.note(format!("{}: object store {mib} MiB of {} MiB", s.path, s.max_mib));
    }
    r.note(scenario_goldens(root));
    Ok(r)
}

/// The scenario goldens' share of the budget: their shards' bytes in the working tree (`tests/golden/scenarios/`, one
/// per (family, menu set), a bring-up build's apart), each shard under its zone's cap like every file.
fn scenario_goldens(root: &Path) -> String {
    let mut sizes: Vec<u64> = Vec::new();
    let mut todo = vec![root.join("tests").join("golden").join("scenarios")];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "json") {
                sizes.push(e.metadata().map_or(0, |m| m.len()));
            }
        }
    }
    let total: u64 = sizes.iter().sum();
    format!(
        "scenario goldens: {} shard(s), {} KiB in all (the largest {} KiB)",
        sizes.len(),
        total.div_ceil(1024),
        sizes.iter().copied().max().unwrap_or(0).div_ceil(1024)
    )
}

#[cfg(test)]
mod tests {
    use super::{Store, ZoneFinding, store_finding, zone_finding};

    /// The zones as repo-policy.toml sets them for the catalog's pictures in the assets: a binding zone of 200 KiB — a
    /// WebP over it refused whatever its record says, a hand row the only way past —, the rest of the assets 1 MiB,
    /// liftable by a record.
    #[test]
    fn a_binding_zone_is_not_lifted_by_a_record() {
        let size: crate::util::policy::Size = toml::from_str(
            "object_store_max_mib = 768\nobject_store_warn_mib = 640\nzones = [\n\
             { path = \"modules/ngfxe-assets/product-catalog/**\", max_kib = 200, binding = true },\n\
             { path = \"modules/ngfxe-assets/**\", max_kib = 1024 },\n]\nallow = [\n\
             { path = \"modules/ngfxe-assets/product-catalog/dct4/a-b1/box.webp\", bytes = 300000, reason = \"a hand row\" },\n]\n",
        )
        .expect("parses");
        let lead = "modules/ngfxe-assets/product-catalog/dct4/a-b1/lead.webp";
        assert_eq!(zone_finding(&size, lead, 200 * 1024), ZoneFinding::Within);
        assert!(matches!(zone_finding(&size, lead, 200 * 1024 + 1), ZoneFinding::Binding(z) if z.max_kib == 200));
        // the negative control: the same size elsewhere in the assets is over a zone a record may lift
        assert!(matches!(
            zone_finding(&size, "modules/ngfxe-assets/device-content/a.bin", 1024 * 1024 + 1),
            ZoneFinding::Over(z) if !z.binding
        ));
        assert_eq!(
            zone_finding(&size, "modules/ngfxe-assets/device-content/a.bin", 300_000),
            ZoneFinding::Within
        );
        // a hand row passes its own file at its own size, and no other
        let boxed = "modules/ngfxe-assets/product-catalog/dct4/a-b1/box.webp";
        assert_eq!(zone_finding(&size, boxed, 300_000), ZoneFinding::Within);
        assert!(matches!(zone_finding(&size, boxed, 300_001), ZoneFinding::Binding(_)));
        assert_eq!(zone_finding(&size, "elsewhere.txt", 1), ZoneFinding::NoZone);
    }

    /// Each submodule's object store against its repository's budget, as repo-policy.toml sets them: over the cap a
    /// failure, over the warning line a warning, at a line itself within it.
    #[test]
    fn a_satellites_store_is_held_to_its_own_budget() {
        let size: crate::util::policy::Size = toml::from_str(
            "object_store_max_mib = 768\nobject_store_warn_mib = 640\nsatellites = [\n\
             { path = \"modules/ngfxe-other\", max_mib = 768, warn_mib = 640 },\n\
             { path = \"modules/ngfxe-assets\", max_mib = 256, warn_mib = 200 },\n]\nzones = []\nallow = []\n",
        )
        .expect("parses");
        let assets = &size.satellites[1];
        assert_eq!(assets.path, "modules/ngfxe-assets");
        assert_eq!(store_finding(24, assets.max_mib, assets.warn_mib), Store::Within);
        assert_eq!(store_finding(200, assets.max_mib, assets.warn_mib), Store::Within);
        assert_eq!(store_finding(201, assets.max_mib, assets.warn_mib), Store::Warning);
        assert_eq!(store_finding(256, assets.max_mib, assets.warn_mib), Store::Warning);
        assert_eq!(store_finding(257, assets.max_mib, assets.warn_mib), Store::Over);
        // another submodule's own budget, not the assets': the same store is within it
        let other = &size.satellites[0];
        assert_eq!(store_finding(257, other.max_mib, other.warn_mib), Store::Within);
        // a policy that lists no satellite measures none
        let none: crate::util::policy::Size =
            toml::from_str("object_store_max_mib = 1\nobject_store_warn_mib = 1\nzones = []\nallow = []\n")
                .expect("parses");
        assert!(none.satellites.is_empty());
    }
}
