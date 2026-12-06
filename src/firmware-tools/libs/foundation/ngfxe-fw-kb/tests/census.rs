// SPDX-License-Identifier: MPL-2.0

//! The census tables' own rules, whatever library `cargo xtask gen census` ran over: one shard per library, each
//! pinned; in every shard, rows sorted and unique where a lookup relies on it, every index in range within its shard,
//! every digest a digest, every string a short version or date, the lookups finding what the rows hold. The rows
//! themselves are held to the census records by `cargo xtask gen census --check`.

use std::collections::BTreeSet;

use ngfxe_fw_core::Generation;
use ngfxe_fw_kb::census::{self, ArchLevel, CoreClass, Kind, Plain, SHARDS, Shard, Slot, TABLES_SHA256};
use ngfxe_fw_kb::designator::{DCT3, GENERAL, Grammar};

fn sorted_unique<T: Ord>(v: &[T]) -> bool {
    v.windows(2).all(|w| w[0] < w[1])
}

/// The grammars a library's designators may be of: the general one; DCT-3's too in the DCT-3 collection, whose
/// product types are spelled by either.
fn grammars(library: Generation) -> &'static [&'static Grammar] {
    match library {
        Generation::Dct3 => &[&GENERAL, &DCT3],
        Generation::Dct4 | Generation::Bb5 => &[&GENERAL],
    }
}

/// One shard per library, each once; one pin per shard, in the shards' order; the DCT-4 library's among them.
#[test]
fn the_shards_are_the_libraries_and_each_is_pinned() {
    let libraries: Vec<Generation> = SHARDS.iter().map(|s| s.library).collect();
    let unique: BTreeSet<Generation> = libraries.iter().copied().collect();
    assert_eq!(unique.len(), libraries.len(), "a library twice");
    assert_eq!(
        TABLES_SHA256.iter().map(|(library, _)| *library).collect::<Vec<_>>(),
        libraries,
        "a pin a shard, in the shards' order"
    );
    let hex = |d: [u8; 32]| ngfxe_digest::HexDigits::<64>::of(&d);
    for s in SHARDS {
        assert_eq!(census::shard(s.library).map(|found| found.library), Some(s.library));
        assert_eq!(
            s.pinned_digest().map(hex),
            Some(hex(s.tables_digest())),
            "the {} library's census tables changed: pin the new value in its row of `TABLES_SHA256` in src/census.rs \
             (the kb's digest in tests/tables.rs moves with it)",
            s.library
        );
    }
    assert!(census::shard(Generation::Dct4).is_some(), "the DCT-4 library's shard");
    // the DCT-4 library's tables by name are its shard's
    let dct4 = census::shard(Generation::Dct4).unwrap();
    assert!(dct4.builds == census::dct4::BUILDS && dct4.products == census::dct4::PRODUCTS);
    assert!(dct4.images == census::dct4::IMAGES && dct4.programs == census::dct4::PROGRAMS);
    assert!(dct4.silicon == census::dct4::SILICON && dct4.block_tables == census::dct4::BLOCK_TABLES);
    assert_eq!(dct4.records, census::dct4::RECORDS);
    assert!(*dct4 == census::dct4::SHARD);
}

/// The census's words are the kb's types': each value's name is one word that names the value back, as the generator
/// types a record.
#[test]
fn the_words_name_their_values() {
    fn holds<T: Copy + PartialEq + std::fmt::Debug>(
        all: &[T],
        name: fn(T) -> &'static str,
        back: fn(&str) -> Option<T>,
    ) {
        let names: BTreeSet<&str> = all.iter().map(|v| name(*v)).collect();
        assert_eq!(names.len(), all.len(), "a name twice: {all:?}");
        for v in all {
            assert_eq!(back(name(*v)), Some(*v));
            assert!(
                name(*v)
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            );
        }
        assert_eq!(back(""), None);
        assert_eq!(back("no-such-word"), None);
    }
    holds(Slot::ALL, Slot::name, Slot::from_name);
    holds(CoreClass::ALL, CoreClass::name, CoreClass::from_name);
    holds(ArchLevel::ALL, ArchLevel::name, ArchLevel::from_name);
    holds(Kind::ALL, Kind::name, Kind::from_name);
    holds(Plain::ALL, Plain::name, Plain::from_name);
    // the slots are the census's three agent ids, in the order the programs' table sorts by
    assert_eq!(
        Slot::ALL.iter().map(|s| s.name()).collect::<Vec<_>>(),
        ["adsp", "cdsp", "dsp"]
    );
    assert!(sorted_unique(Slot::ALL));
}

