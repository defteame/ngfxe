// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 S40 procedure laid by its containers' areas (`dct4-areas`): the S40 lay's three stages
//! ([`crate::procedure::dct4`]) for a package whose containers give the die another layout. On the 5140 the window is
//! `0x01800000..=0x019AFFFF` (its language and content packs' erase area) and the permanent memory starts at
//! `0x019B0000` (its MCU container's), 320 KiB below where the S40 lay puts it \[C:run\]. The S40 lay erases its 2 MiB
//! window at stage A and at FINAL, which on such a die also erases the first 320 KiB of the permanent memory: the store
//! the factory laid and the files stage A extracted \[D\]. Here every laying follows the layout.
//!
//! | Stage | What | Here |
//! |---|---|---|
//! | the inputs | the S40 lay's (the MCU image, the UCP and PPM windows, the store the recipe lays), with the MCU container's and the language pack's erase areas | [`crate::inputs`] |
//! | the layout | the image's own window with the containers' areas ([`layout`]) | `ngfxe_fw_facade::die::DieLayout` |
//! | A | the laying: the MCU at the flash base, the store at its writer's base, the UCP in the layout's window; then the S40 lay's stage A booted from that die on the recipe's board, named ([`stage_a`]); the FileManager check | `ngfxe_fw_facade::die::lay`; [`crate::procedure::dct4::stage_a`] |
//! | FINAL | stage A's die with the layout's window erased and the language pack laid, no run | `ngfxe_fw_facade::die::lay` |
//! | C | the S40 lay's stage C on the recipe's board, named | [`crate::procedure::dct4::stage_c`] |
//!
//! The recipe's key names the procedure and its revision ([`REVISION`]), so a change to this lay moves only its dies.

use ngfxe_desc::{ImageRole, ProcedureId};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_fw_facade::die::{DieLayout, Nor, Placed, Spec};

use super::dct4;
use crate::error::{FactoryError, Stage};
use crate::host::Host;
use crate::inputs::{Files, Inputs, Pmm, len32};
use crate::make::{self, A, Options, Say, Stages};
use crate::recipe::BuildRecipe;
use crate::stamp::{Final, Key, LayStamp, Stamp};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-areas");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the phone booted, its first boot extracting the content pack; the recipe the
/// registered build's.
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: crate::FACTORY_REV,
    boots: true,
    content: Some(ImageRole::Ucp),
    product_file: true,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: None,
};

/// This procedure's own media names, among the factory's `work/` files (the S40 lay's `dct4::names` name the rest).
pub mod names {
    /// Stage A's die as laid, before the first boot.
    pub const LAID_A: &str = "laidA.nor";
}

/// The die's layout for `inp` on `nor`: the image's own (its header's window) with the containers' erase areas, the
/// window's (the language pack's container, holding the larger of the two windows) and the permanent memory's (the MCU
/// container's).
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs, in the layout's words: a language pack laid elsewhere than the image's
/// window, a window its container's areas do not hold, areas that overlap; a language pack with no container.
pub fn layout(inp: &Inputs, nor: Nor) -> Result<DieLayout, FactoryError> {
    let Some(window) = &inp.ppm_at else {
        return Err(FactoryError::failed(
            Stage::Inputs,
            "the procedure dct4-areas lays by its containers' areas: the language pack has no container",
        ));
    };
    let window = Placed {
        base: window.base,
        len: len32(&inp.ppm).max(len32(&inp.ucp)),
        areas: &window.areas,
    };
    inp.layout(nor, Some(window), None)
}

/// The S40 lay's stage A options ([`crate::procedure::dct4::stage_a`]), booted from the die the layout laid
/// (`--flash laidA.nor`, nothing laid by the session) on `board`, named (a build no product lists resolves to no board
/// by its identity).
#[must_use]
pub fn stage_a(send_at: u64, board: &str) -> SessionOptions {
    let mut o = dct4::stage_a(send_at, None);
    o.media.image = Some(ImageSource::Flash(HostPath::from(names::LAID_A)));
    o.media.ppm = None;
    o.media.pmm = None;
    o.board.id = Some(String::from(board));
    o
}

