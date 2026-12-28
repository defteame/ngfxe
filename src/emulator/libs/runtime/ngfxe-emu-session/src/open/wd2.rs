// SPDX-License-Identifier: MPL-2.0

//! The WD2 image platform's opener (feature `wd2`, in no default bundle). It reads a WD2 image as the person gave it,
//! in one of three forms ([`Form`]):
//!
//! - a core: its Phoenix file (`C2` `WD2 BT2`), decrypted and laid as Phoenix flashes it, with the variant `--ppm`
//!   names (Phoenix's `PpmId`, the language and operator pack) laid over it ([`lay_pair`]);
//! - an installer holding a registered build's core and variant, laid as the build's pins name them;
//! - a laid die: the board's boot slot, its NOR dies end to end in base order, as the factory's bring-up lay writes it.
//!
//! Each is named by its ROM ([`read`]): the boot memory map the boot reads the ROM through, the ROM drive the flash
//! holds through that map (the core ROM over die 0 and die 1, and the extension ROM of a variant laid with it:
//! `ngfxe_fw_facade::wd2::drive`), and the identity its `sw.txt` spells (`ngfxe_fw_facade::wd2::identity`). The
//! catalogue names the build by its dotted version and the board by the pairing, or `--board` ([`resolve`]); the die's
//! SoC table is its node crate's, through the assembly ([`named`]).
//!
//! The media ([`lay`]): the boot slot laid from the flash as the CPU reads it ([`slot`]: each NOR die's span in base
//! order, erased past what the flash holds) in the slot the node boots from; a die given is laid as it is. The
//! factory's bring-up lay (`ngfxe_emu_factory::procedure::dct4_wd2`) lays its die by the same code ([`lay_pair`],
//! [`banks`], [`slot`]), written once here. Its landmarks are the ISA boundary the ROM's own tables name
//! (`ngfxe_fw_facade::wd2::isa_boundary`), the two entries the node's ISA tap watches; a signature file is unused. The
//! machine is the assembly's: a run stops in words where the WD2 node stops it.
//!
//! The opener is a row of the session's openers ([`ROW`], `super::OPENERS`). An image is WD2's ([`reads_as`]) when it
//! is a WD2 flash file or begins with a WD2 core's boot block (the rule `ngfxe_fw_facade::wd2::rom_layout` lists a
//! core's ROM by). Its boards and builds are its family's, as the catalogue registers them: the family of the image
//! platform it reads (`ImagePlatform::family`). An installer is read by [`read`] and [`named`]: a run stages an image
//! no longer than a die, and tells its platform by the image's own bytes.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_assembly::{LaidImage, SocRow};
use ngfxe_bytes::{IoError, ReadAt, Source};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_catalogue::media::FlashDie;
use ngfxe_desc::{Board, Build, Family, ImageRole, ResolvedNode};
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_instruments::isa;
use ngfxe_emu_instruments::landmarks::{Landmark, LandmarkSource, Landmarks};
use ngfxe_emu_proto::payload::{ExitKind, OpenStage};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{ImagePlatform, Limits};
use ngfxe_fw_facade::decrypt::{DecryptOpts, checksum_closes};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::wd2::{
    Drive, Laid, RomFile, drive, identity, is_dump, is_flash_file, isa_boundary, lay as tools_lay, rom_layout, window,
};
use ngfxe_fw_facade::{Config, HostServices, Session as Tools};
use ngfxe_fw_mcu::entry::decode_branch;
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};
use ngfxe_fw_write::lay::{ImageFlag, Input as LayInput, Spec};

use super::dct4::{EntryOnly, Signatures, entry_staged, laying};
use super::{Opened, Opener, Platform, Resolution};
use crate::api::OpenError;
use crate::inputs::Input;

/// Where WD2's cores are linked: flash address 0, the start of the first NOR die \[C:fw: every WD2 core's CPU space
/// starts there\].
const LINK_BASE: u32 = 0;

/// The fill of a byte nothing wrote: erased NOR.
const ERASED: u8 = 0xFF;

/// The image platform this opener reads (the tools' vocabulary).
const IMAGE: ImagePlatform = ImagePlatform::Dct4Wd2;

