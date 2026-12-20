// SPDX-License-Identifier: MPL-2.0

//! Trials across crates or with firmware, and their shared library: the build table, a die or its loud skip, the rigs.
//! What the trials cover, how they skip and where they run: `tests/README.md`.
//!
//! The library holds:
//!
//! - [`builds()`], the build table: every build the catalogue registers, with its status, the capability filters and
//!   each family's measured facts ([`builds::upp`]), with [`recorded_dsp`], the bench's held states ([`held`]) and the
//!   knobs ([`knob`]). It is `ngfxe-trial-builds`, re-exported as [`builds`](mod@builds), so the A/B, the bench and
//!   the radare2 comparator take it without this package.
//! - [`die`], a build's die in `ngfxe factory`'s cache (its newest revision); [`die_or_skip`] and
//!   [`selected_die_or_skip`], a `#[test]`'s die or its loud skip.
//! - [`skip`], the loud skips; [`fail`], a trial's failure; [`read_image`], a die read; [`sha16`], a pin's digest.
//! - The shared support, one module a subject (the modules below), which the trials and the lab's instruments use.

pub mod analysis;
pub mod cli_runs;
pub mod dsp_trace;
pub mod factory_host;
pub mod gprs;
pub mod hostlink;
pub mod lead3;
pub mod library;
pub mod lle;
pub mod loose;
pub mod offers;
pub mod premade;
pub mod rf;
pub mod rig;
pub mod scn;
pub mod session;
pub mod skin_views;
pub mod soak;
pub mod soft_dual;
pub mod sound;
pub mod synth_die;
pub mod tiku;
pub mod timing;
pub mod wd2;
pub mod web;

pub use ngfxe_testkit::corpus::die;
/// The first 16 hex digits of a SHA-256: how a golden line pins a trace, a table or a run's output.
pub use ngfxe_testkit::sums::sha16;
/// The build table and its family files (`ngfxe_tests::builds::upp`).
pub use ngfxe_trial_builds as builds;
pub use ngfxe_trial_builds::{Builds, TestBuild, With, builds, held, knob, recorded_dsp};

/// A trial's failure (`libtest-mimic`'s) with `e`'s text, for the `?`s of the trials and the lab.
pub fn fail(e: impl std::fmt::Display) -> ngfxe_testkit::trial::Failed {
    ngfxe_testkit::trial::Failed::from(e.to_string())
}

/// The die of `build`, read ([`die`]). A missing die is a failure, not a skip: a trial registered on the build found
/// it already.
///
/// # Errors
///
/// No die, or one that cannot be read.
pub fn read_image(build: &str) -> Result<Vec<u8>, ngfxe_testkit::trial::Failed> {
    std::fs::read(die(build).ok_or_else(|| fail("the die vanished"))?).map_err(fail)
}

/// The die of `build` for a `#[test]`: its reference die (`ngfxe_testkit::corpus::die_or_why`), else its die laid
/// without a product file ([`bare_die_in`], printed under `label`), else `None` after a loud skip ([`skip::skip`]). A
/// cache root that is set but missing fails the test.
///
/// # Panics
///
/// On a broken cache root, and when skips are failures.
#[must_use]
pub fn die_or_skip(label: &str, build: &str) -> Option<std::path::PathBuf> {
    match ngfxe_testkit::corpus::die_or_why(build) {
        Ok(d) => Some(d),
        Err(ngfxe_testkit::corpus::CacheError::Usage(why)) => panic!("{label}: {why}"),
        Err(e) => {
            if let Some((d, id)) = ngfxe_testkit::corpus::dies_root()
                .ok()
                .and_then(|dies| bare_die_in(&dies, build))
            {
                ngfxe_testkit::trial::say(&format!(
                    "{label}: no reference die for {build} in the cache; using {id} (laid from the installer alone)"
                ));
                return Some(d);
            }
            skip::skip(label, &e.to_string());
            None
        }
    }
}

