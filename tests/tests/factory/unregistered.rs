// SPDX-License-Identifier: MPL-2.0

//! A build no product lists, an untested version (`ngfxe_emu_factory::unlisted`): RH-20's MCU 05.15 package
//! identified; its recipe, variants and table row derived; its die built from the installer and from the loose flash
//! files, with and without a product file. Two early packages of the 8310 ([`EARLY`]): one identified, its recipe,
//! variants and row derived, its die built with ngfxe's own settings; one of a version known not to start, named and
//! refused.

use super::*;

use ngfxe_catalogue::support::Trial as Mark;
use ngfxe_emu_factory::unlisted::{self, Unlisted};

/// RH-20's MCU 05.15 package (DP 10.0): a build of a modelled product the catalogue does not list.
pub(super) const UNREGISTERED: &str = "6220 RH-20/RH-20_DP_ver_10_0_mcusw_05_15.exe";
/// The product file it may be laid with (the registered RH-20 builds').
pub(super) const UNREGISTERED_PM: &str = "4-pm-files/6220.pm";
const ID: &str = "rh20-v0515";

/// The archive of the firmwares root that holds the 8310's packages as they came.
pub(super) const EARLY: &str = "8310 NHM-7.zip";
/// The last of them before the registered one, with the build it is. Their product-type file states no version, so each
/// is known by its main image's.
const EARLY_LAST: (&str, &str) = ("nhm-7_v6.04.exe", "nhm7-v0604");
/// The first of them, with the id its build would have and its main image's flash file: its phone does not start here.
const EARLY_FIRST: (&str, &str, &str) = ("NHM-7_v4.04.exe", "nhm7-v0404", "nhm75504.040");

/// The package of [`UNREGISTERED`], from the firmwares root; and the product file, where the corpus holds it.
fn unregistered_package() -> Result<(Vec<u8>, Option<Vec<u8>>), Failed> {
    let host = roots_host(PathBuf::from("unused"))?;
    Ok((
        host.firmware(UNREGISTERED).map_err(|e| fail(format!("{e:?}")))?,
        host.corpus(UNREGISTERED_PM).ok(),
    ))
}

/// Its reference variant's recipe from the installer, laid from `pm` where given.
fn reference_recipe(installer: &[u8], pm: Option<&[u8]>) -> Result<BuildRecipe, Failed> {
    unlisted::from_installer(UNREGISTERED, installer, ID, pm, None).map_err(fail)
}

/// The main image, content and language pack of `r`'s variant, given loose.
fn loose(r: &BuildRecipe, installer: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    ngfxe_tests::loose::flash_files(r, installer).map_err(fail)
}

/// The package (firmware tier) is identified as `rh20-v0515`, an untested version, with its recipes, offers, table row
/// and loose files; a registered build's package holds no such build.
pub(super) fn unregistered_identified(c: &mut Checks) -> Result<(), Failed> {
    let (installer, pm) = unregistered_package()?;
    let installer = installer.as_slice();
    let i = personal::identify(UNREGISTERED, installer);
    c.eq("the installer's role", i.role, Some(FileRole::Installer))?;
    c.eq("the build it is", i.builds.clone(), vec![ID.to_owned()])?;
    c.ok(&format!("untested ({})", i.what), i.what.contains("untested version"))?;
    let u = Unlisted::by_id(ID).ok_or_else(|| fail("rh20-v0515: a build no product lists"))?;
    c.eq(
        "its product and version",
        (u.designator(), u.firmware()),
        ("RH-20", String::from("05.15")),
    )?;
    recipes_of(c, installer, pm.as_deref())?;
    offers_of(c, installer)?;
    row_of(c, &u)?;
    loose_of(c, installer)?;
    not_of_registered(c)
}

