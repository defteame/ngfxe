// SPDX-License-Identifier: MPL-2.0

//! `check-features` (the feature bundles build): the rows of the steps' table that are feature bundles
//! ([`super::steps::Run::Feature`]: the fast tier's and the default tier's builds without a family, the table's words
//! say what each proves), run alone, each on its own line with its time. A long-tier one, a firmware run of its own, is
//! that tier's alone.
//!
//! `features-tiku-alike` ([`tiku_alike_step`]) and `features-wd2-alike` ([`wd2_alike_step`]): the programs built with a
//! family being brought up take it in every crate they share, as cargo resolves each program's features alone (`cargo
//! tree -p <program> --features <family>`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use anyhow::Result;

use super::runner::{Outcome, Runner};
use super::steps::{In, Run, STEPS};

/// `check-features`: the feature bundles' rows of the table but the long tier's, in its order.
pub(crate) fn check_features(root: &Path) -> Result<bool> {
    let t0 = Instant::now();
    let mut r = Runner::new(root, false);
    for row in STEPS
        .iter()
        .filter(|s| matches!(s.run, Run::Feature(..)) && s.tier != In::Long)
    {
        r.row(row);
    }
    let failed = r.steps.iter().filter(|s| matches!(s.outcome, Outcome::Fail(_))).count();
    println!(
        "check-features: {} passed, {failed} failed in {:.0} s",
        r.steps.len() - failed,
        t0.elapsed().as_secs_f64()
    );
    Ok(failed == 0)
}

/// The programs built with a family being brought up (each with the family's feature of its name), which take it alike
/// ([`tiku_alike_step`], [`wd2_alike_step`]).
const FAMILY_PROGRAMS: [&str; 2] = ["ngfxe-cli", "ngfxe-desktop"];

/// `features-tiku-alike`: every crate the programs built with the tiku family share has the family on in each or in
/// none, so what one program does with it (a person's package identified, a die's NAND kept, a phone named) the other
/// does too.
pub(super) fn tiku_alike_step(root: &Path) -> (Outcome, String) {
    alike_step(root, "tiku")
}

/// `features-wd2-alike`: the same for the wd2 family (a die read, laid, published, a phone named).
pub(super) fn wd2_alike_step(root: &Path) -> (Outcome, String) {
    alike_step(root, "wd2")
}

/// Every crate the programs built with `family` share has the family on in each or in none: each program's crates with
/// their features as cargo resolves them for it alone.
fn alike_step(root: &Path, family: &str) -> (Outcome, String) {
    let mut graphs = Vec::new();
    for program in FAMILY_PROGRAMS {
        let args = [
            "tree",
            "--locked",
            "-p",
            program,
            "--features",
            family,
            "-e",
            "normal",
            "--prefix",
            "none",
            "-f",
            "{p}|{f}",
        ];
        match crate::util::process::cargo_capture(root, &args) {
            Ok(text) => graphs.push((program, features_of(&text))),
            Err(e) => return (Outcome::Fail(format!("{program}: {e:#}")), String::new()),
        }
    }
    let unlike = unlike(&graphs, family);
    if unlike.is_empty() {
        let alike = alike(&graphs, family);
        (
            Outcome::Noted(format!(
                "{family} alike in {} shared crates: {}",
                alike.len(),
                alike.join(", ")
            )),
            String::new(),
        )
    } else {
        (
            Outcome::Fail(format!(
                "the programs built with the {family} family take it unlike (turn it on in the program's own \
                 `{family}`): {}",
                unlike.join("; ")
            )),
            String::new(),
        )
    }
}

/// Each package of `cargo tree -f "{p}|{f}"`'s lines by name, with the features it has on (a package met twice, its
/// second line marked `(*)`, once).
fn features_of(tree: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in tree.lines() {
        let Some((package, features)) = line.split_once('|') else {
            continue;
        };
        let Some(name) = package.split_whitespace().next() else {
            continue;
        };
        let features = features.trim().trim_end_matches("(*)").trim();
        out.entry(name.to_owned())
            .or_default()
            .extend(features.split(',').filter(|f| !f.is_empty()).map(str::to_owned));
    }
    out
}

