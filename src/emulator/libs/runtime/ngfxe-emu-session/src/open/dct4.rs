// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 image platform's opener. It reads an image as the person gave it (`--firmware`: an MCU image or a whole
//! die; `--flash`: a whole die; with `--pmm` and `--ppm`) in a fixed order, each refusal with its stage, exit status
//! and the lines printed before it ([`OpenError`]):
//!
//! 1. [`resolve`]: the image staged and identified over its MCU span (`ngfxe_fw_mcu::image_facts`), its board found by
//!    the catalogue's pairing or `--board`, and the board's card read (`ngfxe_catalogue::card`, with no machine or node
//!    crate); a silicon that decodes chip select 0 elsewhere than the platform's images are linked for is refused
//!    ([`DCT4_LINK_BASE`]).
//! 2. [`lay`]: the die laid on the board's NOR (`ngfxe_fw_write::lay::lay`); the image's format checked (its reset
//!    branch must be an always-condition ARM `B` within the MCU span, `EntryRule::DCT4`; an encrypted image fails here,
//!    exit status 3); the landmarks resolved over the MCU span ([`Signatures`]); what the machine's identities and its
//!    check at reset take of the image ([`LaidImage`]); the die handed on as the media the machine is built from, in
//!    the slot the node crate of the die's line boots from (`ngfxe_assembly::boot_medium`).
//! 3. After the assembly, [`Opened::pmm_on_die`]: the PMM found on the attached NOR.
//!
//! [`machine`] runs the three for a caller that prints nothing between them; the session runs them with its header and
//! its late options between ([`crate::Session::open`]). [`entry_only`] answers `ngfxe identify` with no machine.
//!
//! Where the machine starts is its node's (the UPP node's `boot_state` reads the die's boot contract off the media),
//! and the machine is the assembly's (`ngfxe_assembly::assemble`). The DCT-4 factory's raw lay is the same procedure,
//! written once here.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::{Assembled, LaidImage, Request, assemble};
use ngfxe_catalogue::{FirmwareIdentity, Resolved};
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_instruments::landmarks::{Landmark, LandmarkSource, Landmarks};
use ngfxe_emu_proto::payload::{ExitKind, Line, OpenStage};
use ngfxe_fw_mcu::entry::{EntryRule, entry_decode, entry_word};
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_mcu::sig::{BUILTIN, SetDef, SigError, SigSet, Status};
use ngfxe_fw_write::lay::{DieBoard, Input as LayInput, Refusal, Refused};
use ngfxe_fw_write::layout::Nor;

use crate::api::OpenError;
use crate::inputs::Input;

pub use ngfxe_fw_mcu::DCT4_LINK_BASE;
pub use ngfxe_fw_write::lay::Spec;

pub use super::{Opened, Resolution};

/// What the landmarks are resolved from (`--signatures`, `docs/formats/signatures.md#the-ngfxesignatures1-file`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signatures<'a> {
    /// `--signatures FILE`'s text, which wins over the built-in set; a file that does not load leaves the interception
    /// off and says why.
    pub file: Option<&'a str>,
    /// Without a file, resolve the built-in set that serves the firmware ([`builtin_signatures`]); without either, the
    /// interception is off (the `landmarks none` line).
    pub builtin: bool,
}

/// A laying refusal as the run makes it: its stage by the refusal, its exit by its status, the laying's lines printed
/// before it (stdout, unless `--quiet`).
pub(super) fn laying(r: Refused) -> OpenError {
    let stage = match r.refusal {
        Refusal::PmmCannotOpen { .. }
        | Refusal::PmmDoesNotFit { .. }
        | Refusal::PmmOverwritesMcu { .. }
        | Refusal::PmmShortRead { .. }
        | Refusal::PmmNotOnDie { .. } => OpenStage::Pmm,
        Refusal::PpmInsideMcu { .. }
        | Refusal::PpmWindowOffDie { .. }
        | Refusal::PpmWindowOverPmm { .. }
        | Refusal::PpmCannotRead { .. }
        | Refusal::PpmDoesNotFit { .. }
        | Refusal::PpmNoMagic { .. } => OpenStage::Ppm,
        Refusal::ImageLargerThanNor { .. } | Refusal::FlashNotWholeDie { .. } => OpenStage::Die,
        _ => OpenStage::Image,
    };
    let exit = if r.refusal.is_internal() {
        ExitKind::Internal
    } else {
        ExitKind::Refused
    };
    OpenError {
        stage,
        exit,
        lines: alloc::vec![format!("{}", r.refusal)],
        printed: r.printed.into_iter().map(Line::out).collect(),
        taken_by: None,
    }
}

