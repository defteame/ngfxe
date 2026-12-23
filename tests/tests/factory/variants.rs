// SPDX-License-Identifier: MPL-2.0

//! Variants: every registered package's table and the list a host's picker shows (`personal::offers`), firmware tier
//! with no stage run; and the acceptance case, the 6220's 06.34 with pack E (long tier).

use super::*;

use ngfxe_catalogue::ids::{read_die_id, variant_die_id};
use ngfxe_desc::PmSource;
use ngfxe_emu_factory::variant::{self, Variant};

/// The build whose variant the acceptance case builds, and the variant: Euro E's lowest product code, its pack letter.
const ACCEPTANCE: (&str, &str, &str) = ("rh20-0634", "0510960", "E");

/// The builds whose package holds no product-type file, so no table of variants: the 3220's 06.22 and both of the
/// 3100's and of the 6020's (their `no-type-file` rows in `tests/golden/package-variants.tsv`, \[C:run\]).
const NO_TYPE_FILE: &[&str] = &["rh37-v0622", "rh19-v0631", "rh19-v0310", "rm30-v0522", "rm30-v0352"];

/// Every registered package's table: the reference entry holds the product's reference code, and its recipe, with and
/// without the product file, is the build's own, field for field. Another complete entry's recipe is
/// `<build>-<lowest code>` and differs in its packs alone. A package with no product-type file ([`NO_TYPE_FILE`]) has
/// no table.
pub(super) fn variants_of_packages(c: &mut Checks) -> Result<(), Failed> {
    let lib = ngfxe_cli::library::this_computer();
    for r in all() {
        let b = r.build.as_str();
        let (installer, _) = package(r)?;
        let name = r.installer.rsplit('/').next().unwrap_or(&r.installer);
        let (p, build) = ngfxe_catalogue::CATALOGUE
            .build(b)
            .ok_or_else(|| fail(format!("{b}: not registered")))?;
        let offered = personal::variants(name, &installer);
        let Some(o) = offered.into_iter().find(|o| o.build == b) else {
            c.ok(
                &format!("{b}: no table of variants (its package has no product-type file)"),
                NO_TYPE_FILE.contains(&b),
            )?;
            continue;
        };
        let i = o
            .reference
            .ok_or_else(|| fail(format!("{b}: no reference entry among {}", o.entries.len())))?;
        let e = &o.entries[i];
        if let Some(code) = p.reference_variant.and_then(|v| v.code.value()) {
            c.ok(
                &format!("{b}: the reference entry holds {code}"),
                e.codes().any(|x| x == code),
            )?;
        }
        let own = Variant::of_entry(e).ok_or_else(|| fail(format!("{b}: the reference entry lacks a pack")))?;
        c.eq(
            &format!("{b}: the reference entry's recipe is the build's own"),
            ngfxe_emu_factory::for_variant(p, build, &own, PmSource::ProductFile, lib).as_ref(),
            Some(r),
        )?;
        if let Some(bare) = ngfxe_emu_factory::recipe(&format!("{b}-bare"), lib) {
            c.eq(
                &format!("{b}: without a product file too"),
                ngfxe_emu_factory::for_variant(p, build, &own, PmSource::Bare, lib).map(|x| x.build),
                Some(bare.build.clone()),
            )?;
        }
        // another complete entry, by its lowest code
        let Some(other) = o
            .entries
            .iter()
            .enumerate()
            .find(|(j, x)| *j != i && x.complete && x.code.is_some())
            .map(|(_, x)| x)
        else {
            continue;
        };
        let code = other.code.clone().unwrap_or_default();
        let v = Variant::of_entry(other).ok_or_else(|| fail(format!("{b}: {code} lacks a pack")))?;
        let vr = ngfxe_emu_factory::for_variant(p, build, &v, PmSource::ProductFile, lib)
            .ok_or_else(|| fail(format!("{b}: no recipe of {code}")))?;
        c.eq(
            &format!("{b}: {code}'s die id"),
            vr.build.as_str(),
            variant_die_id(b, Some(&code), read_die_id(b).source).as_str(),
        )?;
        c.eq(
            &format!("{b}: {code}'s recipe differs in its packs alone"),
            (
                vr.ucp.as_str(),
                vr.ppm.as_str(),
                vr.nai.as_deref(),
                vr.die(),
                vr.mcu.as_str(),
                vr.installer.as_str(),
                vr.pm.as_deref(),
            ),
            (
                other.content.as_deref().unwrap_or_default(),
                other.ppm.as_deref().unwrap_or_default(),
                other.nai.as_deref(),
                None,
                r.mcu.as_str(),
                r.installer.as_str(),
                r.pm.as_deref(),
            ),
        )?;
        c.eq(
            &format!("{b}: {code} named by its id alone, no recipe"),
            ngfxe_emu_factory::recipe(&vr.build, lib).is_none(),
            true,
        )?;
        c.eq(
            &format!("{b}: {code} picked by its code"),
            variant::pick(&o.entries, &code)
                .ok()
                .and_then(|j| o.entries.get(j))
                .map(|x| &x.code),
            Some(&other.code),
        )?;
    }
    Ok(())
}

