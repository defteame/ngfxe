// SPDX-License-Identifier: MPL-2.0

//! The recorded definitions: the reference recipe digests, the bare keys, the dies the scenarios name, and the stage
//! options with their recorded command lines.

use super::*;

/// The six reference dies' recipe digests: each stamp's `recipe_digest`, the SHA-256 of its key's canonical JSON, as
/// `ngfxe factory build` wrote it at factory revision 3 and machine behaviour 20 [C:run], the recipe's settings in it
/// since 2026-12-16.
const RECIPE_DIGESTS: [(&str, &str); 6] = [
    (
        "rh20-0408",
        "c096487470e486d4cc31dc6aa9685fccbddde142a6752955fb42a789a4e8eca5",
    ),
    (
        "rh20-0634",
        "6c5e5e0cb377ba9ea2f51f2a09fb2f264a2cbd66426ce1dabfdf90cb1cca1057",
    ),
    (
        "rm37-0310",
        "9777d14c10e139b30aa973bd1fb97a8edeef31786d047c7b8108be2f23844464",
    ),
    (
        "rm37-0410",
        "a93a2b6ffbd75f90d3f689fbd65d3f8479832e80fa8df67267b0e5c80f5f3de3",
    ),
    (
        "rm37-0420",
        "2039a82cc5953653e108f89f700ab55dc4fe42fe8c39dd8cde0f1a9bae9b0b60",
    ),
    (
        "rm37-0440",
        "9be6471ee384c8b5ed9a7c408a4c4895346a5455037ec3c6361b8d5419976eed",
    ),
];

/// A pinned file's digest as a stamp's fingerprint.
fn pinned(d: &ngfxe_desc::Digest) -> Fingerprint {
    Fingerprint {
        size: d.size,
        sha256: d.sha256.to_owned(),
    }
}

/// `r`'s key over the catalogue's pinned files at the recorded stamps' factory revision and machine behaviour (3 and
/// 20 as literals, so the digests hold when either moves).
fn key_of_record(r: &BuildRecipe, pins: &ngfxe_desc::BuildPins) -> Key {
    let mut inputs = BTreeMap::from([("installer".to_owned(), pinned(&pins.package.digest))]);
    if let (Some(_), Some(f)) = (&r.pm, &pins.product_file) {
        inputs.insert("pm".to_owned(), pinned(&f.digest));
    }
    if let (Some(_), Some(mcu)) = (&r.corpus_mcu, &pins.mcu) {
        inputs.insert("corpus-mcu".to_owned(), pinned(mcu));
    }
    Key {
        recipe: r.key_fields(),
        inputs,
        factory: 3,
        machine: 20,
        board: None,
        dsp: None,
    }
}

/// Each reference build's key over the library index has the recipe digest its stamp carries, so a change to the
/// recipe or key types, or to the index's paths, cannot move a reference die's key unseen.
pub(super) fn keys_are_the_stamps_of_record() -> Result<(), Failed> {
    let mut c = Checks::new("keys");
    let reference = reference_ids();
    c.eq(
        "the builds of record: the reference set's, in order",
        RECIPE_DIGESTS.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
        reference,
    )?;
    c.eq("the procedure's revision", ngfxe_emu_factory::FACTORY_REV, 3)?;
    for (b, digest) in RECIPE_DIGESTS {
        let r = all()
            .iter()
            .find(|r| r.build == b)
            .ok_or_else(|| fail(format!("{b}: no recipe")))?;
        let (_, build) = ngfxe_catalogue::CATALOGUE
            .build(b)
            .ok_or_else(|| fail(format!("{b}: not registered")))?;
        let pins = build.pins.ok_or_else(|| fail(format!("{b}: no pins")))?;
        c.eq(
            &format!("{b}: the recipe digest of record"),
            key_of_record(r, pins).digest(),
            digest.to_owned(),
        )?;
    }
    c.finish()
}

