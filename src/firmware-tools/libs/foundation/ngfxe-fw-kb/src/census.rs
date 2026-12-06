// SPDX-License-Identifier: MPL-2.0

//! The library census as tables: per product type the builds a library holds, their image
//! digests, their DSP programs' `CodeId`s, and the silicon evidence each build carries.
//!
//! `cargo xtask gen census` writes the rows from the records `ngfxe-fw census` leaves outside the tree (one JSON line
//! per image and per package; `ngfxe-fw-census` is their schema); `--check` holds the files to those records. Nothing
//! here is firmware: a build is a SHA-256, a version as spelled and indices; a DSP program is a slot, a `CodeId` and a
//! length; the silicon evidence is ids, addresses and classes. This file is the hand-written part: the row types,
//! constructors, the shard list and the lookups.
//!
//! One shard per library: the census runs over one library at a time (`ngfxe-fw census --library`). Its six tables
//! are one [`Shard`] (the `@generated` modules of `census/<library>/` and their root `census/<library>.rs`), named by
//! the generation the library is kept for. A row's indices are its shard's own, and each shard has its own digest.
//! [`SHARDS`] holds one shard, the DCT-4 library's. The generator refuses, by name, a record the row types cannot hold
//! (BB5's 64-bit ASIC ids, its application-engine evidence).
//!
//! | Table of a shard | Rows | Sorted by |
//! |---|---|---|
//! | [`Shard::products`] | a type designator, its packages (naming it, or in its folder), its builds | designator |
//! | [`Shard::builds`] | a distinct plaintext: its digest, kind, version, date, how its plaintext was reached, its silicon set, its DSP programs | digest |
//! | [`Shard::images`] | a software image as a package holds it (the container's digest) and the build it carries | digest |
//! | [`Shard::programs`] | a distinct DSP program: slot, `CodeId`, length | slot, then `CodeId` |
//! | [`Shard::silicon`] | a distinct silicon set: platform, accepted ASIC ids, core class, architecture level, control values, block table, RAM marks, RAM, flash parts, DSP PLL | the set |
//! | [`Shard::block_tables`] | a distinct hardware block address table: the linker's empty regions in the device space, in the image's order | first seen |
//!
//! A library is not a generation. A library keeps a few images of another generation (the BB5 library and the
//! DCT-3 collection each keep some `dct4` product types). A silicon set states its own platform
//! ([`Silicon::platform`]), and a product type or build may have a row in more than one shard: [`product`] gives each.
//!
//! Evidence: everything is `[C:fw]` (read from the images and their containers) except these, which are `[D]`:
//! [`CoreClass`] and [`ArchLevel`] (implied by the coprocessor-15 operations and instruction forms), a DSP program's
//! end on TIKU and WD2 (`ngfxe_fw_census::probe::dsp`), a version taken from the packages' variants
//! ([`Build::version_from_variants`]) and [`Product::shelf_packages`] (where the library keeps a package). A build is
//! listed under a product whose package carries it or whose designator the image names.
//!
//! The tables give the count of distinct DSP programs per product (the DSP work's sampling unit, an HLE's admission),
//! the builds a product file's rows are written from, and the block tables a SoC description's per-die variants are
//! written from.

pub mod dct4;

use ngfxe_fw_core::{CodeId, Generation, ImagePlatform};

/// One of the census's enumerated words: the type, its values in declaration order (`ALL`) and each value's name as
/// the census records spell it. The generator types a record's word through `from_name` alone, so a word the kb lacks
/// fails the generation and is never written as a fallback.
macro_rules! words {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $word:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant),+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Its name, as the census records spell it.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $($name::$variant => $word),+
                }
            }

            /// The value the census records spell `word`.
            #[must_use]
            pub fn from_name(word: &str) -> Option<$name> {
                $name::ALL.iter().copied().find(|v| v.name() == word)
            }
        }
    };
}

words! {
    /// The slot a DSP program runs in: the agent id of its slot path (`dsp`, `adsp`, `cdsp`).
    Slot {
        /// TIKU's A-DSP.
        Adsp => "adsp",
        /// TIKU's C-DSP.
        Cdsp => "cdsp",
        /// The one DSP of a die that has one: in the DCT-4 library, the Lead3 of a UPP or UPP_WD2 die.
        Dsp => "dsp",
    }
}

words! {
    /// The core class a build's coprocessor-15 operations imply (`[D]`; `ngfxe_fw_census::probe::cp15::core_class`).
    CoreClass {
        /// No MMU is set up: a core without a system-control coprocessor (the ARM7TDMI class).
        None => "none",
        /// TI's `c15` registers are used: the TI925T.
        Ti925t => "ti925t",
        /// The main id register's part number is tested: one image for two cores.
        Arm9ByPart => "arm9-by-part",
        /// An MMU is set up; nothing tells which ARM9.
        Arm9 => "arm9",
    }
}