/// The die of `build` laid without a product file, from the installer alone (`ngfxe factory build --no-product-file`),
/// in the dies' tree `dies`, with its id (`<build>-bare`). Only a build whose reference die is laid from a product file
/// and which pins such a die (`Build::bare_die`) has one; the long tier's `scenarios-bare` steps hold it to its
/// reference die's goldens. `None` otherwise, or where the tree holds none.
#[must_use]
pub fn bare_die_in(dies: &std::path::Path, build: &str) -> Option<(std::path::PathBuf, String)> {
    let (_, b) = ngfxe_catalogue::CATALOGUE.build(build)?;
    if b.laid_without_product_file() || b.bare_die().is_none() {
        return None;
    }
    let id = ngfxe_catalogue::ids::die_id(build, ngfxe_desc::PmSource::Bare);
    ngfxe_testkit::corpus::newest_die(dies, &id).map(|d| (d, id))
}

/// [`die_or_skip`] for a build the run may leave out: a build `NGFXE_BUILDS` does not select is passed over with a
/// line (`<test>: not in NGFXE_BUILDS`), not a skip, as no input is missing.
///
/// # Panics
///
/// As [`die_or_skip`].
#[must_use]
pub fn selected_die_or_skip(test: &str, build: &str) -> Option<std::path::PathBuf> {
    if !builds().trialled().selected().has(build) {
        ngfxe_testkit::trial::say(&format!("{test}: not in NGFXE_BUILDS"));
        return None;
    }
    #[cfg(feature = "tiku")]
    if build == tiku::BUILD {
        return tiku::die_or_skip(test);
    }
    die_or_skip(test, build)
}

/// Loud skips for a missing host tool in a test a validate step runs (and the `--ignored` gate tests' dies): `SKIP
/// <test>: <why>` on stderr past the harness's capture (`ngfxe_testkit::trial::say`), then `ok`; a failure under
/// `NGFXE_REQUIRE_CORPUS`. Any other absent input is a `libtest-mimic` trial (`ngfxe_testkit::trial::absent`), counted
/// as skipped (`tests/README.md`, "Loud skips").
pub mod skip {
    use ngfxe_testkit::trial::{require_inputs, say};

    /// Skips `test` with `reason`: `SKIP <test>: <reason>` on stderr, or a panic when `NGFXE_REQUIRE_CORPUS` is set
    /// (`ngfxe_testkit::trial::require_inputs`).
    ///
    /// # Panics
    ///
    /// When skips are failures.
    pub fn skip(test: &str, reason: &str) {
        assert!(
            !require_inputs(),
            "{test}: input absent ({reason}) and NGFXE_REQUIRE_CORPUS is set"
        );
        say(&format!("SKIP {test}: {reason}"));
    }
}

#[cfg(test)]
mod tests {
    use super::bare_die_in;

    /// A die laid without a product file stands in only for a build whose reference die is laid from one, once the
    /// tree holds it; a build whose reference die is itself laid without one, and an unregistered name, get none.
    #[test]
    fn a_die_laid_without_a_product_file_stands_in_where_the_build_lays_one_apart() {
        let t = ngfxe_testkit::scratch::TempDir::new("bare-die").expect("a scratch folder");
        let lay = |id: &str| {
            let d = t.path().join(id).join("r3");
            std::fs::create_dir_all(&d).expect("a die's folder");
            std::fs::write(d.join("final.nor"), b"a die").expect("a die");
        };
        assert_eq!(bare_die_in(t.path(), "rh20-0408"), None, "nothing laid yet");
        lay("rh20-0408");
        assert_eq!(
            bare_die_in(t.path(), "rh20-0408"),
            None,
            "its reference die is no die laid without a product file"
        );
        lay("rh20-0408-bare");
        let (die, id) = bare_die_in(t.path(), "rh20-0408").expect("its die laid without a product file");
        assert_eq!(id, "rh20-0408-bare");
        assert_eq!(die, t.path().join("rh20-0408-bare").join("r3").join("final.nor"));
        // the 3220's reference die is itself laid without a product file
        lay("rh37-v0622-bare");
        assert_eq!(bare_die_in(t.path(), "rh37-v0622"), None);
        assert_eq!(bare_die_in(t.path(), "zz37-v0100"), None);
    }
}
