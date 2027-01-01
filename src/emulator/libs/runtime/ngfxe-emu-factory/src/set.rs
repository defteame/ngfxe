// SPDX-License-Identifier: MPL-2.0

//! A person's package given as a set of files (`docs/guide/running-ngfxe.md#the-firmware-you-bring`): loose flash
//! files, an unpacked or installed folder's files, or the members of an archive. The tools identify each file by its
//! content, never by its name or extension ([`ngfxe_fw_facade::set`]); this module matches them to the catalogue.
//!
//! - [`found`] finds the build from the main image itself: its plaintext's digest is the build's key
//!   (`Catalogue::builds_keyed`). An image no build is keyed by, of a modelled product's version no build registers, is
//!   a build no product lists ([`Found::unlisted`]), built from the set as a registered build is.
//! - The packs are matched to it by what they state: a language pack's banner states its product and version. A
//!   content package or image states nothing, so it is matched by the version its name carries (the package's templates
//!   name it `<type><version>.ucp_<id>`, `….image_<id>`) or, its name carrying none, to the only main image. Stage A's
//!   content check then holds it file by file. A language pack its build keeps enciphered states nothing without that
//!   build's main image; given alone it is matched by its name too ([`language_builds`]). A NAI file (a Series 30
//!   package's, the 1600's) states its product, version and variant, and is matched as a language pack is
//!   ([`nai_builds`] by its name). A WD2 variant, the whole pack of a Symbian phone, goes with the core whose ROM's
//!   digest its boot block repeats, whatever the files' names.
//! - [`variants`]: each language pack with the content its letter names, named by its slug in a die id
//!   ([`SetVariant::slug`]). Of a build whose package holds no content (`lays_content`), each language pack alone; of a
//!   build that lays a NAI file, with the one of its letters.
//! - [`recipe`]: the build's reference recipe with the set's members under their own names, and the `.ini` files of
//!   the main image's folder for the wait before the extraction. [`Choice::Reference`] is held to the build's pinned
//!   digest, as an installer's is; a set holding only another variant's packs is refused for it. [`Choice::Variant`]
//!   builds another of the set's variants by its slug, as [`crate::recipe::for_variant`] does (die id
//!   `<build id>-<slug>`, marked [`crate::variant::NOT_TRIALLED`]). A build no product lists takes the product's
//!   reference variant by its packs' letters and makes either choice's recipe by the product's package rule
//!   ([`crate::unlisted::Unlisted::recipe`]).

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::catalogue::version_spelled;
use ngfxe_catalogue::support::version_text;
use ngfxe_desc::{Build, Fact, ImageRole, PackageRule, Product, SwVersion};
use ngfxe_fw_facade::package::LanguageFacts;
use ngfxe_fw_facade::set::{MainImage, Member, Set, SymbianVariant, What};

use crate::inputs::Package;
use crate::recipe::{BuildRecipe, NoLibrary, content_role, of_or_by_name, recipes};
use crate::unlisted::{Members, Unlisted, answers, same_type};

/// A main image found in a set, matched to the catalogue, with what of the set goes with it ([`found`]).
#[derive(Clone, Debug)]
pub struct Found {
    /// The main image: its index in the set's members.
    pub main: usize,
    /// The registered builds its key names, with their products (one build, an id under each product type listing it);
    /// empty for a build no product lists, or an image without a key.
    pub builds: Vec<(&'static Product, &'static Build)>,
    /// The type designator its image states (`RH-20`).
    pub product: Option<String>,
    /// Its version as the factory spells it (`06.34`), where its image states one.
    pub firmware: Option<String>,
    /// The language packs whose banner states its product and its version, and the WD2 variants made for its ROM, by
    /// index.
    pub languages: Vec<usize>,
    /// The content packages and content images matched to it, by index.
    pub contents: Vec<usize>,
    /// The NAI files that state its product and its version, by index.
    pub nais: Vec<usize>,
    /// The package's settings files of its folder (its manifests, its other `.ini` files), by index.
    pub settings: Vec<usize>,
    /// The build no product lists it is (a key no build carries, of a modelled product's); `None` for a registered
    /// build's, and for an image of no modelled product's ([`crate::unlisted::why_not`]).
    pub unlisted: Option<Unlisted>,
}

/// A variant the packs of a set make for a main image ([`variants`]): a language pack and the content that goes with
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetVariant {
    /// Its id: the language pack's letter (`E`), a WD2 variant's own (`02`).
    pub id: String,
    /// Its slug in a die id (`ngfxe_catalogue::ids::variant_slug`): the lowest product code among the set's
    /// product-code files that lays its packs (`0510960`), else `pack-<letter>` (`pack-e`).
    pub slug: Option<String>,
    /// That product code's group (`Euro E`), where a product-code file of the set names the variant.
    pub group: Option<String>,
    /// The language pack, by index.
    pub language: usize,
    /// The content that goes with the letter by its name, by index, where the set holds it; `None` for a build laid
    /// without one.
    pub content: Option<usize>,
    /// The NAI file of the letter, by index, where the set holds it; `None` for a build laid without one.
    pub nai: Option<usize>,
    /// The file it lacks to be built, where a refusal or a list can name it: its NAI file's (`rh640_nai7.02ed`).
    pub lacks: Option<String>,
    /// It is the product's reference variant, the tested one.
    pub reference: bool,
}

impl SetVariant {
    /// Its product code: its slug where that is one (`0510960`); `None` for a slug of its letter (`pack-e`).
    pub(crate) fn code(&self) -> Option<String> {
        self.slug.clone().filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
    }

    /// The languages its language pack in `set` holds, in the pack's order.
    pub(crate) fn languages(&self, set: &Set) -> Vec<LanguageFacts> {
        let named = |n: &String| {
            let row = ngfxe_fw_facade::window::pack_language(n);
            LanguageFacts {
                name: n.clone(),
                id: row.map_or(0, |r| r.id),
                tag: row.map(|r| String::from(r.tag)),
                english: row.map(|r| String::from(r.english)),
                own: row.map(|r| String::from(r.own)),
            }
        };
        match set.members.get(self.language).map(|m| &m.what) {
            Some(What::LanguagePack(l)) => l.languages.iter().map(named).collect(),
            Some(What::SymbianVariant(v)) => v.languages.clone(),
            _ => Vec::new(),
        }
    }

