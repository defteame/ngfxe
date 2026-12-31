// SPDX-License-Identifier: MPL-2.0

//! A launch's inputs, read from the host's files with `ngfxe run`'s reader (`ngfxe_hostlink::frontend::inputs`; the
//! plan they follow is the shell's, `ngfxe_app_shell::native::launch`): the image's bytes, the built-in landmark set,
//! the camera's picture, the microphone's WAV, the backup cell, and the placed threads LLE mode's translator compiles
//! on.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use ngfxe_app_shell::native::folders::{PhoneDir, Roots, unix_now};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::SessionInputs;
use ngfxe_host::placement::Policy;

use super::core_thread::In;
use crate::driver;

/// The placement policy the desktop's machine runs under (`ngfxe_host::placement`): `NGFXE_PLACEMENT` when set, else
/// `apart` (the core's thread, the machine's, on its own cores, the translator's compiler threads on the others); the
/// sound's callback thread raised. On Android the system places every thread (`off`): it knows the phone's fast and slow
/// cores, and the web view draws on the fast ones too.
#[must_use]
pub(crate) fn placement() -> Policy {
    let own = if cfg!(target_os = "android") {
        Policy::OFF
    } else {
        Policy::APART
    };
    Policy::from_env().ok().flatten().unwrap_or(own)
}

/// The parts of a phone of several nodes that this app can lend a thread of their own (`SessionInputs::core`): its
/// modem's DSP, and its application engine's where the number of threads is fixed at three (`super::threads`). On
/// Android it runs whole on the core's: what a second one is worth to such a phone has not been measured there yet.
const BESIDE: (bool, bool) = if cfg!(target_os = "android") {
    (false, false)
} else {
    (true, true)
};
/// The engine's switch for it (`ngfxe_node_omap1::levers::TWO_CORES`).
const ENGINE_BESIDE: &str = "app-two-cores";

/// Lends the parts of a phone of several nodes no thread but as `modem` and `engine` say; a switch given by name stays.
fn lends(i: &mut SessionInputs, (modem, engine): (bool, bool)) {
    if !modem && !engine {
        i.core = None;
    }
    if !engine && !i.speed.iter().any(|(name, _)| name == ENGINE_BESIDE) {
        i.speed.push((String::from(ENGINE_BESIDE), false));
    }
}

/// The session's inputs for `options` as `ngfxe run` reads them: the host's side by every frontend's reader
/// (`--signatures`' file, `--camera FILE`'s picture, `--mic`'s WAV, `--rtc`'s backup cell advanced by the host time
/// since it was written, the threads LLE mode's translator compiles on; the asking thread is the core's, where the
/// session opens), then the app's own: the image's bytes (read by the caller), what lies beside its die as `ngfxe run`
/// reads it (the files beside the image named by their slots: the SIM card's contents, a 6230's NAND beside its NOR;
/// without one, the session starts with a new SIM card, and refuses a die whose medium is missing unless the start has
/// it laid erased, `crate::kept::lay_missing`) and the built-in landmark set when no file names one. A phone of several
/// nodes is lent threads for its parts as [`BESIDE`] says.
#[must_use]
pub(crate) fn host_inputs(options: &SessionOptions, image: Vec<u8>) -> SessionInputs {
    let now = i64::try_from(unix_now()).unwrap_or(i64::MAX);
    // a way to start threads, where any phone may have some here: how many it gets is asked as it opens
    let beside = super::threads::computer().any();
    let mut i = ngfxe_hostlink::frontend::inputs::host_side_with(options, now, placement(), beside);
    i.image = Some(Ok(image));
    for (slot, path) in ngfxe_emu_session::open::media::media_beside(options, &i) {
        let most = ngfxe_emu_session::open::media::longest(&slot.0, ngfxe_app_shell::image::STAGE_MAX);
        let m = ngfxe_hostlink::frontend::inputs::file_beside(&path, Some(most));
        i.media.push((slot, m));
    }
    if BESIDE != (true, true) && ngfxe_emu_session::open::media::several_nodes(options, &i) {
        lends(&mut i, BESIDE);
    }
    i.builtin_signatures = options.instruments.signatures.is_none();
    i
}

