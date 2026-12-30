// SPDX-License-Identifier: MPL-2.0

//! A build's inputs, taken out of its installer and the corpus in process through the tools' facade
//! (`ngfxe-fw-facade`): no Python, no extraction to disk (`tests/tests/dct4_chain.rs` holds the chain).
//!
//! | Input | What | Here |
//! |---|---|---|
//! | the package | one file ([`Package::One`]): the installer, the installer inside a `.zip`, or the unpacked flash files as one `.zip` or `.7z` (the three forms `tests/tests/factory.rs` tests), opened in a facade session; or a set of files ([`Package::Set`]: loose flash files, an unpacked or installed folder's) | members by name: [`ngfxe_fw_facade::package::find`], or the set's identification ([`crate::set`]) |
//! | the variant's own package | a second installer, where the build's pins name one: the members the package lacks are found in it | `Members` |
//! | the flash loader | where the recipe names one: the phone's own package, or another type's | its one member, by name and digest: [`loader`] |
//! | the MCU image | the corpus's copy when the recipe names one, else the package's MCU container decrypted (kept only when the stored checksum closes) | [`ngfxe_fw_facade::decrypt::decrypt_file`] |
//! | the windows | the UCP and PPM containers flattened, with the language pack's base and erase areas; a language pack the MCU image's header has the phone read enciphered, deciphered with the image's own key; for `dct4-tiku`, the little-endian content and language packs, each with its base and erase areas. A lay without a content (`dct4-ppm`) reads none | [`ngfxe_fw_facade::window::window_of`], [`ngfxe_fw_facade::window::placed`] |
//! | the content image | for `dct4-image`: its container flattened at its CPU base, with its erase areas, and the MCU container's areas | [`ngfxe_fw_facade::phoenix::FlashFile`] |
//! | the PMM | the `.pm` imported over the MCU image as a flat PMM (SW type `auto`); without a product file, the records the factory makes for the product (`PackageRule::made`, as [`crate::recipe::made_text`]) with what its SW-type rule derives from the image, at the writer's base; with neither, no store | [`ngfxe_fw_facade::pm::import`] |
//! | the delay | the first `*.ini` stating `BeforeExtractDelay` at the package's top level (with no installation set, beside its MCU image; for a set, among its files; for `dct4-tiku`, also beside its `.dpc`, the product's folder), else the procedure's own: 5000 ms, for `dct4-tiku` 6500 | [`crate::procedure::dct4::before_extract_delay`] |
//! | a core and its variant | for the WD2 procedure (with the feature `wd2`): the MCU member and the language-pack member read whole, laid as Phoenix flashes them and checked by its module | `Members`, `crate::procedure::dct4_wd2` |
//! | an application engine's files | for `dct4-ape` (with the feature `upp-omap1`): each read whole, as its flash loader takes them | `Members`, `crate::procedure::dct4_ape` |

use ngfxe_bytes::Memory;
use ngfxe_desc::{LoaderPin, SwTypeRule};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Limits, NodeId, OpCtx};
use ngfxe_fw_facade::decrypt::DataCipher;
use ngfxe_fw_facade::die::{ContainerAreas, DieLayout, Nor, Placed};
use ngfxe_fw_facade::window::Pack;
use ngfxe_fw_facade::{Config, HostServices, Session};

use crate::error::{FactoryError, Stage};
use crate::host::{FileError, Host};
use crate::procedure::dct4::{self, BEFORE_EXTRACT_MS};
use crate::procedure::dct4_tiku::{BEFORE_EXTRACT_MS as LE_PACKS_BEFORE_EXTRACT_MS, PROCEDURE as LE_PACKS};
use crate::recipe::{BuildRecipe, Loader};
use crate::stamp::{Fingerprint, fingerprint};

/// A package as the factory is given it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Package {
    /// One file: the installer, or an archive of it or of its unpacked files, where the recipe's members are found by
    /// name.
    One(Vec<u8>),
    /// A set of files, each `(name, bytes)`: the members a set's identification chose, under the names the recipe gives
    /// them, and the `.ini` files of their folder.
    Set(Vec<(String, Vec<u8>)>),
}

