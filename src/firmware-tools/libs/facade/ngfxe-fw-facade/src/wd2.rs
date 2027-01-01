// SPDX-License-Identifier: MPL-2.0

//! WD2 (UPP_WD2, Symbian OS on EKA1): a core and its variant laid as Phoenix flashes them ([`lay`]), a variant's
//! extension ROM read ([`extension`], [`variant_facts`]), where a WD2 core's ROM lies in a flash space, the rule the
//! default registry's Symbian formats list it by ([`rom_layout`]), which a ROM dump is told from ([`is_dump`]), and the
//! ROM drive a laid flash holds, listed as the CPU reads it ([`drive`]), named by its version file ([`identity`]).
//! [`is_flash_file`] tells a WD2 flash file by its header, and [`window`] reads the window a core's header names.
//! [`dump`] compares a ROM dump with its build laid. [`isa_boundary`] finds the two entries every frame between Symbian
//! and the cellular software crosses by the ROM's own tables: the channel driver's directory entry, its image header,
//! its exports and its DLL reference table.
//!
//! | Fact | Evidence |
//! |---|---|
//! | A variant (Phoenix's `PpmId`, the language and operator pack) writes its core's boot block again (flash `0x0`–`0x12B`, `0x164`–`0xFFFF`), re-stamped in four places (`iTime`, `iCheckSum`, the two words at `0x180`, digest entry 0), and its EKA1 extension ROM in chip select 1 (from `0x02A00000`, `0x02B00000` or `0x02C00000` by build) | \[C:run: 448 of 448 variants of one WD2 phone, report 2026-12-10 §3.5\] |
//! | Its records in the core's window (three, `[0xA000, 0x10000)`) carry the core's ciphertext: deciphered with the core's key, both digests match | \[C:run; D\] |
//! | The die holds plaintext in the window: the boot's digest check reads it through the CPU before anything could decipher it | \[C:fw: the check; D: who deciphers, report §4.9\] |
//! | Phoenix writes the core's file, then the variant's; a file's `C8` areas are erased before its records are written | \[D: the flashing order; the variant's areas are its first 64 KiB and its extension's blocks, so on the files read both orders give the same die\] |
//! | A variant's extension ROM lies where digest entry 0 (its written range) lies under the boot memory map; its header is EKA1's, its base that entry's first address | \[C:run: 119 of 119 variants extracted\] |
//!
//! The laid flash is a sparse source over the two files and the deciphered bytes (the core's window and the variant's
//! records in it): nothing larger than the window is copied, and every byte no record wrote is a hole that reads
//! `0xFF`.

use std::ops::Range;
use std::sync::Arc;

use ngfxe_bytes::{Memory, ReadAt, Source, Sparse, SparseExtent};
use ngfxe_fmt_phoenix::{FlashContent, Phoenix};
use ngfxe_fmt_symbian::format::{ImageKind, LAYOUT_HEAD};
use ngfxe_fmt_symbian::image::{HEADER_LEN, ImageHeader};
use ngfxe_fmt_symbian::rom::{ExtRomHeader, Kernel, RomHeader};
use ngfxe_fmt_symbian::romdir::{self, VMem, Window as RomWindow};
use ngfxe_fmt_symbian::{Piece, RomLayout};
use ngfxe_fw_core::{Error, Limits};
use ngfxe_fw_crypt::Report;
use ngfxe_fw_crypt::lqc::Engine;
use ngfxe_fw_crypt::tiku::Window;
use ngfxe_fw_mcu::ident::{FwIdent, IdentError, Rule};
use ngfxe_fw_mcu::wd2;
/// Nokia's ROM digests read over a flash as the boot reads them (`ngfxe_fw_mcu::wd2`), and the ids of their two
/// entries: what the factory holds a die it lays to, and the tests a lay.
pub use ngfxe_fw_mcu::wd2::{CORE_ENTRY, Checked, EXTENSION_ENTRY, Reading, check};

use crate::decrypt::{DecryptOpts, decrypt_with_cpu};
use crate::phoenix::FlashFile;

pub mod dump;

/// The fill of every byte no record wrote: erased NOR. The boot block's FAID area ([`dump::FAID_AREA`]) is one such
/// hole and is left `0xFF` on purpose, as DCT-4's at `0x0100002C` is: the phone's own FAID is never made up.
const FILL: u8 = 0xFF;
/// A WD2 boot block's bytes read for its maps and digest table: through the table's end.
const BOOT: u64 = 0x8F30;
/// A WD2 header's first bytes, where the window descriptor lies.
const HEAD: u64 = 0x200;
/// The provenance of the laid flash's runs from the core's file.
const CORE: u32 = 0;
/// The provenance of the laid flash's runs from the variant's file.
const VARIANT: u32 = 1;

/// A WD2 core and its variant laid as Phoenix flashes them.
#[derive(Clone)]
pub struct Laid {
    /// The flash from address 0 as the CPU reads it: the core's records with its window deciphered, then the
    /// variant's, its records in the core's window deciphered with the core's key and its erase areas cleared first.
    /// Every byte no record wrote is a hole and reads `0xFF`. It ends with the last byte either file writes or erases:
    /// both chip selects of a WD2 core's ROM (the 7610's CS0 from 0, CS1 from `0x02000000`).
    pub flash: Source,
    /// The core's decrypt report (public: never the key). [`crate::decrypt::checksum_closes`] on it says whether
    /// Nokia's digest proved the core's key.
    pub report: Report,
    /// The core's plaintext as its decrypt gives it: its CPU space from flash 0 through its window's end, holes `0xFF`
    /// (the build's MCU image, which its pins key; the laid flash differs from it where the variant re-stamps).
    pub plain: Arc<[u8]>,
    /// The core's window, `[start, end)` as its header names it: the range laid deciphered.
    pub window: Range<u32>,
    /// The variant's extension ROM's first flash address, when a variant was laid and its digest entry places one.
    pub extension_at: Option<u64>,
    /// The flash the two files' erase areas (`C8`) clear, the core's then the variant's. A hole inside one reads erased
    /// on the phone; one outside every area keeps what the flash held before ([`dump::Kind::Unerased`]).
    pub erased: Vec<Range<u64>>,
}

