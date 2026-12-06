// SPDX-License-Identifier: MPL-2.0

//! The inputs and the whole build, on every registered build.

use super::*;

/// Where each reference package's `BeforeExtractDelay` is read (the reference factory's stamps'
/// `before_extract_from`) [C]; `None` for a build the reference factory never built.
pub(super) fn delay_from(build: &str) -> Option<&'static str> {
    match build {
        "rh20-0408" => Some("default"),
        "rh20-0634" => Some("rh_20.ini"),
        "rm37-0310" | "rm37-0410" | "rm37-0420" | "rm37-0440" => Some("rm_37.ini"),
        _ => None,
    }
}

pub(super) fn roots_host(cache: PathBuf) -> Result<RootsHost, Failed> {
    let open = |r: Root| {
        Corpus::open(r)
            .map_err(fail)?
            .ok_or_else(|| fail(format!("{r} vanished")))
    };
    Ok(RootsHost {
        firmwares: open(Root::Firmwares)?,
        corpus: open(Root::Corpus)?,
        cache,
        told: std::sync::Mutex::default(),
    })
}

/// The stages `r`'s procedure reports, in order: stage A begun and answered (S40 and areas lays) or a single laying
/// (image lay), stage C begun and answered (not on the TIKU bring-up lay), the die.
pub(super) fn progress_of(r: &BuildRecipe) -> Vec<Progress> {
    use ngfxe_emu_factory::Progress::{Checked, DieChecked, Extracting, FactorySet, Inputs, Laid};
    use ngfxe_emu_factory::procedure::{dct4_image, dct4_tiku};
    match r.procedure {
        p if p == dct4_image::PROCEDURE => vec![Inputs, Laid, FactorySet, FactorySet, DieChecked],
        p if p == dct4_tiku::PROCEDURE => vec![Inputs, Laid, DieChecked],
        _ => vec![Inputs, Extracting, Checked, FactorySet, FactorySet, DieChecked],
    }
}

/// The inputs (firmware tier): the MCU image, the UCP and PPM windows and the flat PMM from the installer and the
/// corpus equal the laid dies' inputs (`LAID_DIES`); stage A's starting die equals the `mcu+ucp+pmm` laying;
/// `BeforeExtractDelay` is read where the reference factory read it. Other builds: [`inputs_pinned`].
pub(super) fn inputs(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let host = roots_host(PathBuf::from("unused"))?;
    let files = Files::read(r, &host).map_err(fail)?;
    let inp = gather(r, &files).map_err(fail)?;
    let rows = golden::layings(LAID_DIES);
    let b = r.build.as_str();
    let row = |v: &str| golden::laying(&rows, b, v).ok_or_else(|| fail(format!("{b}: no laid-dies row {v}")));
    c.eq(
        &format!("{b}: the laid dies' rows, as the reference set's"),
        rows.iter().any(|x| x.build == b),
        reference_ids().contains(&b),
    )?;
    if !reference_ids().contains(&b) {
        return inputs_pinned(r, &inp, c);
    }
    let a = row("mcu+ucp+pmm")?;
    let p = row("mcu+ppm")?;
    c.eq(
        &format!("{b}: the MCU image"),
        Some(sha16(&inp.mcu).as_str()),
        a.input("mcu"),
    )?;
    c.eq(
        &format!("{b}: the UCP window"),
        Some(sha16(&inp.ucp).as_str()),
        a.input("ucp"),
    )?;
    let pmm = inp
        .pmm
        .as_ref()
        .ok_or_else(|| fail(format!("{b}: no store from its product file")))?;
    c.eq(
        &format!("{b}: the flat PMM"),
        Some(sha16(&pmm.flat).as_str()),
        a.input("pmm"),
    )?;
    c.eq(
        &format!("{b}: the PPM window"),
        Some(sha16(&inp.ppm).as_str()),
        p.input("ppm"),
    )?;
    c.eq(&format!("{b}: the PMM's base"), pmm.base, 0x01A0_0000)?;
    c.eq(
        &format!("{b}: the delay"),
        (inp.before_extract_ms, Some(inp.before_extract_from.as_str())),
        (5000, delay_from(b)),
    )?;
    c.eq(
        &format!("{b}: the MCU from the corpus when the recipe names it"),
        matches!(inp.mcu_how, ngfxe_emu_factory::inputs::McuHow::Corpus),
        r.corpus_mcu.is_some(),
    )?;
    // laid on the board's single flash die, at its bus base
    let flash = ngfxe_catalogue::media::flash_dies(r.board).map_err(fail)?;
    c.eq(&format!("{b}: one flash die"), flash.len(), 1)?;
    let laid = ngfxe_fw_facade::die::lay(
        "factory",
        ngfxe_fw_facade::die::Nor {
            base: flash[0].base,
            size: flash[0].bytes,
        },
        &ngfxe_fw_facade::die::Spec::firmware(names::MCU, &inp.mcu)
            .with_ppm(names::UCP, &inp.ucp)
            .with_pmm(names::PMM, &pmm.flat),
    )
    .map_err(fail)?;
    c.eq(
        &format!("{b}: the die stage A starts from"),
        &sha256_hex(&laid.die).to_string(),
        &a.laid,
    )?;
    Ok(())
}

