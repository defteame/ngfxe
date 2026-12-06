// SPDX-License-Identifier: MPL-2.0

//! Reading a `ngfxe.signatures/1` file (the masked-byte format, the input of `--signatures`) into a [`SigSet`], with
//! its hard errors (`docs/formats/signatures.md#the-ngfxesignatures1-file`): an unknown key, a bad hex string, a
//! pattern/mask length mismatch, a pattern byte its mask ignores, a window under twelve bytes or not a whole number of
//! instructions, no concrete byte, too many variants or landmarks, a duplicate name, an unknown schema or isa. A file
//! that half-loads is worse than one that does not load: its failure shows as a MISS nobody was looking at. The helpers
//! of the rules both models share serve [`super::SigSet::from_def`] too.
//!
//! The TOML itself is read by the `toml` crate in its `no_std` form (`parse` + `serde`), strictly
//! (`deny_unknown_fields`). An `ngfxe.emu.signatures/2` file is refused by name: that model's sets are Rust code.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_bytes::hex::digit;
use serde::Deserialize;

use super::{
    Donor, Isa, Kind, MAX_LEN, MAX_SIGS, MAX_VARIANTS, MIN_LEN, NAME_MAX, PREFILTER_WIDTH, SCHEMA_V1, SCHEMA_V2,
    Schema, SigSet, Signature, Variant, find_anchor, prefilter_tag,
};

/// Why a signature file was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SigError {
    /// The text is not TOML, or a key has the wrong type or is unknown (the parser's message, with its line).
    #[error("TOML: {0}")]
    Toml(String),
    /// The schema is neither `/1` nor `/2` (`ERR_MISMATCH`).
    #[error("unknown schema `{0}`")]
    Schema(String),
    /// A rule of the format; `at` names the landmark or value.
    #[error("{what}{}", at_suffix(.at))]
    Rule {
        /// The rule broken.
        what: &'static str,
        /// Where (a landmark name, a value), or empty.
        at: String,
    },
}

fn at_suffix(at: &str) -> String {
    if at.is_empty() {
        String::new()
    } else {
        format!(": {at}")
    }
}

pub(super) fn rule(what: &'static str, at: impl ToString) -> SigError {
    SigError::Rule {
        what,
        at: at.to_string(),
    }
}

fn toml_err(e: &toml_nostd::de::Error) -> SigError {
    SigError::Toml(format!("{e}").trim_end().to_string())
}