    /// The letter it is named by: its language pack's, or the id of a WD2 variant that no product code names, as a
    /// package's table gives them.
    pub(crate) fn letter(&self, set: &Set) -> Option<String> {
        let pack = set.members.get(self.language).map(|m| &m.what);
        (self.code().is_none() || !matches!(pack, Some(What::SymbianVariant(_)))).then(|| self.id.clone())
    }

    /// It as a recipe names its variant, its packs laid under the names in `laid`.
    fn to_variant(&self, set: &Set, laid: &Laid) -> crate::variant::Variant {
        crate::variant::Variant {
            code: self.code(),
            group: self.group.clone(),
            letter: self.letter(set),
            languages: self.languages(set).into_iter().map(|l| l.name).collect(),
            mcu: None,
            core: None,
            ppm: laid.ppm.clone(),
            content: laid.ucp.clone(),
            nai: laid.nai.clone(),
        }
    }
}

/// The part of a refusal that names the variants `all`: ` (they hold 0510960, pack-e)`, or nothing where none has a
/// slug.
fn offered_text(all: &[SetVariant]) -> String {
    let slugs: Vec<&str> = all.iter().filter_map(|v| v.slug.as_deref()).collect();
    if slugs.is_empty() {
        String::new()
    } else {
        format!(" (they hold {})", slugs.join(", "))
    }
}

/// Which variant a build of a set lays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The product's reference variant, the tested one (`Product::reference_variant`).
    Reference,
    /// The set's variant of this slug ([`SetVariant::slug`]: `0510960`, `pack-e`).
    Variant(String),
}

/// A version as the factory spells it (`6.34` → `06.34`; the dotted form whole).
fn spelled(v: &str) -> Option<String> {
    version_spelled(v).map(version_text)
}

/// The registered builds of the products answering to `designator` whose MCU version is `version` (`6.34`), by id;
/// else the build no product lists of that version ([`Unlisted::of`]).
#[must_use]
pub fn builds_of(designator: &str, version: &str) -> Vec<String> {
    let Some(v) = version_spelled(version) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for (p, b) in CATALOGUE.builds() {
        if answers(p, designator) && b.mcu_version() == Some(v) && b.pins.is_some() && !out.iter().any(|x| x == b.id) {
            out.push(b.id.to_owned());
        }
    }
    if out.is_empty()
        && let Some(u) = Unlisted::of(designator, v)
    {
        out.push(u.id());
    }
    out
}

/// The stem a content package's or image's name gives it, in lower case, where it gives one: the part before its last
/// `.ucp_` or `.image_` (`rh2040_06.34.ucp_e` → `rh2040_06.34`), the build's own prefix and version.
#[must_use]
pub fn content_stem(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    [".ucp_", ".image_"]
        .iter()
        .filter_map(|t| lower.rfind(t))
        .max()
        .map(|i| lower[..i].to_owned())
        .filter(|s| !s.is_empty())
}

/// The id a content package's or image's name gives it, where it gives one: the part after its last `.ucp_` or
/// `.image_` (`rh2040_06.34.ucp_e` → `e`).
#[must_use]
pub fn content_id(name: &str) -> Option<&str> {
    let lower = name.to_ascii_lowercase();
    [".ucp_", ".image_"]
        .iter()
        .filter_map(|t| lower.rfind(t).map(|i| i + t.len()))
        .max()
        .and_then(|i| name.get(i..))
        .filter(|id| !id.is_empty())
}

