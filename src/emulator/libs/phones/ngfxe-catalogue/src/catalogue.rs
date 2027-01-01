// SPDX-License-Identifier: MPL-2.0

//! The catalogue of the enabled families: every product, board, pairing and build this build knows, in a fixed order
//! (families in feature order, each family's products by module name (generated), each product's boards and builds in
//! its own order). For `upp` this is the pinned order.
//!
//! **The only way in**: every reader of a family's products asks the catalogue, never the products crate
//! (`check-layers`' products rule).
//!
//! **The reference boards are pinned**: the exactness tests hold [`Catalogue::reference`], so adding a phone never
//! edits the proof that their outputs stay exact.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::content::ContentCaps;
use ngfxe_desc::{
    Board, Build, CompanionPart, Family, FirmwarePairing, ImageRole, ModelKey, Product, SiliconRev, SwVersion,
};

use crate::modelled::{self, Union};
use crate::resolve::{self, FirmwareIdentity, Refusal, Resolved};

/// A catalogue: an ordered set of families.
#[derive(Clone, Copy, Debug)]
pub struct Catalogue {
    /// The families, in order.
    pub families: &'static [&'static Family],
}

/// The families this build enables: `upp` (default), then `tiku`, `wd2` and `upp-omap1` (off by default; their boards
/// are registered). A family is a build feature that selects crates, never behaviour (the family-feature rule). Only
/// this list and the caps index ([`crate::caps`]) ask for a family's feature; what the build models comes from the
/// families' capabilities ([`Catalogue::capabilities`]).
pub static CATALOGUE: Catalogue = Catalogue {
    families: &[
        #[cfg(feature = "upp")]
        &ngfxe_products_upp::FAMILY,
        #[cfg(feature = "tiku")]
        &ngfxe_products_tiku::FAMILY,
        #[cfg(feature = "wd2")]
        &ngfxe_products_wd2::FAMILY,
        #[cfg(feature = "upp-omap1")]
        &ngfxe_products_upp_omap1::FAMILY,
    ],
};

/// Products the hosted factory can build, including those offered only on dev.
/// This catalogue is for reading image pins, and for a test that holds a fact in every family, whatever its own build
/// enables. Apps and the ordinary generators use [`CATALOGUE`].
#[cfg(feature = "hosted-images")]
pub static IMAGE_CATALOGUE: Catalogue = Catalogue {
    families: &[
        &ngfxe_products_upp::FAMILY,
        &ngfxe_products_tiku::FAMILY,
        &ngfxe_products_wd2::FAMILY,
        &ngfxe_products_upp_omap1::FAMILY,
    ],
};

impl Catalogue {
    /// Every product, in order.
    pub fn products(&self) -> impl Iterator<Item = &'static Product> + '_ {
        self.families.iter().flat_map(|f| f.products.iter().copied())
    }

    /// Every board, in order: each product's boards in turn.
    pub fn boards(&self) -> impl Iterator<Item = &'static Board> + '_ {
        self.products().flat_map(|p| p.boards.iter().copied())
    }

