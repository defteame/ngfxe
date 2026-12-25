// SPDX-License-Identifier: MPL-2.0

//! A set of files: a package's flash files given loose or as an unpacked folder (laid from the library's installer
//! through the tools' facade), identified by content, and built.
//!
//! `NGFXE_RAR_SET`: the path of a person's `.rar` of the acceptance set (outside git). [`persons_rar`] needs it;
//! [`persons_archive_built`] reads it in place of the archive made here.

use super::*;

/// How a package's files reach the factory as a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Loose {
    /// The flash files (main image, content where the package has one, language pack) dropped together.
    Files,
    /// The same plus the package's top-level `.ini` files, as a folder.
    Folder,
}

impl Loose {
    /// The form, as trial names print it.
    pub(super) fn words(self) -> &'static str {
        match self {
            Loose::Files => "its flash files dropped together",
            Loose::Folder => "an unpacked folder",
        }
    }
}

/// `r`'s installer, from the library.
fn installer_of(r: &BuildRecipe) -> Result<Vec<u8>, Failed> {
    roots_host(PathBuf::from("unused"))?
        .firmware(&r.installer)
        .map_err(|e| fail(format!("{e:?}")))
}

fn members(installer: &[u8], dpc: Option<&str>, names: &[&str]) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    ngfxe_tests::loose::members(installer, dpc, names).map_err(fail)
}

/// `r`'s flash files, given loose.
fn flash_files(r: &BuildRecipe, installer: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    ngfxe_tests::loose::flash_files(r, installer).map_err(fail)
}

/// `r`'s package unpacked under `dir`, read back as a host reads a folder: each file by its path under the folder's
/// parent.
fn folder(r: &BuildRecipe, installer: &[u8], dir: &Path) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    let (_, pkg) = ngfxe_tests::loose::lay(r, installer, dir).map_err(fail)?;
    let mut back = Vec::new();
    for e in std::fs::read_dir(&pkg).map_err(fail)? {
        let p = e.map_err(fail)?.path();
        let name = format!("{}/{}", r.product, p.file_name().unwrap().to_string_lossy());
        back.push((name, std::fs::read(&p).map_err(fail)?));
    }
    back.sort();
    Ok(back)
}

