// SPDX-License-Identifier: MPL-2.0

//! A build's installers among a person's files: the one with its main image; for a version whose reference variant lies
//! in a package of its own (`BuildPins::variant_package`), the second one that holds it; and for one whose own package
//! lacks the flash loader its lay writes a medium with (`PackageRule::loader_apart`), another phone's package that
//! holds it. Which file is which is read from what each holds, never from its name; a refusal names the one still to
//! give by its package's usual name.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::{Build, ImageRole, Product};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{NodeId, OpCtx};
use ngfxe_fw_facade::Session;
use ngfxe_fw_facade::package::PackageVariant;

use super::identify::{base, firmware_of};
use super::offers::Offered;
use crate::inputs::{Package, loader_in, loader_wanted, open_beside, open_package};
use crate::recipe::{BuildRecipe, NoLibrary, of_or_by_name};

/// What of a registered build's package an installer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    /// Every member.
    Whole,
    /// The main image without the reference variant, which a second installer holds.
    MainImage,
    /// The reference variant without the main image.
    Variant,
    /// The main image with the files a flash loader writes (`Loader::files`) of other variants than the reference one
    /// alone: nothing is built from it.
    OtherVariants,
    /// The flash loader the build takes from another phone's package.
    Loader,
}

/// The registered builds whose flash files the package `bytes` holds by their names, and what of each ([`Holds`]): the
/// MCU image, the language pack, the content, the NAI file; a member a recipe names none of (a lay's that lays no
/// content) is not looked for. It is an installer, or an archive (`.zip`, `.7z`, `.rar`) of one, of a build's two, or of
/// their unpacked files. A part of a build's members counts only where its pins name a second installer. Each build's
/// recipe is its reference recipe, or the one its procedure makes by name only ([`of_or_by_name`]: the catalogue's
/// builds and their procedures say which), so a person's own package of a build in bring-up is identified and built as
/// any other's. An archive holding a build's main image without its reference packs is a set of files
/// (`identify_loose`). The flash loader a build takes from another phone's package is looked for too, and is a line of
/// its own: one archive may hold it beside the build's own package.
pub(super) fn installer_holds(name: &str, bytes: &[u8]) -> Vec<(String, Holds)> {
    let Ok((s, root)) = open_package(name, bytes) else {
        return Vec::new();
    };
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    CATALOGUE
        .builds()
        .filter_map(|(p, b)| of_or_by_name(p, b, &NoLibrary))
        .flat_map(|r| {
            let apart = r.loader_apart().and_then(|l| loader_in(&s, root, &l.pin, &ctx));
            let held = holds(&s, root, &r, &ctx).into_iter();
            held.chain(apart.map(|_| Holds::Loader))
                .map(move |h| (r.build.clone(), h))
        })
        .collect()
}

/// The registered builds whose main image the package `bytes` holds with its reference variant, or, for a build of two
/// installers, without it ([`installer_holds`]).
pub(super) fn installer_builds(name: &str, bytes: &[u8]) -> Vec<String> {
    let held = installer_holds(name, bytes).into_iter();
    held.filter(|(_, h)| matches!(h, Holds::Whole | Holds::MainImage))
        .map(|(b, _)| b)
        .collect()
}

/// What of `r`'s package `root` holds; `None` for nothing, or a part of the members of a package that is one installer.
fn holds(s: &Session, root: NodeId, r: &BuildRecipe, ctx: &OpCtx<'_>) -> Option<Holds> {
    let two = r.variant_installer.is_some();
    let has = |from: NodeId, m: &str| m.is_empty() || ngfxe_fw_facade::package::find(s, from, m, ctx).is_ok();
    let packs = |from: NodeId| [&r.ppm, &r.ucp].into_iter().chain(&r.nai).all(|m| has(from, m));
    // through its solid archive, where it has one
    let from = match r.dpc.as_deref() {
        Some(dpc) => ngfxe_fw_facade::package::find(s, root, dpc, ctx).ok(),
        None => Some(root),
    };
    if let Some(from) = from.filter(|n| has(*n, &r.mcu)) {
        let mut written = r.loader.iter().flat_map(|l| &l.files);
        if !written.all(|m| has(from, m)) {
            return Some(Holds::OtherVariants);
        }
        if packs(from) || (two && packs(root)) {
            return Some(Holds::Whole);
        }
        return two.then_some(Holds::MainImage);
    }
    (two && packs(root)).then_some(Holds::Variant)
}

/// The packages a recipe's die is laid from: its package, the variant's own for a recipe that names a second installer
/// ([`BuildRecipe::variant_installer`]), and what holds its flash loader for one that takes it from another phone's
/// package ([`BuildRecipe::loader_apart`]).
#[derive(Clone, Debug)]
pub struct Packages {
    /// The package with the main image.
    pub package: Package,
    /// The variant's own.
    pub variant: Option<Package>,
    /// The one with the flash loader: of another phone's package that one file alone, taken out of it.
    pub loader: Option<Package>,
}