/// This opener, a row of the session's openers (`super::OPENERS`).
pub static ROW: Opener = Opener {
    platform: IMAGE,
    reads_as,
    entry_only,
    resolve,
    lay,
};

/// The platform, as the session's openers name it.
const THIS: Platform = Platform::Registered(IMAGE);

/// Its id in the tools' vocabulary, as the refusals name it.
const PLATFORM: &str = IMAGE.id();

/// Whether `image` is a WD2 image: a WD2 flash file (a core or a variant), a flash space that begins with a WD2 core's
/// boot block (its EKA1 ROM header, Nokia's digest table and one boot memory map), or a ROM dump of a WD2 core, which
/// [`read`] refuses by name (`ngfxe_fw_facade::wd2::is_dump`).
#[must_use]
pub fn reads_as(image: &[u8]) -> bool {
    let len = image.len() as u64;
    rom_layout(image, len).is_some() || is_dump(image, len) || is_flash_file(image)
}

/// What a WD2 image was, as [`read`] took it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// A core's flash file, with the variant named by its file's name laid over it when one was given.
    Core {
        /// The variant's file, when one was laid.
        variant: Option<String>,
    },
    /// An installer: the registered build whose pins name the two members it holds, the core and the variant laid.
    Installer {
        /// The build's id.
        build: &'static str,
        /// The core's file.
        core: String,
        /// The variant's file.
        variant: String,
    },
    /// A laid die: the boot slot of the board named, its NOR dies end to end in base order.
    Die {
        /// The board whose NOR dies it was read as.
        board: &'static str,
    },
}

/// A WD2 image read as the boot reads it.
#[derive(Clone)]
pub struct Read {
    /// What it was.
    pub form: Form,
    /// The flash as the CPU reads it from address 0: the pair laid, or the die's NOR dies at their bases.
    pub flash: Source,
    /// The core's window, `[start, end)`, as its header names it: what its key covers ends at its end.
    pub window: Range<u32>,
    /// The ROM drive the flash holds.
    pub drive: Drive,
    /// The identity its `sw.txt` spells.
    pub ident: Result<FwIdent, IdentError>,
    /// The die as given, for a laid die.
    pub die: Option<Arc<[u8]>>,
}

impl core::fmt::Debug for Read {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Read")
            .field("form", &self.form)
            .field("flash", &format_args!("[{} bytes]", self.flash.len()))
            .field("window", &self.window)
            .field("ident", &self.ident)
            .field("files", &self.drive.files().len())
            .finish_non_exhaustive()
    }
}

/// Why a core and its variant did not lay ([`lay_pair`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairRefusal {
    /// The tools' lay refused: a file of another role, a core whose decryption does not verify, a variant of another
    /// window, a read that failed.
    Lay(ngfxe_fw_core::Error),
    /// The core decrypted, and Nokia's ROM digest does not prove its key.
    KeyNotProven,
}

/// The WD2 core `core` laid with its variant `variant`, when given, as Phoenix flashes them
/// (`ngfxe_fw_facade::wd2::lay`): the core decrypted, its key proven by Nokia's ROM digest as a decrypted image's stored
/// checksum proves another's, the variant's records in the core's window deciphered with the core's key. The lay the
/// factory's bring-up lay makes, written once here.
///
/// # Errors
///
/// [`PairRefusal`].
pub fn lay_pair(core: &FlashFile, variant: Option<&FlashFile>) -> Result<Laid, PairRefusal> {
    let laid = tools_lay(core, variant, &DecryptOpts::default()).map_err(PairRefusal::Lay)?;
    if checksum_closes(&laid.report) {
        Ok(laid)
    } else {
        Err(PairRefusal::KeyNotProven)
    }
}

/// The NOR dies of `board` in base order: the boot slot's banks, end to end in that order
/// (`ngfxe_catalogue::media::flash_dies`), as the line's node crate lays its boot medium.
///
/// # Errors
///
/// A die whose base or size the descriptors do not give, or a board that fits none.
pub fn banks(board: &Board) -> Result<Vec<FlashDie>, String> {
    let mut dies = ngfxe_catalogue::media::flash_dies(board)?;
    if dies.is_empty() {
        return Err(format!("board {} fits no NOR die to lay the build on", board.id));
    }
    dies.sort_by_key(|d| d.base);
    Ok(dies)
}