fn sorted_by_its_keys(s: &Shard) {
    let lib = s.library;
    assert!(
        sorted_unique(&s.products.iter().map(|p| p.designator).collect::<Vec<_>>()),
        "{lib}"
    );
    assert!(
        sorted_unique(&s.builds.iter().map(|b| b.digest).collect::<Vec<_>>()),
        "{lib}"
    );
    assert!(
        sorted_unique(&s.images.iter().map(|i| i.digest).collect::<Vec<_>>()),
        "{lib}"
    );
    assert!(
        sorted_unique(
            &s.programs
                .iter()
                .map(|p| (p.slot, *p.code_id.bytes()))
                .collect::<Vec<_>>()
        ),
        "{lib}"
    );
    let tables: BTreeSet<&[u32]> = s.block_tables.iter().copied().collect();
    assert_eq!(tables.len(), s.block_tables.len(), "{lib}: a block table twice");
    for (i, set) in s.silicon.iter().enumerate() {
        assert!(!s.silicon[..i].contains(set), "{lib}: silicon set {i} twice");
        assert!(sorted_unique(set.asic_ids), "{lib}: silicon set {i}: its ASIC ids");
        assert!(sorted_unique(set.flash), "{lib}: silicon set {i}: its flash parts");
    }
}

#[test]
fn the_tables_are_sorted_by_their_keys_and_unique() {
    for s in SHARDS {
        sorted_by_its_keys(s);
    }
}

fn indices_in_range(s: &Shard) {
    let lib = s.library;
    let mut used_builds = BTreeSet::new();
    for p in s.products {
        assert!(
            grammars(lib)
                .iter()
                .any(|g| g.normalise(p.designator).is_some_and(|d| d.as_str() == p.designator)),
            "{lib}: `{}` is no normalised designator of the library's grammars",
            p.designator
        );
        let unique: BTreeSet<u16> = p.builds.iter().copied().collect();
        assert_eq!(unique.len(), p.builds.len(), "{lib}: {}: a build twice", p.designator);
        for b in p.builds {
            assert!(usize::from(*b) < s.builds.len(), "{lib}: {}: build {b}", p.designator);
            used_builds.insert(*b);
        }
        assert!(
            p.packages > 0 || p.shelf_packages > 0 || !p.builds.is_empty(),
            "{lib}: {}: neither a package nor a build",
            p.designator
        );
    }
    let mut imaged = BTreeSet::new();
    for i in s.images {
        assert!(usize::from(i.build) < s.builds.len(), "{lib}");
        imaged.insert(i.build);
    }
    let mut used_programs = BTreeSet::new();
    let mut used_silicon = BTreeSet::new();
    for (n, b) in s.builds.iter().enumerate() {
        assert!(imaged.contains(&(n as u16)), "{lib}: build {n} is carried by no image");
        let mut slots = BTreeSet::new();
        for p in b.programs {
            let prog = s
                .programs
                .get(usize::from(*p))
                .unwrap_or_else(|| panic!("{lib}: build {n}: program {p}"));
            assert!(slots.insert(prog.slot), "{lib}: build {n}: two programs in one slot");
            used_programs.insert(*p);
        }
        // TIKU's two slots come together or not at all; the single slot stands alone
        assert!(
            !(slots.contains(&Slot::Dsp) && slots.len() > 1),
            "{lib}: build {n}: a single DSP beside TIKU's"
        );
        if let Some(set) = b.silicon {
            assert!(usize::from(set) < s.silicon.len(), "{lib}: build {n}: silicon {set}");
            used_silicon.insert(set);
        }
        if b.plain == Plain::Failed {
            assert!(
                b.silicon.is_none() && b.programs.is_empty(),
                "{lib}: build {n}: probed without a plaintext"
            );
        }
    }
    assert_eq!(used_programs.len(), s.programs.len(), "{lib}: a program no build runs");
    assert_eq!(used_silicon.len(), s.silicon.len(), "{lib}: a silicon set no build has");
    let mut used_tables = BTreeSet::new();
    for set in s.silicon {
        if let Some(t) = set.blocks {
            assert!(usize::from(t) < s.block_tables.len(), "{lib}");
            used_tables.insert(t);
        }
    }
    assert_eq!(
        used_tables.len(),
        s.block_tables.len(),
        "{lib}: a block table no silicon set has"
    );
}