/// The builds, by id, whose procedure lays a content of `m`'s kind and whose own content member has `m`'s stem
/// ([`content_stem`]: its prefix and version, so RH-19's `rh19__03.10.ucp_xc1` is 03.10's of the 3100 and not of
/// RM-37's 03.10, `rm-3703.10.ucp_c`): the registered builds, then the builds no product lists
/// (`crate::unlisted::content_builds`).
#[must_use]
pub fn content_builds(m: &Member) -> Vec<String> {
    let role = match m.what {
        What::ContentPack => ImageRole::Ucp,
        What::ContentImage => ImageRole::ContentImage,
        _ => return Vec::new(),
    };
    let Some(stem) = content_stem(&m.name) else {
        return Vec::new();
    };
    let mut out: Vec<String> = recipes(&NoLibrary)
        .into_iter()
        .filter(|r| content_role(r.procedure) == Some(role) && content_stem(&r.ucp).as_ref() == Some(&stem))
        .map(|r| r.build)
        .collect();
    for id in crate::unlisted::content_builds(&m.name) {
        let of_kind = Unlisted::by_id(&id).is_some_and(|u| content_role(u.rule.procedure) == Some(role));
        if of_kind && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The builds, by id, whose language pack a file named `name` is, and the pack's letter: a build's own language pack's
/// name but for the letter (`nhm75506.20e`): the registered builds, then the builds no product lists
/// (`unlisted::language_builds`). For a pack that states nothing itself
/// ([`ngfxe_fw_facade::set::What::DataFile`]); none where the name is no build's.
#[must_use]
pub fn language_builds(name: &str) -> Option<(Vec<String>, String)> {
    let lower = name.to_ascii_lowercase();
    let registered = recipes(&NoLibrary).into_iter().filter_map(|r| {
        let (p, _) = crate::recipe::pinned(&r.build)?;
        let own = crate::recipe::reference_pack(p, None, ImageRole::Ppm)?;
        let ppm = r.ppm.to_ascii_lowercase();
        let stem = ppm.strip_suffix(&own.to_ascii_lowercase())?;
        Some((r.build, pack_letters(lower.strip_prefix(stem)?)?))
    });
    let unlisted = crate::unlisted::language_builds(name)
        .into_iter()
        .filter_map(|(id, rest)| Some((id, pack_letters(&rest)?)));
    let mut out: Option<(Vec<String>, String)> = None;
    for (id, letter) in registered.chain(unlisted) {
        let (builds, _) = out.get_or_insert_with(|| (Vec::new(), letter));
        if !builds.contains(&id) {
            builds.push(id);
        }
    }
    out
}

/// The letters `rest`, the end of a flash file's name, gives its pack (`e` → `E`): one or two; `None` for anything
/// else.
pub(crate) fn pack_letters(rest: &str) -> Option<String> {
    let is = (1..=2).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphabetic());
    is.then(|| rest.to_ascii_uppercase())
}

/// The builds, by id, whose NAI file a file named `name` is, and the letters of the pack it goes with: by the rule the
/// package's product-type file names it by (`ngfxe_catalogue::support::nai_name`, `rh640_nai7.02ed`). For a NAI file
/// given without its build's main image, which states nothing itself; none where the name is no build's.
#[must_use]
pub fn nai_builds(name: &str) -> Option<(Vec<String>, String)> {
    let lower = name.to_ascii_lowercase();
    CATALOGUE.products().find_map(|p| {
        let rest = lower.strip_prefix(ngfxe_catalogue::support::nai_stem(p)?)?;
        let letters = pack_letters(rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'))?;
        let version = rest.get(..rest.len().checked_sub(letters.len())?)?;
        let own = ngfxe_catalogue::support::nai_name(p, version_spelled(version)?)?;
        let builds = builds_of(p.designator, version);
        (lower.strip_suffix(&letters.to_ascii_lowercase()) == own.strip_suffix('?') && !builds.is_empty())
            .then_some((builds, letters))
    })
}

/// The product and the version of the build `build`: a registered build's id, or a version's no build registers.
fn product_version(build: &str) -> Option<(&'static Product, SwVersion)> {
    match crate::recipe::pinned(build) {
        Some((p, b)) => Some((p, b.mcu_version()?)),
        None => Unlisted::by_id(build).map(|u| (u.product, u.version)),
    }
}

/// The name of the NAI file the build `build` lays beside the language pack of letters `letters` (`rh640_nai7.02ed`);
/// `None` for a build that lays none.
pub(crate) fn nai_file(build: &str, letters: &str) -> Option<String> {
    let (product, version) = product_version(build)?;
    let name = ngfxe_catalogue::support::nai_name(product, version)?;
    Some(name.replace('?', &letters.to_ascii_lowercase()))
}

/// The id of the build the main image `f` is.
fn build_id(f: &Found) -> Option<String> {
    f.builds
        .first()
        .map(|(_, b)| b.id.to_owned())
        .or_else(|| f.unlisted.map(|u| u.id()))
}

/// Whether the variant `v` states another type of a phone this build models: the phone it is laid in would be that type.
fn of_another(v: &SymbianVariant) -> bool {
    v.product
        .as_deref()
        .is_some_and(|t| crate::unlisted::another_type(t).is_some())
}

/// The main images of `set`, each matched to the catalogue with its packs and settings.
#[must_use]
pub fn found(set: &Set) -> Vec<Found> {
    let mains: Vec<usize> = (0..set.members.len())
        .filter(|&i| matches!(set.members.get(i).map(|m| &m.what), Some(What::MainImage(_))))
        .collect();
    let mut out: Vec<Found> = Vec::new();
    for &i in &mains {
        let Some(Member {
            what: What::MainImage(img),
            folder,
            ..
        }) = set.members.get(i)
        else {
            continue;
        };
        let builds = img
            .key
            .as_deref()
            .map(|k| CATALOGUE.builds_keyed(k))
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, b)| b.pins.is_some())
            .collect::<Vec<_>>();
        let product = img.product.clone();
        let firmware = img.version.as_deref().and_then(spelled);
        // a key no build carries, of a modelled product's; a second image of one version is known by its digest too
        let unlisted = match (
            &img.key,
            product.as_deref(),
            img.version.as_deref().and_then(version_spelled),
        ) {
            (Some(key), Some(d), Some(v)) if builds.is_empty() => {
                let of = |apart| Unlisted::of_image(d, v, key, apart);
                let same = |u: &Unlisted| out.iter().any(|f| f.unlisted.is_some_and(|x| x.id() == u.id()));
                of(false).and_then(|u| if same(&u) { of(true) } else { Some(u) })
            }
            _ => None,
        };
        // a pack that states its product and its version goes to the main image that states both
        let its_own = |p: &Option<String>, v: &Option<String>| {
            p.as_deref()
                .zip(product.as_deref())
                .is_some_and(|(a, b)| same_type(a, b))
                && v.as_deref().and_then(spelled).is_some()
                && v.as_deref().and_then(spelled) == firmware
        };
        let languages = (0..set.members.len())
            .filter(|&j| match set.members.get(j).map(|m| &m.what) {
                Some(What::LanguagePack(l)) => its_own(&l.product, &l.version),
                Some(What::SymbianVariant(v)) => v.rom.is_some() && v.rom == img.rom && !of_another(v),
                _ => false,
            })
            .collect();
        let nais = (0..set.members.len())
            .filter(|&j| match set.members.get(j).map(|m| &m.what) {
                Some(What::Nai(n)) => its_own(&n.product, &n.version),
                _ => false,
            })
            .collect();
        // a content's name carries the version of the main image it is for; one that carries no main image's version
        // goes to the only main image, where there is one
        let contents = (0..set.members.len())
            .filter(|&j| {
                let Some(m) = set
                    .members
                    .get(j)
                    .filter(|m| matches!(m.what, What::ContentPack | What::ContentImage))
                else {
                    return false;
                };
                let lower = m.name.to_ascii_lowercase();
                let named = |f: &Option<String>| f.as_deref().is_some_and(|v| lower.contains(v));
                if named(&firmware) {
                    return true;
                }
                let any = mains.iter().any(|&k| match set.members.get(k).map(|x| &x.what) {
                    Some(What::MainImage(x)) => named(&x.version.as_deref().and_then(spelled)),
                    _ => false,
                });
                !any && mains.len() == 1
            })
            .collect();
        let settings = (0..set.members.len())
            .filter(|&j| {
                set.members
                    .get(j)
                    .is_some_and(|m| m.what.is_settings() && &m.folder == folder)
            })
            .collect();
        out.push(Found {
            main: i,
            builds,
            product,
            firmware,
            languages,
            contents,
            nais,
            settings,
            unlisted,
        });
    }
    out
}