    /// A board by its id: the first with that id.
    pub fn board(&self, id: &str) -> Option<&'static Board> {
        self.boards().find(|b| b.id == id)
    }

    /// Every registered build with its product, in order: each product's builds in turn (L9).
    pub fn builds(&self) -> impl Iterator<Item = (&'static Product, &'static Build)> + '_ {
        self.products().flat_map(|p| p.builds.iter().map(move |b| (p, *b)))
    }

    /// A registered build by its id (`"rh20-0408"`), with its product.
    pub fn build(&self, id: &str) -> Option<(&'static Product, &'static Build)> {
        self.builds().find(|(_, b)| b.id == id)
    }

    /// The registered build whose MCU image carries `designator` and `version` (as its identity spells it, `"a4.08"`,
    /// or in the dotted form, `"4.0421.4"`: [`version_spelled`]), among the builds of the products whose pairings name
    /// the designator ([`Catalogue::pairings_of`]) and the builds they share ([`Product::shared_builds`]). A build
    /// listed under several types counts once. `None` where there is none or the version names two builds: a version
    /// does not identify a build, [`Catalogue::builds_keyed`] does.
    pub fn build_of(&self, designator: &str, version: &str) -> Option<(&'static Product, &'static Build)> {
        let sw = version_spelled(version)?;
        one_build(self.pairings_of(designator).into_iter().flat_map(|(p, _)| {
            p.shared_builds()
                .filter(move |b| b.mcu_version() == Some(sw) && spells(p, b, designator))
                .map(move |b| (p, b))
        }))
    }

    /// Every registered build whose key ([`Build::key`]: its step node's main image as plaintext) is `sha256`, with
    /// its product: one build once under each product type that lists it.
    pub fn builds_keyed(&self, sha256: &str) -> Vec<(&'static Product, &'static Build)> {
        self.builds().filter(|(_, b)| is_keyed(b, sha256)).collect()
    }

    /// The product a board is a revision of.
    pub fn product_of(&self, board_id: &str) -> Option<&'static Product> {
        self.products().find(|p| p.boards.iter().any(|b| b.id == board_id))
    }

    /// The registered board `id` with no image: as `--board` alone resolves it, or, where its phone's builds run
    /// without one of its nodes ([`crate::dsp::absent_on`]), as one of its phone's own images does, whose pairing says
    /// so.
    pub fn resolve_board(&self, id: &str) -> Result<Resolved, Refusal> {
        let own = self.product_of(id).filter(|p| {
            let of = p.boards.iter().filter(|b| b.id == id);
            of.into_iter().any(|b| !crate::dsp::absent_on(self, b).is_empty())
        });
        let identity = FirmwareIdentity {
            product: own.map(|p| p.designator),
            ..FirmwareIdentity::default()
        };
        self.resolve(&identity, Some(id))
    }

    /// The look a phone on `board_id` shows first (`package/look`, or a package id for its first look); `None` where
    /// its product names none (the built-in Generic skin) or the board is not registered.
    pub fn default_skin(&self, board_id: &str) -> Option<&'static str> {
        self.product_of(board_id).and_then(|p| p.default_skin)
    }

    /// The content caps (`ngfxe_desc::content`) of the registered build whose product carries `designator` and whose
    /// MCU software is `version`, as the image spells them (`RH-20`, `a4.08`). A reader that must not link the
    /// catalogue (the PC module) uses the flat index ([`crate::content_caps`]).
    pub fn content_caps(&self, designator: &str, version: &str) -> Option<&'static ContentCaps> {
        self.build_of(designator, version).and_then(|(_, b)| b.content)
    }

    /// The machine digest ([`crate::machine_digest`]) pinned for `board_id` in its family's pins
    /// (`Family::machine_digests`, each product folder's `machine-digests.tsv`), if any.
    pub fn pinned_digest(&self, board_id: &str) -> Option<u64> {
        self.families
            .iter()
            .flat_map(|f| f.machine_digests.iter())
            .find_map(|p| crate::hash::pin_in(p.table, board_id))
    }

    /// The string the configuration hash covers for `board`, with this catalogue's pin
    /// ([`crate::machine_config_id`]'s form).
    pub fn machine_config_id(&self, board: &Board) -> String {
        crate::hash::config_id_in(self, board)
    }

    /// The four reference boards, by id, in their pinned order.
    pub fn reference(&self) -> ReferenceView<'_> {
        ReferenceView { catalogue: self }
    }

    /// Every firmware pairing with its product, in order.
    pub fn pairings(&self) -> impl Iterator<Item = (&'static Product, &'static FirmwarePairing)> + '_ {
        self.products().flat_map(|p| p.pairings.iter().map(move |f| (p, f)))
    }

    /// **Every product a build serves**: each pairing whose MCU image carries `designator`, or carries its product's
    /// designator where `designator` is one of the product's [aliases](Product::aliases), with its product, in order.
    /// One build may serve several products (a type and its twin, a model under two designators); the
    /// [resolver](mod@crate::resolve) chooses which one an image runs as, never the first.
    pub fn pairings_of(&self, designator: &str) -> Vec<(&'static Product, &'static FirmwarePairing)> {
        self.pairings()
            .filter(|(p, f)| {
                let carried = f.designator(ImageRole::Mcu);
                carried == Some(designator) || (carried == Some(p.designator) && p.answers_to(designator))
            })
            .collect()
    }

    /// Every silicon revision a board fits, each once, in the order first met.
    pub fn silicon_revs(&self) -> Vec<&'static SiliconRev> {
        silicon_revs_of(self.boards())
    }

    /// Every model key a part of this catalogue names: each companion's register model and each model a node's parts
    /// name (`modelled::part_models`). The node crates check each one they attach.
    pub fn model_keys(&self) -> BTreeSet<ModelKey> {
        let mut keys = BTreeSet::new();
        for b in self.boards() {
            for n in b.nodes {
                keys.extend(n.companions.iter().filter_map(|c| c.part.model.value()));
                keys.extend(modelled::part_models(n).into_iter().filter_map(|(_, _, m)| m.value()));
            }
        }
        keys
    }

    /// The union ([`Union`]) of what this catalogue's families model, which [`Catalogue::modelled`] judges a board
    /// against.
    #[must_use]
    pub fn capabilities(&self) -> Union<'_> {
        Union::of(self.families)
    }

    /// Whether this catalogue's families can model `board`: [`crate::modelled()`] against this catalogue rather than
    /// the build.
    ///
    /// # Errors
    ///
    /// The reason, in the resolver's words.
    pub fn modelled(&self, board: &Board) -> Result<(), String> {
        modelled::judge(self.capabilities(), board, &[])
    }

    /// [`Catalogue::modelled`] for a build that runs `without` the DSP slots and nodes listed
    /// ([`crate::modelled_with`]).
    ///
    /// # Errors
    ///
    /// The reason, in the resolver's words.
    pub fn modelled_with(&self, board: &Board, without: &[String]) -> Result<(), String> {
        modelled::judge(self.capabilities(), board, without)
    }

    /// Resolves an image identity and an optional `--board` to a machine; see [the resolver](mod@crate::resolve).
    pub fn resolve(&self, identity: &FirmwareIdentity<'_>, board: Option<&str>) -> Result<Resolved, Refusal> {
        resolve::resolve(self, identity, board)
    }

    /// `--board list`: every board with the chips and memory parts it fits and the firmware that may run on it, pinned
    /// byte for byte (LF line ends).
    pub fn board_list(&self) -> String {
        crate::list::board_list(self)
    }
}