/// Stage A booted from `laid`, the die the layout laid (SHA-256 `laid_sha256`), on the recipe's board ([`stage_a`]);
/// then the S40 lay's FileManager check.
#[inline(never)]
fn run_stage_a(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    inp: &Inputs,
    laid: &[u8],
    laid_sha256: String,
    say: &mut Say<'_>,
) -> Result<A, FactoryError> {
    let send_at = dct4::send_at(inp.before_extract_ms);
    make::stage_a_run(
        r,
        host,
        opts,
        inp,
        (send_at, laid_sha256),
        make::with_dsp(stage_a(send_at, r.board.id), r),
        SessionInputs {
            image: Some(Ok(laid.to_vec())),
            // no landmark set: the factory's runs take no --signatures
            builtin_signatures: false,
            ..SessionInputs::default()
        },
        say,
    )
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
    make::check_cancel(host, Stage::StageA)?;
    let nor = make::nor(r)?;
    let layout = layout(&inp, nor)?;
    make::check_store_base(r, &inp, layout.pmm.base)?;
    // stage A's die: the MCU, the store at its writer's base, the UCP in the layout's window
    let spec = Spec::firmware(dct4::names::MCU, &inp.mcu)
        .with_ppm(dct4::names::UCP, &inp.ucp)
        .with_layout(layout);
    let spec = match &inp.pmm {
        Some(Pmm { flat, base }) => spec.with_pmm(dct4::names::PMM, flat).with_pmm_base(*base),
        None => spec,
    };
    let laid_a = ngfxe_fw_facade::die::lay("factory", nor, &spec)
        .map_err(|e| FactoryError::failed(Stage::StageA, format!("the laying refused: {e}")))?
        .die;
    let lay = LayStamp {
        procedure: make::lay_label(PROCEDURE, REVISION),
        window: format!("{} (containers)", make::area_text(layout.window)),
        content: String::new(),
        pmm_area: format!("{} (containers)", make::area_text(layout.pmm)),
        sha256: sha256_hex(&laid_a).to_string(),
    };
    say.line(format!(
        "layout: the window {}, the permanent memory's area {} (procedure {})",
        lay.window, lay.pmm_area, lay.procedure
    ));
    let a = run_stage_a(r, host, opts, &inp, &laid_a, lay.sha256.clone(), &mut say)?;
    make::check_cancel(host, Stage::Final)?;
    let laid = ngfxe_fw_facade::die::lay(
        "factory",
        nor,
        &Spec::flash(dct4::names::STAGE_A, &a.die)
            .with_ppm(dct4::names::PPM, &inp.ppm)
            .with_layout(layout),
    )
    .map_err(|e| FactoryError::failed(Stage::Final, format!("the laying refused: {e}")))?
    .die;
    make::check_cancel(host, Stage::StageC)?;
    let c = make::stage_c(
        r,
        host,
        opts,
        dct4::stage_c_on(r.board.id),
        (&laid, make::Store::Pmm),
        a.profile.clone(),
        &mut say,
    )?;
    if opts.keep_work {
        make::keep_inputs(host, b, &inp, dct4::names::UCP)?;
        make::write(host, &make::work(b, names::LAID_A), &laid_a)?;
        make::write(host, &make::work(b, dct4::names::STAGE_A), &a.die)?;
        make::write(host, &make::work(b, dct4::names::LAID), &laid)?;
    }
    let die_sha = sha256_hex(&c.die).to_string();
    let golden = make::say_die(r, &die_sha, &[], &mut say);
    let stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(lay),
            stage_a: Some(a.stamp(&inp)),
            final_lay: Some(Final {
                sha256: sha256_hex(&laid).to_string(),
            }),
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

    /// The 5140 3.17's containers' areas (addresses only \[C\]) give its layout: the window to `0x019AFFFF`, the
    /// permanent memory from `0x019B0000` to `0x01FEFFFF`; a language pack with no container is refused.
    #[test]
    fn the_layout_is_the_image_s_window_and_the_containers_areas() {
        let mut mcu = vec![0xFFu8; 0x2000];
        mcu[0x8C..0x90].copy_from_slice(&0x0180_0000u32.to_be_bytes());
        mcu[0xFC..0x100].copy_from_slice(&0x0100_1FFFu32.to_be_bytes());
        let window = vec![(0x0180_0000, 0x019A_FFFF)];
        let inp = Inputs {
            mcu,
            mcu_how: McuHow::Corpus,
            mcu_areas: vec![
                (0x0100_0000, 0x0100_FFFF),
                (0x0101_0000, 0x017F_FFFF),
                (0x0180_0000, 0x019A_FFFF),
                (0x019B_0000, 0x01FE_FFFF),
            ],
            ucp: vec![0x5A; 0x000E_4675],
            content_image: None,
            ppm: vec![0x5A; 0x0014_6AB0],
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: Some(At {
                base: 0x0180_0000,
                areas: window,
            }),
            ucp_at: None,
            nai: None,
            pmm: None,
            before_extract_ms: 0,
            before_extract_from: String::new(),
        };
        let l = layout(&inp, Nor::DCT4).unwrap();
        assert_eq!((l.window.base, l.window.bytes), (0x0180_0000, 0x001B_0000));
        assert_eq!(l.content, None);
        assert_eq!((l.pmm.base, l.pmm.bytes), (0x019B_0000, 0x0064_0000));
        let none = Inputs { ppm_at: None, ..inp };
        assert!(
            layout(&none, Nor::DCT4)
                .unwrap_err()
                .to_string()
                .contains("has no container")
        );
    }

    /// Stage A boots the die the layout laid, on the board named, and lays nothing itself.
    #[test]
    fn stage_a_boots_the_laid_die_on_the_board() {
        let o = stage_a(130_000_000, "b-1");
        assert!(matches!(o.media.image, Some(ImageSource::Flash(ref p)) if *p == HostPath::from(names::LAID_A)));
        assert_eq!((o.media.ppm.is_none(), o.media.pmm.is_none()), (true, true));
        assert_eq!(o.board.id.as_deref(), Some("b-1"));
        assert_eq!(o.run.steps, dct4::STAGE_A_STEPS);
    }
}