/// The boot slot's length: every bank's bytes.
fn slot_len(banks: &[FlashDie]) -> u64 {
    banks.iter().map(|b| u64::from(b.bytes)).sum()
}

/// The boot slot of `banks` laid from `flash` (read at flash addresses): each die's span of it in base order, erased
/// past what `flash` holds.
///
/// # Errors
///
/// A slot past this host's address space, or what reading `flash` fails with.
pub fn slot(flash: &dyn ReadAt, banks: &[FlashDie]) -> Result<Vec<u8>, String> {
    let total = usize::try_from(slot_len(banks)).map_err(|_| String::from("a boot slot past this host's memory"))?;
    let mut die = alloc::vec![ERASED; total];
    let mut at = 0usize;
    for b in banks {
        let size = b.bytes as usize;
        let base = u64::from(b.base);
        let held = (base.saturating_add(u64::from(b.bytes)))
            .min(flash.len())
            .saturating_sub(base) as usize;
        if held > 0 {
            let part = die
                .get_mut(at..at.saturating_add(held))
                .ok_or_else(|| String::from("a bank past the slot"))?;
            flash
                .read_exact_at(base, part)
                .map_err(|e| format!("the laid flash: {e}"))?;
        }
        at = at.saturating_add(size);
    }
    Ok(die)
}

/// A boot slot read at flash addresses: each bank's bytes at its base, erased between and past the banks (the CPU's
/// view of the dies).
pub struct FlashView<D> {
    die: D,
    /// Each bank's base, its offset in the slot and its size.
    banks: Vec<(u64, usize, usize)>,
    len: u64,
}

impl<D: AsRef<[u8]>> FlashView<D> {
    /// The view of the slot `die` laid from `banks` ([`slot`]).
    #[must_use]
    pub fn over(die: D, banks: &[FlashDie]) -> FlashView<D> {
        let mut at = 0usize;
        let mut out = Vec::with_capacity(banks.len());
        let mut len = 0u64;
        for b in banks {
            out.push((u64::from(b.base), at, b.bytes as usize));
            at = at.saturating_add(b.bytes as usize);
            len = len.max(u64::from(b.base).saturating_add(u64::from(b.bytes)));
        }
        FlashView { die, banks: out, len }
    }
}

impl<D: AsRef<[u8]> + ngfxe_bytes::MaybeSendSync> ReadAt for FlashView<D> {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let n = usize::try_from(self.len.saturating_sub(off)).map_or(buf.len(), |room| room.min(buf.len()));
        let Some(out) = buf.get_mut(..n) else {
            return Ok(0);
        };
        out.fill(ERASED);
        let end = off.saturating_add(n as u64);
        let die = self.die.as_ref();
        for &(base, at, size) in &self.banks {
            let (lo, hi) = (off.max(base), end.min(base.saturating_add(size as u64)));
            if lo >= hi {
                continue;
            }
            let from = at.saturating_add(lo.saturating_sub(base) as usize);
            let to = lo.saturating_sub(off) as usize;
            let k = hi.saturating_sub(lo) as usize;
            if let (Some(dst), Some(src)) = (
                out.get_mut(to..to.saturating_add(k)),
                die.get(from..from.saturating_add(k)),
            ) {
                dst.copy_from_slice(src);
            }
        }
        Ok(n)
    }
}

/// An image refusal at the image's stage.
fn refused(stage: OpenStage, why: String) -> OpenError {
    OpenError::new(stage, ExitKind::Refused, why)
}

/// What laying a pair failed with, in the run's words.
fn pair_refusal(name: &str, e: PairRefusal) -> OpenError {
    match e {
        PairRefusal::Lay(e) => refused(OpenStage::Image, format!("{name}: {e}")),
        PairRefusal::KeyNotProven => refused(
            OpenStage::Image,
            format!("{name}: decrypted, Nokia's ROM digest does not prove its key: not a core"),
        ),
    }
}

/// `bytes` parsed as a WD2 flash file named `name`.
fn flash_file(name: &str, bytes: &[u8], stage: OpenStage) -> Result<FlashFile, OpenError> {
    FlashFile::parse(bytes.to_vec(), &Limits::default()).map_err(|e| refused(stage, format!("{name}: {e}")))
}