impl core::fmt::Debug for Laid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Laid")
            .field("len", &self.flash.len())
            .field("outcome", &self.report.outcome)
            .field("extension_at", &self.extension_at)
            .finish_non_exhaustive()
    }
}

/// A run of the laid flash: `range` (flash addresses) reads `src` from `src_off`.
#[derive(Clone)]
struct Run {
    range: Range<u64>,
    src: Source,
    src_off: u64,
    seg: u32,
}

impl Run {
    /// The part of the run from `from` to `to` (inside it).
    fn part(&self, from: u64, to: u64) -> Run {
        Run {
            range: from..to,
            src: self.src.clone(),
            src_off: self.src_off.saturating_add(from.saturating_sub(self.range.start)),
            seg: self.seg,
        }
    }
}

/// `runs` with every byte of `cut` taken out: a run split around each cut range.
fn subtract(runs: Vec<Run>, cut: &[Range<u64>]) -> Vec<Run> {
    let mut cut: Vec<&Range<u64>> = cut.iter().filter(|c| c.start < c.end).collect();
    cut.sort_by_key(|c| c.start);
    let mut out = Vec::with_capacity(runs.len());
    for r in runs {
        let mut at = r.range.start;
        for c in &cut {
            if c.end <= at {
                continue;
            }
            if c.start >= r.range.end {
                break;
            }
            if c.start > at {
                out.push(r.part(at, c.start));
            }
            at = at.max(c.end);
            if at >= r.range.end {
                break;
            }
        }
        if at < r.range.end {
            out.push(r.part(at, r.range.end));
        }
    }
    out
}

/// `range` cut at the window's bounds: `(part, inside the window)`, the empty parts left out.
fn by_window(range: &Range<u64>, window: &Range<u64>) -> Vec<(Range<u64>, bool)> {
    let (s, e) = (range.start, range.end);
    let cuts = [
        (s..e.min(window.start), false),
        (s.max(window.start)..e.min(window.end), true),
        (s.max(window.end)..e, false),
    ];
    cuts.into_iter().filter(|(r, _)| r.start < r.end).collect()
}

/// The inclusive erase areas `areas` as half-open ranges.
fn erase_ranges(areas: &[(u32, u32)]) -> Vec<Range<u64>> {
    areas
        .iter()
        .map(|&(a, z)| u64::from(a)..u64::from(z).saturating_add(1))
        .collect()
}

/// The end of what `f` touches: its CPU space's end and its erase areas'.
fn touched(f: &FlashFile) -> u64 {
    let space = f.model.cpu().map_or(0, |v| v.base.saturating_add(v.len));
    erase_ranges(&f.erase_areas())
        .iter()
        .map(|r| r.end)
        .fold(space, u64::max)
}

/// Whether `f` is a WD2 flash file (its `C2` and its payload's role).
fn wd2_file(f: &FlashFile) -> bool {
    f.model.role == FlashContent::McuWd2
}

/// The window a WD2 core's header names, `[start, end)` (its descriptor at `+0x174`, where TIKU's header keeps it): the
/// range a core's file holds enciphered and a laid die holds deciphered. `None` where the header names none.
#[must_use]
pub fn window(head: &[u8]) -> Option<Range<u32>> {
    head.get(..HEAD as usize)
        .and_then(Window::parse)
        .map(|w| w.start..w.end)
}

/// The rules a WD2 package's product-type file gives, for a package of the product `designator` that holds none: its
/// product codes' files name each one's core (`ImageFile`) and variant (`PpmId`), and a variant's file is named by
/// its id (`PPMFile=?`). The 7610's packages with the file hold just these (EA 7.0's `RH_51.ini`: `ImageFile` empty,
/// `PPMFile=?`) \[C:fw\]; EA 5.03 holds none, its codes' files at its installation set's top beside the cores and
/// the variants \[C:fw\]. A package read by these rules is read at that top only. `None` for a designator the rules'
/// text cannot carry.
#[must_use]
pub fn type_rules(designator: &str) -> Option<ngfxe_fmt_dp::manifest::ProductTypeIni> {
    let text = format!("[ProductInfo]\nProductType={designator}\n[Flashing]\nImageFile=\nPPMFile=?\n");
    let ini = ngfxe_fmt_dp::ini::Ini::parse(text.as_bytes());
    ngfxe_fmt_dp::manifest::ProductTypeIni::from_ini(&ini)
}

/// Whether `bytes` are a WD2 flash file, a core or a variant: a Phoenix file of the McuWd2 role (its `C2` token `WD2
/// BT2`, its first record at flash 0), as [`lay`] takes them. Read from the file's header and records, nothing copied.
#[must_use]
pub fn is_flash_file(bytes: &[u8]) -> bool {
    Phoenix::parse(bytes, &Limits::default()).is_ok_and(|m| m.role == FlashContent::McuWd2)
}

