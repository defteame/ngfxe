// SPDX-License-Identifier: MPL-2.0

//! Recipes: where each variant of a built-in set is cut (the donor, the address, the length, the isa, the bytes forced
//! wild or kept beyond the derived mask) and why. They are hand-written and byte-free (`support/recipes/*.rs`); `cargo
//! xtask gen signatures` reads the donors from the corpus (each checked against its `SHA256SUMS`), derives each set
//! through [`derive()`] and writes it as code (the crate's `src/sig/sets/<name>.rs`). The mask is derived, never typed:
//! [`automask`] wildcards Thumb `BL`/`BLX` pairs, `LDR [pc]` and `ADR` immediates, ARM `B`/`BL` offsets and `LDR [pc]`
//! immediates, and nothing else; `wild` forces register-allocation fields and reordered instructions out, `keep` forces
//! a byte back in (`docs/formats/signatures.md#how-a-built-in-set-is-made`).

use ngfxe_fw_mcu::sig::{
    Isa, Kind, MIN_LEN, PREFILTER_WIDTH, SetDef, SigDef, SigError, SigSet, VariantDef, automask, find_anchor,
    masked_digest, prefilter_tag,
};

/// A broken rule of the model, at `at`.
fn rule(what: &'static str, at: impl ToString) -> SigError {
    SigError::Rule {
        what,
        at: at.to_string(),
    }
}

/// The recipe of one built-in set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SigRecipe<'a> {
    /// The set's name: its module under `sig/sets/` and, upper-cased, its constant (`dct4_uem` → `DCT4_UEM`).
    pub(crate) name: &'a str,
    /// What the set is for: the generated constant's doc.
    pub(crate) what: &'a str,
    /// The flash address of image offset 0, which `donor_va` counts from.
    pub(crate) flash_base: u32,
    /// The landmarks, in the set's order.
    pub(crate) sigs: &'a [RecipeSig<'a>],
}

/// The recipe of one landmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RecipeSig<'a> {
    /// Its name.
    pub(crate) name: &'a str,
    /// Code or literal.
    pub(crate) kind: Kind,
    /// What the landmark is: a comment of the generated set.
    pub(crate) what: &'a str,
    /// Its variants, in the order hits are counted.
    pub(crate) variants: &'a [Cut<'a>],
}

/// Where one variant is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cut<'a> {
    /// The instruction set.
    pub(crate) isa: Isa,
    /// The donor image, a path relative to the corpus root.
    pub(crate) donor: &'a str,
    /// The flash address of the window's first byte in the donor.
    pub(crate) donor_va: u32,
    /// The window's length in bytes.
    pub(crate) len: usize,
    /// Window offsets whose mask byte is forced to `0x00`.
    pub(crate) wild: &'a [usize],
    /// Window offsets whose mask byte is forced to `0xFF`.
    pub(crate) keep: &'a [usize],
    /// Added to a code match.
    pub(crate) addend: i32,
    /// A literal's offset from the match; `Some` exactly for a literal landmark.
    pub(crate) lit_off: Option<u8>,
    /// Why the variant exists: a comment of the generated set.
    pub(crate) why: &'a str,
}

impl SigRecipe<'_> {
    /// Every donor the recipe cuts from, in first use.
    #[must_use]
    pub(crate) fn donors(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for c in self.sigs.iter().flat_map(|s| s.variants) {
            if !out.contains(&c.donor) {
                out.push(c.donor);
            }
        }
        out
    }
}

/// One variant as derived: what the model commits of its window.
struct Derived {
    mask: Vec<u8>,
    sha256: [u8; 32],
    tag: u16,
}

fn cut_one(flash_base: u32, c: &Cut<'_>, image: &[u8], at: &str) -> Result<Derived, SigError> {
    if c.len < MIN_LEN || !c.len.is_multiple_of(c.isa.stride()) {
        return Err(rule("a window under 12 bytes or not whole instructions", at));
    }
    let window = c
        .donor_va
        .checked_sub(flash_base)
        .and_then(|o| usize::try_from(o).ok())
        .and_then(|o| image.get(o..o.checked_add(c.len)?))
        .ok_or_else(|| rule("the window lies outside the donor", at))?;
    let mut mask = automask(window, c.isa);
    for (indices, value) in [(c.wild, 0x00u8), (c.keep, 0xFF)] {
        for &k in indices {
            *mask
                .get_mut(k)
                .ok_or_else(|| rule("a wild or keep index past the window", format!("{at} [{k}]")))? = value;
        }
    }
    let (anchor, run) = find_anchor(&mask);
    let head = window
        .get(anchor..anchor.saturating_add(PREFILTER_WIDTH))
        .filter(|_| run >= PREFILTER_WIDTH)
        .ok_or_else(|| rule("the longest concrete run is shorter than the three-byte prefilter", at))?;
    Ok(Derived {
        sha256: masked_digest(window, &mask),
        tag: prefilter_tag(head),
        mask,
    })
}

/// Derives a recipe's set: per variant, `len` bytes of its donor at `donor_va` (`donor` answers a recipe's donor path),
/// masked by [`automask`] with the `wild` and `keep` bytes forced, reduced to what the model commits (the mask, the
/// SHA-256 of the masked window, the prefilter tag) and loaded under the model's rules ([`SigSet::from_def`]). No donor
/// byte leaves this function.
///
/// # Errors
/// [`SigError::Rule`]: a donor not given, a window outside its donor, an index past the window, or a rule of the model
/// the variant breaks (a window under the floors, `lit_off` on the wrong kind).
pub(crate) fn derive<'d>(recipe: &SigRecipe<'_>, donor: impl Fn(&str) -> Option<&'d [u8]>) -> Result<SigSet, SigError> {
    let mut derived: Vec<Vec<Derived>> = Vec::with_capacity(recipe.sigs.len());
    for s in recipe.sigs {
        let mut vs = Vec::with_capacity(s.variants.len());
        for (i, c) in s.variants.iter().enumerate() {
            let at = format!("{}#{i}", s.name);
            let image =
                donor(c.donor).ok_or_else(|| rule("the donor image is not given", format!("{at}: {}", c.donor)))?;
            vs.push(cut_one(recipe.flash_base, c, image, &at)?);
        }
        derived.push(vs);
    }
    let variants: Vec<Vec<VariantDef<'_>>> = recipe
        .sigs
        .iter()
        .zip(&derived)
        .map(|(s, ds)| {
            s.variants
                .iter()
                .zip(ds)
                .map(|(c, d)| VariantDef {
                    isa: c.isa,
                    mask: &d.mask,
                    sha256: d.sha256,
                    tag: d.tag,
                    addend: c.addend,
                    lit_off: c.lit_off,
                    donor: c.donor,
                    donor_va: c.donor_va,
                })
                .collect()
        })
        .collect();
    let sigs: Vec<SigDef<'_>> = recipe
        .sigs
        .iter()
        .zip(&variants)
        .map(|(s, v)| SigDef {
            name: s.name,
            kind: s.kind,
            variants: v,
        })
        .collect();
    SigSet::from_def(&SetDef {
        flash_base: recipe.flash_base,
        sigs: &sigs,
    })
}
