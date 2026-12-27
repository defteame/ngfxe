// SPDX-License-Identifier: MPL-2.0

//! The die cache's rules, and a die's pair of numbers.

use super::*;

/// A plausible stamp for `r` over `host`'s files (its key made with `machine`), and the die it names.
fn plant(r: &BuildRecipe, host: &MemHost, machine: u32) -> Vec<u8> {
    use ngfxe_emu_factory::stamp::{
        DieStamp, Final, HostStamp, Laid, McuStamp, Producer, SCHEMA, StageA, StageC, fingerprint,
    };
    let files = Files::read(r, host).unwrap();
    let mut key = ngfxe_emu_factory::make::key(r, &files).unwrap();
    key.machine = machine;
    let die = vec![0x5Au8; 64];
    let fp = fingerprint(b"x");
    let stamp = Stamp {
        schema: SCHEMA.to_owned(),
        build: r.build.clone(),
        title: r.title.clone(),
        recipe_digest: key.digest(),
        key,
        producer: Producer::this(),
        mcu: McuStamp {
            how: "corpus".to_owned(),
            image: fp.clone(),
        },
        laid: Laid {
            ucp: fp.clone(),
            ppm: fp.clone(),
            pmm: Some(fp),
            pmm_base: Some("0x01A00000".to_owned()),
            nai: None,
        },
        lay: None,
        stage_a: Some(StageA {
            send_at: 1,
            before_extract_ms: 1,
            before_extract_from: "default".to_owned(),
            laid_sha256: String::new(),
            step_0x45: 1,
            result: 1,
            answer: String::new(),
            steps: 1,
            sha256: String::new(),
            files: 1,
            bytes: 1,
            folders: 1,
        }),
        final_lay: Some(Final { sha256: String::new() }),
        stage_c: Some(StageC {
            answered: true,
            answers: Vec::new(),
            off_at: 1,
            off_reason: String::new(),
            sha256: String::new(),
        }),
        first_boot: None,
        first_start: None,
        bringup: None,
        die: DieStamp {
            image: fingerprint(&die),
            golden: "differs".to_owned(),
            media: Vec::new(),
        },
        variant: None,
        host: HostStamp {
            built: String::new(),
            millis: 0,
        },
    };
    let text = stamp.to_json();
    assert_eq!(Stamp::from_json(text.as_bytes()), Some(stamp), "the stamp round-trips");
    host.write(&ngfxe_emu_factory::stamp_path(&r.build), text.as_bytes())
        .unwrap();
    host.write(&ngfxe_emu_factory::die_path(&r.build), &die).unwrap();
    die
}