/// Lays the WD2 core `core` and, when given, its variant `variant` as Phoenix flashes them ([`Laid`]): the core
/// decrypted and verified as [`crate::decrypt::decrypt_file`] does it, its records laid with the window's plaintext;
/// then the variant's erase areas cleared and its records laid, each byte of them inside the core's window deciphered
/// with the core's key (halfwords at their flash addresses). [`ngfxe_fw_mcu::wd2::check`] over the result reads both
/// digest entries as the boot does.
///
/// # Errors
/// [`Error::InvalidArg`] for a file that is no WD2 flash file, a core whose space does not start at flash 0 or names
/// no window; [`Error::Mismatch`] for a variant whose header names another window than its core's; what decrypting
/// the core fails with ([`crate::decrypt::decrypt_file`]'s); what reading the files fails with.
pub fn lay(core: &FlashFile, variant: Option<&FlashFile>, opts: &DecryptOpts) -> Result<Laid, Error> {
    if !wd2_file(core) || variant.is_some_and(|v| !wd2_file(v)) {
        return Err(Error::InvalidArg {
            what: "a WD2 core and variant: Phoenix files of the McuWd2 role",
        });
    }
    let (d, cpu) = decrypt_with_cpu(core, opts)?;
    if d.base != 0 {
        return Err(Error::InvalidArg {
            what: "a WD2 core: its CPU space starts at flash 0",
        });
    }
    let Some(w) = d.plain.get(..0x200).and_then(Window::parse) else {
        return Err(Error::InvalidArg {
            what: "a WD2 core: its header names its window at +0x174",
        });
    };
    let window = u64::from(w.start)..u64::from(w.end);
    let Some(spec) = ngfxe_fw_crypt::ladder::spec_of(d.report.cipher) else {
        return Err(Error::Internal);
    };
    let view = core.model.cpu().ok_or(Error::InvalidArg {
        what: "a container without a CPU address space",
    })?;
    // the core: the decrypted region from the plaintext, the rest of its records from its file
    let plain_end = d.plain.len() as u64;
    let plain_bytes: Arc<[u8]> = Arc::from(d.plain);
    let plain: Source = Arc::new(Memory::from_arc(plain_bytes.clone()));
    let mut runs: Vec<Run> = Vec::new();
    for r in &view.runs {
        let (s, e) = (r.range.start, r.range.end);
        if s < plain_end {
            runs.push(Run {
                range: s..e.min(plain_end),
                src: plain.clone(),
                src_off: s,
                seg: CORE,
            });
        }
        if e > plain_end {
            let a = s.max(plain_end);
            runs.push(Run {
                range: a..e,
                src: cpu.clone(),
                src_off: a,
                seg: CORE,
            });
        }
    }
    let mut end = touched(core);
    let mut extension_at = None;
    let mut erased = erase_ranges(&core.erase_areas());
    if let Some(v) = variant {
        let (vbase, vcpu) = v.flash_cpu()?;
        let vbase = u64::from(vbase);
        let variant_view = v.model.cpu().ok_or(Error::InvalidArg {
            what: "a container without a CPU address space",
        })?;
        // its header, where it writes one, names its core's window
        if vbase == 0 && vcpu.len() >= HEAD {
            let mut head = [0u8; HEAD as usize];
            vcpu.read_exact_at(0, &mut head)?;
            if Window::parse(&head).is_some_and(|vw| vw != w) {
                return Err(Error::Mismatch {
                    node: None,
                    what: "the variant's header names another window than its core's: not this core's variant".into(),
                });
            }
        }
        let engine = Engine::new(spec);
        let mut laid: Vec<Run> = Vec::new();
        for r in &variant_view.runs {
            let range = vbase.saturating_add(r.range.start)..vbase.saturating_add(r.range.end);
            for (part, inside) in by_window(&range, &window) {
                let src_off = part.start.saturating_sub(vbase);
                if !inside {
                    laid.push(Run {
                        range: part,
                        src: vcpu.clone(),
                        src_off,
                        seg: VARIANT,
                    });
                    continue;
                }
                // the core's ciphertext: deciphered with the core's key, whole halfwords at their flash addresses
                let n = usize::try_from(part.end.saturating_sub(part.start)).map_err(|_| Error::Internal)?;
                let mut buf = vec![0u8; n];
                vcpu.read_exact_at(src_off, &mut buf)?;
                let lead = usize::from(part.start % 2 == 1);
                let halves = n.saturating_sub(lead) & !1;
                let at = u32::try_from(part.start.saturating_add(lead as u64)).map_err(|_| Error::Internal)?;
                if let Some(b) = buf.get_mut(lead..lead.saturating_add(halves)) {
                    engine.decrypt(b, at, d.key.expose());
                }
                laid.push(Run {
                    range: part,
                    src: Arc::new(Memory::new(buf)),
                    src_off: 0,
                    seg: VARIANT,
                });
            }
        }
        let mut cut = erase_ranges(&v.erase_areas());
        cut.extend(laid.iter().map(|r| r.range.clone()));
        runs = subtract(runs, &cut);
        runs.extend(laid);
        end = end.max(touched(v));
        extension_at = extension_place(v)?.map(|(_, flash)| flash.start);
        erased.extend(erase_ranges(&v.erase_areas()));
    }
    runs.sort_by_key(|r| r.range.start);
    let extents = runs
        .into_iter()
        .map(|r| SparseExtent {
            range: r.range,
            src: r.src,
            src_off: r.src_off,
            seg: r.seg,
        })
        .collect();
    Ok(Laid {
        flash: Arc::new(Sparse::new(extents, FILL, end)?),
        report: d.report,
        plain: plain_bytes,
        window: w.start..w.end,
        extension_at,
        erased,
    })
}

