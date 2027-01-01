// SPDX-License-Identifier: MPL-2.0

//! A version no build registers: phone software of a modelled product whose main image no build is keyed by, of a
//! version none of the product's builds is. It is built from what a person has, as a registered build is (an
//! installer, loose flash files, an unpacked or installed folder, an archive of them), with the person's product file
//! or, where the product's package rule allows, without one. Its die is marked untested
//! (`ngfxe_catalogue::support::Trial::NotTested`, by its die id).
//!
//! - [`Unlisted`]: what the factory knows of such a build without its files (product, pairing, package rule, version,
//!   id `<slug>-v<fragment>`), from what its files state ([`Unlisted::of`]) or from its id ([`Unlisted::by_id`]). A
//!   version is read in either identity form (`05.15`, or the dotted one a WD2 phone's core spells, `5.0509.0`).
//! - One version may have several main images (the 6600's 5.53.0 has one for each region's letters). One that is no
//!   registered build's, where a registered build has its version, is a build of its own, known by its digest too
//!   ([`Unlisted::digest`], `<slug>-v<fragment>-p<8 hex>`), and is built as any other.
//! - Its recipe ([`Unlisted::recipe`]) follows the product's package rule and the pairing's DSP default: a build no
//!   product lists runs the DSP's own code, since the stand-in runs only the programs it has admitted. Its trust is
//!   `Unverified`. It is laid from a product file, or without one ([`bare`]) where the rule lists the source. The
//!   recipe and the stamp always name its variant: the reference variant's die id has no slug (`rh20-v0515`), another
//!   variant's has (`rh20-v0515-0510960`, `rh20-v0515-pack-e-bare`).
//! - The package chooses its variant, as for a registered build: an installer's table ([`from_installer`]) or a set's
//!   packs (`crate::set`), the product's reference variant by default. The product file does not choose it: it fills
//!   the permanent memory only.
//! - [`why_not`]: the refusal for a firmware of a product no board models.
//! - A phone with an application engine (the 9500, the 7710) has its version from that engine
//!   (`ngfxe_catalogue::engine`), which its modem's image does not tell: its builds are found in its packages
//!   (`crate::personal`'s engine part), never by a main image ([`Unlisted::of`]).

use ngfxe_catalogue::catalogue::version_spelled;
use ngfxe_catalogue::support::{
    FileRole, ModelSupport, another_rule, pinned_product_file, unlisted_model, unlisted_rule, unlisted_text,
    version_text,
};
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, ids};
use ngfxe_desc::{
    Board, Build, BuildPins, Fact, FirmwarePairing, ImageRole, PackageForm, PackageRule, PmSource, Product, SwVersion,
};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_fw_core::ctx::{DefaultCtx, OpCtx};
use ngfxe_fw_core::{Error, NodeId};
use ngfxe_fw_facade::Session;
use ngfxe_fw_facade::package::{FlashFiles, WithoutTypeFile};
use ngfxe_fw_facade::set::{Set, What};

use crate::inputs::open_package;
use crate::recipe::{BuildRecipe, Loader, Trust, factory_dsp};
use crate::variant::{PackageVariant, Variant, default_entry};

/// A build no product lists, of a modelled product.
#[derive(Clone, Copy, Debug)]
pub struct Unlisted {
    /// The product its image is of.
    pub product: &'static Product,
    /// The pairing its package is read by.
    pub pairing: &'static FirmwarePairing,
    /// That pairing's package rule.
    pub rule: &'static PackageRule,
    /// Its version.
    pub version: SwVersion,
    /// The start of its main image's SHA-256, in lower-case hex, where another main image has its version's id: a
    /// registered build's, or one before it in its package (`ngfxe_catalogue::ids`, the collision rule).
    pub digest: Option<DigestStart>,
}

/// The start of a digest as a build's id spells it.
pub type DigestStart = [u8; ids::DIGEST_HEX];

/// The start of the digest `sha256` (lower-case hex).
fn start_of(sha256: &str) -> Option<DigestStart> {
    sha256.as_bytes().get(..ids::DIGEST_HEX)?.try_into().ok()
}

/// The members of a package a recipe lays, by their names in it.
#[derive(Clone, Debug)]
pub struct Members {
    /// The file given that holds them (the installer, or the main image's file of a set).
    pub installer: String,
    /// A solid archive inside it that holds them.
    pub dpc: Option<String>,
    /// The main image's flash file.
    pub mcu: String,
    /// The content: a content pack, or a content image; empty for a package that flashes none.
    pub ucp: String,
    /// The language pack.
    pub ppm: String,
    /// The NAI file, for a package that lays one ([`BuildRecipe::nai`]).
    pub nai: Option<String>,
}

impl Unlisted {
    /// `product`'s build of `version` read by `pairing`, where the catalogue's rule allows one
    /// (`ngfxe_catalogue::support::unlisted_rule`: a version none of the product's builds is, a pairing that reads a
    /// package and accepts an MCU image, a board of the product this build models) and the package is a Data Package.
    #[must_use]
    pub fn new(product: &'static Product, pairing: &'static FirmwarePairing, version: SwVersion) -> Option<Unlisted> {
        let rule = unlisted_rule(&CATALOGUE, product, pairing, version).filter(|r| reads_data_package(r))?;
        Some(Unlisted {
            product,
            pairing,
            rule,
            version,
            digest: None,
        })
    }

    /// [`Unlisted::new`] of the main image whose SHA-256 starts with `digest`, whatever its version: one version may
    /// have several main images.
    #[must_use]
    pub fn another(
        product: &'static Product,
        pairing: &'static FirmwarePairing,
        version: SwVersion,
        digest: DigestStart,
    ) -> Option<Unlisted> {
        let rule = another_rule(&CATALOGUE, product, pairing).filter(|r| reads_data_package(r))?;
        Some(Unlisted {
            product,
            pairing,
            rule,
            version,
            digest: Some(digest),
        })
    }

    /// The build no product lists of `version` that an image or a pack stating the type designator `designator`
    /// (`RH-20`) is of: the only product whose pairing names it, else (a twin's pairing names its parent's designator)
    /// the product whose own designator it is. `None` for a phone with an application engine, whose version is not its
    /// main image's.
    #[must_use]
    pub fn of(designator: &str, version: SwVersion) -> Option<Unlisted> {
        Unlisted::read_as(designator, version).filter(|u| !ngfxe_catalogue::engine::is_by_engine(u.rule))
    }

    /// The build no product lists of `version` of the phone of the type designator `designator`, [`Unlisted::of`]'s
    /// rule for every phone.
    fn read_as(designator: &str, version: SwVersion) -> Option<Unlisted> {
        Unlisted::by(designator, |p, f| Unlisted::new(p, f, version))
    }

    /// [`Unlisted::of`] for a main image whose SHA-256 is `key`, no registered build's: where a registered build has its
    /// version, or `apart` (an image before it has), the one known by its digest too.
    #[must_use]
    pub fn of_image(designator: &str, version: SwVersion, key: &str, apart: bool) -> Option<Unlisted> {
        let plain = (!apart).then(|| Unlisted::of(designator, version)).flatten();
        plain.or_else(|| {
            let digest = start_of(key)?;
            Unlisted::by(designator, |p, f| Unlisted::another(p, f, version, digest))
        })
    }