/// Each registered build's key and image name (`r<N>-m<M>`) carry its procedure's revision and its board's
/// machine-behaviour number (`ngfxe_emu_factory::pair_of`): `FACTORY_REV` and `MACHINE_BEHAVIOUR` for every registered
/// build, so no reference die's key, cache directory or image id moves. The DCT-4 procedures record the factory's
/// revision, the others their own (the same number or not); the protocol's `OF_FACTORY_REV` names the first, in the
/// procedure table's order.
pub(super) fn pairs_are_per_build() -> Result<(), Failed> {
    use ngfxe_emu_factory::procedure::{PROCEDURES, dct4_areas, dct4_image, dct4_ppm, dct4_s30, dct4_tiku};
    use ngfxe_emu_factory::{FACTORY_REV, MACHINE_BEHAVIOUR, revision_of_record};
    let mut c = Checks::new("pairs");
    // the protocol's list names the procedures keyed by the factory's revision, in the table's order; every other row
    // is keyed by its own revision, whatever its number (the TIKU procedure's may be the factory's by chance)
    c.eq(
        "the protocol's procedures of record by the factory's revision: the table's",
        ngfxe_emu_proto::OF_FACTORY_REV.to_vec(),
        PROCEDURES
            .iter()
            .filter(|p| ngfxe_emu_proto::OF_FACTORY_REV.contains(&p.id.0))
            .map(|p| p.id.0)
            .collect::<Vec<_>>(),
    )?;
    for p in PROCEDURES {
        let by_factory = ngfxe_emu_proto::OF_FACTORY_REV.contains(&p.id.0);
        c.eq(
            &format!(
                "{}: keyed by {}",
                p.id.0,
                if by_factory {
                    "the factory's revision"
                } else {
                    "its own revision"
                }
            ),
            p.of_record,
            if by_factory { FACTORY_REV } else { p.revision },
        )?;
    }
    for p in [
        dct4::PROCEDURE,
        dct4_image::PROCEDURE,
        dct4_areas::PROCEDURE,
        dct4_ppm::PROCEDURE,
        dct4_s30::PROCEDURE,
    ] {
        c.eq(
            &format!("{}: its revision of record", p.0),
            revision_of_record(p),
            Some(FACTORY_REV),
        )?;
    }
    c.eq(
        "the TIKU procedure's revision of record: its own",
        revision_of_record(dct4_tiku::PROCEDURE),
        Some(dct4_tiku::REVISION),
    )?;
    c.eq(
        "a procedure this factory does not lay",
        revision_of_record(ngfxe_desc::ProcedureId("dct3")),
        None,
    )?;
    for r in all() {
        c.eq(
            &format!("{}: its pair, the boards of record's", r.build),
            ngfxe_emu_factory::pair_of(r),
            Some((FACTORY_REV, MACHINE_BEHAVIOUR)),
        )?;
    }
    // the key's two numbers are the pair
    let r = first_reference();
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), b"not an installer".to_vec());
    host.corpus.insert(pm_of(r).to_owned(), b"[4]\n".to_vec());
    if let Some(m) = &r.corpus_mcu {
        host.corpus.insert(m.to_owned(), b"not an image".to_vec());
    }
    let files = Files::read(r, &host).map_err(fail)?;
    let key = ngfxe_emu_factory::make::key(r, &files).map_err(fail)?;
    c.eq(
        "the key's factory and machine: the pair",
        Some((key.factory, key.machine)),
        ngfxe_emu_factory::pair_of(r),
    )?;
    c.finish()
}

/// A die laid without the NAI file its build lays (0.4.6's of a version no build registers) is not served: the key names
/// the file.
fn nai_rules(c: &mut Checks, host: &mut MemHost) -> Result<(), Failed> {
    let opts = Options::default();
    let with = all()
        .iter()
        .find(|r| r.nai.is_some())
        .ok_or_else(|| fail("no build lays a NAI file"))?;
    let without = BuildRecipe {
        nai: None,
        ..with.clone()
    };
    host.firmwares
        .insert(with.installer.clone(), b"not an installer".to_vec());
    let machine = ngfxe_emu_factory::pair_of(with).map_or(0, |(_, m)| m);
    plant(&without, host, machine);
    c.eq(
        "a die laid without a NAI file: served to the recipe without one",
        ngfxe_emu_factory::ensure(&without, host, &opts).map_err(fail)?.status,
        Status::Cached,
    )?;
    c.ok(
        "and rebuilt for the recipe that lays it",
        ngfxe_emu_factory::ensure(with, host, &opts).is_err(),
    )?;
    c.eq(
        "the die without it gone",
        host.read(&ngfxe_emu_factory::die_path(&with.build)),
        None,
    )
}