words! {
    /// The architecture level a build's instruction forms imply (`[D]`; `ngfxe_fw_census::probe::arch::level`).
    ArchLevel {
        /// ARM code only.
        V4 => "v4",
        /// Thumb and interworking, no `BLX`, no `CLZ`.
        V4t => "v4t",
        /// `BLX` or `CLZ` in real use.
        V5t => "v5t",
    }
}

words! {
    /// What a build is: the kind of the software image that carries it.
    Kind {
        /// An MCU image (a UPP die's or TIKU's).
        Mcu => "mcu",
        /// A UPP_WD2 core.
        Core => "core",
    }
}

words! {
    /// How a build's plaintext was reached: the outcome its image's record states.
    Plain {
        /// Decrypted, and a stored checksum closes.
        Supported => "supported",
        /// Decrypted; nothing stored to hold it to.
        Partial => "partial",
        /// The container holds it in the clear.
        Plaintext => "plaintext",
        /// Not decrypted: the build is its container's digest, and nothing of it was probed.
        Failed => "failed",
    }
}

/// A distinct DSP program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its slot.
    pub slot: Slot,
    /// Its identity.
    pub code_id: CodeId,
    /// Its length in the image.
    pub len: u32,
}

/// A distinct silicon set: what an image tells of the hardware it was built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Silicon {
    /// The image platform.
    pub platform: Option<ImagePlatform>,
    /// The ASIC ids the container accepts, sorted.
    pub asic_ids: &'static [u16],
    /// The core class (`[D]`).
    pub core: Option<CoreClass>,
    /// The architecture level (`[D]`).
    pub level: Option<ArchLevel>,
    /// The values the code loads into the control register.
    pub control_values: &'static [u32],
    /// The part numbers the main id register is tested against.
    pub midr_parts: &'static [u16],
    /// The hardware block address table: an index into its shard's [`Shard::block_tables`].
    pub blocks: Option<u16>,
    /// The RAM marks of a DCT-4 image's linker table: where its RAM areas end.
    pub ram_marks: &'static [u32],
    /// RAM in MiB: TIKU's SDRAM as its MMU table maps it; WD2's as each boot memory map sizes it.
    pub ram_mib: &'static [u16],
    /// The flash parts the driver's tables list: `(JEDEC manufacturer id, device id)`.
    pub flash: &'static [(u16, u16)],
    /// The DSP PLL's multiplier and divider (TIKU).
    pub pll: Option<(u8, u8)>,
}

/// A build: a distinct plaintext of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    /// Its digest: the SHA-256 of its plaintext, or of its container when it was not decrypted.
    pub digest: [u8; 32],
    /// What it is.
    pub kind: Kind,
    /// Its version, as spelled; empty when the image names none.
    pub version: &'static str,
    /// Its date, as spelled.
    pub date: &'static str,
    /// Whether the version and date come from its packages' variants (a WD2 core with no version file): `[D]`.
    pub version_from_variants: bool,
    /// How its plaintext was reached.
    pub plain: Plain,
    /// Its silicon set: an index into its shard's [`Shard::silicon`].
    pub silicon: Option<u16>,
    /// Its DSP programs: indices into its shard's [`Shard::programs`], one per slot.
    pub programs: &'static [u16],
}

/// A software image as a package holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    /// The SHA-256 of the file.
    pub digest: [u8; 32],
    /// The build it carries: an index into its shard's [`Shard::builds`].
    pub build: u16,
}

/// A product type's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Product {
    /// The type designator.
    pub designator: &'static str,
    /// The packages of the library that name it: by their product-type files, else by their images' identities.
    pub packages: u16,
    /// The further packages that name no product and sit in the library's folder for this one (`[D]`).
    pub shelf_packages: u16,
    /// Its builds, by date then version: indices into its shard's [`Shard::builds`].
    pub builds: &'static [u16],
}

/// What a shard's tables were generated from: the census's records, by count, and digests of what they describe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Records {
    /// The package records read.
    pub packages: u32,
    /// The image records read.
    pub images: u32,
    /// The SHA-256 of the set of packages censused: their own SHA-256 digests in hexadecimal, each once, sorted, one
    /// per line.
    pub packages_sha256: [u8; 32],
    /// The same of the set of distinct images.
    pub images_sha256: [u8; 32],
}

/// One library's tables. Every index in a row (a build's silicon set and programs, an image's build, a product's
/// builds, a silicon set's block table) is into the row's own shard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shard {
    /// The library, by the generation it is kept for (`dct4`: the DCT-4 library); also the name of the shard's folder
    /// and of the library's census directory.
    pub library: Generation,
    /// The census records the tables were written from.
    pub records: Records,
    /// Every product type, sorted by designator.
    pub products: &'static [Product],
    /// Every build, sorted by digest.
    pub builds: &'static [Build],
    /// Every software image, sorted by digest.
    pub images: &'static [Image],
    /// Every distinct DSP program, sorted by slot, then `CodeId`.
    pub programs: &'static [Program],
    /// Every distinct silicon set, sorted.
    pub silicon: &'static [Silicon],
    /// Every distinct block table, in first-seen order.
    pub block_tables: &'static [&'static [u32]],
}

