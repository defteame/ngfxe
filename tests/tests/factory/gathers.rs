// SPDX-License-Identifier: MPL-2.0

//! A package's flash files given loose, held to its installer: the stages get the same inputs from both, for the
//! product's reference variant and for another one (firmware tier, no stage run). A file the package lays that a set
//! does not know, or does not lay, shows here.

use super::*;

use ngfxe_desc::PmSource;
use ngfxe_emu_factory::inputs::Package;
use ngfxe_emu_factory::set::{self, Choice};
use ngfxe_emu_factory::variant::Variant;
use ngfxe_fw_facade::package::PackageVariant;

/// The builds whose loose files make the reference variant alone: the 3100's packages name a retail content `x`, the
/// letter and `1` (`xb1`), which a set pairs with no other language pack than the reference variant's.
const REFERENCE_ALONE: &[&str] = &["rh19-v0631", "rh19-v0310"];

/// What a die is laid from, of the inputs of `r` over `package`: the images and where each lies. The product file and
/// the settings files are the person's own in both forms, so they are left out of both.
fn laid_from(r: &BuildRecipe, package: Package) -> Result<impl PartialEq + use<>, Failed> {
    let r = BuildRecipe {
        corpus_mcu: None,
        pm: None,
        made: &[],
        ..r.clone()
    };
    let files = Files {
        package,
        pm: None,
        corpus_mcu: None,
    };
    let i = gather(&r, &files).map_err(|e| fail(format!("{}: {e}", r.build)))?;
    Ok((
        (i.mcu, i.mcu_areas, i.ucp, i.content_image),
        (i.ppm, i.ppm_at, i.ucp_at, i.pack_files, i.nai),
    ))
}

/// The recipe and the set `files` make for `choice` of `r`'s build.
fn from_set(r: &BuildRecipe, files: Vec<(String, Vec<u8>)>, choice: Choice) -> Result<(BuildRecipe, Package), String> {
    let set = ngfxe_fw_facade::set::Set::open(files).map_err(|e| e.to_string())?;
    let found = set::found(&set);
    let f = found
        .iter()
        .find(|f| f.builds.iter().any(|(_, b)| b.id == r.build))
        .ok_or("its main image is not known")?;
    set::recipe(&r.build, &set, f, choice)
}

/// Another variant than `r`'s reference one, of a package with no table of its product codes: the first language pack
/// beside it whose name, and its content's, differ in the letter alone.
fn by_letter(r: &BuildRecipe, installer: &[u8]) -> Option<(String, BuildRecipe)> {
    let content = set::content_id(&r.ucp).unwrap_or_default();
    let own = r.ppm.chars().next_back()?;
    ('a'..='z').filter(|l| *l != own).find_map(|l| {
        let named = |name: &str, id: &str| name.strip_suffix(id).map(|stem| format!("{stem}{l}"));
        let other = BuildRecipe {
            ppm: named(&r.ppm, &own.to_string())?,
            ucp: named(&r.ucp, content)?,
            ..r.clone()
        };
        ngfxe_tests::loose::members(installer, r.dpc.as_deref(), &[&other.ppm, &other.ucp])
            .is_ok()
            .then(|| (l.to_string(), other))
    })
}

/// Another variant of `r`'s build than its reference one, by its pack's letter: the first of the package's table that
/// loose files make too (a retail entry, its content the one its language pack's letter names), or of its files
/// ([`by_letter`]).
fn another(r: &BuildRecipe, installer: &[u8]) -> Result<Option<(String, BuildRecipe)>, Failed> {
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer);
    let (p, build) = ngfxe_catalogue::CATALOGUE
        .build(&r.build)
        .ok_or_else(|| fail(format!("{}: not registered", r.build)))?;
    let table = personal::variants(name, installer)
        .into_iter()
        .find(|o| o.build == r.build);
    let lib = ngfxe_cli::library::this_computer();
    let retail = |e: &PackageVariant| {
        let content = e.content.as_deref();
        content.is_none()
            || content.and_then(set::content_id).map(str::to_ascii_lowercase)
                == e.letter.as_deref().map(str::to_ascii_lowercase)
    };
    let listed = table.iter().find_map(|o| {
        let (_, e) = o
            .entries
            .iter()
            .enumerate()
            .find(|(i, e)| Some(*i) != o.reference && e.complete && retail(e))?;
        let v = Variant::of_entry(e)?;
        let of = ngfxe_emu_factory::for_variant(p, build, &v, PmSource::ProductFile, lib)?;
        Some((v.letter?, of))
    });
    Ok(listed.or_else(|| by_letter(r, installer)))
}

/// The flash files `from_installer` lays, given loose, are the inputs its installer gives.
fn same_inputs(
    what: &str,
    r: &BuildRecipe,
    from_installer: &BuildRecipe,
    choice: Choice,
    installer: &[u8],
    c: &mut Checks,
) -> Result<(), Failed> {
    let files = ngfxe_tests::loose::flash_files(from_installer, installer).map_err(fail)?;
    let given: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    println!("factory: {what}: {}", given.join(", "));
    let (loose, package) = from_set(r, files, choice).map_err(|e| fail(format!("{what}: {e}")))?;
    c.ok(
        &format!("{what}: the same inputs from its loose files as from its installer"),
        laid_from(&loose, package)? == laid_from(from_installer, Package::One(installer.to_vec()))?,
    )
}

/// The reference variant's flash files given loose, and another variant's ([`REFERENCE_ALONE`] aside): the inputs their
/// installer gives.
pub(super) fn loose_files_gather(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let installer = roots_host(PathBuf::from("unused"))?
        .firmware(&r.installer)
        .map_err(|e| fail(format!("{e:?}")))?;
    let reference = format!("{b}, the reference variant");
    same_inputs(&reference, r, r, Choice::Reference, &installer, c)?;
    let other = another(r, &installer)?;
    c.eq(
        &format!("{b}: its loose files make the reference variant alone"),
        other.is_none(),
        REFERENCE_ALONE.contains(&b),
    )?;
    let Some((letter, other)) = other else {
        return Ok(());
    };
    let slug = ngfxe_catalogue::ids::variant_slug(None, Some(&letter)).unwrap_or_default();
    same_inputs(
        &format!("{b}, pack {letter}"),
        r,
        &other,
        Choice::Variant(slug),
        &installer,
        c,
    )
}