/// The refusal of an image carrying identity blocks for two products, with no `--board` (and the note with one).
fn two_products(name: &str) -> String {
    format!("{name} carries identity blocks for two different products; name the machine with --board")
}

/// `ngfxe identify`'s image `name` as the frontend read it (`image`), staged as a run stages it; or `None`, with `out`
/// holding the run's read or size refusal (an internal failure as such). The prologue of every opener's
/// [`entry_only`].
pub(super) fn entry_staged<'a>(name: &'a str, image: &'a Input<Vec<u8>>, out: &mut EntryOnly) -> Option<&'a [u8]> {
    let content = super::content(Some(image));
    match ngfxe_fw_write::lay::stage(&LayInput { name, content }) {
        Ok(s) => Some(s),
        Err(r) => {
            out.stderr.push(format!("ngfxe: {r}"));
            out.exit = if r.is_internal() {
                ExitKind::Internal
            } else {
                ExitKind::Io
            };
            None
        }
    }
}

/// [`resolve`] for an opener whose images `identify` reads (their identity blocks over the staged image) and that are
/// linked for flash at `link_base`. One resolution for every opener's `resolve`.
pub(super) fn resolve_with(
    spec: &Spec<'_>,
    board: Option<&str>,
    identify: fn(&[u8]) -> Result<FwIdent, IdentError>,
    link_base: u32,
) -> Result<Resolution, OpenError> {
    let name = spec.image.name;
    // --- the image, staged (step 1) --------------------------------------------------------
    let staged = ngfxe_fw_write::lay::stage(&spec.image).map_err(|r| laying(r.into()))?;
    // --- which machine ---------------------------------------------------------------------------------------------
    let ident = identify(staged);
    let mut notes = Vec::new();
    let identity = match &ident {
        Ok(id) => FirmwareIdentity {
            product: Some(&id.product),
            version: Some(&id.version),
            product_type: None,
            key: None,
        },
        Err(IdentError::TwoProducts { .. }) => {
            if board.is_none() {
                return Err(OpenError::new(
                    OpenStage::Identity,
                    ExitKind::Refused,
                    two_products(name),
                ));
            }
            notes.push(format!("ngfxe: {}", two_products(name)));
            FirmwareIdentity::default()
        }
        Err(IdentError::NotFound) => FirmwareIdentity::default(),
    };
    let resolved = ngfxe_catalogue::resolve(&identity, board)
        .map_err(|refusal| OpenError::new(OpenStage::Board, ExitKind::Refused, format!("{name}: {}", refusal.why)))?;
    let card = ngfxe_catalogue::card::card(&resolved)
        .map_err(|why| OpenError::new(OpenStage::Silicon, ExitKind::Refused, why))?;
    if card.flash_base != link_base {
        return Err(OpenError::new(
            OpenStage::Silicon,
            ExitKind::Refused,
            format!(
                "{name} is linked for flash at 0x{link_base:08X}; silicon {} decodes it at 0x{:08X}",
                card.silicon_id, card.flash_base
            ),
        ));
    }
    Ok(Resolution {
        resolved,
        card,
        ident,
        notes,
    })
}

/// Step 1: the image staged and resolved to a board. Its refusals, in order: the image's size, two products and no
/// `--board`, the catalogue's refusal, a board whose card the descriptors cannot give, a silicon that decodes the flash
/// elsewhere.
///
/// # Errors
///
/// [`OpenError`], each refusal with its words and exit status.
pub fn resolve(spec: &Spec<'_>, board: Option<&str>) -> Result<Resolution, OpenError> {
    resolve_with(
        spec,
        board,
        |staged| ngfxe_fw_mcu::image_facts(staged).identity,
        DCT4_LINK_BASE,
    )
}

