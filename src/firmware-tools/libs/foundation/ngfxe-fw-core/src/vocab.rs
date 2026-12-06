// SPDX-License-Identifier: MPL-2.0

//! The shared vocabulary format crates use: image platforms, the generations and the families they belong to, byte
//! order, cipher ids, codec and transform ids, and counted nouns for the tools' messages.

use core::fmt;

/// Byte order of a field or a segment (per segment, never per file): `ngfxe-bytes`' run-time order, whose reads it
/// carries (`Endian::u32(data, at)`).
pub use ngfxe_bytes::endian::Order as Endian;

/// An image platform: the tools' classification of an image container, by canonical slug (`dct4`, `dct4-tiku`, `bb5`,
/// …). A flash file's `C2` token fixes four (`DCT4` → `dct4`, `WD2 BT2` → `dct4-wd2`, `TIKU BT2` → `dct4-tiku`, `BB5`
/// → `bb5`: `ngfxe-fw-kb`'s `tokens`). Nokia's label "DCT-4.5" is not an id: TIKU's and WD2's platforms are of the
/// `dct4` generation. UI series, ASIC family, package kind and input class are separate fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImagePlatform {
    /// `dct4`: DCT-4 on UPP (Series 30/40).
    Dct4,
    /// `dct4-tiku`: TIKU and TIKUEDGE (Nokia's label "DCT-4.5").
    Dct4Tiku,
    /// `dct4-wd2`: DCT-4 Symbian on UPP_WD2.
    Dct4Wd2,
    /// `dct4-ape`: a DCT-4 cellular engine with an OMAP application engine.
    Dct4Ape,
    /// `bb5`.
    Bb5,
    /// `ulc2-xgold`: Infineon ULC2 / X-GOLD 110.
    Ulc2Xgold,
    /// `xgold-arm`: ARM X-GOLD, the class the low end's flat images are of (or \[U\]): the census read 470 such files
    /// of seven product types, each with a version block and in no Phoenix container that names a platform, so no file
    /// is classed under this id.
    XgoldArm,
    /// `diego-nfp`: a CDMA NFP package; its inner platform comes from the `.nep` tokens.
    DiegoNfp,
    /// `dct3`.
    Dct3,
    /// `dct1`.
    Dct1,
    /// `dct-l`.
    DctL,
}

/// Lists every [`ImagePlatform`] variant into `$m!` ([`ImagePlatform::from_id`] searches it); its completeness is
/// proven below.
macro_rules! image_platform_variants {
    ($m:ident) => {
        $m! { Dct4, Dct4Tiku, Dct4Wd2, Dct4Ape, Bb5, Ulc2Xgold, XgoldArm, DiegoNfp, Dct3, Dct1, DctL }
    };
}

macro_rules! check_image_platform_list {
    ($($v:ident),*) => {
        #[allow(dead_code)]
        fn _image_platform_list_is_complete(g: ImagePlatform) {
            match g { $(ImagePlatform::$v => {}),* }
        }
    };
}
image_platform_variants!(check_image_platform_list);

