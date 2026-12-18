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
//!   build's main image; given alone it is matched by its name too ([`language_builds`]).
//! - [`variants`]: each language pack with the content its letter names, named by its slug in a die id
//!   ([`SetVariant::slug`]). Of a build whose package holds no content (`lays_content`), each language pack alone.
//! - [`recipe`]: the build's reference recipe with the set's members under their own names, and the `.ini` files of
//!   the main image's folder for the wait before the extraction. [`Choice::Reference`] is held to the build's pinned
//!   digest, as an installer's is; a set holding only another variant's packs is refused for it. [`Choice::Variant`]
//!   builds another of the set's variants by its slug, as [`crate::recipe::for_variant`] does (die id
//!   `<build id>-<slug>`, marked [`crate::variant::NOT_TRIALLED`]). A build no product lists takes the product's
//!   reference variant by its packs' letters and makes either choice's recipe by the product's package rule
//!   ([`crate::unlisted::Unlisted::recipe`]).

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::support::version_text;
use ngfxe_desc::{Build, ImageRole, Product, SwVersion};
use ngfxe_fw_facade::set::{Member, Set, What};

use crate::inputs::Package;
use crate::recipe::{BuildRecipe, NoLibrary, content_role, recipes};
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
    /// The language packs whose banner states its product and its version, by index.
    pub languages: Vec<usize>,
    /// The content packages and content images matched to it, by index.
    pub contents: Vec<usize>,
    /// The package's settings files of its folder (its manifests, its other `.ini` files), by index.
    pub settings: Vec<usize>,
    /// The build no product lists it is (a key no build carries, of a modelled product's version no build registers);
    /// `None` for a registered build's, and for an image of no modelled product's or of a registered version whose key
    /// is another ([`crate::unlisted::why_not`]).
    pub unlisted: Option<Unlisted>,
}

/// A variant the packs of a set make for a main image ([`variants`]): a language pack and the content its id names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetVariant {
    /// Its id: the language pack's letter (`E`).
    pub id: String,
    /// Its slug in a die id (`ngfxe_catalogue::ids::variant_slug`): the lowest product code among the set's
    /// product-code files that lays its packs (`0510960`), else `pack-<letter>` (`pack-e`).
    pub slug: Option<String>,
    /// That product code's group (`Euro E`), where a product-code file of the set names the variant.
    pub group: Option<String>,
    /// The language pack, by index.
    pub language: usize,
    /// The content whose id is the letter, by index, where the set holds it; `None` for a build laid without one.
    pub content: Option<usize>,
    /// It is the product's reference variant, the tested one.
    pub reference: bool,
}

impl SetVariant {
    /// Its product code: its slug where that is one (`0510960`); `None` for a slug of its letter (`pack-e`).
    pub(crate) fn code(&self) -> Option<String> {
        self.slug.clone().filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
    }

