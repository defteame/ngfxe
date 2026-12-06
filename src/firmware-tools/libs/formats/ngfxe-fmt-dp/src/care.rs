// SPDX-License-Identifier: MPL-2.0

//! The Care-era ("DP 2.0") manifests, re-measured on the BB5 corpus (`NGFXE_BB5_FIRMWARES`):
//!
//! | FormatId | what | recognised by |
//! |---|---|---|
//! | `dp.vpl` | the VariantPackingList: a variant's identity (type designator, product code, SW version, variant version) and its files, each with a type, a subtype, flags and a CRC-32 | root `VariantPackingList` |
//! | `dp.signature` | `*_signature.bin`: one signature per signed file (the VPL, the DCP, …), hex digits; metadata only, never verified (`Unverifiable`) | root `Signatures` |
//! | `dp.dcp-config` | the DCP's `ProductConfiguration/<TYPE>.xml`: the product's flash use cases, each with its `<Init>` (the platform, `BB5` or `DCT4`) and flash media | root `ProductConfiguration` |
//! | `dp.variant-config` | the DCP's `VariantConfiguration/<code>.xml`: a variant's identity and its files | root `VariantConfiguration` |
//!
//! A `.dcp` itself is a zip (`archive.zip` opens it, formats never depend on each other); its members open as the
//! formats above. The VPL's `<Crc>` is the standard CRC-32 of the named file (`VplCrc32`): the file lies in the same
//! package, so the check is the caller's (the package's), against the file's [`VplFile::crc`]. A VPL may say
//! `<EnableCRCVerification>false</EnableCRCVerification>` for a file; the CRC is still there and still holds
//! (measured), and the flag is kept as read.
//!
//! A BB5 data package: the installer (`.exe`) is an InstallShield set behind a launcher, as every DCT-4 package; inside
//! it the package's files sit in a `.dpc` (DPcompactor LZMA: the S60 packages, [`crate::dpc`]) or a 7z `archive.dpc`
//! (one solid LZMA block: the S40 Care packages), beside the Care manifests (per variant a VPL, its `*_signature.bin`
//! and a DCP). Earlier S60 packages carry the `.ini` manifests instead (`dp.product-code-ini`, `dp.product-type-ini`).
//! The flash files are Phoenix `B2` containers (`ngfxe-fmt-phoenix`'s `bb5`):
//!
//! | Files | What |
//! |---|---|
//! | `*.C00`, `*.C0`, `*.core.fpsx` | the core: the cellular and the application engine's certified partitions |
//! | `*.rofs2.V??`, `*.rofs3.fpsx` | the language and customer ROFS partitions |
//! | `*.V??` (S60 2nd edition) | a variant: a ROFx image no certificate covers |
//! | `*.uda.fpsx`, `*.image_*`, `*.U??` | a user area: a FAT image (block types `0x2E`, `0x30`) |
//! | `*.mcusw`, `*.ppm_*`, `*.image_*` (S40) | the S40 core, its language packs (little-endian PPM windows), its content (a little-endian CNT) |
//!
//! The package's identity, per installer: its name, its VPLs (type designator, product code, variant group,
//! software version), its DCPs' configurations (type designator, `<Init>` platform) and the images' own identity
//! blocks (the S60 ROFS's `sw.txt`, the cellular images' `V` block, `ngfxe_fw_mcu::ident`) each name one type
//! designator \[C: 527 of 527 installers\]. The versions are the VPLs' and `sw.txt`'s, else the S40 cellular images';
//! the BB5 census reports a disagreement (`vpl≠image`, `name∉package`). The S60 cellular engine runs its own software
//! version, never compared with the product's.

use alloc::borrow::Cow;
use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_all};
use ngfxe_fw_core::{Check, CheckKind, Error, FormatId, OpCtx, Source, Verdict};

use crate::Leaf;
use crate::xml::{self, Element};

