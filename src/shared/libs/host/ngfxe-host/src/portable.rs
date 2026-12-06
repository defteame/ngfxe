// SPDX-License-Identifier: MPL-2.0

//! Where a desktop program keeps what it writes (its data home), for both desktop programs: the emulator's
//! `ngfxe-desktop` and the firmware studio, `ngfxe-fw-studio`. Each routes every folder it writes (its phones, images,
//! settings, imported skins, die cache and its web view's profile) through [`home`]:
//!
//! 1. A folder named on the command line or by the environment (`--data DIR`): everything under it ([`Home::Given`]).
//! 2. A portable copy, a program with the marker [`MARKER`] (`portable.txt`) beside it, which only the portable zips
//!    carry: everything in the folder [`DATA`] (`data\`) beside the program ([`Home::Beside`]), nothing in the user's
//!    folders, so the copy moves with its data. The marker's setting ([`setting`]: its line `data = beside` or
//!    `data = user`) can keep the data in the user's folders instead ([`Home::User`]). A folder the program cannot
//!    write (a copy unzipped into `Program Files`) is [`Home::Unwritable`]: the program says so and offers the user's
//!    folders.
//! 3. Otherwise (an installed program): the user's folders ([`Home::User`]), each program's own (the emulator's
//!    `%LOCALAPPDATA%\ngfxe` and `%APPDATA%\ngfxe`; the web view's profile where Tauri keeps it for the program's
//!    identifier).
//!
//! The packages write the marker's text, [`marker_text`] (`xtask desktop --bundle`); a program changes its setting with
//! [`keep`], which takes effect at its next start.
//!
//! The emulator keeps its dies in its home (`dies/`). The studio keeps only its settings there and reads the factory's
//! cache (`roots::existing_cache`); a portable studio reads `NGFXE_CACHE`, else its own data folder.

use std::io;
use std::path::{Path, PathBuf};

/// The marker beside a portable copy's program: its presence makes the copy portable, its last setting line says where
/// the copy keeps its data ([`setting`]).
pub const MARKER: &str = "portable.txt";

/// The folder beside a portable copy's program that holds everything it writes.
pub const DATA: &str = "data";

/// A probe file written and removed in a portable copy's data folder: whether the program may write there.
const PROBE: &str = ".write-probe";

/// Where a portable copy keeps its data: the marker's setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// In [`DATA`] beside the program (the default).
    Beside,
    /// In the user's folders, as an installed program does.
    User,
}

impl Keep {
    /// The setting's word in the marker (`data = beside`, `data = user`).
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Keep::Beside => "beside",
            Keep::User => "user",
        }
    }

    /// The setting a word names, if it names one.
    #[must_use]
    pub fn of_word(w: &str) -> Option<Keep> {
        match w.trim().to_ascii_lowercase().as_str() {
            "beside" => Some(Keep::Beside),
            "user" => Some(Keep::User),
            _ => None,
        }
    }
}

/// A program's data home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// Everything under a folder the command line or the environment named.
    Given(PathBuf),
    /// A portable copy: everything under its data folder beside the program (that folder, which exists).
    Beside(PathBuf),
    /// The user's folders: an installed program, or a portable copy whose setting says so.
    User,
    /// A portable copy whose data folder cannot be written: the folder, and why. The program says so and offers the
    /// user's folders.
    Unwritable {
        /// The data folder it would have used.
        dir: PathBuf,
        /// Why it cannot (the system's words).
        why: String,
    },
}

/// What [`home`] found: the data home, and the portable copy's marker where the program has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Where the program keeps what it writes.
    pub home: Home,
    /// The marker's path, when the program is a portable copy.
    pub marker: Option<PathBuf>,
    /// The marker's setting, when the program is a portable copy.
    pub keep: Option<Keep>,
}

impl Found {
    /// Whether the program is a portable copy (a marker beside it).
    #[must_use]
    pub fn portable(&self) -> bool {
        self.marker.is_some()
    }
}

/// The folder the running program is in, if the system says.
#[must_use]
pub fn program_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// The setting a marker's text holds: its last line `data = beside` or `data = user` (spaces around `=` optional, any
/// case); [`Keep::Beside`] when it has none.
#[must_use]
pub fn setting(text: &str) -> Keep {
    text.lines().rev().find_map(setting_line).unwrap_or(Keep::Beside)
}

/// A marker's line as a setting, if it is one.
fn setting_line(line: &str) -> Option<Keep> {
    let (k, v) = line.split_once('=')?;
    if !k.trim().eq_ignore_ascii_case(DATA) {
        return None;
    }
    Keep::of_word(v)
}

/// The data home of a program in the folder `program`; `given`, a folder the command line or the environment named,
/// comes first. A portable copy's data folder is made here and written once, to know it can be.
#[must_use]
pub fn home(given: Option<&Path>, program: &Path) -> Found {
    let marker = program.join(MARKER);
    let (marker, keep) = match std::fs::read_to_string(&marker) {
        Ok(text) => (Some(marker), Some(setting(&text))),
        // a marker that does not read (a folder of that name, no right to read it) still marks the copy portable
        Err(e) if e.kind() != io::ErrorKind::NotFound => (Some(marker), Some(Keep::Beside)),
        Err(_) => (None, None),
    };
    let home = match (given, keep) {
        (Some(dir), _) => Home::Given(std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())),
        (None, Some(Keep::Beside)) => beside(program),
        (None, Some(Keep::User) | None) => Home::User,
    };
    Found { home, marker, keep }
}

/// A portable copy's data home in `program`: its data folder, made and written once; [`Home::Unwritable`] when the
/// system refuses either.
#[must_use]
pub fn beside(program: &Path) -> Home {
    let dir = program.join(DATA);
    match writable(&dir) {
        Ok(()) => Home::Beside(dir),
        Err(e) => Home::Unwritable {
            dir,
            why: e.to_string(),
        },
    }
}

