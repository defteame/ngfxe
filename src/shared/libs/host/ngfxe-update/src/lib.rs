// SPDX-License-Identifier: MPL-2.0

//! The desktop programs' own updates: a signed GitHub release downloaded, checked and swapped in at a restart. The
//! person's data is never touched.
//!
//! The programs are the emulator's desktop app and the firmware studio, each a portable copy unzipped from a release.
//! The Android app, which Android installs, is told of its newer file alone ([`Updater::by_browser`]).
//!
//! | Module | What |
//! |---|---|
//! | [`version`] | SemVer: a release's version, its tag, the precedence |
//! | [`release`] | a release as GitHub's API answers one; held to its signed update manifest; its judgement for a program (newer, the same files, refused, unchecked) |
//! | [`manifest`] | a release's update manifest (`ngfxe-update.json`, `ngfxe.update/1`): its version and each file's size and SHA-256, signed by ngfxe's key |
//! | [`net`] | the requests (GitHub's API, the release's files), anonymous; where they may go |
//! | [`stage`] | the release's zip unpacked into the staging beside the program, checked |
//! | [`swap`] | the staged files swapped in (the running program renamed aside), undone on a failure; the old files deleted at the next start; the program started again |
//! | [`settings`] | what is kept between starts: the check on or off, the notice put off, the log |
//! | [`shell`] | what a desktop program's shell does with its update: at its start, while it runs (the page's watch and asks), at its end |
//! | [`updater`] | the check at the start and daily, the notice's state, the download, the restart; [`updater::swap_staged`] |
//! | [`links`] | a link out of a program's window (the release's notes among them): the person's browser opens it, the window stays on the program's page |
//! | `typescript` | (feature `ts`, for the generator only) the update as a page sees it: `@ngfxe/host-web`'s `src/generated/update.ts` (`cargo xtask gen ts`) |
//!
//! A program takes an update only from a release whose update manifest (`ngfxe-update.json`) is signed by one of
//! ngfxe's keys built into the program (`ngfxe-signing`), and its file only when its bytes are the manifest's
//! ([`manifest`]). An unsigned or a changed release offers no update and is noted in the log only.
//!
//! A program sends anonymous requests to GitHub only, each with a User-Agent of the program's name and version
//! (`ngfxe/<version>`) and nothing else: no token, no cookie, nothing of the person or the computer. The requests are
//! listed in [`net`]. The person can turn the check off in the program's settings.
//!
//! A program's version is the release's it was built for ([`release_version`]), which `cargo xtask desktop --version V`
//! stamps into the programs it packages (`NGFXE_RELEASE`), and `cargo xtask android build --version V` into the app. A
//! build without it (a developer's) never asks and is never replaced.

pub mod links;
pub mod manifest;
pub mod net;
pub mod release;
pub mod settings;
pub mod shell;
pub mod stage;
pub mod swap;
#[cfg(feature = "ts")]
pub mod typescript;
pub mod updater;
pub mod version;

pub use ngfxe_http::Trust;
pub use updater::{
    Answer, Ask, ByBrowser, Done, Install, Manual, Notify, Open, Phase, Program, Start, Status, Timing, Updater,
    swap_staged,
};
pub use version::Version;

/// The release's version this program was built for, if any.
#[must_use]
pub fn release_version() -> Option<Version> {
    option_env!("NGFXE_RELEASE").and_then(Version::parse)
}

/// A zip written for the tests by the release's writer, with `cargo xtask desktop`'s options.
#[cfg(test)]
pub(crate) mod test_zip {
    use std::io::Write as _;
    use std::path::Path;

    /// `members` (name, bytes) into a zip at `path`.
    pub(crate) fn write(path: &Path, members: &[(&str, &[u8])]) {
        let options = ngfxe_zip::Options {
            method: ngfxe_zip::Method::DeflateIfSmaller,
            utf8: true,
        };
        let zip = ngfxe_zip::write(members, options, ngfxe_zip::DosTime::EARLIEST).unwrap();
        std::fs::File::create(path).unwrap().write_all(&zip).unwrap();
    }
}
