// SPDX-License-Identifier: MPL-2.0

//! The early packages' procedure (`dct4-ppm`): the die of a package that holds a main image and language packs, and no
//! content (the 8310's first), beside the S40 procedure ([`crate::procedure::dct4`]).
//!
//! | Stage | What | Here |
//! |---|---|---|
//! | the inputs | the MCU image with its container's areas; the language pack's window with its container's base and areas, deciphered with the image's own key where the image's header has the phone read it enciphered; the store the recipe lays, if any | [`crate::inputs`] |
//! | the lay | one laying, no run: the MCU at the flash base, the window where the pack's container puts it, the rest of the NOR erased; the layout is read from the image and the containers ([`layout`]: `ngfxe_fw_write::layout::DieLayout::of_package`), with no constant per product | `ngfxe_fw_facade::die::lay` with the layout |
//! | C — the factory set, the switch-off | the S40 procedure's stage C, its options and its checks, on the recipe's board named | [`crate::procedure::dct4::stage_c`] |
//!
//! Such a phone keeps no file system: its type file names no content, and the pictures, tones and games are in the main
//! image. Nothing is extracted, so there is no stage A and no second lay. Its own first start, stage C's, formats the
//! permanent memory, which the flashing leaves erased. A product file is refused: the store's writer lays the later
//! phones' form.
//!
//! The Series 30 packages are laid the same way, with another stage C ([`crate::procedure::dct4_s30`]): `build_with`
//! is the part both share.
//!
//! The recipe's key names the procedure and its revision ([`REVISION`]), so a change to this lay moves only its dies.
//! The cache's directory (`r<FACTORY_REV>`) and a published image's pair use the factory's revision
//! ([`crate::revision_of_record`]): the last stage is the S40 procedure's, and a change to it moves these dies too.

use ngfxe_desc::ProcedureId;
use ngfxe_digest::sha256_hex;
use ngfxe_fw_facade::die::{ContainerAreas, DieLayout, Nor, Placed, Spec};

use super::dct4;
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{Files, Inputs, Pmm, len32};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::BuildRecipe;
use crate::stamp::{Key, LayStamp, Stamp};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-ppm");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted for the factory set, no content and no product file laid; the
/// recipe the registered build's.
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: crate::FACTORY_REV,
    boots: true,
    content: None,
    product_file: false,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: None,
};

/// The die's layout for `inp` on `nor`: the window where the language pack's container lays it, with its erase area,
/// and the permanent memory's area from the MCU's container.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, in the layout's words: a pack outside its container's areas, areas that
/// overlap; a pack that the header has read in the clear, laid elsewhere than the header's window.
pub fn layout(inp: &Inputs, nor: Nor) -> Result<DieLayout, FactoryError> {
    let areas = ContainerAreas {
        mcu: &inp.mcu_areas,
        window: inp.ppm_at.as_ref().map(|w| Placed {
            base: w.base,
            len: len32(&inp.ppm),
            areas: &w.areas,
        }),
        // the NAI file, where the recipe lays one, at its own address as a content image is
        content: inp.nai.as_ref().map(|(bytes, at)| Placed {
            base: at.base,
            len: len32(bytes),
            areas: &at.areas,
        }),
    };
    DieLayout::of_package(&inp.mcu, nor, &areas)
        .map_err(|e| FactoryError::failed(Stage::Inputs, format!("the layout: {e}")))
}

/// Makes the die of `r` by this procedure and writes it, its work files and its stamp to the cache.
#[inline(never)]
pub(crate) fn build(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: Files,
    key: Key,
) -> Result<Box<Stamp>, FactoryError> {
    build_with(r, host, opts, files, key, (PROCEDURE, REVISION), |laid, store, say| {
        make::stage_c(r, host, opts, dct4::stage_c_on(r.board.id), (laid, store), None, say)
    })
}

