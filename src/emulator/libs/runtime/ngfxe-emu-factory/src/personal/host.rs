// SPDX-License-Identifier: MPL-2.0

//! The factory's host over a person's files and a host's die cache, and the recipe a person's build runs: its MCU
//! image decrypted from the installer, laid without a product file where none is given.

use std::sync::{Mutex, PoisonError};

use ngfxe_desc::PmSource;

use super::installers::Packages;
use crate::error::{FactoryError, Stage};
use crate::host::{FileError, Host, Progress};
use crate::inputs::Package;
use crate::recipe::{BuildRecipe, NoLibrary};

/// The recipe a person's build runs: `r` with its MCU image decrypted from the installer.
#[must_use]
pub fn personal(r: &BuildRecipe) -> BuildRecipe {
    BuildRecipe {
        corpus_mcu: None,
        ..r.clone()
    }
}

/// The recipe of `r`'s build without a product file, from a person's installer alone: a registered build's bare recipe
/// ([`crate::recipe::bare`]) under `r`'s names for its installer and members.
///
/// # Errors
/// [`FactoryError::Failed`]: a product whose package rule does not list the source (no test has laid its die without a
/// product file, so the file is needed); for a build no product lists, [`crate::unlisted::bare`]'s.
pub fn without_product_file(r: &BuildRecipe) -> Result<BuildRecipe, FactoryError> {
    if r.pm.is_none() {
        return Ok(r.clone());
    }
    let fail = |why: String| FactoryError::failed(Stage::Inputs, why);
    let Some((product, build)) = crate::recipe::registered(r) else {
        // a version no build registers: its recipe without one, where its product's rule lays one
        return crate::unlisted::bare(r).map_err(fail);
    };
    let bare = crate::recipe::bare(product, build, &NoLibrary).ok_or_else(|| {
        fail(format!(
            "{} needs its product file: this phone is not known to start without one",
            r.product
        ))
    })?;
    // a variant's: the variant's recipe without one (its die `<build id>-<slug>-bare`)
    let bare = match &r.variant {
        Some(v) => crate::recipe::for_another(product, build, v, PmSource::Bare, &NoLibrary)
            .ok_or_else(|| fail(format!("{}: no recipe of its variant without a product file", r.build)))?,
        None => bare,
    };
    // the package's members as the recipe names them: a set's under its own names; a registered recipe's are its pins',
    // the bare recipe's too
    Ok(BuildRecipe {
        installer: r.installer.clone(),
        variant_installer: r.variant_installer.clone(),
        dpc: r.dpc.clone(),
        mcu: r.mcu.clone(),
        ucp: r.ucp.clone(),
        ppm: r.ppm.clone(),
        nai: r.nai.clone(),
        ..bare
    })
}

/// The factory's host over a person's files and a host's die cache. It gives each file a recipe names once, and
/// keeps no copy: a build reads its files once, and a device's memory may hold little more than one package beside the
/// phone that runs.
pub struct PersonalHost<'h> {
    recipe: BuildRecipe,
    /// The packages not given yet.
    packages: Mutex<Kept>,
    pm: Option<Vec<u8>>,
    cache: &'h dyn Host,
}

/// The packages ([`Packages`]) a host has not given yet.
struct Kept {
    package: Option<Package>,
    variant: Option<Package>,
    loader: Option<Package>,
}

impl From<Packages> for Kept {
    fn from(p: Packages) -> Kept {
        Kept {
            package: Some(p.package),
            variant: p.variant,
            loader: p.loader,
        }
    }
}

impl<'h> PersonalHost<'h> {
    /// Over `installer` and, for a recipe that names one, `pm`, for `r`'s build (its recipe [`personal`]), with the
    /// die cache `cache`.
    #[must_use]
    pub fn new(r: &BuildRecipe, installer: Vec<u8>, pm: Option<Vec<u8>>, cache: &'h dyn Host) -> PersonalHost<'h> {
        PersonalHost::with_package(r, Package::One(installer), pm, cache)
    }

    /// Over `package` (one file, a set, or a recipe's two installers) and `pm`, as [`PersonalHost::new`].
    #[must_use]
    pub fn with_package(
        r: &BuildRecipe,
        package: impl Into<Packages>,
        pm: Option<Vec<u8>>,
        cache: &'h dyn Host,
    ) -> PersonalHost<'h> {
        let recipe = personal(r);
        let mut packages = package.into();
        if packages.loader.is_none() && recipe.loader_within().is_some() {
            packages.loader = Some(packages.package.clone());
        }
        PersonalHost {
            recipe,
            packages: Mutex::new(packages.into()),
            pm,
            cache,
        }
    }
}

