// SPDX-License-Identifier: MPL-2.0

//! The TIKU procedure (`dct4-tiku`): the die of a TIKU build (the 6230's), made by the package's own first boot on the
//! running phone, both DSPs on their own code. The die is two media: the NOR (`final.nor`) and the NAND beside it
//! (`final.nand`, the board's slot `<node>.nand`).
//!
//! The package's flashing steps \[C:fw: the product's flashing file, `RH_12.ini`\], and where each is done:
//!
//! | Step | The package | Here |
//! |---|---|---|
//! | 1 | the MCU file, its four erase areas | the raw lay (`ngfxe_emu_session::open::tiku::raw`): the decrypted MCU image at the NOR's start, every other byte erased |
//! | 2 | the NAND formatted (`NandFormatEnabled`, only for a phone whose earlier software is older than `FormatIfOlderThan`) | a new die's NAND is erased, and the phone formats an erased NAND itself at its first start \[C:run\] |
//! | 3 | the content pack into the window; the phone extracts it (`BeforeExtractDelay`, `ContentExtractingTimeOut`) | [`lay_content`], then stage A: `--flash laidA.nor --steps <delay + timeout> --fbus-send <delay>:6D:00010044 --fbus-until 6D:45:20M --nor-out stageA.nor`, the NAND laid erased; the content's files then found in what the phone wrote (`ngfxe_fw_facade::fm::in_media`) |
//! | 4 | the language pack over the window | FINAL ([`final_lay`]): stage A's NOR with the pack's areas erased and the language pack laid, at once |
//! | 5 | the factory defaults (`FactorySetLevel=0`: the full factory set; `FactorySetTimeOut`), then a mode change | stage C's boot ([`stage_c_boot`]): `--flash laid.nor` (its NAND `laid.nand` beside) `--fbus-until 15:C0:0`, the step N the phone announces its NORMAL mode at; then stage C ([`stage_c`]) from the same start: `--steps <N + 530M> --fbus-send <N + 130M>:43:00010001000000000001 --fbus-send <N + 330M>:15:000100050000 --nor-out final.nor`; the phone switched off in place of the mode change |
//! | 6 | the hardware version, which the factory line gives a phone and no package holds | stage C's third send, between the set and the power-off: `--fbus-send <N + 290M>:1B:000100090001490C0000<the board's HWID>00000000`, answered with status 0 |
//! | 7 | the variant's settings through the phone's services (`[Settings]` of the product code's file) | not done; after stage C ngfxe writes two settings of its own on the die (`BuildPins::settings`: a text in the connection sets, Auto-update of date and time On), the others are the firmware's own (`docs/reference/known-limitations.md#the-phones`) |
//!
//! Every point is in the phone's time: a millisecond is 26,000 steps of the 26 MHz board (`dct4::MACHINE_HZ`), and the
//! package's own delays are read where it states them. Where the package states none, the point is read from the
//! machine: stage C's sends follow the phone's own announce, so a slower start moves them with it. Each stage is a
//! session run of the TIKU node, as the S40 lay's are, its checks as code: stage A's answer `0x45` with its result 1,
//! stage C's answers and the phone off.
//!
//! The bring-up lay ([`lay`]: the raw lay and the language pack at its window, nothing booted) is no die of this
//! procedure: the TIKU trials lay it to run the node without the first boot.
//!
//! Its recipe ([`recipe`]) is a registered build's whose package rule names this procedure. It is made by name only
//! (`ngfxe factory build <build>` and `publish`), never among the reference recipes ([`crate::recipes`]). Its key names
//! the procedure and its revision ([`REVISION`]) and the DSPs' own code (`lle`), so a change to this procedure moves
//! only its dies.

use ngfxe_bytes::hex::HexSpaced;
use ngfxe_desc::{Build, ImageRole, ProcedureId, Product};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, FbusScript, FbusSend, FbusUntil, ImageSource, MediaOptions, SessionOptions};
use ngfxe_emu_session::open::tiku::{DieBoard, ImageFlag, raw};
use ngfxe_emu_session::{FbusReceived, SessionInputs};
use ngfxe_fw_facade::die::Nor;

use super::dct4::{self, EXTRACT, EXTRACT_DONE, EXTRACT_GRACE, MTC_POWER_OFF, PN_FILE, PN_MTC, PN_NVD};
use crate::error::{FactoryError, Stage};
use crate::host::{Host, Progress};
use crate::inputs::{At, Files, Inputs};
use crate::make::{self, Options, Say, Stages};
use crate::recipe::{BuildRecipe, Library, Trust, installers};
use crate::stages::{self, Asked, Run, extraction_answer};
use crate::stamp::{Final, Key, LayStamp, StageA, Stamp};

// The full factory set and its answer: the S40 procedure's message, sent with the level *Full*.
pub use super::dct4::{FACTORY_SET_ANSWER, NVD_FACTORY_SET};

/// The procedure's id (a package rule's `procedure`).
pub const PROCEDURE: ProcedureId = ProcedureId("dct4-tiku");

/// The procedure's revision: its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`.
pub const REVISION: u32 = super::revision_of(PROCEDURE);

/// Its row of [`super::PROCEDURES`]: the package's own first boot, its content the content pack; its dies keyed by its
/// own revision and made by name only ([`recipe`]).
pub(crate) const ROW: super::Procedure = super::Procedure {
    id: PROCEDURE,
    revision: REVISION,
    of_record: REVISION,
    boots: true,
    content: Some(ImageRole::Ucp),
    product_file: true,
    without_type_file: ngfxe_fw_facade::package::WithoutTypeFile::Nothing,
    make: build,
    by_name: Some(recipe),
};

