// SPDX-License-Identifier: MPL-2.0

//! Masked-signature landmarks: firmware addresses resolved structurally, from data, in every build (the format is
//! `docs/formats/signatures.md`).
//!
//! The emulator needs a handful of firmware addresses (the assert handler, the reset generator, the CBUS ready poll,
//! the PDRAM delay body and its calibration pointer, the CP15 veneer), and every one moves between builds
//! (`assert_fail` is `0x0135C00E` in 04.08 and `0x012A8CB2` in 06.34). A signature is one landmark with one or more
//! variants, each a masked byte window of a donor image with everything that moves wildcarded (BL halves, PC-relative
//! immediates, register-allocation nibbles).
//!
//! No firmware byte is committed. A `ngfxe.signatures/1` file carries each window's masked bytes; this crate's
//! `ngfxe.emu.signatures/2` model carries, per variant, the mask, the length, the SHA-256 of the masked window and a
//! 16-bit prefilter tag of the first three bytes of the window's longest fully-significant run. The resolver slides
//! over the target image: the tag passes a few thousand candidates, the digest decides.
//!
//! The built-in sets [`DCT4`] and [`DCT4_UEM`] are `const` [`SetDef`]s that `cargo xtask gen signatures` writes into
//! `sig/sets/*.rs` from the recipes in the crate's `tests/support/recipes/*.rs` (each variant's donor, address, length,
//! isa, `wild`/`keep` bytes) and the corpus's donor images; [`SigSet::from_def`] loads one under the `/2` model's
//! rules. The recipes and their derivation (`tests/support/recipe.rs`) belong to the generator and live in the crate's
//! tests, which hold every committed variant to its recipe without the corpus (`tests/sets.rs`). Nothing here reads a
//! recipe.
//!
//! `--signatures FILE` names a `ngfxe.signatures/1` file; [`SigSet::parse`] hashes its patterns into the same model on
//! load, so every set resolves through one code path.
//!
//! Resolution follows the format exactly (`docs/formats/signatures.md#resolution`): every stride-aligned match of every
//! variant is a hit; a landmark is RESOLVED iff the union of values is exactly one, MISS if empty, AMBIGUOUS otherwise
//! (more than eight distinct values included). Never first-match-wins: the two ciphertext controls resolving nothing is
//! the acceptance argument, and it holds only if an extra hit is a failure.

mod def;
mod parse;
mod scan;
mod sets;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub use parse::SigError;
pub use sets::{BUILTIN, DCT4, DCT4_0620, DCT4_0622, DCT4_UEM};

/// The masked-byte schema, read from a `--signatures` file (`docs/formats/signatures.md#the-ngfxesignatures1-file`).
pub const SCHEMA_V1: &str = "ngfxe.signatures/1";
/// The name of this crate's model (masks, lengths, digests and tags), which the built-in sets ([`SetDef`]) are in. It
/// has no file form: its sets are Rust code, and a `--signatures` file naming it is refused.
pub const SCHEMA_V2: &str = "ngfxe.emu.signatures/2";
/// A window shorter than this is refused: twelve bytes is six Thumb instructions; below that a signature starts
/// hitting ciphertext.
pub const MIN_LEN: usize = 12;
/// The longest window.
pub const MAX_LEN: usize = 96;
/// Variants per landmark.
pub const MAX_VARIANTS: usize = 12;
/// Landmarks per set.
pub const MAX_SIGS: usize = 24;
/// The longest landmark name, in bytes.
pub const NAME_MAX: usize = 31;
/// Distinct values the union accumulator holds; one more is AMBIGUOUS by overflow.
pub const VALUES_MAX: usize = 8;
/// The prefilter window: the first three bytes of the longest fully-significant run.
pub const PREFILTER_WIDTH: usize = 3;
/// A committed variant's floor of significant bits, so its digest cannot be inverted by enumeration.
pub const MIN_SIGNIFICANT_BITS: u32 = 64;

/// How a match becomes a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The match offset is the address: `flash_base + start + addend`.
    Code,
    /// The value is the big-endian word at `start + lit_off` (`delay_k`, delay's calibration pointer).
    Literal,
}

/// The instruction set, which fixes the match alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Isa {
    /// Thumb: stride 2.
    Thumb,
    /// ARM: stride 4.
    Arm,
}

