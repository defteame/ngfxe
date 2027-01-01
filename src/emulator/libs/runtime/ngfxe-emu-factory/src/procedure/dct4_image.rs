// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 image procedure (`dct4-image`): the die of a package whose content is a content image (the later
//! packages', the 3220's first), beside the S40 procedure ([`crate::procedure::dct4`]).
//!
//! | Stage | What | Here |
//! |---|---|---|
//! | the inputs | the MCU image, the language pack's window with its container's base and erase areas, the content image flattened with its base and areas, the MCU container's areas; the store the recipe lays (a product file's records, or the records the factory makes) | [`crate::inputs`] |
//! | the lay | one laying, no run: the MCU at the flash base, the store at its writer's base, the window where the image's header and its container put it, the content image at its own address; the layout is read from the image and the containers ([`layout`]: `ngfxe_fw_write::layout::DieLayout`), with no constant per product | `ngfxe_fw_facade::die::lay` with the layout |
//! | C — the factory set, the switch-off | the S40 procedure's stage C, its options and its checks, on the recipe's board named: `--flash laid.nor --board <board> --net off --steps 1500000000 --fbus-send 900000000:43:00010001000000000002 --fbus-send 1100000000:15:000100050000 --nor-out final.nor` | [`crate::procedure::dct4::stage_c`] |
//!
//! No first boot extracts the content. The content image holds the FileManager's pages and its FAT volume already laid
//! out (on the 3220: the volume's pages at `0x01A40000..=0x01BEFFFF`, category 3's pages from `0x01D00000`, the rest of
//! its area erased \[C:run\]), so the S40 procedure's stage A, extraction and FileManager check have nothing to do, and
//! FINAL's window is laid with the rest. The package's `.ini` still states `BeforeExtractDelay` and
//! `ContentExtractingTimeOut` (the 3220's `rh_37.ini`) \[C:fw\]; whether Phoenix sends the extraction to such a phone,
//! and what the phone answers, is \[U\].
//!
//! The recipe's key names the procedure and its revision ([`REVISION`]), so a change to this lay moves only its dies.
//! The cache's directory (`r<FACTORY_REV>`) and a published image's pair use the factory's revision
//! ([`crate::revision_of_record`]).

use ngfxe_desc::{ImageRole, ProcedureId};
use ngfxe_digest::sha256_hex;
use ngfxe_fw_facade::die::{DieLayout, Nor, Placed, Spec};

use super::dct4;
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{Files, Inputs, Pmm, len32};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::BuildRecipe;
use crate::stamp::{Key, LayStamp, Stamp};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-image");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted for the factory set, the content image laid at its own address;
/// the recipe the registered build's.
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: crate::FACTORY_REV,
    boots: true,
    content: Some(ImageRole::ContentImage),
    product_file: true,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: None,
};

/// The lay's own media names, among the factory's `work/` files.
pub mod names {
    /// The content image, flattened.
    pub const CONTENT: &str = "content.img";
}

