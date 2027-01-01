// SPDX-License-Identifier: MPL-2.0

//! A Series 30 package's NAI file (the default tier): known, matched to the language pack of its letters and laid,
//! from a person's loose files and from an installer alike, and asked for by its name where it is not there; on a
//! synthetic package of a version of the 1600 no build registers, whose data files its build keeps enciphered.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ngfxe_emu_factory::inputs::{Files, Package, gather};
use ngfxe_emu_factory::personal::{self, FileKind, MemberKind};
use ngfxe_emu_factory::set::{self, Choice};
use ngfxe_emu_factory::unpack::{self, Place, PlaceFile};
use ngfxe_fw_facade::set::Set;
use ngfxe_testkit::synth::die::{ENCIPHERED_BASE, data_file, enciphered_main, nai_of, ppm_of};
use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build as build_set};
use ngfxe_testkit::synth::launcher::installer_b;
use ngfxe_testkit::synth::zip;

type Named = (String, Vec<u8>);

/// The package's key, its version and its type.
const KEY: u16 = 0x1D2C;
const VERSION: &str = "9.98";
const RH64: &str = "RH-64";
/// Where the package lays its NAI file.
const NAI_BASE: u32 = 0x0160_0000;
/// The build's id: a version no build registers.
const BUILD: &str = "rh64-v0998";

fn main_image() -> Named {
    ("rh64_09.980".to_owned(), enciphered_main(VERSION, RH64, KEY))
}

fn pack(letters: &str) -> Named {
    let file = data_file(&ppm_of(VERSION, RH64, letters), KEY, ENCIPHERED_BASE);
    (format!("rh64_09.98{letters}"), file)
}

fn nai(letters: &str) -> Named {
    let file = data_file(&nai_of(VERSION, RH64, letters), KEY, NAI_BASE);
    (format!("rh640_nai9.98{letters}"), file)
}

/// The main image with the language packs and the NAI files of these letters.
fn files(packs: &[&str], nais: &[&str]) -> Vec<Named> {
    core::iter::once(main_image())
        .chain(packs.iter().map(|l| pack(l)))
        .chain(nais.iter().map(|l| nai(l)))
        .collect()
}

/// The letters the NAI file in the inputs of `choice`'s recipe states, or why the set makes no recipe.
fn laid(given: Vec<Named>, choice: Choice) -> Result<String, String> {
    let s = Set::open(given).unwrap();
    let found = set::found(&s);
    let (r, package) = set::recipe(BUILD, &s, &found[0], choice)?;
    let inp = gather(
        &r,
        &Files {
            package,
            variant_package: None,
            loader_package: None,
            pm: None,
            corpus_mcu: None,
        },
    )
    .unwrap();
    let (bytes, at) = inp.nai.expect("a NAI file laid");
    assert_eq!(at.base, NAI_BASE);
    let letters = r.variant.and_then(|v| v.letter).expect("its variant");
    assert!(
        bytes == nai_of(VERSION, RH64, &letters),
        "{letters}: its own NAI file, deciphered"
    );
    Ok(letters)
}

fn pack_ed() -> Choice {
    Choice::Variant("pack-ed".to_owned())
}

/// Loose files: the tested variant's and another's each lay the NAI file of their own letters, whatever the files are
/// named.
#[test]
fn a_set_lays_the_nai_file_of_its_variant() {
    let given = files(&["aa", "ed"], &["ed", "aa"]);
    let renamed = |g: &[Named]| {
        g.iter()
            .enumerate()
            .map(|(i, (_, b))| (format!("{i}.fls"), b.clone()))
            .collect::<Vec<_>>()
    };
    for g in [given.clone(), renamed(&given)] {
        assert_eq!(laid(g.clone(), Choice::Reference).as_deref(), Ok("aa"));
        assert_eq!(laid(g, pack_ed()).as_deref(), Ok("ed"));
    }
}

