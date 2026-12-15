// SPDX-License-Identifier: MPL-2.0

//! The two data package manifests (`dp.product-type-ini`, `dp.product-code-ini`) as typed views over [`Ini`], and their
//! formats.
//!
//! - Product-type INI (`rh_20.ini`: the type with `-` → `_`, any case): recognised structurally by a
//!   `[Flashing]` section with flash-file templates \[C\] (497 of 509 candidates by name; the rest are prommer-update
//!   configs). `ImageFile`, `PPMFile`, `ContentFile`, `NaiFile1`, `Adsp*File` are templates whose `?` takes the
//!   product code's ids; `ImageFile=NONE` (any case, or empty) means the MCU image is named per product code.
//! - Product-code INI (`<7 digits>.ini`): `[ProductInfo] ProductType`, `PpmId`, `ContentPackageId`, `McuSwId`,
//!   `NaiId1`, `Adsp*Id`, `Description`; optionally a per-variant `[Flashing] ImageFile` (dual-MCU DPs), verbatim
//!   `PPMFile`/`ContentFile` in `[ProductInfo]` (RH-14/RH-21), `[ContentPackage] FileName` (NPM-8) and
//!   `[Flash_for_special_HW]` alternates (RM-72/73).
//!
//! Key spellings vary in case only (`PPMId`, `PPMid`, `ContentPackageID`, `AdspSWId`); every lookup is
//! case-insensitive.

use alloc::borrow::{Cow, ToOwned as _};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_all};
use ngfxe_fw_core::{Error, FormatId, OpCtx, Source};

use crate::Leaf;
use crate::ini::{Ini, looks_like_ini};

/// `dp.product-type-ini`.
pub const PRODUCT_TYPE_INI: FormatId = FormatId::new("dp.product-type-ini");
/// `dp.product-code-ini`.
pub const PRODUCT_CODE_INI: FormatId = FormatId::new("dp.product-code-ini");

/// The largest INI read (the largest measured configuration file is a few tens of KiB).
const INI_MAX: u64 = 4 << 20;

/// The product-type INI's file name for a product type: `RH-20` → `rh_20.ini` (Phoenix's `FixProductFileName`).
#[must_use]
pub fn product_type_file_name(product_type: &str) -> String {
    let mut s: String = product_type
        .chars()
        .map(|c| if c == '-' { '_' } else { c.to_ascii_lowercase() })
        .collect();
    s.push_str(".ini");
    s
}

fn number(v: Option<&str>) -> Option<u32> {
    v.and_then(|s| s.trim().parse::<u32>().ok())
}

fn flag(v: Option<&str>) -> bool {
    v.is_some_and(|s| {
        let s = s.trim();
        s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes")
    })
}

/// The flashing timings and policies a product-type INI states for Phoenix's flash sequence (milliseconds), as read.
/// The emulator's factory reads `BeforeExtractDelay` its own way, as the recorded dies read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timings {
    /// `BeforeExtractDelay`: the wait before the on-phone content extraction.
    pub before_extract_delay: Option<u32>,
    /// `ContentExtractingTimeOut`.
    pub content_extracting_timeout: Option<u32>,
    /// `AfterFlashDelay` ("after PPM flash version read").
    pub after_flash_delay: Option<u32>,
    /// `Fps8AfterMcuSwFlashDelay`.
    pub fps8_after_mcu_flash_delay: Option<u32>,
    /// `Fls4AfterMcuSwFlashDelay`.
    pub fls4_after_mcu_flash_delay: Option<u32>,
    /// `FactorySetEnabled`.
    pub factory_set_enabled: bool,
    /// `FactorySetLevel`.
    pub factory_set_level: Option<u32>,
    /// `FactorySetTimeOut`.
    pub factory_set_timeout: Option<u32>,
}