/// The stages' media names, the factory's `work/` files (the die does not depend on them).
pub mod names {
    /// Stage A's NOR as laid: the MCU image and the content pack at its window.
    pub const LAID_A: &str = "laidA.nor";
    /// Stage A's NOR as it ended.
    pub const STAGE_A: &str = "stageA.nor";
    /// Stage A's NAND as it ended: formatted, the content extracted into it.
    pub const STAGE_A_NAND: &str = "stageA.nand";
    /// FINAL's NOR: the language pack over the window.
    pub const LAID: &str = "laid.nor";
    /// FINAL's NAND: stage A's, beside it.
    pub const LAID_NAND: &str = "laid.nand";
    /// The die (`ngfxe_emu_proto::factory::DIE`); its NAND is `final.nand` beside it.
    pub const FINAL: &str = super::dct4::names::FINAL;
}

/// A NAND page's data bytes, and its cell in the medium: the data, then 16 spare bytes (the board's NAND adapter's
/// medium, page after page).
const NAND_PAGE: usize = 512;
/// See [`NAND_PAGE`].
const NAND_CELL: usize = NAND_PAGE + 16;

/// The package's `BeforeExtractDelay`: how long after its start the phone is sent the extraction \[C:fw: `RH_12.ini`,
/// 6500 ms\]. Taken where the phone's flash files come without that file.
pub const BEFORE_EXTRACT_MS: u32 = 6500;

/// The package's `ContentExtractingTimeOut`: how long the phone has to answer the extraction \[C:fw: `RH_12.ini`,
/// 90000 ms\].
pub const EXTRACT_TIMEOUT_MS: u32 = 90_000;

/// The message id of the phone's mode announce on PN_MTC (payload byte 3), and its NORMAL mode (byte 4): the boot's
/// `C0 01` \[C:run: 05.50\].
const MODE: (u8, u8) = (0xC0, 0x01);
/// The longest stage C's boot runs for the phone's NORMAL announce: about twice what it takes \[C:run: 05.50\].
pub const BOOT_WITHIN: u64 = 800_000_000;
/// When stage C sends the factory set: five seconds after the phone announces its NORMAL mode, the step its boot reads
/// from the machine ([`stage_c_boot`]), not a fixed step that a slower start would outrun. The phone is at its idle
/// screen by then and answers the set within 6 M steps \[C:run: 05.50's first-boot NAND: the announce at 378.6 M, the
/// answer 5.5 M after the set\].
pub const SET_AFTER_NORMAL: u64 = 130_000_000;
/// When stage C sends the hardware version: past the package's `FactorySetTimeOut`, so that the set is over.
pub const VERSION_AFTER_SET: u64 = 160_000_000;
/// When stage C sends the power-off: after the set, past the package's `FactorySetTimeOut` (6 s, 156 M steps).
pub const OFF_AFTER_SET: u64 = 200_000_000;
/// Stage C's budget past the power-off: the phone is off well before.
pub const OFF_WITHIN: u64 = 200_000_000;

/// PN_PHONE_INFO, the phone's word on itself.
pub const PN_PHONE_INFO: u8 = 0x1B;
/// `INFO_VERSION_WRITE_REQ` with one block, and its answer's message id \[C:fw: 05.50's version service, 0x160492\].
const VERSION_WRITE: [u8; 6] = [0x00, 0x01, 0x00, 0x09, 0x00, 0x01];
/// See [`VERSION_WRITE`].
const VERSION_WRITTEN: u8 = 0x0A;
/// The hardware version's block and its length: four octets of its own, the version's four characters, zeros
/// \[C:fw: the service reads four characters and no other length, 0x15FEEC\].
const HARDWARE: [u8; 4] = [0x49, 0x0C, 0x00, 0x00];

/// Stage C's answer to the hardware version, as the stamp names it.
pub const VERSION_ANSWER: &str = "hardware version: INFO_VERSION_WRITE_RESP, status 0";

/// The message that gives a phone on `board` its hardware version: the board's first HWID, as Nokia's service bulletins
/// name it. `None` for a board whose HWID is unknown or no four characters: its phone then has none, as before.
///
/// A phone without one restarts itself when a PC synchronises with it: it puts the version into its own description
/// without asking whether there is one \[C:run: 05.50, the assertion at 0x000BE06D\].
#[must_use]
pub fn hardware_version(board: &ngfxe_desc::Board) -> Option<Vec<u8>> {
    let hwid = board.hwid.value()?.first.as_bytes();
    (hwid.len() == 4).then(|| [&VERSION_WRITE[..], &HARDWARE, hwid, &[0; 4]].concat())
}

/// The hardware version's answer, held after the run: sent at `at`, written with status 0.
fn version_written(at: u64) -> Asked {
    Asked {
        at,
        msg_type: PN_PHONE_INFO,
        ok: |b| b.get(3) == Some(&VERSION_WRITTEN) && b.get(4) == Some(&0),
        what: VERSION_ANSWER,
    }
}

/// Stage C's two sends for the phone's NORMAL announce at `normal`: the factory set's step and the power-off's.
#[must_use]
pub const fn stage_c_sends(normal: u64) -> (u64, u64) {
    let set = normal + SET_AFTER_NORMAL;
    (set, set + OFF_AFTER_SET)
}

/// The step of the phone's first NORMAL announce among `rx` (PN_MTC `C0 01`, as stage C's check reads it).
#[must_use]
pub fn normal_announce(rx: &[FbusReceived]) -> Option<u64> {
    rx.iter()
        .find(|m| m.ty == PN_MTC && m.bytes.len() > 4 && m.bytes[3] == MODE.0 && m.bytes[4] == MODE.1)
        .map(|m| m.at)
}

/// The step a millisecond of the phone's time is ([`dct4::send_at`]).
#[must_use]
pub const fn at_ms(ms: u32) -> u64 {
    dct4::send_at(ms)
}