/// The list a host's picker shows for every registered package. From the installer: the table's entries, the reference
/// variant's die the build's own, every other `<build>-<slug>` (none for RH-37's). From the loose flash files:
/// one complete entry, the reference variant's, named by its pack's letter.
pub(super) fn offers_of_packages(c: &mut Checks) -> Result<(), Failed> {
    for r in all() {
        let b = r.build.as_str();
        let (installer, _) = package(r)?;
        let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
        let tabled = personal::variants(&name, &installer).iter().any(|o| o.build == b);
        let offered = personal::offers(b, &[(name, installer.clone())]);
        let from_installer = match &offered {
            Ok(o) => format!("{} entries", o.len()),
            Err(why) => format!("none ({why})"),
        };
        match offered {
            Ok(o) if tabled => {
                let reference: Vec<&personal::Offer> = o.iter().filter(|x| x.reference).collect();
                c.eq(
                    &format!(
                        "{b}: its installer's {} entries, one the reference variant, its die the build's",
                        o.len()
                    ),
                    reference.iter().map(|x| x.die.as_str()).collect::<Vec<_>>(),
                    vec![b],
                )?;
                c.ok(
                    &format!("{b}: every other entry's die `<build>-<slug>`"),
                    o.iter().filter(|x| !x.reference).all(|x| {
                        x.slug
                            .as_deref()
                            .is_some_and(|s| x.die == variant_die_id(b, Some(s), PmSource::ProductFile))
                    }),
                )?;
            }
            Ok(o) => c.eq(&format!("{b}: no table, no entry from its installer"), o.len(), 0)?,
            Err(why) => c.ok(&format!("{b}: no table, no entry from its installer ({why})"), !tabled)?,
        }
        let loose = ngfxe_tests::loose::flash_files(r, &installer).map_err(fail)?;
        let o = personal::offers(b, &loose).map_err(fail)?;
        let letter = o.first().and_then(|x| x.letter.clone()).unwrap_or_default();
        c.eq(
            &format!("{b}: its loose files, one entry: the reference variant's, pack {letter}"),
            o.iter()
                .map(|x| (x.reference, x.die.as_str(), x.complete, x.slug.clone()))
                .collect::<Vec<_>>(),
            vec![(true, b, true, Some(format!("pack-{}", letter.to_ascii_lowercase())))],
        )?;
        println!(
            "factory: {b}'s variants offered: from its installer {from_installer}; from its loose files pack {letter}"
        );
    }
    Ok(())
}