/// Each registered build's recipe without a product file, where its package rule lays one, has its own key (`pm`
/// null, the installer its only input), the die id `<build>-bare` and its own pinned digest. Every recorded die differs
/// (counted from the registered set).
pub(super) fn bare_keys_are_their_own() -> Result<(), Failed> {
    let mut c = Checks::new("keys");
    let reference = reference_ids();
    let mut seen = Vec::new();
    for r in all() {
        let b = r.build.as_str();
        let (_, build) = ngfxe_catalogue::CATALOGUE
            .build(b)
            .ok_or_else(|| fail(format!("{b}: not registered")))?;
        let pins = build.pins.ok_or_else(|| fail(format!("{b}: no pins")))?;
        let key = key_of_record(r, pins);
        let json = serde_json::to_string(&key.recipe).map_err(fail)?;
        // `null` where the pins name no product file
        let spelled = match &r.pm {
            Some(pm) => format!("\"pm\":\"{pm}\""),
            None => String::from("\"pm\":null"),
        };
        c.ok(
            &format!("{b}: the key spells its product file as it did ({json})"),
            json.contains(&spelled),
        )?;
        seen.extend(r.die().map(str::to_owned));
        // the same build without a product file (every reference build has one)
        let id = format!("{b}-bare");
        // a build whose pins name no product file has one die: `<build>-bare` is its reference recipe
        if build.laid_without_product_file() {
            c.eq(
                &format!("{id}: the build's one die, laid without a product file"),
                library::recipe(&id)
                    .map(|x| (x.die().map(str::to_owned), x.build, x.pm))
                    .map(|(d, b, pm)| (b, pm, d)),
                Some((r.build.clone(), None, r.die().map(str::to_owned))),
            )?;
            continue;
        }
        let Some(bare) = library::recipe(&id) else {
            c.ok(
                &format!("{b}: no recipe without a product file (its package rule lays none)"),
                !reference.contains(&b),
            )?;
            continue;
        };
        let bare_key = key_of_record(&bare, pins);
        c.eq(&format!("{id}: its name"), bare.build.as_str(), id.as_str())?;
        c.eq(
            &format!("{id}: no product file, the MCU decrypted from the package"),
            (bare.pm.clone(), bare.corpus_mcu.clone()),
            (None, None),
        )?;
        c.eq(
            &format!("{id}: its key's inputs are the installer alone"),
            bare_key.inputs.keys().cloned().collect::<Vec<_>>(),
            vec!["installer".to_owned()],
        )?;
        c.ok(
            &format!("{id}: its key says pm null"),
            serde_json::to_string(&bare_key.recipe)
                .map_err(fail)?
                .contains("\"pm\":null"),
        )?;
        c.ok(
            &format!("{id}: another key than its build's"),
            bare_key.digest() != key.digest(),
        )?;
        c.eq(
            &format!("{id}: its digest of record is pinned"),
            bare.die(),
            build.bare_die(),
        )?;
        if r.die().is_some() {
            c.ok(
                &format!("{id}: another die than its build's reference"),
                bare.die().is_some() && bare.die() != r.die(),
            )?;
        }
        seen.extend(bare.die().map(str::to_owned));
    }
    let n = seen.len();
    seen.sort();
    seen.dedup();
    c.eq("the dies of record, all different", seen.len(), n)?;
    c.ok(
        &format!("the reference set's twelve among them ({n})"),
        n >= 2 * reference.len(),
    )?;
    c.finish()
}

/// Each recipe's pinned die is the golden shards' `_dies` entry (`tests/golden/scenarios/`). A registered build nobody
/// verified has a recipe but no pinned die and no goldens (`Trust::Unverified`), so no entry either. A family's own
/// builds (`tests/scenarios/<family>/`) are made by name only, so no recipe of the list is theirs: where this program
/// has the family, the recipe of the name pins the entry's die.
pub(super) fn dies_are_the_goldens() -> Result<(), Failed> {
    let mut c = Checks::new("dies");
    let repo = ngfxe_testkit::corpus::repo_root();
    let mut dies = ngfxe_scenarios::shards::load_repo(&repo).map_err(fail)?.dies;
    for (family, own) in ngfxe_tests::scn::families().map_err(fail)? {
        if ngfxe_catalogue::CATALOGUE.families.iter().any(|f| f.name == family) {
            for (build, die) in dies.iter().filter(|(build, _)| own.build(build).is_some()) {
                c.eq(
                    &format!("{build}: the die of its recipe by name"),
                    library::recipe(build).as_ref().and_then(BuildRecipe::die),
                    Some(die.as_str()),
                )?;
            }
        }
        dies.retain(|build, _| own.build(build).is_none());
    }
    c.eq("builds", dies.len(), all().iter().filter(|r| r.die().is_some()).count())?;
    for r in all() {
        c.eq(
            &format!("{}: the die", r.build),
            dies.get(&r.build).map(String::as_str),
            r.die(),
        )?;
    }
    c.finish()
}