impl ImagePlatform {
    /// The canonical id (`dct4`, `dct4-tiku`, …).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            ImagePlatform::Dct4 => "dct4",
            ImagePlatform::Dct4Tiku => "dct4-tiku",
            ImagePlatform::Dct4Wd2 => "dct4-wd2",
            ImagePlatform::Dct4Ape => "dct4-ape",
            ImagePlatform::Bb5 => "bb5",
            ImagePlatform::Ulc2Xgold => "ulc2-xgold",
            ImagePlatform::XgoldArm => "xgold-arm",
            ImagePlatform::DiegoNfp => "diego-nfp",
            ImagePlatform::Dct3 => "dct3",
            ImagePlatform::Dct1 => "dct1",
            ImagePlatform::DctL => "dct-l",
        }
    }

    /// The image platform with canonical id `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<ImagePlatform> {
        macro_rules! find {
            ($($v:ident),*) => {
                [$(ImagePlatform::$v),*].into_iter().find(|g| g.id() == id)
            };
        }
        image_platform_variants!(find)
    }

    /// The family of every board that runs this platform's images, where the platform fixes one. A family is a
    /// product's fact (its main modem ASIC's line, as the kb and the catalog state it); this is what a platform
    /// implies. `dct4` and `dct4-ape` are `upp` (the APE+CMT phones' modem is a UPP8M or a StUF), `dct4-tiku` is
    /// `tiku`, `dct4-wd2` `wd2`, `dct3` `mad`.
    ///
    /// `None` where it fixes none, which is not "no family": `bb5` is shared by the RAP phones and the Broadcom
    /// single-chip phones (the catalog files 199 and 5 product types under `bb5/`), so a BB5 product states its family;
    /// a CDMA NFP package (`diego-nfp`) is a container whose images carry their own platform, and the library's NFP
    /// archives name models of both lines (the 6385, `NHP-2AX`, a UPP8M; the 3152, `RM-61`, a TIKUEDGE); the X-GOLD and
    /// earlier platforms are outside the families. A product whose silicon nothing names may leave the family open even
    /// so (the catalog's `unknown`).
    #[must_use]
    pub const fn family(self) -> Option<FamilySlug> {
        match self {
            ImagePlatform::Dct4 | ImagePlatform::Dct4Ape => Some(FamilySlug::Upp),
            ImagePlatform::Dct4Tiku => Some(FamilySlug::Tiku),
            ImagePlatform::Dct4Wd2 => Some(FamilySlug::Wd2),
            ImagePlatform::Dct3 => Some(FamilySlug::Mad),
            ImagePlatform::Bb5
            | ImagePlatform::DiegoNfp
            | ImagePlatform::Ulc2Xgold
            | ImagePlatform::XgoldArm
            | ImagePlatform::Dct1
            | ImagePlatform::DctL => None,
        }
    }

    /// The generation the platform's images are of (the catalog folder of their products); at most one. `dct4`,
    /// `dct4-tiku`, `dct4-wd2` and `dct4-ape` are `dct4` ("DCT-4.5" is a label, no generation), `bb5` is `bb5`, `dct3`
    /// `dct3`. `None` outside the three generations: a CDMA NFP package (`diego-nfp`), the X-GOLD platforms, DCT-1 and
    /// DCT-L.
    #[must_use]
    pub const fn generation(self) -> Option<Generation> {
        match self {
            ImagePlatform::Dct4 | ImagePlatform::Dct4Tiku | ImagePlatform::Dct4Wd2 | ImagePlatform::Dct4Ape => {
                Some(Generation::Dct4)
            }
            ImagePlatform::Bb5 => Some(Generation::Bb5),
            ImagePlatform::Dct3 => Some(Generation::Dct3),
            ImagePlatform::DiegoNfp
            | ImagePlatform::Ulc2Xgold
            | ImagePlatform::XgoldArm
            | ImagePlatform::Dct1
            | ImagePlatform::DctL => None,
        }
    }
}

impl fmt::Display for ImagePlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// A generation: the image-platform generation the product catalog files a product type under, `dct3`, `dct4` or
/// `bb5`. A defined word (`docs/architecture/overview.md#words`): it keys the catalog's folders (`data/<generation>/`)
/// and the kb census's shards, never a hardware model, a behaviour key, a feature or a family. It is not Nokia's label
/// ("DCT-4.5": TIKU and WD2 are `dct4`), and not an image platform, which belongs to at most one generation
/// ([`ImagePlatform::generation`]); a family belongs to one ([`FamilySlug::generation`]). A closed set:
/// [`Generation::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Generation {
    /// `dct3`: the MAD line's phones.
    Dct3,
    /// `dct4`: the UPP, UPP_WD2 and TIKU phones, the APE+CMT phones among them.
    Dct4,
    /// `bb5`: the RAP phones and the Broadcom single-chip phones.
    Bb5,
}

/// Lists every [`Generation`] variant into `$m!`, in the catalog's order; [`Generation::ALL`] is made from it, and its
/// completeness is proven below.
macro_rules! generation_list {
    ($m:ident) => {
        $m! { Dct3, Dct4, Bb5 }
    };
}

macro_rules! check_generations {
    ($($v:ident),*) => {
        #[allow(dead_code)]
        fn _generations_are_complete(g: Generation) {
            match g { $(Generation::$v => {}),* }
        }
    };
}
generation_list!(check_generations);

macro_rules! all_generations {
    ($($v:ident),*) => { [$(Generation::$v),*] };
}

impl Generation {
    /// Every generation, in the catalog's order (its index's: `dct3`, `dct4`, `bb5`).
    pub const ALL: [Generation; 3] = generation_list!(all_generations);