impl From<Package> for Packages {
    fn from(package: Package) -> Packages {
        Packages {
            package,
            variant: None,
            loader: None,
        }
    }
}

/// A file a person gives: its name and its bytes.
type Given = (String, Vec<u8>);

/// A registered build's installers among a person's files ([`installers_of`]).
pub struct Installers<'f> {
    product: &'static Product,
    build: &'static Build,
    /// The one with the main image.
    main: Option<&'f Given>,
    /// The one with the reference variant, for a build of two: `main` itself where that holds it too.
    variant: Option<&'f Given>,
    /// The flash loader and its name, where any of them holds the one the build takes from another phone's package.
    loader: Option<Given>,
}

/// The installers of the registered build `build` among `files`; `None` where none of them is one, or no build of that
/// id is registered.
#[must_use]
pub fn installers_of<'f>(build: &str, files: &'f [Given]) -> Option<Installers<'f>> {
    let (product, registered) = CATALOGUE.build(build)?;
    let r = of_or_by_name(product, registered, &NoLibrary)?;
    let two = r.variant_installer.is_some();
    let d = DefaultCtx::default();
    let mut loader = None;
    let mut held: Vec<(&Given, Holds)> = Vec::new();
    for f in files {
        let Ok((s, root)) = open_package(base(&f.0), &f.1) else {
            continue;
        };
        held.extend(holds(&s, root, &r, &d.ctx()).map(|h| (f, h)));
        if loader.is_none() {
            loader = r.loader_apart().and_then(|l| loader_in(&s, root, &l.pin, &d.ctx()));
        }
    }
    let first = |h: Holds| held.iter().find(|(_, x)| *x == h).map(|(f, _)| *f);
    let whole = first(Holds::Whole);
    let i = Installers {
        product,
        build: registered,
        main: whole.or_else(|| first(Holds::MainImage)),
        variant: whole.filter(|_| two).or_else(|| first(Holds::Variant)),
        loader,
    };
    (i.main.is_some() || i.variant.is_some() || i.loader.is_some()).then_some(i)
}

impl Installers<'_> {
    /// What a person still gives for a build of two installers: the second one, by its package's usual name.
    fn lacks_variant(&self) -> String {
        let name = self.build.pins.and_then(|p| p.variant_package).map_or("", |p| p.name);
        format!("{} also needs its second installer: add {name}", self.firmware())
    }

    /// Whether the build is one of two installers.
    pub(super) fn of_two(&self) -> bool {
        self.build.pins.is_some_and(|p| p.variant_package.is_some())
    }

    /// What a person still gives beside a second installer, or another phone's package, alone: the one with the phone's
    /// software, by its package's usual name.
    fn lacks_main(&self) -> String {
        let name = self.build.pins.map_or("", |p| p.package.name);
        format!(
            "{} also needs the installer with the phone's software: add {name}",
            self.firmware()
        )
    }

    /// Its version, for a person (`V 5.53.0`).
    fn firmware(&self) -> String {
        firmware_of(self.build.id).unwrap_or_else(|| String::from(self.build.id))
    }

    /// The build's variants its installers hold ([`Offered`]): the table of the package with the main image, then the
    /// second one's, read beside it.
    ///
    /// # Errors
    /// In words: no package with the main image among them, or a table that does not read.
    pub fn variants(&self) -> Result<Offered, String> {
        let (name, bytes) = self.main.ok_or_else(|| self.lacks_main())?;
        let name = base(name);
        let (s, root) = open_package(name, bytes)?;
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let fail = |e| format!("{name}: its table of variants: {e}");
        let at = crate::unlisted::files_at(&s, root, self.product, &ctx).map_err(fail)?;
        let designator = self.product.designator;
        let mut entries = ngfxe_fw_facade::package::variants(&s, at, designator, &ctx).map_err(fail)?;
        let own = entries.len();
        let member = self.build.pins.and_then(|p| p.member(ImageRole::Ppm));
        if let Some(((second, bytes), member)) = self.variant.zip(member) {
            let second = base(second);
            // the second installer in the same session: its files are named by the first one's
            let beside = if self.in_one() {
                root
            } else {
                open_beside(&s, second, bytes)?
            };
            let more = ngfxe_fw_facade::package::variants_beside(&s, beside, member, at, designator, &ctx)
                .map_err(|e| format!("{second}: its table of variants: {e}"))?;
            let slug = |e: &PackageVariant| ngfxe_catalogue::ids::variant_slug(e.code.as_deref(), e.letter.as_deref());
            let known: Vec<Option<String>> = entries.iter().map(slug).collect();
            entries.extend(more.into_iter().filter(|e| !known.contains(&slug(e))));
        }
        let reference = crate::variant::reference_entry(self.product, self.build, &entries);
        Ok(Offered {
            build: String::from(self.build.id),
            entries,
            reference,
            own,
        })
    }

    /// The name of the file that holds the variants of its own table, or (`second`) of the second one's, for a message.
    #[must_use]
    pub fn name_of(&self, second: bool) -> &str {
        let of = if second { self.variant } else { self.main };
        of.or(self.main).or(self.variant).map_or("", |(n, _)| base(n))
    }

    /// Whether one file holds the main image and the reference variant.
    fn in_one(&self) -> bool {
        self.main.zip(self.variant).is_some_and(|(a, b)| core::ptr::eq(a, b))
    }

    /// The recipe `r` of one of the build's variants as these files lay it, with its packages: from the installer with
    /// the main image alone where `r` names one installer, or that one holds the reference variant too; else from the
    /// two. A flash loader `r` takes from another phone's package comes with them, that one file.
    ///
    /// # Errors
    /// In words: the installer still to give, by its package's usual name.
    pub fn laid(&self, r: BuildRecipe) -> Result<(BuildRecipe, Packages), String> {
        let (_, main) = self.main.ok_or_else(|| self.lacks_main())?;
        let package = Package::One(main.clone());
        let loader = match r.loader_apart() {
            Some(l) => {
                let file = self.loader.clone().ok_or_else(|| loader_wanted(&r, l))?;
                Some(Package::Set(vec![file]))
            }
            None => None,
        };
        if r.variant_installer.is_none() || self.in_one() {
            let packages = Packages {
                loader,
                ..package.into()
            };
            return Ok((r.of_one_installer(), packages));
        }
        let (_, variant) = self.variant.ok_or_else(|| self.lacks_variant())?;
        let packages = Packages {
            package,
            variant: Some(Package::One(variant.clone())),
            loader,
        };
        Ok((r, packages))
    }
}