/// Step 2: the image laid on the board `res` resolved.
///
/// # Errors
///
/// [`OpenError`]: the laying's refusals (with its lines printed before them), the image's format (exit status 3), a
/// die's line no node crate of this build builds.
pub fn lay(res: Resolution, spec: &Spec<'_>, signatures: Signatures<'_>) -> Result<Opened, OpenError> {
    let name = spec.image.name;
    // --- the die --------------------------------------------------------------------------
    let board = DieBoard {
        id: res.card.board_id,
        nor: Nor {
            base: res.card.flash_base,
            size: res.card.flash_bytes,
        },
    };
    let mut laid = ngfxe_fw_write::lay::lay(&board, spec).map_err(laying)?;
    let mcu = laid.mcu();
    // --- the image's format: its reset branch decodes over the MCU span --------------------
    let rule = EntryRule::DCT4;
    if entry_decode(mcu, laid.base, rule).is_err() {
        return Err(OpenError::new(
            OpenStage::Entry,
            ExitKind::Undecodable,
            format!(
                "{name} does not decode as a DCT-4 MCU image -- the word at 0x{:08X} is 0x{:08X}, which is not an \
                 always-condition ARM B.\n       (An encrypted image looks exactly like this.)",
                rule.branch_at,
                entry_word(mcu, laid.base, rule).unwrap_or(0)
            ),
        ));
    }
    // --- the landmarks, over the MCU span, as plain data -----------------------------------------------------------
    let builtin = if signatures.builtin {
        builtin_signatures(&res.resolved)
    } else {
        None
    };
    let landmarks = match (signatures.file, builtin) {
        (Some(text), _) => resolved_over(SigSet::parse(text), mcu),
        (None, Some(def)) => resolved_over(SigSet::from_def(def), mcu),
        // no set given and none built in for this firmware: the line names the set the firmware's pairing names
        // (`landmarks_path`), for information
        (None, None) => LandmarkSource::NotGiven {
            firmware_set: res.resolved.pairing.and_then(|p| p.landmarks_path).map(String::from),
        },
    };
    // --- what the identities and the flash check take of the image -------------------
    let image = LaidImage {
        firmware: ngfxe_digest::fnv::fnv1a64_of(mcu),
        code: (laid.base, laid.mcu_bytes),
    };
    // --- the media: the die in the slot the node of its line boots from ---------------------------------------------
    let node = ResolvedNode {
        board: res.resolved.board,
        node: res.resolved.node,
    };
    let slot = ngfxe_assembly::boot_medium(&node).map_err(|e| crate::open::assembly_error(&e))?;
    // the NOR takes the die; with --pmm the laying keeps it for the check after the attach
    let die = if laid.pmm.is_some() {
        laid.die.clone()
    } else {
        core::mem::take(&mut laid.die)
    };
    Ok(Opened {
        resolution: res,
        media: LaidMedia::one(slot, die.into_boxed_slice()),
        beside: Vec::new(),
        image,
        landmarks,
        lines: laid.lines.clone(),
        kept: laid.pmm.is_some().then_some(laid),
    })
}

/// Opens the image ([`resolve`], [`lay`]), assembles its machine with what `fill` sets of the request (the knobs, the
/// spellings, the identities wanted, the trace …), then checks the PMM on the attached NOR: for a caller that prints
/// nothing between the steps. The laying's lines, the notes and the header are the caller's to print, or not.
///
/// # Errors
///
/// The first refusal, as [`crate::Session::open`] makes it.
pub fn machine<'a>(
    spec: &Spec<'_>,
    board: Option<&str>,
    signatures: Signatures<'_>,
    fill: impl FnOnce(&mut Request<'a>),
) -> Result<Box<Assembled>, OpenError> {
    let mut opened = lay(resolve(spec, board)?, spec, signatures)?;
    let mut req = opened.request();
    fill(&mut req);
    let a = assemble(req)
        .map(Box::new)
        .map_err(|e| crate::open::assembly_error(&e))?;
    opened.pmm_on_die(&a)?;
    Ok(a)
}