/// Whether `dir` can be written: made, then [`probe`]d.
fn writable(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    probe(dir)
}

/// Whether the folder `dir`, which is there, takes a file: a probe file written in it and removed.
///
/// # Errors
/// The system's, at the write or the removal.
pub fn probe(dir: &Path) -> io::Result<()> {
    let probe = dir.join(PROBE);
    std::fs::write(&probe, b"ngfxe")?;
    std::fs::remove_file(&probe)
}

/// The marker's text as the portable zips carry it, for `program` (`ngfxe`, `ngfxe-fw-studio`), its setting
/// [`Keep::Beside`]. Windows' line ends: a person reads it in Notepad.
#[must_use]
pub fn marker_text(program: &str) -> String {
    let lines = [
        format!("{program} -- this copy is portable"),
        String::new(),
        format!("This copy of {program} is portable: it keeps everything it writes in the folder {DATA}\\"),
        "beside the program, so the whole folder can be moved or copied".to_owned(),
        "with its data.".to_owned(),
        String::new(),
        "To use your user folders instead, change the last line below to \"data = user\"".to_owned(),
        "(\"data = beside\" undoes it). The change takes effect at the next start;".to_owned(),
        "data already kept is not moved. Without this file, the program runs as an".to_owned(),
        "installed copy.".to_owned(),
        String::new(),
        format!("{DATA} = {}", Keep::Beside.word()),
    ];
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// Sets the portable copy's setting in its marker `marker`: its last setting line rewritten, or one added; every other
/// line kept. Takes effect at the program's next start.
///
/// # Errors
/// The system's, when the marker does not read or cannot be written (a copy in a folder it cannot write).
pub fn keep(marker: &Path, keep: Keep) -> io::Result<()> {
    let text = std::fs::read_to_string(marker)?;
    std::fs::write(marker, with_setting(&text, keep))
}

/// `text` with its setting `keep`: the last setting line replaced, or one added at the end.
#[must_use]
pub fn with_setting(text: &str, keep: Keep) -> String {
    let crlf = text.contains("\r\n");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let line = format!("{DATA} = {}", keep.word());
    match lines.iter().rposition(|l| setting_line(l).is_some()) {
        Some(i) => {
            if let Some(l) = lines.get_mut(i) {
                *l = line;
            }
        }
        None => lines.push(line),
    }
    let mut out = lines.join(if crlf { "\r\n" } else { "\n" });
    out.push_str(if crlf { "\r\n" } else { "\n" });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ngfxe-host-portable-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_marker_says_where_and_its_last_line_wins() {
        assert_eq!(setting(""), Keep::Beside, "no setting: beside the program");
        assert_eq!(setting("data = user\n"), Keep::User);
        assert_eq!(setting("DATA=User"), Keep::User, "any case, no spaces");
        assert_eq!(
            setting("data = user\r\ndata = beside\r\n"),
            Keep::Beside,
            "the last line wins"
        );
        assert_eq!(
            setting("data = elsewhere\n"),
            Keep::Beside,
            "a word it does not know is no setting"
        );
        assert_eq!(
            setting("the data = user folders say\n"),
            Keep::Beside,
            "a sentence is no setting"
        );
        let shipped = marker_text("ngfxe");
        assert_eq!(
            setting(&shipped),
            Keep::Beside,
            "the shipped marker keeps the data beside"
        );
        assert!(shipped.ends_with("data = beside\r\n") && shipped.contains("data\\"));
        assert!(
            !shipped.replace("\r\n", "").contains('\n'),
            "Windows' line ends throughout"
        );
        // the setting changed, every other line kept
        let user = with_setting(&shipped, Keep::User);
        assert_eq!(setting(&user), Keep::User);
        assert_eq!(user.lines().count(), shipped.lines().count());
        assert_eq!(
            user.strip_suffix(
                "data = user
"
            ),
            shipped.strip_suffix(
                "data = beside
"
            ),
            "the last line alone changed"
        );
        assert_eq!(
            with_setting("words\n", Keep::User),
            "words\ndata = user\n",
            "a line added"
        );
    }

    #[test]
    fn a_portable_copy_keeps_its_data_beside_itself() {
        let d = tmp("beside");
        // no marker: an installed program, the user's folders
        let f = home(None, &d);
        assert_eq!(f.home, Home::User);
        assert!(!f.portable());
        // the marker: the data folder beside the program, made
        std::fs::write(d.join(MARKER), marker_text("ngfxe")).unwrap();
        let f = home(None, &d);
        assert_eq!(f.home, Home::Beside(d.join(DATA)));
        assert!(f.portable() && f.keep == Some(Keep::Beside));
        assert!(
            d.join(DATA).is_dir() && !d.join(DATA).join(PROBE).exists(),
            "made, the probe gone"
        );
        // its setting: the user's folders
        keep(&d.join(MARKER), Keep::User).unwrap();
        let f = home(None, &d);
        assert_eq!(f.home, Home::User);
        assert!(f.portable() && f.keep == Some(Keep::User));
        // a folder named wins over both
        let named = d.join("elsewhere");
        assert_eq!(home(Some(&named), &d).home, Home::Given(named));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_data_folder_that_cannot_be_made_is_said() {
        let d = tmp("unwritable");
        std::fs::write(d.join(MARKER), marker_text("ngfxe")).unwrap();
        // a file where the data folder would be: it cannot be made
        std::fs::write(d.join(DATA), b"in the way").unwrap();
        match home(None, &d).home {
            Home::Unwritable { dir, why } => {
                assert_eq!(dir, d.join(DATA));
                assert!(!why.is_empty());
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