/// The boot block of a WD2 file's CPU space (`cpu`, from flash 0): its first [`BOOT`] bytes, or fewer.
fn boot_of(cpu: &Source) -> Result<Vec<u8>, Error> {
    ngfxe_fw_core::read::read_upto(cpu, 0, BOOT)
}

/// The digest of its core's ROM that the boot block of the WD2 file `f` holds (entry [`CORE_ENTRY`]), lower-case hex: a
/// core's own, and its variants', which write the block again and repeat it. So a variant is known to be one core's
/// whatever the two files' names. `None` for no WD2 file, and for one without the entry.
#[must_use]
pub fn core_digest(f: &FlashFile) -> Option<String> {
    let (base, cpu) = f.flash_cpu().ok().filter(|_| wd2_file(f))?;
    let boot = boot_of(&cpu).ok().filter(|_| base == 0)?;
    let entry = wd2::digests(&boot)?.into_iter().find(|d| d.entry == CORE_ENTRY)?;
    Some(ngfxe_digest::Hex(&entry.md5).to_string())
}

/// Where the variant `v`'s extension ROM lies: digest entry 0 (its first virtual address) and its flash ranges under
/// the boot memory map, inside `v`'s CPU space; `None` for no WD2 file, a core alone (entry 0 all ones) or an entry
/// the map does not place.
fn extension_place(v: &FlashFile) -> Result<Option<(u32, Range<u64>)>, Error> {
    if !wd2_file(v) {
        return Ok(None);
    }
    let (base, cpu) = v.flash_cpu()?;
    if base != 0 {
        return Ok(None);
    }
    let boot = boot_of(&cpu)?;
    let Some(e0) = wd2::digests(&boot)
        .unwrap_or_default()
        .into_iter()
        .find(|d| d.entry == EXTENSION_ENTRY)
    else {
        return Ok(None);
    };
    let len = cpu.len();
    let placed = wd2::rom_map(&boot, len).and_then(|m| m.rom_flash(e0.first, e0.last));
    // one run of flash, inside the file's space: the extension ROM the boot finds by its header
    match placed.as_deref() {
        Some([r]) if r.end <= len && u64::from(e0.last.saturating_sub(e0.first)) < wd2::MAX_RANGE => {
            Ok(Some((e0.first, r.clone())))
        }
        _ => Ok(None),
    }
}

/// A WD2 variant's extension ROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// Its virtual base, `iRomBase`.
    pub base: u32,
    /// Its first flash address.
    pub flash: u64,
    /// Its bytes, as its file writes them.
    pub bytes: Vec<u8>,
}

/// The extension ROM of the WD2 variant `v`: where its digest entry 0 lies under its boot memory map, an EKA1
/// `TExtensionRomHeader` whose base is that entry's first address. `None` for a core, another file, or bytes there that
/// are no such header.
///
/// # Errors
/// What reading the file fails with; a buffer the host cannot hold ([`Error::NoMem`]).
pub fn extension(v: &FlashFile) -> Result<Option<Extension>, Error> {
    let Some((base, flash)) = extension_place(v)? else {
        return Ok(None);
    };
    let (_, cpu) = v.flash_cpu()?;
    let bytes = ngfxe_fw_core::read::read_upto(&cpu, flash.start, flash.end.saturating_sub(flash.start))?;
    let ok = ExtRomHeader::parse(&bytes).is_some_and(|h| h.kernel == Kernel::Eka1 && h.base == base);
    Ok(ok.then_some(Extension {
        base,
        flash: flash.start,
        bytes,
    }))
}

/// What a WD2 variant says of itself, read from its extension ROM's tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VariantFacts {
    /// Its id, as its `lang.txt` states it (`26`).
    pub id: Option<String>,
    /// Its languages: the `.rNN` suffixes of the resources its tree names, Symbian's `TLanguage` codes, ascending
    /// ([`ngfxe_fmt_symbian::resource_language`]).
    pub languages: Vec<u16>,
    /// The type designator its `sw.txt` states (`RH-51`), which the phone it is laid in takes for its own.
    pub product: Option<String>,
}

/// The facts of the WD2 variant `v` ([`VariantFacts`]); `None` when it holds no extension ROM ([`extension`]).
///
/// # Errors
/// As [`extension`].
pub fn variant_facts(v: &FlashFile) -> Result<Option<VariantFacts>, Error> {
    let Some(x) = extension(v)? else {
        return Ok(None);
    };
    let Some(s) = ngfxe_fmt_symbian::summarise(&x.bytes).filter(|s| s.kind == ImageKind::ExtRom(Kernel::Eka1)) else {
        return Ok(None);
    };
    let id = s
        .versions
        .iter()
        .find(|(name, _)| name == "lang.txt")
        .map(|(_, text)| {
            text.trim_matches(|c: char| c.is_control() || c.is_whitespace())
                .to_owned()
        })
        .filter(|t| !t.is_empty());
    let product = s
        .versions
        .iter()
        .find(|(name, _)| name == "sw.txt")
        .and_then(|(_, text)| identity_of(text).ok())
        .map(|id| id.product);
    Ok(Some(VariantFacts {
        id,
        languages: s.languages,
        product,
    }))
}

/// `pieces` (virtual starts and flash ranges) as the Symbian formats' pieces of a node of `len` bytes, each clipped to
/// the node; a piece wholly past it is left out.
fn clipped(pieces: Vec<(u32, Range<u64>)>, len: u64) -> Vec<Piece> {
    pieces
        .into_iter()
        .filter(|(_, r)| r.start < len)
        .map(|(virt, r)| Piece {
            virt,
            at: r.start,
            len: r.end.min(len).saturating_sub(r.start),
        })
        .collect()
}