/// Its recipe with and without the product file: `Unverified`, the variant the package's reference entry (Euro G), the
/// product file filling the store only. Without a product file it is laid as `rh20-v0515-bare` with the rule's records.
fn recipes_of(c: &mut Checks, installer: &[u8], pm: Option<&[u8]>) -> Result<(), Failed> {
    for pm in [pm, None] {
        let with = if pm.is_some() {
            "with its product file"
        } else {
            "without one"
        };
        let r = reference_recipe(installer, pm)?;
        c.eq(&format!("{with}: the die's id"), r.build.as_str(), ID)?;
        c.eq(
            &format!("{with}: its trust"),
            r.trust.clone(),
            ngfxe_emu_factory::Trust::Unverified,
        )?;
        c.eq(&format!("{with}: no reference die"), r.die(), None)?;
        c.eq(
            &format!("{with}: its product and version"),
            (r.product.as_str(), r.firmware.as_str()),
            ("RH-20", "05.15"),
        )?;
        c.eq(
            &format!("{with}: its board, the pairing's first"),
            r.board.id,
            "rh20-0901",
        )?;
        c.eq(
            &format!("{with}: the members Phoenix's resolver names for 0510966 (Euro G)"),
            (r.mcu.as_str(), r.ucp.as_str(), r.ppm.as_str()),
            ("rh2040pra05.150", "rh2040_05.15.ucp_g", "rh2040_05.15g"),
        )?;
        c.eq(&format!("{with}: no SW-type record for RH-20"), r.sw_type, None)?;
        c.eq(
            &format!("{with}: decrypted from the package"),
            r.corpus_mcu.clone(),
            None,
        )?;
        c.eq(
            &format!("{with}: its variant named, the reference one's group"),
            r.variant.as_ref().and_then(|v| v.group.clone()),
            Some(String::from("Euro G")),
        )?;
        c.eq(
            &format!("{with}: its mark"),
            ngfxe_catalogue::support::trial(&r.build),
            Some(Mark::NotTested),
        )?;
        let bare = personal::without_product_file(&r).map_err(fail)?;
        c.eq(
            &format!("{with}: laid without one"),
            bare.build.as_str(),
            "rh20-v0515-bare",
        )?;
        c.eq(&format!("{with}: no product file"), bare.pm.clone(), None)?;
        c.ok(&format!("{with}: the rule's records made"), !bare.made.is_empty())?;
    }
    Ok(())
}

/// Its variants from the package's table: the reference entry has the build's die id, every other `rh20-v0515-<code>`;
/// every one an untested version.
fn offers_of(c: &mut Checks, installer: &[u8]) -> Result<(), Failed> {
    let offers = personal::offers(ID, &[(UNREGISTERED.to_owned(), installer.to_vec())]).map_err(fail)?;
    let reference: Vec<&personal::Offer> = offers.iter().filter(|o| o.reference).collect();
    c.eq("one reference entry", reference.len(), 1)?;
    c.eq(
        "its die the build's",
        reference.first().map(|o| o.die.as_str()),
        Some(ID),
    )?;
    c.ok(&format!("{} entries", offers.len()), offers.len() > 1)?;
    for o in &offers {
        c.eq(
            &format!("{}: not tested", o.die),
            ngfxe_catalogue::support::trial(&o.die),
            Some(Mark::NotTested),
        )?;
    }
    let other = offers
        .iter()
        .find(|o| !o.reference && o.complete && o.code.is_some())
        .ok_or_else(|| fail("a complete entry beside the reference"))?;
    let code = other.code.clone().unwrap_or_default();
    let r = unlisted::from_installer(UNREGISTERED, installer, ID, None, Some(&code)).map_err(fail)?;
    c.eq("another variant's die id", r.build.clone(), format!("{ID}-{code}"))?;
    c.eq("its die id the offer's", r.build.as_str(), other.die.as_str())?;
    c.ok(
        &format!("another variant's packs ({}, {})", r.ucp, r.ppm),
        r.ppm != "rh2040_05.15g",
    )?;
    Ok(())
}

/// Its row of the factory's table: an untested version, the product file optional, the DSP's own code alone.
fn row_of(c: &mut Checks, u: &Unlisted) -> Result<(), Failed> {
    let row = u.support(UNREGISTERED).ok_or_else(|| fail("its row"))?;
    let b = row.builds.first().ok_or_else(|| fail("its build"))?;
    c.eq("its row's build", b.build.as_str(), ID)?;
    c.eq("its row's mark", b.trial, Some(Mark::NotTested))?;
    c.eq(
        "its row's files: the installer needed, the product file optional",
        b.files.iter().map(|f| (f.role, f.optional)).collect::<Vec<_>>(),
        vec![(FileRole::Installer, false), (FileRole::ProductFile, true)],
    )?;
    c.eq(
        "its row's DSP: the phone's own code alone",
        b.dsp.clone(),
        vec![String::from("lle")],
    )?;
    Ok(())
}