/// A NAI file that is not there, or is another variant's or another version's, is asked for by its name, and a variant
/// whose files are all here is named.
#[test]
fn a_wrong_or_missing_nai_file_is_asked_for_by_its_name() {
    let why = |given, choice| laid(given, choice).unwrap_err();
    assert_eq!(
        why(files(&["ed"], &["ad"]), pack_ed()),
        "rh640_nai9.98ad belongs to variant AD, and the language pack here is ED: add rh640_nai9.98ed"
    );
    assert_eq!(
        why(files(&["ed"], &[]), pack_ed()),
        "V 09.98's variant ED also needs its NAI file: add rh640_nai9.98ed"
    );
    assert_eq!(
        why(files(&["aa", "ed"], &["aa"]), pack_ed()),
        "V 09.98's variant ED also needs its NAI file: add rh640_nai9.98ed, or build variant AA, whose files are all \
         here"
    );
    assert_eq!(
        why(files(&["aa", "ed"], &["ed"]), Choice::Reference),
        "V 09.98's variant AA also needs its NAI file: add rh640_nai9.98aa, or build variant ED, whose files are all \
         here"
    );
    // a demonstration's, which no variant lays, is no one's
    assert_eq!(
        why(files(&["ed"], &["aa_demo_1"]), pack_ed()),
        "V 09.98's variant ED also needs its NAI file: add rh640_nai9.98ed"
    );
    // under the right name, but another variant's
    let mut given = files(&["ed"], &[]);
    given.push(("rh640_nai9.98ed".to_owned(), nai("ad").1));
    assert_eq!(
        why(given, pack_ed()),
        "rh640_nai9.98ed is variant AD's by what it holds, and the language pack here is ED: add variant ED's own \
         rh640_nai9.98ed"
    );
    // another version's: read with its own main image's key it says so, and its name says so without
    let mut given = files(&["ed"], &[]);
    given.push((
        "rh640_nai9.97ed".to_owned(),
        data_file(&nai_of("9.97", RH64, "ed"), KEY, NAI_BASE),
    ));
    let other = "rh640_nai9.97ed is V 09.97's, and the phone's software here is V 09.98: add rh640_nai9.98ed";
    assert_eq!(why(given.clone(), pack_ed()), other);
    given.last_mut().unwrap().1 = data_file(&nai_of("9.97", RH64, "ed"), KEY ^ 0x0101, NAI_BASE);
    assert_eq!(why(given.clone(), pack_ed()), other);
    given.last_mut().unwrap().0 = "rh640_nai9.98ed".to_owned();
    assert_eq!(
        why(given, pack_ed()),
        "rh640_nai9.98ed does not read with the phone's software here (V 09.98): add that version's own \
         rh640_nai9.98ed"
    );
}

/// The variants the files offer say which are whole, and which file another lacks.
#[test]
fn an_offered_variant_says_the_nai_file_it_lacks() {
    let offers = |given: &[Named]| {
        personal::offers(BUILD, given)
            .unwrap()
            .into_iter()
            .map(|o| (o.die, o.complete, o.lacks))
            .collect::<Vec<_>>()
    };
    let row = |die: &str, lacks: Option<&str>| (die.to_owned(), lacks.is_none(), lacks.map(str::to_owned));
    let given = files(&["aa", "ed"], &["ed"]);
    assert_eq!(
        offers(&given),
        [
            row("rh64-v0998", Some("rh640_nai9.98aa")),
            row("rh64-v0998-pack-ed", None)
        ]
    );
    assert_eq!(
        offers(&files(&["ed"], &["ad"])),
        [row("rh64-v0998-pack-ed", Some("rh640_nai9.98ed"))]
    );
    let packed = installer(&given);
    assert_eq!(
        offers(&[("setup.exe".to_owned(), packed)]),
        [
            row("rh64-v0998", Some("rh640_nai9.98aa")),
            row("rh64-v0998-0525120", None)
        ]
    );
}