/// The files a recipe names, read (the cache key's inputs).
#[derive(Clone, Debug)]
pub struct Files {
    /// The package.
    pub package: Package,
    /// The variant's own package, when the recipe names its installer ([`BuildRecipe::variant_installer`]).
    pub variant_package: Option<Package>,
    /// The package the flash loader is taken from, when the recipe names one ([`BuildRecipe::loader`]).
    pub loader_package: Option<Package>,
    /// The `.pm`'s bytes, when the recipe names one.
    pub pm: Option<Vec<u8>>,
    /// The corpus MCU image's bytes, when the recipe names one.
    pub corpus_mcu: Option<Vec<u8>>,
}

impl Files {
    /// Reads the files `r` names from the host's roots.
    ///
    /// # Errors
    /// [`FactoryError::Absent`] for a root or a file that is not there (a skip, not a failure);
    /// [`FactoryError::Failed`] for one that does not read.
    pub fn read(r: &BuildRecipe, host: &dyn Host) -> Result<Files, FactoryError> {
        fn get<T>(what: &str, res: Result<T, FileError>) -> Result<T, FactoryError> {
            res.map_err(|e| match e {
                FileError::Absent(why) => FactoryError::Absent(format!("{what} absent: {why}")),
                FileError::Unreadable(why) => FactoryError::failed(Stage::Inputs, format!("{what}: {why}")),
            })
        }
        Ok(Files {
            package: get("installer", host.package(&r.installer))?,
            variant_package: match &r.variant_installer {
                Some(p) => Some(get("variant-installer", host.package(p))?),
                None => None,
            },
            loader_package: match &r.loader {
                Some(l) => Some(host.package(&l.installer).map_err(|e| loader_absent(r, l, e))?),
                None => None,
            },
            pm: match &r.pm {
                Some(p) => Some(get("pm", host.corpus(p))?),
                None => None,
            },
            corpus_mcu: match &r.corpus_mcu {
                Some(p) => Some(get("corpus-mcu", host.corpus(p))?),
                None => None,
            },
        })
    }

    /// Their fingerprints, keyed `installer`, `variant-installer`, `pm` and `corpus-mcu` as the recorded stamps key
    /// them: each file that is there, so a die laid without a product file keys no `pm`, nor one laid from a single
    /// installer a `variant-installer`. The loader's package has none: the key names the loader by its own digest, and
    /// any package that holds it gives the same die. A set's files are keyed by name (`set/<name>`) in place of `installer`.
    #[must_use]
    pub fn fingerprints(&self) -> Vec<(String, Fingerprint)> {
        let of = |role: &str, p: &Package| match p {
            Package::One(b) => vec![(String::from(role), fingerprint(b))],
            Package::Set(files) => files
                .iter()
                .map(|(n, b)| (format!("set/{n}"), fingerprint(b)))
                .collect(),
        };
        let mut v = of("installer", &self.package);
        if let Some(p) = &self.variant_package {
            v.extend(of("variant-installer", p));
        }
        if let Some(pm) = &self.pm {
            v.push((String::from("pm"), fingerprint(pm)));
        }
        if let Some(m) = &self.corpus_mcu {
            v.push((String::from("corpus-mcu"), fingerprint(m)));
        }
        v
    }
}

/// What a person still gives for the build of `r`, whose flash loader is in another phone's package: which phone's, for
/// what, and the names of those known to hold it. The one place these words are.
pub(crate) fn loader_wanted(r: &BuildRecipe, l: &Loader) -> String {
    let mut products = ngfxe_catalogue::CATALOGUE.products();
    let phone = match products.find(|p| p.designator == r.product) {
        Some(p) => p.model_name(),
        None => &r.product,
    };
    let names: Vec<&str> = l.pin.packages.iter().map(|p| p.name).collect();
    format!(
        "The {phone} also needs the package of the {} for its flash loader: add {}",
        l.pin.of,
        names.join(" or ")
    )
}