/// Its flash files given loose: each the build's, the packs the reference variant's, and their one variant.
fn loose_of(c: &mut Checks, installer: &[u8]) -> Result<(), Failed> {
    let r = reference_recipe(installer, None)?;
    for (name, bytes) in loose(&r, installer)? {
        let i = personal::identify(&name, &bytes);
        c.eq(
            &format!("{name}: given loose, the build it serves"),
            i.builds.clone(),
            vec![ID.to_owned()],
        )?;
        if let Some(m) = i.members.first().filter(|m| m.kind != personal::MemberKind::MainImage) {
            c.eq(
                &format!("{name}: the reference variant's pack"),
                m.reference,
                Some(true),
            )?;
        } else {
            c.ok(
                &format!("{name}: untested ({})", i.what),
                i.what.contains("untested version"),
            )?;
        }
    }
    let set = loose(&r, installer)?;
    let offers = personal::offers(ID, &set).map_err(fail)?;
    c.eq(
        "the loose files' one variant, by its letter, the reference",
        offers.iter().map(|o| (o.slug.clone(), o.reference)).collect::<Vec<_>>(),
        vec![(Some(String::from("pack-g")), true)],
    )?;
    Ok(())
}

/// The early packages (firmware tier) are identified: the last an untested version, the first a version that is named
/// and not built.
pub(super) fn early_identified(c: &mut Checks) -> Result<(), Failed> {
    refused(c, early_package(EARLY_FIRST.0)?)?;
    early(c, EARLY_LAST.0, early_package(EARLY_LAST.0)?, EARLY_LAST.1)
}

/// The package `name` of the archive of the early ones.
fn early_package(name: &str) -> Result<Vec<u8>, Failed> {
    let packages = roots_host(PathBuf::from("unused"))?
        .firmware(EARLY)
        .map_err(|e| fail(format!("{e:?}")))?;
    let mut m = ngfxe_tests::loose::members(&packages, None, &[name]).map_err(fail)?;
    m.pop().map(|(_, b)| b).ok_or_else(|| fail(name))
}

/// The last early package's image made (long tier): laid and booted by the factory from its installer alone, with
/// ngfxe's own settings of the phone's registered build in its permanent memory, each record whole and live.
pub(super) fn early_built(c: &mut Checks) -> Result<(), Failed> {
    let (name, id) = EARLY_LAST;
    let installer = early_package(name)?;
    let r = unlisted::from_installer(name, &installer, id, None, None).map_err(fail)?;
    let tmp = TempDir::new("early").map_err(fail)?;
    let cache = roots_host(tmp.path().to_path_buf())?;
    let t = std::time::Instant::now();
    let got = personal::build(&r, installer, None, &cache).map_err(fail)?;
    let secs = t.elapsed().as_secs_f64();
    let stamp = ngfxe_emu_factory::read_stamp(&cache, id).ok_or_else(|| fail("no stamp"))?;
    c.eq(
        &format!("{id}: stamped unverified"),
        stamp.die.golden.as_str(),
        "unverified",
    )?;
    c.ok(
        &format!("{id}: stage C answered"),
        stamp.stage_c.as_ref().is_some_and(|s| s.answered),
    )?;
    let mut die = cache.read(&got.die).ok_or_else(|| fail("no die"))?;
    let area = stamp.lay.as_ref().and_then(|l| area_of(&l.pmm_area));
    let area = area.ok_or_else(|| fail("the permanent memory's area"))?;
    let settings = settings_of_registered(&r)?;
    for m in settings {
        let payload: Vec<u8> = m.bytes().collect();
        // written again where the store holds it already, a record stays where it is
        let again = ngfxe_fw_facade::pm::write_again_pmmcat(&mut die, area, (m.id, m.sub), &payload);
        c.ok(
            &format!("{id}: record {}/{} in its store ({again:?})", m.id, m.sub),
            matches!(again, Ok(ngfxe_fw_facade::pm::Again::Same { .. })),
        )?;
    }
    println!("factory: {id} (untested version) built from its installer in {secs:.1} s");
    Ok(())
}

/// ngfxe's own settings of the registered build of `r`'s phone; an error where it has none.
fn settings_of_registered(r: &BuildRecipe) -> Result<&'static [ngfxe_desc::MadeRecord], Failed> {
    let of = all().iter().find(|x| x.product == r.product);
    of.map(|x| x.settings)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| fail(format!("{}: no registered build with settings", r.product)))
}

