// SPDX-License-Identifier: MPL-2.0

//! The TIKU image platform's opener. It reads an image as the person gave it (`--firmware`: a decrypted MCU image or a
//! whole die; `--flash`: a whole die), each refusal with its stage and exit status ([`OpenError`]):
//!
//! 1. [`resolve`]: as the DCT-4 opener resolves, with the identity read over the MCU span by [`identity`]
//!    (`ngfxe_fw_mcu::tiku::ident`: the DCT-4 grammar's block, else the block whose designator field is spelled as the
//!    flash files are named, `RH12_28_-`) and the images linked at flash address 0.
//! 2. [`lay`]: the raw lay ([`raw`]) on the board's NOR: the image at its start, every other byte erased. `--pmm` and
//!    `--ppm` are refused (where a TIKU die keeps its permanent memory is not read; the factory's bring-up lay lays its
//!    language pack). Then what the identities and the flash check take of the image (its MCU span, [`span`]), and the
//!    die handed on as the media, in the slot the node of its line boots from. The NAND, the board's other medium, is
//!    laid after this: from the file beside a `--flash` die, else erased, with its line ([`super::media`]).
//!
//! An image is TIKU's ([`reads_as`]) when it carries the TIKU header's two marks (`ngfxe_fw_core::tiku::marked`:
//! DCT-4's word-swapped, at `+0x100` and `+0x128`) and the header names an enciphered window and an entry inside the
//! image \[C:fw\]. Every other image is the DCT-4 opener's.
//!
//! The factory's bring-up lay (`ngfxe_emu_factory::procedure::dct4_tiku`) is this raw lay with the language pack laid
//! at its window; the procedure is written once, here.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::LaidImage;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_instruments::landmarks::LandmarkSource;
use ngfxe_emu_proto::payload::{ExitKind, OpenStage};
use ngfxe_fw_core::tiku::{ENTRY_AT, WINDOW_END_AT, marked};
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_mcu::tiku::header;
use ngfxe_fw_write::lay::{Spec, blank_nor};

// the raw lay's NOR and flag types (`raw`) are the DCT-4 laying's
pub use ngfxe_fw_write::lay::{DieBoard, ImageFlag};
pub use ngfxe_fw_write::layout::Nor;

use super::dct4::{EntryOnly, Signatures, entry_staged, laying, resolve_with};
use super::{Opened, Platform, Resolution};
use crate::api::OpenError;
use crate::inputs::Input;

/// Where TIKU's images are linked: flash address 0, the start of chip select 0 \[C:fw: every TIKU MCU container's CPU
/// space starts there\].
const LINK_BASE: u32 = 0;

/// Whether `image` is a TIKU image: the header's two marks, an enciphered window and an entry inside it.
#[must_use]
pub fn reads_as(image: &[u8]) -> bool {
    if !marked(image) {
        return false;
    }
    let h = header::parse(image);
    h.window.is_some() && h.entry.is_some()
}

/// The MCU span of `image`, laid at `LINK_BASE`: the bytes up to the end of its header's window (the MCU file's
/// enciphered range, which ends 4 bytes short of a 1 MiB boundary) or of the image, whichever comes first, less the
/// erased bytes before that end. So an MCU image and a die laid from it span the same bytes. The identities, the flash
/// check and the identity block are read over it.
#[must_use]
pub fn span(image: &[u8]) -> u32 {
    let len = u32::try_from(image.len()).unwrap_or(u32::MAX);
    let end = header::parse(image).window.map_or(len, |[_, z]| z.min(len));
    let head = image.get(..end as usize).unwrap_or_default();
    let used = head.iter().rposition(|b| *b != 0xFF).map_or(0, |i| i.saturating_add(1));
    u32::try_from(used).unwrap_or(u32::MAX)
}

/// The identity block of the TIKU image `image`, read over its MCU span ([`span`]).
///
/// # Errors
/// As `ngfxe_fw_mcu::tiku::ident::identify`.
pub fn identity(image: &[u8]) -> Result<FwIdent, IdentError> {
    let mcu = image.get(..span(image) as usize).unwrap_or_default();
    ngfxe_fw_mcu::tiku::ident::identify(mcu, LINK_BASE)
}