/// Where a WD2 core's ROM lies in a flash space from address 0 (`head`: its first bytes; `len`: its length), and the
/// extension ROM a variant's digest entry 0 places in it: the rule the default registry gives the Symbian formats
/// (`ngfxe_fmt_symbian::formats_with`), so `…!/@flash:cpu` lists die 1's files and a variant's flash space reads as its
/// extension ROM.
///
/// It applies to an EKA1 `TRomHeader` at [`wd2::ROM_BASE`] heading a boot block with Nokia's digest table (its core
/// entry) and a boot memory map: the ROM's virtual space, from `iRomBase` for `iRomSize` bytes or as far as the map's
/// flash rows reach, laid by the map, each piece clipped to the flash space. Where a core carries several maps (the
/// 6600's up to 3.49.2, the 3650's, the N-Gage QD's \[C:fw\]), the map is the one its digest table's core entry lies
/// whole in ([`wd2::rom_map`]), which is the range the boot checks. The extension is where entry 0 lies, whole inside
/// the space and past the core ROM's own extent, as an extension ROM extends its core \[C:fw: the 7610's from
/// `0x51A00000`, past `iRomSize`\]. `None` for a ROM dump ([`is_dump`]), which holds the ROM's virtual space, and for
/// every other image; each is read as one run.
#[must_use]
pub fn rom_layout(head: &[u8], len: u64) -> Option<RomLayout> {
    if is_dump(head, len) {
        return None;
    }
    let h = RomHeader::parse(head).filter(|h| h.kernel == Kernel::Eka1 && h.base == wd2::ROM_BASE)?;
    let table = wd2::digests(head)?;
    table.iter().find(|d| d.entry == CORE_ENTRY)?;
    let map = wd2::rom_map(head, len)?;
    let extent = u64::from(h.size).min(map.rom_len());
    let rom_end = u64::from(h.base).checked_add(extent)?;
    let last = u32::try_from(rom_end.checked_sub(1)?).ok()?;
    let rom = clipped(map.rom_pieces(h.base, last)?, len);
    if rom.is_empty() {
        return None;
    }
    let extension = table
        .iter()
        .find(|d| d.entry == EXTENSION_ENTRY && u64::from(d.first) >= rom_end)
        .and_then(|d| map.rom_pieces(d.first, d.last))
        .filter(|p| p.iter().all(|(_, r)| r.end <= len))
        .map(|p| clipped(p, len))
        .unwrap_or_default();
    Some(RomLayout { rom, extension })
}

/// Whether `head`, the first bytes of an image `len` bytes long, is a WD2 ROM dump: a core ROM's virtual space as a
/// running phone reads it, from `iRomBase` for `iRomSize` bytes (what a dumper run on the phone saves), headed by a WD2
/// core's boot block (an EKA1 `TRomHeader` at [`wd2::ROM_BASE`] and Nokia's digest table with its core entry). Its
/// bytes are virtual, not flash: die 1's part of the ROM follows die 0's. A WD2 flash space is longer, its die 1 from
/// `0x02000000`, past every core's `iRomSize` \[C:fw: `0x1800000` to `0x1B00000` on the 7610's builds; R: eight dumps of
/// WD2 phones, each exactly `iRomSize` long\].
#[must_use]
pub fn is_dump(head: &[u8], len: u64) -> bool {
    RomHeader::parse(head)
        .is_some_and(|h| h.kernel == Kernel::Eka1 && h.base == wd2::ROM_BASE && u64::from(h.size) == len)
        && wd2::digests(head).is_some_and(|t| t.iter().any(|d| d.entry == CORE_ENTRY))
}

/// The most entries a tree's walk keeps here: a WD2 drive lists a few thousand files (2,495 on the 7610's \[C:hw\]); the
/// bound is for a hostile tree.
const DRIVE_ENTRIES: usize = 0x1_0000;

/// A file of a WD2 ROM drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomFile {
    /// Its path from the drive's root, `/`-separated, as its tree spells it.
    pub path: String,
    /// Its length in bytes.
    pub size: u32,
    /// Its first virtual address (`iAddressLin`).
    pub address: u32,
    /// The flash its bytes lie in, in the order the CPU reads them: the boot memory map's reading of its range
    /// ([`ngfxe_fw_mcu::wd2::BootMap::rom_flash`]). Empty for an empty file, and for one the map does not place.
    pub flash: Vec<Range<u64>>,
}

/// A ROM's tree, as its directory walk lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RomTree {
    /// The ROM's first virtual address (`iRomBase`).
    pub base: u32,
    /// Its files, in directory order.
    pub files: Vec<RomFile>,
    /// Its directories.
    pub dirs: usize,
    /// Why the walk stopped early, when it did.
    pub stop: Option<String>,
    /// The version files of its tree whose bytes lie in the ROM (`sw.txt`, `model.txt`, `lang.txt`, `langsw.txt`):
    /// `(file name, text)`, each line break as the files spell it (`\n`) read as one
    /// ([`ngfxe_fmt_symbian::summarise`]).
    pub versions: Vec<(String, String)>,
}

