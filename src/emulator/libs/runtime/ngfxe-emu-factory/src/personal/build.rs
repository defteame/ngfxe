// SPDX-License-Identifier: MPL-2.0

//! A person's build: the die of a recipe from the files given (an installer, or a set of a package's files), for a
//! build no product lists and a variant's die too.

use ngfxe_desc::{PmSource, ProcedureId};

use super::host::{PersonalHost, personal, without_product_file};
use super::identify::{base, firmware_of, is_product_file};
use super::installers::{Packages, installers_of};
use crate::die_path;
use crate::error::{FactoryError, Stage};
use crate::host::Host;
use crate::inputs::Package;
use crate::make::{self, Options};
use crate::recipe::{BuildRecipe, NoLibrary};
use crate::unlisted::Unlisted;

/// A build's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    /// The die's path in the cache (`<die id>/r<N>/final.nor`).
    pub die: String,
    /// Its SHA-256.
    pub sha256: String,
    /// It is the recipe's reference die by SHA-256: the build's, or for a build without a product file the die the
    /// build pins for that, which the same golden tests check.
    pub reference: bool,
    /// It was in the cache already, the die these files make: nothing built.
    pub cached: bool,
    /// Its phone asks its person the questions of its first start, whose answers its rule knows for the reference
    /// image: this die's phone showed other pages, and was left as it was laid (`Stamp::first_start`).
    pub asks: bool,
}

/// The die of `r` from a person's `installer` and, when they have one, `pm`, into `cache`: the cache's own when it
/// already holds the recipe's reference die, else built (replacing the cache's die of that id). With no `pm` the recipe
/// is `r`'s without a product file ([`without_product_file`]): the die `<build id>-bare`.
///
/// # Errors
/// [`FactoryError`] naming the stage that failed (`cancelled` when [`Host::cancelled`] returned true between stages);
/// a product that needs its product file given none, or a recipe without one given one.
pub fn build(
    r: &BuildRecipe,
    installer: Vec<u8>,
    pm: Option<Vec<u8>>,
    cache: &dyn Host,
) -> Result<Built, FactoryError> {
    build_package(r, Package::One(installer), pm, cache)
}

/// [`build`] from a package of one file or a set of files (the recipe [`crate::set::recipe`] makes of a set, with the
/// set it lays), or from the two installers of a recipe that names two ([`super::Installers::laid`]).
///
/// # Errors
/// As [`build`].
pub fn build_package(
    r: &BuildRecipe,
    packages: impl Into<Packages>,
    pm: Option<Vec<u8>>,
    cache: &dyn Host,
) -> Result<Built, FactoryError> {
    let made;
    let r = match (&pm, &r.pm) {
        (Some(_), Some(_)) | (None, None) => r,
        (None, Some(_)) => {
            made = without_product_file(r)?;
            &made
        }
        (Some(_), None) => {
            return Err(FactoryError::failed(
                Stage::Inputs,
                format!("{} is laid without a product file: one was given", r.build),
            ));
        }
    };
    let die = die_path(&r.build);
    if let Some(reference) = r.die()
        && make::holds_reference(r, cache)
    {
        return Ok(Built {
            die,
            sha256: reference.to_owned(),
            reference: true,
            cached: true,
            asks: false,
        });
    }
    let host = PersonalHost::with_package(r, packages, pm, cache);
    let recipe = personal(r);
    let ready = make::ensure(
        &recipe,
        &host,
        &Options {
            rebuild: false,
            keep_work: false,
        },
    )?;
    let sha256 = ready.stamp.die.image.sha256.clone();
    Ok(Built {
        die,
        reference: r.die() == Some(sha256.as_str()),
        sha256,
        cached: ready.status == make::Status::Cached,
        asks: !r.first_start.is_empty() && ready.stamp.first_start.is_none(),
    })
}