/// The four reference boards, in their pinned order. The exactness tests hold them to their recorded outputs; their
/// configuration id and die-cache key carry no descriptor digest ([`crate::machine_digest`]). Their ids are frozen:
/// the machine configuration hash covers them ([`crate::ids`]).
pub const REFERENCE_BOARDS: [&str; 4] = ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"];

/// Whether `board_id` is one of the reference boards ([`REFERENCE_BOARDS`]).
pub fn is_reference(board_id: &str) -> bool {
    REFERENCE_BOARDS.contains(&board_id)
}

/// A catalogue's view of the reference boards and the pairings that pair with them, whose printed and resolved
/// outputs are pinned.
#[derive(Clone, Copy, Debug)]
pub struct ReferenceView<'r> {
    catalogue: &'r Catalogue,
}

impl ReferenceView<'_> {
    /// The reference boards, in order. A board the catalogue lacks is left out; the test that pins the view counts
    /// them.
    pub fn boards(&self) -> impl Iterator<Item = &'static Board> + '_ {
        REFERENCE_BOARDS.iter().filter_map(|id| self.catalogue.board(id))
    }

    /// The six tested builds ([`crate::ids::FROZEN_BUILDS`]) with their products, in order. The exactness tests pin
    /// them by value, so a build added to the catalogue never edits them (add-a-phone cases 2 and 3).
    pub fn builds(&self) -> impl Iterator<Item = (&'static Product, &'static Build)> + '_ {
        self.catalogue
            .builds()
            .filter(|(_, b)| crate::ids::FROZEN_BUILDS.contains(&b.id))
    }

    /// The pairings that pair with one of the reference boards, with their products, in the catalogue's order.
    pub fn pairings(&self) -> impl Iterator<Item = (&'static Product, &'static FirmwarePairing)> + '_ {
        self.catalogue
            .pairings()
            .filter(|(_, f)| f.boards.iter().any(|b| is_reference(b.id)))
    }

    /// Every silicon revision the reference boards fit, each once, in the order first met.
    pub fn silicon_revs(&self) -> Vec<&'static SiliconRev> {
        silicon_revs_of(self.boards())
    }

    /// Every companion part the reference boards fit, each once, in the order first met.
    pub fn companion_parts(&self) -> Vec<&'static CompanionPart> {
        companion_parts_of(self.boards())
    }

    /// `--board list` over the reference boards, as pinned.
    pub fn board_list(&self) -> String {
        crate::list::board_list_of(self.catalogue, self.boards())
    }
}