/// The ROM drive of a WD2 flash space (the phone's `Z:`), as the CPU reads it through the core's boot memory map
/// ([`drive`]): the core ROM's tree, which reaches die 1 where the map lays the core's virtual space past die 0, and the
/// tree of an extension ROM a variant laid with its core holds where digest entry 0 places it.
///
/// The drive lists the extension's tree over the core's: a path both trees hold is the extension's file. On the
/// 7610 the extension's tree is the whole drive, the core's files among it \[C:run: its first build with its variant
/// `.26`: the core's tree 1,523 files, the extension's 2,495, the drive 2,495; C:hw: the phone's `Z:` lists 2,495, run
/// E0006\].
#[derive(Clone, Debug)]
pub struct Drive {
    /// The boot memory map the ROM is read under: the core's one map.
    pub map: wd2::BootMap,
    /// The core ROM's tree.
    pub core: RomTree,
    /// The extension ROM's tree, when a variant's extension ROM lies where digest entry 0 places it.
    pub extension: Option<RomTree>,
}

impl Drive {
    /// The drive's files: the extension's tree over the core's, a path both hold the extension's (Symbian's paths
    /// compare without case), in the core's order and then the extension's.
    #[must_use]
    pub fn files(&self) -> Vec<&RomFile> {
        let Some(x) = &self.extension else {
            return self.core.files.iter().collect();
        };
        let mut by_path: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        let mut out: Vec<&RomFile> = Vec::with_capacity(self.core.files.len().saturating_add(x.files.len()));
        for f in self.core.files.iter().chain(&x.files) {
            match by_path.entry(f.path.to_ascii_lowercase()) {
                std::collections::btree_map::Entry::Occupied(at) => {
                    if let Some(slot) = out.get_mut(*at.get()) {
                        *slot = f;
                    }
                }
                std::collections::btree_map::Entry::Vacant(v) => {
                    v.insert(out.len());
                    out.push(f);
                }
            }
        }
        out
    }

    /// The trees, the extension's first.
    fn trees(&self) -> impl Iterator<Item = &RomTree> {
        self.extension.iter().chain(core::iter::once(&self.core))
    }

    /// The drive's file at `path` (compared without case): the extension's over the core's.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&RomFile> {
        self.trees()
            .find_map(|t| t.files.iter().find(|f| f.path.eq_ignore_ascii_case(path)))
    }

    /// The text of the version file `name` (`sw.txt`), the extension's over the core's.
    #[must_use]
    pub fn version(&self, name: &str) -> Option<&str> {
        self.trees().find_map(|t| {
            t.versions
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, text)| text.as_str())
        })
    }
}

/// `len` bytes of `flash` at `at`, the buffer allocated fallibly.
fn bytes_at(flash: &dyn ReadAt, at: u64, len: u64) -> Result<Vec<u8>, Error> {
    let n = usize::try_from(len).map_err(|_| Error::NoMem { wanted: len })?;
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::NoMem { wanted: len })?;
    v.resize(n, 0);
    flash.read_exact_at(at, &mut v)?;
    Ok(v)
}

/// A ROM's virtual space from its first piece's address: the pieces' bytes end to end, as far as they follow on one
/// another (a layout's pieces do: the map's flash rows from the ROM's base, in order).
fn virtual_space(flash: &dyn ReadAt, pieces: &[Piece]) -> Result<Vec<u8>, Error> {
    let mut out: Vec<u8> = Vec::new();
    let Some(first) = pieces.first() else {
        return Ok(out);
    };
    let mut next = u64::from(first.virt);
    for p in pieces {
        if u64::from(p.virt) != next {
            break;
        }
        out.extend(bytes_at(flash, p.at, p.len)?);
        next = next.saturating_add(p.len);
    }
    Ok(out)
}

/// The tree whose root directory list is at `root` over `vm`, its files placed in flash by `map`, its version files
/// read from `image` (the ROM's own space, its header first).
fn tree(map: &wd2::BootMap, vm: &VMem<'_>, base: u32, root: u32, image: &[u8]) -> RomTree {
    let listing = romdir::walk(vm, root, DRIVE_ENTRIES);
    let files = listing
        .files()
        .map(|e| RomFile {
            path: e.path.clone(),
            size: e.size,
            address: e.address,
            flash: e
                .address
                .checked_add(e.size.saturating_sub(1))
                .filter(|_| e.size > 0)
                .and_then(|last| map.rom_flash(e.address, last))
                .unwrap_or_default(),
        })
        .collect();
    RomTree {
        base,
        files,
        dirs: listing.entries.iter().filter(|e| e.dir).count(),
        stop: listing.stop.map(|s| format!("{s:?}")),
        versions: ngfxe_fmt_symbian::summarise(image)
            .map(|s| s.versions)
            .unwrap_or_default(),
    }
}

/// The ROM drive of `flash`, a WD2 flash space from address 0 as the CPU reads it (a core laid with its variant,
/// [`lay`]; a die's NOR dies at their bases): the core ROM's tree through its boot memory map, and the tree of the
/// extension ROM digest entry 0 places, when one is there ([`Drive`]). `None` where the rule of [`rom_layout`] does not
/// apply (no EKA1 core ROM at [`wd2::ROM_BASE`] heading a boot block with Nokia's digest table and a boot memory map).
///
/// # Errors
/// What reading `flash` fails with; a buffer the host cannot hold ([`Error::NoMem`]).
pub fn drive(flash: &dyn ReadAt) -> Result<Option<Drive>, Error> {
    let len = flash.len();
    let head = bytes_at(flash, 0, len.min(LAYOUT_HEAD as u64))?;
    let (Some(layout), Some(h)) = (rom_layout(&head, len), RomHeader::parse(&head)) else {
        return Ok(None);
    };
    let Some(map) = wd2::rom_map(&head, len) else {
        return Ok(None);
    };
    let core_image = virtual_space(flash, &layout.rom)?;
    let core_window = RomWindow {
        base: h.base,
        bytes: &core_image,
    };
    let core = tree(
        &map,
        &VMem {
            windows: vec![core_window],
        },
        h.base,
        h.root_list,
        &core_image,
    );
    let ext_image = virtual_space(flash, &layout.extension)?;
    let extension = ExtRomHeader::parse(&ext_image)
        .filter(|x| x.kernel == Kernel::Eka1 && layout.extension.first().is_some_and(|p| p.virt == x.base))
        .map(|x| {
            // its directories reach the core's files: the core's space beside its own
            let vm = VMem {
                windows: vec![
                    RomWindow {
                        base: x.base,
                        bytes: &ext_image,
                    },
                    core_window,
                ],
            };
            tree(&map, &vm, x.base, x.root_list, &ext_image)
        });
    Ok(Some(Drive { map, core, extension }))
}