/// Every index is into the tables of the row's own shard, and nothing of a shard dangles.
#[test]
fn every_index_is_in_range_and_nothing_dangles() {
    for s in SHARDS {
        indices_in_range(s);
    }
}

#[test]
fn the_rows_hold_digests_numbers_and_version_strings_only() {
    let zero = [0u8; 32];
    // a version or a date as an image spells it: short, plain ASCII, no spaces inside
    let plain =
        |s: &str, max: usize| s.len() <= max && s.bytes().all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c));
    for s in SHARDS {
        let lib = s.library;
        assert!(
            s.builds.iter().all(|b| b.digest != zero) && s.images.iter().all(|i| i.digest != zero),
            "{lib}"
        );
        assert!(
            s.programs.iter().all(|p| *p.code_id.bytes() != zero && p.len > 0),
            "{lib}"
        );
        assert!(
            s.records.packages_sha256 != zero && s.records.images_sha256 != zero,
            "{lib}"
        );
        assert!(
            s.records.packages > 0 && s.records.images as usize >= s.images.len(),
            "{lib}"
        );
        for b in s.builds {
            assert!(plain(b.version, 24), "{lib}: version `{}`", b.version);
            assert!(plain(b.date, 10), "{lib}: date `{}`", b.date);
        }
        for t in s.block_tables {
            assert!(t.len() >= 12, "{lib}: a block table of {} rows", t.len());
        }
    }
    // the hex reader refuses what is not a digest
    assert_eq!(census::h("12"), zero);
    assert_eq!(census::h(&"g".repeat(64)), zero);
    assert_eq!(census::h(&"0f".repeat(32)), [0x0F; 32]);
}

#[test]
fn the_lookups_find_what_the_rows_hold() {
    for s in SHARDS {
        for p in s.products {
            assert_eq!(s.product(p.designator).map(|x| x.designator), Some(p.designator));
            assert_eq!(s.builds_of(p).count(), p.builds.len());
            for slot in Slot::ALL {
                let distinct = s.programs_of(p, *slot);
                let ids: BTreeSet<[u8; 32]> = distinct.iter().map(|x| *x.code_id.bytes()).collect();
                assert_eq!(ids.len(), distinct.len(), "{}: a program counted twice", p.designator);
            }
            // over the shards: this shard's row among every shard's
            assert!(
                census::product(p.designator).any(|(of, row)| of.library == s.library && row == p),
                "{}",
                p.designator
            );
        }
        assert!(s.product("XX-0").is_none());
        for i in s.images.iter().step_by(17) {
            let b = s.build_of_image(&i.digest).unwrap();
            assert_eq!(s.build(&b.digest), Some(b));
            assert_eq!(b.digest, s.builds[usize::from(i.build)].digest);
            // over the shards: a build of some shard that holds the image, the same plaintext
            let (_, found) = census::build_of_image(&i.digest).unwrap();
            assert_eq!(found.digest, b.digest);
            assert_eq!(census::build(&b.digest).map(|(_, x)| x.digest), Some(b.digest));
        }
        assert!(s.build(&[0u8; 32]).is_none());
    }
    assert_eq!(census::product("XX-0").count(), 0);
    assert!(census::build(&[0u8; 32]).is_none() && census::build_of_image(&[0u8; 32]).is_none());
}
