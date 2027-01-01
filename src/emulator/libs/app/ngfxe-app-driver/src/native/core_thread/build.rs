// SPDX-License-Identifier: MPL-2.0

//! A flash image built natively from the person's own firmware package
//! (`docs/guide/running-ngfxe.md#building-a-phone-image-in-the-apps`). `firmware_files` (or files picked,
//! `PickFor::Firmware`, or a folder, `PickFor::FirmwareFolder`) are identified by their bytes on a thread
//! (`ngfxe_emu_factory::personal::identify`: an installer is opened, never run; a package's loose files, or a folder's,
//! as one set) and reported in the protocol's types through `ngfxe-app-factory`'s mapping, as the browser's factory
//! module does, variants included. `build_image` then runs on its own thread: the factory's stages over the given
//! files, passed whole (`personal::build_given`: an installer, or the set of a package's loose files or a folder's,
//! plus the product file when given; a model the factory builds without one needs none), into the first die cache. Each
//! stage reached goes to the page as a `build` event, and the end carries the image's key and whether it is byte for
//! byte the build's reference image (or, without a product file, the one it pins); the die's `origin` says *built*, and
//! the library follows. A build waits only for the files its row in the factory's table does not mark optional.
//! `cancel_build` stops a build between stages (the stage under way ends first; reported), and one told by the phone's
//! steps within its stage too (`ngfxe_emu_factory::watch`). A build goes on when its page is gone: the builds under way
//! are the program's ([`crate::native::makings`]), and a page that begins is told how they stand.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::protocol::Event;
use ngfxe_app_proto::support::{BuildProgress, FirmwareFile};
use ngfxe_emu_factory::personal;
use ngfxe_emu_factory::{FactoryError, FileError, Host, Progress};
use ngfxe_emu_proto::factory;
use ngfxe_host::files;

use super::files::name_of;
use super::{Core, In};
use crate::native::Makings;
use crate::native::copies::Copies;
use crate::native::makings::{Made, READING};
use crate::native::unpacking::within;

/// A factory host over a die cache on disk: reports the stages a build reaches as `build` events and checks the cancel
/// flag between stages. The die a build takes the place of is kept first for the phones whose snapshots need it
/// (`super::kept_images`); where it can't be, it stays and the build stops.
struct CacheHost {
    dies: PathBuf,
    build: String,
    makings: Makings,
    cancel: Arc<AtomicBool>,
    t0: Instant,
    /// Why the die there could not be kept.
    not_kept: Mutex<Option<String>>,
}

impl CacheHost {
    fn path(&self, rel: &str) -> PathBuf {
        files::under(&self.dies, rel)
    }

    /// Runs `change` on the cache's file `rel`, once the die it is of is kept, where it is a die's or that of a medium
    /// beside one.
    fn change(&self, rel: &str, change: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
        let p = self.path(rel);
        let die = p.with_extension("nor");
        let kept = self.makings.kept();
        let Some(kept) = kept.filter(|_| factory::is_die(&name_of(&die)) && die.is_file()) else {
            return change(&p);
        };
        kept.give_way(&die, || change(&p)).unwrap_or_else(|why| {
            *self.not_kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(why.clone());
            Err(why)
        })
    }

    /// Why the build stopped before it changed anything of the die there.
    fn not_kept(&self) -> Option<String> {
        self.not_kept.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Host for CacheHost {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: the person's files only")))
    }

    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        Err(FileError::Absent(format!("{rel}: the person's files only")))
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        self.change(rel, |p| {
            files::write_atomic(p, &files::process_tmp(p), bytes).map_err(|e| files::refusal(&e.error).to_owned())
        })
    }

