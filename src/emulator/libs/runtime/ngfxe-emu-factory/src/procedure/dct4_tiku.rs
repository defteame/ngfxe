// SPDX-License-Identifier: MPL-2.0

//! The TIKU procedure (`dct4-tiku`): the die of a TIKU build (the 6230's) for its bring-up. A bring-up die is never
//! published: its stamp says what it is ([`crate::stamp::BringupStamp`]), and `ngfxe factory publish` refuses it.
//!
//! | Lay | What | Here |
//! |---|---|---|
//! | the raw lay | the decrypted MCU image at the NOR's start, where its header's window puts it, every other NOR byte erased; the NAND left blank, to the node | `ngfxe_emu_session::open::tiku::raw`, which the session's opener also uses |
//! | the bring-up lay (this procedure's die) | the raw lay and the language pack at its build's window, laid statically: `0x940000` on 05.x, `0x900000` on 3.x, where the pack's own container lays it, past the MCU image and outside every area the MCU's container erases | [`lay`] |
//!
//! A bring-up die lacks the phone's first boot: the content pack is neither flashed nor unpacked, the NAND is not
//! formatted, no factory set is sent and the phone's own storage in the NOR (from `0xB60000`) is left erased. So
//! nothing boots while the die is made: no session and no DSP run. The language pack is what the power-up's PPM test
//! and the idle screen's texts need; the rest is not on the way to the idle screen \[D\].
//!
//! Its recipe ([`recipe`]) is a registered build's whose package rule names this procedure. It is made by name only
//! (`ngfxe factory build <build>` and `publish`), never among the reference recipes ([`crate::recipes`]). Its key
//! names the procedure and its revision ([`REVISION`]), no content (`ucp` empty), no product file, no store and no
//! DSP, so a change to this lay moves only its dies.

use ngfxe_desc::{Build, ImageRole, ProcedureId, Product};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::open::tiku::{DieBoard, ImageFlag, raw};
use ngfxe_fw_facade::die::Nor;

use super::dct4;
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{Files, Inputs};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::{BuildRecipe, Library, Root, Trust, located};
use crate::stamp::{BringupStamp, Key, LayStamp, Stamp};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-tiku");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// What the bring-up lay lacks, as the stamp says it.
pub const LACKS: &str = "no first boot: the content pack neither flashed nor unpacked, the NAND not formatted, no \
                         factory set, the phone's own storage in the NOR left erased";

/// The NAND, as the stamp says it.
pub const NAND: &str = "blank, left to the node";

/// The bring-up recipe of `product`'s `build`, its files where `lib` keeps them; `None` for a build without pins or an
/// MCU version, a product whose pairing reads no package, or a package rule that names another procedure.
#[must_use]
pub fn recipe(product: &'static Product, build: &'static Build, lib: &dyn Library) -> Option<BuildRecipe> {
    let pins = build.pins?;
    let designator = build.mcu_designator()?;
    let (_, rule) = product.package_of(build)?;
    if rule.procedure != PROCEDURE {
        return None;
    }
    Some(BuildRecipe {
        build: String::from(build.id),
        title: format!("{} (bring-up)", build.title),
        product: String::from(designator),
        firmware: ngfxe_catalogue::support::version_text(build.mcu_version()?),
        installer: located(lib, &pins.package.digest, Root::Firmwares)
            .unwrap_or_else(|| String::from(pins.package.name)),
        dpc: pins.container.map(String::from),
        mcu: String::from(pins.member(ImageRole::Mcu)?),
        // the MCU decrypted from the package, so the installer alone makes the die
        corpus_mcu: None,
        ucp: String::new(),
        ppm: String::from(pins.member(ImageRole::Ppm)?),
        pm: None,
        sw_type: None,
        made: &[],
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        // nothing runs while the die is made
        dsp: DspChoice::Null,
        procedure: PROCEDURE,
        variant: None,
    })
}