/// The flash a pair laid reads as, with its drive: a [`Read`] of `form`.
fn read_laid(name: &str, form: Form, laid: &Laid) -> Result<Read, OpenError> {
    let drive = drive(&*laid.flash)
        .map_err(|e| refused(OpenStage::Image, format!("{name}: its ROM: {e}")))?
        .ok_or_else(|| {
            refused(
                OpenStage::Image,
                format!("{name}: laid, its flash holds no core ROM under one boot memory map"),
            )
        })?;
    Ok(Read {
        ident: identity(&drive),
        form,
        flash: laid.flash.clone(),
        window: laid.window.clone(),
        drive,
        die: None,
    })
}

/// The die `image` read as the boot slot of `board`'s NOR dies; `None` where its length is not that slot's or its
/// flash holds no WD2 core's ROM.
fn read_die(image: &[u8], board: &'static Board) -> Result<Option<Read>, OpenError> {
    let Ok(dies) = banks(board) else {
        return Ok(None);
    };
    if slot_len(&dies) != image.len() as u64 {
        return Ok(None);
    }
    let die: Arc<[u8]> = Arc::from(image);
    let flash: Source = Arc::new(FlashView::over(die.clone(), &dies));
    let Some(drive) = drive(&*flash).map_err(|e| refused(OpenStage::Image, format!("the die: its ROM: {e}")))? else {
        return Ok(None);
    };
    Ok(Some(Read {
        ident: identity(&drive),
        form: Form::Die { board: board.id },
        flash,
        window: window(image).unwrap_or(0..0),
        drive,
        die: Some(die),
    }))
}

/// The catalogue's family of the boards this platform's images run on (`ImagePlatform::family`), where this build
/// registers it.
fn family() -> Option<&'static Family> {
    let slug = IMAGE.family()?.slug();
    ngfxe_catalogue::CATALOGUE
        .families
        .iter()
        .copied()
        .find(|f| f.name == slug)
}

/// The family's products.
fn products() -> &'static [&'static ngfxe_desc::Product] {
    family().map_or(&[], |f| f.products)
}

/// The family's boards, in the catalogue's order, each once.
fn family_boards() -> Vec<&'static Board> {
    let mut out: Vec<&'static Board> = Vec::new();
    for b in products().iter().flat_map(|p| p.boards.iter().copied()) {
        if !out.iter().any(|x| core::ptr::eq(*x, b)) {
            out.push(b);
        }
    }
    out
}

/// The die `image` (named `name`) read as the boot slot of `board`, else of the first of the family's boards whose slot
/// is as long, in the catalogue's order, that names an identity (else the first that reads).
fn die(name: &str, image: &[u8], board: Option<&'static Board>) -> Result<Read, OpenError> {
    let wrong = |slots: Vec<String>| {
        refused(
            OpenStage::Die,
            format!(
                "{name} is {} bytes; a die is its board's boot slot, its NOR dies end to end in base order ({})",
                image.len(),
                if slots.is_empty() {
                    String::from("no board of the family is registered")
                } else {
                    slots.join(", ")
                }
            ),
        )
    };
    let slot_says = |b: &Board| banks(b).map_or(String::from("?"), |d| format!("{}: {}", b.id, slot_len(&d)));
    if let Some(b) = board {
        return read_die(image, b)?.ok_or_else(|| wrong(alloc::vec![slot_says(b)]));
    }
    let boards = family_boards();
    let mut first = None;
    for b in &boards {
        if let Some(r) = read_die(image, b)? {
            if r.ident.is_ok() {
                return Ok(r);
            }
            first.get_or_insert(r);
        }
    }
    first.ok_or_else(|| wrong(boards.iter().map(|b| slot_says(b)).collect()))
}

/// The family's registered builds whose pins name a core and a variant: the build, the core's and the variant's file
/// names.
fn pinned_pairs() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let builds = products().iter().flat_map(|p| p.builds.iter().copied());
    builds.filter_map(|b: &'static Build| {
        let pins = b.pins?;
        Some((b.id, pins.member(ImageRole::Mcu)?, pins.member(ImageRole::Ppm)?))
    })
}