    fn remove(&self, rel: &str) {
        let _ = self.change(rel, |p| {
            let _ = std::fs::remove_file(p);
            Ok(())
        });
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.t0.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn progress(&self, reached: Progress) {
        // a build told by the phone's steps has its parts told in place of the stage counts
        #[cfg(feature = "watch")]
        if ngfxe_emu_factory::watch::watching() {
            return;
        }
        let stage = reached.words().to_owned();
        let (done, of) = (reached.done(), Progress::STAGES);
        self.makings
            .stands(&self.build, BuildProgress::Running { stage, done, of });
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.not_kept().is_some()
    }

    /// A first boot told by the phone's steps (`ngfxe_emu_factory::watch`), as `build` events; a cancel stops the
    /// stage under way.
    #[cfg(feature = "watch")]
    fn teller(&self) -> Option<ngfxe_emu_factory::watch::Teller> {
        let (makings, build, cancel) = (self.makings.clone(), self.build.clone(), Arc::clone(&self.cancel));
        Some(Box::new(move |words: &str, done, of| {
            let stage = words.to_owned();
            makings.stands(&build, BuildProgress::Running { stage, done, of });
            !cancel.load(Ordering::Relaxed)
        }))
    }
}

/// The files under a folder given for a build, each by its path under the folder's name (`RH-20/rh_20.ini`), read: at
/// most [`FOLDER_MAX`] files, and within `most` bytes.
fn folder_files(dir: &Path, most: u64) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    for (rel, p) in ngfxe_app_shell::native::folders::walk(dir, &name_of(dir), FOLDER_MAX) {
        let b = read(&p, total, most).map_err(|e| format!("{rel}: {e}"))?;
        total += b.len() as u64;
        out.push((rel, b));
    }
    Ok(out)
}

/// The most files of a folder given for a build that are read.
const FOLDER_MAX: usize = 5_000;
/// The most bytes given for a build that are read, a file's or a folder's: an installer or an installed package holds a
/// few hundred MB at most. They are read into memory, and Android ends an app that takes more than the device spares.
const GIVEN_BYTES: u64 = if cfg!(target_os = "android") {
    512 << 20
} else {
    2 << 30
};

/// A file given for a build, whole; refused before it is read where it would make the `had` bytes more than `most`.
fn read(p: &Path, had: u64, most: u64) -> Result<Vec<u8>, String> {
    let unread = |e: std::io::Error| match e.kind() {
        // a picker's copy that the system cleared when it was short of room, or a person's file moved since
        std::io::ErrorKind::NotFound => "it is not there any more: choose the files again".to_owned(),
        _ => e.to_string(),
    };
    let size = std::fs::metadata(p).map_err(unread)?.len();
    if had.saturating_add(size) > most {
        return Err(format!("more than {} MB, larger than a firmware package", most >> 20));
    }
    std::fs::read(p).map_err(unread)
}

/// The files a build is given (files, and folders read whole), each by its name; a folder's by their paths under the
/// folder's name.
fn given(paths: &[PathBuf]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            out.extend(folder_files(p, GIVEN_BYTES)?);
        } else {
            let name = name_of(p);
            let b = read(p, 0, GIVEN_BYTES).map_err(|e| format!("{name}: {e}"))?;
            out.push((name, b));
        }
    }
    Ok(out)
}

/// A file given for a build, identified, unpacked in `unpack_in` where the host names a folder: a folder as one set of
/// its files.
fn identify(p: &Path, unpack_in: Option<&Path>) -> FirmwareFile {
    let name = name_of(p);
    let read = if p.is_dir() {
        folder_files(p, GIVEN_BYTES).and_then(|files| {
            let size = files.iter().map(|(_, b)| b.len() as u64).sum();
            Ok((size, within(unpack_in, || personal::identify_files(&name, files))?))
        })
    } else {
        read(p, 0, GIVEN_BYTES).and_then(|b| {
            let what = within(unpack_in, || personal::identify(&name, &b))?;
            Ok((b.len() as u64, what))
        })
    };
    let (size, x) = match read {
        Ok(x) => x,
        Err(e) => (
            0,
            personal::Identified {
                role: None,
                builds: Vec::new(),
                what: format!("does not read: {e}"),
                members: Vec::new(),
                without_variant: Vec::new(),
                without_software: Vec::new(),
                loader_of: Vec::new(),
                modem_of: Vec::new(),
                kind: personal::FileKind::Unknown,
            },
        ),
    };
    ngfxe_app_factory::firmware_file(p.display().to_string(), name, size, x)
}

