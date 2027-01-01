// SPDX-License-Identifier: MPL-2.0

//! The flash loader a lay takes from another type's package (`PackageRule::loader`): the one file, by its names and its
//! digest, from an installer and from loose files alike; what a person is told where the package is missing, holds none
//! or holds another. On synthetic packages; no firmware byte is in them.

use ngfxe_desc::{ChipArea, Digest, FilePin, LoaderPin};
use ngfxe_emu_factory::inputs::{Files, Package, loader};
use ngfxe_emu_factory::recipe::{BuildRecipe, Loader};
use ngfxe_emu_factory::{FactoryError, FileError, Host, NoLibrary, recipes};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
use ngfxe_testkit::synth::launcher::installer_b;

/// The loader's names in the packages known to hold it, and those packages.
const MEMBERS: [&str; 2] = ["other_1.ldr", "other_2.ldr"];
const PACKAGE: &str = "other_phone.exe";

/// The loader's bytes.
fn file() -> Vec<u8> {
    (0..0x1234u32).map(|n| ((n * 7) >> 3).to_le_bytes()[0]).collect()
}

/// A registered build's recipe whose lay takes `bytes` for its loader.
fn recipe(bytes: &[u8]) -> BuildRecipe {
    let sha256: &'static str = Box::leak(ngfxe_digest::sha256_hex(bytes).to_string().into_boxed_str());
    let digest = Digest {
        size: bytes.len() as u64,
        sha256,
    };
    let packages: &'static [FilePin] = Box::leak(Box::new([FilePin { name: PACKAGE, digest }]));
    BuildRecipe {
        loader: Some(Box::new(Loader {
            installer: String::from(PACKAGE),
            pin: LoaderPin {
                packages,
                of: "Other Phone",
                members: &MEMBERS,
                digest,
                area: ChipArea {
                    image: 0x0100_0000,
                    raw: 0x0200_0000,
                },
                elsewhere: &[],
            },
            files: vec![String::from("main.c01"), String::from("main.l01")],
        })),
        ..recipes(&NoLibrary).into_iter().next().expect("a registered build")
    }
}

/// The files of a build whose loader's package is `package`.
fn files(package: Option<Package>) -> Files {
    Files {
        package: Package::Set(Vec::new()),
        variant_package: None,
        loader_package: package,
        pm: None,
        corpus_mcu: None,
    }
}

/// An installer that holds `given` in a folder of its own.
fn installer(given: &[(&str, Vec<u8>)]) -> Package {
    let of = |(n, b): &(&str, Vec<u8>)| IsFile::new(n, 1, b.clone(), true);
    Package::One(installer_b(&build(&IsSetSpec::new(&["", "OTHER"], given.iter().map(of).collect()))).bytes)
}

/// Loose files.
fn loose(given: &[(&str, Vec<u8>)]) -> Package {
    Package::Set(given.iter().map(|(n, b)| (String::from(*n), b.clone())).collect())
}

#[test]
fn the_loader_is_the_one_file_of_its_digest() {
    let r = recipe(&file());
    let other = vec![0x55; 0x1234];
    for given in [
        vec![(MEMBERS[0], file())],
        vec![("main.c01", other.clone()), (MEMBERS[1], file())],
        // another file under the first name: the second is the one
        vec![(MEMBERS[0], other), (MEMBERS[1], file())],
    ] {
        for package in [installer(&given), loose(&given)] {
            assert_eq!(loader(&r, &files(Some(package))).expect("the loader"), file());
        }
    }
}

#[test]
fn a_package_with_no_loader_or_another_says_what_is_wanted() {
    let r = recipe(&file());
    let why = |package| loader(&r, &files(package)).expect_err("no loader").to_string();
    for of in [installer, loose] {
        assert_eq!(
            why(Some(of(&[("main.c01", vec![1; 64])]))),
            "inputs: other_phone.exe holds no flash loader (other_1.ldr or other_2.ldr): a package of the Other Phone is \
             needed for it"
        );
        let another = why(Some(of(&[(MEMBERS[0], vec![1; 64])])));
        assert!(
            another.starts_with(&format!(
                "inputs: other_1.ldr in other_phone.exe is not the flash loader the {} is laid with: 64 bytes, SHA-256 ",
                r.product
            )),
            "{another}"
        );
    }
    assert_eq!(
        why(None),
        format!("inputs: {}: no package for its flash loader", r.build)
    );
}

/// A host that holds every file but the loader's package.
struct WithoutIt;

impl Host for WithoutIt {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        if rel == PACKAGE {
            Err(FileError::Absent(format!("{rel}: not there")))
        } else {
            Ok(Vec::new())
        }
    }

    fn corpus(&self, _rel: &str) -> Result<Vec<u8>, FileError> {
        Ok(Vec::new())
    }

    fn read(&self, _rel: &str) -> Option<Vec<u8>> {
        None
    }

    fn write(&self, _rel: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn remove(&self, _rel: &str) {}
}

/// The key names the loader by its digest alone, with what it writes, and no other recipe's key has it; a missing
/// package is a skip whose words name the phone and why its package is wanted.
#[test]
fn the_key_holds_the_loader_and_its_files_and_a_missing_package_is_named() {
    let r = recipe(&file());
    let key = serde_json::to_value(r.key_fields()).expect("its key");
    assert_eq!(
        key["loader"],
        serde_json::json!({
            "sha256": ngfxe_digest::sha256_hex(&file()).to_string(),
            "area": [0x0100_0000, 0x0200_0000],
            "files": ["main.c01", "main.l01"],
        })
    );
    let without = BuildRecipe {
        loader: None,
        ..r.clone()
    };
    let plain = serde_json::to_value(without.key_fields()).expect("its key");
    assert!(plain.get("loader").is_none());
    Files::read(&without, &WithoutIt).expect("every other file");
    let Err(FactoryError::Absent(why)) = Files::read(&r, &WithoutIt) else {
        panic!("a missing package is a skip");
    };
    let phone = ngfxe_catalogue::CATALOGUE
        .products()
        .find(|p| p.designator == r.product);
    assert_eq!(
        why,
        format!(
            "The {} also needs the package of the Other Phone for its flash loader: add other_phone.exe: \
             other_phone.exe: not there",
            phone.expect("its phone").model_name()
        )
    );
}