impl Isa {
    /// The match alignment.
    #[must_use]
    pub const fn stride(self) -> usize {
        match self {
            Isa::Thumb => 2,
            Isa::Arm => 4,
        }
    }

    /// The name the files use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Isa::Thumb => "thumb",
            Isa::Arm => "arm",
        }
    }
}

/// Where a variant was cut: provenance only, never read by the resolver.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Donor {
    /// The donor image (`/2`: a path relative to the corpus root; `/1`: a file name, possibly absent).
    pub image: Option<String>,
    /// The flash address of the window's first byte.
    pub va: u32,
}

/// One byte shape of a landmark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The instruction set.
    pub isa: Isa,
    /// The mask, one byte per window byte: `0xFF` significant, `0x00` wildcard, partial masks (`0xF8`) allowed.
    pub mask: Vec<u8>,
    /// SHA-256 of the masked window: `window[k] & mask[k]` for every `k`.
    pub digest: [u8; 32],
    /// The prefilter tag of the anchor's first bytes ([`prefilter_tag`]).
    pub tag: u16,
    /// Added to a code match (within ±`0x7FFFFF`).
    pub addend: i32,
    /// A literal's offset from the match (0–255).
    pub lit_off: u8,
    /// The longest run of `0xFF` mask bytes, first of equals: `(offset, length)` ([`find_anchor`]).
    pub anchor: (usize, usize),
    /// Where it was cut.
    pub donor: Donor,
}

impl Variant {
    /// The window length.
    #[must_use]
    pub fn len(&self) -> usize {
        self.mask.len()
    }

    /// Whether the window is empty (never, once loaded).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.mask.is_empty()
    }

    /// The prefilter's width for this variant: three bytes, or the whole anchor when a `/1` file's is shorter.
    #[must_use]
    pub fn prefilter_width(&self) -> usize {
        self.anchor.1.min(PREFILTER_WIDTH)
    }

    /// The significant bits of the window: the set bits of the mask.
    #[must_use]
    pub fn significant_bits(&self) -> u32 {
        significant_bits(&self.mask)
    }
}

/// The significant bits of a window's `mask`: its set bits (what the loader's floor and [`Variant::significant_bits`]
/// count).
fn significant_bits(mask: &[u8]) -> u32 {
    mask.iter().map(|m| m.count_ones()).sum()
}

/// One landmark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// Its name; callers ask by name so that adding a landmark renumbers none.
    pub name: String,
    /// Code or literal.
    pub kind: Kind,
    /// Its byte shapes, in file order (the order hits are counted in).
    pub variants: Vec<Variant>,
}

/// Which model a set came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Schema {
    /// A `ngfxe.signatures/1` file (patterns hashed on load).
    V1,
    /// The `ngfxe.emu.signatures/2` model: a [`SetDef`] (a built-in set, Rust code) or a recipe's derivation.
    V2,
}

/// A landmark set as Rust code, in the `ngfxe.emu.signatures/2` model: per variant only the mask, the digest, the tag
/// and the provenance, never a firmware byte. The built-in sets ([`DCT4`], [`DCT4_UEM`]) are `SetDef<'static>`
/// constants that `cargo xtask gen signatures` writes; [`SigSet::from_def`] loads one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetDef<'a> {
    /// The flash address of image offset 0.
    pub flash_base: u32,
    /// The landmarks, 1–24, names unique, in the order they are reported.
    pub sigs: &'a [SigDef<'a>],
}