/// The inputs of a build outside the reference set: the MCU image has the digest its pins name, the product file makes
/// a store, and the board has one flash die.
fn inputs_pinned(r: &BuildRecipe, inp: &Inputs, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(b)
        .ok_or_else(|| fail(format!("{b}: not registered")))?;
    let mcu = build
        .pins
        .and_then(|p| p.mcu)
        .ok_or_else(|| fail(format!("{b}: no MCU image digest in its pins")))?;
    c.eq(
        &format!("{b}: the MCU image, its pinned digest"),
        (inp.mcu.len() as u64, sha256_hex(&inp.mcu).to_string()),
        (mcu.size, mcu.sha256.to_owned()),
    )?;
    c.ok(&format!("{b}: a store from its product file"), inp.pmm.is_some())?;
    c.eq(
        &format!("{b}: the MCU from the corpus when the recipe names it"),
        matches!(inp.mcu_how, ngfxe_emu_factory::inputs::McuHow::Corpus),
        r.corpus_mcu.is_some(),
    )?;
    let flash = ngfxe_catalogue::media::flash_dies(r.board).map_err(fail)?;
    c.eq(&format!("{b}: one flash die"), flash.len(), 1)?;
    Ok(())
}

/// The whole build (long tier): `ensure` into an empty cache makes `_dies`'s die, reporting the stages in order; for
/// the reference set, stage A's die and FINAL's equal the laid dies' `stagea` input and `stagea+ppm` laying. A second
/// `ensure` serves the cached die and reports none.
pub(super) fn whole_build(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let tmp = TempDir::new("factory").map_err(fail)?;
    let host = roots_host(tmp.path().to_path_buf())?;
    let b = r.build.as_str();
    let opts = Options {
        rebuild: true,
        keep_work: false,
    };
    let t = std::time::Instant::now();
    let ready = ngfxe_emu_factory::ensure(r, &host, &opts).map_err(fail)?;
    let secs = t.elapsed().as_secs_f64();
    let s = &ready.stamp;
    let rows = golden::layings(LAID_DIES);
    let row = |v: &str| golden::laying(&rows, b, v);
    c.eq(&format!("{b}: built"), ready.status, Status::Built)?;
    c.eq(
        &format!("{b}: the die"),
        s.die.image.sha256.as_str(),
        r.die().unwrap_or_default(),
    )?;
    let die = host
        .read(&ngfxe_emu_factory::die_path(b))
        .ok_or_else(|| fail("no die in the cache"))?;
    c.eq(
        &format!("{b}: the cached die's bytes"),
        sha256_hex(&die).to_string(),
        r.die().unwrap_or_default().to_owned(),
    )?;
    // the golden has rows for the reference set alone
    let fin = row("stagea+ppm");
    c.eq(
        &format!("{b}: the laid dies' rows, as the reference set's"),
        fin.is_some(),
        reference_ids().contains(&b),
    )?;
    if let Some(fin) = fin {
        c.eq(
            &format!("{b}: the die stage A starts from (mcu+ucp+pmm)"),
            s.stage_a.as_ref().map(|a| a.laid_sha256.as_str()),
            row("mcu+ucp+pmm").map(|x| x.laid.as_str()),
        )?;
        c.eq(
            &format!("{b}: stage A's die (stagea)"),
            s.stage_a.as_ref().and_then(|a| a.sha256.get(..16)),
            fin.input("stagea"),
        )?;
        c.eq(
            &format!("{b}: FINAL's die (stagea+ppm)"),
            s.final_lay.as_ref().map(|f| f.sha256.as_str()),
            Some(fin.laid.as_str()),
        )?;
    }
    // the S40 lay's extraction answered (also `dct4-areas`); the image lay has a `lay` record instead
    if r.procedure != ngfxe_emu_factory::procedure::dct4_image::PROCEDURE {
        c.eq(
            &format!("{b}: the extraction's result"),
            s.stage_a.as_ref().map(|a| a.result),
            Some(1),
        )?;
    } else {
        c.eq(
            &format!("{b}: laid by its procedure at once, no stage A"),
            (s.lay.is_some(), s.stage_a.is_some()),
            (true, false),
        )?;
    }
    c.ok(
        &format!("{b}: stage C answered"),
        s.stage_c.as_ref().is_some_and(|s| s.answered),
    )?;
    // the stages reported, in the procedure's order
    let told = || host.told.lock().unwrap().clone();
    c.eq(&format!("{b}: the stages told"), told(), progress_of(r))?;
    // idempotent: the same key serves the cached die, nothing runs
    let again = ngfxe_emu_factory::ensure(
        r,
        &host,
        &Options {
            rebuild: false,
            keep_work: false,
        },
    )
    .map_err(fail)?;
    c.eq(&format!("{b}: served again"), again.status, Status::Cached)?;
    c.eq(&format!("{b}: the same stamp"), again.stamp.die.clone(), s.die.clone())?;
    c.eq(&format!("{b}: no stage told when served"), told(), progress_of(r))?;
    println!("factory whole build: {b} {} in {secs:.1} s", s.die.image.sha256);
    Ok(())
}
