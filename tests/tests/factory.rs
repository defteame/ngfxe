// SPDX-License-Identifier: MPL-2.0

//! The die factory (`ngfxe-emu-factory`, factory revision 3) held to the recorded dies, keys and inputs, one subject
//! per file in `factory/`.
//!
//! The synthetic trials need no firmware. The trials over the registered recipes' files need the library index
//! `NGFXE_LIBRARY` (written by `ngfxe library index`); the firmware tier needs the installers and the corpus; the long
//! tier (`--ignored`) builds whole dies. `NGFXE_RAR_SET`: a person's `.rar` of 06.34's flash files (outside git);
//! unset, its trial is absent.

#![allow(clippy::print_stdout)]

#[path = "factory/bare.rs"]
mod bare;
#[path = "factory/cache.rs"]
mod cache;
#[path = "factory/definitions.rs"]
mod definitions;
#[path = "factory/forms.rs"]
mod forms;
#[path = "factory/gathers.rs"]
mod gathers;
#[path = "factory/hosts.rs"]
mod hosts;
#[path = "factory/loose.rs"]
mod loose;
#[path = "factory/own_package.rs"]
mod own_package;
#[path = "factory/unregistered.rs"]
mod unregistered;
#[path = "factory/variants.rs"]
mod variants;
#[path = "factory/whole_build.rs"]
mod whole_build;
#[path = "factory/wire.rs"]
mod wire;

use bare::built_bare;
use cache::{cache_rules, pairs_are_per_build};
use definitions::{
    bare_keys_are_their_own, dies_are_the_goldens, keys_are_the_stamps_of_record, options_are_the_recorded_lines,
};
use forms::built_from_form;
use gathers::loose_files_gather;
use loose::{Loose, built_from_set, persons_archive_built, persons_rar, set_cases, set_identified};
use own_package::{built_from_package, identified, package, personal_rules};
use unregistered::{EARLY, UNREGISTERED, early_built, early_identified, unregistered_built, unregistered_identified};
use variants::{acceptance_case, offers_of_packages, variants_of_packages};
use whole_build::{delay_from, inputs, progress_of, roots_host, whole_build};
use wire::wire_of_packages;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::inputs::{Files, Inputs, gather};
use ngfxe_emu_factory::personal;
use ngfxe_emu_factory::procedure::dct4::{self, names};
use ngfxe_emu_factory::stamp::{Fingerprint, Key, Stamp};
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::{BuildRecipe, FactoryError, FileError, Host, Options, Progress, Stage, Status};
use ngfxe_testkit::golden;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};

use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::library;
use ngfxe_tests::sha16;

/// The registered builds' recipes, their files located in the library as `ngfxe factory` finds them; computed once.
fn all() -> &'static [BuildRecipe] {
    static ALL: std::sync::OnceLock<Vec<BuildRecipe>> = std::sync::OnceLock::new();
    ALL.get_or_init(library::recipes)
}

/// The reference set's build ids in the catalogue's order: the builds the recorded stamps and laid-die rows cover.
fn reference_ids() -> Vec<&'static str> {
    ngfxe_catalogue::CATALOGUE
        .reference()
        .builds()
        .map(|(_, b)| b.id)
        .collect()
}

/// The reference set's first recipe, for the trials that need any one registered build.
fn first_reference() -> &'static BuildRecipe {
    let id = reference_ids()[0];
    all()
        .iter()
        .find(|r| r.build == id)
        .unwrap_or_else(|| panic!("{id}: the reference set's first build has no recipe"))
}

const LAID_DIES: &str =
    include_str!("../../src/firmware-tools/libs/image/ngfxe-fw-write/tests/golden/laid-dies-ref.tsv");

/// The product file a reference recipe names; every registered build's does.
fn pm_of(r: &BuildRecipe) -> &str {
    r.pm.as_deref().unwrap_or_default()
}

/// Whether `r`'s procedure lays its die at once, with no extraction: the image lay (`dct4-image`), an early package's
/// (`dct4-ppm`) and a Series 30 one's (`dct4-s30`).
fn laid_at_once(r: &BuildRecipe) -> bool {
    use ngfxe_emu_factory::procedure::{dct4_image, dct4_ppm, dct4_s30};
    [dct4_image::PROCEDURE, dct4_ppm::PROCEDURE, dct4_s30::PROCEDURE].contains(&r.procedure)
}

// ---------------------------------------------------------------------------------------------------------------
// hosts