/// Each loose file and the folder identified by content, and the set's recipe equal to the build's reference recipe but
/// for the package's name (firmware tier, no stage run).
pub(super) fn set_identified(r: &BuildRecipe, c: &mut Checks) -> Result<(), Failed> {
    use personal::MemberKind;
    let b = r.build.as_str();
    // the support table marks this form taken
    c.eq(
        &format!("{b}: the factory's table says a package's loose files and its folder are taken"),
        ngfxe_emu_factory::support::table()
            .forms
            .iter()
            .find(|f| f.id == "folder-or-flash-files")
            .map(|f| f.taken),
        Some(true),
    )?;
    let installer = installer_of(r)?;
    let files = flash_files(r, &installer)?;
    let content_kind = if r.procedure == ngfxe_emu_factory::procedure::dct4_image::PROCEDURE {
        MemberKind::ContentImage
    } else {
        MemberKind::ContentPack
    };
    let mut kinds: Vec<MemberKind> = if r.ucp.is_empty() {
        vec![MemberKind::MainImage, MemberKind::LanguagePack]
    } else {
        vec![MemberKind::MainImage, content_kind, MemberKind::LanguagePack]
    };
    kinds.extend(r.nai.as_ref().map(|_| MemberKind::Nai));
    c.eq(&format!("{b}: its flash files"), files.len(), kinds.len())?;
    // each loose file, renamed: its kind and the build it serves
    for ((name, bytes), kind) in files.iter().zip(kinds.iter().copied()) {
        let renamed = format!("renamed-{}.bin", name.len());
        let i = personal::identify(&renamed, bytes);
        let m = i.members.first();
        // an early package's language pack and NAI file are enciphered: alone and renamed they say nothing
        if r.ucp.is_empty() && kind != MemberKind::MainImage {
            c.ok(
                &format!("{b}: {name} as {renamed}: no build's file ({})", i.what),
                i.role.is_none() && i.members.is_empty() && i.what.contains("under its own name"),
            )?;
        } else {
            c.eq(
                &format!(
                    "{b}: {name} as {renamed}: a flash file, one member, of its kind ({})",
                    i.what
                ),
                (i.role, i.members.len(), m.map(|m| m.kind)),
                (Some(FileRole::FlashFile), 1, Some(kind)),
            )?;
            // a renamed content file carries no id or version, so alone it names no build
            if kind != content_kind {
                c.eq(
                    &format!("{b}: {name}: the build it serves"),
                    i.builds.clone(),
                    vec![b.to_owned()],
                )?;
            }
        }
        // under its own name: a pack's id, and the reference variant's
        let own = personal::identify(name, bytes);
        c.eq(
            &format!("{b}: {name}: under its own name, the build it serves"),
            own.builds,
            vec![b.to_owned()],
        )?;
        if kind != MemberKind::MainImage {
            c.eq(
                &format!("{b}: {name}: the reference variant's pack"),
                own.members.first().and_then(|m| m.reference),
                Some(true),
            )?;
        }
    }
    // the files together, and the folder: the set's recipe is the build's reference recipe, its members its pins'
    let tmp = TempDir::new("loose").map_err(fail)?;
    for (form, given) in [
        (Loose::Files, files.clone()),
        (Loose::Folder, folder(r, &installer, tmp.path())?),
    ] {
        let what = format!("{b}, {}", form.words());
        if form == Loose::Folder {
            let i = personal::identify_files(&r.product, given.clone());
            c.ok(
                &format!("{what}: one flash file, of its build ({})", i.what),
                i.role == Some(FileRole::FlashFile) && i.builds.first().map(String::as_str) == Some(b),
            )?;
        }
        let set = ngfxe_fw_facade::set::Set::open(given).map_err(fail)?;
        let found = ngfxe_emu_factory::set::found(&set);
        c.eq(
            &format!("{what}: one main image, its build found by its key"),
            found.len(),
            1,
        )?;
        let f = &found[0];
        c.eq(
            &format!("{what}: its builds"),
            f.builds.iter().map(|(_, x)| x.id).collect::<Vec<_>>(),
            vec![b],
        )?;
        let (got, package) =
            ngfxe_emu_factory::set::recipe(b, &set, f, ngfxe_emu_factory::set::Choice::Reference).map_err(fail)?;
        // the product file by name (the library's recipe holds its corpus path)
        let pm_name = |r: &BuildRecipe| r.pm.as_deref().map(|p| p.rsplit('/').next().unwrap_or(p).to_owned());
        c.eq(
            &format!("{what}: the reference recipe's members"),
            (
                got.mcu.as_str(),
                got.ucp.as_str(),
                got.ppm.as_str(),
                got.nai.as_deref(),
                pm_name(&got),
                got.die(),
            ),
            (
                r.mcu.as_str(),
                r.ucp.as_str(),
                r.ppm.as_str(),
                r.nai.as_deref(),
                pm_name(r),
                r.die(),
            ),
        )?;
        let ngfxe_emu_factory::inputs::Package::Set(laid) = package else {
            return Err(fail("not a set"));
        };
        let inis = laid
            .iter()
            .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".ini"))
            .count();
        c.eq(
            &format!("{what}: the set laid: its flash files and the folder's .ini files"),
            (laid.len() - inis, inis > 0),
            (kinds.len(), form == Loose::Folder),
        )?;
    }
    Ok(())
}

