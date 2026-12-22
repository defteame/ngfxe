// SPDX-License-Identifier: MPL-2.0

//! The checks (the usage's section of that name), each also a step of `validate --tier fast`: every `check-*`
//! command's module, `guard`, the skins' checks and their fitting (`skins check`, `skins fit`, `skins schema`), the
//! built-in sounds' (`sounds check`, `credits`, `build`), `clippy-conf`, the derived files' records
//! (`derived_allow`), which the guard, the size check and the originals' check read, the device content's records
//! (`device_content`) and the test media's (`test_media`), which the guard and the assets' attribution read, and
//! `check-no-model-names` (`model_names`, whose vocabulary's catalog half the product catalog's generator writes).
//! `check-commits` (`commits`) reads no file of the tree but the new commits' messages: its step only warns.
//! The places that name the phones the apps offer are held to the catalogue by tests alone (`offered`).

pub(crate) mod chip_names;
pub(crate) mod citations;
pub(crate) mod clippy_conf;
pub(crate) mod commits;
pub(crate) mod compositions;
pub(crate) mod copies;
pub(crate) mod debt;
pub(crate) mod derived_allow;
pub(crate) mod device_content;
pub(crate) mod docs;
pub(crate) mod errors;
pub(crate) mod facts;
pub(crate) mod flags;
pub(crate) mod fuzz_or_lint;
pub(crate) mod globals;
pub(crate) mod guard;
pub(crate) mod headless;
pub(crate) mod homes;
pub(crate) mod host_paths;
pub(crate) mod layers;
pub(crate) mod listings;
pub(crate) mod model_names;
#[cfg(test)]
mod offered;
pub(crate) mod reexports;
pub(crate) mod residue;
pub(crate) mod send;
pub(crate) mod size;
pub(crate) mod skins;
pub(crate) mod sounds;
pub(crate) mod spdx;
pub(crate) mod test_media;
pub(crate) mod twins;
pub(crate) mod unsafe_code;
pub(crate) mod unused_deps;
pub(crate) mod view_orders;
