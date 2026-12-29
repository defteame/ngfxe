// SPDX-License-Identifier: MPL-2.0

//! A board as a launcher shows it ([`BoardCard`]), read from the resolved descriptors by role ([`Role`]), never a
//! family's types, and with no machine built, so a reader that runs no machine (`ngfxe-app-shell`) needs neither the
//! assembly nor a node crate. `tests/tests/app_shell_card.rs` holds the card equal to the facts the node builds its
//! machine from, for every registered board.
//!
//! Any node may carry the camera or the transceiver. The display modules are the UI node's main display's, read as the
//! face reads the screen ([`crate::face`]); the die is the resolved node's first flash die ([`crate::media`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Board, Fitment, Node, PartRef, Role};

use crate::face::{DisplayGap, ui_display};
use crate::modelled::Union;
use crate::resolve::Resolved;

/// What a launcher shows of a board and the machine built for it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BoardCard {
    /// The board's id (`rh20-0901`).
    pub board_id: &'static str,
    /// Its title.
    pub board_title: &'static str,
    /// The SoC's silicon revision id.
    pub silicon_id: &'static str,
    /// Its title.
    pub silicon_title: &'static str,
    /// The SoC's companion's id (its power manager).
    pub companion_id: &'static str,
    /// Its title.
    pub companion_title: &'static str,
    /// Where the NOR die decodes on its node's bus: the address an image is linked for.
    pub flash_base: u32,
    /// The NOR die's size in bytes.
    pub flash_bytes: u32,
    /// A camera is fitted.
    pub camera: bool,
    /// An IrDA transceiver is fitted.
    pub ir: bool,
    /// The board is sold with a battery pack.
    pub battery: bool,
    /// The board has functional-cover contacts, where a modelled accessory is fitted when the phone is made (`--fit`;
    /// the 3220's Fun Shell).
    pub cover: bool,
    /// The id of the cover those contacts take (`fun-shell`, the 5140's `gps-shell`); empty: none.
    pub cover_shell: &'static str,
    /// The board's Pop-Port takes identified accessories: plugged in while the phone runs where it has the accessory
    /// line (the apps make every phone of such a board with it), or fitted when the phone is made (`--fit`).
    pub pop_port: bool,
    /// The display modules that may be fitted, the default first; empty: none.
    pub panels: Vec<&'static str>,
}

/// Whether a node of `board` fits, at a point of role `want`, a part `is` accepts.
fn fits(board: &Board, want: impl Fn(&Role) -> bool, is: impl Fn(&PartRef) -> bool) -> bool {
    board.nodes.iter().any(|n| node_fits(n, &want, &is))
}

/// Whether `node` fits, at a point of role `want`, a part `is` accepts.
fn node_fits(node: &Node, want: impl Fn(&Role) -> bool, is: impl Fn(&PartRef) -> bool) -> bool {
    node.roles()
        .any(|(part, role)| want(&role) && part.fit.default_part().as_ref().is_some_and(&is))
}

/// Whether `board` fits a camera, on any node.
pub(crate) fn has_camera(board: &Board) -> bool {
    board.nodes.iter().any(|n| node_has_camera(n))
}

/// Whether `node` itself fits a camera: on a board of two processors, one of them does.
#[must_use]
pub fn node_has_camera(node: &Node) -> bool {
    node_fits(
        node,
        // Some boards connect the sensor directly, others through an accelerator.
        |role| matches!(role, Role::CameraHost | Role::CameraSensor),
        |p| matches!(p, PartRef::CameraHwa(_) | PartRef::CameraModule(_)),
    )
}

/// Whether `board` fits an infrared transceiver, on any node.
pub(crate) fn has_infrared(board: &Board) -> bool {
    fits(board, |role| matches!(role, Role::Ir), |p| matches!(p, PartRef::Ir(_)))
}

/// Whether the battery of `board` can start at a given charge and drain: the board names its pack, and its step node,
/// which owns the power, is of a line whose node crate runs one (`caps`). Any other battery stays full.
pub(crate) fn has_battery_charge(caps: Union<'_>, board: &Board) -> bool {
    board.battery.is_some() && caps.battery_charge(board.step_node.silicon.soc)
}

/// The display modules the UI node's main display may be fitted with, by `--lcd` id: the default first, then the others
/// in descriptor order; none where the node fits no display (a board whose display is not described yet). A display
/// whose view the roles do not give is refused, as in the face.
fn display(board: &Board, node: &Node) -> Result<Vec<&'static str>, String> {
    let at = |why: &str| format!("board {}'s UI node '{}' {why}", board.id, node.id);
    let words = |gap: DisplayGap| at(&gap.words("its display"));
    let shown = ui_display(node);
    let part = match shown {
        Ok((part, _)) => part,
        Err(DisplayGap::NoDisplay) => return Ok(Vec::new()),
        Err(gap) => gap.part().ok_or_else(|| words(gap))?,
    };
    let id = |r: &PartRef| match r {
        PartRef::Panel(p) => Ok(p.id),
        _ => Err(at("fits a part that is no display module at its display")),
    };
    let mut panels = Vec::new();
    match part.fit {
        Fitment::One(r) => panels.push(id(&r)?),
        Fitment::Alternatives { parts, default, .. } => {
            let first = parts
                .get(default)
                .ok_or_else(|| at("names none of its display's alternatives as the default"))?;
            panels.push(id(first)?);
            for (i, r) in parts.iter().enumerate() {
                if i != default {
                    panels.push(id(r)?);
                }
            }
        }
        Fitment::NotFitted => {}
    }
    shown.map_err(words)?;
    Ok(panels)
}

