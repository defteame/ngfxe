// SPDX-License-Identifier: MPL-2.0

//! A build without a product file (long tier): the die from the installer alone, and its stamp.

use super::*;

use ngfxe_emu_factory::procedure::dct4_s30;

/// The PM record of the product profile the factory makes for the 5140: category 1, whose pages come first in the
/// permanent memory's area; record 1 (the receiver's tuning) is category 0 [C:run].
const PRODUCT_PROFILE: u16 = 4;

impl CacheOnly {
    fn path(&self, rel: &str) -> PathBuf {
        ngfxe_host::files::under(&self.0, rel)
    }
}

impl Host for CacheOnly {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: no firmwares root")))
    }
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: no corpus root")))
    }
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, bytes).map_err(|e| e.to_string())
    }
    fn remove(&self, rel: &str) {
        let _ = std::fs::remove_file(self.path(rel));
    }
}

/// The content files a reference build's content pack installs, as the reference dies' stamps count them
/// (`stage_a.files`) [C:run]; `None` outside the reference set, where the die's pinned digest covers the files.
fn content_files(build: &str) -> Option<usize> {
    if !reference_ids().contains(&build) {
        return None;
    }
    Some(if build.starts_with("rh20") { 73 } else { 63 })
}

/// `personal::build` from `r`'s installer alone, with no data root, makes `<build>-bare` byte for byte as pinned, with
/// [`bare_stamp`]'s checks; the reference die's place stays empty and a second request is served from the cache. The
/// evidence for each product's `PackageRule::pm_sources`.
pub(super) fn built_bare(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let installer = roots_host(PathBuf::from("unused"))?
        .firmware(&r.installer)
        .map_err(|e| fail(format!("{e:?}")))?;
    let bare = ngfxe_emu_factory::find(&format!("{b}-bare"))
        .ok_or_else(|| fail(format!("{b}: no recipe without a product file")))?;
    let id = bare.build.as_str();
    let pinned = bare
        .die()
        .ok_or_else(|| fail(format!("{id}: no digest of record")))?
        .to_owned();
    let tmp = TempDir::new("bare").map_err(fail)?;
    let cache = CacheOnly(tmp.path().to_path_buf());
    let t = std::time::Instant::now();
    // no product file: the factory derives the recipe without one
    let got = personal::build(r, installer.clone(), None, &cache).map_err(fail)?;
    let secs = t.elapsed().as_secs_f64();
    c.eq(&format!("{id}: built, not served"), got.cached, false)?;
    c.eq(
        &format!("{id}: kept under its own die id"),
        got.die.clone(),
        ngfxe_emu_factory::die_path(id),
    )?;
    c.eq(
        &format!("{id}: the pinned die, byte for byte"),
        (got.sha256.as_str(), got.reference),
        (pinned.as_str(), true),
    )?;
    let die = cache.read(&got.die).ok_or_else(|| fail("no die in the cache"))?;
    c.eq(
        &format!("{id}: the cached die's bytes"),
        sha256_hex(&die).to_string(),
        pinned.clone(),
    )?;
    // a build whose pins name no product file has one die, under its own id
    if id != b {
        c.eq(
            &format!("{id}: the reference die's place is empty"),
            cache.read(&ngfxe_emu_factory::die_path(b)).map(|d| d.len()),
            None,
        )?;
    }
    profile_and_stamp(&bare, b, &cache, c)?;
    // again: served from the cache, nothing built
    let again = personal::build(r, installer, None, &cache).map_err(fail)?;
    c.eq(
        &format!("{id}: served once there"),
        (again.cached, again.reference, again.sha256),
        (true, true, pinned),
    )?;
    println!("factory: {id} built from the installer alone in {secs:.1} s");
    Ok(())
}

/// The translator's profile beside `bare`'s die where the factory booted the DSP's own code, and its stamp's checks
/// ([`bare_stamp`]); apart from [`built_bare`], whose stack it would outgrow.
#[inline(never)]
fn profile_and_stamp(bare: &BuildRecipe, b: &str, cache: &CacheOnly, c: &mut Checks) -> Result<(), Failed> {
    let id = bare.build.as_str();
    // the DSP's own code leaves the translator's profile beside the die (the warm start of phones made from it)
    let lle = matches!(bare.dsp, ngfxe_emu_proto::options::DspChoice::Lle);
    let profile = cache.read(&ngfxe_emu_factory::profile_path(id));
    c.eq(
        &format!("{id}: the translator's profile beside the die where the factory booted the DSP's own code"),
        (
            profile.is_some(),
            profile
                .as_deref()
                .and_then(ngfxe_app_shell::dsp::profile_entries)
                .is_some_and(|n| n > 0),
        ),
        (lle, lle),
    )?;
    stamp_of(cache, bare, b, c)
}