/// Why the flash loader's package is not read, for a person.
fn loader_absent(r: &BuildRecipe, l: &Loader, e: FileError) -> FactoryError {
    let words = loader_wanted(r, l);
    match e {
        FileError::Absent(why) => FactoryError::Absent(format!("{words}: {why}")),
        FileError::Unreadable(why) => FactoryError::failed(Stage::Inputs, format!("{words}: {why}")),
    }
}

/// The flash loader `pin` names among what `from` holds of the open package `s`, with its name there: the first member
/// of its names that has its size and SHA-256; `None` where there is none.
pub(crate) fn loader_in(s: &Session, from: NodeId, pin: &LoaderPin, ctx: &OpCtx<'_>) -> Option<(String, Vec<u8>)> {
    pin.members.iter().find_map(|m| {
        let n = ngfxe_fw_facade::package::find(s, from, m, ctx).ok()?;
        let b = ngfxe_fw_facade::package::bytes(s, n).ok()?;
        is_loader(pin, &fingerprint(&b)).then(|| (String::from(*m), b))
    })
}

/// Whether a file `is` the flash loader of `pin`, by its size and SHA-256.
pub(crate) fn is_loader(pin: &LoaderPin, is: &Fingerprint) -> bool {
    (is.size, is.sha256.as_str()) == (pin.digest.size, pin.digest.sha256)
}

/// The flash loader of `r` ([`BuildRecipe::loader`]): the one member taken from its package, found by its names and
/// held to its size and SHA-256. Nothing else of that package is read.
///
/// # Errors
/// [`FactoryError::Failed`] at the inputs: a recipe that names none, a package not given or that does not open, one
/// with no member of those names, and a member that is another file.
pub fn loader(r: &BuildRecipe, files: &Files) -> Result<Vec<u8>, FactoryError> {
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let (Some(l), Some(package)) = (&r.loader, &files.loader_package) else {
        return Err(fail(format!("{}: no package for its flash loader", r.build)));
    };
    let members = Members::of(r, &l.installer, None, package, false)?;
    let mut other = None;
    for &m in l.pin.members {
        let Some(b) = members.own(m)? else { continue };
        let is = fingerprint(&b);
        if is_loader(&l.pin, &is) {
            return Ok(b);
        }
        other.get_or_insert((m, is));
    }
    Err(fail(match other {
        Some((m, is)) => format!(
            "{m} in {} is not the flash loader the {} is laid with: {} bytes, SHA-256 {}",
            members.name, r.product, is.size, is.sha256
        ),
        None => format!(
            "{} holds no flash loader ({}): a package of the {} is needed for it",
            members.name,
            l.pin.members.join(" or "),
            l.pin.of
        ),
    }))
}

/// How the MCU image was obtained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McuHow {
    /// The corpus's decrypted image, as the recipe names it.
    Corpus,
    /// Decrypted here from the package's container, its MCU checksum closed.
    Decrypted {
        /// How the key was recovered (`anchor4`, …).
        method: String,
    },
    /// Decrypted here from the package's container, its key proven by Nokia's ROM digests (a core whose window stores
    /// no checksum, as a WD2 core's).
    Proven {
        /// How the key was recovered (`Statistical`).
        method: String,
    },
}

/// Where a container's CPU space is laid, and the areas it erases (inclusive ends).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    /// Its CPU base.
    pub base: u32,
    /// Its erase areas.
    pub areas: Vec<(u32, u32)>,
}

/// A store laid in the permanent memory's area before the phone's first start: a flat PMM and where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pmm {
    /// The flat PMM.
    pub flat: Vec<u8>,
    /// Its base, as the writer gives it (`0x01A00000` for a product file's store).
    pub base: u32,
}

