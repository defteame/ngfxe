// SPDX-License-Identifier: MPL-2.0

//! The host's roots, shared by both tracks' programs, their test kits and `xtask`:
//!
//! - the environment table ([`ENV`]): each variable of the products and the data roots, with its default and meaning
//!   (a trial's own knobs are not here);
//! - the rule that reads one ([`read_env`]): an empty value is unset;
//! - the data roots ([`Root`], [`resolve_with`]): a root's variable names a directory, which must exist (set but
//!   missing is a [`RootError`], never a fallback); else its default beside the repository, `/`-separated and relative
//!   to the repository's parent folder ([`repository`]);
//! - the user's cache directory ([`user_cache`]): `%LOCALAPPDATA%\ngfxe`, `~/Library/Caches/ngfxe`,
//!   `$XDG_CACHE_HOME/ngfxe` (else `~/.cache/ngfxe`), the cache's default where `NGFXE_CACHE` is unset;
//! - the cache ([`cache`], [`existing_cache`]): `NGFXE_CACHE`, else the user's cache directory; a build's newest die in
//!   it ([`newest_die`]);
//! - one reader per variable: the job quota ([`jobs`]), the switches' rule ([`flag`]) and the loud skip's
//!   ([`require_inputs`]), a variable as a path ([`env_path`]), a root a flag may give ([`flag_or_resolve`]). A reader
//!   that belongs to a type sits beside it ([`crate::placement::Policy::from_env`], `ngfxe_images::source::from_env`,
//!   `ngfxe_images_publish::s3::Credentials::from_env`). Each program keeps its own default.
//!
//! A refusal's words are [`RootError`]'s `Display`; programs print it unchanged.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

/// One variable of the table.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnvVar {
    /// Its name.
    pub canonical: &'static str,
    /// What applies when it is not set.
    pub default: &'static str,
    /// What it names.
    pub meaning: &'static str,
}

const fn v(canonical: &'static str, default: &'static str, meaning: &'static str) -> EnvVar {
    EnvVar {
        canonical,
        default,
        meaning,
    }
}