#[derive(Deserialize)]
struct Head {
    schema: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV1 {
    #[allow(dead_code)]
    schema: String,
    flash_base: i64,
    #[serde(default)]
    sig: Vec<SigV1>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SigV1 {
    name: String,
    kind: String,
    #[serde(default)]
    variant: Vec<VarV1>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VarV1 {
    isa: String,
    donor: Option<String>,
    donor_va: i64,
    addend: i64,
    lit_off: Option<i64>,
    pattern: String,
    mask: String,
}

/// `"B5 70 1C 00"` → bytes: whitespace between bytes, exactly two hex digits each; a lone digit or three in a row is
/// an error (`"B5 7 1C"` silently becoming three bytes is the quiet data loss it refuses).
fn hexbytes(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    loop {
        while matches!(b.get(i), Some(b' ' | b'\t')) {
            i = i.saturating_add(1);
        }
        let Some(&hi) = b.get(i) else {
            break;
        };
        let lo = *b.get(i.saturating_add(1))?;
        let v = (digit(hi)? << 4) | digit(lo)?;
        i = i.saturating_add(2);
        if !matches!(b.get(i), None | Some(b' ' | b'\t')) {
            return None;
        }
        if out.len() >= MAX_LEN {
            return None;
        }
        out.push(v);
    }
    Some(out)
}

fn flash_base(v: i64) -> Result<u32, SigError> {
    u32::try_from(v).map_err(|_| rule("flash_base out of range", v))
}

fn isa(s: &str) -> Result<Isa, SigError> {
    match s {
        "thumb" => Ok(Isa::Thumb),
        "arm" => Ok(Isa::Arm),
        other => Err(rule("isa must be \"thumb\" or \"arm\"", other)),
    }
}

fn kind(s: &str) -> Result<Kind, SigError> {
    match s {
        "code" => Ok(Kind::Code),
        "literal" => Ok(Kind::Literal),
        other => Err(rule("kind must be \"code\" or \"literal\"", other)),
    }
}

pub(super) fn name(s: &str) -> Result<String, SigError> {
    if s.is_empty() || s.len() > NAME_MAX {
        return Err(rule("signature name is empty or too long", s));
    }
    Ok(s.to_string())
}

pub(super) fn addend(v: i64) -> Result<i32, SigError> {
    if !(-0x7F_FFFF..=0x7F_FFFF).contains(&v) {
        return Err(rule("addend out of range", v));
    }
    i32::try_from(v).map_err(|_| rule("addend out of range", v))
}

fn lit_off(k: Kind, v: Option<i64>, sig: &str) -> Result<u8, SigError> {
    match (k, v) {
        (Kind::Literal, Some(v)) => u8::try_from(v).map_err(|_| rule("lit_off out of range", v)),
        (Kind::Literal, None) => Err(rule("missing or non-integer key: lit_off", sig)),
        (Kind::Code, Some(_)) => Err(rule("unknown key: lit_off (a code signature)", sig)),
        (Kind::Code, None) => Ok(0),
    }
}

/// The shape rules common to both schemas; answers the anchor.
pub(super) fn shape(mask: &[u8], isa: Isa, sig: &str) -> Result<(usize, usize), SigError> {
    if mask.len() < MIN_LEN {
        return Err(rule("signature shorter than 12 bytes", sig));
    }
    if !mask.len().is_multiple_of(isa.stride()) {
        return Err(rule(
            "signature length is not a whole number of instructions for its isa",
            sig,
        ));
    }
    let anchor = find_anchor(mask);
    if anchor.1 == 0 {
        return Err(rule("signature has no concrete byte -- it would match everywhere", sig));
    }
    Ok(anchor)
}

pub(super) fn sigs_common(n: usize) -> Result<(), SigError> {
    if n == 0 {
        return Err(rule("no [[sig]] tables", ""));
    }
    if n > MAX_SIGS {
        return Err(rule("too many [[sig]] tables", n));
    }
    Ok(())
}

pub(super) fn variants_common(n: usize, sig: &str) -> Result<(), SigError> {
    if n == 0 {
        return Err(rule("signature has no [[sig.variant]]", sig));
    }
    if n > MAX_VARIANTS {
        return Err(rule("too many variants", sig));
    }
    Ok(())
}

pub(super) fn push_unique(out: &mut Vec<Signature>, s: Signature) -> Result<(), SigError> {
    if out.iter().any(|o| o.name == s.name) {
        return Err(rule("duplicate signature name", &s.name));
    }
    out.push(s);
    Ok(())
}

fn v1(text: &str) -> Result<SigSet, SigError> {
    let f: FileV1 = toml_nostd::from_str(text).map_err(|e| toml_err(&e))?;
    let flash_base = flash_base(f.flash_base)?;
    sigs_common(f.sig.len())?;
    let mut sigs = Vec::with_capacity(f.sig.len());
    for s in f.sig {
        let nm = name(&s.name)?;
        let k = kind(&s.kind)?;
        variants_common(s.variant.len(), &nm)?;
        let mut variants = Vec::with_capacity(s.variant.len());
        for v in s.variant {
            let isa = isa(&v.isa)?;
            let (Some(pattern), Some(mask)) = (hexbytes(&v.pattern), hexbytes(&v.mask)) else {
                return Err(rule("pattern/mask is not space-separated hex bytes", &nm));
            };
            if pattern.len() != mask.len() {
                return Err(rule("pattern and mask differ in length", &nm));
            }
            let anchor = shape(&mask, isa, &nm)?;
            if pattern.iter().zip(&mask).any(|(p, m)| p & !m != 0) {
                return Err(rule("pattern carries a byte its mask ignores", &nm));
            }
            let lit_off = lit_off(k, v.lit_off, &nm)?;
            let addend = addend(v.addend)?;
            let va = u32::try_from(v.donor_va).map_err(|_| rule("donor_va out of range", v.donor_va))?;
            let pf = anchor.1.min(PREFILTER_WIDTH);
            let tag = prefilter_tag(pattern.get(anchor.0..anchor.0.saturating_add(pf)).unwrap_or_default());
            variants.push(Variant {
                isa,
                digest: ngfxe_digest::sha256(&pattern),
                mask,
                tag,
                addend,
                lit_off,
                anchor,
                donor: Donor { image: v.donor, va },
            });
        }
        push_unique(
            &mut sigs,
            Signature {
                name: nm,
                kind: k,
                variants,
            },
        )?;
    }
    Ok(SigSet {
        schema: Schema::V1,
        flash_base,
        sigs,
    })
}

pub(super) fn parse(text: &str) -> Result<SigSet, SigError> {
    let head: Head = toml_nostd::from_str(text).map_err(|e| toml_err(&e))?;
    match head.schema.as_deref() {
        Some(SCHEMA_V1) => v1(text),
        Some(SCHEMA_V2) => Err(rule(
            "ngfxe.emu.signatures/2 files are not read: the model's sets are Rust code (ngfxe_fw_mcu::sig::SetDef)",
            "",
        )),
        Some(other) => Err(SigError::Schema(other.to_string())),
        None => Err(rule("missing or non-string key", "schema")),
    }
}