/// Whose package the files of `set` are, where its product-type files, or its Symbian variants, say that it is of another
/// type of the phone each of its main images states ([`crate::unlisted::why_not`]'s words). The types of one phone can
/// share a main image, and their packs lay another phone than the product's; a set with no such file, or with one of the
/// product's own, says nothing.
#[must_use]
pub fn of_another_type(set: &Set) -> Option<String> {
    let stated = || {
        set.members.iter().filter_map(|m| match &m.what {
            What::ProductType(t) => t.product_type.as_deref(),
            What::SymbianVariant(v) => v.product.as_deref(),
            _ => None,
        })
    };
    let type_of = |img: &MainImage| {
        let its = img.product.as_deref()?;
        if stated().any(|t| same_type(t, its)) {
            return None;
        }
        let other = |t: &&str| crate::unlisted::another_type(t).is_some_and(|p| answers(p, its));
        Some(crate::unlisted::why_not(stated().find(other)?, img.version.as_deref()))
    };
    let of: Option<Vec<String>> = set
        .members
        .iter()
        .filter_map(|m| match &m.what {
            What::MainImage(img) => Some(type_of(img)),
            _ => None,
        })
        .collect();
    of?.into_iter().next()
}

/// The reference variant's pack ids of `product` for the procedure `build` is laid by
/// ([`crate::recipe::reference_packs`]): the language pack's letter and the content's id (`g`, `g`).
fn reference_ids(product: &'static Product, build: &'static Build) -> Option<(&'static str, &'static str)> {
    let (_, rule) = product.package_of(build)?;
    crate::recipe::reference_packs(product, rule.procedure)
}

/// The reference variant's pack ids of the main image `f`'s build: its registered build's, else (a build no product
/// lists) its product's for its rule's procedure.
fn reference_of(f: &Found) -> Option<(&'static str, &'static str)> {
    match f.builds.first() {
        Some((p, b)) => reference_ids(p, b),
        None => f.unlisted.and_then(|u| u.reference_ids()),
    }
}

/// Whether the product code `code` is the product's reference variant's, for the main image `f`.
fn is_reference_code(f: &Found, code: &str) -> bool {
    let product = f
        .builds
        .first()
        .map(|(p, _)| *p)
        .or_else(|| f.unlisted.map(|u| u.product));
    let of = product.and_then(|p| p.reference_variant);
    of.and_then(|v| v.code.value()).is_some_and(|c| c == code)
}

/// Whether the build the main image `f` is is laid with a content, by its package rule's procedure
/// ([`crate::recipe::lays_content`]). An early package holds none: its variants are its language packs. `true` where no
/// build is known.
pub(crate) fn lays_content(f: &Found) -> bool {
    rule_of(f).is_none_or(|r| crate::recipe::lays_content(r.procedure))
}

/// The package rule the build the main image `f` is is read by; `None` where no build is known.
pub(crate) fn rule_of(f: &Found) -> Option<&'static PackageRule> {
    match f.builds.first() {
        Some((p, b)) => p.package_of(b).map(|(_, rule)| rule),
        None => f.unlisted.map(|u| u.rule),
    }
}

/// The package rule of the build `build`: a registered build's id, or a version's no build registers.
pub(crate) fn rule_of_build(build: &str) -> Option<&'static PackageRule> {
    match crate::recipe::pinned(build) {
        Some((p, b)) => p.package_of(b).map(|(_, rule)| rule),
        None => Unlisted::by_id(build).map(|u| u.rule),
    }
}

/// The letters of the language pack the content file named `name` goes with, by its id ([`content_id`]) and the package
/// rule `rule` ([`PackageRule::content_letters`]; its id itself where no rule is known): `None` for a name with no id,
/// and for an operator's content.
pub(crate) fn content_pack<'a>(rule: Option<&PackageRule>, name: &'a str) -> Option<&'a str> {
    let id = content_id(name)?;
    rule.map_or(Some(id), |r| r.content_letters(id))
}

/// Whether the content file named `name` is the retail content of the language pack `letter`: its id ([`content_id`]) is
/// the pack's letter in the shape the package rule `rule` gives ([`PackageRule::content_id`]: `xc1` with `c`; the letter
/// itself where the rule gives none, or no rule is known). The letter may be two, or one and a digit (the 6020's `i2`).
pub(crate) fn goes_with(rule: Option<&PackageRule>, name: &str, letter: &str) -> bool {
    let shape = rule
        .and_then(|r| r.content_id.as_ref())
        .and_then(Fact::value)
        .unwrap_or("?");
    content_id(name).is_some_and(|id| id.eq_ignore_ascii_case(&shape.replace('?', letter)))
}

/// What the refusals call the packs a variant of `f` needs: `language pack C and its content`, or the language pack
/// alone where the build is laid without a content.
fn packs_text(f: &Found, letter: &str) -> String {
    let letter = letter.to_ascii_uppercase();
    if lays_content(f) {
        format!("language pack {letter} and its content")
    } else {
        format!("language pack {letter}")
    }
}

/// The letters of the variant the NAI file `i` of `set` states it is for (`ed`); `None` for another member, and for one
/// that states none.
fn nai_letters(set: &Set, i: usize) -> Option<&str> {
    match set.members.get(i).map(|m| &m.what) {
        Some(What::Nai(n)) => n.letters.as_deref(),
        _ => None,
    }
}