/// A bring-up die, laid.
#[derive(Clone, PartialEq, Eq)]
pub struct Laid {
    /// The NOR's bytes.
    pub die: Vec<u8>,
    /// Where the MCU image lies: its base and its length.
    pub mcu: (u32, u32),
    /// Where the language pack lies: its base and its length.
    pub window: (u32, u32),
    /// The pack's area: its container's erase area that holds it (inclusive ends).
    pub area: (u32, u32),
}

impl core::fmt::Debug for Laid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Laid")
            .field("die", &format_args!("[{} bytes]", self.die.len()))
            .field("mcu", &self.mcu)
            .field("window", &self.window)
            .field("area", &self.area)
            .finish()
    }
}

/// The bring-up lay: `inp`'s MCU image by the raw lay on `nor` (board `board`), then its language pack at the base its
/// container gives.
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: the raw lay's refusals; a language pack its container places nowhere, off the
/// NOR, outside its own erase areas, over the MCU image or in an area the MCU's container erases.
pub fn lay(inp: &Inputs, nor: Nor, board: &str) -> Result<Laid, FactoryError> {
    let failed = |why: String| FactoryError::failed(Stage::Lay, why);
    let die_board = DieBoard { id: board, nor };
    let mut die = raw(dct4::names::MCU, &inp.mcu, ImageFlag::Firmware, &die_board)
        .map_err(|e| failed(format!("the raw lay refused: {e}")))?
        .die;
    let mcu_len = u32::try_from(inp.mcu.len()).unwrap_or(u32::MAX);
    let Some(at) = &inp.ppm_at else {
        return Err(failed(String::from(
            "the language pack's container places it nowhere: a bring-up die lays it where its container does",
        )));
    };
    let len = u32::try_from(inp.ppm.len()).unwrap_or(u32::MAX);
    let end = u64::from(at.base) + u64::from(len);
    let nor_end = u64::from(nor.base) + u64::from(nor.size);
    if at.base < nor.base || end > nor_end {
        return Err(failed(format!(
            "the language pack, 0x{:08X} + {len}, is off the NOR (0x{:08X} + {})",
            at.base, nor.base, nor.size
        )));
    }
    let Some(area) = at
        .areas
        .iter()
        .copied()
        .find(|(lo, hi)| *lo <= at.base && end <= u64::from(*hi) + 1)
    else {
        return Err(failed(format!(
            "the language pack, 0x{:08X} + {len}, lies outside its container's erase areas",
            at.base
        )));
    };
    if u64::from(area.0) < u64::from(nor.base) + u64::from(mcu_len) {
        return Err(failed(format!(
            "the language pack's area 0x{:08X}..=0x{:08X} begins inside the MCU image (0x{:08X} + {mcu_len})",
            area.0, area.1, nor.base
        )));
    }
    if let Some((lo, hi)) = inp.mcu_areas.iter().find(|(lo, hi)| *lo <= area.1 && area.0 <= *hi) {
        return Err(failed(format!(
            "the language pack's area 0x{:08X}..=0x{:08X} overlaps 0x{lo:08X}..=0x{hi:08X}, which the MCU's container \
             erases",
            area.0, area.1
        )));
    }
    let from = (at.base - nor.base) as usize;
    let Some(dst) = die.get_mut(from..from.saturating_add(inp.ppm.len())) else {
        return Err(failed(String::from("the language pack does not fit the die")));
    };
    dst.copy_from_slice(&inp.ppm);
    Ok(Laid {
        die,
        mcu: (nor.base, mcu_len),
        window: (at.base, len),
        area,
    })
}