/// Everything the stages lay: the MCU image, the two windows, the flat PMM when there is one, and when the
/// extraction is sent.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// The decrypted MCU image.
    pub mcu: Vec<u8>,
    /// How it was obtained.
    pub mcu_how: McuHow,
    /// The MCU container's erase areas, read for `dct4-image`, `dct4-areas`, `dct4-ppm`, `dct4-tiku`, `dct4-wd2` and
    /// `dct4-ape` (empty for `dct4`).
    pub mcu_areas: Vec<(u32, u32)>,
    /// The content: the UCP window, the content image flattened (`dct4-image`), or the TIKU content pack's window
    /// (`dct4-tiku`). Empty for a lay without one (`dct4-ppm`; `dct4-wd2`, whose variant is the whole pack).
    pub ucp: Vec<u8>,
    /// Where the content image is laid and the areas it erases (`dct4-image`; `None` for a UCP window).
    pub content_image: Option<At>,
    /// The PPM (language pack) window; for `dct4-wd2`, the variant's extension ROM.
    pub ppm: Vec<u8>,
    /// The language pack's and the content's flash files as the package holds them: their sizes and SHA-256s (a
    /// variant's stamp names them). The content's is of no bytes for a lay without one.
    pub pack_files: (Fingerprint, Fingerprint),
    /// Where the language pack's container lays it and the areas it erases (`None` for a bare window).
    pub ppm_at: Option<At>,
    /// Where a TIKU content pack's container lays it and the areas it erases (`dct4-tiku`; `None` otherwise).
    pub ucp_at: Option<At>,
    /// The NAI file, where the recipe names one ([`BuildRecipe::nai`]): its bytes, deciphered, and where its container
    /// lays them.
    pub nai: Option<(Vec<u8>, At)>,
    /// The store laid before the first start: a product file's records, or without one the records the factory makes
    /// and what the recipe's SW-type rule derives from the image. `None`: nothing is laid, the area stays erased and
    /// the phone writes its own content.
    pub pmm: Option<Pmm>,
    /// The package's `BeforeExtractDelay` (ms).
    pub before_extract_ms: u32,
    /// Where it was read: an INI's name, or `default`.
    pub before_extract_from: String,
}

impl Inputs {
    /// The die's layout for these inputs on `nor`: the image's own (its header's window) with the containers' erase
    /// areas, the MCU container's and, where a procedure places them, the language pack's `window` and the content
    /// image's `content`.
    ///
    /// # Errors
    /// [`FactoryError::Failed`] at the inputs, in the layout's words.
    pub(crate) fn layout(
        &self,
        nor: Nor,
        window: Option<Placed<'_>>,
        content: Option<Placed<'_>>,
    ) -> Result<DieLayout, FactoryError> {
        let areas = ContainerAreas {
            mcu: &self.mcu_areas,
            window,
            content,
        };
        DieLayout::of_image(&self.mcu, nor)
            .with_areas(&areas)
            .map_err(|e| FactoryError::failed(Stage::Inputs, format!("the layout: {e}")))
    }
}

/// The length of `b` as a layout counts it: 32 bits, saturating.
pub(crate) fn len32(b: &[u8]) -> u32 {
    u32::try_from(b.len()).unwrap_or(u32::MAX)
}

fn fw_err(stage: Stage, what: &str, e: &ngfxe_fw_core::Error) -> FactoryError {
    FactoryError::failed(stage, format!("{what}: {e}"))
}

/// A package's members as a recipe takes them: found by name in one file, through its `.dpc` where the recipe has one,
/// or taken from a set by name; and the package's `.ini` files the delay is read from. A member the package lacks is
/// taken from the variant's own, where the recipe names one.
pub(crate) struct Members<'p> {
    from: From<'p>,
    /// The variant's own package's members.
    variant: Option<Box<Members<'p>>>,
    /// The `.ini` files: the installation set's top level, the files beside the MCU image, or a set's.
    pub(crate) inis: Vec<(String, Vec<u8>)>,
    /// The package's name, for messages.
    name: String,
}

/// Where a [`Members`]' members are found.
enum From<'p> {
    /// One file opened in a facade session: the node the members are found under (the root, or the `.dpc`).
    One { s: Box<Session>, from: NodeId },
    /// A set's files, by name.
    Set(&'p [(String, Vec<u8>)]),
}

