// SPDX-License-Identifier: MPL-2.0

//! The variant resolver: which files Phoenix flashes for one product code of a data package (the MCU image, the PPM,
//! the content package, the NAI and ADSP images), as a pure function of the product-type INI, the product-code INI and
//! the product folder's file names.
//!
//! ```text
//! mcu = V[Flashing].ImageFile  or  subst(T[Flashing].ImageFile, McuSwId)     NONE in T and nothing in V: not flashed
//! ppm = V[ProductInfo].PPMFile or  subst(T.PPMFile, PpmId)
//! cnt = V[ContentPackage].FileName or V.ContentFile or subst(T.ContentFile, ContentPackageId)
//! nai = subst(T.NaiFile1, NaiId1);  adsp_k = subst(T.Adsp{,Cp,Cp2}File, Adsp{Sw,Cp,Cp2}Id)
//! subst(p, id) = id if p == "?" else p with every '?' replaced by the whole id
//! ```
//!
//! Names in a manifest may be absolute (`C:\Program Files\Nokia\Phoenix\Products\rh-20\…`), carry the
//! `<PhoenixReplacementPath>` macro, or be bare; the product-relative part is looked up. The folder is matched
//! case-insensitively (Windows semantics): an exact name is `Pattern`; an id that is itself a file name is `Literal`; a
//! single file ending with the id is `Suffix`; otherwise the target is `Missing` with its reason, never an error
//! ("references to absent files are normal"). A variant whose product code names a `McuSwId` (the multi-SW DPs) looks
//! in the `<McuSwId>` sub-directory first. The measured acceptance: 432 of 434 codes of four DPs resolve in their own
//! DP, the two exceptions being a dangling variant (RH-30 16.0 "Setar Aruba") and a minor DP that needs its major
//! (17.1).

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::manifest::{ProductCodeIni, ProductTypeIni};

/// A product folder's file names, a list of product-relative names (`/`-separated), looked up the way Windows does
/// (ASCII case-insensitive).
#[derive(Clone, Debug, Default)]
pub struct Folder {
    names: Vec<String>,
    lower: BTreeMap<String, usize>,
}

fn norm(name: &str) -> String {
    name.replace('\\', "/").trim_matches('/').to_ascii_lowercase()
}

impl Folder {
    /// A folder of `names`; a later name that differs only in case from an earlier one replaces it (later layers win).
    #[must_use]
    pub fn new<I, S>(names: I) -> Folder
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut f = Folder::default();
        for n in names {
            let n: String = n.into();
            let key = norm(&n);
            match f.lower.get(&key) {
                Some(&i) => {
                    if let Some(slot) = f.names.get_mut(i) {
                        *slot = n;
                    }
                }
                None => {
                    f.lower.insert(key, f.names.len());
                    f.names.push(n);
                }
            }
        }
        f
    }

    /// The names.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The name as stored of the file `name` (a `/`- or `\`-separated product-relative path), if present.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<&str> {
        self.lower
            .get(&norm(name))
            .and_then(|&i| self.names.get(i))
            .map(String::as_str)
    }

    /// The files whose name ends with `tail` (case-insensitive).
    #[must_use]
    pub fn find_suffix(&self, tail: &str) -> Vec<&str> {
        let t = tail.to_ascii_lowercase();
        self.lower
            .iter()
            .filter(|(k, _)| k.ends_with(&t))
            .filter_map(|(_, &i)| self.names.get(i).map(String::as_str))
            .collect()
    }
}

/// What selects the variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariantSelector {
    /// A product code (`0510966`): its `<code>.ini` supplies the ids.
    Code(String),
    /// A PPM/content letter (`g`, the emulator's `--variant`): `PpmId = ContentPackageId = letter`.
    Letter(String),
}

/// What a target is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// The MCU software image.
    Mcu,
    /// The PPM (language pack).
    Ppm,
    /// The content package (UCP / image).
    Content,
    /// The NAI image (`NaiFile1`).
    Nai,
    /// An ADSP image (`AdspFile`, `AdspCpFile`, `AdspCp2File`).
    Adsp(u8),
}

/// Why a target is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingReason {
    /// No file of the folder matches.
    NotInPackageSet,
    /// A template's `?` has no id to take.
    UnresolvedWildcard,
    /// The product-type INI has no template for the role.
    TemplateAbsent,
    /// The product-code INI names another product type.
    CodeNotForType,
}