/// A build on its thread: reads the given files (a folder's whole), builds the die from them (or takes the cache's
/// reference die) and writes its origin; returns the die and where it is, or why not (empty: cancelled). The factory
/// takes the files whole (`personal::build_given`): the product file among them by its content, an installer that holds
/// the build, else the set of a package's loose files or a folder's. Without a product file the die is the build's bare
/// one (`<build>-bare`) where its product's rule lays one; else the factory refuses. A version no build registers is
/// built the same way by its product's package rule (`ngfxe_emu_factory::unlisted`), its variant the package's.
fn run(build: &str, variant: Option<&str>, paths: &[PathBuf], host: &CacheHost, unpack_in: Option<&Path>) -> Made {
    let files = given(paths)?;
    // another variant than the reference: its image's id, which the factory reads the files for
    let wanted = ngfxe_emu_factory::variant::die_id_of(build, variant);
    let built =
        within(unpack_in, || personal::build_given(&wanted, files, host))?.map_err(|e| match host.not_kept() {
            Some(why) => why,
            None if host.cancelled() => String::new(),
            None => why(&e),
        })?;
    let die = host.path(&built.die);
    // where it came from, beside it (Firmware images says it is built), unless it was there already
    if !built.cached
        && let Some(dir) = die.parent()
    {
        let _ = ngfxe_app_shell::native::folders::write_atomic(
            &dir.join(ngfxe_app_model::store::layout::ORIGIN_FILE),
            b"built\n",
        );
    }
    Ok((built, die))
}

/// The factory's table, with the models of the families this build has beside the default one: the desktop offers them
/// all.
pub(super) fn table() -> ngfxe_emu_factory::support::Support {
    #[cfg(any(feature = "tiku", feature = "wd2", feature = "upp-omap1"))]
    {
        let mut t = ngfxe_emu_factory::support::table();
        t.models.extend(ngfxe_app_shell::intake::bringup_models());
        t.models.sort_by(|a, b| a.model.cmp(&b.model));
        t
    }
    #[cfg(not(any(feature = "tiku", feature = "wd2", feature = "upp-omap1")))]
    ngfxe_emu_factory::support::table()
}

/// The model of `build` and its row in the factory's table; a version no build registers by its own. `None` for a build
/// that is neither.
fn row(build: &str) -> Option<(String, ngfxe_emu_factory::support::BuildSupport)> {
    let unlisted =
        ngfxe_emu_factory::unlisted::Unlisted::by_id(build).and_then(|u| u.support("the data package installer"));
    table().models.into_iter().chain(unlisted).find_map(|m| {
        let b = m.builds.into_iter().find(|b| b.build == build)?;
        Some((m.model, b))
    })
}

/// The files of `build`'s row in the factory's table that a build waits for (those not marked optional) and was not
/// given, by name, a second installer and another phone's package left to the build itself; a version no build
/// registers by its own row (the product file optional where its product is built without one); `None` for a build that
/// is neither.
fn missing_files(build: &str, installer: bool, pm: bool) -> Option<Vec<String>> {
    use ngfxe_emu_factory::support::FileRole;
    let (_, row) = row(build)?;
    Some(
        row.files
            .iter()
            .filter(|f| !f.optional)
            .filter(|f| match f.role {
                FileRole::Installer => !installer,
                FileRole::ProductFile => !pm,
                // the build says which package is not among the files: a second installer where the variant wanted
                // needs it, another phone's for its flash loader
                FileRole::VariantInstaller | FileRole::LoaderPackage => false,
                // a person's file, never a row's
                FileRole::FlashFile => false,
            })
            .map(|f| f.name.clone())
            .collect(),
    )
}

/// A build's failure.
fn why(e: &FactoryError) -> String {
    match e {
        FactoryError::Absent(w) => w.clone(),
        FactoryError::Failed { stage, why } => format!("{} failed: {why}", stage.name()),
    }
}

impl Core {
    /// `Command::FirmwareFiles` (and the files picked): identified on a thread, told as `firmware_files`.
    pub(super) fn firmware_files(&self, paths: Vec<PathBuf>, copies: Copies) {
        self.offer(paths, Vec::new(), copies);
    }

    /// Files offered for a build and dropped archives, identified on a thread: the files reported as `firmware_files`;
    /// an archive holding an installer or a package's files reported with them, one holding none (an exported instance)
    /// taken into the list as a drop is. `copies`: those among them that are the app's own.
    pub(super) fn offer(&self, paths: Vec<PathBuf>, archives: Vec<PathBuf>, copies: Copies) {
        let (me, unpack_in) = (self.me.clone(), self.unpack_in.clone());
        let reading = self.makings.reading();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-firmware-files".to_owned())
            .spawn(move || {
                let _reading = reading;
                let identified = |p: &PathBuf| identify(p, unpack_in.as_deref());
                let mut files: Vec<FirmwareFile> = paths.iter().map(identified).collect();
                let mut others = Vec::new();
                for a in archives {
                    let f = identified(&a);
                    if f.role.is_some() {
                        files.push(f);
                    } else {
                        others.push(a);
                    }
                }
                let _ = me.send(In::Offered(files, others, copies));
            });
        if let Err(e) = spawned {
            self.post(&Event::FirmwareFiles { files: Vec::new() });
            self.notice(Notice::error(format!("The files were not read: {e}")));
        }
    }