/// The NAI file of `f` that goes with the language pack `language` of letters `letters`, by the package's rule: the one
/// of the same letters, the pack's own folder's first.
fn nai_of(set: &Set, f: &Found, language: usize, letters: &str) -> Option<usize> {
    let folder = |i: usize| set.members.get(i).map(|m| m.folder.as_str());
    let of_letters = |i: &usize| nai_letters(set, *i).is_some_and(|l| l.eq_ignore_ascii_case(letters));
    let mut its = f.nais.iter().copied().filter(of_letters);
    let first = its.next()?;
    let beside = core::iter::once(first)
        .chain(its)
        .find(|&i| folder(i) == folder(language));
    Some(beside.unwrap_or(first))
}

/// Why the variant of the language pack letters `letters` is not built from `set`: its NAI file `wanted` is not here.
/// Names the NAI file given in its place and the variant that one belongs to, and the variants of `all` the set holds
/// whole.
fn no_nai(set: &Set, f: &Found, all: &[SetVariant], letters: &str, wanted: &str) -> String {
    let firmware = f.firmware.as_deref().unwrap_or_default();
    let upper = letters.to_ascii_uppercase();
    let name = |i: usize| set.members.get(i).map_or("", |m| m.name.as_str());
    // the variants' NAI files given that go with none of the language packs given
    let spare: Vec<usize> = f
        .nais
        .iter()
        .copied()
        .filter(|&i| nai_letters(set, i).and_then(pack_letters).is_some())
        .filter(|&i| {
            !all.iter()
                .any(|v| v.nai.is_some_and(|n| nai_letters(set, n) == nai_letters(set, i)))
        })
        .collect();
    let pack = if all.len() == 1 {
        format!("the language pack here is {upper}")
    } else {
        format!("the language pack chosen is {upper}")
    };
    // a NAI file of another version, by what it states; one the phone's software here does not read, by its name
    let another = set.members.iter().find_map(|m| {
        let v = match &m.what {
            What::Nai(n) => n.version.as_deref().and_then(spelled)?,
            What::DataFile => nai_builds(&m.name).and_then(|(builds, _)| {
                let (_, v) = product_version(builds.first()?)?;
                Some(version_text(v))
            })?,
            _ => return None,
        };
        (m.what == What::DataFile || v != firmware).then_some((m.name.as_str(), v))
    });
    let mut out = match (spare.first(), another) {
        (Some(&i), _) if name(i).eq_ignore_ascii_case(wanted) => format!(
            "{} is variant {}'s by what it holds, and {pack}: add variant {upper}'s own {wanted}",
            name(i),
            nai_letters(set, i).unwrap_or("?").to_ascii_uppercase()
        ),
        (Some(&i), _) => format!(
            "{} belongs to variant {}, and {pack}: add {wanted}",
            name(i),
            nai_letters(set, i).unwrap_or("?").to_ascii_uppercase()
        ),
        (None, Some((given, v))) if v == firmware => {
            format!(
                "{given} does not read with the phone's software here (V {firmware}): add that version's own {wanted}"
            )
        }
        (None, Some((given, v))) => {
            format!("{given} is V {v}'s, and the phone's software here is V {firmware}: add {wanted}")
        }
        _ => format!("V {firmware}'s variant {upper} also needs its NAI file: add {wanted}"),
    };
    let whole: Vec<String> = all
        .iter()
        .filter(|v| v.lacks.is_none())
        .map(|v| v.id.to_ascii_uppercase())
        .collect();
    if !whole.is_empty() {
        out.push_str(&format!(
            ", or build variant {}, whose files are all here",
            whole.join(" or ")
        ));
    }
    out
}

/// The NAI file the variant of `f` with the language pack `language` of letters `letters` is laid with; `None` for a
/// build laid without one.
///
/// # Errors
/// The set does not hold it ([`no_nai`]).
fn nai_for(set: &Set, f: &Found, language: usize, letters: &str) -> Result<Option<usize>, String> {
    let Some(wanted) = build_id(f).and_then(|id| nai_file(&id, letters)) else {
        return Ok(None);
    };
    nai_of(set, f, language, letters)
        .map(Some)
        .ok_or_else(|| no_nai(set, f, &variants(set, f), letters, &wanted))
}

/// The product codes among `set`'s product-code files that lay the language pack `language` of letter `letter` and the
/// content `content` beside the main image `f`, each with its group, ascending. A product-code file names a pack by its
/// id or, as its package's type file says, by its whole file name; and the main image too, where a package holds
/// several.
fn codes_of(set: &Set, f: &Found, language: usize, letter: &str, content: ContentOf) -> Vec<(String, Option<String>)> {
    let name = |i: usize| set.members.get(i).map_or("", |m| m.name.as_str());
    let names = |is: &Option<String>, id: &str, file: &str| {
        let is = is.as_deref().unwrap_or_default();
        !is.is_empty() && (is.eq_ignore_ascii_case(id) || is.eq_ignore_ascii_case(file))
    };
    let of_main = |image: &Option<String>| {
        let named = image.as_deref().filter(|n| !n.is_empty() && !n.contains('?'));
        named.is_none_or(|n| n.eq_ignore_ascii_case(name(f.main)))
    };
    let mut rows: Vec<(String, Option<String>)> = set
        .members
        .iter()
        .filter_map(|m| match &m.what {
            What::ProductCode(ini) => Some((m, ini)),
            _ => None,
        })
        .filter(|(_, ini)| {
            ini.product_type
                .as_deref()
                .zip(f.product.as_deref())
                .is_none_or(|(a, b)| same_type(a, b))
                && of_main(&ini.image_file)
                && names(&ini.ppm_id, letter, name(language))
                && match content {
                    ContentOf::None => true,
                    ContentOf::File(c) => c.is_some_and(|c| {
                        content_id(name(c)).is_some_and(|id| names(&ini.content_package_id, id, name(c)))
                    }),
                }
        })
        .filter_map(|(m, ini)| {
            let code = m.name.get(..ngfxe_catalogue::ids::PRODUCT_CODE_LEN)?;
            code.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| (code.to_owned(), ini.description.clone()))
        })
        .collect();
    rows.sort();
    rows
}