/// The environment table: the variables of the products and of the data roots.
pub const ENV: [EnvVar; 25] = [
    v("NGFXE_CORPUS", "../ngfxe-corpus", "the decrypted-image corpus"),
    v(
        "NGFXE_FIRMWARES",
        "../_firmware/Nokia_DCT4_firmwares",
        "the data package installers",
    ),
    v(
        "NGFXE_BB5_FIRMWARES",
        "../_firmware/Nokia_BB5_firmwares_subset",
        "the BB5 data package installers",
    ),
    v(
        "NGFXE_DCT3_FIRMWARES",
        "../_firmware/Nokia_DCT3_firmwares",
        "the DCT-3 firmware packages",
    ),
    v(
        "NGFXE_LIBRARY",
        "ngfxe-library.tsv beside the corpus root",
        "the firmware library index: where the files the catalogue pins sit under the firmwares and corpus roots, by \
         SHA-256 (`ngfxe library index` writes it; `ngfxe_host::library`)",
    ),
    v(
        "NGFXE_CACHE",
        "%LOCALAPPDATA%\\ngfxe (XDG and macOS equivalents)",
        "the cache: dies/, bench/, validate/, fw/, gen/",
    ),
    v("NGFXE_SINGLESTEP", "../ngfxe-singlestep", "the SingleStepTests dataset"),
    v(
        "NGFXE_JOBS",
        "each program's own: the scenario runner min(8, cores − 2), the trials, the A/B and xtask the cores, `ngfxe \
         factory` 3, the tools' census 1",
        "the emulator job quota",
    ),
    v("NGFXE_REQUIRE_CORPUS", "unset", "make every loud skip a failure"),
    v("NGFXE_TEST_SEED", "fixed", "the randomised tests' seed"),
    v("NGFXE_CARGO", "the first runnable cargo", "the hooks' cargo"),
    v(
        "NGFXE_NFP_KEY_FILE",
        "unset",
        "the user-supplied NFP key (secret, memory only)",
    ),
    v(
        "NGFXE_ORACLE_AMR",
        "unset: the DSP's AMR trial skips loudly",
        "the 3GPP TS 26.074 test sequences (their `seq` folder: `T_INP`, `T_122`, ...), out of tree, facts only: the \
         reference encoder's frames the DSP's AMR encoder is held to",
    ),
    v(
        "NGFXE_ORACLE_FR",
        "unset: the DSP's full-rate trial skips loudly",
        "the 3GPP TS 46.010 (ex-06.10) test sequences in one folder (`SeqNN[h].cod`, `.out`, `Homing01`), out of tree, \
         facts only: the reference decoder's speech the DSP's full-rate decoder is held to",
    ),
    v(
        "NGFXE_ORACLE_EFR",
        "unset: the DSP's enhanced full-rate trial skips loudly",
        "the 3GPP TS 46.054 test sequences in one folder (`TESTnn.DEC`, `.OUT`), out of tree, facts only: the \
         reference decoder's speech the DSP's enhanced full-rate decoder is held to",
    ),
    v(
        "NGFXE_NOR_DUMP",
        "unset: the trial over a phone's NOR read off the chip skips loudly",
        "a phone's whole NOR read off the chip, its MCU stored as its installer's records give it (a file), a \
         person's own and out of tree: `nor_dump` makes its flash image and holds it to its build's flash image and \
         its installer's language pack",
    ),
    v(
        "NGFXE_IMAGE_SERVER",
        "unset: the desktop app's registries, ngfxe's once turned on",
        "the one registry of pre-built images asked: its index's or folder's http(s) URL, or a folder",
    ),
    v(
        "NGFXE_PLACEMENT",
        "apart",
        "where LLE mode's machine thread and its translator's compiler threads run: apart (cores of their own, the \
         compiler threads on the others) or off (the system's placement); `ngfxe run --placement` wins",
    ),
    v(
        "NGFXE_THREADS",
        "unset: as many as there are processor cores for",
        "how many threads the desktop app runs a phone on: 1, 2 or 3, as far as the phone can use them",
    ),
    v(
        "NGFXE_DESKTOP_DATA",
        "unset: the host's folders",
        "the desktop app's folders, as `ngfxe-desktop --data DIR` names them: `data/`, `config/`, `dies/`, `webview/`",
    ),
    v(
        "NGFXE_DEVICE_CONTENT",
        "ngfxe-assets' device-content/ in the checkout",
        "the device content a scenario offers (`ngfxe scenario --device-content`)",
    ),
    v(
        "NGFXE_S3_ACCESS_KEY_ID",
        "unset: no object store is written",
        "the object store's access key id (`ngfxe factory publish --s3`, `cargo xtask images`): never a flag, never \
         printed (`ngfxe_images_publish::s3::Credentials::from_env`)",
    ),
    v(
        "NGFXE_S3_SECRET_ACCESS_KEY",
        "unset: the file NGFXE_S3_SECRET_ACCESS_KEY_FILE names",
        "the object store's secret access key",
    ),
    v(
        "NGFXE_S3_SECRET_ACCESS_KEY_FILE",
        "unset",
        "a file holding the secret access key (a mounted secret), read where NGFXE_S3_SECRET_ACCESS_KEY is unset",
    ),
    v(
        "NGFXE_S3_REGION",
        "auto (R2's)",
        "the object store's region, where `--region` does not name one",
    ),
];

/// A variable of the table by its name.
#[must_use]
pub fn var(canonical: &str) -> Option<&'static EnvVar> {
    ENV.iter().find(|e| e.canonical == canonical)
}