impl Host for PersonalHost<'_> {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        match self.package(rel)? {
            Package::One(b) => Ok(b),
            Package::Set(_) => Err(FileError::Absent(format!("{rel}: not a file given"))),
        }
    }

    fn package(&self, rel: &str) -> Result<Package, FileError> {
        let mut kept = self.packages.lock().unwrap_or_else(PoisonError::into_inner);
        let Kept {
            package,
            variant,
            loader,
        } = &mut *kept;
        let r = &self.recipe;
        // one package may be asked for twice: a loader of the phone's own is in it
        let named = [
            (Some(r.installer.as_str()), package),
            (r.variant_installer.as_deref(), variant),
            (r.loader.as_ref().map(|l| l.installer.as_str()), loader),
        ];
        let given = named
            .into_iter()
            .filter(|(name, _)| *name == Some(rel))
            .find_map(|(_, kept)| kept.take());
        given.ok_or_else(|| FileError::Absent(format!("{rel}: not a file given")))
    }

    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        match (&self.recipe.pm, &self.pm) {
            (Some(name), Some(pm)) if rel == name.as_str() => Ok(pm.clone()),
            _ => Err(FileError::Absent(format!("{rel}: not a file given"))),
        }
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        self.cache.read(rel)
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        self.cache.write(rel, bytes)
    }

    fn remove(&self, rel: &str) {
        self.cache.remove(rel);
    }

    fn now_ms(&self) -> u64 {
        self.cache.now_ms()
    }

    fn timestamp(&self) -> String {
        self.cache.timestamp()
    }

    fn say(&self, line: &str) {
        self.cache.say(line);
    }

    fn progress(&self, reached: Progress) {
        self.cache.progress(reached);
    }

    fn cancelled(&self) -> bool {
        self.cache.cancelled()
    }

    #[cfg(feature = "watch")]
    fn teller(&self) -> Option<crate::watch::Teller> {
        self.cache.teller()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::Files;
    use crate::recipe::recipes;

    #[test]
    fn a_recipe_s_personal_build_decrypts_its_mcu() {
        for r in &recipes(&NoLibrary) {
            let p = personal(r);
            assert_eq!(p.corpus_mcu, None);
            assert_eq!(
                (&p.build, &p.installer, &p.pm, p.die()),
                (&r.build, &r.installer, &r.pm, r.die())
            );
        }
    }

    /// Every package a recipe names is given, once, the one that holds its own flash loader for that too.
    #[test]
    fn a_recipe_s_packages_are_each_given_once() {
        struct Empty;
        impl Host for Empty {
            fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
                Err(FileError::Absent(rel.to_owned()))
            }
            fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
                Err(FileError::Absent(rel.to_owned()))
            }
            fn read(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn write(&self, _: &str, _: &[u8]) -> Result<(), String> {
                Ok(())
            }
            fn remove(&self, _: &str) {}
        }
        for r in &recipes(&NoLibrary) {
            let one = |is: bool, b: u8| is.then(|| Package::One(vec![b]));
            let packages = Packages {
                package: Package::One(vec![1]),
                variant: one(r.variant_installer.is_some(), 2),
                loader: one(r.loader_apart().is_some(), 3),
            };
            let host = PersonalHost::with_package(r, packages, Some(vec![4]), &Empty);
            let files = Files::read(&host.recipe, &host).unwrap_or_else(|e| panic!("{}: {e:?}", r.build));
            assert!(matches!(files.package, Package::One(b) if b == [1]), "{}", r.build);
            assert_eq!(
                files.variant_package.is_some(),
                r.variant_installer.is_some(),
                "{}",
                r.build
            );
            let loader = files.loader_package.map(|p| matches!(p, Package::One(b) if b == [3]));
            assert_eq!(
                loader,
                r.loader.as_ref().map(|_| r.loader_apart().is_some()),
                "{}",
                r.build
            );
            assert!(
                host.package(&r.installer).is_err(),
                "{}: kept after it was read",
                r.build
            );
        }
    }

    /// A person's build is told by its host's teller, through the host over their files (the first boot of
    /// the `tiku`, `wd2` and `upp-omap1` families, `crate::watch`).
    #[cfg(feature = "watch")]
    #[test]
    fn the_host_s_teller_reaches_the_build() {
        struct Telling;
        impl Host for Telling {
            fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
                Err(FileError::Absent(rel.to_owned()))
            }
            fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
                Err(FileError::Absent(rel.to_owned()))
            }
            fn read(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn write(&self, _: &str, _: &[u8]) -> Result<(), String> {
                Ok(())
            }
            fn remove(&self, _: &str) {}
            fn teller(&self) -> Option<crate::watch::Teller> {
                Some(Box::new(|_, _, _| false))
            }
        }
        let r = &recipes(&NoLibrary)[0];
        let host = PersonalHost::new(r, Vec::new(), None, &Telling);
        assert!(host.teller().is_some_and(|mut t| !t("a", 1, 2)));
    }

    /// Without a product file a registered build's recipe is its bare one under the person's installer, where the
    /// product's rule lists the source; where it does not, the refusal asks for the file. An id of no modelled product
    /// is refused (a version no build registers: `crate::unlisted`'s tests).
    #[test]
    fn a_build_without_a_product_file_is_the_bare_recipe_or_a_refusal_in_words() {
        for r in &recipes(&NoLibrary) {
            let mine = BuildRecipe {
                installer: String::from("C:/mine/renamed.exe"),
                ..r.clone()
            };
            match (without_product_file(&mine), crate::find(&format!("{}-bare", r.build))) {
                (Ok(b), Some(bare)) => {
                    assert_eq!((b.pm.as_ref(), b.installer.as_str()), (None, "C:/mine/renamed.exe"));
                    assert_eq!(
                        (b.build, b.trust, b.sw_type, b.made),
                        (bare.build, bare.trust, bare.sw_type, bare.made)
                    );
                }
                (Err(e), None) => {
                    let e = e.to_string();
                    assert!(e.contains("needs its product file"), "{e}");
                }
                (got, bare) => panic!("{}: {got:?} against {bare:?}", r.build),
            }
            // a recipe that already has none is itself
            if let Some(bare) = crate::find(&format!("{}-bare", r.build)) {
                assert_eq!(without_product_file(&bare).ok(), Some(bare));
            }
        }
        let unlisted = recipes(&NoLibrary).into_iter().next().map(|r| BuildRecipe {
            build: String::from("zz99-v0100"),
            ..r
        });
        let e = unlisted.as_ref().map(without_product_file);
        assert!(
            matches!(&e, Some(Err(e)) if e.to_string().contains("zz99-v0100: not a firmware this ngfxe builds")),
            "{e:?}"
        );
    }
}