/// The die's layout for `inp` on `nor`: the image's own (its header's window) with the containers' erase areas, the
/// window's, the content image's and the permanent memory's.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, in the layout's words: a language pack laid elsewhere than the image's
/// window, a content image outside its areas, areas that overlap; a content image the inputs lack.
pub fn layout(inp: &Inputs, nor: Nor) -> Result<DieLayout, FactoryError> {
    let Some(content) = &inp.content_image else {
        return Err(FactoryError::failed(
            Stage::Inputs,
            "the procedure dct4-image lays a content image: the recipe names none",
        ));
    };
    let window = inp.ppm_at.as_ref().map(|w| Placed {
        base: w.base,
        len: len32(&inp.ppm),
        areas: &w.areas,
    });
    let content = Placed {
        base: content.base,
        len: len32(&inp.ucp),
        areas: &content.areas,
    };
    inp.layout(nor, window, Some(content))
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
    let t0 = host.now_ms();
    let b = r.build.as_str();
    let mut say = Say::new(host, b);
    make::check_cancel(host, Stage::Inputs)?;
    let inp = make::inputs(r, files, &mut say)?;
    make::check_cancel(host, Stage::Lay)?;
    let nor = make::nor(r)?;
    let layout = layout(&inp, nor)?;
    // the layout's area: the 3220's category 2, 0x01E60000, where its 3220.pm's store starts [C:run]
    make::check_store_base(r, &inp, layout.pmm.base)?;
    let content = inp.content_image.as_ref().map_or(0, |c| c.base);
    let spec = Spec::firmware(dct4::names::MCU, &inp.mcu)
        .with_ppm(dct4::names::PPM, &inp.ppm)
        .with_content(names::CONTENT, &inp.ucp, content)
        .with_layout(layout);
    let spec = match &inp.pmm {
        Some(Pmm { flat, base }) => spec.with_pmm(dct4::names::PMM, flat).with_pmm_base(*base),
        None => spec,
    };
    let laid = ngfxe_fw_facade::die::lay("factory", nor, &spec)
        .map_err(|e| FactoryError::failed(Stage::Lay, format!("the laying refused: {e}")))?;
    let lay = LayStamp {
        procedure: make::lay_label(PROCEDURE, REVISION),
        window: make::placed_text(layout.window, layout.window_basis),
        content: laid.content.as_ref().map_or_else(String::new, |c| {
            format!("0x{:08X} + {} in {}", c.base, c.len, make::area_text(c.area))
        }),
        pmm_area: make::placed_text(layout.pmm, layout.pmm_basis),
        sha256: sha256_hex(&laid.die).to_string(),
    };
    say.line(format!(
        "lay: the language pack at {}, the content image at {}, the permanent memory's area {} (procedure {})",
        lay.window, lay.content, lay.pmm_area, lay.procedure
    ));
    say.progress(Progress::Laid);
    let laid_die = laid.die;
    make::check_cancel(host, Stage::StageC)?;
    let c = make::stage_c(
        r,
        host,
        opts,
        dct4::stage_c_on(r.board.id),
        (&laid_die, make::Store::Pmm),
        None,
        &mut say,
    )?;
    if opts.keep_work {
        make::keep_inputs(host, b, &inp, names::CONTENT)?;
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

    /// The 3220 06.22's containers' areas (addresses only \[C\]) give its layout; a recipe of this procedure without a
    /// content image is refused.
    #[test]
    fn the_layout_is_the_image_s_and_its_containers() {
        let mut mcu = vec![0xFFu8; 0x2000];
        mcu[0x8C..0x90].copy_from_slice(&0x0182_0000u32.to_be_bytes());
        mcu[0xFC..0x100].copy_from_slice(&0x0100_1FFFu32.to_be_bytes());
        let inp = Inputs {
            mcu,
            mcu_how: McuHow::Corpus,
            mcu_areas: vec![(0x0100_0000, 0x0181_FFFF), (0x01E6_0000, 0x01FD_FFFF)],
            ucp: vec![0x5A; 0x0037_0000],
            content_image: Some(At {
                base: 0x01A4_0000,
                areas: vec![(0x01A4_0000, 0x01E5_FFFF)],
            }),
            ppm: vec![0x5A; 0x0018_07D4],
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: Some(At {
                base: 0x0182_0000,
                areas: vec![(0x0182_0000, 0x01A3_FFFF)],
            }),
            ucp_at: None,
            nai: None,
            pmm: None,
            before_extract_ms: 0,
            before_extract_from: String::new(),
        };
        let l = layout(&inp, Nor::DCT4).unwrap();
        assert_eq!((l.window.base, l.window.bytes), (0x0182_0000, 0x0022_0000));
        assert_eq!(l.content.map(|a| (a.base, a.bytes)), Some((0x01A4_0000, 0x0042_0000)));
        assert_eq!((l.pmm.base, l.pmm.bytes), (0x01E6_0000, 0x0018_0000));
        let none = Inputs {
            content_image: None,
            ..inp
        };
        assert!(
            layout(&none, Nor::DCT4)
                .unwrap_err()
                .to_string()
                .contains("lays a content image")
        );
    }
}