/// Sets that do not build, or build another way, on the 6220's 06.34 and 04.08 (firmware tier), and each file's kind
/// by its content.
pub(super) fn set_cases(c: &mut Checks) -> Result<(), Failed> {
    use personal::MemberKind;
    let of = |id: &str| {
        all()
            .iter()
            .find(|r| r.build == id)
            .ok_or_else(|| fail(format!("{id}: no recipe")))
    };
    let (new, old) = (of("rh20-0634")?, of("rh20-0408")?);
    let new_pkg = installer_of(new)?;
    let old_pkg = installer_of(old)?;
    let main = members(&new_pkg, None, &[&new.mcu])?;
    let e = members(&new_pkg, None, &["rh2040_06.34e", "rh2040_06.34.ucp_e"])?;
    let old_files = flash_files(old, &old_pkg)?;
    let recipe = |given: Vec<(String, Vec<u8>)>, build: &str| -> Result<Result<(), String>, Failed> {
        let set = ngfxe_fw_facade::set::Set::open(given).map_err(fail)?;
        let found = ngfxe_emu_factory::set::found(&set);
        Ok(
            match found.iter().find(|f| f.builds.iter().any(|(_, x)| x.id == build)) {
                Some(f) => ngfxe_emu_factory::set::recipe(build, &set, f, ngfxe_emu_factory::set::Choice::Reference)
                    .map(|_| ()),
                None => Err(format!("{build}: no main image of it")),
            },
        )
    };
    // incomplete: the main image alone is identified; its recipe names what is missing
    let i = personal::identify(&main[0].0, &main[0].1);
    c.ok(
        &format!(
            "incomplete: the main image alone, the phone's software of 06.34 ({})",
            i.what
        ),
        i.role == Some(FileRole::FlashFile) && i.builds == ["rh20-0634"] && i.what.contains("V 06.34"),
    )?;
    let why = recipe(main.clone(), "rh20-0634")?.err().unwrap_or_default();
    c.ok(
        &format!("incomplete: the build says the packs are needed ({why})"),
        why.contains("language pack G") && why.contains("not among these files"),
    )?;
    // a mixed set: two main images with their packs, each found with its own packs
    let mut mixed = old_files.clone();
    mixed.extend(flash_files(new, &new_pkg)?);
    for b in ["rh20-0408", "rh20-0634"] {
        c.eq(
            &format!("mixed: {b} from its own files"),
            recipe(mixed.clone(), b)?,
            Ok(()),
        )?;
    }
    let set = ngfxe_fw_facade::set::Set::open(mixed).map_err(fail)?;
    c.eq(
        "mixed: two main images found",
        ngfxe_emu_factory::set::found(&set).len(),
        2,
    )?;
    // a pack of another version: 06.34's main image with 04.08's packs
    let mut other = main.clone();
    other.extend(old_files.iter().skip(1).cloned());
    let why = recipe(other.clone(), "rh20-0634")?.err().unwrap_or_default();
    c.ok(
        &format!("another version's packs: not 06.34's ({why})"),
        why.contains("not among these files"),
    )?;
    let lang = personal::identify(&old_files[2].0, &old_files[2].1);
    c.eq(
        &format!(
            "another version's packs: the language pack serves 04.08 ({})",
            lang.what
        ),
        lang.builds,
        vec!["rh20-0408".to_owned()],
    )?;
    // another variant, the acceptance case (06.34's main image, pack E's language pack and content): identified, its
    // build refused
    let mut acceptance = main.clone();
    acceptance.extend(e.iter().cloned());
    for (name, bytes) in &acceptance {
        let i = personal::identify(name, bytes);
        c.ok(
            &format!("the acceptance set: {name} is 06.34's ({})", i.what),
            i.role == Some(FileRole::FlashFile) && i.builds == ["rh20-0634"],
        )?;
        if let Some(m) = i.members.first().filter(|m| m.kind != MemberKind::MainImage) {
            c.eq(
                &format!("the acceptance set: {name}: pack E, not the reference variant's"),
                (m.pack.as_deref().map(str::to_ascii_uppercase), m.reference),
                (Some("E".to_owned()), Some(false)),
            )?;
        }
    }
    let set = ngfxe_fw_facade::set::Set::open(acceptance.clone()).map_err(fail)?;
    let found = ngfxe_emu_factory::set::found(&set);
    let variants = found
        .first()
        .map(|f| ngfxe_emu_factory::set::variants(&set, f))
        .unwrap_or_default();
    c.eq(
        "the acceptance set: one variant, E, its content matched, not the reference",
        variants
            .iter()
            .map(|v| (v.id.as_str(), v.content.is_some(), v.reference))
            .collect::<Vec<_>>(),
        vec![("E", true, false)],
    )?;
    let why = recipe(acceptance.clone(), "rh20-0634")?.err().unwrap_or_default();
    c.ok(
        &format!("the acceptance set: the build refused in words ({why})"),
        why.contains("another variant") && why.contains("(E)") && why.contains("Euro G"),
    )?;
    // the same set in a RAR 4 archive: the main image stored, the packs coded (literal-only streams)
    let rar = {
        use ngfxe_testkit::synth::rar::{Archive, Lay, Member, rar4};
        let members: Vec<Member> = acceptance
            .iter()
            .map(|(n, b)| Member::file(n, b, if *n == new.mcu { Lay::Stored } else { Lay::Literal }))
            .collect();
        rar4(&members, Archive::default())
    };
    persons_archive(c, "the acceptance set in a .rar, laid", "RH-020 v.06.34 6220.rar", &rar)?;
    // each file's kind, by its content
    {
        use personal::FileKind;
        let kind = |n: &str, b: &[u8]| personal::identify(n, b).kind;
        c.eq(
            "kinds: the main image alone",
            kind(&main[0].0, &main[0].1),
            FileKind::FlashFile,
        )?;
        c.eq("kinds: a language pack alone", kind(&e[0].0, &e[0].1), FileKind::Pack)?;
        c.eq("kinds: the installer", kind("setup.exe", &new_pkg), FileKind::Installer)?;
        // an update package: language and content packs, no phone software
        let update = {
            use ngfxe_testkit::synth::zip;
            let entries: Vec<zip::Entry> = e
                .iter()
                .map(|(n, b)| zip::Entry {
                    name: n.clone(),
                    data: b.clone(),
                    method: zip::Method::Stored,
                })
                .collect();
            zip::build(&entries, &[])
        };
        let u = personal::identify("update.zip", &update);
        c.ok(
            &format!("kinds: an update package, no build's file ({})", u.what),
            u.kind == FileKind::UpdatePackage
                && u.role.is_none()
                && u.builds.is_empty()
                && u.what.starts_with("an update package"),
        )?;
        // a flash image read from a phone (synthetic: an MCU image and the window above it)
        let die = {
            use ngfxe_testkit::synth::mcu;
            let mut spec = mcu::McuSpec::typical(7);
            spec.banner = Some((0x2_0000, "V 01.00\n01-01-05\nXX-99\n(c) Nokia".to_owned()));
            let mut img = mcu::image(&spec);
            img.resize(16 << 20, 0xFF);
            img
        };
        let d = personal::identify("phone.nor", &die);
        c.ok(
            &format!("kinds: a flash image read from a phone ({})", d.what),
            d.kind == FileKind::FlashImage && d.role.is_none() && d.what.starts_with("a flash image read from a phone"),
        )?;
        c.eq(
            "kinds: none of these",
            kind("readme.txt", b"[Readme]"),
            FileKind::Unknown,
        )?;
    }
    let none = personal::identify("readme.txt", b"[Readme]\r\nthis is not a flash file\r\n");
    c.eq("none of these: no role", (none.role, none.members.len()), (None, 0))?;
    Ok(())
}