/// How a target resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetOutcome {
    /// The substituted template names a file of the folder.
    Pattern,
    /// The id itself names a file.
    Literal,
    /// One file ends with the id.
    Suffix,
    /// The product code names the file itself (`[Flashing] ImageFile`, a verbatim `PPMFile`/`ContentFile`).
    PerVariant,
    /// Not flashed (`ImageFile=NONE` and no per-variant image).
    NotFlashed,
    /// Missing.
    Missing(MissingReason),
}

/// One resolved target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// What it is.
    pub role: Role,
    /// The name the manifests produce (product-relative), before the folder lookup.
    pub expected: Option<String>,
    /// The folder's file, as stored.
    pub file: Option<String>,
    /// How it resolved.
    pub outcome: TargetOutcome,
}

impl Target {
    /// Whether the folder supplies the file (or the role is not flashed).
    #[must_use]
    pub fn satisfied(&self) -> bool {
        !matches!(self.outcome, TargetOutcome::Missing(_))
    }
}

/// The flash set of one variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlashSet {
    /// The MCU image.
    pub mcu: Target,
    /// The PPM.
    pub ppm: Target,
    /// The content package.
    pub content: Target,
    /// The NAI image, when the type INI has a template.
    pub nai: Option<Target>,
    /// The ADSP images the type INI has templates for.
    pub adsp: Vec<Target>,
}

impl FlashSet {
    /// Every target, in role order.
    pub fn targets(&self) -> impl Iterator<Item = &Target> {
        [&self.mcu, &self.ppm, &self.content]
            .into_iter()
            .chain(self.nai.iter())
            .chain(self.adsp.iter())
    }

    /// Whether the package flashes a content for the variant: its product-type file has a template for one, or the
    /// product code names one. An early package has neither; its phone keeps no files.
    #[must_use]
    pub fn flashes_content(&self) -> bool {
        self.content.outcome != TargetOutcome::Missing(MissingReason::TemplateAbsent)
    }

    /// Whether every flashed target is in the folder (a package that flashes no content lacks none).
    #[must_use]
    pub fn complete(&self) -> bool {
        self.targets()
            .all(|t| t.satisfied() || (t.role == Role::Content && !self.flashes_content()))
    }
}

/// `subst(p, id)`: `id` when `p` is `?`, else `p` with every `?` replaced by the whole id.
#[must_use]
pub fn subst(pattern: &str, id: &str) -> String {
    if pattern == "?" {
        id.to_owned()
    } else {
        pattern.replace('?', id)
    }
}

/// The product-relative part of a manifest path: the `<PhoenixReplacementPath>` macro and absolute prefixes are
/// stripped to what follows `Products\<type>\` (or to the leaf when there is no such component).
#[must_use]
pub fn product_relative(name: &str) -> String {
    let n = name.trim();
    let macro_ = "<PhoenixReplacementPath>";
    let n = match n.get(..macro_.len()) {
        Some(p) if p.eq_ignore_ascii_case(macro_) => n.get(macro_.len()..).unwrap_or_default(),
        _ => n,
    };
    let parts: Vec<&str> = n.split(['\\', '/']).filter(|c| !c.is_empty()).collect();
    let absolute = n.starts_with(['\\', '/']) || n.as_bytes().get(1) == Some(&b':');
    if let Some(i) = parts.iter().position(|c| c.eq_ignore_ascii_case("products"))
        && parts.len() > i.saturating_add(2)
    {
        return parts
            .get(i.saturating_add(2)..)
            .map(|p| p.join("/"))
            .unwrap_or_default();
    }
    if absolute || n.contains(':') {
        return parts.last().map(|s| (*s).to_owned()).unwrap_or_default();
    }
    parts.join("/")
}

