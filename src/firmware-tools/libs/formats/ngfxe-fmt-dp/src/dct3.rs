// SPDX-License-Identifier: MPL-2.0

//! The DCT-3 flash tool's configuration files: the market INI, the product profile word, and the prommer's flash-update
//! INI.
//!
//! - `dp.dct3-market-ini` (`<designator>.ini`: `nsb-3.ini`, `nam-2.ini`, the Wise installers' INI stream): one
//!   `[<designator>_RESTOREFILES]` section (`EraseDefinedArea`, `LowEraseLimit`/`HighEraseLimit` as hex flash
//!   addresses, `ImageFile` the MCU flash file, `ROM4ImageFile`, `Market<n>`/`MarketDesc<n>`, `LastSelection`), then
//!   one section per market naming its `PpmFile` (the language pack), `WugFile`, `CliFile` and `PpFile`. It pairs the
//!   MCU
//!   file with each language variant: the corpus's pairing oracle. The descriptions carry the markets' 7-digit product
//!   codes. \[C\] every market INI of the corpus.
//! - `dp.pp.dct3` (`.pp`): the DCT-3 product profile, eight hex digits (a 32-bit word) and an optional line end
//!   \[C\] (8–10 bytes each); named by the market INI's `PpFile`.
//! - `dp.flashupdate-ini` (`fps8upd.ini`): the prommer's update configuration: `[ApplicationFiles]` (the FPGA file
//!   and the prommer application), `[SecondaryBootFiles]`, `[AlgorithmFiles]` and `[DCT3Files]`, each a numbered
//!   `File<n>`/`FileMode<n>` list. \[C\] the corpus's one (a DCT-4 TDMA package's, `[DCT3Files]` empty).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_upto};
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source};

use crate::ini::{Ini, Section, looks_like_ini};
use crate::{Leaf, TEXT_MAX, read_text};

/// `dp.dct3-market-ini`.
pub const DCT3_MARKET_INI: FormatId = FormatId::new("dp.dct3-market-ini");
/// `dp.pp.dct3`.
pub const PP_DCT3: FormatId = FormatId::new("dp.pp.dct3");
/// `dp.flashupdate-ini`.
pub const FLASHUPDATE_INI: FormatId = FormatId::new("dp.flashupdate-ini");

/// The market section's suffix.
const RESTORE: &str = "_RESTOREFILES";

/// One market of a market INI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Market {
    /// The market's id (`Market<n>`'s value, also its section's name).
    pub id: String,
    /// `MarketDesc<n>`.
    pub description: Option<String>,
    /// The language pack (`PpmFile`).
    pub ppm_file: Option<String>,
    /// The product profile (`PpFile`).
    pub pp_file: Option<String>,
    /// The operator logo (`WugFile`).
    pub wug_file: Option<String>,
    /// The caller-group icons (`CliFile`).
    pub cli_file: Option<String>,
}

/// A market INI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarketIni {
    /// The designator the section names (`NSB-3`).
    pub product: String,
    /// `EraseDefinedArea`.
    pub erase_defined_area: Option<bool>,
    /// `LowEraseLimit`..=`HighEraseLimit` (flash offsets, hex in the file).
    pub erase: Option<(u32, u32)>,
    /// `ImageFile`: the MCU flash file.
    pub image_file: Option<String>,
    /// `ROM4ImageFile`.
    pub rom4_image_file: Option<String>,
    /// The markets, in `Market<n>` order.
    pub markets: Vec<Market>,
}

/// A hex number as the files write one: one optional `0x` or `0X`, then hex digits alone.
pub(crate) fn hex(v: Option<&str>) -> Option<u32> {
    let t = v?.trim();
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(t, 16).ok()
}

/// The `…_RESTOREFILES` section of `ini`.
fn restore_section(ini: &Ini) -> Option<&Section> {
    ini.sections().iter().find(|s| {
        s.name
            .get(s.name.len().saturating_sub(RESTORE.len())..)
            .is_some_and(|t| t.eq_ignore_ascii_case(RESTORE))
            && s.name.len() > RESTORE.len()
    })
}

