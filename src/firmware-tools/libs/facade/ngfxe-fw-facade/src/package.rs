// SPDX-License-Identifier: MPL-2.0

//! A data package's members, found the way the emulator's factory sees them: the installer → its PE overlay → the
//! InstallShield set (`…!/@overlay!/Disk1/@is/`) → a solid `.dpc` where the payload sits in one → the named member.
//!
//! - [`find`]: a member by name, breadth first, descending only through transport containers ([`transport`]),
//!   directories and views, never into a payload (a name inside a flash file is never a member).
//! - [`bytes`]: a member's bytes.
//! - [`top_level`]: the files at the top of the installation set (where the factory reads the package's `*.ini`).
//! - [`beside`]: the files beside a member: that directory for a package with no installation set (unpacked into a
//!   folder, or an archive of one).
//! - [`product_folder`]: the folder a product's files lie in, for an installation set that keeps them in one of their
//!   own.
//! - [`flash_set`]: the files Phoenix would flash for a product code, by the package's own manifests (the product-type
//!   INI's flash templates, the product code's INI, `ngfxe-fmt-dp`'s variant resolver), and the MCU version the type
//!   INI states. A package of a build no catalogue lists is read this way, by structure and the tools' identity, never
//!   by a file's name. The product-type INI is looked up by the product's designator (`rh_20.ini` is `RH-20`'s; a
//!   build's image may spell another type's); the product code's INI names its type, which chooses among the products a
//!   package serves.
//! - [`variants()`]: the package's variants: its product-code files read in one walk, each resolved as [`flash_set`]
//!   resolves one, rows that lay the same files as one entry, each distinct pack opened once. [`main_images`]: the main
//!   images those files name, no pack opened. [`variants_beside`]: the variants of a package that holds no main image,
//!   beside the package that does.

use std::collections::VecDeque;

use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
use ngfxe_fmt_dp::resolve::{VariantSelector, resolve};
use ngfxe_fw_core::format::FormatRole;
use ngfxe_fw_core::{Error, FormatId, NodeId, OpCtx, Source};

use crate::Session;

mod engine;
mod variants;

pub use engine::{Edition, EngineFile, EnginePart, Pool, is_named_for, number_of, part_of, stated_version};
/// A language of a pack, as a variant's entry and `identify` name it (the tools' protocol's).
pub use ngfxe_fw_proto::identify::LanguageFacts;
use variants::Files;
pub(crate) use variants::symbian_language;
pub use variants::{PackageVariant, VariantRow, main_images, main_images_or, variants, variants_beside, variants_or};

/// How deep [`find`] descends (format descents and directories).
const MAX_DEPTH: usize = 8;

/// The last segment of a VFS path (a name, or a view such as `@is`).
#[must_use]
pub fn last_segment(path: &str) -> &str {
    path.rsplit(['/', '!']).find(|s| !s.is_empty()).unwrap_or(path)
}

/// Whether a node of `format` carries other files (an installer, an archive, a `.dpc`), as the format declares
/// ([`FormatRole::Transport`]): a walk for a package's members descends it, never a payload. `None` for an id no plain
/// format of the session's registry has (a set format's, `installer.isc`, an `@is` view's): a walk judges that node by
/// what it is (a view, a directory).
#[must_use]
pub fn transport(s: &Session, format: FormatId) -> Option<bool> {
    s.registry().format(format).map(|f| f.role() == FormatRole::Transport)
}

/// Whether the walk descends into `n`: a transport container (an installer, an archive, a `.dpc`) or, of no plain
/// format, the root, a view, a directory.
fn descends(s: &Session, n: NodeId, depth: usize, path: &str, ctx: &OpCtx<'_>) -> bool {
    let format = s.interpretation(n, ctx).ok().flatten().map(|c| c.format);
    match format.and_then(|f| transport(s, f)) {
        Some(t) => t,
        None => depth == 0 || last_segment(path).starts_with('@') || s.node(n).is_ok_and(|x| x.source.is_none()),
    }
}

/// The node named `name` (ASCII case-insensitive) under `root`, breadth first through transport containers, directories
/// and views. A container this build cannot open (an LZX engine cabinet) is passed over: it is not where a payload is.
///
/// # Errors
/// [`Error::NotFound`] when no node has the name; what reading a node's path fails with.
pub fn find(s: &Session, root: NodeId, name: &str, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
    find_by(s, root, &|n, _| n.eq_ignore_ascii_case(name), ctx)
}