/// The environment of this process: `name`'s value, `None` when it is unset or empty.
#[must_use]
pub fn process_env(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// The table's row `canonical` read from this process's environment: its value, `None` when it is unset or empty (and
/// for a name the table lacks).
#[must_use]
pub fn read_env(canonical: &str) -> Option<OsString> {
    var(canonical).and_then(|v| process_env(v.canonical))
}

/// The table's row `canonical` as a path ([`read_env`]): a file or a folder it names, `None` when it is unset.
#[must_use]
pub fn env_path(canonical: &str) -> Option<PathBuf> {
    read_env(canonical).map(PathBuf::from)
}

/// Whether the switch `name` is on: set to something other than `0` (an empty value is unset). Every switch follows
/// it, the table's ([`require_inputs`]) and a trial's own (an archive tier's).
#[must_use]
pub fn flag(name: &str) -> bool {
    on(process_env(name))
}

fn on(value: Option<OsString>) -> bool {
    value.is_some_and(|v| v != "0")
}

/// The emulator job quota `NGFXE_JOBS` sets, trimmed; `None` when it is unset. Each program has its own default (the
/// table's row) and decides whether a bad value is an error or ignored.
///
/// # Errors
/// A value that is not a positive number.
pub fn jobs() -> Result<Option<usize>, String> {
    jobs_of(read_env("NGFXE_JOBS"))
}

fn jobs_of(value: Option<OsString>) -> Result<Option<usize>, String> {
    let Some(v) = value else {
        return Ok(None);
    };
    v.to_str()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .map(Some)
        .ok_or_else(|| format!("NGFXE_JOBS=`{}` is not a positive number", v.to_string_lossy()))
}

/// The switch that makes every loud skip a failure (the firmware tier): [`require_inputs`].
pub const REQUIRE_INPUTS_VAR: &str = "NGFXE_REQUIRE_CORPUS";

/// Whether an absent input must fail instead of skipping: [`REQUIRE_INPUTS_VAR`] on ([`flag`]). Every reader of the
/// switch goes through here.
#[must_use]
pub fn require_inputs() -> bool {
    flag(REQUIRE_INPUTS_VAR)
}

/// A data root: a directory a program reads from (or, the cache, writes to), each a row of [`ENV`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    /// The decrypted-image corpus (`NGFXE_CORPUS`).
    Corpus,
    /// The data package installers (`NGFXE_FIRMWARES`).
    Firmwares,
    /// The cache: dies, the bench's held states, validate logs, the tools' spill and facts (`NGFXE_CACHE`).
    Cache,
    /// The SingleStepTests dataset (`NGFXE_SINGLESTEP`).
    SingleStep,
    /// The BB5 data package installers (`NGFXE_BB5_FIRMWARES`).
    Bb5Firmwares,
    /// The DCT-3 firmware packages (`NGFXE_DCT3_FIRMWARES`): an Internet Archive collection of
    /// installers, zips of flash files and the collection's own metadata.
    Dct3Firmwares,
}

impl Root {
    /// Every root.
    pub const ALL: [Root; 6] = [
        Root::Corpus,
        Root::Firmwares,
        Root::Cache,
        Root::SingleStep,
        Root::Bb5Firmwares,
        Root::Dct3Firmwares,
    ];

    /// Its variable.
    #[must_use]
    pub const fn canonical(self) -> &'static str {
        match self {
            Root::Corpus => "NGFXE_CORPUS",
            Root::Firmwares => "NGFXE_FIRMWARES",
            Root::Cache => "NGFXE_CACHE",
            Root::SingleStep => "NGFXE_SINGLESTEP",
            Root::Bb5Firmwares => "NGFXE_BB5_FIRMWARES",
            Root::Dct3Firmwares => "NGFXE_DCT3_FIRMWARES",
        }
    }

    /// The default, `/`-separated and relative to the repository's parent folder (`None` for the cache, whose
    /// default is the user's cache directory, [`user_cache`]): the corpora are the repository's siblings, the
    /// firmware packages sit in `_firmware/` beside them.
    #[must_use]
    pub const fn default_relative(self) -> Option<&'static str> {
        match self {
            Root::Corpus => Some("ngfxe-corpus"),
            Root::Firmwares => Some("_firmware/Nokia_DCT4_firmwares"),
            Root::Cache => None,
            Root::SingleStep => Some("ngfxe-singlestep"),
            Root::Bb5Firmwares => Some("_firmware/Nokia_BB5_firmwares_subset"),
            Root::Dct3Firmwares => Some("_firmware/Nokia_DCT3_firmwares"),
        }
    }
}

impl fmt::Display for Root {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.canonical())
    }
}