    /// `Command::FirmwareVariants`: the variants the given files offer for `build`, read on a thread, reported as
    /// `firmware_variants`.
    pub(super) fn firmware_variants(&self, build: &str, paths: &[String]) {
        let (me, unpack_in) = (self.me.clone(), self.unpack_in.clone());
        let (b, paths): (String, Vec<PathBuf>) = (build.to_owned(), paths.iter().map(PathBuf::from).collect());
        let reading = self.makings.reading();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-firmware-variants".to_owned())
            .spawn(move || {
                let _reading = reading;
                let r = given(&paths)
                    .and_then(|files| within(unpack_in.as_deref(), || personal::offers(&b, &files)).flatten());
                let _ = match r {
                    Ok(o) => me.send(In::Variants(
                        b,
                        o.into_iter().map(ngfxe_app_factory::offer).collect(),
                        None,
                    )),
                    Err(why) => me.send(In::Variants(b, Vec::new(), Some(why))),
                };
            });
        if let Err(e) = spawned {
            self.post(&Event::FirmwareVariants {
                build: build.to_owned(),
                entries: Vec::new(),
                why: Some(format!("the files were not read: {e}")),
            });
        }
    }

    /// `Command::BuildImage`: the build's reference variant, or the variant of slug `variant`.
    pub(super) fn build_image(&mut self, build: &str, paths: &[String], variant: Option<&str>) {
        let fail = |core: &Core, why: String| {
            core.post(&Event::Build {
                build: build.to_owned(),
                progress: BuildProgress::Failed { why },
            });
        };
        // a registered build's recipe, else a version no build registers of a modelled product (`<slug>-v<version>`),
        // for which the person's package is read on the build's thread
        let recipe = ngfxe_emu_factory::find(build);
        let unlisted = ngfxe_emu_factory::unlisted::Unlisted::by_id(build).is_some();
        if recipe.is_none() && !unlisted {
            fail(self, format!("{build}: not a firmware this ngfxe builds"));
            return;
        }
        if self.makings.runs(build) {
            fail(self, "this firmware is being built already".to_owned());
            return;
        }
        let device = self.host.device;
        let Some(cache) = self.images.premade.cache() else {
            fail(self, format!("there is no folder on {device} to keep flash images in"));
            return;
        };
        // what the build waits for: the files of its row not marked optional (a product file the factory builds without
        // is not missing; the package is its installer, or its loose files, or a folder's); a version no build
        // registers by its own row
        let is_pm = |p: &String| p.to_ascii_lowercase().ends_with(".pm");
        let (pm, installer) = (paths.iter().any(is_pm), paths.iter().any(|p| !is_pm(p)));
        let missing: Vec<String> = match missing_files(build, installer, pm) {
            Some(m) => m,
            None if !installer || !pm => [
                (!installer).then_some("the data package installer"),
                (!pm).then_some("the Phoenix product file (.pm)"),
            ]
            .into_iter()
            .flatten()
            .map(str::to_owned)
            .collect(),
            None => Vec::new(),
        };
        if !missing.is_empty() {
            fail(self, format!("missing: {}", missing.join("; ")));
            return;
        }
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let name = row(build).map_or_else(|| build.to_owned(), |(model, b)| format!("{model} {}", b.firmware));
        let starting = BuildProgress::Running {
            stage: "starting".to_owned(),
            done: 0,
            of: Progress::STAGES,
        };
        let host = CacheHost {
            dies: cache.root().to_path_buf(),
            build: build.to_owned(),
            cancel: self.makings.began(build, &name, starting.clone(), paths.clone()),
            makings: self.makings.clone(),
            t0: Instant::now(),
            not_kept: Mutex::new(None),
        };
        let b = build.to_owned();
        let v = variant.map(str::to_owned);
        let unpack_in = self.unpack_in.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("ngfxe-build-{build}"))
            .spawn(move || {
                let made = run(&b, v.as_deref(), &paths, &host, unpack_in.as_deref());
                host.makings.ended(&b, made);
            });
        self.post(&Event::Build {
            build: build.to_owned(),
            progress: starting,
        });
        if let Err(e) = spawned {
            self.makings.ended(build, Err(format!("the build did not start: {e}")));
        }
    }

    /// A page that begins is told how the builds begun for an earlier one stand, and what an earlier run of the program
    /// did not finish, in one notice: a narrow page shows one at a time.
    pub(super) fn builds_so_far(&self) {
        let (standing, cut_short) = self.makings.so_far();
        for (build, progress) in standing {
            self.post(&Event::Build { build, progress });
        }
        let (device, app) = (self.host.device, self.host.app);
        let words: Vec<String> = cut_short
            .iter()
            .map(|what| match what.as_str() {
                // a person may have closed it too: no service holds the program while it only reads
                READING => format!(
                    "The firmware files were not read to the end: the {app} was ended meanwhile. Choose them again."
                ),
                name => format!(
                    "The flash image of the {name} was not finished: {device} ended the {app} while it was made. Build it again."
                ),
            })
            .collect();
        if !words.is_empty() {
            self.notice(Notice::error(words.join(" ")));
        }
    }

    /// A build's end: the image listed and told, or why there is none.
    pub(super) fn built(&mut self, build: String, cancelled: bool, made: Made) {
        let progress = match made {
            Err(_) if cancelled => BuildProgress::Cancelled,
            Err(why) => BuildProgress::Failed { why },
            Ok((built, die)) => {
                let key = self.key_of_die(&die).unwrap_or_else(|| die.display().to_string());
                self.start_scan();
                self.library();
                BuildProgress::Done {
                    key,
                    reference: built.reference,
                    kept: built.cached,
                    asks: built.asks,
                }
            }
        };
        self.post(&Event::Build { build, progress });
    }
}

