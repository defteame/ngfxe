// SPDX-License-Identifier: MPL-2.0

//! The forms a package comes in (long tier): archives made here from the library's installer, and the dies built from
//! them.

use super::*;

impl Form {
    /// The form, as trial names print it.
    pub(super) fn words(self) -> &'static str {
        match self {
            Form::ZipOfInstaller => "the installer inside a .zip",
            Form::ZipOfFiles => "the unpacked flash files in a folder inside a .zip",
            Form::SevenZOfFiles => "the unpacked flash files flat in a .7z",
            Form::RarOfFiles => {
                "the unpacked flash files flat in a RAR 4 .rar, the main image stored and the packs coded"
            }
            Form::Rar5OfInstaller => "the installer in a RAR 5 .rar, coded",
        }
    }

    /// Its id in the factory's table of forms (`ngfxe_catalogue::support::FORMS`), which marks it taken on this trial's
    /// evidence.
    fn id(self) -> &'static str {
        match self {
            Form::ZipOfInstaller | Form::ZipOfFiles => "zip",
            Form::SevenZOfFiles => "7z",
            Form::RarOfFiles | Form::Rar5OfInstaller => "rar",
        }
    }

    /// The archive's name, as a person might have it.
    fn name(self) -> &'static str {
        match self {
            Form::ZipOfInstaller => "my-phone.zip",
            Form::ZipOfFiles => "unpacked.zip",
            Form::SevenZOfFiles => "flashfiles.7z",
            Form::RarOfFiles => "RH-020 v.06.34.rar",
            Form::Rar5OfInstaller => "setup.rar",
        }
    }
}

/// The files an unpacked folder of `r`'s package holds (the three flash files and the set's top-level `.ini` files),
/// taken out of `installer` through the tools' facade.
fn unpacked(r: &BuildRecipe, installer: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    use ngfxe_fw_facade::package;
    let s = ngfxe_fw_facade::Session::new(
        ngfxe_fw_facade::Config::default(),
        ngfxe_fw_facade::HostServices::default(),
    )
    .map_err(fail)?;
    let d = ngfxe_fw_core::ctx::DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(ngfxe_bytes::Memory::source(installer.to_vec()), "package.exe", &ctx)
        .map_err(fail)?;
    let mut out = Vec::new();
    for member in [&r.mcu, &r.ucp, &r.ppm] {
        let n = package::find(&s, root, member, &ctx).map_err(|e| fail(format!("{member}: {e}")))?;
        out.push((member.clone(), package::bytes(&s, n).map_err(fail)?));
    }
    for (name, node) in package::top_level(&s, root, &ctx).map_err(fail)? {
        if name.to_ascii_lowercase().ends_with(".ini") {
            out.push((name, package::bytes(&s, node).map_err(fail)?));
        }
    }
    Ok(out)
}

/// `r`'s package in `form`, made from its installer. A `.rar` stores members or writes literal-only streams
/// (`ngfxe_testkit::synth::rar` has no compressor).
fn archive_of(r: &BuildRecipe, installer: &[u8], form: Form) -> Result<Vec<u8>, Failed> {
    use ngfxe_testkit::synth::rar::{self, Lay};
    use ngfxe_testkit::synth::{sevenz, zip};
    Ok(match form {
        Form::ZipOfInstaller => zip::build(
            &[zip::Entry {
                name: "setup.exe".to_owned(),
                data: installer.to_vec(),
                method: zip::Method::Stored,
            }],
            &[],
        ),
        Form::ZipOfFiles => {
            let entries: Vec<zip::Entry> = unpacked(r, installer)?
                .into_iter()
                .map(|(name, data)| zip::Entry {
                    name: format!("Products/{}/{name}", r.product),
                    data,
                    method: zip::Method::Deflate,
                })
                .collect();
            zip::build(&entries, &[])
        }
        Form::SevenZOfFiles => {
            let members: Vec<sevenz::Member> = unpacked(r, installer)?
                .iter()
                .map(|(name, data)| sevenz::Member::file(name, data))
                .collect();
            sevenz::build(&members, sevenz::Coding::Lzma, true)
        }
        Form::RarOfFiles => {
            let members: Vec<rar::Member> = unpacked(r, installer)?
                .iter()
                .map(|(name, data)| {
                    let lay = if *name == r.mcu { Lay::Stored } else { Lay::Literal };
                    rar::Member::file(name, data, lay)
                })
                .collect();
            rar::rar4(&members, rar::Archive::default())
        }
        Form::Rar5OfInstaller => rar::rar5(
            &[rar::Member::file("setup.exe", installer, Lay::Literal)],
            rar::Archive::default(),
        ),
    })
}