/// Why a data root could not be resolved: an error, never a fallback to the default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootError {
    /// A variable is set but names no directory.
    SetButMissing {
        /// The variable.
        var: String,
        /// Its value.
        path: PathBuf,
    },
}

impl fmt::Display for RootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RootError::SetButMissing { var, path } => {
                write!(f, "`{var}` is set to {} but that is not a directory", path.display())
            }
        }
    }
}

impl std::error::Error for RootError {}

/// How a data root was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// From this variable.
    Var(String),
    /// The default beside the repository.
    Default,
}

/// The directory `root`'s variable names, through `get` (a variable's value; empty is unset), or `None` when it is
/// not set. Its default is not looked at ([`resolve_with`]).
///
/// # Errors
/// [`RootError`] when the variable names no directory.
pub fn resolve_var(root: Root, get: &dyn Fn(&str) -> Option<OsString>) -> Result<Option<PathBuf>, RootError> {
    let var = root.canonical();
    let Some(path) = get(var).filter(|v| !v.is_empty()).map(PathBuf::from) else {
        return Ok(None);
    };
    if path.is_dir() {
        Ok(Some(path))
    } else {
        Err(RootError::SetButMissing {
            var: var.to_owned(),
            path,
        })
    }
}

/// `root`'s default in the folder `parent` (the repository's parent: [`Root::default_relative`]), when it is a
/// directory.
#[must_use]
pub fn default_in(root: Root, parent: &Path) -> Option<PathBuf> {
    root.default_relative()
        .map(|s| crate::files::under(parent, s))
        .filter(|p| p.is_dir())
}

/// Resolves `root` through `get` ([`resolve_var`]), else its default relative to `repo`'s parent folder
/// ([`default_in`]): `Ok(None)` when it is unset and its default is absent (the cache's default is [`user_cache`]'s,
/// not this function's).
///
/// # Errors
/// As [`resolve_var`].
pub fn resolve_with(
    root: Root,
    get: &dyn Fn(&str) -> Option<OsString>,
    repo: &Path,
) -> Result<Option<(PathBuf, Found)>, RootError> {
    if let Some(p) = resolve_var(root, get)? {
        return Ok(Some((p, Found::Var(root.canonical().to_owned()))));
    }
    Ok(repo
        .parent()
        .and_then(|parent| default_in(root, parent))
        .map(|p| (p, Found::Default)))
}

/// [`resolve_with`] from this process's environment and [`repository`].
///
/// # Errors
/// As [`resolve_with`].
pub fn resolve(root: Root) -> Result<Option<(PathBuf, Found)>, RootError> {
    // a program built for others has no repository, so no default beside one: an empty path has no parent
    resolve_with(root, &process_env, repository().as_deref().unwrap_or(Path::new("")))
}

/// A data root a program was given or not: the flag's directory, which must be one, else [`resolve`]'s (the variable,
/// else the default beside the repository); `Ok(None)` when it is simply absent.
///
/// # Errors
/// A flag naming no directory, or a [`RootError`].
pub fn flag_or_resolve(flag: Option<&Path>, root: Root) -> Result<Option<PathBuf>, String> {
    if let Some(p) = flag {
        return if p.is_dir() {
            Ok(Some(p.to_path_buf()))
        } else {
            Err(format!("{} is not a directory", p.display()))
        };
    }
    resolve(root).map(|f| f.map(|(p, _)| p)).map_err(|e| e.to_string())
}

/// The build-time variable a build for others sets (`cargo xtask web`, `desktop --release|--bundle`): its program bakes
/// no repository path ([`repository`] is `None`).
pub const FOR_OTHERS_VAR: &str = "NGFXE_FOR_OTHERS";

/// The folder this crate was built in, unless the build was for others: a constant, so a build for others does not
/// hold the path at all.
const BUILT_IN: Option<&str> = match option_env!("NGFXE_FOR_OTHERS") {
    Some(_) => None,
    None => Some(env!("CARGO_MANIFEST_DIR")),
};

