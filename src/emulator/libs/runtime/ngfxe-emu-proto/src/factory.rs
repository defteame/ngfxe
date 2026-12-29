// SPDX-License-Identifier: MPL-2.0

//! The die factory's identity and cache layout: its procedures' revisions, its stamp's schema and the names a die is
//! kept under. A host reads these to find and judge a die without linking the factory, which would bring in the
//! firmware tools and the session. `ngfxe-emu-factory` takes its revisions from here and writes its cache by these
//! names.
//!
//! The cache, relative to its `dies/` tree (`/`-separated; joined onto the folder natively, the storage's paths on the
//! web):
//!
//! ```text
//! <build>/r<N>/final.nor      the die (DIE)
//! <build>/r<N>/stamp.json     what it was built from (STAMP)
//! <build>/r<N>/dsp-xlat.xlp   the DSP translator's profile a stage left (PROFILE)
//! .partial/                   where a download waits until it is whole and checked (PARTIAL)
//! ```

use alloc::format;
use alloc::string::String;

/// The factory's revision: bump it when *how* a die is made changes. The cache keeps each revision's die in its own
/// directory, `dies/<build>/r<N>/`, so a die an earlier implementation made at a revision is a fixture of that
/// revision.
pub const FACTORY_REV: u32 = 3;

/// Every lay procedure's revision, by its id (a package rule's `procedure`). A change to how a procedure's dies are
/// made bumps its revision; the S40 lay's (`dct4`) is [`FACTORY_REV`]. A procedure in bring-up has its row whether or
/// not the factory is built with its family (`dct4-wd2`, the WD2 bring-up lay, with the factory's `wd2`; `dct4-ape`,
/// the lay of a phone with an application engine, with its `upp-omap1`). The last field is whether its published images
/// bring a translator's profile ([`brings_profile`]).
pub const PROCEDURE_REVISIONS: [(&str, u32, bool); 8] = [
    ("dct4", FACTORY_REV, false),
    ("dct4-image", 1, false),
    ("dct4-areas", 1, false),
    ("dct4-ppm", 1, false),
    ("dct4-s30", 1, false),
    ("dct4-tiku", 6, false),
    ("dct4-wd2", 7, true),
    ("dct4-ape", 2, false),
];

/// The revision of the lay procedure `id` ([`PROCEDURE_REVISIONS`]); `None` for a procedure the factory does not lay.
#[must_use]
pub const fn procedure_revision(id: &str) -> Option<u32> {
    let mut i = 0;
    while i < PROCEDURE_REVISIONS.len() {
        let (p, r, _) = PROCEDURE_REVISIONS[i];
        if p.len() == id.len() && same(p.as_bytes(), id.as_bytes()) {
            return Some(r);
        }
        i += 1;
    }
    None
}

/// Whether `a` and `b`, of one length, hold the same bytes (a `const` comparison).
const fn same(a: &[u8], b: &[u8]) -> bool {
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The DCT-4 lay procedures whose last stage is the S40 lay's, whose dies' keys and image names use [`FACTORY_REV`]
/// (`ngfxe-emu-factory`'s `revision_of_record`); each one's own revision stays in its key's `procedure`. Every other
/// procedure uses its own revision ([`procedure_revision`]).
pub const OF_FACTORY_REV: [&str; 5] = ["dct4", "dct4-image", "dct4-areas", "dct4-ppm", "dct4-s30"];

/// Whether the published images of the lay procedure `id` bring a translator's profile ([`PROFILE`]), so that the first
/// session of a phone just downloaded finds the blocks of its start and of its first call named. It decides nothing but
/// speed: an image without one is published and taken as any other. What a stage leaves beside another procedure's die
/// stays there.
#[must_use]
pub fn brings_profile(id: &str) -> bool {
    PROCEDURE_REVISIONS.iter().any(|&(p, _, brings)| brings && p == id)
}

/// The factory stamp's schema id (`stamp.json` beside a die).
pub const FACTORY_STAMP_SCHEMA: &str = "ngfxe.factory.stamp/1";

/// The die's file name in its revision's directory.
pub const DIE: &str = "final.nor";
/// The factory stamp's file name, beside the die.
pub const STAMP: &str = "stamp.json";
/// The file name of the DSP translator's profile, beside the die where a stage booted the DSP's code translated: the
/// warm start of phones made from the die, never in its key or stamp.
pub const PROFILE: &str = "dsp-xlat.xlp";
/// The folder partial downloads wait in: not a build (its name starts with a dot, which no build's may).
pub const PARTIAL: &str = ".partial";

/// A build's directory for a factory revision: `<build>/r<N>`.
#[must_use]
pub fn rev_dir(build: &str, rev: u32) -> String {
    format!("{build}/r{rev}")
}

/// The die of a build at a factory revision: `<build>/r<N>/final.nor`.
#[must_use]
pub fn die_path(build: &str, rev: u32) -> String {
    format!("{}/{DIE}", rev_dir(build, rev))
}

/// The stamp beside it: `<build>/r<N>/stamp.json`.
#[must_use]
pub fn stamp_path(build: &str, rev: u32) -> String {
    format!("{}/{STAMP}", rev_dir(build, rev))
}

/// A revision directory's name read back (`r3`, `R3`): its number, or `None`.
#[must_use]
pub fn rev_number(name: &str) -> Option<u32> {
    let n = name.strip_prefix(['r', 'R'])?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .then(|| n.parse().ok())
        .flatten()
}

/// Whether a file name is a die's: [`DIE`], whatever its letters' case.
#[must_use]
pub fn is_die(name: &str) -> bool {
    name.eq_ignore_ascii_case(DIE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_layout() {
        assert_eq!(rev_dir("ab12-0100", 3), "ab12-0100/r3");
        assert_eq!(die_path("ab12-0100", 3), "ab12-0100/r3/final.nor");
        assert_eq!(stamp_path("ab12-0100", 3), "ab12-0100/r3/stamp.json");
        assert!(PARTIAL.starts_with('.'), "never a build's name");
    }

    #[test]
    fn a_revision_directory_read_back() {
        assert_eq!(rev_number("r3"), Some(3));
        assert_eq!(rev_number("R12"), Some(12));
        assert_eq!(rev_dir("b", 7).rsplit('/').next().and_then(rev_number), Some(7));
        for name in ["r", "rx", "r-1", "work", "3", ""] {
            assert_eq!(rev_number(name), None, "{name}");
        }
    }

    #[test]
    fn a_die_in_any_case() {
        assert!(is_die("final.nor") && is_die("FINAL.NOR"));
        assert!(!is_die("final.nand") && !is_die("stamp.json"));
    }

    /// Each procedure's revision, and whether its images bring a profile, is found by its whole id only; every
    /// procedure in `OF_FACTORY_REV` has one.
    #[test]
    fn a_procedure_s_row_is_found_by_its_id() {
        for (id, r, brings) in PROCEDURE_REVISIONS {
            assert_eq!((procedure_revision(id), brings_profile(id)), (Some(r), brings), "{id}");
        }
        assert_eq!(procedure_revision("dct4"), Some(FACTORY_REV));
        for id in ["", "dct", "dct4-", "dct4-imagex", "dct3"] {
            assert_eq!((procedure_revision(id), brings_profile(id)), (None, false), "{id:?}");
        }
        for id in OF_FACTORY_REV {
            assert!(procedure_revision(id).is_some(), "{id}");
        }
    }
}