/// `dp.vpl`.
pub const VPL: FormatId = FormatId::new("dp.vpl");
/// `dp.signature`.
pub const SIGNATURE: FormatId = FormatId::new("dp.signature");
/// `dp.dcp-config`.
pub const DCP_CONFIG: FormatId = FormatId::new("dp.dcp-config");
/// `dp.variant-config`.
pub const VARIANT_CONFIG: FormatId = FormatId::new("dp.variant-config");

/// The largest manifest read (the largest measured, a DCP's RF configuration, is about 150 KB).
const XML_MAX: u64 = 8 << 20;

fn xml_error(format: FormatId, e: &xml::XmlError) -> Error {
    bad(format, e.offset as u64, e.what)
}

fn flag(e: &Element, name: &str) -> Option<bool> {
    e.child_text(name).map(|t| t.eq_ignore_ascii_case("true"))
}

/// A variant's identity, as a VPL or a variant configuration states it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// `Description` (the variant's marketing description).
    pub description: Option<String>,
    /// `TypeDesignator` (`RM-nnn`).
    pub type_designator: Option<String>,
    /// `ProductCode` (seven digits).
    pub product_code: Option<String>,
    /// `VariantGroup` (`EMEA`, `APAC` …).
    pub variant_group: Option<String>,
    /// `SwVersion`.
    pub sw_version: Option<String>,
    /// `VariantVersion`.
    pub variant_version: Option<String>,
}

impl Identity {
    fn of(variant: &Element) -> Identity {
        let id = variant.child("VariantIdentification");
        let get = |n: &str| id.and_then(|i| i.child_text(n));
        Identity {
            description: get("Description"),
            type_designator: get("TypeDesignator"),
            product_code: get("ProductCode"),
            variant_group: get("VariantGroup"),
            sw_version: variant.child_text("SwVersion"),
            variant_version: variant.child_text("VariantVersion"),
        }
    }
}

/// One file a VPL lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VplFile {
    /// `Name`.
    pub name: String,
    /// `FileType` (`Binary`, `Dcp`, `Xml`, `Signature` …).
    pub file_type: Option<String>,
    /// `FileSubType` (`Mcu`, `Ppm`, `Content`, `SimLock` …): the file's role.
    pub subtype: Option<String>,
    /// `Signed`.
    pub signed: Option<bool>,
    /// `Optional`.
    pub optional: Option<bool>,
    /// `EnableCRCVerification`.
    pub crc_check: Option<bool>,
    /// `Crc`: the file's CRC-32.
    pub crc: Option<u32>,
}

/// A VariantPackingList.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vpl {
    /// `Tracking/OriginalFileName`.
    pub original_file_name: Option<String>,
    /// `Tracking/TimeStamp`.
    pub time_stamp: Option<String>,
    /// `Tracking/Origin` (the packaging tool).
    pub origin: Option<String>,
    /// The variant.
    pub identity: Identity,
    /// The files, in order.
    pub files: Vec<VplFile>,
    /// `Crc` values that are not eight hex digits.
    pub bad_crcs: usize,
}

impl Vpl {
    /// Parses a VPL document.
    ///
    /// # Errors
    /// `Error::Format` (`dp.vpl`) when it is not XML or its root is not `VariantPackingList`.
    pub fn parse(bytes: &[u8]) -> Result<Vpl, Error> {
        let root = xml::parse(bytes).map_err(|e| xml_error(VPL, &e))?;
        if !root.name.eq_ignore_ascii_case("VariantPackingList") {
            return Err(bad(VPL, 0, "the VariantPackingList root"));
        }
        let tracking = root.child("Tracking");
        let variant = root.child("Variant").ok_or_else(|| bad(VPL, 0, "Variant"))?;
        let mut bad_crcs = 0usize;
        let mut files = Vec::new();
        for f in variant
            .child("FileList")
            .map(|l| l.children_named("File").collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let crc = match f.child_text("Crc") {
                Some(t) => match crate::dct3::hex(Some(t.as_str())) {
                    Some(v) if t.len() <= 10 => Some(v),
                    _ => {
                        bad_crcs = bad_crcs.saturating_add(1);
                        None
                    }
                },
                None => None,
            };
            files.push(VplFile {
                name: f.child_text("Name").unwrap_or_default(),
                file_type: f.child_text("FileType"),
                subtype: f.child_text("FileSubType"),
                signed: flag(f, "Signed"),
                optional: flag(f, "Optional"),
                crc_check: flag(f, "EnableCRCVerification"),
                crc,
            });
        }
        Ok(Vpl {
            original_file_name: tracking.and_then(|t| t.child_text("OriginalFileName")),
            time_stamp: tracking.and_then(|t| t.child_text("TimeStamp")),
            origin: tracking.and_then(|t| t.child_text("Origin")),
            identity: Identity::of(variant),
            files,
            bad_crcs,
        })
    }
}