/// The raw lay of an image: the NOR's bytes, and what the identities and the flash check take of the image.
#[derive(Clone, PartialEq, Eq)]
pub struct Raw {
    /// The NOR's bytes, `flash_size` of them, index 0 at `LINK_BASE`.
    pub die: Vec<u8>,
    /// The image's length, laid at the NOR's start.
    pub image_len: u32,
    /// Its MCU span ([`span`]).
    pub mcu_bytes: u32,
    /// The lines the run prints for the laying (unless `--quiet`).
    pub lines: Vec<String>,
}

impl core::fmt::Debug for Raw {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Raw")
            .field("die", &format_args!("[{} bytes]", self.die.len()))
            .field("image_len", &self.image_len)
            .field("mcu_bytes", &self.mcu_bytes)
            .field("lines", &self.lines)
            .finish()
    }
}

/// The raw lay: `image` (named `name`, given by `flag`) at the start of `board`'s NOR, every other byte erased
/// (`0xFF`). The image must fit the NOR and `--flash` must be the whole die, as in the DCT-4 laying
/// (`ngfxe_fw_write::lay::blank_nor`, with its refusals); a NOR decoded elsewhere than `LINK_BASE` is refused first.
///
/// # Errors
/// [`OpenError`]: the image larger than the NOR, `--flash` not the whole die (stage `Die`), the NOR's base (stage
/// `Silicon`), no memory for the die.
pub fn raw(name: &str, image: &[u8], flag: ImageFlag, board: &DieBoard<'_>) -> Result<Raw, OpenError> {
    if board.nor.base != LINK_BASE {
        return Err(OpenError::new(
            OpenStage::Silicon,
            ExitKind::Refused,
            format!(
                "{name} is linked for flash at 0x{LINK_BASE:08X}; board {} decodes it at 0x{:08X}",
                board.id, board.nor.base
            ),
        ));
    }
    let die = blank_nor(board, flag, name, image).map_err(|r| laying(r.into()))?;
    let len = u32::try_from(image.len()).unwrap_or(u32::MAX);
    let mcu_bytes = span(image);
    let mut lines = Vec::new();
    if mcu_bytes != len {
        lines.push(format!(
            "flash     {name}: {len} bytes; MCU span 0x{LINK_BASE:08X} + {mcu_bytes} (its window, header \
             +0x{WINDOW_END_AT:03X})"
        ));
    }
    Ok(Raw {
        die,
        image_len: len,
        mcu_bytes,
        lines,
    })
}

/// `ngfxe identify`'s answer for a TIKU image, as [`super::dct4::entry_only`] gives it for a DCT-4 one, except that
/// [`identity`] reads its identity and its entry is the word its header names at `+0x1E0`, where an on-chip boot stage
/// enters (no reset branch is decoded).
#[must_use]
pub fn entry_only(name: &str, image: &Input<Vec<u8>>, quiet: bool) -> EntryOnly {
    let mut out = EntryOnly {
        identity: None,
        entry: None,
        word: 0,
        branch_at: u32::try_from(ENTRY_AT).unwrap_or(u32::MAX),
        stdout: Vec::new(),
        stderr: Vec::new(),
        exit: ExitKind::Ok,
        platform: Platform::Tiku,
    };
    let Some(staged) = entry_staged(name, image, &mut out) else {
        return out;
    };
    let h = header::parse(staged);
    out.word = h.entry.unwrap_or(0);
    out.identity = identity(staged).ok();
    if let (Some(id), false) = (&out.identity, quiet) {
        out.stdout.push(format!(
            "firmware  {}  V {}  {}  (identity block 0x{:08X})",
            id.product, id.version, id.date, id.va
        ));
    }
    match h.entry {
        Some(e) => {
            out.entry = Some(e);
            out.stdout.push(format!(
                "entry     0x{e:08X}   (the header's entry word at 0x{ENTRY_AT:08X}: a TIKU image)"
            ));
        }
        None => {
            out.stderr.push(format!(
                "ngfxe: {name}: its header names no entry -- the word at 0x{ENTRY_AT:08X} is 0x{:08X}",
                out.word
            ));
            out.exit = ExitKind::Undecodable;
        }
    }
    out
}