impl SetDef<'_> {
    /// The set's identity: SHA-256 over what resolution reads, in a canonical form (the tag `ngfxe.emu.signatures/2`,
    /// `flash_base`, then per landmark its name and kind, per variant its isa, mask, digest, tag, addend and literal
    /// offset; lengths as `u64`, integers little-endian; the donors are provenance and left out). A session's replay
    /// log records it for the built-in set it resolved, so a replay notices a set that changed.
    #[must_use]
    pub fn identity(&self) -> [u8; 32] {
        fn len(h: &mut ngfxe_digest::Sha256, n: usize) {
            h.update(&u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes());
        }
        let mut h = ngfxe_digest::Sha256::new();
        len(&mut h, SCHEMA_V2.len());
        h.update(SCHEMA_V2.as_bytes());
        h.update(&self.flash_base.to_le_bytes());
        len(&mut h, self.sigs.len());
        for s in self.sigs {
            len(&mut h, s.name.len());
            h.update(s.name.as_bytes());
            h.update(&[match s.kind {
                Kind::Code => 0,
                Kind::Literal => 1,
            }]);
            len(&mut h, s.variants.len());
            for v in s.variants {
                h.update(&[match v.isa {
                    Isa::Thumb => 0,
                    Isa::Arm => 1,
                }]);
                len(&mut h, v.mask.len());
                h.update(v.mask);
                h.update(&v.sha256);
                h.update(&v.tag.to_le_bytes());
                h.update(&v.addend.to_le_bytes());
                match v.lit_off {
                    None => h.update(&[0]),
                    Some(off) => h.update(&[1, off]),
                }
            }
        }
        h.finalize()
    }
}

/// One landmark of a [`SetDef`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SigDef<'a> {
    /// Its name, 1–31 bytes; callers ask by name so that adding a landmark renumbers none.
    pub name: &'a str,
    /// Code or literal.
    pub kind: Kind,
    /// Its byte shapes, 1–12, in the order hits are counted.
    pub variants: &'a [VariantDef<'a>],
}

/// One byte shape of a [`SigDef`]: its window's length is the mask's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantDef<'a> {
    /// The instruction set (the match alignment).
    pub isa: Isa,
    /// The mask, 12–96 bytes, a whole number of instructions: `0xFF` significant, `0x00` wild, partial masks
    /// (`0xF8`) allowed; its longest `0xFF` run (the anchor) at least three bytes, and at least 64 set bits.
    pub mask: &'a [u8],
    /// SHA-256 of the masked window: `window[k] & mask[k]` for every `k`.
    pub sha256: [u8; 32],
    /// The prefilter tag of the anchor's first three bytes ([`prefilter_tag`]).
    pub tag: u16,
    /// Added to a code match (±`0x7FFFFF`).
    pub addend: i32,
    /// A literal's offset from the match; `Some` exactly for a literal landmark.
    pub lit_off: Option<u8>,
    /// Provenance: the donor image, a path relative to the corpus root.
    pub donor: &'a str,
    /// Provenance: the flash address of the window's first byte in the donor.
    pub donor_va: u32,
}

/// `N` bytes from hexadecimal, spaces between bytes allowed (`hex::<4>("B5 70 1C 00")`, `hex::<32>("af94…")`), for the
/// masks and digests of sets written as code, evaluated in a `const`, where a literal that is not `N` whole bytes of
/// hex fails the build.
///
/// # Panics
/// On a malformed literal (at compile time where it belongs, in a `const`).
#[must_use]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // const code cannot call `get`; every index is below its bound
pub const fn hex<const N: usize>(text: &str) -> [u8; N] {
    const fn digit(c: u8) -> u8 {
        match ngfxe_bytes::hex::digit(c) {
            Some(v) => v,
            None => 0xFF,
        }
    }
    let t = text.as_bytes();
    let mut out = [0u8; N];
    let (mut i, mut n) = (0usize, 0usize);
    while i < t.len() {
        if t[i] == b' ' {
            i += 1;
            continue;
        }
        assert!(i + 1 < t.len() && n < N, "hex: more digits than N whole bytes");
        let (hi, lo) = (digit(t[i]), digit(t[i + 1]));
        assert!(hi < 16 && lo < 16, "hex: not a hex digit");
        out[n] = (hi << 4) | lo;
        n += 1;
        i += 2;
    }
    assert!(n == N, "hex: fewer bytes than N");
    out
}

/// A signature set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SigSet {
    /// The schema it was read from.
    pub schema: Schema,
    /// The flash address of image offset 0.
    pub flash_base: u32,
    /// The landmarks, in file order.
    pub sigs: Vec<Signature>,
}

/// One landmark's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// No variant hit.
    Miss,
    /// Exactly one value.
    Resolved,
    /// Two or more distinct values.
    Ambiguous,
}

/// One landmark's outcome with its counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SigResult {
    /// The status.
    pub status: Status,
    /// The variant that first produced the value, when resolved.
    pub variant: u8,
    /// Distinct values found (at most [`VALUES_MAX`]).
    pub nvalues: u16,
    /// Every hit of every variant: several agreeing variants are legal, and worth seeing.
    pub hits: u32,
    /// The address (code) or the literal, when resolved; 0 otherwise.
    pub value: u32,
}