/// The first node under `root`, in [`find`]'s order, that `fits` takes by its name and itself.
fn find_by(s: &Session, root: NodeId, fits: &dyn Fn(&str, NodeId) -> bool, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
    let mut q = VecDeque::from([(root, 0usize)]);
    while let Some((n, depth)) = q.pop_front() {
        let path = s.path_of(n)?;
        let path = path.as_str();
        if depth > 0 && fits(last_segment(path), n) {
            return Ok(n);
        }
        if depth > MAX_DEPTH || !descends(s, n, depth, path, ctx) {
            continue;
        }
        if let Ok(kids) = s.children(n, ctx) {
            q.extend(kids.iter().map(|k| (*k, depth.saturating_add(1))));
        }
    }
    Err(Error::NotFound)
}

/// A node's bytes, whole.
///
/// # Errors
/// [`Error::InvalidArg`] for a node without bytes (a directory, a set view); what reading fails with; a node the host
/// cannot hold is [`Error::NoMem`], or [`Error::Limit`] past its address space.
pub fn bytes(s: &Session, n: NodeId) -> Result<Vec<u8>, Error> {
    let node = s.node(n)?;
    let src = node.source.as_ref().ok_or(Error::InvalidArg {
        what: "a node without bytes (a directory or a set view)",
    })?;
    source_bytes(src)
}

/// A source's bytes, whole, through fw-core's bounded read; the facade reads every whole node or space into memory
/// through it.
///
/// # Errors
/// What reading fails with; a buffer the host cannot allocate is [`Error::NoMem`], a source too large for its address
/// space [`Error::Limit`].
pub(crate) fn source_bytes(src: &Source) -> Result<Vec<u8>, Error> {
    ngfxe_fw_core::read::read_upto(src, 0, src.len())
}