/// The repository the program was built in (the nearest folder above this crate's that holds the workspace's
/// `rust-toolchain.toml`): the data roots' defaults are beside it. `None` in a program built for others
/// ([`FOR_OTHERS_VAR`] set at its build): a program a person installs keeps no path of the machine that built it, and
/// looks beside no tree.
#[must_use]
pub fn repository() -> Option<PathBuf> {
    BUILT_IN.map(|dir| {
        let m = Path::new(dir);
        m.ancestors()
            .find(|a| a.join("rust-toolchain.toml").is_file())
            .map_or_else(|| m.to_path_buf(), Path::to_path_buf)
    })
}

/// The roots a program was given on its command line (`--firmwares`, `--corpus`, `--cache`, `--dies`), each in place
/// of its variable and default when given. `ngfxe factory`, the scenario tiers' runner and the dies it is handed
/// share it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    /// The data package installers' root.
    pub firmwares: Option<PathBuf>,
    /// The corpus root.
    pub corpus: Option<PathBuf>,
    /// The cache root; the dies are its `dies/`.
    pub cache: Option<PathBuf>,
    /// The dies' tree itself, `<build>/r<N>/final.nor` below it.
    pub dies: Option<PathBuf>,
}

/// The user's cache directory for ngfxe: `%LOCALAPPDATA%\ngfxe` on Windows, `~/Library/Caches/ngfxe` on macOS,
/// `$XDG_CACHE_HOME/ngfxe` (else `~/.cache/ngfxe`) elsewhere: the cache where `NGFXE_CACHE` is unset.
///
/// # Errors
/// The variable it is found by (`LOCALAPPDATA` or `HOME`) when it is unset.
pub fn user_cache() -> Result<PathBuf, &'static str> {
    let base = if cfg!(windows) {
        process_env("LOCALAPPDATA").map(PathBuf::from).ok_or("LOCALAPPDATA")?
    } else if cfg!(target_os = "macos") {
        process_env("HOME")
            .map(PathBuf::from)
            .ok_or("HOME")?
            .join("Library")
            .join("Caches")
    } else {
        match process_env("XDG_CACHE_HOME") {
            Some(p) => PathBuf::from(p),
            None => process_env("HOME").map(PathBuf::from).ok_or("HOME")?.join(".cache"),
        }
    };
    Ok(base.join("ngfxe"))
}

/// The cache: `NGFXE_CACHE` as it is set, else the user's cache directory ([`user_cache`]). The variable's folder is
/// not looked at: a program that writes the cache may be pointed at one still to be made (a program that only reads
/// it: [`existing_cache`]).
///
/// # Errors
/// As [`user_cache`], when `NGFXE_CACHE` is unset.
pub fn cache() -> Result<PathBuf, &'static str> {
    env_path(Root::Cache.canonical()).map_or_else(user_cache, Ok)
}

/// The cache of a program that reads it: [`cache`], but a set `NGFXE_CACHE` must name a directory, the data roots' rule
/// ([`resolve_var`]: never a fallback to the user's cache directory).
///
/// # Errors
/// [`CacheError`].
pub fn existing_cache() -> Result<PathBuf, CacheError> {
    match resolve_var(Root::Cache, &process_env) {
        Ok(Some(p)) => Ok(p),
        Ok(None) => user_cache().map_err(CacheError::Unset),
        Err(e) => Err(CacheError::Root(e)),
    }
}

/// Why there is no cache to read ([`existing_cache`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheError {
    /// `NGFXE_CACHE` names no directory.
    Root(RootError),
    /// `NGFXE_CACHE` is unset, and so is the variable the user's cache directory is found by (`LOCALAPPDATA` or
    /// `HOME`: [`user_cache`]).
    Unset(&'static str),
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CacheError::Root(e) => e.fmt(f),
            CacheError::Unset(var) => write!(f, "{var} is not set; set NGFXE_CACHE"),
        }
    }
}

impl std::error::Error for CacheError {}