/// The built-in landmark set that serves the firmware `resolved` names
/// (`docs/formats/signatures.md#which-set-a-run-uses`): the set its registered build names, else its pairing's
/// ([`ngfxe_desc::SetKey`], a key of [`BUILTIN`]). Every DCT-4 pairing names the same set by a file name the run prints
/// and never opens (`landmarks_path`); [`ngfxe_fw_mcu::sig::DCT4`] is that set, variant for variant, without its bytes
/// (`ngfxe-fw-mcu`'s corpus tests). `None` where neither names a set or no built-in set has the key.
#[must_use]
pub fn builtin_signatures(resolved: &Resolved) -> Option<&'static SetDef<'static>> {
    let key = resolved
        .build
        .and_then(|b| b.landmarks)
        .or_else(|| resolved.pairing.and_then(|p| p.landmarks))?;
    BUILTIN.iter().find(|(k, _)| *k == key.0).map(|(_, d)| *d)
}

/// A set's landmarks over `mcu` for the instruments, or why there are none.
fn resolved_over(set: Result<SigSet, SigError>, mcu: &[u8]) -> LandmarkSource {
    match set {
        Err(e) => LandmarkSource::Unavailable(format!("{e}")),
        Ok(set) => {
            let res = set.resolve_all(mcu);
            LandmarkSource::Resolved(Landmarks {
                entries: set
                    .sigs
                    .iter()
                    .zip(&res)
                    .map(|(sig, r)| Landmark {
                        name: sig.name.clone(),
                        value: (r.status == Status::Resolved).then_some(r.value),
                    })
                    .collect(),
            })
        }
    }
}

/// What `ngfxe identify` answers ([`entry_only`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryOnly {
    /// The image's identity, when it carries one.
    pub identity: Option<FwIdent>,
    /// The decoded entry, when the image decodes.
    pub entry: Option<u32>,
    /// The word at the entry branch (0 when the span does not hold it).
    pub word: u32,
    /// Where the rule reads the branch.
    pub branch_at: u32,
    /// The stdout lines.
    pub stdout: Vec<String>,
    /// The stderr lines (with their `ngfxe: ` prefix).
    pub stderr: Vec<String>,
    /// The exit.
    pub exit: ExitKind,
    /// The image platform it was read as ([`super::platform`]).
    pub platform: super::Platform,
}

/// `ngfxe identify`'s answer for the image `name` the frontend read (`image`), with no machine: staged and refused as
/// a run would, identified over its MCU span only (a die's language pack never decides), and its entry decoded by the
/// DCT-4 rule, paired with a board or not; with its lines and exit.
#[must_use]
pub fn entry_only(name: &str, image: &Input<Vec<u8>>, quiet: bool) -> EntryOnly {
    let rule = EntryRule::DCT4;
    let mut out = EntryOnly {
        identity: None,
        entry: None,
        word: 0,
        branch_at: rule.branch_at,
        stdout: Vec::new(),
        stderr: Vec::new(),
        exit: ExitKind::Ok,
        platform: super::Platform::Dct4,
    };
    let Some(staged) = entry_staged(name, image, &mut out) else {
        return out;
    };
    let facts = ngfxe_fw_mcu::image_facts(staged);
    out.word = facts.entry_word.unwrap_or(0);
    out.identity = facts.identity.ok();
    if let (Some(id), false) = (&out.identity, quiet) {
        out.stdout.push(format!(
            "firmware  {}  V {}  {}  (identity block 0x{:08X})",
            id.product, id.version, id.date, id.va
        ));
    }
    match facts.entry {
        Ok(e) => {
            out.entry = Some(e);
            out.stdout.push(format!(
                "entry     0x{e:08X}   (decoded from 0x{:08X} = 0x{:08X})",
                rule.branch_at, out.word
            ));
        }
        Err(_) => {
            out.stderr.push(format!(
                "ngfxe: {name} does not decode as a DCT-4 MCU image -- the word at 0x{:08X} is 0x{:08X}",
                rule.branch_at, out.word
            ));
            out.exit = ExitKind::Undecodable;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::BUILTIN;

    /// Every landmark set the catalogue names (each pairing's and each build's override) is a built-in set.
    #[test]
    fn every_registered_landmark_key_is_a_builtin_set() {
        let keys = ngfxe_catalogue::CATALOGUE
            .pairings()
            .filter_map(|(_, p)| p.landmarks)
            .chain(ngfxe_catalogue::CATALOGUE.builds().filter_map(|(_, b)| b.landmarks));
        let mut n = 0;
        for k in keys {
            assert!(BUILTIN.iter().any(|(name, _)| *name == k.0), "{}", k.0);
            n += 1;
        }
        assert!(n > 0, "the catalogue names a landmark set");
    }
}