impl SigResult {
    const MISS: SigResult = SigResult {
        status: Status::Miss,
        variant: 0,
        nvalues: 0,
        hits: 0,
        value: 0,
    };
}

/// The longest run of `0xFF` mask bytes, the first of equal runs: `(offset, length)`
/// (`docs/formats/signatures.md#the-model`).
#[must_use]
pub fn find_anchor(mask: &[u8]) -> (usize, usize) {
    let (mut cur, mut best, mut best_off) = (0usize, 0usize, 0usize);
    for (i, &m) in mask.iter().enumerate() {
        if m == 0xFF {
            cur = cur.saturating_add(1);
            if cur > best {
                best = cur;
                best_off = i.saturating_add(1).saturating_sub(cur);
            }
        } else {
            cur = 0;
        }
    }
    (best_off, best)
}

/// The prefilter tag of `bytes` (one to three bytes): their big-endian value `k`, then the top 16 bits of `k ×
/// 0x9E3779B1` modulo 2³². Deliberately lossy (about 2⁸ three-byte strings share each tag), so the committed tag names
/// no firmware bytes, while the digest decides every candidate it passes.
#[must_use]
pub fn prefilter_tag(bytes: &[u8]) -> u16 {
    let k = bytes
        .iter()
        .take(PREFILTER_WIDTH)
        .fold(0u32, |k, &b| (k << 8) | u32::from(b));
    tag_of_key(k)
}

/// The prefilter tag of the key `k` (one to three bytes' big-endian value, [`prefilter_tag`]): the top 16 bits of
/// `k × 0x9E3779B1` modulo 2³². The scan's rolling key takes it too.
fn tag_of_key(k: u32) -> u16 {
    (k.wrapping_mul(0x9E37_79B1) >> 16) as u16
}

/// SHA-256 of `window & mask`, byte by byte (the digest a variant commits).
#[must_use]
pub fn masked_digest(window: &[u8], mask: &[u8]) -> [u8; 32] {
    let mut h = ngfxe_digest::Sha256::new();
    let mut chunk = [0u8; 32];
    for (w, m) in window.chunks(32).zip(mask.chunks(32)) {
        let n = w.len().min(m.len());
        for ((c, &a), &b) in chunk.iter_mut().zip(w).zip(m) {
            *c = a & b;
        }
        h.update(chunk.get(..n).unwrap_or_default());
    }
    h.finalize()
}

/// The derived mask of a donor window (`docs/formats/signatures.md#how-a-built-in-set-is-made`): Thumb `BL`/`BLX`
/// pairs (both halves to their five opcode bits), `LDR Rd,[PC,#imm8]` and `ADR Rd,#imm8` immediates; ARM `B`/`BL`
/// offsets and `LDR Rd,[PC,#±imm12]` immediates. Short `B`/`Bcc` offsets are not masked: they are internal to the
/// function, whose shape is what is matched. Big-endian: a Thumb halfword reads high byte first. The recipe's
/// `wild`/`keep` indices are applied by the caller.
#[must_use]
pub fn automask(body: &[u8], isa: Isa) -> Vec<u8> {
    let hw = |i: usize| ngfxe_bytes::endian::be_u16(body, i);
    let mut m = alloc::vec![0xFFu8; body.len()];
    let set = |m: &mut Vec<u8>, i: usize, v: u8| {
        if let Some(b) = m.get_mut(i) {
            *b = v;
        }
    };
    match isa {
        Isa::Thumb => {
            let mut i = 0usize;
            while i.saturating_add(1) < body.len() {
                let h = hw(i).unwrap_or(0);
                let suffix = hw(i.saturating_add(2));
                if (0xF000..=0xF7FF).contains(&h)
                    && i.saturating_add(3) < body.len()
                    && suffix.is_some_and(|s| s >= 0xE800)
                {
                    for (k, v) in [0xF8u8, 0x00, 0xF8, 0x00].into_iter().enumerate() {
                        set(&mut m, i.saturating_add(k), v);
                    }
                    i = i.saturating_add(4);
                    continue;
                }
                if crate::thumb::is_ldr_literal(h) || (0xA000..=0xA7FF).contains(&h) {
                    set(&mut m, i.saturating_add(1), 0x00);
                }
                i = i.saturating_add(2);
            }
        }
        Isa::Arm => {
            let mut i = 0usize;
            while i.saturating_add(3) < body.len() {
                let w = ngfxe_bytes::endian::be_u32(body, i).unwrap_or(0);
                if w & 0x0E00_0000 == 0x0A00_0000 {
                    for k in 1..4 {
                        set(&mut m, i.saturating_add(k), 0x00);
                    }
                } else if ngfxe_isa_arm::is_arm_ldr_literal(w) {
                    let b2 = m.get(i.saturating_add(2)).copied().unwrap_or(0) & 0xF0;
                    set(&mut m, i.saturating_add(2), b2);
                    set(&mut m, i.saturating_add(3), 0x00);
                }
                i = i.saturating_add(4);
            }
        }
    }
    m
}