/// The recipe of `product`'s `build`, its files where `lib` keeps them; `None` for a build without pins or an MCU
/// version, a product whose pairing reads no package, or a package rule that names another procedure.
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
        firmware: ngfxe_catalogue::support::version_text(build.mcu_version()?),
        installer,
        variant_installer,
        loader: None,
        dpc: pins.container.map(String::from),
        mcu: String::from(pins.member(ImageRole::Mcu)?),
        // the MCU decrypted from the package, so the installer alone makes the die
        corpus_mcu: None,
        ucp: String::from(pins.member(ImageRole::Ucp)?),
        ppm: String::from(pins.member(ImageRole::Ppm)?),
        nai: None,
        pm: None,
        sw_type: None,
        made: &[],
        settings: pins.settings.value().unwrap_or_default(),
        first_start: &[],
        first_desk: None,
        switches_off: false,
        first_use: &[],
        trust: build
            .reference_die()
            .map_or(Trust::Unverified, |d| Trust::Verified(String::from(d))),
        board: pins.board,
        // both DSPs on their own code: no stand-in answers a TIKU DSP
        dsp: DspChoice::Lle,
        procedure: PROCEDURE,
        variant: None,
    })
}

/// A NOR laid at once: the raw lay and a pack at its window.
#[derive(Clone, PartialEq, Eq)]
pub struct Laid {
    /// The NOR's bytes.
    pub die: Vec<u8>,
    /// Where the MCU image lies: its base and its length.
    pub mcu: (u32, u32),
    /// Where the pack lies: its base and its length.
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

/// A span of the NOR: its first byte's address and its length, or (an area) its first and last addresses.
type Span = (u32, u32);

/// A pack (`what`, `bytes`) laid on `die` (the NOR `nor`) where its container `at` lays it, its area erased first, as
/// a flashing tool writes a container over what was there: its base and length, and its area.
///
/// # Errors
/// [`FactoryError::Failed`] at `stage`: a pack its container places nowhere, off the NOR, outside its own erase areas,
/// over the MCU image or in an area the MCU's container erases.
fn place(
    stage: Stage,
    what: &str,
    bytes: &[u8],
    at: Option<&At>,
    inp: &Inputs,
    nor: Nor,
    die: &mut [u8],
) -> Result<(Span, Span), FactoryError> {
    let failed = |why: String| FactoryError::failed(stage, why);
    let mcu_len = u32::try_from(inp.mcu.len()).unwrap_or(u32::MAX);
    let Some(at) = at else {
        return Err(failed(format!(
            "the {what}'s container places it nowhere: it is laid where its container lays it"
        )));
    };
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    let end = u64::from(at.base) + u64::from(len);
    let nor_end = u64::from(nor.base) + u64::from(nor.size);
    if at.base < nor.base || end > nor_end {
        return Err(failed(format!(
            "the {what}, 0x{:08X} + {len}, is off the NOR (0x{:08X} + {})",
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
            "the {what}, 0x{:08X} + {len}, lies outside its container's erase areas",
            at.base
        )));
    };
    if u64::from(area.0) < u64::from(nor.base) + u64::from(mcu_len) {
        return Err(failed(format!(
            "the {what}'s area 0x{:08X}..=0x{:08X} begins inside the MCU image (0x{:08X} + {mcu_len})",
            area.0, area.1, nor.base
        )));
    }
    if let Some((lo, hi)) = inp.mcu_areas.iter().find(|(lo, hi)| *lo <= area.1 && area.0 <= *hi) {
        return Err(failed(format!(
            "the {what}'s area 0x{:08X}..=0x{:08X} overlaps 0x{lo:08X}..=0x{hi:08X}, which the MCU's container erases",
            area.0, area.1
        )));
    }
    let (lo, hi) = ((area.0 - nor.base) as usize, (area.1 - nor.base) as usize);
    let Some(erase) = die.get_mut(lo..=hi) else {
        return Err(failed(format!("the {what}'s area does not fit the die")));
    };
    erase.fill(0xFF);
    let from = (at.base - nor.base) as usize;
    let Some(dst) = die.get_mut(from..from.saturating_add(bytes.len())) else {
        return Err(failed(format!("the {what} does not fit the die")));
    };
    dst.copy_from_slice(bytes);
    Ok(((at.base, len), area))
}

/// The raw lay of `inp`'s MCU image on `nor` (board `board`) with one pack laid over it.
fn raw_with(
    inp: &Inputs,
    nor: Nor,
    board: &str,
    what: &str,
    bytes: &[u8],
    at: Option<&At>,
) -> Result<Laid, FactoryError> {
    let die_board = DieBoard { id: board, nor };
    let mut die = raw(dct4::names::MCU, &inp.mcu, ImageFlag::Firmware, &die_board)
        .map_err(|e| FactoryError::failed(Stage::Lay, format!("the raw lay refused: {e}")))?
        .die;
    let (window, area) = place(Stage::Lay, what, bytes, at, inp, nor, &mut die)?;
    Ok(Laid {
        die,
        mcu: (nor.base, u32::try_from(inp.mcu.len()).unwrap_or(u32::MAX)),
        window,
        area,
    })
}

/// The bring-up lay: `inp`'s MCU image by the raw lay on `nor` (board `board`), then its language pack at the base its
/// container gives; nothing booted, the NAND left to the node. No die of this procedure: what the TIKU trials run the
/// node on without the first boot.
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: the raw lay's refusals; a language pack its container places nowhere, off the
/// NOR, outside its own erase areas, over the MCU image or in an area the MCU's container erases.
pub fn lay(inp: &Inputs, nor: Nor, board: &str) -> Result<Laid, FactoryError> {
    raw_with(inp, nor, board, "language pack", &inp.ppm, inp.ppm_at.as_ref())
}

/// Stage A's NOR (steps 1 and 3): `inp`'s MCU image by the raw lay on `nor` (board `board`), then its content pack at
/// the base its container gives.
///
/// # Errors
/// [`FactoryError::Failed`] at the lay: the raw lay's refusals; a content pack placed as [`lay`] refuses a language
/// pack.
pub fn lay_content(inp: &Inputs, nor: Nor, board: &str) -> Result<Laid, FactoryError> {
    raw_with(inp, nor, board, "content pack", &inp.ucp, inp.ucp_at.as_ref())
}

/// FINAL (step 4): stage A's NOR `stage_a` with the language pack's areas erased and the pack laid, as the flashing
/// tool writes it over the window the content pack was unpacked from.
///
/// # Errors
/// [`FactoryError::Failed`] at FINAL: a language pack placed as [`lay`] refuses it; a die not the NOR's size.
pub fn final_lay(stage_a: &[u8], inp: &Inputs, nor: Nor) -> Result<Laid, FactoryError> {
    if stage_a.len() as u64 != u64::from(nor.size) {
        return Err(FactoryError::failed(
            Stage::Final,
            format!("stage A's die is {} bytes; the NOR is {}", stage_a.len(), nor.size),
        ));
    }
    let mut die = stage_a.to_vec();
    let (window, area) = place(
        Stage::Final,
        "language pack",
        &inp.ppm,
        inp.ppm_at.as_ref(),
        inp,
        nor,
        &mut die,
    )?;
    Ok(Laid {
        die,
        mcu: (nor.base, u32::try_from(inp.mcu.len()).unwrap_or(u32::MAX)),
        window,
        area,
    })
}

fn path(s: &str) -> HostPath {
    HostPath::from(s)
}

/// Stage A's options (steps 2 and 3): stage A's NOR as laid, the NAND erased, the extraction sent at `send_at`, the
/// run stopped [`EXTRACT_GRACE`] after the phone's `0x45`, or at `send_at` plus the package's timeout.
#[must_use]
pub fn stage_a(send_at: u64) -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(path(names::LAID_A))),
            nor_out: Some(path(names::STAGE_A)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.machine.dsp = DspChoice::Lle;
    o.run.steps = send_at + at_ms(EXTRACT_TIMEOUT_MS);
    o.links.fbus_script = Some(FbusScript {
        sends: vec![FbusSend {
            at: send_at,
            msg_type: PN_FILE,
            payload: EXTRACT.to_vec(),
        }],
        until: Some(FbusUntil {
            msg_type: PN_FILE,
            msg_id: EXTRACT_DONE,
            grace: EXTRACT_GRACE,
        }),
        walk: None,
    });
    o
}

