// SPDX-License-Identifier: MPL-2.0

//! A snapshot of this phone made before the apps made their phones as they do now. The options that make them so are in
//! the snapshot's options identity, so it has another one than the session. A session that asks for them restores such
//! a snapshot under the identity it was taken under and takes its own back after ([`crate::restore`]):
//!
//! - **The Pop-Port's accessory line**: the apps make every phone whose Pop-Port takes identified accessories with the
//!   line and nothing on it (`--fit pop-port=empty`), then plug in what is kept. A phone was made without the line
//!   before, or with an accessory fitted. The node builds the line as it does for a snapshot that lacks its section
//!   (`ngfxe_subsys_accline`).
//! - **The full SIM card**: the apps make every phone with it (`--sim full`), and before with the plain one. The card
//!   loads the plain card's section itself (`ngfxe_part_sim::minisim`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::Assembled;
use ngfxe_desc::connector::Accessory;
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_state::d4sn::SnapId;

use crate::identity::{mode_identities, mode_of};
use crate::open::identity_facts;
use crate::spec;

/// What `--fit` names for a Pop-Port made with its line and nothing on it.
const LINE: &str = "empty";

/// How such a phone was made ([`taken`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MadeBefore {
    /// The identity to restore it under.
    pub(crate) id: SnapId,
    port: Port,
    /// Made with the plain SIM card.
    plain_sim: bool,
}

/// What was at the Pop-Port of the phone as it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Port {
    /// As the session makes it.
    Same,
    /// No line.
    NoLine,
    /// This accessory (its title), fitted.
    Fitted(&'static str),
}

impl MadeBefore {
    /// The `restored` lines' words: what the phone was made with, and what it has now.
    #[must_use]
    pub(crate) fn words(&self) -> Vec<String> {
        let port = match self.port {
            Port::Same => None,
            Port::NoLine => Some(String::from(
                "taken on this phone made without its Pop-Port's accessory line: restored with the line, nothing on it",
            )),
            Port::Fitted(title) => {
                let a = title.to_lowercase();
                Some(format!(
                    "taken on this phone made with the {a} fitted at its Pop-Port: restored with the line, the {a} on it"
                ))
            }
        };
        let sim = self.plain_sim.then(|| {
            String::from(
                "taken on this phone made with the plain SIM card: restored with the full one, what was on it kept",
            )
        });
        port.into_iter().chain(sim).collect()
    }
}

/// What a snapshot's options identity says of how it was taken ([`taken`]).
pub(crate) struct Taken {
    /// The `--dsp` mode it was taken in.
    pub(crate) mode: &'static str,
    /// How its phone was made, where not as the session makes it.
    pub(crate) before: Option<MadeBefore>,
}

/// How the snapshot `file` was taken, in whichever `--dsp` mode: on this phone as the options `o` make it, or as they do
/// with the plain SIM card where they ask for the full one, or without the line of a connector (`CONNECTOR=empty`), or
/// with one of the connector's identified accessories fitted there, or with both the card and the connector so. `None`
/// for one of any other options (its refusal stands).
#[must_use]
pub(crate) fn taken(o: &SessionOptions, a: &Assembled, file: &[u8]) -> Option<Taken> {
    let got = ngfxe_emu_state::d4sn::read_header(file, "").ok()?.id.options;
    let facts = identity_facts(a);
    let line = o.board.fitted.iter().position(|f| f.accessory.0 == LINE);
    let fits = line
        .and_then(|k| ngfxe_desc::connector::find(a.resolved.board.connectors, &o.board.fitted[k].connector.0))
        .map_or(&[][..], |c| c.options);
    let ports = || {
        let fitted = |acc: &&'static Accessory| acc.kind.identity().map(|_| (Port::Fitted(acc.title), acc.id));
        core::iter::once((Port::Same, LINE))
            .chain(line.map(|_| (Port::NoLine, "")))
            .chain(fits.iter().filter_map(fitted))
    };
    let made = |o: &SessionOptions, plain_sim| {
        ports().find_map(|(port, id)| {
            let mut other = o.clone();
            match (port, line) {
                (Port::NoLine, Some(k)) => {
                    other.board.fitted.remove(k);
                }
                (Port::Fitted(_), Some(k)) => other.board.fitted[k].accessory.0 = String::from(id),
                _ => {}
            }
            let mode = mode_of(&mode_identities(&other, &facts), got)?;
            let before = (port != Port::Same || plain_sim).then_some(MadeBefore {
                id: SnapId { options: got, ..a.id },
                port,
                plain_sim,
            });
            Some(Taken { mode, before })
        })
    };
    made(o, false).or_else(|| {
        let mut plain = o.clone();
        plain.sim.spec = spec::plain_sim(&o.sim.spec)?;
        made(&plain, true)
    })
}