/// An archive of the acceptance case is identified (the build by its key, the packs as variant E, not the reference)
/// and its build refused: variant E is built only when chosen.
pub(super) fn persons_archive(c: &mut Checks, what: &str, name: &str, bytes: &[u8]) -> Result<(), Failed> {
    use personal::MemberKind;
    let i = personal::identify(name, bytes);
    c.ok(
        &format!("{what}: a package's files, 06.34's ({})", i.what),
        i.role == Some(FileRole::FlashFile) && i.builds == ["rh20-0634"],
    )?;
    c.eq(&format!("{what}: its kind"), i.kind, personal::FileKind::Archive)?;
    let mut kinds: Vec<(MemberKind, Option<String>, Option<bool>)> = i
        .members
        .iter()
        .map(|m| (m.kind, m.pack.as_deref().map(str::to_ascii_uppercase), m.reference))
        .collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    c.eq(
        &format!("{what}: its members"),
        kinds,
        vec![
            (MemberKind::ContentPack, Some("E".to_owned()), Some(false)),
            (MemberKind::LanguagePack, Some("E".to_owned()), Some(false)),
            (MemberKind::MainImage, None, None),
        ],
    )?;
    let cache_dir = TempDir::new("persons-archive").map_err(fail)?;
    let cache = CacheOnly(cache_dir.path().to_path_buf());
    let why = match personal::build_given("rh20-0634", vec![(name.to_owned(), bytes.to_vec())], &cache) {
        Ok(b) => format!("built {}", b.sha256),
        Err(e) => e.to_string(),
    };
    c.ok(
        &format!("{what}: the build refused in words ({why})"),
        why.contains("another variant") && why.contains("(E)"),
    )?;
    // its one variant, E, marked an untested variant (`NotTrialled`), never an untested version
    let offers = personal::offers("rh20-0634", &[(name.to_owned(), bytes.to_vec())]).map_err(fail)?;
    c.eq(
        &format!("{what}: its one variant, E by its letter, not the reference"),
        offers
            .iter()
            .map(|o| (o.slug.clone(), o.reference, o.die.clone()))
            .collect::<Vec<_>>(),
        vec![(Some(String::from("pack-e")), false, String::from("rh20-0634-pack-e"))],
    )?;
    c.eq(
        &format!("{what}: its mark, the tested main image with packs the tests did not run"),
        ngfxe_catalogue::support::trial("rh20-0634-pack-e"),
        Some(ngfxe_catalogue::support::Trial::NotTrialled),
    )
}