/// One signature of a signature file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignatureEntry {
    /// The signed file's name.
    pub file: String,
    /// The signature's length in bytes (hex digits ÷ 2), when it is hex.
    pub len: Option<usize>,
    /// Its encoding as found: `hex`, `base64`, `other`.
    pub encoding: &'static str,
}

/// A signature file (`*_signature.bin`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signatures {
    /// The `Version` attribute.
    pub version: Option<String>,
    /// The signatures.
    pub entries: Vec<SignatureEntry>,
}

impl Signatures {
    /// Parses a signature file.
    ///
    /// # Errors
    /// `Error::Format` (`dp.signature`) when it is not XML or its root is not `Signatures`.
    pub fn parse(bytes: &[u8]) -> Result<Signatures, Error> {
        let root = xml::parse(bytes).map_err(|e| xml_error(SIGNATURE, &e))?;
        if !root.name.eq_ignore_ascii_case("Signatures") {
            return Err(bad(SIGNATURE, 0, "the Signatures root"));
        }
        let entries = root
            .children_named("Signature")
            .map(|s| {
                let sig = s.child_text("DigitalSignature").unwrap_or_default();
                let hex = !sig.is_empty() && sig.len() % 2 == 0 && sig.bytes().all(|b| b.is_ascii_hexdigit());
                let b64 = !hex
                    && !sig.is_empty()
                    && sig
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
                SignatureEntry {
                    file: s.child_text("File").unwrap_or_default(),
                    len: hex.then_some(sig.len() / 2),
                    encoding: if hex {
                        "hex"
                    } else if b64 {
                        "base64"
                    } else {
                        "other"
                    },
                }
            })
            .collect();
        Ok(Signatures {
            version: root.attr("Version").map(ToOwned::to_owned),
            entries,
        })
    }
}

/// One flash use case of a product configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UseCase {
    /// `UseCase` (`Refurbish`, `BackupRestore` …).
    pub name: Option<String>,
    /// `FlashParameters/Init`: the platform the flasher initialises (`BB5`, `DCT4`).
    pub init: Option<String>,
    /// `FlashMediaConfiguration/FlashMedia`, in order (`Usb`, `Fbus`).
    pub media: Vec<String>,
    /// `AllowSwDowngrade`.
    pub allow_downgrade: Option<bool>,
}

/// A DCP's product configuration (`ProductConfiguration/<TYPE>.xml`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductConfig {
    /// `ProductIdentification/TypeDesignator`.
    pub type_designator: Option<String>,
    /// The use cases.
    pub use_cases: Vec<UseCase>,
}

impl ProductConfig {
    /// Parses a product configuration.
    ///
    /// # Errors
    /// `Error::Format` (`dp.dcp-config`) when it is not XML or its root is not `ProductConfiguration`.
    pub fn parse(bytes: &[u8]) -> Result<ProductConfig, Error> {
        let root = xml::parse(bytes).map_err(|e| xml_error(DCP_CONFIG, &e))?;
        if !root.name.eq_ignore_ascii_case("ProductConfiguration") {
            return Err(bad(DCP_CONFIG, 0, "the ProductConfiguration root"));
        }
        let use_cases = root
            .children_named("SwUpdate")
            .map(|u| UseCase {
                name: u.child_text("UseCase"),
                init: u
                    .path(&["FlashParameters", "Init"])
                    .map(Element::text)
                    .filter(|t| !t.is_empty()),
                media: u
                    .children_named("FlashMediaConfiguration")
                    .filter_map(|m| m.child_text("FlashMedia"))
                    .collect(),
                allow_downgrade: flag(u, "AllowSwDowngrade"),
            })
            .collect();
        Ok(ProductConfig {
            type_designator: root
                .path(&["ProductIdentification", "TypeDesignator"])
                .map(Element::text),
            use_cases,
        })
    }