/// What lies beside the die for a session that opens from a copy of the die it starts from (the replay folder's
/// `start.nor`, `copy` in `options`; `from` the die copied): each read from beside `from` (or its copy kept packed
/// there, where `from` is a replay's) and kept beside the copy, packed as the copy is
/// (`ngfxe_app_shell::native::launch::keep_copy`), in place of what [`host_inputs`] found beside the copy, so the
/// session's log names files that stay. One not beside `from` stays missing. `card`: the phone's own memory card,
/// wherever it starts from (a snapshot's lies beside `from`).
///
/// The memory card is kept once for every start that has it (`ngfxe_app_shell::startdie::SHARED_CARDS`), unpacked: one
/// known already (by the note beside the phone's own card, or by the name a replay folder gives it) is linked in and
/// nothing is written; a new one is kept (`ngfxe_app_shell::native::launch::keep_card`), on a thread of its own, off the
/// start's path, where the phone goes on from what its folder keeps (`goes_on`: what it writes to its card goes to the
/// file's end), else at once, before its files are written whole. One that can't be kept is said (`said`).
pub(crate) fn media_from(
    inputs: &mut SessionInputs,
    options: &SessionOptions,
    from: &Path,
    card: Option<&Path>,
    goes_on: bool,
    said: &Sender<In>,
) {
    use ngfxe_emu_session::open::media::{MMC, beside, longest, media_beside};
    let copied = !matches!(&options.media.image, Some(ngfxe_emu_proto::options::ImageSource::Flash(p)) if Path::new(p.as_str()) == from);
    let from = from.display().to_string();
    for (slot, at) in media_beside(options, inputs) {
        let own = slot.0.rsplit_once('.').map_or(slot.0.as_str(), |(_, s)| s);
        let src = match card.filter(|_| own == MMC) {
            Some(card) => card.display().to_string(),
            None => beside(&from, own),
        };
        if src == at {
            continue;
        }
        let most = longest(&slot.0, ngfxe_app_shell::image::STAGE_MAX);
        let m = ngfxe_hostlink::frontend::inputs::file_beside(&src, Some(most));
        // never beside an image that other phones are made from
        if let Ok(b) = &m
            && copied
        {
            if own == MMC {
                card_for((Path::new(&at), Path::new(&src)), card, b, goes_on, said);
            } else {
                let _ = ngfxe_app_shell::native::launch::keep_copy(Path::new(&at), b);
            }
        }
        if let Some(given) = inputs.media.iter_mut().find(|(s, _)| *s == slot) {
            given.1 = m;
        }
    }
}

/// The memory card a start's replay folder has (`at`, its `start.mmc`), `src` the file it was read from (the phone's own
/// card, `own`, or a replay's), `bytes` as read: known already, linked in and nothing written; else kept once read again
/// (`ngfxe_app_shell::native::launch::keep_card`), on a thread of its own where the phone `goes_on` ([`media_from`]).
fn card_for((at, src): (&Path, &Path), own: Option<&Path>, bytes: &[u8], goes_on: bool, said: &Sender<In>) {
    use ngfxe_app_shell::native::launch;
    let Some(stamp) = ngfxe_app_shell::startdie::card_stamp(bytes) else {
        return;
    };
    let known = match own {
        Some(own) => launch::own_card_noted(own, bytes),
        None => launch::replay_card(src),
    };
    if known.is_some_and(|c| launch::link_card(at, c)) {
        return;
    }
    let (at, src, own, said) = (
        at.to_path_buf(),
        src.to_path_buf(),
        own.map(Path::to_path_buf),
        said.clone(),
    );
    let (lost, copy) = (said.clone(), at.clone());
    let keep = move || {
        if launch::keep_card(&at, &src, stamp, own.as_deref()).is_err() {
            let _ = said.send(In::CardNotKept(at));
        }
    };
    if !goes_on {
        keep();
    } else if std::thread::Builder::new()
        .name(String::from("replay card"))
        .spawn(keep)
        .is_err()
    {
        let _ = lost.send(In::CardNotKept(copy));
    }
}

