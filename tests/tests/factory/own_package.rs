// SPDX-License-Identifier: MPL-2.0

//! A person's package (`ngfxe_emu_factory::personal`): the rules, the files identified, and the build from them.

use super::*;

impl Host for Cancelled<'_> {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        self.0.firmware(rel)
    }
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        self.0.corpus(rel)
    }
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        self.0.read(rel)
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.write(rel, bytes)
    }
    fn remove(&self, rel: &str) {
        self.0.remove(rel);
    }
    fn cancelled(&self) -> bool {
        true
    }
}

/// A person's files are the recipe's whatever the roots hold; a cancelled build stops before its next stage and writes
/// nothing; a recipe without a product file refuses one.
pub(super) fn personal_rules() -> Result<(), Failed> {
    let mut c = Checks::new("personal");
    let r = first_reference();
    let cache = MemHost::default();
    // a fake installer fails at the inputs, named
    let e = personal::build(
        r,
        b"not an installer".to_vec(),
        Some(
            b"[4]
"
            .to_vec(),
        ),
        &cache,
    )
    .err();
    c.ok(
        "a package that is not one fails at its inputs",
        matches!(&e, Some(FactoryError::Failed { stage: Stage::Inputs, why }) if why != ngfxe_emu_factory::CANCELLED),
    )?;
    let e = personal::build(
        r,
        b"x".to_vec(),
        Some(
            b"[4]
"
            .to_vec(),
        ),
        &Cancelled(&cache),
    )
    .err();
    c.eq(
        "a cancelled build",
        e,
        Some(FactoryError::failed(Stage::Inputs, ngfxe_emu_factory::CANCELLED)),
    )?;
    c.ok("nothing written", cache.cache.lock().unwrap().is_empty())?;
    // without a product file: the same failure at the inputs (no refusal for the missing file), the same stop when
    // cancelled
    let e = personal::build(r, b"not an installer".to_vec(), None, &cache).err();
    c.ok(
        &format!("no product file: a package that is not one fails at its inputs ({e:?})"),
        matches!(&e, Some(FactoryError::Failed { stage: Stage::Inputs, why })
            if why != ngfxe_emu_factory::CANCELLED && !why.contains("product file")),
    )?;
    let e = personal::build(r, b"x".to_vec(), None, &Cancelled(&cache)).err();
    c.eq(
        "no product file: a cancelled build",
        e,
        Some(FactoryError::failed(Stage::Inputs, ngfxe_emu_factory::CANCELLED)),
    )?;
    let bare = ngfxe_emu_factory::find(&format!("{}-bare", r.build)).ok_or_else(|| fail("no bare recipe"))?;
    let e = personal::build(&bare, b"x".to_vec(), Some(b"[4]\n".to_vec()), &cache).err();
    c.ok(
        &format!("a recipe without a product file given one refuses in words ({e:?})"),
        e.is_some_and(|e| e.to_string().contains("laid without a product file")),
    )?;
    // two product files among a person's files: one too many for a build laid from one; left out for a build laid from
    // its package alone, which then says what is missing
    for (build, says) in [
        (r.build.as_str(), "two product files given"),
        ("nhm7-v0620", "the phone's software"),
    ] {
        let files = [
            ("a.pm", "[1]\n0=0001\n"),
            ("b.pm", "[1]\n0=0002\n"),
            ("notes.txt", "hello"),
        ]
        .map(|(name, text)| (name.to_owned(), text.as_bytes().to_vec()));
        let e = personal::build_given(build, files.to_vec(), &cache).err();
        c.ok(
            &format!("{build}: two product files and no package ({e:?})"),
            e.is_some_and(|e| e.to_string().contains(says)),
        )?;
    }
    c.ok("nothing written", cache.cache.lock().unwrap().is_empty())?;
    c.finish()
}

/// The person's files of `r`, from the roots: the installer, and the product file where the recipe names one.
pub(super) fn package(r: &BuildRecipe) -> Result<(Vec<u8>, Option<Vec<u8>>), Failed> {
    let host = roots_host(PathBuf::from("unused"))?;
    let pm = match &r.pm {
        Some(_) => Some(host.corpus(pm_of(r)).map_err(|e| fail(format!("{e:?}")))?),
        None => None,
    };
    Ok((host.firmware(&r.installer).map_err(|e| fail(format!("{e:?}")))?, pm))
}

/// `r`'s installer and `.pm` (firmware tier) identified by their bytes, whatever their names.
pub(super) fn identified(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let (installer, pm) = package(r)?;
    let b = r.build.as_str();
    let i = personal::identify(&r.installer, &installer);
    c.eq(&format!("{b}: the installer's role"), i.role, Some(FileRole::Installer))?;
    c.ok(
        &format!("{b}: the installer serves its build ({:?})", i.builds),
        i.builds.iter().any(|x| x == b),
    )?;
    // a recipe whose pins name no product file has the installer alone
    let Some(pm) = pm else {
        return Ok(());
    };
    let p = personal::identify(pm_of(r), &pm);
    c.eq(&format!("{b}: the .pm's role"), p.role, Some(FileRole::ProductFile))?;
    c.ok(
        &format!("{b}: the .pm serves its build"),
        p.builds.iter().any(|x| x == b),
    )?;
    c.eq(
        &format!("{b}: a .pm under an installer's name is the product file, no installer"),
        personal::identify("renamed.exe", &pm).role,
        Some(FileRole::ProductFile),
    )?;
    Ok(())
}

/// The die built from a person's installer and `.pm` alone (long tier, one build per product) is the reference die,
/// its MCU decrypted from the installer and its stages reported to the host; a second build is served from the cache.
pub(super) fn built_from_package(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    let (installer, pm) = package(r)?;
    let reference = r.pm.as_ref().map(|_| pm.clone().unwrap_or_default());
    let tmp = TempDir::new("personal").map_err(fail)?;
    let cache = roots_host(tmp.path().to_path_buf())?;
    let b = r.build.as_str();
    let t = std::time::Instant::now();
    let got = personal::build(r, installer.clone(), reference.clone(), &cache).map_err(fail)?;
    let secs = t.elapsed().as_secs_f64();
    c.eq(&format!("{b}: built, not served"), got.cached, false)?;
    c.eq(
        &format!("{b}: the reference die"),
        (got.sha256.as_str(), got.reference),
        (r.die().unwrap_or_default(), true),
    )?;
    let stamp = ngfxe_emu_factory::read_stamp(&cache, b).ok_or_else(|| fail("no stamp"))?;
    c.ok(
        &format!("{b}: its MCU decrypted from the installer ({})", stamp.mcu.how),
        stamp.mcu.how.starts_with("decrypted"),
    )?;
    c.eq(
        &format!("{b}: the stages told"),
        cache.told.lock().unwrap().clone(),
        progress_of(r),
    )?;
    let again = personal::build(r, installer, reference, &cache).map_err(fail)?;
    c.eq(
        &format!("{b}: served once there"),
        (again.cached, again.reference),
        (true, true),
    )?;
    println!("factory: {b} built from a person's package in {secs:.1} s");
    Ok(())
}