/// Stage C's boot (step 5's first run): FINAL's NOR and stage A's NAND started as stage C starts them, nothing sent,
/// the run stopped at the phone's mode announce (PN_MTC `C0`), whose step sets stage C's sends ([`stage_c_sends`]).
#[must_use]
pub fn stage_c_boot() -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(path(names::LAID))),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.machine.dsp = DspChoice::Lle;
    o.run.steps = BOOT_WITHIN;
    o.links.fbus_script = Some(FbusScript {
        sends: Vec::new(),
        until: Some(FbusUntil {
            msg_type: PN_MTC,
            msg_id: MODE.0,
            grace: 0,
        }),
        walk: None,
    });
    o
}

/// Stage C's options (step 5): FINAL's NOR and stage A's NAND, the factory set at the package's level at step `set`
/// ([`stage_c_sends`] of the phone's NORMAL announce), `version` ([`hardware_version`]) after it, then the power-off;
/// the run ends when the phone switches itself off.
#[must_use]
pub fn stage_c(set: u64, version: Option<Vec<u8>>) -> SessionOptions {
    let mut o = SessionOptions {
        media: MediaOptions {
            image: Some(ImageSource::Flash(path(names::LAID))),
            nor_out: Some(path(names::FINAL)),
            ..MediaOptions::default()
        },
        ..SessionOptions::default()
    };
    o.machine.dsp = DspChoice::Lle;
    o.run.steps = set + OFF_AFTER_SET + OFF_WITHIN;
    let mut sends = vec![FbusSend {
        at: set,
        msg_type: PN_NVD,
        payload: NVD_FACTORY_SET.to_vec(),
    }];
    sends.extend(version.map(|payload| FbusSend {
        at: set + VERSION_AFTER_SET,
        msg_type: PN_PHONE_INFO,
        payload,
    }));
    sends.push(FbusSend {
        at: set + OFF_AFTER_SET,
        msg_type: PN_MTC,
        payload: MTC_POWER_OFF.to_vec(),
    });
    o.links.fbus_script = Some(FbusScript {
        sends,
        until: None,
        walk: None,
    });
    o
}

/// The NAND's slot as `board` names it (`<node>.nand`): stage A's, laid erased on purpose (the phone formats it at its
/// first start), as the session lays no die's medium erased unasked.
fn nand_slot(board: &ngfxe_desc::Board) -> Vec<MediaSlot> {
    let nand = ngfxe_desc::media::slot::NAND;
    board
        .nodes
        .iter()
        .find(|n| ngfxe_desc::media::of(n).any(|m| m.name == nand))
        .map(|n| MediaSlot(format!("{}.{nand}", n.id)))
        .into_iter()
        .collect()
}

/// The NAND a run left: its slot as the board names it (`<node>.nand`) and its bytes.
fn nand_of(run: &Run, stage: Stage) -> Result<(&str, &[u8]), FactoryError> {
    run.others
        .iter()
        .find(|(slot, _)| slot.rsplit_once('.').map(|(_, s)| s) == Some(ngfxe_desc::media::slot::NAND))
        .map(|(slot, b)| (slot.as_str(), b.as_slice()))
        .ok_or_else(|| FactoryError::failed(stage, "the session left no NAND"))
}