/// This build of ngfxe's identity for its translators' stores (`ngfxe_app_shell::xlat_store`): its version and the
/// SHA-256 of the file its own code lies in ([`own_file`]), so a store another build wrote (another version, another
/// commit, any change of its code) is never read. The core reads it once, as the first phone opens or *Storage…* is
/// asked, and keeps it; `None` where the file cannot be read (no store then).
#[must_use]
pub(crate) fn build_identity() -> Option<String> {
    identity_of(&own_file()?)
}

/// The identity of the build whose code lies in `file`.
fn identity_of(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    Some(format!(
        "ngfxe {}+{}",
        env!("CARGO_PKG_VERSION"),
        ngfxe_digest::sha256_hex(&bytes)
    ))
}

/// The file this code was loaded from. Not always the running program: where the core is a library, the program that
/// loaded it is another's (an Android app's process runs the system's own starter), the same for every build of ours.
/// Linux and Android say what each address was loaded from: the program, a library, or the package a library lies in.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn own_file() -> Option<PathBuf> {
    let maps = std::fs::read("/proc/self/maps").ok()?;
    mapped_from(&String::from_utf8_lossy(&maps), own_file as *const () as usize as u64)
}

/// The file this code was loaded from: the running program, which holds the core.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn own_file() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// The file mapped at the address `at`, as Linux lists a process's mappings (`/proc/self/maps`: the addresses, the
/// rights, the offset, the device, the file's number and its path). `None` for an address no file is mapped at. A file
/// deleted or replaced since is listed as `… (deleted)`, a path nothing is read from.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn mapped_from(maps: &str, at: u64) -> Option<PathBuf> {
    maps.lines().find_map(|line| {
        let mut fields = line.splitn(6, ' ');
        let (from, to) = fields.next()?.split_once('-')?;
        let hex = |s| u64::from_str_radix(s, 16).ok();
        if !(hex(from)?..hex(to)?).contains(&at) {
            return None;
        }
        let path = fields.nth(4)?.trim_start();
        path.starts_with('/').then(|| PathBuf::from(path))
    })
}

/// The translators' store of the phone folder `dir` (`ngfxe_app_shell::xlat_store`) for a session: records kept from
/// the start (`inputs.xlat_record`), and where stores are taken (`xlat_store::TAKEN`) the newest of this version for it
/// taken (`inputs.xlat_store`); the stores beyond the cap removed first (another version's, then the oldest; this
/// phone's stay). Where the session keeps the store; `None` while stores are not written (`xlat_store::WRITTEN`: no
/// records kept, none taken, none removed) or without the build's identity (`build`, [`build_identity`]).
#[must_use]
pub(crate) fn xlat_store(
    roots: &Roots,
    dir: &PhoneDir,
    inputs: &mut SessionInputs,
    build: Option<&str>,
) -> Option<Box<driver::StorePlace>> {
    use ngfxe_app_shell::xlat_store::{self as xs, CAP, DIR};
    if !xs::WRITTEN {
        return None;
    }
    let build = build?;
    let phone = dir.slug();
    let at = roots.xlat_stores();
    let mut l = ngfxe_app_shell::storage_use::Listing::default();
    for e in std::fs::read_dir(&at).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        l.files
            .push((format!("{DIR}/{name}"), e.metadata().ok().map(|m| m.len())));
    }
    let stores = xs::stores(&l);
    for p in xs::over_cap(&stores, build, CAP, &phone) {
        let _ = std::fs::remove_file(roots.data.join(p));
    }
    if xs::TAKEN
        && let Some(k) = xs::newest(&stores, &phone, build)
        && let Ok(b) = std::fs::read(roots.data.join(&k.path))
    {
        inputs.xlat_store = ngfxe_emu_session::XlatStore::of(b, build);
    }
    inputs.xlat_record = true;
    let slash = |p: &Path| p.display().to_string().replace('\\', "/");
    Some(Box::new(driver::StorePlace {
        dir: slash(&at),
        phone: phone.clone(),
        build: build.to_owned(),
        old: xs::own(&stores, &phone, build)
            .iter()
            .map(|p| slash(&roots.data.join(p)))
            .collect(),
    }))
}