/// [`bare_stamp`] on the stamp beside the die, read in a frame of its own (a stamp is large).
#[inline(never)]
fn stamp_of(cache: &CacheOnly, bare: &BuildRecipe, b: &str, c: &mut Checks) -> Result<(), Failed> {
    let stamp = ngfxe_emu_factory::read_stamp(cache, bare.build.as_str()).ok_or_else(|| fail("no stamp"))?;
    bare_stamp(&stamp, bare, b, c)
}

/// The stamp of a die laid without a product file: its id and verdict, a key naming no product file, the store laid,
/// and every die's stage checks (extraction result 1, the content files, stage C's three answers, the switch-off).
#[inline(never)]
fn bare_stamp(stamp: &Stamp, bare: &BuildRecipe, b: &str, c: &mut Checks) -> Result<(), Failed> {
    let id = bare.build.as_str();
    c.eq(
        &format!("{id}: stamped under its die id, equal to its digest of record"),
        (stamp.build.as_str(), stamp.die.golden.as_str()),
        (id, "equal"),
    )?;
    c.eq(
        &format!("{id}: the key names no product file"),
        (
            stamp.key.recipe.pm.clone(),
            stamp.key.inputs.keys().cloned().collect::<Vec<_>>(),
        ),
        (None, vec!["installer".to_owned()]),
    )?;
    c.ok(
        &format!("{id}: its MCU decrypted from the installer ({})", stamp.mcu.how),
        stamp.mcu.how.starts_with("decrypted"),
    )?;
    // the store starts at its first category's first page: the rule's record (category 1), the factory's records
    // (RH-20's receiver tuning, record 1, category 0; the 5140's product profile, category 1), or no store; its pages
    // lie under the NOR's top: the static lay's 16 MiB NOR's, or the board's own under the areas procedure (the 3100's
    // 8 MiB)
    let category_1 = bare.sw_type.is_some() || bare.made.iter().any(|m| m.id == PRODUCT_PROFILE);
    let top = if bare.procedure == ngfxe_emu_factory::procedure::dct4_areas::PROCEDURE {
        let dies = ngfxe_catalogue::media::flash_dies(bare.board).map_err(fail)?;
        let [d] = dies.as_slice() else {
            return Err(fail(format!(
                "{id}: its board fits {} flash dies; the lay takes one",
                dies.len()
            )));
        };
        d.base + d.bytes
    } else {
        0x0200_0000
    };
    let page = |below: u32| Some(format!("0x{:08X}", top - below));
    c.eq(
        &format!("{id}: the store laid"),
        (stamp.laid.pmm.is_some(), stamp.laid.pmm_base.clone()),
        match (category_1, bare.sw_type.is_some() || !bare.made.is_empty()) {
            (true, _) => (true, page(0x1_0000)),
            (false, true) => (true, page(0x4000)),
            (false, false) => (false, None),
        },
    )?;
    c.eq(
        &format!("{id}: the key names the records the factory makes, where it makes any"),
        stamp.key.recipe.made.is_some(),
        !bare.made.is_empty(),
    )?;
    // the S40 lay's extraction (stage A; also `dct4-areas`), or a single laying (`dct4-image`, `dct4-ppm`: a `lay`
    // record, no stage A)
    if !laid_at_once(bare) {
        let a = stamp
            .stage_a
            .as_ref()
            .ok_or_else(|| fail(format!("{id}: no stage A in its stamp")))?;
        c.eq(&format!("{id}: the extraction's result"), a.result, 1)?;
        match content_files(b) {
            Some(n) => c.eq(&format!("{id}: the content files byte-identical"), a.files, n)?,
            None => c.ok(
                &format!("{id}: content files byte-identical ({})", a.files),
                a.files > 0,
            )?,
        }
    } else {
        c.eq(
            &format!("{id}: laid by its procedure at once, no stage A"),
            (stamp.lay.is_some(), stamp.stage_a.is_some()),
            (true, false),
        )?;
    }
    c.eq(
        &format!("{id}: stage C answered -- the mode, the factory set, the power-off"),
        stamp.stage_c.as_ref().map(|s| (s.answered, s.answers.len())),
        Some((true, 3)),
    )?;
    let off_at = stamp.stage_c.as_ref().map_or(0, |s| s.off_at);
    // the Series 30 procedure asks for it earlier
    let asked_at = if bare.procedure == dct4_s30::PROCEDURE {
        dct4_s30::POWER_OFF_AT
    } else {
        dct4::POWER_OFF_AT
    };
    c.ok(
        &format!("{id}: the phone switched itself off (step {off_at}) after the request (step {asked_at})"),
        off_at >= asked_at,
    )?;
    let flash = ngfxe_catalogue::media::flash_dies(bare.board).map_err(fail)?;
    c.eq(
        &format!("{id}: laid at its board's base, its flash die's size"),
        Some(stamp.die.image.size),
        flash.first().map(|f| u64::from(f.bytes)),
    )
}