/// A host over the data roots, its cache outside every git tree, recording the stages its builds report.
struct RootsHost {
    firmwares: Corpus,
    corpus: Corpus,
    cache: PathBuf,
    told: std::sync::Mutex<Vec<Progress>>,
}

// ---------------------------------------------------------------------------------------------------------------
// a person's own package

/// A host that says its build was cancelled.
struct Cancelled<'a>(&'a MemHost);

// ---------------------------------------------------------------------------------------------------------------
// a build without a product file

/// A host with a die cache and no data root, so a build over it has the person's files alone.
struct CacheOnly(PathBuf);

// ---------------------------------------------------------------------------------------------------------------
// the forms a package comes in

/// How a package's files reach the factory, other than the installer itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// The installer inside a `.zip`.
    ZipOfInstaller,
    /// The unpacked flash files and the package's `.ini` files in a folder inside a `.zip`.
    ZipOfFiles,
    /// The same files flat in a `.7z`.
    SevenZOfFiles,
    /// The same files flat in a RAR 4 `.rar`, the main image stored and the packs coded, as in a person's archive.
    RarOfFiles,
    /// The installer in a RAR 5 `.rar`, coded.
    Rar5OfInstaller,
}

fn main() {
    let mut trials = vec![
        Trial::test(
            "factory: each recipe's die is its golden shard's _dies",
            dies_are_the_goldens,
        ),
        Trial::test(
            "factory: a build without a product file has its own key, and every die of record is its own",
            bare_keys_are_their_own,
        ),
        Trial::test(
            "factory: the stages' options are the recorded command lines, in ngfxe run's spelling",
            options_are_the_recorded_lines,
        ),
        Trial::test(
            "factory: the cache serves a matching die and rebuilds a stale one",
            cache_rules,
        ),
        Trial::test(
            "factory: a die's pair is its build's -- its procedure's revision of record, its board's machine behaviour",
            pairs_are_per_build,
        ),
        Trial::test(
            "factory: a person's build takes their files, and stops when cancelled",
            personal_rules,
        ),
    ];
    let name =
        "factory: the reference keys are the stamps' of record (the recipes' files where the library's index has them)";
    trials.push(library::on_library(
        name,
        Trial::test(name, keys_are_the_stamps_of_record).with_kind(ngfxe_host::library::VAR),
    ));
    let name = "factory: a build no product lists (RH-20 05.15) is identified and its recipe derived";
    trials.push(trial::root_trial(name, Root::Firmwares, &[UNREGISTERED], |_, c| {
        unregistered_identified(c)
    }));
    let name = "factory: a build no product lists (RH-20 05.15) laid as an Unverified die";
    let t = trial::root_trial(name, Root::Firmwares, &[UNREGISTERED], |_, c| unregistered_built(c));
    trials.push(t.with_ignored_flag(true));
    let name = "factory: early packages no product lists, each known by its main image's version";
    trials.push(trial::root_trial(name, Root::Firmwares, &[EARLY], |_, c| {
        early_identified(c)
    }));
    let name = "factory: an early package no product lists made into an image, with ngfxe's own settings in its store";
    let t = trial::root_trial(name, Root::Firmwares, &[EARLY], |_, c| early_built(c));
    trials.push(t.with_ignored_flag(true));
    // the forms a package comes in, each on one build
    for (build, form) in [
        ("rh20-0634", Form::ZipOfInstaller),
        ("rh20-0634", Form::ZipOfFiles),
        ("rm37-0310", Form::SevenZOfFiles),
        ("rh20-0634", Form::RarOfFiles),
        ("rm37-0410", Form::Rar5OfInstaller),
    ] {
        let Some(r) = all().iter().find(|r| r.build == build) else {
            continue;
        };
        let name = format!(
            "factory: {build} from {}: the same dies as from the installer",
            form.words()
        );
        let t = match Corpus::open(Root::Corpus) {
            Ok(Some(c)) if !c.has(pm_of(r)) => trial::absent(&name, &format!("NGFXE_CORPUS lacks {}", pm_of(r))),
            _ => trial::root_trial(&name, Root::Firmwares, &[r.installer.as_str()], move |_, c| {
                built_from_form(r, form, c)
            }),
        };
        trials.push(library::on_library(&name, t.with_ignored_flag(true)));
    }
    let name = "factory: a set of files -- incomplete, mixed, another version's packs, another variant's, none";
    let needs: Vec<&str> = ["rh20-0634", "rh20-0408"]
        .iter()
        .filter_map(|b| all().iter().find(|r| r.build == *b).map(|r| r.installer.as_str()))
        .collect();
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| set_cases(c)),
    ));
    let needs: Vec<&str> = all().iter().map(|r| r.installer.as_str()).collect();
    let name =
        "factory: every registered package's variants -- the reference entry the build's own recipe, another its packs";
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| variants_of_packages(c)),
    ));
    let name = "factory: every registered package's variants offered -- from its installer and from its loose files";
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| offers_of_packages(c)),
    ));
    let name = "factory: every registered package's files and variants in the protocol's types -- read back the same";
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| wire_of_packages(c)),
    ));
    let name =
        "factory: rh20-0634's variant E from its installer and from its three loose files -- two die ids, one die";
    let needs: Vec<&str> = all()
        .iter()
        .filter(|r| r.build == "rh20-0634")
        .map(|r| r.installer.as_str())
        .collect();
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| acceptance_case(c)).with_ignored_flag(true),
    ));
    let name = "factory: rh20-0634's variant E from a .rar of its three flash files -- the loose files' die";
    let needs: Vec<&str> = all()
        .iter()
        .filter(|r| r.build == "rh20-0634")
        .map(|r| r.installer.as_str())
        .collect();
    trials.push(library::on_library(
        name,
        trial::root_trial(name, Root::Firmwares, &needs, |_, c| persons_archive_built(c)).with_ignored_flag(true),
    ));
    let name = "factory: a person's .rar of 06.34's flash files -- read and identified, variant E refused in words";
    trials.push(if std::env::var_os("NGFXE_RAR_SET").is_some() {
        Trial::test(name, || {
            let mut c = Checks::new("the person's .rar");
            persons_rar(&mut c)?;
            c.finish()
        })
        .with_kind("NGFXE_RAR_SET")
    } else {
        trial::absent(name, "NGFXE_RAR_SET (a person's archive, outside git)")
    });
    for r in all() {
        let rel = r.installer.as_str();
        let name = format!(
            "factory: {}'s flash files given loose make its installer's inputs: the reference variant and another",
            r.build
        );
        let t = trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| loose_files_gather(r, c));
        trials.push(library::on_library(&name, t));
    }
    for r in all() {
        let rel = r.installer.as_str();
        let name = format!(
            "factory: {} from a set of files: each identified, the recipe the reference's",
            r.build
        );
        let t = trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| set_identified(r, c));
        trials.push(library::on_library(&name, t));
        for form in [Loose::Files, Loose::Folder] {
            let name = format!("factory: {} from {}: the die of record", r.build, form.words());
            let t = match (form, Corpus::open(Root::Corpus)) {
                (Loose::Folder, Ok(Some(c))) if r.pm.is_some() && !c.has(pm_of(r)) => {
                    trial::absent(&name, &format!("NGFXE_CORPUS lacks {}", pm_of(r)))
                }
                _ => trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| built_from_set(r, form, c)),
            };
            trials.push(library::on_library(&name, t.with_ignored_flag(true)));
        }
        let name = format!("factory: {} inputs are the laid dies'", r.build);
        let t = match Corpus::open(Root::Corpus) {
            Ok(Some(c)) if !c.has(pm_of(r)) => trial::absent(&name, &format!("NGFXE_CORPUS lacks {}", pm_of(r))),
            _ => trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| inputs(r, c)),
        };
        trials.push(library::on_library(&name, t));
        let name = format!("factory whole build: {} (ngfxe factory build, in process)", r.build);
        let t = trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| whole_build(r, c));
        trials.push(library::on_library(&name, t.with_ignored_flag(true)));
        // no corpus needed
        let name = format!(
            "factory: {} built without a product file, from the installer alone: its pinned die",
            r.build
        );
        let t = trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| built_bare(r, c));
        trials.push(library::on_library(&name, t.with_ignored_flag(true)));
        let name = format!("factory: {} a person's package identified", r.build);
        let t = match Corpus::open(Root::Corpus) {
            Ok(Some(c)) if !c.has(pm_of(r)) => trial::absent(&name, &format!("NGFXE_CORPUS lacks {}", pm_of(r))),
            _ => trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| identified(r, c)),
        };
        trials.push(library::on_library(&name, t));
        if all()
            .iter()
            .find(|x| x.product == r.product)
            .is_some_and(|x| x.build == r.build)
        {
            // one build per product
            let name = format!("factory: {} built from a person's package: the reference die", r.build);
            let t = trial::root_trial(&name, Root::Firmwares, &[rel], move |_, c| built_from_package(r, c));
            trials.push(library::on_library(&name, t.with_ignored_flag(true)));
        }
    }
    trial::run(trials);
}