/// A product-type INI (`<type_u>.ini`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductTypeIni {
    /// `[ProductInfo] ProductType`.
    pub product_type: Option<String>,
    /// `[ProductInfo] PpmId`: the default PPM id when no product code overrides it (15 files).
    pub default_ppm_id: Option<String>,
    /// `[Flashing] ImageFile`: the MCU image template (`NONE`/empty: per product code).
    pub image_file: Option<String>,
    /// `[Flashing] PPMFile`.
    pub ppm_file: Option<String>,
    /// `[Flashing] ContentFile`.
    pub content_file: Option<String>,
    /// `[Flashing] NaiFile1`.
    pub nai_file1: Option<String>,
    /// `[Flashing] AdspFile`, `AdspCpFile`, `AdspCp2File`.
    pub adsp_files: [Option<String>; 3],
    /// `[Flashing] ImageFileVersion`.
    pub image_file_version: Option<String>,
    /// `[Flashing] SpecialCaseForMultiSw`, as read: the resolver looks in the `<McuSwId>` sub-directory for any
    /// variant whose product code names a `McuSwId`, whatever this says.
    pub multi_sw: bool,
    /// `[Flashing] RomVersions` present (its grammar unmeasured: not applied).
    pub rom_versions: bool,
    /// The timings.
    pub timings: Timings,
}

impl ProductTypeIni {
    /// The typed view of `ini`; `None` without a `[Flashing]` section holding a flash-file template.
    #[must_use]
    pub fn from_ini(ini: &Ini) -> Option<ProductTypeIni> {
        let f = ini.section("Flashing")?;
        let image_file = f.text("ImageFile");
        let ppm_file = f.text("PPMFile");
        let content_file = f.text("ContentFile");
        if image_file.is_none() && ppm_file.is_none() && content_file.is_none() && f.get("ImageFile").is_none() {
            return None;
        }
        Some(ProductTypeIni {
            product_type: ini.text("ProductInfo", "ProductType"),
            default_ppm_id: ini.text("ProductInfo", "PpmId"),
            image_file,
            ppm_file,
            content_file,
            nai_file1: f.text("NaiFile1"),
            adsp_files: [f.text("AdspFile"), f.text("AdspCpFile"), f.text("AdspCp2File")],
            image_file_version: f.text("ImageFileVersion"),
            multi_sw: flag(f.get("SpecialCaseForMultiSw")),
            rom_versions: f.get("RomVersions").is_some(),
            timings: Timings {
                before_extract_delay: number(f.get("BeforeExtractDelay")),
                content_extracting_timeout: number(f.get("ContentExtractingTimeOut")),
                after_flash_delay: number(f.get("AfterFlashDelay")),
                fps8_after_mcu_flash_delay: number(f.get("Fps8AfterMcuSwFlashDelay")),
                fls4_after_mcu_flash_delay: number(f.get("Fls4AfterMcuSwFlashDelay")),
                factory_set_enabled: flag(f.get("FactorySetEnabled")),
                factory_set_level: number(f.get("FactorySetLevel")),
                factory_set_timeout: number(f.get("FactorySetTimeOut")),
            },
        })
    }

    /// The language packs' name template: `PPMFile` as read, but where it repeats the main image's own name, with no
    /// place for a letter in it (1 file), the packs are named as the image is and the letter is their last character.
    #[must_use]
    pub fn pack_template(&self) -> Option<Cow<'_, str>> {
        let p = self.ppm_file.as_deref()?;
        let images_own = self.image_file.as_deref().is_some_and(|i| i.eq_ignore_ascii_case(p));
        if p.contains('?') || !images_own {
            return Some(Cow::Borrowed(p));
        }
        let mut t = p.to_owned();
        t.pop();
        t.push('?');
        Some(Cow::Owned(t))
    }

    /// Whether the MCU image is named per product code (`ImageFile` absent, empty or `NONE`).
    #[must_use]
    pub fn mcu_per_variant(&self) -> bool {
        self.image_file
            .as_deref()
            .is_none_or(|s| s.eq_ignore_ascii_case("none"))
    }
}