/// The cache serves a die whose stamp's key matches and whose bytes (and NAND, for a die of two media) are the stamp's.
/// `--rebuild`, a changed input, a moved die or NAND, another machine-behaviour version, or a file the recipe lays that
/// the die was made without rebuilds, removing the stale die first; an absent input skips.
pub(super) fn cache_rules() -> Result<(), Failed> {
    let mut c = Checks::new("cache");
    let r = first_reference();
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), b"not an installer".to_vec());
    host.corpus.insert(pm_of(r).to_owned(), b"[4]\n".to_vec());
    if let Some(m) = &r.corpus_mcu {
        host.corpus.insert(m.to_owned(), b"not an image".to_vec());
    }
    let opts = Options::default();
    // the key matches and the die is the stamp's: served, nothing run
    let die = plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR);
    let got = ngfxe_emu_factory::ensure(r, &host, &opts).map_err(fail)?;
    c.eq("served", got.status, Status::Cached)?;
    c.eq(
        "the served stamp's die",
        got.stamp.die.image.sha256.clone(),
        sha256_hex(&die).to_string(),
    )?;
    // --rebuild: the build runs (and fails on the fake installer), the stale die removed first
    let e = ngfxe_emu_factory::ensure(r, &host, &Options { rebuild: true, ..opts }).err();
    c.ok(
        "--rebuild runs the build",
        matches!(
            e,
            Some(FactoryError::Failed {
                stage: Stage::Inputs,
                ..
            })
        ),
    )?;
    c.eq(
        "the old die is gone",
        host.read(&ngfxe_emu_factory::die_path(&r.build)),
        None,
    )?;
    // a die whose bytes are not the stamp's is not served
    plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR);
    host.write(&ngfxe_emu_factory::die_path(&r.build), b"moved").unwrap();
    c.ok(
        "a moved die is rebuilt",
        ngfxe_emu_factory::ensure(r, &host, &opts).is_err(),
    )?;
    // a die of two media: its stamp names `final.nand` beside it; served while both match, else both removed and
    // rebuilt
    let die = plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR);
    let nand = vec![0x42u8; 96];
    let stamp_at = ngfxe_emu_factory::stamp_path(&r.build);
    let mut stamp = Stamp::from_json(&host.read(&stamp_at).unwrap()).unwrap();
    stamp.die.media = vec![ngfxe_emu_factory::stamp::MediumStamp {
        slot: String::from("tiku.nand"),
        image: ngfxe_emu_factory::stamp::fingerprint(&nand),
    }];
    let text = stamp.to_json();
    c.ok(
        "the stamp names it",
        text.contains("\"media\"") && text.contains("\"tiku.nand\""),
    )?;
    c.eq("it round-trips", Stamp::from_json(text.as_bytes()), Some(stamp))?;
    host.write(&stamp_at, text.as_bytes()).unwrap();
    let at = ngfxe_emu_factory::medium_path(&r.build, "tiku.nand");
    c.eq(
        "beside the die, by its slot",
        at.clone(),
        format!("{}/final.nand", ngfxe_emu_factory::rev_dir(&r.build)),
    )?;
    host.write(&at, &nand).unwrap();
    let got = ngfxe_emu_factory::ensure(r, &host, &opts).map_err(fail)?;
    c.eq("both the stamp's: served", got.status, Status::Cached)?;
    c.eq(
        "its NAND",
        got.stamp.die.media[0].image.sha256.clone(),
        sha256_hex(&nand).to_string(),
    )?;
    host.write(&at, b"moved").unwrap();
    c.ok(
        "a moved NAND is rebuilt",
        ngfxe_emu_factory::ensure(r, &host, &opts).is_err(),
    )?;
    c.eq("the NAND gone with the die", host.read(&at), None)?;
    c.eq(
        "the die gone",
        host.read(&ngfxe_emu_factory::die_path(&r.build)).map(|d| d == die),
        None,
    )?;
    // a die of one medium: its stamp names no media
    plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR);
    let one = String::from_utf8(host.read(&stamp_at).unwrap()).unwrap();
    c.ok("one medium: no media named", !one.contains("\"media\""))?;
    plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR + 1);
    c.ok(
        "a machine-behaviour version moves the key",
        ngfxe_emu_factory::ensure(r, &host, &opts).is_err(),
    )?;
    plant(r, &host, ngfxe_emu_factory::MACHINE_BEHAVIOUR);
    host.corpus.insert(pm_of(r).to_owned(), b"[4]\n1 = 00\n".to_vec());
    c.ok(
        "a changed .pm moves the key",
        ngfxe_emu_factory::ensure(r, &host, &opts).is_err(),
    )?;
    nai_rules(&mut c, &mut host)?;
    host.firmwares.clear();
    c.ok(
        "an absent installer is a skip",
        matches!(ngfxe_emu_factory::ensure(r, &host, &opts), Err(FactoryError::Absent(_))),
    )?;
    c.finish()
}