/// Whether `n` names an `.ini` file.
pub(crate) fn is_ini(n: &str) -> bool {
    n.len() > 4 && n.get(n.len() - 4..).is_some_and(|x| x.eq_ignore_ascii_case(".ini"))
}

/// Opens the one-file package `bytes`, named `name`, in a new facade session (read, never executed): the session and
/// the package's root. For reading a person's files; a build's own inputs are opened by [`gather`], whose messages name
/// the installer's path.
///
/// # Errors
/// `a session: …` where no session starts, `<name>: …` where the package does not open.
pub(crate) fn open_package(name: &str, bytes: &[u8]) -> Result<(Session, NodeId), String> {
    let s = Session::new(Config::default(), HostServices::default()).map_err(|e| format!("a session: {e}"))?;
    let root = open_beside(&s, name, bytes)?;
    Ok((s, root))
}

/// Opens the one-file package `bytes`, named `name`, in the session `s` beside what it holds: the package's root.
///
/// # Errors
/// `<name>: …` where the package does not open.
pub(crate) fn open_beside(s: &Session, name: &str, bytes: &[u8]) -> Result<NodeId, String> {
    let d = DefaultCtx::default();
    s.open_source(Memory::source(bytes.to_vec()), name, &d.ctx())
        .map_err(|e| format!("{name}: {e}"))
}

impl<'p> Members<'p> {
    /// The members of `r`'s packages; `product_folder`: the `.ini` files beside its `.dpc` (the product's folder) are
    /// read too.
    pub(crate) fn open(r: &BuildRecipe, files: &'p Files, product_folder: bool) -> Result<Members<'p>, FactoryError> {
        let variant = match (&r.variant_installer, &files.variant_package) {
            (Some(at), Some(p)) => Some(Box::new(Members::of(r, at, None, p, false)?)),
            _ => None,
        };
        Ok(Members {
            variant,
            ..Members::of(r, &r.installer, r.dpc.as_deref(), &files.package, product_folder)?
        })
    }

    /// The members of one of `r`'s packages, `package`: the installer at `installer`, its payload in `dpc` where it has
    /// one.
    fn of(
        r: &BuildRecipe,
        installer: &str,
        dpc: Option<&str>,
        package: &'p Package,
        product_folder: bool,
    ) -> Result<Members<'p>, FactoryError> {
        let name = installer.rsplit('/').next().unwrap_or(installer).to_owned();
        let bytes = match package {
            Package::One(b) => b,
            Package::Set(files) => {
                let inis = files.iter().filter(|(n, _)| is_ini(n)).cloned().collect();
                return Ok(Members {
                    from: From::Set(files),
                    variant: None,
                    inis,
                    name,
                });
            }
        };
        let s = Session::new(Config::default(), HostServices::default())
            .map_err(|e| fw_err(Stage::Inputs, "a session", &e))?;
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let root = s
            .open_source(Memory::source(bytes.clone()), &name, &ctx)
            .map_err(|e| fw_err(Stage::Inputs, installer, &e))?;
        // the delay: from the installation set's top level, as the extraction lays it out; for a package with no
        // installation set (its flash files unpacked into a folder, or an archive of one), from the files beside its
        // MCU image
        let mut top = ngfxe_fw_facade::package::top_level(&s, root, &ctx)
            .map_err(|e| fw_err(Stage::Inputs, "the package", &e))?;
        if top.is_empty() {
            top = ngfxe_fw_facade::package::beside(&s, root, &r.mcu, &ctx)
                .map_err(|e| fw_err(Stage::Inputs, "the package", &e))?;
        }
        // a package that states its flashing in the product's folder, beside its `.dpc` (the 6230's `RH_12.ini`)
        if product_folder && let Some(dpc) = dpc {
            top.extend(
                ngfxe_fw_facade::package::beside(&s, root, dpc, &ctx)
                    .map_err(|e| fw_err(Stage::Inputs, "the package", &e))?,
            );
        }
        let mut inis: Vec<(String, Vec<u8>)> = Vec::new();
        for (n, node) in &top {
            if is_ini(n) {
                inis.push((
                    n.clone(),
                    ngfxe_fw_facade::package::bytes(&s, *node).map_err(|e| fw_err(Stage::Inputs, n, &e))?,
                ));
            }
        }
        // the members, through the .dpc when the payload sits in one
        let from: NodeId = match dpc {
            Some(dpc) => ngfxe_fw_facade::package::find(&s, root, dpc, &ctx)
                .map_err(|_| FactoryError::failed(Stage::Inputs, format!("{dpc} is not in {name}")))?,
            None => root,
        };
        Ok(Members {
            from: From::One { s: Box::new(s), from },
            variant: None,
            inis,
            name,
        })
    }