/// The card of the board `r` resolved.
///
/// # Errors
///
/// What the descriptors do not give: no flash die on the resolved node, a die whose base or size is unknown, a UI
/// node's display with no recorded view.
pub fn card(r: &Resolved) -> Result<BoardCard, String> {
    let die = crate::media::node_flash_dies(r.board, r.node)?
        .into_iter()
        .next()
        .ok_or_else(|| format!("board {}: node '{}' fits no flash die", r.board.id, r.node.id))?;
    // a display is its node's: none where the pairing declares the UI node absent
    let absent = r.pairing.is_some_and(|p| p.absent.contains(&r.board.ui_node.id));
    let panels = if absent {
        Vec::new()
    } else {
        display(r.board, r.board.ui_node)?
    };
    Ok(BoardCard {
        board_id: r.board.id,
        board_title: r.board.title,
        silicon_id: r.silicon.id,
        silicon_title: r.silicon.title,
        companion_id: r.companion.part.id,
        companion_title: r.companion.part.title,
        flash_base: die.base,
        flash_bytes: die.bytes,
        camera: has_camera(r.board),
        ir: has_infrared(r.board),
        battery: r.board.battery.is_some(),
        cover: r
            .board
            .connectors
            .iter()
            .any(|c| c.kind == ngfxe_desc::ConnectorKind::FunctionalCover),
        cover_shell: r
            .board
            .connectors
            .iter()
            .find(|c| c.kind == ngfxe_desc::ConnectorKind::FunctionalCover)
            .and_then(|c| c.options.first())
            .map_or("", |a| a.id),
        pop_port: r
            .board
            .connectors
            .iter()
            .any(|c| c.options.iter().any(|a| a.kind.identity().is_some())),
        panels,
    })
}

/// The card of the registered board `id`, with no image ([`crate::Catalogue::resolve_board`]).
///
/// # Errors
///
/// The resolver's refusal, or what the descriptors do not give.
pub fn board_card(id: &str) -> Result<BoardCard, String> {
    let resolved = crate::CATALOGUE.resolve_board(id).map_err(|e| e.why)?;
    card(&resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CATALOGUE;

    /// On a board whose camera has an accelerator the sensor behind it says nothing more: the card has a camera exactly
    /// where the accelerator is fitted. Only a board with a sensor and no accelerator point has one by its sensor.
    #[test]
    fn a_sensor_counts_where_no_accelerator_could() {
        for b in CATALOGUE.boards() {
            let host = |r: &Role| matches!(r, Role::CameraHost);
            let sensor = |r: &Role| matches!(r, Role::CameraSensor);
            let accelerator = fits(b, host, |p| matches!(p, PartRef::CameraHwa(_)));
            let module = fits(b, sensor, |p| matches!(p, PartRef::CameraModule(_)));
            let has_host = b.nodes.iter().any(|n| n.roles().any(|(_, r)| host(&r)));
            let card = board_card(b.id).expect("a card");
            assert_eq!(card.camera, if has_host { accelerator } else { module }, "{}", b.id);
            let with = b.nodes.iter().filter(|n| node_has_camera(n)).count();
            assert_eq!(with, usize::from(card.camera), "{}: the nodes with a camera", b.id);
        }
    }

    /// Every registered board has a card with its die where its node's silicon maps the NOR (`0x01000000` on the UPP, 0
    /// on TIKU and WD2), 16 MiB but on the 8310's, the 3100's and the 6600's 64 Mbit dies (8 MiB), the 1600's and the
    /// 9500's 32 Mbit ones (4 MiB) and the 2300's and the 1100's 16 Mbit ones (2 MiB), and its display modules, the
    /// pinned default first.
    #[test]
    fn every_registered_board_has_a_card() {
        let mut n = 0;
        for b in CATALOGUE.boards() {
            let c = board_card(b.id).expect("a card");
            assert_eq!(c.board_id, b.id);
            assert!(!c.board_title.is_empty() && !c.silicon_id.is_empty() && !c.companion_id.is_empty());
            let base = if matches!(b.step_node.id, "tiku" | "wd2") {
                0
            } else {
                0x0100_0000
            };
            let bytes = if b.id == "rm4-0532" || b.id == "rh18-0881" {
                0x0020_0000
            } else if matches!(b.id, "nhl10-8414" | "nhm7-0801") || b.id.starts_with("rh19-") {
                0x0080_0000
            } else if matches!(b.id, "rh64-r1" | "ra2-r1" | "rm12-r1") {
                0x0040_0000
            } else {
                0x0100_0000
            };
            assert_eq!((c.flash_base, c.flash_bytes), (base, bytes), "{}", b.id);
            // the default display module is the one a phone made on this board pins
            let pinned = crate::fitted::alternatives(b)
                .into_iter()
                .find(|a| a.display)
                .map(|a| a.default);
            if let Some(d) = pinned {
                assert_eq!(c.panels.first().copied(), Some(d), "{}", b.id);
            }
            assert!(!c.panels.is_empty(), "{}", b.id);
            n += 1;
        }
        assert!(n > 0, "the catalogue holds boards");
    }

    #[test]
    fn a_board_that_is_not_registered_has_none() {
        assert!(board_card("nope").is_err());
    }
}