/// The version file a WD2 phone's identity is read from, under each of the two folders S60 keeps it in.
const SW_TXT: [&str; 2] = ["System/Versions/sw.txt", "Resource/Versions/sw.txt"];

/// The identity the text of a `sw.txt` spells, its `V`'s address the character's place in the text ([`identity`]).
fn identity_of(text: &str) -> Result<FwIdent, IdentError> {
    // the last line read whole, as a block's designator line ends
    let mut lines = String::from(text);
    lines.push('\n');
    ngfxe_fw_mcu::ident::identify_with(lines.as_bytes(), 0, Rule::Bb5)
}

/// The identity a ROM drive's `sw.txt` spells: UTF-16 with a byte-order mark, its line breaks the two characters `\n`,
/// `V <version>`, the date and the type designator first (`V 4.0421.4\n22-05-04\nRH-51\n…` on the 7610's first build,
/// in die 1 \[C:fw\]). Its lines are read by the identity grammar of the S60 version files ([`Rule::Bb5`], whose version
/// form takes the dotted one), the `V`'s address that of its character in the file.
///
/// # Errors
/// [`IdentError`]: the drive holds no such file, or its lines name no phone.
pub fn identity(drive: &Drive) -> Result<FwIdent, IdentError> {
    let Some((file, text)) = SW_TXT
        .iter()
        .find_map(|p| Some((drive.file(p)?, drive.version("sw.txt")?)))
    else {
        return Err(IdentError::NotFound);
    };
    let mut id = identity_of(text)?;
    // its `V`: a UTF-16 unit each, after the byte-order mark, each line break before it written as two
    let at = id.va as usize;
    let breaks = text.get(..at).map_or(0, |t| t.matches('\n').count());
    let units = u32::try_from(at.saturating_add(breaks)).unwrap_or(u32::MAX);
    id.va = file.address.saturating_add(2).saturating_add(units.saturating_mul(2));
    Ok(id)
}

/// The cellular software's channel driver in a WD2 ROM drive \[C:fw: the 7610's `Z:\System\Libs\`\].
pub const ISA_DRIVER: &str = "System/Libs/enosdriver.ldd";

/// The ISA boundary of a WD2 ROM: the two entries every PhoNet frame between Symbian and the cellular software crosses,
/// as the image's own tables name them ([`isa_boundary`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IsaBoundary {
    /// Down, Symbian to the cellular software: export 1 of the image the driver links that the ROM's directory lists
    /// nowhere.
    pub down: u32,
    /// Up, the cellular software to Symbian: the driver's export 2.
    pub up: u32,
    /// The driver's image header.
    pub driver: u32,
    /// The unlisted image's header.
    pub module: u32,
    /// Where in flash the cellular software's link table holds the driver's exports 2 and 3, one after the other.
    pub link_table: u64,
}

/// The two entries over the ROM's virtual memory `vm`, each step refused in words when it fails: the driver's header at
/// `driver` (its code after it, three exports at least) and `up`, its export 2, inside its code; of the images its DLL
/// reference table names, the one whose header no directory entry lists (`listed` says whether one lists a header's
/// address), found just before its entry point with that entry point and that table, and `down`, its export 1, outside
/// the ROM's images (`rom`, their virtual extents); the driver's code holding the addresses of that image's export slots
/// 1, 2 and 4, which its import stubs read \[C:fw: 4.0421.4's stubs at `0x50426FE0`-`0x50426FF8`\]. Returns the two
/// headers, then `down` and `up`.
///
/// # Errors
///
/// The step that failed, in words.
pub fn isa_links(
    vm: &VMem<'_>,
    driver: u32,
    listed: &dyn Fn(u32) -> bool,
    rom: &[Range<u64>],
) -> Result<(ImageHeader, ImageHeader, u32, u32), String> {
    let d = ImageHeader::read(vm, driver).ok_or_else(|| format!("{ISA_DRIVER}: no image header at 0x{driver:08X}"))?;
    if !d.code_follows() || d.export_count < 3 {
        return Err(format!(
            "{ISA_DRIVER}: its header at 0x{driver:08X} is not an executable's with three exports (code at 0x{:08X}, \
             {} exports)",
            d.code, d.export_count
        ));
    }
    let up = d
        .export(vm, 2)
        .ok_or_else(|| format!("{ISA_DRIVER}: its export 2 is not in the ROM"))?;
    if up.wrapping_sub(d.code) >= d.code_size {
        return Err(format!("{ISA_DRIVER}: its export 2, 0x{up:08X}, lies outside its code"));
    }
    let refs = d
        .dll_refs(vm)
        .ok_or_else(|| format!("{ISA_DRIVER}: its DLL reference table is not in the ROM"))?;
    let unlisted: Vec<ImageHeader> = refs
        .iter()
        .filter_map(|r| {
            let h = ImageHeader::read(vm, r.entry.checked_sub(HEADER_LEN as u32)?)?;
            (h.entry == r.entry && h.dll_refs == r.refs && h.code_follows() && !listed(h.at)).then_some(h)
        })
        .collect();
    let [m] = unlisted[..] else {
        return Err(format!(
            "{ISA_DRIVER}: {} of the {} images its DLL reference table names have a header no directory entry lists, \
             where the boundary takes one",
            unlisted.len(),
            refs.len()
        ));
    };
    let down = m
        .export(vm, 1)
        .ok_or_else(|| format!("the unlisted image at 0x{:08X}: its export 1 is not in the ROM", m.at))?;
    if rom.iter().any(|r| r.contains(&u64::from(down))) {
        return Err(format!(
            "the unlisted image at 0x{:08X}: its export 1, 0x{down:08X}, lies in the ROM's images, not in the cellular \
             software",
            m.at
        ));
    }
    let code = vm
        .read(d.code, d.code_size as usize)
        .ok_or_else(|| format!("{ISA_DRIVER}: its code is not in the ROM"))?;
    for n in [1, 2, 4] {
        let slot = m
            .export_slot(n)
            .ok_or_else(|| format!("the unlisted image at 0x{:08X}: no export {n}", m.at))?;
        if !code.chunks_exact(4).any(|w| w == slot.to_le_bytes()) {
            return Err(format!(
                "{ISA_DRIVER}: its code holds no word 0x{slot:08X}, the unlisted image's export slot {n}"
            ));
        }
    }
    Ok((d, m, down, up))
}