/// Looks `expected` up (after the `<McuSwId>` sub-directory, when given), and classifies the result; `id` is the
/// id substituted into a template (`full_name`: the template was `?`, so the id is a whole file name).
fn find(
    folder: &Folder,
    role: Role,
    expected: String,
    id: Option<&str>,
    templated: bool,
    subdir: Option<&str>,
) -> Target {
    let full_name = templated && id.is_some_and(|i| i == expected);
    let rel = product_relative(&expected);
    let hit = subdir
        .and_then(|d| folder.lookup(&format!("{d}/{rel}")))
        .or_else(|| folder.lookup(&rel));
    if let Some(f) = hit {
        let outcome = if templated {
            TargetOutcome::Pattern
        } else {
            TargetOutcome::PerVariant
        };
        return Target {
            role,
            expected: Some(rel),
            file: Some(f.to_owned()),
            outcome,
        };
    }
    if let Some(id) = id.filter(|i| !i.is_empty()) {
        if let Some(f) = folder.lookup(&product_relative(id)) {
            return Target {
                role,
                expected: Some(rel),
                file: Some(f.to_owned()),
                outcome: TargetOutcome::Literal,
            };
        }
        // a file that ends with the id, only for full-name ids (a `?` template): a letter id would also match
        // other roles' files (`g` ends `rh2040_04.08.ucp_g`)
        let suffix = if full_name { folder.find_suffix(id) } else { Vec::new() };
        if let [one] = suffix.as_slice() {
            return Target {
                role,
                expected: Some(rel),
                file: Some((*one).to_owned()),
                outcome: TargetOutcome::Suffix,
            };
        }
    }
    Target {
        role,
        expected: Some(rel),
        file: None,
        outcome: TargetOutcome::Missing(MissingReason::NotInPackageSet),
    }
}

fn missing(role: Role, reason: MissingReason, expected: Option<String>) -> Target {
    Target {
        role,
        expected,
        file: None,
        outcome: TargetOutcome::Missing(reason),
    }
}

/// A template target: `subst(template, id)` looked up.
fn templated(folder: &Folder, role: Role, template: Option<&str>, id: Option<&str>, subdir: Option<&str>) -> Target {
    let Some(t) = template else {
        return missing(role, MissingReason::TemplateAbsent, None);
    };
    if t.contains('?') {
        match id {
            Some(id) => find(folder, role, subst(t, id), Some(id), true, subdir),
            None => missing(role, MissingReason::UnresolvedWildcard, Some(t.to_owned())),
        }
    } else {
        find(folder, role, t.to_owned(), None, true, subdir)
    }
}