/// The acceptance case in a RAR 4 archive (long tier; made here or read from `NGFXE_RAR_SET`), built as variant E
/// (`<build>-pack-e`): byte for byte the die the three files make given loose.
pub(super) fn persons_archive_built(c: &mut Checks) -> Result<(), Failed> {
    let r = all()
        .iter()
        .find(|r| r.build == "rh20-0634")
        .ok_or_else(|| fail("rh20-0634: no recipe"))?;
    let installer = installer_of(r)?;
    let mut acceptance = members(&installer, None, &[&r.mcu])?;
    acceptance.extend(members(&installer, None, &["rh2040_06.34e", "rh2040_06.34.ucp_e"])?);
    let rar = match std::env::var_os("NGFXE_RAR_SET") {
        Some(p) => std::fs::read(p).map_err(fail)?,
        None => {
            use ngfxe_testkit::synth::rar::{Archive, Lay, Member, rar4};
            let m: Vec<Member> = acceptance
                .iter()
                .map(|(n, b)| Member::file(n, b, if *n == r.mcu { Lay::Stored } else { Lay::Literal }))
                .collect();
            rar4(&m, Archive::default())
        }
    };
    let wanted = "rh20-0634-pack-e";
    let mut dies = Vec::new();
    for (what, files) in [
        ("the .rar", vec![("RH-020 v.06.34 6220.rar".to_owned(), rar)]),
        ("the three files given loose", acceptance),
    ] {
        let dir = TempDir::new("persons-variant").map_err(fail)?;
        let cache = CacheOnly(dir.path().to_path_buf());
        let got = personal::build_given(wanted, files, &cache).map_err(fail)?;
        let id = format!("{wanted}-bare");
        c.eq(
            &format!("{what}: built as variant E, its die {id}, no die of record"),
            (got.die.as_str(), got.reference),
            (ngfxe_emu_factory::die_path(&id).as_str(), false),
        )?;
        let stamp = ngfxe_emu_factory::read_stamp(&cache, &id).ok_or_else(|| fail("no stamp"))?;
        c.eq(
            &format!("{what}: an untested variant, its stamp naming pack E's variant"),
            (
                ngfxe_catalogue::support::trial(&stamp.build),
                stamp.variant.as_ref().and_then(|v| v.letter.clone()),
            ),
            (
                Some(ngfxe_catalogue::support::Trial::NotTrialled),
                Some(String::from("E")),
            ),
        )?;
        dies.push(got.sha256);
    }
    c.eq(
        "the .rar's die is the loose files' die, byte for byte",
        &dies[0],
        &dies[1],
    )
}