impl SigSet {
    /// Reads a `ngfxe.signatures/1` file (the masked-byte format `--signatures` takes) with its hard errors. A
    /// `ngfxe.emu.signatures/2` file is refused: the model's sets are Rust code ([`SetDef`], [`SigSet::from_def`]).
    ///
    /// # Errors
    /// [`SigError`] naming the first rule the text breaks; an unknown key is an error.
    pub fn parse(text: &str) -> Result<SigSet, SigError> {
        parse::parse(text)
    }

    /// Loads a set written as code under the `ngfxe.emu.signatures/2` model's rules: the format's (12–96 bytes, whole
    /// instructions, a concrete byte, 1–24 landmarks of 1–12 variants, unique names of 1–31 bytes, the addend within
    /// ±`0x7FFFFF`, `lit_off` exactly on literals) and the model's floors (an anchor of three bytes at least, 64
    /// significant bits at least, so a digest cannot be inverted by enumeration).
    ///
    /// # Errors
    /// [`SigError::Rule`] naming the first rule the definition breaks.
    pub fn from_def(def: &SetDef<'_>) -> Result<SigSet, SigError> {
        def::load(def)
    }

    /// The index of `name`.
    #[must_use]
    pub fn index(&self, name: &str) -> Option<usize> {
        self.sigs.iter().position(|s| s.name == name)
    }

    /// Resolves every landmark over `img`, a flat flash image starting at [`SigSet::flash_base`], in one prefilter
    /// pass.
    #[must_use]
    pub fn resolve_all(&self, img: &[u8]) -> Vec<SigResult> {
        let all: Vec<usize> = (0..self.sigs.len()).collect();
        scan::resolve(self, &all, img)
    }

    /// Resolves landmark `idx`; MISS for an index out of range.
    #[must_use]
    pub fn resolve_one(&self, idx: usize, img: &[u8]) -> SigResult {
        if idx >= self.sigs.len() {
            return SigResult::MISS;
        }
        scan::resolve(self, &[idx], img)
            .first()
            .copied()
            .unwrap_or(SigResult::MISS)
    }

    /// The resolved value of `name` in `res` (as [`SigSet::resolve_all`] returned it), if it resolved.
    #[must_use]
    pub fn value(&self, res: &[SigResult], name: &str) -> Option<u32> {
        let r = res.get(self.index(name)?)?;
        (r.status == Status::Resolved).then_some(r.value)
    }

    /// The `[sigdump]` diagnostic line (`docs/formats/signatures.md#resolution`): every landmark as `name=0x…`, `=MISS`
    /// or `=AMBIG(n)`, after the optional `tag`. It never truncates.
    #[must_use]
    pub fn sigdump(&self, res: &[SigResult], tag: Option<&str>) -> String {
        let mut line = String::from("[sigdump]");
        if let Some(t) = tag.filter(|t| !t.is_empty()) {
            line.push(' ');
            line.push_str(t);
        }
        for (s, r) in self.sigs.iter().zip(res) {
            let v = match r.status {
                Status::Resolved => format!(" {}=0x{:08X}", s.name, r.value),
                Status::Ambiguous => format!(" {}=AMBIG({})", s.name, r.nvalues),
                Status::Miss => format!(" {}=MISS", s.name),
            };
            line.push_str(&v);
        }
        line
    }
}
