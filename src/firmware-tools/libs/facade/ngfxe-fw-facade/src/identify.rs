// SPDX-License-Identifier: MPL-2.0

//! What `ngfxe-fw identify` says of a node, for every surface, as one [`IdentifyRecord`]: the node's format and
//! outcome, length and SHA-256, a Phoenix container's facts (role, records, `C2`/`C3`, CPU base, erase areas), a DCT-4
//! MCU image's or die's facts (identity, entry, MCU span, PPM base, checksum, their canonical texts), a decrypted TIKU
//! image's (identity, window, entry, the two DSP programs) and a pack's (a language pack's letter and languages, a
//! content pack's files). A phone's NOR as read off the chip ([`crate::nor`]) is told by its flash image: the MCU's
//! facts and, beside them, its language pack's. `ngfxe-fw identify` prints it (`--json`, and its text form read off the
//! same value) and the studio shows it through the dispatcher. The command line's golden
//! (`src/firmware-tools/apps/ngfxe-fw-cli/tests/golden/identify.txt`) holds the printed bytes;
//! `tests/tests/fw_studio.rs` tests the two surfaces on real inputs.

use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_ppm::model::magic;
use ngfxe_fw_census::probe::{Image as CensusImage, identity as census_identity, names};
use ngfxe_fw_census::record::Platform;
use ngfxe_fw_core::{Error, NodeId, OpCtx, Outcome};
use ngfxe_fw_mcu::checksum::mcu_checksum;
use ngfxe_fw_mcu::entry::EntryError;
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::ident::IdentError;
use ngfxe_fw_mcu::tiku::{dsp as tiku_dsp, header as tiku_header};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, ImageFacts, image_facts};
use ngfxe_fw_proto::identify::{
    ChecksumFacts, EntryFacts, FactTexts, IdentifyRecord, IdentityFacts, McuFacts, PackFacts, PhoenixFacts, TikuFacts,
    TikuProgramFacts,
};

use crate::Session;
use crate::phoenix::FlashFile;
use crate::window::pack_facts;

/// `0x` and eight upper-case hex digits.
#[must_use]
pub fn hex32(v: u32) -> String {
    format!("0x{v:08X}")
}

/// The model names the phone of the type designator `designator` was sold under, the model first, as the product catalog
/// spells them (a type of a phone for other countries often by a letter after the name: `3100b`); none for a type it
/// does not hold or names by none.
#[must_use]
pub fn names_of_type(designator: &str) -> &'static [&'static str] {
    ngfxe_fw_kb::products::resolve(designator).map_or(&[], |p| if p.names == ["unknown"] { &[] } else { p.names })
}

/// An outcome as the CLI prints it: its name, then its public details, as the studio's page says them (`Partial:
/// DecryptOracle`, `Encrypted: cipher tiku.mcu, key required, 1 range`). Never an `Unknown`'s magic, which is the
/// input's own first bytes (firmware, private).
#[must_use]
pub fn outcome_text(o: &Outcome) -> String {
    match o {
        Outcome::Partial { missing } => {
            let gaps: Vec<&str> = missing.iter().map(|g| &*g.what).collect();
            format!("{}: {}", o.name(), gaps.join("; "))
        }
        Outcome::Encrypted { cipher, key, ranges } => format!(
            "{}: cipher {}, key {}, {} range{}",
            o.name(),
            cipher.map_or_else(|| String::from("unknown"), |c| c.to_string()),
            crate::convert::key_state(key),
            ranges.len(),
            if ranges.len() == 1 { "" } else { "s" }
        ),
        Outcome::Unsupported { what, missing_feature } => match missing_feature {
            Some(f) => format!("{}: {what} (needs feature {f})", o.name()),
            None => format!("{}: {what}", o.name()),
        },
        Outcome::Rejected { guard } => format!("{} by {}", o.name(), guard.name()),
        Outcome::Supported | Outcome::Unknown { .. } => o.name().to_owned(),
    }
}

/// The `ident`, `entry` and `ppm` texts of an image's facts (the MCU facts golden's canonical forms).
#[must_use]
pub fn fact_texts(f: &ImageFacts) -> FactTexts {
    let ident = match &f.identity {
        Ok(id) => format!("OK|0x{:08X}|{}|{}|{}", id.va, id.version, id.date, id.product),
        Err(IdentError::NotFound) => "FORMAT".to_owned(),
        Err(IdentError::TwoProducts { .. }) => "MISMATCH".to_owned(),
    };
    let word = f.entry_word.unwrap_or(0);
    let entry = match f.entry {
        Ok(t) => format!("OK|0x{word:08X}|0x{t:08X}"),
        Err(EntryError::BelowBase) => format!("OTHER|0x{word:08X}"),
        Err(_) => format!("FORMAT|0x{word:08X}"),
    };
    let ppm = f.ppm_base.map_or_else(|| "NONE".to_owned(), |v| format!("0x{v:08X}"));
    FactTexts { ident, entry, ppm }
}