/// The acceptance case (long tier): 06.34's variant E built from its installer (`rh20-0634-0510960-bare`, by Euro E's
/// lowest code) and from its three loose flash files alone (`rh20-0634-pack-e-bare`, by the pack's letter): two die
/// ids, one die byte for byte, both stamps naming the same pack files by digest, neither a recorded die.
pub(super) fn acceptance_case(c: &mut Checks) -> Result<(), Failed> {
    let (b, code, letter) = ACCEPTANCE;
    let r = all()
        .iter()
        .find(|r| r.build == b)
        .ok_or_else(|| fail(format!("{b}: no recipe")))?;
    let (installer, _) = package(r)?;
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
    // pack E's two files beside the build's main image, as the package's table names them for the code
    let table = personal::variants(&name, &installer)
        .into_iter()
        .find(|o| o.build == b)
        .ok_or_else(|| fail(format!("{b}: no table of variants")))?;
    let e = variant::pick(&table.entries, code)
        .ok()
        .and_then(|i| table.entries.get(i))
        .ok_or_else(|| fail(format!("{b}: no entry {code}")))?;
    let (ppm, ucp) = (e.ppm.clone().unwrap_or_default(), e.content.clone().unwrap_or_default());
    c.eq(
        &format!("{code}: its language pack's letter"),
        e.letter.as_deref(),
        Some(letter),
    )?;
    let loose = ngfxe_tests::loose::members(&installer, r.dpc.as_deref(), &[&r.mcu, &ucp, &ppm]).map_err(fail)?;
    c.eq("the three loose files", loose.len(), 3)?;
    let mut built = Vec::new();
    for (wanted, files) in [
        (format!("{b}-{code}"), vec![(name.clone(), installer.clone())]),
        (format!("{b}-pack-{}", letter.to_ascii_lowercase()), loose),
    ] {
        built.push(built_variant(c, b, letter, &wanted, files)?);
    }
    let [(a, da, va), (bb, db, vb)] = &built[..] else {
        return Err(fail("two builds"));
    };
    c.ok(&format!("two die ids: {a}, {bb}"), a != bb)?;
    c.eq(
        "by its code from the installer, by its letter from loose files",
        (va.code.as_deref(), vb.code.as_deref()),
        (Some(code), None),
    )?;
    c.eq("the installer's group", va.group.as_deref(), Some("Euro E"))?;
    c.eq("one die, byte for byte", da, db)?;
    c.eq(
        "the two stamps name the same pack files",
        (&va.ppm, &va.content, &va.languages),
        (&vb.ppm, &vb.content, &vb.languages),
    )?;
    Ok(())
}

/// One acceptance-case build of `wanted` (a variant's die id of `b`) from `files` without a product file, into a fresh
/// cache; returns its die id, its SHA-256 and its stamp's variant (pack E's nine languages).
fn built_variant(
    c: &mut Checks,
    b: &str,
    letter: &str,
    wanted: &str,
    files: Vec<(String, Vec<u8>)>,
) -> Result<(String, String, Box<variant::VariantStamp>), Failed> {
    let dir = TempDir::new("variant").map_err(fail)?;
    let cache = CacheOnly(dir.path().to_path_buf());
    let t = std::time::Instant::now();
    let got = personal::build_given(wanted, files, &cache).map_err(fail)?;
    let id = format!("{wanted}-bare");
    c.eq(
        &format!("{wanted}: built, its die {id}, not the reference's"),
        (got.die.as_str(), got.cached, got.reference),
        (ngfxe_emu_factory::die_path(&id).as_str(), false, false),
    )?;
    let stamp = Box::new(ngfxe_emu_factory::read_stamp(&cache, &id).ok_or_else(|| fail("no stamp"))?);
    c.eq(
        &format!("{id}: stamped as no die of record"),
        stamp.die.golden.as_str(),
        "unverified",
    )?;
    c.eq(
        &format!("{id}: the extraction answered, stage C's answers, the switch-off"),
        (
            stamp.stage_a.as_ref().map(|a| a.result),
            stamp.stage_c.as_ref().is_some_and(|s| s.answered),
        ),
        (Some(1), true),
    )?;
    let v = stamp
        .variant
        .clone()
        .ok_or_else(|| fail(format!("{id}: no variant in its stamp")))?;
    c.eq(
        &format!("{id}: its variant's letter"),
        v.letter.as_deref(),
        Some(letter),
    )?;
    c.ok(
        &format!(
            "{id}: its variant's languages, Ukrainian among them ({:?})",
            v.languages
        ),
        v.languages.len() == 9 && v.languages.iter().any(|l| l == "UK00"),
    )?;
    c.ok(
        &format!("{id}: the reference variant's die not made here"),
        !cache.0.join(format!("{b}-bare")).exists(),
    )?;
    println!(
        "factory: {id} built in {:.1} s ({})",
        t.elapsed().as_secs_f64(),
        got.sha256
    );
    Ok((id, got.sha256, v))
}