/// The installer `image` (named `name`): the first registered build whose pinned core and variant it holds, the pair
/// laid. `Ok(None)` for a file the tools cannot open as a package, or one that holds no such pair.
fn installer(name: &str, image: &[u8]) -> Result<Option<Read>, OpenError> {
    let Ok(tools) = Tools::new(Config::default(), HostServices::default()) else {
        return Ok(None);
    };
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let Ok(root) = tools.open_source(ngfxe_bytes::Memory::source(image.to_vec()), name, &ctx) else {
        return Ok(None);
    };
    let member = |m: &str| {
        let n = ngfxe_fw_facade::package::find(&tools, root, m, &ctx).ok()?;
        ngfxe_fw_facade::package::bytes(&tools, n).ok()
    };
    for (build, core, variant) in pinned_pairs() {
        let Some(c) = member(core) else { continue };
        let Some(v) = member(variant) else { continue };
        let at = format!("{name}!{core}");
        let (c, v) = (
            flash_file(&at, &c, OpenStage::Image)?,
            flash_file(&format!("{name}!{variant}"), &v, OpenStage::Image)?,
        );
        let laid = lay_pair(&c, Some(&v)).map_err(|e| pair_refusal(&at, e))?;
        let form = Form::Installer {
            build,
            core: String::from(core),
            variant: String::from(variant),
        };
        return read_laid(name, form, &laid).map(Some);
    }
    Ok(None)
}

/// The WD2 image `image` (named `name`) read as the boot reads it ([`Form`]): a core laid with the variant `variant`
/// when given (its name and bytes), an installer's registered pair, or a laid die, read as `board`'s boot slot where
/// given, else as the registered boards' of the line ([`Read`]).
///
/// # Errors
///
/// [`OpenError`]: an image of none of the forms (a ROM dump among them), a variant given with a die or one that is no
/// variant's file, a core whose key its digest does not prove, a die no board's slot is as long as, a flash that holds
/// no WD2 core's ROM.
pub fn read(
    name: &str,
    image: &[u8],
    variant: Option<(&str, &[u8])>,
    board: Option<&'static Board>,
) -> Result<Read, OpenError> {
    let len = image.len() as u64;
    if is_dump(image, len) {
        return Err(refused(
            OpenStage::Image,
            format!(
                "{name} is a ROM dump (the core ROM as a running phone reads it from 0x50000000), not a flash: a run \
                 boots the flash a build lays, from its package, its core and variant, or a laid die"
            ),
        ));
    }
    if rom_layout(image, len).is_some() {
        if let Some((v, _)) = variant {
            return Err(refused(
                OpenStage::Ppm,
                format!("--ppm {v}: {name} is a laid die, which holds its variant already"),
            ));
        }
        return die(name, image, board);
    }
    if is_flash_file(image) {
        let core = flash_file(name, image, OpenStage::Image)?;
        let v = match variant {
            Some((vn, vb)) => {
                if !is_flash_file(vb) {
                    return Err(refused(
                        OpenStage::Ppm,
                        format!("--ppm {vn}: not a variant's flash file of its core's role"),
                    ));
                }
                Some(flash_file(vn, vb, OpenStage::Ppm)?)
            }
            None => None,
        };
        let laid = lay_pair(&core, v.as_ref()).map_err(|e| pair_refusal(name, e))?;
        let form = Form::Core {
            variant: variant.map(|(vn, _)| String::from(vn)),
        };
        return read_laid(name, form, &laid);
    }
    if let Some(r) = installer(name, image)? {
        return Ok(r);
    }
    Err(refused(
        OpenStage::Image,
        format!(
            "{name} is not a {PLATFORM} image: neither a core's or a variant's flash file (a Phoenix file of its \
             platform), a die headed by a core's boot block, nor an installer holding the core and variant a \
             registered build pins"
        ),
    ))
}

