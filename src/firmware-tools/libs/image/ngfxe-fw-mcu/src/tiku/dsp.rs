// SPDX-License-Identifier: MPL-2.0

//! TIKU's two DSP programs, read from a decrypted MCU image: where each lies, what the MCU hands each DSP, what each
//! DSP's own loaders place where, and every program byte by who claims it.
//!
//! Two programs in one window \[C:fw: the 6230's 03.14, 04.44 and 05.50, the MCU's DSP start service and both DSPs'
//! boot code\]: the A-DSP's program (sound and video) and the C-DSP's (the radio) lie one after the other in the NOR,
//! each at a 128 KiB page ([`PAGE`]) of one 2 MiB window from [`WINDOW_FLASH`]. The MCU sets the same window for both
//! (BRAIN's flash-window nibble, 4 in 2 MiB units), and each DSP sees it at program byte [`WINDOW_PROGRAM`], data word
//! [`WINDOW_DATA`]: the A-DSP's own section table names its sources there, the C-DSP's copy calls name theirs there
//! plus its page, and the A-DSP calls code in place there. The image holds the programs' bytes with each halfword
//! exchanged (the image is little-endian, the DSP reads big-endian words); [`Window`] is the DSP's byte order.
//!
//! What the MCU hands each DSP on a cold start ([`Handover`]): an 8-byte vector page, the [`BOOT_BYTES`]-byte boot
//! block and a 7-word descriptor (a count, the program's page in the window, two words of the start's mode, a constant,
//! two words of the flash part's row), each copied through the MCU's window to where the DSP's code reads it
//! ([`VECTOR_PAGE`], [`Slot::boot_dst`], [`Slot::descriptor`]). The two pieces lie at the MCU service's own offsets in
//! the program ([`Slot::handover_offsets`]); the reset vector's target lies in the boot block, where each DSP starts.
//!
//! What the DSPs' loaders do is read by walking their code ([`load`]): the boot block and the code it copies and calls,
//! from the reset target, every copy out of the window recorded. Neither unpacks: both copy words as they lie (`RPT
//! CSR; MOV *ARx+, *ARy+`), and the A-DSP's checks each section against an XOR-16 its table stores
//! ([`checked_sections`]), which the tools' plaintext meets section for section.
//!
//! [`map`] gives every byte of a program to what claims it: the vector record, the boot block, a load (by its copy
//! site), or nothing. Nothing claims the A-DSP's code and data executed and read in place, the padding, and the fill
//! between the pieces.

pub mod load;

use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u16;
use ngfxe_digest::{CodeId, sha256};

pub use load::{Load, Walk, WalkError, walk};

use crate::dsp::{VectorRecord, vector_record};

/// A program page: each program starts at a multiple of it, and the descriptor counts in it \[C:fw\].
pub const PAGE: u32 = 0x2_0000;
/// The flash byte the DSPs' window starts at: BRAIN's nibble `4` in 2 MiB units, as the MCU's start service writes it
/// \[C:fw\].
pub const WINDOW_FLASH: u32 = 0x0080_0000;
/// The window's bytes.
pub const WINDOW_BYTES: u32 = 0x0020_0000;
/// The program byte address at which a DSP sees the window's first byte \[C:fw: the A-DSP's calls in place, its
/// section table's sources with the page base its boot code adds\].
pub const WINDOW_PROGRAM: u32 = 0x00E0_0000;
/// The data word address of the window's first word (`WINDOW_PROGRAM / 2`).
pub const WINDOW_DATA: u32 = 0x0070_0000;
/// The bytes of a boot block the MCU copies \[C:fw: its start service's length\].
pub const BOOT_BYTES: u32 = 0x500;
/// The bytes of a vector page the MCU copies \[C:fw\].
pub const VECTOR_BYTES: u32 = 8;
/// The program byte address the MCU copies a vector page to: the reset vectors' page \[C:fw: `0x0C09FF00` and
/// `0x0C0AFF00` of its window, each DSP's byte `0x80FF00` (\[D\]: the window's first byte is the DSP's `0x800000`,
/// as the boot blocks' own addresses show)\].
pub const VECTOR_PAGE: u32 = 0x0080_FF00;
/// The stored count of a descriptor's words, itself included \[C:fw\].
pub const DESCRIPTOR_WORDS: u32 = 7;
/// The start of a die its firmware is known by ([`firmware_id`]): the header, with its stored checksum and its ends, and
/// code after it. The phone writes far above it.
pub const FIRMWARE_HEAD: usize = 0x1_0000;