/// What a file is says so: with the phone's software by what it holds, alone by its name. A NAI file is one of a
/// package's packs.
#[test]
fn a_nai_file_is_named_for_what_it_is() {
    let (name, bytes) = nai("ed");
    let alone = personal::identify(&name, &bytes);
    assert_eq!(
        alone.what,
        "a NAI file (the menu, variant ED) of the RH-64 V 09.98, untested version, by its name"
    );
    assert_eq!(
        (alone.kind, alone.builds.as_slice()),
        (FileKind::Pack, &[BUILD.to_owned()][..])
    );
    let m = &alone.members[0];
    assert_eq!(
        (m.kind, m.pack.as_deref(), m.reference),
        (MemberKind::Nai, Some("ED"), Some(false))
    );
    // the registered version's, by its name
    let x = personal::identify("RH640_NAI7.02AA", &bytes);
    assert_eq!(x.builds, ["rh64-v0702"]);
    assert_eq!(x.members[0].reference, Some(true));
    // under a name no package gives it
    for n in ["nai.fls", "rh640_nai9.98ed_demo_1", "rh640_nai9.98"] {
        let x = personal::identify(n, &bytes);
        assert!(
            x.role.is_none() && x.what.contains("under its own name"),
            "{n}: {}",
            x.what
        );
    }
    // in a folder with the phone's software, whatever its name
    let mut given = files(&["ed"], &[]);
    given.push(("nai.fls".to_owned(), bytes));
    let folder = personal::identify_files("1600", given);
    let m = folder
        .members
        .iter()
        .find(|m| m.kind == MemberKind::Nai)
        .expect("the NAI file");
    assert_eq!(
        (m.pack.as_deref(), m.builds.as_slice()),
        (Some("ED"), &[BUILD.to_owned()][..])
    );
    assert!(folder.what.ends_with("a language pack, a NAI file"), "{}", folder.what);
    // a demonstration's: its build's, no variant's
    let demo = personal::identify_files("1600", vec![main_image(), nai("aa_demo_1")]);
    let m = demo
        .members
        .iter()
        .find(|m| m.kind == MemberKind::Nai)
        .expect("the NAI file");
    assert_eq!(
        (m.pack.as_deref(), m.reference, m.builds.as_slice()),
        (None, None, &[BUILD.to_owned()][..])
    );
}

/// The package as Nokia's installer holds it: these files, its product-type file and the product codes of the two
/// variants.
fn installer(given: &[Named]) -> Vec<u8> {
    let text = |name: &str, t: String| IsFile::new(name, 0, t.into_bytes(), false);
    let mut all = vec![text(
        "RH_64.INI",
        format!(
            "[ProductInfo]\r\nProductType={RH64}\r\n[Flashing]\r\nImageFile=rh64_09.980\r\nPPMFile=rh64_09.98?\r\n\
             NaiFile1=rh640_nai9.98?\r\nImageFileVersion={VERSION}\r\n"
        ),
    )];
    for (code, l) in [("0525087", "aa"), ("0525120", "ed")] {
        all.push(text(
            &format!("{code}.ini"),
            format!("[ProductInfo]\r\nProductType={RH64}\r\nPpmId={l}\r\nNaiId1={l}\r\nDescription=EURO {l}\r\n"),
        ));
    }
    all.extend(given.iter().map(|(n, b)| IsFile::new(n, 0, b.clone(), true)));
    installer_b(&build_set(&IsSetSpec::new(&[""], all))).bytes
}

/// An installer of a version no build registers lays the variant's NAI file, as the same files given loose do, its key
/// naming the file; one that lacks the file is refused by its name.
#[test]
fn an_installer_s_unlisted_version_lays_its_nai_file() {
    let given = files(&["aa", "ed"], &["aa", "ed"]);
    let packed = installer(&given);
    for (variant, l) in [(None, "aa"), (Some("0525120"), "ed")] {
        let r = ngfxe_emu_factory::unlisted::from_installer("setup.exe", &packed, BUILD, None, variant).unwrap();
        assert_eq!(r.key_fields().nai, Some(format!("rh640_nai9.98{l}")));
        let inputs = |package| {
            let files = Files {
                package,
                variant_package: None,
                loader_package: None,
                pm: None,
                corpus_mcu: None,
            };
            gather(&r, &files).unwrap()
        };
        let (one, set) = (
            inputs(Package::One(packed.clone())),
            inputs(Package::Set(given.clone())),
        );
        assert!(
            one.nai.as_ref().is_some_and(|(b, _)| *b == nai_of(VERSION, RH64, l)),
            "{l}"
        );
        assert!(
            (&one.mcu, &one.ppm, &one.nai) == (&set.mcu, &set.ppm, &set.nai),
            "{l}: the loose files' inputs"
        );
    }
    let without = installer(&files(&["aa", "ed"], &["ed"]));
    let why = ngfxe_emu_factory::unlisted::from_installer("setup.exe", &without, BUILD, None, None).unwrap_err();
    assert_eq!(why, "setup.exe lacks rh640_nai9.98aa, the NAI file of EURO aa");
}