    /// The slug (`dct3`, `dct4`, `bb5`): the product catalog's folder, `data/<slug>/`.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Generation::Dct3 => "dct3",
            Generation::Dct4 => "dct4",
            Generation::Bb5 => "bb5",
        }
    }

    /// The generation of slug `slug`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Generation> {
        Generation::ALL.into_iter().find(|g| g.slug() == slug)
    }
}

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// A family's slug (a family in `docs/architecture/overview.md#words`): the main (modem) ASIC line a board's modem node
/// is built around, which names the products crates (`ngfxe-products-<slug>`), the families' build features and their
/// documents, spelled once for both tracks. A family is a product's fact; an [`ImagePlatform`] implies one only where
/// every board that runs its images is of one line ([`ImagePlatform::family`]), and a family's images come in the
/// platforms [`FamilySlug::image_platforms`] lists, which another family may share (`bb5`).
///
/// Nokia's generation labels ("DCT4", "DCT4.5") are a product's data, never a family: "DCT4.5" names late UPP8M
/// phones and TIKU phones alike. A further node (an OMAP1 application engine, an auxiliary DSP) is named by its own SoC
/// line or part, and a node role (APE, CMT) is never a family either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FamilySlug {
    /// `upp`: the UPP line (UPP8M, UPP4M, UPP2M, UPP Costo, StUF), the APE+CMT phones' modem included.
    Upp,
    /// `wd2`: UPP_WD2, "a PDA version of the DCT4 UPP ASIC": the single-processor Symbian phones.
    Wd2,
    /// `tiku`: TIKU and TIKUEDGE.
    Tiku,
    /// `rap`: RAP (RAPGSM, RAP3G …), BB5's engine.
    Rap,
    /// `juno`: Broadcom's BCM21351 ("Juno"), the engine of BB5's five single-chip phones. A slug only, so a product can
    /// state its family: no SoC kind, node crate, products crate or feature uses it. Never the vendor's name (`bcm`).
    Juno,
    /// `mad`: the MAD line, DCT-3's engine (MAD2, MAD2PR1 and MAD2WD1 are die classes inside it); no products crate
    /// uses the slug.
    Mad,
}

/// Lists every [`FamilySlug`] variant into `$m!` ([`FamilySlug::ALL`] is made from it); its completeness is proven
/// below.
macro_rules! family_variants {
    ($m:ident) => {
        $m! { Upp, Wd2, Tiku, Rap, Juno, Mad }
    };
}

macro_rules! check_family_list {
    ($($v:ident),*) => {
        #[allow(dead_code)]
        fn _family_list_is_complete(f: FamilySlug) {
            match f { $(FamilySlug::$v => {}),* }
        }
    };
}
family_variants!(check_family_list);

macro_rules! all_families {
    ($($v:ident),*) => { [$(FamilySlug::$v),*] };
}

impl FamilySlug {
    /// Every family, in declaration order: the list the catalog's families are held to both ways (`ngfxe-fw-kb`'s
    /// `tests/catalog.rs`). Made from the variant list proven complete above.
    pub const ALL: [FamilySlug; 6] = family_variants!(all_families);

    /// The slug (`upp`, `wd2`, `tiku`, `rap`, `juno`, `mad`): the products crate's suffix and the family's build
    /// feature, where the family has them (`juno` is a slug only).
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            FamilySlug::Upp => "upp",
            FamilySlug::Wd2 => "wd2",
            FamilySlug::Tiku => "tiku",
            FamilySlug::Rap => "rap",
            FamilySlug::Juno => "juno",
            FamilySlug::Mad => "mad",
        }
    }

    /// The family of slug `slug`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<FamilySlug> {
        macro_rules! find {
            ($($v:ident),*) => {
                [$(FamilySlug::$v),*].into_iter().find(|f| f.slug() == slug)
            };
        }
        family_variants!(find)
    }

    /// The image platforms the family's images come in. Not the inverse of [`ImagePlatform::family`]: `rap`'s images
    /// are `bb5`'s, which `juno` shares.
    #[must_use]
    pub const fn image_platforms(self) -> &'static [ImagePlatform] {
        match self {
            FamilySlug::Upp => &[ImagePlatform::Dct4, ImagePlatform::Dct4Ape],
            FamilySlug::Wd2 => &[ImagePlatform::Dct4Wd2],
            FamilySlug::Tiku => &[ImagePlatform::Dct4Tiku],
            FamilySlug::Rap | FamilySlug::Juno => &[ImagePlatform::Bb5],
            FamilySlug::Mad => &[ImagePlatform::Dct3],
        }
    }

    /// The generation the family's product types are filed under: a family belongs to one.
    #[must_use]
    pub const fn generation(self) -> Generation {
        match self {
            FamilySlug::Upp | FamilySlug::Wd2 | FamilySlug::Tiku => Generation::Dct4,
            FamilySlug::Rap | FamilySlug::Juno => Generation::Bb5,
            FamilySlug::Mad => Generation::Dct3,
        }
    }
}