    /// The member `m`'s bytes: the package's, else the variant's own package's.
    pub(crate) fn member(&self, m: &str) -> Result<Vec<u8>, FactoryError> {
        if let Some(b) = self.own(m)? {
            return Ok(b);
        }
        let variant = self.variant.as_deref();
        if let Some(b) = variant.map(|v| v.own(m)).transpose()?.flatten() {
            return Ok(b);
        }
        let of = variant.map_or_else(String::new, |v| format!(" or {}", v.name));
        Err(FactoryError::failed(
            Stage::Inputs,
            format!("{m} is not in {}{of}", self.name),
        ))
    }

    /// The bytes of the member `m` of this package alone; `None` where it has none of the name.
    fn own(&self, m: &str) -> Result<Option<Vec<u8>>, FactoryError> {
        match &self.from {
            From::One { s, from } => {
                let d = DefaultCtx::default();
                let Ok(n) = ngfxe_fw_facade::package::find(s, *from, m, &d.ctx()) else {
                    return Ok(None);
                };
                ngfxe_fw_facade::package::bytes(s, n)
                    .map(Some)
                    .map_err(|e| fw_err(Stage::Inputs, m, &e))
            }
            From::Set(files) => Ok(files
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(m))
                .map(|(_, b)| b.clone())),
        }
    }
}

/// The store a recipe lays: the product file's records with what the SW-type rule adds; without a product file, the
/// records the factory makes and the rule's record (either over an empty set); without any, none. `sectors`: the erase
/// sectors of the flash it is laid on, where the image's device record is chosen by them; none: its first record.
pub(crate) fn store(
    r: &BuildRecipe,
    mcu: &[u8],
    pm: Option<&[u8]>,
    sectors: Vec<(u32, u32)>,
) -> Result<Option<Pmm>, FactoryError> {
    if pm.is_none() && r.sw_type.is_none() && r.made.is_empty() {
        return Ok(None);
    }
    // without a product file, the records the factory makes, as a product file's text (the project's own)
    let made = crate::recipe::made_text(r.made);
    let pm = pm.or_else(|| (!made.is_empty()).then_some(made.as_bytes()));
    let opts = ngfxe_fw_facade::pm::ImportOptions {
        sw_type: r.sw_type.map(|t| match t {
            SwTypeRule::FromImage => ngfxe_fw_facade::pm::SwType::Auto,
        }),
        sectors,
        ..ngfxe_fw_facade::pm::ImportOptions::default()
    };
    let what = r.pm.as_deref().unwrap_or("the store without a product file");
    let written = ngfxe_fw_facade::pm::import(mcu, &ngfxe_fw_facade::pm::read(pm.unwrap_or_default()), &opts)
        .map_err(|e| fw_err(Stage::Inputs, what, &e))?;
    Ok(Some(Pmm {
        flat: written.flat,
        base: written.base,
    }))
}

/// The MCU image of a recipe: its plaintext, how it was obtained, and what its build's data files are read with where
/// it was decrypted here.
pub(crate) struct Main {
    pub(crate) plain: Vec<u8>,
    pub(crate) how: McuHow,
    cipher: Option<DataCipher>,
}