/// Stage A: the first boot on `laid` (the NOR at `nor_base`) with the NAND erased, the extraction answered, the
/// content found in what the phone wrote (`ngfxe_fw_facade::fm::in_media`: the NOR past the window, the NAND's pages).
fn run_stage_a(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    inp: &Inputs,
    (laid, nor_base): (&Laid, u32),
    say: &mut Say<'_>,
) -> Result<(StageA, Run), FactoryError> {
    let send_at = at_ms(inp.before_extract_ms);
    say.line(format!(
        "stage A: the first boot, the NAND erased; the extraction at step {send_at} (BeforeExtractDelay {} ms, {})",
        inp.before_extract_ms, inp.before_extract_from
    ));
    say.progress(Progress::Extracting);
    let a = stages::run(
        Stage::StageA,
        make::with_dsp(stage_a(send_at), r),
        SessionInputs {
            image: Some(Ok(laid.die.clone())),
            builtin_signatures: false,
            erased: nand_slot(r.board),
            ..SessionInputs::default()
        },
    )?;
    if opts.keep_work {
        make::write(host, &make::work(&r.build, "stageA.log"), a.log().as_bytes())?;
    }
    let (at45, result, answer) = extraction_answer(&a.rx).ok_or_else(|| {
        FactoryError::failed(
            Stage::StageA,
            format!("no 0x45 reply within the package's {EXTRACT_TIMEOUT_MS} ms"),
        )
    })?;
    say.line(format!(
        "stage A: 0x45 at step {at45}, result {result}  ({})",
        HexSpaced(answer)
    ));
    say.progress(Progress::Checked);
    if result != 1 {
        return Err(FactoryError::failed(
            Stage::StageA,
            "the phone reports the extraction FAILED",
        ));
    }
    let (_, nand) = nand_of(&a, Stage::StageA)?;
    // the content held against what the first boot wrote: the NOR past the window, the NAND's pages
    let store = a.die.get((laid.area.1 - nor_base) as usize + 1..).unwrap_or_default();
    let pages: Vec<&[u8]> = nand.chunks(NAND_CELL).filter_map(|c| c.get(..NAND_PAGE)).collect();
    let found = ngfxe_fw_facade::fm::in_media(&inp.ucp, store, &pages)
        .map_err(|e| FactoryError::failed(Stage::Verify, format!("the content pack: {e}")))?;
    say.line(found.summary());
    if !found.ok() {
        return Err(FactoryError::failed(
            Stage::Verify,
            format!(
                "the content is not in the media: {} file(s) missing, the first {}",
                found.missing.len(),
                found.missing.first().map_or("", String::as_str)
            ),
        ));
    }
    let stamp = StageA {
        send_at,
        before_extract_ms: inp.before_extract_ms,
        before_extract_from: inp.before_extract_from.clone(),
        laid_sha256: sha256_hex(&laid.die).to_string(),
        step_0x45: at45,
        result,
        answer: HexSpaced(answer).to_string(),
        steps: a.steps,
        sha256: sha256_hex(&a.die).to_string(),
        files: found.files,
        bytes: found.bytes,
        folders: found.folders,
    };
    say.line(format!(
        "stage A: the NOR {}, the NAND {}",
        stamp.sha256,
        sha256_hex(nand)
    ));
    Ok((stamp, a))
}

/// Stage C's boot ([`stage_c_boot`]) on FINAL's NOR `laid` and stage A's NAND (`media`), warm from stage A's translator
/// profile: the step the phone announces its NORMAL mode at.
fn run_stage_c_boot(
    r: &BuildRecipe,
    laid: &[u8],
    media: Vec<(MediaSlot, ngfxe_emu_session::Input<Vec<u8>>)>,
    warm: Option<Vec<u8>>,
    say: &mut Say<'_>,
) -> Result<u64, FactoryError> {
    let boot = stages::run(
        Stage::StageC,
        make::with_dsp(stage_c_boot(), r),
        SessionInputs {
            image: Some(Ok(laid.to_vec())),
            media,
            builtin_signatures: false,
            dsp_xlat_profile: warm,
            ..SessionInputs::default()
        },
    )?;
    let at = normal_announce(&boot.rx).ok_or_else(|| {
        FactoryError::failed(
            Stage::StageC,
            format!("the phone announced no NORMAL mode within {BOOT_WITHIN} steps"),
        )
    })?;
    say.line(format!("stage C: the phone's boot announced NORMAL mode at step {at}"));
    Ok(at)
}

/// Stage C on FINAL's NOR `laid` and stage A's NAND (`a`'s): its boot to the phone's NORMAL announce
/// ([`run_stage_c_boot`]), then the factory set, the hardware version and the power-off at the steps that announce sets
/// ([`stage_c_sends`]), in a frame of its own (a session's options are large).
#[inline(never)]
fn run_stage_c(
    r: &BuildRecipe,
    host: &dyn Host,
    opts: &Options,
    laid: &[u8],
    a: &Run,
    say: &mut Say<'_>,
) -> Result<make::C, FactoryError> {
    let (slot, nand) = nand_of(a, Stage::StageA)?;
    let media = || vec![(MediaSlot(String::from(slot)), Ok(nand.to_vec()))];
    #[cfg(feature = "tiku")]
    crate::watch::parts(&[told::BOOT]);
    let normal = run_stage_c_boot(r, laid, media(), a.profile.clone(), say)?;
    make::check_cancel(host, Stage::StageC)?;
    let (set, off) = stage_c_sends(normal);
    let version = hardware_version(r.board);
    say.line(match r.board.hwid.value() {
        Some(h) if version.is_some() => format!("stage C: the hardware version {}, the board's", h.first),
        _ => String::from("stage C: no hardware version, the board's HWID unknown"),
    });
    let asked: Vec<Asked> = version
        .iter()
        .map(|_| version_written(set + VERSION_AFTER_SET))
        .collect();
    #[cfg(feature = "tiku")]
    crate::watch::parts(&told::STAGE_C);
    make::stage_c_media(
        r,
        host,
        opts,
        (stage_c(set, version), (set, off), FACTORY_SET_ANSWER, &asked),
        (laid, make::Store::Pmm),
        media(),
        a.profile.clone(),
        say,
    )
}