/// Whether `build`'s key is `sha256`, in either hex case.
fn is_keyed(build: &Build, sha256: &str) -> bool {
    build.key().is_some_and(|k| k.sha256.eq_ignore_ascii_case(sha256))
}

/// Whether `build`, one of `product`'s ([`Product::shared_builds`]), has an MCU image that spells `designator`: it
/// carries it, or carries another spelling of the product's ([`Product::answers_to`]).
fn spells(product: &Product, build: &Build, designator: &str) -> bool {
    build
        .mcu_designator()
        .is_some_and(|d| d == designator || (product.answers_to(d) && product.answers_to(designator)))
}

/// Whether two build rows are one build: the same literal, or one key (a build listed under several product types,
/// with an id under each).
fn same_build(a: &Build, b: &Build) -> bool {
    core::ptr::eq(a, b) || a.key().is_some_and(|k| is_keyed(b, k.sha256))
}

/// The first of `rows`, where every row is the same build ([`same_build`]); `None` for no row or for two builds.
fn one_build(
    mut rows: impl Iterator<Item = (&'static Product, &'static Build)>,
) -> Option<(&'static Product, &'static Build)> {
    let first = rows.next()?;
    rows.all(|(_, b)| same_build(first.1, b)).then_some(first)
}

/// A version as an image's identity spells it, in either identity form: `MM.mm` (`"a4.08"`,
/// [`SwVersion::parse_major_minor`]) or the dotted form `sw.txt` spells (`"4.0421.4"`, [`SwVersion::parse_dotted`]).
/// The two forms read disjoint spellings, so a spelling names one version or none.
pub fn version_spelled(spelled: &str) -> Option<SwVersion> {
    SwVersion::parse_major_minor(spelled).or_else(|| SwVersion::parse_dotted(spelled))
}

/// The registered build of `product` an image is: by its key where the caller has it, else by a version that names one
/// build among those the product shares ([`Product::shared_builds`]). A key no build of the product carries matches
/// none, whatever the version.
pub(crate) fn build_named(
    product: &'static Product,
    key: Option<&str>,
    version: Option<&str>,
) -> Option<&'static Build> {
    if let Some(key) = key {
        return product.shared_builds().find(|b| is_keyed(b, key));
    }
    let sw = version.and_then(version_spelled)?;
    let rows = product.shared_builds().filter(move |b| b.mcu_version() == Some(sw));
    one_build(rows.map(|b| (product, b))).map(|(_, b)| b)
}

/// Every silicon revision `boards` fit, each once, in the order first met.
fn silicon_revs_of(boards: impl Iterator<Item = &'static Board>) -> Vec<&'static SiliconRev> {
    let mut out: Vec<&'static SiliconRev> = Vec::new();
    for b in boards {
        for n in b.nodes {
            if !out.iter().any(|o| core::ptr::eq(*o, n.silicon)) {
                out.push(n.silicon);
            }
        }
    }
    out
}

/// Every companion part `boards` fit, each once, in the order first met.
fn companion_parts_of(boards: impl Iterator<Item = &'static Board>) -> Vec<&'static CompanionPart> {
    let mut out: Vec<&'static CompanionPart> = Vec::new();
    for b in boards {
        for n in b.nodes {
            for c in n.companions {
                if !out.iter().any(|o| core::ptr::eq(*o, c.part)) {
                    out.push(c.part);
                }
            }
        }
    }
    out
}
