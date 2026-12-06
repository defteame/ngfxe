// SPDX-License-Identifier: MPL-2.0

//! The dies the scenario tiers run on ([`DieSource`]). The program supplies its die factory, its cache and each
//! build's machine-behaviour number, so this crate links no factory, session or machine, and a tool that only plans or
//! judges runs (the A/B) needs none.

use std::path::PathBuf;

use ngfxe_desc::PmSource;
use ngfxe_host::roots::Given;

/// A die a run needs: ready, absent for want of an input (a skip), or failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DieState {
    /// In the cache, or made now.
    Ready {
        /// The die.
        path: PathBuf,
        /// Its SHA-256.
        sha256: String,
    },
    /// An input is absent.
    Absent(String),
    /// The build failed, or the build is not a recipe.
    Failed(String),
}

/// What gives the runner its dies.
pub trait DieSource {
    /// The dies of `builds`, each laid from `source` (the reference die, or the factory's `<build>-bare` without a
    /// product file): from the cache when its key matches, else made, `jobs` at a time, with the stages' lines to
    /// `say`. Returns the dies' root and each build's state, under the build's own name whichever die it is.
    ///
    /// # Errors
    /// The roots do not resolve.
    fn ensure(
        &self,
        builds: &[String],
        source: PmSource,
        roots: &Given,
        jobs: usize,
        say: &mut dyn FnMut(&str),
    ) -> Result<(PathBuf, Vec<(String, DieState)>), String>;

    /// The machine-behaviour number of the build `build` names (a die id: `<build>` or `<build>-bare`), as the
    /// program's machine has it; a proposal records it as the golden's `_behaviour`. `None` for a build the catalogue
    /// does not hold, or one whose node crate the program does not link.
    fn behaviour(&self, build: &str) -> Option<u32>;
}
