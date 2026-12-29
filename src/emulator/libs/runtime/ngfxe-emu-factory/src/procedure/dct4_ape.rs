// SPDX-License-Identifier: MPL-2.0

//! The lay of a phone with an application engine (`dct4-ape`, the 9500's): a DCT-4 modem whose NOR holds its image
//! alone, beside an engine that starts from a DiskOnChip. Both are laid from the phone's package; what writes the
//! DiskOnChip is not in it.
//!
//! The package's flashing steps \[C:fw: the product's flashing file, `RA_2.ini`, and the product codes' files\], and
//! where each is done:
//!
//! | Step | The package | Here |
//! |---|---|---|
//! | 1 | the full factory set, ordered before the flashing (`FactorySetLevel=0`, `FactorySetEnabledBeforeFlash`) | not done (row `ngfxe-emu-factory::engine-first-start`) |
//! | 2 | the modem's image (the product code's `[Flashing] ImageFile`) | deciphered, its checksum closed, and laid at its own address, the start of the board's NOR; behind it, in the modem's permanent memory, the records the package rule makes (`PackageRule::made`); the rest of the NOR is erased |
//! | 3 | the engine's core, its variant and its user disk (`[ProductInfo] AdspSwId`, `AdspCpId`, `AdspCp2Id`), written by the chip maker's flash loader, which the flashing tool brings | written by that loader itself, run by the emulated engine alone with its chip erased (`ngfxe_emu_session::chip`): the 9300's packages hold the 9500's too, and the package rule names one (`PackageRule::loader`) |
//! | 4 | the product code's restore: its product profile | not done (the same row) |
//!
//! **The DiskOnChip is the loader's own work.** Its translation layer, its spare areas and its block tables are written
//! by no code of ngfxe's, and two lays of the same files give the same chip. A command of the loader's that the chip's
//! model does not carry fails the lay.
//!
//! The die is the modem's NOR (`final.nor`) and the engine's DiskOnChip beside it (`final.nand`, the chip's file,
//! `docs/formats/diskonchip.md`). The phone was never started, so its first start is its person's: it is a bring-up die, never published.

use ngfxe_desc::{Build, ImageRole, ProcedureId, Product};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::chip::{ChipFiles, LaidChip, lay_chip};
use ngfxe_fw_core::Limits;
use ngfxe_fw_facade::die::Nor;
use ngfxe_fw_facade::phoenix::FlashFile;

use super::dct4::{BEFORE_EXTRACT_MS, names};
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{self, Files, Inputs, Members, Pmm};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::{self, BuildRecipe, Library, Trust, installers};
use crate::stamp::{BringupStamp, Key, LayStamp, Stamp, fingerprint};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-ape");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: nothing booted, no content and no product file laid; its dies keyed by its own
/// revision and made by name only ([`recipe`]).
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: REVISION,
    boots: false,
    content: None,
    product_file: false,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: Some(recipe),
};

/// What a die of this procedure leaves out, as its stamp names it.
pub const LACKS: &str = "no factory set, no product profile and no first start: the phone was never switched on";

/// The package's steps the procedure leaves out, a known-limitations row (`cargo xtask check-debt` reads it).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "engine-first-start",
    rung: Rung::L0,
    target: Rung::L1,
}];

/// The recipe of the registered `build` of `product`: its package's modem image and engine files, by its pins, and the
/// package its flash loader is taken from. `None` for a build of another procedure, one without pins, or a rule that
/// names no loader.
#[must_use]
pub fn recipe(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let pins = build.pins?;
    let designator = build.mcu_designator()?;
    let (_, rule) = product.package_of(build)?;
    if rule.procedure != PROCEDURE {
        return None;
    }
    let (installer, variant_installer) = installers(pins, lib);
    Some(BuildRecipe {
        build: String::from(build.id),
        title: String::from(build.title),
        product: String::from(designator),
        firmware: ngfxe_catalogue::support::firmware_text(build)?,
        installer,
        variant_installer,
        loader: Some(recipe::loader(rule, pins, lib)?),
        dpc: pins.container.map(String::from),
        // the modem's image, decrypted from the package
        mcu: String::from(pins.member(ImageRole::Mcu)?),
        corpus_mcu: None,
        // the modem has neither: the language and the content are the engine's
        ucp: String::new(),
        ppm: String::new(),
        nai: None,
        pm: None,
        sw_type: None,
        // laid in the modem's permanent memory with its image
        made: rule.made.value().unwrap_or_default(),
        // nothing is started, so nothing is written through the phone
        settings: &[],
        first_start: &[],
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        dsp: DspChoice::Lle,
        procedure: PROCEDURE,
        variant: None,
    })
}