/// Makes the die of `r` by the first boot and writes it, its NAND, its work files and its stamp to the cache.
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
    // a person's build told by the phone's steps while it lasts (`crate::watch`)
    #[cfg(feature = "tiku")]
    let _watched = crate::watch::watch(host, told::LOADING);
    make::check_cancel(host, Stage::Inputs)?;
    let inp = make::inputs(r, files, &mut say)?;
    make::check_cancel(host, Stage::Lay)?;
    let nor = make::nor(r)?;
    let laid_a = lay_content(&inp, nor, r.board.id)?;
    let lay = LayStamp {
        procedure: make::lay_label(PROCEDURE, REVISION),
        window: format!(
            "0x{:08X} + {} in 0x{:08X}..=0x{:08X} (containers)",
            laid_a.window.0, laid_a.window.1, laid_a.area.0, laid_a.area.1
        ),
        content: format!("the content pack, 0x{:08X} + {}", laid_a.window.0, laid_a.window.1),
        pmm_area: String::new(),
        sha256: sha256_hex(&laid_a.die).to_string(),
    };
    say.line(format!(
        "lay: the MCU image at 0x{:08X} + {}, the content pack at {} (procedure {})",
        laid_a.mcu.0, laid_a.mcu.1, lay.window, lay.procedure
    ));
    if opts.keep_work {
        make::keep_inputs(host, b, &inp, dct4::names::UCP)?;
        make::write(host, &make::work(b, names::LAID_A), &laid_a.die)?;
    }
    make::check_cancel(host, Stage::StageA)?;
    #[cfg(feature = "tiku")]
    crate::watch::parts(&told::stage_a(at_ms(inp.before_extract_ms)));
    let (stage_a, a) = run_stage_a(r, host, opts, &inp, (&laid_a, nor.base), &mut say)?;
    drop(laid_a);
    if opts.keep_work {
        make::write(host, &make::work(b, names::STAGE_A), &a.die)?;
        make::write(host, &make::work(b, names::STAGE_A_NAND), nand_of(&a, Stage::StageA)?.1)?;
    }
    make::check_cancel(host, Stage::Final)?;
    #[cfg(feature = "tiku")]
    crate::watch::parts(&[told::LANGUAGE]);
    let laid = final_lay(&a.die, &inp, nor)?;
    say.line(format!(
        "final: the language pack at 0x{:08X} + {} in 0x{:08X}..=0x{:08X}",
        laid.window.0, laid.window.1, laid.area.0, laid.area.1
    ));
    if opts.keep_work {
        make::write(host, &make::work(b, names::LAID), &laid.die)?;
    }
    make::check_cancel(host, Stage::StageC)?;
    let c = run_stage_c(r, host, opts, &laid.die, &a, &mut say)?;
    let die_sha = sha256_hex(&c.die).to_string();
    let golden = make::say_die(r, &die_sha, &c.others, &mut say);
    let mut stamp = make::stamp(
        r,
        &key,
        &inp,
        Stages {
            lay: Some(lay),
            stage_a: Some(stage_a),
            final_lay: Some(Final {
                sha256: sha256_hex(&laid.die).to_string(),
            }),
            bringup: None,
        },
        Some(&c),
        &c.die,
        golden,
        host,
        t0,
    );
    stamp.die.media = make::media_stamps(&c.others);
    make::finish(host, b, &say, &c.die, &c.others, c.profile.as_deref(), stamp)
}

/// The first boot's parts as a person's build is told them (`crate::watch`): its words for each, and its share of the
/// build by the time it takes, measured on 05.50's makings natively and in a browser. Inside a part it goes by the
/// phone's steps, from 05.50's runs (stage A ends 20 M steps after the phone's `0x45` at 316 M, stage C's boot at the
/// phone's NORMAL announce at 379 M, stage C's run with the phone off 54 M steps after its power-off
/// \[C:run: 05.50\]); a run that goes past them is held short of its part's end until the next begins.
#[cfg(feature = "tiku")]
mod told {
    use super::{OFF_AFTER_SET, SET_AFTER_NORMAL};
    use crate::watch::{MILLE, Part};

    /// Where stage A ends, about.
    const A_END: u64 = 336_000_000;
    /// Where stage C's boot ends, the phone's NORMAL announce, about.
    const BOOT_END: u64 = 379_000_000;
    /// Where stage C's run sends the power-off, about.
    const OFF: u64 = BOOT_END + SET_AFTER_NORMAL + OFF_AFTER_SET;
    /// Where stage C's run ends, about.
    const C_END: u64 = OFF + 54_000_000;

    /// The build's thousandths done when the package is read and the content laid.
    const LOADED: u32 = 20;
    /// The thousandths done when the content's unpacking begins.
    const STARTED: u32 = 220;
    /// The thousandths done when it has ended.
    const UNPACKED: u32 = 380;
    /// The thousandths done when the phone has started again.
    const AGAIN: u32 = 680;
    /// The thousandths done when it has started for its factory settings: they are set in an idle phone, in no time.
    const ONCE_MORE: u32 = 940;
    /// The thousandths done when it is switched off.
    const SET: u32 = 984;

    /// A part: its words, its span of the build's thousandths and its steps in its run.
    const fn part(words: &'static str, (from, to): (u32, u32), (start, end): (u64, u64)) -> Part {
        Part {
            words,
            from,
            to,
            start,
            end,
        }
    }

    /// The package read, the content and the language pack taken out, the content laid.
    pub(super) const LOADING: Part = part("loading your package", (0, LOADED), (0, 0));

    /// Stage A, its extraction sent at `send_at`: the phone's first start (its NAND formatted), then the content
    /// unpacked into its memory.
    pub(super) fn stage_a(send_at: u64) -> [Part; 2] {
        let send_at = send_at.min(A_END);
        [
            part("first start", (LOADED, STARTED), (0, send_at)),
            part("unpacking the content", (STARTED, UNPACKED), (send_at, A_END)),
        ]
    }

    /// FINAL: the language pack laid over the content's window, at once.
    pub(super) const LANGUAGE: Part = part("adding the language pack", (UNPACKED, UNPACKED), (0, 0));

