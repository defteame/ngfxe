// SPDX-License-Identifier: MPL-2.0

//! Loading a set written as code ([`SetDef`]) under the `ngfxe.emu.signatures/2` model's rules: the format's (the
//! landmark and variant counts, the name, 12–96 bytes of whole instructions with a concrete byte, the addend's range,
//! `lit_off` exactly on literals, unique names) and the model's two floors (a three-byte anchor for the prefilter, 64
//! significant bits so a digest cannot be inverted).

use alloc::string::ToString;
use alloc::vec::Vec;

use super::parse::{addend, name, push_unique, rule, shape, sigs_common, variants_common};
use super::{
    Donor, Kind, MAX_LEN, MIN_SIGNIFICANT_BITS, PREFILTER_WIDTH, Schema, SetDef, SigError, SigSet, Signature, Variant,
    significant_bits,
};

pub(super) fn load(def: &SetDef<'_>) -> Result<SigSet, SigError> {
    sigs_common(def.sigs.len())?;
    let mut sigs = Vec::with_capacity(def.sigs.len());
    for s in def.sigs {
        let nm = name(s.name)?;
        variants_common(s.variants.len(), &nm)?;
        let mut variants = Vec::with_capacity(s.variants.len());
        for v in s.variants {
            if v.mask.len() > MAX_LEN {
                return Err(rule("signature longer than 96 bytes", &nm));
            }
            let anchor = shape(v.mask, v.isa, &nm)?;
            if anchor.1 < PREFILTER_WIDTH {
                return Err(rule(
                    "the longest concrete run is shorter than the three-byte prefilter",
                    &nm,
                ));
            }
            if significant_bits(v.mask) < MIN_SIGNIFICANT_BITS {
                return Err(rule(
                    "fewer than 64 significant bits: the digest could be inverted",
                    &nm,
                ));
            }
            let lit_off = match (s.kind, v.lit_off) {
                (Kind::Literal, Some(off)) => off,
                (Kind::Literal, None) => return Err(rule("a literal variant without lit_off", &nm)),
                (Kind::Code, Some(_)) => return Err(rule("lit_off on a code signature", &nm)),
                (Kind::Code, None) => 0,
            };
            variants.push(Variant {
                isa: v.isa,
                mask: v.mask.to_vec(),
                digest: v.sha256,
                tag: v.tag,
                addend: addend(i64::from(v.addend))?,
                lit_off,
                anchor,
                donor: Donor {
                    image: Some(v.donor.to_string()),
                    va: v.donor_va,
                },
            });
        }
        push_unique(
            &mut sigs,
            Signature {
                name: nm,
                kind: s.kind,
                variants,
            },
        )?;
    }
    Ok(SigSet {
        schema: Schema::V2,
        flash_base: def.flash_base,
        sigs,
    })
}