/// LLE mode's DSP translator profiles for a session (the same for the web and native cores, for every phone:
/// `ngfxe_app_shell::dsp`).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct XlatProfiles {
    /// Where the translator's profile is kept, with the entries each place holds now: the phone's folder
    /// ([`ngfxe_app_shell::dsp::XLAT_PROFILE`]) and its DSP program's ([`Roots::program_profile`]). The driver writes
    /// the profile there again as it grows, once a minute and at the end (`driver::Launch::xlat_profiles`);
    /// *Export phone instance*'s zip and a duplicate take the folder's along.
    pub(crate) kept: Vec<(PathBuf, u32)>,
    /// The session's warm start: those two and the one the factory left beside the image, back to back
    /// ([`ngfxe_app_shell::dsp::warm_start`]); none the first time or where none can be read: a cold start, never a
    /// refusal.
    pub(crate) warm: Option<Vec<u8>>,
}

/// The [`XlatProfiles`] of a session of `options` whose phone folder is `dir`, over the host's `roots`, from the image
/// at `image_path` with bytes `image` (its DSP program's identity, `ngfxe_app_shell::dsp::program_of`), when the
/// session runs the phone's own DSP code translated; stand-in and interpreter-only sessions keep none.
#[must_use]
pub(crate) fn xlat_profiles(
    options: &SessionOptions,
    dir: &PhoneDir,
    roots: &Roots,
    image_path: &Path,
    image: &[u8],
) -> XlatProfiles {
    if !crate::dsp::lle(&options.machine.dsp) {
        return XlatProfiles::default();
    }
    let program = ngfxe_app_shell::dsp::program_of(image).map(|id| roots.program_profile(&id));
    let mut kept = Vec::new();
    let mut read = Vec::new();
    for p in core::iter::once(dir.path.join(ngfxe_app_shell::dsp::XLAT_PROFILE)).chain(program) {
        let b = std::fs::read(&p).unwrap_or_default();
        kept.push((p, ngfxe_app_shell::dsp::profile_entries(&b).unwrap_or(0)));
        read.push(b);
    }
    let image_at = image_path.display().to_string().replace('\\', "/");
    if let Some(f) = ngfxe_app_shell::dsp::factory_profile_of(&image_at)
        && let Ok(b) = std::fs::read(f)
    {
        read.push(b);
    }
    XlatProfiles {
        kept,
        warm: ngfxe_app_shell::dsp::warm_start(read),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_shell::native::folders::write_atomic;
    use ngfxe_emu_proto::options::DspChoice;
    use ngfxe_testkit::scratch::TempDir;

    /// With a thread for neither part none is lent; with one for the modem's alone the engine's switch is off, unless the
    /// start names it.
    #[test]
    fn a_part_without_a_thread_of_its_own_stays_on_the_core_s() {
        let lent = |parts, given: &[(&str, bool)]| {
            let mut i = SessionInputs {
                core: Some(ngfxe_emu_session::Spawner::new(|_| ())),
                speed: given.iter().map(|&(n, on)| (String::from(n), on)).collect(),
                ..SessionInputs::default()
            };
            lends(&mut i, parts);
            (i.core.is_some(), i.speed)
        };
        let off = || vec![(String::from(ENGINE_BESIDE), false)];
        assert_eq!(lent((true, true), &[]), (true, vec![]));
        assert_eq!(lent((true, false), &[]), (true, off()));
        assert_eq!(lent((false, false), &[]), (false, off()));
        let given = [(ENGINE_BESIDE, true)];
        assert_eq!(
            lent((true, false), &given),
            (true, vec![(String::from(ENGINE_BESIDE), true)])
        );
    }

    fn with(dsp: DspChoice) -> SessionOptions {
        let mut o = SessionOptions::default();
        o.machine.dsp = dsp;
        o
    }

    /// A synthetic DCT-4 image whose DSP region (`0x104` to the MCU's entry at `+0x400`) is filled from `seed`: its
    /// program's identity follows the seed.
    fn image(seed: u8) -> Vec<u8> {
        let mut b = vec![0u8; 0x800];
        b[0x100..0x104].copy_from_slice(&(0xEA00_0000u32 | ((0x400 - 0x108) / 4)).to_be_bytes());
        for (i, x) in b.iter_mut().enumerate().take(0x400).skip(0x104) {
            *x = seed.wrapping_add(i as u8);
        }
        b
    }

    /// A profile of `n` entries as its header counts them (`ngfxe_app_shell::dsp::profile_entries`), its body `body`.
    fn profile(n: u8, body: &[u8]) -> Vec<u8> {
        [b"XLP3".as_slice(), &[n, 0, 0, 0], body].concat()
    }

    /// The desktop's LLE sessions keep the DSP translator's profile in the phone's folder and start warm from it, as
    /// the web core's do, and in the place kept for its DSP program, so a new phone of that program starts warm from
    /// what another left, plus the factory's profile beside its image; the stand-in's keep none.
    #[test]
    fn an_lle_session_keeps_its_translator_profile_by_phone_and_by_program() {
        let scratch = TempDir::new("native-launch-xlat").unwrap();
        let d = scratch.path();
        let roots = Roots::under(d);
        let (img, other) = (image(1), image(2));
        let id = ngfxe_app_shell::dsp::program_of(&img).expect("a DCT-4 image's program");
        assert_ne!(ngfxe_app_shell::dsp::program_of(&other), Some(id.clone()));
        let at = roots.caches[0].join("ab12-0100").join("r3").join("final.nor");
        let dir = PhoneDir::new(d.join("my-phone"));
        let own = dir.path.join(ngfxe_app_shell::dsp::XLAT_PROFILE);
        let program = roots.program_profile(&id);
        assert_eq!(program, d.join("data").join("dsp-xlat").join(format!("{id}.xlp")));
        // the first session: where, nothing yet (a cold start)
        let first = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(first.kept, vec![(own.clone(), 0), (program.clone(), 0)]);
        assert_eq!(first.warm, None);
        assert_eq!(
            xlat_profiles(&with(DspChoice::Shadow), &dir, &roots, &at, &img)
                .kept
                .len(),
            2
        );
        assert_eq!(
            xlat_profiles(&with(DspChoice::Hle), &dir, &roots, &at, &img),
            XlatProfiles::default()
        );
        // another phone of the program left its profile: this one starts warm from it
        let theirs = profile(2, b"theirs");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, &theirs).unwrap();
        let second = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(second.kept, vec![(own.clone(), 0), (program.clone(), 2)]);
        assert_eq!(second.warm.as_deref(), Some(theirs.as_slice()));
        // its own beside, and the factory's beside its image: all three, back to back
        let mine = profile(1, b"mine");
        let factory = profile(3, b"factory");
        std::fs::create_dir_all(&dir.path).unwrap();
        std::fs::write(&own, &mine).unwrap();
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at.with_file_name(ngfxe_app_shell::dsp::XLAT_PROFILE), &factory).unwrap();
        let third = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &img);
        assert_eq!(third.kept, vec![(own.clone(), 1), (program, 2)]);
        assert_eq!(third.warm, Some([mine.as_slice(), &theirs, &factory].concat()));
        // another program's phone: its own and the factory's, not this program's
        let elsewhere = xlat_profiles(&with(DspChoice::Lle), &dir, &roots, &at, &other);
        assert_eq!(elsewhere.warm, Some([mine.as_slice(), &factory].concat()));
    }

    /// Two builds of one version, each a library in its app's package, both run by the system's one starter: their
    /// identities differ, and so does the starter's own. The lists are an Android app's, cut to what matters.
    #[test]
    fn two_builds_loaded_by_the_same_program_have_two_identities() {
        let t = TempDir::new("build-identity").expect("a scratch directory");
        let write = |p: &Path, bytes: &str| write_atomic(p, bytes.as_bytes()).expect("a file written");
        let starter = t.path().join("app_process64");
        write(&starter, "the system's starter");
        let loaded = |build: &str| {
            // a package's folder has a name of its own each time it is installed; a space in it is no field's end
            let package = t.path().join(format!("app {build}")).join("base.apk");
            std::fs::create_dir_all(package.parent().expect("its folder")).expect("a folder");
            write(&package, &format!("the package of build {build}"));
            // the paths of this computer's scratch folder, said as Linux says one
            let said = |p: &Path| format!("/{}", p.display());
            let maps = format!(
                "5b1c2d3000-5b1c2db000 r--p 00000000 fd:05 2311       {starter}\n\
                 5b1c2db000-5b1c2df000 r-xp 00008000 fd:05 2311       {starter}\n\
                 7a10000000-7a10800000 rw-p 00000000 00:00 0          [anon:libc_malloc]\n\
                 7a11000000-7a11400000 r--p 00004000 fe:2c 91234      {package}\n\
                 7a11400000-7a12800000 r-xp 00404000 fe:2c 91234      {package}\n\
                 7a12800000-7a12900000 rw-p 00000000 00:00 0 \n",
                starter = said(&starter),
                package = said(&package),
            );
            let file = |at| {
                mapped_from(&maps, at).map(|p| {
                    let p = p.display().to_string();
                    PathBuf::from(p.strip_prefix('/').expect("said with a slash before"))
                })
            };
            assert_eq!(file(0x5b_1c2d_b010), Some(starter.clone()));
            assert_eq!(file(0x7a_113f_ffff), Some(package.clone()), "a mapping's last bytes");
            assert_eq!(file(0x7a_1280_0000), None, "memory of no file");
            assert_eq!(file(0x7a_1000_0000), None, "memory with a name");
            assert_eq!(file(0x10), None, "nothing there");
            identity_of(&file(0x7a_1200_0000).expect("the core's code")).expect("the package read")
        };
        let (one, two) = (loaded("one"), loaded("two"));
        assert_ne!(one, two);
        assert_ne!(Some(&one), identity_of(&starter).as_ref());
        // this test's own program holds the core: its identity is the program's
        assert_eq!(
            build_identity(),
            identity_of(&std::env::current_exe().expect("this program"))
        );
    }

    /// While stores are not written (`xlat_store::WRITTEN`) a session has no store: none taken, no records kept, every
    /// store left where it lies. Where they are, a phone's newest store of this version is taken where stores are taken
    /// (`xlat_store::TAKEN`), none otherwise; records kept from the start, and its stores of this version listed to go
    /// once a newer one is written (another build's of the version too: refused by its key as it is taken); another
    /// version's and another phone's are neither taken nor listed.
    #[test]
    fn a_phones_newest_store_is_taken_only_where_stores_are() {
        let t = TempDir::new("xlat-store-inputs").expect("a scratch directory");
        let roots = Roots::under(t.path());
        let dir = PhoneDir::of(&roots, "p");
        let identity = build_identity().expect("the test's own program read");
        let build = identity.as_str();
        let at = roots.xlat_stores();
        std::fs::create_dir_all(&at).expect("the stores' folder");
        let put = |phone: &str, b: &str, unix: i64, bytes: &[u8]| {
            let p = at.join(ngfxe_app_shell::xlat_store::name_of(phone, b, unix));
            write_atomic(&p, bytes).expect("a store written");
            p.display().to_string().replace('\\', "/")
        };
        let old = put("p", build, 10, b"old");
        let version = build.split_once('+').map_or(build, |(v, _)| v);
        let sibling = put(
            "p",
            &format!("{version}+another"),
            15,
            b"another build's of the version",
        );
        let new = put("p", build, 20, b"new");
        put("p", "ngfxe 0.0.1+x", 30, b"another version's");
        put("q", build, 40, b"another phone's");
        let mut inputs = SessionInputs::default();
        let place = xlat_store(&roots, &dir, &mut inputs, Some(build));
        if !ngfxe_app_shell::xlat_store::WRITTEN {
            assert!(place.is_none() && !inputs.xlat_record && inputs.xlat_store.get().is_none());
            assert_eq!(
                std::fs::read_dir(&at).map(Iterator::count).ok(),
                Some(5),
                "every store where it lies"
            );
            return;
        }
        let place = place.expect("the store's place");
        let taken = ngfxe_app_shell::xlat_store::TAKEN.then(|| (b"new".to_vec(), build.to_owned()));
        assert_eq!(inputs.xlat_store.get().map(|(b, w)| (b.to_vec(), w.to_owned())), taken);
        assert!(inputs.xlat_record);
        assert_eq!((place.phone.as_str(), place.build.as_str()), ("p", build));
        assert_eq!(place.old, [old, sibling, new]);
    }
}
