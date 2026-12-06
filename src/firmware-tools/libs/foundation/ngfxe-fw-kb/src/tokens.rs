// SPDX-License-Identifier: MPL-2.0

//! Phoenix container types, the token-length width table and the platform tokens C2, C3, E7 and E8 (`prior:work`: the
//! container types, the header grammar and the LEN rule, C2 and C3), measured on 8,350 distinct A2 flash files and
//! every loader type; counts are distinct containers. Parsers read these tables.
//!
//! Rows are filed by token, not by the corpus that measured them: the BB5 corpus's 5,793 distinct `B2` files add two
//! LEN widths to [`WIDE_TOKENS`], rows to [`C2`] and [`C3`] ([`PlatformToken::corpus`]), and the application engine's
//! tokens [`E7`] and [`E8`]. A row's `src` says how it is known: `prior:work, ...` the prior work's measurement, `[C]`
//! measured on the BB5 corpus by ngfxe's readers, `[D]` stated by a cited prior source.

use ngfxe_fw_core::ImagePlatform;

/// What follows a container's token area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Payload {
    /// A record stream to EOF (`A2`, `B2`).
    Records,
    /// One opaque blob to EOF (the loaders).
    DataBin,
    /// Nothing (`A3`).
    None,
}

/// A container type: the first byte of a Phoenix container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerType {
    /// The type byte.
    pub code: u8,
    /// What it holds.
    pub what: &'static str,
    /// Its payload.
    pub payload: Payload,
    /// Where it was measured.
    pub src: &'static str,
}

/// How a token's LEN field is encoded where it is not a `u8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LenField {
    /// `u16be`.
    U16,
    /// A zero byte, then `u32be`.
    ZeroU32,
}

impl LenField {
    /// Its name in the kb's digest.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            LenField::U16 => "u16",
            LenField::ZeroU32 => "zero-u32",
        }
    }
}

/// A token whose LEN field is wider than a `u8` in the listed container types (every type when the list is empty).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideToken {
    /// The token id.
    pub id: u8,
    /// The container types, or none for all.
    pub containers: &'static [u8],
    /// Its LEN field there.
    pub len: LenField,
    /// Where it was measured.
    pub src: &'static str,
}

/// The corpus a platform-token value was measured on, named by the container type of its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Corpus {
    /// The prior work's measurement: 8,350 distinct `A2` flash files of the DCT-4 library.
    A2,
    /// The BB5 corpus: 5,793 distinct `B2` files.
    B2,
}

impl Corpus {
    /// Its name in the kb's digest.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Corpus::A2 => "a2",
            Corpus::B2 => "b2",
        }
    }
}

/// A measured value of a platform token: `C2` (platform), `C3` (algorithm), `E7` (the application engine's phone
/// type) or `E8` (its algorithm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformToken {
    /// The ASCIIZ value without its NUL.
    pub value: &'static str,
    /// The image platform it fixes, when it fixes one.
    pub platform: Option<ImagePlatform>,
    /// The corpus it was measured on.
    pub corpus: Corpus,
    /// Distinct containers carrying it in the measurement.
    pub count: u32,
    /// The products of the measurement where it names them (the BB5 corpus's rows); empty for the prior work's.
    pub products: &'static str,
    /// Where it was measured.
    pub src: &'static str,
}

const DCT4: Option<ImagePlatform> = Some(ImagePlatform::Dct4);
const DCT4_TIKU: Option<ImagePlatform> = Some(ImagePlatform::Dct4Tiku);
const DCT4_WD2: Option<ImagePlatform> = Some(ImagePlatform::Dct4Wd2);
const BB5: Option<ImagePlatform> = Some(ImagePlatform::Bb5);

/// The first byte of a Phoenix container; every multi-byte field of a container is big-endian.
#[rustfmt::skip]
pub const CONTAINERS: &[ContainerType] = &[
    ContainerType { code: 0xA0, what: "secondary bootstrap (2nd boot, *_2nd.fia, version.fia)", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xA1, what: "flash algorithm / CBUS loader (.fia), also algerase.fia", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xA2, what: "Nokia flash file: MCU, PPM, UCP/CNT, image, mass-memory disk, Bluetooth, erase-only", payload: Payload::Records, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xA3, what: "flash-ID alias list (dev_list.fia)", payload: Payload::None, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xA6, what: "DCT4 ADL algorithm file (OMAP1510 / TIKU-EDGE, .adl)", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xB0, what: "BB5-generation secondary bootstrap (.fg)", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xB1, what: "BB5-generation flash algorithm (.fg)", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xB2, what: "BB5 flash file (.fpsx)", payload: Payload::Records, src: "prior:work, the containers by type byte" },
    ContainerType { code: 0xB3, what: "signed ADL (.adl)", payload: Payload::DataBin, src: "prior:work, the containers by type byte" },
];