    /// What `make` gives of the product `designator` names, as [`Unlisted::of`] chooses it.
    fn by(
        designator: &str,
        make: impl Fn(&'static Product, &'static FirmwarePairing) -> Option<Unlisted>,
    ) -> Option<Unlisted> {
        let mut found: Vec<Unlisted> = Vec::new();
        for (product, pairing) in CATALOGUE.pairings_of(designator) {
            if found.iter().any(|u| core::ptr::eq(u.product, product)) {
                continue;
            }
            if let Some(u) = make(product, pairing) {
                found.push(u);
            }
        }
        if found.len() == 1 {
            return found.pop();
        }
        found.into_iter().find(|u| same_type(u.product.designator, designator))
    }

    /// The build no product lists that the build id `id` (`rh20-v0515`) names, or one registered by its name alone,
    /// which is made the same way (the 3220's 04.94); `None` for the id of a build registered with its files
    /// ([`crate::recipe::pinned`]), or an id of no modelled product's.
    #[must_use]
    pub fn by_id(id: &str) -> Option<Unlisted> {
        let (slug, ids::BuildIdTail::Version { fragment, digest }) = ids::parse_build_id(id)? else {
            return None;
        };
        let version = version_of_fragment(fragment)?;
        let named = |p: &Product| match digest {
            None => Unlisted::read_as(p.designator, version),
            Some(d) => Unlisted::of_image(p.designator, version, d, true),
        };
        CATALOGUE
            .products()
            .filter(|p| ids::slug(p.designator) == slug && crate::recipe::pinned(id).is_none())
            .find_map(|p| named(p).filter(|u| u.id() == id))
    }

    /// Its build id (`rh20-v0515`; with its digest's start, `rh20-v0515-p01234567`).
    #[must_use]
    pub fn id(&self) -> String {
        let (designator, version) = (self.product.designator, self.version);
        self.digest_start()
            .and_then(|d| ids::another_build_id(designator, version, d))
            .unwrap_or_else(|| ids::build_id(designator, version))
    }

    /// Its digest's start as its id spells it.
    fn digest_start(&self) -> Option<&str> {
        self.digest.as_ref().and_then(|d| core::str::from_utf8(d).ok())
    }

    /// Its version as the factory spells it (`05.15`); of a phone with an application engine as its engine writes it
    /// (`05.22(01)`).
    #[must_use]
    pub fn firmware(&self) -> String {
        unlisted_text(self.product, self.rule, self.version)
    }

    /// The type designator its image carries (`RH-20`).
    #[must_use]
    pub fn designator(&self) -> &'static str {
        self.pairing
            .designator(ImageRole::Mcu)
            .unwrap_or(self.product.designator)
    }

    /// Its model as a recipe's title names it (`6220`).
    #[must_use]
    pub fn model(&self) -> &'static str {
        self.product
            .names
            .first()
            .map_or(self.product.designator, |n| n.trim_start_matches("Nokia "))
    }

    /// The product's reference variant's pack ids for its procedure: the language pack's letter and the content's id
    /// (`g`, `g`).
    #[must_use]
    pub fn reference_ids(&self) -> Option<(&'static str, &'static str)> {
        crate::recipe::reference_packs(self.product, self.rule.procedure)
    }

    /// The entry of its package's table `entries` that is the product's reference variant: the one whose rows hold the
    /// product's reference code (with no pins, by the code alone).
    #[must_use]
    pub fn reference_entry(&self, entries: &[PackageVariant]) -> Option<usize> {
        let code = self.product.reference_variant.and_then(|v| v.code.value())?;
        entries.iter().position(|e| e.codes().any(|c| c == code))
    }

    /// The name its recipe gives the product file, the key's `pm` that the person's file is given under: the name the
    /// product's builds' pins give it (`ngfxe_catalogue::support::pinned_product_file`), else the slug's (`rh37.pm`).
    /// Where the pins name none, its row of the table ([`Unlisted::support`]) describes the file instead
    /// (`the RH-37 product file (.pm)`).
    #[must_use]
    pub fn pm_name(&self) -> String {
        pinned_product_file(self.product)
            .map_or_else(|| format!("{}.pm", ids::slug(self.product.designator)), str::to_owned)
    }

    /// Its model's row of the factory's table with this build alone, `package` named as the installer
    /// (`ngfxe_catalogue::support::unlisted_model`). Where its lay takes no product file, the row names none, and its
    /// image has the build's id.
    #[must_use]
    pub fn support(&self, package: &str) -> Option<ModelSupport> {
        let mut row = unlisted_model(
            &CATALOGUE,
            self.product,
            self.pairing,
            self.version,
            self.digest_start(),
            package,
        )?;
        if !self.takes_product_file() {
            for b in &mut row.builds {
                b.files.retain(|f| f.role != FileRole::ProductFile);
                for d in &mut b.dies {
                    d.id.clone_from(&b.build);
                    // a rule with no source stated reads as laid from one
                    d.product_file = false;
                }
            }
        }
        Some(row)
    }

    /// Whether its lay takes a product file ([`crate::recipe::takes_product_file`]). Not that of a product whose
    /// registered builds are laid without one and whose rule states no source (the 6230's): this one is laid as they are.
    fn takes_product_file(&self) -> bool {
        let stated = self.rule.pm_sources.value().is_some() || pinned_product_file(self.product).is_some();
        stated && crate::recipe::takes_product_file(self.rule.procedure)
    }

    /// The board the catalogue resolves its identity to, and what runs that board's DSP while the factory boots its die
    /// (the pairing's rule; no registered build overrides it).
    ///
    /// # Errors
    /// No board resolves, or the board's slots default to different implementations, which one session cannot run.
    pub fn machine(&self) -> Result<(&'static Board, DspChoice), String> {
        let firmware = self.firmware();
        // an engine's version says nothing of the modem's image, by which a board is told
        let by_engine = ngfxe_catalogue::engine::is_by_engine(self.rule);
        let identity = FirmwareIdentity {
            product: Some(self.designator()),
            version: (!by_engine).then_some(firmware.as_str()),
            product_type: Some(self.product.designator),
            // a main image no build is keyed by is none of them, whatever its version
            key: self.digest_start(),
        };
        let resolved = CATALOGUE.resolve(&identity, None).map_err(|r| r.why)?;
        let dsp = factory_dsp(resolved.board, None, self.pairing).ok_or_else(|| {
            format!(
                "{}: board {}'s DSP slots default to different implementations, which one session cannot run",
                self.id(),
                resolved.board.id
            )
        })?;
        Ok((resolved.board, dsp))
    }

    /// A recipe's title: `6220 RH-20, MCU 05.15 · Euro G (untested version)`, laid without a product file
    /// `… MCU 05.15 (no product file) · …`.
    fn title(&self, bare: bool, variant: Option<&Variant>) -> String {
        format!(
            "{} {}, MCU {}{} · {} (untested version)",
            self.model(),
            self.designator(),
            self.firmware(),
            if bare { " (no product file)" } else { "" },
            variant.map_or_else(|| String::from("its reference variant"), Variant::name)
        )
    }

    /// The flash loader that writes the files of the application engine of the variant `v`, where the phone has one: taken
    /// from another phone's package as its registered builds' is, else a file beside the modem's image `mcu`.
    fn loader(&self, mcu: &str, v: &Variant) -> Option<Box<Loader>> {
        let pin = self.rule.loader.as_ref()?.value()?;
        let apart = ngfxe_catalogue::support::loader_apart(self.product, self.rule).is_some();
        let installer = pin.packages.first().filter(|_| apart).map_or(mcu, |p| p.name);
        Some(Box::new(Loader {
            installer: String::from(installer),
            pin,
            files: v.engine(),
        }))
    }

    /// The recipe of its die of the variant `v`, laid from the members `m` and a product file ([`bare`] lays it without
    /// one); where its lay takes none, from the members and the records its rule makes. Where `reference`, `v` is the
    /// product's reference variant and the die id is the build's; else the die id carries `v`'s slug.
    ///
    /// # Errors
    /// No board resolves, or a variant other than the reference has neither a product code nor a letter.
    pub fn recipe(&self, m: Members, v: Variant, reference: bool) -> Result<BuildRecipe, String> {
        let (board, dsp) = self.machine()?;
        let with_file = self.takes_product_file();
        let slug = if reference {
            None
        } else {
            Some(
                v.slug()
                    .ok_or_else(|| format!("{}: a variant with neither a product code nor a letter", self.id()))?,
            )
        };
        Ok(BuildRecipe {
            build: ids::variant_die_id(&self.id(), slug.as_deref(), PmSource::ProductFile),
            title: self.title(false, Some(&v)),
            product: String::from(self.designator()),
            firmware: self.firmware(),
            installer: m.installer,
            variant_installer: None,
            loader: self.loader(&m.mcu, &v),
            dpc: m.dpc,
            mcu: m.mcu,
            corpus_mcu: None,
            ucp: m.ucp,
            ppm: m.ppm,
            nai: m.nai,
            pm: with_file.then(|| self.pm_name()),
            sw_type: self.rule.sw_type,
            made: if with_file {
                &[]
            } else {
                self.rule.made.value().unwrap_or_default()
            },
            // ngfxe's own settings: the rule's, where it states what a version not measured takes
            settings: self.rule.settings.as_ref().and_then(Fact::value).unwrap_or_default(),
            first_start: self.rule.first_keys(),
            first_desk: self.rule.first_desk(),
            switches_off: self.rule.first_start_switches_off(),
            first_use: self.rule.first_use(),
            trust: Trust::Unverified,
            board,
            dsp,
            procedure: self.rule.procedure,
            variant: Some(v),
        })
    }
}

