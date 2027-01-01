// SPDX-License-Identifier: MPL-2.0

//! What the factory needs of its host, which this crate never touches itself: the two data roots (`NGFXE_FIRMWARES`,
//! `NGFXE_CORPUS`), the die cache (`NGFXE_CACHE`'s `dies/` subtree), a clock for the stamp's timings, and somewhere to
//! send progress lines and the stages a build reaches ([`Progress`]). `ngfxe factory` implements it over the file
//! system (refusing a cache inside a git work tree), the web's worker over OPFS, and tests in memory.

/// A stage a build reached, for a progress bar ([`Host::progress`]): its words for a person, and how many of
/// [`Progress::STAGES`] are done. Each comes right after its summary line ([`Host::say`]). A procedure reports only
/// the stages it runs, in an order that never goes back (the areas' lay reports nothing for its layout, which comes
/// before its stage A).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Progress {
    /// The inputs read: the firmware decrypted, the content and the language pack taken out (`inputs: …`).
    Inputs,
    /// Stage A begun: the first boot installs the content (`stage A: the extraction …`).
    Extracting,
    /// Stage A answered: the content checked, the language pack laid next (`stage A: 0x45 …`).
    Checked,
    /// A lay's one laying: the language pack and the content laid (`lay: …`).
    Laid,
    /// Stage C: the factory set, then the phone off; reported as it begins and as it is answered (`stage C: the
    /// factory set …`).
    FactorySet,
    /// The die checked against its reference digest (`die: …`).
    DieChecked,
}

impl Progress {
    /// The stages a build's progress counts.
    pub const STAGES: u32 = 4;

    /// Its words, for a person.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Progress::Inputs => "reading your package: the firmware decrypted, the content and the language pack",
            Progress::Extracting => "the first boot: the content installed",
            Progress::Checked => "the content checked, the language pack laid",
            Progress::Laid => "the language pack and the content laid",
            Progress::FactorySet => "the factory settings, then the phone off",
            Progress::DieChecked => "the image checked",
        }
    }

    /// How many of [`Progress::STAGES`] are done; a lay's single laying counts as stage A and FINAL.
    #[must_use]
    pub const fn done(self) -> u32 {
        match self {
            Progress::Inputs => 0,
            Progress::Extracting => 1,
            Progress::Checked | Progress::Laid => 2,
            Progress::FactorySet => 3,
            Progress::DieChecked => Progress::STAGES,
        }
    }
}

/// Why a root's file was not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// The root or the file is not there: the build is skipped, not failed (exit 77).
    Absent(String),
    /// It is there and does not read.
    Unreadable(String),
}

/// The factory's host. Paths into the cache are relative to the `dies/` subtree, `/`-separated
/// (`<build>/r<N>/final.nor`).
pub trait Host: Sync {
    /// A file under the firmwares root (`NGFXE_FIRMWARES`), by its root-relative path.
    ///
    /// # Errors
    /// [`FileError`].
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError>;
    /// A file under the corpus root (`NGFXE_CORPUS`), by its root-relative path.
    ///
    /// # Errors
    /// [`FileError`].
    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError>;
    /// The package a recipe names (`rel`: its installer's path or name): by default the file [`Host::firmware`] reads;
    /// a host given a person's set of files returns the set.
    ///
    /// # Errors
    /// [`FileError`].
    fn package(&self, rel: &str) -> Result<crate::inputs::Package, FileError> {
        self.firmware(rel).map(crate::inputs::Package::One)
    }
    /// A file of the die cache, when it is there.
    fn read(&self, rel: &str) -> Option<Vec<u8>>;
    /// Writes a file of the die cache whole (its directories made; replaced atomically where the host can).
    ///
    /// # Errors
    /// The host's reason.
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String>;
    /// Removes a file of the die cache, if it is there.
    fn remove(&self, rel: &str);
    /// Milliseconds on a monotonic clock (0 without one), for the stamp's `millis`.
    fn now_ms(&self) -> u64 {
        0
    }
    /// The time now, UTC, as `YYYY-MM-DDTHH:MM:SSZ` (empty without a clock): the stamp's `built`.
    fn timestamp(&self) -> String {
        String::new()
    }
    /// A progress line (`[<build>] stage A …`).
    fn say(&self, _line: &str) {}
    /// A stage the build reached ([`Progress`]), for a progress bar. Nothing, by default.
    fn progress(&self, _progress: Progress) {}
    /// Whether the build was cancelled (a person's build). Asked between stages: the stage under way runs to its end
    /// first. Never, by default.
    fn cancelled(&self) -> bool {
        false
    }
    /// The build's teller, where its long stages are told by the phone's own steps (the first boot of the `tiku`,
    /// `wd2` and `upp-omap1` families, `crate::watch`): asked once, as such a build begins; its `false` stops the stage
    /// under way. None, by default.
    #[cfg(feature = "watch")]
    fn teller(&self) -> Option<crate::watch::Teller> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Progress::{self, Checked, DieChecked, Extracting, FactorySet, Inputs, Laid};

    /// Each stage's count and words; each procedure's order climbs from none done to all, never back.
    #[test]
    fn the_stages_count_up_in_each_procedure_s_order() {
        assert_eq!(
            [Inputs, Extracting, Checked, Laid, FactorySet, DieChecked].map(|p| (p.done(), p.words())),
            [
                (
                    0,
                    "reading your package: the firmware decrypted, the content and the language pack"
                ),
                (1, "the first boot: the content installed"),
                (2, "the content checked, the language pack laid"),
                (2, "the language pack and the content laid"),
                (3, "the factory settings, then the phone off"),
                (4, "the image checked"),
            ]
        );
        for order in [
            // the S40 lay, the areas' lay and the TIKU first boot
            &[Inputs, Extracting, Checked, FactorySet, FactorySet, DieChecked][..],
            // the image lay
            &[Inputs, Laid, FactorySet, FactorySet, DieChecked],
        ] {
            let done: Vec<u32> = order.iter().map(|p| p.done()).collect();
            assert!(done.windows(2).all(|w| w[0] <= w[1]), "{order:?}: {done:?}");
            assert_eq!(
                (done.first(), done.last()),
                (Some(&0), Some(&Progress::STAGES)),
                "{order:?}"
            );
        }
    }
}