    /// Stage C's boot: the phone started again, to its announce.
    pub(super) const BOOT: Part = part("starting the phone again", (UNPACKED, AGAIN), (0, BOOT_END));

    /// Stage C: the phone started once more and its factory settings set, one word for both, then switched off.
    pub(super) const STAGE_C: [Part; 3] = [
        part("factory settings", (AGAIN, ONCE_MORE), (0, BOOT_END)),
        part("factory settings", (ONCE_MORE, SET), (BOOT_END, OFF)),
        part("switching off", (SET, MILLE), (OFF, C_END)),
    ];

    // the factory set comes inside the second of stage C's parts
    const _: () = assert!(BOOT_END + SET_AFTER_NORMAL < OFF && OFF < C_END);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::McuHow;
    use crate::stamp::fingerprint;

    const NOR: Nor = Nor {
        base: 0,
        size: 0x0100_0000,
    };

    /// Toy inputs shaped as 05.50's: an MCU image of `0x93BC48` bytes with its four erase areas, the content and the
    /// language packs' containers at `0x940000` erasing `0x940000..=0xB3FFFF` \[C:fw: the containers' areas, addresses
    /// only\].
    fn toy() -> Inputs {
        let window = At {
            base: 0x0094_0000,
            areas: vec![(0x0094_0000, 0x00B3_FFFF)],
        };
        Inputs {
            mcu: vec![0x5A; 0x0093_BC48],
            mcu_how: McuHow::Corpus,
            mcu_areas: vec![
                (0, 0xFFFF),
                (0x1_0000, 0x7F_FFFF),
                (0x80_0000, 0x93_FFFF),
                (0xB6_0000, 0xFE_FFFF),
            ],
            ucp: vec![0xC3; 0x0018_25CC],
            content_image: None,
            ppm: vec![0xA5; 0x0018_00E4],
            pack_files: (fingerprint(&[]), fingerprint(&[])),
            ppm_at: Some(window.clone()),
            ucp_at: Some(window),
            nai: None,
            pmm: None,
            before_extract_ms: 6500,
            before_extract_from: String::from("product.ini"),
        }
    }

    /// The bring-up lay's die: the MCU image at 0, the language pack at its window, every other byte erased.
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

    /// Stage A's NOR holds the content pack at the window; FINAL lays the language pack over it, the content's bytes
    /// past the language pack erased with the area, and nothing else moved.
    #[test]
    fn the_language_pack_goes_over_the_content_pack_s_window() {
        let inp = toy();
        let a = lay_content(&inp, NOR, "toy").unwrap();
        assert_eq!(
            (a.window, a.area),
            ((0x0094_0000, 0x0018_25CC), (0x0094_0000, 0x00B3_FFFF))
        );
        assert_eq!(&a.die[0x0094_0000..0x0094_0000 + 0x0018_25CC], &inp.ucp[..]);
        // the phone's own storage, written by stage A, outside the window
        let mut stage_a = a.die.clone();
        stage_a[0x00B6_0000..0x00B6_0010].fill(0x11);
        let f = final_lay(&stage_a, &inp, NOR).unwrap();
        assert_eq!(f.window, (0x0094_0000, 0x0018_00E4));
        assert_eq!(&f.die[0x0094_0000..0x0094_0000 + 0x0018_00E4], &inp.ppm[..]);
        assert!(f.die[0x0094_0000 + 0x0018_00E4..0x00B4_0000].iter().all(|b| *b == 0xFF));
        assert_eq!(&f.die[..0x0094_0000], &stage_a[..0x0094_0000]);
        assert_eq!(&f.die[0x00B4_0000..], &stage_a[0x00B4_0000..]);
        let short = final_lay(&stage_a[..0x1000], &inp, NOR).unwrap_err().to_string();
        assert!(short.contains("the NOR is 16777216"), "{short}");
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
        let mut inp = toy();
        inp.ucp_at = None;
        let why = lay_content(&inp, NOR, "toy").unwrap_err().to_string();
        assert!(why.contains("the content pack's container places it nowhere"), "{why}");
    }

    /// A person's build is told the first boot's parts in order, each beginning where the last ends, none going back,
    /// from its package read to the phone switched off, short of the build's end.
    #[cfg(feature = "tiku")]
    #[test]
    fn the_first_boot_s_parts_climb_through_the_build() {
        let a = told::stage_a(at_ms(6_500));
        let all = [
            told::LOADING,
            a[0],
            a[1],
            told::LANGUAGE,
            told::BOOT,
            told::STAGE_C[0],
            told::STAGE_C[1],
            told::STAGE_C[2],
        ];
        assert_eq!(
            all.map(|p| p.words),
            [
                "loading your package",
                "first start",
                "unpacking the content",
                "adding the language pack",
                "starting the phone again",
                "factory settings",
                "factory settings",
                "switching off"
            ]
        );
        assert!(
            all.windows(2).all(|w| w[0].from <= w[0].to && w[0].to <= w[1].from),
            "{all:?}"
        );
        assert_eq!(all[0].from, 0);
        assert_eq!(all[7].to, crate::watch::MILLE);
        assert!(
            all[7].at(u64::MAX) < crate::watch::MILLE,
            "the build's end is the host's to tell"
        );
        // the phone's three starts take most of the build, the second, the first with its content, the longest
        let width = |p: &crate::watch::Part| p.to - p.from;
        assert!(all.iter().all(|p| width(p) <= width(&all[4])), "{all:?}");
        assert!([1, 4, 5].map(|n| width(&all[n])).iter().sum::<u32>() > 600, "{all:?}");
    }