/// A product-code INI (`<code>.ini`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductCodeIni {
    /// `[ProductInfo] ProductType`.
    pub product_type: Option<String>,
    /// `[ProductInfo] Description`.
    pub description: Option<String>,
    /// `[ProductInfo] PpmId`.
    pub ppm_id: Option<String>,
    /// `[ProductInfo] ContentPackageId`.
    pub content_package_id: Option<String>,
    /// `[ProductInfo] McuSwId` (multi-SW DPs).
    pub mcu_sw_id: Option<String>,
    /// `[ProductInfo] NaiId1`.
    pub nai_id1: Option<String>,
    /// `[ProductInfo] AdspSwId`, `AdspCpId`, `AdspCp2Id`.
    pub adsp_ids: [Option<String>; 3],
    /// `[Flashing] ImageFile`: the per-variant MCU image.
    pub image_file: Option<String>,
    /// `[Flashing] ImageFileVersion`.
    pub image_file_version: Option<String>,
    /// `[ProductInfo] PPMFile`: a verbatim PPM name.
    pub ppm_file: Option<String>,
    /// `[ProductInfo] ContentFile`: a verbatim content name.
    pub content_file: Option<String>,
    /// `[ContentPackage] FileName`.
    pub content_package_file: Option<String>,
    /// `[Flash_for_special_HW] Active` set.
    pub special_hw: bool,
    /// `[NMP.Cmn.ProductProfileFN] ProductProfileFile`.
    pub product_profile: Option<String>,
}

impl ProductCodeIni {
    /// The typed view of `ini`; `None` without `[ProductInfo] ProductType`.
    #[must_use]
    pub fn from_ini(ini: &Ini) -> Option<ProductCodeIni> {
        let pi = ini.section("ProductInfo")?;
        let product_type = pi.text("ProductType")?;
        Some(ProductCodeIni {
            product_type: Some(product_type),
            description: pi.text("Description"),
            ppm_id: pi.text("PpmId"),
            content_package_id: pi.text("ContentPackageId"),
            mcu_sw_id: pi.text("McuSwId"),
            nai_id1: pi.text("NaiId1"),
            adsp_ids: [pi.text("AdspSwId"), pi.text("AdspCpId"), pi.text("AdspCp2Id")],
            image_file: ini.text("Flashing", "ImageFile"),
            image_file_version: ini
                .text("Flashing", "ImageFileVersion")
                .or_else(|| pi.text("ImageFileVersion")),
            ppm_file: pi.text("PPMFile"),
            content_file: pi.text("ContentFile"),
            content_package_file: ini.text("ContentPackage", "FileName"),
            special_hw: flag(ini.get("Flash_for_special_HW", "Active")),
            product_profile: ini.text("NMP.Cmn.ProductProfileFN", "ProductProfileFile"),
        })
    }
}

/// Whether `name` is a product-code file name: seven digits and `.ini` (any case).
#[must_use]
pub fn is_code_file_name(name: &str) -> bool {
    let leaf = name.rsplit(['\\', '/']).next().unwrap_or(name);
    leaf.len() == 11
        && leaf.get(..7).is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit()))
        && leaf.get(7..).is_some_and(|e| e.eq_ignore_ascii_case(".ini"))
}

// ---- the formats ---------------------------------------------------------------------------------------------------

fn read_ini(src: &Source) -> Result<Ini, Error> {
    Ok(Ini::parse(&read_all(src, INI_MAX, "INI size")?))
}

/// What a probe's head says about a manifest: `(type INI, code INI)`.
fn classify(p: &Probe<'_>) -> (bool, bool) {
    if p.len > INI_MAX || !looks_like_ini(p.head) {
        return (false, false);
    }
    let ini = Ini::parse(p.head);
    let is_type = ProductTypeIni::from_ini(&ini).is_some_and(|t| {
        // a code INI may pin its MCU in [Flashing] too; the type INI carries the PPM/content templates
        t.ppm_file.is_some() || t.content_file.is_some() || ini.get("ProductInfo", "PpmId").is_none()
    });
    let is_code = ProductCodeIni::from_ini(&ini)
        .is_some_and(|c| c.ppm_id.is_some() || c.content_package_id.is_some() || c.description.is_some());
    (is_type, is_code)
}

