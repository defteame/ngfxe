// SPDX-License-Identifier: MPL-2.0

//! The user's library as the factory reads it, for trials that derive the tested builds' recipes as `ngfxe factory`
//! does.
//!
//! The library is the CLI's (`ngfxe_cli::library::this_computer`, read once per process), with its index (written by
//! `ngfxe library index`). Without the index a registered build's files go by their pins' names, which the roots do
//! not hold, so a trial that needs them skips loudly ([`on_library`]).

use ngfxe_cli::library::{ComputerLibrary, this_computer};
use ngfxe_emu_factory::BuildRecipe;
use ngfxe_host::library::Index;

/// Why there is no index, as a loud skip prints it: `NGFXE_LIBRARY: …`.
fn why(lib: &ComputerLibrary) -> String {
    format!(
        "{}: {}",
        ngfxe_host::library::VAR,
        lib.absent.as_deref().unwrap_or_default()
    )
}

/// The library's index.
///
/// # Errors
/// Why there is no index, as a loud skip prints it (`NGFXE_LIBRARY: …`).
pub fn held() -> Result<&'static Index, String> {
    let lib = this_computer();
    lib.index().ok_or_else(|| why(lib))
}

/// Every registered build's recipe, its files in the user's library, in the catalogue's order.
pub fn recipes() -> Vec<BuildRecipe> {
    ngfxe_emu_factory::recipes(this_computer())
}

/// The recipes the browser's build journeys take, one per web factory module: the first in the catalogue's order whose
/// factory boots the DSP with the stand-in, and the first that boots the DSP's own code (a program the stand-in does
/// not admit, such as the 7250i's), for which the worker loads the LLE module (`ngfxe_emu_factory::runs_here`).
pub fn recipes_for_the_web() -> Vec<BuildRecipe> {
    let all = recipes();
    let lle = |r: &&BuildRecipe| {
        matches!(
            r.dsp,
            ngfxe_emu_proto::options::DspChoice::Lle | ngfxe_emu_proto::options::DspChoice::Shadow
        )
    };
    let stand_in = all.iter().find(|r| !lle(r));
    let own_code = all.iter().find(lle);
    stand_in.into_iter().chain(own_code).cloned().collect()
}

/// The recipe a die id names (`<build>`, or `<build>-bare` for its die laid without a product file), its files in the
/// user's library.
pub fn recipe(die: &str) -> Option<BuildRecipe> {
    ngfxe_emu_factory::recipe(die, this_computer())
}

/// A trial over the registered builds' files: `t` when the library has an index, else a loud skip, or a failure when
/// the index is broken (`NGFXE_LIBRARY` naming no file, or a file that is not an index), as for a broken data root.
#[must_use]
pub fn on_library(name: &str, t: ngfxe_testkit::trial::Trial) -> ngfxe_testkit::trial::Trial {
    let lib = this_computer();
    if lib.index().is_some() {
        return t;
    }
    let why = why(lib);
    if lib.broken {
        ngfxe_testkit::trial::Trial::test(name, move || Err(why.into()))
    } else {
        ngfxe_testkit::trial::absent(name, &why)
    }
}
