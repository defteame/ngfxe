// SPDX-License-Identifier: MPL-2.0

//! What the crate's tests share: RH-20's board from the catalogue ([`keypad`], [`nodes`], [`connectors`]) and the
//! text of the lines a driver printed ([`lines`]). RH-20 is the board every golden was recorded on; the catalogue is
//! the only way to a family's products (`docs/architecture/overview.md#products-rule`).

#![allow(dead_code, reason = "each test file uses its own part of the support")]

use ngfxe_desc::{Board, Connector, Keypad};
use ngfxe_emu_core::{Diag, Stream};

/// RH-20, as the catalogue gives it.
fn board() -> &'static Board {
    ngfxe_catalogue::CATALOGUE
        .board("rh20-0901")
        .expect("rh20-0901 is registered")
}

/// RH-20's key set, as the catalogue gives it.
pub(crate) fn keypad() -> &'static Keypad {
    ngfxe_catalogue::face::keypad(board()).expect("its keypad")
}

/// The machine's nodes by their board ids, in its order: the board's only node.
pub(crate) fn nodes() -> Vec<&'static str> {
    board().nodes.iter().map(|n| n.id).collect()
}

/// RH-20's connectors, as the catalogue gives them.
pub(crate) fn connectors() -> &'static [Connector] {
    board().connectors
}

/// The text of each line a driver printed, in order; each must be a `stdout` line.
pub(crate) fn lines(out: &[Diag]) -> Vec<&str> {
    out.iter()
        .map(|d| match d {
            Diag::Line {
                stream: Stream::Stdout,
                text,
            } => text.as_str(),
            other => panic!("not a stdout line: {other:?}"),
        })
        .collect()
}