/// Whether `b` looks like a DCT-4 MCU image or die: an identity block or a decodable entry in its MCU span.
#[must_use]
pub fn is_mcu(b: &[u8]) -> bool {
    let f = image_facts(b);
    f.identity.is_ok() || f.entry.is_ok()
}

/// The software version and the type designator a DCT-4 MCU image or die states of itself (its identity block), where
/// it states them.
#[must_use]
pub fn mcu_identity(b: &[u8]) -> Option<(String, String)> {
    image_facts(b).identity.ok().map(|id| (id.version, id.product))
}

/// An MCU image's or die's facts (the whole image, linked at `0x01000000`).
#[must_use]
pub fn mcu_facts(b: &[u8]) -> McuFacts {
    let f = image_facts(b);
    let identity = match &f.identity {
        Ok(id) => IdentityFacts::Found {
            va: hex32(id.va),
            version: id.version.clone(),
            date: id.date.clone(),
            product: id.product.clone(),
        },
        Err(e) => IdentityFacts::Error { error: e.to_string() },
    };
    let checksum = match mcu_checksum(b, DCT4_LINK_BASE) {
        Ok(c) => ChecksumFacts::Computed {
            stored: format!("0x{:04X}", c.stored),
            computed: format!("0x{:04X}", c.computed),
            range: [hex32(c.range.0), hex32(c.range.1)],
            verdict: String::from(c.verdict.name()),
        },
        Err(e) => ChecksumFacts::Error { error: e.to_string() },
    };
    McuFacts {
        identity,
        entry: EntryFacts {
            word: f.entry_word.map(hex32),
            target: f.entry.ok().map(hex32),
        },
        span: f.span.bytes,
        ppm_base: f.ppm_base.map(hex32),
        checksum,
        e1: fact_texts(&f),
    }
}

/// A decrypted TIKU MCU image's facts (linked at 0), when `b` is one: a little-endian header naming a window and an
/// entry word, and a DSP program by TIKU's heads (`ngfxe_fw_mcu::tiku`). The identity block is read as the library
/// census reads a TIKU image's (its designator field spelled as the flash files are named).
#[must_use]
pub fn tiku_facts(b: &[u8]) -> Option<TikuFacts> {
    let h = tiku_header::parse(b);
    if h.window.is_none() || h.entry.is_none() {
        return None;
    }
    let programs = tiku_dsp::programs(b);
    if programs.is_empty() {
        return None;
    }
    let found = names::scan(b);
    let identity = census_identity::read(&CensusImage::new(b, Platform::Tiku), &found);
    let pair = |[a, z]: [u32; 2]| [hex32(a), hex32(z)];
    Some(TikuFacts {
        version: identity.as_ref().map(|id| id.version.clone()),
        date: identity.as_ref().map(|id| id.date.clone()),
        product: identity.as_ref().map(|id| id.product.clone()),
        designators: identity.map(|id| id.designators).unwrap_or_default(),
        window: h.window.map(pair),
        entry: h.entry.map(hex32),
        end: h.end.map(hex32),
        cdsp_range: h.cdsp.map(pair),
        programs: programs
            .iter()
            .map(|p| TikuProgramFacts {
                slot: p.slot.name().to_owned(),
                start: hex32(p.start),
                end: hex32(p.end),
                len: p.len(),
                rule: p.rule.id().to_owned(),
            })
            .collect(),
    })
}

/// What the window at the header's `+0x8C` of the image or die `b` says of itself as a pack, where one is there.
#[must_use]
pub fn window_pack(b: &[u8]) -> Option<PackFacts> {
    let at = McuHeader::parse(b)?.ppm_base().checked_sub(DCT4_LINK_BASE)?;
    pack_facts(b.get(usize::try_from(at).ok()?..)?)
}

/// A Phoenix container's facts.
#[must_use]
pub fn phoenix_facts(c: &FlashFile) -> PhoenixFacts {
    let text = |v: &[u8]| String::from_utf8_lossy(v).trim_end_matches('\0').to_owned();
    PhoenixFacts {
        role: String::from(c.model.role.name()),
        records: c.model.records().len() as u64,
        outcome: outcome_text(&c.model.outcome()),
        c2: c.model.token_value(0xC2).map(text),
        c3: c.model.token_values(0xC3).map(text).collect(),
        cpu_base: c.model.cpu().and_then(|v| u32::try_from(v.base).ok()).map(hex32),
        cpu_len: c.model.cpu().map(|v| v.len),
        erase_areas: c.erase_areas().iter().map(|(a, z)| [hex32(*a), hex32(*z)]).collect(),
    }
}