/// Resolves the flash set of `sel` from the product-type INI `t`, the product-code INI `v` (for
/// [`VariantSelector::Code`]) and the product folder.
#[must_use]
pub fn resolve(t: &ProductTypeIni, v: Option<&ProductCodeIni>, sel: &VariantSelector, folder: &Folder) -> FlashSet {
    let letter_v;
    let v = match sel {
        VariantSelector::Letter(l) => {
            // the pack of that letter, with the content pack and the NAI file of the same letter, as a product code's
            // file names all three by one id (`PpmId=aa`, `NaiId1=aa`: RH-64's 07.02)
            letter_v = ProductCodeIni {
                product_type: t.product_type.clone(),
                ppm_id: Some(l.clone()),
                content_package_id: Some(l.clone()),
                nai_id1: Some(l.clone()),
                ..ProductCodeIni::default()
            };
            Some(&letter_v)
        }
        VariantSelector::Code(_) => v,
    };
    // a letter picks a pack of the type's own package, whatever the type's file says of the type
    let for_type = match (v.and_then(|v| v.product_type.as_deref()), t.product_type.as_deref()) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, _) => matches!(sel, VariantSelector::Letter(_)),
        (Some(_), None) => true,
    };
    if !for_type {
        let m = |role| missing(role, MissingReason::CodeNotForType, None);
        return FlashSet {
            mcu: m(Role::Mcu),
            ppm: m(Role::Ppm),
            content: m(Role::Content),
            nai: None,
            adsp: Vec::new(),
        };
    }
    let v = v.cloned().unwrap_or_default();
    let subdir = v.mcu_sw_id.as_deref();
    // the MCU image: per variant, else the type's template (NONE: not flashed)
    let mcu = match &v.image_file {
        Some(f) if !f.eq_ignore_ascii_case("none") => find(folder, Role::Mcu, f.clone(), None, false, subdir),
        Some(_) => Target {
            role: Role::Mcu,
            expected: None,
            file: None,
            outcome: TargetOutcome::NotFlashed,
        },
        None if t.mcu_per_variant() => Target {
            role: Role::Mcu,
            expected: None,
            file: None,
            outcome: TargetOutcome::NotFlashed,
        },
        None => templated(
            folder,
            Role::Mcu,
            t.image_file.as_deref(),
            v.mcu_sw_id.as_deref(),
            subdir,
        ),
    };
    let ppm_id = v.ppm_id.as_deref().or(t.default_ppm_id.as_deref());
    let ppm = match &v.ppm_file {
        Some(f) => find(folder, Role::Ppm, f.clone(), None, false, subdir),
        None => templated(folder, Role::Ppm, t.pack_template().as_deref(), ppm_id, subdir),
    };
    let content = match v.content_package_file.as_ref().or(v.content_file.as_ref()) {
        Some(f) => find(folder, Role::Content, f.clone(), None, false, subdir),
        None => templated(
            folder,
            Role::Content,
            t.content_file.as_deref(),
            v.content_package_id.as_deref(),
            subdir,
        ),
    };
    let nai = t
        .nai_file1
        .as_deref()
        .map(|tpl| templated(folder, Role::Nai, Some(tpl), v.nai_id1.as_deref(), subdir));
    let adsp = t
        .adsp_files
        .iter()
        .zip(v.adsp_ids.iter())
        .enumerate()
        .filter_map(|(k, (tpl, id))| {
            tpl.as_deref()
                .map(|tpl| templated(folder, Role::Adsp(k as u8), Some(tpl), id.as_deref(), subdir))
        })
        .collect::<Vec<_>>();
    FlashSet {
        mcu,
        ppm,
        content,
        nai,
        adsp,
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::{Folder, MissingReason, Role, TargetOutcome, VariantSelector, product_relative, resolve, subst};
    use crate::ini::Ini;
    use crate::manifest::{ProductCodeIni, ProductTypeIni};

    fn pt(text: &str) -> ProductTypeIni {
        ProductTypeIni::from_ini(&Ini::parse(text.as_bytes())).unwrap()
    }

    fn pc(text: &str) -> ProductCodeIni {
        ProductCodeIni::from_ini(&Ini::parse(text.as_bytes())).unwrap()
    }

    #[test]
    fn letter_style_templates() {
        let t = pt(
            "[ProductInfo]\nProductType=XX-00\n[Flashing]\nImageFile=xx0000pra01.000\nPPMFile=xx0000_01.00?\nContentFile=xx0000_01.00.ucp_?\n",
        );
        let f = Folder::new(vec![
            "XX0000PRA01.000",
            "xx0000_01.00g",
            "xx0000_01.00.ucp_g",
            "xx0000_01.00.ucp_vod_a",
        ]);
        let v = pc("[ProductInfo]\nProductType=XX-00\nPpmId=g\nContentPackageId=g\n");
        let s = resolve(&t, Some(&v), &VariantSelector::Code("0510966".into()), &f);
        assert_eq!(s.mcu.file.as_deref(), Some("XX0000PRA01.000"));
        assert_eq!(s.ppm.file.as_deref(), Some("xx0000_01.00g"));
        assert_eq!(s.content.outcome, TargetOutcome::Pattern);
        assert!(s.complete());
        // a type file with no content template: the package flashes none and lacks none
        let early =
            pt("[ProductInfo]\nProductType=XX-00\n[Flashing]\nImageFile=xx0000pra01.000\nPPMFile=xx0000_01.00?\n");
        let v = pc("[ProductInfo]\nProductType=XX-00\nPpmId=g\n");
        let e = resolve(&early, Some(&v), &VariantSelector::Code("0510966".into()), &f);
        assert_eq!(e.content.outcome, TargetOutcome::Missing(MissingReason::TemplateAbsent));
        assert!(e.complete() && !e.flashes_content() && s.flashes_content());
        // an early type file may state no product type, or the main image's name where the packs' template belongs
        let early = pt("[Flashing]\nImageFile=xx0000_01.000\nPPMFile=xx0000_01.000\n");
        let of = Folder::new(vec!["xx0000_01.000", "xx0000_01.00g"]);
        for (v, sel) in [
            (Some(&v), VariantSelector::Code("0510966".into())),
            (None, VariantSelector::Letter("g".into())),
        ] {
            let e = resolve(&early, v, &sel, &of);
            assert_eq!(e.mcu.file.as_deref(), Some("xx0000_01.000"), "{sel:?}");
            assert_eq!(e.ppm.file.as_deref(), Some("xx0000_01.00g"), "{sel:?}");
        }
        // a multi-character id, the letter selector
        let s = resolve(&t, None, &VariantSelector::Letter("vod_a".into()), &f);
        assert_eq!(s.content.file.as_deref(), Some("xx0000_01.00.ucp_vod_a"));
        assert_eq!(s.ppm.outcome, TargetOutcome::Missing(MissingReason::NotInPackageSet));
        assert!(!s.complete());
    }

    /// A letter no product code names takes the NAI file of its letter, as it takes the content pack of its letter: a
    /// Series 30 package's pack is complete with it, and incomplete without it.
    #[test]
    fn a_letter_takes_the_nai_file_of_its_letter() {
        let t = pt(
            "[ProductInfo]\nProductType=XX-00\n[Flashing]\nImageFile=xx00_01.000\nPPMFile=xx00_01.00?\nNaiFile1=xx0_nai1.00?\n",
        );
        let f = Folder::new(vec!["xx00_01.000", "xx00_01.00ib", "xx0_nai1.00ib", "xx00_01.00mb"]);
        let s = resolve(&t, None, &VariantSelector::Letter("ib".into()), &f);
        assert_eq!(s.nai.as_ref().and_then(|n| n.file.as_deref()), Some("xx0_nai1.00ib"));
        assert!(s.complete());
        let s = resolve(&t, None, &VariantSelector::Letter("mb".into()), &f);
        assert!(s.nai.as_ref().is_some_and(|n| n.file.is_none()) && !s.complete());
    }

    #[test]
    fn full_name_ids_and_per_variant_images() {
        let t = pt(
            "[ProductInfo]\nProductType=XY-01\n[Flashing]\nImageFile=NONE\nPPMFile=?\nContentFile=?\nBeforeExtractDelay=4321\n",
        );
        let f = Folder::new(vec!["xy-0101.000", "xy-0101.00c", "xy-0101.00.ucp_c"]);
        let v = pc(
            "[ProductInfo]\nProductType=XY-01\nPpmId=xy-0101.00c\nContentPackageId=xy-0101.00.ucp_c\n[Flashing]\nImageFile=xy-0101.000\n",
        );
        let s = resolve(&t, Some(&v), &VariantSelector::Code("0516165".into()), &f);
        assert_eq!(s.mcu.outcome, TargetOutcome::PerVariant);
        assert_eq!(s.ppm.file.as_deref(), Some("xy-0101.00c"));
        assert_eq!(s.content.file.as_deref(), Some("xy-0101.00.ucp_c"));
        // NONE and no per-variant image: not flashed
        let v = pc("[ProductInfo]\nProductType=XY-01\nPpmId=xy-0101.00c\n");
        let s = resolve(&t, Some(&v), &VariantSelector::Code("x".into()), &f);
        assert_eq!(s.mcu.outcome, TargetOutcome::NotFlashed);
        assert_eq!(
            s.content.outcome,
            TargetOutcome::Missing(MissingReason::UnresolvedWildcard)
        );
        // another type's code
        let v = pc("[ProductInfo]\nProductType=XX-00\nPpmId=g\n");
        let s = resolve(&t, Some(&v), &VariantSelector::Code("y".into()), &f);
        assert_eq!(s.ppm.outcome, TargetOutcome::Missing(MissingReason::CodeNotForType));
        assert_eq!(s.ppm.role, Role::Ppm);
    }

    #[test]
    fn paths_suffixes_and_subdirectories() {
        assert_eq!(
            product_relative("C:\\Program Files\\Nokia\\Phoenix\\Products\\xx-00\\euro.pp"),
            "euro.pp"
        );
        assert_eq!(
            product_relative("<PhoenixReplacementPath>Products\\xx-01\\a\\b.pp"),
            "a/b.pp"
        );
        assert_eq!(product_relative("0538101\\x.xml"), "0538101/x.xml");
        assert_eq!(product_relative("D:\\elsewhere\\y.bin"), "y.bin");
        assert_eq!(subst("?", "abc"), "abc");
        assert_eq!(subst("a?b?", "x"), "axbx");
        let t = pt(
            "[ProductInfo]\nProductType=XZ-02\n[Flashing]\nImageFile=xz02_?\nPPMFile=?\nSpecialCaseForMultiSw=true\n",
        );
        let f = Folder::new(vec!["03.45/xz02_03.45", "xz02_03.45", "other_xz02_xq"]);
        let v = pc("[ProductInfo]\nProductType=XZ-02\nMcuSwId=03.45\nPpmId=xq\n");
        let s = resolve(&t, Some(&v), &VariantSelector::Code("z".into()), &f);
        assert_eq!(s.mcu.file.as_deref(), Some("03.45/xz02_03.45"));
        // the full-name id `xq` names no file, but exactly one file ends with it
        assert_eq!(s.ppm.outcome, TargetOutcome::Suffix);
        assert_eq!(f.lookup("XZ02_03.45"), Some("xz02_03.45"));
        assert_eq!(f.find_suffix("_XQ"), vec!["other_xz02_xq"]);
    }
}
