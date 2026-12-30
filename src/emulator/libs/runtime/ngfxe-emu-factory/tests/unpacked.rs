// SPDX-License-Identifier: MPL-2.0

//! A build taken by its files' names (`BuildRecipe::package_files`), given as they lie in its package: loose, in a
//! folder or in an archive, each known by its name and laid as one set; and a folder that holds installers, which is
//! those installers. On synthetic files under the 9500's and the 7710's names; no firmware byte is in them.

use ngfxe_emu_factory::inputs::Package;
use ngfxe_emu_factory::personal::{self, FileKind, MemberKind};
use ngfxe_emu_factory::support::FileRole;
use ngfxe_emu_factory::{BuildRecipe, find};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::zip;

/// The 7710's build, whose own package holds its flash loader, and the 9500's, which takes another phone's.
const OWN_LOADER: &str = "rm12-v02300";
const APART: &str = "ra2-v4.55.01";

type Named = (String, Vec<u8>);

fn recipe(build: &str) -> BuildRecipe {
    find(build).expect("its recipe")
}

/// The files `r` is laid from, each of its own bytes, under the folder `at`.
fn files(r: &BuildRecipe, at: &str) -> Vec<Named> {
    let bytes = |i: usize| vec![u8::try_from(i).expect("few files") + 1; 0x40];
    let names = r.package_files().into_iter().enumerate();
    names.map(|(i, n)| (format!("{at}{n}"), bytes(i))).collect()
}

/// `given` in an archive, in a folder of it.
fn zipped(given: Vec<Named>) -> Named {
    let entry = |(n, data)| zip::Entry {
        name: format!("package/{n}"),
        data,
        method: zip::Method::Stored,
    };
    let entries: Vec<zip::Entry> = given.into_iter().map(entry).collect();
    ("package.zip".to_owned(), zip::build(&entries, &[]))
}

/// `given` in an installer, in the product's folder of it.
fn installer(name: &str, given: Vec<Named>) -> Named {
    let set = given.into_iter().map(|(n, b)| IsFile::new(&n, 1, b, true)).collect();
    let set = build(&IsSetSpec::new(&["", "PRODUCT"], set));
    (name.to_owned(), installer_b(&set).bytes)
}

/// The set's names and bytes, in the order of the names.
fn sorted(p: &Package) -> Vec<Named> {
    let Package::Set(files) = p else {
        panic!("not a set of files")
    };
    let mut files = files.clone();
    files.sort();
    files
}

/// Loose, in a folder or in an archive, whatever the letters of their names, the files are one set, laid under the
/// names the recipe gives them, the build's own flash loader among them. One of them missing, it is no package.
#[test]
fn a_package_s_own_files_are_laid_as_one_set() {
    let r = recipe(OWN_LOADER);
    let given = files(&r, "");
    let shouted = given.iter().map(|(n, b)| (n.to_ascii_uppercase(), b.clone())).collect();
    let (one, rest) = given.split_first().expect("its files");
    let mixed = vec![zipped(rest.to_vec()), one.clone()];
    for way in [
        given.clone(),
        files(&r, "7710/flash/"),
        shouted,
        vec![zipped(given.clone())],
        mixed,
    ] {
        let (laid, packages) = personal::packages(&r, &way).expect("every file is there");
        // an archive that holds each is a package of its own, its files found in it
        if let Package::One(bytes) = &packages.package {
            assert_eq!(bytes, &way[0].1);
            assert_eq!(
                (laid.installer.as_str(), laid.mcu.as_str()),
                (r.installer.as_str(), r.mcu.as_str())
            );
            continue;
        }
        assert_eq!((laid.installer.as_str(), laid.dpc.as_deref()), (r.mcu.as_str(), None));
        assert_eq!(laid.build, r.build);
        let mut want = given.clone();
        want.sort();
        assert_eq!(sorted(&packages.package), want);
        // its flash loader is taken from the same files
        assert_eq!(packages.loader.as_ref().map(sorted), Some(want));
        assert_eq!(
            laid.loader.map(|l| l.installer).as_deref(),
            Some(laid.installer.as_str())
        );
    }
    assert_eq!(
        personal::packages(&r, rest).map(|_| ()).expect_err("one is missing"),
        format!("{OWN_LOADER}: none of the files given is its installer")
    );
}