/// What `ngfxe-fw identify` says of node `n`, named `input` (the text the user gave: a host path or a VFS path).
///
/// # Errors
/// As [`Session::info`](ngfxe_fw_vfs::Session::info); what reading the node's bytes fails with.
pub fn record(s: &Session, n: NodeId, input: &str, ctx: &OpCtx<'_>) -> Result<IdentifyRecord, Error> {
    let info = s.info(n, ctx)?;
    let mut r = IdentifyRecord {
        input: input.to_owned(),
        format: info.format.as_ref().map(|f| f.format.as_str().to_owned()),
        outcome: outcome_text(&info.outcome),
        privacy: info.node.privacy.to_string(),
        size: None,
        sha256: None,
        phoenix: None,
        mcu: None,
        tiku: None,
        pack: None,
    };
    if info.node.source.is_some() {
        let b = crate::package::bytes(s, n)?;
        r.size = Some(b.len() as u64);
        r.sha256 = Some(ngfxe_digest::Hex(&ngfxe_digest::sha256(&b)).to_string());
        let is_fls = info
            .format
            .as_ref()
            .is_some_and(|f| f.format.family() == ngfxe_fmt_phoenix::ids::FAMILY);
        if is_fls && let Ok(fls) = FlashFile::parse(b.clone(), ctx.limits) {
            r.phoenix = Some(phoenix_facts(&fls));
            // a language or content pack's container: its window is its CPU space
            if matches!(
                fls.model.role,
                FlashContent::Ppm | FlashContent::PpmLe | FlashContent::UcpLe
            ) && let Ok((_, w)) = fls.flash_cpu_bytes()
            {
                r.pack = pack_facts(&w).map(Box::new);
            }
        }
        // a NOR as read off the chip: its flash image's facts, the MCU's own identity and its language pack beside it;
        // none where it does not unscramble (its language pack's banner is not the MCU's)
        if crate::nor::is_stored(&b, b.len() as u64) {
            if let Ok(u) = crate::nor::unscramble(&b) {
                r.mcu = Some(mcu_facts(&u.die));
                r.pack = window_pack(&u.die).map(Box::new);
            }
            return Ok(r);
        }
        if is_mcu(&b) {
            r.mcu = Some(mcu_facts(&b));
        } else if r.phoenix.is_none() {
            r.tiku = tiku_facts(&b).map(Box::new);
        }
        if r.pack.is_none() && magic(&b).is_some() {
            r.pack = pack_facts(&b).map(Box::new);
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_mcu::image_facts;

    use ngfxe_fw_core::{CipherId, Gap, Guard, KeyMethod, KeyState, Outcome};

    use super::{fact_texts, is_mcu, outcome_text};

    #[test]
    fn fact_texts_of_a_non_image() {
        let t = fact_texts(&image_facts(&[0u8; 0x200]));
        assert_eq!(t.ident, "FORMAT");
        assert!(t.entry.starts_with("FORMAT|") || t.entry.starts_with("OTHER|"));
        assert_eq!(t.ppm, "0x00000000");
        assert!(!is_mcu(&[0u8; 0x200]));
    }

    /// An outcome is a sentence in the studio page's words, never a Rust Debug form.
    #[test]
    fn outcome_text_is_a_sentence() {
        let partial = Outcome::Partial {
            missing: vec![
                Gap {
                    what: "DecryptOracle".into(),
                },
                Gap { what: "x".into() },
            ],
        };
        assert_eq!(outcome_text(&partial), "Partial: DecryptOracle; x");
        let encrypted = Outcome::Encrypted {
            cipher: Some(CipherId::TIKU_MCU),
            key: KeyState::Recovered(KeyMethod::WindowSum),
            ranges: core::iter::once(0x200..0x500).collect(),
        };
        assert_eq!(
            outcome_text(&encrypted),
            "Encrypted: cipher tiku.mcu, key recovered:window-sum, 1 range"
        );
        let unsupported = Outcome::Unsupported {
            what: "LZX".into(),
            missing_feature: Some("lzx"),
        };
        assert_eq!(outcome_text(&unsupported), "Unsupported: LZX (needs feature lzx)");
        let rejected = Outcome::Rejected {
            guard: Guard::DepthLimit,
        };
        assert_eq!(outcome_text(&rejected), "Rejected by DepthLimit");
        assert_eq!(outcome_text(&Outcome::Supported), "Supported");
        assert_eq!(outcome_text(&Outcome::unknown_from(b"MZ")), "Unknown");
    }
}