/// The catalogue's machine for `read` (named `name`) and `board`: as every opener resolves, by its identity, the
/// pairing or `--board`, with the board's card.
fn resolution(name: &str, read: &Read, board: Option<&str>) -> Result<Resolution, OpenError> {
    let identity = match &read.ident {
        Ok(id) => FirmwareIdentity {
            product: Some(&id.product),
            version: Some(&id.version),
            product_type: None,
            key: None,
        },
        Err(_) => FirmwareIdentity::default(),
    };
    let resolved = ngfxe_catalogue::resolve(&identity, board)
        .map_err(|refusal| OpenError::new(OpenStage::Board, ExitKind::Refused, format!("{name}: {}", refusal.why)))?;
    let card = ngfxe_catalogue::card::card(&resolved)
        .map_err(|why| OpenError::new(OpenStage::Silicon, ExitKind::Refused, why))?;
    if card.flash_base != LINK_BASE {
        return Err(refused(
            OpenStage::Silicon,
            format!(
                "{name} is linked for flash at 0x{LINK_BASE:08X}; silicon {} decodes it at 0x{:08X}",
                card.silicon_id, card.flash_base
            ),
        ));
    }
    Ok(Resolution {
        resolved,
        card,
        ident: read.ident.clone(),
        notes: Vec::new(),
    })
}

/// The registered board `id`, when given and registered; a board the catalogue does not know is its resolver's to
/// refuse.
fn board_named(id: Option<&str>) -> Option<&'static Board> {
    ngfxe_catalogue::CATALOGUE.board(id?)
}

/// The image a run names, staged as a run stages it.
fn staged<'a>(i: &LayInput<'a>) -> Result<&'a [u8], OpenError> {
    ngfxe_fw_write::lay::stage(i).map_err(|r| laying(r.into()))
}

/// Step 1: the WD2 image `spec` names, staged and read ([`read`], its core alone) and resolved to a board as every
/// opener resolves.
///
/// # Errors
///
/// [`OpenError`], each refusal with its words and exit status.
pub fn resolve(spec: &Spec<'_>, board: Option<&str>) -> Result<Resolution, OpenError> {
    let image = staged(&spec.image)?;
    let r = read(spec.image.name, image, None, board_named(board))?;
    resolution(spec.image.name, &r, board)
}

/// The boot slot of `read` on the NOR dies `dies`: the die as given, or the flash laid into the slot ([`slot`]).
fn slot_of(name: &str, read: &Read, dies: &[FlashDie]) -> Result<Vec<u8>, OpenError> {
    match &read.die {
        Some(die) if die.len() as u64 == slot_len(dies) => Ok(die.to_vec()),
        Some(die) => Err(refused(
            OpenStage::Die,
            format!(
                "{name} is {} bytes; this board's boot slot is {} bytes, its NOR dies end to end",
                die.len(),
                slot_len(dies)
            ),
        )),
        None => slot(&*read.flash, dies).map_err(|why| refused(OpenStage::Die, format!("{name}: {why}"))),
    }
}

/// What the identities and the flash check take of a laid slot: the core as its key covers it, from flash 0 to its
/// window's end.
fn laid_image(slot: &[u8], window: &Range<u32>) -> LaidImage {
    let span = (window.end as usize).min(slot.len());
    LaidImage {
        firmware: ngfxe_digest::fnv::fnv1a64_of(slot.get(..span).unwrap_or_default()),
        code: (LINK_BASE, u32::try_from(span).unwrap_or(u32::MAX)),
    }
}

/// The run's line for the slot laid from `read`.
fn slot_line(name: &str, read: &Read, dies: &[FlashDie]) -> String {
    let at: Vec<String> = dies.iter().map(|d| format!("0x{:08X} + {}", d.base, d.bytes)).collect();
    let what = match &read.form {
        Form::Core { variant: Some(v) } => format!("{name} laid with {v}"),
        Form::Core { variant: None } => format!("{name} laid alone"),
        Form::Installer { core, variant, .. } => format!("{name}: {core} laid with {variant}"),
        Form::Die { .. } => format!("{name}: a die"),
    };
    format!(
        "flash     {what}: the boot slot {} ({} bytes)",
        at.join(", "),
        slot_len(dies)
    )
}