/// The identity both DSPs' programs are known by: they lie in several places of the firmware, so it is the firmware's,
/// the SHA-256 of its first [`FIRMWARE_HEAD`] bytes. `None` for an image without the header's marks.
#[must_use]
pub fn firmware_id(image: &[u8]) -> Option<CodeId> {
    let head = image.get(..FIRMWARE_HEAD)?;
    super::header::marked(head).then(|| CodeId(sha256(head)))
}
/// Where the A-DSP's section table lies in its program \[C:fw: its second-stage loader reads it at word `0xC0` of the
/// page\].
pub const ADSP_SECTION_TABLE: u32 = 0x180;

/// One of the two DSPs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// The A-DSP: sound, tones, music and video.
    Adsp,
    /// The C-DSP: the radio's layer 1.
    Cdsp,
}

impl Slot {
    /// The slot's name as the census writes it (`adsp`, `cdsp`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Slot::Adsp => "adsp",
            Slot::Cdsp => "cdsp",
        }
    }

    /// Where its vector record and its boot block lie in its program, counted from its start.
    #[must_use]
    pub const fn handover_offsets(self) -> (u32, u32) {
        match self {
            Slot::Adsp => (0x106, 0x206),
            Slot::Cdsp => (PAGE + 0xC0, PAGE + 0xCA),
        }
    }

    /// The program byte address the MCU copies its boot block to.
    #[must_use]
    pub const fn boot_dst(self) -> u32 {
        match self {
            Slot::Adsp => 0x0080_0100,
            Slot::Cdsp => 0x0080_00C0,
        }
    }

    /// The data word address of its descriptor, where its boot code reads it \[C:fw: the MCU writes `0x0C0EFF00` for
    /// the A-DSP and `0x0C0B0400` for the C-DSP; the A-DSP reads at `0x40:FF80`, the C-DSP at `0x40:8200`\].
    #[must_use]
    pub const fn descriptor(self) -> u32 {
        match self {
            Slot::Adsp => 0x0040_FF80,
            Slot::Cdsp => 0x0040_8200,
        }
    }
}

/// How a program's place was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// By the two heads' shapes.
    Heads,
    /// Both heads of the C-DSP's shape: the lower taken as the A-DSP's, by place.
    HeadsByPlace,
}

impl Rule {
    /// Its id, as the tools print it (`heads`, `heads-by-place`).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Rule::Heads => "heads",
            Rule::HeadsByPlace => "heads-by-place",
        }
    }
}

/// One DSP program in an image: its flash bytes `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Program {
    /// Whose.
    pub slot: Slot,
    /// Its first flash byte (a multiple of [`PAGE`]).
    pub start: u32,
    /// One past its last flash byte: the next program's start, or the end of the window's use (below).
    pub end: u32,
    /// How it was found.
    pub rule: Rule,
}

impl Program {
    /// Its bytes.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Whether it is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Its page in the window: what the MCU's descriptor gives the DSP.
    #[must_use]
    pub const fn page(&self) -> u32 {
        self.start.saturating_sub(WINDOW_FLASH) / PAGE
    }
}

/// Byte `i` of a little-endian image in the DSP's order: the other byte of its halfword.
fn dsp_byte(image: &[u8], i: usize) -> Option<u8> {
    image.get(i ^ 1).copied()
}

/// Whether an A-DSP program starts at `at`: 256 bytes of `0xFF`, then (in the DSP's order) a word, the vector table's
/// byte count `0x0008` at `+0x104` and a vector record whose first byte is `0x6A` at `+0x106` \[C:fw\].
fn adsp_head(image: &[u8], at: usize) -> bool {
    let ff = image
        .get(at..at.saturating_add(0x100))
        .is_some_and(|h| h.len() == 0x100 && h.iter().all(|x| *x == 0xFF));
    let rec = [0x104usize, 0x105, 0x106].map(|k| dsp_byte(image, at.saturating_add(k)));
    ff && rec == [Some(0x00), Some(0x08), Some(0x6A)]
}