/// Makes the die of `r` by the procedure `id` of the revision `revision`, whose stage C is `stage_c` (run on the laid
/// die, with the older store of the permanent memory's area for ngfxe's own settings: these phones keep it
/// \[C:run: the 8310's, the 2300's and the 1600's dies\]): the inputs, the lay, stage C, then the cache.
#[inline(never)]
pub(crate) fn build_with(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    files: Files,
    key: Key,
    (id, revision): (ProcedureId, u32),
    stage_c: impl FnOnce(&[u8], make::Store, &mut Say<'_>) -> Result<make::C, FactoryError>,
) -> Result<Box<Stamp>, FactoryError> {
    let t0 = host.now_ms();
    let b = r.build.as_str();
    let mut say = Say::new(host, b);
    make::check_cancel(host, Stage::Inputs)?;
    if r.pm.is_some() {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!("{b}: the {} is built without a product file: one was given", r.product),
        ));
    }
    let inp = make::inputs(r, files, &mut say)?;
    make::check_cancel(host, Stage::Lay)?;
    let nor = make::nor(r)?;
    let layout = layout(&inp, nor)?;
    make::check_store_base(r, &inp, layout.pmm.base)?;
    let spec = Spec::firmware(dct4::names::MCU, &inp.mcu)
        .with_ppm(dct4::names::PPM, &inp.ppm)
        .with_layout(layout);
    let spec = match &inp.pmm {
        Some(Pmm { flat, base }) => spec.with_pmm(dct4::names::PMM, flat).with_pmm_base(*base),
        None => spec,
    };
    let spec = match &inp.nai {
        Some((bytes, at)) => spec.with_content(dct4::names::NAI, bytes, at.base),
        None => spec,
    };
    let laid = ngfxe_fw_facade::die::lay("factory", nor, &spec)
        .map_err(|e| FactoryError::failed(Stage::Lay, format!("the laying refused: {e}")))?;
    let lay = LayStamp {
        procedure: make::lay_label(id, revision),
        window: make::placed_text(layout.window, layout.window_basis),
        content: String::new(),
        pmm_area: make::placed_text(layout.pmm, layout.pmm_basis),
        sha256: sha256_hex(&laid.die).to_string(),
    };
    say.line(format!(
        "lay: the language pack at {}, the permanent memory's area {} (procedure {})",
        lay.window, lay.pmm_area, lay.procedure
    ));
    if let Some((bytes, at)) = &inp.nai {
        say.line(format!("lay: the NAI file, {} bytes at 0x{:08X}", bytes.len(), at.base));
    }
    say.progress(Progress::Laid);
    let laid_die = laid.die;
    make::check_cancel(host, Stage::StageC)?;
    let c = stage_c(&laid_die, make::Store::Pmmcat(layout.pmm), &mut say)?;
    if opts.keep_work {
        make::keep_packs(host, b, &inp)?;
        make::write(host, &make::work(b, dct4::names::LAID), &laid_die)?;
    }
    let die_sha = sha256_hex(&c.die).to_string();
    let golden = make::say_die(r, &die_sha, &[], &mut say);
    let stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(lay),
            stage_a: None,
            final_lay: None,
            bringup: None,
        },
        Some(&c),
        &c.die,
        golden,
        host,
        t0,
    );
    make::finish(host, b, &say, &c.die, &[], c.profile.as_deref(), stamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{At, McuHow};
    use crate::stamp::fingerprint;

    /// The 8310 06.20's containers' areas (addresses only \[C\]) on its 8 MiB NOR: the window where the pack's container
    /// puts it, below the header's clear range, and the permanent memory above it.
    #[test]
    fn the_layout_is_the_containers() {
        let mut mcu = vec![0xFFu8; 0x2000];
        mcu[0x8C..0x90].copy_from_slice(&0x0167_0000u32.to_be_bytes());
        mcu[0x90..0x94].copy_from_slice(&0x0180_0000u32.to_be_bytes());
        mcu[0xFC..0x100].copy_from_slice(&0x0100_1FFFu32.to_be_bytes());
        let inp = Inputs {
            mcu,
            mcu_how: McuHow::Corpus,
            mcu_areas: vec![
                (0x0100_0000, 0x0100_FFFF),
                (0x0101_0000, 0x0157_FFFF),
                (0x0167_0000, 0x017E_FFFF),
            ],
            ucp: Vec::new(),
            content_image: None,
            ppm: vec![0x5A; 0x000D_FD24],
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: Some(At {
                base: 0x0158_0000,
                areas: vec![(0x0158_0000, 0x0166_FFFF)],
            }),
            ucp_at: None,
            nai: None,
            pmm: None,
            before_extract_ms: 0,
            before_extract_from: String::new(),
        };
        let nor = Nor {
            base: 0x0100_0000,
            size: 0x0080_0000,
        };
        let l = layout(&inp, nor).unwrap();
        assert_eq!((l.window.base, l.window.bytes), (0x0158_0000, 0x000F_0000));
        assert_eq!(l.content, None);
        assert_eq!((l.pmm.base, l.pmm.bytes), (0x0167_0000, 0x0018_0000));
        // a NAI file lies where its container puts it, in its own area, beside the pack's and the store's
        let with_nai = Inputs {
            mcu_areas: vec![
                (0x0100_0000, 0x0100_FFFF),
                (0x0101_0000, 0x0157_FFFF),
                (0x0167_0000, 0x016F_FFFF),
            ],
            nai: Some((
                vec![0x4C; 0x0002_2818],
                At {
                    base: 0x0170_0000,
                    areas: vec![(0x0170_0000, 0x017F_FFFF)],
                },
            )),
            ..inp.clone()
        };
        let n = layout(&with_nai, nor).unwrap();
        assert_eq!(n.window, l.window);
        let content = n.content.expect("the NAI file's area");
        assert_eq!((content.base, content.bytes), (0x0170_0000, 0x0010_0000));
        // a pack larger than its container's area
        let large = Inputs {
            ppm: vec![0x5A; 0x000F_0001],
            ..inp
        };
        assert!(
            layout(&large, nor)
                .unwrap_err()
                .to_string()
                .contains("the layout: no erase area")
        );
    }
}