/// Of a build whose package keeps its files in a solid archive, the archive of them unpacked has none to look in; the
/// other phone's flash loader is still asked for.
#[test]
fn the_other_phone_s_flash_loader_is_asked_for_beside_the_files() {
    let r = recipe(APART);
    assert!(r.dpc.is_some() && r.loader_apart().is_some());
    for way in [files(&r, ""), vec![zipped(files(&r, ""))]] {
        let why = personal::packages(&r, &way).map(|_| ()).expect_err("no flash loader");
        assert!(
            why.starts_with(
                "The Nokia 9500 Communicator also needs the package of the Nokia 9300 for its flash loader"
            ),
            "{why}"
        );
    }
}

/// What a person reads of them: each file by its name, a folder of them as a package's files, with nothing to choose.
#[test]
fn the_files_are_known_by_their_names() {
    let r = recipe(APART);
    let of = |build: &str| {
        let r = recipe(build);
        format!("{} V {}", r.product, r.firmware)
    };
    let (name, bytes) = files(&r, "").pop().expect("its files");
    let i = personal::identify(&name.to_ascii_lowercase(), &bytes);
    assert_eq!((i.role, i.kind), (Some(FileRole::FlashFile), FileKind::FlashFile));
    assert_eq!(i.builds, [APART]);
    assert_eq!(i.what, format!("a flash file of the {}, by its name", of(APART)));
    let given = files(&r, "9500/");
    let i = personal::identify_files("9500", given.clone());
    assert_eq!((i.role, i.kind), (Some(FileRole::FlashFile), FileKind::FlashFile));
    assert_eq!(
        (i.builds.as_slice(), i.what.as_str()),
        (&[APART.to_owned()][..], "a package's files: 4 flash files")
    );
    assert!(
        i.members
            .iter()
            .all(|m| m.kind == MemberKind::PackageFile && m.builds == [APART])
    );
    assert_eq!(personal::offers(APART, &given), Ok(Vec::new()));
    // an archive with every file is the package, as an installer is
    let (name, bytes) = zipped(files(&r, ""));
    let i = personal::identify(&name, &bytes);
    assert_eq!((i.role, i.kind), (Some(FileRole::Installer), FileKind::Archive));
    // one with a part of them is a set
    let (name, bytes) = zipped(files(&r, "").into_iter().take(2).collect());
    let i = personal::identify(&name, &bytes);
    assert_eq!((i.role, i.members.len()), (Some(FileRole::FlashFile), 2));
}

/// A folder that holds installers is those installers: each build of theirs, whatever lies beside them.
#[test]
fn a_folder_of_installers_is_its_installers() {
    let r = recipe(OWN_LOADER);
    let words = |build: &str| {
        let r = recipe(build);
        format!("{} MCU {}", r.product, r.firmware)
    };
    let own = installer("downloads/7710/setup.exe", files(&r, ""));
    let readme = ("downloads/readme.txt".to_owned(), b"a note\r\n".to_vec());
    let i = personal::identify_files("downloads", vec![readme.clone(), own.clone()]);
    assert_eq!((i.role, i.kind), (Some(FileRole::Installer), FileKind::Installer));
    assert_eq!(i.builds, [OWN_LOADER]);
    assert_eq!(
        i.what,
        format!("a folder with a data package installer ({})", words(OWN_LOADER))
    );
    // and it is built from as the installer alone is
    let (laid, packages) = personal::packages(&r, &[readme.clone(), own.clone()]).expect("the installer");
    assert_eq!((laid, packages.package), (r, Package::One(own.1)));
    let i = personal::identify_files("downloads", vec![readme]);
    assert_eq!(
        (i.role, i.what.as_str()),
        (None, "downloads: a folder with no firmware files")
    );
}