/// Whether a C-DSP program starts at `at`: (in the DSP's order) `00 FF FF` sixteen times \[C:fw\].
fn cdsp_head(image: &[u8], at: usize) -> bool {
    (0..48usize).all(|k| {
        let want = if k % 3 == 0 { 0x00 } else { 0xFF };
        dsp_byte(image, at.saturating_add(k)) == Some(want)
    })
}

/// `end` moved back over trailing `0xFF`, not below `start`.
fn trim_ff(image: &[u8], start: usize, mut end: usize) -> usize {
    while end > start && end.checked_sub(1).and_then(|i| image.get(i)) == Some(&0xFF) {
        end = end.saturating_sub(1);
    }
    end
}

/// The Thumb `BL` pairs in the first [`THUMB_BLOCK`] bytes of a page that say MCU code resumes there: the 6230's
/// 04.28, 04.44 and 05.50 have 119 to 136 at `0x900000`, and no 4 KiB block of the four builds' DSP programs more than
/// 29 \[C:fw\].
pub const THUMB_PAIRS: usize = 64;
/// The bytes a page is judged by.
pub const THUMB_BLOCK: usize = 0x1000;

/// Whether MCU code resumes at `at`: at least [`THUMB_PAIRS`] Thumb `BL` pairs (a halfword `11110…` followed by
/// `11111…`) in the [`THUMB_BLOCK`] bytes from it.
#[must_use]
pub fn thumb_resumes(image: &[u8], at: usize) -> bool {
    let Some(block) = image.get(at..at.saturating_add(THUMB_BLOCK)) else {
        return false;
    };
    let mut pairs = 0usize;
    let mut prev = 0u16;
    for h in block.chunks_exact(2) {
        let h = u16::from_le_bytes([h.first().copied().unwrap_or(0), h.get(1).copied().unwrap_or(0)]);
        if prev & 0xF800 == 0xF000 && h & 0xF800 == 0xF800 {
            pairs = pairs.saturating_add(1);
        }
        prev = h;
    }
    pairs >= THUMB_PAIRS
}

/// Where a program that nothing above it bounds ends: the first page boundary above `start` at which MCU code
/// resumes ([`thumb_resumes`]), or the image's end.
fn open_end(image: &[u8], start: usize) -> usize {
    let page = PAGE as usize;
    let mut p = start.saturating_add(page);
    while p < image.len() {
        if thumb_resumes(image, p) {
            return p;
        }
        p = p.saturating_add(page);
    }
    image.len()
}