/// The files at the top of the package's installation set, `(name, node)` in the set's order: the children of the
/// first InstallShield set view (`@is`) under `root` that carry bytes (directories left out). Empty when the package
/// has no InstallShield set.
///
/// # Errors
/// What walking the package fails with.
pub fn top_level(s: &Session, root: NodeId, ctx: &OpCtx<'_>) -> Result<Vec<(String, NodeId)>, Error> {
    let set = match find(s, root, "@is", ctx) {
        Ok(n) => n,
        Err(Error::NotFound) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    listed(s, set, ctx)
}

/// The files that lie beside the member `name` (ASCII case-insensitive, found as [`find`] finds it) under `root`,
/// `(name, node)` in their directory's order, the member among them: the children with bytes of the node it is listed
/// under (a folder, or the top of its archive or set). For a package with no installation set this is the directory
/// [`top_level`] is for an installer: the one its `*.ini` lie in, beside its flash files. Empty when no node has the
/// name.
///
/// # Errors
/// What walking the package fails with.
pub fn beside(s: &Session, root: NodeId, name: &str, ctx: &OpCtx<'_>) -> Result<Vec<(String, NodeId)>, Error> {
    let Some(folder) = folder_of(s, root, name, ctx)? else {
        return Ok(Vec::new());
    };
    listed(s, folder, ctx)
}

/// The name of the product `designator`'s product-type file (`"NHM-7"`: `nhm_7.ini`).
#[must_use]
pub fn type_file_name(designator: &str) -> String {
    product_type_file_name(designator)
}

/// The folder under `root` that holds the product `designator`'s product-type file (`"NHM-7"`: `nhm_7.ini`). An early
/// package's installation set keeps the product's files in a folder of their own, beside the installer's; [`variants()`]
/// read at that folder reads their table. Where the type file is a member of the solid `.dpc`, it is the `.dpc`'s
/// folder, where the product codes' files lie \[C:fw: the 3100's 05.91, the 6020's 04.10\]. `None` when no node is named
/// so.
///
/// # Errors
/// What walking the package fails with.
pub fn product_folder(s: &Session, root: NodeId, designator: &str, ctx: &OpCtx<'_>) -> Result<Option<NodeId>, Error> {
    product_folder_or(s, root, designator, WithoutTypeFile::Nothing, ctx)
}

/// [`product_folder`]; where no product-type file is there and `without` names rules for such a package, the folder of
/// the first product code's file whose `[ProductInfo] ProductType` is the designator: an operator's package may leave
/// the type file out, its codes naming their files whole \[C:fw: the 6600's 3.44.1, the 7610's 4.0437.4\].
///
/// # Errors
/// As [`product_folder`].
pub fn product_folder_or(
    s: &Session,
    root: NodeId,
    designator: &str,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<Option<NodeId>, Error> {
    let by_type = folder_of(s, root, &product_type_file_name(designator), ctx)?;
    let folder = match by_type {
        Some(f) => f,
        None if without == WithoutTypeFile::Nothing => return Ok(None),
        None => {
            let of_product = |name: &str, n: NodeId| {
                is_code_file_name(name)
                    && bytes(s, n).is_ok_and(|b| {
                        ProductCodeIni::from_ini(&Ini::parse(&b))
                            .and_then(|v| v.product_type)
                            .is_some_and(|t| t.eq_ignore_ascii_case(designator))
                    })
            };
            match find_by(s, root, &of_product, ctx) {
                Ok(n) => match s.node(n)?.parent {
                    Some(f) => f,
                    None => return Ok(None),
                },
                Err(Error::NotFound) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
    };
    if folder != root && is_dpc(last_segment(s.path_of(folder)?.as_str())) {
        return Ok(s.node(folder)?.parent);
    }
    Ok(Some(folder))
}

/// The product type the package under `root` states, with its software's version where it states one: the first
/// product-type file's in [`find`]'s order, or a product code's file's that comes before it. It says whose a package is
/// that holds none of the products asked for: they may lie in a folder of the product's own. `None` where no file states
/// a type.
///
/// # Errors
/// What walking the package fails with.
pub fn type_stated(s: &Session, root: NodeId, ctx: &OpCtx<'_>) -> Result<Option<(String, Option<String>)>, Error> {
    let stated = |name: &str, n: NodeId| {
        if !name.to_ascii_lowercase().ends_with(".ini") {
            return None;
        }
        let ini = Ini::parse(&bytes(s, n).ok()?);
        let by_type = ProductTypeIni::from_ini(&ini).and_then(|t| Some((t.product_type?, t.image_file_version)));
        by_type.or_else(|| {
            let code = is_code_file_name(name)
                .then(|| ProductCodeIni::from_ini(&ini))
                .flatten()?;
            Some((code.product_type?, code.image_file_version))
        })
    };
    match find_by(s, root, &|name, n| stated(name, n).is_some(), ctx) {
        Ok(n) => Ok(stated(last_segment(s.path_of(n)?.as_str()), n)),
        Err(Error::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The files of [`product_folder_or`]'s folder, none where there is none.
fn in_product_folder(
    s: &Session,
    root: NodeId,
    designator: &str,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<Vec<(String, NodeId)>, Error> {
    product_folder_or(s, root, designator, without, ctx)?.map_or_else(|| Ok(Vec::new()), |f| listed(s, f, ctx))
}

/// The directory the member `name` (found as [`find`] finds it) lies in: what [`beside`] lists. `None` when no node has
/// the name.
fn folder_of(s: &Session, root: NodeId, name: &str, ctx: &OpCtx<'_>) -> Result<Option<NodeId>, Error> {
    match find(s, root, name, ctx) {
        Ok(n) => Ok(s.node(n)?.parent),
        Err(Error::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The files with bytes directly in the directory `folder`, `(name, node)` in its order.
fn listed(s: &Session, folder: NodeId, ctx: &OpCtx<'_>) -> Result<Vec<(String, NodeId)>, Error> {
    let mut out = Vec::new();
    for k in s.children(folder, ctx)?.iter() {
        let node = s.node(*k)?;
        if node.source.is_none() {
            continue;
        }
        let path = s.path_of(*k)?;
        out.push((last_segment(path.as_str()).to_owned(), *k));
    }
    Ok(out)
}

/// Whether a file's name `name` is a solid archive's of a package (`flashfiles.dpc`, `archive.dpc`).
pub(crate) fn is_dpc(name: &str) -> bool {
    let tail = name.len().checked_sub(4).filter(|n| *n > 0).and_then(|n| name.get(n..));
    tail.is_some_and(|x| x.eq_ignore_ascii_case(".dpc"))
}

/// What a package flashes for one product (code), as [`flash_set`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlashFiles {
    /// The MCU SW version the product-type INI states (`[Flashing] ImageFileVersion`, `"05.15"`).
    pub version: Option<String>,
    /// The solid archive the members sit in (`flashfiles.dpc`), when they sit in one.
    pub container: Option<String>,
    /// The MCU flash file.
    pub mcu: Option<String>,
    /// The language pack (PPM) of the variant.
    pub ppm: Option<String>,
    /// The content pack (UCP) of the variant.
    pub content: Option<String>,
    /// The product code's description (its group, `"Euro G"`).
    pub group: Option<String>,
    /// The product type the product code's INI names (`[ProductInfo] ProductType`), where a code was given and its INI
    /// names one: a product-type hint where one package holds several products' files.
    pub product_type: Option<String>,
}

/// The files `root`'s package flashes for the product `designator` (`"RH-20"`: the product's own, its product-type
/// INI's name) and, when given, the product code `code` (`"0510966"`; without one, the MCU image alone is named). They
/// are read at the top of `root`'s installation set; where `root` holds none (a [`product_folder`]), beside the
/// product-type INI.
///
/// # Errors
/// [`Error::NotFound`] for a package of another product; what walking or reading the package fails with.
pub fn flash_set(
    s: &Session,
    root: NodeId,
    designator: &str,
    code: Option<&str>,
    ctx: &OpCtx<'_>,
) -> Result<FlashFiles, Error> {
    flash_set_or(s, root, designator, code, WithoutTypeFile::Nothing, ctx)
}

/// What a package that holds no product-type file of its product is read by: nothing (it has no table), or a family's
/// rules for such a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithoutTypeFile {
    /// Nothing: the package has no table, as every family's but WD2's.
    Nothing,
    /// The WD2 packages' rules ([`crate::wd2::type_rules`]).
    Wd2Rules,
}

impl WithoutTypeFile {
    /// The rules for the product `designator`, if any.
    pub(crate) fn rules(self, designator: &str) -> Option<ProductTypeIni> {
        match self {
            WithoutTypeFile::Nothing => None,
            WithoutTypeFile::Wd2Rules => crate::wd2::type_rules(designator),
        }
    }
}

/// [`flash_set`], with the rules `without` names where the package holds no product-type file of the designator (as
/// [`variants_or`]).
///
/// # Errors
/// As [`flash_set`].
pub fn flash_set_or(
    s: &Session,
    root: NodeId,
    designator: &str,
    code: Option<&str>,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<FlashFiles, Error> {
    // the folder's files, then the members of each solid .dpc among them
    let type_file = product_type_file_name(designator);
    let files = Files::of(s, root, designator, without, ctx)?;
    let t = match (files.settings(&type_file), without.rules(designator)) {
        (Some(type_ini), _) => ProductTypeIni::from_ini(&Ini::parse(&bytes(s, type_ini)?)).ok_or(Error::NotFound)?,
        (None, Some(t)) if files.has_codes() => t,
        (None, _) => return Err(Error::NotFound),
    };
    let v = match code.and_then(|c| files.settings(&format!("{c}.ini"))) {
        Some(k) => ProductCodeIni::from_ini(&Ini::parse(&bytes(s, k)?)),
        None => None,
    };
    let sel = match code {
        Some(c) => VariantSelector::Code(c.to_owned()),
        None => VariantSelector::Letter(t.default_ppm_id.clone().unwrap_or_default()),
    };
    let set = resolve(&t, v.as_ref(), &sel, &files.folder());
    let mcu = set.mcu.file.clone();
    let container = mcu
        .as_deref()
        .and_then(|m| files.member(m))
        .and_then(|(_, dpc)| dpc.map(str::to_owned));
    Ok(FlashFiles {
        version: t.image_file_version.clone(),
        container,
        mcu,
        ppm: code.and(set.ppm.file.clone()),
        content: code.and(set.content.file.clone()),
        product_type: v.as_ref().and_then(|v| v.product_type.clone()),
        group: v.and_then(|v| v.description),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ngfxe_bytes::{IoError, ReadAt};
    use ngfxe_fw_core::{Error, Source};

    use super::source_bytes;

    /// A source that says it holds more bytes than any allocation can (past `isize::MAX`).
    struct Vast;

    impl ReadAt for Vast {
        fn len(&self) -> u64 {
            1 << 63
        }

        fn read_at(&self, _off: u64, _buf: &mut [u8]) -> Result<usize, IoError> {
            Ok(0)
        }
    }

    /// A whole read the host cannot hold is refused as an error, never an abort or a panic.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn a_whole_read_the_host_cannot_hold_is_refused() {
        let src: Source = Arc::new(Vast);
        assert_eq!(source_bytes(&src), Err(Error::NoMem { wanted: 1 << 63 }));
    }
}