    /// The languages its language pack in `set` holds, in the pack's order.
    pub(crate) fn languages<'s>(&self, set: &'s Set) -> &'s [String] {
        match set.members.get(self.language).map(|m| &m.what) {
            Some(What::LanguagePack(l)) => &l.languages,
            _ => &[],
        }
    }

    /// It as a recipe names its variant, its language pack and its content laid under the names `ppm` and `content`.
    fn to_variant(&self, set: &Set, ppm: String, content: String) -> crate::variant::Variant {
        crate::variant::Variant {
            code: self.code(),
            group: self.group.clone(),
            letter: Some(self.id.clone()),
            languages: self.languages(set).to_vec(),
            mcu: None,
            ppm,
            content,
            nai: None,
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

/// A version as the factory spells it (`6.34` → `06.34`).
fn spelled(v: &str) -> Option<String> {
    SwVersion::parse_major_minor(v).map(version_text)
}

/// The registered builds of the products answering to `designator` whose MCU version is `version` (`6.34`), by id;
/// else the build no product lists of that version ([`Unlisted::of`]).
#[must_use]
pub fn builds_of(designator: &str, version: &str) -> Vec<String> {
    let Some(v) = SwVersion::parse_major_minor(version) else {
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
    let letter = |rest: &str| {
        let is = (1..=2).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphabetic());
        is.then(|| rest.to_ascii_uppercase())
    };
    let lower = name.to_ascii_lowercase();
    let registered = recipes(&NoLibrary).into_iter().filter_map(|r| {
        let (p, _) = CATALOGUE.build(&r.build)?;
        let own = crate::recipe::reference_pack(p, None, ImageRole::Ppm)?;
        let ppm = r.ppm.to_ascii_lowercase();
        let stem = ppm.strip_suffix(&own.to_ascii_lowercase())?;
        Some((r.build, letter(lower.strip_prefix(stem)?)?))
    });
    let unlisted = crate::unlisted::language_builds(name)
        .into_iter()
        .filter_map(|(id, rest)| Some((id, letter(&rest)?)));
    let mut out: Option<(Vec<String>, String)> = None;
    for (id, letter) in registered.chain(unlisted) {
        let (builds, _) = out.get_or_insert_with(|| (Vec::new(), letter));
        if !builds.contains(&id) {
            builds.push(id);
        }
    }
    out
}

/// The main images of `set`, each matched to the catalogue with its packs and settings.
#[must_use]
pub fn found(set: &Set) -> Vec<Found> {
    let mains: Vec<usize> = (0..set.members.len())
        .filter(|&i| matches!(set.members.get(i).map(|m| &m.what), Some(What::MainImage(_))))
        .collect();
    let mut out = Vec::new();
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
            .unwrap_or_default();
        let product = img.product.clone();
        let firmware = img.version.as_deref().and_then(spelled);
        // a key no build carries, of a modelled product's version no build registers
        let unlisted = match (&img.key, product.as_deref(), img.version.as_deref()) {
            (Some(_), Some(d), Some(v)) if builds.is_empty() => {
                SwVersion::parse_major_minor(v).and_then(|v| Unlisted::of(d, v))
            }
            _ => None,
        };
        let languages = (0..set.members.len())
            .filter(|&j| match set.members.get(j).map(|m| &m.what) {
                Some(What::LanguagePack(l)) => {
                    l.product
                        .as_deref()
                        .zip(product.as_deref())
                        .is_some_and(|(a, b)| same_type(a, b))
                        && l.version.as_deref().and_then(spelled).is_some()
                        && l.version.as_deref().and_then(spelled) == firmware
                }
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
            settings,
            unlisted,
        });
    }
    out
}

/// The reference variant's pack ids of `product` for the procedure of `build`'s recipe
/// ([`crate::recipe::reference_packs`]): the language pack's letter and the content's id (`g`, `g`).
fn reference_ids(product: &'static Product, build: &'static Build) -> Option<(&'static str, &'static str)> {
    let procedure = crate::recipe::of(product, build, &NoLibrary)?.procedure;
    crate::recipe::reference_packs(product, procedure)
}

/// The reference variant's pack ids of the main image `f`'s build: its registered build's, else (a build no product
/// lists) its product's for its rule's procedure.
fn reference_of(f: &Found) -> Option<(&'static str, &'static str)> {
    match f.builds.first() {
        Some((p, b)) => reference_ids(p, b),
        None => f.unlisted.and_then(|u| u.reference_ids()),
    }
}

/// Whether the build the main image `f` is is laid with a content, by its package rule's procedure
/// ([`crate::recipe::lays_content`]). An early package holds none: its variants are its language packs. `true` where no
/// build is known.
pub(crate) fn lays_content(f: &Found) -> bool {
    match f.builds.first() {
        Some((p, b)) => p.package_of(b).map(|(_, rule)| rule.procedure),
        None => f.unlisted.map(|u| u.rule.procedure),
    }
    .is_none_or(crate::recipe::lays_content)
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

/// The lowest product code among `set`'s product-code files that lays the language pack of letter `letter` and the
/// content `content` for the product `product`, with its group.
fn code_of(set: &Set, product: Option<&str>, letter: &str, content: ContentOf<'_>) -> Option<(String, Option<String>)> {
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
                .zip(product)
                .is_none_or(|(a, b)| same_type(a, b))
                && ini.ppm_id.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(letter))
                && match content {
                    ContentOf::None => true,
                    ContentOf::Id(c) => c.is_some_and(|c| {
                        ini.content_package_id
                            .as_deref()
                            .is_some_and(|x| x.eq_ignore_ascii_case(c))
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
    rows.into_iter().next()
}

/// The content a variant lays, as [`code_of`] asks for it.
#[derive(Clone, Copy)]
enum ContentOf<'a> {
    /// The build is laid without one.
    None,
    /// The content of this id, where the set holds one that says it.
    Id(Option<&'a str>),
}

/// The variants the packs of `f` make: each language pack with the content its letter names, or alone for a build laid
/// without a content.
#[must_use]
pub fn variants(set: &Set, f: &Found) -> Vec<SetVariant> {
    let reference = reference_of(f);
    let with_content = lays_content(f);
    f.languages
        .iter()
        .filter_map(|&i| match set.members.get(i).map(|m| &m.what) {
            Some(What::LanguagePack(l)) => Some((i, l.letter.clone())),
            _ => None,
        })
        .map(|(i, id)| {
            let of_id = |want: &str| {
                f.contents.iter().copied().find(|&c| {
                    set.members
                        .get(c)
                        .and_then(|m| content_id(&m.name))
                        .is_some_and(|x| x.eq_ignore_ascii_case(want))
                })
            };
            // the content its letter names, else the one the build's reference variant pairs with this pack (the 3100's
            // pack C with content xc1, as its product codes name them)
            let content = with_content
                .then(|| {
                    of_id(&id).or_else(|| {
                        reference
                            .filter(|(ppm, _)| ppm.eq_ignore_ascii_case(&id))
                            .and_then(|(_, ucp)| of_id(ucp))
                    })
                })
                .flatten();
            let content_name = content
                .and_then(|c| set.members.get(c))
                .and_then(|m| content_id(&m.name));
            let wanted = if with_content {
                ContentOf::Id(content_name)
            } else {
                ContentOf::None
            };
            let coded = code_of(set, f.product.as_deref(), &id, wanted);
            SetVariant {
                reference: reference.is_some_and(|(ppm, ucp)| {
                    ppm.eq_ignore_ascii_case(&id) && content_name.is_none_or(|x| x.eq_ignore_ascii_case(ucp))
                }),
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
            .map(|v| v.id)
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
    let (mcu, ucp, ppm, files) = lay(set, f, content_member, language)?;
    let r = BuildRecipe {
        installer: mcu.clone(),
        dpc: None,
        mcu,
        ucp,
        ppm,
        ..base
    };
    Ok((r, Package::Set(files)))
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
        crate::recipe::of(product, b, &NoLibrary).ok_or_else(|| format!("{build}: not a build this factory makes"))?;
    Ok((product, b, base))
}

/// The content member the variant `v` of `f` is laid with; `None` for a build laid without one.
///
/// # Errors
/// The set does not hold the content the build is laid with.
fn content_of(v: &SetVariant, f: &Found, name: &str) -> Result<Option<usize>, String> {
    if v.content.is_none() && lays_content(f) {
        let firmware = f.firmware.as_deref().unwrap_or_default();
        return Err(format!(
            "V {firmware}'s variant {name}: its content is not among these files"
        ));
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
    let (_, _, base) = registered_base(build, f)?;
    let (mcu, ucp, ppm, files) = lay(set, f, content_of(v, f, slug)?, v.language)?;
    let chosen = v.to_variant(set, ppm.clone(), ucp.clone());
    let spelled = ngfxe_catalogue::ids::read_die_id(&base.build).source;
    let r = BuildRecipe {
        build: ngfxe_catalogue::ids::variant_die_id(build, Some(slug), spelled),
        title: format!("{} · {}", base.title, chosen.name()),
        installer: mcu.clone(),
        dpc: None,
        mcu,
        ucp,
        ppm,
        trust: crate::recipe::Trust::Unverified,
        variant: Some(chosen),
        ..base
    };
    Ok((r, Package::Set(files)))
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
    let (mcu, ucp, ppm, files) = lay(set, f, content_of(v, f, &v.id)?, v.language)?;
    let chosen = v.to_variant(set, ppm.clone(), ucp.clone());
    let m = Members {
        installer: mcu.clone(),
        dpc: None,
        mcu,
        ucp,
        ppm,
    };
    Ok((u.recipe(m, chosen, v.reference)?, Package::Set(files)))
}

/// What [`lay`] reads of a set: the main image's, the content's and the language pack's names in the recipe (the
/// content's empty where there is none), and the files under those names.
type Laid = (String, String, String, Vec<(String, Vec<u8>)>);

/// The set's members a recipe of `f` lays, read under their own names (a second of one name told apart by its index):
/// its main image, the content `content` where it is laid with one, the language pack `language`, then its folder's
/// settings files, each name once. Returns the first three's names and the files.
fn lay(set: &Set, f: &Found, content: Option<usize>, language: usize) -> Result<Laid, String> {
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
    Ok((mcu, ucp, ppm, files))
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