/// The first and the last address of an area as a lay's stamp writes it (`0x01820000 + 2228224 (containers)`).
fn area_of(text: &str) -> Option<(u32, u32)> {
    let mut words = text.split(' ');
    let first = u32::from_str_radix(words.next()?.strip_prefix("0x")?, 16).ok()?;
    let bytes: u32 = words.nth(1)?.parse().ok()?;
    Some((first, first.checked_add(bytes)?.checked_sub(1)?))
}

/// The package of a version known not to start here ([`EARLY_FIRST`]) is named, with the words a person reads in place
/// of its build, and serves none; so is its main image given loose. Asked for by its id, it is refused with them.
fn refused(c: &mut Checks, installer: Vec<u8>) -> Result<(), Failed> {
    let (name, id, main) = EARLY_FIRST;
    let words = "Version 04.04 doesn't start in ngfxe yet. Use 06.20 or 06.04.";
    let none = |i: personal::Identified| (i.role, i.builds, i.what);
    c.eq(
        &format!("{name}: named, not built"),
        none(personal::identify(name, &installer)),
        (
            None,
            Vec::new(),
            format!("a data package installer (NHM-7 MCU 04.04). {words}"),
        ),
    )?;
    let loose = ngfxe_tests::loose::members(&installer, None, &[main]).map_err(fail)?;
    let (_, image) = loose.first().ok_or_else(|| fail(main))?;
    c.eq(
        &format!("{main}: named, not built"),
        none(personal::identify(main, image)),
        (
            None,
            Vec::new(),
            format!("the phone's software of the NHM-7 V 04.04 (its main image, a flash file). {words}"),
        ),
    )?;
    let files = vec![(name.to_owned(), installer)];
    c.eq(
        &format!("{id}: its variants"),
        personal::offers(id, &files).err(),
        Some(words.to_owned()),
    )?;
    let tmp = TempDir::new("refused").map_err(fail)?;
    let cache = roots_host(tmp.path().to_path_buf())?;
    let why = personal::build_given(id, files, &cache).err().map(|e| e.to_string());
    c.ok(
        &format!("{id}: refused ({why:?})"),
        why.is_some_and(|w| w.contains(words)),
    )
}

/// The early package `name` is the build `id`. Its recipe is of one form, without a content or a product file, under
/// the build's own id; each of its language packs is a whole variant; its row asks for the installer alone.
fn early(c: &mut Checks, name: &str, installer: Vec<u8>, id: &str) -> Result<(), Failed> {
    let i = personal::identify(name, &installer);
    c.eq(&format!("{name}: its role"), i.role, Some(FileRole::Installer))?;
    c.eq(
        &format!("{name}: the build it is"),
        i.builds.clone(),
        vec![id.to_owned()],
    )?;
    c.ok(
        &format!("{name}: untested ({})", i.what),
        i.what.contains("untested version"),
    )?;
    let r = unlisted::from_installer(name, &installer, id, None, None).map_err(fail)?;
    c.eq(
        &format!("{name}: its recipe, the build's id, no content, no product file"),
        (r.build.as_str(), r.ucp.as_str(), r.pm.clone()),
        (id, "", None),
    )?;
    c.eq(
        &format!("{name}: ngfxe's own settings, the registered build's"),
        r.settings,
        settings_of_registered(&r)?,
    )?;
    let offers = personal::offers(id, &[(name.to_owned(), installer)]).map_err(fail)?;
    c.ok(
        &format!("{name}: its {} variants, each whole", offers.len()),
        offers.len() > 1 && offers.iter().all(|o| o.complete),
    )?;
    let row = Unlisted::by_id(id)
        .and_then(|u| u.support(name))
        .ok_or_else(|| fail("its row"))?;
    let b = row.builds.first().ok_or_else(|| fail("its build"))?;
    c.eq(
        &format!("{name}: its row, the installer alone, no content"),
        (b.files.iter().map(|f| f.role).collect::<Vec<_>>(), b.no_content),
        (vec![FileRole::Installer], true),
    )?;
    c.eq(
        &format!("{name}: its image's id"),
        b.dies.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        vec![id],
    )?;
    Ok(())
}

/// A registered build's package is not one: its own recipe builds it.
fn not_of_registered(c: &mut Checks) -> Result<(), Failed> {
    let host = roots_host(PathBuf::from("unused"))?;
    let reg = first_reference();
    let inst = host.firmware(&reg.installer).map_err(|e| fail(format!("{e:?}")))?;
    c.ok(
        "a registered build's package holds none",
        unlisted::in_installer(&reg.installer, &inst).is_empty(),
    )?;
    let e = unlisted::from_installer(&reg.installer, &inst, ID, None, None).err();
    c.ok(&format!("and builds none ({e:?})"), e.is_some())?;
    Ok(())
}