/// The content a variant lays, as [`codes_of`] asks for it.
#[derive(Clone, Copy)]
enum ContentOf {
    /// The build is laid without one.
    None,
    /// The member of this index, where the set holds one.
    File(Option<usize>),
}

/// The contents of `f` the set's product-code files lay with the language pack `language` of letter `letter` beside the
/// one its name gives it, `own`: an operator's, whose name says no letter. Where no such file is here, an only content
/// beside an only language pack is that one's.
fn contents_by_code(set: &Set, f: &Found, language: usize, letter: &str, own: Option<usize>) -> Vec<usize> {
    let lays = |c: usize| !codes_of(set, f, language, letter, ContentOf::File(Some(c))).is_empty();
    let coded: Vec<usize> = f
        .contents
        .iter()
        .copied()
        .filter(|&c| own != Some(c) && lays(c))
        .collect();
    // one whose name says an id and no letter
    let operators = |c: usize| {
        let name = set.members.get(c).map(|m| m.name.as_str());
        name.is_some_and(|n| content_id(n).is_some() && content_pack(rule_of(f), n).is_none())
    };
    match (f.languages.as_slice(), f.contents.as_slice()) {
        ([_], [only]) if own.is_none() && coded.is_empty() && operators(*only) => vec![*only],
        _ => coded,
    }
}

/// Whether the packs of a variant of the main image `f` are its registered build's tested ones
/// (`crate::recipe::packs_tested`): `true` for a build no product lists, and for what is not here.
fn packs_are_tested(set: &Set, f: &Found, language: usize, content: Option<usize>, nai: Option<usize>) -> bool {
    let of = |role: ImageRole, _: &str| {
        let member = match role {
            ImageRole::Ppm => Some(language),
            ImageRole::Ucp | ImageRole::ContentImage => content,
            ImageRole::Nai => nai,
            _ => None,
        };
        set.bytes(set.members.get(member?)?).ok()
    };
    f.builds.first().is_none_or(|(_, b)| crate::recipe::packs_tested(b, of))
}

/// The variants the packs of `f` make: each language pack with the content that goes with its letter
/// (`PackageRule::content_id`), and with each one a product-code file of the set lays beside it (an operator's); or
/// alone for a build laid without a content; with the NAI file of its letters, for a build laid with one.
#[must_use]
pub fn variants(set: &Set, f: &Found) -> Vec<SetVariant> {
    let reference = reference_of(f);
    let with_content = lays_content(f);
    let rule = rule_of(f);
    let build = build_id(f);
    f.languages
        .iter()
        .filter_map(|&i| match set.members.get(i).map(|m| &m.what) {
            Some(What::LanguagePack(l)) => Some((i, l.letter.clone())),
            Some(What::SymbianVariant(v)) => Some((i, v.id.clone()?)),
            _ => None,
        })
        .flat_map(|(i, id)| {
            let own = f
                .contents
                .iter()
                .copied()
                .filter(|_| with_content)
                .find(|&c| set.members.get(c).is_some_and(|m| goes_with(rule, &m.name, &id)));
            let coded = if with_content {
                contents_by_code(set, f, i, &id, own)
            } else {
                Vec::new()
            };
            // its own by its letter, or none, where no code names one for it
            let first = (own.is_some() || coded.is_empty()).then_some(own);
            let all: Vec<(usize, String, Option<usize>)> = first
                .into_iter()
                .chain(coded.into_iter().map(Some))
                .map(|c| (i, id.clone(), c))
                .collect();
            all
        })
        .map(|(i, id, content)| {
            let content_name = content
                .and_then(|c| set.members.get(c))
                .and_then(|m| content_id(&m.name));
            let wanted = if with_content {
                ContentOf::File(content)
            } else {
                ContentOf::None
            };
            let codes = codes_of(set, f, i, &id, wanted);
            let named = build.as_deref().and_then(|b| nai_file(b, &id));
            let nai = named.as_ref().and_then(|_| nai_of(set, f, i, &id));
            // a WD2 variant no build registers: by its codes, where any names it, as its package's table does
            let whole = matches!(set.members.get(i).map(|m| &m.what), Some(What::SymbianVariant(_)));
            let by_code = whole && f.unlisted.is_some() && !codes.is_empty();
            let reference = if by_code {
                codes.iter().any(|(c, _)| is_reference_code(f, c))
            } else {
                reference.is_some_and(|(ppm, ucp)| {
                    ppm.eq_ignore_ascii_case(&id)
                        && content_name.is_none_or(|x| x.eq_ignore_ascii_case(ucp))
                        && packs_are_tested(set, f, i, content, nai)
                })
            };
            let coded = codes.into_iter().next();
            SetVariant {
                lacks: named.filter(|_| nai.is_none()),
                nai,
                reference,
                slug: ngfxe_catalogue::ids::variant_slug(coded.as_ref().map(|(c, _)| c.as_str()), Some(&id)),
                group: coded.and_then(|(_, g)| g),
                id,
                language: i,
                content,
            }
        })
        .collect()
}

/// A member's name, unique among `taken` (a second of one name is told apart by its index).
fn unique(set: &Set, i: usize, taken: &[String]) -> String {
    let name = set.members.get(i).map_or_else(String::new, |m| m.name.clone());
    if taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
        format!("{i}-{name}")
    } else {
        name
    }
}