/// Step 1: the TIKU image `spec` names, staged and resolved to a board with the refusals of
/// [`super::dct4::resolve`], its identity read by [`identity`].
///
/// # Errors
///
/// [`OpenError`], each refusal with its words and exit status.
pub fn resolve(spec: &Spec<'_>, board: Option<&str>) -> Result<Resolution, OpenError> {
    resolve_with(spec, board, identity, LINK_BASE)
}

/// Step 2: the TIKU image laid on the board `res` resolved.
///
/// # Errors
///
/// [`OpenError`]: `--pmm` and `--ppm` (stages `Pmm`, `Ppm`), the raw lay's refusals, a die's line no node crate of this
/// build builds.
pub fn lay(res: Resolution, spec: &Spec<'_>, signatures: Signatures<'_>) -> Result<Opened, OpenError> {
    let board = DieBoard {
        id: res.card.board_id,
        nor: Nor {
            base: res.card.flash_base,
            size: res.card.flash_bytes,
        },
    };
    let node = ResolvedNode {
        board: res.resolved.board,
        node: res.resolved.node,
    };
    let (media, image, landmarks, lines) = lay_on(&board, &node, spec, signatures)?;
    Ok(Opened {
        resolution: res,
        media,
        beside: Vec::new(),
        image,
        landmarks,
        lines,
        kept: None,
    })
}