/// `ngfxe run`'s parse of a stage's recorded command line (`--firmware IMAGE`, `--flag value`), respelled as
/// `--flag=value` with the image positional.
fn run_options(args: &[&str]) -> Result<ngfxe_emu_proto::options::SessionOptions, Failed> {
    let mut native = vec![String::from("ngfxe run")];
    let mut image = None;
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        let takes = ngfxe_args::native::takes_value(a) == Some(true);
        match (a, takes) {
            ("--firmware", _) => image = it.next().map(|v| (*v).to_owned()),
            (_, true) => {
                let v = it.next().ok_or_else(|| fail(format!("{a} needs a value")))?;
                native.push(format!("{a}={v}"));
            }
            _ => native.push(a.to_owned()),
        }
    }
    if let Some(img) = image {
        native.extend([String::from("--"), img]);
    }
    ngfxe_args::native::parse_run(&native).map_err(|e| fail(format!("ngfxe run refuses {native:?}: {e}")))
}

/// Holds the options `ngfxe run` parses from `args` equal to `want`.
#[inline(never)]
fn same(
    c: &mut Checks,
    what: &str,
    args: &[&str],
    want: fn() -> ngfxe_emu_proto::options::SessionOptions,
) -> Result<(), Failed> {
    let got = Box::new(run_options(args)?);
    c.eq(what, got, Box::new(want()))
}

fn stage_a_options() -> ngfxe_emu_proto::options::SessionOptions {
    dct4::stage_a(dct4::send_at(dct4::BEFORE_EXTRACT_MS), Some(dct4::PMM_BASE))
}

/// The store's base for a die laid without a product file whose package rule makes a record: where the writer puts
/// it on the RM-37 builds [C:run].
const RULE_STORE_BASE: u32 = 0x01FF_0000;

/// Stage A of a die laid with a package rule's record: the store at `RULE_STORE_BASE`.
fn stage_a_rule_store_options() -> ngfxe_emu_proto::options::SessionOptions {
    dct4::stage_a(dct4::send_at(dct4::BEFORE_EXTRACT_MS), Some(RULE_STORE_BASE))
}

/// Stage A of a die laid without a product file and with no such rule: no store.
fn stage_a_no_store_options() -> ngfxe_emu_proto::options::SessionOptions {
    dct4::stage_a(dct4::send_at(dct4::BEFORE_EXTRACT_MS), None)
}

/// Each stage's session options are what `ngfxe run` parses from the stage's recorded command line, the media named as
/// the factory names them.
pub(super) fn options_are_the_recorded_lines() -> Result<(), Failed> {
    let mut c = Checks::new("options");
    same(
        &mut c,
        "stage A",
        &[
            "--firmware",
            names::MCU,
            "--ppm",
            names::UCP,
            "--pmm",
            names::PMM,
            "--irq-deliver",
            "--steps",
            "2000000000",
            "--fbus-send",
            "130000000:6D:00010044",
            "--fbus-until",
            "6D:45:20M",
            "--nor-out",
            names::STAGE_A,
        ],
        stage_a_options,
    )?;
    // a die laid without a product file: the rule's record at the writer's base, or no --pmm
    same(
        &mut c,
        "stage A, the package rule's store",
        &[
            "--firmware",
            names::MCU,
            "--ppm",
            names::UCP,
            "--pmm",
            names::PMM,
            "--pmm-base",
            "0x01FF0000",
            "--irq-deliver",
            "--steps",
            "2000000000",
            "--fbus-send",
            "130000000:6D:00010044",
            "--fbus-until",
            "6D:45:20M",
            "--nor-out",
            names::STAGE_A,
        ],
        stage_a_rule_store_options,
    )?;
    same(
        &mut c,
        "stage A, no store",
        &[
            "--firmware",
            names::MCU,
            "--ppm",
            names::UCP,
            "--irq-deliver",
            "--steps",
            "2000000000",
            "--fbus-send",
            "130000000:6D:00010044",
            "--fbus-until",
            "6D:45:20M",
            "--nor-out",
            names::STAGE_A,
        ],
        stage_a_no_store_options,
    )?;
    same(
        &mut c,
        "FINAL",
        &[
            "--flash",
            names::STAGE_A,
            "--ppm",
            names::PPM,
            "--steps",
            "0",
            "--nor-out",
            names::LAID,
        ],
        dct4::final_lay,
    )?;
    same(
        &mut c,
        "stage C",
        &[
            "--flash",
            names::LAID,
            "--net",
            "off",
            "--steps",
            "1500000000",
            "--fbus-send",
            "900000000:43:00010001000000000002",
            "--fbus-send",
            "1100000000:15:000100050000",
            "--nor-out",
            names::FINAL,
        ],
        dct4::stage_c,
    )?;
    c.finish()
}