/// The recipe of `build` from the set `set`'s main image `f`, and the package it is laid from: the variant `choice`
/// names, with the set's members under their own names.
///
/// # Errors
/// The image is not that build, the set does not hold the variant (for the reference variant with only another's packs
/// present, each named by its slug), or a member does not read.
pub fn recipe(build: &str, set: &Set, f: &Found, choice: Choice) -> Result<(BuildRecipe, Package), String> {
    if let Some(u) = f.unlisted.filter(|u| u.id() == build) {
        return unlisted_recipe(&u, set, f, &choice);
    }
    if let Choice::Variant(slug) = &choice {
        return variant_recipe(build, set, f, slug);
    }
    let firmware = f.firmware.clone().unwrap_or_default();
    let (product, b, base) = registered_base(build, f)?;
    let (ppm_id, content) =
        reference_ids(product, b).ok_or_else(|| format!("{build}: its product names no reference variant"))?;
    let role = content_role(base.procedure);
    let group = product
        .reference_variant
        .and_then(|v| v.group.value())
        .unwrap_or("the reference variant");
    let language = f
        .languages
        .iter()
        .copied()
        .find(|&i| match set.members.get(i).map(|m| &m.what) {
            Some(What::LanguagePack(l)) => l.letter.eq_ignore_ascii_case(ppm_id),
            Some(What::SymbianVariant(v)) => v.id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(ppm_id)),
            _ => false,
        });
    let of_role = |i: &usize| {
        set.members.get(*i).is_some_and(|m| match m.what {
            What::ContentPack => role == Some(ImageRole::Ucp),
            What::ContentImage => role == Some(ImageRole::ContentImage),
            _ => false,
        })
    };
    let contents: Vec<usize> = f.contents.iter().copied().filter(of_role).collect();
    let named = contents.iter().copied().find(|&i| {
        set.members
            .get(i)
            .and_then(|m| content_id(&m.name))
            .is_some_and(|x| x.eq_ignore_ascii_case(content))
    });
    // a content whose name gives no id, the only one here, is taken: stage A's check holds the die to it
    let unnamed: Vec<usize> = contents
        .iter()
        .copied()
        .filter(|&i| set.members.get(i).and_then(|m| content_id(&m.name)).is_none())
        .collect();
    let content_member = named.or_else(|| unnamed.first().copied().filter(|_| unnamed.len() == 1));
    let lacks_content = content_member.is_none() && lays_content(f);
    let Some(language) = language.filter(|_| !lacks_content) else {
        let others: Vec<String> = variants(set, f)
            .into_iter()
            .filter(|v| !v.reference)
            .map(|v| match v.lacks {
                Some(file) => format!("{}, which also needs {file}", v.id),
                None => v.id,
            })
            .collect();
        return Err(if others.is_empty() {
            format!(
                "V {firmware}'s {} {} not among these files",
                packs_text(f, ppm_id),
                if lays_content(f) { "are" } else { "is" }
            )
        } else {
            format!(
                "these packs are another variant of V {firmware} ({}): the factory builds V {firmware} as {group} \
                 (language pack {}), the tested variant, unless another is chosen",
                others.join(", "),
                ppm_id.to_ascii_uppercase()
            )
        });
    };
    let nai = nai_for(set, f, language, ppm_id)?;
    // files of the tested variant's letters that are not the tested ones: a variant of its own
    if !packs_are_tested(set, f, language, content_member, nai)
        && let Some(v) = variants(set, f).into_iter().find(|v| v.language == language)
    {
        return another_recipe(build, set, f, &v, content_member);
    }
    let laid = lay(set, f, content_member, language, nai)?;
    let r = BuildRecipe {
        installer: laid.mcu.clone(),
        variant_installer: None,
        loader: None,
        dpc: None,
        mcu: laid.mcu,
        ucp: laid.ucp,
        ppm: laid.ppm,
        nai: laid.nai,
        ..base
    };
    Ok((r, Package::Set(laid.files)))
}

/// The registered build `build` the main image `f` is, with its product, and its reference recipe ([`recipe`]'s base).
///
/// # Errors
/// The image is not that build, or the factory makes no recipe of it.
fn registered_base(build: &str, f: &Found) -> Result<(&'static Product, &'static Build, BuildRecipe), String> {
    let (product, b) = f.builds.iter().find(|(_, b)| b.id == build).copied().ok_or_else(|| {
        let firmware = f.firmware.clone().unwrap_or_default();
        format!("the phone's software here (V {firmware}) is not {build}")
    })?;
    let base =
        of_or_by_name(product, b, &NoLibrary).ok_or_else(|| format!("{build}: not a build this factory makes"))?;
    Ok((product, b, base))
}

/// The content member the variant `v` of `f` is laid with; `None` for a build laid without one.
///
/// # Errors
/// The set does not hold the content the build is laid with; an operator's content here is named as what it is.
fn content_of(set: &Set, v: &SetVariant, f: &Found, name: &str) -> Result<Option<usize>, String> {
    if v.content.is_none() && lays_content(f) {
        let firmware = f.firmware.as_deref().unwrap_or_default();
        let operators: Vec<&str> = f
            .contents
            .iter()
            .filter_map(|&i| set.members.get(i).map(|m| m.name.as_str()))
            .filter(|n| content_id(n).is_some() && content_pack(rule_of(f), n).is_none())
            .collect();
        return Err(match operators.first() {
            Some(n) => format!(
                "V {firmware}'s variant {name}: its content is not among these files ({n} is an operator's: its \
                 name does not say which language pack it goes with)"
            ),
            None => format!("V {firmware}'s variant {name}: its content is not among these files"),
        });
    }
    Ok(v.content)
}

/// The recipe of the set's variant of slug `slug` ([`Choice::Variant`]): the build's reference recipe from the set with
/// the variant's packs, named and trusted as [`crate::recipe::for_variant`] does. The reference variant's slug gives
/// the reference recipe.
fn variant_recipe(build: &str, set: &Set, f: &Found, slug: &str) -> Result<(BuildRecipe, Package), String> {
    let firmware = f.firmware.clone().unwrap_or_default();
    let all = variants(set, f);
    let v = all.iter().find(|v| v.slug.as_deref() == Some(slug)).ok_or_else(|| {
        format!(
            "V {firmware}'s variant {slug} is not among these files{}",
            offered_text(&all)
        )
    })?;
    if v.reference {
        return recipe(build, set, f, Choice::Reference);
    }
    let content = content_of(set, v, f, slug)?;
    another_recipe(build, set, f, v, content)
}