/// The crates two of `graphs` share (each a program's [`features_of`]) where `feature` is on with one and off with the
/// other, in words.
fn unlike(graphs: &[(&str, BTreeMap<String, BTreeSet<String>>)], feature: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, (a, ga)) in graphs.iter().enumerate() {
        for (b, gb) in graphs.iter().skip(i + 1) {
            for (name, fa) in ga {
                let Some(fb) = gb.get(name) else { continue };
                match (fa.contains(feature), fb.contains(feature)) {
                    (true, false) => out.push(format!("{name}: {feature} on with {a}, off with {b}")),
                    (false, true) => out.push(format!("{name}: {feature} on with {b}, off with {a}")),
                    _ => {}
                }
            }
        }
    }
    out
}

/// The crates every one of `graphs` links with `feature` on, by name.
fn alike(graphs: &[(&str, BTreeMap<String, BTreeSet<String>>)], feature: &str) -> Vec<String> {
    let Some((_, first)) = graphs.first() else {
        return Vec::new();
    };
    first
        .iter()
        .filter(|(name, f)| {
            f.contains(feature)
                && graphs
                    .iter()
                    .all(|(_, g)| g.get(*name).is_some_and(|x| x.contains(feature)))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo tree`'s lines as the step reads them: a path package's folder, a registry package, a package met again.
    const CLI: &str = "ngfxe-cli v0.4.2 (D:\\x\\cli)|tiku\n\
                       ngfxe-catalogue v0.4.2 (D:\\x\\cat)|tiku,upp\n\
                       ngfxe-emu-factory v0.4.2 (D:\\x\\factory)|\n\
                       ngfxe-catalogue v0.4.2 (D:\\x\\cat)|tiku,upp (*)\n\
                       serde v1.0.230|default,derive,std\n";
    const DESKTOP: &str = "ngfxe-desktop v0.4.2 (D:\\x\\desktop)|tiku\n\
                           ngfxe-app-driver v0.4.2 (D:\\x\\driver)|native,tiku\n\
                           ngfxe-catalogue v0.4.2 (D:\\x\\cat)|tiku,upp\n\
                           ngfxe-emu-factory v0.4.2 (D:\\x\\factory)|tiku (*)\n\
                           serde v1.0.230|default,derive,std\n";

    #[test]
    fn a_line_gives_its_package_and_its_features_once() {
        let g = features_of(CLI);
        assert_eq!(g.len(), 4);
        assert_eq!(
            g["ngfxe-catalogue"],
            BTreeSet::from(["tiku".to_owned(), "upp".to_owned()])
        );
        assert!(g["ngfxe-emu-factory"].is_empty());
        assert!(
            features_of(DESKTOP)["ngfxe-emu-factory"].contains("tiku"),
            "a package met again keeps its features"
        );
    }

    /// A crate both programs link with the family on in one alone is said, by name and program; one only a program
    /// links (the desktop's driver) or that neither has the family in is not.
    #[test]
    fn a_shared_crate_with_the_family_on_in_one_program_alone_is_said() {
        let graphs = [("ngfxe-cli", features_of(CLI)), ("ngfxe-desktop", features_of(DESKTOP))];
        assert_eq!(
            unlike(&graphs, "tiku"),
            ["ngfxe-emu-factory: tiku on with ngfxe-desktop, off with ngfxe-cli"]
        );
        assert_eq!(alike(&graphs, "tiku"), ["ngfxe-catalogue"]);
        let fixed = CLI.replace("(D:\\x\\factory)|", "(D:\\x\\factory)|tiku");
        let graphs = [
            ("ngfxe-cli", features_of(&fixed)),
            ("ngfxe-desktop", features_of(DESKTOP)),
        ];
        assert!(unlike(&graphs, "tiku").is_empty());
        assert_eq!(alike(&graphs, "tiku"), ["ngfxe-catalogue", "ngfxe-emu-factory"]);
    }
}