/// [`lay`] on the NOR `board` describes, for the node `node` boots: the media, what the identities and the flash check
/// take of the image, its landmarks, the laying's lines.
fn lay_on(
    board: &DieBoard<'_>,
    node: &ResolvedNode,
    spec: &Spec<'_>,
    signatures: Signatures<'_>,
) -> Result<(LaidMedia, LaidImage, LandmarkSource, Vec<String>), OpenError> {
    let name = spec.image.name;
    if let Some(p) = &spec.pmm {
        return Err(OpenError::new(
            OpenStage::Pmm,
            ExitKind::Refused,
            format!(
                "--pmm {}: {name} is a TIKU image; where a TIKU die keeps its permanent memory is not known",
                p.name
            ),
        ));
    }
    if let Some(p) = &spec.ppm {
        return Err(OpenError::new(
            OpenStage::Ppm,
            ExitKind::Refused,
            format!(
                "--ppm {}: {name} is a TIKU image; its language pack is laid at the build's own window by the \
                 factory's bring-up lay (ngfxe factory build <build>), then run with --flash",
                p.name
            ),
        ));
    }
    let image = ngfxe_fw_write::lay::stage(&spec.image).map_err(|r| laying(r.into()))?;
    let raw = raw(name, image, spec.flag, board)?;
    let mcu = raw.die.get(..raw.mcu_bytes as usize).unwrap_or_default();
    let image = LaidImage {
        firmware: ngfxe_digest::fnv::fnv1a64_of(mcu),
        code: (board.nor.base, raw.mcu_bytes),
    };
    // no landmark set reads a TIKU image: a file given is reported unused
    let landmarks = match signatures.file {
        Some(_) => LandmarkSource::Unavailable(String::from("--signatures: no landmark set reads a TIKU image")),
        None => LandmarkSource::NotGiven { firmware_set: None },
    };
    let slot = ngfxe_assembly::boot_medium(node).map_err(|e| crate::open::assembly_error(&e))?;
    Ok((
        LaidMedia::one(slot, raw.die.into_boxed_slice()),
        image,
        landmarks,
        raw.lines,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_fw_core::tiku::{ENTRY_AT, MAGIC, MAGIC_AT, MARK, MARK_AT, WINDOW_START_AT};

    /// A TIKU-shaped image of `len` bytes: the header's marks, a window `[0x200, end)`, the entry `0x200`, the identity
    /// block `block` at `0x400`, the rest of the image `0x5A`.
    fn image(len: usize, end: u32, block: &[u8]) -> Vec<u8> {
        let mut b = alloc::vec![0x5Au8; len];
        b[MAGIC_AT..MAGIC_AT + 4].copy_from_slice(&MAGIC);
        b[MARK_AT..MARK_AT + 4].copy_from_slice(&MARK);
        b[WINDOW_START_AT..WINDOW_START_AT + 4].copy_from_slice(&0x200u32.to_le_bytes());
        b[WINDOW_END_AT..WINDOW_END_AT + 4].copy_from_slice(&end.to_le_bytes());
        b[ENTRY_AT..ENTRY_AT + 4].copy_from_slice(&0x200u32.to_le_bytes());
        b[0x400..0x400 + block.len()].copy_from_slice(block);
        b
    }

    /// An identity block whose field is spelled as the flash files are named, in a made-up series.
    const BLOCK: &[u8] = b"V 05.50\n07-07-05\nXY12_34_-\n";

    /// A TIKU image is told by its marks, its window and its entry; a DCT-4-shaped or a blank image is not one.
    #[test]
    fn an_image_is_told_by_its_header() {
        let b = image(0x2000, 0x1FFC, BLOCK);
        assert!(reads_as(&b));
        let mut no_mark = b.clone();
        no_mark[MARK_AT] = b'P';
        assert!(!reads_as(&no_mark));
        let mut no_entry = b.clone();
        no_entry[ENTRY_AT..ENTRY_AT + 4].copy_from_slice(&0u32.to_le_bytes());
        assert!(!reads_as(&no_entry));
        assert!(!reads_as(&[0xFFu8; 0x2000]));
        assert!(!reads_as(&[0u8; 0x100]));
    }

    /// The span ends at the window's end or the image's, the erased bytes before it left out: an MCU image and a die
    /// laid from it span the same bytes, and the identity block names the product its field names first.
    #[test]
    fn an_image_and_its_die_span_the_same_bytes() {
        let mut b = image(0x1800, 0x1FFC, BLOCK);
        b[0x1700..].fill(0xFF);
        assert_eq!(span(&b), 0x1700);
        let board = DieBoard {
            id: "toy",
            nor: Nor { base: 0, size: 0x4000 },
        };
        let r = raw("mcu.bin", &b, ImageFlag::Firmware, &board).unwrap();
        assert_eq!((r.image_len, r.mcu_bytes, r.die.len()), (0x1800, 0x1700, 0x4000));
        assert_eq!(&r.die[..0x1800], &b[..]);
        assert!(r.die[0x1800..].iter().all(|x| *x == 0xFF));
        assert_eq!(
            r.lines,
            ["flash     mcu.bin: 6144 bytes; MCU span 0x00000000 + 5888 (its window, header +0x178)"]
        );
        let die = raw("die.nor", &r.die, ImageFlag::Flash, &board).unwrap();
        assert_eq!((die.mcu_bytes, &die.die), (0x1700, &r.die));
        let id = identity(&r.die).unwrap();
        assert_eq!(
            (id.product.as_str(), id.version.as_str(), id.va),
            ("XY-12", "05.50", 0x400)
        );
    }

    /// The raw lay refuses an image larger than the NOR, a `--flash` that is not the whole die and a NOR decoded
    /// elsewhere than flash address 0.
    #[test]
    fn the_raw_lay_refuses_in_words() {
        let b = image(0x1800, 0x1FFC, BLOCK);
        let small = DieBoard {
            id: "toy",
            nor: Nor { base: 0, size: 0x1000 },
        };
        let e = raw("mcu.bin", &b, ImageFlag::Firmware, &small).unwrap_err();
        assert_eq!((e.stage, e.exit), (OpenStage::Die, ExitKind::Refused));
        let whole = DieBoard {
            nor: Nor {
                size: 0x4000,
                ..small.nor
            },
            ..small
        };
        let e = raw("mcu.bin", &b, ImageFlag::Flash, &whole).unwrap_err();
        assert_eq!(e.stage, OpenStage::Die);
        let elsewhere = DieBoard {
            nor: Nor {
                base: 0x0100_0000,
                ..whole.nor
            },
            ..whole
        };
        let e = raw("mcu.bin", &b, ImageFlag::Firmware, &elsewhere).unwrap_err();
        assert_eq!(
            e.lines,
            ["mcu.bin is linked for flash at 0x00000000; board toy decodes it at 0x01000000"]
        );
    }

    /// `ngfxe identify` on a TIKU image: its identity and the entry its header names, the opener chosen by reading the
    /// image ([`super::super::entry_only`]); an image that is not TIKU's gets the DCT-4 opener's refusal.
    #[test]
    fn identify_reads_the_image_as_its_platform_s() {
        let b = image(0x2000, 0x1FFC, BLOCK);
        let e = super::super::entry_only("mcu.bin", &Ok(b), false);
        assert_eq!(
            (e.platform, e.entry, e.word, e.branch_at, e.exit),
            (Platform::Tiku, Some(0x200), 0x200, 0x1E0, ExitKind::Ok)
        );
        assert_eq!(
            e.stdout,
            [
                "firmware  XY-12  V 05.50  07-07-05  (identity block 0x00000400)",
                "entry     0x00000200   (the header's entry word at 0x000001E0: a TIKU image)"
            ]
        );
        let e = entry_only("mcu.bin", &Ok(image(0x2000, 0x1FFC, BLOCK)), true);
        assert_eq!(e.stdout.len(), 1, "--quiet leaves the firmware line out");
        let e = super::super::entry_only("junk.bin", &Ok(alloc::vec![0u8; 0x1000]), false);
        assert_eq!((e.platform, e.exit), (Platform::Dct4, ExitKind::Undecodable));
    }

    /// The image names its product, which no build registers: the catalogue's refusal names it, never the DCT-4
    /// opener's refusal of an image that does not identify itself.
    #[test]
    fn the_image_resolves_by_its_identity() {
        let b = image(0x2000, 0x1FFC, BLOCK);
        let e = resolve(&Spec::firmware("mcu.bin", &b), None).expect_err("no product XY-12");
        assert_eq!((e.stage, e.exit), (OpenStage::Board, ExitKind::Refused));
        let line = &e.lines[0];
        assert!(line.starts_with("mcu.bin: "), "{line}");
        assert!(line.contains("XY-12"), "{line}");
    }

    /// A 16 MiB NOR at 0, and the node of the catalogue's first board (whose line a node crate of this build boots).
    fn a_nor_and_a_node() -> (DieBoard<'static>, ResolvedNode) {
        let board = ngfxe_catalogue::CATALOGUE.boards().next().expect("a registered board");
        let node = ResolvedNode {
            board,
            node: board.nodes.first().expect("its node"),
        };
        let nor = DieBoard {
            id: board.id,
            nor: Nor {
                base: 0,
                size: 0x0100_0000,
            },
        };
        (nor, node)
    }

    /// The board's NOR takes the image at its start; `--pmm` and `--ppm` are refused before anything is laid; the die
    /// reaches the media where a node crate of this build boots the line, and is refused for its line where none does.
    #[test]
    fn the_board_s_nor_takes_the_raw_lay() {
        let b = image(0x2000, 0x1FFC, BLOCK);
        let (board, node) = a_nor_and_a_node();
        let no = Signatures::default();
        let Err(e) = lay_on(
            &board,
            &node,
            &Spec::firmware("mcu.bin", &b).with_ppm("lang.bin", &b),
            no,
        ) else {
            panic!("--ppm laid");
        };
        assert_eq!((e.stage, e.exit), (OpenStage::Ppm, ExitKind::Refused));
        assert!(
            e.lines[0].starts_with("--ppm lang.bin: mcu.bin is a TIKU image"),
            "{:?}",
            e.lines
        );
        let Err(e) = lay_on(&board, &node, &Spec::firmware("mcu.bin", &b).with_pmm("pm.bin", &b), no) else {
            panic!("--pmm laid");
        };
        assert_eq!(e.stage, OpenStage::Pmm);
        match lay_on(&board, &node, &Spec::firmware("mcu.bin", &b), no) {
            Ok((media, image, landmarks, lines)) => {
                let die = &media.media[0].bytes;
                assert_eq!((die.len(), &die[..0x2000]), (0x0100_0000, &b[..]));
                assert_eq!(image.code, (0, 0x1FFC));
                assert!(matches!(landmarks, LandmarkSource::NotGiven { firmware_set: None }));
                assert_eq!(lines.len(), 1);
            }
            Err(e) => assert_eq!(e.stage, OpenStage::Build, "{:?}", e.lines),
        }
    }
}