/// The die `wanted` (a build's id, as the factory's table names it) from whatever files a person gave for it, each
/// `(name, bytes)` (the protocol's paths passed whole; a folder's files by their paths under it). The product file
/// among them is found by its content. An installer that holds the build (or an archive of one, or of its unpacked
/// files: forms 1–3) is built from as [`build`] builds, a build of two installers from both ([`super::Installers`]);
/// else the set of the rest (loose flash files, a folder's, an archive's members) is identified, its main image's build
/// found by its key and the build's reference variant laid from its packs ([`crate::set`]). A version no build
/// registers is built the same way, by its product's package rule ([`crate::unlisted`]). A build whose lay takes no
/// product file leaves one among them out: a folder or an archive may hold it beside the package.
///
/// # Errors
/// [`FactoryError`] as [`build`]; at the inputs: two product files, a build none of the files holds, one of a build's
/// two installers without the other, a variant the set does not hold.
pub fn build_given(wanted: &str, files: Vec<(String, Vec<u8>)>, cache: &dyn Host) -> Result<Built, FactoryError> {
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let d = ngfxe_catalogue::ids::read_die_id(wanted);
    let (mut pms, mut rest): (Vec<_>, Vec<_>) = files.into_iter().partition(|(n, b)| is_product_file(n, b));
    if !lay_of(d.build).is_none_or(crate::recipe::takes_product_file) {
        pms.clear();
    }
    let pm = match pms.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        [a, more @ ..] if more.iter().all(|m| m.1 == a.1) => Some(a.clone()),
        many => {
            let names: Vec<&str> = many.iter().map(|(n, _)| base(n)).collect();
            return Err(fail(format!(
                "two product files given ({}): give one",
                names.join(", ")
            )));
        }
    };
    // a phone with an application engine: its version's files are found in whatever was given
    if super::engine::is_one(d.build)
        && let Some(built) = build_engine_given(wanted, &mut rest, cache)
    {
        return built;
    }
    // a version no build registers: its own recipe, by its product's package rule
    if crate::recipe::pinned(d.build).is_none() {
        return build_unlisted_given(wanted, pm.map(|(_, b)| b), rest, cache);
    }
    // a variant's die (`<build id>-<slug>`): the variant chosen among the files' own
    if let Some(slug) = d.variant {
        return build_variant_given(d.build, slug, pm.map(|(_, b)| b), rest, cache);
    }
    // an installer (or an archive of one, or of its files unpacked) that holds the build: its own form
    if let Some(r) = crate::find(wanted)
        && let Some(given) = installers_of(wanted, &rest)
    {
        // another package of the version: its own variant, never the tested one
        if let Some(slug) = given.other_variant().map_err(fail)? {
            return build_variant_given(wanted, &slug, pm.map(|(_, b)| b), rest, cache);
        }
        let (r, packages) = given.laid(r).map_err(fail)?;
        drop(rest);
        return build_package(&r, packages, pm.map(|(_, b)| b), cache);
    }
    // else the set of the rest
    build_from_set(
        wanted,
        rest,
        |f| f.builds.iter().any(|(_, b)| b.id == wanted),
        || match firmware_of(wanted) {
            Some(v) => format!(
                "the phone's software ({v}) is not among these files: add its main image's flash file with its \
                 {}, or its installer",
                packs_text(wanted)
            ),
            None => format!("{wanted}: not a firmware this ngfxe builds from these files"),
        },
        crate::set::Choice::Reference,
        pm.map(|(_, b)| b),
        cache,
    )
}

/// [`build_given`] for a phone with an application engine, whose version's files `rest` holds; `None` where it holds
/// none of them. They are out of `rest` as the build begins.
fn build_engine_given(
    wanted: &str,
    rest: &mut Vec<(String, Vec<u8>)>,
    cache: &dyn Host,
) -> Option<Result<Built, FactoryError>> {
    Some(match super::engine::laid(wanted, rest)? {
        Err(why) => Err(FactoryError::failed(Stage::Inputs, why)),
        Ok((r, packages)) => {
            rest.clear();
            build_package(&r, packages, None, cache)
        }
    })
}

/// The procedure the build `id` is laid by: a registered build's, or a version's no build registers.
fn lay_of(id: &str) -> Option<ProcedureId> {
    crate::recipe::pinned(id)
        .and_then(|(p, b)| p.package_of(b))
        .map(|(_, rule)| rule.procedure)
        .or_else(|| Unlisted::by_id(id).map(|u| u.rule.procedure))
}

/// The packs the build `id` is laid from, for a person: its language pack, and its content or its NAI file where it is
/// laid with one.
fn packs_text(id: &str) -> &'static str {
    if crate::set::nai_file(id, "").is_some() {
        "language pack and NAI file"
    } else if lay_of(id).is_none_or(crate::recipe::lays_content) {
        "language pack and content"
    } else {
        "language pack"
    }
}

/// The die of `build` from the set the files `rest` make ([`crate::set`]): the main image `pick` chooses (none chosen:
/// a refusal with `missing`'s words), its recipe of the variant `choice` ([`crate::set::recipe`]), built as
/// [`build_package`] builds with the product file `pm`.
///
/// # Errors
/// As [`build_package`]; at the inputs: files that make no set, no main image chosen, a recipe refused.
fn build_from_set(
    build: &str,
    rest: Vec<(String, Vec<u8>)>,
    pick: impl Fn(&crate::set::Found) -> bool,
    missing: impl FnOnce() -> String,
    choice: crate::set::Choice,
    pm: Option<Vec<u8>>,
    cache: &dyn Host,
) -> Result<Built, FactoryError> {
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let set = crate::unpack::set(rest).map_err(|e| fail(format!("the files given: {e}")))?;
    if let Some(whose) = crate::set::of_another_type(&set) {
        return Err(fail(format!("the files of {whose}")));
    }
    let found = crate::set::found(&set);
    let f = found.iter().find(|f| pick(f)).ok_or_else(|| fail(missing()))?;
    let (r, package) = crate::set::recipe(build, &set, f, choice).map_err(fail)?;
    drop(set);
    build_package(&r, package, pm, cache)
}