/// The die built (long tier): laid and booted by the factory, stamped `unverified` with its variant, then served from
/// the cache; and laid without a product file.
pub(super) fn unregistered_built(c: &mut Checks) -> Result<(), Failed> {
    let (installer, pm) = unregistered_package()?;
    let installer = installer.as_slice();
    if let Some(pm) = pm {
        built_with_product_file(c, installer, pm)?;
    }
    built_without_one(c, installer)
}

/// With the product file, where the corpus holds it: its die stamped unverified, its variant named.
fn built_with_product_file(c: &mut Checks, installer: &[u8], pm: Vec<u8>) -> Result<(), Failed> {
    {
        let r = reference_recipe(installer, Some(&pm))?;
        let tmp = TempDir::new("unverified").map_err(fail)?;
        let cache = roots_host(tmp.path().to_path_buf())?;
        let t = std::time::Instant::now();
        let got = personal::build(&r, installer.to_vec(), Some(pm.clone()), &cache).map_err(fail)?;
        let secs = t.elapsed().as_secs_f64();
        c.eq("built, not served", (got.cached, got.reference), (false, false))?;
        let stamp = ngfxe_emu_factory::read_stamp(&cache, &r.build).ok_or_else(|| fail("no stamp"))?;
        c.eq("stamped unverified", stamp.die.golden.as_str(), "unverified")?;
        c.eq("the die's bytes", stamp.die.image.sha256.clone(), got.sha256.clone())?;
        c.eq(
            "the extraction answered",
            stamp.stage_a.as_ref().map(|a| a.result),
            Some(1),
        )?;
        c.ok("stage C answered", stamp.stage_c.as_ref().is_some_and(|s| s.answered))?;
        c.eq("laid at its board's base, 16 MiB", stamp.die.image.size, 0x0100_0000)?;
        c.eq(
            "its stamp names its variant",
            stamp.variant.as_ref().map(|v| v.name.clone()),
            Some(String::from("Euro G")),
        )?;
        // again: served from the cache
        let again = personal::build(&r, installer.to_vec(), Some(pm), &cache).map_err(fail)?;
        c.eq(
            "the same die again",
            (again.sha256, again.reference),
            (got.sha256, false),
        )?;
        println!("factory: rh20-v0515 (untested version) built from a person's package in {secs:.1} s");
    }
    Ok(())
}

/// Without a product file, from the installer alone and from its three flash files given loose: one die,
/// `<build>-bare`, an untested version.
fn built_without_one(c: &mut Checks, installer: &[u8]) -> Result<(), Failed> {
    let r = reference_recipe(installer, None)?;
    let mut dies = Vec::new();
    for (form, files) in [
        (
            "the installer alone",
            vec![(UNREGISTERED.to_owned(), installer.to_vec())],
        ),
        ("its three flash files given loose", loose(&r, installer)?),
    ] {
        let tmp = TempDir::new("unverified-bare").map_err(fail)?;
        let cache = roots_host(tmp.path().to_path_buf())?;
        let t = std::time::Instant::now();
        let got = personal::build_given(ID, files, &cache).map_err(fail)?;
        let secs = t.elapsed().as_secs_f64();
        c.eq(
            &format!("{form}: its die laid without a product file"),
            got.die.split('/').next(),
            Some("rh20-v0515-bare"),
        )?;
        let stamp = ngfxe_emu_factory::read_stamp(&cache, "rh20-v0515-bare").ok_or_else(|| fail("no stamp"))?;
        c.eq(
            &format!("{form}: no product file keyed"),
            stamp.key.recipe.pm.clone(),
            None,
        )?;
        c.ok(
            &format!("{form}: stage C answered"),
            stamp.stage_c.as_ref().is_some_and(|s| s.answered),
        )?;
        c.eq(
            &format!("{form}: its mark"),
            ngfxe_catalogue::support::trial(&stamp.build),
            Some(Mark::NotTested),
        )?;
        println!("factory: rh20-v0515-bare (untested version) built from {form} in {secs:.1} s");
        dies.push(got.sha256);
    }
    c.eq("one die from either form", dies.first(), dies.get(1))?;
    Ok(())
}