    /// The platforms the use cases declare, deduplicated in order.
    #[must_use]
    pub fn platforms(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for u in &self.use_cases {
            if let Some(i) = &u.init
                && !out.iter().any(|x| x.eq_ignore_ascii_case(i))
            {
                out.push(i.clone());
            }
        }
        out
    }
}

/// A DCP's variant configuration (`VariantConfiguration/<code>.xml`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VariantConfig {
    /// The variant.
    pub identity: Identity,
    /// Its files' names, in order.
    pub files: Vec<String>,
}

impl VariantConfig {
    /// Parses a variant configuration.
    ///
    /// # Errors
    /// `Error::Format` (`dp.variant-config`) when it is not XML or its root is not `VariantConfiguration`.
    pub fn parse(bytes: &[u8]) -> Result<VariantConfig, Error> {
        let root = xml::parse(bytes).map_err(|e| xml_error(VARIANT_CONFIG, &e))?;
        if !root.name.eq_ignore_ascii_case("VariantConfiguration") {
            return Err(bad(VARIANT_CONFIG, 0, "the VariantConfiguration root"));
        }
        let variant = root.child("Variant").unwrap_or(&root);
        Ok(VariantConfig {
            identity: Identity::of(variant),
            files: variant
                .child("FileList")
                .map(|l| l.children_named("File").filter_map(|f| f.child_text("Name")).collect())
                .unwrap_or_default(),
        })
    }
}

// ---- the formats ---------------------------------------------------------------------------------------------------

/// Probes an XML manifest by its root element's name.
fn probe_root(p: &Probe<'_>, root: &str, id: FormatId, out: &mut Vec<Candidate>) {
    if xml::root_name(p.head).is_some_and(|n| n.eq_ignore_ascii_case(root)) {
        let fit = if p.len > XML_MAX {
            ProbeFit::Plausible
        } else {
            ProbeFit::Exact
        };
        out.push(Candidate::new(id, 85, fit).because(format!("an XML document whose root is {root}"), None));
    }
}

fn read_xml(src: &Source) -> Result<Cow<'_, [u8]>, Error> {
    read_all(src, XML_MAX, "manifest size")
}

/// The `dp.vpl` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct VplFormat;

impl Format for VplFormat {
    fn id(&self) -> FormatId {
        VPL
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        probe_root(p, "VariantPackingList", VPL, out);
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let v = Vpl::parse(&read_xml(src)?)?;
        let mut leaf = Leaf::default();
        if v.bad_crcs > 0 {
            leaf.diags
                .push(codes::DP0601.diag(format!("{} Crc values are not eight hex digits", v.bad_crcs)));
        }
        Ok(Box::new(leaf))
    }
}

/// The `dp.signature` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct SignatureFormat;

impl Format for SignatureFormat {
    fn id(&self) -> FormatId {
        SIGNATURE
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        probe_root(p, "Signatures", SIGNATURE, out);
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let s = Signatures::parse(&read_xml(src)?)?;
        let mut leaf = Leaf::default();
        // a signature is metadata: never verified, reported as such
        leaf.checks.extend(
            s.entries
                .iter()
                .map(|_| Check::new(CheckKind::RsaSignature, Verdict::Unverifiable)),
        );
        Ok(Box::new(leaf))
    }
}

/// The `dp.dcp-config` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct DcpConfigFormat;

impl Format for DcpConfigFormat {
    fn id(&self) -> FormatId {
        DCP_CONFIG
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        probe_root(p, "ProductConfiguration", DCP_CONFIG, out);
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        ProductConfig::parse(&read_xml(src)?)?;
        Ok(Box::new(Leaf::default()))
    }
}

/// The `dp.variant-config` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct VariantConfigFormat;