/// The engine's part of a package: the flash loader's file, and the files it writes, in their order.
struct Engine {
    loader: Vec<u8>,
    area: (u32, u32),
    files: Vec<(String, Vec<u8>)>,
}

impl Engine {
    /// Its files, each with its size and SHA-256.
    fn words(&self) -> String {
        let one = |(name, bytes): &(String, Vec<u8>)| {
            let f = fingerprint(bytes);
            format!("{name} ({} bytes, SHA-256 {})", f.size, f.sha256)
        };
        self.files.iter().map(one).collect::<Vec<_>>().join(", ")
    }
}

/// `r`'s inputs: the modem's image, linked at the flash address `base`, the store of the records its rule makes, for
/// the board's own flash, and the engine's part.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, naming the file: one that is not in the package, an image whose checksum
/// does not close, that is linked elsewhere or that does not take the records on the board's flash, a loader that is
/// not the pinned one.
fn gather(r: &BuildRecipe, files: &Files, base: u32) -> Result<(Inputs, Engine), FactoryError> {
    let members = Members::open(r, files, false)?;
    let limits = Limits::default();
    let file = members.member(&r.mcu)?;
    let areas = FlashFile::parse(file.clone(), &limits)
        .map_err(|e| FactoryError::failed(Stage::Inputs, format!("{}: {e}", r.mcu)))?
        .erase_areas();
    let main = inputs::main_image(r, None, || Ok(file), &limits, Some(base))?;
    let Some(l) = &r.loader else {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!("{}: its recipe names no flash loader", r.build),
        ));
    };
    let written = l
        .files
        .iter()
        .map(|m| members.member(m).map(|b| (m.clone(), b)))
        .collect::<Result<Vec<_>, _>>()?;
    let engine = Engine {
        loader: inputs::loader(r, files)?,
        area: (l.pin.area.image, l.pin.area.raw),
        files: written,
    };
    let sectors =
        ngfxe_catalogue::media::flash_sectors(r.board).map_err(|why| FactoryError::failed(Stage::Inputs, why))?;
    let pmm = inputs::store(r, &main.plain, None, sectors)?;
    let inp = Inputs {
        mcu: main.plain,
        mcu_how: main.how,
        mcu_areas: areas,
        ucp: Vec::new(),
        content_image: None,
        ppm: Vec::new(),
        pack_files: (fingerprint(&[]), fingerprint(&[])),
        ppm_at: None,
        ucp_at: None,
        nai: None,
        pmm,
        before_extract_ms: BEFORE_EXTRACT_MS,
        before_extract_from: String::from("default"),
    };
    Ok((inp, engine))
}

/// The engine's DiskOnChip, written by its loader; the host's word to stop ends it after the loader's current block.
fn lay_engine(r: &BuildRecipe, host: &dyn Host, e: &Engine) -> Result<LaidChip, FactoryError> {
    let files: Vec<&[u8]> = e.files.iter().map(|(_, b)| b.as_slice()).collect();
    let what = ChipFiles {
        loader: &e.loader,
        area: e.area,
        files: &files,
    };
    let chip = lay_chip(r.board, &what, &mut |_, _| !host.cancelled())
        .map_err(|why| FactoryError::failed(Stage::Lay, why))?
        .ok_or_else(|| FactoryError::failed(Stage::Lay, make::CANCELLED))?;
    if chip.unmodelled != 0 {
        return Err(FactoryError::failed(
            Stage::Lay,
            format!(
                "the flash loader gave the DiskOnChip {} command(s) its model does not carry",
                chip.unmodelled
            ),
        ));
    }
    Ok(chip)
}