/// From `r`'s package in `form` the factory makes the same two dies as from the installer, byte for byte: the reference
/// die with the product file, the pinned bare die without it ([`form_stamp`]).
pub(super) fn built_from_form(r: &BuildRecipe, form: Form, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let what = format!("{b}, {}", form.words());
    // the support table marks this form taken
    c.eq(
        &format!("{what}: the factory's table says it is taken"),
        ngfxe_emu_factory::support::table()
            .forms
            .iter()
            .find(|f| f.id == form.id())
            .map(|f| f.taken),
        Some(true),
    )?;
    let (installer, pm) = package(r)?;
    let archive = archive_of(r, &installer, form)?;
    drop(installer);
    // identified by content, whatever its name
    let i = personal::identify(form.name(), &archive);
    c.eq(&format!("{what}: its role"), i.role, Some(FileRole::Installer))?;
    c.ok(
        &format!("{what}: it serves its build ({:?})", i.builds),
        i.builds.iter().any(|x| x == b),
    )?;
    let bare = ngfxe_emu_factory::find(&format!("{b}-bare"))
        .ok_or_else(|| fail(format!("{b}: no recipe without a product file")))?;
    let tmp = TempDir::new("form").map_err(fail)?;
    let cache = CacheOnly(tmp.path().to_path_buf());
    let t = std::time::Instant::now();
    let got = personal::build(r, archive.clone(), pm, &cache).map_err(fail)?;
    c.eq(
        &format!("{what}: with the product file, the reference die"),
        (got.sha256.as_str(), got.reference, got.cached),
        (r.die().unwrap_or_default(), true, false),
    )?;
    form_stamp(&cache, b, &what, &archive, c)?;
    let got = personal::build(r, archive.clone(), None, &cache).map_err(fail)?;
    c.eq(
        &format!("{what}: without a product file, the pinned bare die"),
        (got.sha256.as_str(), got.reference, got.cached),
        (bare.die().unwrap_or_default(), true, false),
    )?;
    form_stamp(&cache, &bare.build, &what, &archive, c)?;
    println!(
        "factory: {b} built twice from {} ({} bytes) in {:.1} s",
        form.words(),
        archive.len(),
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

/// The stamp of a die made from an archive: the wait before the extraction read where the installer's is (an archive of
/// unpacked files has its `.ini` files beside the main program), and the archive keyed as its `installer` input.
#[inline(never)]
fn form_stamp(cache: &CacheOnly, die: &str, what: &str, archive: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let stamp = Box::new(ngfxe_emu_factory::read_stamp(cache, die).ok_or_else(|| fail("no stamp"))?);
    let build = ngfxe_catalogue::ids::parse_die_id(die).0;
    c.eq(
        &format!("{what}: {die}: the wait before the extraction, and where it is read"),
        stamp
            .stage_a
            .as_ref()
            .map(|a| (a.before_extract_ms, Some(a.before_extract_from.as_str()))),
        Some((5000, delay_from(build))),
    )?;
    c.eq(
        &format!("{what}: {die}: the stamp's installer is the file given"),
        stamp.key.inputs.get("installer").map(|f| (f.size, f.sha256.clone())),
        Some((archive.len() as u64, sha256_hex(archive).to_string())),
    )
}