/// The recipe of the set's variant `v` with the content `content`, under an id of its own ([`variant_recipe`]).
fn another_recipe(
    build: &str,
    set: &Set,
    f: &Found,
    v: &SetVariant,
    content: Option<usize>,
) -> Result<(BuildRecipe, Package), String> {
    let (_, _, base) = registered_base(build, f)?;
    let slug = v.slug.as_deref();
    let laid = lay(set, f, content, v.language, nai_for(set, f, v.language, &v.id)?)?;
    let chosen = v.to_variant(set, &laid);
    let spelled = ngfxe_catalogue::ids::read_die_id(&base.build).source;
    let r = BuildRecipe {
        build: ngfxe_catalogue::ids::variant_die_id(build, slug, spelled),
        title: format!("{} · {}", base.title, chosen.name()),
        installer: laid.mcu.clone(),
        variant_installer: None,
        loader: None,
        dpc: None,
        mcu: laid.mcu,
        ucp: laid.ucp,
        ppm: laid.ppm,
        nai: laid.nai,
        trust: crate::recipe::Trust::Unverified,
        variant: Some(chosen),
        ..base
    };
    Ok((r, Package::Set(laid.files)))
}

/// The recipe of the build no product lists `u` from the set `set`'s main image `f`: the variant `choice` names (the
/// product's reference variant by its packs' letters, or the set's variant of a slug), laid from the set's members
/// under their own names by the product's package rule ([`Unlisted::recipe`]).
///
/// # Errors
/// The variant is not among the files (each one the set holds named), its content is missing, or a member does not
/// read.
fn unlisted_recipe(u: &Unlisted, set: &Set, f: &Found, choice: &Choice) -> Result<(BuildRecipe, Package), String> {
    let firmware = u.firmware();
    let all = variants(set, f);
    let v = match choice {
        Choice::Reference => all.iter().find(|v| v.reference).ok_or_else(|| {
            let letter = u.reference_ids().map_or("?", |(l, _)| l);
            format!(
                "V {firmware}'s {}, the {}'s reference variant's, {} not among these files{}: choose the variant to \
                 build",
                packs_text(f, letter),
                u.model(),
                if lays_content(f) { "are" } else { "is" },
                offered_text(&all)
            )
        })?,
        Choice::Variant(slug) => all
            .iter()
            .find(|v| v.slug.as_deref() == Some(slug.as_str()))
            .ok_or_else(|| {
                format!(
                    "V {firmware}'s variant {slug} is not among these files{}",
                    offered_text(&all)
                )
            })?,
    };
    let content = content_of(set, v, f, &v.id)?;
    let laid = lay(set, f, content, v.language, nai_for(set, f, v.language, &v.id)?)?;
    let chosen = v.to_variant(set, &laid);
    let m = Members {
        installer: laid.mcu.clone(),
        dpc: None,
        mcu: laid.mcu,
        ucp: laid.ucp,
        ppm: laid.ppm,
        nai: laid.nai,
    };
    Ok((u.recipe(m, chosen, v.reference)?, Package::Set(laid.files)))
}

/// What [`lay`] reads of a set: its members' names in the recipe, and the files under those names.
struct Laid {
    mcu: String,
    /// The content's; empty where there is none.
    ucp: String,
    ppm: String,
    /// The NAI file's, for a build laid with one.
    nai: Option<String>,
    files: Vec<(String, Vec<u8>)>,
}

/// The set's members a recipe of `f` lays, read under their own names (a second of one name told apart by its index):
/// its main image, the content `content` where it is laid with one, the language pack `language`, the NAI file `nai`
/// where it is laid with one, then its folder's settings files, each name once.
fn lay(set: &Set, f: &Found, content: Option<usize>, language: usize, nai: Option<usize>) -> Result<Laid, String> {
    let mut taken: Vec<String> = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut take = |i: usize, taken: &mut Vec<String>| -> Result<String, String> {
        let name = unique(set, i, taken);
        let m = set.members.get(i).ok_or_else(|| format!("member {i}"))?;
        let bytes = set.bytes(m).map_err(|e| format!("{}: {e}", m.name))?;
        taken.push(name.clone());
        files.push((name.clone(), bytes));
        Ok(name)
    };
    let mcu = take(f.main, &mut taken)?;
    let ucp = match content {
        Some(i) => take(i, &mut taken)?,
        None => String::new(),
    };
    let ppm = take(language, &mut taken)?;
    let nai = nai.map(|i| take(i, &mut taken)).transpose()?;
    for &i in &f.settings {
        // the folder's settings files, each name once (the delay rule reads them by name)
        if set
            .members
            .get(i)
            .is_some_and(|m| !taken.iter().any(|t| t.eq_ignore_ascii_case(&m.name)))
        {
            let _ = take(i, &mut taken)?;
        }
    }
    Ok(Laid {
        mcu,
        ucp,
        ppm,
        nai,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::content_stem;

    /// A content's stem is its name before its last `.ucp_` or `.image_`, in lower case: its build's prefix and
    /// version, so two products' contents of one version have two stems. The names are the packages' shapes with
    /// made-up prefixes.
    #[test]
    fn a_content_s_stem_is_its_prefix_and_version() {
        assert_eq!(content_stem("ab1040_06.34.ucp_E").as_deref(), Some("ab1040_06.34"));
        assert_eq!(
            content_stem("cd1_cd2_50_3.17.ucp_a").as_deref(),
            Some("cd1_cd2_50_3.17")
        );
        assert_eq!(content_stem("ef12__06.22.image_a").as_deref(), Some("ef12__06.22"));
        assert_ne!(content_stem("gh34__03.10.ucp_xc1"), content_stem("jk-5603.10.ucp_c"));
        assert_eq!(content_stem("ab1040pra06.340"), None);
        assert_eq!(content_stem(".ucp_e"), None);
    }
}