/// Every shard the kb holds, in the order [`TABLES_SHA256`] pins them.
pub const SHARDS: &[Shard] = &[dct4::SHARD];

/// The digest of each shard's tables, in [`SHARDS`]' order: SHA-256 over the shard's canonical serialisation
/// ([`Shard::tables_digest`]; rules in `canon.rs`). The kb's digest folds in each library's slug and digest, so after
/// `cargo xtask gen census` pin the value `tests/census.rs` names here and the kb's digest in `tests/tables.rs`, in the
/// same commit. The pins stand apart from [`SHARDS`] so a program that asks only for the kb's digest does not link the
/// rows.
pub const TABLES_SHA256: &[(Generation, [u8; 32])] = &[(
    Generation::Dct4,
    h("800e1a615a8ad39176dff243c9220cea83620a56a3f1a8e7bb406a46a863a6d7"),
)];

/// The digest 64 hexadecimal digits spell; all zeros when the text is not one (the tables' test refuses a zero
/// digest, so a malformed row cannot pass).
#[must_use]
pub const fn h(text: &str) -> [u8; 32] {
    match ngfxe_digest::unhex(text) {
        Some(d) => d,
        None => [0u8; 32],
    }
}

/// A [`Program`] row.
#[must_use]
pub const fn program(slot: Slot, code_id: &str, len: u32) -> Program {
    Program {
        slot,
        code_id: CodeId(h(code_id)),
        len,
    }
}

/// An [`Image`] row.
#[must_use]
pub const fn image(digest: &str, build: u16) -> Image {
    Image {
        digest: h(digest),
        build,
    }
}

impl Shard {
    /// The digest of the shard's tables as they are compiled in ([`Shard::pinned_digest`] is its pinned value).
    #[must_use]
    pub fn tables_digest(&self) -> [u8; 32] {
        crate::canon::census_tables(self)
    }

    /// The shard's pin in [`TABLES_SHA256`].
    #[must_use]
    pub fn pinned_digest(&self) -> Option<[u8; 32]> {
        TABLES_SHA256
            .iter()
            .find(|(library, _)| *library == self.library)
            .map(|(_, digest)| *digest)
    }

    /// The row of an already normalised designator.
    #[must_use]
    pub fn product(&self, designator: &str) -> Option<&'static Product> {
        self.products
            .binary_search_by(|p| p.designator.cmp(designator))
            .ok()
            .and_then(|i| self.products.get(i))
    }

    /// The build of a plaintext's digest.
    #[must_use]
    pub fn build(&self, digest: &[u8; 32]) -> Option<&'static Build> {
        self.builds
            .binary_search_by(|b| b.digest.cmp(digest))
            .ok()
            .and_then(|i| self.builds.get(i))
    }

    /// The build a software image (a container's digest) carries.
    #[must_use]
    pub fn build_of_image(&self, digest: &[u8; 32]) -> Option<&'static Build> {
        let i = self.images.binary_search_by(|x| x.digest.cmp(digest)).ok()?;
        self.builds.get(usize::from(self.images.get(i)?.build))
    }

    /// The builds of a product of this shard, in its row's order.
    pub fn builds_of(&self, p: &Product) -> impl Iterator<Item = &'static Build> + use<> {
        let (builds, indices) = (self.builds, p.builds);
        indices.iter().filter_map(move |i| builds.get(usize::from(*i)))
    }

    /// The distinct DSP programs of the builds of a product of this shard in `slot`, in first-seen order.
    #[must_use]
    pub fn programs_of(&self, p: &Product, slot: Slot) -> alloc::vec::Vec<&'static Program> {
        let mut out: alloc::vec::Vec<&'static Program> = alloc::vec::Vec::new();
        for b in self.builds_of(p) {
            for i in b.programs {
                if let Some(prog) = self.programs.get(usize::from(*i))
                    && prog.slot == slot
                    && !out.iter().any(|x| x.code_id == prog.code_id)
                {
                    out.push(prog);
                }
            }
        }
        out
    }
}

/// The shard of a library, where the kb holds one.
#[must_use]
pub fn shard(library: Generation) -> Option<&'static Shard> {
    SHARDS.iter().find(|s| s.library == library)
}

/// The rows of an already normalised designator: one of each shard whose library holds a package or a build of the
/// product type, in [`SHARDS`]' order.
pub fn product(designator: &str) -> impl Iterator<Item = (&'static Shard, &'static Product)> + '_ {
    SHARDS.iter().filter_map(move |s| Some((s, s.product(designator)?)))
}

/// The build of a plaintext's digest, with the first shard that holds it.
#[must_use]
pub fn build(digest: &[u8; 32]) -> Option<(&'static Shard, &'static Build)> {
    SHARDS.iter().find_map(|s| Some((s, s.build(digest)?)))
}

/// The build a software image (a container's digest) carries, with the first shard that holds the image.
#[must_use]
pub fn build_of_image(digest: &[u8; 32]) -> Option<(&'static Shard, &'static Build)> {
    SHARDS.iter().find_map(|s| Some((s, s.build_of_image(digest)?)))
}