/// The ISA boundary of `flash`, a WD2 flash space from address 0 as the CPU reads it ([`drive`]'s): the driver
/// ([`ISA_DRIVER`]) found by its path in the ROM drive, the two entries by [`isa_links`] over the core ROM's virtual
/// space and the extension's, and the cellular software's link table found by value: the driver's exports 2 and 3 one
/// after the other in the core ROM's space once more, besides the driver's own export directory \[C:fw: 4.0421.4's at
/// flash `0x81808`, which the cellular software's stub `0x52AB4BA8` reads\]. Only the images' own tables are read: no
/// address of a build's is the tools'. `Ok(Err(why))` where a step fails, in words; `Ok(Err)` too for an image that is
/// no WD2 ROM.
///
/// # Errors
///
/// What reading `flash` fails with; a buffer the host cannot hold ([`Error::NoMem`]).
pub fn isa_boundary(flash: &dyn ReadAt) -> Result<Result<IsaBoundary, String>, Error> {
    let Some(d) = drive(flash)? else {
        return Ok(Err(String::from("no WD2 ROM drive in the flash")));
    };
    let Some(file) = d.file(ISA_DRIVER) else {
        return Ok(Err(format!("no {ISA_DRIVER} in the ROM drive")));
    };
    let len = flash.len();
    let head = bytes_at(flash, 0, len.min(LAYOUT_HEAD as u64))?;
    let Some(layout) = rom_layout(&head, len) else {
        return Ok(Err(String::from("no WD2 ROM layout in the flash")));
    };
    let (Some(core_first), core_image) = (layout.rom.first().copied(), virtual_space(flash, &layout.rom)?) else {
        return Ok(Err(String::from("the core ROM's virtual space is empty")));
    };
    let ext_image = virtual_space(flash, &layout.extension)?;
    let mut windows = vec![RomWindow {
        base: core_first.virt,
        bytes: &core_image,
    }];
    if let Some(x) = layout.extension.first() {
        windows.push(RomWindow {
            base: x.virt,
            bytes: &ext_image,
        });
    }
    let vm = VMem { windows };
    let files = d.files();
    let listed = |h: u32| files.iter().any(|f| f.address == h);
    let rom: Vec<Range<u64>> = layout
        .rom
        .iter()
        .chain(&layout.extension)
        .map(|p| u64::from(p.virt)..u64::from(p.virt).saturating_add(p.len))
        .collect();
    let (driver, module, down, up) = match isa_links(&vm, file.address, &listed, &rom) {
        Ok(found) => found,
        Err(why) => return Ok(Err(why)),
    };
    let Some(third) = driver.export(&vm, 3) else {
        return Ok(Err(format!("{ISA_DRIVER}: its export 3 is not in the ROM")));
    };
    let pair: Vec<u8> = up.to_le_bytes().into_iter().chain(third.to_le_bytes()).collect();
    let own = driver
        .export_slot(2)
        .map(|s| u64::from(s.wrapping_sub(core_first.virt)));
    let hits: Vec<u64> = (0..core_image.len())
        .step_by(4)
        .filter(|&k| k.checked_add(8).and_then(|end| core_image.get(k..end)) == Some(pair.as_slice()))
        .map(|k| k as u64)
        .filter(|&k| Some(k) != own)
        .collect();
    let [hit] = hits[..] else {
        return Ok(Err(format!(
            "the driver's exports 2 and 3 lie one after the other at {} places of the core ROM's space besides its own \
             export directory, where the cellular software's link table is one",
            hits.len()
        )));
    };
    let va = core_first.virt.wrapping_add(hit as u32);
    let Some(link_table) = d
        .map
        .rom_flash(va, va.wrapping_add(7))
        .and_then(|r| r.first().map(|r| r.start))
    else {
        return Ok(Err(format!(
            "the link table at 0x{va:08X}: no flash under the boot memory map"
        )));
    };
    Ok(Ok(IsaBoundary {
        down,
        up,
        driver: driver.at,
        module: module.at,
        link_table,
    }))
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests;