/// Why this build of ngfxe does not make the die `id` of a build no product lists (`crate::recipe::runs_here`'s
/// refusal: its factory boots the DSP's own code, which the web's factory module leaves out); `None` where it does, or
/// where `id` is no such build's. The browser's factory worker loads the factory's LLE module for a build so refused.
#[must_use]
pub fn refusal(id: &str) -> Option<String> {
    let u = Unlisted::by_id(ids::read_die_id(id).build)?;
    let probe = Variant {
        code: None,
        group: None,
        letter: None,
        languages: Vec::new(),
        mcu: None,
        core: None,
        ppm: String::new(),
        content: String::new(),
        nai: None,
    };
    let m = Members {
        installer: String::new(),
        dpc: None,
        mcu: String::new(),
        ucp: String::new(),
        ppm: String::new(),
        nai: None,
    };
    let r = u.recipe(m, probe, true).ok()?;
    crate::recipe::runs_here(&r).err()
}

/// The version a build id's fragment spells: the dotted form whole (`5.0509.0`), else the `MM.mm` form's (`0515` →
/// 5.15), the split whose numbers spell it back.
fn version_of_fragment(fragment: &str) -> Option<SwVersion> {
    SwVersion::parse_dotted(fragment).or_else(|| {
        (1..fragment.len()).find_map(|i| {
            let major: u16 = fragment.get(..i)?.parse().ok()?;
            let minor: u16 = fragment.get(i..)?.parse().ok()?;
            let v = SwVersion::MajorMinor { major, minor };
            (v.id_fragment().to_string() == fragment).then_some(v)
        })
    })
}

/// The recipe `r` of a build no product lists, laid without a product file: the same die id with `-bare`
/// (`rh20-v0515-bare`, `rh20-v0515-0510960-bare`) and the records the product's rule makes.
///
/// # Errors
/// `r` is no such build's, or its product's rule does not lay a die without a product file.
pub fn bare(r: &BuildRecipe) -> Result<BuildRecipe, String> {
    let d = ids::read_die_id(&r.build);
    let u = Unlisted::by_id(d.build).ok_or_else(|| no_build(&r.build))?;
    if r.pm.is_none() {
        return Ok(r.clone());
    }
    if !u.rule.lays_from(PmSource::Bare) {
        return Err(format!(
            "{} needs its product file: this phone is not known to start without one",
            u.designator()
        ));
    }
    Ok(BuildRecipe {
        build: ids::variant_die_id(d.build, d.variant, PmSource::Bare),
        title: u.title(true, r.variant.as_ref()),
        pm: None,
        corpus_mcu: None,
        made: u.rule.made.value().unwrap_or_default(),
        ..r.clone()
    })
}

/// A package of a modelled product as its manifests say: the product, its pairing, the MCU version the product-type
/// INI states (else a main image of an early package's), and the files it flashes. A package of several main images is
/// one of these for each.
pub(crate) struct PackageOf {
    pub(crate) product: &'static Product,
    pub(crate) pairing: &'static FirmwarePairing,
    pub(crate) version: SwVersion,
    /// The start of its main image's digest, where it is another main image of a version ([`Unlisted::digest`]).
    pub(crate) digest: Option<DigestStart>,
    pub(crate) files: FlashFiles,
}

impl PackageOf {
    /// The build no product lists it is of; `None` for a registered build's.
    fn unlisted(&self) -> Option<Unlisted> {
        match self.digest {
            None => Unlisted::new(self.product, self.pairing, self.version),
            Some(d) => Unlisted::another(self.product, self.pairing, self.version, d),
        }
    }
}

/// What `product`'s package is read by where it holds no product-type file: as its procedure says
/// ([`crate::procedure::Procedure::without_type_file`]); for a procedure this factory does not lay, not (no table).
fn without_type_file(product: &Product) -> WithoutTypeFile {
    product
        .pairings
        .iter()
        .filter_map(|f| f.package)
        .filter_map(|rule| crate::procedure::procedure(rule.procedure))
        .map(|p| p.without_type_file)
        .find(|w| *w != WithoutTypeFile::Nothing)
        .unwrap_or(WithoutTypeFile::Nothing)
}

/// Where `product`'s files lie in the package `root`: at its top where the product-type file is there, else in the
/// folder that file (or the `.dpc` it is a member of) lies in ([`ngfxe_fw_facade::package::product_folder_or`]): a package
/// may keep the product's files in a folder of its installation set, beside the installer's own.
///
/// # Errors
/// What walking the package fails with.
pub(crate) fn files_at(s: &Session, root: NodeId, product: &Product, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
    let type_file = ngfxe_fw_facade::package::type_file_name(product.designator);
    let top = ngfxe_fw_facade::package::top_level(s, root, ctx)?;
    if top.iter().any(|(n, _)| n.eq_ignore_ascii_case(&type_file)) {
        return Ok(root);
    }
    let without = without_type_file(product);
    let folder = ngfxe_fw_facade::package::product_folder_or(s, root, product.designator, without, ctx)?;
    Ok(folder.unwrap_or(root))
}

/// The main images the package of `product` at `at` flashes, by name: each one its product codes lay (they may lay
/// several: a WD2 package's INI names none itself, and the 6610i's 8.0 lays two versions \[C:fw\]), else the one `files`
/// names.
fn main_images(s: &Session, at: NodeId, product: &Product, files: &FlashFiles, ctx: &OpCtx<'_>) -> Vec<String> {
    let without = without_type_file(product);
    let laid = ngfxe_fw_facade::package::main_images_or(s, at, product.designator, without, ctx).unwrap_or_default();
    if laid.is_empty() {
        files.mcu.iter().cloned().collect()
    } else {
        laid
    }
}