/// [`build_given`] for a build no product lists: the die `wanted` (`rh20-v0515`, `rh20-v0515-0510960`) from an
/// installer among `rest` that holds the build ([`crate::unlisted::from_installer`]: its table's entry of the die id's
/// slug, else the product's reference variant's), else from their set ([`crate::set::recipe`]: its packs); laid with
/// the product file `pm`, or without one where its product's rule allows.
fn build_unlisted_given(
    wanted: &str,
    pm: Option<Vec<u8>>,
    mut rest: Vec<(String, Vec<u8>)>,
    cache: &dyn Host,
) -> Result<Built, FactoryError> {
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let d = ngfxe_catalogue::ids::read_die_id(wanted);
    let u = Unlisted::by_id(d.build).ok_or_else(|| fail(crate::unlisted::no_build(wanted)))?;
    if d.source == PmSource::Bare && pm.is_some() {
        return Err(fail(format!("{wanted} is laid without a product file: one was given")));
    }
    let holds = |(name, bytes): &(String, Vec<u8>)| {
        let all = crate::unlisted::in_installer(base(name), bytes);
        all.iter().any(|x| x.id() == d.build)
    };
    if let Some(at) = rest.iter().position(holds) {
        let (name, bytes) = rest.swap_remove(at);
        drop(rest);
        let r =
            crate::unlisted::from_installer(base(&name), &bytes, d.build, pm.as_deref(), d.variant).map_err(fail)?;
        return build(&r, bytes, pm, cache);
    }
    let choice = d.variant.map_or(crate::set::Choice::Reference, |s| {
        crate::set::Choice::Variant(s.to_owned())
    });
    build_from_set(
        d.build,
        rest,
        |f| f.unlisted.is_some_and(|x| x.id() == d.build),
        || {
            format!(
                "the phone's software (V {}) is not among these files: add its main image's flash file with its \
                 {}, or its installer",
                u.firmware(),
                packs_text(d.build)
            )
        },
        choice,
        pm,
        cache,
    )
}

/// [`build_given`] for a variant's die: `build_id`'s variant `slug` from the installers among `rest` that hold the build
/// (their tables' entry of that slug, [`crate::recipe::for_variant`]), else from their set
/// ([`crate::set::Choice::Variant`]).
fn build_variant_given(
    build_id: &str,
    slug: &str,
    pm: Option<Vec<u8>>,
    rest: Vec<(String, Vec<u8>)>,
    cache: &dyn Host,
) -> Result<Built, FactoryError> {
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let (product, registered) = crate::recipe::pinned(build_id).ok_or_else(|| {
        fail(format!(
            "{build_id}-{slug}: a variant of a build no product lists is the one its product file names"
        ))
    })?;
    // its files unpacked are a set, whose variants the packs themselves make
    if let Some(given) = installers_of(build_id, &rest).filter(|i| !i.is_unpacked()) {
        let table = given.variants().map_err(fail)?;
        let i = crate::variant::pick(&table.entries, slug).map_err(fail)?;
        let e = table.entries.get(i);
        let name = given.name_of(i >= table.own);
        if let Some(e) = e {
            crate::variant::nai_of_entry(name, build_id, e).map_err(fail)?;
        }
        let v = e
            .and_then(crate::variant::Variant::of_entry)
            .ok_or_else(|| fail(format!("{build_id}: the variant {slug} lacks a pack in {name}")))?;
        let recipe_of = if table.reference == Some(i) {
            crate::recipe::for_variant
        } else {
            crate::recipe::for_another
        };
        let r = recipe_of(product, registered, &v, PmSource::ProductFile, &NoLibrary)
            .ok_or_else(|| fail(format!("{build_id}: no recipe of the variant {slug}")))?;
        // a variant the package with the main image holds is laid from that one alone
        let r = if i < table.own { r.of_one_installer() } else { r };
        let (r, packages) = given.laid(r).map_err(fail)?;
        drop(rest);
        return build_package(&r, packages, pm, cache);
    }
    build_from_set(
        build_id,
        rest,
        |f| f.builds.iter().any(|(_, b)| b.id == build_id),
        || format!("{build_id}: its phone's software is not among these files"),
        crate::set::Choice::Variant(slug.to_owned()),
        pm,
        cache,
    )
}