/// The DSP programs of a TIKU image (a decrypted MCU image linked at 0), lowest first.
///
/// The heads (the A-DSP's shape and the C-DSP's) are looked for at every page from the first one on. When the heads
/// tell the slots apart, they say which is which; when both are of the C-DSP's shape the lower is the A-DSP's
/// ([`Rule::HeadsByPlace`], where it lies in every image that does tell them apart). The lower program ends at the
/// higher's start. The higher ends where the header's range at `+0x190` ends, rounded up to a page, when that range
/// starts at the C-DSP's program (the 6230's builds from 04.43 on); else at the first page boundary above it at which
/// MCU code resumes ([`thumb_resumes`]: the 6230's 04.28 puts its second code region at `0x900000` and names no range);
/// else at the image's end. Trailing `0xFF` is dropped in each case. The library census reads its programs here
/// \[C:fw\].
#[must_use]
pub fn programs(image: &[u8]) -> Vec<Program> {
    let page = PAGE as usize;
    let heads: Vec<(usize, bool)> = (page..image.len())
        .step_by(page)
        .filter_map(|p| {
            if adsp_head(image, p) {
                Some((p, true))
            } else if cdsp_head(image, p) {
                Some((p, false))
            } else {
                None
            }
        })
        .collect();
    let a_shaped = heads.iter().find(|h| h.1).map(|h| h.0);
    let c_shaped: Vec<usize> = heads.iter().filter(|h| !h.1).map(|h| h.0).collect();
    let (a, c, rule) = match (a_shaped, c_shaped.as_slice()) {
        (Some(p), [q, ..]) => (Some(p), Some(*q), Rule::Heads),
        (Some(p), []) => (Some(p), None, Rule::Heads),
        (None, [p, q, ..]) => (Some(*p), Some(*q), Rule::HeadsByPlace),
        (None, [q]) => (None, Some(*q), Rule::Heads),
        (None, []) => (None, None, Rule::Heads),
    };
    let c_limit = match (c, super::header::parse(image).cdsp) {
        (Some(q), Some([lo, hi])) if lo as usize == q => (hi as usize)
            .saturating_add(page.saturating_sub(1))
            .checked_div(page)
            .map_or(image.len(), |n| n.saturating_mul(page)),
        (Some(q), _) => open_end(image, q),
        (None, _) => image.len(),
    }
    .min(image.len());
    let mut out = Vec::new();
    let mut push = |slot: Slot, start: usize, end: usize| {
        let end = trim_ff(image, start, end);
        if let (Ok(s), Ok(e)) = (u32::try_from(start), u32::try_from(end))
            && e > s
        {
            out.push(Program {
                slot,
                start: s,
                end: e,
                rule,
            });
        }
    };
    if let Some(p) = a {
        let end = match c {
            Some(q) if q > p => q,
            _ => open_end(image, p),
        };
        push(Slot::Adsp, p, end);
    }
    if let Some(q) = c {
        let end = match a {
            Some(p) if p > q => p.min(c_limit),
            _ => c_limit,
        };
        push(Slot::Cdsp, q, end);
    }
    out.sort_by_key(|p| p.start);
    out
}

/// The DSPs' window in their own byte order: the image's bytes from [`WINDOW_FLASH`] (at most [`WINDOW_BYTES`]) with
/// each halfword exchanged.
#[derive(Clone, Debug)]
pub struct Window {
    bytes: Vec<u8>,
}

impl Window {
    /// The window of `image` (a decrypted TIKU MCU image linked at 0); empty when the image ends before it.
    #[must_use]
    pub fn of(image: &[u8]) -> Window {
        let lo = WINDOW_FLASH as usize;
        let hi = image.len().min(lo.saturating_add(WINDOW_BYTES as usize));
        let mut bytes: Vec<u8> = image.get(lo..hi).map(<[u8]>::to_vec).unwrap_or_default();
        for pair in bytes.chunks_exact_mut(2) {
            pair.swap(0, 1);
        }
        Window { bytes }
    }

    /// The window's bytes in the DSP's order, from [`WINDOW_FLASH`].
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The bytes from flash address `flash` to the window's end, in the DSP's order.
    #[must_use]
    pub fn at_flash(&self, flash: u32) -> Option<&[u8]> {
        let off = flash.checked_sub(WINDOW_FLASH)? as usize;
        self.bytes.get(off..)
    }

    /// The data word at word address `word` (a window address, [`WINDOW_DATA`] on), most significant byte first.
    #[must_use]
    pub fn word(&self, word: u32) -> Option<u16> {
        let off = word.checked_sub(WINDOW_DATA)?;
        if off >= WINDOW_BYTES / 2 {
            return None;
        }
        be_u16(&self.bytes, (off as usize).checked_mul(2)?)
    }

    /// The flash byte address of window data word `word`.
    #[must_use]
    pub const fn flash_of_word(word: u32) -> u32 {
        word.wrapping_sub(WINDOW_DATA)
            .wrapping_mul(2)
            .wrapping_add(WINDOW_FLASH)
    }

    /// The window data word that holds flash byte `flash` (an even address).
    #[must_use]
    pub const fn word_of_flash(flash: u32) -> u32 {
        (flash.wrapping_sub(WINDOW_FLASH) / 2).wrapping_add(WINDOW_DATA)
    }
}