/// The `dp.product-type-ini` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProductTypeIniFormat;

impl Format for ProductTypeIniFormat {
    fn id(&self) -> FormatId {
        PRODUCT_TYPE_INI
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let (is_type, is_code) = classify(p);
        if is_type && !is_code {
            out.push(
                Candidate::new(PRODUCT_TYPE_INI, 80, ProbeFit::Exact)
                    .because("[Flashing] with flash-file templates", None),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let ini = read_ini(src)?;
        ProductTypeIni::from_ini(&ini).ok_or_else(|| bad(PRODUCT_TYPE_INI, 0, "[Flashing] section"))?;
        Ok(Box::new(Leaf::with_diags(ini.diagnostics)))
    }
}

/// The `dp.product-code-ini` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProductCodeIniFormat;

impl Format for ProductCodeIniFormat {
    fn id(&self) -> FormatId {
        PRODUCT_CODE_INI
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let (_, is_code) = classify(p);
        if is_code {
            let named = p.name.is_some_and(is_code_file_name);
            let conf = if named { 85 } else { 70 };
            out.push(
                Candidate::new(PRODUCT_CODE_INI, conf, ProbeFit::Exact)
                    .because("[ProductInfo] ProductType with variant ids", None),
            );
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let ini = read_ini(src)?;
        ProductCodeIni::from_ini(&ini).ok_or_else(|| bad(PRODUCT_CODE_INI, 0, "[ProductInfo] ProductType"))?;
        Ok(Box::new(Leaf::with_diags(ini.diagnostics)))
    }
}

#[cfg(test)]
mod tests {
    use super::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
    use crate::ini::Ini;

    #[test]
    fn typed_views() {
        let t = Ini::parse(
            b"[ProductInfo]\r\nProductType=XX-00\r\n[Flashing]\r\nImageFile=xx0000pra01.000\r\n\
              PPMFile=xx0000_01.00?\r\nContentFile=xx0000_01.00.ucp_?\r\nBeforeExtractDelay=4321\r\n\
              FactorySetEnabled=1\r\n",
        );
        let t = ProductTypeIni::from_ini(&t).unwrap();
        assert_eq!(t.product_type.as_deref(), Some("XX-00"));
        assert_eq!(t.ppm_file.as_deref(), Some("xx0000_01.00?"));
        assert_eq!(t.pack_template().as_deref(), Some("xx0000_01.00?"));
        assert_eq!(t.timings.before_extract_delay, Some(4321));
        assert!(t.timings.factory_set_enabled && !t.mcu_per_variant());
        let none = ProductTypeIni::from_ini(&Ini::parse(b"[Flashing]\nImageFile=NONE\nPPMFile=?\n")).unwrap();
        assert!(none.mcu_per_variant());
        assert!(ProductTypeIni::from_ini(&Ini::parse(b"[ProductInfo]\nProductType=XX-00\n")).is_none());
        let c = Ini::parse(b"[ProductInfo]\nProductType=XY-01\nPPMid=xy-0101.00c\nContentPackageID=x\n[flashing]\nimagefile=xy-0101.000\n");
        let c = ProductCodeIni::from_ini(&c).unwrap();
        assert_eq!(c.ppm_id.as_deref(), Some("xy-0101.00c"));
        assert_eq!(c.content_package_id.as_deref(), Some("x"));
        assert_eq!(c.image_file.as_deref(), Some("xy-0101.000"));
        assert_eq!(product_type_file_name("XX-00"), "xx_00.ini");
        assert!(is_code_file_name("dir/0510966.INI") && !is_code_file_name("xx_00.ini"));
    }
}