/// A person's own archive of the acceptance case (`RH-020 v.06.34 6220.rar`), read from `NGFXE_RAR_SET` and checked as
/// [`persons_archive`].
pub(super) fn persons_rar(c: &mut Checks) -> Result<(), Failed> {
    let path = std::env::var_os("NGFXE_RAR_SET").ok_or_else(|| fail("NGFXE_RAR_SET is not set"))?;
    let bytes = std::fs::read(&path).map_err(fail)?;
    let name = PathBuf::from(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    persons_archive(c, "the person's .rar", &name, &bytes)
}

/// The stamp of the build `id`, boxed (in a frame of its own: it is large).
#[inline(never)]
fn stamp_of(cache: &CacheOnly, id: &str) -> Result<Box<Stamp>, Failed> {
    ngfxe_emu_factory::read_stamp(cache, id)
        .map(Box::new)
        .ok_or_else(|| fail("no stamp"))
}

/// `r` built from its loose files or folder (long tier) is the recorded die, byte for byte: the bare die from the loose
/// files, the reference die from the folder where the build has a product file. The stamp keys the set's files.
pub(super) fn built_from_set(r: &BuildRecipe, form: Loose, c: &mut Checks) -> Result<(), Failed> {
    let b = r.build.as_str();
    let what = format!("{b}, {}", form.words());
    let installer = installer_of(r)?;
    let tmp = TempDir::new("set").map_err(fail)?;
    let flash = flash_files(r, &installer)?;
    let n = flash.len();
    let (given, pm) = match form {
        Loose::Files => (flash, None),
        Loose::Folder => (folder(r, &installer, tmp.path())?, package(r)?.1),
    };
    drop(installer);
    let (want, id) = match &pm {
        Some(_) => (r.die().map(str::to_owned), r.build.clone()),
        None => {
            let bare = ngfxe_emu_factory::find(&format!("{b}-bare"))
                .ok_or_else(|| fail(format!("{b}: no recipe without a product file")))?;
            (bare.die().map(str::to_owned), bare.build.clone())
        }
    };
    let mut files = given.clone();
    if let Some(pm) = &pm {
        files.push((format!("{}/{}", r.product, pm_of(r)), pm.clone()));
    }
    let cache_dir = TempDir::new("set-cache").map_err(fail)?;
    let cache = CacheOnly(cache_dir.path().to_path_buf());
    let t = std::time::Instant::now();
    let got = personal::build_given(b, files, &cache).map_err(fail)?;
    c.eq(
        &format!("{what}: the die of record ({id}), byte for byte"),
        (got.sha256.as_str(), got.reference, got.cached, got.die.as_str()),
        (
            want.as_deref().unwrap_or_default(),
            true,
            false,
            ngfxe_emu_factory::die_path(&id).as_str(),
        ),
    )?;
    let stamp = stamp_of(&cache, &id)?;
    let keyed: Vec<&str> = stamp.key.inputs.keys().map(String::as_str).collect();
    c.ok(
        &format!(
            "{what}: the stamp keys the set's files, its {n} flash files among them, not an installer ({keyed:?})"
        ),
        !keyed.contains(&"installer") && keyed.iter().filter(|k| k.starts_with("set/")).count() >= n,
    )?;
    if let (Some(a), Some(from)) = (stamp.stage_a.as_ref(), delay_from(b)) {
        let want_from = if form == Loose::Folder { from } else { "default" };
        c.eq(
            &format!("{what}: the wait before the extraction, and where it is read"),
            (a.before_extract_ms, a.before_extract_from.as_str()),
            (5000, want_from),
        )?;
    }
    println!(
        "factory: {id} built from {} in {:.1} s",
        form.words(),
        t.elapsed().as_secs_f64()
    );
    Ok(())
}