/// Why a program's hand-over or its loaders could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DspError {
    /// The program is shorter than its hand-over's pieces need.
    #[error("the {0} program is too short for its vector record and boot block")]
    Short(&'static str),
    /// The vector record's first byte is not `0x6A`.
    #[error("the {0} vector record at {1:#08X} does not start with 0x6A")]
    Vector(&'static str, u32),
    /// The reset target lies outside the boot block's destination.
    #[error("the {0} reset target {1:#08X} lies outside its boot block")]
    Target(&'static str, u32),
}

/// What the MCU hands one DSP on a cold start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handover {
    /// Whose.
    pub slot: Slot,
    /// The flash address of the vector record the MCU copies to [`VECTOR_PAGE`].
    pub vector_at: u32,
    /// The record's first byte: the reset vector's stack-mode byte.
    pub vector_first: u8,
    /// The reset target, a program byte address.
    pub reset: u32,
    /// The flash address of the boot block the MCU copies.
    pub boot_at: u32,
    /// The program byte address it lands at.
    pub boot_dst: u32,
    /// The program's page in the window: what the descriptor gives.
    pub page: u32,
}

impl Handover {
    /// The flash bytes the boot block covers, `[boot_at, boot_at + BOOT_BYTES)`.
    const fn boot_range(&self) -> (u32, u32) {
        (self.boot_at, self.boot_at.saturating_add(BOOT_BYTES))
    }
}

/// What the MCU hands `program`'s DSP: its vector record, its reset target and its boot block, held to their shape.
///
/// # Errors
/// [`DspError`]: a program too short, a vector record of another shape, a reset target outside the boot block.
pub fn handover(window: &Window, program: &Program) -> Result<Handover, DspError> {
    let name = program.slot.name();
    let (v_off, b_off) = program.slot.handover_offsets();
    let vector_at = program.start.saturating_add(v_off);
    let boot_at = program.start.saturating_add(b_off);
    if boot_at.saturating_add(BOOT_BYTES) > program.end {
        return Err(DspError::Short(name));
    }
    let rec: [u8; VECTOR_BYTES as usize] = window
        .at_flash(vector_at)
        .and_then(|b| b.get(..VECTOR_BYTES as usize))
        .and_then(|b| b.try_into().ok())
        .ok_or(DspError::Short(name))?;
    let VectorRecord {
        first, target: reset, ..
    } = vector_record(rec);
    if first != 0x6A {
        return Err(DspError::Vector(name, vector_at));
    }
    let boot_dst = program.slot.boot_dst();
    if reset < boot_dst || reset >= boot_dst.saturating_add(BOOT_BYTES) {
        return Err(DspError::Target(name, reset));
    }
    Ok(Handover {
        slot: program.slot,
        vector_at,
        vector_first: first,
        reset,
        boot_at,
        boot_dst,
        page: program.page(),
    })
}

/// One section of the A-DSP's section table: a source in the window, a destination, a length, whether the loader
/// copies it (its flags' bit 0), and the XOR-16 of its words the loader checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TableSection {
    /// The source as the table writes it: a program byte address in the loader's own view of the window (`0xD00000`
    /// its first byte; the loader adds its page base).
    pub src: u32,
    /// The flash address the source names.
    pub flash: u32,
    /// The destination, a program byte address.
    pub dst: u32,
    /// The bytes.
    pub len: u32,
    /// The flags word.
    pub flags: u16,
    /// The stored XOR-16 of the section's words.
    pub xor: u16,
    /// Whether the XOR-16 of the window's words over the section equals the stored one.
    pub verified: bool,
}

/// The table's own base for a source: its sources are written from `0xD00000`, and the loader adds the page base
/// (`0x0008` × 64 K words) its boot code keeps \[C:fw\].
pub const ADSP_TABLE_BASE: u32 = 0x00D0_0000;

/// The most rows a section table is read for.
const MAX_SECTIONS: u32 = 64;