/// Step 2: the WD2 image laid on the board `res` resolved: read again with the variant `--ppm` names, the boot slot laid
/// in the slot the node boots from.
///
/// # Errors
///
/// [`OpenError`]: `--pmm` (stage `Pmm`), `--ppm` with a die or one that is no variant (stage `Ppm`), `--flash` with a
/// core (stage `Die`), the read's refusals, a die that is not the board's slot, a line no node crate of this build
/// builds.
pub fn lay(res: Resolution, spec: &Spec<'_>, signatures: Signatures<'_>) -> Result<Opened, OpenError> {
    let name = spec.image.name;
    if let Some(p) = &spec.pmm {
        return Err(refused(
            OpenStage::Pmm,
            format!(
                "--pmm {}: {name} is a {PLATFORM} image; where its die keeps its permanent memory is not read",
                p.name
            ),
        ));
    }
    let image = staged(&spec.image)?;
    let variant = match &spec.ppm {
        Some(p) => Some((p.name, staged(p)?)),
        None => None,
    };
    let board = res.resolved.board;
    let r = read(name, image, variant, Some(board))?;
    if spec.flag == ImageFlag::Flash && r.die.is_none() {
        return Err(refused(
            OpenStage::Die,
            format!("--flash takes a whole die; {name} is a core's flash file: give it with --firmware"),
        ));
    }
    let dies = banks(board).map_err(|why| refused(OpenStage::Silicon, why))?;
    let slot = slot_of(name, &r, &dies)?;
    let image = laid_image(&slot, &r.window);
    let node = ResolvedNode {
        board,
        node: res.resolved.node,
    };
    let medium = ngfxe_assembly::boot_medium(&node).map_err(|e| crate::open::assembly_error(&e))?;
    // the landmarks are the ISA boundary the ROM's own tables name, for the node's tap; no signature set reads a WD2
    // image, so a file given is reported unused
    let landmarks = isa_landmarks(&r);
    let mut lines = alloc::vec![slot_line(name, &r, &dies)];
    if signatures.file.is_some() {
        lines.push(format!(
            "--signatures: unused, no signature set reads a {PLATFORM} image"
        ));
    }
    Ok(Opened {
        resolution: res,
        media: LaidMedia::one(medium, slot.into_boxed_slice()),
        beside: Vec::new(),
        image,
        landmarks,
        lines,
        kept: None,
    })
}

/// The landmarks of a WD2 image: the ISA boundary its ROM's tables name (`ngfxe_fw_facade::wd2::isa_boundary`), the two
/// entries the node's ISA tap watches (`ngfxe_emu_instruments::isa`); unavailable, in words, where a step of the
/// resolution fails.
fn isa_landmarks(r: &Read) -> LandmarkSource {
    match isa_boundary(&*r.flash) {
        Ok(Ok(b)) => LandmarkSource::Resolved(Landmarks {
            entries: alloc::vec![
                Landmark {
                    name: String::from(isa::DOWN),
                    value: Some(b.down),
                },
                Landmark {
                    name: String::from(isa::UP),
                    value: Some(b.up),
                },
            ],
        }),
        Ok(Err(why)) => LandmarkSource::Unavailable(format!("the ISA boundary: {why}")),
        Err(e) => LandmarkSource::Unavailable(format!("the ISA boundary: {e}")),
    }
}

/// A WD2 image named: its read, the machine it resolves to, the board's NOR dies, the die's SoC table and the media.
pub struct Named {
    /// The image as the boot reads it.
    pub read: Read,
    /// Which machine.
    pub resolution: Resolution,
    /// The board's NOR dies in base order ([`banks`]).
    pub dies: Vec<FlashDie>,
    /// The die's SoC table, as its node crate holds it (`ngfxe_assembly::soc_table`).
    pub soc: Vec<SocRow>,
    /// The media laid: the boot slot, in the slot the node boots from.
    pub media: LaidMedia,
}

impl core::fmt::Debug for Named {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Named")
            .field("read", &self.read)
            .field("board", &self.resolution.resolved.board.id)
            .field("dies", &self.dies)
            .field("soc", &self.soc.len())
            .finish_non_exhaustive()
    }
}

impl Named {
    /// The dies of [`Named::dies`] the file `f`'s bytes lie in, by index, in the order the CPU reads them.
    #[must_use]
    pub fn dies_of(&self, f: &RomFile) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for r in &f.flash {
            let at = self.dies.iter().position(|d| {
                let base = u64::from(d.base);
                r.start >= base && r.start < base.saturating_add(u64::from(d.bytes))
            });
            if let Some(i) = at
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        out
    }
}

