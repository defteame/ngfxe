// SPDX-License-Identifier: MPL-2.0

//! Identified accessories plugged in while the phone runs: a car kit, a loopset and the like, put on the Pop-Port's
//! accessory line or pulled from it by [`Command::Plug`](ngfxe_emu_proto::api::Command::Plug) and the scenario's
//! `plug` and `unplug`. The accessory is named by its id on the board's connector and reaches the node as its identity
//! ([`Input::Accessory`]), only where the build's own table of identities holds it (as `--fit` judges one fitted when
//! the phone is made). The node takes it only where the phone was made with its Pop-Port fitted (`--fit pop-port=…`,
//! `empty` included); elsewhere the plug is unsupported, and a line says so.

use ngfxe_desc::Build;
use ngfxe_desc::connector::Connector;
use ngfxe_emu_core::surface::{Input, PlugHow};

/// The identity word (`class << 10 | type << 5 | version`) of the identified accessory `accessory` at `connector`,
/// where `build`'s own table holds it.
///
/// # Errors
///
/// Why not, as a dropped command's line ends ([`crate::Session::accessory_identified`] lists the reasons).
pub(crate) fn identified(
    connectors: &[Connector],
    build: Option<&Build>,
    connector: &str,
    accessory: &str,
) -> Result<u16, &'static str> {
    let c = ngfxe_desc::connector::find(connectors, connector).ok_or("a connector the board does not have")?;
    let a = c.option(accessory).ok_or("an accessory the connector does not take")?;
    let id = a
        .kind
        .identity()
        .ok_or("an accessory with a model of its own (fitted when the phone is made, --fit)")?;
    let b = build.ok_or("an identified accessory on an image that is not a known build")?;
    let table = b
        .accessory_ids
        .ok_or("an identified accessory on a build whose accessory table is not decoded")?;
    if !table.holds(id) {
        return Err("an identified accessory the build's own table does not hold");
    }
    Ok(id.word())
}

/// Whether `connector` among `connectors` takes identified accessories.
pub(crate) fn takes_identified(connectors: &[Connector], connector: &str) -> bool {
    ngfxe_desc::connector::find(connectors, connector)
        .is_some_and(|c| c.options.iter().any(|a| a.kind.identity().is_some()))
}

/// The node input that puts the accessory of identity `word` on the line (`In`), pulls it (`Out`; word 0: whatever is
/// on the line), or the other way (`Toggle`).
pub(crate) const fn input(word: u16, how: PlugHow) -> Input {
    Input::Accessory { word, how }
}
