// SPDX-License-Identifier: MPL-2.0

//! The gate's sampling of the builds, on from [`FROM`] verified builds.
//!
//! - **The covering set** ([`covering`]): the first verified build, in the catalogue's order, of each (family, board),
//!   a board being the node crates and parts the build runs on, plus every verified build of the family a change
//!   touches (`--family F`). Not keyed on the DSP program: every build has its own, which would make the set every
//!   build.
//! - **By default** ([`default_builds`]): below [`FROM`] verified builds every build runs; from [`FROM`] on, the
//!   per-build rows run on the covering set (`NGFXE_BUILDS` to their children, read by
//!   `ngfxe_tests::Builds::selected`), the rest rolling through the long tier, with a full pass before a release and
//!   when asked (`--builds all`).
//! - **Asked for** (`validate --builds covering|all|ID,…`): the per-build rows on the covering set, every build or the
//!   builds named, whatever the count. The scenario tiers and the A/B take their own build lists.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::BuildStatus;

/// The number of verified builds from which the per-build rows run on the covering set.
pub(super) const FROM: usize = 15;

/// The verified builds, in the catalogue's order: (family, build id, the covering key).
fn verified() -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    for family in CATALOGUE.families {
        for product in family.products {
            for b in product.builds {
                if !matches!(b.status, BuildStatus::Verified { .. }) {
                    continue;
                }
                let board = b.pins.map_or("", |p| p.board.id);
                out.push((family.name, b.id, format!("{}|{board}", family.name)));
            }
        }
    }
    out
}

/// The covering set, in the catalogue's order: the first verified build of each (family, board), and
/// every verified build of `family` when one is named.
pub(super) fn covering(family: Option<&str>) -> Vec<&'static str> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (f, id, key) in verified() {
        let first = !seen.contains(&key);
        if first {
            seen.push(key);
        }
        if first || family == Some(f) {
            out.push(id);
        }
    }
    out
}

/// The builds the per-build rows run on when `--builds` is not given: every build (`None`) while fewer than [`FROM`]
/// builds are verified, else the covering set; and in words.
pub(super) fn default_builds(family: Option<&str>) -> (Option<String>, String) {
    let n = verified().len();
    if n < FROM {
        (
            None,
            format!("every build ({n} verified: the sampling is switched on at {FROM})"),
        )
    } else {
        let set = covering(family);
        (
            Some(set.join(",")),
            format!(
                "the covering set, {} of {n} verified builds: {}",
                set.len(),
                set.join(", ")
            ),
        )
    }
}

/// `--builds VALUE`: `covering`, `all`, or build ids (each registered), as the per-build rows take them.
///
/// # Errors
/// An id the catalogue does not register.
pub(super) fn parse(value: &str, family: Option<&str>) -> anyhow::Result<(Option<String>, String)> {
    match value {
        "all" => Ok((None, String::from("every build (--builds all)"))),
        "covering" => {
            let set = covering(family);
            Ok((
                Some(set.join(",")),
                format!("the covering set (--builds covering): {}", set.join(", ")),
            ))
        }
        ids => {
            let unknown: Vec<&str> = ids
                .split(',')
                .map(str::trim)
                .filter(|id| CATALOGUE.build(id).is_none())
                .collect();
            if !unknown.is_empty() {
                anyhow::bail!("validate: --builds names no registered build: {}", unknown.join(", "));
            }
            Ok((Some(ids.to_owned()), format!("the builds named (--builds {ids})")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FROM, covering, default_builds, parse, verified};

    /// The covering set holds one verified build per hardware class, in the catalogue's order; a family named brings all
    /// its verified builds; below the switch every build runs by default.
    #[test]
    fn the_covering_set_is_one_build_a_class() {
        let all = verified();
        let set = covering(None);
        assert!(!set.is_empty() && set.len() <= all.len());
        let keys: Vec<&String> = all
            .iter()
            .filter(|(_, id, _)| set.contains(id))
            .map(|(_, _, k)| k)
            .collect();
        let mut unique = keys.clone();
        unique.dedup();
        assert_eq!(keys.len(), unique.len(), "one build a class");
        assert!(
            set.len() < all.len(),
            "builds share a board: one of each class, {set:?}"
        );
        let order: Vec<&str> = all.iter().map(|(_, id, _)| *id).filter(|id| set.contains(id)).collect();
        assert_eq!(order, set, "in the catalogue's order");
        let upp = covering(Some("upp"));
        assert_eq!(upp.len(), all.iter().filter(|(f, _, _)| *f == "upp").count());
        if all.len() < FROM {
            assert_eq!(default_builds(None).0, None);
        }
        assert!(parse("no-such-build", None).is_err());
        assert_eq!(parse("all", None).unwrap().0, None);
    }
}