/// The A-DSP's section table at `program.start + at` (its count, then 16-byte rows: source, destination and length as
/// big-endian 32-bit words, the flags word, the XOR-16), each row's XOR-16 recomputed over the window's words. `None`
/// when the count is zero, too large, or a row runs past the window.
#[must_use]
pub fn checked_sections(window: &Window, program: &Program, at: u32) -> Option<Vec<TableSection>> {
    let base = Window::word_of_flash(program.start.checked_add(at)?);
    let w = |k: u32| window.word(base.wrapping_add(k));
    let dw = |k: u32| Some(u32::from(w(k)?) << 16 | u32::from(w(k.wrapping_add(1))?));
    let n = dw(0)?;
    if n == 0 || n > MAX_SECTIONS {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..n {
        let r = i.wrapping_mul(8).wrapping_add(2);
        let (src, dst, len) = (dw(r)?, dw(r.wrapping_add(2))?, dw(r.wrapping_add(4))?);
        let (flags, xor) = (w(r.wrapping_add(6))?, w(r.wrapping_add(7))?);
        let off = src.checked_sub(ADSP_TABLE_BASE)?;
        let flash = program.start.checked_add(off)?;
        let first = Window::word_of_flash(flash);
        let words = len.div_ceil(2);
        let mut acc = 0u16;
        for k in 0..words {
            acc ^= window.word(first.wrapping_add(k))?;
        }
        out.push(TableSection {
            src,
            flash,
            dst,
            len,
            flags,
            xor,
            verified: acc == xor,
        });
    }
    Some(out)
}

/// What claims a run of a program's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Claim {
    /// The vector record the MCU copies.
    Vector,
    /// The boot block the MCU copies.
    BootBlock,
    /// A load of the DSP's loaders: the copy instruction's address (its site), and where the run lands.
    Load {
        /// The copy instruction's program address.
        site: u32,
        /// Whether the load is made on every path the walk took.
        always: bool,
    },
    /// Nothing the hand-over or the loaders name.
    Unclaimed,
}

/// A run of a program's bytes with one claim: flash `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// Its first flash byte.
    pub start: u32,
    /// One past its last.
    pub end: u32,
    /// What claims it.
    pub claim: Claim,
}

impl Run {
    /// Its bytes.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Whether it is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Every byte of `program` by what claims it, in flash order: the hand-over's vector record and boot block, the walk's
/// loads out of the window (a byte claimed twice keeps its first claim, in that order), and the rest
/// [`Claim::Unclaimed`]. Adjacent runs of one claim are one run.
#[must_use]
pub fn map(program: &Program, handover: &Handover, walk: &Walk) -> Vec<Run> {
    let mut claims: Vec<(u32, u32, Claim)> = Vec::new();
    claims.push((
        handover.vector_at,
        handover.vector_at.saturating_add(VECTOR_BYTES),
        Claim::Vector,
    ));
    let (b0, b1) = handover.boot_range();
    claims.push((b0, b1, Claim::BootBlock));
    for l in &walk.loads {
        if let Some(f) = l.flash() {
            claims.push((
                f,
                f.saturating_add(l.bytes()),
                Claim::Load {
                    site: l.site,
                    always: l.paths == walk.paths,
                },
            ));
        }
    }
    // paint the claims over the program, first claim wins
    let len = program.len() as usize;
    let mut owner: Vec<Option<usize>> = alloc::vec![None; len];
    for (i, (s, e, _)) in claims.iter().enumerate() {
        let lo = s.saturating_sub(program.start).min(program.len()) as usize;
        let hi = e.saturating_sub(program.start).min(program.len()) as usize;
        if let Some(cells) = owner.get_mut(lo..hi) {
            for c in cells.iter_mut().filter(|c| c.is_none()) {
                *c = Some(i);
            }
        }
    }
    let claim_of = |o: Option<usize>| o.and_then(|i| claims.get(i)).map_or(Claim::Unclaimed, |c| c.2);
    let mut out: Vec<Run> = Vec::new();
    for (k, o) in owner.iter().enumerate() {
        let c = claim_of(*o);
        let at = program.start.saturating_add(u32::try_from(k).unwrap_or(u32::MAX));
        match out.last_mut() {
            Some(r) if r.claim == c && r.end == at => r.end = at.saturating_add(1),
            _ => out.push(Run {
                start: at,
                end: at.saturating_add(1),
                claim: c,
            }),
        }
    }
    out
}