    /// The stages' options: stage A's extraction at the package's delay, run to the phone's answer or the package's
    /// timeout; stage C's boot run to the phone's mode announce, nothing sent; stage C's factory set at the package's
    /// level, the hardware version past the package's `FactorySetTimeOut` and the power-off after it, all after the
    /// announce its boot read.
    #[test]
    fn the_stages_are_the_package_s_steps() {
        let a = stage_a(at_ms(6500));
        let f = a.links.fbus_script.as_ref().unwrap();
        assert_eq!((f.sends[0].at, f.sends[0].msg_type), (169_000_000, PN_FILE));
        assert_eq!(a.run.steps, 169_000_000 + 2_340_000_000);
        assert_eq!(f.until.unwrap().msg_id, EXTRACT_DONE);
        assert_eq!(a.media.image, Some(ImageSource::Flash(path(names::LAID_A))));
        let boot = stage_c_boot();
        let f = boot.links.fbus_script.as_ref().unwrap();
        assert!(f.sends.is_empty());
        assert_eq!(
            f.until.map(|u| (u.msg_type, u.msg_id, u.grace)),
            Some((PN_MTC, 0xC0, 0))
        );
        assert_eq!(boot.media.image, Some(ImageSource::Flash(path(names::LAID))));
        let normal = 378_613_504;
        let (set, off) = stage_c_sends(normal);
        assert_eq!((set, off), (normal + 130_000_000, normal + 330_000_000));
        let version = vec![0x5A; 18];
        let c = stage_c(set, Some(version.clone()));
        let f = c.links.fbus_script.as_ref().unwrap();
        let written = set + VERSION_AFTER_SET;
        assert_eq!(
            f.sends.iter().map(|s| (s.at, s.msg_type)).collect::<Vec<_>>(),
            [(set, PN_NVD), (written, PN_PHONE_INFO), (off, PN_MTC)]
        );
        assert_eq!(f.sends[0].payload[6..], [0, 0, 0, 1], "the full factory set");
        assert_eq!(f.sends[1].payload, version);
        assert!(written - set >= at_ms(6000), "the package's FactorySetTimeOut");
        assert!(off > written, "the phone writes it before it is switched off");
        let without = stage_c(set, None);
        let f = without.links.fbus_script.as_ref().unwrap();
        assert_eq!(
            f.sends.iter().map(|s| (s.at, s.msg_type)).collect::<Vec<_>>(),
            [(set, PN_NVD), (off, PN_MTC)]
        );
        assert!(c.run.steps > off, "the run goes past the power-off");
        for o in [a, boot, c] {
            assert_eq!(o.machine.dsp, DspChoice::Lle);
        }
    }

    /// A board's phone gets the board's own HWID, its first where it has a range, in the version service's words; a
    /// board without one sends nothing. The answer counts when it says that the version was written.
    #[test]
    fn the_hardware_version_is_the_board_s_hwid() {
        use ngfxe_desc::{Board, Ev, Fact, HwidRange};
        let (_, b) = ngfxe_catalogue::CATALOGUE.builds().next().expect("a registered build");
        let on = |hwid| {
            hardware_version(&Board {
                hwid,
                ..*b.pins.expect("its pins").board
            })
        };
        let range = HwidRange {
            first: "0123",
            last: "0456",
        };
        assert_eq!(
            HexSpaced(&on(Fact::Known(range, Ev::d("a test's"))).unwrap()).to_string(),
            "00 01 00 09 00 01 49 0c 00 00 30 31 32 33 00 00 00 00"
        );
        assert_eq!(on(Fact::Unknown("a test's")), None);
        assert_eq!(on(Fact::Known(HwidRange::one("12"), Ev::d("a test's"))), None);
        let ok = version_written(5).ok;
        assert!(ok(&[0x01, 0x43, 0x00, 0x0A, 0x00]));
        assert!(!ok(&[0x01, 0x43, 0x00, 0x0A, 0x01]), "refused");
        assert!(!ok(&[0x01, 0x43, 0x00, 0x08, 0x00]), "another message");
        assert!(!ok(&[0x01, 0x43]), "a short one");
    }

    /// The NORMAL announce is the first PN_MTC message `C0 01`: another mode, another message or a short one is passed
    /// over.
    #[test]
    fn the_normal_announce_is_the_first_c0_01() {
        let rx = |at, ty, bytes: &[u8]| FbusReceived {
            at,
            ty,
            src: 0,
            bytes: bytes.to_vec(),
            broadcast: false,
        };
        let all = [
            rx(3, PN_MTC, &[0, 0x45, 0, 0xC0]),
            rx(5, PN_MTC, &[0, 0x45, 0, 0xC0, 0x03, 0x04]),
            rx(7, PN_NVD, &[0, 0x45, 0, 0xC0, 0x01, 0x04]),
            rx(9, PN_MTC, &[0, 0x45, 0, 0xC0, 0x01, 0x04]),
            rx(11, PN_MTC, &[0, 0x45, 0, 0xC0, 0x01, 0x04]),
        ];
        assert_eq!(normal_announce(&all), Some(9));
        assert_eq!(normal_announce(&all[..3]), None);
    }

    fn leak<T>(v: T) -> &'static T {
        Box::leak(Box::new(v))
    }

    /// A registered build whose package rule names this procedure has a recipe: its pins' package, container and
    /// members, no product file or store, its MCU decrypted from its package, both DSPs on their own code. A build
    /// without pins or of another procedure has none.
    #[test]
    fn a_build_of_the_procedure_has_a_recipe() {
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
                Some(r.ucp.as_str())
            ),
            (
                b.id,
                pins.package.name,
                pins.container,
                pins.member(ImageRole::Mcu),
                pins.member(ImageRole::Ppm),
                pins.member(ImageRole::Ucp)
            )
        );
        assert_eq!(
            (&r.pm, &r.corpus_mcu, r.procedure, &r.dsp, r.board.id),
            (&None, &None, PROCEDURE, &DspChoice::Lle, pins.board.id)
        );
        let k = r.key_fields();
        assert_eq!(
            (k.procedure.map(|p| (p.id, p.revision)), k.pm),
            (Some((String::from(PROCEDURE.0), REVISION)), None)
        );
        let pinless: &'static Build = leak(Build { pins: None, ..*b });
        assert!(recipe(product, pinless, &crate::NoLibrary).is_none(), "no pins");
    }
}