/// The token LEN width: `u16be` (for `B2`'s `FA`, a zero byte and a `u32be`) for these `(id, container types)`, `u8`
/// for everything else; an empty `containers` means every container type, and no pair is stated twice. With them every
/// measured container of the DCT-4 library walks exactly N tokens onto `5 + L` (A2: 8,682/8,682); `E5` in `A6` is `u8`
/// (as `u16`, 11 of 18 `A6` files break). With the two `B2` rows every one of the BB5 corpus's 5,793 distinct `B2`
/// files walks onto `5 + L`; without them 2,619 do not.
#[rustfmt::skip]
pub const WIDE_TOKENS: &[WideToken] = &[
    WideToken { id: 0xF3, containers: &[], len: LenField::U16, src: "prior:work, the header grammar" },
    WideToken { id: 0xE1, containers: &[0xA2], len: LenField::U16, src: "prior:work, the header grammar (835/835 observations are E1 00 23)" },
    WideToken { id: 0xE4, containers: &[0xB0, 0xB1, 0xB3], len: LenField::U16, src: "prior:work, the header grammar" },
    WideToken { id: 0xE5, containers: &[0xB0, 0xB1, 0xB3], len: LenField::U16, src: "prior:work, the header grammar" },
    WideToken { id: 0xEA, containers: &[0xB0, 0xB1, 0xB3], len: LenField::U16, src: "prior:work, the header grammar" },
    WideToken { id: 0xEE, containers: &[0xB2], len: LenField::U16, src: "[C] survey:bb5-packages: 2,619 files of three products, 66- and 82-byte values; read as u8, the walk leaves the token area" },
    WideToken { id: 0xFA, containers: &[0xB2], len: LenField::ZeroU32, src: "[C] survey:bb5-packages: the S60 5th-edition cores' embedded B1 flash algorithm (14 files, 2.4-2.9 MB); [D] NokiaCooker TLV_FA (prior:work)" },
];