/// A revision folder's number: `r` or `R`, then ASCII digits only (`r3`, `R10`). The factory's rule
/// (`ngfxe_emu_proto::factory::rev_number`), held equal by a copies test.
#[must_use]
pub fn rev_number(name: &str) -> Option<u32> {
    let n = name.strip_prefix(['r', 'R'])?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// A build's newest die under its folder in the cache's `dies/`: the highest `r<N>` ([`rev_number`]) that holds
/// `final.nor`, with that number.
#[must_use]
pub fn newest_die(build_dir: &Path) -> Option<(u32, PathBuf)> {
    std::fs::read_dir(build_dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let n = rev_number(e.file_name().to_str()?)?;
            let die = e.path().join("final.nor");
            die.is_file().then_some((n, die))
        })
        .max_by_key(|(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        move |n: &str| pairs.iter().find(|(k, _)| k == n).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn every_variable_has_one_name_and_every_root_a_row() {
        for (i, e) in ENV.iter().enumerate() {
            assert!(e.canonical.starts_with("NGFXE_"), "{}", e.canonical);
            assert!(
                ENV[..i].iter().all(|o| o.canonical != e.canonical),
                "{} twice",
                e.canonical
            );
        }
        for r in Root::ALL {
            let row = var(r.canonical()).unwrap_or_else(|| panic!("{r} is a row of the table"));
            // a root's default beside the repository is the table's, spelled from the repository's folder
            if let Some(rel) = r.default_relative() {
                assert_eq!(row.default, format!("../{rel}"), "{r}");
            }
        }
    }

    #[test]
    fn a_flag_wins_and_must_name_a_directory() {
        let dir = std::env::temp_dir().join(format!("ngfxe-host-flag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(flag_or_resolve(Some(&dir), Root::Corpus), Ok(Some(dir.clone())));
        assert_eq!(
            flag_or_resolve(Some(&file), Root::Corpus),
            Err(format!("{} is not a directory", file.display()))
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cache_not_to_be_had_is_said_in_one_wording() {
        assert_eq!(
            CacheError::Unset("HOME").to_string(),
            "HOME is not set; set NGFXE_CACHE"
        );
        let missing = RootError::SetButMissing {
            var: "NGFXE_CACHE".into(),
            path: PathBuf::from("Z:/gone"),
        };
        assert_eq!(CacheError::Root(missing.clone()).to_string(), missing.to_string());
    }

    #[test]
    fn the_job_quota_is_a_positive_number_or_unset() {
        let of = |s: &str| jobs_of(Some(OsString::from(s)));
        assert_eq!(jobs_of(None), Ok(None));
        assert_eq!(of("4"), Ok(Some(4)));
        assert_eq!(of(" 12 "), Ok(Some(12)), "trimmed");
        for bad in ["0", "-1", "four", "1.5", "  "] {
            assert_eq!(
                of(bad),
                Err(format!("NGFXE_JOBS=`{bad}` is not a positive number")),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_switch_is_on_when_set_to_anything_but_zero() {
        assert!(!on(None));
        assert!(!on(Some(OsString::from("0"))));
        assert!(on(Some(OsString::from("1"))));
        assert!(on(Some(OsString::from("yes"))));
        assert!(on(Some(OsString::from("00"))), "only `0` itself is off");
        assert!(var(REQUIRE_INPUTS_VAR).is_some(), "the switch is a row of the table");
    }

    #[test]
    fn a_data_root_is_its_variable_else_its_sibling_and_never_a_missing_one() {
        let base = std::env::temp_dir().join(format!("ngfxe-host-roots-{}", std::process::id()));
        let repo = base.join("repo");
        let corpus = base.join("ngfxe-corpus");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&corpus).unwrap();
        let (c, r) = (corpus.display().to_string(), repo.display().to_string());
        let none = env(&[]);
        assert_eq!(
            resolve_with(Root::Corpus, &none, &repo).unwrap(),
            Some((corpus.clone(), Found::Default))
        );
        assert_eq!(
            resolve_with(Root::Corpus, &env(&[("NGFXE_CORPUS", &c)]), &repo).unwrap(),
            Some((corpus.clone(), Found::Var("NGFXE_CORPUS".into())))
        );
        assert_eq!(
            resolve_with(
                Root::Corpus,
                &env(&[("NGFXE_CORPUS_DIR", &r), ("NFW_CORPUS_DIR", &r)]),
                &repo
            )
            .unwrap(),
            Some((corpus.clone(), Found::Default)),
            "a root is read by its one name"
        );
        let e = resolve_with(Root::Corpus, &env(&[("NGFXE_CORPUS", "Z:/no/such/dir/ngfxe")]), &repo).unwrap_err();
        assert!(matches!(e, RootError::SetButMissing { .. }));
        assert_eq!(
            e.to_string(),
            "`NGFXE_CORPUS` is set to Z:/no/such/dir/ngfxe but that is not a directory"
        );
        assert_eq!(resolve_with(Root::SingleStep, &none, &repo).unwrap(), None);
        assert_eq!(
            resolve_with(Root::Cache, &none, &repo).unwrap(),
            None,
            "the cache has no sibling"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_bb5_and_dct3_roots_default_under_firmware_and_a_missing_one_is_an_error() {
        for (root, var, rel) in [
            (
                Root::Bb5Firmwares,
                "NGFXE_BB5_FIRMWARES",
                ["_firmware", "Nokia_BB5_firmwares_subset"],
            ),
            (
                Root::Dct3Firmwares,
                "NGFXE_DCT3_FIRMWARES",
                ["_firmware", "Nokia_DCT3_firmwares"],
            ),
        ] {
            // each its own directory: the other tests remove theirs when they end
            let base = std::env::temp_dir().join(format!("ngfxe-host-{var}-{}", std::process::id()));
            let repo = base.join("repo");
            let dir = rel.iter().fold(base.clone(), |p, c| p.join(c));
            std::fs::create_dir_all(&repo).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            let none = env(&[]);
            assert_eq!(
                resolve_with(root, &none, &repo).unwrap(),
                Some((dir.clone(), Found::Default)),
                "{root}"
            );
            let d = dir.display().to_string();
            assert_eq!(
                resolve_with(root, &env(&[(var, &d)]), &repo).unwrap(),
                Some((dir.clone(), Found::Var(var.into()))),
                "{root}"
            );
            // set but missing is an error, never a fallback to the default
            assert!(
                matches!(
                    resolve_with(root, &env(&[(var, "Z:/no/such/dir/ngfxe-firmware")]), &repo),
                    Err(RootError::SetButMissing { .. })
                ),
                "{root}"
            );
            std::fs::remove_dir_all(&dir).unwrap();
            assert_eq!(resolve_with(root, &none, &repo).unwrap(), None, "{root}");
            std::fs::remove_dir_all(&base).unwrap();
        }
    }

    #[test]
    fn a_revision_folder_is_r_and_digits() {
        for (name, n) in [
            ("r0", Some(0)),
            ("r3", Some(3)),
            ("R3", Some(3)),
            ("r10", Some(10)),
            ("r03", Some(3)),
        ] {
            assert_eq!(rev_number(name), n, "{name}");
        }
        assert_eq!(rev_number("r4294967295"), Some(u32::MAX));
        for name in ["r", "rx", "r+3", "r-1", "r 3", "3", "x3", "r4294967296", ".partial"] {
            assert_eq!(rev_number(name), None, "{name}");
        }
    }

    #[test]
    fn the_newest_revision_with_a_die_is_the_one() {
        let build = std::env::temp_dir().join(format!("ngfxe-host-dies-{}", std::process::id()));
        let lay = |rev: &str, file: &str| {
            let d = build.join(rev);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::File::create(d.join(file)).unwrap();
        };
        assert_eq!(newest_die(&build), None, "no folder");
        lay("r3", "final.nor");
        lay("r9", "final.nor");
        lay("R10", "final.nor");
        lay("r11", "stamp.json"); // begun, no die yet
        lay("r+12", "final.nor");
        lay("12", "final.nor");
        assert_eq!(newest_die(&build), Some((10, build.join("R10").join("final.nor"))));
        std::fs::remove_dir_all(&build).unwrap();
    }

    #[test]
    fn the_repository_holds_the_workspace_manifest() {
        let repo = repository().expect("a test is built in the tree, never for others");
        assert!(repo.join("Cargo.toml").is_file());
        assert!(repo.join("src").is_dir());
    }
}