/// An archive of the loose files is the set they make.
#[test]
fn an_archive_of_the_files_is_their_set() {
    let entries: Vec<zip::Entry> = files(&["aa", "ed"], &["aa", "ed"])
        .into_iter()
        .map(|(name, data)| zip::Entry {
            name,
            data,
            method: zip::Method::Stored,
        })
        .collect();
    let given = vec![("1600.zip".to_owned(), zip::build(&entries, &[]))];
    assert_eq!(laid(given.clone(), Choice::Reference).as_deref(), Ok("aa"));
    assert_eq!(laid(given, pack_ed()).as_deref(), Ok("ed"));
}

/// A host's disk with `room` bytes left: how many files it was asked for, and how many are there.
struct Disk {
    room: AtomicU64,
    asked: AtomicUsize,
    there: Arc<AtomicUsize>,
}

struct OnDisk(Mutex<Vec<u8>>, Arc<AtomicUsize>);

impl Disk {
    fn new(room: u64) -> Arc<Disk> {
        Arc::new(Disk {
            room: AtomicU64::new(room),
            asked: AtomicUsize::new(0),
            there: Arc::default(),
        })
    }
}

impl Place for Disk {
    fn file(&self, len: u64) -> Result<Box<dyn PlaceFile>, String> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let left = self
            .room
            .load(Ordering::Relaxed)
            .checked_sub(len)
            .ok_or("the disk is full")?;
        self.room.store(left, Ordering::Relaxed);
        self.there.fetch_add(1, Ordering::Relaxed);
        let bytes = vec![0; usize::try_from(len).unwrap()];
        Ok(Box::new(OnDisk(Mutex::new(bytes), Arc::clone(&self.there))))
    }
}

impl PlaceFile for OnDisk {
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), String> {
        let at = usize::try_from(off).unwrap();
        self.0.lock().unwrap()[at..at + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, String> {
        let bytes = self.0.lock().unwrap();
        let from = &bytes[usize::try_from(off).unwrap()..];
        let n = from.len().min(buf.len());
        buf[..n].copy_from_slice(&from[..n]);
        Ok(n)
    }
}

impl Drop for OnDisk {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A host that has the packages unpacked on its disk reads of them what memory gives; nothing stays there, and a disk
/// that is full part of the way is the answer, never a package that holds less.
#[test]
fn a_package_unpacked_on_a_disk_is_read_as_in_memory() {
    // as large as an installer is, so that it and what an archive of it holds are worth a file
    let mut given = files(&["aa", "ed"], &["ed"]);
    let rest = (0..3_u32 << 18).flat_map(|i| i.wrapping_mul(0x9E37_79B1).to_le_bytes());
    given.push(("phoenix.cab".to_owned(), rest.collect()));
    let setup = installer(&given);
    assert!(setup.len() > 2 << 20, "{}", setup.len());
    let archive = zip::build(
        &[zip::Entry {
            name: "setup.exe".to_owned(),
            data: setup.clone(),
            method: zip::Method::Deflate,
        }],
        &[],
    );
    for (name, bytes) in [("setup.exe", setup), ("1600.zip", archive)] {
        let given = [(name.to_owned(), bytes)];
        let read = || {
            (
                personal::identify(name, &given[0].1),
                personal::identify_files("1600", given.to_vec()),
                personal::offers(BUILD, &given),
            )
        };
        let memory = read();
        assert_eq!(memory.2.as_ref().map(Vec::len), Ok(2), "{name}: {memory:?}");
        let disk = Disk::new(u64::MAX);
        assert_eq!(unpack::within(Arc::clone(&disk) as Arc<dyn Place>, read), Ok(memory));
        let asked = disk.asked.load(Ordering::Relaxed);
        assert!(asked >= 3, "{name}: {asked} files on the disk");
        assert_eq!(disk.there.load(Ordering::Relaxed), 0, "{name}");
        let full = Disk::new(5 << 20);
        let r = unpack::within(Arc::clone(&full) as Arc<dyn Place>, read);
        assert_eq!(r.err().as_deref(), Some("the disk is full"), "{name}");
        assert_eq!(full.there.load(Ordering::Relaxed), 0, "{name}");
    }
}