#[cfg(test)]
mod tests {
    use super::{folder_files, missing_files, read};
    use ngfxe_app_shell::native::folders;
    use ngfxe_emu_factory::support::FileRole;
    use ngfxe_testkit::scratch::TempDir;

    /// The desktop lists the table's models and those of the families this build has beside them, each once, by name.
    #[test]
    fn the_desktop_lists_every_model_once_by_name() {
        let listed: Vec<_> = super::table().models.into_iter().map(|m| m.model).collect();
        assert!(listed.is_sorted_by(|a, b| a < b), "{listed:?}");
        for m in ngfxe_emu_factory::support::table().models {
            assert!(listed.contains(&m.model), "{}", m.model);
        }
    }

    /// A build waits only for the files its row does not mark optional: always the installer; never the product file of
    /// a model the factory builds from the installer alone. A product file is known by its role, whatever its name's
    /// case (`7250I.PM`).
    #[test]
    fn a_build_waits_only_for_the_files_not_optional() {
        let t = ngfxe_emu_factory::support::table();
        let builds: Vec<_> = t.models.iter().flat_map(|m| m.builds.iter()).collect();
        assert!(!builds.is_empty());
        for b in builds {
            let installer = b.files.iter().find(|f| !f.optional).map(|f| f.name.clone());
            let pm_needed = b.files.iter().any(|f| f.role == FileRole::ProductFile && !f.optional);
            assert_eq!(missing_files(&b.build, true, true), Some(Vec::new()), "{}", b.build);
            assert_eq!(
                missing_files(&b.build, false, true),
                installer.map(|n| vec![n]),
                "{}: its installer, a second one never named here",
                b.build
            );
            assert_eq!(
                missing_files(&b.build, true, false).map(|m| m.is_empty()),
                Some(!pm_needed),
                "{}",
                b.build
            );
        }
        assert_eq!(missing_files("nosuch", false, false), None);
    }

    /// What is given for a build is read within a bound, a folder's files counted together.
    #[test]
    fn more_than_a_package_is_not_read() {
        let dir = TempDir::new("given").expect("a folder");
        let (a, b) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        folders::write_atomic(&a, &[1; 6]).expect("a file");
        folders::write_atomic(&b, &[2; 5]).expect("a file");
        assert_eq!(read(&a, 0, 6).map(|x| x.len()), Ok(6));
        assert!(read(&a, 1, 6).is_err_and(|e| e.contains("larger than a firmware package")));
        assert_eq!(folder_files(dir.path(), 11).map(|x| x.len()), Ok(2));
        assert!(folder_files(dir.path(), 10).is_err());
        // a picker's copy that is gone by now
        let gone = dir.path().join("gone.exe");
        assert!(read(&gone, 0, 6).is_err_and(|e| e.ends_with("choose the files again")));
    }
}