impl fmt::Display for FamilySlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// A cipher's stable id. No id exists for an unbroken cipher: those are `Encrypted{cipher: None}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CipherId(pub &'static str);

impl CipherId {
    /// DCT4Crypt (BE halfwords, from `flash_base + 0x84`).
    pub const DCT4CRYPT: CipherId = CipherId("dct4crypt");
    /// The TIKU MCU cipher: decrypted, its key from the image's own stored checksum (`ngfxe-fw-crypt`'s `tiku`).
    pub const TIKU_MCU: CipherId = CipherId("tiku.mcu");
    /// The WD2 ISA-window cipher: the TIKU cipher over the ISA window, its key found statistically.
    pub const TIKU_WD2_ISA: CipherId = CipherId("tiku.wd2-isa");
    /// CDMA NFP ZipCrypto (user-held key).
    pub const ZIPCRYPTO: CipherId = CipherId("zipcrypto");
}

impl fmt::Display for CipherId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A codec's stable id, used in provenance (`EntryOrigin::Decoded`) and stage ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodecId(pub &'static str);

impl CodecId {
    /// Raw DEFLATE (RFC 1951).
    pub const DEFLATE: CodecId = CodecId("deflate");
    /// MS-CAB MSZIP: `CK` + raw DEFLATE per block, the 32 KiB window carried across blocks.
    pub const MSZIP: CodecId = CodecId("mszip");
    /// InstallShield compressed files: independent raw DEFLATE chunks of 32 KiB output.
    pub const IS_CHUNK: CodecId = CodecId("is-chunk");
    /// LZMA-alone (`.dpc`), decoded with the exact output size.
    pub const LZMA_ALONE: CodecId = CodecId("lzma-alone");
    /// MS-CAB LZX.
    pub const LZX: CodecId = CodecId("lzx");
    /// 7z coders (through `sevenz-rust2`).
    pub const SEVENZ: CodecId = CodecId("7z");
}

impl fmt::Display for CodecId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A byte transform's stable id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct XformId(pub &'static str);

impl XformId {
    /// The transform an encrypted member of a CDMA NFP package carries.
    pub const ZIPCRYPTO: XformId = XformId("crypt.zipcrypto");
}

impl fmt::Display for XformId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// `noun`, in the plural (an added `s`) unless `n` is one: `page`, `pages`.
#[must_use]
pub fn plural<N: PartialEq + From<u8>>(n: &N, noun: &str) -> alloc::string::String {
    if *n == N::from(1) {
        alloc::string::String::from(noun)
    } else {
        alloc::format!("{noun}s")
    }
}