/// The modem's NOR, `nor`, erased but for its image from the start and the store behind it.
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: an image larger than the NOR, a store outside it or over the image.
fn lay_modem(r: &BuildRecipe, inp: &Inputs, nor: Nor) -> Result<Vec<u8>, FactoryError> {
    let failed = |why: String| FactoryError::failed(Stage::Lay, why);
    let mut die = vec![0xFF; nor.size as usize];
    let Some((image, rest)) = die.split_at_mut_checked(inp.mcu.len()) else {
        return Err(failed(format!(
            "{}: {} bytes on a NOR of {}",
            r.mcu,
            inp.mcu.len(),
            nor.size
        )));
    };
    image.copy_from_slice(&inp.mcu);
    if let Some(p) = &inp.pmm {
        let at = (p.base as usize)
            .checked_sub(nor.base as usize)
            .and_then(|off| off.checked_sub(inp.mcu.len()))
            .and_then(|from| rest.get_mut(from..from.checked_add(p.flat.len())?))
            .ok_or_else(|| {
                failed(format!(
                    "the permanent memory's {} is not behind the image on the NOR",
                    store_text(p)
                ))
            })?;
        at.copy_from_slice(&p.flat);
    }
    Ok(die)
}

/// Where a store lies, as the lay's stamp and its log line say it.
fn store_text(p: &Pmm) -> String {
    format!("0x{:08X} + {}", p.base, p.flat.len())
}

/// How the procedure makes a die ([`crate::ensure`]'s): the modem's image and its records on its NOR, the engine's
/// files on its DiskOnChip.
///
/// # Errors
/// As [`gather`]'s, [`lay_modem`]'s and [`lay_engine`]'s; a cancelled build, at its next step.
pub(crate) fn build(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: &Files,
    key: Key,
) -> Result<Box<Stamp>, FactoryError> {
    let t0 = host.now_ms();
    let b = r.build.as_str();
    let mut say = Say::new(host, b);
    make::check_cancel(host, Stage::Inputs)?;
    let nor = make::nor(r)?;
    say.line(format!("inputs: {} (no product file)", r.installers_text()));
    say.progress(Progress::Inputs);
    let (inp, engine) = gather(r, files, nor.base)?;
    if opts.keep_work {
        make::keep_mcu(host, b, &inp)?;
    }
    make::check_cancel(host, Stage::Lay)?;
    let die = lay_modem(r, &inp, nor)?;
    let pmm_area = inp.pmm.as_ref().map(store_text).unwrap_or_default();
    say.line(format!(
        "lay: the modem's image, 0x{:08X} + {}, on its NOR; {} made record(s) in its permanent memory, {}; the \
         engine's {} on its DiskOnChip, by the chip's own loader",
        nor.base,
        inp.mcu.len(),
        r.made.len(),
        if pmm_area.is_empty() { "none laid" } else { &pmm_area },
        engine
            .files
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    ));
    let chip = lay_engine(r, host, &engine)?;
    let other = fingerprint(&chip.file);
    say.line(format!(
        "lay: {}: {} (SHA-256), {} pages programmed and {} blocks erased in {} ms of the phone's",
        chip.slot, other.sha256, chip.programs, chip.erases, chip.ms
    ));
    say.progress(Progress::Laid);
    let die_sha = sha256_hex(&die).to_string();
    let golden = make::say_die(r, &die_sha, &mut say);
    let others = [(chip.slot, chip.file)];
    let mut stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(LayStamp {
                procedure: make::lay_label(PROCEDURE, REVISION),
                window: String::from("none"),
                content: engine.words(),
                pmm_area,
                sha256: die_sha,
            }),
            stage_a: None,
            final_lay: None,
            bringup: Some(BringupStamp {
                lacks: String::from(LACKS),
                nand: String::from("the engine's files, as the chip's own loader writes them"),
            }),
        },
        None,
        &die,
        golden,
        host,
        t0,
    );
    stamp.die.media = make::media_stamps(&others);
    if opts.keep_work {
        make::write(host, &make::work(b, names::LAID), &die)?;
    }
    make::finish(host, b, &say, &die, &others, None, stamp)
}

