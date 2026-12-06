// SPDX-License-Identifier: MPL-2.0

//! Identified accessories plugged in while the phone runs: a car kit, a loopset and the like, put on the Pop-Port's
//! accessory line or pulled from it by [`Command::Plug`](ngfxe_emu_proto::api::Command::Plug) and the scenario's
//! `plug` and `unplug`. The accessory is named by its id on the board's connector and reaches the node as its identity
//! ([`Input::Accessory`]), only where the build's own table of identities holds it (as `--fit` judges one fitted when
//! the phone is made). The node takes it only where the phone was made with its Pop-Port fitted (`--fit pop-port=…`,
//! `empty` included); elsewhere the plug is unsupported, and a line says so.
//!
//! A phone made before its line (`made_before`): the apps make every phone whose Pop-Port takes identified accessories
//! with the line and nothing on it (`--fit pop-port=empty`), then plug in what is kept. A snapshot of a phone made
//! without the line, or with an accessory fitted, has another options identity. A session with the line restores it
//! under that identity and takes its own back after; the node builds the line as it does for a snapshot that lacks its
//! section (`ngfxe_node_upp::accline`).

use alloc::format;
use alloc::string::String;

use ngfxe_assembly::Assembled;
use ngfxe_desc::Build;
use ngfxe_desc::connector::Connector;
use ngfxe_emu_core::surface::{Input, PlugHow};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_state::d4sn::SnapId;

use crate::identity::options_identity;
use crate::open::identity_facts;

/// What `--fit` names for a Pop-Port made with its line and nothing on it.
const LINE: &str = "empty";

/// A snapshot of this phone made before its Pop-Port's accessory line ([`made_before`]): the identity it was taken
/// under, and what the phone had at the port then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MadeBefore {
    /// The identity to restore it under.
    pub(crate) id: SnapId,
    /// The accessory fitted at the port when the phone was made (id, title); `None`: made without the line.
    pub(crate) fitted: Option<(&'static str, &'static str)>,
}

impl MadeBefore {
    /// The `restored` line's words: what the phone was made with, and what it has now.
    #[must_use]
    pub(crate) fn words(&self) -> String {
        match self.fitted {
            None => String::from(
                "taken on this phone made without its Pop-Port's accessory line: restored with the line, nothing on it",
            ),
            Some((_, title)) => {
                let a = title.to_lowercase();
                format!(
                    "taken on this phone made with the {a} fitted at its Pop-Port: restored with the line, the {a} on it"
                )
            }
        }
    }
}

/// The snapshot `file` read as one of this phone made before its Pop-Port's accessory line: the session `o` fits a
/// connector's line (`CONNECTOR=empty`), and the snapshot's options identity is the one the same options give without
/// that line, or with one of the connector's identified accessories fitted there. `None` for any other snapshot (its
/// refusals stand).
#[must_use]
pub(crate) fn made_before(o: &SessionOptions, a: &Assembled, file: &[u8]) -> Option<MadeBefore> {
    let got = ngfxe_emu_state::d4sn::read_header(file, "").ok()?.id.options;
    if got == a.id.options {
        return None;
    }
    let k = o.board.fitted.iter().position(|f| f.accessory.0 == LINE)?;
    let connector = ngfxe_desc::connector::find(a.resolved.board.connectors, &o.board.fitted[k].connector.0)?;
    let facts = identity_facts(a);
    let under = |fitted: Option<&str>| {
        let mut other = o.clone();
        match fitted {
            None => {
                other.board.fitted.remove(k);
            }
            Some(acc) => other.board.fitted[k].accessory.0 = String::from(acc),
        }
        options_identity(&other, &facts)
    };
    let fitted = core::iter::once(None)
        .chain(
            connector
                .options
                .iter()
                .filter(|acc| acc.kind.identity().is_some())
                .map(|acc| Some((acc.id, acc.title))),
        )
        .find(|f| under(f.map(|(id, _)| id)) == got)?;
    Some(MadeBefore {
        id: SnapId { options: got, ..a.id },
        fitted,
    })
}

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