/// The version a package's main image `name` states itself, decrypted, and its SHA-256.
fn image_facts(
    s: &Session,
    at: NodeId,
    product: &Product,
    name: &str,
    ctx: &OpCtx<'_>,
) -> Option<(SwVersion, Option<String>)> {
    let file = ngfxe_fw_facade::package::find(s, at, name, ctx).ok()?;
    let bytes = ngfxe_fw_facade::package::bytes(s, file).ok()?;
    let set = Set::open(vec![(name.to_owned(), bytes)]).ok()?;
    set.members.into_iter().find_map(|m| match m.what {
        What::MainImage(i) if i.product.as_deref().is_some_and(|d| answers(product, d)) => {
            Some((version_spelled(i.version.as_deref()?)?, i.key))
        }
        _ => None,
    })
}

/// The registered build of `product`'s version `version` with the files it is laid from, where there is one.
fn registered(product: &'static Product, version: SwVersion) -> Option<&'static Build> {
    let of = |b: &&Build| b.pins.is_some() && b.mcu_version() == Some(version);
    product.shared_builds().find(of)
}

/// The packages of the catalogue's products that `root`'s installation set holds: for each product whose pairing reads a
/// Data Package, the product-type INI of the product's own designator (`Product.designator`; a build's image may spell
/// another type's) and the MCU version it states, or, where it states none or the product codes lay several main images,
/// each version those images state. `code` is the product code whose files to name. None where `root` holds no
/// installation set: loose files, and an archive of them, are read as a set of files ([`crate::set`]).
pub(crate) fn packages_of(s: &Session, root: NodeId, code: Option<&str>) -> Vec<PackageOf> {
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let mut out = Vec::new();
    if ngfxe_fw_facade::package::top_level(s, root, &ctx).is_ok_and(|top| top.is_empty()) {
        return out;
    }
    // a phone with an application engine has its packages read another way (`crate::personal`'s engine part)
    let read_here = |r: &PackageRule| reads_data_package(r) && !ngfxe_catalogue::engine::is_by_engine(r);
    for product in CATALOGUE.products() {
        // its pairing that reads a Data Package (a product has one)
        let Some(pairing) = product
            .pairings
            .iter()
            .find(|f| f.package.is_some_and(read_here) && f.designator(ImageRole::Mcu).is_some())
        else {
            continue;
        };
        let Ok(at) = files_at(s, root, product, &ctx) else {
            continue;
        };
        let without = without_type_file(product);
        let Ok(files) = ngfxe_fw_facade::package::flash_set_or(s, at, product.designator, code, without, &ctx) else {
            continue;
        };
        let of = |version, digest, files| PackageOf {
            product,
            pairing,
            version,
            digest,
            files,
        };
        let mains = main_images(s, at, product, &files, &ctx);
        let stated = files.version.as_deref().and_then(version_spelled);
        // the only one, of a version no build registers, or named as the registered build's is
        let plain = |v: SwVersion| {
            let Some(b) = registered(product, v) else { return true };
            let own = b.pins.and_then(|p| p.member(ImageRole::Mcu));
            let named = mains.first().zip(own);
            named.is_none_or(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if let Some(version) = stated.filter(|v| mains.len() <= 1 && plain(*v)) {
            let mcu = files.mcu.clone().or_else(|| mains.into_iter().next());
            out.push(of(version, None, FlashFiles { mcu, ..files }));
            continue;
        }
        let mut seen: Vec<(SwVersion, Option<String>)> = Vec::new();
        for mcu in mains {
            let Some(facts) = image_facts(s, at, product, &mcu, &ctx).filter(|f| !seen.contains(f)) else {
                continue;
            };
            let (version, key) = facts.clone();
            let keyed = key.as_deref().is_some_and(|k| !CATALOGUE.builds_keyed(k).is_empty());
            // a registered version's other image, or a second one of a version: known by its digest too
            let apart = !keyed && (registered(product, version).is_some() || seen.iter().any(|(v, _)| *v == version));
            let digest = key.as_deref().filter(|_| apart).and_then(start_of);
            if apart && digest.is_none() {
                continue;
            }
            seen.push(facts);
            let mcu = Some(mcu);
            out.push(of(version, digest, FlashFiles { mcu, ..files.clone() }));
        }
    }
    out
}

/// Whether the factory reads a package of `r`'s form. A new form fails to compile here until the factory says whether
/// it builds from it.
fn reads_data_package(r: &PackageRule) -> bool {
    match r.form {
        PackageForm::DataPackage => true,
    }
}

/// Whether `a` and `b` name one product type, by slug (`RH-20`, `RH_20` and `rh20` are one).
pub(crate) fn same_type(a: &str, b: &str) -> bool {
    ids::slug(a) == ids::slug(b)
}

/// Whether the type designator `spelled`, as a file states it, names `p`: its designator or an alias as written, or its
/// designator by slug ([`same_type`]).
pub(crate) fn answers(p: &Product, spelled: &str) -> bool {
    p.answers_to(spelled) || same_type(p.designator, spelled)
}

/// Whether `spelled` (a product code INI's `ProductType`) names `product`'s designator or an alias, by slug.
fn names_product(product: &Product, spelled: &str) -> bool {
    let want = ids::slug(spelled);
    core::iter::once(product.designator)
        .chain(product.aliases.iter().map(|a| a.designator))
        .any(|d| ids::slug(d) == want)
}

/// The package of `packages` (the installer `name`'s, read for the product code `code`) to build from: the only one
/// found, else the one the code's INI names (never the first). `Err`: none, or several the code does not choose among.
pub(crate) fn one_package(name: &str, code: Option<&str>, packages: Vec<PackageOf>) -> Result<PackageOf, String> {
    if packages.len() <= 1 {
        return packages
            .into_iter()
            .next()
            .ok_or_else(|| format!("{name} is not a Data Package of a product this ngfxe models"));
    }
    let products: Vec<&str> = packages.iter().map(|p| p.product.designator).collect();
    let Some(code) = code else {
        return Err(format!(
            "{name} holds the packages of {}: which phone it builds is the product file's code to say, so add the \
             product file",
            products.join(" and ")
        ));
    };
    let mut named: Vec<PackageOf> = packages
        .into_iter()
        .filter(|p| {
            p.files
                .product_type
                .as_deref()
                .is_some_and(|t| names_product(p.product, t))
        })
        .collect();
    match named.len() {
        1 => Ok(named.remove(0)),
        _ => Err(format!(
            "{name} holds the packages of {}, and the product file's code {code} names {} of them: which phone it \
             builds is not known",
            products.join(" and "),
            if named.is_empty() { "none" } else { "more than one" }
        )),
    }
}

/// The builds no product lists whose packages the installer `bytes` holds (its product-type INIs, each with its main
/// image named), in the catalogue's order of products.
#[must_use]
pub fn in_installer(name: &str, bytes: &[u8]) -> Vec<Unlisted> {
    open_package(name, bytes).map_or_else(|_| Vec::new(), |(s, root)| in_package(&s, root))
}

/// [`in_installer`]'s builds of the installer opened as `root` of `s`.
pub(crate) fn in_package(s: &Session, root: NodeId) -> Vec<Unlisted> {
    let with_main = packages_of(s, root, None).into_iter().filter(|p| p.files.mcu.is_some());
    with_main.filter_map(|p| p.unlisted()).collect()
}

/// Why there is no build `id` (a die id) here.
pub(crate) fn no_build(id: &str) -> String {
    format!("{id}: not a firmware this ngfxe builds")
}

/// The package `bytes` named `name`, read for the build no product lists `id`: the build, its package and its table of
/// variants (of an early package, the entries that lay the build's own main image: one may hold other versions' too).
///
/// # Errors
/// No such build, a package of several products that a product file's code `code` does not choose among, or a table
/// that does not read.
pub(crate) fn table(
    name: &str,
    bytes: &[u8],
    id: &str,
    code: Option<&str>,
) -> Result<(Unlisted, PackageOf, Vec<PackageVariant>), String> {
    let (s, root) = open_package(name, bytes)?;
    let packages: Vec<PackageOf> = packages_of(&s, root, code)
        .into_iter()
        .filter(|p| p.unlisted().is_some_and(|u| u.id() == id))
        .collect();
    let p = one_package(name, code, packages)?;
    let u = p
        .unlisted()
        .ok_or_else(|| format!("{name}: not a version no build registers"))?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let without = without_type_file(u.product);
    let mut entries = files_at(&s, root, u.product, &ctx)
        .and_then(|at| ngfxe_fw_facade::package::variants_or(&s, at, u.product.designator, without, &ctx))
        .map_err(|e| format!("{name}: its table of variants: {e}"))?;
    if p.files.mcu.is_some() {
        entries.retain(|e| e.mcu == p.files.mcu);
    }
    Ok((u, p, entries))
}

/// The recipe of `id` (a build no product lists, `rh20-v0515`) from its installer `bytes` named `name`, laid from a
/// product file ([`bare`] lays it without one): the variant `variant` names (`crate::variant::pick`), else the
/// product's reference variant's entry. The product file's bytes `pm`, where given, choose the product only where the
/// package holds several products'.
///
/// # Errors
/// The package is not of that build, its table has no entry of the reference variant (a person then chooses), the name
/// fits no entry or several, or the entry lacks a pack.
pub fn from_installer(
    name: &str,
    bytes: &[u8],
    id: &str,
    pm: Option<&[u8]>,
    variant: Option<&str>,
) -> Result<BuildRecipe, String> {
    let code = pm.and_then(|b| ngfxe_fw_facade::pm::product_code(&ngfxe_fw_facade::pm::read(b)));
    let (u, p, entries) = table(name, bytes, id, code.as_deref())?;
    let reference = u.reference_entry(&entries);
    let i = match variant {
        Some(w) => crate::variant::pick(&entries, w)?,
        None => default_entry(u.product, reference, &entries)
            .ok_or_else(|| format!("{name}: its table of variants names none whose files it holds"))?,
    };
    let e = entries.get(i).ok_or_else(|| format!("{name}: entry {i}"))?;
    let nai = crate::variant::nai_of_entry(name, &u.id(), e)?;
    let v = Variant::of_entry(e).ok_or_else(|| format!("{}: that variant lacks a pack in {name}", u.id()))?;
    let m = Members {
        installer: String::from(name),
        dpc: e.container.clone().or_else(|| p.files.container.clone()),
        mcu: e
            .mcu
            .clone()
            .or_else(|| p.files.mcu.clone())
            .ok_or_else(|| format!("{name} holds no main image of {}", u.id()))?,
        ucp: v.content.clone(),
        ppm: v.ppm.clone(),
        nai,
    };
    u.recipe(m, v, Some(i) == reference)
}

/// The builds no product lists that a content's name `name` names by the version it carries (`rh2040_05.15.ucp_e`):
/// the start its product's registered content members share (`rh2040_`), then a version none of its builds is. A
/// content given loose without its main image is still matched to its build.
#[must_use]
pub fn content_builds(name: &str) -> Vec<String> {
    let content = |pins: &BuildPins| {
        pins.member(ImageRole::Ucp)
            .or_else(|| pins.member(ImageRole::ContentImage))
    };
    versions_named(name, content).into_iter().map(|(id, _)| id).collect()
}

/// The builds no product lists that a language pack's name `name` names by the version it carries, as
/// [`content_builds`] does for a content's, each with what follows the version: the pack's letter
/// (`nhm75506.04e` -> `e`).
#[must_use]
pub(crate) fn language_builds(name: &str) -> Vec<(String, String)> {
    versions_named(name, |pins| pins.member(ImageRole::Ppm))
}

/// The builds no product lists that the flash file name `name` names: the start the members `member` gives of a
/// product's registered builds share, then a version none of its builds is. Each by its id, with the rest of the name.
fn versions_named(name: &str, member: impl Fn(&BuildPins) -> Option<&'static str>) -> Vec<(String, String)> {
    let lower = name.to_ascii_lowercase();
    let mut out: Vec<(String, String)> = Vec::new();
    for p in CATALOGUE.products() {
        let prefixes = p.builds.iter().filter_map(|b| {
            let firmware = version_text(b.mcu_version()?);
            let m = member(b.pins?)?.to_ascii_lowercase();
            m.find(&firmware).and_then(|i| m.get(..i).map(str::to_owned))
        });
        for prefix in prefixes {
            let Some(rest) = lower.strip_prefix(prefix.as_str()).filter(|_| !prefix.is_empty()) else {
                continue;
            };
            let spelled: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let Some(v) = version_spelled(spelled.trim_end_matches('.')) else {
                continue;
            };
            let Some(u) = p.pairings.iter().find_map(|f| Unlisted::new(p, f, v)) else {
                continue;
            };
            if !out.iter().any(|(id, _)| *id == u.id()) {
                out.push((u.id(), rest.get(spelled.len()..).unwrap_or_default().to_owned()));
            }
        }
    }
    out
}

/// Whether the factory builds firmware of the phone `designator` names (`RH-20`): a product answering to it with a
/// pairing that reads a Data Package and a board this build models ([`Unlisted::new`]). [`why_not`] explains any other.
#[must_use]
pub fn models(designator: &str) -> bool {
    CATALOGUE.products().any(|p| {
        answers(p, designator)
            && p.pairings.iter().any(|f| f.package.is_some_and(reads_data_package))
            && p.boards.iter().any(|b| CATALOGUE.modelled(b).is_ok())
    })
}

/// Why the factory builds no firmware of the phone software a file states (the type designator `designator`, `RH-99`,
/// and its version `version`, `3.10`, where stated): a phone with no modelled board, a product whose pairings read no
/// package, or a registered version whose main image is not that build's.
#[must_use]
pub fn why_not(designator: &str, version: Option<&str>) -> String {
    let v = version
        .map(|x| version_spelled(x).map_or_else(|| x.to_owned(), version_text))
        .map_or_else(String::new, |x| format!(" V {x}"));
    let Some(p) = CATALOGUE.products().find(|p| answers(p, designator)) else {
        return of_no_product(designator, &v);
    };
    let model = p
        .names
        .first()
        .map_or_else(|| p.designator.to_owned(), |n| format!("{n} ({})", p.designator));
    if let Some(why) = p
        .boards
        .iter()
        .map(|b| CATALOGUE.modelled(b))
        .find_map(Result::err)
        .filter(|_| !p.boards.iter().any(|b| CATALOGUE.modelled(b).is_ok()))
    {
        return format!("the {model}{v}: ngfxe models no board of this phone ({why}), so its firmware is not built");
    }
    if !p.pairings.iter().any(|f| f.package.is_some()) {
        return format!("the {model}{v}: ngfxe does not build this phone's firmware from a package");
    }
    format!(
        "the {model}{v}: not the build of that version this ngfxe knows (its main image is another), so it is not \
         built"
    )
}

/// The product this build models of the phone whose type `designator` is, where that type is no product's. One phone was
/// often sold as several types, each for its countries' radio bands: the same name, or the name with a `b` after it.
pub(crate) fn another_type(designator: &str) -> Option<&'static Product> {
    let names = ngfxe_fw_facade::identify::names_of_type(designator);
    // the product's own model, `Nokia 3220`: a second name of a product may be another phone's too
    let same = |p: &&Product| {
        let model = p
            .names
            .first()
            .and_then(|n| n.strip_prefix("Nokia ")?.split(' ').next());
        let theirs = names
            .iter()
            .any(|m| Some(*m) == model || (m.strip_suffix('b').is_some() && m.strip_suffix('b') == model));
        theirs && models(p.designator)
    };
    let any = CATALOGUE.products().any(|p| answers(p, designator));
    (!any).then(|| CATALOGUE.products().find(same)).flatten()
}

/// [`why_not`]'s words for the type `designator`, no product's: the phone by its name where the tools know it, and the
/// type of the same phone this build models, where it models one ([`another_type`]).
fn of_no_product(designator: &str, v: &str) -> String {
    let phone = ngfxe_fw_facade::identify::names_of_type(designator)
        .first()
        .map_or_else(|| designator.to_owned(), |n| format!("Nokia {n} ({designator})"));
    match another_type(designator) {
        Some(p) => format!(
            "the {phone}{v}. ngfxe has another type of this phone, the {}.",
            p.designator
        ),
        None => format!("the {phone}{v}, a phone ngfxe doesn't have"),
    }
}

/// The product type the package opened as `root` of `s` states, with its version where it states one: what a refusal
/// names for a product the factory finds no package of.
pub(crate) fn product_stated(s: &Session, root: NodeId) -> Option<(String, Option<String>)> {
    let d = DefaultCtx::default();
    ngfxe_fw_facade::package::type_stated(s, root, &d.ctx()).ok()?
}

/// The types of a modelled phone that are no product here, by the tools' own table: what the tests refuse in words.
#[cfg(test)]
pub(crate) fn other_types() -> Vec<String> {
    let of = |line: &str| (1..=130).map(|n| format!("{line}-{n}")).collect::<Vec<_>>();
    ["RH", "RM", "NPL", "NHL", "NHM", "NEM"]
        .into_iter()
        .flat_map(of)
        .filter(|one| another_type(one).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use ngfxe_desc::{MadePayload, MadeRecord};

    use super::*;

    /// Every version of a phone this build models is built, whatever its number, a phone with an application engine too;
    /// and an id of no product's is none.
    #[test]
    fn any_version_of_a_modelled_phone_is_built() {
        for p in CATALOGUE.products() {
            let any = SwVersion::MajorMinor { major: 99, minor: 98 };
            let id = ids::build_id(p.designator, any);
            let built = CATALOGUE
                .pairings_of(p.designator)
                .iter()
                .any(|(q, f)| Unlisted::new(q, f, any).is_some());
            assert_eq!(Unlisted::by_id(&id).is_some(), built, "{id}");
        }
        assert_eq!(no_build("zz99-v0100"), "zz99-v0100: not a firmware this ngfxe builds");
    }

    /// Whether a flash loader writes `p`'s memory.
    fn written_by_loader(p: &Product) -> bool {
        p.pairings.iter().any(|f| f.package.is_some_and(|r| r.loader.is_some()))
    }

    /// A phone with an application engine is built of every version, named by its engine's: another is known by its id,
    /// never by what its modem's image states, its loader with it; a registered build's engine's is that build and no
    /// second one, nor is its modem's.
    #[test]
    fn a_phone_with_an_application_engine_is_known_by_its_engines_version() {
        let written: Vec<_> = CATALOGUE.products().filter(|p| written_by_loader(p)).collect();
        // those are the phones with an application engine's files in a build, and no other
        let engine = |p: &&Product| {
            let mut pins = p.builds.iter().filter_map(|b| b.pins);
            pins.any(|x| x.members_of(ImageRole::Ape).next().is_some())
        };
        let engines = CATALOGUE.products().filter(engine).map(|p| p.designator);
        assert!(written.iter().map(|p| p.designator).eq(engines));
        for p in written {
            for other in ["9.98", "9.98.9"] {
                let v = version_spelled(other).unwrap_or_else(|| panic!("{other}: a version"));
                assert!(Unlisted::of(p.designator, v).is_none(), "{}", p.designator);
                let id = ids::build_id(p.designator, v);
                let u = Unlisted::by_id(&id).unwrap_or_else(|| panic!("{id}: a build"));
                assert!(core::ptr::eq(u.product, p) && u.version == v, "{id}");
                let text = ngfxe_catalogue::engine::text_of(p, v);
                assert_eq!(u.firmware(), text, "{id}");
            }
            for b in p.builds {
                assert!(Unlisted::by_id(b.id).is_none(), "{}: registered", b.id);
                let engine = b.identity.engine().and_then(ngfxe_catalogue::engine::version_of);
                let engine = engine.unwrap_or_else(|| panic!("{}: its engine's version", b.id));
                let id = ids::build_id(p.designator, engine);
                assert!(Unlisted::by_id(&id).is_none(), "{id}: {} by its engine's version", b.id);
                let found = ngfxe_catalogue::engine::registered(p, engine).map(|x| x.id);
                assert_eq!(found, Some(b.id));
            }
        }
    }

    /// A version no build registers, of a modelled product, reads back the same from its id and from what its files
    /// state; a registered version and an id of no product's are not one.
    #[test]
    fn a_version_no_build_registers_is_known_by_its_id_and_its_facts() {
        let mut n = 0;
        let mut unpinned = 0;
        for p in CATALOGUE.products() {
            let v = SwVersion::MajorMinor { major: 99, minor: 98 };
            let Some(u) = p.pairings.iter().find_map(|f| Unlisted::new(p, f, v)) else {
                continue;
            };
            n += 1;
            let id = u.id();
            assert_eq!(id, ids::build_id(p.designator, v));
            let by = Unlisted::by_id(&id).unwrap_or_else(|| panic!("{id}: read back"));
            assert!(core::ptr::eq(by.product, p), "{id}");
            assert_eq!(by.version, v);
            assert_eq!(u.firmware(), "99.98");
            // but of a phone with an application engine, whose modem's image does not tell its version
            let of = Unlisted::of(u.designator(), v).map(|of| of.id());
            assert_eq!(
                of,
                (!written_by_loader(p)).then_some(id.clone()),
                "{id}: by its designator"
            );
            // its row of the table, an untested version; a lay that takes no product file names none, and its image has
            // the build's id
            let row = u.support("mine.exe").unwrap_or_else(|| panic!("{id}: its row"));
            assert_eq!(row.builds.first().map(|b| b.build.as_str()), Some(id.as_str()));
            // the product file: the pins' name in the row and the recipe alike; where they name none, the row describes
            // it and the recipe keys it by the product's slug
            let shown = row
                .builds
                .first()
                .and_then(|b| b.files.iter().find(|f| f.role == FileRole::ProductFile))
                .map(|f| f.name.clone());
            if !u.takes_product_file() {
                assert_eq!(shown, None, "{id}");
                let dies: Vec<_> = row.builds.iter().flat_map(|b| &b.dies).collect();
                assert!(dies.iter().all(|d| d.id == id && !d.product_file), "{id}");
                continue;
            }
            match pinned_product_file(p) {
                Some(name) => assert_eq!((shown.as_deref(), u.pm_name().as_str()), (Some(name), name)),
                None => {
                    unpinned += 1;
                    assert_eq!(
                        (shown, u.pm_name()),
                        (
                            Some(format!("the {} product file (.pm)", p.designator)),
                            format!("{}.pm", ids::slug(p.designator))
                        ),
                        "{id}"
                    );
                }
            }
            // a version registered with its files is its own build's; one registered by its name alone goes this way
            for b in p.builds {
                let Some(v) = b.mcu_version() else { continue };
                assert_eq!(Unlisted::new(p, u.pairing, v).is_none(), b.pins.is_some(), "{}", b.id);
                // and is read back from its id, as a person's choice names it
                if ids::build_id(p.designator, v) == b.id {
                    let by = Unlisted::by_id(b.id).map(|u| u.version);
                    assert_eq!(by, b.pins.is_none().then_some(v), "{}: by its id", b.id);
                }
            }
        }
        assert!(n >= 2, "the products a version no build registers is built of: {n}");
        assert!(unpinned >= 1, "a product whose builds pin no product file: {unpinned}");
        // another main image of a version, a registered one's too: known by its digest, read back from its id
        let key = "0123456789abcdef".repeat(4);
        for (p, b) in CATALOGUE.builds().filter(|(p, _)| !written_by_loader(p)) {
            let (Some(v), Some(d), Some(_)) = (b.mcu_version(), b.mcu_designator(), b.pins) else {
                continue;
            };
            let Some(u) = Unlisted::of_image(d, v, &key, false) else {
                continue;
            };
            let id = format!("{}-p01234567", ids::build_id(u.product.designator, v));
            assert_eq!(u.id(), id, "{}", b.id);
            let by = Unlisted::by_id(&id).unwrap_or_else(|| panic!("{id}: read back"));
            assert!(core::ptr::eq(by.product, u.product) && by.digest == u.digest, "{id}");
            let row = u.support("mine.exe").unwrap_or_else(|| panic!("{id}: its row"));
            assert_eq!(row.builds.first().map(|b| b.build.as_str()), Some(id.as_str()));
            assert!(Unlisted::of(p.designator, v).is_none(), "{id}: by its version alone");
        }
        // an id of no product's, a registered build's, a board's
        let (p, b) = CATALOGUE.builds().next().expect("a registered build");
        let board = p.boards.first().map(|x| x.id).unwrap_or_default();
        for id in [String::from("zz99-v0100"), String::from(b.id), String::from(board)] {
            assert!(Unlisted::by_id(&id).is_none(), "{id}");
        }
        assert_eq!(
            version_of_fragment("03110"),
            Some(SwVersion::MajorMinor { major: 3, minor: 110 })
        );
        assert_eq!(
            version_of_fragment("0515"),
            Some(SwVersion::MajorMinor { major: 5, minor: 15 })
        );
        for dotted in ["4.09.1", "5.53.0", "5.0509.0", "7.0642.0ch"] {
            let v = version_of_fragment(dotted).unwrap_or_else(|| panic!("{dotted}: a version"));
            assert_eq!(
                (Some(v), version_text(v).as_str()),
                (SwVersion::parse_dotted(dotted), dotted)
            );
        }
        assert_eq!(version_of_fragment("5.0509"), None, "neither form");
    }

    /// The same of a product whose builds' versions are dotted: another version, and its China build, a line of its
    /// own, are each known by their id and by what their files state, and named in full where they are refused. A bundle
    /// with no such product has none to hold; the procedure of the family that has them says they are there.
    #[test]
    fn a_dotted_version_no_build_registers_is_known_by_its_id_and_its_facts() {
        let dotted: Vec<(&'static Product, SwVersion)> = CATALOGUE
            .builds()
            .filter(|(p, _)| !written_by_loader(p))
            .filter_map(|(p, b)| Some((p, b.mcu_version()?)))
            .filter(|(_, v)| matches!(v, SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. }))
            .collect();
        for (p, registered) in dotted {
            let unlisted: &[&str] = if matches!(registered, SwVersion::ShortDotted { .. }) {
                &["9.09.9", "9.98.9"]
            } else {
                &["9.0998.9", "9.0998.9ch"]
            };
            for &spelled in unlisted {
                let v = SwVersion::parse_dotted(spelled).expect("the dotted form");
                let u = Unlisted::of(p.designator, v).unwrap_or_else(|| panic!("{}: {spelled}", p.designator));
                assert!(core::ptr::eq(u.product, p) && u.version == v, "{spelled}");
                let id = format!("{}-v{spelled}", ids::slug(p.designator));
                assert_eq!((u.id(), u.firmware()), (id.clone(), spelled.to_owned()));
                let by = Unlisted::by_id(&id).unwrap_or_else(|| panic!("{id}: read back"));
                assert!(core::ptr::eq(by.product, p) && by.version == v, "{id}");
                assert!(
                    Unlisted::by_id(&id.to_ascii_uppercase()).is_none(),
                    "an id is lower case"
                );
                assert!(why_not(p.designator, Some(&spelled.to_ascii_uppercase())).contains(spelled));
            }
            assert!(Unlisted::of(p.designator, registered).is_none(), "a registered version");
        }
    }

    /// Its recipe: the rule's procedure, unverified, from a product file with no records made, its die id the build's
    /// for the reference variant and with the slug for another; without a product file the same id with `-bare` and
    /// the rule's records, exactly where the rule lays one; a recipe always names its variant.
    #[test]
    fn its_recipe_is_its_rule_s_its_variant_named_and_unverified() {
        let mut n = 0;
        for p in CATALOGUE.products() {
            let v = SwVersion::MajorMinor { major: 99, minor: 98 };
            let Some(u) = p.pairings.iter().find_map(|f| Unlisted::new(p, f, v)) else {
                continue;
            };
            let Ok(_) = u.machine() else { continue };
            n += 1;
            let m = Members {
                installer: String::from("mine.exe"),
                dpc: None,
                mcu: String::from("main.000"),
                ucp: String::from("x.ucp_e"),
                ppm: String::from("x.e"),
                nai: None,
            };
            let var = Variant {
                code: Some(String::from("0599999")),
                group: Some(String::from("Euro Z")),
                letter: Some(String::from("E")),
                languages: vec![String::from("EN00")],
                mcu: None,
                core: None,
                ppm: String::from("x.e"),
                content: String::from("x.ucp_e"),
                nai: None,
            };
            let reference = u.recipe(m.clone(), var.clone(), true).expect("its recipe");
            let other = u.recipe(m, var.clone(), false).expect("another variant's");
            assert_eq!(reference.build, u.id());
            assert_eq!(other.build, format!("{}-0599999", u.id()));
            assert_eq!(
                (reference.trust.clone(), reference.procedure),
                (Trust::Unverified, u.rule.procedure)
            );
            assert_eq!(reference.variant.as_ref(), Some(&var), "the variant named");
            assert!(
                reference.title.ends_with("· Euro Z (untested version)"),
                "{}",
                reference.title
            );
            if !u.takes_product_file() {
                // one form only: no product file, the rule's records
                let records = u.rule.made.value().unwrap_or_default();
                assert_eq!((reference.pm.as_ref(), reference.made), (None, records));
                assert_eq!(bare(&other).ok().as_ref(), Some(&other));
                continue;
            }
            assert_eq!(reference.pm.as_deref(), Some(u.pm_name().as_str()));
            assert!(reference.made.is_empty(), "{}", u.id());
            match bare(&other) {
                Ok(b) => {
                    assert!(u.rule.lays_from(PmSource::Bare));
                    assert_eq!(b.build, format!("{}-0599999-bare", u.id()));
                    assert_eq!((b.pm.as_ref(), b.made), (None, u.rule.made.value().unwrap_or_default()));
                    assert!(b.title.contains("(no product file)"), "{}", b.title);
                    assert_eq!(bare(&b).ok().as_ref(), Some(&b), "already bare");
                }
                Err(e) => {
                    assert!(!u.rule.lays_from(PmSource::Bare));
                    assert!(e.contains("needs its product file"), "{e}");
                }
            }
        }
        assert!(n >= 2, "{n}");
    }

    /// ngfxe's own settings of a version no product lists are its package rule's, in every form of its recipe and in
    /// its key: a made-up set where a rule states it, none where a rule states none.
    #[test]
    fn its_own_settings_are_its_rule_s() {
        static MADE_UP: [MadeRecord; 2] = [
            MadeRecord {
                id: 7,
                sub: 1,
                payload: MadePayload::Words(&[0x0001, 0x0203]),
            },
            MadeRecord {
                id: 7,
                sub: 2,
                payload: MadePayload::Bytes(&[0xFF; 3]),
            },
        ];
        let v = SwVersion::MajorMinor { major: 99, minor: 98 };
        let mut n = 0;
        for p in CATALOGUE.products() {
            let Some(u) = p.pairings.iter().find_map(|f| Unlisted::new(p, f, v)) else {
                continue;
            };
            let Ok(_) = u.machine() else { continue };
            n += 1;
            let recipe = |settings| {
                let rule: &'static PackageRule = Box::leak(Box::new(PackageRule { settings, ..*u.rule }));
                let m = Members {
                    installer: String::from("mine.exe"),
                    dpc: None,
                    mcu: String::from("main.000"),
                    ucp: String::new(),
                    ppm: String::from("x.e"),
                    nai: None,
                };
                let var = Variant {
                    code: Some(String::from("0599999")),
                    group: None,
                    letter: Some(String::from("E")),
                    languages: Vec::new(),
                    mcu: None,
                    core: None,
                    ppm: String::from("x.e"),
                    content: String::new(),
                    nai: None,
                };
                Unlisted { rule, ..u }.recipe(m, var, true).expect("its recipe")
            };
            let (with, without) = (recipe(Some(Fact::u(&MADE_UP, "made up"))), recipe(None));
            assert_eq!((with.settings, without.settings), (&MADE_UP[..], &[][..]), "{}", u.id());
            assert_eq!(recipe(Some(Fact::Unknown("not measured"))), without, "{}", u.id());
            for (r, keyed) in [(&with, true), (&without, false)] {
                assert_eq!(r.key_fields().settings.is_some(), keyed, "{}", u.id());
                if let Ok(b) = bare(r) {
                    assert_eq!(b.settings, r.settings, "{}: laid without a product file", u.id());
                }
            }
            let rule = u.rule.settings.as_ref().and_then(Fact::value).unwrap_or_default();
            assert_eq!(recipe(u.rule.settings).settings, rule, "{}", u.id());
        }
        assert!(n >= 2, "{n}");
    }

    /// A refusal names what the files state and why: a phone no board models, a registered version whose image is
    /// not that build's.
    #[test]
    fn a_firmware_not_built_is_refused_in_words() {
        let w = why_not("ZZ-99", Some("3.10"));
        assert!(
            w.contains("ZZ-99") && w.contains("V 03.10") && w.contains("a phone ngfxe doesn't have"),
            "{w}"
        );
        // a phone's type for other countries names the type there is, a modelled one
        let others = other_types();
        assert!(others.len() >= 2, "{others:?}");
        for one in &others {
            let w = why_not(one, Some("3.10"));
            let name = ngfxe_fw_facade::identify::names_of_type(one).first().expect("its name");
            let there = w
                .strip_prefix(&format!(
                    "the Nokia {name} ({one}) V 03.10. ngfxe has another type of this phone, the "
                ))
                .and_then(|w| w.strip_suffix('.'));
            assert!(there.is_some_and(models), "{w}");
        }
        let reg = CATALOGUE
            .builds()
            .find(|(_, b)| b.pins.is_some())
            .map(|(p, _)| p.designator)
            .unwrap_or_default();
        let w = why_not(reg, Some("6.34"));
        assert!(w.contains("not the build of that version"), "{w}");
    }

    /// A package holding two products' files is the one its product code's INI names (by slug), never the first; with
    /// no code naming one it is refused, and with no product file the refusal asks for it. Over the catalogue's first
    /// two products that read a Data Package.
    #[test]
    fn a_package_of_two_products_is_the_one_its_code_names() {
        let read: Vec<(&'static Product, &'static FirmwarePairing)> = CATALOGUE
            .products()
            .filter_map(|p| p.pairings.iter().find(|f| f.package.is_some()).map(|f| (p, f)))
            .take(2)
            .collect();
        let [(a, fa), (b, fb)] = read[..] else {
            panic!("two products read a Data Package");
        };
        let of = |product: &'static Product, pairing: &'static FirmwarePairing, product_type: Option<&str>| PackageOf {
            product,
            pairing,
            version: SwVersion::MajorMinor { major: 9, minor: 99 },
            digest: None,
            files: FlashFiles {
                product_type: product_type.map(String::from),
                ..Default::default()
            },
        };
        let both = |t: Option<&str>| vec![of(a, fa, t), of(b, fb, t)];
        let chosen = |v, code| one_package("p.exe", code, v).map(|p| p.product.designator);
        assert_eq!(chosen(both(Some(b.designator)), Some("0000000")), Ok(b.designator));
        // the INI's spelling, by slug: lower case, `_` for `-`
        let spelled = a.designator.to_ascii_lowercase().replace('-', "_");
        assert_eq!(chosen(both(Some(&spelled)), Some("0000000")), Ok(a.designator));
        assert_eq!(
            chosen(both(None), Some("0000000")),
            Err(format!(
                "p.exe holds the packages of {} and {}, and the product file's code 0000000 names none of them: which \
                 phone it builds is not known",
                a.designator, b.designator
            ))
        );
        let asked = chosen(both(None), None).unwrap_err();
        assert!(asked.contains("so add the product file"), "{asked}");
        assert_eq!(chosen(vec![of(b, fb, None)], None), Ok(b.designator));
        assert_eq!(
            chosen(Vec::new(), None),
            Err(String::from(
                "p.exe is not a Data Package of a product this ngfxe models"
            ))
        );
        // the products this build models are built; `why_not` explains any other
        assert!(models(a.designator) || !a.boards.iter().any(|x| CATALOGUE.modelled(x).is_ok()));
        assert!(!models("ZZ-99"));
    }

    /// A content given loose is matched to a build no product lists by its name's start and the version it carries:
    /// a registered version is not (its build's own matching names it), nor a name of no product's.
    #[test]
    fn a_content_s_name_names_a_version_no_build_registers() {
        for (p, b) in CATALOGUE.builds() {
            let (Some(pins), Some(v)) = (b.pins, b.mcu_version()) else {
                continue;
            };
            let Some(m) = pins
                .member(ImageRole::Ucp)
                .or_else(|| pins.member(ImageRole::ContentImage))
            else {
                continue;
            };
            let firmware = version_text(v);
            if !m.contains(&firmware) {
                continue;
            }
            let other = m.replace(&firmware, "99.98");
            let want: Vec<String> = p
                .pairings
                .iter()
                .find_map(|f| Unlisted::new(p, f, SwVersion::MajorMinor { major: 99, minor: 98 }))
                .map(|u| u.id())
                .into_iter()
                .collect();
            assert_eq!(content_builds(&other), want, "{other}");
            assert!(content_builds(m).is_empty(), "{m}: a registered version");
        }
        assert!(content_builds("notes.txt").is_empty());
    }
}