/// `r`'s MCU image: the corpus's copy where the recipe names one, else the package's container `file` decrypted.
/// `linked_at`: the flash address the lay wants the image linked at, where it holds the container to one.
pub(crate) fn main_image(
    r: &BuildRecipe,
    corpus: Option<&Vec<u8>>,
    file: impl FnOnce() -> Result<Vec<u8>, FactoryError>,
    limits: &Limits,
    linked_at: Option<u32>,
) -> Result<Main, FactoryError> {
    if let Some(m) = corpus {
        return Ok(Main {
            plain: m.clone(),
            how: McuHow::Corpus,
            cipher: None,
        });
    }
    let c =
        ngfxe_fw_facade::phoenix::FlashFile::parse(file()?, limits).map_err(|e| fw_err(Stage::Inputs, &r.mcu, &e))?;
    let dec = ngfxe_fw_facade::decrypt::decrypt_file(&c, &ngfxe_fw_facade::decrypt::DecryptOpts::default())
        .map_err(|e| fw_err(Stage::Inputs, &format!("decrypting {}", r.mcu), &e))?;
    if !ngfxe_fw_facade::decrypt::checksum_closes(&dec.report) {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!("decrypted {}: the MCU checksum does not close", r.mcu),
        ));
    }
    if let Some(at) = linked_at.filter(|&at| at != dec.base) {
        return Err(FactoryError::failed(
            Stage::Inputs,
            format!(
                "{}: its CPU space starts at 0x{:08X}, not at 0x{at:08X}",
                r.mcu, dec.base
            ),
        ));
    }
    let method = match dec.report.key {
        ngfxe_fw_core::KeyState::Recovered(m) => format!("{m:?}"),
        _ => String::from("unknown"),
    };
    Ok(Main {
        cipher: dec.data_cipher(),
        plain: dec.plain,
        how: McuHow::Decrypted { method },
    })
}

/// How long after its start the phone is sent the extraction, in ms, and where that was read: the settings file among
/// `inis` that states it, else what the packages of the procedure's phones state: one wait for those with both packs
/// little-endian (`le_packs`), one for the others. Loose flash files come without one.
fn extraction_delay(le_packs: bool, inis: &[(String, Vec<u8>)]) -> (u32, String) {
    dct4::before_extract_delay(inis.iter().map(|(n, b)| (n.as_str(), b.as_slice()))).unwrap_or_else(|| {
        let ms = if le_packs {
            LE_PACKS_BEFORE_EXTRACT_MS
        } else {
            BEFORE_EXTRACT_MS
        };
        (ms, String::from("default"))
    })
}