impl MarketIni {
    /// Reads the typed view, when `ini` has a `…_RESTOREFILES` section.
    #[must_use]
    pub fn from_ini(ini: &Ini) -> Option<MarketIni> {
        let r = restore_section(ini)?;
        let product = String::from(r.name.get(..r.name.len().saturating_sub(RESTORE.len()))?.trim());
        let mut markets = Vec::new();
        for n in 1..=999u32 {
            let Some(id) = r.text(&alloc::format!("Market{n}")) else {
                break;
            };
            let sec = ini.section(&id);
            markets.push(Market {
                description: r.text(&alloc::format!("MarketDesc{n}")),
                ppm_file: sec.and_then(|s| s.text("PpmFile")),
                pp_file: sec.and_then(|s| s.text("PpFile")),
                wug_file: sec.and_then(|s| s.text("WugFile")),
                cli_file: sec.and_then(|s| s.text("CliFile")),
                id,
            });
        }
        let erase = match (hex(r.get("LowEraseLimit")), hex(r.get("HighEraseLimit"))) {
            (Some(lo), Some(hi)) => Some((lo, hi)),
            _ => None,
        };
        Some(MarketIni {
            product,
            erase_defined_area: r.get("EraseDefinedArea").map(|v| v.trim().eq_ignore_ascii_case("yes")),
            erase,
            image_file: r.text("ImageFile"),
            rom4_image_file: r.text("ROM4ImageFile"),
            markets,
        })
    }

    /// The distinct language packs the markets name, in first-use order.
    #[must_use]
    pub fn ppm_files(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for m in &self.markets {
            if let Some(p) = m.ppm_file.as_deref()
                && !out.iter().any(|q| q.eq_ignore_ascii_case(p))
            {
                out.push(p);
            }
        }
        out
    }
}

/// A DCT-3 product profile word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileWord {
    /// The 32-bit word.
    pub word: u32,
}

/// Parses a DCT-3 `.pp`: exactly eight hex digits, then nothing or one line end (`\n`, `\r\n`).
#[must_use]
pub fn profile_word(b: &[u8]) -> Option<ProfileWord> {
    let digits = b.get(..8)?;
    let rest = b.get(8..)?;
    if !digits.iter().all(u8::is_ascii_hexdigit) || !matches!(rest, b"" | b"\n" | b"\r\n") {
        return None;
    }
    let s = core::str::from_utf8(digits).ok()?;
    Some(ProfileWord {
        word: u32::from_str_radix(s, 16).ok()?,
    })
}

/// One `File<n>`/`FileMode<n>` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateFile {
    /// The file.
    pub file: String,
    /// `version`, `force` or `ask` (as written, lower-cased).
    pub mode: Option<String>,
}

/// A prommer's flash-update INI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlashUpdateIni {
    /// The FPGA file (`[ApplicationFiles] FPGA`).
    pub fpga: Option<String>,
    /// The prommer application (`[ApplicationFiles] Application`).
    pub application: Option<String>,
    /// `[SecondaryBootFiles]`.
    pub secondary_boot: Vec<UpdateFile>,
    /// `[AlgorithmFiles]`.
    pub algorithms: Vec<UpdateFile>,
    /// `[DCT3Files]`.
    pub dct3: Vec<UpdateFile>,
}

fn update_files(sec: Option<&Section>) -> Vec<UpdateFile> {
    let Some(s) = sec else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for n in 1..=999u32 {
        let Some(file) = s.text(&alloc::format!("File{n}")) else {
            break;
        };
        out.push(UpdateFile {
            file,
            mode: s.text(&alloc::format!("FileMode{n}")).map(|m| m.to_ascii_lowercase()),
        });
    }
    out
}

impl FlashUpdateIni {
    /// Reads the typed view, when `ini` has the `[ApplicationFiles]` and `[AlgorithmFiles]` sections.
    #[must_use]
    pub fn from_ini(ini: &Ini) -> Option<FlashUpdateIni> {
        let app = ini.section("ApplicationFiles")?;
        ini.section("AlgorithmFiles")?;
        Some(FlashUpdateIni {
            fpga: app.text("FPGA"),
            application: app.text("Application"),
            secondary_boot: update_files(ini.section("SecondaryBootFiles")),
            algorithms: update_files(ini.section("AlgorithmFiles")),
            dct3: update_files(ini.section("DCT3Files")),
        })
    }
}

// ---- the formats ---------------------------------------------------------------------------------------------------

/// The `dp.dct3-market-ini` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct MarketIniFormat;