/// The recipe `r` as the installers among `files` lay it, with its packages: a registered build's
/// ([`Installers::laid`]), or the installer that holds the version no build registers it is of.
///
/// # Errors
/// In words: the installer still to give, or none of the files is one of the build's.
pub fn packages(r: &BuildRecipe, files: &[Given]) -> Result<(BuildRecipe, Packages), String> {
    let build = ngfxe_catalogue::ids::read_die_id(&r.build).build;
    if let Some(i) = installers_of(build, files) {
        return i.laid(r.clone());
    }
    let holds = |(n, b): &&Given| {
        crate::unlisted::in_installer(base(n), b)
            .iter()
            .any(|u| u.id() == build)
    };
    let (_, bytes) = files
        .iter()
        .find(holds)
        .ok_or_else(|| format!("{build}: none of the files given is its installer"))?;
    Ok((r.clone(), Package::One(bytes.clone()).into()))
}

#[cfg(test)]
mod tests {
    use ngfxe_desc::{ChipArea, Digest, FilePin, LoaderPin};

    use super::*;
    use crate::recipe::{Loader, recipes};

    /// A flash loader another phone's package holds: its bytes, and a recipe that takes it from there.
    fn taking(file: &[u8]) -> BuildRecipe {
        let digest = Digest {
            size: file.len() as u64,
            sha256: Box::leak(ngfxe_digest::sha256_hex(file).to_string().into_boxed_str()),
        };
        let packages = Box::leak(Box::new([FilePin {
            name: "other_phone.exe",
            digest,
        }]));
        BuildRecipe {
            loader: Some(Box::new(Loader {
                installer: String::from("other_phone.exe"),
                pin: LoaderPin {
                    packages,
                    of: "Other Phone",
                    members: &["other.ldr"],
                    digest,
                    area: ChipArea { image: 1, raw: 2 },
                },
                files: Vec::new(),
            })),
            ..recipes(&NoLibrary).into_iter().next().expect("a registered build")
        }
    }

    /// The build's own package goes with the one file of the other phone's, and without that file the refusal says
    /// whose package is wanted, for what, and its name; a recipe that takes none asks for none.
    #[test]
    fn another_phones_flash_loader_comes_with_the_package_or_is_asked_for() {
        let file = vec![7; 64];
        let r = taking(&file);
        let main: Given = (String::from("mine.exe"), vec![1, 2, 3]);
        let (product, build) = CATALOGUE.build(&r.build).expect("registered");
        let given = |loader| Installers {
            product,
            build,
            main: Some(&main),
            variant: None,
            loader,
        };
        let (_, p) = given(Some((String::from("other.ldr"), file.clone())))
            .laid(r.clone())
            .expect("both given");
        assert_eq!(p.package, Package::One(main.1.clone()));
        assert_eq!(p.loader, Some(Package::Set(vec![(String::from("other.ldr"), file)])));
        assert_eq!(
            given(None)
                .laid(r.clone())
                .expect_err("the other phone's package is not here"),
            format!(
                "The {} also needs the package of the Other Phone for its flash loader: add other_phone.exe",
                product.model_name()
            )
        );
        // from the phone's own package, or no loader at all: nothing beside it
        let own = Loader {
            installer: r.installer.clone(),
            ..*r.loader.clone().expect("its loader")
        };
        for loader in [Some(Box::new(own)), None] {
            let r = BuildRecipe { loader, ..r.clone() };
            let (_, p) = given(None).laid(r).expect("one package");
            assert!(p.loader.is_none() && p.variant.is_none());
        }
    }
}