/// Takes the recipe's inputs out of its files.
///
/// # Errors
/// [`FactoryError::Failed`] naming the input: a member not in the package, a container that does not flatten to a
/// window, an MCU whose decryption does not verify or whose checksum does not close, a `.pm` the image's PMM refuses.
pub fn gather(r: &BuildRecipe, files: &Files) -> Result<Inputs, FactoryError> {
    // `dct4-tiku`: both packs little-endian windows, each laid where its container lays it; the package's flashing
    // stated in the product's folder; the image linked at flash address 0
    let le_packs = r.procedure == LE_PACKS;
    let members = Members::open(r, files, le_packs)?;
    let (before_extract_ms, before_extract_from) = extraction_delay(le_packs, &members.inis);
    let member = |m: &str| members.member(m);
    // the limits the containers are parsed under: the factory's sessions' (`Config::default()`'s)
    let limits = Limits::default();
    // the content: a UCP window, or (dct4-image) a content image at its container's base, or (dct4-tiku) a
    // little-endian content pack at its container's base, or (dct4-ppm) none
    let image = r.procedure == crate::procedure::dct4_image::PROCEDURE;
    let ppm_only = !crate::recipe::lays_content(r.procedure);
    let ucp_file = if ppm_only { Vec::new() } else { member(&r.ucp)? };
    let ppm_file = member(&r.ppm)?;
    let pack_files = (fingerprint(&ppm_file), fingerprint(&ucp_file));
    // a TIKU image is linked at flash address 0, where the bring-up lay puts it
    let linked_at = le_packs.then_some(0);
    let main = main_image(r, files.corpus_mcu.as_ref(), || member(&r.mcu), &limits, linked_at)?;
    let mut ucp_at = None;
    let (ucp, content_image) = if ppm_only {
        (Vec::new(), None)
    } else if le_packs {
        let w = ngfxe_fw_facade::window::placed(ucp_file, &limits, Pack::Content)
            .map_err(|e| fw_err(Stage::Inputs, &r.ucp, &e))?;
        ucp_at = w.base.map(|base| At {
            base,
            areas: w.erase_areas.clone(),
        });
        (w.bytes, None)
    } else if image {
        let c = ngfxe_fw_facade::phoenix::FlashFile::parse(ucp_file, &limits)
            .map_err(|e| fw_err(Stage::Inputs, &r.ucp, &e))?;
        let (base, flat) = c.flash_cpu_bytes().map_err(|e| fw_err(Stage::Inputs, &r.ucp, &e))?;
        (
            flat,
            Some(At {
                base,
                areas: c.erase_areas(),
            }),
        )
    } else {
        let w = ngfxe_fw_facade::window::window(ucp_file, &limits).map_err(|e| fw_err(Stage::Inputs, &r.ucp, &e))?;
        (w.bytes, None)
    };
    let ppm = if le_packs {
        ngfxe_fw_facade::window::placed(ppm_file, &limits, Pack::Language)
    } else {
        ngfxe_fw_facade::window::window_of(ppm_file, &limits, || main.cipher.clone())
    }
    .map_err(|e| fw_err(Stage::Inputs, &r.ppm, &e))?;
    let ppm_at = ppm.base.map(|base| At {
        base,
        areas: ppm.erase_areas.clone(),
    });
    // the MCU container's erase areas: the permanent memory's area among them (the layouts of dct4-image, dct4-areas
    // and dct4-ppm)
    let mcu_areas = if image || le_packs || ppm_only || r.procedure == crate::procedure::dct4_areas::PROCEDURE {
        ngfxe_fw_facade::phoenix::FlashFile::parse(member(&r.mcu)?, &limits)
            .map_err(|e| fw_err(Stage::Inputs, &r.mcu, &e))?
            .erase_areas()
    } else {
        Vec::new()
    };
    // the NAI file, where the recipe names one: a data file like the pack, laid where its container puts it
    let nai = match &r.nai {
        Some(n) => {
            let w = ngfxe_fw_facade::window::nai(member(n)?, &limits, || main.cipher.clone())
                .map_err(|e| fw_err(Stage::Inputs, n, &e))?;
            let base = w.base.unwrap_or_default();
            Some((
                w.bytes,
                At {
                    base,
                    areas: w.erase_areas,
                },
            ))
        }
        None => None,
    };
    let pmm = store(r, &main.plain, files.pm.as_deref(), Vec::new())?;
    Ok(Inputs {
        mcu: main.plain,
        mcu_how: main.how,
        mcu_areas,
        ucp,
        content_image,
        ppm: ppm.bytes,
        pack_files,
        ppm_at,
        ucp_at,
        nai,
        pmm,
        before_extract_ms,
        before_extract_from,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package's own word comes first; flash files without their settings file get what their phone's package states,
    /// so that they make the same image as the package.
    #[test]
    fn the_extraction_waits_as_the_package_states_it() {
        let ini = |name: &str, text: &str| (String::from(name), text.as_bytes().to_vec());
        let stated = [
            ini("other.ini", "[Flashing]\r\n"),
            ini("product.ini", "BeforeExtractDelay=7000\r\n"),
        ];
        for le_packs in [false, true] {
            assert_eq!(extraction_delay(le_packs, &stated), (7000, String::from("product.ini")));
        }
        let none = (String::from("default"), &stated[..1]);
        assert_eq!(extraction_delay(false, none.1), (5000, none.0.clone()));
        assert_eq!(extraction_delay(true, none.1), (6500, none.0));
    }
}