impl Format for MarketIniFormat {
    fn id(&self) -> FormatId {
        DCT3_MARKET_INI
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len > TEXT_MAX || !looks_like_ini(p.head) {
            return;
        }
        if restore_section(&Ini::parse(p.head)).is_some() {
            out.push(
                Candidate::new(DCT3_MARKET_INI, 85, ProbeFit::Exact)
                    .because("a [<designator>_RESTOREFILES] section", None),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let ini = Ini::parse(&read_text(src, "configuration file size")?);
        MarketIni::from_ini(&ini).ok_or_else(|| bad(DCT3_MARKET_INI, 0, "[…_RESTOREFILES]"))?;
        Ok(Box::new(Leaf::with_diags(ini.diagnostics)))
    }
}

/// The `dp.pp.dct3` format: eight hex digits in a file named `*.pp` (the name decides between a profile word and any
/// other eight-digit text; the grammar is exact).
#[derive(Clone, Copy, Debug, Default)]
pub struct ProfileWordFormat;

impl Format for ProfileWordFormat {
    fn id(&self) -> FormatId {
        PP_DCT3
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let named = p
            .name
            .is_some_and(|n| n.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("pp")));
        if named && p.len <= 10 && profile_word(p.head).is_some() {
            out.push(
                Candidate::new(PP_DCT3, 80, ProbeFit::Exact).because("eight hex digits in a .pp file", Some(0..8)),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let b = read_upto(src, 0, 16)?;
        profile_word(&b).ok_or_else(|| bad(PP_DCT3, 0, "eight hex digits"))?;
        Ok(Box::new(Leaf::default()))
    }
}

/// The `dp.flashupdate-ini` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlashUpdateIniFormat;

impl Format for FlashUpdateIniFormat {
    fn id(&self) -> FormatId {
        FLASHUPDATE_INI
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if p.len > TEXT_MAX || !looks_like_ini(p.head) {
            return;
        }
        if FlashUpdateIni::from_ini(&Ini::parse(p.head)).is_some() {
            out.push(
                Candidate::new(FLASHUPDATE_INI, 85, ProbeFit::Exact)
                    .because("[ApplicationFiles] and [AlgorithmFiles]", None),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let ini = Ini::parse(&read_text(src, "configuration file size")?);
        FlashUpdateIni::from_ini(&ini).ok_or_else(|| bad(FLASHUPDATE_INI, 0, "[ApplicationFiles]"))?;
        Ok(Box::new(Leaf::with_diags(ini.diagnostics)))
    }
}

#[cfg(test)]
mod tests {
    use super::{FlashUpdateIni, MarketIni, hex, profile_word};
    use crate::ini::Ini;

    #[test]
    fn a_hex_number_takes_one_prefix_and_digits_alone() {
        assert_eq!(hex(Some(" 0x1A ")), Some(0x1A));
        assert_eq!(hex(Some("0X1a")), Some(0x1A));
        assert_eq!(hex(Some("2FFFFF")), Some(0x2F_FFFF));
        for bad in ["0x0x10", "+10", "0x", "", "-1", "1 0", "0x+1"] {
            assert_eq!(hex(Some(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn market_ini() {
        let t =
            b";\r\n[XYZ-91_RESTOREFILES]\r\nEraseDefinedArea=Yes\r\nLowEraseLimit=200000\r\nHighEraseLimit=2FFFFF\r\n\
                  Market1=ONE\r\nMarketDesc1=One (0000001)\r\nMarket2=TWO\r\nImageFile=xyz___9.910\r\n\r\n[ONE]\r\n\
                  PpmFile=xyz___9.91a\r\nPpFile=xyz.pp\r\n[TWO]\r\nPpmFile=xyz___9.91b\r\n";
        let m = MarketIni::from_ini(&Ini::parse(t)).unwrap();
        assert_eq!(m.product, "XYZ-91");
        assert_eq!(m.erase, Some((0x20_0000, 0x2F_FFFF)));
        assert_eq!(m.erase_defined_area, Some(true));
        assert_eq!(m.image_file.as_deref(), Some("xyz___9.910"));
        assert_eq!(m.markets.len(), 2);
        assert_eq!(m.markets[0].pp_file.as_deref(), Some("xyz.pp"));
        assert_eq!(m.ppm_files(), ["xyz___9.91a", "xyz___9.91b"]);
        assert!(MarketIni::from_ini(&Ini::parse(b"[_RESTOREFILES]\nx=1\n")).is_none());
    }

    #[test]
    fn profile_words_and_update_inis() {
        assert_eq!(profile_word(b"A30000D0\n").unwrap().word, 0xA300_00D0);
        assert_eq!(profile_word(b"27210050").unwrap().word, 0x2721_0050);
        assert_eq!(profile_word(b"670200C0\r\n").unwrap().word, 0x6702_00C0);
        assert!(profile_word(b"A30000D").is_none());
        assert!(profile_word(b"A30000D0x").is_none());
        let u = FlashUpdateIni::from_ini(&Ini::parse(
            b";prommer update configuration file v. 2.10.000\n[ApplicationFiles]\nFPGA= f.mcs\nApplication= a.bin\n\
              [SecondaryBootFiles]\nFile1= x.fia\nFileMode1= force\n[AlgorithmFiles]\nFile1= y.fia\nFileMode1= Version\n\
              [DCT3Files]\n",
        ))
        .unwrap();
        assert_eq!(u.fpga.as_deref(), Some("f.mcs"));
        assert_eq!(u.secondary_boot[0].mode.as_deref(), Some("force"));
        assert_eq!(u.algorithms[0].mode.as_deref(), Some("version"));
        assert!(u.dct3.is_empty());
    }
}