/// A count with its noun ([`plural`]): `1 page`, `3 pages`.
#[must_use]
pub fn count<N: fmt::Display + PartialEq + From<u8>>(n: N, noun: &str) -> alloc::string::String {
    alloc::format!("{n} {}", plural(&n, noun))
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::{FamilySlug, Generation, ImagePlatform, count, plural};

    #[test]
    fn a_count_names_its_noun_in_the_plural_unless_one() {
        assert_eq!(count(1usize, "page"), "1 page");
        assert_eq!(count(0u32, "page slot"), "0 page slots");
        assert_eq!(count(3u64, "record"), "3 records");
        assert_eq!(plural(&1usize, "image"), "image");
        assert_eq!(plural(&2usize, "image"), "images");
    }

    macro_rules! platforms {
        ($($v:ident),*) => { [$(ImagePlatform::$v),*] };
    }

    macro_rules! families {
        ($($v:ident),*) => { [$(FamilySlug::$v),*] };
    }

    #[test]
    fn image_platform_ids_round_trip() {
        for g in image_platform_variants!(platforms) {
            assert_eq!(ImagePlatform::from_id(g.id()), Some(g));
        }
        assert_eq!(ImagePlatform::from_id("dct9"), None);
    }

    #[test]
    fn family_slugs_round_trip() {
        assert_eq!(FamilySlug::ALL, family_variants!(families));
        for f in family_variants!(families) {
            assert_eq!(FamilySlug::from_slug(f.slug()), Some(f));
            assert_eq!(f.to_string(), f.slug());
        }
        assert_eq!(FamilySlug::from_slug("dct4"), None, "a label is no family");
        assert_eq!(FamilySlug::from_slug("ape"), None, "a node role is no family");
        assert_eq!(FamilySlug::from_slug("bcm"), None, "a vendor is no family");
        assert_eq!(FamilySlug::from_slug("juno"), Some(FamilySlug::Juno));
    }

    /// A platform that fixes a family is one of that family's platforms, and a family's platform fixes that family
    /// or none, never another. Nothing here says a platform has one family: `bb5` has two.
    #[test]
    fn platforms_and_families_agree_where_a_platform_fixes_one() {
        for g in image_platform_variants!(platforms) {
            if let Some(f) = g.family() {
                assert!(f.image_platforms().contains(&g), "{g} -> {f}");
            }
        }
        for f in family_variants!(families) {
            assert!(!f.image_platforms().is_empty(), "{f}");
            for g in f.image_platforms() {
                assert!(g.family().is_none_or(|x| x == f), "{f} lists {g}");
            }
        }
        // `upp` has `dct4` and `dct4-ape`; a label is not a family
        assert_eq!(
            FamilySlug::Upp.image_platforms(),
            [ImagePlatform::Dct4, ImagePlatform::Dct4Ape]
        );
        assert_eq!(ImagePlatform::Dct4Tiku.family(), Some(FamilySlug::Tiku));
        // shared, or a container: the product says
        assert_eq!(ImagePlatform::Bb5.family(), None);
        assert_eq!(FamilySlug::Rap.image_platforms(), [ImagePlatform::Bb5]);
        assert_eq!(
            FamilySlug::Juno.image_platforms(),
            [ImagePlatform::Bb5],
            "`bb5` serves two families"
        );
        assert_eq!(ImagePlatform::DiegoNfp.family(), None);
    }

    #[test]
    fn generation_slugs_round_trip() {
        for g in Generation::ALL {
            assert_eq!(Generation::from_slug(g.slug()), Some(g));
            assert_eq!(g.to_string(), g.slug());
        }
        assert_eq!(
            Generation::ALL.map(Generation::slug),
            ["dct3", "dct4", "bb5"],
            "the catalog's order"
        );
        assert_eq!(Generation::from_slug("dct4.5"), None, "a label is no generation");
        assert_eq!(
            Generation::from_slug("dct4-tiku"),
            None,
            "an image platform is no generation"
        );
        assert_eq!(Generation::from_slug("upp"), None, "a family is no generation");
    }

    /// A platform belongs to at most one generation, a family to one, and the two agree: a platform that fixes a
    /// family is of that family's generation, and every platform a family's images come in is of the family's.
    #[test]
    fn platforms_and_families_agree_on_their_generation() {
        for p in image_platform_variants!(platforms) {
            if let Some(f) = p.family() {
                assert_eq!(p.generation(), Some(f.generation()), "{p} -> {f}");
            }
        }
        for f in family_variants!(families) {
            for p in f.image_platforms() {
                assert_eq!(p.generation(), Some(f.generation()), "{f} lists {p}");
            }
        }
        // "DCT-4.5" is a label: TIKU's and WD2's platforms are `dct4`'s, as the APE+CMT phones' is
        for p in [
            ImagePlatform::Dct4,
            ImagePlatform::Dct4Tiku,
            ImagePlatform::Dct4Wd2,
            ImagePlatform::Dct4Ape,
        ] {
            assert_eq!(p.generation(), Some(Generation::Dct4), "{p}");
        }
        assert_eq!(ImagePlatform::Bb5.generation(), Some(Generation::Bb5));
        assert_eq!(ImagePlatform::Dct3.generation(), Some(Generation::Dct3));
        // outside the three generations: the CDMA container, X-GOLD, DCT-1 and DCT-L
        for p in [
            ImagePlatform::DiegoNfp,
            ImagePlatform::Ulc2Xgold,
            ImagePlatform::XgoldArm,
            ImagePlatform::Dct1,
            ImagePlatform::DctL,
        ] {
            assert_eq!(p.generation(), None, "{p}");
        }
        assert_eq!(FamilySlug::Mad.generation(), Generation::Dct3);
        assert_eq!(FamilySlug::Rap.generation(), Generation::Bb5);
        assert_eq!(FamilySlug::Juno.generation(), Generation::Bb5);
    }
}