/// C2: the platform ASCIIZ of a flash file (`A2` rows, then `B2` rows).
#[rustfmt::skip]
pub const C2: &[PlatformToken] = &[
    PlatformToken { value: "DCT4", platform: DCT4, corpus: Corpus::A2, count: 6151, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "WD2 BT2", platform: DCT4_WD2, corpus: Corpus::A2, count: 747, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU BT2", platform: DCT4_TIKU, corpus: Corpus::A2, count: 1129, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "BB5", platform: BB5, corpus: Corpus::A2, count: 3, products: "", src: "prior:work, the A2 token dictionary; its BB5 files" },
    PlatformToken { value: "BB5", platform: BB5, corpus: Corpus::B2, count: 5793, products: "5800 RM-356, N70 RM-84, 6303 classic RM-443, 6303i classic RM-638", src: "[C] survey:bb5-packages" },
];

/// C3: the algorithm ASCIIZ, the `.fia` flash-algorithm family the prommer loads. The image platform is given only
/// where the name fixes it: MX/ORCA (the Symbian communicators' modem side) and STARSHIP are left open. WD2 `.C1` files
/// carry C3 twice (7 files). In `B2` files the NAND products say `XSR` (the flash translation layer's version, no
/// platform) where the NOR ones say `BB5 ALGORITHM`.
#[rustfmt::skip]
pub const C3: &[PlatformToken] = &[
    PlatformToken { value: "DCT4 ALGORITHM", platform: DCT4, corpus: Corpus::A2, count: 6134, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "WD2 ALGORITHM", platform: DCT4_WD2, corpus: Corpus::A2, count: 745, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU MON CSM", platform: DCT4_TIKU, corpus: Corpus::A2, count: 476, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU ALGORITHM", platform: DCT4_TIKU, corpus: Corpus::A2, count: 293, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU EIJA SSR", platform: DCT4_TIKU, corpus: Corpus::A2, count: 202, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU MU MON CSM", platform: DCT4_TIKU, corpus: Corpus::A2, count: 155, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "MX/ORCA ALGORITHM", platform: None, corpus: Corpus::A2, count: 11, products: "", src: "prior:work, the A2 token dictionary; the Communicators' files" },
    PlatformToken { value: "DCT4 & BT ALGORITHM", platform: DCT4, corpus: Corpus::A2, count: 4, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "TIKU & BT ALGORITHM", platform: DCT4_TIKU, corpus: Corpus::A2, count: 3, products: "", src: "prior:work, the A2 token dictionary; the D4 ids per platform" },
    PlatformToken { value: "DCT4 HITCHHIKER ALGORITHM", platform: DCT4, corpus: Corpus::A2, count: 2, products: "", src: "prior:work, the A2 token dictionary; the token order" },
    PlatformToken { value: "WD2 & BT ALGORITHM", platform: DCT4_WD2, corpus: Corpus::A2, count: 1, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "STARSHIP & BT ALGORITHM", platform: None, corpus: Corpus::A2, count: 1, products: "", src: "prior:work, the A2 token dictionary" },
    PlatformToken { value: "BB5 ALGORITHM", platform: BB5, corpus: Corpus::A2, count: 3, products: "", src: "prior:work, the A2 token dictionary; its BB5 files" },
    PlatformToken { value: "BB5 ALGORITHM", platform: BB5, corpus: Corpus::B2, count: 2287, products: "N70 RM-84, 6303 classic RM-443", src: "[C] survey:bb5-packages" },
    PlatformToken { value: "XSR 1.5", platform: None, corpus: Corpus::B2, count: 1460, products: "5800 RM-356", src: "[C] survey:bb5-packages" },
    PlatformToken { value: "XSR 1.6", platform: None, corpus: Corpus::B2, count: 2046, products: "6303i classic RM-638", src: "[C] survey:bb5-packages" },
];

/// E7: the application engine's phone type, an ASCIIZ of a `B2` file carrying the engine's software. No reader takes
/// an image platform from it (`C2` fixes the file's), so its rows state none; `E8`'s likewise.
#[rustfmt::skip]
pub const E7: &[PlatformToken] = &[
    PlatformToken { value: "BB5", platform: None, corpus: Corpus::B2, count: 563, products: "N70 RM-84 (its application engine's files)", src: "[C] survey:bb5-packages" },
];

/// E8: the application engine's algorithm, an ASCIIZ of the same files naming the engine's processor and flash layer.
#[rustfmt::skip]
pub const E8: &[PlatformToken] = &[
    PlatformToken { value: "OMAP1610 FORMAT ALG", platform: None, corpus: Corpus::B2, count: 1, products: "N70 RM-84", src: "[C] survey:bb5-packages" },
    PlatformToken { value: "OMAP1610 GBBM-1.8.1 ALG", platform: None, corpus: Corpus::B2, count: 562, products: "N70 RM-84", src: "[C] survey:bb5-packages" },
];

/// The container type of a type byte.
#[must_use]
pub fn container(code: u8) -> Option<&'static ContainerType> {
    CONTAINERS.iter().find(|c| c.code == code)
}

/// The LEN field of token `id` in a container of type `container` where it is wider than a `u8`; `None` for a `u8`.
#[must_use]
pub fn len_field(container: u8, id: u8) -> Option<LenField> {
    WIDE_TOKENS
        .iter()
        .find(|w| w.id == id && (w.containers.is_empty() || w.containers.contains(&container)))
        .map(|w| w.len)
}

fn find(list: &'static [PlatformToken], value: &[u8]) -> Option<&'static PlatformToken> {
    let v = value.strip_suffix(&[0]).unwrap_or(value);
    list.iter().find(|t| t.value.as_bytes() == v)
}

/// The measured C2 value `value` (its NUL may be included): its first row, where two corpora measured it.
#[must_use]
pub fn c2(value: &[u8]) -> Option<&'static PlatformToken> {
    find(C2, value)
}

/// The measured C3 value `value` (its NUL may be included): its first row, where two corpora measured it.
#[must_use]
pub fn c3(value: &[u8]) -> Option<&'static PlatformToken> {
    find(C3, value)
}