/// The WD2 image `image` (named `name`) named with no run: read ([`read`], with `variant` laid over a core), resolved to
/// its board (`board`: `--board`'s id), the boot slot laid, the die's SoC table read.
///
/// # Errors
///
/// [`OpenError`]: the read's and the resolution's refusals, a die that is not the board's slot, a line no node crate of
/// this build builds.
pub fn named(
    name: &str,
    image: &[u8],
    variant: Option<(&str, &[u8])>,
    board: Option<&str>,
) -> Result<Box<Named>, OpenError> {
    let r = read(name, image, variant, board_named(board))?;
    let resolution = resolution(name, &r, board)?;
    let b = resolution.resolved.board;
    // a die read under another board's banks before the board was known is read again under this one's
    let again = matches!(&r.form, Form::Die { board: read_as } if *read_as != b.id);
    let r = if again { read(name, image, None, Some(b))? } else { r };
    let dies = banks(b).map_err(|why| refused(OpenStage::Silicon, why))?;
    let slot = slot_of(name, &r, &dies)?;
    let node = ResolvedNode {
        board: b,
        node: resolution.resolved.node,
    };
    let medium = ngfxe_assembly::boot_medium(&node).map_err(|e| crate::open::assembly_error(&e))?;
    let soc = ngfxe_assembly::soc_table(&node)
        .map_err(|e| crate::open::assembly_error(&e))?
        .unwrap_or_default();
    Ok(Box::new(Named {
        read: r,
        resolution,
        dies,
        soc,
        media: LaidMedia::one(medium, slot.into_boxed_slice()),
    }))
}

/// `ngfxe identify`'s answer for a WD2 image, as [`super::dct4::entry_only`] gives it for a DCT-4 one: the image read
/// ([`read`]), its identity the one its `sw.txt` spells, its entry the reset vector at flash 0 (an ARM `B`, as every
/// EKA1 ROM header's first word), then its ROM in a line.
#[must_use]
pub fn entry_only(name: &str, image: &Input<Vec<u8>>, quiet: bool) -> EntryOnly {
    let mut out = EntryOnly {
        identity: None,
        entry: None,
        word: 0,
        branch_at: LINK_BASE,
        stdout: Vec::new(),
        stderr: Vec::new(),
        exit: ExitKind::Ok,
        platform: THIS,
    };
    let Some(staged) = entry_staged(name, image, &mut out) else {
        return out;
    };
    let r = match read(name, staged, None, None) {
        Ok(r) => r,
        Err(e) => {
            out.stderr.extend(e.lines.iter().map(|l| format!("ngfxe: {l}")));
            out.exit = e.exit;
            return out;
        }
    };
    let mut vector = [0u8; 4];
    out.word = r
        .flash
        .read_exact_at(u64::from(LINK_BASE), &mut vector)
        .map_or(0, |()| u32::from_le_bytes(vector));
    out.identity = r.ident.as_ref().ok().cloned();
    if let (Some(id), false) = (&out.identity, quiet) {
        out.stdout.push(format!(
            "firmware  {}  V {}  {}  (sw.txt, its V at 0x{:08X})",
            id.product, id.version, id.date, id.va
        ));
    }
    match decode_branch(out.word, LINK_BASE.wrapping_add(8)) {
        Some(e) => {
            out.entry = Some(e);
            out.stdout.push(format!(
                "entry     0x{e:08X}   (the reset vector at 0x{LINK_BASE:08X}: a core's ROM header)"
            ));
        }
        None => {
            out.stderr.push(format!(
                "ngfxe: {name}: the word at 0x{LINK_BASE:08X} is 0x{:08X}, not an always-condition ARM B",
                out.word
            ));
            out.exit = ExitKind::Undecodable;
        }
    }
    if !quiet {
        out.stdout.push(rom_line(&r));
    }
    out
}

/// The ROM's line: its files, from where, under which map; with an extension ROM, the drive's files.
fn rom_line(r: &Read) -> String {
    let d = &r.drive;
    let core = format!(
        "rom       {} files from 0x{:08X} under the boot memory map at 0x{:08X} ({} rows)",
        d.core.files.len(),
        d.core.base,
        d.map.at,
        d.map.rows.len()
    );
    match &d.extension {
        Some(x) => format!(
            "{core}; with the extension ROM at 0x{:08X}, {} on the drive",
            x.base,
            d.files().len()
        ),
        None => core,
    }
}

#[cfg(test)]
mod tests;