/// Makes the die of `r` by the bring-up lay, no stage run, and writes it, its work files and its bring-up stamp to the
/// cache.
#[inline(never)]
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
    let inp = make::inputs(r, files, &mut say)?;
    make::check_cancel(host, Stage::Lay)?;
    let laid = lay(&inp, make::nor(r)?, r.board.id)?;
    let lay = LayStamp {
        procedure: make::lay_label(PROCEDURE, REVISION),
        window: format!(
            "0x{:08X} + {} in 0x{:08X}..=0x{:08X} (containers)",
            laid.window.0, laid.window.1, laid.area.0, laid.area.1
        ),
        content: String::new(),
        pmm_area: String::new(),
        sha256: sha256_hex(&laid.die).to_string(),
    };
    say.line(format!(
        "lay: the MCU image at 0x{:08X} + {}, the language pack at {} (procedure {}); a bring-up die: {}; the NAND {}",
        laid.mcu.0, laid.mcu.1, lay.window, lay.procedure, LACKS, NAND
    ));
    say.progress(Progress::Laid);
    // the lay lays no content and no store: the MCU image and the language pack are what it keeps
    if opts.keep_work {
        make::keep_mcu(host, b, &inp)?;
        make::write(host, &make::work(b, dct4::names::PPM), &inp.ppm)?;
    }
    let die_sha = sha256_hex(&laid.die).to_string();
    let golden = make::say_die(r, &die_sha, &mut say);
    let stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(lay),
            stage_a: None,
            final_lay: None,
            bringup: Some(BringupStamp {
                lacks: String::from(LACKS),
                nand: String::from(NAND),
            }),
        },
        None,
        &laid.die,
        golden,
        host,
        t0,
    );
    make::finish(host, b, &say, &laid.die, None, stamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{At, McuHow};
    use crate::stamp::fingerprint;

    const NOR: Nor = Nor {
        base: 0,
        size: 0x0100_0000,
    };

    /// Toy inputs shaped as 05.50's: an MCU image of `0x93BC48` bytes with its four erase areas, the language pack's
    /// container at `0x940000` erasing `0x940000..=0xB3FFFF` \[C:fw: the containers' areas, addresses only\].
    fn toy() -> Inputs {
        Inputs {
            mcu: vec![0x5A; 0x0093_BC48],
            mcu_how: McuHow::Corpus,
            mcu_areas: vec![
                (0, 0xFFFF),
                (0x1_0000, 0x7F_FFFF),
                (0x80_0000, 0x93_FFFF),
                (0xB6_0000, 0xFE_FFFF),
            ],
            ucp: Vec::new(),
            content_image: None,
            ppm: vec![0xA5; 0x0018_00E4],
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: Some(At {
                base: 0x0094_0000,
                areas: vec![(0x0094_0000, 0x00B3_FFFF)],
            }),
            pmm: None,
            before_extract_ms: 0,
            before_extract_from: String::new(),
        }
    }

    /// The toy recipe's die: the MCU image at 0, the language pack at its window, every other byte erased.
    #[test]
    fn the_bring_up_die_holds_the_image_and_the_pack_where_their_containers_put_them() {
        let inp = toy();
        let l = lay(&inp, NOR, "toy").unwrap();
        assert_eq!(
            (l.mcu, l.window, l.area),
            ((0, 0x0093_BC48), (0x0094_0000, 0x0018_00E4), (0x0094_0000, 0x00B3_FFFF))
        );
        assert_eq!(l.die.len(), 0x0100_0000);
        assert_eq!(&l.die[..0x0093_BC48], &inp.mcu[..]);
        assert!(l.die[0x0093_BC48..0x0094_0000].iter().all(|b| *b == 0xFF));
        assert_eq!(&l.die[0x0094_0000..0x0094_0000 + 0x0018_00E4], &inp.ppm[..]);
        assert!(l.die[0x0094_0000 + 0x0018_00E4..].iter().all(|b| *b == 0xFF));
    }

    /// A 3.x-shaped build's window, `0x900000`, past its shorter image: the pack's place is its container's.
    #[test]
    fn the_window_is_the_build_s_own() {
        let mut inp = toy();
        inp.mcu.truncate(0x008F_D820);
        inp.mcu_areas = vec![
            (0, 0xFFFF),
            (0x1_0000, 0x7F_FFFF),
            (0x80_0000, 0x8F_FFFF),
            (0xB2_0000, 0xFE_FFFF),
        ];
        inp.ppm_at = Some(At {
            base: 0x0090_0000,
            areas: vec![(0x0090_0000, 0x00AF_FFFF)],
        });
        let l = lay(&inp, NOR, "toy").unwrap();
        assert_eq!(l.window.0, 0x0090_0000);
        assert_eq!(&l.die[0x0090_0000..0x0090_0000 + inp.ppm.len()], &inp.ppm[..]);
    }

    /// A pack placed nowhere, off the NOR, outside its own areas, over the image or in the MCU's areas is refused.
    #[test]
    fn a_pack_out_of_its_place_is_refused() {
        let why = |inp: &Inputs| lay(inp, NOR, "toy").unwrap_err().to_string();
        let mut inp = toy();
        inp.ppm_at = None;
        assert!(why(&inp).contains("places it nowhere"), "{}", why(&inp));
        let mut inp = toy();
        inp.ppm_at = Some(At {
            base: 0x00FF_0000,
            areas: vec![(0x00FF_0000, 0x011E_FFFF)],
        });
        assert!(why(&inp).contains("off the NOR"), "{}", why(&inp));
        let mut inp = toy();
        inp.ppm_at = Some(At {
            base: 0x0094_0000,
            areas: vec![(0x0094_0000, 0x0094_FFFF)],
        });
        assert!(
            why(&inp).contains("outside its container's erase areas"),
            "{}",
            why(&inp)
        );
        let mut inp = toy();
        inp.ppm_at = Some(At {
            base: 0x0090_0000,
            areas: vec![(0x0090_0000, 0x00AF_FFFF)],
        });
        assert!(why(&inp).contains("begins inside the MCU image"), "{}", why(&inp));
        let mut inp = toy();
        inp.mcu_areas.push((0x00A0_0000, 0x00A0_FFFF));
        assert!(why(&inp).contains("which the MCU's container erases"), "{}", why(&inp));
    }

    fn leak<T>(v: T) -> &'static T {
        Box::leak(Box::new(v))
    }

    /// A registered build whose package rule names this procedure has a bring-up recipe: its pins' package, container
    /// and members, no product file, content or store, its MCU decrypted from its package, nothing run. A build without
    /// pins or of another procedure has none.
    #[test]
    fn a_build_of_the_procedure_has_a_bring_up_recipe() {
        use ngfxe_desc::{FirmwarePairing, PackageRule};
        let (p, b) = ngfxe_catalogue::CATALOGUE.builds().next().expect("a registered build");
        assert!(recipe(p, b, &crate::NoLibrary).is_none(), "another procedure");
        let (pairing, rule) = p.package_of(b).expect("its package rule");
        let rule: &'static PackageRule = leak(PackageRule {
            procedure: PROCEDURE,
            ..*rule
        });
        let pairing: &'static FirmwarePairing = leak(FirmwarePairing {
            package: Some(rule),
            ..*pairing
        });
        let product: &'static Product = leak(Product {
            pairings: core::slice::from_ref(pairing),
            ..*p
        });
        let pins = b.pins.expect("its pins");
        let r = recipe(product, b, &crate::NoLibrary).expect("its recipe");
        assert_eq!(
            (
                r.build.as_str(),
                r.installer.as_str(),
                r.dpc.as_deref(),
                Some(r.mcu.as_str()),
                Some(r.ppm.as_str()),
                r.ucp.as_str()
            ),
            (
                b.id,
                pins.package.name,
                pins.container,
                pins.member(ImageRole::Mcu),
                pins.member(ImageRole::Ppm),
                ""
            )
        );
        assert_eq!(
            (&r.pm, &r.corpus_mcu, r.procedure, &r.dsp, r.board.id),
            (&None, &None, PROCEDURE, &DspChoice::Null, pins.board.id)
        );
        let k = r.key_fields();
        assert_eq!(
            (k.procedure.map(|p| (p.id, p.revision)), k.pm, k.ucp),
            (Some((String::from(PROCEDURE.0), REVISION)), None, String::new())
        );
        let pinless: &'static Build = leak(Build { pins: None, ..*b });
        assert!(recipe(product, pinless, &crate::NoLibrary).is_none(), "no pins");
    }
}