#[cfg(test)]
mod tests {
    use ngfxe_catalogue::CATALOGUE;

    use super::*;
    use crate::recipe::NoLibrary;

    /// The procedure's answers: a die of two media made by name, never booted, so never published.
    #[test]
    fn the_procedure_s_answers() {
        let p = crate::procedure::procedure(PROCEDURE).expect("its row");
        assert_eq!(
            (p.boots, p.content, p.product_file, p.by_name.is_some()),
            (false, None, false, true)
        );
        assert_eq!(p.of_record, REVISION);
    }

    /// Every registered build of the procedure has a recipe that names its engine's files in the order they are written
    /// and the loader's package, no pack and no product file; a build of another procedure has none here.
    #[test]
    fn a_registered_build_s_recipe_names_the_engine_s_files_and_the_loader_s_package() {
        let mut found = 0;
        for (p, b) in CATALOGUE.builds() {
            let own = p.package_of(b).is_some_and(|(_, rule)| rule.procedure == PROCEDURE);
            let r = recipe(p, b, &NoLibrary);
            assert_eq!(r.is_some(), own, "{}", b.id);
            let Some(r) = r else { continue };
            found += 1;
            let l = r.loader.as_ref().expect("its loader");
            assert!(!l.installer.is_empty() && l.files.len() == 3, "{}: {:?}", b.id, l.files);
            assert_eq!((r.ucp.as_str(), r.ppm.as_str(), &r.pm), ("", "", &None), "{}", b.id);
            assert!(r.key_fields().loader.is_some(), "{}", b.id);
            // the records its rule makes, which its key names
            let made = p
                .package_of(b)
                .and_then(|(_, rule)| rule.made.value())
                .unwrap_or_default();
            assert_eq!(
                (r.made.len(), r.key_fields().made.is_some()),
                (made.len(), !made.is_empty()),
                "{}",
                b.id
            );
            assert_eq!(make::nor(&r).map(|n| n.size), Ok(4 << 20), "{}", b.id);
        }
        assert!(found > 0, "a build of the procedure");
    }

    /// The modem's NOR holds its image from the start and the store at its own address, erased between and behind; a
    /// store that does not lie behind the image on the NOR is refused, and so is an image larger than the NOR.
    #[test]
    fn the_store_lies_behind_the_modem_s_image() {
        let (p, b) = CATALOGUE
            .builds()
            .find(|(p, b)| p.package_of(b).is_some_and(|(_, rule)| rule.procedure == PROCEDURE))
            .expect("a build of the procedure");
        let r = recipe(p, b, &NoLibrary).expect("its recipe");
        let nor = Nor {
            base: 0x0100_0000,
            size: 0x100,
        };
        let inp = |mcu: usize, pmm: Option<(u32, usize)>| Inputs {
            mcu: vec![0x11; mcu],
            mcu_how: inputs::McuHow::Corpus,
            mcu_areas: Vec::new(),
            ucp: Vec::new(),
            content_image: None,
            ppm: Vec::new(),
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: None,
            ucp_at: None,
            nai: None,
            pmm: pmm.map(|(base, len)| Pmm {
                flat: vec![0x22; len],
                base,
            }),
            before_extract_ms: 0,
            before_extract_from: String::new(),
        };
        let die = lay_modem(&r, &inp(0x40, Some((0x0100_00C0, 0x20))), nor).expect("the lay");
        let want = [vec![0x11; 0x40], vec![0xFF; 0x80], vec![0x22; 0x20], vec![0xFF; 0x20]].concat();
        assert_eq!(die, want);
        assert_eq!(lay_modem(&r, &inp(0x100, None), nor), Ok(vec![0x11; 0x100]));
        for (mcu, pmm) in [
            (0x101, None),
            (0x40, Some((0x0100_003F, 1))),
            (0x40, Some((0x0100_00F0, 0x11))),
            (0x40, Some((0x00FF_FFFF, 1))),
        ] {
            assert!(lay_modem(&r, &inp(mcu, pmm), nor).is_err(), "{mcu:x} {pmm:x?}");
        }
    }
}