impl Format for VariantConfigFormat {
    fn id(&self) -> FormatId {
        VARIANT_CONFIG
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        probe_root(p, "VariantConfiguration", VARIANT_CONFIG, out);
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        VariantConfig::parse(&read_xml(src)?)?;
        Ok(Box::new(Leaf::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::{ProductConfig, Signatures, VariantConfig, Vpl};

    const VPL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<VariantPackingList><Tracking>\
<OriginalFileName>X.vpl</OriginalFileName><TimeStamp>2009-01-14T11:12:23+00:00</TimeStamp><Origin/></Tracking>\
<Variant><VariantIdentification><Description>d</Description><TypeDesignator>RX-1</TypeDesignator>\
<ProductCode>0000001</ProductCode><VariantGroup>G</VariantGroup></VariantIdentification><SwVersion>1.0.001</SwVersion>\
<VariantVersion>001</VariantVersion><FileList><File><Name>a.C00</Name><FileType>Binary</FileType>\
<FileSubType>Mcu</FileSubType><Signed>false</Signed><Optional>false</Optional><Crc>a7a92a72</Crc></File>\
<File><Name>x_signature.bin</Name><FileType>Signature</FileType><Optional>false</Optional></File>\
<File><Name>b</Name><Crc>zz</Crc></File></FileList></Variant></VariantPackingList>";

    #[test]
    fn a_vpl_reads_its_identity_and_files() {
        let v = Vpl::parse(VPL.as_bytes()).unwrap();
        assert_eq!(v.identity.type_designator.as_deref(), Some("RX-1"));
        assert_eq!(v.identity.product_code.as_deref(), Some("0000001"));
        assert_eq!(v.identity.sw_version.as_deref(), Some("1.0.001"));
        assert_eq!(v.files.len(), 3);
        assert_eq!((v.files[0].name.as_str(), v.files[0].crc), ("a.C00", Some(0xA7A9_2A72)));
        assert_eq!(v.files[0].subtype.as_deref(), Some("Mcu"));
        assert_eq!(v.files[1].crc, None);
        assert_eq!(v.bad_crcs, 1);
        assert!(Vpl::parse(b"<Other/>").is_err());
    }

    #[test]
    fn signatures_configurations_and_variants_parse() {
        let s = Signatures::parse(
            b"<Signatures Version=\"2\"><Signature><File>a.vpl</File><DigitalSignature>0A0b</DigitalSignature>\
</Signature><Signature><File>b</File><DigitalSignature>QUJD</DigitalSignature></Signature></Signatures>",
        )
        .unwrap();
        assert_eq!(s.version.as_deref(), Some("2"));
        assert_eq!((s.entries[0].len, s.entries[0].encoding), (Some(2), "hex"));
        assert_eq!(s.entries[1].encoding, "base64");
        let pc = ProductConfig::parse(
            b"<ProductConfiguration><ProductIdentification><TypeDesignator>RX-1</TypeDesignator></ProductIdentification>\
<SwUpdate><UseCase>Refurbish</UseCase><FlashParameters><Init>BB5</Init></FlashParameters>\
<FlashMediaConfiguration><FlashMedia>Usb</FlashMedia></FlashMediaConfiguration></SwUpdate>\
<SwUpdate><UseCase>BackupRestore</UseCase><FlashParameters><Init>BB5</Init></FlashParameters></SwUpdate>\
</ProductConfiguration>",
        )
        .unwrap();
        assert_eq!(pc.platforms(), ["BB5"]);
        assert_eq!(pc.use_cases[0].media, ["Usb"]);
        let vc = VariantConfig::parse(
            b"<VariantConfiguration><Variant><VariantIdentification><TypeDesignator>RX-1</TypeDesignator>\
<ProductCode>0000001</ProductCode></VariantIdentification><SwVersion>1</SwVersion><FileList><File><Name>a</Name>\
</File></FileList></Variant></VariantConfiguration>",
        )
        .unwrap();
        assert_eq!(vc.files, ["a"]);
        assert_eq!(vc.identity.product_code.as_deref(), Some("0000001"));
    }
}
